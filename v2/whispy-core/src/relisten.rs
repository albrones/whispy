//! French the engine starts to write in English, heard again in short pieces.
//!
//! Parakeet takes no language: it finds it in the audio, and the longer the
//! audio of one call, the more often it leaves French for English half-way and
//! translates (« je continuerais jusqu'à la Préfecture » → « I continue just at
//! the prefecture »). On seven real voices, at the same 41 instants, a reading
//! had English in it 0 % of the time over 6 s of audio, 17 % over 10 s and 51 %
//! over 20 s (#155). The English is in the encoder's output already: forbidding
//! English words, or starting the decoder in French, does not bring the French
//! back. A shorter call does.
//!
//! So a reading with English words in it is made again over pieces of at most
//! [`SHORT_PIECE_S`], and the second reading stands only when it puts French in
//! the place of the English ([`Relistening::prefers`]). An English word that was
//! said is heard again as it was, and the first reading stays; so does a
//! dictation in English, which stops being heard twice after
//! [`CONFIRMED_ENOUGH`] confirmations.
//!
//! Each piece is a call of its own: the engine writes its first word as the
//! start of a sentence. [`append_piece`] takes that capital back.

use crate::join::{bare, goes_on, is_opener, lowercase_letter};
use crate::Word;

/// Longest piece of a second reading: the longest call in which the engine
/// never left French on the voices measured.
pub(crate) const SHORT_PIECE_S: f32 = 6.0;
/// Second readings in a row that confirm the English before the dictation is
/// taken to be in English: hearing it all twice made it late.
const CONFIRMED_ENOUGH: usize = 2;

/// Common English words that are not French ones (« but » aside: it only costs
/// a second reading).
const ENGLISH: &[&str] = &[
    "the", "and", "you", "we", "of", "that", "this", "with", "they", "was", "were", "from", "your",
    "which", "what", "when", "where", "would", "could", "will", "have", "are", "there", "right",
    "she", "their", "our", "then", "than", "been", "has", "had", "did", "how", "who", "why",
    "because", "these", "them", "about", "it's", "i", "it", "is", "at", "to", "in", "an", "but",
    "for", "not", "i'm", "we're", "we've", "you're", "don't", "can't",
];
const FRENCH: &[&str] = &[
    "le", "la", "les", "de", "des", "du", "un", "une", "et", "est", "vous", "je", "tu", "il",
    "elle", "on", "nous", "que", "qui", "dans", "pour", "sur", "pas", "avec", "c'est", "au", "aux",
    "ce", "cette", "donc", "mais", "en", "à", "ça", "où",
];
/// In [`FRENCH`], and as common in English: no proof that French is back.
const ALSO_ENGLISH: &[&str] = &["on"];

/// What one dictation remembers from a reading to the next. A new dictation
/// starts with a new one.
#[derive(Debug, Default)]
pub struct Relistening {
    /// Second readings in a row that confirmed the English.
    confirmed: usize,
}

impl Relistening {
    /// Whether `first`, heard in one call over `seconds` of audio, is to be
    /// heard again in short pieces.
    pub(crate) fn is_due(&mut self, first: &[Word], seconds: f32) -> bool {
        if count(first, FRENCH) > count(first, ALSO_ENGLISH) {
            self.confirmed = 0;
        }
        seconds > SHORT_PIECE_S && self.confirmed < CONFIRMED_ENOUGH && count(first, ENGLISH) > 0
    }

    /// Whether `again`, the same audio heard in short pieces, stands instead of
    /// `first`: at most half the English words, and more French ones.
    pub(crate) fn prefers(&mut self, again: &[Word], first: &[Word]) -> bool {
        let is_french = count(again, ENGLISH) * 2 <= count(first, ENGLISH)
            && count(again, FRENCH) > count(first, FRENCH);
        self.confirmed = if is_french { 0 } else { self.confirmed + 1 };
        is_french
    }
}

fn count(words: &[Word], listed: &[&str]) -> usize {
    words
        .iter()
        .filter(|word| {
            let word = word.text.to_lowercase().replace('’', "'");
            listed.contains(&word.trim_matches(|c: char| !c.is_alphanumeric()))
        })
        .count()
}

