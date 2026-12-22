//! The user's own dictionary: « what Whispy writes » → « what to write », filled
//! in by hand. Nothing is learnt and nothing is guessed.
//!
//! Applied last, after [`crate::clean`] and [`crate::itn`], so the version the
//! user chose is written as they typed it and never touched again.
//!
//! - **Whole words only**: with « bro » → « Bro », « brosse » stays, and so do
//!   « bro-code » and « bro.fr ». An elided article is a word of its own
//!   (« l'omlet »), and so is an English « 's ».
//! - **Case is ignored** in what is heard, and so is the shape of an apostrophe.
//! - **The longest entry wins** where two overlap; what is written is not read again.
//!
//! The rolling dictation types text it can never take back: [`Dictionary::stable`]
//! holds the end of the text while it may be the start of a longer entry
//! (« cloud » before « code »). No entry is ever logged.

/// One correction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// What Whispy writes, as the user saw it.
    pub heard: String,
    /// What it must write instead.
    pub written: String,
}

/// The corrections, in the order they were added; one per heard version.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Dictionary {
    entries: Vec<Entry>,
}

/// What can be typed for good of a dictation still going on.
pub struct Stable {
    /// The start of [`Dictionary::apply`] of the text, whatever is said next.
    pub text: String,
    /// The end of the original text left out, not rewritten.
    pub held: String,
}

/// How an entry reads at one place of a text.
enum Reading {
    No,
    /// It is there, over this many characters.
    Whole(usize),
    /// The text ends inside it, between two of its words.
    Cut,
}

/// Characters that hold two parts of one word together (« rendez-vous »,
/// « aujourd'hui », « exemple.fr »).
const JOINERS: &[char] = &['\'', '-', '\u{2011}', '.', '_', '@'];

/// What French elides before a word: the apostrophe after them ends a word.
const ELISIONS: &[&str] = &[
    "c", "d", "j", "l", "m", "n", "s", "t", "qu", "jusqu", "lorsqu", "puisqu", "quoiqu",
];

impl Dictionary {
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// Adds a correction, in the place of the one with the same heard version
    /// (case aside) if there is one. Refused (`false`) when a side is empty or
    /// when both are the same: it would change nothing.
    pub fn add(&mut self, heard: &str, written: &str) -> bool {
        let (heard, written) = (single_spaced(heard), single_spaced(written));
        if heard.is_empty() || written.is_empty() || heard == written {
            return false;
        }
        let entry = Entry { heard, written };
        match self
            .entries
            .iter_mut()
            .find(|known| is_same(&known.heard, &entry.heard))
        {
            Some(known) => *known = entry,
            None => self.entries.push(entry),
        }
        true
    }

    /// Removes the correction of `heard`; `false` when there is none.
    pub fn remove(&mut self, heard: &str) -> bool {
        let before = self.entries.len();
        self.entries.retain(|known| !is_same(&known.heard, heard));
        self.entries.len() < before
    }

    /// `text` with every correction made.
    pub fn apply(&self, text: &str) -> String {
        self.rewrite(text, true).text
    }

    /// [`Dictionary::apply`] of what is known so far, without an end that may
    /// be the start of an entry. `text` must end where a word does: what
    /// follows starts with a space or a punctuation mark.
    pub fn stable(&self, text: &str) -> Stable {
        self.rewrite(text, false)
    }

    fn rewrite(&self, text: &str, is_whole: bool) -> Stable {
        let mut out = Stable {
            text: String::with_capacity(text.len()),
            held: String::new(),
        };
        if self.entries.is_empty() {
            out.text.push_str(text);
            return out;
        }
        let chars: Vec<char> = text.chars().collect();
        let mut at = 0;
        while at < chars.len() {
            let mut best: Option<(usize, &Entry)> = None;
            if is_word_edge(&chars, at) {
                for entry in &self.entries {
                    match read(&entry.heard, &chars, at) {
                        // It reaches the end of the text: longer than any whole one.
                        Reading::Cut if !is_whole => {
                            out.held = chars[at..].iter().collect();
                            out.text.truncate(out.text.trim_end().len());
                            return out;
                        }
                        Reading::Whole(len) if best.is_none_or(|(longest, _)| len > longest) => {
                            best = Some((len, entry));
                        }
                        _ => {}
                    }
                }
            }
            match best {
                Some((len, entry)) => {
                    out.text.push_str(&entry.written);
                    at += len;
                }
                None => {
                    out.text.push(chars[at]);
                    at += 1;
                }
            }
        }
        out
    }
}

