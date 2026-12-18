//! Text into the frontmost app: the text goes on the clipboard (NSPasteboard,
//! [`clipboard`](super::clipboard)), then Whispy posts ⌘V itself, from the same
//! private event source as the typing below, with the Command flag alone
//! (issue #87). The ⌘V is the key that gives « v » with ⌘ in the layout in
//! use ([`paste_key`]). What the clipboard held comes back once the dictation
//! is over, with no wait on the paste itself.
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

use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Instant;

use core_graphics::event::{CGEvent, CGEventFlags, CGEventTapLocation, CGKeyCode};
use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};

use super::clipboard::{self, Keeper, RESTORE_DELAY};
use super::paste_key;
use crate::controller::{InsertError, Inserter};
use crate::i18n::{fill, tr, Text};
use crate::log;
use crate::machine::Delivery;

/// Delivers through the clipboard or, when `typed` is set, by typing. The
/// controller sets `typed` at the start of each dictation, from the settings.
#[derive(Default)]
pub struct PasteInserter {
    typed: bool,
    /// Shared with the thread that puts the clipboard back.
    clipboard: Arc<Mutex<Keeper<clipboard::System>>>,
}

impl PasteInserter {
    pub fn new() -> PasteInserter {
        PasteInserter::default()
    }

    fn keeper(&self) -> std::sync::MutexGuard<'_, Keeper<clipboard::System>> {
        self.clipboard
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn copy(&self, text: &str) -> Result<(), String> {
        self.keeper()
            .put(text)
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

impl Inserter for PasteInserter {
    fn set_typed(&mut self, is_typed: bool) {
        self.typed = is_typed;
    }

    fn deliver(&mut self, text: &str, delivery: Delivery) -> Result<(), InsertError> {
        if delivery == Delivery::Clipboard {
            let copied = self.copy(text);
            self.keeper().keep();
            return Ok(copied?);
        }
        if self.typed {
            return type_text(text);
        }
        self.copy(text)?;
        let pasted = paste();
        if pasted.is_err() {
            // The text stays on the clipboard: the user can paste it by hand.
            self.keeper().keep();
        }
        pasted
    }

    fn settle(&mut self) {
        if !self.keeper().settle(Instant::now()) {
            return;
        }
        let clipboard = Arc::clone(&self.clipboard);
        let _ = thread::Builder::new()
            .name("whispy2-clipboard".into())
            .spawn(move || {
                thread::sleep(RESTORE_DELAY);
                let mut keeper = clipboard
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                if keeper.tick(Instant::now()) {
                    log::line("clipboard restored");
                }
            });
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
        let event = CGEvent::new_keyboard_event(source.clone(), paste_key::key(), is_down)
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