/// Puts `piece`, a call of its own, after the pieces `heard` before it.
///
/// `first` heard across the cut: when it has the same two words there, they are
/// written its way (case, and the mark between them). Otherwise:
/// - the capital the engine gives to the first word of a call goes,
///   mid-sentence, if the word never opens a name ([`is_opener`]) or if
///   `first` has it in lowercase;
/// - a period before a word heard in lowercase goes: the engine closes the end
///   of a call as a sentence, and this one goes on.
pub(crate) fn append_piece(first: &[Word], heard: &mut Vec<Word>, mut piece: Vec<Word>) {
    let following = piece.get(1).map(|word| word.text.clone());
    if let (Some(last), Some(next)) = (heard.last_mut(), piece.first_mut()) {
        if let Some((before, after)) = heard_together(first, last, next) {
            last.text = before.text.clone();
            next.text = format!("{}{}", unmarked(&after.text), marks(&next.text));
        } else if next.text.starts_with(char::is_lowercase) {
            if let Some(unclosed) = last.text.strip_suffix('.').filter(|t| !t.ends_with('.')) {
                last.text = unclosed.to_string();
            }
        } else if goes_on(&last.text) {
            let core = bare(&next.text);
            let is_common = first
                .iter()
                .any(|word| word.text.starts_with(char::is_lowercase) && bare(&word.text) == core);
            if is_common || is_opener(&next.text, following.as_deref()) {
                next.text = lowercase_letter(&next.text);
            }
        }
    }
    heard.append(&mut piece);
}

/// `last` then `next` as `reading` wrote them side by side, if it did so once:
/// twice, nothing says which one the cut is in.
fn heard_together<'a>(
    reading: &'a [Word],
    last: &Word,
    next: &Word,
) -> Option<(&'a Word, &'a Word)> {
    let (last, next) = (bare(&last.text), bare(&next.text));
    let mut pairs = reading
        .windows(2)
        .filter(|pair| bare(&pair[0].text) == last && bare(&pair[1].text) == next);
    let pair = pairs.next()?;
    (pairs.next().is_none() && !last.is_empty() && !next.is_empty()).then(|| (&pair[0], &pair[1]))
}

fn unmarked(word: &str) -> &str {
    word.trim_end_matches(|c: char| !c.is_alphanumeric())
}

