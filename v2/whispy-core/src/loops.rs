//! Loops of the engine, told from repetitions that were said.
//!
//! Parakeet sometimes gets stuck at the end of the audio (a dictation cut
//! short) and writes a few words again and again: « pour la ville de la ville
//! de la ville de la ville ». What tells it from « on y va, on y va, on y va »
//! said for real is the time the engine gives the words: the loop is written
//! in a single step of the decoder, its words have no time of their own
//! (nine words in 0.05 s), while a repetition that was said takes the time of
//! saying it (0.16 s a word at the fastest, measured on 60 synthetic
//! repetitions). No wording tells them apart, so no text rule is safe.

use crate::Word;

/// Longest group of words that is read as a loop.
const LONGEST_LOOP: usize = 12;
/// A word of a loop takes less than this (seconds) on average. One encoder
/// frame is 0.08 s; a word that was said lasts a frame at least.
const LOOP_WORD_S: f32 = 0.04;

/// `words` without the loops of the engine: a group of two words or more that
/// comes three times in a row or more, the times after the first (and the
/// start of one more) taking no time of their own, is kept once.
pub(crate) fn without_loops(words: Vec<Word>) -> Vec<Word> {
    let cores: Vec<String> = words.iter().map(|word| core(&word.text)).collect();
    let mut kept = Vec::with_capacity(words.len());
    let mut i = 0;
    while i < words.len() {
        let Some((first_copy_end, end)) = loop_at(&words, &cores, i) else {
            kept.push(words[i].clone());
            i += 1;
            continue;
        };
        // The first time stays, with the punctuation the loop ended on.
        kept.extend_from_slice(&words[i..first_copy_end]);
        let closing: String = words[end - 1]
            .text
            .chars()
            .rev()
            .take_while(|c| !c.is_alphanumeric())
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        if let Some(last) = kept.last_mut() {
            if !last.text.ends_with(|c: char| !c.is_alphanumeric()) {
                last.text.push_str(&closing);
            }
        }
        i = end;
    }
    kept
}

/// The word without its punctuation, lowercase.
fn core(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric() || *c == '\'' || *c == '-')
        .flat_map(char::to_lowercase)
        .collect()
}

/// If a loop starts at `at`: where its first time ends, and where it ends. The times after the first, and the start of one more, are
/// those that take no time of their own.
fn loop_at(words: &[Word], cores: &[String], at: usize) -> Option<(usize, usize)> {
    for length in 2..=LONGEST_LOOP.min((words.len() - at) / 3) {
        let group = &cores[at..at + length];
        if group.iter().all(|word| *word == group[0]) {
            continue;
        }
        let mut end = at + length;
        while end < words.len() && cores[end] == group[(end - at) % length] {
            end += 1;
        }
        let times = (end - at) / length;
        if times < 3 {
            continue;
        }
        // From the second time: how long the words last, one with another.
        let from = at + length;
        let span = words[end - 1].end_s - words[from].start_s;
        if span < LOOP_WORD_S * (end - from) as f32 {
            return Some((at + length, end));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Words at 0.3 s each, one after the other, as said.
    fn said(texts: &[&str]) -> Vec<Word> {
        timed(
            texts
                .iter()
                .enumerate()
                .map(|(i, t)| (*t, i as f32 * 0.3, i as f32 * 0.3 + 0.25)),
        )
    }

    fn timed<'a>(words: impl Iterator<Item = (&'a str, f32, f32)>) -> Vec<Word> {
        words
            .map(|(text, start_s, end_s)| Word {
                text: text.to_string(),
                start_s,
                end_s,
            })
            .collect()
    }

    fn texts(words: &[Word]) -> String {
        words
            .iter()
            .map(|w| w.text.as_str())
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// What the engine gave for a real voice cut mid-sentence (whispy#150): the
    /// loop has the time of the last frame.
    #[test]
    fn a_loop_without_time_of_its_own_is_kept_once() {
        let mut heard = timed(
            [
                ("le", 5.67, 5.83),
                ("principal", 5.83, 6.23),
                ("centre", 6.23, 6.55),
                ("d'intérêt", 6.55, 6.95),
                ("pour", 6.95, 7.03),
                ("la", 7.03, 7.11),
            ]
            .into_iter(),
        );
        heard.extend(timed(
            [
                "ville", "de", "la", "ville", "de", "la", "ville", "de", "la", "ville.",
            ]
            .into_iter()
            .map(|t| (t, 7.11, 7.16)),
        ));
        assert_eq!(
            texts(&without_loops(heard)),
            "le principal centre d'intérêt pour la ville de."
        );
    }

    #[test]
    fn a_repetition_that_was_said_stays() {
        for phrase in [
            "on y va, on y va, on y va, ça marche.",
            "c'est bon c'est bon c'est bon alors",
            "ça va ça va ça va très bien",
            "tout droit, tout droit, tout droit puis à gauche",
            "à gauche à gauche à gauche à gauche",
            "Non non non",
            "très très très bien",
            "Allez, allez, allez, on y va.",
        ] {
            let words: Vec<&str> = phrase.split(' ').collect();
            let heard = said(&words);
            assert_eq!(without_loops(heard.clone()), heard, "{phrase}");
        }
    }

    /// The fastest repetition measured: 0.16 s a word.
    #[test]
    fn a_fast_repetition_stays() {
        let words = ["on", "y", "va"].repeat(4);
        let heard = timed(
            words
                .iter()
                .enumerate()
                .map(|(i, t)| (*t, i as f32 * 0.16, i as f32 * 0.16 + 0.1)),
        );
        assert_eq!(without_loops(heard.clone()), heard);
    }

    #[test]
    fn text_without_a_loop_is_untouched() {
        let heard = said(&[
            "Bonjour,", "je", "voulais", "te", "dire", "que", "je", "viens.",
        ]);
        assert_eq!(without_loops(heard.clone()), heard);
        assert!(without_loops(Vec::new()).is_empty());
    }
}
