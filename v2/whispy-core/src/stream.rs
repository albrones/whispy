//! Rolling re-transcription: type what is said while it is said, with the
//! quality of one block (V2's « Type while speaking »).
//!
//! The pieces of [`crate::split::LiveSplitter`] decide at a pause, with no
//! context, and cannot take it back. This is « LocalAgreement » (Macháček et
//! al., 2023) over NVIDIA's buffered Parakeet inference: the window, a few
//! seconds already typed then the open audio, is re-transcribed with word
//! times every [`PASS_EVERY_S`]. A word is committed once two consecutive
//! passes agree on it, word for word from the start of the open text, and the
//! model has heard [`LOOKAHEAD_S`] of audio past it while more words follow
//! ([`COMMIT_PAUSE_S`] of silence when none does). Its punctuation is decided
//! with that much right context: a thinking pause leaves a period open until
//! the model has heard what comes next.
//!
//! After a commit the window keeps [`LEFT_CONTEXT_S`] of the typed audio,
//! starting in a gap between words, and the words a pass hears in it are
//! dropped (they are typed already). The model hears the open text inside its
//! sentence, so a commit may fall anywhere. The bench measured the first
//! version, which committed at sentence ends with one word of right context
//! and restarted each window cold: on the user's dictations it typed periods
//! where one block has commas (« comportement. Déjà ») and misheard words
//! after a cut (« ça aurait ‖ c'était ‖ beaucoup »).
//!
//! An emoji said aloud (« émoji cœur », [`crate::clean`]) does not wait for all
//! that: its punctuation is dropped anyway. Once nothing can go on with its
//! name it is **settled**: written in the hypothesis in place of its words,
//! kept there whatever the next passes hear in that audio, and committed with
//! the words before it. The engine hears « émoji » in turn as « Emoji », « Et
//! Mogi » or « et me j », so without this the caption went back to words.
//! Until it is settled the caption shows its words.
//!
//! No engine call gets more than [`MAX_WINDOW_S`]: past it, the open audio
//! goes whole through the default pipeline. Every pushed sample ends in
//! exactly one committed text or in the stop's ([`Streamer::finish`]);
//! silence nobody spoke over is dropped.
//!
//! A [`Streamer`] holds a [`VoiceDetector`] (a raw C pointer): like
//! [`crate::split::LiveSplitter`] it is not `Send`; create it on the thread
//! that drives it. No dictated text is ever logged here: [`PassStats`] is counts.

use std::time::Instant;

use crate::audio::SAMPLE_RATE;
use crate::clean;
use crate::dictionary::Dictionary;
use crate::itn;
use crate::join::{bare, lowercase_first, lowercase_opener};
use crate::pipeline::{joined, written};
use crate::relisten::Relistening;
use crate::split::MAX_PIECE_S;
use crate::vad::{self, VoiceDetector, FRAME_SAMPLES};
use crate::{Error, Pipeline, Strategy, Word};

/// New audio, in seconds, between two passes.
pub const PASS_EVERY_S: f32 = 0.6;
/// Audio the model must have heard past a word, more words following, before
/// the word is committed: the right context its punctuation is decided with.
pub const LOOKAHEAD_S: f32 = 1.5;
/// Words that must follow a word before it is committed (with
/// [`LOOKAHEAD_S`]): a thinking pause fills the seconds, not the words, and
/// the bench saw « dernière. Mais » typed where one block has « dernière, mais ».
pub const LOOKAHEAD_WORDS: usize = 3;
/// Fewest words typed at once, unless they end on punctuation or a pause:
/// each commit is a paste (about half a second, and the clipboard swapped).
pub const MIN_COMMIT_WORDS: usize = 4;
/// Audio heard past the first open word after which the last pass is trusted
/// alone (#72): no agreement, one word after (not [`LOOKAHEAD_WORDS`]), any
/// passage worth a paste. Agreement from the first open word can fail for many
/// passes in a row (a word heard two ways, a comma that comes and goes), and
/// slow speech can take seconds to bring three more words: on the user's
/// dictations whole sentences landed at once, up to ten seconds late. Each
/// word is still heard [`LOOKAHEAD_S`] past (the pause: [`COMMIT_PAUSE_S`]).
pub const PATIENCE_S: f32 = 3.0;
/// A gap between two heard words this long may hold speech the pass has not
/// transcribed yet (« sans ça. ‖ Euh... ça aurait ‖ été »): a commit without
/// agreement stops before it.
const UNHEARD_GAP_S: f32 = 1.0;
/// Silence after the last word heard that commits it.
pub const COMMIT_PAUSE_S: f32 = 2.0;
/// Typed audio kept before the open audio, so the model hears it in context.
pub const LEFT_CONTEXT_S: f32 = 5.0;
/// No engine call gets more than this: past it the open audio is committed whole.
pub const MAX_WINDOW_S: f32 = MAX_PIECE_S;
/// A window this long is committed whole: two passes early, so the overflow
/// call itself stays one piece under [`MAX_WINDOW_S`] (the pipeline would
/// otherwise split it and hear a short tail on its own).
const OVERFLOW_S: f32 = MAX_WINDOW_S - 2.0 * PASS_EVERY_S;
/// What is kept of open audio that holds no voice and no hypothesis: the start
/// of the next word needs its lead-in.
pub const LEADING_SILENCE_KEPT_S: f32 = 0.5;
/// How far past the last committed word the context ends. Not the middle of
/// the gap to the next word heard: speech the pass did not transcribe yet may
/// sit in that gap (the bench lost « Euh... ça aurait » between « ça. » and
/// « été » that way), and it must stay open to be heard again.
const BOUNDARY_MARGIN_S: f32 = 0.15;
/// Silence after an emoji's name that ends it: longer than the gap inside
/// « cœur brisé », shorter than a pass.
const EMOJI_PAUSE_S: f32 = 0.4;
/// Audio past an emoji's name, more words following, that ends it: the first
/// hearing of the next word may be cut (« br » of « brisé »).
const EMOJI_LOOKAHEAD_S: f32 = 0.6;
/// The same where no word follows and it is never silent (a noisy room).
const EMOJI_NOISY_S: f32 = 1.2;
/// Put before a word the caption must leave as it is: no rule of
/// [`crate::clean`] reads a word that starts so. Never shown nor typed.
const AS_HEARD: char = '\u{2060}';
/// Most words at the start of the open text that [`reheard`] drops as the end
/// of the typed text heard again.
const MAX_REHEARD_WORDS: usize = 3;

/// What one pass did. Counts only, never text: it goes to the log.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PassStats {
    /// The window's length (context included) when the pass began.
    pub window_s: f32,
    /// Time spent in the engine.
    pub took_s: f32,
    /// Words of the new hypothesis after the context.
    pub words: usize,
    /// Words it shares with the previous hypothesis, from the start.
    pub stable: usize,
    pub committed_words: usize,
    /// The open audio was committed whole, without word times (overflow).
    pub forced: bool,
    /// Where the committed text's audio ends, in seconds since the stream
    /// began (its last word's end, or the released audio's end when the text
    /// has no timings); 0 when nothing was committed. The bench's commit delay.
    pub audio_end_s: f32,
    /// How long the oldest word typed by this pass waited: from the end of
    /// its audio to the end of the pass, in audio seconds; 0 when nothing was
    /// typed. A passage is pasted at once, so this is what the speaker waits
    /// for its first word (`audio_end_s` dates its last word).
    pub waited_s: f32,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Update {
    /// Text to append to the field now, already joined (leading space
    /// included); empty most passes.
    pub typed: String,
    /// The hypothesis after the committed text, words joined by spaces.
    pub provisional: String,
    pub stats: PassStats,
}

/// The stop's outcome.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Finish {
    /// Text to append to the field, already joined; may be empty.
    pub typed: String,
    /// The engine that gave it, `None` when it is empty.
    pub engine: Option<&'static str>,
    /// The open audio, when the gates call it speech and no text came back:
    /// the app keeps it as a lost clip for the bench.
    pub lost: Option<Vec<f32>>,
    /// The engine failed on the open audio: `typed` only holds what the passes
    /// had heard before.
    pub has_failed: bool,
}

/// An emoji said in the open audio (seconds since the stream began).
#[derive(Debug, Clone, PartialEq)]
struct Emoji {
    written: &'static str,
    /// « émoji » was heard, not words that may also start a sentence.
    is_clear: bool,
    start_s: f32,
    end_s: f32,
}

impl Emoji {
    fn overlaps(&self, other: &Emoji) -> bool {
        self.start_s < other.end_s && other.start_s < self.end_s
    }
}

/// An emoji among the words of one hearing, `first..=last`.
struct Call {
    emoji: Emoji,
    first: usize,
    last: usize,
}

/// One hearing of the open audio, its settled emojis written in it.
#[derive(Default)]
struct Settled {
    words: Vec<Word>,
    /// Per word: whether it is a settled emoji.
    is_emoji: Vec<bool>,
    /// Per word: whether it belongs to an emoji that is not settled yet.
    is_pending: Vec<bool>,
}

pub struct Streamer {
    /// The left context, then the open audio.
    window: Vec<f32>,
    /// Samples since the last complete VAD frame.
    frame_tail: Vec<f32>,
    detector: VoiceDetector,
    /// One voiced flag per VAD frame since the stream began.
    voiced: Vec<bool>,
    /// Where the window starts, in samples since the stream began.
    window_start: usize,
    /// Samples at the start of the window that are typed already.
    context: usize,
    pushed_since_pass: usize,
    voiced_since_pass: bool,
    /// The last hypothesis after the context, times relative to the window.
    previous: Vec<Word>,
    /// The committed text as the engine wrote it, passages joined.
    raw: String,
    /// `raw` with the words the engine heard where `raw` has a settled emoji.
    heard: String,
    /// The emojis settled in the open audio.
    settled: Vec<Emoji>,
    /// The emojis the last pass heard, not settled yet.
    pending: Vec<Emoji>,
    /// What has been returned as typed: the part of `raw`, cleaned and with
    /// its numbers in digits, that nothing said next can change.
    shown: String,
    /// All of `raw`, cleaned and with its numbers in digits, for the caption;
    /// without its end when the open words change it.
    committed: String,
    /// Whether the text is cleaned ([`crate::clean`]).
    is_cleaning: bool,
    /// The user's corrections ([`crate::dictionary`]).
    dictionary: Dictionary,
    /// Words (as the engine wrote them) of the last text committed.
    last_words: usize,
    /// Per committed word not typed yet: where it ends in `raw` (bytes, its
    /// punctuation left out) and
    /// where its audio ends (seconds since the stream began).
    untyped_ends: Vec<(usize, f32)>,
    /// Audio end of the oldest word the last [`Streamer::release_typed`]
    /// typed, `None` when it typed nothing.
    oldest_typed_end_s: Option<f32>,
    /// What this dictation remembers of its second readings ([`crate::relisten`]).
    relistening: Relistening,
}

impl Default for Streamer {
    fn default() -> Self {
        Streamer::new()
    }
}

impl Streamer {
    pub fn new() -> Self {
        Streamer {
            window: Vec::new(),
            frame_tail: Vec::new(),
            detector: VoiceDetector::new(),
            voiced: Vec::new(),
            window_start: 0,
            context: 0,
            pushed_since_pass: 0,
            voiced_since_pass: false,
            previous: Vec::new(),
            raw: String::new(),
            heard: String::new(),
            settled: Vec::new(),
            pending: Vec::new(),
            shown: String::new(),
            committed: String::new(),
            is_cleaning: true,
            dictionary: Dictionary::default(),
            last_words: 0,
            untyped_ends: Vec::new(),
            oldest_typed_end_s: None,
            relistening: Relistening::default(),
        }
    }

    /// Whether the text is cleaned ([`crate::clean`]), for the whole
    /// dictation; on unless said otherwise.
    pub fn cleaning(mut self, is_cleaning: bool) -> Self {
        self.is_cleaning = is_cleaning;
        self
    }

