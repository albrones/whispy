# v2-menu-bar-app Specification

## Purpose
Whispy V2's macOS app around the transcription core: V1's trigger key, held or toggled, to dictate; the text delivered to the frontmost app; V1's menu, pill and alerts; and a trigger that answers whatever else runs.

## Requirements

### Requirement: The app cannot stay stuck recording
Repeated presses and releases without a matching edge SHALL be ignored; a tap disabled by macOS SHALL be re-enabled within a second and a release missed meanwhile replayed; a recording SHALL be stopped after 5 minutes with its text left on the clipboard instead of pasted; the trigger key pressed together with another key SHALL cancel the dictation it started; a microphone that cannot be opened SHALL return the app to idle and say why in the menu.

#### Scenario: The watchdog stops a forgotten toggle
- **WHEN** a toggled recording reaches 5 minutes
- **THEN** it SHALL be transcribed and its text delivered to the clipboard only

_Tier: unit — `whispy2` `machine`._

#### Scenario: The trigger key as a modifier
- **WHEN** another key goes down while the trigger key is held for a dictation
- **THEN** the recording SHALL be discarded and the following release SHALL start nothing

_Tier: unit — `whispy2` `machine`._

### Requirement: The menu bar shows what the app is doing
The app SHALL show no Dock icon. Its menu SHALL follow V1's structure, top to bottom:
- the header « Whispy X.Y.Z · voice dictation », X.Y.Z the version it runs;
- the status line;
- the hidden permission item;
- a separator;
- « Correct this word… », grey during a dictation, the « My dictionary » and the « Emojis to dictate » submenus;
- a separator;
- the « SETTINGS » header;
- Copy to clipboard, Toggle mode, Type while speaking, Clean up the text, the Trigger submenu titled « Trigger: <key> » with V1's presets, the « Interface language: <System, Français or English> » submenu (see `v2-settings`), and Start at login (left out when macOS does not say whether it is registered);
- a separator;
- the update row (see `v2-update`): the grey « Whispy X.Y.Z » or « Whispy X.Y.Z · up to date » line, or the offer, progress or failure of an update;
- Restart;
- Quit (⌘Q).

The status line SHALL be V1's, with a leading brand-green « ● »: « Listening… » while the trigger is down before recording, then « Loading model… », « ⚠ Model not loaded », « Recording », « Transcribing… » and « Ready ». This precedence SHALL be decided once, from the controller's status (state, models loading, loaded or failed, trigger key held), and the menu bar, the Linux tray and the log SHALL each word that one answer. The models SHALL read « Loading model… » for as long as they load, whatever problem is reported or key pressed meanwhile.

Theming SHALL follow V1:
- toggles show a trailing green ✓ when on;
- submenu choices show a leading green ✓, with an aligned blank when unchecked;
- the SETTINGS header is uppercase, green and letter-spaced;
- the green is #24bf9e on dark menus and #1c9a7f on light menus, re-rendered when the appearance changes.

Restart SHALL relaunch the app once the running instance has released its control socket. Quit SHALL free the models before the process exits.

#### Scenario: A press while the models load
- **WHEN** the trigger is pressed and released, or a problem is reported, before the models have loaded
- **THEN** the status line SHALL still read « Loading model… », never « ⚠ Model not loaded »

_Tier: unit — `controller` (`the_models_still_read_loading_after_a_problem_or_a_press`)._

#### Scenario: Quit exits cleanly
- **WHEN** Quit is chosen after the models are loaded
- **THEN** the process SHALL exit without the whisper.cpp Metal abort

_Tier: manual — launch, then press Quit through the Accessibility API (2026-10-17)._

#### Scenario: The menu matches V1
- **WHEN** the menu is read through the Accessibility API with V2 idle and models loaded
- **THEN** its items SHALL be, in order: « Whispy X.Y.Z · voice dictation », « ●  Ready », « Correct this word… », « My dictionary », « Emojis to dictate », « SETTINGS », « Copy to clipboard   ✓ », « Toggle mode », « Type while speaking   ✓ », « Clean up the text   ✓ », « Trigger: Fn », « Interface language: System », « Start at login », « Whispy X.Y.Z · up to date », « Restart », « Quit »

_Tier: unit — menu model (`menu_matches_v1`, `the_header_names_the_version_of_the_last_release`); manual — Accessibility API read._

#### Scenario: Appearance switch
- **WHEN** the system switches from dark to light appearance
- **THEN** the dot, the header and the check marks SHALL be redrawn in #1c9a7f

_Tier: unit — colour by appearance; manual._

