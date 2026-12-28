//! PCM to text: split, gate, prepare, transcribe, fall back.

use crate::audio::{self, LOUDNESS_TARGET_RMS, SILENCE_RMS_THRESHOLD};
use crate::clean;
use crate::dictionary::Dictionary;
use crate::itn;
use crate::join::lowercase_opener;
use crate::lazy::{Lazy, FALLBACK_IDLE};
use crate::parakeet::Parakeet;
use crate::relisten::{self, Relistening, SHORT_PIECE_S};
use crate::split::{self, MAX_PIECE_S};
use crate::vad;
use crate::whisper::Whisper;
use crate::{models, Error, Transcriber, Word};

/// The engine the app uses, chosen by the bench (v2/bench/REPORT.md).
pub const DEFAULT_ENGINE: EngineKind = EngineKind::Parakeet;
/// The engine tried when the default one returns nothing; `None` for no fallback.
pub const DEFAULT_FALLBACK: Option<EngineKind> = Some(EngineKind::Whisper);
/// How a clip is prepared before the engine sees it.
pub const DEFAULT_STRATEGY: Strategy = Strategy::Padded;

/// Clips shorter than this get silence around them under [`Strategy::Padded`].
pub const SHORT_CLIP_S: f32 = 3.0;
/// Silence added before and after a short clip under [`Strategy::Padded`].
pub const PAD_S: f32 = 0.5;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EngineKind {
    Parakeet,
    Whisper,
}

impl EngineKind {
    pub const ALL: [EngineKind; 2] = [EngineKind::Parakeet, EngineKind::Whisper];

