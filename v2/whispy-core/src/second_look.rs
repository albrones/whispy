//! A second look at the sound where an emoji may have been said.
//!
//! Parakeet seldom writes « émoji »: a rare word, it comes out as the common
//! ones that sound alike (« et moi », « mais », « et mon »). The text alone
//! cannot tell that mistake from a sentence that really says « et mon cœur ».
//! The sound can: from the start of a word, the decoder runs again, allowed to
//! write nothing but « émoji » and a name of [`crate::clean::EMOJIS`], and the
//! probability it gives that reading is compared with the probability of what
//! it had written over the same frames. Only a near tie takes the emoji.

use std::collections::{BTreeSet, HashMap};

use crate::Error;

/// How much less likely than the first reading (natural logarithm) the emoji
/// may be. Measured with synthetic voices : v2/DECISIONS.md
/// gives the figures on both sides.
const MARGIN: f32 = 7.0;
/// A reading this far behind is given up before its end.
const HOPELESS: f32 = 12.0;
/// Readings followed side by side at one frame, and pieces tried from each.
const BEAM: usize = 4;
const PIECES: usize = 3;
/// The longest « émoji » and name, in encoder frames of 80 ms.
const LONGEST: usize = 40;
/// Pieces written at one frame before the reading must move on.
const PIECES_PER_FRAME: usize = 6;

pub type States = [Vec<f32>; 2];

/// What one step of the decoder answers.
pub struct Step {
    /// Log-probability of each vocabulary entry.
    pub scores: Vec<f32>,
    pub duration: usize,
    pub states: States,
}

/// A token of the first reading.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Emitted {
    pub token: usize,
    pub frame: usize,
    /// In frames, as the model predicted it.
    pub duration: usize,
}

/// Where the first reading was just before it started a word.
pub struct WordStart {
    /// The word's first token.
    pub index: usize,
    pub frame: usize,
    pub previous: usize,
    pub states: States,
}

/// The first reading: its tokens, the log-probability of every step it took
/// (blanks too) with its frame, and its word starts.
#[derive(Default)]
pub struct Reading {
    pub tokens: Vec<Emitted>,
    pub path: Vec<(usize, f32)>,
    pub starts: Vec<WordStart>,
}

impl Reading {
    fn score(&self, from: usize, to: usize) -> f32 {
        let steps = self.path.iter();
        steps
            .filter(|(frame, _)| (from..to).contains(frame))
            .map(|(_, score)| score)
            .sum()
    }
}

/// Every way to spell « émoji <name> » with the vocabulary's pieces.
#[derive(Default)]
pub struct Spellings {
    /// What is written so far -> the pieces that may follow, and what is
    /// written then.
    next: HashMap<String, Vec<(usize, String)>>,
    whole: BTreeSet<String>,
    /// The folded pieces, to read the first reading's words.
    folded: Vec<String>,
    blank: usize,
}

/// Lower case without accents; spaces and apostrophes stay.
fn folded(piece: &str) -> String {
    piece
        .chars()
        .map(|c| match c {
            ' ' | '\'' => c.to_string(),
            _ => crate::clean::fold(&c.to_string()),
        })
        .collect()
}

impl Spellings {
    pub fn new(vocabulary: &[String], blank: usize) -> Self {
        let whole: BTreeSet<String> = crate::clean::EMOJIS
            .iter()
            .flat_map(|(_, names)| *names)
            .map(|name| folded(&format!(" émoji {}", name.replace('’', "'"))))
            .collect();
        let pieces: Vec<String> = vocabulary.iter().map(|piece| folded(piece)).collect();
        let is_spellable = |piece: &str| {
            let has_only = |c: char| c.is_alphabetic() || c == ' ' || c == '\'';
            !piece.trim().is_empty() && piece.chars().all(has_only)
        };
        // A piece that lost a character in folding (« . », « <unk> ») is not
        // a spelling of what is left.
        let usable: Vec<(usize, &String)> = (0..vocabulary.len())
            .filter(|&token| token != blank && is_spellable(&vocabulary[token]))
            .map(|token| (token, &pieces[token]))
            .filter(|(_, piece)| whole.iter().any(|name| name.contains(piece.as_str())))
            .collect();
        let mut next: HashMap<String, Vec<(usize, String)>> = HashMap::new();
        let mut to_do = vec![String::new()];
        while let Some(written) = to_do.pop() {
            if next.contains_key(&written) {
                continue;
            }
            let follow: Vec<(usize, String)> = usable
                .iter()
                .map(|(token, piece)| (*token, format!("{written}{piece}")))
                .filter(|(_, longer)| whole.iter().any(|name| name.starts_with(longer.as_str())))
                .collect();
            to_do.extend(follow.iter().map(|(_, longer)| longer.clone()));
            next.insert(written, follow);
        }
        Spellings {
            next,
            whole,
            folded: pieces,
            blank,
        }
    }

