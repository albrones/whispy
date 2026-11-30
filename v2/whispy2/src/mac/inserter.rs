//! Text into the frontmost app, the way V1 does it (`hardware/injection.py`):
//! the text goes on the clipboard, `osascript` has System Events press ⌘V,
//! then the previous clipboard is put back.
//!
//! System Events is Apple-signed, so it may post the keystroke when the app
//! that launched whispy2 has Accessibility; the text itself is data on
//! `pbcopy`'s stdin, never part of a script.
//!
//! With "Copy to clipboard" off (V1's `copy_to_clipboard: false`) the text is
//! typed instead and the clipboard is not touched. Whispy posts the key events
//! itself, each carrying its character as a Unicode string and no modifier
//! flags: a modifier the user still holds (Right Option is a trigger, pressed
//! again to stop a toggle dictation) can no longer turn « a » into « å »
//! (issue #77). System Events' `keystroke`, used before, merged the held keys.

use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use core_graphics::event::{CGEvent, CGEventFlags, CGEventTapLocation, CGKeyCode};
use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};

use crate::controller::Inserter;
use crate::i18n::{fill, Text};
use crate::machine::Delivery;

const PASTE_SCRIPT: &str =
    r#"tell application "System Events" to keystroke "v" using command down"#;
/// The Apple-event error when System Events may not type (errAEEventNotPermitted);
/// matched by number, the message is localised.
const KEYSTROKE_NOT_PERMITTED: &str = "1002";
/// Time for the target app to read the pasted text before the clipboard is restored.
const CLIPBOARD_RESTORE_DELAY: Duration = Duration::from_millis(150);

/// Delivers through the clipboard or, when `typed` is set, by typing. `typed`
/// is shared so the menu can flip it for the next dictation without a restart.
pub struct PasteInserter {
    typed: Arc<AtomicBool>,
}

impl PasteInserter {
    pub fn new(typed: Arc<AtomicBool>) -> PasteInserter {
        PasteInserter { typed }
    }
}

/// One key press of the typed text: a character carried as a Unicode string,
/// or a key the string form does not type everywhere (Return, Tab).
#[derive(Debug, PartialEq, Eq)]
pub enum Stroke {
    Text(Vec<u16>),
    Key(CGKeyCode),
}

/// kVK_Return and kVK_Tab.
const RETURN_KEY: CGKeyCode = 36;
const TAB_KEY: CGKeyCode = 48;
/// The key the Unicode strokes are posted on; the string replaces its character.
const CARRIER_KEY: CGKeyCode = 0;

/// The strokes that type `text`, one character each: a surrogate pair stays
/// one stroke, a line break is Return.
pub fn strokes(text: &str) -> Vec<Stroke> {
    text.chars()
        .filter(|&c| c != '\r')
        .map(|c| match c {
            '\n' => Stroke::Key(RETURN_KEY),
            '\t' => Stroke::Key(TAB_KEY),
            c => Stroke::Text(c.encode_utf16(&mut [0; 2]).to_vec()),
        })
        .collect()
}

extern "C" {
    fn CGPreflightPostEventAccess() -> bool;
}

/// The paste or the typing macOS refused, in the language in force; the
/// text names the Accessibility pane, which [`crate::controller::insertion_alert`] looks for.
fn accessibility_refused(text: Text, detail: &str) -> String {
    fill(text, &[("detail", detail)])
}

