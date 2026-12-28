//! Cleaning of dictated French: hesitations, repeated words, corrections made
//! in the same breath, and emojis said aloud. Rules only: no language model,
//! nothing rewritten, and whatever is in doubt stays as the engine wrote it.
//!
//! - **Hesitations** go, with the punctuation the engine put around them:
//!   « Euh, je voulais, hum, te dire » → « Je voulais te dire ».
//! - **A short word said twice or more** (« je je », « les les les ») is kept
//!   once. Doublings French means (« nous nous », « très très ») are not in the
//!   list, or are told apart by the words around (see [`is_meant_twice`]).
//! - **A loop** (two words or more, three times in a row or more: « la ville
//!   de la ville de la ville ») is kept once, see [`a_loop`]; one word is left to the
//!   rule above, and « non non non » stays.
//! - **A correction** between two days, months, hours or numbers keeps the
//!   second: « mardi, non, mercredi » → « mercredi ».
//! - **« smiley » or « émoji »** followed by a name of [`EMOJIS`] becomes the
//!   emoji, also as Parakeet mishears it (« Et Mogi soleil », « Mojisoleil »,
//!   see [`call_at`]).
//!
//! No language is passed in. « euh » is no English word; every other rule
//! but the loop needs a French word that English does not have, or a French
//! marker between two French values, so English goes through untouched.
//!
//! Runs before [`crate::itn`], on what the engine wrote: a correction may mix
//! « douze » and « 13 », and both read as numbers here.
//!
//! The rolling dictation types text it can never take back. The text goes
//! through [`stages`] in order, each reading its words left to right and never
//! touching what it already gave out. A step that needed to look past the last
//! word known waits, with all that follows, until more is said: so what
//! [`stable`] gives for a text is always the start of what it gives once the
//! text goes on. A punctuation mark is read apart from its word, so a word is
//! typed at once and only its comma waits.

use std::cell::Cell;

use crate::itn;

/// Emojis that can be said after « smiley » or « émoji », and their names. The
/// first name is the one the user docs list. Names are compared without case,
/// accents, hyphens or apostrophes. The last ones of some rows are what
/// Parakeet wrote for the first name (« fusé », « gato »).
pub const EMOJIS: &[(&str, &[&str])] = &[
    ("😉", &["clin d'œil"]),
    ("🙂", &["sourire", "qui sourit", "souriant"]),
    ("😄", &["grand sourire", "content", "heureux"]),
    ("😏", &["sourire en coin"]),
    (
        "😂",
        &[
            "mort de rire",
            "qui pleure de rire",
            "pleure de rire",
            "qui rit",
        ],
    ),
    ("😢", &["triste", "trist", "tris"]),
    ("😭", &["qui pleure", "en pleurs", "ki pleure"]),
    ("😡", &["en colère", "fâché"]),
    ("😍", &["amoureux", "yeux en cœur"]),
    ("😘", &["bisou", "bisous"]),
    ("😎", &["lunettes de soleil", "lunette de soleil"]),
    ("🤔", &["qui réfléchit", "pensif"]),
    ("😮", &["surpris", "étonné"]),
    ("❤️", &["cœur", "cœur rouge", "kœur", "ker"]),
    ("💔", &["cœur brisé", "kœur brisé"]),
    (
        "👍",
        &["pouce", "pouce en l'air", "pouce levé", "pousse en l'air"],
    ),
    ("👎", &["pouce en bas", "pouce vers le bas"]),
    ("👏", &["applaudissements", "applaudissement"]),
    ("🙏", &["prière", "mains jointes"]),
    ("💪", &["muscle", "biceps"]),
    ("🔥", &["feu", "flamme"]),
    ("🎉", &["fête", "confettis", "fett"]),
    ("🚀", &["fusée", "fusé", "fuzée", "fuzé", "fuset"]),
    ("⭐", &["étoile"]),
    ("☀️", &["soleil"]),
    ("🎂", &["gâteau", "gâteau d'anniversaire", "gato"]),
    ("✅", &["validé", "coche", "validée"]),
    ("❌", &["croix", "croix rouge"]),
    ("👀", &["yeux"]),
    ("☕", &["café"]),
];

/// « smiley » and « émoji » as Parakeet spells them (folded, see [`fold`]).
/// The plural too (« Emojis soleil »): « des émojis » has its determiner.
const EMOJI_CALLS: &[&str] = &[
    "smiley", "smaili", "emoji", "emojis", "emojie", "emodji", "emogi",
];

/// What is left of « émoji » when Parakeet takes its start for « et » or drops
/// it. No French word is written so.
const BROKEN_CALLS: &[&str] = &["moji", "mojis", "mojie", "mogi", "mogis", "mogie", "moj"];

/// Names no sentence says right after « et moi j'ai », which is how Parakeet
/// often hears « émoji »; [`call_at`] also wants the clause to end on them.
/// Left out for that: « et moi j'ai validé », « surpris », « café », « soleil »…
const NEVER_AFTER_J_AI: &[&str] = &[
    "clin d'œil",
    "sourire",
    "grand sourire",
    "sourire en coin",
    "mort de rire",
    "triste",
    "en colère",
    "amoureux",
    "bisou",
    "bisous",
    "cœur",
    "cœur brisé",
    "pouce",
    "pouce en l'air",
    "pouce levé",
    "pouce en bas",
    "applaudissement",
    "applaudissements",
    "étoile",
    "fusée",
];

/// Before « smiley » or « émoji », these make it a thing talked about (« mets
/// un émoji cœur »), not one to write.
const DETERMINERS: &[&str] = &[
    "un",
    "une",
    "le",
    "la",
    "les",
    "des",
    "du",
    "de",
    "ce",
    "cet",
    "cette",
    "ces",
    "mon",
    "ma",
    "mes",
    "ton",
    "ta",
    "tes",
    "son",
    "sa",
    "ses",
    "notre",
    "votre",
    "leur",
    "leurs",
    "quel",
    "quelle",
    "chaque",
    "aucun",
    "deux",
    "trois",
    "autre",
    "petit",
    "gros",
    "plusieurs",
    "quelques",
    "nos",
    "vos",
    "the",
    "a",
    "an",
];

/// After an emoji's name, these go on with it (« cœur bleu », « feu
/// d'artifice »): another emoji than ours, so the words stay.
const NAME_GOES_ON: &[&str] = &[
    "rouge", "bleu", "bleue", "vert", "verte", "jaune", "noir", "noire", "blanc", "blanche",
    "violet", "orange", "rose", "gris", "marron", "brisé", "levant", "couchant", "filante", "de",
    "du", "des", "en", "qui", "avec", "sans", "fermé", "fermés",
];

/// French words that neither English nor the other languages Parakeet writes
/// use as such (« que », « les » or « mais » are also Portuguese or Spanish):
/// one of them near a doubtful word says the sentence is French.
const FRENCH_WORDS: &[&str] = &[
    "je", "nous", "vous", "elle", "ils", "elles", "est", "sont", "suis", "c'est", "était", "être",
    "avoir", "avez", "avons", "fait", "faire", "une", "du", "et", "au", "aux", "cette", "qui",
    "quoi", "pas", "avec", "dans", "sur", "donc", "où", "ça", "très", "bien", "oui", "voilà",
    "alors", "aussi", "après", "faut", "peut", "veut", "veux", "vais", "voit", "voir", "voulais",
    "demain", "d'accord", "bonjour", "merci", "euh",
];