/// Reads `heard` in `text` from `start`, a word edge.
fn read(heard: &str, text: &[char], start: usize) -> Reading {
    let mut at = start;
    for wanted in heard.chars() {
        let Some(&found) = text.get(at) else {
            return if wanted.is_alphanumeric() {
                // The text ends on a whole word: this one is longer.
                Reading::No
            } else {
                Reading::Cut
            };
        };
        if wanted.is_whitespace() {
            let spaces = text[at..].iter().take_while(|c| c.is_whitespace()).count();
            if spaces == 0 {
                return Reading::No;
            }
            at += spaces;
        } else if is_same_char(wanted, found) {
            at += 1;
        } else {
            return Reading::No;
        }
    }
    if at > start && is_word_edge(text, at) {
        Reading::Whole(at - start)
    } else {
        Reading::No
    }
}

/// Whether a word may start or end between `text[at - 1]` and `text[at]`.
fn is_word_edge(text: &[char], at: usize) -> bool {
    let is_letter = |k: usize| text.get(k).is_some_and(|c| c.is_alphanumeric());
    let is_joiner = |k: usize| text.get(k).is_some_and(|&c| JOINERS.contains(&straight(c)));
    if at == 0 {
        return true;
    }
    if is_letter(at - 1) && is_letter(at) {
        return false;
    }
    // The end of a word, then a joiner and more of it: « bro|'s », « bro|-code ».
    if is_letter(at - 1) && is_joiner(at) && is_letter(at + 1) {
        let is_possessive =
            straight(text[at]) == '\'' && matches!(text[at + 1], 's' | 'S') && !is_letter(at + 2);
        return is_possessive;
    }
    // The other side of the joiner: « l'|omlet », « rendez-|vous ».
    if at >= 2 && is_joiner(at - 1) && is_letter(at - 2) && is_letter(at) {
        if straight(text[at - 1]) != '\'' {
            return false;
        }
        let first = text[..at - 1]
            .iter()
            .rposition(|c| !c.is_alphanumeric())
            .map_or(0, |k| k + 1);
        let word: String = text[first..at - 1]
            .iter()
            .flat_map(|c| c.to_lowercase())
            .collect();
        return ELISIONS.contains(&word.as_str());
    }
    true
}

fn straight(c: char) -> char {
    if c == '\u{2019}' {
        '\''
    } else {
        c
    }
}

fn is_same_char(a: char, b: char) -> bool {
    let (a, b) = (straight(a), straight(b));
    a == b || a.to_lowercase().eq(b.to_lowercase())
}

/// Whether two heard versions match the same texts.
fn is_same(a: &str, b: &str) -> bool {
    let fold = |text: &str| -> String {
        single_spaced(text)
            .chars()
            .flat_map(|c| straight(c).to_lowercase())
            .collect()
    };
    fold(a) == fold(b)
}

