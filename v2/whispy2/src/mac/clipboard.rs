//! The clipboard, through NSPasteboard: no `pbcopy` process per insertion, and
//! no locale to force (V1's `pbcopy` started from launchd decoded through Mac
//! Roman: « ç » became « √ß »).
//!
//! The pasted text stays on the clipboard once the dictation is over, as #94
//! chose: ⌘V pastes the dictation again. #117 put the previous clipboard back
//! 0.5 s after the last paste, and that took the dictated text away (#114).

use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString};
use objc2_foundation::NSString;

/// The system clipboard, as the inserter writes to it.
pub trait Pasteboard {
    /// Puts `text` alone on the clipboard.
    fn write_text(&self, text: &str) -> Result<(), String>;
}

/// The general pasteboard.
#[derive(Default)]
pub struct System;

impl Pasteboard for System {
    fn write_text(&self, text: &str) -> Result<(), String> {
        let board = NSPasteboard::generalPasteboard();
        board.clearContents();
        // SAFETY: NSPasteboardTypeString is a constant AppKit defines.
        let kind = unsafe { NSPasteboardTypeString };
        if !board.setString_forType(&NSString::from_str(text), kind) {
            return Err("the clipboard refused the text".to_string());
        }
        Ok(())
    }
}
