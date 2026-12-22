//! The X11 tray icon (StatusNotifierItem): the state at a glance (a grey ring
//! at rest, a red dot while listening), the status line, the update row
//! (grey « Whispy X.Y.Z · up to date », or « Update available (X.Y.Z) »),
//! « Clean up the text », « Emojis to dictate », « Language: … » and Quit. Every label is drawn in the language in force when the host
//! asks for the menu, so a language choice shows at once.
//!
//! V1's rule holds: an icon is decoration and must never stop dictation. When
//! it cannot start (no D-Bus session, no tray host in the panel) the caller
//! logs why and posts one notification, and Whispy runs without it.

use std::path::PathBuf;
use std::sync::mpsc::Sender;

use ksni::blocking::{Handle, TrayMethods};
use ksni::menu::{CheckmarkItem, RadioGroup, RadioItem, StandardItem, SubMenu};
use ksni::{Icon, MenuItem, ToolTip};

use crate::controller::{Input, Status};
use crate::i18n::{self, fill, tr, Language, Text};
use crate::log;
use crate::menu_logic::change_for;
use crate::menu_model::{emoji_lines, MenuAction};
use crate::settings::{self, Settings};
use crate::update::{Row, Updater};

/// The icon's side, in pixels: panels scale it, 22 is the usual tray size.
pub const ICON_SIZE: i32 = 22;

/// Rest: a grey ring. Listening: a red dot.
const REST_RGB: [u8; 3] = [0x9e, 0x9e, 0x9e];
const LISTENING_RGB: [u8; 3] = [0xe5, 0x39, 0x35];

pub struct WhispyTray {
    pub listening: bool,
    /// The controller's last status; `None` until its first (the models load).
    pub status: Option<Status>,
    /// The update row, as the updater last reported it.
    pub update: Row,
    /// The settings in force: the menu checks its choices in them.
    pub settings: Settings,
    /// The controller, told of a changed setting; `None` until it starts.
    pub inputs: Option<Sender<Input>>,
    /// Where a choice is saved; `None` without HOME.
    settings_path: Option<PathBuf>,
    updater: Updater,
    quit: Sender<()>,
}

impl WhispyTray {
    pub fn new(
        quit: Sender<()>,
        updater: Updater,
        settings: Settings,
        settings_path: Option<PathBuf>,
    ) -> WhispyTray {
        WhispyTray {
            listening: false,
            status: None,
            update: updater.row(),
            settings,
            inputs: None,
            settings_path,
            updater,
            quit,
        }
    }

    /// The status line (« Ready — hold the trigger key to dictate », a problem).
    pub fn status_line(&self) -> String {
        match &self.status {
            Some(status) => status.line(),
            None => tr(Text::HeadlineLoading).to_string(),
        }
    }

    /// Saves the choice, then puts it in force: the next menu the host asks
    /// for, the next dictation, and the next start follow it.
    fn choose(&mut self, action: MenuAction) {
        let Some(change) = change_for(action, &self.settings) else {
            return;
        };
        let saved = match &self.settings_path {
            Some(path) => settings::save_key(path, change.key(), change.value()),
            None => Err("the settings path is unknown (no HOME)".to_string()),
        };
        if let Err(error) = saved {
            log::line(&format!("could not save {}: {error}", change.key()));
            return;
        }
        change.apply(&mut self.settings);
        if let MenuAction::SelectLanguage(language) = action {
            let lang = i18n::apply(language);
            log::line(&format!(
                "language: {} ({})",
                language.as_config(),
                lang.code()
            ));
            self.update = self.updater.row();
        }
        self.tell_settings();
    }

    /// Gives the controller the settings for its next dictation.
    pub fn tell_settings(&self) {
        if let Some(inputs) = &self.inputs {
            let _ = inputs.send(Input::Settings(self.settings.clone()));
        }
    }
}

/// The icon for a state, ARGB32 in network byte order as the specification asks.
pub fn icon(listening: bool) -> Icon {
    let size = ICON_SIZE;
    let center = (size as f32 - 1.0) / 2.0;
    let outer = size as f32 / 2.0 - 2.0;
    let inner = outer - 3.0;
    let [r, g, b] = if listening { LISTENING_RGB } else { REST_RGB };
    let mut data = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let distance = ((x as f32 - center).powi(2) + (y as f32 - center).powi(2)).sqrt();
            let inside = distance <= outer && (listening || distance >= inner);
            data.extend_from_slice(&if inside {
                [0xff, r, g, b]
            } else {
                [0, 0, 0, 0]
            });
        }
    }
    Icon {
        width: size,
        height: size,
        data,
    }
}

impl ksni::Tray for WhispyTray {
    fn id(&self) -> String {
        "whispy".into()
    }

    fn title(&self) -> String {
        "Whispy".into()
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        vec![icon(self.listening)]
    }

