//! The menu as data: V1's `_build_menu`, without AppKit.
//!
//! [`build`] turns a [`MenuInput`] into an ordered list of [`MenuRow`]s that
//! `mac/menu_bar.rs` renders as `NSMenuItem`s. Keeping the order, titles and
//! check states here makes the "menu matches V1" scenario a plain unit test.
//! The module also holds V1's status-line precedence, System Settings URLs
//! and alert texts, all ported verbatim from `src/whispy/ui/menu_bar.py`. Every text is drawn through [`crate::i18n`],
//! in the language in force when the menu is built.

use whispy_core::clean::EMOJIS;
use whispy_core::Dictionary;

use crate::i18n::{fill, tr, Language, Text};
use crate::keys;
use crate::theme::{check_title, section_title, status_title, toggle_title, Title};

/// Whispy's version, as the last release tag stamped it into Cargo.toml
/// (scripts/release.py, run by the release workflow on every feat or fix).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The menu's first row: « Whispy 2.1.0 · voice dictation ».
pub fn header_title() -> String {
    fill(Text::MenuHeader, &[("version", VERSION)])
}

/// What a menu item does when chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuAction {
    ToggleCopy,
    ToggleMode,
    ToggleTypeWhileSpeaking,
    ToggleCleanText,
    /// A preset of [`keys::PRESETS`], by keycode.
    SelectTrigger(i64),
    /// « Interface language: System / Français / English ».
    SelectLanguage(Language),
    /// « Correct this word… »: opens the small window.
    CorrectWord,
    /// « Remove », under a correction of « My dictionary »: its place in the list.
    RemoveCorrection(usize),
    ToggleLogin,
    OpenPermissionSettings,
    /// « Update available (X.Y.Z) »: installs it.
    InstallUpdate,
    Restart,
    Quit,
}

/// What a row is, and what it carries beyond its title.
#[derive(Debug, Clone, PartialEq)]
pub enum RowKind {
    /// Disabled caption at the top.
    Header,
    /// Disabled status line.
    Status,
    /// The « Missing permission » item, hidden until a permission alert.
    PermissionWarning {
        visible: bool,
    },
    Separator,
    /// Disabled section header.
    Section,
    Toggle {
        action: MenuAction,
        checked: bool,
    },
    Submenu {
        items: Vec<MenuRow>,
    },
    Choice {
        action: MenuAction,
        checked: bool,
    },
    Action {
        action: MenuAction,
        key_equivalent: Option<&'static str>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct MenuRow {
    pub kind: RowKind,
    pub title: Title,
    pub enabled: bool,
}

impl MenuRow {
    fn new(kind: RowKind, title: Title, enabled: bool) -> MenuRow {
        MenuRow {
            kind,
            title,
            enabled,
        }
    }
}

/// How « Start at login » appears.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoginRow {
    /// No row at all.
    Hidden,
    /// Shown disabled: not running from the installed app.
    Unavailable,
    On,
    Off,
    /// Registered but waiting for the user's approval in System Settings. V1
    /// has no such state; shown as an unticked toggle that says so.
    NeedsApproval,
}

/// Everything the menu depends on, free of controller types.
#[derive(Debug, Clone, PartialEq)]
pub struct MenuInput {
    /// The status line text (see [`crate::controller::Activity::menu_text`]).
    pub status_text: String,
    pub copy_to_clipboard: bool,
    pub toggle_mode: bool,
    /// V1's `type_while_speaking`. Like V1, the row shows the setting alone:
    /// it only acts in toggle mode, and V1 does not flag it in hold mode.
    pub type_while_speaking: bool,
    pub clean_text: bool,
    /// The configured trigger's keycode ([`keys::FN_KEYCODE`] for Fn).
    pub trigger_keycode: i64,
    /// The label shown in « Trigger: <label> » (see [`keys::label`]).
    pub trigger_label: String,
    /// The `language` setting, checked in « Language: … ».
    pub language: Language,
    /// The user's corrections, listed in « My dictionary ».
    pub dictionary: Dictionary,
    /// No dictation is under way: its text and the correction would meet in
    /// the clipboard.
    pub can_correct: bool,
    pub login: LoginRow,
    pub permission_warning: bool,
    /// The update row (see [`crate::update`]): a grey status line at rest.
    pub update: crate::update::Row,
    pub dark: bool,
}