/// Words a hesitation repeats and a French sentence does not. Left out because
/// said twice on purpose, or in two roles: nous, vous, elle, lui, très, si,
/// non, en (« en en parlant »), avec (« faire avec avec ça »), sur (« je suis
/// sur sur ce point »), ton, son, est, a, qui.
const REPEATED: &[&str] = &[
    "je", "tu", "il", "ils", "on", "le", "la", "les", "un", "une", "de", "du", "des", "ce", "ces",
    "ne", "me", "te", "se", "que", "et", "à", "au", "aux", "dans", "pour", "mon", "ma", "sa",
    "mes", "ses", "c'est", "j'ai",
];

/// Those of [`REPEATED`] no other language says twice in a row: the doubling
/// itself is French, no other word has to prove it. The others are doubled
/// elsewhere (« o que que é », « se se vuoi », « on on my way »).
const FRENCH_WHEN_REPEATED: &[&str] = &[
    "il", "ils", "le", "les", "un", "une", "des", "ce", "ces", "à", "aux", "dans", "pour", "mon",
    "mes", "ses", "c'est", "j'ai",
];

/// French enough next to a repeated word, on top of [`FRENCH_WORDS`]. Not for
/// « hum », which these do not tell from the English or German word.
const FRENCH_NEAR_REPEATED: &[&str] = &[
    "pour", "des", "chez", "ces", "ses", "leur", "leurs", "quand", "parce", "attends", "vas-y",
    "peux", "dois", "t'as", "t'es", "n'est", "n'a", "n'ai", "l'ai", "d'un", "d'une",
];

/// Before « un un », these leave no room for « un » to be a pronoun or a
/// number (« il y en a un un peu plus grand », « le numéro un un jour »).
const BEFORE_AN_ARTICLE: &[&str] = &[
    "c'est", "est", "dans", "pour", "avec", "sur", "par", "sans", "chez", "j'ai", "ai", "fait",
    "faut", "veux", "voudrais",
];
/// Before « le le », these leave no room for « le » to be a pronoun.
const NO_PRONOUN_AFTER: &[&str] = &[
    "c'est", "est", "dans", "pour", "avec", "sur", "par", "sans", "chez", "à", "de", "et", "que",
    "avant", "après", "vers", "dès",
];
/// After « le le », these may start their own group: « fais le le plus vite
/// possible », « dis le le matin », « mets les les uns sur les autres ».
const STARTS_A_GROUP: &[&str] = &[
    "plus",
    "moins",
    "mieux",
    "matin",
    "soir",
    "midi",
    "lendemain",
    "jour",
    "jours",
    "semaine",
    "mois",
    "week-end",
    "premier",
    "première",
    "prochaine",
    "dernière",
    "uns",
    "unes",
];
/// Someone is « pour »: « je suis pour pour une fois ».
const IS_FOR: &[&str] = &[
    "suis", "es", "est", "sommes", "êtes", "sont", "était", "étais", "vote", "votes", "voté",
    "voter", "le", "plutôt",
];

/// Those no clause ends on: repeated across a comma, it is still a hesitation
/// (« je, je voulais »). Not « que » : « si bien que, que se passe-t-il ? ».
const REPEATED_ACROSS_COMMA: &[&str] = &["je", "de", "du", "des", "ne", "et", "à", "au"];

/// Articles that cannot end a sentence: in « enlève les euh. » the hesitation
/// is the word talked about.
const ARTICLES: &[&str] = &[
    "un", "le", "les", "des", "ce", "ces", "mes", "tes", "ses", "vos",
];

const DAYS: &[&str] = &[
    "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche",
];
const MONTHS: &[&str] = &[
    "janvier",
    "février",
    "mars",
    "avril",
    "mai",
    "juin",
    "juillet",
    "août",
    "septembre",
    "octobre",
    "novembre",
    "décembre",
];

/// Said again with the corrected value: « en mars, pardon, en avril ».
const REPEATED_WITH_VALUE: &[&str] = &[
    "le", "en", "à", "de", "du", "au", "vers", "pour", "dès", "ce", "avant", "après",
];

/// Before the first value, in its clause: « pas mardi, non, mercredi » already
/// says no to mardi, and dropping it would turn the sentence round.
const NEGATIONS: &[&str] = &["pas", "ne", "ni", "jamais", "plus", "sauf", "sans", "aucun"];

/// After the second value, these start a sentence about it (« mardi, non,
/// mercredi je ne peux pas »): « non » was an answer, not a correction.
const STARTS_A_SENTENCE: &[&str] = &[
    "je", "tu", "il", "elle", "on", "nous", "vous", "ils", "elles", "ça", "ce", "c'est", "c'était",
    "ne", "pas", "est", "sera", "serait", "était", "sont", "va", "me", "convient", "marche", "non",
];
/// These hang what follows on the value instead: nothing after them counts.
const HANGS_ON_THE_VALUE: &[&str] = &[
    "si", "quand", "que", "comme", "pour", "avec", "chez", "car", "et", "ou", "parce", "dans",
    "mais", "puis", "à", "au", "en", "de", "sur", "donc", "avant", "après", "où",
];
/// How many words after the second value are read for the two lists above.
const WORDS_AFTER_VALUE: usize = 3;

/// Words read after a doubtful one to tell whether the sentence is French.
const FRENCH_WINDOW: usize = 4;

/// `text` cleaned. Text no rule applies to comes back byte for byte.
pub fn clean(text: &str) -> String {
    joined(&stages(text, true))
}

/// What can be typed for good of a dictation still going on.
pub struct Stable {
    /// The start of [`clean`] of the text, whatever is said next.
    pub text: String,
    /// Per word or mark of `text`: where it ends there, and in the original.
    ends: Vec<(usize, usize)>,
}

impl Stable {
    /// How much of the original the first `len` bytes of `text` account for.
    pub fn original_len(&self, len: usize) -> usize {
        self.ends
            .iter()
            .take_while(|(end, _)| *end <= len)
            .last()
            .map_or(0, |(_, original)| *original)
    }
}

/// [`clean`] of what is known so far, without what the next words may change.
pub fn stable(text: &str) -> Stable {
    let tokens = stages(text, false);
    let mut at = 0;
    let ends = tokens
        .iter()
        .map(|token| {
            at += token.before.len() + token.text.len();
            (at, token.end)
        })
        .collect();
    Stable {
        text: joined(&tokens),
        ends,
    }
}

fn stages(text: &str, is_whole: bool) -> Vec<Token> {
    [hesitation, repetition, a_loop, correction, emoji]
        .into_iter()
        .fold(tokens(text), |tokens, step| run(&tokens, is_whole, step))
}

/// A word with what is stuck before it (« (oui »), or the punctuation after one.
#[derive(Clone)]
struct Token {
    /// The whitespace before it.
    before: String,
    text: String,
    /// The word in lowercase with straight apostrophes; empty for punctuation
    /// and for a word with something stuck before it: no rule reads those.
    core: String,
    /// Where it ends in the original text.
    end: usize,
}

impl Token {
    fn is(&self, words: &[&str]) -> bool {
        words.contains(&self.core.as_str())
    }

    fn is_mark(&self) -> bool {
        !self.text.contains(char::is_alphanumeric)
    }

    /// A comma or an ellipsis: the pauses an engine writes inside a sentence.
    fn is_pause(&self) -> bool {
        matches!(self.text.as_str(), "," | "..." | "…")
    }

    fn ends_a_sentence(&self) -> bool {
        matches!(self.text.as_str(), "." | "?" | "!")
    }

    fn is_capitalized(&self) -> bool {
        self.text.starts_with(char::is_uppercase)
    }

    fn capitalized(mut self) -> Token {
        let mut chars = self.text.chars();
        if let Some(first) = chars.next() {
            self.text = first.to_uppercase().chain(chars).collect();
        }
        self
    }
}

