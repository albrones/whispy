//! The app in front, for « Correct this word… »: its selection, and a paste
//! over it. Runs on a thread of its own (it waits for the app), never on the
//! main one.
//!
//! The selection is asked through Accessibility first: no key pressed, the
//! clipboard untouched. Chrome and VS Code often do not answer; ⌘C does it
//! there. The clipboard is put back as it was when this is dropped: unlike a
//! dictated text, a correction leaves nothing in it.

use std::ffi::c_void;
use std::thread;
use std::time::{Duration, Instant};

use core_foundation::base::{CFGetTypeID, CFRelease, CFTypeRef, TCFType};
use core_foundation::string::{CFString, CFStringRef};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_app_kit::{
    NSApplicationActivationOptions, NSPasteboard, NSPasteboardItem, NSPasteboardTypeString,
    NSPasteboardWriting, NSRunningApplication, NSWorkspace,
};
use objc2_foundation::{NSArray, NSData, NSString};

use super::{inserter, paste_key};
use crate::correction::{Desktop, Failure};

/// How long an app has to take the keyboard back.
const FRONT_TIMEOUT: Duration = Duration::from_millis(1000);
/// Between the keyboard's return and the first key.
const SETTLE: Duration = Duration::from_millis(150);
/// How long an app has to answer ⌘C; past it, nothing is selected.
const COPY_TIMEOUT: Duration = Duration::from_millis(500);
/// How long an app has to read the clipboard after ⌘V: it is put back afterwards.
const PASTE_WAIT: Duration = Duration::from_millis(800);
const POLL: Duration = Duration::from_millis(10);
/// How long one Accessibility question may wait for the app, in seconds.
const ASK_TIMEOUT_S: f32 = 0.5;

/// Clipboard managers leave alone what carries this type (nspasteboard.org).
const TRANSIENT: &str = "org.nspasteboard.TransientType";

/// The process of the app in front.
pub fn front_pid() -> Option<i32> {
    NSWorkspace::sharedWorkspace()
        .frontmostApplication()
        .map(|app| app.processIdentifier())
}

pub struct MacDesktop {
    pid: i32,
    /// The clipboard as it was, once this has touched it.
    clipboard: Option<Vec<Retained<NSPasteboardItem>>>,
}

impl MacDesktop {
    pub fn new(pid: i32) -> MacDesktop {
        MacDesktop {
            pid,
            clipboard: None,
        }
    }

    fn keep_clipboard(&mut self) {
        self.clipboard
            .get_or_insert_with(|| snapshot(&NSPasteboard::generalPasteboard()));
    }

    /// What ⌘C puts on the clipboard, `None` when it puts nothing.
    fn copied(&mut self) -> Option<String> {
        self.keep_clipboard();
        let board = NSPasteboard::generalPasteboard();
        let before = board.changeCount();
        inserter::press_command(paste_key::copy_key()).ok()?;
        let asked = Instant::now();
        while asked.elapsed() < COPY_TIMEOUT {
            thread::sleep(POLL);
            // Emptied first, then filled: both change the count.
            if board.changeCount() != before {
                // SAFETY: a constant AppKit defines.
                let text = board.stringForType(unsafe { NSPasteboardTypeString });
                if let Some(text) = text {
                    return Some(composed(&text));
                }
            }
        }
        None
    }
}

impl Drop for MacDesktop {
    fn drop(&mut self) {
        if let Some(items) = self.clipboard.take() {
            restore(&NSPasteboard::generalPasteboard(), &items);
        }
    }
}

impl Desktop for MacDesktop {
    fn bring_to_front(&mut self) -> bool {
        let started = Instant::now();
        if front_pid() != Some(self.pid) {
            let app = NSRunningApplication::runningApplicationWithProcessIdentifier(self.pid);
            let Some(app) = app else {
                return false;
            };
            app.activateWithOptions(NSApplicationActivationOptions::empty());
        }
        while front_pid() != Some(self.pid) {
            if started.elapsed() > FRONT_TIMEOUT {
                return false;
            }
            thread::sleep(POLL);
        }
        thread::sleep(SETTLE);
        true
    }

    fn selection(&mut self) -> Option<String> {
        selected_text(self.pid).or_else(|| self.copied())
    }

    fn paste(&mut self, text: &str) -> Result<(), Failure> {
        if !inserter::may_press_keys() {
            return Err(Failure::NotAllowed);
        }
        self.keep_clipboard();
        let board = NSPasteboard::generalPasteboard();
        board.clearContents();
        // SAFETY: a constant AppKit defines.
        let kind = unsafe { NSPasteboardTypeString };
        if !board.setString_forType(&NSString::from_str(text), kind) {
            return Err(Failure::NotReplaced);
        }
        board.setData_forType(Some(&NSData::new()), &NSString::from_str(TRANSIENT));
        inserter::press_command(paste_key::key()).map_err(|_| Failure::NotReplaced)?;
        thread::sleep(PASTE_WAIT);
        Ok(())
    }
}