/// The menu, top to bottom, as V1's `_build_menu` lays it out.
pub fn build(input: &MenuInput) -> Vec<MenuRow> {
    let _ = input.dark; // The colour is applied by the renderer from `theme::accent`.
    let mut rows = vec![
        MenuRow::new(RowKind::Header, Title::plain(header_title()), false),
        MenuRow::new(RowKind::Status, status_title(&input.status_text), false),
        MenuRow::new(
            RowKind::PermissionWarning {
                visible: input.permission_warning,
            },
            Title::plain(tr(Text::MenuPermissionWarning)),
            true,
        ),
        separator(),
        MenuRow::new(
            RowKind::Action {
                action: MenuAction::CorrectWord,
                key_equivalent: None,
            },
            Title::plain(tr(Text::MenuCorrectWord)),
            input.can_correct,
        ),
        dictionary_row(&input.dictionary),
        emojis_row(input.clean_text),
        separator(),
        MenuRow::new(
            RowKind::Section,
            section_title(tr(Text::MenuSettings)),
            false,
        ),
        toggle(
            tr(Text::MenuCopyToClipboard),
            input.copy_to_clipboard,
            MenuAction::ToggleCopy,
        ),
        toggle(
            tr(Text::MenuToggleMode),
            input.toggle_mode,
            MenuAction::ToggleMode,
        ),
        toggle(
            tr(Text::MenuTypeWhileSpeaking),
            input.type_while_speaking,
            MenuAction::ToggleTypeWhileSpeaking,
        ),
        toggle(
            tr(Text::MenuCleanText),
            input.clean_text,
            MenuAction::ToggleCleanText,
        ),
    ];

    let items = keys::PRESETS
        .iter()
        .map(|&(label, keycode)| {
            let checked = keycode == input.trigger_keycode;
            MenuRow::new(
                RowKind::Choice {
                    action: MenuAction::SelectTrigger(keycode),
                    checked,
                },
                check_title(tr(label), checked),
                true,
            )
        })
        .collect();
    rows.push(MenuRow::new(
        RowKind::Submenu { items },
        Title::plain(fill(Text::MenuTrigger, &[("key", &input.trigger_label)])),
        true,
    ));
    rows.push(language_row(input.language));

    match input.login {
        LoginRow::Hidden => {}
        LoginRow::Unavailable => rows.push(MenuRow::new(
            RowKind::Toggle {
                action: MenuAction::ToggleLogin,
                checked: false,
            },
            Title::plain(tr(Text::MenuStartAtLoginUnavailable)),
            false,
        )),
        LoginRow::On => rows.push(toggle(
            tr(Text::MenuStartAtLogin),
            true,
            MenuAction::ToggleLogin,
        )),
        LoginRow::Off => rows.push(toggle(
            tr(Text::MenuStartAtLogin),
            false,
            MenuAction::ToggleLogin,
        )),
        LoginRow::NeedsApproval => rows.push(toggle(
            tr(Text::MenuStartAtLoginNeedsApproval),
            false,
            MenuAction::ToggleLogin,
        )),
    }

    rows.push(separator());
    rows.push(update_row(&input.update));
    rows.push(MenuRow::new(
        RowKind::Action {
            action: MenuAction::Restart,
            key_equivalent: None,
        },
        Title::plain(tr(Text::MenuRestart)),
        true,
    ));
    rows.push(MenuRow::new(
        RowKind::Action {
            action: MenuAction::Quit,
            key_equivalent: Some("q"),
        },
        Title::plain(tr(Text::MenuQuit)),
        true,
    ));
    rows
}

/// « My dictionary »: each correction opens on « Remove ».
fn dictionary_row(dictionary: &Dictionary) -> MenuRow {
    let mut items: Vec<MenuRow> = dictionary
        .entries()
        .iter()
        .enumerate()
        .map(|(index, entry)| {
            let remove = MenuRow::new(
                RowKind::Action {
                    action: MenuAction::RemoveCorrection(index),
                    key_equivalent: None,
                },
                Title::plain(tr(Text::MenuRemove)),
                true,
            );
            MenuRow::new(
                RowKind::Submenu {
                    items: vec![remove],
                },
                Title::plain(format!("{} \u{2192} {}", entry.heard, entry.written)),
                true,
            )
        })
        .collect();
    if items.is_empty() {
        items.push(MenuRow::new(
            RowKind::Status,
            Title::plain(tr(Text::MenuDictionaryEmpty)),
            false,
        ));
    }
    MenuRow::new(
        RowKind::Submenu { items },
        Title::plain(tr(Text::MenuDictionary)),
        true,
    )
}