    /// Every mishearing of « émoji » keeps its « m » near the start of the
    /// word (« et moi », « mogi », « un mauvais »): the other words, nine in
    /// ten, cost nothing.
    fn may_be_a_call(&self, tokens: &[Emitted]) -> bool {
        let letters = tokens
            .iter()
            .take(6)
            .flat_map(|emitted| self.folded[emitted.token].chars())
            .filter(|c| c.is_alphabetic());
        letters.take(5).any(|c| c == 'm')
    }

    /// Whether the first reading has no word under way at `frame`.
    fn is_between_words(&self, tokens: &[Emitted], frame: usize) -> bool {
        let next = tokens.iter().find(|emitted| emitted.frame >= frame);
        next.is_none_or(|emitted| {
            let piece = &self.folded[emitted.token];
            !piece.starts_with(|c: char| c.is_alphanumeric() || c == '\'')
        })
    }
}

/// A reading under way, allowed only what spells an emoji.
#[derive(Clone)]
struct Attempt {
    frame: usize,
    states: States,
    previous: usize,
    written: String,
    tokens: Vec<Emitted>,
    score: f32,
    pieces_here: usize,
}

/// An emoji read over `from..to` (frames), `gain` more likely than the first
/// reading (negative: less).
struct Found {
    from: usize,
    to: usize,
    tokens: Vec<Emitted>,
    gain: f32,
}

/// The reading's tokens, with « émoji <name> » where the sound says so.
/// `step` runs the decoder: previous token, frame, states.
pub fn with_emojis(
    reading: Reading,
    frames: usize,
    spellings: &Spellings,
    mut step: impl FnMut(usize, usize, &States) -> Result<Step, Error>,
) -> Result<Vec<Emitted>, Error> {
    let mut found: Vec<Found> = Vec::new();
    for start in &reading.starts {
        if spellings.may_be_a_call(&reading.tokens[start.index..]) {
            found.extend(emoji_from(start, &reading, frames, spellings, &mut step)?);
        }
    }
    // « Et mogi soleil » may be read from « et » and from « mogi »: the
    // likeliest wins.
    found.sort_by(|a, b| b.gain.total_cmp(&a.gain));
    let mut kept: Vec<Found> = Vec::new();
    for one in found {
        if kept.iter().all(|k| one.to <= k.from || k.to <= one.from) {
            kept.push(one);
        }
    }
    let mut tokens = reading.tokens;
    for one in kept {
        tokens.retain(|emitted| !(one.from..one.to).contains(&emitted.frame));
        let at = tokens.partition_point(|emitted| emitted.frame < one.from);
        tokens.splice(at..at, one.tokens);
    }
    Ok(tokens)
}

/// The likeliest « émoji <name> » said from `start`, when it is likely enough.
fn emoji_from(
    start: &WordStart,
    reading: &Reading,
    frames: usize,
    spellings: &Spellings,
    step: &mut impl FnMut(usize, usize, &States) -> Result<Step, Error>,
) -> Result<Option<Found>, Error> {
    let mut best: Option<Found> = None;
    let mut attempts = vec![Attempt {
        frame: start.frame,
        states: start.states.clone(),
        previous: start.previous,
        written: String::new(),
        tokens: Vec::new(),
        score: 0.0,
        pieces_here: 0,
    }];
    let last = frames.min(start.frame + LONGEST);
    for frame in start.frame..=last {
        let so_far = reading.score(start.frame, frame);
        let can_end = frame == frames || spellings.is_between_words(&reading.tokens, frame);
        loop {
            let (mut here, later): (Vec<Attempt>, Vec<Attempt>) = attempts
                .into_iter()
                .partition(|attempt| attempt.frame <= frame);
            attempts = later;
            if here.is_empty() {
                break;
            }
            here.sort_by(|a, b| b.score.total_cmp(&a.score));
            here.truncate(BEAM);
            for attempt in here {
                let gain = attempt.score - so_far;
                if gain < -HOPELESS {
                    continue;
                }
                let is_new = attempt.pieces_here == 0;
                if is_new && can_end && spellings.whole.contains(&attempt.written) {
                    let is_better = best.as_ref().is_none_or(|b| gain > b.gain);
                    if gain >= -MARGIN && is_better {
                        best = Some(Found {
                            from: start.frame,
                            to: frame,
                            tokens: attempt.tokens.clone(),
                            gain,
                        });
                    }
                }
                if frame < last {
                    attempts.extend(followed(&attempt, frame, spellings, step)?);
                }
            }
        }
    }
    Ok(best)
}

