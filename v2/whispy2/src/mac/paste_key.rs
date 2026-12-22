//! The key Whispy presses with ⌘ to paste: the one that gives « v » with
//! Command held in the keyboard layout in use. It is V's place in QWERTY and
//! AZERTY (kVK_ANSI_V), the « . » place in Dvorak, and V's place again in
//! « Dvorak - QWERTY ⌘ », whose Command layer is QWERTY.
//!
//! The layout is read with Text Input Sources, which macOS only answers on the
//! main thread: [`watch`] reads it at launch and again each time the user
//! switches input source, and the inserter, on the worker thread, only reads
//! the key kept in [`key`]. The « c » of ⌘C ([`copy_key`]) is found the same way.

use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicU16, Ordering};

use core_foundation::array::{CFArray, CFArrayRef};
use core_foundation::base::{CFRelease, TCFType};
use core_foundation::data::{CFData, CFDataRef};
use core_foundation::dictionary::{CFDictionary, CFDictionaryRef};
use core_foundation::string::{CFString, CFStringRef};
use core_graphics::event::CGKeyCode;
use objc2::MainThreadMarker;
use objc2_foundation::{
    NSDistributedNotificationCenter, NSNotification, NSOperationQueue, NSString,
};

use crate::log;

/// kVK_ANSI_V: the key while no layout has been read, or when the layout has
/// no « v » (a layout without Unicode data, a non-Latin one).
const ANSI_V: CGKeyCode = 9;
/// kVK_ANSI_C, for ⌘C in the same cases.
const ANSI_C: CGKeyCode = 8;
/// The virtual key codes of a Mac keyboard.
const KEY_CODES: std::ops::Range<CGKeyCode> = 0..128;

/// kTISNotifySelectedKeyboardInputSourceChanged, posted on the distributed center.
const INPUT_SOURCE_CHANGED: &str = "com.apple.Carbon.TISNotifySelectedKeyboardInputSourceChanged";

static KEY: AtomicU16 = AtomicU16::new(ANSI_V);
static COPY_KEY: AtomicU16 = AtomicU16::new(ANSI_C);

/// The key to press with ⌘ to paste in the layout in use.
pub fn key() -> CGKeyCode {
    KEY.load(Ordering::Relaxed)
}

/// The key to press with ⌘ to copy in the layout in use.
pub fn copy_key() -> CGKeyCode {
    COPY_KEY.load(Ordering::Relaxed)
}

#[link(name = "Carbon", kind = "framework")]
extern "C" {
    static kTISPropertyUnicodeKeyLayoutData: CFStringRef;
    static kTISPropertyInputSourceID: CFStringRef;
    fn TISCopyCurrentKeyboardLayoutInputSource() -> *const c_void;
    fn TISCreateInputSourceList(
        properties: CFDictionaryRef,
        include_all_installed: bool,
    ) -> CFArrayRef;
    fn TISGetInputSourceProperty(source: *const c_void, key: CFStringRef) -> *const c_void;
    fn LMGetKbdType() -> u8;
    fn UCKeyTranslate(
        layout: *const u8,
        virtual_key_code: u16,
        key_action: u16,
        modifier_key_state: u32,
        keyboard_type: u32,
        key_translate_options: u32,
        dead_key_state: *mut u32,
        max_string_length: usize,
        actual_string_length: *mut usize,
        unicode_string: *mut u16,
    ) -> i32;
}

/// kUCKeyActionDown.
const KEY_DOWN: u16 = 0;
/// `(cmdKey >> 8) & 0xFF`: UCKeyTranslate's modifier state for Command alone.
const COMMAND: u32 = 1;
/// kUCKeyTranslateNoDeadKeysMask: a dead key gives its own character.
const NO_DEAD_KEYS: u32 = 1;

/// Reads the layout now and after every input source switch. Call once, on
/// the main thread.
pub fn watch(_mtm: MainThreadMarker) {
    refresh();
    let block = block2::RcBlock::new(|_: NonNull<NSNotification>| refresh());
    let name = NSString::from_str(INPUT_SOURCE_CHANGED);
    // SAFETY: no object filter; the main queue runs the block on the main
    // thread, where Text Input Sources must be read.
    let observer = unsafe {
        NSDistributedNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
            Some(&name),
            None,
            Some(&NSOperationQueue::mainQueue()),
            &block,
        )
    };
    // Observed for the life of the app.
    std::mem::forget(observer);
}

fn refresh() {
    COPY_KEY.store(current_layout_key('c').unwrap_or(ANSI_C), Ordering::Relaxed);
    let key = current_layout_key('v').unwrap_or(ANSI_V);
    if KEY.swap(key, Ordering::Relaxed) != key {
        log::line(&format!("paste key: {key}"));
    }
}

/// The key that gives `wanted` with ⌘ in the current layout. Main thread only.
fn current_layout_key(wanted: char) -> Option<CGKeyCode> {
    // SAFETY: Text Input Sources calls on the main thread; the copied source
    // is released below, the property follows the get rule.
    unsafe {
        let source = TISCopyCurrentKeyboardLayoutInputSource();
        if source.is_null() {
            return None;
        }
        let data = TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData);
        let key = (!data.is_null())
            .then(|| CFData::wrap_under_get_rule(data as CFDataRef))
            .and_then(|data| key_for(data.bytes(), wanted));
        CFRelease(source);
        key
    }
}

/// The key that gives « v » with ⌘ in an installed layout, by input source ID
/// (`com.apple.keylayout.Dvorak`). Main thread only: `tests/paste_key.rs`.
pub fn layout_key(id: &str) -> Option<CGKeyCode> {
    let filter = CFDictionary::from_CFType_pairs(&[(
        // SAFETY: a constant Text Input Sources defines.
        unsafe { CFString::wrap_under_get_rule(kTISPropertyInputSourceID) },
        CFString::new(id),
    )]);
    // SAFETY: Text Input Sources calls on the main thread; the list follows
    // the create rule, its sources and their layout data live as long as it.
    unsafe {
        let list = TISCreateInputSourceList(filter.as_concrete_TypeRef(), true);
        if list.is_null() {
            return None;
        }
        let list: CFArray<*const c_void> = CFArray::wrap_under_create_rule(list);
        let source = *list.get(0)?;
        let data = TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData);
        if data.is_null() {
            return None;
        }
        key_for(CFData::wrap_under_get_rule(data as CFDataRef).bytes(), 'v')
    }
}

/// The first key that types `wanted` with ⌘ held in the `uchr` layout data.
fn key_for(layout: &[u8], wanted: char) -> Option<CGKeyCode> {
    // SAFETY: LMGetKbdType takes no argument.
    let keyboard_type = u32::from(unsafe { LMGetKbdType() });
    KEY_CODES.into_iter().find(|&code| {
        let mut dead_keys = 0;
        let mut length = 0;
        let mut units = [0u16; 4];
        // SAFETY: `layout` is a whole `uchr` resource; the output buffer and
        // its length match.
        let status = unsafe {
            UCKeyTranslate(
                layout.as_ptr(),
                code,
                KEY_DOWN,
                COMMAND,
                keyboard_type,
                NO_DEAD_KEYS,
                &mut dead_keys,
                units.len(),
                &mut length,
                units.as_mut_ptr(),
            )
        };
        status == 0
            && char::decode_utf16(units[..length].iter().copied())
                .map(|unit| unit.ok())
                .eq([Some(wanted)])
    })
}