fn joined(tokens: &[Token]) -> String {
    tokens
        .iter()
        .flat_map(|token| [token.before.as_str(), token.text.as_str()])
        .collect()
}

fn tokens(text: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut at = 0;
    while at < text.len() {
        let rest = &text[at..];
        let start = at
            + rest
                .find(|c: char| !c.is_whitespace())
                .unwrap_or(rest.len());
        let rest = &text[start..];
        let end = start + rest.find(char::is_whitespace).unwrap_or(rest.len());
        let written = &text[start..end];
        // « 10%, »: the sign belongs to the number.
        let word_end = written
            .char_indices()
            .rev()
            .find(|(_, c)| c.is_alphanumeric() || *c == '%')
            .map_or(0, |(i, c)| i + c.len_utf8());
        let (word, mark) = written.split_at(word_end);
        let mut before = text[at..start].to_string();
        if !word.is_empty() || mark.is_empty() {
            let is_plain = word.starts_with(char::is_alphanumeric);
            tokens.push(Token {
                before: std::mem::take(&mut before),
                text: word.to_string(),
                core: if is_plain {
                    word.to_lowercase().replace('\u{2019}', "'")
                } else {
                    String::new()
                },
                end: start + word_end,
            });
        }
        if !mark.is_empty() {
            tokens.push(Token {
                before,
                text: mark.to_string(),
                core: String::new(),
                end,
            });
        }
        at = end;
    }
    tokens
}

/// The words of a stage, as its steps read them: it keeps the highest index
/// looked at, past the end included.
struct Reader<'a> {
    tokens: &'a [Token],
    reach: Cell<usize>,
}

impl<'a> Reader<'a> {
    fn get(&self, k: usize) -> Option<&'a Token> {
        self.reach.set(self.reach.get().max(k));
        self.tokens.get(k)
    }

    fn is(&self, k: usize, words: &[&str]) -> bool {
        self.get(k).is_some_and(|token| token.is(words))
    }

    /// `k`, or what follows it when it is a pause.
    fn past_pause(&self, k: usize) -> usize {
        k + usize::from(self.get(k).is_some_and(Token::is_pause))
    }

    /// Whether a word around `at` is French and not English: any before it,
    /// or one of the next few.
    fn is_french(&self, at: usize) -> bool {
        self.is_french_with(at, &[])
    }

    /// [`Reader::is_french`], these words counting as French too.
    fn is_french_with(&self, at: usize, more: &[&str]) -> bool {
        let is_french = |token: &Token| {
            token.is(FRENCH_WORDS)
                || token.is(more)
                || token.core.starts_with("j'")
                || token.core.starts_with("qu'")
        };
        self.tokens[..at].iter().any(is_french)
            || (at..=at + FRENCH_WINDOW).any(|k| self.get(k).is_some_and(is_french))
    }
}

/// Reads the token at an index, adds to the output what it becomes, and says
/// which index to read next. It may read the output, never change it.
type Step = fn(&Reader, usize, &mut Vec<Token>) -> usize;

fn run(tokens: &[Token], is_whole: bool, step: Step) -> Vec<Token> {
    let reader = Reader {
        tokens,
        reach: Cell::new(0),
    };
    let mut out = Vec::with_capacity(tokens.len());
    let mut i = 0;
    while i < tokens.len() {
        reader.reach.set(i);
        let given = out.len();
        i = step(&reader, i, &mut out);
        if !is_whole && reader.reach.get() >= tokens.len() {
            out.truncate(given);
            break;
        }
    }
    out
}

fn keep(token: &Token, out: &mut Vec<Token>) {
    out.push(token.clone());
}

// --- hesitations -----------------------------------------------------------

/// Whether `word` is `letters`, each said one or more times (« euuuh »).
fn is_drawn_out(word: &str, letters: &str) -> bool {
    let mut said: Vec<char> = word.chars().collect();
    said.dedup();
    said.into_iter().eq(letters.chars())
}

fn is_hesitation(reader: &Reader, k: usize) -> bool {
    let Some(token) = reader.get(k) else {
        return false;
    };
    let is_euh = is_drawn_out(&token.core, "euh");
    let is_other = token.core.len() > 1
        && ["heu", "hum", "hm"]
            .iter()
            .any(|sound| is_drawn_out(&token.core, sound));
    if !is_euh && !is_other {
        return false;
    }
    let previous = k.checked_sub(1).map(|p| &reader.tokens[p]);
    let after_word = previous.is_some_and(|token| !token.is_mark());
    let next = reader.get(k + 1);
    let mark = next.filter(|token| token.is_mark());
    // « euh » in quotes or brackets is the word, not the sound.
    if mark.is_some_and(|m| !(m.is_pause() || m.ends_a_sentence())) {
        return false;
    }
    if previous.is_some_and(|token| token.is(ARTICLES))
        && mark.map_or(next.is_none(), Token::ends_a_sentence)
    {
        return false;
    }
    // « Hum ! », « Euh ? » on their own say something.
    if !after_word && mark.is_some_and(|m| matches!(m.text.as_str(), "!" | "?")) {
        return false;
    }
    if is_euh {
        return true;
    }
    // « the hum of », « das Heu », « 5 hm », « un HMM » : words elsewhere.
    let is_shout = token.text.chars().all(char::is_uppercase);
    !(after_word && token.is_capitalized())
        && !(is_shout && mark.is_none())
        && !previous.is_some_and(|token| token.core.ends_with(|c: char| c.is_ascii_digit()))
        && reader.is_french(k)
}

/// Drops a run of hesitations. The marks around it were written for the pause:
/// two commas go, a lone one before stays, and a sentence that ended there
/// still ends.
fn hesitation(reader: &Reader, i: usize, out: &mut Vec<Token>) -> usize {
    let token = &reader.tokens[i];
    let comma = (token.text == ",").then_some(token);
    let start = i + usize::from(comma.is_some());
    if !is_hesitation(reader, start) {
        keep(token, out);
        return i + 1;
    }
    let (mut next, mut pause, mut end) = (start, None, None);
    while is_hesitation(reader, next) {
        next += 1;
        if let Some(mark) = reader.get(next).filter(|token| token.is_mark()) {
            if mark.ends_a_sentence() {
                end = Some(mark);
            } else {
                pause = Some(mark);
            }
            next += 1;
        }
    }
    let opens_sentence = comma.is_none() && out.last().is_none_or(Token::is_mark);
    let follows = reader.get(next);
    if !opens_sentence {
        if let Some(mark) = end {
            keep(mark, out);
        } else if let (Some(comma), None, true) = (comma, pause, follows.is_some()) {
            keep(comma, out);
        }
    }
    if let Some(word) = follows {
        let mut word = word.clone();
        if out.is_empty() {
            word.before.clear();
        }
        let takes_capital = opens_sentence && reader.tokens[start].is_capitalized();
        out.push(if takes_capital || (end.is_some() && !opens_sentence) {
            word.capitalized()
        } else {
            word
        });
        next += 1;
    }
    next
}

// --- repeated words ----------------------------------------------------------

fn repetition(reader: &Reader, i: usize, out: &mut Vec<Token>) -> usize {
    let token = &reader.tokens[i];
    let Some(first) = out.last() else {
        keep(token, out);
        return i + 1;
    };
    let across = token.is_pause() && first.is(REPEATED_ACROSS_COMMA);
    let second = i + usize::from(across);
    let is_said_again = first.is(if across {
        REPEATED_ACROSS_COMMA
    } else {
        REPEATED
    }) && reader.get(second).is_some_and(|token| {
        // « de De Gaulle »: a name.
        token.core == first.core && !token.is_capitalized()
    });
    if is_said_again
        && !is_meant_twice(reader, second, out)
        && (first.is(FRENCH_WHEN_REPEATED) || reader.is_french_with(second, FRENCH_NEAR_REPEATED))
    {
        return second + 1;
    }
    keep(token, out);
    i + 1
}

