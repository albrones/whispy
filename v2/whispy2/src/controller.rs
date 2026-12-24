//! Runs the state machine against the outside world.
//!
//! Two threads. The controller thread owns the [`Machine`], the microphone and
//! the [`Feedback`], and never blocks on a model: it only reacts to inputs. The
//! worker thread owns the [`Pipeline`] and the inserter, and runs one job at a
//! time (load the models, transcribe a dictation, insert its text), reporting
//! each result back to the controller as an event. A release is therefore never
//! waiting behind a transcription, and a transcription never runs twice at once.
//!
//! The worker also writes the journal: it is the one that knows the outcome and
//! the moment the text was delivered.
//!
//! « Type while speaking » (toggle mode, V1's `type_while_speaking`): while the
//! dictation records, the controller drains the microphone at each level beat
//! and queues the audio; the worker keeps a rolling [`Streamer`] that
//! re-transcribes the open sentence about every 0.6 s and types a sentence once
//! two passes agree on it. After each pass the worker sends the pill the words
//! heard so far ([`Input::Caption`]). The stopping press queues the rest of the
//! audio, which goes through the full pipeline; its text goes back through the
//! machine like any dictation's. One queue, one worker: audio and passes are
//! handled in recording order and never two at once; a job queued behind audio
//! (the stop) is never kept waiting by a pass it did not need.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use whispy_core::stream::{PassStats, Streamer};
use whispy_core::Dictionary;
use whispy_core::{Pipeline, Strategy};

use crate::feedback::{phase_of, Caption, Feedback, Phase};
use crate::i18n::{self, tr, tr_in, Lang, Text};
use crate::journal::{Entry, Journal, Outcome};
use crate::log;
use crate::machine::{Action, Delivery, Event, Machine, Mode, State, RECORDING_LIMIT};
use crate::menu_model::{Alert, Pane};
use crate::settings::{Settings, TriggerMode};

/// Where the audio-level updates of a recording go (see [`Capture::set_level_sink`]).
pub type LevelSink = Arc<dyn Fn(f32) + Send + Sync>;

/// The microphone, as the controller sees it: 16 kHz mono out.
pub trait Capture {
    fn start(&mut self) -> Result<(), String>;
    /// Why this machine's microphone may not open, or hear nothing, and what to
    /// do about it; `None` when nothing is known to be wrong. Asked at each stop.
    fn remedy(&self) -> Option<String> {
        None
    }
    /// Stops the recording and returns what was recorded since the last
    /// [`take_recorded`](Capture::take_recorded) (all of it when there was none),
    /// 16 kHz mono `f32`.
    fn stop(&mut self) -> Vec<f32>;
    /// What was recorded since the last take, 16 kHz mono `f32`; the recording
    /// goes on. A capture that cannot hand out a recording in progress returns
    /// nothing, and everything comes at the stop.
    fn take_recorded(&mut self) -> Vec<f32> {
        Vec::new()
    }
    /// The name of the device the last recording used, once started.
    fn device_name(&self) -> Option<String> {
        None
    }
    /// Where to push the block level while recording, about 20 times a second.
    /// Called once, before the first recording.
    fn set_level_sink(&mut self, _sink: LevelSink) {}
}

/// Puts text where the user is.
pub trait Inserter: Send {
    fn deliver(&mut self, text: &str, delivery: Delivery) -> Result<(), InsertError>;
    /// A dictation begins: with `is_typed` ("Copy to clipboard" off) its text
    /// is typed rather than pasted. An inserter that always types ignores it.
    fn set_typed(&mut self, _is_typed: bool) {}
    /// The dictation is over: nothing more is delivered until the next one.
    fn settle(&mut self) {}
}

/// Why an insertion failed, told apart by its kind: the message is translated,
/// so its words say nothing a test or the alert can rely on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InsertError {
    /// macOS refused the posted keystrokes (Accessibility): V1's « Can't type
    /// into apps ». The message names the pane, in the language in force.
    AccessibilityRefused(String),
    /// This desktop lets no program type (GNOME and KDE under Wayland): the
    /// text was put on the clipboard instead, and the message says so.
    OnClipboard(String),
    /// Neither typed nor copied: the user must hear why.
    CannotType(String),
    Other(String),
}

impl InsertError {
    pub fn message(&self) -> &str {
        match self {
            InsertError::AccessibilityRefused(message)
            | InsertError::OnClipboard(message)
            | InsertError::CannotType(message)
            | InsertError::Other(message) => message,
        }
    }
}

impl std::fmt::Display for InsertError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.message())
    }
}

/// Any other failure: a clipboard tool, a key event that could not be made.
impl From<String> for InsertError {
    fn from(message: String) -> Self {
        InsertError::Other(message)
    }
}

/// What triggered an edge: the trigger key (Fn by default) or the control socket. Only the
/// controller looks at it (for the journal); the machine never does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Fn,
    Socket,
}

impl Source {
    pub fn as_str(self) -> &'static str {
        match self {
            Source::Fn => "fn",
            Source::Socket => "socket",
        }
    }
}

/// Where the models are: loading at start, then loaded or failed for good.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelState {
    Loading,
    Ready,
    /// The load failed, with its error; nothing retries it.
    Failed(String),
}

impl ModelState {
    /// A stable word for scripts (the socket's `status` reply, which the
    /// installer waits on).
    pub fn name(&self) -> &'static str {
        match self {
            ModelState::Loading => "loading",
            ModelState::Ready => "ready",
            ModelState::Failed(_) => "failed",
        }
    }
}

/// What the menu shows.
#[derive(Debug, Clone, PartialEq)]
pub struct Status {
    pub state: State,
    /// The last problem worth telling the user (an error, a missing permission), if any.
    pub note: Option<String>,
    pub models: ModelState,
    /// How the trigger key works right now (a change applies at the next rest).
    pub trigger_mode: TriggerMode,
    /// The trigger key is held, as its listener reported it last (« Listening… »).
    /// The control socket's start and stop are not a key: they leave it alone.
    pub trigger_down: bool,
    /// The System Settings pane of the last permission alert, if any: the menu
    /// shows « Missing permission… » and opens it.
    pub permission_pane: Option<Pane>,
}

/// What Whispy is doing: the one answer every surface words its own way (the
/// menu bar's status line, the tray's line, the log). Chosen by V1's
/// precedence, see [`Status::activity`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Activity {
    /// The trigger key is held and nothing records.
    Listening,
    LoadingModels,
    /// The models failed to load: nothing can be transcribed.
    ModelsMissing,
    Recording(Mode),
    Transcribing,
    Inserting,
    Ready(TriggerMode),
}

impl Activity {
    /// The menu bar's status line: V1's short words.
    pub fn menu_text(self) -> &'static str {
        tr(match self {
            Activity::Listening => Text::StatusListening,
            Activity::LoadingModels => Text::StatusLoadingModel,
            Activity::ModelsMissing => Text::StatusModelNotLoaded,
            Activity::Recording(_) => Text::StatusRecording,
            Activity::Transcribing | Activity::Inserting => Text::StatusTranscribing,
            Activity::Ready(_) => Text::StatusReady,
        })
    }

    /// The headline in `lang`: the line of the tray and of the log (written in
    /// English), which also says what the trigger key does next.
    pub fn headline_in(self, lang: Lang) -> &'static str {
        tr_in(
            lang,
            match self {
                Activity::Listening => Text::StatusListening,
                Activity::LoadingModels => Text::HeadlineLoading,
                Activity::ModelsMissing => Text::StatusModelNotLoaded,
                Activity::Recording(Mode::Hold) => Text::HeadlineRecordingHold,
                Activity::Recording(Mode::Toggle) => Text::HeadlineRecordingToggle,
                Activity::Transcribing => Text::HeadlineTranscribing,
                Activity::Inserting => Text::HeadlineInserting,
                Activity::Ready(TriggerMode::Hold) => Text::HeadlineReadyHold,
                Activity::Ready(TriggerMode::Toggle) => Text::HeadlineReadyToggle,
            },
        )
    }

    /// Whether the title waveform scrolls (V1's `_is_active`).
    pub fn is_busy(self) -> bool {
        !matches!(self, Activity::ModelsMissing | Activity::Ready(_))
    }
}

impl Status {
    /// The status at launch: idle, the models loading.
    pub fn starting(trigger_mode: TriggerMode) -> Status {
        Status {
            state: State::Idle,
            note: None,
            models: ModelState::Loading,
            trigger_mode,
            trigger_down: false,
            permission_pane: None,
        }
    }

    /// What Whispy is doing, by V1's precedence (`_update_status_on_main`):
    /// the trigger held before recording, the models loading or missing, then
    /// the dictation's state.
    pub fn activity(&self) -> Activity {
        let is_recording = matches!(self.state, State::Recording { .. });
        match (&self.models, self.state) {
            _ if self.trigger_down && !is_recording => Activity::Listening,
            (ModelState::Loading, _) => Activity::LoadingModels,
            (ModelState::Failed(_), _) => Activity::ModelsMissing,
            (ModelState::Ready, State::Recording { mode, .. }) => Activity::Recording(mode),
            (ModelState::Ready, State::Transcribing { .. }) => Activity::Transcribing,
            (ModelState::Ready, State::Inserting) => Activity::Inserting,
            (ModelState::Ready, State::Idle) => Activity::Ready(self.trigger_mode),
        }
    }

    pub fn models_loaded(&self) -> bool {
        self.models == ModelState::Ready
    }

    /// The line a one-line surface shows (the Linux tray icon): the last
    /// problem, else the headline.
    pub fn line(&self) -> String {
        match self.note.as_deref() {
            Some(problem) => problem.to_string(),
            None => self.activity().headline_in(i18n::current()).to_string(),
        }
    }

    /// The log's line: the headline in English, and the problem after it.
    pub fn log_line(&self) -> String {
        let headline = self.activity().headline_in(Lang::En);
        match &self.note {
            Some(note) => format!("{headline} ({note})"),
            None => headline.to_string(),
        }
    }

    /// A stable word for scripts (the socket's `status` reply).
    pub fn state_name(&self) -> &'static str {
        match self.state {
            State::Idle => "idle",
            State::Recording { .. } => "recording",
            State::Transcribing { .. } => "transcribing",
            State::Inserting => "inserting",
        }
    }

    /// The last problem, for the socket and the menu.
    pub fn last_problem(&self) -> Option<&str> {
        self.note.as_deref()
    }
}

/// What the control socket reads besides the [`Status`]. Kept out of it on
/// purpose: the status is shown (and logged) at each change, and the level
/// changes twenty times a second.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Live {
    /// The input level of the recording, 0 when nothing records.
    pub level: f32,
    /// The whole text of the last dictation since V2 started; never on disk.
    pub last_text: Option<String>,
}

#[derive(Debug)]
pub enum Input {
    Event(Event, Source),
    ModelsLoaded(Result<(), String>),
    /// Something to tell the user that is not a state change (an insertion failure).
    Note(String),
    /// A [`Note`](Input::Note) that is also one of V1's notifications (see [`Alert`]).
    Alert(Alert),
    /// The input level of the recording, from the capture's level sink. Also the
    /// beat at which a recording is drained and cut.
    Level(f32),
    /// The words a dictation has heard so far, from the worker after each rolling
    /// pass. Shown only while recording.
    Caption(Caption),
    /// The settings, at start-up and after each change from a menu: the only
    /// way they reach the controller. They apply from the next dictation; the
    /// trigger key itself is the platform's listener's business.
    Settings(Settings),
    /// The user's corrections, at start-up and after each change. They apply
    /// from the next dictation.
    Dictionary(Dictionary),
    /// The current status, for the control socket's `status`.
    Query(Sender<Status>),
    /// The whole text of a dictation, from the worker once it is transcribed
    /// (delivered or not). Kept in memory only, for the socket's `last`.
    Dictated(String),
    /// What the socket shows besides the status: the level and the last text.
    Live(Sender<Live>),
    Quit,
}

/// A finished recording on its way to the worker.
struct Dictation {
    samples: Vec<f32>,
    device: Option<String>,
    /// See [`Capture::remedy`].
    remedy: Option<String>,
    /// When the release was handled: the start of the latency the journal reports.
    released_at: Instant,
    trigger: Source,
}

enum Job {
    /// A dictation begins: a fresh [`Streamer`], which captions every dictation
    /// and, with `types_live`, also types it while it is spoken.
    StartStream {
        types_live: bool,
        /// "Copy to clipboard" off: the dictation's text is typed.
        is_typed: bool,
        /// "Clean up the text" on.
        is_cleaning: bool,
        dictionary: Dictionary,
    },
    /// More audio of the dictation being heard.
    StreamAudio(Vec<f32>),
    /// The end of a dictation: typed live, the open sentence goes through the
    /// full pipeline; otherwise the whole recording is transcribed as one block.
    /// Either way its text goes back through the machine.
    FinishStream {
        dictation: Dictation,
        delivery: Delivery,
    },
    /// The dictation was cancelled: forget it.
    DiscardStream,
    Insert {
        text: String,
        delivery: Delivery,
    },
}

/// Where a dictation that produced no text, or failed, is kept, so a lost
/// dictation can be replayed by the bench instead of being gone ([`crate::lost`]).
/// `None` keeps nothing (`keep_lost_audio` off).
pub struct LostClips {
    pub directory: Option<PathBuf>,
}

pub struct Controller {
    pub inputs: Sender<Input>,
    controller_thread: JoinHandle<()>,
    worker_thread: JoinHandle<()>,
}

impl Controller {
    /// Starts both threads. `make_capture` runs on the controller thread
    /// (an audio stream may not be movable between threads); `load_pipeline`
    /// runs first on the worker thread, so a dictation made while the models
    /// load simply waits for them.
    pub fn start<C, I, F>(
        make_capture: impl FnOnce() -> C + Send + 'static,
        load_pipeline: impl FnOnce() -> Result<Pipeline, whispy_core::Error> + Send + 'static,
        inserter: I,
        lost_clips: LostClips,
        journal: Journal,
        feedback: F,
        show: impl Fn(&Status) + Send + 'static,
    ) -> Controller
    where
        C: Capture + 'static,
        I: Inserter + 'static,
        F: Feedback + 'static,
    {
        let (inputs, receiver) = mpsc::channel();
        let (jobs, worker_thread) =
            spawn_worker(load_pipeline, inserter, lost_clips, journal, inputs.clone());
        let own_inputs = inputs.clone();
        let controller_thread = thread::Builder::new()
            .name("whispy2-controller".into())
            .spawn(move || run(make_capture(), receiver, own_inputs, jobs, feedback, show))
            .expect("the controller thread could not be started");
        Controller {
            inputs,
            controller_thread,
            worker_thread,
        }
    }

    /// Sends an event as if the Fn key had produced it.
    pub fn send(&self, event: Event) {
        self.send_from(event, Source::Fn);
    }

    pub fn send_from(&self, event: Event, source: Source) {
        // The controller only stops on Quit; a send after that has nowhere to go.
        let _ = self.inputs.send(Input::Event(event, source));
    }