/// Starts System Events and passes macOS's Apple-event check ahead of the
/// first paste. Cold, the first paste after a launch took 4.6 s against
/// 0.5–0.6 s after it (2026-11-04): with a launch per login, that one slow
/// dictation a day was enough to break the trial's latency p95. Runs on its
/// own thread; a failure here shows again, with its message, at the paste.
pub fn warm_up() {
    let spawned = thread::Builder::new()
        .name("whispy2-paste-warm-up".into())
        .spawn(|| {
            let _ = Command::new("osascript")
                .args(["-e", r#"tell application "System Events" to get name"#])
                .output();
        });
    if let Err(error) = spawned {
        crate::log::line(&format!("paste warm-up not started: {error}"));
    }
}

impl Inserter for PasteInserter {
    fn deliver(&mut self, text: &str, delivery: Delivery) -> Result<(), String> {
        if delivery == Delivery::Clipboard {
            return copy(text.as_bytes());
        }
        if self.typed.load(Ordering::Relaxed) {
            return type_text(text);
        }
        // ponytail: plain text only — rich text or an image on the clipboard
        // comes back as its plain-text form, or not at all (as in V1).
        let previous = paste_board()?;
        copy(text.as_bytes())?;
        let pasted = Command::new("osascript")
            .args(["-e", PASTE_SCRIPT])
            .output()
            .map_err(|error| format!("osascript could not run: {error}"))?;
        if !pasted.status.success() {
            let detail = String::from_utf8_lossy(&pasted.stderr).trim().to_string();
            // The text stays on the clipboard, for the user to paste by hand.
            if detail.contains(KEYSTROKE_NOT_PERMITTED) {
                return Err(accessibility_refused(
                    Text::AlertAccessibilityRefusedPaste,
                    &detail,
                ));
            }
            return Err(format!(
                "the paste failed; the text is on the clipboard. ({detail})"
            ));
        }
        thread::sleep(CLIPBOARD_RESTORE_DELAY);
        copy(&previous)
    }
}

/// Types `text` into the frontmost app; the clipboard is left alone. Every
/// event is posted with empty flags from a private source, so the keys the
/// user holds meanwhile do not join in.
fn type_text(text: &str) -> Result<(), String> {
    if text.is_empty() {
        return Ok(());
    }
    // SAFETY: plain CoreGraphics query without arguments (macOS 10.15+).
    if !unsafe { CGPreflightPostEventAccess() } {
        return Err(accessibility_refused(
            Text::AlertAccessibilityRefusedTyping,
            "posting key events is not allowed",
        ));
    }
    let source = CGEventSource::new(CGEventSourceStateID::Private)
        .map_err(|()| "typing the text failed. (no event source)".to_string())?;
    for stroke in strokes(text) {
        let (key, string) = match &stroke {
            Stroke::Text(units) => (CARRIER_KEY, Some(units.as_slice())),
            Stroke::Key(key) => (*key, None),
        };
        for is_down in [true, false] {
            let event = CGEvent::new_keyboard_event(source.clone(), key, is_down)
                .map_err(|()| "typing the text failed. (no key event)".to_string())?;
            event.set_flags(CGEventFlags::CGEventFlagNull);
            if let Some(units) = string {
                event.set_string_from_utf16_unchecked(units);
            }
            event.post(CGEventTapLocation::HID);
        }
    }
    Ok(())
}

/// `pbcopy` and `pbpaste` decode through the locale; a process started from
/// launchd or Finder has none and falls back to Mac Roman (V1: « ç » became « √ß »).
fn utf8(command: &mut Command) -> &mut Command {
    command
        .env("LC_ALL", "en_US.UTF-8")
        .env("LANG", "en_US.UTF-8")
}

fn copy(bytes: &[u8]) -> Result<(), String> {
    let mut child = utf8(&mut Command::new("pbcopy"))
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|error| format!("pbcopy could not run: {error}"))?;
    child
        .stdin
        .take()
        .expect("pbcopy's stdin is piped")
        .write_all(bytes)
        .map_err(|error| format!("writing to pbcopy: {error}"))?;
    let status = child.wait().map_err(|error| format!("pbcopy: {error}"))?;
    if !status.success() {
        return Err(format!("pbcopy exited with {status}"));
    }
    Ok(())
}

fn paste_board() -> Result<Vec<u8>, String> {
    let output = utf8(&mut Command::new("pbpaste"))
        .output()
        .map_err(|error| format!("pbpaste could not run: {error}"))?;
    Ok(output.stdout)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_character_is_one_stroke_and_line_breaks_are_keys() {
        assert_eq!(
            strokes("é\r\nb\t"),
            [
                Stroke::Text(vec![0xE9]),
                Stroke::Key(RETURN_KEY),
                Stroke::Text(vec![u16::from(b'b')]),
                Stroke::Key(TAB_KEY),
            ]
        );
    }

    #[test]
    fn a_character_outside_the_bmp_stays_one_stroke() {
        assert_eq!(strokes("👍"), [Stroke::Text(vec![0xD83D, 0xDC4D])]);
    }

    #[test]
    fn the_typed_switch_is_shared() {
        let typed = Arc::new(AtomicBool::new(false));
        let inserter = PasteInserter::new(Arc::clone(&typed));
        typed.store(true, Ordering::Relaxed);
        assert!(inserter.typed.load(Ordering::Relaxed));
    }
}