/// Every item of `board`, in every type it has.
fn snapshot(board: &NSPasteboard) -> Vec<Retained<NSPasteboardItem>> {
    let Some(items) = board.pasteboardItems() else {
        return Vec::new();
    };
    items
        .iter()
        .map(|item| {
            let copy = NSPasteboardItem::new();
            for kind in item.types().iter() {
                if let Some(data) = item.dataForType(&kind) {
                    copy.setData_forType(&data, &kind);
                }
            }
            copy
        })
        .collect()
}

fn restore(board: &NSPasteboard, items: &[Retained<NSPasteboardItem>]) {
    board.clearContents();
    if items.is_empty() {
        return;
    }
    let writers: Vec<&ProtocolObject<dyn NSPasteboardWriting>> = items
        .iter()
        .map(|item| ProtocolObject::from_ref(&**item))
        .collect();
    board.writeObjects(&NSArray::from_slice(&writers));
}

/// « é » as one character, as the engine writes it: some apps hold it as two.
fn composed(text: &NSString) -> String {
    text.precomposedStringWithCanonicalMapping().to_string()
}

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXUIElementCreateApplication(pid: i32) -> CFTypeRef;
    fn AXUIElementCopyAttributeValue(
        element: CFTypeRef,
        attribute: CFStringRef,
        value: *mut CFTypeRef,
    ) -> i32;
    fn AXUIElementSetMessagingTimeout(element: CFTypeRef, seconds: f32) -> i32;
}

/// An owned Core Foundation object, released when dropped.
struct Owned(*const c_void);

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: made from a create or copy call, not null, released once.
        unsafe { CFRelease(self.0) }
    }
}

fn attribute(element: &Owned, name: &str) -> Option<Owned> {
    let name = CFString::new(name);
    let mut value: CFTypeRef = std::ptr::null();
    // SAFETY: `element` is a live AXUIElement; the value follows the copy rule.
    let status =
        unsafe { AXUIElementCopyAttributeValue(element.0, name.as_concrete_TypeRef(), &mut value) };
    (status == 0 && !value.is_null()).then_some(Owned(value))
}

/// The selected text of the focused field, `None` when the app does not say or
/// says it is empty.
fn selected_text(pid: i32) -> Option<String> {
    // SAFETY: any pid is accepted; the element follows the create rule.
    let app = unsafe { AXUIElementCreateApplication(pid) };
    if app.is_null() {
        return None;
    }
    let app = Owned(app);
    // SAFETY: a live AXUIElement.
    unsafe { AXUIElementSetMessagingTimeout(app.0, ASK_TIMEOUT_S) };
    let focused = attribute(&app, "AXFocusedUIElement")?;
    let value = attribute(&focused, "AXSelectedText")?;
    // SAFETY: the type is checked before the value is read as a string, which
    // retains it for itself.
    let text = unsafe {
        if CFGetTypeID(value.0) != CFString::type_id() {
            return None;
        }
        CFString::wrap_under_get_rule(value.0 as CFStringRef).to_string()
    };
    (!text.is_empty()).then(|| composed(&NSString::from_str(&text)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clipboard_comes_back_whole() {
        // A board of the test's own: the user's clipboard is not touched.
        let board = NSPasteboard::pasteboardWithUniqueName();
        let html = NSString::from_str("public.html");
        let text = NSString::from_str("public.utf8-plain-text");
        let kept = |value: &str| NSData::with_bytes(value.as_bytes());
        let first = NSPasteboardItem::new();
        first.setData_forType(&kept("<b>é</b>"), &html);
        first.setData_forType(&kept("é"), &text);
        let second = NSPasteboardItem::new();
        second.setData_forType(&kept("two"), &text);
        restore(&board, &[first, second]);

        let before = snapshot(&board);
        board.clearContents();
        board.setString_forType(&NSString::from_str("Omelette"), &text);
        restore(&board, &before);

        let items = board.pasteboardItems().unwrap();
        assert_eq!(items.len(), 2);
        let read = |k: usize, kind: &NSString| items.objectAtIndex(k).dataForType(kind);
        assert_eq!(read(0, &html).unwrap().to_vec(), "<b>é</b>".as_bytes());
        assert_eq!(read(0, &text).unwrap().to_vec(), "é".as_bytes());
        assert_eq!(read(1, &text).unwrap().to_vec(), b"two");

        // An empty clipboard comes back empty.
        restore(&board, &[]);
        assert!(snapshot(&board).is_empty());
        // SAFETY: `- (void)releaseGlobally`; the board is not used afterwards.
        let _: () = unsafe { objc2::msg_send![&*board, releaseGlobally] };
    }
}
