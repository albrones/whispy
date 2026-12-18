//! The clipboard, through NSPasteboard: no `pbcopy` process per insertion, and
//! no locale to force (V1's `pbcopy` started from launchd decoded through Mac
//! Roman: « ç » became « √ß »).
//!
//! A paste puts the text on the clipboard, and what the clipboard held is put
//! back once the dictation is over: [`RESTORE_DELAY`] after its last paste,
//! with no wait on the dictation itself (before #87, each paste waited 150 ms
//! for the restore, about 0.35 s per insertion). It is put back only while the
//! clipboard still holds Whispy's text: something the user copied meanwhile
//! stays. A text left on the clipboard on purpose (a refused paste, the
//! watchdog) is never replaced.

use std::time::{Duration, Instant};

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_app_kit::{NSPasteboard, NSPasteboardItem, NSPasteboardTypeString, NSPasteboardWriting};
use objc2_foundation::{NSArray, NSData, NSString};

/// How long after a dictation's last paste the clipboard goes back: time for
/// the frontmost app to read the text the posted ⌘V asked it to paste.
pub const RESTORE_DELAY: Duration = Duration::from_millis(500);

/// One clipboard item: each of its types with its data.
pub type Item = Vec<(String, Vec<u8>)>;

/// The system clipboard, as the keeper sees it.
pub trait Pasteboard {
    /// Goes up on every write, Whispy's or another app's.
    fn change_count(&self) -> isize;
    fn read(&self) -> Vec<Item>;
    /// Puts `text` alone on the clipboard; the change count after the write.
    fn write_text(&self, text: &str) -> Result<isize, String>;
    fn write_items(&self, items: &[Item]);
}

/// The clipboard of a dictation: what it held before, put back at the end.
pub struct Keeper<P> {
    board: P,
    /// What the clipboard held before the dictation's first paste.
    saved: Option<Vec<Item>>,
    /// The change count right after Whispy's last write.
    written: isize,
    /// When the saved clipboard goes back; set once the dictation is over.
    due: Option<Instant>,
}

impl<P: Pasteboard + Default> Default for Keeper<P> {
    fn default() -> Keeper<P> {
        Keeper::new(P::default())
    }
}

impl<P: Pasteboard> Keeper<P> {
    pub fn new(board: P) -> Keeper<P> {
        Keeper {
            board,
            saved: None,
            written: 0,
            due: None,
        }
    }

    /// Puts `text` on the clipboard, to be pasted. The clipboard is saved first,
    /// unless it still holds this dictation's previous passage.
    pub fn put(&mut self, text: &str) -> Result<(), String> {
        if self.saved.is_none() || self.board.change_count() != self.written {
            self.saved = Some(self.board.read());
        }
        // A paste: the dictation goes on, or a new one started before the restore.
        self.due = None;
        self.written = self.board.write_text(text)?;
        Ok(())
    }

    /// The text on the clipboard stays there: nothing is put back.
    pub fn keep(&mut self) {
        self.saved = None;
        self.due = None;
    }

    /// The dictation is over: the saved clipboard goes back after
    /// [`RESTORE_DELAY`], at the first [`tick`](Keeper::tick) from then on.
    /// Whether there is anything to put back.
    pub fn settle(&mut self, now: Instant) -> bool {
        if self.saved.is_some() {
            self.due = Some(now + RESTORE_DELAY);
        }
        self.saved.is_some()
    }

    /// Puts the saved clipboard back once due, if the clipboard still holds
    /// Whispy's text. Whether it was put back.
    pub fn tick(&mut self, now: Instant) -> bool {
        if self.due.is_none_or(|due| now < due) {
            return false;
        }
        self.due = None;
        let Some(saved) = self.saved.take() else {
            return false;
        };
        if self.board.change_count() != self.written {
            return false;
        }
        self.board.write_items(&saved);
        true
    }
}

/// The general pasteboard.
#[derive(Default)]
pub struct System;

impl Pasteboard for System {
    fn change_count(&self) -> isize {
        NSPasteboard::generalPasteboard().changeCount()
    }

    fn read(&self) -> Vec<Item> {
        let board = NSPasteboard::generalPasteboard();
        let Some(items) = board.pasteboardItems() else {
            return Vec::new();
        };
        items
            .iter()
            .map(|item| {
                item.types()
                    .iter()
                    .filter_map(|kind| {
                        let data = item.dataForType(&kind)?;
                        Some((kind.to_string(), data.to_vec()))
                    })
                    .collect()
            })
            .collect()
    }

    fn write_text(&self, text: &str) -> Result<isize, String> {
        let board = NSPasteboard::generalPasteboard();
        board.clearContents();
        // SAFETY: NSPasteboardTypeString is a constant AppKit defines.
        let kind = unsafe { NSPasteboardTypeString };
        if !board.setString_forType(&NSString::from_str(text), kind) {
            return Err("the clipboard refused the text".to_string());
        }
        Ok(board.changeCount())
    }