    /// The user's corrections, for the whole dictation; none unless said otherwise.
    pub fn correcting(mut self, dictionary: Dictionary) -> Self {
        self.dictionary = dictionary;
        self
    }

    /// Appends `samples` (16 kHz mono, as the microphone gives them).
    pub fn push(&mut self, samples: &[f32]) {
        self.window.extend_from_slice(samples);
        self.pushed_since_pass += samples.len();
        self.frame_tail.extend_from_slice(samples);
        let (frames, _) = self.frame_tail.as_chunks::<FRAME_SAMPLES>();
        for frame in frames {
            let is_voiced = self.detector.is_voiced(frame);
            self.voiced.push(is_voiced);
            self.voiced_since_pass |= is_voiced;
        }
        let used = frames.len() * FRAME_SAMPLES;
        self.frame_tail.drain(..used);
    }

    /// At least [`PASS_EVERY_S`] of audio since the last pass, and either some
    /// of it is voiced or the last hypothesis is not empty: silence after
    /// everything is committed costs nothing.
    pub fn is_pass_due(&self) -> bool {
        self.pushed_since_pass as f32 >= PASS_EVERY_S * SAMPLE_RATE as f32
            && (self.voiced_since_pass || !self.previous.is_empty())
    }

    /// Everything committed so far, as it is written: what the field holds,
    /// plus the end held back while what follows may change it, unless the
    /// words heard since already do (then [`Update::provisional`] has it).
    pub fn committed(&self) -> &str {
        &self.committed
    }

    /// The open audio: what is not typed yet.
    pub fn rest(&self) -> &[f32] {
        &self.window[self.context..]
    }

    /// One re-transcription of the window; commits what is stable.
    pub fn pass(&mut self, pipeline: &mut Pipeline) -> Result<Update, Error> {
        let heard_s = seconds(self.window_start + self.window.len());
        let started = Instant::now();
        self.oldest_typed_end_s = None;
        let mut update = self.pass_inner(pipeline)?;
        if let Some(end_s) = self.oldest_typed_end_s.take() {
            if !update.typed.is_empty() {
                let ended_s = heard_s + started.elapsed().as_secs_f32();
                update.stats.waited_s = (ended_s - end_s).max(0.0);
            }
        }
        Ok(update)
    }

    fn pass_inner(&mut self, pipeline: &mut Pipeline) -> Result<Update, Error> {
        self.pushed_since_pass = 0;
        self.voiced_since_pass = false;

        // 0. Nothing pending: what came before the last long pause is closed.
        let closed = self.close_before_pause(pipeline)?;
        let window_s = seconds(self.window.len());
        let mut stats = PassStats {
            window_s,
            ..PassStats::default()
        };
        if !closed.is_empty() {
            stats.committed_words = self.last_words;
            stats.audio_end_s = seconds(self.window_start);
            return Ok(Update {
                typed: closed,
                provisional: String::new(),
                stats,
            });
        }

        // 1. Nothing said and nothing pending: keep only the lead-in.
        if self.previous.is_empty() && !self.has_voice(self.context, self.window.len()) {
            let kept = (LEADING_SILENCE_KEPT_S * SAMPLE_RATE as f32) as usize;
            self.release(self.window.len().saturating_sub(kept));
            self.context = 0;
            return Ok(Update {
                stats,
                ..Update::default()
            });
        }

        // 2. Overflow: the open audio through the full default pipeline, committed whole.
        if window_s > OVERFLOW_S {
            let started = Instant::now();
            let text = pipeline
                .transcribe_raw_in(&self.window[self.context..], &mut self.relistening)?
                .text;
            stats.took_s = started.elapsed().as_secs_f32();
            let end_s = seconds(self.window_start + self.window.len());
            let typed = self.commit_text(&text, &[end_s], false, false);
            self.release(self.window.len());
            self.previous.clear();
            stats.committed_words = self.last_words;
            stats.forced = true;
            stats.audio_end_s = seconds(self.window_start);
            return Ok(Update {
                typed,
                provisional: String::new(),
                stats,
            });
        }

        // 3. The hypothesis; the words heard in the context are typed already.
        // An engine without timings never agrees with itself.
        let started = Instant::now();
        let heard = pipeline
            .transcribe_timed(&self.window, &mut self.relistening)?
            .unwrap_or_default();
        stats.took_s = started.elapsed().as_secs_f32();
        let in_context = self.context > 0;
        let mut first_open = first_after(&heard, seconds(self.context));
        if in_context {
            first_open += reheard(&heard[..first_open], &heard[first_open..], &self.heard);
        }
        let Settled {
            words,
            is_emoji,
            is_pending,
        } = self.settle(&heard[first_open..], false);
        let open = &words[..];
        stats.words = open.len();

        // 4. The words two passes agree on, punctuation and case included.
        let stable = open
            .iter()
            .zip(&self.previous)
            .take_while(|(new, old)| new.text == old.text)
            .count();
        stats.stable = stable;
        // 5. The last stable word the model has heard far enough past that
        // makes a passage worth a paste: enough words, or the end of a phrase,
        // or the last word before a pause.
        //
        // Once the first open word was heard PATIENCE_S ago, this pass, which
        // heard the most, is trusted alone: agreement is waived, one word after (or the pause)
        // is enough, and any passage is worth a paste. Not across a gap of
        // UNHEARD_GAP_S between two words: speech this pass did not transcribe
        // may sit there, and committing past it would drop it in the context.
        let impatient = open
            .first()
            .is_some_and(|first| window_s - first.end_s >= PATIENCE_S);
        let trusted = if impatient {
            (1..open.len())
                .find(|&k| open[k].start_s - open[k - 1].end_s >= UNHEARD_GAP_S)
                .unwrap_or(open.len())
        } else {
            0
        };
        let commit = (0..stable.max(trusted)).rev().find(|&i| {
            let heard_past = window_s - open[i].end_s;
            let words_after = open.len() - i - 1;
            if i < trusted {
                return heard_past >= LOOKAHEAD_S
                    && (words_after > 0 || heard_past >= COMMIT_PAUSE_S);
            }
            let is_heard_past = if words_after == 0 {
                heard_past >= COMMIT_PAUSE_S
            } else {
                heard_past >= LOOKAHEAD_S && words_after >= LOOKAHEAD_WORDS
            };
            let is_worth_a_paste = i + 1 >= MIN_COMMIT_WORDS
                || words_after == 0
                || open[i].text.ends_with(['.', ',', '?', '!', '…', ';', ':']);
            is_heard_past && is_worth_a_paste
        });
        // A settled emoji goes at once, with the words before it two passes
        // agree on (the mark just before it aside: a comma there is dropped).
        let is_agreed = |k: usize, before_emoji: bool| {
            self.previous.get(k).is_some_and(|old| {
                old.text == open[k].text || (before_emoji && bare(&old.text) == bare(&open[k].text))
            })
        };
        let emoji = (0..open.len())
            .rev()
            .find(|&e| is_emoji[e] && (0..e).all(|k| is_emoji[k] || is_agreed(k, k + 1 == e)));
        // Never between « émoji » and its name: a passage ending there would
        // leave the name alone in the next hypothesis.
        let commit = commit
            .filter(|&i| !(is_pending[i] && is_pending.get(i + 1) == Some(&true)))
            // Nor after « et »: it may be the start of « émoji » (« Et moi j'ai »).
            .and_then(|i| (0..=i).rev().find(|&k| bare(&open[k].text) != "et"))
            .max(emoji);
        let Some(i) = commit else {
            let provisional = self.caption(open, &is_pending, in_context);
            self.previous = open.to_vec();
            return Ok(Update {
                typed: String::new(),
                provisional,
                stats,
            });
        };

        // 6. Commit; the window keeps LEFT_CONTEXT_S before the boundary.
        let gap_middle = open
            .get(i + 1)
            .map_or(window_s, |next| (open[i].end_s + next.start_s) / 2.0);
        let boundary_s = (open[i].end_s + BOUNDARY_MARGIN_S)
            .min(gap_middle)
            .min(window_s);
        stats.audio_end_s = seconds(self.window_start) + open[i].end_s;
        let ends: Vec<f32> = open[..=i]
            .iter()
            .map(|word| seconds(self.window_start) + word.end_s)
            .collect();
        let heard_before = self.heard.len();
        let typed = self.commit_text(&joined(&open[..=i]), &ends, in_context, false);
        stats.committed_words = self.last_words;
        // The words of this hearing up to the boundary, for the window's cut
        // and for `reheard`.
        let up_to = first_open + first_after(&heard[first_open..], boundary_s);
        if is_emoji[..=i].contains(&true) {
            self.heard.truncate(heard_before);
            self.heard.push(' ');
            self.heard.push_str(&joined(&heard[first_open..up_to]));
        }
        let committed_s = seconds(self.window_start) + boundary_s;
        self.settled.retain(|emoji| emoji.start_s >= committed_s);
        let start_s = context_start(&heard[..up_to], boundary_s - LEFT_CONTEXT_S);
        let start = (start_s * SAMPLE_RATE as f32) as usize;
        let boundary = (boundary_s * SAMPLE_RATE as f32) as usize;
        let mut rest = open[i + 1..].to_vec();
        for word in &mut rest {
            word.start_s = (word.start_s - start_s).max(0.0);
            word.end_s = (word.end_s - start_s).max(0.0);
        }
        self.release(start);
        self.context = boundary.saturating_sub(start).min(self.window.len());
        let provisional = self.caption(&rest, &is_pending[i + 1..], true);
        self.previous = rest;
        Ok(Update {
            typed,
            provisional,
            stats,
        })
    }

    /// The stop: the open audio is transcribed once more, in its context when
    /// there is one (Parakeet with times, the context's words dropped), else,
    /// or when that hears nothing, through the full default pipeline (gates,
    /// padding, fallback, 20 s split).
    pub fn finish(mut self, pipeline: &mut Pipeline) -> Result<Finish, Error> {
        let open = self.rest().to_vec();
        let (text, engine, in_context) = match self.hear_open(pipeline, &open) {
            Ok(heard) => heard,
            Err(error) => {
                // A number held back is still the speaker's: type it, and keep
                // the audio the engine failed on as a lost clip.
                let typed = self.release_typed(true);
                if typed.is_empty() {
                    return Err(error);
                }
                let is_speech = Strategy::Gated.prepare(&open).is_some();
                return Ok(Finish {
                    typed,
                    engine: None,
                    lost: is_speech.then_some(open),
                    has_failed: true,
                });
            }
        };
        let is_lost = text.trim().is_empty() && Strategy::Gated.prepare(&open).is_some();
        let end_s = seconds(self.window_start + self.window.len());
        let typed = self.commit_text(&text, &[end_s], in_context, true);
        Ok(Finish {
            engine: engine.filter(|_| !typed.is_empty()),
            typed,
            lost: is_lost.then_some(open),
            has_failed: false,
        })
    }

