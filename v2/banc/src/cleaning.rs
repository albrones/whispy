//! `banc --cleaning`: what [`whispy_core::clean`] does to what the engine wrote.
//!
//! The reference clips hold no hesitation, no correction and no emoji: every
//! word the cleaning takes from them is a word lost. The same check runs on the
//! user's labelled clips when they are on this machine; those may hold
//! hesitations, so there only counts are printed, for a look at the texts
//! nobody but the user can take. It also times the cleaning alone.

use std::process::ExitCode;
use std::time::{Duration, Instant};

use whispy_core::clean::clean;
use whispy_core::{EngineKind, Pipeline, Strategy};

use crate::corpus::{self, Group};
use crate::labelled;
use crate::wer;

/// Criterion 7 of issue #131.
const LONGEST: Duration = Duration::from_millis(10);

/// What the cleaning did to one text.
struct Cleaned {
    words: usize,
    /// Words of the text it took away or changed.
    lost: usize,
    took: Duration,
}

fn measure(text: &str) -> Cleaned {
    let started = Instant::now();
    let cleaned = clean(text);
    let took = started.elapsed();
    let words = wer::normalized_words(text);
    Cleaned {
        words: words.len(),
        lost: wer::word_edits(&words, &wer::normalized_words(&cleaned)),
        took,
    }
}

/// The group's line, and whether it lost no word and stayed under [`LONGEST`].
fn report(name: &str, texts: &[String]) -> (String, bool) {
    let all: Vec<Cleaned> = texts.iter().map(|text| measure(text)).collect();
    let lost: usize = all.iter().map(|cleaned| cleaned.lost).sum();
    let longest = all.iter().map(|c| c.took).max().unwrap_or_default();
    let line = format!(
        "{name}: {} dictations, {} words, {lost} lost, longest cleaning {:.3} ms",
        all.len(),
        all.iter().map(|cleaned| cleaned.words).sum::<usize>(),
        longest.as_secs_f64() * 1000.0
    );
    (line, lost == 0 && longest < LONGEST)
}

/// The engine's text for a clip, as it wrote it.
fn heard(pipeline: &mut Pipeline, samples: &[f32]) -> Result<String, String> {
    pipeline
        .transcribe_raw(samples)
        .map(|transcript| transcript.text)
        .map_err(|error| error.to_string())
}

pub fn run(work_dir: &std::path::Path) -> Result<ExitCode, String> {
    let engine = EngineKind::Parakeet
        .load()
        .map_err(|error| error.to_string())?;
    let mut pipeline = Pipeline::new(engine, None, Strategy::Padded);
    let references = corpus::load(work_dir)?
        .into_iter()
        .filter(|clip| matches!(clip.group, Group::Reference | Group::Quiet))
        .map(|clip| heard(&mut pipeline, &clip.samples))
        .collect::<Result<Vec<_>, _>>()?;
    let (line, is_reference_kept) = report("references", &references);
    println!("{line}");
    // Five minutes, the longest dictation the app takes, spoken fast.
    let long = references.join(" ").repeat(5);
    let (line, is_long_kept) = report("references end to end", &[long]);
    println!("{line}");
    match labelled::bench_set() {
        Ok((clips, _)) => {
            let texts = clips
                .iter()
                .map(|clip| {
                    let samples = whispy_core::audio::read_wav(&clip.wav)
                        .map_err(|error| error.to_string())?;
                    heard(&mut pipeline, &samples)
                })
                .collect::<Result<Vec<_>, _>>()?;
            println!("{} (look at them yourself)", report("labelled", &texts).0);
        }
        Err(reason) => println!("labelled: not measured ({reason})"),
    }
    Ok(if is_reference_kept && is_long_kept {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_taken_away_is_counted_lost() {
        let texts = ["Je voulais euh te dire.".to_string()];
        let (line, is_kept) = report("test", &texts);
        assert!(line.contains("5 words, 1 lost"), "{line}");
        assert!(!is_kept);
    }

    #[test]
    fn the_reference_texts_lose_no_word() {
        let manifest = include_str!("../../bench/reference/manifest.tsv");
        let texts: Vec<String> = manifest
            .lines()
            .filter_map(|line| line.split('\t').nth(3))
            .map(str::to_string)
            .collect();
        assert!(texts.len() > 30);
        let (line, is_kept) = report("references", &texts);
        assert!(is_kept, "{line}");
    }
}
