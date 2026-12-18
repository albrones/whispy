# v2-settings Specification

## Purpose
Lets the Rust app use V1's settings: the same file, the same keys and the same
defaults. The user's choices then carry over in both directions, from V1 to the
Rust app and back.

## Requirements

### Requirement: V2 reads V1's config file
V2 SHALL read `~/.config/whispy/config.json` at startup and SHALL take three keys from it, `copy_to_clipboard`, `trigger_mode` and `trigger`, with V1's defaults (`true`, `"hold"`, `null` meaning Fn). A missing file, unparseable JSON, or a value of the wrong type or outside V1's accepted values SHALL fall back to that key's default without failing the start, and SHALL be logged.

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

### Requirement: Copy to clipboard pastes, then gives the clipboard back
With `copy_to_clipboard` true, V2 SHALL put the text on the clipboard through NSPasteboard, with no helper process, and SHALL post ⌘V on the key that gives « v » with Command held in the keyboard layout in use. Once the dictation is over, V2 SHALL put back what the clipboard held before the dictation's first paste, every item and type of it, 0.5 s after its last paste, and only while the clipboard still holds V2's text: something copied meanwhile SHALL stay. No paste SHALL wait for that restore. A text V2 leaves on the clipboard on purpose, after a paste macOS refused or at the watchdog's stop, SHALL stay there. With `copy_to_clipboard` false, V2 SHALL type the text through key events it posts itself, each carrying its character as a Unicode string with no modifier flag, and SHALL leave the clipboard untouched, as V1 does.

#### Scenario: The clipboard comes back after a pasted dictation
- **WHEN** the clipboard holds « mine » and a toggle dictation pastes two passages
- **THEN** each passage SHALL be pasted from the clipboard, and 0.5 s after the last one the clipboard SHALL hold « mine » again

_Tier: unit — `mac/clipboard.rs` keeper on a fake clipboard; `controller.rs` tells the inserter the dictation is over after its last text; manual — a real paste._

#### Scenario: A copy made meanwhile stays
- **WHEN** the user copies « since » after the dictation's last paste and before the restore
- **THEN** the clipboard SHALL still hold « since »

_Tier: unit._

#### Scenario: A refused paste stays on the clipboard
- **WHEN** macOS refuses the posted ⌘V (no Accessibility)
- **THEN** the dictated text SHALL stay on the clipboard, for the user to paste by hand

_Tier: unit._

#### Scenario: ⌘V follows the keyboard layout
- **WHEN** the layout in use is Dvorak, or « Dvorak - QWERTY ⌘ »
- **THEN** ⌘V SHALL be posted on the « . » key of a QWERTY keyboard (kVK_ANSI_Period) for Dvorak, and on the V key (kVK_ANSI_V) for « Dvorak - QWERTY ⌘ », QWERTY and AZERTY

_Tier: unit — `tests/paste_key.rs`, on the main thread Text Input Sources require; manual — a layout switch while Whispy runs._

#### Scenario: Typed delivery keeps the clipboard
- **WHEN** `copy_to_clipboard` is false and « bonjour » is delivered
- **THEN** the inserter SHALL type « bonjour » and the clipboard SHALL hold what it held before

_Tier: unit — `strokes` in `mac/inserter.rs`; manual — real typing._