#### Scenario: Restart hands over
- **WHEN** Restart is chosen
- **THEN** a new V2 SHALL answer on the control socket within 10 s and only one V2 process SHALL remain

_Tier: script._

### Requirement: A wrong word is corrected from where it is seen
« Correct this word… » SHALL open a small window showing the word selected in the app in front and take the version to write; with no selection (nothing, several lines, or more than 80 characters), it SHALL ask for both versions. The window SHALL take the keyboard without making Whispy the active app.

On validation V2 SHALL save the correction first, then give the keyboard back, check the selection is unchanged, replace it, and check it is gone. The clipboard SHALL be afterwards what it was before, in every type it held. When the word could not be replaced, the window SHALL say so and the correction SHALL be kept.

#### Scenario: Replaced in place
- **WHEN** « omlet » is selected in Notes, Chrome or VS Code and corrected to « omelette »
- **THEN** the text SHALL read « omelette » there, and ⌘V SHALL paste what was copied before

_Tier: unit — `correction`, `mac::desktop::tests::the_clipboard_comes_back_whole`; manual — the three apps._

#### Scenario: A text that cannot be edited
- **WHEN** the word is selected in a web page's plain text
- **THEN** the window SHALL say the correction is saved and the word could not be replaced

_Tier: unit — `correction`; manual — the window._

### Requirement: The corrections are listed and removed from the menu
« My dictionary » SHALL list each correction as « heard → written », each opening on « Remove »; an empty list SHALL say so. A change SHALL apply from the next dictation without a restart. The corrections SHALL be kept in `~/.config/whispy/dictionary.json`, mode 0600, apart from `config.json`; a file that cannot be read SHALL never be written over, and its content SHALL never be logged.

#### Scenario: Added, then removed
- **WHEN** « cloud code » → « Claude Code » is added between two dictations, then removed
- **THEN** the next dictation SHALL write « Claude Code », and the one after the removal « cloud code »

_Tier: unit — `controller::tests::a_correction_applies_from_the_next_dictation_and_until_it_is_removed`, `menu_model`, `dictionary_file`._

### Requirement: The menu says how to dictate an emoji
« Emojis to dictate » SHALL say to say « émoji » then a name, and list every emoji with the French name that writes it, whatever the interface's language. With « Clean up the text » unticked it SHALL say to tick it. The X11 tray SHALL offer the same list.

#### Scenario: Every name listed works
- **WHEN** a name of the list is said after « émoji »
- **THEN** its emoji SHALL be written

_Tier: unit — `menu_model::tests::the_menu_says_how_to_dictate_every_emoji`._

### Requirement: The trigger answers whatever else runs
The app SHALL answer its trigger key and its control socket whatever other program runs. It SHALL NOT connect to a network port nor list other processes to decide whether to listen: Whispy V1, which V2 once stepped aside for, is gone (git tag `v1`).

