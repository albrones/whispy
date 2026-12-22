//! « Correct this word… »: what the user selected, and its replacement in
//! place, without AppKit. The app in front is behind [`Desktop`]
//! (`mac/desktop.rs`), so the order of the steps is a plain unit test.

/// Longer than this is a passage, not a word to correct.
const MAX_HEARD_CHARS: usize = 80;

/// Punctuation around a selection that is not part of the word.
const AROUND: &[char] = &[
    '.', ',', ';', ':', '!', '?', '…', '«', '»', '"', '“', '”', '(', ')',
];

/// A word (or a few) selected in an app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selection {
    /// What is selected, to the character.
    raw: String,
    before: String,
    /// The word to correct: the selection without the spaces and punctuation around it.
    pub heard: String,
    after: String,
}

impl Selection {
    /// `None` when there is no word to correct in `raw`: nothing, punctuation, a
    /// long passage, or several lines (with nothing selected, VS Code copies
    /// the whole line, line break included).
    pub fn of(raw: &str) -> Option<Selection> {
        let is_around = |c: char| c.is_whitespace() || AROUND.contains(&c);
        let heard = raw.trim_matches(is_around);
        if heard.is_empty()
            || raw.contains(['\n', '\r', '\u{2028}'])
            || heard.chars().count() > MAX_HEARD_CHARS
        {
            return None;
        }
        let start = raw.len() - raw.trim_start_matches(is_around).len();
        Some(Selection {
            raw: raw.to_string(),
            before: raw[..start].to_string(),
            heard: heard.to_string(),
            after: raw[start + heard.len()..].to_string(),
        })
    }
}

/// The app the word is in.
pub trait Desktop {
    /// Gives it the keyboard back; `false` when it does not take it.
    fn bring_to_front(&mut self) -> bool;
    /// What is selected in it.
    fn selection(&mut self) -> Option<String>;
    /// Puts `text` in place of the selection, and waits for the app to do it.
    fn paste(&mut self, text: &str) -> Result<(), Failure>;
}

/// Why the word is still there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// macOS lets Whispy press no key (Accessibility).
    NotAllowed,
    /// The app is gone, the selection moved, or the text cannot be edited.
    NotReplaced,
}

/// Writes `written` over the selection, after checking it is still there, and
/// checks it is gone afterwards: a page that cannot be edited ignores the paste.
pub fn replace(
    desktop: &mut impl Desktop,
    selection: &Selection,
    written: &str,
) -> Result<(), Failure> {
    let is_selected =
        |desktop: &mut dyn Desktop| desktop.selection().as_deref() == Some(&selection.raw);
    if !desktop.bring_to_front() || !is_selected(desktop) {
        return Err(Failure::NotReplaced);
    }
    desktop.paste(&format!("{}{written}{}", selection.before, selection.after))?;
    if is_selected(desktop) {
        return Err(Failure::NotReplaced);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_selection_is_the_word_without_what_is_around_it() {
        let heard = |raw| Selection::of(raw).map(|selection| selection.heard);
        assert_eq!(heard("cloud code"), Some("cloud code".into()));
        assert_eq!(heard(" « omlet », "), Some("omlet".into()));
        assert_eq!(heard("c++"), Some("c++".into()));
        for none in ["", "  ", "...", "a whole line\n", &"mot ".repeat(30)] {
            assert_eq!(heard(none), None, "{none:?}");
        }
    }

    /// A text with a selected part, as an app holds it.
    struct Fake {
        text: String,
        selected: Option<String>,
        is_open: bool,
        is_editable: bool,
    }

    impl Fake {
        fn new(text: &str, selected: &str) -> Fake {
            Fake {
                text: text.into(),
                selected: Some(selected.into()),
                is_open: true,
                is_editable: true,
            }
        }
    }

    impl Desktop for Fake {
        fn bring_to_front(&mut self) -> bool {
            self.is_open
        }
        fn selection(&mut self) -> Option<String> {
            self.selected.clone()
        }
        fn paste(&mut self, text: &str) -> Result<(), Failure> {
            if self.is_editable {
                let selected = self.selected.take().unwrap_or_default();
                self.text = self.text.replacen(&selected, text, 1);
            }
            Ok(())
        }
    }

    #[test]
    fn the_word_is_replaced_and_what_is_around_it_stays() {
        let mut app = Fake::new("Une omlet, vite.", "omlet, ");
        let selection = Selection::of("omlet, ").unwrap();
        assert_eq!(replace(&mut app, &selection, "omelette"), Ok(()));
        assert_eq!(app.text, "Une omelette, vite.");
    }

    #[test]
    fn nothing_is_pasted_when_the_app_or_the_selection_is_gone() {
        let selection = Selection::of("omlet").unwrap();
        let mut closed = Fake::new("omlet", "omlet");
        closed.is_open = false;
        let mut moved = Fake::new("omlet vite", "vite");
        for app in [&mut closed, &mut moved] {
            let before = app.text.clone();
            let result = replace(app, &selection, "omelette");
            assert_eq!(result, Err(Failure::NotReplaced));
            assert_eq!(app.text, before);
        }
    }

    #[test]
    fn a_text_that_cannot_be_edited_is_a_failure() {
        let mut page = Fake::new("omlet", "omlet");
        page.is_editable = false;
        let selection = Selection::of("omlet").unwrap();
        assert_eq!(
            replace(&mut page, &selection, "omelette"),
            Err(Failure::NotReplaced)
        );
    }
}