    fn write_items(&self, items: &[Item]) {
        let board = NSPasteboard::generalPasteboard();
        board.clearContents();
        let objects: Vec<Retained<ProtocolObject<dyn NSPasteboardWriting>>> = items
            .iter()
            .filter(|item| !item.is_empty())
            .map(|item| {
                let object = NSPasteboardItem::new();
                for (kind, data) in item {
                    object.setData_forType(&NSData::with_bytes(data), &NSString::from_str(kind));
                }
                ProtocolObject::from_retained(object)
            })
            .collect();
        if !objects.is_empty() {
            board.writeObjects(&NSArray::from_retained_slice(&objects));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    /// A clipboard in memory; `copy` is another app writing to it.
    #[derive(Default)]
    struct Fake {
        items: RefCell<Vec<Item>>,
        count: RefCell<isize>,
    }

    impl Fake {
        fn holding(text: &str) -> Fake {
            let fake = Fake::default();
            fake.copy(text);
            fake
        }

        fn copy(&self, text: &str) {
            *self.items.borrow_mut() = vec![text_item(text)];
            *self.count.borrow_mut() += 1;
        }

        fn text(&self) -> Option<String> {
            let items = self.items.borrow();
            let (_, data) = items.first()?.first()?;
            Some(String::from_utf8(data.clone()).unwrap())
        }
    }

    fn text_item(text: &str) -> Item {
        vec![(
            "public.utf8-plain-text".to_string(),
            text.as_bytes().to_vec(),
        )]
    }

    impl Pasteboard for &Fake {
        fn change_count(&self) -> isize {
            *self.count.borrow()
        }
        fn read(&self) -> Vec<Item> {
            self.items.borrow().clone()
        }
        fn write_text(&self, text: &str) -> Result<isize, String> {
            self.copy(text);
            Ok(self.change_count())
        }
        fn write_items(&self, items: &[Item]) {
            *self.items.borrow_mut() = items.to_vec();
            *self.count.borrow_mut() += 1;
        }
    }

    #[test]
    fn the_clipboard_comes_back_after_the_dictation() {
        let fake = Fake::holding("mine");
        let mut keeper = Keeper::new(&fake);
        let start = Instant::now();
        keeper.put("first passage").unwrap();
        keeper.put("second passage").unwrap();
        assert_eq!(fake.text().as_deref(), Some("second passage"));
        assert!(keeper.settle(start));
        assert!(!keeper.tick(start + RESTORE_DELAY / 2));
        assert_eq!(fake.text().as_deref(), Some("second passage"));
        assert!(keeper.tick(start + RESTORE_DELAY));
        assert_eq!(fake.text().as_deref(), Some("mine"));
    }

    #[test]
    fn nothing_comes_back_while_the_dictation_goes_on() {
        let fake = Fake::holding("mine");
        let mut keeper = Keeper::new(&fake);
        let start = Instant::now();
        keeper.put("first").unwrap();
        keeper.settle(start);
        // The next dictation pastes before the restore: it is put off, and
        // what comes back at its end is still the user's clipboard.
        keeper.put("second").unwrap();
        assert!(!keeper.tick(start + RESTORE_DELAY));
        assert_eq!(fake.text().as_deref(), Some("second"));
        keeper.settle(start + RESTORE_DELAY);
        assert!(keeper.tick(start + RESTORE_DELAY * 2));
        assert_eq!(fake.text().as_deref(), Some("mine"));
    }

    #[test]
    fn a_copy_made_meanwhile_stays() {
        let fake = Fake::holding("mine");
        let mut keeper = Keeper::new(&fake);
        let start = Instant::now();
        keeper.put("dictated").unwrap();
        keeper.settle(start);
        fake.copy("copied since");
        assert!(!keeper.tick(start + RESTORE_DELAY));
        assert_eq!(fake.text().as_deref(), Some("copied since"));
    }

    #[test]
    fn a_copy_made_between_two_passages_is_the_one_put_back() {
        let fake = Fake::holding("mine");
        let mut keeper = Keeper::new(&fake);
        let start = Instant::now();
        keeper.put("first").unwrap();
        fake.copy("copied since");
        keeper.put("second").unwrap();
        keeper.settle(start);
        assert!(keeper.tick(start + RESTORE_DELAY));
        assert_eq!(fake.text().as_deref(), Some("copied since"));
    }

    #[test]
    fn a_text_kept_on_the_clipboard_is_never_replaced() {
        let fake = Fake::holding("mine");
        let mut keeper = Keeper::new(&fake);
        let start = Instant::now();
        keeper.put("refused paste").unwrap();
        keeper.keep();
        assert!(!keeper.settle(start));
        assert!(!keeper.tick(start + RESTORE_DELAY));
        assert_eq!(fake.text().as_deref(), Some("refused paste"));
    }

    #[test]
    fn an_empty_clipboard_comes_back_empty() {
        let fake = Fake::default();
        let mut keeper = Keeper::new(&fake);
        let start = Instant::now();
        keeper.put("dictated").unwrap();
        keeper.settle(start);
        assert!(keeper.tick(start + RESTORE_DELAY));
        assert_eq!(fake.text(), None);
    }

    #[test]
    fn every_type_of_every_item_comes_back() {
        let fake = Fake::default();
        let rich = vec![
            vec![
                ("public.rtf".to_string(), b"{\\rtf1 mine}".to_vec()),
                ("public.utf8-plain-text".to_string(), b"mine".to_vec()),
            ],
            vec![("public.png".to_string(), vec![0x89, b'P', b'N', b'G'])],
        ];
        (&fake).write_items(&rich);
        let mut keeper = Keeper::new(&fake);
        let start = Instant::now();
        keeper.put("dictated").unwrap();
        keeper.settle(start);
        keeper.tick(start + RESTORE_DELAY);
        assert_eq!(*fake.items.borrow(), rich);
    }
}