    /// Stops both threads and frees the models. Must run before the process
    /// exits: whisper.cpp's Metal device aborts the process when it is torn
    /// down by `exit` with a model still loaded.
    pub fn stop(self) {
        let _ = self.inputs.send(Input::Quit);
        let _ = self.controller_thread.join();
        // The controller thread held the only job sender: the worker's queue
        // is now closed, it finishes its current job and drops the pipeline.
        let _ = self.worker_thread.join();
    }
}

/// The worker's loader: the models a fresh install lacks are downloaded first
/// (`announce` tells the user, it takes minutes), then the pipeline is loaded.
pub fn load_models(announce: impl Fn(&Alert)) -> Result<Pipeline, whispy_core::Error> {
    let downloads = whispy_core::models::missing_downloads();
    if !downloads.is_empty() {
        let megabytes = downloads.iter().map(|d| d.bytes).sum::<u64>() / 1_000_000;
        log::line(&format!(
            "downloading {} model file(s), {megabytes} MB",
            downloads.len()
        ));
        announce(&Alert::downloading_models(megabytes));
        whispy_core::models::download_missing()?;
        log::line("models downloaded");
    }
    Pipeline::load_default()
}

fn run(
    mut capture: impl Capture,
    receiver: Receiver<Input>,
    own_inputs: Sender<Input>,
    jobs: Sender<Job>,
    mut feedback: impl Feedback,
    show: impl Fn(&Status),
) {
    capture.set_level_sink(Arc::new(move |level| {
        let _ = own_inputs.send(Input::Level(level));
    }));
    let mut machine = Machine::new();
    let mut recorder = Recorder {
        capture,
        is_recording: false,
        trigger: Source::Fn,
        is_typing_while_speaking: Settings::default().type_while_speaking,
        is_typed: !Settings::default().copy_to_clipboard,
        is_cleaning: Settings::default().clean_text,
        dictionary: Dictionary::default(),
    };
    let mut status = Status::starting(machine.trigger_mode());
    let mut permission_pane: Option<Pane> = None;
    let mut phase = Phase::Hidden;
    let mut live = Live::default();
    let mut logged = status.log_line();
    log::line(&logged);
    show(&status);
    while let Ok(input) = receiver.recv() {
        let mut models = status.models.clone();
        let mut trigger_down = status.trigger_down;
        // The recorder reads its part at the next start; the machine holds
        // the mode until it is idle.
        let input = match input {
            Input::Settings(settings) => {
                recorder.is_typing_while_speaking = settings.type_while_speaking;
                recorder.is_typed = !settings.copy_to_clipboard;
                recorder.is_cleaning = settings.clean_text;
                Input::Event(Event::Settings(settings.trigger_mode), Source::Fn)
            }
            other => other,
        };
        let note = match input {
            Input::Quit => {
                if matches!(machine.state(), State::Recording { .. }) {
                    log::line("recording stopped: Whispy quit");
                }
                return;
            }
            // A problem reported meanwhile (Input Monitoring missing) stays on screen.
            Input::ModelsLoaded(Ok(())) => {
                models = ModelState::Ready;
                None
            }
            Input::ModelsLoaded(Err(error)) => {
                models = ModelState::Failed(error.clone());
                let alert = Alert::model_failed(&error);
                let note = alert.message.clone();
                raise(&mut feedback, &mut permission_pane, alert);
                Some(Some(note))
            }
            Input::Note(error) => Some(Some(error)),
            Input::Alert(alert) => {
                let note = alert.message.clone();
                raise(&mut feedback, &mut permission_pane, alert);
                Some(Some(note))
            }
            Input::Level(level) => {
                feedback.level(level);
                if phase == Phase::Recording {
                    live.level = level;
                }
                recorder.send_audio(&jobs);
                None
            }
            // A caption that arrives after the stop is late: the pill is gone.
            Input::Caption(caption) => {
                if phase == Phase::Recording {
                    feedback.caption(&caption);
                }
                None
            }
            // Turned into its event above.
            Input::Settings(_) => None,
            Input::Dictionary(dictionary) => {
                recorder.dictionary = dictionary;
                None
            }
            Input::Query(reply) => {
                let _ = reply.send(status.clone());
                None
            }
            Input::Dictated(text) => {
                live.last_text = Some(text);
                None
            }
            Input::Live(reply) => {
                let _ = reply.send(live.clone());
                None
            }
            Input::Event(event, source) => {
                let note = note_for(&event);
                let is_tick = matches!(event, Event::Tick(_));
                if source == Source::Fn {
                    match event {
                        Event::TriggerDown(_) => trigger_down = true,
                        Event::TriggerUp(_) => trigger_down = false,
                        _ => {}
                    }
                }
                let stop_event = event.clone();
                if let Some(action) = machine.handle(event) {
                    if action == Action::StartCapture {
                        recorder.trigger = source;
                    }
                    if let Some(reason) = stop_reason(&stop_event, source, &action) {
                        log::line(&format!("recording stopped: {reason}"));
                    }
                    let alert = alert_for(&action, is_tick, &models);
                    if let Err(error) = recorder.perform(action, machine.state(), &jobs) {
                        log::line("recording stopped: the microphone could not be opened");
                        machine.handle(Event::CaptureFailed);
                        let (alert, note) = match recorder.capture.remedy() {
                            Some(remedy) => {
                                log::line(&error);
                                (Alert::microphone_out_of_reach(&remedy), remedy)
                            }
                            None => (Alert::no_microphone(&error), error),
                        };
                        raise(&mut feedback, &mut permission_pane, alert);
                        Some(Some(note))
                    } else if let Some(alert) = alert {
                        let note = alert.message.clone();
                        raise(&mut feedback, &mut permission_pane, alert);
                        Some(Some(note))
                    } else {
                        note
                    }
                } else {
                    note
                }
            }
        };
        let next_phase = phase_of(machine.state());
        if next_phase != phase {
            phase = next_phase;
            live.level = 0.0;
            feedback.show(phase);
        }
        let next = Status {
            state: machine.state(),
            note: note.unwrap_or_else(|| status.note.clone()),
            models,
            trigger_mode: machine.trigger_mode(),
            trigger_down,
            permission_pane,
        };
        if next != status {
            status = next;
            let line = status.log_line();
            if line != logged {
                log::line(&line);
                logged = line;
            }
            show(&status);
        }
    }
}

/// Sends `alert` to the user and remembers its permission pane for the menu.
fn raise(feedback: &mut impl Feedback, permission_pane: &mut Option<Pane>, alert: Alert) {
    if alert.pane.is_some() {
        *permission_pane = alert.pane;
    }
    feedback.alert(alert);
}

/// The V1 alert an action carries, if any: a watchdog stop (the Tick that
/// ended the recording), or a dictation that ended while the models were
/// still loading (V1's `_on_recording_stop`).
fn alert_for(action: &Action, is_tick: bool, models: &ModelState) -> Option<Alert> {
    if *action != Action::StopCaptureAndTranscribe {
        return None;
    }
    if is_tick {
        return Some(Alert::dictation_stopped(&i18n::fill(
            Text::AlertDictationStoppedMessage,
            &[("minutes", &(RECORDING_LIMIT.as_secs() / 60).to_string())],
        )));
    }
    (*models == ModelState::Loading).then(Alert::model_still_loading)
}

/// The alert an insertion failure is, if it is one: macOS refused the
/// keystrokes (V1's « Can't type into apps »), or a Linux desktop that lets no
/// program type, with the text on the clipboard or, at worst, nowhere.
pub fn insertion_alert(error: &InsertError) -> Option<Alert> {
    match error {
        InsertError::AccessibilityRefused(message) => Some(Alert::cannot_type(message)),
        InsertError::OnClipboard(message) => Some(Alert::text_copied(message)),
        InsertError::CannotType(message) => Some(Alert::not_inserted(message)),
        InsertError::Other(_) => None,
    }
}

/// `Some(new note)` when the event changes what the menu should say beyond the state.
fn note_for(event: &Event) -> Option<Option<String>> {
    match event {
        Event::TriggerDown(_) => Some(None),
        Event::TranscriptionFailed => Some(Some(tr(Text::NoteTranscriptionFailed).into())),
        _ => None,
    }
}

/// Why a recording ended, for the log: every stop and every discard names its
/// cause, so a dictation that « stopped by itself » can be traced to a press, the
/// socket or the watchdog. `None` when `action` does not end a recording.
fn stop_reason(event: &Event, source: Source, action: &Action) -> Option<&'static str> {
    let is_discard = match action {
        Action::StopCaptureAndTranscribe => false,
        Action::DiscardCapture => true,
        _ => return None,
    };
    Some(match (event, source) {
        (Event::Tick(_), _) => "recording limit reached",
        (Event::OtherKeyDown, _) => "another key pressed with the trigger",
        (Event::TriggerDown(_) | Event::TriggerUp(_), Source::Socket) if is_discard => {
            "control socket, shorter than the minimum hold"
        }
        (Event::TriggerDown(_) | Event::TriggerUp(_), Source::Socket) => "control socket",
        (Event::TriggerUp(_), Source::Fn) if is_discard => "trigger released too soon",
        (Event::TriggerDown(_), Source::Fn) => "trigger pressed",
        (Event::TriggerUp(_), Source::Fn) => "trigger released",
        _ => "other",
    })
}

/// The controller's side of a recording: the microphone and the audio it hands,
/// beat by beat, to the worker's streamer (which captions every dictation).
struct Recorder<C: Capture> {
    capture: C,
    is_recording: bool,
    /// What started the current recording, for the journal.
    trigger: Source,
    is_typing_while_speaking: bool,
    /// "Copy to clipboard" off.
    is_typed: bool,
    /// "Clean up the text" on.
    is_cleaning: bool,
    dictionary: Dictionary,
}

impl<C: Capture> Recorder<C> {
    /// Runs `action`; `state` is the machine's state right after deciding it.
    fn perform(&mut self, action: Action, state: State, jobs: &Sender<Job>) -> Result<(), String> {
        match action {
            Action::StartCapture => {
                self.is_recording = false;
                self.capture.start().map_err(|error| {
                    i18n::fill(Text::NoteMicrophoneFailed, &[("error", &error.to_string())])
                })?;
                // Every dictation is captioned; only one in toggle mode with the
                // setting on is also typed live. Decided once, at the start, as
                // typing or pasting is: a setting flipped mid-dictation must not
                // leave half of it typed live and the rest at the stop. Hold mode
                // never types live: the trigger is held down meanwhile.
                let is_toggle = matches!(
                    state,
                    State::Recording {
                        mode: Mode::Toggle,
                        ..
                    }
                );
                self.is_recording = true;
                let _ = jobs.send(Job::StartStream {
                    types_live: is_toggle && self.is_typing_while_speaking,
                    is_typed: self.is_typed,
                    is_cleaning: self.is_cleaning,
                    dictionary: self.dictionary.clone(),
                });
                Ok(())
            }
            Action::StopCaptureAndTranscribe => {
                let released_at = Instant::now();
                let rest = self.capture.stop();
                let delivery = match state {
                    State::Transcribing { delivery } => delivery,
                    _ => Delivery::Paste,
                };
                let dictation = Dictation {
                    samples: rest,
                    device: self.capture.device_name(),
                    remedy: self.capture.remedy(),
                    released_at,
                    trigger: self.trigger,
                };
                self.is_recording = false;
                let _ = jobs.send(Job::FinishStream {
                    dictation,
                    delivery,
                });
                Ok(())
            }
            Action::DiscardCapture => {
                self.capture.stop();
                if std::mem::take(&mut self.is_recording) {
                    let _ = jobs.send(Job::DiscardStream);
                }
                Ok(())
            }
            Action::Insert { text, delivery } => {
                let _ = jobs.send(Job::Insert { text, delivery });
                Ok(())
            }
        }
    }

    /// While recording: drains the microphone and queues the audio for the
    /// worker's streamer.
    fn send_audio(&mut self, jobs: &Sender<Job>) {
        if !self.is_recording {
            return;
        }
        let samples = self.capture.take_recorded();
        if !samples.is_empty() {
            let _ = jobs.send(Job::StreamAudio(samples));
        }
    }
}

/// What the worker keeps of a transcribed dictation until its text is delivered.
struct Pending {
    duration_s: f32,
    released_at: Instant,
    trigger: Source,
    engine: Option<&'static str>,
    length: usize,
    /// What follows the text could not be transcribed.
    is_end_missing: bool,
    /// The stop's steps before the typing, for [`stop_line`].
    steps: StopSteps,
}

/// Where the time between the stop and the text goes (issue #76): the stop
/// waiting for the worker (a pass, or its typing, still running), then the
/// last transcription. The typing is timed at the insertion.
#[derive(Clone, Copy, Default)]
struct StopSteps {
    waited_s: f32,
    transcribed_s: f32,
}

/// The log line of a stop: times and a count only, never any dictated text.
fn stop_line(steps: StopSteps, typed_chars: usize, typed_s: f32, total_s: f32) -> String {
    format!(
        "stop: waited={:.2}s transcribed={:.2}s typed={typed_chars} chars in {typed_s:.2}s total={total_s:.2}s",
        steps.waited_s, steps.transcribed_s,
    )
}