    /// What the stop types, without a number held back: the text of the open
    /// audio, the engine that gave it, and whether it was heard in context.
    fn hear_open(
        &mut self,
        pipeline: &mut Pipeline,
        open: &[f32],
    ) -> Result<(String, Option<&'static str>, bool), Error> {
        // In context only when the voice detector hears speech in the open
        // audio: after the context's sentence, silence can make the model go
        // on with it (« je pense » heard « je pense que », #83). Voice, not
        // level: the end of a sentence is often said under every level floor.
        // Without voice the default pipeline below hears the open audio
        // alone, and its gates drop silence. A word the caption shows over
        // voice is not silence (#104): a short last word said low holds too
        // little voice for that check, yet the last pass heard it. The
        // stream's detector must have marked a frame inside the word: over
        // silence a shown word can be the engine going on with the sentence.
        let shown: Vec<Word> = self
            .previous
            .iter()
            .filter(|word| self.has_voice(samples(word.start_s), samples(word.end_s)))
            .cloned()
            .collect();
        let is_heard = !shown.is_empty() || vad::speech_span(open).carries_speech();
        // An emoji the caption showed is found again by its time.
        let has_emoji = !self.settled.is_empty() || !self.pending.is_empty();
        if (self.context > 0 || has_emoji) && !open.is_empty() && is_heard {
            let heard = pipeline
                .transcribe_timed(&self.window, &mut self.relistening)?
                .unwrap_or_default();
            let first_open = first_after(&heard, seconds(self.context));
            let skip = reheard(&heard[..first_open], &heard[first_open..], &self.heard);
            let mut words = self.settle(&heard[first_open + skip..], true).words;
            // Never less than the caption: this hearing can lose a word the
            // last pass heard (« ensemble. » without « Oui. »). Only the shown
            // words after all it heard: one it re-timed is not typed twice.
            let heard_end_s = words
                .last()
                .map_or(seconds(self.context), |word| word.end_s);
            words.extend(
                shown
                    .iter()
                    .filter(|word| word.start_s >= heard_end_s)
                    .cloned(),
            );
            if !words.is_empty() {
                let in_context = self.context > 0;
                return Ok((joined(&words), Some(pipeline.primary_name()), in_context));
            }
        }
        let transcript = pipeline.transcribe_raw_in(open, &mut self.relistening)?;
        if transcript.text.trim().is_empty() && !shown.is_empty() {
            // Never less than the caption: the shown words said over voice.
            return Ok((
                joined(&shown),
                Some(pipeline.primary_name()),
                self.context > 0,
            ));
        }
        Ok((transcript.text, transcript.engine, false))
    }

    /// The stop with nothing to transcribe (a deaf take, no engine loaded):
    /// what a number held back says, typed now.
    pub fn flush(mut self) -> String {
        self.release_typed(true)
    }

    /// Whether `window[from..to]` holds a voiced frame.
    fn has_voice(&self, from: usize, to: usize) -> bool {
        let first = (self.window_start + from) / FRAME_SAMPLES;
        let last = (self.window_start + to).div_ceil(FRAME_SAMPLES);
        self.voiced
            .get(first..last.min(self.voiced.len()))
            .is_some_and(|frames| frames.iter().any(|&voiced| voiced))
    }

    /// With nothing pending, the open audio before the last pause of at least
    /// [`COMMIT_PAUSE_S`] that speech follows is closed: no pass will ever
    /// agree on words in it. Without this a long pause would sit in the window
    /// and push the next sentence past [`MAX_WINDOW_S`]. Silence is released
    /// with no engine call; anything voiced (a cough, or quiet speech the timed
    /// pass heard nothing in) goes through the full default pipeline, fallback
    /// included, as a whole dictation would. The context goes with it: what
    /// follows a long pause is heard on its own. Returns the text to type.
    fn close_before_pause(&mut self, pipeline: &mut Pipeline) -> Result<String, Error> {
        if !self.previous.is_empty() {
            return Ok(String::new());
        }
        let Some(pause_end) = self.last_pause_end() else {
            return Ok(String::new());
        };
        let lead_in = (LEADING_SILENCE_KEPT_S * SAMPLE_RATE as f32) as usize;
        let cut = pause_end
            .saturating_sub(lead_in)
            .clamp(self.context, self.window.len());
        if cut == 0 {
            return Ok(String::new());
        }
        let text = if self.has_voice(self.context, cut) {
            pipeline
                .transcribe_raw_in(&self.window[self.context..cut], &mut self.relistening)?
                .text
        } else {
            String::new()
        };
        self.release(cut);
        self.context = 0;
        let end_s = seconds(self.window_start);
        Ok(self.commit_text(&text, &[end_s], false, false))
    }

    /// Where (window samples) the latest run of at least [`COMMIT_PAUSE_S`] of
    /// unvoiced frames in the open audio ends, when a voiced frame follows it.
    fn last_pause_end(&self) -> Option<usize> {
        let first = (self.window_start + self.context).div_ceil(FRAME_SAMPLES);
        let frames = self.voiced.get(first..)?;
        let min_run = (COMMIT_PAUSE_S * SAMPLE_RATE as f32) as usize / FRAME_SAMPLES;
        let (mut run, mut end) = (0, None);
        for (i, &voiced) in frames.iter().enumerate() {
            if voiced {
                if run >= min_run {
                    end = Some(i);
                }
                run = 0;
            } else {
                run += 1;
            }
        }
        end.map(|frame| (first + frame) * FRAME_SAMPLES - self.window_start)
    }

    /// Drops the first `samples` of the window.
    fn release(&mut self, samples: usize) {
        let samples = samples.min(self.window.len());
        self.window.drain(..samples);
        self.window_start += samples;
        self.context = self.context.saturating_sub(samples);
    }

    /// The emojis said in `heard`, the open words of this pass (times relative
    /// to the window), and the ones settled before: each settled one is
    /// written in place of what this pass heard there. `is_over`: at the stop,
    /// nothing can go on with a name.
    ///
    /// An emoji is settled when its name is over ([`EMOJI_PAUSE_S`],
    /// [`EMOJI_LOOKAHEAD_S`]). One heard clearly by the last pass stands even
    /// when this one hears something else there; one heard as « et moi j'ai »
    /// must be heard so twice.
    fn settle(&mut self, heard: &[Word], is_over: bool) -> Settled {
        if !self.is_cleaning {
            return Settled::as_heard(heard);
        }
        let from_s = seconds(self.window_start);
        let now_s = from_s + seconds(self.window.len());
        let quiet = samples(EMOJI_PAUSE_S).min(self.window.len());
        let is_quiet = !self.has_voice(self.window.len() - quiet, self.window.len());
        let is_ended = |end_s: f32, is_followed: bool| {
            let past_s = now_s - end_s;
            is_over
                || (is_quiet && past_s >= EMOJI_PAUSE_S)
                || past_s
                    >= if is_followed {
                        EMOJI_LOOKAHEAD_S
                    } else {
                        EMOJI_NOISY_S
                    }
        };
        let calls = self.calls(heard);
        let before = std::mem::take(&mut self.pending);
        let mut waiting = Vec::new();
        for call in &calls {
            let emoji = &call.emoji;
            if self.settled.iter().any(|known| known.overlaps(emoji)) {
                continue;
            }
            let is_sure =
                emoji.is_clear || is_over || before.iter().any(|last| last.overlaps(emoji));
            if is_sure && is_ended(emoji.end_s, call.last + 1 < heard.len()) {
                self.settled.push(emoji.clone());
            } else {
                self.pending.push(emoji.clone());
                waiting.push(call);
            }
        }
        // What the last pass heard clearly and this one does not.
        let missed: Vec<Emoji> = before
            .into_iter()
            .filter(|last| last.is_clear)
            .filter(|last| !calls.iter().any(|call| call.emoji.overlaps(last)))
            .filter(|last| !self.settled.iter().any(|known| known.overlaps(last)))
            .collect();
        for emoji in missed {
            let next = heard.get(first_after(heard, emoji.end_s - from_s));
            if !next.is_some_and(|word| clean::goes_on_with_a_name(&word.text)) {
                if is_ended(emoji.end_s, next.is_some()) {
                    self.settled.push(emoji);
                } else {
                    self.pending.push(emoji);
                }
            }
        }
        self.settled.sort_by(|a, b| a.start_s.total_cmp(&b.start_s));

        // Each settled emoji in place of its words.
        let mut out = Settled::default();
        let mut at = 0;
        for emoji in &self.settled {
            let call = calls.iter().find(|call| call.emoji.overlaps(emoji));
            let (first, end) = call.map_or_else(
                || {
                    (
                        first_after(heard, emoji.start_s - from_s),
                        first_after(heard, emoji.end_s - from_s),
                    )
                },
                |call| (call.first, call.last + 1),
            );
            // Two settled emojis one call overlaps: its words go once.
            let (first, end) = (first.max(at), end.max(at));
            out.push_heard(&heard[at..first], &waiting, at);
            // The comma before it goes, and the period after it.
            if let Some(word) = out.words.last_mut().filter(|w| w.text.ends_with(',')) {
                word.text.pop();
            }
            let mark = heard[first..end].last().map_or("", |word| {
                let mark = &word.text[word.text.trim_end_matches(is_mark).len()..];
                if mark == "." {
                    ""
                } else {
                    mark
                }
            });
            out.words.push(Word {
                text: format!("{}{mark}", emoji.written),
                start_s: (emoji.start_s - from_s).max(0.0),
                end_s: (emoji.end_s - from_s).max(0.0),
            });
            out.is_emoji.push(true);
            out.is_pending.push(false);
            at = end;
        }
        out.push_heard(&heard[at..], &waiting, at);
        out
    }

    /// The emojis said in the open words `heard`, read after the last committed
    /// words (« un émoji cœur » is not one to write).
    fn calls(&self, heard: &[Word]) -> Vec<Call> {
        let from_s = seconds(self.window_start);
        let before = self.raw.split_whitespace().next_back().unwrap_or_default();
        let mut text = before.to_string();
        let mut starts = Vec::with_capacity(heard.len());
        for word in heard {
            text.push(' ');
            starts.push(text.len());
            text.push_str(&word.text);
        }
        clean::said_emojis(&text)
            .iter()
            .filter(|said| starts.first().is_some_and(|&first| said.start >= first))
            .map(|said| {
                let first = starts.partition_point(|&start| start <= said.start) - 1;
                let last = starts.partition_point(|&start| start < said.end) - 1;
                Call {
                    emoji: Emoji {
                        written: said.emoji,
                        is_clear: said.is_clear,
                        start_s: from_s + heard[first].start_s,
                        end_s: from_s + heard[last].end_s,
                    },
                    first,
                    last,
                }
            })
            .collect()
    }

    /// The caption's words after [`Streamer::committed`], for the open words:
    /// both are cleaned as one text, and an emoji not settled yet stays in
    /// words, so what is shown as an emoji never goes back.
    fn caption(&mut self, open: &[Word], is_pending: &[bool], in_context: bool) -> String {
        let as_shown: Vec<String> = open
            .iter()
            .zip(is_pending)
            .map(|(word, &is_pending)| {
                if is_pending {
                    format!("{AS_HEARD}{}", word.text)
                } else {
                    word.text.clone()
                }
            })
            .collect();
        let (raw, _) = self.continued(&as_shown.join(" "), in_context);
        let whole = self.written(&raw).replace(AS_HEARD, "");
        let committed = self.written(&self.raw);
        let common = common_words_len(&committed, &whole);
        self.committed = committed[..common].to_string();
        whole[common..].trim().to_string()
    }

    /// The committed text with `text` after it (see [`Streamer::commit_text`]),
    /// and where `text` starts in it.
    fn continued(&self, text: &str, in_context: bool) -> (String, usize) {
        let text = text.trim();
        let before = self.raw.trim_end();
        if text.is_empty() || before.is_empty() {
            return (format!("{}{text}", self.raw), self.raw.len());
        }
        let text = if ends_a_statement(before) {
            uppercase_first(text)
        } else if ends_a_sentence(before) {
            text.to_string()
        } else if in_context {
            // The pass that typed `before` heard no sentence end there; this
            // one did, or starts one of its short pieces there.
            lowercase_opener(before, text)
        } else {
            lowercase_first(text)
        };
        // The comma before an emoji goes: it waits for the next word, so it is
        // not typed yet.
        let is_emoji = self.is_cleaning && clean::starts_with_emoji(&text);
        let before = if is_emoji {
            self.raw.strip_suffix(',').unwrap_or(&self.raw)
        } else {
            &self.raw
        };
        (format!("{before} {text}"), before.len() + 1)
    }

