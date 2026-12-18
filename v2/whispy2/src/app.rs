//! What both composition roots share, in start-up order: the log, the single
//! instance (the control socket), the settings and the interface language,
//! then the controller with the microphone, the lost clips and the journal,
//! and the housekeeping beat. `mac::app` and `linux::app` only bring their
//! adapters: trigger listener, inserter, feedback, menu or tray.

use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::thread;
use std::time::{Duration, Instant};

use crate::control::{self, Claim, Control};
use crate::controller::{Controller, Input, Inserter, LostClips, Source, Status};
use crate::feedback::Feedback;
use crate::i18n::Lang;
use crate::journal::Journal;
use crate::log;
use crate::machine::Event;
use crate::menu_model::Alert;
use crate::microphone::Microphone;
use crate::settings::Settings;
use crate::update::Updater;
use crate::v1;

/// The watchdog's clock, and the macOS tap's health check.
const HOUSEKEEPING_PERIOD: Duration = Duration::from_secs(1);
/// How often V1 is looked for: a V1 started after V2 takes the key back within this.
const V1_CHECK_EVERY: u32 = 2;

/// What a platform tells the shared start-up about itself.
pub struct Platform {
    /// Appended to the « whispy2 started (version, pid » log line.
    pub started: String,
    /// The settings this platform acts on, for the log. Only the keys V2 owns
    /// are ever logged: the file holds other things.
    pub settings_line: fn(&Settings) -> String,
    /// The trigger key is fixed (Right Ctrl under X11): the notes about the
    /// configured one do not apply.
    pub fixed_trigger: bool,
}

/// What [`boot`] settled, for the platform to build on.
pub struct Boot {
    /// `~/.whispy/v2`: the log, the journal.
    pub v2_dir: Option<PathBuf>,
    /// The control socket; `None` when it could not be opened (V2 runs without it).
    pub control: Option<Control>,
    pub settings_path: Option<PathBuf>,
    /// Read once, here: a menu keeps them current after that.
    pub settings: Settings,
    /// Whether V1 runs, checked before the first trigger event can arrive:
    /// then the key is not ours. [`spawn_housekeeping`] follows it from there.
    pub is_v1_running: bool,
}

/// The log, then one V2 per user, decided before anything else is started (a
/// second launch must not show a second icon or load the models twice), then
/// the settings and the interface language.
pub fn boot(platform: &Platform) -> Boot {
    let v2_dir = home().map(|home| home.join(".whispy/v2"));
    if let Some(directory) = &v2_dir {
        log::init(directory.clone());
    }
    // The trial counts these lines: a start that is neither a login nor a
    // reinstall is a relaunch to rescue the app (v2/TRIAL.md, criterion 5).
    log::line(&format!(
        "whispy2 started (version {}, pid {}{})",
        env!("CARGO_PKG_VERSION"),
        std::process::id(),
        platform.started
    ));
    let control = match control::default_path().map(|path| control::claim(&path)) {
        Some(Ok(Claim::AlreadyRunning)) => {
            log::line("another Whispy V2 is already running; exiting");
            std::process::exit(0);
        }
        Some(Ok(Claim::Listening(control))) => Some(control),
        Some(Err(error)) => {
            log::line(&format!("the control socket is unavailable: {error}"));
            None
        }
        None => None,
    };

    let settings_path = crate::settings::default_path();
    let (settings, notes) = crate::settings::load(&settings_path.clone().unwrap_or_default());
    log::line(&(platform.settings_line)(&settings));
    for note in notes
        .iter()
        .filter(|note| !(platform.fixed_trigger && note.contains("using Fn")))
    {
        log::line(note);
    }
    let lang = crate::i18n::apply(settings.language);
    log::line(&format!(
        "language: {} ({})",
        settings.language.as_config(),
        lang.code()
    ));
    Boot {
        v2_dir,
        control,
        settings_path,
        settings,
        is_v1_running: v1::is_running(),
    }
}

impl Boot {
    /// Starts the controller with the shared adapters and the platform's
    /// `inserter` and `feedback`; `announce` tells the user about a model
    /// download, `show` puts each status on screen (it is logged here). The
    /// control socket is served from then on, and the controller has its
    /// settings before the first trigger event can arrive.
    pub fn start<I, F>(
        &self,
        inserter: I,
        feedback: F,
        announce: fn(&Alert),
        show: impl Fn(&Status) + Send + 'static,
        updater: &Updater,
    ) -> Controller
    where
        I: Inserter + 'static,
        F: Feedback + 'static,
    {
        let controller = Controller::start(
            Microphone::new,
            move || crate::controller::load_models(announce),
            inserter,
            LostClips {
                directory: self
                    .settings
                    .keep_lost_audio
                    .then(home)
                    .flatten()
                    .map(|home| home.join(".whispy/v2-lost")),
            },
            Journal {
                directory: self.v2_dir.clone(),
            },
            feedback,
            move |status| {
                match &status.note {
                    Some(note) => log::line(&format!("{} ({note})", status.headline_in(Lang::En))),
                    None => log::line(status.headline_in(Lang::En)),
                }
                show(status);
            },
        );
        if let Some(control) = &self.control {
            let inputs = controller.inputs.clone();
            let updater = updater.clone();
            control.serve(move |request| control::dispatch(&inputs, Some(&updater), request));
        }
        controller.send(Event::V1Running(self.is_v1_running));
        let _ = controller
            .inputs
            .send(Input::Settings(self.settings.clone()));
        controller
    }
}

/// Feeds the controller a [`Event::Tick`] every second (the watchdog's clock),
/// whatever `beat` adds (the macOS tap's missed release), and V1's comings and
/// goings since [`Boot::is_v1_running`]. Stops once the controller is gone.
pub fn spawn_housekeeping(
    inputs: Sender<Input>,
    mut is_v1_running: bool,
    mut beat: impl FnMut() -> Option<Event> + Send + 'static,
) {
    thread::Builder::new()
        .name("whispy2-housekeeping".into())
        .spawn(move || {
            for count in 1u32.. {
                thread::sleep(HOUSEKEEPING_PERIOD);
                let mut events = vec![Event::Tick(Instant::now())];
                events.extend(beat());
                if count % V1_CHECK_EVERY == 0 {
                    let is_running = v1::is_running();
                    if is_running != is_v1_running {
                        is_v1_running = is_running;
                        events.push(Event::V1Running(is_running));
                    }
                }
                for event in events {
                    if inputs.send(Input::Event(event, Source::Fn)).is_err() {
                        return;
                    }
                }
            }
        })
        .expect("the housekeeping thread could not be started");
}

pub fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}