/// A doubling French means, or may mean: « oh la la », « la la la »; « tout ce
/// que c'est c'est du vent »; « j'en ai vu une une fois »; « est ce ce soir ».
fn is_meant_twice(reader: &Reader, second: usize, out: &[Token]) -> bool {
    let before = out.len().checked_sub(2).map(|k| &out[k]);
    match reader.tokens[second].core.as_str() {
        "la" => {
            before.is_some_and(|token| token.is(&["oh", "ho", "ô", "ah", "ouh", "la", "tra"]))
                || reader
                    .get(second + 1)
                    .is_none_or(|next| next.is_mark() || next.is(&["la", "land", "lère"]))
                || is_pronoun_then_article(reader, second, before)
        }
        "le" | "les" => is_pronoun_then_article(reader, second, before),
        "un" | "une" => {
            let is_article = before.is_none_or(|token| {
                token.is_mark()
                    || token.is(BEFORE_AN_ARTICLE)
                    || (token.is(&["a"])
                        && out.len().checked_sub(3).is_some_and(|k| out[k].is(&["y"])))
            });
            let is_one_of_them = out
                .iter()
                .rev()
                .take_while(|token| !token.ends_a_sentence())
                .any(|token| token.core == "en" || token.core.ends_with("'en"));
            !is_article || is_one_of_them
        }
        "ce" => before.is_some_and(|token| token.is(&["est"])),
        "pour" => before.is_some_and(|token| token.is(IS_FOR)),
        "c'est" | "j'ai" => !before.is_none_or(|token| {
            token.is_mark() || token.is(&["et", "mais", "donc", "oui", "non", "alors"])
        }),
        _ => false,
    }
}

/// « fais le le plus vite possible »: engines often leave the hyphen out.
fn is_pronoun_then_article(reader: &Reader, second: usize, before: Option<&Token>) -> bool {
    before.is_some_and(|token| !token.is_mark() && !token.is(NO_PRONOUN_AFTER))
        && (reader
            .get(second + 1)
            .is_none_or(|next| next.is(STARTS_A_GROUP) || next.is(DAYS))
            // « rends le le 12 mars »
            || (reader.is(second, &["le"]) && value_at(reader, second + 1).is_some()))
}

// --- loops -------------------------------------------------------------------

/// The longest loop read, in words: « de la fin de la fin de la fin ».
const LONGEST_LOOP: usize = 12;

/// An engine stuck on a few words writes them again and again (« pour la
/// ville de la ville de la ville de la ville »). What comes three times in a
/// row, or more, of two words at least, is kept once, with the start of one
/// more time that stops short. One word is no loop: « non non non » is
/// speech, and « très très très » too.
///
/// Read at the start of the second time, so the first is typed at once; the
/// second waits, with what follows, until the text says whether it comes a
/// third time. A mark the first time was given with stays; the marks between
/// the times go, and so do those after the last when it left one.
fn a_loop(reader: &Reader, i: usize, out: &mut Vec<Token>) -> usize {
    let token = &reader.tokens[i];
    if token.is_mark() {
        keep(token, out);
        return i + 1;
    }
    // The words said so far, the last one first, without their marks.
    let said: Vec<&Token> = out
        .iter()
        .rev()
        .filter(|token| !token.is_mark())
        .take(LONGEST_LOOP)
        .collect();
    for length in 2..=said.len() {
        let once: Vec<&str> = said[..length]
            .iter()
            .rev()
            .map(|t| t.core.as_str())
            .collect();
        if once.contains(&"") || once.iter().all(|word| *word == once[0]) {
            continue;
        }
        // The next words, from `i`, as many as the loop says again.
        let mut next = i;
        let mut times = 0;
        let mut matched = 0;
        loop {
            while reader.get(next).is_some_and(Token::is_mark) {
                next += 1;
            }
            let Some(word) = reader.get(next) else { break };
            if word.core != once[matched] {
                break;
            }
            next += 1;
            matched += 1;
            if matched == length {
                (times, matched) = (times + 1, 0);
                if times == 2 {
                    break;
                }
            }
        }
        if times < 2 {
            continue;
        }
        // It goes on: the same words, and the start of one more time.
        while let Some(word) = reader.get(next) {
            if word.is_mark() {
                next += 1;
            } else if word.core == once[matched] {
                next += 1;
                matched = (matched + 1) % length;
            } else {
                break;
            }
        }
        // Marks after the last word read stay, as the engine wrote them, unless
        // the first time already left one: it was typed before the loop showed.
        if !out.last().is_some_and(Token::is_mark) {
            while next > i && reader.tokens[next - 1].is_mark() {
                next -= 1;
            }
        }
        return next;
    }
    keep(token, out);
    i + 1
}

// --- corrections -------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Day,
    Month,
    /// « 12 décembre ».
    Date,
    Hour,
    Percent,
    Number,
}

/// A day, a month, an hour or a number, up to `end`.
#[derive(Clone, Copy)]
struct Value {
    kind: Kind,
    end: usize,
}

fn value_at(reader: &Reader, i: usize) -> Option<Value> {
    let token = reader.get(i)?;
    let core = token.core.as_str();
    let value = |kind, end| Some(Value { kind, end });
    if token.is(DAYS) {
        return value(Kind::Day, i + 1);
    }
    if token.is(MONTHS) {
        return value(Kind::Month, i + 1);
    }
    if matches!(core, "midi" | "minuit") || is_clock(core) {
        return value(Kind::Hour, i + 1);
    }
    if core.strip_suffix('%').is_some_and(is_figure) {
        return value(Kind::Percent, i + 1);
    }
    let end = match core {
        // « une heure »; alone it is an article as often as a number.
        "un" | "une" if reader.is(i + 1, &["heure"]) => i + 1,
        _ => number_end(reader, i)?,
    };
    if reader.is(end, &["heure", "heures", "h"]) {
        return value(Kind::Hour, minutes_end(reader, end + 1));
    }
    if reader.is(end, &["pour"]) && reader.is(end + 1, &["cent"]) {
        return value(Kind::Percent, end + 2);
    }
    if reader.is(end, MONTHS) {
        return value(Kind::Date, end + 1);
    }
    // « un pull neuf »: alone, the adjective as often as the number.
    if core == "neuf" && end == i + 1 {
        return None;
    }
    value(Kind::Number, end)
}

/// « 14h », « 14h30 ».
fn is_clock(core: &str) -> bool {
    core.split_once('h').is_some_and(|(hours, minutes)| {
        let is_short = |part: &str| part.len() <= 2 && part.bytes().all(|b| b.is_ascii_digit());
        !hours.is_empty() && is_short(hours) && is_short(minutes)
    })
}

/// « 14 », « 3,5 ».
fn is_figure(core: &str) -> bool {
    core.starts_with(|c: char| c.is_ascii_digit())
        && core
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b',' | b'.'))
}

/// Where the number starting at `i` ends, read as [`itn`] reads it.
fn number_end(reader: &Reader, i: usize) -> Option<usize> {
    if is_figure(&reader.get(i)?.core) {
        return Some(i + 1);
    }
    let mut words: Vec<&str> = Vec::new();
    loop {
        // Punctuation, like the end, closes the number.
        let word = reader
            .get(i + words.len())
            .filter(|token| !token.core.is_empty());
        words.extend(word.map(|token| token.core.as_str()));
        let (count, looked_at) = itn::number_words(&words);
        if word.is_none() || looked_at < words.len() {
            return (count > 0).then_some(i + count);
        }
    }
}