fn spawn_worker<I: Inserter + 'static>(
    load_pipeline: impl FnOnce() -> Result<Pipeline, whispy_core::Error> + Send + 'static,
    mut inserter: I,
    lost_clips: LostClips,
    journal: Journal,
    controller: Sender<Input>,
) -> (Sender<Job>, JoinHandle<()>) {
    let (jobs, receiver) = mpsc::channel::<Job>();
    let worker_thread = thread::Builder::new()
        .name("whispy2-worker".into())
        .spawn(move || {
            if let Some(directory) = &lost_clips.directory {
                crate::lost::tidy(directory, now_ms());
            }
            let mut pipeline = match load_pipeline() {
                Ok(pipeline) => {
                    let _ = controller.send(Input::ModelsLoaded(Ok(())));
                    Some(pipeline)
                }
                Err(error) => {
                    log::line(&format!("models failed: {error}"));
                    let _ = controller.send(Input::ModelsLoaded(Err(i18n::fill(
                        Text::NoteModelsFailed,
                        &[("error", &i18n::core_error(&error))],
                    ))));
                    None
                }
            };
            // One dictation at a time: a Transcribe with text is always followed by its Insert.
            let mut pending: Option<Pending> = None;
            // The dictation being heard, from its first audio to its stop.
            let mut live = LiveDictation::default();
            // A job met while draining the audio queue: handled before blocking again.
            let mut held: Option<Job> = None;
            loop {
                let job = match held.take() {
                    Some(job) => job,
                    None => match receiver.recv() {
                        Ok(job) => job,
                        Err(_) => break,
                    },
                };
                let mut steps = StopSteps::default();
                let (done, dictation, duration_s) = match job {
                    Job::StartStream {
                        types_live,
                        is_typed,
                        is_cleaning,
                        dictionary,
                    } => {
                        inserter.set_typed(is_typed);
                        if let Some(pipeline) = pipeline.as_mut() {
                            pipeline.set_cleaning(is_cleaning);
                            pipeline.set_dictionary(dictionary.clone());
                        }
                        live = LiveDictation::started(types_live, is_cleaning, dictionary);
                        continue;
                    }
                    Job::StreamAudio(samples) => {
                        live.push(&samples);
                        // Whatever is queued already: more audio joins this one,
                        // anything else (the stop) is not kept waiting behind a pass.
                        while held.is_none() {
                            match receiver.try_recv() {
                                Ok(Job::StreamAudio(more)) => live.push(&more),
                                Ok(other) => held = Some(other),
                                Err(_) => break,
                            }
                        }
                        if held.is_none() && live.is_pass_due() {
                            let (failure, caption) = live.pass(pipeline.as_mut(), &mut inserter);
                            if let Some(error) = failure {
                                let _ = controller.send(insertion_input(error));
                            }
                            if let Some(caption) = caption {
                                let _ = controller.send(Input::Caption(caption));
                            }
                        }
                        continue;
                    }
                    Job::DiscardStream => {
                        live = LiveDictation::default();
                        inserter.settle();
                        continue;
                    }
                    Job::FinishStream {
                        mut dictation,
                        delivery,
                    } => {
                        steps.waited_s = dictation.released_at.elapsed().as_secs_f32();
                        let transcribing = Instant::now();
                        let finished = std::mem::take(&mut live);
                        let duration_s =
                            finished.seconds + dictation.samples.len() as f32 / SAMPLE_RATE;
                        let done = if finished.types_live {
                            finished.finish(pipeline.as_mut(), &dictation, delivery, &lost_clips)
                        } else {
                            // Nothing was typed: the whole recording is one block.
                            let mut whole = finished.heard;
                            whole.append(&mut dictation.samples);
                            dictation.samples = whole;
                            transcribe(pipeline.as_mut(), &dictation, &lost_clips)
                        };
                        steps.transcribed_s = transcribing.elapsed().as_secs_f32();
                        (done, dictation, duration_s)
                    }
                    Job::Insert { text, delivery } => {
                        let typing = Instant::now();
                        let delivered = inserter.deliver(&text, delivery);
                        let typed_s = typing.elapsed().as_secs_f32();
                        let outcome = match (&delivered, delivery) {
                            (Err(InsertError::OnClipboard(_)), _) => Outcome::Clipboard,
                            (Err(_), _) => Outcome::Failed,
                            (Ok(()), Delivery::Paste) => Outcome::Sent,
                            (Ok(()), Delivery::Clipboard) => Outcome::Clipboard,
                        };
                        if let Err(error) = delivered {
                            log::line(&format!("insertion failed: {error}"));
                            let _ = controller.send(insertion_input(error));
                        }
                        if let Some(done) = pending.take() {
                            // After the insertion's own alert (the text is on
                            // the clipboard), which would replace this note. A
                            // text inserted nowhere is the worse news: it stays.
                            if done.is_end_missing && outcome != Outcome::Failed {
                                let note = tr(Text::NoteEndNotTranscribed).to_string();
                                let _ = controller.send(Input::Note(note));
                            }
                            log::line(&stop_line(
                                done.steps,
                                text.chars().count(),
                                typed_s,
                                done.released_at.elapsed().as_secs_f32(),
                            ));
                            journal.record(&Entry {
                                time: log::unix_now(),
                                duration_s: done.duration_s,
                                latency_s: done.released_at.elapsed().as_secs_f32(),
                                trigger: done.trigger,
                                outcome,
                                engine: done.engine.map(str::to_string),
                                length: done.length,
                            });
                        }
                        inserter.settle();
                        // After Quit nobody listens; keep draining until the queue closes.
                        let _ = controller.send(Input::Event(Event::Inserted, Source::Fn));
                        continue;
                    }
                };
                if let Some(note) = done.alert {
                    let _ = controller.send(Input::Alert(Alert::microphone_heard_nothing(&note)));
                }
                if !done.whole.trim().is_empty() {
                    let _ = controller.send(Input::Dictated(done.whole.clone()));
                }
                if matches!(&done.event, Event::Transcribed(text) if !text.trim().is_empty()) {
                    pending = Some(Pending {
                        duration_s,
                        released_at: dictation.released_at,
                        trigger: dictation.trigger,
                        engine: done.engine,
                        length: done.length,
                        is_end_missing: done.is_end_missing,
                        steps,
                    });
                } else {
                    // Nothing more to insert: the passages typed live were the last.
                    inserter.settle();
                    log::line(&stop_line(
                        steps,
                        0,
                        0.0,
                        dictation.released_at.elapsed().as_secs_f32(),
                    ));
                    journal.record(&Entry {
                        time: log::unix_now(),
                        duration_s,
                        latency_s: dictation.released_at.elapsed().as_secs_f32(),
                        trigger: dictation.trigger,
                        outcome: done.outcome,
                        engine: done.engine.map(str::to_string),
                        length: done.length,
                    });
                }
                let _ = controller.send(Input::Event(done.event, Source::Fn));
            }
        })
        .expect("the worker thread could not be started");
    (jobs, worker_thread)
}

const SAMPLE_RATE: f32 = 16_000.0;

/// A recording at least this long should not be silent (V1's `MIN_SECONDS`
/// for its deaf-take check): shorter ones are taps and accidental presses.
pub const HEARD_NOTHING_MIN_SECONDS: f32 = 0.5;
/// V1's noise floor, on V1's scale: a capture block's RMS times ten
/// (`NOISE_FLOOR_PEAK_LEVEL` in `src/whispy/core/audio.py`), not a sample peak.
/// V1 measured deaf takes between 0.008 and 0.055 and speech from 0.2 up, and
/// raised the line from 0.05 to 0.1 after a 72 s deaf take at 0.055. Read as a
/// sample peak, 0.1 called quiet but real speech silence (2026-11-04).
pub const NOISE_FLOOR: f32 = 0.1;
/// V1's level is a block RMS times this.
const LEVEL_SCALE: f32 = 10.0;
/// The window the level is measured on: 30 ms, no longer than V1's capture
/// blocks, so a short word reads at least as loud as it did in V1.
const LEVEL_WINDOW: usize = 480;

/// What an insertion failure tells the controller: V1's alert when it is one, else a note.
fn insertion_input(error: InsertError) -> Input {
    match insertion_alert(&error) {
        Some(alert) => Input::Alert(alert),
        None => Input::Note(error.message().to_string()),
    }
}

/// Whether the microphone delivered nothing usable: long enough to be a
/// dictation, yet no 30 ms window ever reached the noise floor.
pub fn is_deaf_take(samples: &[f32]) -> bool {
    is_deaf(samples.len() as f32 / SAMPLE_RATE, peak_level(samples))
}

fn is_deaf(seconds: f32, peak_level: f32) -> bool {
    seconds >= HEARD_NOTHING_MIN_SECONDS && peak_level < NOISE_FLOOR
}

/// The loudest 30 ms window, on V1's level scale.
fn peak_level(samples: &[f32]) -> f32 {
    samples
        .chunks(LEVEL_WINDOW)
        .map(|window| {
            let mean_square =
                window.iter().map(|sample| sample * sample).sum::<f32>() / window.len() as f32;
            mean_square.sqrt() * LEVEL_SCALE
        })
        .fold(0.0f32, f32::max)
}

pub fn heard_nothing_note(device: Option<&str>) -> String {
    match device {
        Some(name) => i18n::fill(Text::NoteHeardNothingOn, &[("device", name)]),
        None => tr(Text::NoteHeardNothing).into(),
    }
}

struct Transcribed {
    event: Event,
    /// The outcome when no text is delivered; a delivered text overrides it.
    outcome: Outcome,
    engine: Option<&'static str>,
    length: usize,
    /// The whole text of the dictation, typed while spoken or not; empty when none.
    whole: String,
    /// Set when the user should hear an alert and see this note.
    alert: Option<String>,
    /// The open audio could not be transcribed: the text stops before it.
    is_end_missing: bool,
}

impl Transcribed {
    fn without_text(event: Event, outcome: Outcome) -> Self {
        Transcribed {
            is_end_missing: event == Event::TranscriptionFailed,
            event,
            outcome,
            engine: None,
            length: 0,
            whole: String::new(),
            alert: None,
        }
    }
}

fn transcribe(
    pipeline: Option<&mut Pipeline>,
    dictation: &Dictation,
    lost_clips: &LostClips,
) -> Transcribed {
    // Before any engine: a deaf microphone is not lost speech, and running a
    // model on silence is the false-text risk the gates exist to avoid.
    if is_deaf_take(&dictation.samples) {
        return heard_nothing(dictation);
    }
    transcribe_samples(pipeline, &dictation.samples, lost_clips)
}

fn heard_nothing(dictation: &Dictation) -> Transcribed {
    let mut done =
        Transcribed::without_text(Event::Transcribed(String::new()), Outcome::HeardNothing);
    let remedy = dictation.remedy.clone();
    done.alert = Some(remedy.unwrap_or_else(|| heard_nothing_note(dictation.device.as_deref())));
    done
}

/// The engines on `samples`, with no deaf-take check; a lost text keeps its clip.
/// The stop of a dictation typed while spoken: the streamer hears its open
/// audio once more, in context, and the text comes back already joined to
/// what was typed. A lost text keeps its clip, as [`transcribe_samples`] does.
fn finish_stream(
    pipeline: Option<&mut Pipeline>,
    streamer: Streamer,
    lost_clips: &LostClips,
) -> Transcribed {
    let Some(pipeline) = pipeline else {
        let rest = streamer.rest().to_vec();
        let held = streamer.flush();
        if held.is_empty() {
            return transcribe_samples(None, &rest, lost_clips);
        }
        keep_lost_clip(&rest, lost_clips);
        return Transcribed {
            is_end_missing: true,
            ..held_number(held)
        };
    };
    let rest = streamer.rest().to_vec();
    match streamer.finish(pipeline) {
        Ok(finish) => {
            let outcome = match (&finish.lost, finish.typed.trim().is_empty()) {
                (Some(clip), _) => {
                    keep_lost_clip(clip, lost_clips);
                    Outcome::Lost
                }
                (None, true) => Outcome::Empty,
                (None, false) => Outcome::Sent,
            };
            Transcribed {
                length: finish.typed.chars().count(),
                engine: finish.engine,
                whole: finish.typed.clone(),
                event: Event::Transcribed(finish.typed),
                outcome,
                alert: None,
                is_end_missing: finish.has_failed,
            }
        }
        Err(error) => {
            log::line(&format!("transcription failed: {error}"));
            keep_lost_clip(&rest, lost_clips);
            Transcribed::without_text(Event::TranscriptionFailed, Outcome::Failed)
        }
    }
}

/// The stop's outcome when only the text a number was held back with is left.
fn held_number(text: String) -> Transcribed {
    if text.trim().is_empty() {
        return Transcribed::without_text(Event::Transcribed(String::new()), Outcome::Empty);
    }
    Transcribed {
        length: text.chars().count(),
        engine: None,
        whole: text.clone(),
        event: Event::Transcribed(text),
        outcome: Outcome::Sent,
        alert: None,
        is_end_missing: false,
    }
}

fn transcribe_samples(
    pipeline: Option<&mut Pipeline>,
    samples: &[f32],
    lost_clips: &LostClips,
) -> Transcribed {
    let Some(pipeline) = pipeline else {
        keep_lost_clip(samples, lost_clips);
        return Transcribed::without_text(Event::TranscriptionFailed, Outcome::Failed);
    };
    match pipeline.transcribe(samples) {
        Ok(transcript) => {
            // Empty text over audio the gates call speech is lost speech: keep
            // it. An engine heard words: they were only hesitations, dropped.
            let is_unheard = transcript.engine.is_none() && transcript.text.is_empty();
            let outcome = if is_unheard && Strategy::Gated.prepare(samples).is_some() {
                keep_lost_clip(samples, lost_clips);
                Outcome::Lost
            } else if transcript.text.trim().is_empty() {
                Outcome::Empty
            } else {
                Outcome::Sent
            };
            Transcribed {
                length: transcript.text.chars().count(),
                engine: transcript.engine,
                whole: transcript.text.clone(),
                event: Event::Transcribed(transcript.text),
                outcome,
                alert: None,
                is_end_missing: false,
            }
        }
        Err(error) => {
            log::line(&format!("transcription failed: {error}"));
            keep_lost_clip(samples, lost_clips);
            Transcribed::without_text(Event::TranscriptionFailed, Outcome::Failed)
        }
    }
}

/// How much of the typed text the pill shows (about one line of it).
const CAPTION_COMMITTED_CHARS: usize = 120;

/// The end of `text`, about `max_chars` long, cut on a char boundary and, when
/// it can be, on a word boundary.
fn caption_tail(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_string();
    }
    let start = text
        .char_indices()
        .nth(count - max_chars)
        .map_or(0, |(index, _)| index);
    let tail = &text[start..];
    let cut_mid_word = text[..start]
        .chars()
        .next_back()
        .is_some_and(|before| !before.is_whitespace())
        && tail
            .chars()
            .next()
            .is_some_and(|first| !first.is_whitespace());
    if cut_mid_word {
        if let Some(space) = tail.find(char::is_whitespace) {
            return tail[space..].trim_start().to_string();
        }
    }
    tail.trim_start().to_string()
}

/// The log line of one rolling pass: counts and times only, never any dictated text.
fn pass_line(stats: &PassStats, types_live: bool) -> String {
    format!(
        "stream pass: live={} window={:.1}s took={:.2}s words={} stable={} committed={} waited={:.1}s forced={}",
        if types_live { "yes" } else { "no" },
        stats.window_s,
        stats.took_s,
        stats.words,
        stats.stable,
        stats.committed_words,
        stats.waited_s,
        if stats.forced { "yes" } else { "no" },
    )
}

/// A dictation being heard, between its first audio and its stop. Lives on the
/// worker thread only: the [`Streamer`] is not `Send`.
#[derive(Default)]
struct LiveDictation {
    /// None until the dictation starts.
    streamer: Option<Streamer>,
    /// Whether the passes' text is typed as it is spoken; otherwise the passes
    /// only feed the caption and the stop transcribes `heard` as one block.
    types_live: bool,
    /// Every sample pushed, kept only when not typing live.
    heard: Vec<f32>,
    /// The text handed to the inserter so far (the text of a pass whose
    /// insertion failed included).
    typed: String,
    /// The audio so far, for the journal and the deaf-take check.
    seconds: f32,
    peak_level: f32,
    engine: Option<&'static str>,
    has_insertion_failed: bool,
    /// This desktop lets no program type: the passes stop trying, and the stop
    /// puts the whole text on the clipboard.
    is_on_clipboard: bool,
    /// The last caption sent to the controller: an unchanged one is not sent again.
    last_caption: Caption,
}