    /// `text` as it is typed after what is committed: the first of a dictation
    /// as is, the others after a space. After a typed `.`, `?` or `!`, its
    /// first letter is raised: that period may come from an earlier pass than
    /// the text, which did not hear it (« donc bon. pensez »). Heard without
    /// context after a text that ends mid-sentence, its first letter is
    /// lowered (unless an acronym); in context the model's own case stands (a
    /// proper noun mid-sentence), but for a word that opens sentences and never
    /// a name ([`lowercase_opener`]). Returns what the field gets now (see `release_typed`).
    ///
    /// `ends` dates the words' audio (seconds since the stream began): one per
    /// word, or one for them all (a text with no timings).
    fn commit_text(&mut self, text: &str, ends: &[f32], in_context: bool, flush: bool) -> String {
        let text = text.trim();
        self.last_words = 0;
        if !text.is_empty() {
            let (raw, base) = self.continued(text, in_context);
            self.raw = raw;
            self.heard.push(' ');
            self.heard.push_str(text);
            let text = self.raw[base..].to_string();
            let words: Vec<(usize, &str)> = text
                .split_whitespace()
                .map(|word| (word.as_ptr() as usize - text.as_ptr() as usize, word))
                .collect();
            self.last_words = words.len();
            let fallback = ends.last().copied().unwrap_or(0.0);
            for (k, (offset, word)) in words.iter().enumerate() {
                let end_s = if ends.len() == words.len() {
                    ends[k]
                } else {
                    fallback
                };
                // The word alone: only its punctuation may be left waiting.
                let spoken = word.trim_end_matches(|c: char| !c.is_alphanumeric());
                self.untyped_ends
                    .push((base + offset + spoken.len(), end_s));
            }
        }
        self.release_typed(flush)
    }

    /// What the field gets now: the committed text as it is written, minus
    /// what it has been given. What the next words may still change (a number
    /// being spoken, see [`itn::stable_prefix_len`]; a day that may be
    /// corrected, see [`clean::stable`]; the first word of a correction, see
    /// [`Dictionary::stable`]) waits for them, unless `flush`: the
    /// stop types everything. What is stable is always the start of the whole
    /// text, so the passages joined equal one block.
    fn release_typed(&mut self, flush: bool) -> String {
        self.committed = self.written(&self.raw);
        let (target, stable, held_words) = if flush {
            (self.committed.clone(), self.raw.len(), 0)
        } else {
            let (normalized, stable) = if self.is_cleaning {
                let cleaned = clean::stable(&self.raw);
                let len = itn::stable_prefix_len(&cleaned.text);
                (
                    itn::normalize(&cleaned.text[..len]),
                    cleaned.original_len(len),
                )
            } else {
                let len = itn::stable_prefix_len(&self.raw);
                (itn::normalize(&self.raw[..len]), len)
            };
            let corrected = self.dictionary.stable(&normalized);
            // ponytail: the words held are counted as written, so a number in
            // a correction dates the wait a word off; it only goes to the log.
            let held_words = corrected.held.split_whitespace().count();
            (corrected.text, stable, held_words)
        };
        let typed_words = self
            .untyped_ends
            .iter()
            .take_while(|(end, _)| *end <= stable)
            .count()
            .saturating_sub(held_words);
        if let Some(&(_, end_s)) = self.untyped_ends.first().filter(|_| typed_words > 0) {
            self.oldest_typed_end_s = Some(end_s);
        }
        self.untyped_ends.drain(..typed_words);
        // Never retype: what the field holds stays, only what extends it is typed.
        let typed = target
            .get(self.shown.len()..)
            .unwrap_or_default()
            .to_string();
        debug_assert!(
            target.starts_with(self.shown.as_str()),
            "typed text changed"
        );
        self.shown.push_str(&typed);
        typed
    }

    /// `text` as this dictation writes it (see [`written`]).
    fn written(&self, text: &str) -> String {
        written(text, self.is_cleaning, &self.dictionary)
    }
}

impl Settled {
    fn as_heard(words: &[Word]) -> Settled {
        let mut settled = Settled::default();
        settled.push_heard(words, &[], 0);
        settled
    }

    /// Adds `words`, the first one at `at` of the hearing `waiting` is in.
    fn push_heard(&mut self, words: &[Word], waiting: &[&Call], at: usize) {
        for (k, word) in words.iter().enumerate() {
            self.words.push(word.clone());
            self.is_emoji.push(false);
            self.is_pending.push(
                waiting
                    .iter()
                    .any(|call| (call.first..=call.last).contains(&(at + k))),
            );
        }
    }
}

fn is_mark(c: char) -> bool {
    !c.is_alphanumeric()
}

/// Length of the whole words `a` and `b` both start with.
fn common_words_len(a: &str, b: &str) -> usize {
    let mut len = 0;
    let ends = |text: &str, at: usize| text[at..].chars().next().is_none_or(char::is_whitespace);
    for ((i, x), y) in a.char_indices().zip(b.chars()) {
        if x != y {
            break;
        }
        let at = i + x.len_utf8();
        if ends(a, at) && ends(b, at) {
            len = at;
        }
    }
    len
}

fn seconds(samples: usize) -> f32 {
    samples as f32 / SAMPLE_RATE as f32
}

fn samples(seconds: f32) -> usize {
    (seconds * SAMPLE_RATE as f32) as usize
}

/// An emoji too: the period after it was dropped, so the next word keeps the
/// case the engine gave it.
fn ends_a_sentence(text: &str) -> bool {
    text.ends_with(['.', '?', '!', '…']) || clean::ends_with_emoji(text)
}

/// A sentence end after which a capital follows: not an ellipsis, which in
/// French may go on in lowercase (« sera de... pouvoir »).
fn ends_a_statement(text: &str) -> bool {
    text.ends_with(['.', '?', '!']) && !text.ends_with("..")
}

