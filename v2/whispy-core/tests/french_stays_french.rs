//! A dictation in French holds no passage translated into English (#155), as
//! one block and typed while spoken, through the public API only: no model and
//! no recording. The engine here has the defect of the real one: over a long
//! call it hears English where French was said, over a short one it does not,
//! and it writes the first word of every call with a capital.

use std::sync::{Arc, Mutex};

use whispy_core::audio::SAMPLE_RATE;
use whispy_core::stream::Streamer;
use whispy_core::{Error, Pipeline, Strategy, Transcriber, Word};

/// Longer calls than this go to English.
const DRIFTS_PAST_S: f32 = 6.5;

/// What is said, word by word, each with what the engine writes for it over a
/// long call.
type Speech = Vec<(&'static str, &'static str)>;

/// `said` with the words a long call writes; both have as many words.
fn speech(said: &'static str, over_a_long_call: &'static str) -> Speech {
    let pairs: Speech = said.split(' ').zip(over_a_long_call.split(' ')).collect();
    assert_eq!(pairs.len(), said.split(' ').count());
    assert_eq!(pairs.len(), over_a_long_call.split(' ').count());
    pairs
}

fn itinerary() -> Speech {
    speech(
        "Ensuite je continue jusqu'à la préfecture et je coupe par la place Grenette",
        "Ensuite I continue just at prefecture and I cut by the place Grenette",
    )
}

/// Same words whatever the call: said in English.
fn english() -> Speech {
    let said = "I will call you back in the morning and then we go to the office with them";
    speech(said, said)
}

struct Drifting {
    speech: Speech,
    /// Seconds of audio of each call.
    calls: Arc<Mutex<Vec<f32>>>,
}

impl Drifting {
    fn hear(&self, samples: &[f32]) -> Vec<Word> {
        let duration_s = samples.len() as f32 / SAMPLE_RATE as f32;
        self.calls.lock().unwrap().push(duration_s);
        let mut words: Vec<Word> = voiced_runs(samples)
            .into_iter()
            // The speaker is in the middle of this one.
            .filter(|&(_, end_s)| end_s < duration_s - 0.05)
            .filter_map(|(start_s, end_s)| {
                let k = ((end_s - start_s - SHORTEST_WORD_S) / STEP_S).round();
                let (said, drifted) = self.speech.get(k as usize)?;
                let text = if duration_s > DRIFTS_PAST_S {
                    drifted
                } else {
                    said
                };
                Some(Word {
                    text: text.to_string(),
                    start_s,
                    end_s,
                })
            })
            .collect();
        if let Some(first) = words.first_mut() {
            first.text = first.text[..1].to_uppercase() + &first.text[1..];
        }
        words
    }
}

impl Transcriber for Drifting {
    fn name(&self) -> &'static str {
        "drifting"
    }
    fn transcribe(&mut self, samples: &[f32]) -> Result<String, Error> {
        let words = self.hear(samples);
        let texts: Vec<&str> = words.iter().map(|word| word.text.as_str()).collect();
        Ok(texts.join(" "))
    }
    fn transcribe_timed(&mut self, samples: &[f32]) -> Result<Option<Vec<Word>>, Error> {
        Ok(Some(self.hear(samples)))
    }
}

/// Word `k` lasts `SHORTEST_WORD_S + k * STEP_S`: how the engine knows it.
const SHORTEST_WORD_S: f32 = 0.3;
const STEP_S: f32 = 0.04;

/// The words `from..to` of a speech, 0.25 s apart; `breaths` are the words
/// followed by a longer pause, each longer than the one before.
fn said(from: usize, to: usize, breaths: &[usize]) -> Vec<f32> {
    let mut audio = silence(0.25);
    for k in from..to {
        let count = ((SHORTEST_WORD_S + k as f32 * STEP_S) * SAMPLE_RATE as f32) as usize;
        audio.extend((0..count).map(|i| {
            let t = i as f32 / SAMPLE_RATE as f32;
            (1..=10)
                .map(|h| 0.03 * (2.0 * std::f32::consts::PI * 150.0 * h as f32 * t).sin())
                .sum::<f32>()
        }));
        let breath = breaths.iter().position(|&word| word == k);
        audio.extend(silence(breath.map_or(0.25, |n| 0.4 + 0.1 * n as f32)));
    }
    audio
}

fn silence(seconds: f32) -> Vec<f32> {
    vec![0.0; (seconds * SAMPLE_RATE as f32) as usize]
}

/// The voiced runs of `samples`, as (start, end) seconds.
fn voiced_runs(samples: &[f32]) -> Vec<(f32, f32)> {
    let mut runs: Vec<(f32, f32)> = Vec::new();
    let mut was_loud = false;
    for (i, frame) in samples.chunks(SAMPLE_RATE as usize / 100).enumerate() {
        let is_loud = frame.iter().map(|s| s.abs()).sum::<f32>() / frame.len() as f32 > 0.02;
        let (start_s, end_s) = (i as f32 / 100.0, (i + 1) as f32 / 100.0);
        match runs.last_mut() {
            Some(run) if is_loud && was_loud => run.1 = end_s,
            _ if is_loud => runs.push((start_s, end_s)),
            _ => {}
        }
        was_loud = is_loud;
    }
    runs
}