/// What « Emojis to dictate » lists: how to say one, then each emoji and the
/// name to say (French whatever the interface's language, as it is dictated).
pub fn emoji_lines(is_cleaning: bool) -> Vec<String> {
    let how = tr(if is_cleaning {
        Text::MenuEmojisHow
    } else {
        Text::MenuEmojisOff
    });
    std::iter::once(how.to_string())
        .chain(EMOJIS.iter().map(|(e, names)| format!("{e}  {}", names[0])))
        .collect()
}

/// « Emojis to dictate »: a list to read. Its names are enabled, though a
/// click does nothing: macOS draws a disabled emoji too pale to recognise.
fn emojis_row(is_cleaning: bool) -> MenuRow {
    let items = emoji_lines(is_cleaning)
        .into_iter()
        .enumerate()
        .map(|(at, line)| MenuRow::new(RowKind::Status, Title::plain(line), at > 0))
        .collect();
    MenuRow::new(
        RowKind::Submenu { items },
        Title::plain(tr(Text::MenuEmojis)),
        true,
    )
}

/// « Interface language: System », its submenu checking the setting in force.
pub fn language_row(setting: Language) -> MenuRow {
    let items = Language::ALL
        .iter()
        .map(|&language| {
            let checked = language == setting;
            MenuRow::new(
                RowKind::Choice {
                    action: MenuAction::SelectLanguage(language),
                    checked,
                },
                check_title(language.label(), checked),
                true,
            )
        })
        .collect();
    MenuRow::new(
        RowKind::Submenu { items },
        Title::plain(fill(Text::MenuLanguage, &[("language", setting.label())])),
        true,
    )
}

/// The update row: disabled (grey) at rest and while an install runs.
pub fn update_row(row: &crate::update::Row) -> MenuRow {
    MenuRow::new(
        RowKind::Action {
            action: MenuAction::InstallUpdate,
            key_equivalent: None,
        },
        Title::plain(row.title.clone()),
        row.enabled,
    )
}

fn separator() -> MenuRow {
    MenuRow::new(RowKind::Separator, Title::plain(""), false)
}

fn toggle(text: &str, checked: bool, action: MenuAction) -> MenuRow {
    MenuRow::new(
        RowKind::Toggle { action, checked },
        toggle_title(text, checked),
        true,
    )
}

/// A System Settings privacy pane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pane {
    Microphone,
    InputMonitoring,
    Accessibility,
    Automation,
}

impl Pane {
    /// V1's `kind` strings; anything unknown falls back to Accessibility, as
    /// V1's `_SETTINGS_URLS.get(kind, accessibility)` does.
    pub fn from_kind(kind: &str) -> Pane {
        match kind {
            "microphone" => Pane::Microphone,
            "input_monitoring" => Pane::InputMonitoring,
            "automation" => Pane::Automation,
            _ => Pane::Accessibility,
        }
    }
}

/// The deep link that opens `pane`.
pub fn settings_url(pane: Pane) -> &'static str {
    match pane {
        Pane::Microphone => {
            "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone"
        }
        Pane::InputMonitoring => {
            "x-apple.systempreferences:com.apple.preference.security?Privacy_ListenEvent"
        }
        Pane::Accessibility => {
            "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility"
        }
        Pane::Automation => {
            "x-apple.systempreferences:com.apple.preference.security?Privacy_Automation"
        }
    }
}

/// A notification titled « Whispy ». `pane` is set for permission alerts: they
/// also reveal the warning item and point its click at that pane.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alert {
    pub subtitle: String,
    pub message: String,
    pub pane: Option<Pane>,
}

impl Alert {
    fn new(subtitle: Text, message: String, pane: Option<Pane>) -> Alert {
        Alert {
            subtitle: tr(subtitle).to_string(),
            message,
            pane,
        }
    }

    /// A startup probe reported an explicit denial; `kind` is V1's string.
    pub fn missing_permission(kind: &str, message: &str) -> Alert {
        Alert::new(
            Text::AlertMissingPermission,
            message.to_string(),
            Some(Pane::from_kind(kind)),
        )
    }