/// The punctuation a word ends on.
fn marks(word: &str) -> &str {
    &word[unmarked(word).len()..]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &str) -> Vec<Word> {
        text.split_whitespace()
            .map(|word| Word {
                text: word.to_string(),
                start_s: 0.0,
                end_s: 0.0,
            })
            .collect()
    }

    /// `pieces` put end to end, `first` being the reading of the whole.
    fn appended(first: &str, pieces: &[&str]) -> String {
        let mut heard = Vec::new();
        for piece in pieces {
            append_piece(&words(first), &mut heard, words(piece));
        }
        let texts: Vec<&str> = heard.iter().map(|word| word.text.as_str()).collect();
        texts.join(" ")
    }

    #[test]
    fn a_second_reading_stands_only_when_french_takes_the_place_of_english() {
        let french = "Ensuite je continue jusqu'à la préfecture";
        for (first, again, stands) in [
            ("Then I continue to the prefecture", french, true),
            // Half the English is still there, or no more French than before.
            ("I was at the place", "je the place at", true),
            ("I was at the place", "je was the place at", false),
            ("I call you back", "Colle bac", false),
            // An English word that was said comes back.
            ("On regarde The Voice", "On regarde The Voice", false),
        ] {
            assert_eq!(
                Relistening::default().prefers(&words(again), &words(first)),
                stands,
                "{first} / {again}"
            );
        }
    }

    #[test]
    fn a_reading_is_made_again_when_it_is_long_and_has_english_in_it() {
        let mut relistening = Relistening::default();
        assert!(relistening.is_due(&words("vous passez. It's the line"), 6.1));
        assert!(!relistening.is_due(&words("vous passez. It's the line"), 6.0));
        assert!(!relistening.is_due(&words("c'est la ligne du tram"), 12.0));
        assert!(!relistening.is_due(&[], 12.0));
    }

    #[test]
    fn english_confirmed_twice_in_a_row_is_no_longer_heard_again_until_french_comes_back() {
        let english = words("I will call you back in the morning");
        let mut relistening = Relistening::default();
        for _ in 0..CONFIRMED_ENOUGH {
            assert!(relistening.is_due(&english, 10.0));
            assert!(!relistening.prefers(&english, &english));
        }
        assert!(!relistening.is_due(&english, 10.0));
        // French alone, in a short reading: enough to listen again.
        assert!(!relistening.is_due(&words("je rentre"), 2.0));
        assert!(relistening.is_due(&english, 10.0));
        // « on » is English too: it proves nothing.
        assert!(!relistening.prefers(&english, &english));
        assert!(!relistening.prefers(&english, &english));
        assert!(!relistening.is_due(&words("I will call you back on Monday"), 10.0));
        assert!(!relistening.is_due(&words("on rentre et"), 2.0));
        assert!(relistening.is_due(&english, 10.0));
        // A second reading that stands starts the count again.
        assert!(!relistening.prefers(&english, &english));
        assert!(relistening.prefers(&words("je vous rappelle dans la matinée"), &english));
        assert!(!relistening.prefers(&english, &english));
        assert!(relistening.is_due(&english, 10.0));
        assert!(Relistening::default().is_due(&english, 10.0));
    }

    #[test]
    fn a_capital_the_cut_gave_goes_and_the_others_stay() {
        for (pieces, joined) in [
            // Heard on the public recordings of #155.
            (
                &["la ligne du tram. Mais", "C'est pas bien compliqué"][..],
                "la ligne du tram. Mais c'est pas bien compliqué",
            ),
            (
                &["suivre à gauche", "Et à ce moment là,", "Vous arrivez"],
                "suivre à gauche et à ce moment là, vous arrivez",
            ),
            (&["un fait", "Tout le long"], "un fait tout le long"),
            // The start of a sentence, a name, an acronym.
            (
                &["la ligne du tram.", "C'est tout droit"],
                "la ligne du tram. C'est tout droit",
            ),
            (&["C'est où ?", "Là-bas"], "C'est où ? Là-bas"),
            (&["la place", "Grenette, donc"], "la place Grenette, donc"),
            (&["au cinéma", "La Nef"], "au cinéma La Nef"),
            (&["place", "Notre-Dame"], "place Notre-Dame"),
            (&["chez", "L'Oréal"], "chez L'Oréal"),
            (&["avec la", "SNCF"], "avec la SNCF"),
        ] {
            assert_eq!(appended("", pieces), joined);
        }
    }

    #[test]
    fn a_word_the_long_reading_has_in_lowercase_is_no_name() {
        let first = "je continue on the avenue, then Grenette";
        assert_eq!(
            appended(first, &["là je", "Continue sur l'avenue et", "Grenette"]),
            "là je continue sur l'avenue et Grenette"
        );
        // Nothing says that this one is not: it stays as heard.
        assert_eq!(appended("", &["là je", "Continue"]), "là je Continue");
    }

    #[test]
    fn a_period_goes_only_with_a_proof_that_the_sentence_goes_on() {
        // The next piece was heard as the middle of a sentence.
        assert_eq!(
            appended("", &["un grand carré.", "là où vous allez"]),
            "un grand carré là où vous allez"
        );
        assert_eq!(appended("", &["Attends...", "je"]), "Attends... je");
        // The long reading has the two words with nothing, or a comma, between.
        let first = "tu passes devant la gare, Bastille aussi and it's the first";
        assert_eq!(
            appended(first, &["tu passes devant la gare.", "Bastille aussi. Et"]),
            "tu passes devant la gare, Bastille aussi. Et"
        );
        let first = "Tu prends la rue puis traverse the place";
        assert_eq!(
            appended(first, &["Tu prends la rue puis.", "Traverse, la place"]),
            "Tu prends la rue puis traverse, la place"
        );
        // Twice there: no proof. A sentence that ends for the long reading too.
        assert_eq!(
            appended("à droite la rue à droite la rue", &["à droite.", "La rue"]),
            "à droite. La rue"
        );
        assert_eq!(
            appended("the tram. Je prends", &["le tram", "Je prends"]),
            "le tram. Je prends"
        );
    }
}