    pub fn name(self) -> &'static str {
        match self {
            EngineKind::Parakeet => "parakeet",
            EngineKind::Whisper => "whisper",
        }
    }

    /// Loads the engine from the model files already on the Mac (see [`models`]).
    pub fn load(self) -> Result<Box<dyn Transcriber>, Error> {
        Ok(match self {
            EngineKind::Parakeet => Box::new(Parakeet::load(&models::parakeet_dir()?)?),
            EngineKind::Whisper => Box::new(Whisper::load(&models::whisper_model()?)?),
        })
    }

    /// The engine as a [`Lazy`]: loaded on its first call, freed after `idle`.
    /// Its model files are checked now, so a missing one fails at startup,
    /// not in the middle of a dictation.
    pub fn lazy(self, idle: std::time::Duration) -> Result<Lazy, Error> {
        match self {
            EngineKind::Parakeet => models::parakeet_dir().map(drop)?,
            EngineKind::Whisper => models::whisper_model().map(drop)?,
        }
        Ok(Lazy::new(self.name(), idle, move || self.load()))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Strategy {
    /// The clip as captured, no gate, no change.
    Raw,
    /// V1's gates (near-silence, too little voice), then the clip cut to its
    /// voiced span plus a margin.
    Gated,
    /// `Gated`, and a quiet clip scaled up to `LOUDNESS_TARGET_RMS`.
    Louder,
    /// `Louder`, and a clip under `SHORT_CLIP_S` padded with `PAD_S` of
    /// silence on each side.
    Padded,
}

impl Strategy {
    pub const ALL: [Strategy; 4] = [
        Strategy::Raw,
        Strategy::Gated,
        Strategy::Louder,
        Strategy::Padded,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Strategy::Raw => "raw",
            Strategy::Gated => "gated",
            Strategy::Louder => "louder",
            Strategy::Padded => "padded",
        }
    }

    /// The engine's input for one piece, or `None` when a gate drops it.
    pub fn prepare(self, piece: &[f32]) -> Option<Vec<f32>> {
        if self == Strategy::Raw {
            return Some(piece.to_vec());
        }
        if audio::peak_rms(piece) < SILENCE_RMS_THRESHOLD {
            return None;
        }
        let span = vad::speech_span(piece);
        if !span.carries_speech() {
            return None;
        }
        let trimmed = vad::trimmed_to_speech(piece, &span);
        if self == Strategy::Gated {
            return Some(trimmed.to_vec());
        }
        let louder =
            audio::louder_copy(trimmed, LOUDNESS_TARGET_RMS).unwrap_or_else(|| trimmed.to_vec());
        if self == Strategy::Padded && audio::seconds(&louder) < SHORT_CLIP_S {
            return Some(audio::padded(&louder, PAD_S, PAD_S));
        }
        Some(louder)
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Transcript {
    /// Text to insert; empty when there was nothing to transcribe, or only
    /// hesitations ([`crate::clean`]).
    pub text: String,
    /// Engine that heard words, `None` when none did.
    pub engine: Option<&'static str>,
}

pub struct Pipeline {
    primary: Box<dyn Transcriber>,
    fallback: Option<Box<dyn Transcriber>>,
    strategy: Strategy,
    is_cleaning: bool,
    dictionary: Dictionary,
}

impl Pipeline {
    pub fn new(
        primary: Box<dyn Transcriber>,
        fallback: Option<Box<dyn Transcriber>>,
        strategy: Strategy,
    ) -> Self {
        Pipeline {
            primary,
            fallback,
            strategy,
            is_cleaning: true,
            dictionary: Dictionary::default(),
        }
    }

    /// Whether [`Pipeline::transcribe`] cleans the text ([`crate::clean`]); on
    /// until told otherwise.
    pub fn set_cleaning(&mut self, is_cleaning: bool) {
        self.is_cleaning = is_cleaning;
    }

    /// The user's corrections [`Pipeline::transcribe`] makes; none until told
    /// otherwise.
    pub fn set_dictionary(&mut self, dictionary: Dictionary) {
        self.dictionary = dictionary;
    }

    /// The primary engine's name, for the journal of a dictation whose text came
    /// from rolling passes (see [`Transcriber::name`]).
    pub fn primary_name(&self) -> &'static str {
        self.primary.name()
    }

    /// The configuration the bench chose: `DEFAULT_ENGINE`, `DEFAULT_FALLBACK`, `DEFAULT_STRATEGY`.
    /// The primary engine is loaded now; the fallback only when the primary
    /// first returns nothing, and it is freed after [`FALLBACK_IDLE`] unused.
    pub fn load_default() -> Result<Self, Error> {
        let fallback = DEFAULT_FALLBACK
            .map(|kind| kind.lazy(FALLBACK_IDLE))
            .transpose()?
            .map(|lazy| Box::new(lazy) as Box<dyn Transcriber>);
        Ok(Pipeline::new(
            DEFAULT_ENGINE.load()?,
            fallback,
            DEFAULT_STRATEGY,
        ))
    }

    /// Text for a whole dictation (16 kHz mono). Long audio is split into
    /// pieces of at most `MAX_PIECE_S`, so memory stays bounded.
    /// Hesitations, corrections and emojis are cleaned ([`crate::clean`], see
    /// [`Pipeline::set_cleaning`]), numbers come out in digits ([`crate::itn`]),
    /// then the user's corrections are made ([`crate::dictionary`]).
    pub fn transcribe(&mut self, samples: &[f32]) -> Result<Transcript, Error> {
        let mut transcript = self.transcribe_raw(samples)?;
        transcript.text = written(&transcript.text, self.is_cleaning, &self.dictionary);
        Ok(transcript)
    }

    /// [`Pipeline::transcribe`] with the text left as the engine wrote it:
    /// the rolling dictation joins passages first and rewrites the joined
    /// text, so a number or a correction is never cut between two of them.
    pub fn transcribe_raw(&mut self, samples: &[f32]) -> Result<Transcript, Error> {
        self.transcribe_raw_in(samples, &mut Relistening::default())
    }

    /// [`Pipeline::transcribe_raw`] for a part of a dictation, which remembers
    /// its second readings in `relistening`.
    pub(crate) fn transcribe_raw_in(
        &mut self,
        samples: &[f32],
        relistening: &mut Relistening,
    ) -> Result<Transcript, Error> {
        let mut text = String::new();
        let mut engine = None;
        for range in split::pieces(samples, MAX_PIECE_S) {
            let piece = self.transcribe_piece(&samples[range], relistening)?;
            if piece.text.is_empty() {
                continue;
            }
            engine = engine.or(piece.engine);
            // ponytail: a space, and no capital in the middle of a sentence; the
            // period a piece cut mid-sentence ends on stays.
            let piece = lowercase_opener(&text, &piece.text);
            if !text.is_empty() {
                text.push(' ');
            }
            text.push_str(&piece);
        }
        Ok(Transcript { text, engine })
    }

    /// The words of one window with their time in it, for the rolling
    /// re-transcription ([`crate::stream`]): the gates of [`Strategy::prepare`]
    /// (a window with no loud or no voiced part has no words) and the louder
    /// copy, but neither trim nor padding, so a word's time is its time in
    /// `window`. The primary engine only, no fallback; `None` when it has no
    /// timings. A word without a letter or digit is dropped, as in [`worded`].
    /// English in the middle of French is heard again ([`crate::relisten`]).
    pub(crate) fn transcribe_timed(
        &mut self,
        window: &[f32],
        relistening: &mut Relistening,
    ) -> Result<Option<Vec<Word>>, Error> {
        let Some(first) = self.hear_timed(window)? else {
            return Ok(None);
        };
        let again = self.hear_again(window, &first, relistening);
        let mut words = again.unwrap_or(first);
        words.retain(|word| has_a_word(&word.text));
        Ok(Some(words))
    }

    /// One call of the primary engine for the words of `samples`; no call and
    /// no words when they hold no speech.
    fn hear_timed(&mut self, samples: &[f32]) -> Result<Option<Vec<Word>>, Error> {
        if audio::peak_rms(samples) < SILENCE_RMS_THRESHOLD
            || !vad::speech_span(samples).carries_speech()
        {
            return Ok(Some(Vec::new()));
        }
        let louder = audio::louder_copy(samples, LOUDNESS_TARGET_RMS);
        self.primary
            .transcribe_timed(louder.as_deref().unwrap_or(samples))
    }

    /// The words of `samples` heard again in short pieces, when `first`, what
    /// one call heard in them, is French gone to English ([`crate::relisten`]);
    /// `None` when `first` stands. A call that fails leaves `first` too: what
    /// was heard is not lost to a second look at it.
    fn hear_again(
        &mut self,
        samples: &[f32],
        first: &[Word],
        relistening: &mut Relistening,
    ) -> Option<Vec<Word>> {
        if !relistening.is_due(first, audio::seconds(samples)) {
            return None;
        }
        let mut again = Vec::new();
        for range in split::pieces(samples, SHORT_PIECE_S) {
            let start_s = audio::seconds(&samples[..range.start]);
            let mut piece = self.hear_timed(&samples[range]).ok()??;
            if !piece.iter().any(|word| has_a_word(&word.text)) {
                continue;
            }
            for word in &mut piece {
                word.start_s += start_s;
                word.end_s += start_s;
            }
            relisten::append_piece(first, &mut again, piece);
        }
        relistening.prefers(&again, first).then_some(again)
    }

    fn transcribe_piece(
        &mut self,
        piece: &[f32],
        relistening: &mut Relistening,
    ) -> Result<Transcript, Error> {
        let Some(input) = self.strategy.prepare(piece) else {
            return Ok(Transcript::default());
        };
        let text = worded(self.primary.transcribe(&input)?);
        if !text.is_empty() {
            // The times are not known, nor needed: the text is all that is kept.
            let first: Vec<Word> = text
                .split_whitespace()
                .map(|word| Word {
                    text: word.to_string(),
                    start_s: 0.0,
                    end_s: 0.0,
                })
                .collect();
            let again = self.hear_again(&input, &first, relistening);
            return Ok(Transcript {
                text: again.map_or(text, |words| joined(&words)),
                engine: Some(self.primary.name()),
            });
        }
        match self.fallback.as_mut() {
            Some(fallback) => {
                let text = worded(fallback.transcribe(&input)?);
                let engine = (!text.is_empty()).then(|| fallback.name());
                Ok(Transcript { text, engine })
            }
            None => Ok(Transcript::default()),
        }
    }
}

/// What the engine heard as it is written: cleaned, then numbers in digits,
/// then the user's corrections, last so that nothing touches them.
pub(crate) fn written(text: &str, is_cleaning: bool, dictionary: &Dictionary) -> String {
    dictionary.apply(&if is_cleaning {
        itn::normalize(&clean::clean(text))
    } else {
        itn::normalize(text)
    })
}

/// An answer without a single letter or digit is no answer: Parakeet returns
/// "..." on some quiet speech, which would be pasted as is and keep the
/// fallback from trying.
fn worded(text: String) -> String {
    if has_a_word(&text) {
        text
    } else {
        String::new()
    }
}

fn has_a_word(text: &str) -> bool {
    text.chars().any(char::is_alphanumeric)
}

/// `words` end to end, a space between them.
pub(crate) fn joined(words: &[Word]) -> String {
    words
        .iter()
        .map(|word| word.text.as_str())
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Answers a fixed text, and records how long each input was.
    struct Scripted {
        answer: &'static str,
        seen_lengths: std::sync::Arc<std::sync::Mutex<Vec<usize>>>,
    }

    impl Transcriber for Scripted {
        fn name(&self) -> &'static str {
            if self.answer.is_empty() {
                "mute"
            } else {
                "scripted"
            }
        }
        fn transcribe(&mut self, samples: &[f32]) -> Result<String, Error> {
            self.seen_lengths.lock().unwrap().push(samples.len());
            Ok(self.answer.to_string())
        }
    }

    fn scripted(
        answer: &'static str,
    ) -> (
        Box<dyn Transcriber>,
        std::sync::Arc<std::sync::Mutex<Vec<usize>>>,
    ) {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        (
            Box::new(Scripted {
                answer,
                seen_lengths: seen.clone(),
            }),
            seen,
        )
    }

    fn voiced(seconds: f32, amplitude: f32) -> Vec<f32> {
        let count = (seconds * audio::SAMPLE_RATE as f32) as usize;
        (0..count)
            .map(|i| {
                let t = i as f32 / audio::SAMPLE_RATE as f32;
                (1..=10)
                    .map(|h| amplitude * (2.0 * std::f32::consts::PI * 150.0 * h as f32 * t).sin())
                    .sum::<f32>()
            })
            .collect()
    }

    #[test]
    fn silence_never_reaches_an_engine_once_gated() {
        let (engine, seen) = scripted("Thank you.");
        let mut pipeline = Pipeline::new(engine, None, Strategy::Gated);
        let transcript = pipeline.transcribe(&vec![0.0; 16_000]).unwrap();
        assert_eq!(transcript, Transcript::default());
        assert!(seen.lock().unwrap().is_empty());
    }

    #[test]
    fn the_text_is_cleaned_unless_the_setting_is_off() {
        let (engine, _) = scripted("Euh, il en faut trois, non, quatre.");
        let mut pipeline = Pipeline::new(engine, None, Strategy::Raw);
        let clip = [0.0; 16_000];
        let text = |pipeline: &mut Pipeline| pipeline.transcribe(&clip).unwrap().text;
        assert_eq!(text(&mut pipeline), "Il en faut 4.");
        pipeline.set_cleaning(false);
        assert_eq!(text(&mut pipeline), "Euh, il en faut 3, non, 4.");
        assert_eq!(
            pipeline.transcribe_raw(&clip).unwrap().text,
            "Euh, il en faut trois, non, quatre."
        );
    }

    #[test]
    fn the_users_corrections_are_made_last() {
        let (engine, _) = scripted("Euh, cloud code à quatorze heures.");
        let mut pipeline = Pipeline::new(engine, None, Strategy::Raw);
        let mut dictionary = Dictionary::default();
        dictionary.add("cloud code", "Claude Code");
        // What the user saw is what the numbers became, and « euh » is theirs to write.
        dictionary.add("14 heures", "euh, quatorze heures");
        pipeline.set_dictionary(dictionary);
        let clip = [0.0; 16_000];
        assert_eq!(
            pipeline.transcribe(&clip).unwrap().text,
            "Claude Code à euh, quatorze heures."
        );
        pipeline.set_dictionary(Dictionary::default());
        assert_eq!(
            pipeline.transcribe(&clip).unwrap().text,
            "Cloud code à 14 heures."
        );
    }

    #[test]
    fn raw_sends_the_clip_untouched() {
        let (engine, seen) = scripted("Thank you.");
        let mut pipeline = Pipeline::new(engine, None, Strategy::Raw);
        let transcript = pipeline.transcribe(&vec![0.0; 16_000]).unwrap();
        assert_eq!(transcript.text, "Thank you.");
        assert_eq!(*seen.lock().unwrap(), vec![16_000]);
    }

    #[test]
    fn the_fallback_answers_when_the_primary_is_empty() {
        let (primary, _) = scripted("");
        let (fallback, _) = scripted("à améliorer, je pense");
        let mut pipeline = Pipeline::new(primary, Some(fallback), Strategy::Louder);
        let mut clip = vec![0.0; 8_000];
        clip.extend(voiced(1.0, 0.012));
        let transcript = pipeline.transcribe(&clip).unwrap();
        assert_eq!(transcript.text, "à améliorer, je pense");
        assert_eq!(transcript.engine, Some("scripted"));
    }

    #[test]
    fn punctuation_alone_counts_as_empty_and_calls_the_fallback() {
        let (primary, _) = scripted("...");
        let (fallback, _) = scripted("à améliorer, je pense");
        let mut pipeline = Pipeline::new(primary, Some(fallback), Strategy::Louder);
        let mut clip = vec![0.0; 8_000];
        clip.extend(voiced(1.0, 0.012));
        let transcript = pipeline.transcribe(&clip).unwrap();
        assert_eq!(transcript.text, "à améliorer, je pense");

        let (primary, _) = scripted("...");
        let mut pipeline = Pipeline::new(primary, None, Strategy::Louder);
        assert_eq!(pipeline.transcribe(&clip).unwrap(), Transcript::default());
    }

    #[test]
    fn short_clips_are_padded_and_quiet_ones_made_louder() {
        let clip = voiced(1.0, 0.012);
        let prepared = Strategy::Padded.prepare(&clip).unwrap();
        let louder = Strategy::Louder.prepare(&clip).unwrap();
        assert_eq!(
            prepared.len(),
            louder.len() + 2 * (PAD_S * audio::SAMPLE_RATE as f32) as usize
        );
        assert!((audio::rms(&louder) - LOUDNESS_TARGET_RMS).abs() < 0.002);
    }

    #[test]
    fn a_long_dictation_is_split_into_bounded_calls() {
        let (engine, seen) = scripted("mot");
        let mut pipeline = Pipeline::new(engine, None, Strategy::Raw);
        let transcript = pipeline.transcribe(&voiced(65.0, 0.01)).unwrap();
        let max_len = (MAX_PIECE_S * audio::SAMPLE_RATE as f32) as usize;
        let lengths = seen.lock().unwrap().clone();
        assert!(lengths.len() >= 4, "{lengths:?}");
        assert!(lengths.iter().all(|&len| len <= max_len));
        assert_eq!(transcript.text.split(' ').count(), lengths.len());
    }

    #[test]
    fn a_piece_of_a_long_dictation_opens_no_sentence_in_the_middle_of_one() {
        for (answer, joined) in [
            (
                "Et on tourne à gauche",
                "Et on tourne à gauche et on tourne à gauche",
            ),
            ("Et voilà.", "Et voilà. Et voilà."),
            ("Grenoble", "Grenoble Grenoble"),
        ] {
            let (engine, _) = scripted(answer);
            let mut pipeline = Pipeline::new(engine, None, Strategy::Raw);
            let transcript = pipeline.transcribe(&voiced(21.0, 0.01)).unwrap();
            assert_eq!(transcript.text, joined);
        }
    }

    /// Answers one timed word per call, and records how long each input was.
    struct Timed {
        seen_lengths: std::sync::Arc<std::sync::Mutex<Vec<usize>>>,
    }

    impl Transcriber for Timed {
        fn name(&self) -> &'static str {
            "timed"
        }
        fn transcribe(&mut self, _: &[f32]) -> Result<String, Error> {
            Ok(String::new())
        }
        fn transcribe_timed(&mut self, samples: &[f32]) -> Result<Option<Vec<Word>>, Error> {
            self.seen_lengths.lock().unwrap().push(samples.len());
            let word = |text: &str| Word {
                text: text.to_string(),
                start_s: 0.1,
                end_s: 0.4,
            };
            Ok(Some(vec![word("Oui"), word("..."), word("non.")]))
        }
    }

    /// Hears English in one call, and fails in every other.
    struct BreaksAtTheSecondLook;

    impl Transcriber for BreaksAtTheSecondLook {
        fn name(&self) -> &'static str {
            "breaks"
        }
        fn transcribe(&mut self, _: &[f32]) -> Result<String, Error> {
            Ok("Then I continue".to_string())
        }
        fn transcribe_timed(&mut self, _: &[f32]) -> Result<Option<Vec<Word>>, Error> {
            Err(Error::Inference("no memory".to_string()))
        }
    }

    #[test]
    fn a_second_reading_that_fails_leaves_the_first() {
        let mut pipeline = Pipeline::new(Box::new(BreaksAtTheSecondLook), None, Strategy::Raw);
        let transcript = pipeline.transcribe(&voiced(8.0, 0.05)).unwrap();
        assert_eq!(transcript.text, "Then I continue");
    }

    #[test]
    fn timed_words_are_gated_but_neither_trimmed_nor_padded() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut pipeline = Pipeline::new(
            Box::new(Timed {
                seen_lengths: seen.clone(),
            }),
            None,
            Strategy::Padded,
        );
        assert_eq!(
            pipeline
                .transcribe_timed(&vec![0.0; 16_000], &mut Relistening::default())
                .unwrap(),
            Some(Vec::new())
        );
        assert!(seen.lock().unwrap().is_empty(), "silence is gated");
        let mut window = vec![0.0; 16_000];
        window.extend(voiced(1.0, 0.012));
        window.extend(vec![0.0; 16_000]);
        let words = pipeline
            .transcribe_timed(&window, &mut Relistening::default())
            .unwrap()
            .unwrap();
        let texts: Vec<&str> = words.iter().map(|w| w.text.as_str()).collect();
        assert_eq!(texts, ["Oui", "non."], "a word without a letter is dropped");
        assert_eq!(*seen.lock().unwrap(), vec![window.len()]);
    }

    /// Measurement, not a check: `cargo test --release -- --ignored --nocapture timed_cost`.
    #[test]
    #[ignore]
    fn timed_cost_by_window_length() {
        let Ok(mut pipeline) = Pipeline::load_default() else {
            eprintln!("skipped: no model on this machine");
            return;
        };
        let reference = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../bench/reference");
        let mut speech = Vec::new();
        for name in [
            "fr-long-projet.wav",
            "fr-long-vacances.wav",
            "en-long-project.wav",
            "en-long-holidays.wav",
        ] {
            speech.extend(audio::read_wav(&reference.join(name)).unwrap());
        }
        for seconds in [5, 10, 15, 20] {
            let window = &speech[..(seconds * audio::SAMPLE_RATE as usize).min(speech.len())];
            let mut took = Vec::new();
            for _ in 0..4 {
                let started = std::time::Instant::now();
                let words = pipeline
                    .transcribe_timed(window, &mut Relistening::default())
                    .unwrap()
                    .unwrap();
                took.push((started.elapsed().as_secs_f32(), words.len()));
            }
            eprintln!("window {seconds:>2} s: {took:?}");
        }
        eprintln!("pool: {:.1} s of reference speech", audio::seconds(&speech));
    }
}