    pub fn cannot_type(message: &str) -> Alert {
        Alert::new(
            Text::AlertCannotType,
            message.to_string(),
            Some(Pane::Accessibility),
        )
    }

    /// This desktop lets no program type: the text waits on the clipboard.
    pub fn text_copied(message: &str) -> Alert {
        Alert::new(Text::AlertTextCopied, message.to_string(), None)
    }

    /// The text was neither typed nor copied (Linux: no permission to grant).
    pub fn not_inserted(message: &str) -> Alert {
        Alert::new(Text::AlertCannotType, message.to_string(), None)
    }

    /// First launch: the models are being fetched, dictation waits for them.
    pub fn downloading_models(megabytes: u64) -> Alert {
        Alert::new(
            Text::AlertDownloadingModels,
            fill(
                Text::AlertDownloadingModelsMessage,
                &[("megabytes", &megabytes.to_string())],
            ),
            None,
        )
    }

    /// Only the macOS menu has a Restart; Linux runs Whispy as a unit.
    pub fn model_failed(message: &str) -> Alert {
        let retry = if cfg!(target_os = "macos") {
            Text::RetryFromMenu
        } else {
            Text::RetryFromUnit
        };
        Alert::new(
            Text::AlertModelFailed,
            fill(
                Text::AlertModelFailedMessage,
                &[("message", message), ("retry", tr(retry))],
            ),
            None,
        )
    }

    pub fn no_microphone(message: &str) -> Alert {
        Alert::new(
            Text::AlertNoMicrophone,
            fill(Text::AlertNoMicrophoneMessage, &[("message", message)]),
            None,
        )
    }

    /// The microphone does not open, and `remedy` says what to do about it.
    pub fn microphone_out_of_reach(remedy: &str) -> Alert {
        Alert::new(Text::AlertNoMicrophone, remedy.to_string(), None)
    }

    pub fn microphone_heard_nothing(message: &str) -> Alert {
        Alert::new(Text::AlertHeardNothing, message.to_string(), None)
    }

    pub fn dictation_stopped(message: &str) -> Alert {
        Alert::new(Text::AlertDictationStopped, message.to_string(), None)
    }

    /// Linux: the trigger key cannot be listened to; `message` says why and what still works.
    pub fn trigger_key_unavailable(message: &str) -> Alert {
        Alert::new(Text::AlertTriggerKeyUnavailable, message.to_string(), None)
    }

    /// Linux: the tray icon could not start; Whispy runs on without it.
    pub fn tray_unavailable(reason: &str) -> Alert {
        Alert::new(
            Text::AlertTrayUnavailable,
            fill(Text::AlertTrayUnavailableMessage, &[("reason", reason)]),
            None,
        )
    }

