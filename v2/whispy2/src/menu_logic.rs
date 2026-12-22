//! The pure half of the menu's behaviour: what each status means for the menu,
//! what a menu action changes in the settings file, and how a restart is
//! scripted. `mac/menu_bar.rs` only renders and dispatches.

use std::path::Path;

use whispy_core::json::Json;

use crate::i18n::Language;
use crate::keys;
use crate::menu_model::MenuAction;
use crate::settings::{Settings, Trigger, TriggerMode};

/// A settings change a menu action asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    Copy(bool),
    Mode(TriggerMode),
    Trigger(Trigger),
    TypeWhileSpeaking(bool),
    CleanText(bool),
    Language(Language),
}

impl Change {
    /// The config key it writes.
    pub fn key(&self) -> &'static str {
        match self {
            Change::Copy(_) => "copy_to_clipboard",
            Change::Mode(_) => "trigger_mode",
            Change::Trigger(_) => "trigger",
            Change::TypeWhileSpeaking(_) => "type_while_speaking",
            Change::CleanText(_) => "clean_text",
            Change::Language(_) => "language",
        }
    }

    /// The value V1 stores for it.
    pub fn value(&self) -> Json {
        match self {
            Change::Copy(copy) => Json::Bool(*copy),
            Change::Mode(mode) => Json::Text(mode.as_config().to_string()),
            Change::Trigger(trigger) => trigger.as_config(),
            Change::TypeWhileSpeaking(is_on) => Json::Bool(*is_on),
            Change::CleanText(is_on) => Json::Bool(*is_on),
            Change::Language(language) => Json::Text(language.as_config().to_string()),
        }
    }

    pub fn apply(&self, settings: &mut Settings) {
        match self {
            Change::Copy(copy) => settings.copy_to_clipboard = *copy,
            Change::Mode(mode) => settings.trigger_mode = *mode,
            Change::Trigger(trigger) => settings.trigger = *trigger,
            Change::TypeWhileSpeaking(is_on) => settings.type_while_speaking = *is_on,
            Change::CleanText(is_on) => settings.clean_text = *is_on,
            Change::Language(language) => settings.language = *language,
        }
    }
}

/// What `action` changes given the `current` settings; `None` for actions that
/// are not settings (login, restart, quit, ...) or an unknown trigger.
pub fn change_for(action: MenuAction, current: &Settings) -> Option<Change> {
    match action {
        MenuAction::ToggleCopy => Some(Change::Copy(!current.copy_to_clipboard)),
        MenuAction::ToggleMode => Some(Change::Mode(match current.trigger_mode {
            TriggerMode::Hold => TriggerMode::Toggle,
            TriggerMode::Toggle => TriggerMode::Hold,
        })),
        MenuAction::ToggleTypeWhileSpeaking => {
            Some(Change::TypeWhileSpeaking(!current.type_while_speaking))
        }
        MenuAction::ToggleCleanText => Some(Change::CleanText(!current.clean_text)),
        MenuAction::SelectTrigger(keycode) => {
            keys::is_preset(keycode).then_some(Change::Trigger(Trigger { keycode }))
        }
        MenuAction::SelectLanguage(language) => Some(Change::Language(language)),
        _ => None,
    }
}

/// Tags from here on are the corrections, by place in the dictionary: far above
/// 1000 and any keycode.
const FIRST_CORRECTION_TAG: isize = 1_000_000;

/// The menu item tag of an action, and back: AppKit hands the action target
/// only the sender, whose tag says what was chosen.
pub fn action_tag(action: MenuAction) -> isize {
    match action {
        MenuAction::ToggleCopy => 1,
        MenuAction::ToggleMode => 2,
        MenuAction::ToggleLogin => 3,
        MenuAction::OpenPermissionSettings => 4,
        MenuAction::Restart => 5,
        MenuAction::Quit => 6,
        MenuAction::ToggleTypeWhileSpeaking => 7,
        MenuAction::ToggleCleanText => 8,
        MenuAction::InstallUpdate => 9,
        MenuAction::CorrectWord => 10,
        MenuAction::SelectTrigger(keys::FN_KEYCODE) => 100,
        MenuAction::SelectLanguage(Language::System) => 200,
        MenuAction::SelectLanguage(Language::French) => 201,
        MenuAction::SelectLanguage(Language::English) => 202,
        MenuAction::RemoveCorrection(index) => FIRST_CORRECTION_TAG + index as isize,
        MenuAction::SelectTrigger(keycode) => 1000 + keycode as isize,
    }
}