#### Scenario: Another program listens on port 9090
- **WHEN** a program listens on 127.0.0.1:9090 (V1's old API port, also Prometheus's and Cockpit's) and the trigger is pressed
- **THEN** V2 SHALL record as usual

_Tier: unit — `machine` has no state that ignores the trigger; source guard — `tests/test_docs.py::test_the_app_no_longer_looks_for_v1`._

### Requirement: Trigger release to inserted text stays under 1.5 s
For a dictation of at least 5 s of speech, the time from the trigger release to the text handed to the inserter SHALL have a p95 under 1.5 s with the default pipeline.

#### Scenario: Latency end to end
- **WHEN** `cargo test --release -p whispy2 --test latency -- --ignored` replays 6.5–6.8 s reference dictations through the app path, resampled from 48 kHz, with the real models
- **THEN** the p95 from release to delivery SHALL be under 1.5 s (measured 2026-10-17: 0.37 s)

_Tier: bench — `v2/whispy2/tests/latency.rs` (needs the models; ignored in CI)._

### Requirement: A dictation that heard nothing is reported
A dictation of 0.5 s or more whose level stays under V1's noise floor SHALL insert nothing and call no engine. The level is the RMS of a 30 ms window times ten, V1's scale, and the floor is 0.1: no window louder than RMS 0.01. It SHALL play the system failure sound, post V1's « Microphone heard nothing » notification with the input device's name, and put the same text in the menu as the last problem. It SHALL NOT be kept as lost speech.

#### Scenario: A deaf take
- **WHEN** a 3 s dictation's windows never exceed RMS 0.006 on the device « MacBook Pro Microphone »
- **THEN** no engine SHALL be called, nothing SHALL be inserted, and the menu SHALL show « Microphone heard nothing (MacBook Pro Microphone) »

_Tier: unit — controller with a fake capture._

#### Scenario: Quiet speech is not a deaf take
- **WHEN** a 3 s dictation's samples never exceed 0.05 but its windows reach RMS 0.05
- **THEN** it SHALL be transcribed as usual

_Tier: unit._

#### Scenario: A short tap is not a deaf take
- **WHEN** a dictation lasts 0.3 s with no sound
- **THEN** nothing SHALL be reported

_Tier: unit._

### Requirement: Each dictation uses the current default input device
Each dictation SHALL open the system default input device at the moment it starts, so a device change in System Settings applies to the next dictation without a restart.

#### Scenario: Switching to a headset
- **WHEN** the default input changes from the built-in microphone to a headset between two dictations
- **THEN** the second dictation SHALL record from the headset

_Tier: manual._

### Requirement: V2 writes a rotated log file without dictated text
V2 SHALL write its status lines, errors and one line per dictation to `~/.whispy/v2/whispy2.log`, with mode 0600. When the file exceeds 5 MB, it SHALL be renamed to `whispy2.log.1`, replacing the previous copy, and a new file SHALL be started. No log line SHALL contain dictated text.

#### Scenario: Rotation
- **WHEN** a write would take the log over 5 MB
- **THEN** the log SHALL become `whispy2.log.1` and the line SHALL go to a new `whispy2.log`

_Tier: unit — logger on a temporary directory with a small limit._

#### Scenario: Launched from Finder
- **WHEN** V2 is launched as an installed bundle with no terminal
- **THEN** its status lines SHALL be in `~/.whispy/v2/whispy2.log`

_Tier: manual._

### Requirement: Holding the trigger dictates in hold mode
With `trigger_mode` `hold`, V2 SHALL start recording when the configured trigger key goes down while idle. When the key is released 0.3 s or more after the press, it SHALL stop, transcribe with the default pipeline and deliver the text to the frontmost app. A release under 0.3 s SHALL discard the recording, as V1's `min_recording_duration` does. A dictation that yields no text SHALL insert nothing.

#### Scenario: A held dictation is inserted
- **WHEN** the trigger is held for 2 s and released, and the dictation transcribes to « bonjour »
- **THEN** the machine SHALL go recording → transcribing → inserting → idle and the inserter SHALL receive « bonjour »

_Tier: unit — `machine`, `controller`._

#### Scenario: A short press in hold mode is discarded
- **WHEN** the trigger is pressed for 120 ms in hold mode
- **THEN** nothing SHALL be transcribed or inserted, and the machine SHALL be idle

_Tier: unit — `machine`._

### Requirement: Toggle mode starts and stops on presses
With `trigger_mode` `toggle`, a press of the trigger while idle SHALL start recording, and the next press SHALL stop it and start the transcription. Releases SHALL be ignored. The pill SHALL stay up for the whole recording, not only while the key is down.

#### Scenario: Press, speak, press again
- **WHEN** in toggle mode the trigger is pressed, released, and pressed again 9 s later
- **THEN** the recording SHALL run for those 9 s and stop on the second press

_Tier: unit — `machine`._

### Requirement: The trigger is one of V1's keys
The trigger SHALL be the key in V1's `trigger` setting:
- Fn when null (keycode 63);
- one of V1's presets: Right Command (54), Right Option (61) or F13 (105);
- any other single keycode set by hand.

For a modifier key, V2 SHALL read its state from the modifier-flags event of that key. For a non-modifier key such as F13, it SHALL use that key's key-down and key-up events. A key combination string SHALL fall back to Fn, with the note « Trigger combinations are not supported yet; using Fn ».

#### Scenario: Right Command as trigger
- **WHEN** `trigger` is 54 and Right Command is held 2 s then released
- **THEN** a dictation SHALL be recorded and delivered, and Left Command SHALL do nothing

_Tier: unit — event decoding by keycode and flags._

#### Scenario: A combination falls back to Fn
- **WHEN** `trigger` is `"ctrl+shift+space"`
- **THEN** Fn SHALL be the trigger and the menu SHALL show the fallback note

_Tier: unit._

### Requirement: The menu bar title is V1's braille waveform
The status item SHALL show text, with no image: V1's idle frame `⣀⣤⣶⣤`. While the trigger is down, while recording, while transcribing, or while models are loading, it SHALL cycle through V1's 16 `waverows` frames every 90 ms, and SHALL go back to the idle frame afterwards. Frame selection SHALL be a pure function, unit-tested.

#### Scenario: Animation follows activity
- **WHEN** a dictation goes from idle to recording to idle
- **THEN** the title SHALL leave `⣀⣤⣶⣤`, show successive `waverows` frames, and return to `⣀⣤⣶⣤`

_Tier: unit — frame selection; manual — real menu bar._

### Requirement: The recording pill is V1's
During a dictation, V2 SHALL show V1's pill:
- a rounded 168×52 pt window, dark (RGBA 0.07, 0.07, 0.09, 0.92), with 11 brand-green (#24bf9e) bars 5 pt wide, 6 pt apart, 5 to 38 pt tall;
- bar height driven by the input level on V1's scale (block RMS × 10, clamped to 1), smoothed, boosted with V1's curve (level^0.5 × 2, capped at 1), shaped by a symmetric envelope and a per-bar wobble;
- drawn at 30 fps, fading in when shown and out when hidden;
- placed bottom-centre of the main screen's visible frame, 40 pt up.

The pill SHALL show on trigger press, or on recording start in toggle mode, and SHALL hide when the recording stops or a press is discarded. It SHALL ignore the mouse, never take focus, and appear above the active Space, including another app's full-screen Space, on every recording. The pure parts (level curve, bar heights, placement) SHALL be unit-tested.

#### Scenario: Bars follow the voice
- **WHEN** the level goes from 0 to 0.5
- **THEN** the middle bar's height SHALL grow from 5 pt towards 38 pt and the outer bars SHALL stay shorter than the middle one

_Tier: unit — bar-height function._

#### Scenario: Above a full-screen app
- **WHEN** a dictation starts while another app is full screen
- **THEN** the pill SHALL appear over it and that app SHALL keep the focus

_Tier: manual._

### Requirement: V1's alerts are posted as notifications
V2 SHALL post a macOS notification titled « Whispy », with V1's subtitle and message, for each of these events: missing permission, can't type into apps, model failed to load, no microphone available, microphone heard nothing, dictation stopped by the time limit, and model still loading at the end of a dictation. A permission alert SHALL also reveal the « ⚠ Missing permission — fix in System Settings… » menu item. Clicking that item SHALL open the System Settings pane for that permission: Microphone, Input Monitoring, Accessibility or Automation. If notifications are not allowed, the alert SHALL still reach the log and the menu. « Can't type into apps » SHALL be recognised by the kind of failure the inserter reports (macOS refused the keystrokes), never by the words of its message, which are translated.

#### Scenario: Heard nothing is notified
- **WHEN** a dictation is a deaf take on « MacBook Pro Microphone »
- **THEN** a notification « Microphone heard nothing » SHALL be posted with the device name, and the Basso sound SHALL play

_Tier: unit — alert model; manual — notification seen._

#### Scenario: The permission item opens the right pane
- **WHEN** Input Monitoring is missing at startup and the user clicks the warning item
- **THEN** System Settings SHALL open on Privacy & Security → Input Monitoring

_Tier: unit — URL per permission kind; manual — click._

#### Scenario: A refusal in any wording is « Can't type into apps »
- **WHEN** macOS refuses the posted keystrokes and the message is worded in any language
- **THEN** the « Can't type into apps » alert SHALL be posted and the menu SHALL offer the Accessibility pane

_Tier: unit — `controller` (`a_permission_alert_carries_its_pane_to_the_status`)._

### Requirement: Type while speaking in toggle mode
When the trigger mode is toggle and `type_while_speaking` is on in V1's config file (V1's default: on), V2 SHALL re-transcribe the dictation's last seconds while it records and type each committed passage into the frontmost app (see `v2-transcription-core`, « A dictation typed while spoken is committed word by word, in context »), in recording order. The stopping press SHALL transcribe what is not typed yet, in its context, and type it. Nothing typed SHALL ever be erased or retyped, no text SHALL be typed twice, and none SHALL be dropped. One exception keeps text from being lost: when a passage could not be typed (macOS refused it, the clipboard was busy), the next passages SHALL still be typed, and the stop SHALL insert the whole dictation, so a part already typed may appear twice; the journal SHALL record the dictation as failed. When the audio left open cannot be transcribed then, the stop SHALL insert what was heard before it, and the menu SHALL say that the end of the dictation could not be transcribed. The audio left open at the stop SHALL be heard again however quiet it is (#83): the end of a sentence is often said under the noise floor of the whole dictation, and silence still types nothing because the voice detector and the gates drop it. In hold mode, or with the setting off, the whole dictation SHALL be inserted once at the end, as before. The menu SHALL show V1's « Type while speaking » row under SETTINGS, with V1's trailing ✓ when on, and toggling it SHALL save only that key and apply to the next dictation.

#### Scenario: First sentence typed before the stop
- **WHEN** the user, in toggle mode with the setting on, says two sentences and keeps talking
- **THEN** the first sentence SHALL be typed before the stopping press, and what was not typed yet after it

_Tier: bench — `banc --streaming`; manual — TextEdit._

#### Scenario: A thinking pause is not a sentence end
- **WHEN** the user pauses 1 s in the middle of a sentence, then finishes it
- **THEN** the sentence SHALL be typed once, punctuated as the model hears it with its continuation, never with a period at the pause

_Tier: bench — `banc --streaming`, extra sentence ends._

#### Scenario: Hold mode unchanged
- **WHEN** the user holds the trigger and dictates two sentences with a pause
- **THEN** nothing SHALL be typed until the release, then the whole text SHALL be inserted once

_Tier: unit — `controller` (`hold_mode_and_the_setting_off_insert_once_at_the_end`)._

#### Scenario: The menu row follows the setting
- **WHEN** the user unticks « Type while speaking »
- **THEN** `type_while_speaking` SHALL be false in config.json, every other key unchanged, and the next toggle dictation SHALL be inserted once at the end

_Tier: unit — `menu_logic` (`type_while_speaking_toggles_only_its_own_setting`), `menu_model` (`type_while_speaking_row_follows_the_setting`)._

#### Scenario: A passage that could not be typed is not lost
- **WHEN** the first passage of a toggle dictation is refused by the inserter and the rest is typed
- **THEN** the stop SHALL insert the whole dictation, « Hello. There »

_Tier: unit — `controller` (`a_passage_that_could_not_be_typed_is_not_lost`)._

#### Scenario: A refused passage outlives an engine that fails at the stop
- **WHEN** the first passage of a toggle dictation, « Hello. », is refused by the inserter and the engine fails at the stop
- **THEN** the stop SHALL insert « Hello. », and the menu SHALL show « The end of the last dictation could not be transcribed; its audio is kept in ~/.whispy/v2-lost/. »

_Tier: unit — `controller` (`a_refused_passage_is_inserted_even_when_the_stop_cannot_transcribe`, `a_refused_passage_inserted_without_its_end_says_so_in_the_menu`)._

#### Scenario: The quiet end of a sentence is typed at the stop
- **WHEN** a dictation ends on words said quieter than its start
- **THEN** those words SHALL be typed at the stop

_Tier: unit — `controller` (`the_quiet_end_of_a_sentence_is_typed_at_the_stop`)._

### Requirement: The pill shows the words as they are heard
In every dictation (hold mode, toggle mode with « Type while speaking » on or off), V2 SHALL re-transcribe the recording as it is spoken and its pill SHALL show the latest words heard as one line of text under its bars, inside V1's 168×52 pt pill: the pill SHALL never change size or place. On the first non-empty caption of a recording the bars SHALL rise and shrink (to at most 22 pt) over about a quarter of a second, never in one jump, and the line SHALL fade in under them: system font 11 pt, centred, words two passes agree on in white (0.95 alpha), the others in white at 0.5 alpha; a text longer than the line SHALL be truncated at its head, so the latest words stay visible. Each recording SHALL start as V1's plain pill, the caption cleared. Only « Type while speaking » types text live: in hold mode or with the setting off, the inserted text SHALL be the whole dictation transcribed once at the stop, as before. This costs one Parakeet pass about every 0.6 s of speech during every recording, hold mode included, for the caption alone; it is a choice, with no setting to turn the caption off. The pill SHALL still ignore the mouse and never take focus. The pure parts (bar layout along the transition, text rectangle, easing, bars clear of the text) SHALL be unit-tested.

#### Scenario: Words appear before they are typed
- **WHEN** the user dictates in toggle mode with the setting on
- **THEN** the words SHALL appear in the pill, faded, within about a second of being said, and turn white when they are typed

_Tier: manual._

#### Scenario: Hold mode shows the words and types nothing live
- **WHEN** the user dictates in hold mode, or in toggle mode with the setting off
- **THEN** the pill SHALL show the words while recording, nothing SHALL be typed before the stop, and the whole dictation SHALL be inserted once at the stop

_Tier: unit — controller with a recording feedback._

#### Scenario: The pill keeps V1's size
- **WHEN** the first words of a dictation appear
- **THEN** the pill SHALL stay 168×52 pt in its place, the bars SHALL rise smoothly and stay centred horizontally, and the text SHALL sit centred under them without touching them at full level

_Tier: unit — `pill_geometry`; manual — the look._