    pub fn model_still_loading() -> Alert {
        Alert::new(
            Text::AlertModelStillLoading,
            tr(Text::AlertModelStillLoadingMessage).to_string(),
            None,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn idle_input() -> MenuInput {
        MenuInput {
            status_text: "Ready".into(),
            copy_to_clipboard: true,
            toggle_mode: false,
            type_while_speaking: true,
            clean_text: true,
            trigger_keycode: keys::FN_KEYCODE,
            trigger_label: keys::label(keys::FN_KEYCODE),
            language: Language::System,
            dictionary: Dictionary::default(),
            can_correct: true,
            login: LoginRow::Hidden,
            permission_warning: false,
            update: crate::update::Row {
                title: "Whispy 2.6.0 \u{b7} up to date".into(),
                enabled: false,
                transient: false,
            },
            dark: true,
        }
    }

    #[test]
    fn the_first_launch_download_says_its_size_and_when_dictation_works() {
        let alert = Alert::downloading_models(1158);
        assert_eq!(alert.subtitle, "Downloading the speech models");
        assert!(alert.message.contains("1158 MB"));
        assert!(alert.message.contains("Ready"));
        assert_eq!(alert.pane, None);
    }

    #[test]
    fn the_header_names_the_version_of_the_last_release() {
        // scripts/release.py stamps the same version into the crate and the
        // website's menu demo on each release; the menu shows the crate's.
        let website = include_str!("../../../website/index.html");
        let stamped = website
            .split("<div class=\"dd-header\">Whispy ")
            .nth(1)
            .and_then(|rest| rest.split(' ').next())
            .expect("website/index.html states the version");
        assert_eq!(VERSION, stamped);
        assert_eq!(
            build(&idle_input())[0].title.text,
            format!("Whispy {stamped} \u{b7} voice dictation")
        );
    }

    #[test]
    fn menu_matches_v1() {
        let rows = build(&idle_input());
        let titles: Vec<&str> = rows.iter().map(|r| r.title.text.as_str()).collect();
        assert_eq!(
            titles,
            [
                header_title().as_str(),
                "●  Ready",
                "\u{26a0} Missing permission \u{2014} fix in System Settings\u{2026}",
                "",
                "Correct this word\u{2026}",
                "My dictionary",
                "Emojis to dictate",
                "",
                "SETTINGS",
                "Copy to clipboard   ✓",
                "Toggle mode",
                "Type while speaking   ✓",
                "Clean up the text   ✓",
                "Trigger: Fn",
                "Interface language: System",
                "",
                "Whispy 2.6.0 \u{b7} up to date",
                "Restart",
                "Quit",
            ]
        );
        assert_eq!(rows[2].kind, RowKind::PermissionWarning { visible: false });
        assert!(!rows[0].enabled && !rows[1].enabled && !rows[8].enabled);
        assert!(!rows[16].enabled, "the version line is grey");
        assert_eq!(
            rows[11].kind,
            RowKind::Toggle {
                action: MenuAction::ToggleTypeWhileSpeaking,
                checked: true
            }
        );
        assert_eq!(
            rows[18].kind,
            RowKind::Action {
                action: MenuAction::Quit,
                key_equivalent: Some("q")
            }
        );
    }

    #[test]
    fn the_language_submenu_offers_system_french_english_and_checks_the_setting() {
        let mut input = idle_input();
        input.language = Language::English;
        let row = &build(&input)[14];
        assert_eq!(row.title.text, "Interface language: English");
        let RowKind::Submenu { items } = &row.kind else {
            panic!("not a submenu")
        };
        let titles: Vec<&str> = items.iter().map(|r| r.title.text.as_str()).collect();
        assert_eq!(titles, ["      System", "      Français", "✓  English"]);
        assert_eq!(
            items[1].kind,
            RowKind::Choice {
                action: MenuAction::SelectLanguage(Language::French),
                checked: false
            }
        );
    }

    #[test]
    fn in_french_every_row_of_the_menu_is_french() {
        use crate::i18n::{set, Lang};
        set(Lang::Fr);
        let mut input = idle_input();
        input.login = LoginRow::On;
        input.update = crate::update::Row {
            title: crate::update::texts::available(crate::update::Version(2, 6, 0)),
            enabled: true,
            transient: false,
        };
        input.status_text = crate::controller::Activity::Ready(crate::settings::TriggerMode::Hold)
            .menu_text()
            .to_string();
        input.trigger_label = keys::label(54);
        let rows = build(&input);
        let titles: Vec<&str> = rows.iter().map(|r| r.title.text.as_str()).collect();
        assert_eq!(
            titles,
            [
                format!("Whispy {VERSION} \u{b7} dictée vocale").as_str(),
                "●  Prêt",
                "\u{26a0} Autorisation manquante \u{2014} à corriger dans Réglages Système\u{2026}",
                "",
                "Corriger ce mot\u{2026}",
                "Mon dictionnaire",
                "Émojis à dicter",
                "",
                "RÉGLAGES",
                "Copier dans le presse-papiers   ✓",
                "Mode bascule",
                "Écrire pendant la dictée   ✓",
                "Nettoyer le texte   ✓",
                "Touche : Commande droite",
                "Langue de l'interface : Système",
                "Ouvrir à la connexion   ✓",
                "",
                "Mise à jour disponible (2.6.0)",
                "Redémarrer",
                "Quitter",
            ]
        );
        let RowKind::Submenu { items } = &rows[14].kind else {
            panic!("not a submenu")
        };
        let languages: Vec<&str> = items.iter().map(|r| r.title.text.as_str()).collect();
        assert_eq!(languages, ["✓  Système", "      Français", "      English"]);
        assert_eq!(
            Alert::model_still_loading().subtitle,
            "Modèle en cours de chargement"
        );
        // Choosing English redraws the same menu in English, without a restart.
        set(Lang::En);
        assert_eq!(build(&input)[18].title.text, "Restart");
    }

    #[test]
    fn my_dictionary_lists_the_corrections_and_each_can_be_removed() {
        let mut input = idle_input();
        let entries = |input: &MenuInput| {
            let row = build(input).swap_remove(5);
            assert_eq!(row.title.text, "My dictionary");
            let RowKind::Submenu { items } = row.kind else {
                panic!("not a submenu")
            };
            items
        };
        let empty = entries(&input);
        assert_eq!(empty[0].title.text, "No correction yet");
        assert!(!empty[0].enabled && empty.len() == 1);
        input.dictionary.add("cloud code", "Claude Code");
        input.dictionary.add("omlet", "Omelette");
        let items = entries(&input);
        let titles: Vec<&str> = items.iter().map(|r| r.title.text.as_str()).collect();
        assert_eq!(titles, ["cloud code → Claude Code", "omlet → Omelette"]);
        let RowKind::Submenu { items: choices } = &items[1].kind else {
            panic!("not a submenu")
        };
        assert_eq!(choices[0].title.text, "Remove");
        assert_eq!(
            choices[0].kind,
            RowKind::Action {
                action: MenuAction::RemoveCorrection(1),
                key_equivalent: None
            }
        );
    }

    #[test]
    fn the_menu_says_how_to_dictate_every_emoji() {
        let mut input = idle_input();
        let list = |input: &MenuInput| {
            let row = build(input).swap_remove(6);
            assert_eq!(row.title.text, "Emojis to dictate");
            let RowKind::Submenu { items } = row.kind else {
                panic!("not a submenu")
            };
            items
        };
        let items = list(&input);
        assert_eq!(
            items[0].title.text,
            "Say « émoji », then a name, in French:"
        );
        assert!(!items[0].enabled && items[1].enabled);
        assert_eq!(items[1].title.text, "😉  clin d'œil");
        assert_eq!(items.len(), 1 + EMOJIS.len());
        // Every name listed writes its emoji.
        for item in &items[1..] {
            let (emoji, name) = item.title.text.split_once("  ").unwrap();
            let said = format!("Merci, émoji {name}.");
            let written = whispy_core::clean::clean(&said);
            assert!(written.contains(emoji), "{said} -> {written}");
        }
        input.clean_text = false;
        assert_eq!(
            list(&input)[0].title.text,
            "Tick « Clean up the text » to dictate them"
        );
    }

    #[test]
    fn no_word_is_corrected_while_a_dictation_is_under_way() {
        let mut input = idle_input();
        assert!(build(&input)[4].enabled);
        input.can_correct = false;
        assert!(!build(&input)[4].enabled);
    }

    #[test]
    fn trigger_submenu_checks_the_active_preset() {
        let RowKind::Submenu { items } = &build(&idle_input())[13].kind else {
            panic!("not a submenu")
        };
        let titles: Vec<&str> = items.iter().map(|r| r.title.text.as_str()).collect();
        assert_eq!(
            titles,
            [
                "✓  Fn",
                "      Right Command",
                "      Right Option",
                "      F13"
            ]
        );
        assert_eq!(
            items[1].kind,
            RowKind::Choice {
                action: MenuAction::SelectTrigger(54),
                checked: false
            }
        );
        assert_eq!(
            items[0].kind,
            RowKind::Choice {
                action: MenuAction::SelectTrigger(keys::FN_KEYCODE),
                checked: true
            }
        );
    }

    #[test]
    fn login_row_follows_its_state() {
        let mut i = idle_input();
        let tail = |i: &MenuInput| {
            build(i)
                .into_iter()
                .map(|r| r.title.text)
                .collect::<Vec<_>>()
        };
        assert!(!tail(&i).iter().any(|t| t.starts_with("Start at login")));
        i.login = LoginRow::Unavailable;
        let rows = build(&i);
        assert_eq!(
            rows[15].title.text,
            "Start at login (needs the installed app)"
        );
        assert!(!rows[15].enabled);
        i.login = LoginRow::On;
        assert_eq!(build(&i)[15].title.text, "Start at login   ✓");
        i.login = LoginRow::Off;
        assert_eq!(build(&i)[15].title.text, "Start at login");
    }

    #[test]
    fn type_while_speaking_row_follows_the_setting() {
        let mut i = idle_input();
        i.type_while_speaking = false;
        let row = &build(&i)[11];
        assert_eq!(row.title.text, "Type while speaking");
        assert_eq!(
            row.kind,
            RowKind::Toggle {
                action: MenuAction::ToggleTypeWhileSpeaking,
                checked: false
            }
        );
    }

    #[test]
    fn clean_text_row_follows_the_setting() {
        let mut i = idle_input();
        i.clean_text = false;
        let row = &build(&i)[12];
        assert_eq!(row.title.text, "Clean up the text");
        assert_eq!(
            row.kind,
            RowKind::Toggle {
                action: MenuAction::ToggleCleanText,
                checked: false
            }
        );
    }

    #[test]
    fn the_update_row_is_a_grey_status_line_until_an_offer_installs_on_click() {
        use crate::update::Row;
        let mut input = idle_input();
        let rows = build(&input);
        let titles: Vec<&str> = rows.iter().map(|r| r.title.text.as_str()).collect();
        assert_eq!(
            &titles[titles.len() - 3..],
            ["Whispy 2.6.0 \u{b7} up to date", "Restart", "Quit"]
        );
        assert!(
            !rows[rows.len() - 3].enabled,
            "up to date: grey, not clickable"
        );
        input.update = Row {
            title: "Update available (2.5.0)".into(),
            enabled: true,
            transient: false,
        };
        let rows = build(&input);
        let titles: Vec<&str> = rows.iter().map(|r| r.title.text.as_str()).collect();
        assert_eq!(
            &titles[titles.len() - 3..],
            ["Update available (2.5.0)", "Restart", "Quit"]
        );
        let offer = update_row(&input.update);
        assert_eq!(offer.title.text, "Update available (2.5.0)");
        assert!(offer.enabled);
        assert_eq!(
            offer.kind,
            RowKind::Action {
                action: MenuAction::InstallUpdate,
                key_equivalent: None
            }
        );
        let busy = update_row(&Row {
            title: "Updating to 2.5.0\u{2026}".into(),
            enabled: false,
            transient: true,
        });
        assert!(!busy.enabled);
    }

    #[test]
    fn permission_warning_is_visible_when_flagged() {
        let mut i = idle_input();
        i.permission_warning = true;
        assert_eq!(
            build(&i)[2].kind,
            RowKind::PermissionWarning { visible: true }
        );
    }

    #[test]
    fn appearance_switch_changes_the_accent() {
        use crate::theme::accent;
        let mut i = idle_input();
        let dark = build(&i);
        i.dark = false;
        let light = build(&i);
        // The model is the same; the renderer picks the colour from `dark`.
        assert_eq!(dark, light);
        assert_ne!(accent(true), accent(false));
        assert_eq!(accent(false), (0x1C, 0x9A, 0x7F));
    }

    #[test]
    fn settings_url_per_pane() {
        assert!(settings_url(Pane::Microphone).ends_with("?Privacy_Microphone"));
        assert!(settings_url(Pane::InputMonitoring).ends_with("?Privacy_ListenEvent"));
        assert!(settings_url(Pane::Accessibility).ends_with("?Privacy_Accessibility"));
        assert!(settings_url(Pane::Automation).ends_with("?Privacy_Automation"));
        assert!(settings_url(Pane::Automation)
            .starts_with("x-apple.systempreferences:com.apple.preference.security?"));
        assert_eq!(Pane::from_kind("bogus"), Pane::Accessibility);
    }

    #[test]
    fn alerts_carry_v1_texts() {
        let a = Alert::missing_permission("microphone", "Mic denied");
        assert_eq!(
            (a.subtitle.as_str(), a.message.as_str(), a.pane),
            ("Missing permission", "Mic denied", Some(Pane::Microphone))
        );
        assert_eq!(Alert::cannot_type("x").pane, Some(Pane::Accessibility));
        assert_eq!(
            Alert::model_failed("offline").message,
            if cfg!(target_os = "macos") {
                "offline \u{2014} to try again, choose Restart in the Whispy menu."
            } else {
                "offline \u{2014} to try again, run: systemctl --user restart whispy2."
            }
        );
        assert_eq!(
            Alert::no_microphone("none").message,
            "none \u{2014} check your input device, then try again."
        );
        assert_eq!(
            Alert::microphone_heard_nothing("m").subtitle,
            "Microphone heard nothing"
        );
        assert_eq!(Alert::dictation_stopped("m").subtitle, "Dictation stopped");
        let l = Alert::model_still_loading();
        assert_eq!(l.subtitle, "Model still loading");
        assert_eq!(l.pane, None);
    }
}