fn single_spaced(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dictionary(pairs: &[(&str, &str)]) -> Dictionary {
        let mut dictionary = Dictionary::default();
        for (heard, written) in pairs {
            assert!(dictionary.add(heard, written), "{heard}");
        }
        dictionary
    }

    #[test]
    fn a_correction_is_made_with_or_without_a_capital() {
        let d = dictionary(&[("omlet", "Omelette")]);
        assert_eq!(d.apply("Omlet, puis omlet."), "Omelette, puis Omelette.");
        assert_eq!(d.apply("OMLET"), "Omelette");
        let d = dictionary(&[("Éclerc", "Éclair")]);
        assert_eq!(d.apply("un éclerc"), "un Éclair");
    }

    #[test]
    fn a_group_of_words_changes_and_its_first_word_alone_does_not() {
        let d = dictionary(&[("cloud code", "Claude Code")]);
        assert_eq!(
            d.apply("J'ouvre cloud code dans le cloud."),
            "J'ouvre Claude Code dans le cloud."
        );
        assert_eq!(d.apply("Cloud  Code"), "Claude Code");
        assert_eq!(d.apply("le cloud, code"), "le cloud, code");
        assert_eq!(d.apply("cloud codeur"), "cloud codeur");
    }

    #[test]
    fn only_whole_words_change() {
        let d = dictionary(&[("bro", "Bro")]);
        for same in [
            "brosse",
            "sombro",
            "bro-code",
            "l'anti-bro",
            "bro.fr",
            "a@bro.fr",
        ] {
            assert_eq!(d.apply(same), same);
        }
        assert_eq!(
            d.apply("(bro) « bro » bro, bro. bro"),
            "(Bro) « Bro » Bro, Bro. Bro"
        );
    }

    #[test]
    fn an_apostrophe_ends_an_elision_and_not_a_word() {
        let d = dictionary(&[("omlet", "Omelette"), ("hui", "HUI"), ("don", "Don")]);
        assert_eq!(d.apply("l'omlet, d’omlet"), "l'Omelette, d’Omelette");
        assert_eq!(d.apply("aujourd'hui"), "aujourd'hui");
        assert_eq!(d.apply("I don't, omlet's"), "I don't, Omelette's");
        let d = dictionary(&[("l'omlet", "Lomé")]);
        assert_eq!(d.apply("à L’omlet"), "à Lomé");
    }

    #[test]
    fn the_longest_entry_wins_and_its_text_is_not_read_again() {
        let d = dictionary(&[
            ("cloud", "nuage"),
            ("cloud code", "cloud bro"),
            ("bro", "Bro"),
        ]);
        assert_eq!(d.apply("cloud code, cloud bro"), "cloud bro, nuage Bro");
    }

    #[test]
    fn symbols_are_part_of_what_is_heard() {
        let d = dictionary(&[("c++", "C++"), ("14 h 30", "14:30")]);
        assert_eq!(d.apply("du c++, à 14 h 30."), "du C++, à 14:30.");
        assert_eq!(d.stable("du c").held, "c");
    }

    #[test]
    fn the_same_word_is_corrected_once_and_empty_sides_are_refused() {
        let mut d = dictionary(&[("Omlet", "Omlette"), ("bro", "Bro")]);
        assert!(d.add(" omlet ", "Omelette"));
        assert_eq!(d.entries().len(), 2);
        assert_eq!(d.entries()[0].written, "Omelette");
        assert!(!d.add("", "x") && !d.add("x", "  ") && !d.add("x", "x"));
        assert!(d.remove("OMLET"));
        assert!(!d.remove("omlet"));
        assert_eq!(d.apply("omlet bro"), "omlet Bro");
    }

    #[test]
    fn an_end_that_may_start_an_entry_waits() {
        let d = dictionary(&[("cloud code", "Claude Code"), ("cloud", "nuage")]);
        let stable = d.stable("dans le cloud");
        assert_eq!(
            (stable.text.as_str(), stable.held.as_str()),
            ("dans le", "cloud")
        );
        assert_eq!(d.stable("dans le cloud,").text, "dans le nuage,");
        assert_eq!(d.stable("dans le cloud code").text, "dans le Claude Code");
        assert_eq!(d.stable("dans le clou").text, "dans le clou");
    }

    #[test]
    fn what_is_stable_is_the_start_of_the_whole() {
        let d = dictionary(&[
            ("cloud code", "Claude Code"),
            ("code bro", "x"),
            ("bro", "Bro"),
            ("le cloud code bro", "tout"),
        ]);
        let text = "Le cloud code brosse, le cloud code bro et cloud, code bro. Cloud code";
        let whole = d.apply(text);
        for (at, _) in text.match_indices(' ') {
            let stable = d.stable(&text[..at]);
            assert!(whole.starts_with(&stable.text), "{}", stable.text);
        }
    }
}
