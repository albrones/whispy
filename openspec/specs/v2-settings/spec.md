# v2-settings Specification

## Purpose
Lets the Rust app use V1's settings: the same file, the same keys and the same
defaults. The user's choices then carry over in both directions, from V1 to the
Rust app and back.

## Requirements

### Requirement: V2 reads V1's config file
V2 SHALL read `~/.config/whispy/config.json` at startup and SHALL take seven keys from it: V1's `copy_to_clipboard`, `trigger_mode`, `trigger` and `type_while_speaking`, with V1's defaults (`true`, `"hold"`, `null` meaning Fn, `true`), and its own `clean_text` (default `true`), `language` (`"system"`, `"fr"` or `"en"`, default `"system"`) and `keep_lost_audio` (default `true`, see `v2-trial`). A missing file, unparseable JSON, or a value of the wrong type or outside the accepted values SHALL fall back to that key's default without failing the start, and SHALL be logged. The Omarchy dictation backend and bar panel, not the app, read and write `omarchy_trigger` (see `linux-support`). Under Linux the app reads `copy_to_clipboard` but always types the text (see `v2-linux-app`).

#### Scenario: V1's choices are picked up
- **WHEN** the file holds `{"trigger_mode": "toggle", "trigger": 61, "copy_to_clipboard": true}`
- **THEN** V2 SHALL start in toggle mode on Right Option, delivering through the clipboard

_Tier: unit — settings parser on a temporary file._

#### Scenario: A broken file does not stop the app
- **WHEN** the file holds `{"trigger_mode": "sometimes"`
- **THEN** V2 SHALL start with `hold`, Fn and clipboard delivery, and log that the file could not be used

_Tier: unit._

### Requirement: A menu change is saved without losing other keys
When the user changes a setting from the menu, V2 SHALL re-read the file and set only the changed key. It SHALL write the file atomically, through a temporary file renamed over it, with mode 0600 in a 0700 directory. Every other key and value in the file SHALL be kept unchanged, including keys V2 does not know. When the file is unreadable at save time, V2 SHALL NOT overwrite it, and SHALL log and say so.

#### Scenario: V1-only keys survive
- **WHEN** the file holds `max_chunk_s`, `vocabulary` and `start_at_login` and the user turns on Toggle mode in V2
- **THEN** the file SHALL hold `trigger_mode: "toggle"` and the three other keys with their exact previous values

_Tier: unit._

#### Scenario: An unreadable file is not replaced
- **WHEN** the file holds invalid JSON and the user turns off Copy to clipboard
- **THEN** the file SHALL be left byte-for-byte unchanged and the menu SHALL say the setting could not be saved

_Tier: unit._

### Requirement: Settings apply without a restart
A change made from the menu SHALL take effect for the next dictation. A trigger change SHALL make V2 listen to the new key and stop answering the old one, with no restart. A change made while a dictation is under way SHALL NOT alter that dictation.

#### Scenario: Switching to Right Option
- **WHEN** the user picks Right Option in the Trigger submenu
- **THEN** the next Right Option press SHALL start a dictation and an Fn press SHALL do nothing

_Tier: unit — trigger decoding; manual — real keys._

#### Scenario: A change during a dictation waits for the next one
- **WHEN** a toggle dictation that types while speaking is under way and the user turns off Copy to clipboard, turns off Toggle mode and turns off Type while speaking
- **THEN** that dictation SHALL be stopped by the next press and pasted to its end, and the next dictation SHALL be held, typed, and inserted once at its end

_Tier: unit — `controller::tests::settings_changed_during_a_dictation_wait_for_the_next_one`. The settings reach the controller through one input, `Input::Settings`, from the menu as at start-up._

### Requirement: One setting turns the cleaning of the text off
`clean_text` SHALL turn the three cleanings of `v2-transcription-core` (hesitations, corrections, emojis) on or off together, on by default. The macOS menu and the X11 tray SHALL offer it as « Clean up the text » (« Nettoyer le texte »). Off, the text SHALL be what the engine wrote, numbers in digits.

#### Scenario: Turned off between two dictations
- **WHEN** the user unticks « Clean up the text » while dictating « Euh, on se voit mardi, non, mercredi. », then dictates it again
- **THEN** the first SHALL give « On se voit mercredi. » and the second « Euh, on se voit mardi, non, mercredi. », with no restart