impl LiveDictation {
    fn started(types_live: bool, is_cleaning: bool, dictionary: Dictionary) -> Self {
        LiveDictation {
            streamer: Some(Streamer::new().cleaning(is_cleaning).correcting(dictionary)),
            types_live,
            ..LiveDictation::default()
        }
    }

    fn push(&mut self, samples: &[f32]) {
        self.seconds += samples.len() as f32 / SAMPLE_RATE;
        self.peak_level = self.peak_level.max(peak_level(samples));
        if !self.types_live {
            self.heard.extend_from_slice(samples);
        }
        if let Some(streamer) = self.streamer.as_mut() {
            streamer.push(samples);
        }
    }

    fn is_pass_due(&self) -> bool {
        self.streamer.as_ref().is_some_and(Streamer::is_pass_due)
    }

    /// One rolling pass: types what it committed after the text before it.
    /// Returns the insertion error the user must hear about (the first of the
    /// dictation only) and the caption to show, when it changed. Skipped while
    /// the models are not loaded.
    fn pass(
        &mut self,
        pipeline: Option<&mut Pipeline>,
        inserter: &mut impl Inserter,
    ) -> (Option<InsertError>, Option<Caption>) {
        let (Some(streamer), Some(pipeline)) = (self.streamer.as_mut(), pipeline) else {
            return (None, None);
        };
        let update = match streamer.pass(pipeline) {
            Ok(update) => update,
            Err(error) => {
                log::line(&format!("stream pass failed: {error}"));
                return (None, None);
            }
        };
        log::line(&pass_line(&update.stats, self.types_live));
        let mut failure = None;
        if self.types_live && !update.typed.is_empty() {
            self.typed.push_str(&update.typed);
            self.engine = self.engine.or(Some(pipeline.primary_name()));
        }
        if self.types_live && !update.typed.is_empty() && !self.is_on_clipboard {
            let typing = Instant::now();
            let delivered = inserter.deliver(&update.typed, Delivery::Paste);
            log::line(&format!(
                "stream typed: {} chars in {:.2}s",
                update.typed.chars().count(),
                typing.elapsed().as_secs_f32()
            ));
            if let Err(error) = delivered {
                log::line(&format!("insertion of a passage failed: {error}"));
                // No passage can be typed on this desktop: the stop copies the
                // whole text and says so, once. Copying each passage would only
                // replace the clipboard under the user's hands.
                self.is_on_clipboard = matches!(error, InsertError::OnClipboard(_));
                if !self.has_insertion_failed && !self.is_on_clipboard {
                    failure = Some(error);
                }
                self.has_insertion_failed = true;
            }
        }
        let caption = Caption {
            committed: caption_tail(streamer.committed(), CAPTION_COMMITTED_CHARS),
            provisional: update.provisional,
        };
        let changed = caption != self.last_caption;
        if changed {
            self.last_caption = caption.clone();
        }
        (failure, changed.then_some(caption))
    }

    /// The stop. The audio the passes left open goes through the full pipeline.
    /// The event carries what the machine inserts: that last text; the whole
    /// dictation when it goes to the clipboard (the watchdog), or when a passage
    /// could not be typed, so nothing is lost (some text may then appear twice).
    fn finish(
        mut self,
        pipeline: Option<&mut Pipeline>,
        dictation: &Dictation,
        delivery: Delivery,
        lost_clips: &LostClips,
    ) -> Transcribed {
        let tail = &dictation.samples;
        self.push(tail);
        if is_deaf(self.seconds, self.peak_level) {
            return heard_nothing(dictation);
        }
        // The open audio is always heard again, however quiet (#83): the end
        // of a sentence is often said under the noise floor the whole
        // dictation is checked against, and a level check on it alone dropped
        // the last words. Silence types nothing: it is heard in context only
        // when the voice detector hears speech in it, and the default
        // pipeline's gates drop it ([`Streamer::finish`]).
        let streamer = self.streamer.take().unwrap_or_default();
        let done = finish_stream(pipeline, streamer, lost_clips);
        let last = match done.event {
            Event::Transcribed(last) => last,
            // The text no passage could type is not lost with the engine.
            _ if self.has_insertion_failed => String::new(),
            _ => return done,
        };
        let whole = format!("{}{last}", self.typed);
        let outcome = match (self.typed.is_empty(), self.has_insertion_failed) {
            (true, _) => done.outcome,
            (false, true) => Outcome::Failed,
            (false, false) => Outcome::Sent,
        };
        let text = if delivery == Delivery::Clipboard || self.has_insertion_failed {
            whole.clone()
        } else {
            last
        };
        Transcribed {
            event: Event::Transcribed(text),
            outcome,
            engine: self.engine.or(done.engine),
            length: whole.chars().count(),
            whole,
            alert: None,
            // Noted only when the stop puts back a refused passage.
            is_end_missing: self.has_insertion_failed && done.is_end_missing,
        }
    }
}