    fn tool_tip(&self) -> ToolTip {
        ToolTip {
            title: "Whispy".into(),
            description: self.status_line(),
            ..Default::default()
        }
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let mut items = vec![
            StandardItem {
                label: self.status_line(),
                enabled: false,
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
        ];
        items.push(
            StandardItem {
                label: self.update.title.clone(),
                enabled: self.update.enabled,
                activate: Box::new(|tray: &mut Self| {
                    tray.updater.install();
                }),
                ..Default::default()
            }
            .into(),
        );
        items.push(
            CheckmarkItem {
                label: tr(Text::MenuCleanText).into(),
                checked: self.settings.clean_text,
                activate: Box::new(|tray: &mut Self| tray.choose(MenuAction::ToggleCleanText)),
                ..Default::default()
            }
            .into(),
        );
        items.push(
            SubMenu {
                label: tr(Text::MenuEmojis).into(),
                submenu: emoji_lines(self.settings.clean_text)
                    .into_iter()
                    .enumerate()
                    .map(|(at, label)| {
                        StandardItem {
                            label,
                            enabled: at > 0,
                            ..Default::default()
                        }
                        .into()
                    })
                    .collect(),
                ..Default::default()
            }
            .into(),
        );
        items.push(
            SubMenu {
                label: fill(
                    Text::MenuLanguage,
                    &[("language", self.settings.language.label())],
                ),
                submenu: vec![RadioGroup {
                    selected: Language::ALL
                        .iter()
                        .position(|language| *language == self.settings.language)
                        .unwrap_or(0),
                    select: Box::new(|tray: &mut Self, at| {
                        if let Some(language) = Language::ALL.get(at) {
                            tray.choose(MenuAction::SelectLanguage(*language));
                        }
                    }),
                    options: Language::ALL
                        .iter()
                        .map(|language| RadioItem {
                            label: language.label().to_string(),
                            ..Default::default()
                        })
                        .collect(),
                }
                .into()],
                ..Default::default()
            }
            .into(),
        );
        items.push(
            StandardItem {
                label: tr(Text::MenuQuit).into(),
                activate: Box::new(|tray: &mut Self| {
                    let _ = tray.quit.send(());
                }),
                ..Default::default()
            }
            .into(),
        );
        items
    }

    fn watcher_offline(&self, reason: ksni::OfflineReason) -> bool {
        // The panel went away: keep the service, it comes back with the panel.
        log::line(&format!(
            "tray icon: the tray host went offline ({reason:?})"
        ));
        true
    }
}

/// Starts the icon. `Err` says why it cannot be shown.
pub fn spawn(
    quit: Sender<()>,
    updater: Updater,
    settings: Settings,
    settings_path: Option<PathBuf>,
) -> Result<Handle<WhispyTray>, String> {
    WhispyTray::new(quit, updater, settings, settings_path)
        .spawn()
        .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel(icon: &Icon, x: i32, y: i32) -> [u8; 4] {
        let at = ((y * icon.width + x) * 4) as usize;
        icon.data[at..at + 4].try_into().unwrap()
    }

    #[test]
    fn rest_is_a_grey_ring_and_listening_a_red_dot() {
        let rest = icon(false);
        let listening = icon(true);
        assert_eq!(rest.data.len(), (ICON_SIZE * ICON_SIZE * 4) as usize);
        let middle = ICON_SIZE / 2;
        assert_eq!(pixel(&rest, middle, middle), [0, 0, 0, 0]);
        assert_eq!(pixel(&rest, middle, 2), [0xff, 0x9e, 0x9e, 0x9e]);
        assert_eq!(pixel(&listening, middle, middle), [0xff, 0xe5, 0x39, 0x35]);
        assert_eq!(pixel(&listening, 0, 0), [0, 0, 0, 0]);
    }

    fn test_updater() -> Updater {
        use crate::update::{Checked, Installed, Version};
        Updater::with(
            Version(2, 4, 0),
            || Checked::Latest(Version(2, 5, 0)),
            |_| Installed::Done,
        )
    }

    fn labels(tray: &WhispyTray) -> Vec<String> {
        ksni::Tray::menu(tray)
            .iter()
            .filter_map(|item| match item {
                MenuItem::Standard(item) => Some(item.label.clone()),
                MenuItem::SubMenu(item) => Some(item.label.clone()),
                MenuItem::Checkmark(item) => Some(item.label.clone()),
                _ => None,
            })
            .collect()
    }

    fn ready() -> Option<Status> {
        Some(Status {
            state: crate::machine::State::Idle,
            note: None,
            models: crate::controller::ModelState::Ready,
            trigger_down: false,
            trigger_mode: crate::settings::TriggerMode::Hold,
            permission_pane: None,
        })
    }

    fn tray(quit: Sender<()>, updater: Updater) -> WhispyTray {
        WhispyTray::new(quit, updater, Settings::default(), None)
    }

    #[test]
    fn at_rest_the_menu_shows_the_status_the_version_line_and_quit_reaches_the_app() {
        let (quit, quitted) = std::sync::mpsc::channel();
        let mut tray = tray(quit, test_updater());
        assert_eq!(labels(&tray)[0], "Loading the models\u{2026}");
        tray.status = ready();
        assert_eq!(
            labels(&tray),
            [
                "Ready \u{2014} hold the trigger key to dictate",
                "Whispy 2.4.0",
                "Clean up the text",
                "Emojis to dictate",
                "Interface language: System",
                "Quit"
            ]
        );
        let menu = ksni::Tray::menu(&tray);
        let MenuItem::Standard(version) = &menu[2] else {
            panic!("the update row is a standard item")
        };
        assert!(!version.enabled, "the version line is grey, not clickable");
        // A check that finds nothing newer: « · up to date », still grey.
        let current = Updater::with(
            crate::update::Version(2, 6, 0),
            || crate::update::Checked::Latest(crate::update::Version(2, 6, 0)),
            |_| crate::update::Installed::Done,
        );
        current.check();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while current.row().title == "Whispy 2.6.0" {
            assert!(std::time::Instant::now() < deadline, "no answer");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        tray.update = current.row();
        assert_eq!(labels(&tray)[1], "Whispy 2.6.0 \u{b7} up to date");
        assert!(!tray.update.enabled);
        if let MenuItem::Standard(quit_item) = &menu[6] {
            (quit_item.activate)(&mut tray);
        }
        assert!(quitted.try_recv().is_ok());
    }

    #[test]
    fn choosing_a_language_saves_it_and_redraws_the_menu_in_it() {
        let directory = std::env::temp_dir().join(format!(
            "whispy2-tray-language-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let path = directory.join("config.json");
        let (quit, _quitted) = std::sync::mpsc::channel();
        let mut tray = WhispyTray::new(
            quit,
            test_updater(),
            Settings::default(),
            Some(path.clone()),
        );
        tray.status = ready();
        let menu = ksni::Tray::menu(&tray);
        let MenuItem::SubMenu(language) = &menu[5] else {
            panic!("the language item is a submenu")
        };
        let MenuItem::RadioGroup(choices) = &language.submenu[0] else {
            panic!("the languages are a radio group")
        };
        let options: Vec<&str> = choices.options.iter().map(|o| o.label.as_str()).collect();
        assert_eq!(options, ["System", "Fran\u{e7}ais", "English"]);
        assert_eq!(choices.selected, 0);
        (choices.select)(&mut tray, 1);
        assert_eq!(tray.settings.language, Language::French);
        assert_eq!(
            labels(&tray),
            [
                "Pr\u{ea}t \u{2014} maintenez la touche de dict\u{e9}e pour dicter",
                "Whispy 2.4.0",
                "Nettoyer le texte",
                "Émojis à dicter",
                "Langue de l'interface : Fran\u{e7}ais",
                "Quitter"
            ]
        );
        let (saved, _) = crate::settings::load(&path);
        assert_eq!(saved.language, Language::French);
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn unticking_clean_up_saves_it_and_tells_the_controller() {
        let directory =
            std::env::temp_dir().join(format!("whispy2-tray-clean-{}", std::process::id()));
        let path = directory.join("config.json");
        let (quit, _quitted) = std::sync::mpsc::channel();
        let (inputs, told) = std::sync::mpsc::channel();
        let mut tray = WhispyTray::new(
            quit,
            test_updater(),
            Settings::default(),
            Some(path.clone()),
        );
        tray.inputs = Some(inputs);
        let menu = ksni::Tray::menu(&tray);
        let MenuItem::Checkmark(clean) = &menu[3] else {
            panic!("the setting is a checkmark")
        };
        assert!(clean.checked, "on by default");
        (clean.activate)(&mut tray);
        assert!(!tray.settings.clean_text);
        assert!(!crate::settings::load(&path).0.clean_text);
        assert!(matches!(told.try_recv(), Ok(Input::Settings(settings)) if !settings.clean_text));
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn an_offered_update_shows_and_installs_on_its_own_click() {
        let (quit, _quitted) = std::sync::mpsc::channel();
        let updater = test_updater();
        let mut tray = tray(quit, updater.clone());
        updater.check();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !updater.row().enabled {
            assert!(std::time::Instant::now() < deadline, "no offer");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        tray.update = updater.row();
        tray.status = ready();
        assert_eq!(
            labels(&tray),
            [
                "Ready \u{2014} hold the trigger key to dictate",
                "Update available (2.5.0)",
                "Clean up the text",
                "Emojis to dictate",
                "Interface language: System",
                "Quit"
            ]
        );
        let menu = ksni::Tray::menu(&tray);
        let MenuItem::Standard(item) = &menu[2] else {
            panic!("the update item is a standard item")
        };
        assert!(item.enabled);
        (item.activate)(&mut tray);
        // The fake install ends without a restart: the row says so (#50).
        while updater.row().transient || updater.row().enabled {
            assert!(std::time::Instant::now() < deadline, "{:?}", updater.row());
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(
            updater.row().title,
            "2.5.0 is installed \u{2014} quit and reopen Whispy to finish"
        );
    }
}