_Tier: unit — `controller::tests::clean_up_applies_from_the_next_dictation`; under Linux, `linux::tray::tests::unticking_clean_up_saves_it_and_tells_the_controller`._

### Requirement: Copy to clipboard pastes, and the text stays on the clipboard
With `copy_to_clipboard` true, V2 SHALL put the text on the clipboard through NSPasteboard, with no helper process, and SHALL post ⌘V on the key that gives « v » with Command held in the keyboard layout in use. The pasted text SHALL stay on the clipboard once the dictation is over, so that ⌘V pastes it again; V2 SHALL NOT put the previous clipboard back (#94; the restore #117 added took the dictated text away, #114). With `copy_to_clipboard` false, V2 SHALL type the text through key events it posts itself, each carrying its character as a Unicode string with no modifier flag, and SHALL leave the clipboard untouched, as V1 does.

#### Scenario: The dictated text stays on the clipboard
- **WHEN** the clipboard holds « mine » and a dictation pastes « dictated »
- **THEN** the clipboard SHALL still hold « dictated » after the dictation is over, and ⌘V SHALL paste it again

_Tier: unit — `mac::inserter::tests::the_dictated_text_stays_on_the_clipboard_after_the_dictation`, through `deliver` with a stand-in ⌘V; manual — a real paste, then ⌘V._

#### Scenario: A refused paste stays on the clipboard
- **WHEN** macOS refuses the posted ⌘V (no Accessibility)
- **THEN** the dictated text SHALL stay on the clipboard, for the user to paste by hand

_Tier: unit — `mac::inserter::tests::a_refused_paste_stays_on_the_clipboard`._

#### Scenario: ⌘V follows the keyboard layout
- **WHEN** the layout in use is Dvorak, or « Dvorak - QWERTY ⌘ »
- **THEN** ⌘V SHALL be posted on the « . » key of a QWERTY keyboard (kVK_ANSI_Period) for Dvorak, and on the V key (kVK_ANSI_V) for « Dvorak - QWERTY ⌘ », QWERTY and AZERTY

_Tier: unit — `tests/paste_key.rs`, on the main thread Text Input Sources require; manual — a layout switch while Whispy runs._

#### Scenario: Typed delivery keeps the clipboard
- **WHEN** `copy_to_clipboard` is false and « bonjour » is delivered
- **THEN** the inserter SHALL type « bonjour » and the clipboard SHALL hold what it held before

_Tier: unit — `strokes` in `mac/inserter.rs`; manual — real typing._

### Requirement: The interface language is a setting; the dictation language is not
The `language` setting SHALL choose the language of the app's menus, alerts, notifications and update row, and of the Omarchy panel, which follows the `lang` of the socket's `status`: `system` SHALL give French when the system is in French (macOS: the first preferred language; Linux: `LC_ALL`, `LC_MESSAGES`, then `LANG`) and English otherwise; `fr` and `en` SHALL force one. The menu SHALL offer it as « Interface language: <System, Français or English> », a submenu that checks the setting in force; a choice SHALL be saved like any menu change and take effect at once, the menu redrawn in that language. It SHALL NOT change the dictation: the engines detect the spoken language on their own (whisper is given `auto`, never a forced language), and spoken French numbers are turned into digits whatever the interface language (see `v2-transcription-core`). The log SHALL stay in English.

#### Scenario: Choosing Français
- **WHEN** the user picks Français in « Interface language »
- **THEN** `language` SHALL be `"fr"` in config.json, every other key unchanged, and the menu SHALL read in French

_Tier: unit — `settings` (`the_language_is_read_saved_and_kept_across_a_restart`), `menu_model` (`the_language_submenu_offers_system_french_english_and_checks_the_setting`)._

#### Scenario: System follows the operating system
- **WHEN** `language` is `"system"` and the system's first preferred language is French
- **THEN** the interface SHALL be in French; with `"en"` it SHALL be in English whatever the system

_Tier: unit — `i18n` (`the_system_language_is_read_from_the_os`, `a_forced_language_ignores_the_system`)._

#### Scenario: Every text exists in both languages
- **WHEN** a text is added to `i18n/en.json`
- **THEN** `i18n/fr.json` SHALL hold the same key with the same placeholders

_Tier: unit — `i18n` (`every_text_is_translated_in_both_languages`, `both_languages_fill_the_same_placeholders`)._
