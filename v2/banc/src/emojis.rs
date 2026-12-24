//! `banc --emojis`: an emoji said aloud, from the voice to the screen (macOS).
//!
//! macOS's French voices say every emoji of [`whispy_core::clean::EMOJIS`], at
//! the end of a sentence and in the middle of one. Each clip is streamed at
//! real-time pace, as `banc --streaming` does. Printed: how often the emoji
//! comes out, how often it goes back to words in the caption, and how long
//! after its last sound it shows in the caption, then in the field.
//!
//! Synthetic voices: a floor, not what a person gets. Exit 1 when an emoji
//! shown goes back to words.

use std::path::Path;
use std::process::{Command, ExitCode};
use std::time::Instant;

use whispy_core::audio::{self, SAMPLE_RATE};
use whispy_core::clean::EMOJIS;
use whispy_core::stream::Streamer;
use whispy_core::{vad, EngineKind, Pipeline, Strategy};

use crate::streaming::{opt, percentile, BLOCK};

const VOICES: &[&str] = &[
    "Thomas",
    "Jacques",
    "Amélie",
    "Flo (Français (France))",
    "Sandy (Français (France))",
];
const BEFORE: &str = "Merci beaucoup pour ton aide";
const AFTER: &str = "on se voit demain matin à la gare";
/// Between the emoji and the words around it.
const GAP_S: f32 = 0.3;
/// Silence at the end: the speaker waits for the emoji.
const WAITING_S: f32 = 6.0;

struct Said {
    samples: Vec<f32>,
    /// Where the emoji's last sound ends, seconds.
    end_s: f64,
}

/// What the screen showed of one clip.
struct Seen {
    /// From the emoji's last sound to the caption, then to the field.
    shown_s: Option<f64>,
    typed_s: Option<f64>,
    /// Times the emoji left the caption after being in it.
    went_back: usize,
    text: String,
}

fn say(work_dir: &Path, voice: &str, text: &str) -> Result<Vec<f32>, String> {
    let path = work_dir.join("said.wav");
    let status = Command::new("say")
        .args(["-v", voice, "--data-format=LEI16@16000", "-o"])
        .arg(&path)
        .arg(text)
        .status()
        .map_err(|error| format!("say (macOS only): {error}"))?;
    if !status.success() {
        return Err(format!("say failed for the voice {voice}"));
    }
    let samples = audio::read_wav(&path).map_err(|error| error.to_string())?;
    // The voice alone: the delays count from its last sound.
    let voiced = vad::voiced_frames(&samples);
    let frame = (vad::frame_seconds() * SAMPLE_RATE as f32).round() as usize;
    let first = voiced.iter().position(|&v| v).unwrap_or(0) * frame;
    let last = voiced.iter().rposition(|&v| v).map_or(0, |k| k + 1) * frame;
    Ok(samples[first..last.clamp(first, samples.len())].to_vec())
}

fn silence(seconds: f32) -> Vec<f32> {
    vec![0.0; (seconds * SAMPLE_RATE as f32) as usize]
}

fn said(before: &[f32], call: &[f32], after: Option<&[f32]>) -> Said {
    let mut samples = [&silence(GAP_S), before, &silence(GAP_S), call].concat();
    let end_s = audio::seconds(&samples) as f64;
    if let Some(after) = after {
        samples.extend(silence(GAP_S));
        samples.extend(after);
    }
    samples.extend(silence(WAITING_S));
    Said { samples, end_s }
}

/// Streams the clip as `streaming::simulate` does, and watches for `emoji`.
fn watch(pipeline: &mut Pipeline, clip: &Said, emoji: &str) -> Result<Seen, String> {
    let mut streamer = Streamer::new();
    let mut seen = Seen {
        shown_s: None,
        typed_s: None,
        went_back: 0,
        text: String::new(),
    };
    let (mut t, mut busy_until, mut is_shown) = (0.0, 0.0, false);
    for block in clip.samples.chunks(BLOCK) {
        streamer.push(block);
        t += block.len() as f64 / SAMPLE_RATE as f64;
        if t < busy_until || !streamer.is_pass_due() {
            continue;
        }
        let started = Instant::now();
        let update = streamer.pass(pipeline).map_err(|error| error.to_string())?;
        busy_until = t + started.elapsed().as_secs_f64();
        let after_s = busy_until - clip.end_s;
        let caption = format!("{} {}", streamer.committed(), update.provisional);
        if std::env::var_os("WHISPY_BANC_SHOW_PASSES").is_some() {
            println!("  {after_s:+.2}  [{caption}]  typed {:?}", update.typed);
        }
        let was_shown = std::mem::replace(&mut is_shown, caption.contains(emoji));
        seen.went_back += usize::from(was_shown && !is_shown);
        if is_shown {
            seen.shown_s.get_or_insert(after_s);
        }
        seen.text.push_str(&update.typed);
        if seen.text.contains(emoji) {
            seen.typed_s.get_or_insert(after_s);
        }
    }
    let last = streamer
        .finish(pipeline)
        .map_err(|error| error.to_string())?;
    seen.text.push_str(&last.typed);
    Ok(seen)
}

fn report(name: &str, seen: &[(String, &str, Seen)]) -> usize {
    let written = seen.iter().filter(|(_, e, s)| s.text.contains(e)).count();
    let went_back = seen.iter().filter(|(_, _, s)| s.went_back > 0).count();
    let shown: Vec<f64> = seen.iter().filter_map(|(_, _, s)| s.shown_s).collect();
    let typed: Vec<f64> = seen.iter().filter_map(|(_, _, s)| s.typed_s).collect();
    println!(
        "{name}: {written}/{} written, {went_back} went back to words | caption p50/p95 {}/{} s | field p50/p95/max {}/{}/{} s ({} typed before the stop)",
        seen.len(),
        opt(percentile(&shown, 50.0)),
        opt(percentile(&shown, 95.0)),
        opt(percentile(&typed, 50.0)),
        opt(percentile(&typed, 95.0)),
        opt(percentile(&typed, 100.0)),
        typed.len(),
    );
    went_back
}

/// Each voice says one emoji in five, about a minute in all; `is_all`: all of them.
pub fn run(work_dir: &Path, call: &str, is_all: bool) -> Result<ExitCode, String> {
    let engine = EngineKind::Parakeet
        .load()
        .map_err(|error| error.to_string())?;
    let mut pipeline = Pipeline::new(engine, None, Strategy::Padded);
    let (mut at_end, mut in_middle) = (Vec::new(), Vec::new());
    for (v, voice) in VOICES.iter().enumerate() {
        let before = say(work_dir, voice, BEFORE)?;
        let after = say(work_dir, voice, AFTER)?;
        for (e, (emoji, names)) in EMOJIS.iter().enumerate() {
            if !is_all && e % VOICES.len() != v {
                continue;
            }
            let id = format!("{call} {} ({voice})", names[0]);
            let name = say(work_dir, voice, &format!("{call} {}", names[0]))?;
            for (after, group) in [(None, &mut at_end), (Some(&after[..]), &mut in_middle)] {
                let seen = watch(&mut pipeline, &said(&before, &name, after), emoji)?;
                if !seen.text.contains(emoji) || seen.went_back > 0 {
                    println!("  {id}: went back {}: {}", seen.went_back, seen.text);
                }
                group.push((id.clone(), *emoji, seen));
            }
        }
    }
    let went_back = report("at the end", &at_end) + report("in the middle", &in_middle);
    Ok(if went_back == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}