pub fn tag_action(tag: isize) -> Option<MenuAction> {
    Some(match tag {
        1 => MenuAction::ToggleCopy,
        2 => MenuAction::ToggleMode,
        3 => MenuAction::ToggleLogin,
        4 => MenuAction::OpenPermissionSettings,
        5 => MenuAction::Restart,
        6 => MenuAction::Quit,
        7 => MenuAction::ToggleTypeWhileSpeaking,
        8 => MenuAction::ToggleCleanText,
        9 => MenuAction::InstallUpdate,
        10 => MenuAction::CorrectWord,
        100 => MenuAction::SelectTrigger(keys::FN_KEYCODE),
        200 => MenuAction::SelectLanguage(Language::System),
        201 => MenuAction::SelectLanguage(Language::French),
        202 => MenuAction::SelectLanguage(Language::English),
        tag if tag >= FIRST_CORRECTION_TAG => {
            MenuAction::RemoveCorrection((tag - FIRST_CORRECTION_TAG) as usize)
        }
        tag if tag >= 1000 => MenuAction::SelectTrigger((tag - 1000) as i64),
        _ => return None,
    })
}

/// What the restart relaunches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Relaunch<'a> {
    /// The installed bundle, through `open`.
    Bundle(&'a Path),
    /// A bare executable (a cargo build), executed directly.
    Executable(&'a Path),
}

/// How long the waiter lets the old process free the socket: 50 x 0.1 s.
const WAIT_STEPS: u32 = 50;
/// How long the waiter then lets the old process exit: 100 x 0.1 s.
const EXIT_STEPS: u32 = 100;

/// The arguments of `/bin/sh` for a detached restart: wait until nothing
/// answers on the control socket (capped at 5 s), then until the process
/// `pid` is gone (capped at 10 s), then start the new instance.
///
/// The socket goes first on Quit, before the models are freed: `open` on a
/// bundle whose process still runs only activates that dying instance (#98).
/// The paths are positional parameters, never part of the script text.
pub fn restart_command(socket: Option<&Path>, pid: Option<u32>, target: Relaunch) -> Vec<String> {
    let script = format!(
        "n=0; if [ -n \"$1\" ]; then while [ \"$n\" -lt {WAIT_STEPS} ] && \
         printf 'status\\n' | nc -w 1 -U \"$1\" >/dev/null 2>&1; do n=$((n+1)); sleep 0.1; done; fi; \
         n=0; if [ -n \"$4\" ]; then while [ \"$n\" -lt {EXIT_STEPS} ] && \
         kill -0 \"$4\" 2>/dev/null; do n=$((n+1)); sleep 0.1; done; fi; \
         if [ \"$3\" = open ]; then exec open \"$2\"; else exec \"$2\"; fi"
    );
    let (path, kind) = match target {
        Relaunch::Bundle(path) => (path, "open"),
        Relaunch::Executable(path) => (path, "exec"),
    };
    vec![
        "-c".to_string(),
        script,
        "whispy2-restart".to_string(),
        socket.map(|s| s.display().to_string()).unwrap_or_default(),
        path.display().to_string(),
        kind.to_string(),
        pid.map(|pid| pid.to_string()).unwrap_or_default(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actions_map_to_v1s_config_keys_and_values() {
        let settings = Settings::default();
        let copy = change_for(MenuAction::ToggleCopy, &settings).unwrap();
        assert_eq!(
            (copy.key(), copy.value()),
            ("copy_to_clipboard", Json::Bool(false))
        );
        let mode = change_for(MenuAction::ToggleMode, &settings).unwrap();
        assert_eq!(
            (mode.key(), mode.value()),
            ("trigger_mode", Json::Text("toggle".into()))
        );
        let right_command = change_for(MenuAction::SelectTrigger(54), &settings).unwrap();
        assert_eq!(
            (right_command.key(), right_command.value()),
            ("trigger", Json::Int(54))
        );
        let fn_key = change_for(MenuAction::SelectTrigger(keys::FN_KEYCODE), &settings).unwrap();
        assert_eq!(fn_key.value(), Json::Null);
        let live_typing = change_for(MenuAction::ToggleTypeWhileSpeaking, &settings).unwrap();
        assert_eq!(
            (live_typing.key(), live_typing.value()),
            ("type_while_speaking", Json::Bool(false))
        );
        let english = change_for(MenuAction::SelectLanguage(Language::English), &settings).unwrap();
        assert_eq!(
            (english.key(), english.value()),
            ("language", Json::Text("en".into()))
        );
        let mut forced = settings.clone();
        english.apply(&mut forced);
        assert_eq!(forced.language, Language::English);
        assert!(change_for(MenuAction::Quit, &settings).is_none());
        assert!(change_for(MenuAction::SelectTrigger(7), &settings).is_none());
    }

    #[test]
    fn a_change_updates_the_settings_it_describes() {
        let mut settings = Settings::default();
        Change::Copy(false).apply(&mut settings);
        Change::Mode(TriggerMode::Toggle).apply(&mut settings);
        change_for(MenuAction::SelectTrigger(61), &settings)
            .unwrap()
            .apply(&mut settings);
        assert!(!settings.copy_to_clipboard);
        assert_eq!(settings.trigger_mode, TriggerMode::Toggle);
        assert_eq!(settings.trigger.keycode, 61);
        // Toggling again goes back.
        assert_eq!(
            change_for(MenuAction::ToggleMode, &settings),
            Some(Change::Mode(TriggerMode::Hold))
        );
    }

    #[test]
    fn type_while_speaking_toggles_only_its_own_setting() {
        let before = Settings::default();
        let mut after = before.clone();
        let change = change_for(MenuAction::ToggleTypeWhileSpeaking, &before).unwrap();
        change.apply(&mut after);
        assert_eq!(
            after,
            Settings {
                type_while_speaking: false,
                ..before.clone()
            }
        );
        // Toggling again turns it back on.
        assert_eq!(
            change_for(MenuAction::ToggleTypeWhileSpeaking, &after),
            Some(Change::TypeWhileSpeaking(true))
        );
    }

    #[test]
    fn clean_text_toggles_only_its_own_setting() {
        let mut settings = Settings::default();
        let change = change_for(MenuAction::ToggleCleanText, &settings).unwrap();
        assert_eq!(
            (change.key(), change.value()),
            ("clean_text", Json::Bool(false))
        );
        change.apply(&mut settings);
        assert_eq!(
            settings,
            Settings {
                clean_text: false,
                ..Settings::default()
            }
        );
    }

    #[test]
    fn tags_round_trip() {
        for action in [
            MenuAction::ToggleCopy,
            MenuAction::ToggleMode,
            MenuAction::ToggleLogin,
            MenuAction::OpenPermissionSettings,
            MenuAction::Restart,
            MenuAction::Quit,
            MenuAction::ToggleTypeWhileSpeaking,
            MenuAction::ToggleCleanText,
            MenuAction::InstallUpdate,
            MenuAction::CorrectWord,
            MenuAction::RemoveCorrection(0),
            MenuAction::RemoveCorrection(4_321),
            MenuAction::SelectTrigger(keys::FN_KEYCODE),
            MenuAction::SelectTrigger(54),
            MenuAction::SelectTrigger(105),
            MenuAction::SelectLanguage(Language::System),
            MenuAction::SelectLanguage(Language::French),
            MenuAction::SelectLanguage(Language::English),
        ] {
            assert_eq!(tag_action(action_tag(action)), Some(action));
        }
        assert_eq!(tag_action(0), None);
    }

    #[test]
    fn the_restart_waits_then_opens_the_bundle_or_runs_the_executable() {
        let bundle = restart_command(
            Some(Path::new("/tmp/a b.sock")),
            Some(42),
            Relaunch::Bundle(Path::new("/Applications/Whispy V2.app")),
        );
        assert_eq!(bundle[0], "-c");
        assert_eq!(
            &bundle[3..],
            ["/tmp/a b.sock", "/Applications/Whispy V2.app", "open", "42"]
        );
        assert!(bundle[1].contains("nc -w 1 -U"));
        assert!(bundle[1].contains("kill -0"));
        let exe = restart_command(None, None, Relaunch::Executable(Path::new("/x/whispy2")));
        assert_eq!(&exe[3..], ["", "/x/whispy2", "exec", ""]);
    }

    #[test]
    fn the_restart_script_runs_the_target_after_the_wait() {
        let directory =
            std::env::temp_dir().join(format!("whispy2-restart-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let marker = directory.join("started");
        let target = directory.join("target.sh");
        std::fs::write(
            &target,
            format!("#!/bin/sh\ntouch '{}'\n", marker.display()),
        )
        .unwrap();
        std::fs::set_permissions(&target, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .unwrap();
        // Nothing listens on this socket: the wait ends at once.
        let args = restart_command(
            Some(&directory.join("none.sock")),
            None,
            Relaunch::Executable(&target),
        );
        let status = std::process::Command::new("/bin/sh")
            .args(&args)
            .status()
            .unwrap();
        assert!(status.success());
        assert!(marker.exists());
        let _ = std::fs::remove_dir_all(&directory);
    }

    /// #98: the socket is freed before the process exits. The waiter must not
    /// start the new instance while the old process still runs.
    #[test]
    fn the_restart_waits_for_the_old_process_to_exit() {
        let directory =
            std::env::temp_dir().join(format!("whispy2-restart-pid-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let marker = directory.join("started");
        let target = directory.join("target.sh");
        std::fs::write(
            &target,
            format!("#!/bin/sh\ntouch '{}'\n", marker.display()),
        )
        .unwrap();
        std::fs::set_permissions(&target, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .unwrap();
        // The "old process": alive while the socket is already gone.
        let mut old = std::process::Command::new("/bin/sleep")
            .arg("1")
            .spawn()
            .unwrap();
        let args = restart_command(
            Some(&directory.join("none.sock")),
            Some(old.id()),
            Relaunch::Executable(&target),
        );
        let mut waiter = std::process::Command::new("/bin/sh")
            .args(&args)
            .spawn()
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(500));
        assert!(!marker.exists(), "started while the old process still ran");
        old.wait().unwrap();
        assert!(waiter.wait().unwrap().success());
        assert!(marker.exists());
        let _ = std::fs::remove_dir_all(&directory);
    }
}