fn keep_lost_clip(samples: &[f32], lost_clips: &LostClips) {
    let Some(directory) = &lost_clips.directory else {
        return;
    };
    if samples.is_empty() {
        return;
    }
    if let Err(error) = crate::lost::keep(directory, samples, now_ms()) {
        log::line(&format!(
            "could not keep the lost clip in {}: {error}",
            directory.display()
        ));
    }
}

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::log::testing::temp_dir;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::Mutex;
    use std::time::Duration;
    use whispy_core::Transcriber;

    struct Echo;
    impl Transcriber for Echo {
        fn name(&self) -> &'static str {
            "echo"
        }
        fn transcribe(&mut self, samples: &[f32]) -> Result<String, whispy_core::Error> {
            Ok(format!("{} samples", samples.len()))
        }
    }

    /// Counts its calls and says a fixed text.
    struct Counting(Arc<AtomicUsize>, &'static str);
    impl Transcriber for Counting {
        fn name(&self) -> &'static str {
            "counting"
        }
        fn transcribe(&mut self, _samples: &[f32]) -> Result<String, whispy_core::Error> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(self.1.to_string())
        }
    }

    struct Clip(Vec<f32>);
    impl Capture for Clip {
        fn start(&mut self) -> Result<(), String> {
            Ok(())
        }
        fn stop(&mut self) -> Vec<f32> {
            self.0.clone()
        }
        fn device_name(&self) -> Option<String> {
            Some("MacBook Pro Microphone".into())
        }
    }

    /// One second of a tone that peaks at `peak`.
    fn tone(seconds: f32, peak: f32) -> Vec<f32> {
        (0..(seconds * 16_000.0) as usize)
            .map(|index| if index % 2 == 0 { peak } else { -peak })
            .collect()
    }

    struct Recorder(Sender<(String, Delivery)>);
    impl Inserter for Recorder {
        fn deliver(&mut self, text: &str, delivery: Delivery) -> Result<(), InsertError> {
            let _ = self.0.send((text.to_string(), delivery));
            Ok(())
        }
    }

    #[derive(Debug, Clone, PartialEq)]
    enum Cue {
        Show(Phase),
        Alert(Alert),
        Caption(Caption),
    }

    /// Records what the user would see and hear.
    struct Cues(Arc<Mutex<Vec<Cue>>>);
    impl Feedback for Cues {
        fn show(&mut self, phase: Phase) {
            self.0.lock().unwrap().push(Cue::Show(phase));
        }
        fn level(&mut self, _level: f32) {}
        fn alert(&mut self, alert: Alert) {
            self.0.lock().unwrap().push(Cue::Alert(alert));
        }
        fn caption(&mut self, caption: &Caption) {
            self.0.lock().unwrap().push(Cue::Caption(caption.clone()));
        }
    }

    fn no_journal() -> Journal {
        Journal { directory: None }
    }

    fn pipeline(transcriber: impl Transcriber + 'static) -> Result<Pipeline, whispy_core::Error> {
        Ok(Pipeline::new(Box::new(transcriber), None, Strategy::Raw))
    }

    fn wait_for(what: &str, condition: impl Fn() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !condition() {
            assert!(Instant::now() < deadline, "{what}");
            thread::sleep(Duration::from_millis(5));
        }
    }

    /// Holds Fn for `seconds` of fake time and waits for the machine to finish.
    fn dictate(controller: &Controller, seconds: u64) {
        let start = Instant::now();
        controller.send(Event::TriggerDown(start));
        controller.send(Event::TriggerUp(start + Duration::from_secs(seconds)));
    }

    fn journal_lines(directory: &std::path::Path) -> Vec<String> {
        std::fs::read_to_string(directory.join(crate::journal::FILE_NAME))
            .unwrap_or_default()
            .lines()
            .map(str::to_string)
            .collect()
    }

    #[test]
    fn a_held_dictation_reaches_the_inserter_and_the_menu_returns_to_idle() {
        let (delivered, inserted) = mpsc::channel();
        let statuses = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&statuses);
        let controller = Controller::start(
            || Clip(tone(1.0, 0.5)),
            || pipeline(Echo),
            Recorder(delivered),
            LostClips { directory: None },
            no_journal(),
            crate::feedback::NoFeedback,
            move |status: &Status| seen.lock().unwrap().push(status.state),
        );
        dictate(&controller, 1);
        let (text, delivery) = inserted.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(text, "16000 samples");
        assert_eq!(delivery, Delivery::Paste);
        // The worker reports the insertion after delivering it: wait for idle.
        wait_for("never back to idle", || {
            statuses.lock().unwrap().last() == Some(&State::Idle)
        });
        controller.stop();
        assert!(statuses.lock().unwrap().contains(&State::Inserting));
    }

    #[test]
    fn a_problem_reported_while_loading_outlives_the_load() {
        let (delivered, _inserted) = mpsc::channel();
        let (statuses, shown) = mpsc::channel();
        let (release_loading, loading_released) = mpsc::channel::<()>();
        let controller = Controller::start(
            || Clip(Vec::new()),
            move || {
                let _ = loading_released.recv();
                pipeline(Echo)
            },
            Recorder(delivered),
            LostClips { directory: None },
            no_journal(),
            crate::feedback::NoFeedback,
            move |status: &Status| {
                let _ = statuses.send(status.clone());
            },
        );
        let problem = "Fn is not available".to_string();
        let _ = controller.inputs.send(Input::Note(problem.clone()));
        release_loading.send(()).unwrap();
        // The models-loaded report arrives right after; give it time to be handled.
        thread::sleep(Duration::from_millis(200));
        controller.stop();
        let last = shown.try_iter().last().unwrap();
        assert_eq!(last.note, Some(problem));
    }

    #[test]
    fn a_microphone_failure_is_shown_and_does_not_strand_the_machine() {
        struct Broken;
        impl Capture for Broken {
            fn start(&mut self) -> Result<(), String> {
                Err("no input device".into())
            }
            fn stop(&mut self) -> Vec<f32> {
                Vec::new()
            }
        }
        let (delivered, _inserted) = mpsc::channel();
        let (statuses, shown) = mpsc::channel();
        let controller = Controller::start(
            || Broken,
            || pipeline(Echo),
            Recorder(delivered),
            LostClips { directory: None },
            no_journal(),
            crate::feedback::NoFeedback,
            move |status: &Status| {
                let _ = statuses.send(status.clone());
            },
        );
        controller.send(Event::TriggerDown(Instant::now()));
        let failure = shown
            .iter()
            .find(|status: &Status| {
                status
                    .note
                    .as_deref()
                    .is_some_and(|note| note.contains("no input device"))
            })
            .unwrap();
        assert_eq!(failure.state, State::Idle);
        controller.stop();
    }

    #[test]
    fn a_three_second_deaf_take_is_reported_without_calling_an_engine() {
        let (delivered, inserted) = mpsc::channel();
        let calls = Arc::new(AtomicUsize::new(0));
        let engine_calls = Arc::clone(&calls);
        let lost = temp_dir("controller-deaf");
        let (statuses, shown) = mpsc::channel();
        let cues = Arc::new(Mutex::new(Vec::new()));
        let controller = Controller::start(
            || Clip(tone(3.0, 0.006)),
            move || pipeline(Counting(engine_calls, "hello")),
            Recorder(delivered),
            LostClips {
                directory: Some(lost.clone()),
            },
            no_journal(),
            Cues(Arc::clone(&cues)),
            move |status: &Status| {
                let _ = statuses.send(status.clone());
            },
        );
        dictate(&controller, 3);
        let reported = shown
            .iter()
            .find(|status: &Status| {
                status
                    .note
                    .as_deref()
                    .is_some_and(|n| n.contains("heard nothing"))
            })
            .unwrap();
        assert_eq!(
            reported.note.as_deref(),
            Some("Microphone heard nothing (MacBook Pro Microphone)")
        );
        controller.stop();
        assert_eq!(calls.load(Ordering::SeqCst), 0, "no engine call");
        assert!(inserted.try_recv().is_err(), "nothing inserted");
        assert_eq!(std::fs::read_dir(&lost).unwrap().count(), 0, "no lost clip");
        // The panel went up and down, and the alert sounded.
        let cues = cues.lock().unwrap();
        assert!(cues.contains(&Cue::Alert(Alert::microphone_heard_nothing(
            "Microphone heard nothing (MacBook Pro Microphone)"
        ))));
    }

    /// Says the same timed words whatever it hears; no plain text.
    struct Words(Vec<whispy_core::Word>);
    impl Transcriber for Words {
        fn name(&self) -> &'static str {
            "words"
        }
        fn transcribe(&mut self, _: &[f32]) -> Result<String, whispy_core::Error> {
            Ok(String::new())
        }
        fn transcribe_timed(
            &mut self,
            _: &[f32],
        ) -> Result<Option<Vec<whispy_core::Word>>, whispy_core::Error> {
            Ok(Some(self.0.clone()))
        }
    }

    /// A dictation whose passes committed « Rappelle moi à quatorze heures »
    /// (the number held back), then went deaf.
    fn live_holding_a_number() -> (LiveDictation, Pipeline) {
        let word = |text: &str, start_s, end_s| whispy_core::Word {
            text: text.to_string(),
            start_s,
            end_s,
        };
        let words = vec![
            word("Rappelle", 0.2, 0.5),
            word("moi", 0.6, 0.9),
            word("à", 1.0, 1.2),
            word("quatorze", 1.3, 1.6),
            word("heures", 1.7, 2.1),
        ];
        let mut pipeline = pipeline(Words(words)).unwrap();
        let voiced: Vec<f32> = (0..(2.2 * 16_000.0) as usize)
            .map(|i| {
                let t = i as f32 / 16_000.0;
                (1..=10)
                    .map(|h| 0.03 * (2.0 * std::f32::consts::PI * 150.0 * h as f32 * t).sin())
                    .sum::<f32>()
            })
            .collect();
        let mut live = LiveDictation::started(true, true, Dictionary::default());
        let mut typed = String::new();
        for block in [voiced, tone(3.0, 0.006)] {
            live.push(&block);
            let streamer = live.streamer.as_mut().unwrap();
            if streamer.is_pass_due() {
                typed.push_str(&streamer.pass(&mut pipeline).unwrap().typed);
            }
        }
        assert_eq!(typed, "Rappelle moi à", "the number is held back");
        assert!(is_deaf_take(live.streamer.as_ref().unwrap().rest()));
        live.typed = typed;
        (live, pipeline)
    }

    fn a_stop() -> Dictation {
        Dictation {
            samples: Vec::new(),
            device: None,
            remedy: None,
            released_at: Instant::now(),
            trigger: Source::Fn,
        }
    }

    #[test]
    fn a_deaf_take_says_what_to_do_when_it_is_known() {
        let mut dictation = a_stop();
        dictation.samples = tone(3.0, 0.006);
        dictation.device = Some("default".into());
        assert_eq!(
            heard_nothing(&dictation).alert.as_deref(),
            Some("Microphone heard nothing (default)")
        );
        dictation.remedy = Some("Install the package pipewire-alsa.".into());
        assert_eq!(
            heard_nothing(&dictation).alert.as_deref(),
            Some("Install the package pipewire-alsa.")
        );
    }

    #[test]
    fn a_number_held_back_is_typed_when_the_stop_is_a_deaf_take() {
        let (live, mut pipeline) = live_holding_a_number();
        let lost = LostClips { directory: None };
        let done = live.finish(Some(&mut pipeline), &a_stop(), Delivery::Paste, &lost);
        assert_eq!(done.event, Event::Transcribed(" 14 heures".to_string()));
        assert_eq!(done.outcome, Outcome::Sent);
    }

    /// Syllables: 0.2 s of ten harmonics of 150 Hz (`amplitude` each), then
    /// 0.1 s of silence. The voice detector hears each onset whatever the level.
    fn syllables(seconds: f32, amplitude: f32) -> Vec<f32> {
        (0..(seconds * 16_000.0) as usize)
            .map(|i| {
                let t = i as f32 / 16_000.0;
                if t % 0.3 >= 0.2 {
                    return 0.0;
                }
                (1..=10)
                    .map(|h| amplitude * (2.0 * std::f32::consts::PI * 150.0 * h as f32 * t).sin())
                    .sum::<f32>()
            })
            .collect()
    }

    fn word(text: &str, start_s: f32, end_s: f32) -> whispy_core::Word {
        whispy_core::Word {
            text: text.to_string(),
            start_s,
            end_s,
        }
    }

    /// A dictation whose first pass typed « Je dicte une phrase et voici »
    /// and heard the next words, then `end`: the open audio the stop hears.
    /// The engine hears the same timed words whatever the window.
    fn live_typed_then(words: Vec<whispy_core::Word>, end: &[f32]) -> (LiveDictation, Pipeline) {
        let mut pipeline = pipeline(Words(words)).unwrap();
        let mut live = LiveDictation::started(true, true, Dictionary::default());
        live.push(&syllables(2.2, 0.03));
        live.push(end);
        let streamer = live.streamer.as_mut().unwrap();
        let update = streamer.pass(&mut pipeline).unwrap();
        assert_eq!(update.typed, "Je dicte une phrase et voici");
        live.typed = update.typed;
        (live, pipeline)
    }

    fn sentence_start() -> Vec<whispy_core::Word> {
        vec![
            word("Je", 0.2, 0.4),
            word("dicte", 0.5, 0.8),
            word("une", 0.9, 1.1),
            word("phrase", 1.2, 1.6),
            word("et", 1.7, 1.9),
            word("voici", 1.95, 2.1),
        ]
    }

    /// The end of a sentence said quieter than its start (#83): the pass
    /// types the start and hears the end, the stop comes before the end is
    /// typed. The user's speech peaks between 0.17 and 0.5 on the noise-floor
    /// scale, the end of a sentence below 0.1: a level check on the open
    /// audio alone called it silence and the stop typed nothing.
    #[test]
    fn the_quiet_end_of_a_sentence_is_typed_at_the_stop() {
        let quiet_end = syllables(1.8, 0.003);
        assert!(peak_level(&quiet_end) < NOISE_FLOOR, "under the floor");
        let mut words = sentence_start();
        words.extend([
            word("la", 2.4, 2.6),
            word("fin", 2.7, 3.0),
            word("ici.", 3.1, 3.6),
        ]);
        let (live, mut pipeline) = live_typed_then(words, &quiet_end);
        assert_eq!(
            live.streamer.as_ref().unwrap().rest().len(),
            (1.75 * 16_000.0) as usize,
            "the quiet end is open"
        );
        let lost = LostClips { directory: None };
        let done = live.finish(Some(&mut pipeline), &a_stop(), Delivery::Paste, &lost);
        assert_eq!(done.event, Event::Transcribed(" la fin ici.".to_string()));
    }

    /// A stop after silence types nothing, even when the engine, hearing the
    /// sentence before it, would go on with words the silence does not hold.
    #[test]
    fn a_stop_after_silence_types_no_invented_word() {
        let mut words = sentence_start();
        words.push(word("que", 3.2, 3.4));
        let (live, mut pipeline) = live_typed_then(words, &tone(1.8, 0.0005));
        let lost = LostClips { directory: None };
        let done = live.finish(Some(&mut pipeline), &a_stop(), Delivery::Paste, &lost);
        assert_eq!(done.event, Event::Transcribed(String::new()));
        assert_eq!(done.outcome, Outcome::Sent, "the typed text stands");
    }

    #[test]
    fn a_number_held_back_is_typed_when_no_engine_is_loaded_at_the_stop() {
        let (live, _) = live_holding_a_number();
        let lost = LostClips { directory: None };
        let done = live.finish(None, &a_stop(), Delivery::Paste, &lost);
        assert_eq!(done.event, Event::Transcribed(" 14 heures".to_string()));
    }

    #[test]
    fn a_short_silent_tap_is_not_a_deaf_take() {
        assert!(!is_deaf_take(&tone(0.3, 0.0)));
        assert!(!is_deaf_take(&tone(0.49, 0.0)));
        assert!(is_deaf_take(&tone(0.5, 0.0099)));
        assert!(!is_deaf_take(&tone(3.0, 0.01)));
        // Quiet real speech: sample peaks under 0.1, level well above the floor.
        assert!(!is_deaf_take(&tone(3.0, 0.05)));
        assert_eq!(heard_nothing_note(None), "Microphone heard nothing");
        // Through the controller: nothing is reported for 0.3 s of silence.
        let (delivered, _inserted) = mpsc::channel();
        let cues = Arc::new(Mutex::new(Vec::new()));
        let (statuses, shown) = mpsc::channel();
        let controller = Controller::start(
            || Clip(tone(0.3, 0.0)),
            || pipeline(Echo),
            Recorder(delivered),
            LostClips { directory: None },
            no_journal(),
            Cues(Arc::clone(&cues)),
            move |status: &Status| {
                let _ = statuses.send(status.clone());
            },
        );
        dictate(&controller, 1);
        controller.stop();
        // (The models may still be loading: that alert is not the deaf-take one.)
        assert!(!cues.lock().unwrap().iter().any(
            |cue| matches!(cue, Cue::Alert(alert) if alert.subtitle == "Microphone heard nothing")
        ));
        assert!(shown
            .try_iter()
            .all(|status| !status.note.unwrap_or_default().contains("heard nothing")));
    }

    #[test]
    fn the_pill_follows_the_recording_and_alerts_on_heard_nothing() {
        let (delivered, inserted) = mpsc::channel();
        let cues = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&cues);
        let controller = Controller::start(
            || Clip(tone(1.0, 0.5)),
            || pipeline(Echo),
            Recorder(delivered),
            LostClips { directory: None },
            no_journal(),
            Cues(seen),
            |_: &Status| {},
        );
        dictate(&controller, 1);
        inserted.recv_timeout(Duration::from_secs(5)).unwrap();
        wait_for("the pill never hid", || {
            cues.lock().unwrap().last() == Some(&Cue::Show(Phase::Hidden))
        });
        controller.stop();
        let shown: Vec<Cue> = cues
            .lock()
            .unwrap()
            .iter()
            .filter(|cue| matches!(cue, Cue::Show(_)))
            .cloned()
            .collect();
        assert_eq!(
            shown,
            vec![Cue::Show(Phase::Recording), Cue::Show(Phase::Hidden)]
        );

        let heard_cues = Arc::new(Mutex::new(Vec::new()));
        let (delivered, _inserted) = mpsc::channel();
        let controller = Controller::start(
            || Clip(tone(2.0, 0.001)),
            || pipeline(Echo),
            Recorder(delivered),
            LostClips { directory: None },
            no_journal(),
            Cues(Arc::clone(&heard_cues)),
            |_: &Status| {},
        );
        dictate(&controller, 2);
        wait_for("no alert", || {
            heard_cues
                .lock()
                .unwrap()
                .iter()
                .any(|cue| matches!(cue, Cue::Alert(_)))
        });
        controller.stop();
    }

    #[test]
    fn clean_up_applies_from_the_next_dictation() {
        let (delivered, inserted) = mpsc::channel();
        let controller = Controller::start(
            || Clip(tone(4.0, 0.5)),
            || {
                pipeline(Counting(
                    Arc::new(AtomicUsize::new(0)),
                    "Euh, on se voit mardi, non, mercredi.",
                ))
            },
            Recorder(delivered),
            LostClips { directory: None },
            no_journal(),
            crate::feedback::NoFeedback,
            |_: &Status| {},
        );
        // The next press counts once the machine is back at rest.
        let text = || {
            let text = inserted.recv_timeout(Duration::from_secs(5)).unwrap().0;
            wait_for("the machine at rest", || {
                let (reply, answer) = mpsc::channel();
                controller.inputs.send(Input::Query(reply)).unwrap();
                let status = answer.recv_timeout(Duration::from_secs(2)).unwrap();
                status.state == State::Idle
            });
            text
        };
        dictate(&controller, 4);
        assert_eq!(text(), "On se voit mercredi.");
        // Switched off while the next one is being spoken: that one keeps it.
        let start = Instant::now() + Duration::from_secs(10);
        controller.send(Event::TriggerDown(start));
        let off = Settings {
            clean_text: false,
            ..Settings::default()
        };
        controller.inputs.send(Input::Settings(off)).unwrap();
        controller.send(Event::TriggerUp(start + Duration::from_secs(4)));
        assert_eq!(text(), "On se voit mercredi.");
        let next = start + Duration::from_secs(10);
        controller.send(Event::TriggerDown(next));
        controller.send(Event::TriggerUp(next + Duration::from_secs(4)));
        assert_eq!(text(), "Euh, on se voit mardi, non, mercredi.");
        controller.stop();
    }

    #[test]
    fn a_correction_applies_from_the_next_dictation_and_until_it_is_removed() {
        let (delivered, inserted) = mpsc::channel();
        let controller = Controller::start(
            || Clip(tone(4.0, 0.5)),
            || {
                pipeline(Counting(
                    Arc::new(AtomicUsize::new(0)),
                    "Cloud code dans le cloud.",
                ))
            },
            Recorder(delivered),
            LostClips { directory: None },
            no_journal(),
            crate::feedback::NoFeedback,
            |_: &Status| {},
        );
        let text = || {
            let text = inserted.recv_timeout(Duration::from_secs(5)).unwrap().0;
            wait_for("the machine at rest", || {
                let (reply, answer) = mpsc::channel();
                controller.inputs.send(Input::Query(reply)).unwrap();
                let status = answer.recv_timeout(Duration::from_secs(2)).unwrap();
                status.state == State::Idle
            });
            text
        };
        dictate(&controller, 4);
        assert_eq!(text(), "Cloud code dans le cloud.");
        let mut dictionary = Dictionary::default();
        dictionary.add("cloud code", "Claude Code");
        controller
            .inputs
            .send(Input::Dictionary(dictionary))
            .unwrap();
        let start = Instant::now() + Duration::from_secs(10);
        controller.send(Event::TriggerDown(start));
        controller.send(Event::TriggerUp(start + Duration::from_secs(4)));
        assert_eq!(text(), "Claude Code dans le cloud.");
        controller
            .inputs
            .send(Input::Dictionary(Dictionary::default()))
            .unwrap();
        let next = start + Duration::from_secs(10);
        controller.send(Event::TriggerDown(next));
        controller.send(Event::TriggerUp(next + Duration::from_secs(4)));
        assert_eq!(text(), "Cloud code dans le cloud.");
        controller.stop();
    }

    #[test]
    fn a_dictation_of_hesitations_types_nothing_and_is_not_lost() {
        let directory = temp_dir("controller-hesitations");
        let done = transcribe_samples(
            Some(&mut pipeline(Counting(Arc::new(AtomicUsize::new(0)), "Euh, euh.")).unwrap()),
            &voiced(2.0),
            &LostClips {
                directory: Some(directory.clone()),
            },
        );
        assert!(matches!(done.outcome, Outcome::Empty));
        assert_eq!(done.event, Event::Transcribed(String::new()));
        assert!(!directory.exists() || std::fs::read_dir(&directory).unwrap().next().is_none());
    }

    #[test]
    fn a_sent_dictation_leaves_a_journal_line_without_its_text() {
        let (delivered, inserted) = mpsc::channel();
        let directory = temp_dir("controller-journal");
        let controller = Controller::start(
            || Clip(tone(4.0, 0.5)),
            || {
                pipeline(Counting(
                    Arc::new(AtomicUsize::new(0)),
                    "mot de passe secret",
                ))
            },
            Recorder(delivered),
            LostClips { directory: None },
            Journal {
                directory: Some(directory.clone()),
            },
            crate::feedback::NoFeedback,
            |_: &Status| {},
        );
        controller.send_from(Event::TriggerDown(Instant::now()), Source::Socket);
        controller.send_from(
            Event::TriggerUp(Instant::now() + Duration::from_secs(4)),
            Source::Socket,
        );
        inserted.recv_timeout(Duration::from_secs(5)).unwrap();
        wait_for("no journal line", || !journal_lines(&directory).is_empty());
        controller.stop();
        let lines = journal_lines(&directory);
        assert_eq!(lines.len(), 1, "{lines:?}");
        let line = &lines[0];
        assert!(line.contains("\"outcome\":\"sent\""), "{line}");
        assert!(line.contains("\"trigger\":\"socket\""), "{line}");
        assert!(
            line.contains("\"engine\":null") || line.contains("\"engine\":\""),
            "{line}"
        );
        assert!(line.contains("\"length\":19"), "{line}");
        assert!(line.contains("\"duration_s\":4.000"), "{line}");
        assert!(line.contains("\"latency_s\":"), "{line}");
        assert!(!line.contains("secret"), "the text must never be journaled");
    }

    #[test]
    fn an_unwritable_journal_does_not_stop_the_delivery() {
        let (delivered, inserted) = mpsc::channel();
        let blocker = temp_dir("controller-blocked").join("file");
        std::fs::write(&blocker, "").unwrap();
        let controller = Controller::start(
            || Clip(tone(1.0, 0.5)),
            || pipeline(Echo),
            Recorder(delivered),
            LostClips { directory: None },
            // The "directory" is a file: creating the journal fails.
            Journal {
                directory: Some(blocker.join("v2")),
            },
            crate::feedback::NoFeedback,
            |_: &Status| {},
        );
        dictate(&controller, 1);
        let (text, _) = inserted.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(text, "16000 samples");
        controller.stop();
    }

    #[test]
    fn a_heard_nothing_dictation_is_journaled_as_such() {
        let (delivered, _inserted) = mpsc::channel();
        let directory = temp_dir("controller-journal-deaf");
        let cues = Arc::new(Mutex::new(Vec::new()));
        let controller = Controller::start(
            || Clip(tone(3.0, 0.006)),
            || pipeline(Echo),
            Recorder(delivered),
            LostClips { directory: None },
            Journal {
                directory: Some(directory.clone()),
            },
            Cues(Arc::clone(&cues)),
            |_: &Status| {},
        );
        dictate(&controller, 3);
        wait_for("no journal line", || !journal_lines(&directory).is_empty());
        controller.stop();
        let lines = journal_lines(&directory);
        assert!(
            lines[0].contains("\"outcome\":\"heard_nothing\""),
            "{lines:?}"
        );
        assert!(lines[0].contains("\"engine\":null"));
        assert!(lines[0].contains("\"trigger\":\"fn\""));
    }

    #[test]
    fn a_status_query_answers_with_the_state_and_models() {
        let (delivered, _inserted) = mpsc::channel();
        let controller = Controller::start(
            || Clip(Vec::new()),
            || pipeline(Echo),
            Recorder(delivered),
            LostClips { directory: None },
            no_journal(),
            crate::feedback::NoFeedback,
            |_: &Status| {},
        );
        let asked = |controller: &Controller| {
            let (reply, answer) = mpsc::channel();
            controller.inputs.send(Input::Query(reply)).unwrap();
            answer.recv_timeout(Duration::from_secs(2)).unwrap()
        };
        wait_for("models never loaded", || asked(&controller).models_loaded());
        let status = asked(&controller);
        assert_eq!(status.state_name(), "idle");
        assert_eq!(status.last_problem(), None);
        controller.stop();
    }

    #[test]
    fn a_socket_start_then_stop_dictates() {
        use crate::control::{dispatch, Request};
        let (delivered, inserted) = mpsc::channel();
        let controller = Controller::start(
            || Clip(tone(2.0, 0.5)),
            || pipeline(Echo),
            Recorder(delivered),
            LostClips { directory: None },
            no_journal(),
            crate::feedback::NoFeedback,
            |_: &Status| {},
        );
        assert_eq!(
            dispatch(&controller.inputs, None, Request::Last),
            "{\"text\":null}"
        );
        // No level before a recording: the capture's sink is not heard at rest.
        controller.inputs.send(Input::Level(0.9)).unwrap();
        assert!(dispatch(&controller.inputs, None, Request::Status).ends_with("\"level\":0.000}"));
        assert_eq!(dispatch(&controller.inputs, None, Request::Start), "ok");
        // The pill's level is read on the socket while recording.
        controller.inputs.send(Input::Level(0.42)).unwrap();
        let recording = dispatch(&controller.inputs, None, Request::Status);
        assert!(recording.contains("\"state\":\"recording\""), "{recording}");
        assert!(recording.ends_with("\"level\":0.420}"), "{recording}");
        // Immediately: still a hold, not a tap.
        assert_eq!(dispatch(&controller.inputs, None, Request::Stop), "ok");
        let (text, _) = inserted.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(text, "32000 samples");
        wait_for("never idle", || {
            dispatch(&controller.inputs, None, Request::Status).contains("\"state\":\"idle\"")
        });
        // The level falls back once the recording ends; the text is kept in memory.
        assert!(dispatch(&controller.inputs, None, Request::Status).ends_with("\"level\":0.000}"));
        assert_eq!(
            dispatch(&controller.inputs, None, Request::Last),
            "{\"text\":\"32000 samples\"}"
        );
        assert!(
            dispatch(&controller.inputs, None, Request::Status).contains("\"models_loaded\":true")
        );
        // A stop while idle changes nothing.
        assert_eq!(dispatch(&controller.inputs, None, Request::Stop), "ok");
        let idle = dispatch(&controller.inputs, None, Request::Status);
        assert!(idle.contains("\"state\":\"idle\""), "{idle}");
        // Kept for the readers that still parse it; V2 never steps aside.
        assert!(idle.contains("\"yielded\":false"), "{idle}");
        controller.stop();
    }

    /// Runs `inputs` through a controller and returns the alerts raised and the last status.
    fn raised(inputs: Vec<Input>) -> (Vec<Alert>, Status) {
        let (delivered, _inserted) = mpsc::channel();
        let cues = Arc::new(Mutex::new(Vec::new()));
        let (statuses, shown) = mpsc::channel();
        let controller = Controller::start(
            || Clip(Vec::new()),
            || pipeline(Echo),
            Recorder(delivered),
            LostClips { directory: None },
            no_journal(),
            Cues(Arc::clone(&cues)),
            move |status: &Status| {
                let _ = statuses.send(status.clone());
            },
        );
        for input in inputs {
            controller.inputs.send(input).unwrap();
        }
        controller.stop();
        let alerts = cues
            .lock()
            .unwrap()
            .iter()
            .filter_map(|cue| match cue {
                Cue::Alert(alert) => Some(alert.clone()),
                Cue::Show(_) | Cue::Caption(_) => None,
            })
            .collect();
        (alerts, shown.try_iter().last().unwrap())
    }

    #[test]
    fn only_the_trigger_key_is_held_down_not_the_socket() {
        let now = Instant::now();
        let (_, held) = raised(vec![Input::Event(Event::TriggerDown(now), Source::Fn)]);
        assert!(held.trigger_down);
        let (_, released) = raised(vec![
            Input::Event(Event::TriggerDown(now), Source::Fn),
            Input::Event(Event::TriggerUp(now), Source::Fn),
        ]);
        assert!(!released.trigger_down);
        let (_, socket) = raised(vec![Input::Event(Event::TriggerDown(now), Source::Socket)]);
        assert!(!socket.trigger_down);
    }

    fn at_rest(models: ModelState) -> Status {
        Status {
            models,
            ..Status::starting(TriggerMode::Hold)
        }
    }

    #[test]
    fn the_activity_follows_v1s_precedence() {
        let now = Instant::now();
        let ready = at_rest(ModelState::Ready);
        let recording = Status {
            state: State::Recording {
                mode: Mode::Hold,
                pressed_at: now,
                started_at: now,
            },
            ..ready.clone()
        };
        assert_eq!(ready.activity(), Activity::Ready(TriggerMode::Hold));
        let held = Status {
            trigger_down: true,
            ..ready.clone()
        };
        assert_eq!(held.activity(), Activity::Listening);
        // Held while recording is "Recording", not "Listening".
        let held_recording = Status {
            trigger_down: true,
            ..recording.clone()
        };
        assert_eq!(held_recording.activity(), Activity::Recording(Mode::Hold));
        let transcribing = Status {
            state: State::Inserting,
            ..ready.clone()
        };
        assert_eq!(transcribing.activity().menu_text(), "Transcribing\u{2026}");
        assert_eq!(
            transcribing.activity().headline_in(Lang::En),
            "Inserting\u{2026}"
        );
        let loading = at_rest(ModelState::Loading);
        assert_eq!(loading.activity().menu_text(), "Loading model\u{2026}");
        assert_eq!(loading.line(), "Loading the models\u{2026}");
        let failed = at_rest(ModelState::Failed("offline".into()));
        assert_eq!(failed.activity().menu_text(), "\u{26a0} Model not loaded");
        // Listening beats loading.
        let held_loading = Status {
            trigger_down: true,
            ..loading.clone()
        };
        assert_eq!(held_loading.activity(), Activity::Listening);
        assert!(!ready.activity().is_busy() && !failed.activity().is_busy());
        assert!(held.activity().is_busy() && loading.activity().is_busy());
        assert!(transcribing.activity().is_busy());
    }

    #[test]
    fn the_models_still_read_loading_after_a_problem_or_a_press() {
        // The loading used to be a note: a problem reported meanwhile, or a
        // press (which clears the note), made the menu read « Model not loaded ».
        let problem = Status {
            note: Some("Input Monitoring is missing".into()),
            ..at_rest(ModelState::Loading)
        };
        assert_eq!(problem.activity(), Activity::LoadingModels);
        assert_eq!(problem.last_problem(), Some("Input Monitoring is missing"));
        assert_eq!(
            problem.log_line(),
            "Loading the models\u{2026} (Input Monitoring is missing)"
        );
        // The same through the controller, the load held back until it stops.
        let (delivered, _inserted) = mpsc::channel();
        let (statuses, shown) = mpsc::channel();
        let (_release_loading, loading_released) = mpsc::channel::<()>();
        let controller = Controller::start(
            || Clip(Vec::new()),
            move || {
                let _ = loading_released.recv();
                pipeline(Echo)
            },
            Recorder(delivered),
            LostClips { directory: None },
            no_journal(),
            crate::feedback::NoFeedback,
            move |status: &Status| {
                let _ = statuses.send(status.clone());
            },
        );
        let now = Instant::now();
        let _ = controller
            .inputs
            .send(Input::Note("Fn is not available".into()));
        controller.send(Event::TriggerDown(now));
        controller.send(Event::TriggerUp(now + Duration::from_millis(300)));
        let _ = controller
            .inputs
            .send(Input::Note("Fn is not available".into()));
        let (asked, answer) = mpsc::channel();
        let _ = controller.inputs.send(Input::Query(asked));
        let status = answer.recv().unwrap();
        assert_eq!(status.models, ModelState::Loading);
        assert_eq!(status.activity(), Activity::LoadingModels);
        let seen: Vec<Activity> = shown.try_iter().map(|status| status.activity()).collect();
        assert!(!seen.contains(&Activity::ModelsMissing), "{seen:?}");
        drop(_release_loading);
        controller.stop();
    }

    #[test]
    fn a_failed_model_load_raises_v1s_alert() {
        let (alerts, status) = raised(vec![Input::ModelsLoaded(Err("offline".into()))]);
        assert_eq!(alerts.len(), 1);
        assert_eq!(alerts[0].subtitle, "Model failed to load");
        assert_eq!(alerts[0].message, Alert::model_failed("offline").message);
        assert_eq!(status.permission_pane, None);
        assert_eq!(status.note.as_deref(), Some(alerts[0].message.as_str()));
    }

    #[test]
    fn a_permission_alert_carries_its_pane_to_the_status() {
        let (alerts, status) = raised(vec![Input::Alert(Alert::missing_permission(
            "input_monitoring",
            "no tap",
        ))]);
        assert_eq!(alerts[0].subtitle, "Missing permission");
        assert_eq!(status.permission_pane, Some(Pane::InputMonitoring));
        assert_eq!(status.note.as_deref(), Some("no tap"));

        let denied = insertion_alert(&InsertError::AccessibilityRefused(
            "macOS refused the paste: grant Accessibility to Whispy V2".into(),
        ))
        .expect("an Accessibility refusal is an alert");
        assert_eq!(denied.subtitle, "Can't type into apps");
        assert_eq!(denied.pane, Some(Pane::Accessibility));
        assert_eq!(
            insertion_alert(&InsertError::Other("the clipboard is busy".into())),
            None
        );
        // The kind decides, not the words: a message in any language, or one
        // that never names the pane, is still the alert.
        let worded = insertion_alert(&InsertError::AccessibilityRefused(
            "macOS a refusé la frappe".into(),
        ))
        .expect("a refusal in other words is the same alert");
        assert_eq!(worded.message, "macOS a refusé la frappe");
        assert_eq!(
            insertion_alert(&InsertError::Other("grant Accessibility".into())),
            None
        );
        // A Linux desktop that lets nothing type: an alert, with no pane to open.
        let copied = insertion_alert(&InsertError::OnClipboard("paste it".into())).unwrap();
        assert_eq!(copied.subtitle, "Text copied: paste it");
        assert_eq!((copied.message.as_str(), copied.pane), ("paste it", None));
        let nowhere = insertion_alert(&InsertError::CannotType("no wl-copy".into())).unwrap();
        assert_eq!(nowhere.subtitle, "Can't type into apps");
        assert_eq!(nowhere.pane, None);
        let (_, status) = raised(vec![Input::Alert(denied)]);
        assert_eq!(status.permission_pane, Some(Pane::Accessibility));
    }

    /// The alert of a dictation whose microphone does not open.
    fn alert_of_an_unopenable_microphone(remedy: Option<&'static str>) -> Alert {
        struct Broken(Option<&'static str>);
        impl Capture for Broken {
            fn start(&mut self) -> Result<(), String> {
                Err("no input device".into())
            }
            fn remedy(&self) -> Option<String> {
                self.0.map(str::to_string)
            }
            fn stop(&mut self) -> Vec<f32> {
                Vec::new()
            }
        }
        let (delivered, _inserted) = mpsc::channel();
        let cues = Arc::new(Mutex::new(Vec::new()));
        let controller = Controller::start(
            move || Broken(remedy),
            || pipeline(Echo),
            Recorder(delivered),
            LostClips { directory: None },
            no_journal(),
            Cues(Arc::clone(&cues)),
            |_: &Status| {},
        );
        controller.send(Event::TriggerDown(Instant::now()));
        controller.stop();
        let cues = cues.lock().unwrap();
        cues.iter()
            .find_map(|cue| match cue {
                Cue::Alert(alert) => Some(alert.clone()),
                Cue::Show(_) | Cue::Caption(_) => None,
            })
            .expect("an alert")
    }

    #[test]
    fn an_unopenable_microphone_says_what_to_do_when_it_is_known() {
        let alert = alert_of_an_unopenable_microphone(Some("Install the package pipewire-alsa."));
        assert_eq!(alert.subtitle, "No microphone available");
        assert_eq!(alert.message, "Install the package pipewire-alsa.");
    }

    #[test]
    fn an_unopenable_microphone_raises_no_microphone() {
        let alert = alert_of_an_unopenable_microphone(None);
        assert_eq!(alert.subtitle, "No microphone available");
        assert!(alert.message.contains("no input device"));
        assert!(alert
            .message
            .ends_with("check your input device, then try again."));
    }

    #[test]
    fn the_watchdog_stop_and_a_dictation_over_loading_models_have_v1s_texts() {
        let stop = Action::StopCaptureAndTranscribe;
        let watchdog = alert_for(&stop, true, &ModelState::Ready).unwrap();
        assert_eq!(watchdog.subtitle, "Dictation stopped");
        assert_eq!(
            watchdog.message,
            "Dictation stopped after 5 minutes. Any transcribed text was copied to the clipboard."
        );
        let loading = alert_for(&stop, false, &ModelState::Loading).unwrap();
        assert_eq!(loading.subtitle, "Model still loading");
        assert_eq!(
            loading.message,
            "Whispy is still loading the transcription model \u{2014} try again in a moment."
        );
        // Loaded, or failed (that has its own alert): nothing more to say.
        assert_eq!(alert_for(&stop, false, &ModelState::Ready), None);
        let failed = ModelState::Failed("no model".into());
        assert_eq!(alert_for(&stop, false, &failed), None);
        assert_eq!(
            alert_for(&Action::DiscardCapture, false, &ModelState::Loading),
            None
        );
    }

    #[test]
    fn every_end_of_a_recording_names_its_reason() {
        use crate::settings::TriggerMode;
        let start = Instant::now();
        let at = |millis| start + Duration::from_millis(millis);
        // Runs `events` through a fresh machine in `mode`; the reason of the
        // last one's action.
        let reason = |mode, events: Vec<(Event, Source)>| {
            let mut machine = Machine::new();
            machine.handle(Event::Settings(mode));
            let mut last = None;
            for (event, source) in events {
                last = machine
                    .handle(event.clone())
                    .and_then(|action| stop_reason(&event, source, &action));
            }
            last
        };
        let key = |event| (event, Source::Fn);
        let socket = |event| (event, Source::Socket);
        use Event::{OtherKeyDown, Tick, TriggerDown, TriggerUp};
        use TriggerMode::{Hold, Toggle};

        assert_eq!(
            reason(
                Toggle,
                vec![
                    key(TriggerDown(at(0))),
                    key(TriggerUp(at(100))),
                    key(TriggerDown(at(5_000)))
                ]
            ),
            Some("trigger pressed")
        );
        assert_eq!(
            reason(
                Hold,
                vec![key(TriggerDown(at(0))), key(TriggerUp(at(2_000)))]
            ),
            Some("trigger released")
        );
        assert_eq!(
            reason(Hold, vec![key(TriggerDown(at(0))), key(TriggerUp(at(100)))]),
            Some("trigger released too soon")
        );
        assert_eq!(
            reason(Hold, vec![key(TriggerDown(at(0))), key(OtherKeyDown)]),
            Some("another key pressed with the trigger")
        );
        assert_eq!(
            reason(
                Toggle,
                vec![key(TriggerDown(at(0))), key(Tick(start + RECORDING_LIMIT))]
            ),
            Some("recording limit reached")
        );
        assert_eq!(
            reason(
                Toggle,
                vec![
                    socket(TriggerDown(at(0))),
                    socket(TriggerUp(at(0))),
                    socket(TriggerDown(at(3_000)))
                ]
            ),
            Some("control socket")
        );
        // Starting is not a stop, and neither is a tick within the limit.
        assert_eq!(reason(Toggle, vec![key(TriggerDown(at(0)))]), None);
        assert_eq!(
            reason(Toggle, vec![key(TriggerDown(at(0))), key(Tick(at(60_000)))]),
            None
        );
    }

    /// Harmonic stack: reads as voiced to WebRTC VAD.
    fn voiced(seconds: f32) -> Vec<f32> {
        (0..(seconds * 16_000.0) as usize)
            .map(|i| {
                let t = i as f32 / 16_000.0;
                (1..=10)
                    .map(|h| 0.03 * (2.0 * std::f32::consts::PI * 150.0 * h as f32 * t).sin())
                    .sum::<f32>()
            })
            .collect()
    }

    /// Two sentences with a one-second pause between them.
    /// « Hello. », a 1 s pause, « there », then 1 s of silence before the stop.
    fn two_sentences() -> Vec<f32> {
        [
            voiced(1.5),
            vec![0.0; 16_000],
            voiced(1.2),
            vec![0.0; 16_000],
        ]
        .concat()
    }

    /// A microphone that hands out its clip 50 ms per take, the rest at the stop.
    struct Streamed {
        clip: Vec<f32>,
        taken: usize,
    }
    impl Capture for Streamed {
        fn start(&mut self) -> Result<(), String> {
            self.taken = 0;
            Ok(())
        }
        fn take_recorded(&mut self) -> Vec<f32> {
            let end = (self.taken + 800).min(self.clip.len());
            let block = self.clip[self.taken..end].to_vec();
            self.taken = end;
            block
        }
        fn stop(&mut self) -> Vec<f32> {
            let rest = self.clip[self.taken..].to_vec();
            self.taken = self.clip.len();
            rest
        }
    }

    /// A timed engine that hears the clip: each voiced run is a word, named by
    /// its length (1.5 s « Hello. », 1.2 s « there »); a run still going at the
    /// window's end is not heard yet. The plain engine (hold mode, the setting
    /// off, the stop's second opinion) hears the same words.
    struct Rolling;
    impl Transcriber for Rolling {
        fn name(&self) -> &'static str {
            "rolling"
        }
        fn transcribe(&mut self, samples: &[f32]) -> Result<String, whispy_core::Error> {
            let words = self.transcribe_timed(samples)?.unwrap_or_default();
            let texts: Vec<String> = words.into_iter().map(|word| word.text).collect();
            Ok(texts.join(" "))
        }
        fn transcribe_timed(
            &mut self,
            samples: &[f32],
        ) -> Result<Option<Vec<whispy_core::Word>>, whispy_core::Error> {
            let end_s = samples.len() as f32 / SAMPLE_RATE;
            let loud = samples
                .chunks(160)
                .map(|frame| frame.iter().map(|s| s.abs()).sum::<f32>() / frame.len() as f32 > 0.02)
                .chain(std::iter::once(false));
            let (mut words, mut run_start) = (Vec::new(), None);
            for (i, is_loud) in loud.enumerate() {
                match (is_loud, run_start) {
                    (true, None) => run_start = Some(i),
                    (false, Some(first)) => {
                        let (start_s, end) = (first as f32 / 100.0, i as f32 / 100.0);
                        if end < end_s - 0.05 {
                            words.push(whispy_core::Word {
                                text: if end - start_s > 1.35 {
                                    "Hello."
                                } else {
                                    "there"
                                }
                                .into(),
                                start_s,
                                end_s: end,
                            });
                        }
                        run_start = None;
                    }
                    _ => {}
                }
            }
            Ok(Some(words))
        }
    }

    /// A controller over [`two_sentences`], in `mode`, with type while speaking `is_on`.
    fn live_controller(
        mode: crate::settings::TriggerMode,
        is_on: bool,
        inserter: impl Inserter + 'static,
    ) -> Controller {
        live_controller_with(mode, is_on, inserter, crate::feedback::NoFeedback)
    }

    fn live_controller_with(
        mode: crate::settings::TriggerMode,
        is_on: bool,
        inserter: impl Inserter + 'static,
        feedback: impl Feedback + 'static,
    ) -> Controller {
        let controller = Controller::start(
            || Streamed {
                clip: two_sentences(),
                taken: 0,
            },
            || pipeline(Rolling),
            inserter,
            LostClips { directory: None },
            no_journal(),
            feedback,
            |_: &Status| {},
        );
        controller
            .inputs
            .send(Input::Settings(Settings {
                trigger_mode: mode,
                type_while_speaking: is_on,
                ..Settings::default()
            }))
            .unwrap();
        controller
    }

    /// The microphone's level beats for the whole clip, each draining 50 ms. A
    /// pass is due every 12 beats (0.6 s): the worker gets a moment after each
    /// group so the passes run apart, as they would at the speed of speech.
    fn play_the_clip(controller: &Controller) {
        let beats = two_sentences().len() / 800;
        for beat in 1..=beats {
            controller.inputs.send(Input::Level(0.5)).unwrap();
            if beat % 12 == 0 {
                thread::sleep(Duration::from_millis(60));
            }
        }
    }

    fn press(controller: &Controller, at: Instant) {
        controller.send(Event::TriggerDown(at));
        controller.send(Event::TriggerUp(at + Duration::from_millis(100)));
    }

    #[test]
    fn toggle_types_the_first_sentence_before_the_stop_then_the_rest() {
        use crate::settings::TriggerMode;
        let (delivered, inserted) = mpsc::channel();
        let controller = live_controller(TriggerMode::Toggle, true, Recorder(delivered));
        let start = Instant::now();
        press(&controller, start);
        play_the_clip(&controller);
        let first = inserted.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(first, ("Hello.".to_string(), Delivery::Paste));
        assert!(
            inserted.try_recv().is_err(),
            "only the first sentence before the stop"
        );
        press(&controller, start + Duration::from_secs(5));
        let last = inserted.recv_timeout(Duration::from_secs(5)).unwrap();
        // The stop hears « there » in the context of « Hello. », and a capital
        // follows the typed period.
        assert_eq!(last, (" There".to_string(), Delivery::Paste));
        controller.stop();
        assert!(inserted.try_recv().is_err(), "nothing typed twice");
    }

    #[test]
    fn settings_changed_during_a_dictation_wait_for_the_next_one() {
        use crate::settings::TriggerMode;
        /// Records each text with whether it was typed rather than pasted.
        struct Typing {
            is_typed: bool,
            heard: Sender<(String, bool)>,
        }
        impl Inserter for Typing {
            fn deliver(&mut self, text: &str, _: Delivery) -> Result<(), InsertError> {
                let _ = self.heard.send((text.to_string(), self.is_typed));
                Ok(())
            }
            fn set_typed(&mut self, is_typed: bool) {
                self.is_typed = is_typed;
            }
        }
        let (heard, inserted) = mpsc::channel();
        let inserter = Typing {
            is_typed: false,
            heard,
        };
        let controller = live_controller(TriggerMode::Toggle, true, inserter);
        let start = Instant::now();
        press(&controller, start);
        play_the_clip(&controller);
        let first = inserted.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(first, ("Hello.".to_string(), false));
        // Mid-dictation: hold mode, typed, nothing typed live.
        let changed = Settings {
            copy_to_clipboard: false,
            trigger_mode: TriggerMode::Hold,
            type_while_speaking: false,
            ..Settings::default()
        };
        controller.inputs.send(Input::Settings(changed)).unwrap();
        // The same toggle press stops it, and the rest is pasted as it began.
        press(&controller, start + Duration::from_secs(5));
        let last = inserted.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(last, (" There".to_string(), false));
        let state = || {
            let (reply, answer) = mpsc::channel();
            controller.inputs.send(Input::Query(reply)).unwrap();
            let status = answer.recv_timeout(Duration::from_secs(2)).unwrap();
            (status.state, status.trigger_mode)
        };
        wait_for("the hold mode at rest", || {
            state() == (State::Idle, TriggerMode::Hold)
        });

        // The next one is held, typed, and inserted once at the end.
        let next = start + Duration::from_secs(10);
        controller.send(Event::TriggerDown(next));
        play_the_clip(&controller);
        thread::sleep(Duration::from_millis(200));
        assert!(inserted.try_recv().is_err(), "nothing typed live");
        controller.send(Event::TriggerUp(next + Duration::from_secs(5)));
        let whole = inserted.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(whole, ("Hello. there".to_string(), true));
        controller.stop();
        assert!(inserted.try_recv().is_err(), "one insertion each");
    }

    #[test]
    fn hold_mode_and_the_setting_off_insert_once_at_the_end() {
        use crate::settings::TriggerMode;
        for (mode, is_on) in [(TriggerMode::Hold, true), (TriggerMode::Toggle, false)] {
            let (delivered, inserted) = mpsc::channel();
            let controller = live_controller(mode, is_on, Recorder(delivered));
            let start = Instant::now();
            controller.send(Event::TriggerDown(start));
            play_the_clip(&controller);
            thread::sleep(Duration::from_millis(200));
            assert!(
                inserted.try_recv().is_err(),
                "{mode:?}: nothing typed before the stop"
            );
            match mode {
                TriggerMode::Hold => {
                    controller.send(Event::TriggerUp(start + Duration::from_secs(5)))
                }
                TriggerMode::Toggle => {
                    controller.send(Event::TriggerUp(start + Duration::from_millis(100)));
                    press(&controller, start + Duration::from_secs(5));
                }
            }
            let (text, delivery) = inserted.recv_timeout(Duration::from_secs(5)).unwrap();
            assert_eq!(
                (text.as_str(), delivery),
                ("Hello. there", Delivery::Paste),
                "{mode:?}"
            );
            controller.stop();
            assert!(inserted.try_recv().is_err(), "{mode:?}: one insertion");
        }
    }

    #[test]
    fn the_inserter_hears_the_dictation_is_over_after_its_last_text() {
        use crate::settings::TriggerMode;
        /// Records deliveries and the end of the dictation, in order.
        struct Settles(Sender<String>);
        impl Inserter for Settles {
            fn deliver(&mut self, text: &str, _: Delivery) -> Result<(), InsertError> {
                let _ = self.0.send(text.to_string());
                Ok(())
            }
            fn settle(&mut self) {
                let _ = self.0.send("<over>".to_string());
            }
        }
        let (sender, heard) = mpsc::channel();
        let controller = live_controller(TriggerMode::Toggle, true, Settles(sender));
        let start = Instant::now();
        press(&controller, start);
        play_the_clip(&controller);
        thread::sleep(Duration::from_millis(200));
        press(&controller, start + Duration::from_secs(5));
        let mut order = Vec::new();
        while let Ok(item) = heard.recv_timeout(Duration::from_secs(5)) {
            let is_over = item == "<over>";
            order.push(item);
            if is_over {
                break;
            }
        }
        assert_eq!(order, ["Hello.", " There", "<over>"]);
        controller.stop();
        assert!(heard.try_recv().is_err(), "over once");
    }

    #[test]
    fn the_watchdog_stop_puts_the_whole_dictation_on_the_clipboard() {
        use crate::settings::TriggerMode;
        let (delivered, inserted) = mpsc::channel();
        let controller = live_controller(TriggerMode::Toggle, true, Recorder(delivered));
        let start = Instant::now();
        press(&controller, start);
        play_the_clip(&controller);
        assert_eq!(
            inserted.recv_timeout(Duration::from_secs(5)).unwrap().0,
            "Hello."
        );
        controller.send(Event::Tick(start + RECORDING_LIMIT));
        let last = inserted.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(last, ("Hello. There".to_string(), Delivery::Clipboard));
        controller.stop();
    }

    #[test]
    fn a_passage_that_could_not_be_typed_is_not_lost() {
        use crate::settings::TriggerMode;
        /// Refuses its first insertion, like a paste macOS refused once.
        struct RefusesFirst(Sender<(String, Delivery)>, bool);
        impl Inserter for RefusesFirst {
            fn deliver(&mut self, text: &str, delivery: Delivery) -> Result<(), InsertError> {
                if !self.1 {
                    self.1 = true;
                    return Err(String::from("the clipboard is busy").into());
                }
                let _ = self.0.send((text.to_string(), delivery));
                Ok(())
            }
        }
        let (delivered, inserted) = mpsc::channel();
        let controller = live_controller(TriggerMode::Toggle, true, RefusesFirst(delivered, false));
        let start = Instant::now();
        press(&controller, start);
        play_the_clip(&controller);
        thread::sleep(Duration::from_millis(200));
        press(&controller, start + Duration::from_secs(5));
        let last = inserted.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(last, ("Hello. There".to_string(), Delivery::Paste));
        controller.stop();
    }

    #[test]
    fn a_desktop_that_lets_nothing_type_gets_the_whole_text_once_on_the_clipboard() {
        use crate::settings::TriggerMode;
        /// GNOME under Wayland: every delivery ends on the clipboard.
        struct OnlyCopies(Sender<(String, Delivery)>);
        impl Inserter for OnlyCopies {
            fn deliver(&mut self, text: &str, delivery: Delivery) -> Result<(), InsertError> {
                let _ = self.0.send((text.to_string(), delivery));
                Err(InsertError::OnClipboard("paste it".into()))
            }
        }
        let (delivered, inserted) = mpsc::channel();
        let controller = live_controller(TriggerMode::Toggle, true, OnlyCopies(delivered));
        let start = Instant::now();
        press(&controller, start);
        play_the_clip(&controller);
        thread::sleep(Duration::from_millis(200));
        press(&controller, start + Duration::from_secs(5));
        let mut texts = vec![inserted.recv_timeout(Duration::from_secs(5)).unwrap().0];
        while let Ok((text, _)) = inserted.recv_timeout(Duration::from_millis(500)) {
            texts.push(text);
        }
        // The first passage finds out; the stop copies everything, and no pass between.
        assert_eq!(texts, ["Hello.", "Hello. There"]);
        controller.stop();
    }

    #[test]
    fn a_caption_reaches_the_pill_while_recording_in_toggle_mode() {
        use crate::settings::TriggerMode;
        let (delivered, _inserted) = mpsc::channel();
        let cues = Arc::new(Mutex::new(Vec::new()));
        let controller = live_controller_with(
            TriggerMode::Toggle,
            true,
            Recorder(delivered),
            Cues(Arc::clone(&cues)),
        );
        press(&controller, Instant::now());
        play_the_clip(&controller);
        wait_for("no caption with the typed sentence", || {
            cues.lock().unwrap().iter().any(|cue| {
                matches!(cue, Cue::Caption(caption)
                    if caption.committed == "Hello." && caption.provisional == "There")
            })
        });
        let captions: Vec<Caption> = cues
            .lock()
            .unwrap()
            .iter()
            .filter_map(|cue| match cue {
                Cue::Caption(caption) => Some(caption.clone()),
                _ => None,
            })
            .collect();
        assert!(
            captions.windows(2).all(|pair| pair[0] != pair[1]),
            "an unchanged caption is not sent again: {captions:?}"
        );
        controller.stop();
    }

    #[test]
    fn a_late_caption_after_the_stop_is_dropped() {
        let cues = Arc::new(Mutex::new(Vec::new()));
        let controller = Controller::start(
            || Clip(Vec::new()),
            || pipeline(Echo),
            Recorder(mpsc::channel().0),
            LostClips { directory: None },
            no_journal(),
            Cues(Arc::clone(&cues)),
            |_: &Status| {},
        );
        let caption = Caption {
            committed: "Hello.".into(),
            provisional: String::new(),
        };
        controller.inputs.send(Input::Caption(caption)).unwrap();
        controller.stop();
        assert!(
            !cues
                .lock()
                .unwrap()
                .iter()
                .any(|cue| matches!(cue, Cue::Caption(_))),
            "nothing is recording"
        );
    }

    #[test]
    fn hold_mode_and_the_setting_off_show_the_caption_but_type_nothing_live() {
        use crate::settings::TriggerMode;
        for (mode, is_on) in [(TriggerMode::Hold, true), (TriggerMode::Toggle, false)] {
            let (delivered, inserted) = mpsc::channel();
            let cues = Arc::new(Mutex::new(Vec::new()));
            let controller =
                live_controller_with(mode, is_on, Recorder(delivered), Cues(Arc::clone(&cues)));
            let start = Instant::now();
            controller.send(Event::TriggerDown(start));
            play_the_clip(&controller);
            wait_for("no caption while recording", || {
                cues.lock().unwrap().iter().any(|cue| {
                    matches!(cue, Cue::Caption(caption)
                        if caption.committed == "Hello." && caption.provisional == "There")
                })
            });
            assert!(
                inserted.try_recv().is_err(),
                "{mode:?}: nothing typed while speaking"
            );
            match mode {
                TriggerMode::Hold => {
                    controller.send(Event::TriggerUp(start + Duration::from_secs(5)))
                }
                TriggerMode::Toggle => {
                    controller.send(Event::TriggerUp(start + Duration::from_millis(100)));
                    press(&controller, start + Duration::from_secs(5));
                }
            }
            let (text, delivery) = inserted.recv_timeout(Duration::from_secs(5)).unwrap();
            assert_eq!(
                (text.as_str(), delivery),
                ("Hello. there", Delivery::Paste),
                "{mode:?}"
            );
            controller.stop();
            assert!(inserted.try_recv().is_err(), "{mode:?}: one insertion");
        }
    }

    #[test]
    fn the_recorder_streams_in_toggle_mode_and_discards_the_stream() {
        let now = Instant::now();
        let recording = |mode| State::Recording {
            mode,
            pressed_at: now,
            started_at: now,
        };
        let (jobs, queue) = mpsc::channel();
        let mut recorder = super::Recorder {
            capture: Streamed {
                clip: two_sentences(),
                taken: 0,
            },
            is_recording: false,
            trigger: Source::Fn,
            is_typing_while_speaking: true,
            is_typed: false,
            is_cleaning: true,
            dictionary: Dictionary::default(),
        };
        recorder
            .perform(Action::StartCapture, recording(Mode::Toggle), &jobs)
            .unwrap();
        recorder.send_audio(&jobs);
        recorder
            .perform(Action::DiscardCapture, State::Idle, &jobs)
            .unwrap();
        recorder.send_audio(&jobs);
        let kinds: Vec<&str> = queue
            .try_iter()
            .map(|job| match job {
                Job::StartStream {
                    types_live: true, ..
                } => "start-live",
                Job::StartStream {
                    types_live: false, ..
                } => "start",
                Job::StreamAudio(samples) if samples.len() == 800 => "audio",
                Job::DiscardStream => "discard",
                _ => "other",
            })
            .collect();
        assert_eq!(kinds, ["start-live", "audio", "discard"]);

        // Hold mode is captioned but never types live.
        recorder
            .perform(Action::StartCapture, recording(Mode::Hold), &jobs)
            .unwrap();
        recorder.send_audio(&jobs);
        assert!(matches!(
            queue.try_recv(),
            Ok(Job::StartStream {
                types_live: false,
                ..
            })
        ));
        assert!(matches!(queue.try_recv(), Ok(Job::StreamAudio(_))));
    }

    #[test]
    fn a_discarded_streaming_dictation_types_nothing_more() {
        let (delivered, inserted) = mpsc::channel();
        let (inputs, _controller_inputs) = mpsc::channel();
        let (jobs, worker) = spawn_worker(
            || pipeline(Rolling),
            Recorder(delivered),
            LostClips { directory: None },
            no_journal(),
            inputs,
        );
        jobs.send(Job::StartStream {
            types_live: true,
            is_typed: false,
            is_cleaning: true,
            dictionary: Dictionary::default(),
        })
        .unwrap();
        // The first pass: one hypothesis, nothing committed yet.
        jobs.send(Job::StreamAudio(voiced(0.6))).unwrap();
        thread::sleep(Duration::from_millis(100));
        jobs.send(Job::DiscardStream).unwrap();
        // The second pass would have committed the first sentence.
        jobs.send(Job::StreamAudio(voiced(0.6))).unwrap();
        thread::sleep(Duration::from_millis(100));
        drop(jobs);
        worker.join().unwrap();
        assert!(
            inserted.try_recv().is_err(),
            "nothing typed after a discard"
        );
    }

    #[test]
    fn the_stop_log_line_holds_each_step_and_no_text() {
        let steps = StopSteps {
            waited_s: 0.123,
            transcribed_s: 0.25,
        };
        assert_eq!(
            stop_line(steps, 42, 0.031, 0.41),
            "stop: waited=0.12s transcribed=0.25s typed=42 chars in 0.03s total=0.41s"
        );
    }

    #[test]
    fn the_pass_log_line_holds_counts_and_no_text() {
        let stats = PassStats {
            window_s: 12.44,
            took_s: 0.381,
            words: 23,
            stable: 18,
            committed_words: 11,
            forced: false,
            audio_end_s: 3.0,
            waited_s: 3.46,
        };
        assert_eq!(
            pass_line(&stats, true),
            "stream pass: live=yes window=12.4s took=0.38s words=23 stable=18 committed=11 waited=3.5s forced=no"
        );
        let forced = PassStats {
            forced: true,
            ..stats
        };
        assert!(pass_line(&forced, false).starts_with("stream pass: live=no "));
        assert!(pass_line(&forced, true).ends_with("forced=yes"));
    }

    #[test]
    fn the_caption_tail_is_cut_on_a_word_and_a_char_boundary() {
        assert_eq!(caption_tail("short text", 120), "short text");
        assert_eq!(caption_tail("one two three four", 12), "three four");
        assert_eq!(caption_tail("one two three four", 11), "three four");
        // A single long word has no boundary to cut on: the end of it stays.
        assert_eq!(caption_tail("abcdefghij", 4), "ghij");
        // Multi-byte chars are never split.
        let tail = caption_tail("été à Zürich, déjà là", 7);
        assert!(tail.chars().count() <= 7, "{tail}");
        assert!("été à Zürich, déjà là".ends_with(&tail));
    }

    /// Text no passage could type is not lost when the engine fails at the stop.
    #[test]
    fn a_refused_passage_is_inserted_even_when_the_stop_cannot_transcribe() {
        struct Fails;
        impl Transcriber for Fails {
            fn name(&self) -> &'static str {
                "fails"
            }
            fn transcribe(&mut self, _: &[f32]) -> Result<String, whispy_core::Error> {
                Err(whispy_core::Error::Inference("the engine broke".into()))
            }
            fn transcribe_timed(
                &mut self,
                _: &[f32],
            ) -> Result<Option<Vec<whispy_core::Word>>, whispy_core::Error> {
                Err(whispy_core::Error::Inference("the engine broke".into()))
            }
        }
        let mut words = sentence_start();
        words.extend([
            word("la", 2.4, 2.6),
            word("fin", 2.7, 3.0),
            word("ici.", 3.1, 3.6),
        ]);
        let (mut live, _) = live_typed_then(words, &syllables(1.8, 0.03));
        live.has_insertion_failed = true;
        let mut broken = pipeline(Fails).unwrap();
        let lost = LostClips { directory: None };
        let done = live.finish(Some(&mut broken), &a_stop(), Delivery::Paste, &lost);
        assert_eq!(
            done.event,
            Event::Transcribed("Je dicte une phrase et voici".to_string())
        );
        assert!(done.is_end_missing);
        assert_eq!(done.whole, "Je dicte une phrase et voici");
    }

    #[test]
    fn a_refused_passage_inserted_with_a_number_held_back_still_misses_its_end() {
        let (mut live, _) = live_holding_a_number();
        live.has_insertion_failed = true;
        let lost = LostClips { directory: None };
        let done = live.finish(None, &a_stop(), Delivery::Paste, &lost);
        assert_eq!(
            done.event,
            Event::Transcribed("Rappelle moi à 14 heures".to_string())
        );
        assert!(done.is_end_missing);
    }

    #[test]
    fn a_refused_passage_inserted_with_its_end_misses_nothing() {
        let (mut live, mut pipeline) = live_holding_a_number();
        live.has_insertion_failed = true;
        let lost = LostClips { directory: None };
        let done = live.finish(Some(&mut pipeline), &a_stop(), Delivery::Paste, &lost);
        assert_eq!(
            done.event,
            Event::Transcribed("Rappelle moi à 14 heures".to_string())
        );
        assert!(!done.is_end_missing);
    }

    /// A passage refused, then an engine that fails at the stop: what was heard
    /// is inserted, and the menu says that the end is missing.
    #[test]
    fn a_refused_passage_inserted_without_its_end_says_so_in_the_menu() {
        use crate::settings::TriggerMode;
        /// [`Rolling`], until it breaks.
        struct Breaks(Arc<AtomicBool>);
        impl Breaks {
            fn check(&self) -> Result<(), whispy_core::Error> {
                if self.0.load(Ordering::SeqCst) {
                    return Err(whispy_core::Error::Inference("the engine broke".into()));
                }
                Ok(())
            }
        }
        impl Transcriber for Breaks {
            fn name(&self) -> &'static str {
                "breaks"
            }
            fn transcribe(&mut self, samples: &[f32]) -> Result<String, whispy_core::Error> {
                self.check()?;
                Rolling.transcribe(samples)
            }
            fn transcribe_timed(
                &mut self,
                samples: &[f32],
            ) -> Result<Option<Vec<whispy_core::Word>>, whispy_core::Error> {
                self.check()?;
                Rolling.transcribe_timed(samples)
            }
        }
        /// Refuses its first insertion; the next one is typed, or ends on the
        /// clipboard where no program may type (GNOME under Wayland).
        struct Refuses {
            delivered: Sender<String>,
            is_first: bool,
            only_copies: bool,
        }
        impl Inserter for Refuses {
            fn deliver(&mut self, text: &str, _: Delivery) -> Result<(), InsertError> {
                let _ = self.delivered.send(text.to_string());
                if self.only_copies {
                    return Err(InsertError::OnClipboard("paste it".into()));
                }
                if std::mem::take(&mut self.is_first) {
                    return Err(String::from("the clipboard is busy").into());
                }
                Ok(())
            }
        }
        for only_copies in [false, true] {
            let is_broken = Arc::new(AtomicBool::new(false));
            let engine = Breaks(Arc::clone(&is_broken));
            let (delivered, inserted) = mpsc::channel();
            let controller = Controller::start(
                || Streamed {
                    clip: two_sentences(),
                    taken: 0,
                },
                || pipeline(engine),
                Refuses {
                    delivered,
                    is_first: true,
                    only_copies,
                },
                LostClips { directory: None },
                no_journal(),
                crate::feedback::NoFeedback,
                |_: &Status| {},
            );
            controller
                .inputs
                .send(Input::Settings(Settings {
                    trigger_mode: TriggerMode::Toggle,
                    type_while_speaking: true,
                    ..Settings::default()
                }))
                .unwrap();
            let start = Instant::now();
            press(&controller, start);
            play_the_clip(&controller);
            let next = || inserted.recv_timeout(Duration::from_secs(5)).unwrap();
            assert_eq!(next(), "Hello.", "refused");
            is_broken.store(true, Ordering::SeqCst);
            press(&controller, start + Duration::from_secs(5));
            assert_eq!(next(), "Hello.", "inserted at the stop");
            let status = || {
                let (reply, answer) = mpsc::channel();
                controller.inputs.send(Input::Query(reply)).unwrap();
                answer.recv_timeout(Duration::from_secs(5)).unwrap()
            };
            wait_for("the dictation never ended", || {
                status().state == State::Idle
            });
            assert_eq!(
                status().note.as_deref(),
                Some("The end of the last dictation could not be transcribed; its audio is kept in ~/.whispy/v2-lost/."),
                "only copies: {only_copies}"
            );
            controller.stop();
        }
    }
}