fn uppercase_first(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// The index of the first word whose middle is at or past `context_s`: the
/// words before it were heard in the context, which is typed already.
fn first_after(words: &[Word], context_s: f32) -> usize {
    words
        .iter()
        .position(|word| (word.start_s + word.end_s) / 2.0 >= context_s)
        .unwrap_or(words.len())
}

/// Where the window should start to keep about `target_s` onwards as context,
/// in a gap between `words` (the words up to the boundary) so no word is cut:
/// `target_s` itself when it falls in a gap, else the middle of the gap before
/// the first word that starts after it. 0 keeps the whole window.
fn context_start(words: &[Word], target_s: f32) -> f32 {
    if target_s <= 0.0 {
        return 0.0;
    }
    match words.iter().position(|word| word.start_s >= target_s) {
        Some(k) if k > 0 && target_s < words[k - 1].end_s => {
            (words[k - 1].end_s + words[k].start_s) / 2.0
        }
        _ => target_s,
    }
}

/// How many of the first `open` words are the end of `committed` heard again:
/// the same audio, not a repetition. Words heard in the context are dropped by
/// time (see [`first_after`]), but the engine re-times a word from one window
/// to the next: the last word typed, its end stretched, can have its middle
/// past the boundary and come back as the first open word (« moins de temps.
/// Temps. Donc »). Such a word is missing from the end of `context` (the
/// words this pass heard in the typed audio) and opens `open`. A word the
/// context still ends with, then said again, is a real repetition and stays.
/// Case and punctuation are ignored; at most [`MAX_REHEARD_WORDS`].
fn reheard(context: &[Word], open: &[Word], committed: &str) -> usize {
    let tail: Vec<String> = committed.split_whitespace().map(bare).collect();
    let ends_with = |words: &[Word], k: usize| {
        words.len() >= k
            && words[words.len() - k..]
                .iter()
                .map(|word| bare(&word.text))
                .eq(tail[tail.len() - k..].iter().cloned())
    };
    let longest = MAX_REHEARD_WORDS.min(open.len()).min(tail.len());
    (1..=longest)
        .rev()
        .find(|&k| {
            tail[tail.len() - k..].iter().all(|word| !word.is_empty())
                && ends_with(&open[..k], k)
                && !ends_with(context, k)
        })
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Transcriber;
    use std::sync::{Arc, Mutex};

    type Timed = Box<dyn FnMut(&[f32]) -> Vec<Word> + Send>;
    type Plain = Box<dyn FnMut(&[f32]) -> String + Send>;

    const MAX_CALL: usize = (MAX_WINDOW_S * SAMPLE_RATE as f32) as usize;

    /// Lengths (samples) of the engine's calls, timed and plain.
    #[derive(Default)]
    struct Calls {
        timed: Vec<usize>,
        plain: Vec<usize>,
    }

    /// An engine whose answers are scripted by closures over the audio it gets.
    struct Fake {
        timed: Timed,
        plain: Plain,
        calls: Arc<Mutex<Calls>>,
    }

    impl Transcriber for Fake {
        fn name(&self) -> &'static str {
            "fake"
        }
        fn transcribe(&mut self, samples: &[f32]) -> Result<String, Error> {
            self.calls.lock().unwrap().plain.push(samples.len());
            Ok((self.plain)(samples))
        }
        fn transcribe_timed(&mut self, samples: &[f32]) -> Result<Option<Vec<Word>>, Error> {
            self.calls.lock().unwrap().timed.push(samples.len());
            Ok(Some((self.timed)(samples)))
        }
    }

    fn pipeline(timed: Timed, plain: Plain) -> (Pipeline, Arc<Mutex<Calls>>) {
        let calls = Arc::new(Mutex::new(Calls::default()));
        let fake = Fake {
            timed,
            plain,
            calls: calls.clone(),
        };
        (Pipeline::new(Box::new(fake), None, Strategy::Padded), calls)
    }

    /// Harmonic stack: reads as voiced to WebRTC VAD (see the `vad` tests).
    fn voiced(seconds: f32) -> Vec<f32> {
        let count = (seconds * SAMPLE_RATE as f32) as usize;
        (0..count)
            .map(|i| {
                let t = i as f32 / SAMPLE_RATE as f32;
                (1..=10)
                    .map(|h| 0.03 * (2.0 * std::f32::consts::PI * 150.0 * h as f32 * t).sin())
                    .sum::<f32>()
            })
            .collect()
    }

    fn silence(seconds: f32) -> Vec<f32> {
        vec![0.0; (seconds * SAMPLE_RATE as f32) as usize]
    }

    fn word(text: &str, start_s: f32, end_s: f32) -> Word {
        Word {
            text: text.to_string(),
            start_s,
            end_s,
        }
    }

    /// A scripted queue of hypotheses; the last one repeats when it runs out.
    fn queue(hypotheses: Vec<Vec<Word>>) -> Timed {
        let mut hypotheses = std::collections::VecDeque::from(hypotheses);
        let mut last = Vec::new();
        Box::new(move |_| {
            if let Some(next) = hypotheses.pop_front() {
                last = next;
            }
            last.clone()
        })
    }

    fn no_plain() -> Plain {
        Box::new(|_| String::new())
    }

    fn pass_now(streamer: &mut Streamer, pipeline: &mut Pipeline) -> Update {
        assert!(streamer.is_pass_due());
        streamer.pass(pipeline).unwrap()
    }

    fn seconds_of(samples: usize) -> f32 {
        samples as f32 / SAMPLE_RATE as f32
    }

    // --- an engine that hears the audio it is given ------------------------

    /// Word `k` of a [`spoken`] dictation lasts `0.3 + 0.04 k` seconds.
    fn word_seconds(k: usize) -> f32 {
        0.3 + 0.04 * k as f32
    }

    /// Voiced words separated by silence; `pauses[k]` follows word `k`.
    fn spoken(pauses: &[f32]) -> Vec<f32> {
        let mut audio = silence(0.3);
        for (k, pause) in pauses.iter().enumerate() {
            audio.extend(voiced(word_seconds(k)));
            audio.extend(silence(*pause));
        }
        audio
    }

    /// The voiced runs of `samples` (10 ms frames), as (start, end) seconds.
    fn runs(samples: &[f32]) -> Vec<(f32, f32)> {
        let frame = SAMPLE_RATE as usize / 100;
        let mut runs = Vec::new();
        let mut start = None;
        for (i, chunk) in samples.chunks(frame).enumerate() {
            let loud = chunk.iter().map(|s| s.abs()).sum::<f32>() / chunk.len() as f32 > 0.02;
            match (loud, start) {
                (true, None) => start = Some(i),
                (false, Some(s)) => {
                    runs.push((s as f32 / 100.0, i as f32 / 100.0));
                    start = None;
                }
                _ => {}
            }
        }
        if let Some(s) = start {
            runs.push((
                s as f32 / 100.0,
                samples.len().div_ceil(frame) as f32 / 100.0,
            ));
        }
        runs
    }

    /// Names each voiced run by its length (`w<k>`, see [`word_seconds`]); a
    /// run cut by the window's start gets a wrong name, as a real engine
    /// mishears a clipped word. A run still going at the window's end is left
    /// out: the speaker is in the middle of it.
    fn hear(samples: &[f32]) -> Vec<Word> {
        let end_s = seconds_of(samples.len());
        runs(samples)
            .into_iter()
            .filter(|&(_, end)| end < end_s - 0.05)
            .map(|(start, end)| {
                let k = ((end - start - 0.3) / 0.04).round().max(0.0) as usize;
                word(&format!("w{k}"), start, end)
            })
            .collect()
    }

    fn hearing_pipeline() -> (Pipeline, Arc<Mutex<Calls>>) {
        pipeline(
            Box::new(hear),
            Box::new(|samples| {
                hear(samples)
                    .iter()
                    .map(|w| w.text.clone())
                    .collect::<Vec<_>>()
                    .join(" ")
            }),
        )
    }

    /// Plays `audio` to a streamer 50 ms at a time with a pass whenever one is
    /// due, then stops; returns the typed text and every update.
    fn dictate(audio: &[f32], pipeline: &mut Pipeline) -> (String, Vec<Update>) {
        let mut streamer = Streamer::new();
        let mut updates = Vec::new();
        for block in audio.chunks(800) {
            streamer.push(block);
            if streamer.is_pass_due() {
                updates.push(streamer.pass(pipeline).unwrap());
            }
        }
        let mut text: String = updates.iter().map(|u| u.typed.as_str()).collect();
        text.push_str(&streamer.finish(pipeline).unwrap().typed);
        (text, updates)
    }

    fn expected_words(count: usize) -> String {
        (0..count)
            .map(|k| format!("w{k}"))
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn every_word_is_typed_once_in_order_with_no_call_over_twenty_seconds() {
        // 30 words, a 1 s pause every 7 (no sentence ends: commits fall mid-speech).
        let pauses: Vec<f32> = (0..30)
            .map(|k| if k % 7 == 6 { 1.0 } else { 0.15 })
            .collect();
        let audio = spoken(&pauses);
        let (mut pipeline, calls) = hearing_pipeline();
        let (text, updates) = dictate(&audio, &mut pipeline);
        assert_eq!(text, expected_words(30));
        let commits = updates.iter().filter(|u| !u.typed.is_empty()).count();
        assert!(
            commits >= 5,
            "{commits} commits: text must flow while spoken"
        );
        let calls = calls.lock().unwrap();
        assert!(calls
            .timed
            .iter()
            .chain(&calls.plain)
            .all(|&n| n <= MAX_CALL));
        // Words flow out of the window: it never grows into an overflow.
        assert!(updates.iter().all(|u| !u.stats.forced));
        let longest = seconds_of(*calls.timed.iter().max().unwrap());
        assert!(longest < OVERFLOW_S, "longest window {longest} s");
    }

    /// The longest a typed word waited across `updates`, seconds.
    fn longest_wait(updates: &[Update]) -> f32 {
        updates.iter().map(|u| u.stats.waited_s).fold(0.0, f32::max)
    }

    /// Bound on any word's wait when passes are instant: PATIENCE_S, plus up
    /// to one pass interval before a pass sees it, plus a 10 ms frame.
    const WAIT_BOUND_S: f32 = PATIENCE_S + PASS_EVERY_S + 0.05;

    #[test]
    fn a_hypothesis_that_never_agrees_is_still_typed_within_patience() {
        // #72: every other pass hears a comma after each word, so two passes
        // never agree from the first open word. Before PATIENCE_S, nothing was
        // typed until the window overflowed (about 17 s) or the stop.
        let pauses = vec![0.15; 30];
        let audio = spoken(&pauses);
        let mut calls = 0;
        let (mut pipeline, _) = pipeline(
            Box::new(move |samples| {
                calls += 1;
                let comma = if calls % 2 == 0 { "," } else { "" };
                hear(samples)
                    .into_iter()
                    .map(|w| Word {
                        text: format!("{}{comma}", w.text),
                        ..w
                    })
                    .collect()
            }),
            Box::new(|samples| {
                hear(samples)
                    .iter()
                    .map(|w| w.text.clone())
                    .collect::<Vec<_>>()
                    .join(" ")
            }),
        );
        let (text, updates) = dictate(&audio, &mut pipeline);
        assert_eq!(text.replace(',', ""), expected_words(30));
        assert!(updates.iter().all(|u| !u.stats.forced));
        assert!(updates.iter().filter(|u| !u.typed.is_empty()).count() >= 5);
        let waited = longest_wait(&updates);
        assert!(waited <= WAIT_BOUND_S, "a word waited {waited:.2} s");
    }

    #[test]
    fn slow_speech_is_typed_within_patience() {
        // #72: a word every 1.2 to 2 s, never a 2 s pause. Three words after a
        // word and four words per paste took up to nine seconds to come.
        let pauses = vec![0.9; 12];
        let audio = spoken(&pauses);
        let (mut pipeline, _) = hearing_pipeline();
        let (text, updates) = dictate(&audio, &mut pipeline);
        assert_eq!(text, expected_words(12));
        let waited = longest_wait(&updates);
        assert!(waited <= WAIT_BOUND_S, "a word waited {waited:.2} s");
    }

    #[test]
    fn a_word_is_committed_once_two_passes_agree_and_the_model_heard_past_it() {
        let hypothesis = vec![
            word("Je", 0.2, 0.5),
            word("vais", 0.6, 0.9),
            word("envoyer", 1.0, 1.5),
            word("le", 1.6, 1.8),
            word("rapport.", 1.9, 2.5),
            word("Pense", 3.0, 3.4),
            word("à", 3.5, 3.6),
            word("acheter", 3.7, 4.2),
        ];
        let (mut pipeline, calls) =
            pipeline(queue(vec![hypothesis.clone(), hypothesis]), no_plain());
        let mut streamer = Streamer::new();

        // 3.4 s: « Je » (ends 0.5 s) is heard 2.9 s past, under PATIENCE_S.
        streamer.push(&voiced(3.4));
        let first = pass_now(&mut streamer, &mut pipeline);
        assert_eq!((first.typed.as_str(), first.stats.stable), ("", 0));
        assert_eq!(
            first.provisional,
            "Je vais envoyer le rapport. Pense à acheter"
        );

        // 4.0 s heard: « rapport. » (ends 2.5 s) is 1.5 s behind with three
        // words after it; « Pense » (ends 3.4 s) only 0.6 s behind.
        streamer.push(&voiced(0.6));
        let second = pass_now(&mut streamer, &mut pipeline);
        assert_eq!(second.typed, "Je vais envoyer le rapport.");
        assert_eq!(second.provisional, "Pense à acheter");
        assert_eq!(second.stats.committed_words, 5);
        assert!((second.stats.audio_end_s - 2.5).abs() < 1e-3);
        // The passage lands at once: « Je » (ends 0.5 s) waited 3.5 s.
        assert!((second.stats.waited_s - 3.5).abs() < 0.05);
        assert_eq!(streamer.committed(), "Je vais envoyer le rapport.");

        // The boundary is just past « rapport. » (2.65 s), not the middle of
        // the gap: speech not heard yet may sit there. The window keeps the
        // 5 s before it, i.e. all of it: nothing is released yet.
        assert!((seconds_of(streamer.context) - 2.65).abs() < 1e-3);
        streamer.push(&voiced(0.6));
        pass_now(&mut streamer, &mut pipeline);
        let lengths = calls.lock().unwrap().timed.clone();
        assert_eq!(lengths[2], (4.6 * SAMPLE_RATE as f32) as usize);
    }

    #[test]
    fn a_provisional_period_waits_for_what_the_speaker_says_next() {
        // « faire. » at a thinking pause, then the speaker goes on.
        let paused = vec![
            word("on", 0.2, 0.4),
            word("pourrait", 0.5, 1.0),
            word("faire.", 1.1, 1.5),
        ];
        let went_on = vec![
            word("on", 0.2, 0.4),
            word("pourrait", 0.5, 1.0),
            word("faire", 1.1, 1.5),
            word("vraiment", 2.6, 3.0),
            word("de", 3.1, 3.2),
            word("l'affichage.", 3.3, 4.0),
        ];
        let said = "on pourrait faire vraiment de l'affichage.";
        let (mut pipeline, _) = pipeline(
            queue(vec![paused.clone(), paused, went_on]),
            Box::new(move |_| said.to_string()),
        );
        let mut streamer = Streamer::new();
        streamer.push(&voiced(1.6));
        pass_now(&mut streamer, &mut pipeline);
        // A 1.2 s pause: « faire. » agrees twice, but nothing follows it yet
        // and the speaker has not been silent 2 s.
        streamer.push(&silence(0.6));
        assert_eq!(pass_now(&mut streamer, &mut pipeline).typed, "");
        streamer.push(&silence(0.6));
        streamer.push(&voiced(1.8));
        let update = pass_now(&mut streamer, &mut pipeline);
        // « faire » lost its period: it no longer agrees, but it was heard
        // 3.1 s ago, past PATIENCE_S: typed as this pass heard it, without the
        // period. « vraiment » onwards waits.
        assert_eq!(update.typed, "on pourrait faire");
        assert_eq!(update.provisional, "vraiment de l'affichage.");
        let finish = streamer.finish(&mut pipeline).unwrap();
        assert_eq!(
            format!("{}{}", update.typed, finish.typed),
            "on pourrait faire vraiment de l'affichage."
        );
    }

    #[test]
    fn speech_heard_only_after_a_commit_in_the_gap_is_still_typed() {
        // The first passes hear « sans ça. » then « été … » and skip the
        // hesitation between; a later pass hears it. It must not fall into
        // the context.
        let early = vec![
            word("sans", 0.2, 0.6),
            word("ça.", 0.7, 1.0),
            word("été", 3.0, 3.3),
            word("beaucoup", 3.4, 3.8),
            word("plus", 3.9, 4.1),
            word("compliqué.", 4.2, 4.8),
        ];
        let late = vec![
            word("sans", 0.2, 0.6),
            word("ça.", 0.7, 1.0),
            word("Euh...", 1.6, 2.0),
            word("ça", 2.2, 2.4),
            word("aurait", 2.5, 2.9),
            word("été", 3.0, 3.3),
            word("beaucoup", 3.4, 3.8),
            word("plus", 3.9, 4.1),
            word("compliqué.", 4.2, 4.8),
        ];
        let (mut pipeline, _) = pipeline(queue(vec![early.clone(), early, late]), no_plain());
        let mut streamer = Streamer::new();
        streamer.push(&voiced(5.0));
        // « sans » was heard 4.4 s ago, past PATIENCE_S: this pass is trusted
        // alone, but not across the 2 s gap after « ça. ».
        assert_eq!(pass_now(&mut streamer, &mut pipeline).typed, "sans ça.");
        streamer.push(&voiced(0.6));
        pass_now(&mut streamer, &mut pipeline);
        let committed = streamer.committed().to_string();
        let finish = streamer.finish(&mut pipeline).unwrap();
        assert_eq!(
            format!("{committed}{}", finish.typed),
            "sans ça. Ça aurait été beaucoup plus compliqué."
        );
    }

    /// Streams `hypotheses`, one per pass 0.6 s apart from `start_s`; what the
    /// caption showed and what was typed at each pass, then the whole text.
    fn emoji_dictation(
        start_s: f32,
        hypotheses: Vec<Vec<Word>>,
    ) -> (Vec<(String, String)>, String) {
        let passes = hypotheses.len();
        let (mut pipeline, _) = pipeline(queue(hypotheses), no_plain());
        let mut streamer = Streamer::new();
        streamer.push(&voiced(start_s - 0.6));
        let (mut seen, mut typed) = (Vec::new(), String::new());
        for _ in 0..passes {
            streamer.push(&voiced(0.6));
            let update = pass_now(&mut streamer, &mut pipeline);
            typed.push_str(&update.typed);
            let caption = format!("{} {}", streamer.committed(), update.provisional);
            seen.push((caption, typed.clone()));
        }
        typed.push_str(&streamer.finish(&mut pipeline).unwrap().typed);
        (seen, typed)
    }

    /// From the first caption with `emoji` on, every one has it.
    fn assert_never_goes_back(seen: &[(String, String)], emoji: &str) {
        let first = seen.iter().position(|(caption, _)| caption.contains(emoji));
        let first = first.unwrap_or_else(|| panic!("{emoji} never shown: {seen:?}"));
        for (caption, _) in &seen[first..] {
            assert!(caption.contains(emoji), "went back to words: {seen:?}");
        }
    }

    #[test]
    fn an_emoji_shown_never_goes_back_to_words_when_the_hearing_changes() {
        let thanks = |mut said: Vec<Word>| {
            said.insert(0, word("Merci", 0.2, 0.7));
            said.push(word("on", 2.4, 2.5));
            said.push(word("arrive", 2.6, 3.0));
            said
        };
        let well = thanks(vec![word("émoji", 1.0, 1.4), word("soleil.", 1.5, 2.0)]);
        let badly = thanks(vec![
            word("et", 1.0, 1.1),
            word("manger", 1.1, 1.4),
            word("soleil", 1.5, 2.0),
        ]);
        let (seen, typed) = emoji_dictation(
            3.2,
            vec![well.clone(), badly.clone(), well, badly.clone(), badly],
        );
        assert_never_goes_back(&seen, "☀️");
        assert_eq!(typed, "Merci ☀️ on arrive");
    }

    #[test]
    fn a_passage_never_ends_between_emoji_and_its_name() {
        // « Émoji » is old enough to be committed at the second pass, its
        // name is not: cut there, « cœur » would be read alone.
        let said = vec![
            word("Voilà", 0.2, 0.6),
            word("pour", 0.7, 0.9),
            word("toi.", 1.0, 1.3),
            word("Émoji,", 1.4, 1.8),
            word("cœur", 3.2, 3.6),
        ];
        let (seen, typed) = emoji_dictation(3.7, vec![said.clone(), said.clone(), said]);
        assert_never_goes_back(&seen, "❤️");
        assert_eq!(typed, "Voilà pour toi. ❤️");
    }

    #[test]
    fn a_passage_never_ends_on_the_et_that_may_start_an_emoji() {
        // « Et » went alone with the first passage: « moi j'ai amoureux »
        // after it was shown as an emoji nothing kept.
        let start = [
            word("Merci", 0.2, 0.6),
            word("pour", 0.7, 0.9),
            word("tout.", 1.0, 1.6),
            word("Et", 1.7, 1.8),
        ];
        let after = |said: &[Word]| [&start[..], said].concat();
        let (seen, _) = emoji_dictation(
            4.2,
            vec![
                after(&[word("à", 3.9, 4.0), word("vous", 4.1, 4.2)]),
                after(&[
                    word("moi", 1.9, 2.1),
                    word("j'ai", 2.2, 2.4),
                    word("amoureux.", 2.5, 3.0),
                ]),
                after(&[
                    word("moi", 1.9, 2.1),
                    word("aussi", 2.2, 2.4),
                    word("amoureux.", 2.5, 3.0),
                ]),
            ],
        );
        assert_eq!(seen[0].0, "Merci pour tout. Et à vous", "{seen:?}");
        assert!(!seen[1].0.contains("😍"), "heard once, unclear: {seen:?}");
    }

    #[test]
    fn an_emoji_is_typed_as_soon_as_its_name_is_over() {
        let said = vec![
            word("Merci,", 0.2, 0.7),
            word("émoji", 1.0, 1.4),
            word("soleil", 1.5, 2.0),
            word("on", 2.2, 2.4),
        ];
        let (seen, _) = emoji_dictation(2.1, vec![said[..3].to_vec(), said]);
        assert!(!seen[0].0.contains("☀️"), "its name may go on: {seen:?}");
        // 0.7 s after its last sound; any other word waits 1.5 s and three
        // words, or 2 s of silence.
        assert_eq!(seen[1].1, "Merci ☀️");
    }

    #[test]
    fn a_longer_name_is_waited_for() {
        let heart = vec![word("émoji", 0.2, 0.7), word("cœur", 0.8, 1.2)];
        let broken = [heart.clone(), vec![word("brisé.", 1.3, 1.8)]].concat();
        let (seen, typed) = emoji_dictation(1.4, vec![heart, broken.clone(), broken]);
        assert!(!seen[0].0.contains("❤️"), "{seen:?}");
        assert!(seen.iter().all(|(caption, _)| !caption.contains("❤️")));
        assert_eq!(typed, "💔");
    }

    #[test]
    fn an_emoji_talked_about_stays_in_words() {
        let said = vec![
            word("Mets", 0.2, 0.5),
            word("un", 0.6, 0.7),
            word("émoji", 0.8, 1.2),
            word("cœur", 1.3, 1.7),
            word("ici.", 1.8, 2.1),
        ];
        let (_, typed) = emoji_dictation(2.8, vec![said.clone(), said.clone(), said]);
        assert_eq!(typed, "Mets un émoji cœur ici.");
    }

    /// Types `passages` as the passes commit them, then stops.
    fn typed_live(passages: &[&str], is_cleaning: bool) -> String {
        let mut streamer = Streamer::new().cleaning(is_cleaning);
        let mut typed = String::new();
        for passage in passages {
            typed.push_str(&streamer.commit_text(passage, &[1.0], true, false));
        }
        typed.push_str(&streamer.flush());
        typed
    }

    #[test]
    fn a_dictation_cleaned_live_reads_as_in_one_block() {
        for sentence in [
            "Euh, je voulais, hum, te dire que je je passe demain.",
            "On se voit mardi, non, mercredi à quatorze heures, pardon, quinze heures trente.",
            "Il en faut trois, non, quatre, smiley clin d'œil. Merci, émoji cœur.",
            "Mardi, non, je ne peux pas, nous nous voyons lundi.",
            "Attends vas-y pour les les les points que t'as approuvés montre les moi",
            "Fais le le plus vite possible, il y a un un problème avec la la réunion.",
        ] {
            let words: Vec<&str> = sentence.split(' ').collect();
            for is_cleaning in [true, false] {
                let block = written(sentence, is_cleaning, &Dictionary::default());
                assert_eq!(typed_live(&words, is_cleaning), block);
                for cut in 1..words.len() {
                    let (head, tail) = (words[..cut].join(" "), words[cut..].join(" "));
                    assert_eq!(typed_live(&[&head, &tail], is_cleaning), block);
                }
            }
        }
    }

    #[test]
    fn a_dictation_corrected_live_reads_as_in_one_block() {
        let mut dictionary = Dictionary::default();
        dictionary.add("cloud code", "Claude Code");
        dictionary.add("le cloud", "le nuage");
        dictionary.add("bro", "Bro");
        dictionary.add("14 h 30", "14:30");
        for sentence in [
            "J'ouvre cloud code, euh, dans le cloud code bro, pas la brosse.",
            "Le cloud, non, cloud code à quatorze heures trente. Bro",
            "On se voit mardi, non, mercredi chez bro dans le cloud",
        ] {
            let words: Vec<&str> = sentence.split(' ').collect();
            for is_cleaning in [true, false] {
                let block = written(sentence, is_cleaning, &dictionary);
                let live = |passages: &[&str]| {
                    let mut streamer = Streamer::new()
                        .cleaning(is_cleaning)
                        .correcting(dictionary.clone());
                    let mut typed = String::new();
                    for passage in passages {
                        typed.push_str(&streamer.commit_text(passage, &[1.0], true, false));
                    }
                    typed.push_str(&streamer.flush());
                    typed
                };
                assert_eq!(live(&words), block);
                for cut in 1..words.len() {
                    let (head, tail) = (words[..cut].join(" "), words[cut..].join(" "));
                    assert_eq!(live(&[&head, &tail]), block);
                }
            }
        }
    }

    #[test]
    fn the_first_word_of_a_correction_waits_for_the_next_one() {
        let mut dictionary = Dictionary::default();
        dictionary.add("cloud code", "Claude Code");
        let mut streamer = Streamer::new().correcting(dictionary);
        let mut say = |text: &str| streamer.commit_text(text, &[1.0], true, false);
        assert_eq!(say("J'ouvre cloud"), "J'ouvre");
        assert_eq!(say("code puis"), " Claude Code puis");
        assert_eq!(say("le cloud"), " le");
        assert_eq!(say("marche"), " cloud marche");
    }

    #[test]
    fn the_words_heard_in_the_context_are_never_typed_twice() {
        let (mut pipeline, _) = hearing_pipeline();
        // Four words, a pause, four more: later windows start in the context
        // of the first words.
        let audio = spoken(&[0.15, 0.15, 0.15, 1.2, 0.15, 0.15, 0.15, 2.5]);
        let (text, updates) = dictate(&audio, &mut pipeline);
        assert_eq!(text, expected_words(8));
        assert!(updates.iter().filter(|u| !u.typed.is_empty()).count() >= 2);
    }

    #[test]
    fn the_last_word_is_committed_after_two_seconds_of_silence() {
        let hypothesis = vec![word("Bonjour", 0.2, 1.1)];
        let (mut pipeline, calls) = pipeline(queue(vec![hypothesis]), no_plain());
        let mut streamer = Streamer::new();
        streamer.push(&voiced(1.2));
        pass_now(&mut streamer, &mut pipeline);
        let mut typed = String::new();
        let mut silent_s = 0.0;
        while typed.is_empty() {
            streamer.push(&silence(0.6));
            silent_s += 0.6;
            typed = pass_now(&mut streamer, &mut pipeline).typed;
            assert!(silent_s < 5.0, "never committed");
        }
        assert!(1.2 + silent_s - 1.1 >= COMMIT_PAUSE_S);
        assert!(1.2 + silent_s - 0.6 - 1.1 < COMMIT_PAUSE_S);
        assert_eq!(typed, "Bonjour");

        // Silence after everything is committed makes no engine call.
        let before = calls.lock().unwrap().timed.len();
        for _ in 0..100 {
            streamer.push(&silence(0.1));
            assert!(!streamer.is_pass_due());
        }
        assert_eq!(calls.lock().unwrap().timed.len(), before);
    }

    /// Two passes over `words` (window of 4.6 s), then the stop: the text typed
    /// by the passes, and the whole typed text.
    fn live_numbers(words: &[Word]) -> (String, String, Pipeline) {
        let hypothesis = words.to_vec();
        let block: String = words
            .iter()
            .map(|w| w.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        let (mut pipeline, _) = pipeline(
            queue(vec![hypothesis.clone(), hypothesis]),
            Box::new(move |_| block.clone()),
        );
        let mut streamer = Streamer::new();
        streamer.push(&voiced(4.0));
        let first = pass_now(&mut streamer, &mut pipeline);
        streamer.push(&voiced(0.6));
        let second = pass_now(&mut streamer, &mut pipeline);
        let finish = streamer.finish(&mut pipeline).unwrap();
        let by_passes = format!("{}{}", first.typed, second.typed);
        let whole = format!("{by_passes}{}", finish.typed);
        (by_passes, whole, pipeline)
    }

    #[test]
    fn a_number_cut_between_two_passages_is_typed_whole_and_equals_the_block() {
        let cases = [
            // « quatre-vingt » | « -dix ».
            (
                vec![
                    word("Ajoute", 0.2, 0.5),
                    word("moi", 0.6, 0.9),
                    word("les", 1.0, 1.2),
                    word("quatre-vingt", 1.3, 1.8),
                    word("-dix", 1.9, 3.4),
                    word("tests", 3.5, 3.7),
                    word("sous", 3.8, 4.0),
                    word("demain", 4.1, 4.3),
                ],
                "Ajoute moi les",
                "Ajoute moi les 90 tests sous demain",
            ),
            // « quatorze heures » | « trente ».
            (
                vec![
                    word("Rappelle", 0.2, 0.5),
                    word("moi", 0.6, 0.9),
                    word("à", 1.0, 1.2),
                    word("quatorze", 1.3, 1.6),
                    word("heures", 1.7, 2.1),
                    word("trente", 2.2, 3.6),
                    word("chez", 3.7, 3.9),
                    word("Paul", 4.0, 4.2),
                ],
                "Rappelle moi à",
                "Rappelle moi à 14 h 30 chez Paul",
            ),
        ];
        for (words, by_passes, whole) in cases {
            let (typed_by_passes, typed, mut pipeline) = live_numbers(&words);
            assert_eq!(typed_by_passes, by_passes);
            assert_eq!(typed, whole);
            // The same words in one block (V2's block and hold dictation).
            let block = pipeline.transcribe(&voiced(4.6)).unwrap().text;
            assert_eq!(typed, block);
        }
    }

    /// Answers like [`Fake`] until `ok_calls` timed calls are made, then fails.
    struct Failing {
        timed: Timed,
        ok_calls: usize,
    }

    impl Transcriber for Failing {
        fn name(&self) -> &'static str {
            "failing"
        }
        fn transcribe(&mut self, _: &[f32]) -> Result<String, Error> {
            Err(Error::ModelMissing("gone".into()))
        }
        fn transcribe_timed(&mut self, samples: &[f32]) -> Result<Option<Vec<Word>>, Error> {
            if self.ok_calls == 0 {
                return Err(Error::ModelMissing("gone".into()));
            }
            self.ok_calls -= 1;
            Ok(Some((self.timed)(samples)))
        }
    }

    /// Two passes that commit « Rappelle moi à quatorze heures », the number
    /// held back; returns the streamer and the pipeline whose engine then fails.
    fn streamer_holding_a_number() -> (Streamer, Pipeline, String) {
        let hypothesis = vec![
            word("Rappelle", 0.2, 0.5),
            word("moi", 0.6, 0.9),
            word("à", 1.0, 1.2),
            word("quatorze", 1.3, 1.6),
            word("heures", 1.7, 2.1),
            word("trente", 2.2, 3.6),
            word("chez", 3.7, 3.9),
            word("Paul", 4.0, 4.2),
        ];
        let engine = Failing {
            timed: queue(vec![hypothesis.clone(), hypothesis]),
            ok_calls: 2,
        };
        let mut pipeline = Pipeline::new(Box::new(engine), None, Strategy::Padded);
        let mut streamer = Streamer::new();
        streamer.push(&voiced(4.0));
        let first = pass_now(&mut streamer, &mut pipeline);
        streamer.push(&voiced(0.6));
        let second = pass_now(&mut streamer, &mut pipeline);
        let typed = format!("{}{}", first.typed, second.typed);
        (streamer, pipeline, typed)
    }

    #[test]
    fn a_number_held_back_is_typed_when_the_engine_fails_at_the_stop() {
        let (streamer, mut pipeline, typed) = streamer_holding_a_number();
        assert_eq!(typed, "Rappelle moi à");
        let finish = streamer.finish(&mut pipeline).unwrap();
        assert_eq!(finish.typed, " 14 heures");
        assert!(
            finish.lost.is_some(),
            "the audio the engine failed on is kept"
        );
        assert!(finish.has_failed);
    }

    #[test]
    fn a_stop_that_fails_with_nothing_held_still_reports_the_error() {
        let engine = Failing {
            timed: queue(vec![]),
            ok_calls: 0,
        };
        let mut pipeline = Pipeline::new(Box::new(engine), None, Strategy::Padded);
        let mut streamer = Streamer::new();
        streamer.push(&voiced(1.0));
        assert!(streamer.finish(&mut pipeline).is_err());
    }

    #[test]
    fn a_number_held_back_is_typed_when_the_stop_has_nothing_to_hear() {
        let (streamer, _, _) = streamer_holding_a_number();
        assert_eq!(streamer.flush(), " 14 heures");
    }

    #[test]
    fn a_number_a_guard_rejected_is_never_retyped_when_it_grows() {
        let mut streamer = Streamer::new();
        let first = streamer.commit_text("the cent", &[], false, false);
        let second = streamer.commit_text("vingt ans", &[], false, false);
        let rest = streamer.commit_text("", &[], false, true);
        assert_eq!(first, "the");
        assert_eq!(
            format!("{first}{second}{rest}"),
            itn::normalize("the cent vingt ans")
        );
    }

    #[test]
    fn a_commit_of_nothing_counts_no_words() {
        let mut streamer = Streamer::new();
        streamer.commit_text("à quatorze heures", &[], false, false);
        assert_eq!(streamer.last_words, 3);
        streamer.commit_text("", &[], false, false);
        assert_eq!(streamer.last_words, 0);
    }

    #[test]
    fn the_caption_shows_the_committed_text_in_digits() {
        let mut streamer = Streamer::new();
        streamer.commit_text("à quatorze heures trente", &[], false, false);
        assert_eq!(streamer.committed(), "à 14 h 30");
        assert_eq!(streamer.commit_text("", &[], false, true), " 14 h 30");
    }

    #[test]
    fn heard_without_context_after_a_text_left_open_continues_it() {
        let mut streamer = Streamer::new();
        assert_eq!(
            streamer.commit_text("Il y a des tickets", &[], true, true),
            "Il y a des tickets"
        );
        assert_eq!(
            streamer.commit_text("Qui se baladent.", &[], false, true),
            " qui se baladent."
        );
        assert_eq!(
            streamer.commit_text("Ensuite", &[], false, true),
            " Ensuite"
        );
        // In context the model's capitals stand (a proper noun mid-sentence).
        assert_eq!(streamer.commit_text("Pierre", &[], true, true), " Pierre");
        // But not of a word that only opens sentences, the last passage having
        // been typed without a period (« du tram. Mais C'est pas » in #155).
        assert_eq!(streamer.commit_text("Mais", &[], true, true), " mais");
        assert_eq!(
            streamer.commit_text("C'est La Poste", &[], true, true),
            " c'est La Poste"
        );
        assert_eq!(
            streamer.commit_text("API demain", &[], false, true),
            " API demain"
        );
        // After a typed period a capital follows, whoever heard the period;
        // after an ellipsis the model's case stands.
        assert_eq!(
            streamer.commit_text("donc bon.", &[], true, true),
            " donc bon."
        );
        assert_eq!(
            streamer.commit_text("pensez-y", &[], true, true),
            " Pensez-y"
        );
        assert_eq!(
            streamer.commit_text("sera de...", &[], true, true),
            " sera de..."
        );
        assert_eq!(streamer.commit_text("pouvoir", &[], true, true), " pouvoir");
    }

    #[test]
    fn an_overflowing_window_is_committed_whole_through_the_pipeline() {
        // An engine that never hears a timed word: only the overflow commits.
        let (mut pipeline, calls) = pipeline(
            Box::new(|_| Vec::new()),
            Box::new(|_| "tout un bloc".to_string()),
        );
        let mut streamer = Streamer::new();
        let mut typed = String::new();
        for _ in 0..42 {
            streamer.push(&voiced(0.5));
            if streamer.is_pass_due() {
                let update = streamer.pass(&mut pipeline).unwrap();
                if !update.typed.is_empty() {
                    assert!(update.stats.forced);
                    typed.push_str(&update.typed);
                }
            }
        }
        assert_eq!(typed, "tout un bloc");
        let calls = calls.lock().unwrap();
        assert!(calls
            .timed
            .iter()
            .chain(&calls.plain)
            .all(|&n| n <= MAX_CALL));
    }

    #[test]
    fn leading_silence_costs_no_engine_call() {
        let (mut pipeline, calls) = pipeline(queue(vec![]), no_plain());
        let mut streamer = Streamer::new();
        for _ in 0..30 {
            streamer.push(&silence(0.5));
            assert!(!streamer.is_pass_due());
        }
        let finish = streamer.finish(&mut pipeline).unwrap();
        assert_eq!(finish, Finish::default());
        assert!(calls.lock().unwrap().timed.is_empty());
    }

    /// Commits « Bonjour. » with a 2 s pause, as the user stops talking.
    fn after_a_committed_sentence(pipeline: &mut Pipeline) -> Streamer {
        let mut streamer = Streamer::new();
        streamer.push(&voiced(1.0));
        pass_now(&mut streamer, pipeline);
        let mut typed = String::new();
        while typed.is_empty() {
            streamer.push(&silence(0.6));
            typed = pass_now(&mut streamer, pipeline).typed;
        }
        assert_eq!(typed, "Bonjour.");
        streamer
    }

    #[test]
    fn a_long_pause_never_pushes_the_next_sentence_into_an_overflow() {
        let (mut pipeline, calls) = pipeline(
            // Five passes commit « Bonjour. » (see `after_a_committed_sentence`).
            queue(
                std::iter::repeat_n(vec![word("Bonjour.", 0.2, 0.9)], 5)
                    .chain([vec![word("Ensuite", 0.5, 1.0)]])
                    .collect(),
            ),
            no_plain(),
        );
        let mut streamer = after_a_committed_sentence(&mut pipeline);
        // 25 s of thinking: no pass is due, the window grows.
        for _ in 0..50 {
            streamer.push(&silence(0.5));
            assert!(!streamer.is_pass_due());
        }
        streamer.push(&voiced(1.0));
        let update = pass_now(&mut streamer, &mut pipeline);
        assert_eq!(update.typed, "");
        assert_eq!(update.provisional, "Ensuite");
        let calls = calls.lock().unwrap();
        // The pause and the context were released with no engine call: the
        // timed pass heard the lead-in and the new speech only.
        let last = seconds_of(*calls.timed.last().unwrap());
        assert!(last <= LEADING_SILENCE_KEPT_S + 1.0 + 0.1, "{last} s");
        assert!(calls.plain.is_empty());
    }

    #[test]
    fn a_sound_with_no_words_before_a_long_pause_goes_through_the_full_pipeline() {
        // Words only once a full second of speech ends the window.
        let timed: Timed = Box::new(|samples| {
            let second = SAMPLE_RATE as usize;
            let tail = &samples[samples.len().saturating_sub(second)..];
            // The louder copy removes the mean: silence is near zero, not zero.
            let loudness = tail.iter().map(|s| s.abs()).sum::<f32>() / tail.len().max(1) as f32;
            let is_speaking = samples.len() > second && loudness > 0.01;
            let start = seconds_of(samples.len()) - 1.0;
            if is_speaking {
                vec![word("Ensuite", start + 0.1, start + 0.6)]
            } else {
                vec![]
            }
        });
        let (mut pipeline, calls) = pipeline(timed, Box::new(|_| "Oui.".to_string()));
        let mut streamer = Streamer::new();
        // Quiet speech the timed pass hears nothing in, then a long pause.
        streamer.push(&voiced(0.6));
        let first = pass_now(&mut streamer, &mut pipeline);
        assert_eq!((first.typed.as_str(), first.stats.words), ("", 0));
        // The VAD's hangover may call for a pass or two: they hear nothing.
        for _ in 0..50 {
            streamer.push(&silence(0.5));
            if streamer.is_pass_due() {
                assert_eq!(streamer.pass(&mut pipeline).unwrap().typed, "");
            }
        }
        streamer.push(&voiced(1.0));
        let update = pass_now(&mut streamer, &mut pipeline);
        // The full pipeline (fallback included) gave it a text, typed now.
        assert_eq!(update.typed, "Oui.");
        assert_eq!(calls.lock().unwrap().plain.len(), 1);
        streamer.push(&voiced(0.6));
        let next = pass_now(&mut streamer, &mut pipeline);
        assert_eq!(next.provisional, "Ensuite");
        let last = seconds_of(*calls.lock().unwrap().timed.last().unwrap());
        assert!(last <= LEADING_SILENCE_KEPT_S + 1.6 + 0.1, "{last} s");
    }

    #[test]
    fn the_stop_hears_the_open_audio_in_its_context() {
        let (mut pipeline, calls) = hearing_pipeline();
        let mut streamer = Streamer::new();
        // Words committed while spoken, then two still open at the stop.
        let audio = spoken(&[0.15, 0.15, 0.15, 0.15, 0.15, 0.15, 0.3]);
        for block in audio.chunks(800) {
            streamer.push(block);
            if streamer.is_pass_due() {
                streamer.pass(&mut pipeline).unwrap();
            }
        }
        let committed = streamer.committed().to_string();
        assert!(!committed.is_empty() && streamer.context > 0);
        let plain_before = calls.lock().unwrap().plain.len();
        let finish = streamer.finish(&mut pipeline).unwrap();
        assert_eq!(format!("{committed}{}", finish.typed), expected_words(7));
        assert_eq!(finish.engine, Some("fake"));
        assert_eq!(finish.lost, None);
        // Heard in context: no call of the full pipeline.
        assert_eq!(calls.lock().unwrap().plain.len(), plain_before);
    }

    /// The user's dictation: the first pass commits up to « temps. »; the
    /// next ones, in its context, time « temps. » a little later, so its
    /// middle falls past the boundary and the time rule alone calls it open.
    fn reheard_dictation(after: Vec<Word>) -> String {
        let first = vec![
            word("tâches", 0.2, 0.6),
            word("potentiellement", 0.7, 1.4),
            word("qui", 1.5, 1.6),
            word("prendraient", 1.7, 2.2),
            word("moins", 2.3, 2.5),
            word("de", 2.6, 2.7),
            word("temps.", 2.8, 3.1),
            word("Donc", 3.6, 3.8),
            word("c'est-à-dire", 3.9, 4.4),
        ];
        // Times are in the stream's clock: each call gets them in the window's,
        // which starts where the audio pushed so far minus the window ends.
        const PASSES: usize = 6;
        let mut calls = 0;
        let timed: Timed = Box::new(move |samples| {
            calls += 1;
            if calls == 1 {
                return first.clone();
            }
            let pushed_s = 4.6 + 0.6 * (calls - 1).min(PASSES) as f32;
            let offset = pushed_s - seconds_of(samples.len());
            after
                .iter()
                .filter(|w| w.end_s > offset)
                .map(|w| word(&w.text, (w.start_s - offset).max(0.0), w.end_s - offset))
                .collect()
        });
        let (mut pipeline, _) = pipeline(timed, no_plain());
        let mut streamer = Streamer::new();
        streamer.push(&voiced(4.6));
        let mut text = pass_now(&mut streamer, &mut pipeline).typed;
        assert_eq!(
            text,
            "tâches potentiellement qui prendraient moins de temps."
        );
        assert!((seconds_of(streamer.context) - 3.25).abs() < 1e-3);
        for _ in 0..PASSES {
            streamer.push(&voiced(0.6));
            text.push_str(&pass_now(&mut streamer, &mut pipeline).typed);
        }
        text.push_str(&streamer.finish(&mut pipeline).unwrap().typed);
        text
    }

    #[test]
    fn a_word_typed_already_and_heard_again_past_the_boundary_is_not_retyped() {
        let after = vec![
            word("tâches", 0.2, 0.6),
            word("potentiellement", 0.7, 1.4),
            word("qui", 1.5, 1.6),
            word("prendraient", 1.7, 2.2),
            word("moins", 2.3, 2.5),
            word("de", 2.6, 2.7),
            // Middle 3.3 s, past the 3.25 s boundary.
            word("Temps.", 2.9, 3.7),
            word("Donc", 3.8, 4.0),
            word("c'est-à-dire", 4.1, 4.6),
            word("qu'il", 4.7, 4.9),
            word("serait", 5.0, 5.3),
            word("possible.", 5.4, 5.9),
        ];
        assert_eq!(
            reheard_dictation(after),
            "tâches potentiellement qui prendraient moins de temps. \
             Donc c'est-à-dire qu'il serait possible."
        );
    }

    #[test]
    fn a_word_said_twice_across_the_boundary_is_typed_twice() {
        // The context hears « temps. » where it was typed, then the speaker
        // says it again: a real repetition, kept.
        let after = vec![
            word("tâches", 0.2, 0.6),
            word("potentiellement", 0.7, 1.4),
            word("qui", 1.5, 1.6),
            word("prendraient", 1.7, 2.2),
            word("moins", 2.3, 2.5),
            word("de", 2.6, 2.7),
            word("temps.", 2.8, 3.1),
            word("Temps,", 3.6, 3.9),
            word("donc", 4.0, 4.2),
            word("c'est-à-dire", 4.3, 4.8),
            word("possible.", 4.9, 5.4),
        ];
        assert_eq!(
            reheard_dictation(after),
            "tâches potentiellement qui prendraient moins de temps. \
             Temps, donc c'est-à-dire possible."
        );
    }

    #[test]
    fn reheard_counts_only_the_committed_end_the_context_lost() {
        let words = |texts: &[&str]| -> Vec<Word> {
            texts.iter().map(|text| word(text, 0.0, 0.0)).collect()
        };
        let committed = "moins de temps.";
        // Case and punctuation do not count.
        assert_eq!(
            reheard(
                &words(&["moins", "de"]),
                &words(&["Temps", "donc"]),
                committed
            ),
            1
        );
        assert_eq!(
            reheard(
                &words(&["moins"]),
                &words(&["De", "temps,", "donc"]),
                committed
            ),
            2
        );
        // The context still holds it: said again, kept.
        assert_eq!(
            reheard(
                &words(&["de", "temps."]),
                &words(&["temps", "donc"]),
                committed
            ),
            0
        );
        assert_eq!(reheard(&words(&["de"]), &words(&["donc"]), committed), 0);
        assert_eq!(reheard(&[], &words(&["temps"]), ""), 0);
    }

    /// The stop right after a short last word (#104), the stop's hearing
    /// being `at_stop`: what the field gets. Said low after a pause that
    /// commits « Bonjour », « Ok » has too little voice for the detector to
    /// call the open audio speech on its own, but the last pass heard it in
    /// its context and the caption showed it.
    fn stop_after_a_short_last_word(at_stop: Vec<Word>) -> Finish {
        let bonjour = word("Bonjour", 0.2, 0.8);
        let ok = word("Ok", 2.85, 3.15);
        let (mut pipeline, _) = pipeline(
            // Four passes commit « Bonjour », the fifth hears « Ok ».
            queue(
                std::iter::repeat_n(vec![bonjour.clone()], 4)
                    .chain([vec![bonjour, ok], at_stop])
                    .collect(),
            ),
            no_plain(),
        );
        let mut streamer = Streamer::new();
        streamer.push(&voiced(0.8));
        streamer.push(&silence(0.2));
        pass_now(&mut streamer, &mut pipeline);
        let mut typed = String::new();
        while typed.is_empty() {
            streamer.push(&silence(0.6));
            typed = pass_now(&mut streamer, &mut pipeline).typed;
        }
        assert_eq!(typed, "Bonjour");
        // « Ok », said low as a sentence ends, then the trigger 0.15 s after it.
        let low: Vec<f32> = voiced(0.3).iter().map(|sample| sample * 0.3).collect();
        streamer.push(&low);
        streamer.push(&silence(0.3));
        let update = pass_now(&mut streamer, &mut pipeline);
        assert_eq!(
            (update.typed.as_str(), update.provisional.as_str()),
            ("", "Ok")
        );
        streamer.push(&silence(0.15));
        assert!(!vad::speech_span(streamer.rest()).carries_speech());
        streamer.finish(&mut pipeline).unwrap()
    }

    #[test]
    fn a_short_last_word_the_caption_showed_is_heard_again_at_the_stop() {
        let at_stop = vec![word("Bonjour", 0.2, 0.8), word("Ok.", 2.85, 3.15)];
        let finish = stop_after_a_short_last_word(at_stop);
        assert_eq!(finish.typed, " Ok.");
        assert_eq!(finish.engine, Some("fake"));
        assert_eq!(finish.lost, None);
    }

    #[test]
    fn the_stop_never_types_less_than_the_caption_showed() {
        let finish = stop_after_a_short_last_word(vec![word("Bonjour", 0.2, 0.8)]);
        assert_eq!(finish.typed, " Ok");
        assert_eq!(finish.engine, Some("fake"));
    }

    /// The user's trial (#104): the stop heard « ensemble. » again but not the
    /// low « Oui. » after it that the last pass heard and the caption showed.
    #[test]
    fn a_shown_last_word_the_stop_hears_no_more_is_still_typed() {
        let bonjour = word("Bonjour", 0.2, 0.8);
        let ensemble = word("ensemble.", 2.85, 3.25);
        let (mut pipeline, _) = pipeline(
            queue(
                std::iter::repeat_n(vec![bonjour.clone()], 4)
                    .chain([
                        vec![bonjour.clone(), ensemble.clone(), word("Oui.", 3.4, 3.7)],
                        vec![bonjour, ensemble],
                    ])
                    .collect(),
            ),
            no_plain(),
        );
        let mut streamer = Streamer::new();
        streamer.push(&voiced(0.8));
        streamer.push(&silence(0.2));
        pass_now(&mut streamer, &mut pipeline);
        let mut typed = String::new();
        while typed.is_empty() {
            streamer.push(&silence(0.6));
            typed = pass_now(&mut streamer, &mut pipeline).typed;
        }
        streamer.push(&voiced(0.4));
        streamer.push(&silence(0.15));
        let low: Vec<f32> = voiced(0.3).iter().map(|sample| sample * 0.3).collect();
        streamer.push(&low);
        streamer.push(&silence(0.3));
        let update = pass_now(&mut streamer, &mut pipeline);
        assert_eq!(update.provisional, "ensemble. Oui.");
        streamer.push(&silence(0.15));
        let finish = streamer.finish(&mut pipeline).unwrap();
        assert_eq!(finish.typed, " ensemble. Oui.");
    }

    #[test]
    fn a_shown_last_word_the_stop_re_times_is_typed_once() {
        let at_stop = vec![word("Bonjour", 0.2, 0.8), word("Ok.", 2.8, 3.0)];
        assert_eq!(stop_after_a_short_last_word(at_stop).typed, " Ok.");
    }

    #[test]
    fn a_stop_that_hears_no_word_in_speech_reports_the_audio_lost() {
        let (mut pipeline, _) = pipeline(Box::new(|_| Vec::new()), no_plain());
        let mut streamer = Streamer::new();
        streamer.push(&voiced(1.5));
        let finish = streamer.finish(&mut pipeline).unwrap();
        assert_eq!(finish.typed, "");
        assert_eq!(finish.engine, None);
        assert_eq!(finish.lost.map(|clip| clip.len()), Some(24_000));
    }

    #[test]
    fn an_engine_without_timings_only_commits_by_overflow() {
        struct Untimed;
        impl Transcriber for Untimed {
            fn name(&self) -> &'static str {
                "untimed"
            }
            fn transcribe(&mut self, _: &[f32]) -> Result<String, Error> {
                Ok("mot".to_string())
            }
        }
        let mut pipeline = Pipeline::new(Box::new(Untimed), None, Strategy::Padded);
        let mut streamer = Streamer::new();
        streamer.push(&voiced(3.0));
        let update = pass_now(&mut streamer, &mut pipeline);
        assert_eq!(update.typed, "");
        assert_eq!(update.stats.words, 0);
        assert_eq!(streamer.finish(&mut pipeline).unwrap().typed, "mot");
    }

    #[test]
    fn the_context_starts_in_a_gap() {
        let words = [
            word("a", 0.0, 1.0),
            word("b", 1.4, 2.0),
            word("c", 2.2, 3.0),
        ];
        // In the gap a–b: as asked.
        assert_eq!(context_start(&words, 1.2), 1.2);
        // Inside « b »: the gap before « c ».
        assert_eq!(context_start(&words, 1.7), 2.1);
        // Before the window: keep it all.
        assert_eq!(context_start(&words, -0.5), 0.0);
        assert_eq!(first_after(&words, 1.6), 1);
        assert_eq!(first_after(&words, 5.0), 3);
    }
}
