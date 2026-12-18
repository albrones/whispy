//! Text into the frontmost app: the text goes on the clipboard through
//! `pbcopy`, then Whispy posts ⌘V itself, from the same private event source
//! as the typing below, with the Command flag alone (issue #87). The text
//! stays on the clipboard afterwards: the previous clipboard is not put back,
//! so no wait is needed for a slow app to read the text first. Before #87,
//! `osascript` had System Events press ⌘V and the previous clipboard came
//! back 150 ms later: about 0.35 s per insertion.
//!
//! Posting key events needs Accessibility, the permission the typing already
//! asks for; the text itself is data on `pbcopy`'s stdin.
//!
//! With "Copy to clipboard" off (V1's `copy_to_clipboard: false`) the text is
//! typed instead and the clipboard is not touched. Whispy posts the key events
//! itself, each carrying its character as a Unicode string and no modifier
//! flags: a modifier the user still holds (Right Option is a trigger, pressed
//! again to stop a toggle dictation) can no longer turn « a » into « å »
//! (issue #77). System Events' `keystroke`, used before, merged the held keys.

use std::io::Write;
use std::process::{Command, Stdio};

use core_graphics::event::{CGEvent, CGEventFlags, CGEventTapLocation, CGKeyCode};
use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};

use crate::controller::{InsertError, Inserter};
use crate::i18n::{fill, tr, Text};
use crate::machine::Delivery;

/// Delivers through the clipboard or, when `typed` is set, by typing. The
/// controller sets `typed` at the start of each dictation, from the settings.
#[derive(Default)]
pub struct PasteInserter {
    typed: bool,
}

impl PasteInserter {
    pub fn new() -> PasteInserter {
        PasteInserter::default()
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
/// kVK_ANSI_V: the key of « v » in QWERTY and AZERTY (Dvorak puts « k » there).
const V_KEY: CGKeyCode = 9;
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

/// The paste or the typing macOS refused, in the language in force: the text
/// names the Accessibility pane; [`crate::controller::insertion_alert`] makes it
/// « Can't type into apps ».
fn accessibility_refused(text: Text, detail: &str) -> InsertError {
    InsertError::AccessibilityRefused(fill(text, &[("detail", detail)]))
}

impl Inserter for PasteInserter {
    fn set_typed(&mut self, is_typed: bool) {
        self.typed = is_typed;
    }

    fn deliver(&mut self, text: &str, delivery: Delivery) -> Result<(), InsertError> {
        if delivery == Delivery::Clipboard {
            return Ok(copy(text.as_bytes())?);
        }
        if self.typed {
            return type_text(text);
        }
        copy(text.as_bytes())?;
        // The text stays on the clipboard, pasted or not: the user can paste it by hand.
        paste()
    }
}

/// Presses ⌘V in the frontmost app: key down and up on V, from a private
/// source with the Command flag alone, so a key the user still holds (Right
/// Option, the toggle's stop) does not join in.
fn paste() -> Result<(), InsertError> {
    // SAFETY: plain CoreGraphics query without arguments (macOS 10.15+).
    if !unsafe { CGPreflightPostEventAccess() } {
        return Err(accessibility_refused(
            Text::AlertAccessibilityRefusedPaste,
            tr(Text::InsertPostingRefused),
        ));
    }
    let source = CGEventSource::new(CGEventSourceStateID::Private)
        .map_err(|()| tr(Text::InsertPasteFailed).to_string())?;
    for is_down in [true, false] {
        let event = CGEvent::new_keyboard_event(source.clone(), V_KEY, is_down)
            .map_err(|()| tr(Text::InsertPasteFailed).to_string())?;
        event.set_flags(CGEventFlags::CGEventFlagCommand);
        event.post(CGEventTapLocation::HID);
    }
    Ok(())
}

/// Types `text` into the frontmost app; the clipboard is left alone. Every
/// event is posted with empty flags from a private source, so the keys the
/// user holds meanwhile do not join in.
fn type_text(text: &str) -> Result<(), InsertError> {
    if text.is_empty() {
        return Ok(());
    }
    // SAFETY: plain CoreGraphics query without arguments (macOS 10.15+).
    if !unsafe { CGPreflightPostEventAccess() } {
        return Err(accessibility_refused(
            Text::AlertAccessibilityRefusedTyping,
            tr(Text::InsertPostingRefused),
        ));
    }
    let source = CGEventSource::new(CGEventSourceStateID::Private)
        .map_err(|()| tr(Text::InsertTypingFailed).to_string())?;
    for stroke in strokes(text) {
        let (key, string) = match &stroke {
            Stroke::Text(units) => (CARRIER_KEY, Some(units.as_slice())),
            Stroke::Key(key) => (*key, None),
        };
        for is_down in [true, false] {
            let event = CGEvent::new_keyboard_event(source.clone(), key, is_down)
                .map_err(|()| tr(Text::InsertTypingFailed).to_string())?;
            event.set_flags(CGEventFlags::CGEventFlagNull);
            if let Some(units) = string {
                event.set_string_from_utf16_unchecked(units);
            }
            event.post(CGEventTapLocation::HID);
        }
    }
    Ok(())
}

/// `pbcopy` decodes through the locale; a process started from
/// launchd or Finder has none and falls back to Mac Roman (V1: « ç » became « √ß »).
fn utf8(command: &mut Command) -> &mut Command {
    command
        .env("LC_ALL", "en_US.UTF-8")
        .env("LANG", "en_US.UTF-8")
}

fn copy(bytes: &[u8]) -> Result<(), String> {
    copy_with_pbcopy(bytes)
        .map_err(|detail| fill(Text::InsertClipboardFailed, &[("detail", &detail)]))
}

fn copy_with_pbcopy(bytes: &[u8]) -> Result<(), String> {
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
    fn each_dictation_sets_typing_or_pasting() {
        let mut inserter = PasteInserter::new();
        assert!(!inserter.typed, "pasted by default, as V1");
        inserter.set_typed(true);
        assert!(inserter.typed);
    }
}
