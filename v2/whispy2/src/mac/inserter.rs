//! Text into the frontmost app: the text goes on the clipboard (NSPasteboard,
//! [`clipboard`](super::clipboard)), then Whispy posts ⌘V itself, from the same
//! private event source as the typing below, with the Command flag alone
//! (issue #87). The ⌘V is the key that gives « v » with ⌘ in the layout in
//! use ([`paste_key`]). The text stays on the clipboard afterwards: ⌘V pastes
//! the dictation again (#94, #114).
//!
//! Posting key events needs Accessibility, the permission the typing already
//! asks for.
//!
//! With "Copy to clipboard" off (V1's `copy_to_clipboard: false`) the text is
//! typed instead and the clipboard is not touched. Whispy posts the key events
//! itself, each carrying its character as a Unicode string and no modifier
//! flags: a modifier the user still holds (Right Option is a trigger, pressed
//! again to stop a toggle dictation) can no longer turn « a » into « å »
//! (issue #77). System Events' `keystroke`, used before, merged the held keys.

use core_graphics::event::{CGEvent, CGEventFlags, CGEventTapLocation, CGKeyCode};
use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};

use super::clipboard::{self, Pasteboard};
use super::paste_key;
use crate::controller::{InsertError, Inserter};
use crate::i18n::{fill, tr, Text};
use crate::machine::Delivery;

/// Delivers through the clipboard or, when `typed` is set, by typing. The
/// controller sets `typed` at the start of each dictation, from the settings.
pub struct PasteInserter<P = clipboard::System> {
    typed: bool,
    clipboard: P,
    /// Presses ⌘V: [`paste`], or a stand-in in the tests.
    paste: fn() -> Result<(), InsertError>,
}

impl PasteInserter {
    pub fn new() -> PasteInserter {
        PasteInserter::with(clipboard::System, paste)
    }
}

impl Default for PasteInserter {
    fn default() -> PasteInserter {
        PasteInserter::new()
    }
}

impl<P: Pasteboard> PasteInserter<P> {
    fn with(clipboard: P, paste: fn() -> Result<(), InsertError>) -> PasteInserter<P> {
        PasteInserter {
            typed: false,
            clipboard,
            paste,
        }
    }

    fn copy(&self, text: &str) -> Result<(), String> {
        self.clipboard
            .write_text(text)
            .map_err(|detail| fill(Text::InsertClipboardFailed, &[("detail", &detail)]))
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

/// The paste or the typing macOS refused, in the language in force: the text
/// names the Accessibility pane; [`crate::controller::insertion_alert`] makes it
/// « Can't type into apps ».
fn accessibility_refused(text: Text, detail: &str) -> InsertError {
    InsertError::AccessibilityRefused(fill(text, &[("detail", detail)]))
}

impl<P: Pasteboard + Send> Inserter for PasteInserter<P> {
    fn set_typed(&mut self, is_typed: bool) {
        self.typed = is_typed;
    }

    fn deliver(&mut self, text: &str, delivery: Delivery) -> Result<(), InsertError> {
        if delivery == Delivery::Clipboard {
            return Ok(self.copy(text)?);
        }
        if self.typed {
            return type_text(text);
        }
        self.copy(text)?;
        // The text stays on the clipboard, pasted or not: ⌘V pastes it again.
        (self.paste)()
    }
}

/// Presses ⌘V in the frontmost app.
fn paste() -> Result<(), InsertError> {
    if !may_press_keys() {
        return Err(accessibility_refused(
            Text::AlertAccessibilityRefusedPaste,
            tr(Text::InsertPostingRefused),
        ));
    }
    press_command(paste_key::key()).map_err(|()| tr(Text::InsertPasteFailed).to_string().into())
}

/// Whether macOS lets Whispy press keys (Accessibility).
pub(super) fn may_press_keys() -> bool {
    // SAFETY: plain CoreGraphics query without arguments (macOS 10.15+).
    unsafe { CGPreflightPostEventAccess() }
}

/// Presses `key` with ⌘ in the frontmost app: down and up, from a private
/// source with the Command flag alone, so a key the user still holds (Right
/// Option, the toggle's stop) does not join in.
pub(super) fn press_command(key: CGKeyCode) -> Result<(), ()> {
    let source = CGEventSource::new(CGEventSourceStateID::Private)?;
    for is_down in [true, false] {
        let event = CGEvent::new_keyboard_event(source.clone(), key, is_down)?;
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
    if !may_press_keys() {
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

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};
    use std::thread;
    use std::time::Duration;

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

    /// A clipboard in memory, shared like the system one: a restore made
    /// later, from another thread, would show in it.
    #[derive(Clone, Default)]
    struct Fake(Arc<Mutex<Option<String>>>);

    impl Pasteboard for Fake {
        fn write_text(&self, text: &str) -> Result<(), String> {
            *self.0.lock().unwrap() = Some(text.to_string());
            Ok(())
        }
    }

    #[test]
    fn the_dictated_text_stays_on_the_clipboard_after_the_dictation() {
        // #114: 2.8.8 put the previous clipboard back 0.5 s after the
        // dictation's last paste, and ⌘V no longer gave the dictated text.
        let fake = Fake::default();
        fake.write_text("mine").unwrap();
        let mut inserter = PasteInserter::with(fake.clone(), || Ok(()));
        inserter.deliver("first passage", Delivery::Paste).unwrap();
        inserter
            .deliver(" second passage", Delivery::Paste)
            .unwrap();
        inserter.settle();
        thread::sleep(Duration::from_millis(600));
        assert_eq!(fake.0.lock().unwrap().as_deref(), Some(" second passage"));
    }

    #[test]
    fn a_refused_paste_stays_on_the_clipboard() {
        let fake = Fake::default();
        let mut inserter = PasteInserter::with(fake.clone(), || {
            Err(accessibility_refused(
                Text::AlertAccessibilityRefusedPaste,
                "refused",
            ))
        });
        assert!(inserter.deliver("dictated", Delivery::Paste).is_err());
        inserter.settle();
        assert_eq!(fake.0.lock().unwrap().as_deref(), Some("dictated"));
    }

    #[test]
    fn each_dictation_sets_typing_or_pasting() {
        let mut inserter = PasteInserter::new();
        assert!(!inserter.typed, "pasted by default, as V1");
        inserter.set_typed(true);
        assert!(inserter.typed);
    }
}