/// Where « heures » and the minutes after it end; `at` when there are none.
fn minutes_end(reader: &Reader, at: usize) -> usize {
    if reader.is(at, &["et"]) && reader.is(at + 1, &["demie", "demi", "quart"]) {
        return at + 2;
    }
    number_end(reader, at).unwrap_or(at)
}

/// Where the corrected value starts, when `at` (just after a value) holds
/// « non », « pardon » or « je veux dire ». « non » needs its pause: « mardi,
/// non mercredi » also says « mardi, and not mercredi ».
fn after_marker(reader: &Reader, at: usize) -> Option<usize> {
    let start = reader.past_pause(at);
    let mut k = start;
    let mut is_paused = false;
    while reader.is(k, &["non"]) {
        k = reader.past_pause(k + 1);
        is_paused = reader.tokens[k - 1].is_pause();
    }
    if reader.is(k, &["pardon"]) {
        return Some(reader.past_pause(k + 1));
    }
    if k == start
        && reader.is(k, &["je"])
        && reader.is(k + 1, &["veux"])
        && reader.is(k + 2, &["dire"])
    {
        return Some(reader.past_pause(k + 3));
    }
    is_paused.then_some(k)
}

/// The first of the two values' tokens to drop, when `second` clearly corrects
/// `first`: both of a kind, or the first said short (« quatorze, non, quinze
/// heures »; « 12 mars, non, avril »).
fn dropped_from(
    first: Value,
    start: usize,
    second: Value,
    before: Option<&Token>,
) -> Option<usize> {
    match (first.kind, second.kind) {
        (a, b) if a == b => Some(start),
        (Kind::Date, Kind::Month) => Some(first.end - 1),
        (Kind::Number, Kind::Date | Kind::Percent) => Some(start),
        // « le 12, non, 14 heures »: a day of the month, then an hour.
        (Kind::Number, Kind::Hour) => {
            (!before.is_some_and(|token| token.is(&["le", "du", "au"]))).then_some(start)
        }
        _ => None,
    }
}

fn is_denied(out: &[Token]) -> bool {
    let is_no = |token: &Token| token.is(NEGATIONS) || token.core.starts_with("n'");
    let mut words = 0;
    for token in out.iter().rev() {
        if token.is_mark() {
            // « je ne peux pas, mardi »: the clause is the one before.
            if words > 1 || token.ends_a_sentence() {
                return false;
            }
        } else if is_no(token) {
            return true;
        } else {
            words += 1;
        }
    }
    false
}

/// Whether the words after the second value make a sentence of their own.
fn starts_a_sentence(reader: &Reader, at: usize) -> bool {
    for k in at..at + WORDS_AFTER_VALUE {
        match reader.get(k) {
            None => return false,
            Some(token) if token.is_mark() || token.is(HANGS_ON_THE_VALUE) => return false,
            Some(token)
                if token.is(STARTS_A_SENTENCE)
                    || ["j'", "n'", "m'"].iter().any(|e| token.core.starts_with(e)) =>
            {
                return true
            }
            Some(_) => {}
        }
    }
    false
}

/// A value and what corrects it.
struct Correction {
    /// The first token to drop.
    from: usize,
    /// Where the value that stands starts.
    second: usize,
    value: Value,
}

/// What corrects `first`, said at `start`; `before` is the text before it.
fn corrected(reader: &Reader, start: usize, first: Value, before: &[Token]) -> Option<Correction> {
    let mut second = after_marker(reader, first.end)?;
    if reader.is(second, REPEATED_WITH_VALUE) {
        if before.last()?.core != reader.tokens[second].core {
            return None;
        }
        second += 1;
    }
    let value = value_at(reader, second)?;
    let from = dropped_from(first, start, value, before.last())?;
    let is_clear = !is_denied(before) && !starts_a_sentence(reader, value.end);
    is_clear.then_some(Correction {
        from,
        second,
        value,
    })
}

fn correction(reader: &Reader, i: usize, out: &mut Vec<Token>) -> usize {
    let first = &reader.tokens[i];
    // « un, non, deux »: only a correction makes « un » a number.
    let is_un = first.is(&["un", "une"]);
    let un = is_un.then_some(Value {
        kind: Kind::Number,
        end: i + 1,
    });
    let Some(mut value) = value_at(reader, i).or(un) else {
        keep(first, out);
        return i + 1;
    };
    let mut start = i;
    out.extend_from_slice(&reader.tokens[i..value.end]);
    // « mardi, non, mercredi, non, jeudi »: the last one stands.
    loop {
        let head = out.len() - (value.end - start);
        let Some(next) = corrected(reader, start, value, &out[..head]) else {
            return value.end;
        };
        let at = head + (next.from - start);
        let dropped = out[at].clone();
        out.truncate(at);
        out.extend_from_slice(&reader.tokens[next.second..next.value.end]);
        out[at].before.clone_from(&dropped.before);
        if dropped.is_capitalized() {
            out[at] = out[at].clone().capitalized();
        }
        (start, value) = (next.second, next.value);
    }
}

// --- emojis ------------------------------------------------------------------

/// A name without case, accents, hyphens or apostrophes.
pub(crate) fn fold(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| {
            let plain = match c {
                'à' | 'â' => "a",
                'é' | 'è' | 'ê' | 'ë' => "e",
                'î' | 'ï' => "i",
                'ô' => "o",
                'û' | 'ù' => "u",
                'ç' => "c",
                'œ' => "oe",
                _ => return vec![c],
            };
            plain.chars().collect()
        })
        .collect()
}

/// How « émoji » was heard.
#[derive(Clone, Copy, PartialEq)]
enum Heard {
    /// As such, or as something no sentence says.
    Clearly,
    /// As words that also start a sentence.
    AsJAi,
}

/// The ways « émoji » may be read at `at`: where the name goes on, and the
/// start of the name when Parakeet stuck it to the call (« Mojisoleil »).
///
/// Everything but the word itself comes from what Parakeet wrote for macOS's
/// voices (`banc --emojis`): « Et Mogi », « Et me j », « Et moi j'ai ».
fn call_at(reader: &Reader, at: usize) -> Vec<(Heard, usize, String)> {
    let mut found = Vec::new();
    let mut add = |heard, next, stuck: &str| found.push((heard, next, stuck.to_string()));
    let Some(first) = reader.get(at) else {
        return found;
    };
    let word = fold(&first.core);
    for call in EMOJI_CALLS {
        if let Some(stuck) = word.strip_prefix(call) {
            // « Émoji, cœur »: the speaker looked for the name.
            let next = if stuck.is_empty() {
                reader.past_pause(at + 1)
            } else {
                at + 1
            };
            add(Heard::Clearly, next, stuck);
        }
    }
    // « Et mogi »: this « et » is the start of « émoji ».
    let has_et = first.is(&["et"]);
    let k = at + usize::from(has_et);
    let Some(token) = reader.get(k) else {
        return found;
    };
    let word = fold(&token.core);
    for call in BROKEN_CALLS {
        if let Some(stuck) = word.strip_prefix(call) {
            add(Heard::Clearly, k + 1, stuck);
        }
    }
    if has_et && matches!(word.as_str(), "mej" | "meg") {
        add(Heard::Clearly, k + 1, "");
    }
    if has_et && token.is(&["me", "mes"]) && reader.is(k + 1, &["j", "g"]) {
        add(Heard::Clearly, k + 2, "");
    }
    // « moi j'ai » without « et » only where a clause starts.
    let starts_a_clause = || at.checked_sub(1).is_none_or(|p| reader.tokens[p].is_mark());
    if token.is(&["moi"]) && (has_et || starts_a_clause()) {
        let next = reader.past_pause(k + 1);
        if reader.is(next, &["j'ai", "j'y"]) {
            add(Heard::AsJAi, next + 1, "");
        }
    }
    found
}

