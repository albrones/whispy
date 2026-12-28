//! Joining the texts of pieces typed one after another (V1's `join_chunk`,
//! `core/text_cleaner.py`).
//!
//! Each piece is its own model call, which punctuates and capitalizes it as a
//! sentence. A piece cut by the length limit ends mid-sentence, and a bare
//! space would type it as two: « …des tickets. Des tickets qui… ». Typing is
//! append-only, so the decision is taken before each piece is typed: a piece
//! cut mid-speech keeps back its final period, and the next piece follows it
//! with « , » and a lowercase first letter.

/// Joins pieces in typing order. A piece without text is never passed in, so
/// it cannot change how the next one joins.
#[derive(Debug, Default)]
pub struct PieceJoiner {
    has_typed: bool,
    has_withheld_period: bool,
}

impl PieceJoiner {
    /// `text` (one piece's transcript) as it should be typed after the pieces
    /// before it. `is_cut_mid_speech`: the piece was cut by the length limit.
    pub fn next(&mut self, text: &str, is_cut_mid_speech: bool) -> String {
        let text = text.trim();
        let prefix_and_text = if !self.has_typed {
            text.to_string()
        } else if self.has_withheld_period {
            format!(", {}", lowercase_first(text))
        } else {
            format!(" {text}")
        };
        self.has_typed = true;
        let (joined, is_withheld) = if is_cut_mid_speech {
            withhold_period(&prefix_and_text)
        } else {
            (prefix_and_text, false)
        };
        self.has_withheld_period = is_withheld;
        joined
    }

    /// What closes the dictation when its last piece had no text: the period
    /// the piece before kept back, if any.
    pub fn end(&mut self) -> &'static str {
        if std::mem::take(&mut self.has_withheld_period) {
            "."
        } else {
            ""
        }
    }
}

/// Drops a lone trailing `.` (never `?`, `!` or an ellipsis: a wrongly kept
/// question mark is repairable by eye, a wrongly dropped one is not).
fn withhold_period(text: &str) -> (String, bool) {
    match text.strip_suffix('.') {
        Some(kept) if !kept.ends_with('.') => (kept.to_string(), true),
        _ => (text.to_string(), false),
    }
}

/// Lowers the first letter, unless the first word is an acronym (all its
/// letters uppercase, « I » and « À » included) or holds no letter, as V1 does.
// ponytail: V1 also keeps a word of the user's vocabulary capitalized; V2
// has no vocabulary, so a proper noun opening a piece is lowered (V1's
// documented ceiling too).
pub(crate) fn lowercase_first(text: &str) -> String {
    let first_word = text.split(' ').next().unwrap_or_default();
    let core = first_word.trim_matches(|c: char| !c.is_alphanumeric());
    let is_acronym = core.chars().any(char::is_uppercase) && !core.chars().any(char::is_lowercase);
    if core.is_empty() || is_acronym {
        return text.to_string();
    }
    lowercase_letter(text)
}