fn pipeline(speech: Speech) -> (Pipeline, Arc<Mutex<Vec<f32>>>) {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let engine = Drifting {
        speech,
        calls: calls.clone(),
    };
    (
        Pipeline::new(Box::new(engine), None, Strategy::Padded),
        calls,
    )
}

fn as_one_block(audio: &[f32], pipeline: &mut Pipeline) -> String {
    pipeline.transcribe(audio).unwrap().text
}

/// Typed while spoken: a pass whenever one is due, then the stop.
fn while_spoken(audio: &[f32], pipeline: &mut Pipeline) -> String {
    let mut streamer = Streamer::new();
    let mut typed = String::new();
    for block in audio.chunks(800) {
        streamer.push(block);
        if streamer.is_pass_due() {
            typed.push_str(&streamer.pass(pipeline).unwrap().typed);
        }
    }
    typed + &streamer.finish(pipeline).unwrap().typed
}

const ITINERARY: &str =
    "Ensuite je continue jusqu'à la préfecture et je coupe par la place Grenette";
/// Breaths after « préfecture » and « coupe ».
fn itinerary_said() -> Vec<f32> {
    said(0, 13, &[5, 8])
}

const ENGLISH: &str = "I will call you back in the morning and then we go to the office with them";

#[test]
fn a_french_dictation_as_one_block_has_no_translated_passage() {
    let (mut pipeline, _) = pipeline(itinerary());
    assert_eq!(as_one_block(&itinerary_said(), &mut pipeline), ITINERARY);
}

#[test]
fn a_french_dictation_typed_while_spoken_has_no_translated_passage() {
    let (mut pipeline, _) = pipeline(itinerary());
    assert_eq!(while_spoken(&itinerary_said(), &mut pipeline), ITINERARY);
}

#[test]
fn an_english_word_that_was_said_stays() {
    let text = "On regarde The Voice ce soir et demain on a un meeting at the office";
    for dictate in [as_one_block, while_spoken] {
        let (mut pipeline, _) = pipeline(speech(text, text));
        assert_eq!(dictate(&said(0, 15, &[5, 8]), &mut pipeline), text);
    }
}

#[test]
fn a_dictation_in_english_stays_in_english_and_is_soon_heard_once() {
    for (dictate, name) in [
        (as_one_block as fn(&[f32], &mut Pipeline) -> String, "block"),
        (while_spoken, "live"),
    ] {
        let (mut pipeline, calls) = pipeline(english());
        // The sentence three times: about 50 s.
        let audio = said(0, 17, &[4, 8, 13]).repeat(3);
        let text = dictate(&audio, &mut pipeline);
        assert_eq!(text, [ENGLISH; 3].join(" "), "{name}");
        // Two second readings, then none: short calls stop.
        let calls = calls.lock().unwrap();
        let first_long = calls.iter().position(|&s| s > 6.0).unwrap();
        let short = calls[first_long..].iter().filter(|&&s| s <= 6.0).count();
        assert!(
            (2..=10).contains(&short),
            "{name}: {short} short calls in {calls:?}"
        );
    }
}

#[test]
fn french_after_english_is_listened_to_again() {
    // After the pause the first calls are short: their French is what starts
    // the listening again.
    let mut both = english();
    let first_french = both.len();
    both.extend(speech(
        "il me dit que je suis en retard",
        "he me tell that I am in late",
    ));
    let last = both.len();
    let (mut pipeline, _) = pipeline(both);
    let mut audio = said(0, first_french, &[4, 8, 13]);
    audio.extend(silence(3.0));
    audio.extend(said(first_french, last, &[first_french + 3]));
    let text = while_spoken(&audio, &mut pipeline);
    assert_eq!(
        text.to_lowercase(),
        format!("{ENGLISH} il me dit que je suis en retard").to_lowercase()
    );
}

#[test]
fn a_dictation_starts_afresh_after_one_in_english() {
    // No French left at all in the long reading: only a new count listens again.
    let mut both = english();
    let first_french = both.len();
    both.extend(speech(
        "je vous rappelle dans la matinée",
        "I you call in the morning",
    ));
    let last = both.len();
    for dictate in [as_one_block, while_spoken] {
        let (mut pipeline, _) = pipeline(both.clone());
        let english = said(0, first_french, &[4, 8, 13]).repeat(3);
        assert_eq!(dictate(&english, &mut pipeline), [ENGLISH; 3].join(" "));
        assert_eq!(
            dictate(
                &said(first_french, last, &[first_french + 2]),
                &mut pipeline
            ),
            "Je vous rappelle dans la matinée"
        );
    }
}

#[test]
fn a_repetition_cut_by_two_short_pieces_is_still_written_once() {
    let pairs = speech(
        "Attends montre moi les les les points que tu as dans la liste",
        "Attends show me the the the points that you have in the list",
    );
    for dictate in [as_one_block, while_spoken] {
        let (mut pipeline, _) = pipeline(pairs.clone());
        // A breath between « les » and « les ».
        assert_eq!(
            dictate(&said(0, 13, &[4, 7]), &mut pipeline),
            "Attends montre moi les points que tu as dans la liste"
        );
    }
}