/// « Moglin d'œil », « Mogique l'œil »: the call and « clin » heard as one word.
fn wink_at(reader: &Reader, at: usize) -> Option<(&'static str, usize)> {
    let k = at + usize::from(reader.is(at, &["et"]));
    let word = fold(&reader.get(k)?.core);
    let word = word.strip_prefix('e').unwrap_or(&word);
    let is_call = word.starts_with("mog") || word.starts_with("moj");
    (is_call && reader.is(k + 1, &["d'œil", "l'œil", "d'oeil", "l'oeil"])).then_some(("😉", k + 2))
}

/// The emoji whose name goes on from `stuck` at `k`, and where it ends. The
/// longest name wins: « cœur brisé » over « cœur ». Reading stops at the
/// first word no name goes on with.
fn name_at(
    reader: &Reader,
    heard: Heard,
    mut k: usize,
    stuck: String,
) -> Option<(&'static str, usize)> {
    let mut said = stuck;
    let mut found = None;
    loop {
        let mut may_go_on = said.is_empty();
        for (emoji, names) in EMOJIS {
            for name in *names {
                if heard == Heard::AsJAi && !NEVER_AFTER_J_AI.contains(name) {
                    continue;
                }
                let name = fold(name);
                if name == said {
                    found = Some((*emoji, k));
                }
                may_go_on |= name.len() > said.len() && name.starts_with(&said);
            }
        }
        let next = reader
            .get(k)
            .filter(|token| may_go_on && !token.core.is_empty());
        let Some(word) = next else {
            return found;
        };
        said.push_str(&fold(&word.core));
        k += 1;
    }
}

/// Whether `word`, just after an emoji's name, makes it another one than ours.
fn goes_on(word: &Token) -> bool {
    word.is(NAME_GOES_ON) || word.core.starts_with("d'")
}

/// The emoji said at `at` (« smiley clin d'œil »), and where its name ends.
fn emoji_at(reader: &Reader, at: usize) -> Option<(&'static str, usize, Heard)> {
    let is_talked_about = at > 0 && reader.tokens[at - 1].is(DETERMINERS);
    if is_talked_about {
        return None;
    }
    let mut best = wink_at(reader, at).map(|(emoji, end)| (emoji, end, Heard::Clearly));
    for (heard, next, stuck) in call_at(reader, at) {
        let found = name_at(reader, heard, next, stuck).filter(|&(_, end)| {
            heard == Heard::Clearly || reader.get(end).is_none_or(Token::is_mark)
        });
        if let Some((emoji, end)) = found {
            if best.is_none_or(|(_, longest, _)| end > longest) {
                best = Some((emoji, end, heard));
            }
        }
    }
    best.filter(|&(_, end, _)| !reader.get(end).is_some_and(goes_on))
}

/// An emoji said in a text: its words, from the first to the last one's end
/// (bytes, the punctuation after it left out).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SaidEmoji {
    pub emoji: &'static str,
    pub start: usize,
    pub end: usize,
    /// « émoji » was heard, not words that may also start a sentence.
    pub is_clear: bool,
}

/// The emojis said in `text`, first to last.
pub fn said_emojis(text: &str) -> Vec<SaidEmoji> {
    let tokens = tokens(text);
    let reader = Reader {
        tokens: &tokens,
        reach: Cell::new(0),
    };
    let mut found = Vec::new();
    let mut at = 0;
    while at < tokens.len() {
        let Some((emoji, end, heard)) = emoji_at(&reader, at) else {
            at += 1;
            continue;
        };
        found.push(SaidEmoji {
            emoji,
            start: tokens[at].end - tokens[at].text.len(),
            end: tokens[end - 1].end,
            is_clear: heard == Heard::Clearly,
        });
        at = end;
    }
    found
}

/// Whether `word`, heard just after an emoji's name, goes on with it (« cœur
/// *bleu* »).
pub fn goes_on_with_a_name(word: &str) -> bool {
    tokens(word).first().is_some_and(goes_on)
}

/// Whether `text` starts with an emoji of [`EMOJIS`].
pub fn starts_with_emoji(text: &str) -> bool {
    EMOJIS.iter().any(|(emoji, _)| text.starts_with(emoji))
}

/// Whether `text` ends with an emoji of [`EMOJIS`].
pub fn ends_with_emoji(text: &str) -> bool {
    EMOJIS.iter().any(|(emoji, _)| text.ends_with(emoji))
}