/// `attempt` one step further: silence, or one of the likeliest pieces.
fn followed(
    attempt: &Attempt,
    frame: usize,
    spellings: &Spellings,
    step: &mut impl FnMut(usize, usize, &States) -> Result<Step, Error>,
) -> Result<Vec<Attempt>, Error> {
    let said = step(attempt.previous, frame, &attempt.states)?;
    let mut pieces: Vec<&(usize, String)> = spellings.next[&attempt.written].iter().collect();
    pieces.sort_by(|a, b| said.scores[b.0].total_cmp(&said.scores[a.0]));
    pieces.truncate(if attempt.pieces_here < PIECES_PER_FRAME {
        PIECES
    } else {
        0
    });
    let mut next: Vec<Attempt> = Vec::new();
    for (token, written) in pieces {
        let mut tokens = attempt.tokens.clone();
        tokens.push(Emitted {
            token: *token,
            frame,
            duration: said.duration,
        });
        next.push(Attempt {
            frame: frame + said.duration,
            states: said.states.clone(),
            previous: *token,
            written: written.clone(),
            tokens,
            score: attempt.score + said.scores[*token],
            pieces_here: if said.duration == 0 {
                attempt.pieces_here + 1
            } else {
                0
            },
        });
    }
    next.push(Attempt {
        frame: frame + said.duration.max(1),
        score: attempt.score + said.scores[spellings.blank],
        pieces_here: 0,
        ..attempt.clone()
    });
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PIECES_SAID: [&str; 9] = [
        " et", " mon", " émoji", " so", "leil", ".", " cœur", " brisé", "<blk>",
    ];
    const BLANK: usize = 8;

    fn vocabulary() -> Vec<String> {
        PIECES_SAID.map(str::to_string).to_vec()
    }

    fn emitted(token: usize, frame: usize) -> Emitted {
        Emitted {
            token,
            frame,
            duration: 1,
        }
    }

    fn no_states() -> States {
        [Vec::new(), Vec::new()]
    }

    /// A first reading of one token per frame, `None` for a blank, each step
    /// a certainty.
    fn reading(said: &[Option<usize>]) -> Reading {
        let mut reading = Reading::default();
        for (frame, token) in said.iter().enumerate() {
            reading.path.push((frame, 0.0));
            let Some(token) = *token else { continue };
            if PIECES_SAID[token].starts_with(' ') {
                reading.starts.push(WordStart {
                    index: reading.tokens.len(),
                    frame,
                    previous: BLANK,
                    states: no_states(),
                });
            }
            reading.tokens.push(emitted(token, frame));
        }
        reading
    }

    /// The tokens when, at each frame, the sound gives `sound[frame]` (a token
    /// and its log-probability) and next to nothing to the others.
    fn looked(said: &[Option<usize>], sound: &[(usize, f32)]) -> (String, usize) {
        let spellings = Spellings::new(&vocabulary(), BLANK);
        let mut steps = 0;
        let tokens = with_emojis(reading(said), said.len(), &spellings, |_, frame, _| {
            steps += 1;
            let mut scores = vec![-30.0; PIECES_SAID.len()];
            let (token, score) = sound[frame];
            scores[token] = score;
            Ok(Step {
                scores,
                duration: 1,
                states: no_states(),
            })
        });
        let text = tokens
            .unwrap()
            .iter()
            .map(|e| PIECES_SAID[e.token])
            .collect();
        (text, steps)
    }

    #[test]
    fn a_near_tie_in_the_sound_writes_the_emoji() {
        // « et mon soleil. » heard, « émoji soleil » nearly as likely.
        let said = [Some(0), Some(1), Some(3), Some(4), Some(5)];
        let sound = |cost| [(2, cost), (BLANK, 0.0), (3, 0.0), (4, 0.0), (BLANK, 0.0)];
        assert_eq!(looked(&said, &sound(-3.0)).0, " émoji soleil.");
        // Clearly less likely: what was heard stays, word for word.
        assert_eq!(looked(&said, &sound(-MARGIN - 1.0)).0, " et mon soleil.");
    }

    #[test]
    fn the_words_around_it_stay() {
        let said = [Some(6), Some(1), Some(3), Some(4), Some(0), Some(6)];
        let sound = [(6, 0.0), (2, -1.0), (3, 0.0), (4, 0.0), (0, 0.0), (6, 0.0)];
        assert_eq!(looked(&said, &sound).0, " cœur émoji soleil et cœur");
    }

    #[test]
    fn an_emoji_never_ends_inside_a_word() {
        // The name would end where the first reading still has « leil ».
        let said = [Some(1), Some(3), Some(4)];
        let sound = [(2, 0.0), (6, 0.0), (0, 0.0)];
        assert_eq!(looked(&said, &sound).0, " mon soleil");
    }

    #[test]
    fn a_word_that_sounds_nothing_like_it_costs_no_step() {
        let sound = [(2, 0.0), (6, 0.0)];
        assert_eq!(looked(&[Some(3), Some(4)], &sound), (" soleil".into(), 0));
    }

    #[test]
    fn a_decoder_error_is_reported() {
        let spellings = Spellings::new(&vocabulary(), BLANK);
        let failed = with_emojis(reading(&[Some(1)]), 1, &spellings, |_, _, _| {
            Err(Error::Inference("no".into()))
        });
        assert!(failed.is_err());
    }
}