/// A word without case or punctuation, for comparing two hearings of it.
pub(crate) fn bare(word: &str) -> String {
    word.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// French words that open a sentence and never a name.
const OPENERS: &[&str] = &[
    "et", "mais", "donc", "car", "ni", "ou", "où", "puis", "ensuite", "alors", "après", "enfin",
    "je", "tu", "il", "elle", "on", "nous", "vous", "ils", "elles", "moi", "toi", "lui", "me",
    "te", "se", "y", "ça", "cela", "que", "qui", "quand", "comme", "si", "parce", "pendant",
    "avec", "dans", "pour", "sur", "sans", "chez", "par", "vers", "depuis", "en", "à", "là", "ici",
    "voilà", "eh", "bah", "est", "sont", "ne", "pas", "tout", "toute", "tous", "toutes",
];
/// The same, cut by an apostrophe: without it, « M. Dupont », « vitamine C ».
const ELIDED: &[&str] = &[
    "c", "j", "n", "s", "t", "m", "l", "d", "qu", "jusqu", "lorsqu", "puisqu",
];
/// The same, but for a name after them (« La Nef », « Notre Dame », « L'Oréal »).
const ARTICLES: &[&str] = &[
    "le", "la", "les", "un", "une", "des", "de", "du", "au", "aux", "ce", "cet", "cette", "ces",
    "mon", "ma", "mes", "ton", "ta", "tes", "son", "sa", "ses", "notre", "nos", "votre", "vos",
    "leur", "leurs",
];

/// `text`, that comes after `before` in the same dictation, without a capital
/// that has no sentence to open: each call of the engine writes its first word
/// as the start of a sentence, and the sentence may have begun in the call
/// before. Only a word that is no name loses it ([`OPENERS`], [`ELIDED`],
/// [`ARTICLES`]):
/// « gauche » + « Et à ce moment » is one sentence, « place » + « Grenette »
/// keeps its name.
// ponytail: any other word keeps its capital (« la rue » + « Traverse »), for
// nothing here tells it from a name.
pub(crate) fn lowercase_opener(before: &str, text: &str) -> String {
    let mut words = text.split_whitespace();
    let is_opened = words
        .next()
        .is_some_and(|word| is_opener(word, words.next()));
    if goes_on(before) && is_opened {
        lowercase_letter(text)
    } else {
        text.to_string()
    }
}

/// Whether what comes after `before` is in the middle of its sentence.
pub(crate) fn goes_on(before: &str) -> bool {
    !before.is_empty() && !before.ends_with(['.', '?', '!', '…', ':', '«', '»', '"'])
}

/// `text`, its first letter lowered.
pub(crate) fn lowercase_letter(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_lowercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// Whether `word`, `next` after it, opens a sentence with a capital that is
/// not a name's.
pub(crate) fn is_opener(word: &str, next: Option<&str>) -> bool {
    let (head, tail) = match word.split_once(['\'', '’', '-']) {
        Some((head, tail)) => (head, Some(tail)),
        None => (word.trim_end_matches(|c: char| !c.is_alphanumeric()), next),
    };
    let is_capitalized = |word: &str| word.starts_with(char::is_uppercase);
    if !is_capitalized(head) || head.chars().skip(1).any(char::is_uppercase) {
        return false;
    }
    let is_elided = word[head.len()..].starts_with(['\'', '’']);
    let is_joined = is_elided || word[head.len()..].starts_with('-');
    let has_name_after = tail.is_some_and(is_capitalized);
    let head = head.to_lowercase();
    let head = head.as_str();
    (OPENERS.contains(&head) && !(is_joined && has_name_after))
        || (ELIDED.contains(&head) && is_elided && !has_name_after)
        || (ARTICLES.contains(&head) && !has_name_after)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pauses_join_with_a_space_and_keep_the_punctuation() {
        let mut joiner = PieceJoiner::default();
        assert_eq!(joiner.next(" Bonjour. ", false), "Bonjour.");
        assert_eq!(joiner.next("Ça va ?", false), " Ça va ?");
        assert_eq!(joiner.end(), "");
    }

    #[test]
    fn a_cut_mid_sentence_rejoins_the_next_piece() {
        let mut joiner = PieceJoiner::default();
        assert_eq!(
            joiner.next("Il y a des tickets.", true),
            "Il y a des tickets"
        );
        assert_eq!(joiner.next("Qui se baladent.", false), ", qui se baladent.");
        // An acronym keeps its capitals; a ? is never withheld.
        assert_eq!(joiner.next("On pousse sur la.", true), " On pousse sur la");
        assert_eq!(joiner.next("API demain ?", true), ", API demain ?");
        assert_eq!(joiner.next("Ensuite.", false), " Ensuite.");
    }

    #[test]
    fn a_withheld_period_comes_back_at_the_end() {
        let mut joiner = PieceJoiner::default();
        assert_eq!(joiner.next("Une phrase coupée.", true), "Une phrase coupée");
        assert_eq!(joiner.end(), ".");
        assert_eq!(
            withhold_period("Attends..."),
            ("Attends...".to_string(), false)
        );
    }

    #[test]
    fn a_capital_with_no_sentence_to_open_goes_unless_it_may_be_a_name() {
        for (before, text, joined) in [
            ("tu tournes à gauche", "Et à ce moment", "et à ce moment"),
            ("il est tard,", "À demain", "à demain"),
            ("elle est là", "J'ai fini", "j'ai fini"),
            ("elle est là", "Est-ce que", "est-ce que"),
            ("je passe par", "L’arrêt de tram", "l’arrêt de tram"),
            ("il prend", "La grande rue", "la grande rue"),
            ("il a oublié", "Son téléphone", "son téléphone"),
            // Sentences.
            ("à gauche.", "Et à ce moment", "Et à ce moment"),
            ("à gauche ?", "Et après", "Et après"),
            ("attends...", "Et après", "Et après"),
            ("il a dit :", "Je viens", "Je viens"),
            ("", "Et après", "Et après"),
            // Names, acronyms, words that may be either.
            ("je vis", "Au Havre", "Au Havre"),
            ("je lis", "Le Monde", "Le Monde"),
            ("chez", "L'Oréal", "L'Oréal"),
            ("la place", "Notre-Dame", "Notre-Dame"),
            ("la place", "Victor Hugo", "Victor Hugo"),
            ("le musée", "D'Orsay", "D'Orsay"),
            ("la loi", "LES", "LES"),
            ("le plan", "A est prêt", "A est prêt"),
            ("rendez-vous avec", "M. Dupont", "M. Dupont"),
            ("la vitamine", "C le matin", "C le matin"),
            ("j'en ai parlé avec", "Ben hier", "Ben hier"),
            ("la rue", "Traverse la place", "Traverse la place"),
        ] {
            assert_eq!(lowercase_opener(before, text), joined, "{before} + {text}");
        }
    }
}