/// Writes the emoji, without the comma before it nor the period after it: the
/// engine punctuated words that are no longer there.
fn emoji(reader: &Reader, i: usize, out: &mut Vec<Token>) -> usize {
    let token = &reader.tokens[i];
    let at = i + usize::from(token.text == ",");
    let Some((emoji, end, _)) = emoji_at(reader, at) else {
        keep(token, out);
        return i + 1;
    };
    out.push(Token {
        before: reader.tokens[at].before.clone(),
        text: emoji.to_string(),
        core: String::new(),
        end: reader.tokens[end - 1].end,
    });
    end + usize::from(reader.get(end).is_some_and(|next| next.text == "."))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn both(text: &str) -> String {
        itn::normalize(&clean(text))
    }

    fn assert_cleaned(cases: &[(&str, &str)]) {
        for (said, written) in cases {
            assert_eq!(clean(said), *written, "{said}");
        }
    }

    fn assert_kept(texts: &[&str]) {
        for text in texts {
            assert_eq!(clean(text), *text);
        }
    }

    #[test]
    fn hesitations_go_with_their_punctuation() {
        assert_cleaned(&[
            (
                "Euh, je voulais, hum, te dire que je je passe demain.",
                "Je voulais te dire que je passe demain.",
            ),
            (
                "euh, je voulais, hum, te dire que je je passe demain",
                "je voulais te dire que je passe demain",
            ),
            // As Parakeet writes them.
            (
                "Euh, je voulais, Hum, te dire que je passe demain.",
                "Je voulais te dire que je passe demain.",
            ),
            (
                "Euh, je ne sais pas. Euh. Peut-être demain.",
                "Je ne sais pas. Peut-être demain.",
            ),
            ("Hum, je pense que oui.", "Je pense que oui."),
            ("HMM, je pense que oui.", "Je pense que oui."),
            ("C'est loin. Euh... ça ira.", "C'est loin. Ça ira."),
            ("je voulais euh te dire", "je voulais te dire"),
            ("je voulais euh... te dire", "je voulais te dire"),
            ("je ne sais pas, euh.", "je ne sais pas."),
            ("je ne sais pas euh", "je ne sais pas"),
            ("Tu viens euh ?", "Tu viens ?"),
            ("Euh, euh, hum, je viens.", "Je viens."),
            ("Euuuh je viens, heu, demain.", "Je viens demain."),
            // A lone comma before may be the sentence's own.
            ("des pommes, euh des poires", "des pommes, des poires"),
            ("« Euh, je viens. »", "« Je viens. »"),
            ("Euh.", ""),
        ]);
    }

    #[test]
    fn a_sound_that_is_a_word_stays() {
        assert_kept(&[
            "Il faut enlever les euh.",
            "Le mot « euh » reste.",
            "Hum ! Ça a l'air bon.",
            "Euh ? Je n'ai rien compris.",
            "The low hum, then silence.",
            "I hum a song",
            "Hmm, I see.",
            "Das Heu ist trocken.",
            "un HMM à trois états dans ce code",
            "à 5 hm de nous",
            "Um, I think uh we should go.",
            "Eh bien, mais eux aussi.",
        ]);
    }

    #[test]
    fn words_repeated_by_hesitation_are_said_once() {
        assert_cleaned(&[
            (
                "C'est le le problème de la semaine.",
                "C'est le problème de la semaine.",
            ),
            ("Il faut que tu tu viennes.", "Il faut que tu viennes."),
            ("Je je je viens.", "Je viens."),
            ("Je, je voulais te voir.", "Je voulais te voir."),
            ("je euh je voulais", "je voulais"),
            ("dans la la semaine", "dans la semaine"),
            ("C'est c'est bon.", "C'est bon."),
            // No word around says the sentence is French: the doubling does.
            (
                "Attends vas-y pour les les les points que t'as approuvés montre les moi",
                "Attends vas-y pour les points que t'as approuvés montre les moi",
            ),
            ("regarde le le document", "regarde le document"),
            (
                "attends la la réunion commence",
                "attends la réunion commence",
            ),
            (
                "beaucoup de de monde chez Paul",
                "beaucoup de monde chez Paul",
            ),
            ("montre des des exemples", "montre des exemples"),
            ("Un un exemple simple", "Un exemple simple"),
            ("il y a un un problème", "il y a un problème"),
            ("c'est une une bonne idée", "c'est une bonne idée"),
            ("envoie ça à à Paul", "envoie ça à Paul"),
            ("Pour pour pour demain", "Pour demain"),
            ("il faut que que tu viennes", "il faut que tu viennes"),
            (
                "Le premier est le le premier jour",
                "Le premier est le premier jour",
            ),
        ]);
        assert_kept(&[
            "nous nous voyons",
            "si bien que, que se passe-t-il ?",
            "vous vous trompez",
            "c'est très très bien",
            "Elle, elle est venue.",
            "tout en en parlant",
            "Oh la la, c'est bien.",
            "la la la, dit-il avec joie",
            "tout ce que c'est c'est du vent",
            "les amis de De Gaulle",
            "le numéro un un jour",
            "ton ton est trop dur",
            "prends la, la voiture",
            "we should go go home",
            "o que que é",
            "Se se vuoi, vieni.",
            "I was rained on on my way home.",
            "montre les moi",
            "ceux qui les leur donnent",
            "il faut que ce que tu dis soit vrai",
            "En avez-vous un un peu plus petit ?",
            "J'en ai vu une une fois.",
            "Il y en a un un peu plus loin.",
            "Fais le le plus vite possible.",
            "Dis le le matin.",
            "Rends le le 12 mars.",
            "Rends le le douze mars.",
            "mets les les uns sur les autres",
            "Prends la la prochaine fois.",
            "Est ce ce soir ?",
            "Je suis pour pour une fois.",
            "Il faut faire avec avec ces outils.",
        ]);
    }

    #[test]
    fn a_clear_correction_keeps_the_second_value() {
        assert_cleaned(&[
            ("On se voit mardi, non, mercredi.", "On se voit mercredi."),
            (
                "On se voit mardi, pardon, mercredi matin.",
                "On se voit mercredi matin.",
            ),
            (
                "On se voit mardi, je veux dire mercredi.",
                "On se voit mercredi.",
            ),
            (
                "On se voit mardi, euh non, mercredi.",
                "On se voit mercredi.",
            ),
            ("Mardi, non, mercredi.", "Mercredi."),
            ("mardi, non, mercredi, non, jeudi", "jeudi"),
            (
                "La réunion est en mars, je veux dire en avril.",
                "La réunion est en avril.",
            ),
            (
                "On part en juin, non pardon, en juillet.",
                "On part en juillet.",
            ),
            ("Rendez-vous à 14h, non, 15h.", "Rendez-vous à 15h."),
            ("Rendez-vous à 14h30, pardon, 15h.", "Rendez-vous à 15h."),
            (
                "à quatorze heures trente, non, quinze heures",
                "à quinze heures",
            ),
            ("à quatorze, non, quinze heures", "à quinze heures"),
            ("Le douze, non, le 13 décembre.", "Le 13 décembre."),
            ("le 12 mars, non, avril", "le 12 avril"),
            ("un deux trois, non, quatre", "un deux quatre"),
            ("Il en faut un, non, deux.", "Il en faut deux."),
            (
                "On se voit mardi, non, mercredi si tu veux.",
                "On se voit mercredi si tu veux.",
            ),
        ]);
        assert_eq!(
            both("Il en faut trois, non, quatre pour demain."),
            "Il en faut 4 pour demain."
        );
        assert_eq!(both("Vingt et un, pardon, vingt-deux."), "22.");
        assert_eq!(both("dix pour cent, non, quinze pour cent"), "15 %");
        assert_eq!(both("10%, non, 15%."), "15 %.");
    }

    #[test]
    fn an_unclear_correction_stays_whole() {
        assert_kept(&[
            "il vient, non, je crois pas",
            "mardi, non, je ne peux pas",
            "Paul, non, Marie",
            "mardi, non, mercredi je ne peux pas",
            "Mardi, non, mercredi matin ça ira.",
            "On ne se voit pas mardi, non, mercredi.",
            "Je ne peux pas, mardi, non, mercredi.",
            "Pas mardi, non, mercredi.",
            // « and not mercredi », as much as a correction.
            "On se voit mardi, non mercredi.",
            "Le 12? Non, le 13 décembre.",
            "mardi, non ? mercredi",
            "mardi, non, 14h",
            "le 12, non, 14 heures",
            "en mars, non, le avril",
            "Tu viens mardi. Non, mercredi.",
            "mardi ou mercredi",
            "un pull neuf, non, deux",
            "deux, non, un autre",
            "On Tuesday, no, Wednesday.",
        ]);
    }

    #[test]
    fn an_emoji_said_by_name_is_written() {
        assert_cleaned(&[
            ("Smiley clin d'œil.", "😉"),
            ("Smiley clin d\u{2019}œil", "😉"),
            ("Merci beaucoup, Emoji Cœur.", "Merci beaucoup ❤️"),
            (
                "Merci beaucoup, Smiley Mort de rire, à demain.",
                "Merci beaucoup 😂, à demain.",
            ),
            (
                "Bravo émoji pouce en l'air et à demain",
                "Bravo 👍 et à demain",
            ),
            ("Bravo émoji pouce à demain", "Bravo 👍 à demain"),
            ("Émoji feu, émoji fête, émoji cœur brisé !", "🔥 🎉 💔 !"),
            ("Tu viens smiley sourire ?", "Tu viens 🙂 ?"),
            ("Merci Emoji Fusé. À demain.", "Merci 🚀 À demain."),
        ]);
        assert_kept(&[
            "J'ai mal au cœur.",
            "smiley licorne",
            "Smiley.",
            "mets un émoji cœur ici",
            "le smiley triste",
            "émoji cœur bleu",
            "émoji feu d'artifice",
            "émoji pouce en",
            "et moi j'ai soleil",
            "Thanks a lot, Emoji Heart, Smiley Wink.",
        ]);
    }

    #[test]
    fn emoji_is_read_through_the_ways_it_is_misheard() {
        assert_cleaned(&[
            ("Merci. Et Mogi soleil.", "Merci. ☀️"),
            ("Merci, mojisoleil.", "Merci ☀️"),
            ("Merci, émoji, soleil.", "Merci ☀️"),
            ("Bravo et me j fusée.", "Bravo 🚀"),
            ("Bravo. Et moi j'ai cœur brisé.", "Bravo. 💔"),
            ("Bravo. Moglin d'œil.", "Bravo. 😉"),
        ]);
        // Real sentences with the same words.
        assert_kept(&[
            "Il a relu et moi j'ai validé.",
            "Il a relu et moi j'ai validé le texte.",
            "Et moi j'y crois.",
            "Et moi, j'ai triste mine.",
            "C'est à lui et moi j'ai cœur à le dire.",
            "Et mon cœur bat.",
            "Et manger au soleil.",
            "Et moi j'ai café à dix heures.",
            "Il a pris un mauvais café.",
        ]);
    }

    #[test]
    fn every_emoji_answers_to_each_of_its_names_once() {
        let mut seen = std::collections::HashSet::new();
        for (emoji, names) in EMOJIS {
            for name in *names {
                assert_eq!(clean(&format!("smiley {name}")), *emoji, "{name}");
                assert!(seen.insert(fold(name)), "{name} is there twice");
            }
        }
    }

    #[test]
    fn the_user_docs_list_every_emoji() {
        let docs = include_str!("../../../docs/src/usage.html");
        for (emoji, names) in EMOJIS {
            assert!(docs.contains(&format!("{emoji} {}", names[0])), "{emoji}");
        }
    }

    /// A loop of the engine: the same few words, three times in a row or more.
    /// Replayed on a real voice cut mid-sentence (whispy#150), and a truncated
    /// form of the loop that the web trial once wrote (« je fus de la fin de la fin… »).
    #[test]
    fn a_loop_is_written_once() {
        assert_cleaned(&[
            (
                "Le principal centre d'intérêt pour la ville de la ville de la ville de la ville.",
                "Le principal centre d'intérêt pour la ville de.",
            ),
            (
                "je fus de la fin de la fin de la fin de la fin de la",
                "je fus de la fin",
            ),
            ("on y va on y va on y va on y va.", "on y va."),
            (
                "on y va, on y va, on y va, ça marche.",
                "on y va, ça marche.",
            ),
            ("c'est bon c'est bon c'est bon alors", "c'est bon alors"),
            (
                "avant la fin, la fin la fin la fin, après",
                "avant la fin, après",
            ),
            (
                "to the left to the left to the left of the table",
                "to the left of the table",
            ),
        ]);
        assert_kept(&[
            "Non, non, non, ce n'est pas ça.",
            "Non non non non non non.",
            "C'est très très très bien.",
            "Allez, allez, allez, on y va.",
            "Vas-y, vas-y, vas-y.",
            "Oui oui oui, j'arrive.",
            "Tout droit, tout droit, puis à gauche.",
            "On y va, on y va, ça commence.",
            "la ville de la ville",
            "la ville de la ville de la vi",
        ]);
    }

    #[test]
    fn a_loop_is_never_typed_twice_while_it_is_said() {
        for (heard, typed) in [
            ("pour la ville de", "pour la ville de"),
            ("pour la ville de la", "pour la ville de"),
            ("pour la ville de la ville", "pour la ville de"),
            ("pour la ville de la ville de", "pour la ville de"),
            (
                "pour la ville de la ville de la ville de",
                "pour la ville de",
            ),
            (
                "pour la ville de la ville de la ville de maman",
                "pour la ville de maman",
            ),
            (
                "pour la ville de la ville de maman",
                "pour la ville de la ville de maman",
            ),
        ] {
            assert_eq!(stable(heard).text, typed, "{heard}");
        }
    }

    #[test]
    fn english_and_plain_text_come_back_byte_for_byte() {
        assert_kept(&[
            "",
            "  deux  espaces\n et une ligne\u{a0}! ",
            "I will take six, no, seven of the the apples.",
            "Pardon me, on Monday the hum is loud.",
            "Bonjour (oui) « non » … et alors ?",
            "...",
        ]);
    }

    #[test]
    fn cleaning_twice_changes_nothing() {
        let once = clean("Euh, on on se voit mardi, non, mercredi, smiley clin d'œil.");
        assert_eq!(once, "On se voit mercredi 😉");
        assert_eq!(clean(&once), once);
    }

    #[test]
    fn only_what_may_still_change_waits() {
        for (heard, typed) in [
            ("je voulais te dire", "je voulais te dire"),
            ("on se voit demain,", "on se voit demain"),
            ("on se voit mardi", "on se voit"),
            ("on se voit mardi matin", "on se voit mardi matin"),
            ("on se voit mardi, non,", "on se voit"),
            ("merci smiley", "merci"),
            ("merci smiley clin", "merci"),
            ("merci smiley clin d'œil", "merci"),
            ("merci smiley clin d'œil à", "merci 😉 à"),
            ("je voulais euh", "je voulais"),
            ("je", "je"),
            ("pour les", "pour les"),
            ("pour les les les", "pour les"),
            ("pour les les les points", "pour les points"),
        ] {
            assert_eq!(stable(heard).text, typed, "{heard}");
        }
        let held = stable("euh je viens mardi");
        assert_eq!(held.text, "je viens");
        assert_eq!(held.original_len(2), "euh je".len());
        assert_eq!(held.original_len(held.text.len()), "euh je viens".len());
    }

    /// Whatever is said next, what was given stays: over every prefix of random
    /// sentences made of the words the rules look at. Fixed seed.
    #[test]
    fn what_is_stable_is_the_start_of_the_whole() {
        const VOCABULARY: &[&str] = &[
            "euh",
            "Euh,",
            "hum,",
            "Hum.",
            "heu",
            "je",
            "je,",
            "Je",
            "le",
            "la",
            "que",
            "les",
            "les",
            "un",
            "une",
            "pour",
            "ville",
            "va",
            "plus",
            "de",
            "mardi",
            "mardi,",
            "Mardi,",
            "mercredi",
            "mercredi.",
            "mars,",
            "avril",
            "non",
            "non,",
            "Non,",
            "pardon,",
            "veux",
            "dire",
            "pas",
            "en",
            "14h,",
            "15h",
            "heures",
            "trois",
            "trois,",
            "vingt",
            "et",
            "un",
            "un,",
            "12",
            "pour",
            "cent",
            "cent,",
            "10%,",
            "neuf",
            "six",
            "the",
            "I",
            "smiley",
            "émoji",
            "clin",
            "d'œil",
            "d'œil.",
            "cœur",
            "cœur,",
            "brisé",
            "pouce",
            "en",
            "l'air",
            "bien",
            "bien,",
            "bien...",
            "?",
            "«",
        ];
        let mut state: u64 = 0x5eed_0131;
        let mut next = |bound: usize| {
            state ^= state >> 12;
            state ^= state << 25;
            state ^= state >> 27;
            (state.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 33) as usize % bound
        };
        for _ in 0..20_000 {
            let words: Vec<&str> = (0..2 + next(9))
                .map(|_| VOCABULARY[next(VOCABULARY.len())])
                .collect();
            let whole = words.join(" ");
            let block = both(&whole);
            let mut shown = String::new();
            for count in 1..=words.len() {
                let heard = words[..count].join(" ");
                let cleaned = stable(&heard).text;
                let typed = itn::normalize(&cleaned[..itn::stable_prefix_len(&cleaned)]);
                assert!(
                    typed.starts_with(&shown),
                    "{heard:?}: {shown:?} then {typed:?}"
                );
                assert!(
                    block.starts_with(&typed),
                    "{whole:?}: {typed:?} then {block:?}"
                );
                shown = typed;
            }
        }
    }

    #[test]
    fn a_correction_with_neuf_heures_keeps_the_second_hour() {
        assert_cleaned(&[
            (
                "On se voit à huit heures, non, neuf heures.",
                "On se voit à neuf heures.",
            ),
            (
                "On se voit à neuf heures, non, dix heures.",
                "On se voit à dix heures.",
            ),
            (
                "On se voit à neuf heures trente, non, dix heures.",
                "On se voit à dix heures.",
            ),
        ]);
    }
}
