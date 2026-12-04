//! The 24-word recovery phrase: how it is laid out for the user to copy down, and how a phrase typed or
//! pasted during "I lost all my devices" is checked *before* it is sent to the daemon, so the user gets
//! specific feedback (which word is not a recovery word, how many are missing) instead of one generic error.

use bip39::{Language, Mnemonic};

pub const WORDS: usize = 24;

/// What is wrong with (or right about) the text the user entered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PhraseState {
    Empty,
    /// Fewer than 24 words so far.
    NeedMore { have: usize },
    /// More than 24 words.
    TooMany { have: usize },
    /// These words (1-based positions) are not in the recovery word list.
    UnknownWords(Vec<usize>),
    /// 24 known words, but they are not a valid phrase (a word is wrong or two are swapped).
    BadChecksum,
    Valid,
}

/// Split free-form text into lowercase words. Accepts what people actually paste: spaces, newlines, commas,
/// and list numbering such as `1.` or `2)` in front of each word.
pub fn words(text: &str) -> Vec<String> {
    text.split(|c: char| c.is_whitespace() || c == ',' || c == ';')
        .map(|t| t.trim_matches(|c: char| !c.is_alphanumeric()))
        .filter(|t| !t.is_empty())
        // Drop pure numbering ("7", "7.", "(7)") but keep every real word.
        .filter(|t| !t.chars().all(|c| c.is_ascii_digit()))
        .map(|t| t.to_lowercase())
        .collect()
}

/// The phrase as the daemon wants it: lowercase words, single spaces.
pub fn normalize(text: &str) -> String {
    words(text).join(" ")
}

pub fn check(text: &str) -> PhraseState {
    let w = words(text);
    if w.is_empty() {
        return PhraseState::Empty;
    }
    let unknown: Vec<usize> = w.iter().enumerate().filter(|(_, x)| Language::English.find_word(x).is_none()).map(|(i, _)| i + 1).collect();
    if !unknown.is_empty() {
        return PhraseState::UnknownWords(unknown);
    }
    match w.len().cmp(&WORDS) {
        std::cmp::Ordering::Less => PhraseState::NeedMore { have: w.len() },
        std::cmp::Ordering::Greater => PhraseState::TooMany { have: w.len() },
        std::cmp::Ordering::Equal => match Mnemonic::parse_in_normalized(Language::English, &w.join(" ")) {
            Ok(_) => PhraseState::Valid,
            Err(_) => PhraseState::BadChecksum,
        },
    }
}

impl PhraseState {
    pub fn is_valid(&self) -> bool {
        matches!(self, PhraseState::Valid)
    }

    /// One line for the screen.
    pub fn message(&self) -> String {
        match self {
            PhraseState::Empty => crate::i18n::tr("Type or paste your 24 recovery words.").into(),
            PhraseState::NeedMore { have } => crate::trf!("{have} of 24 words. {left} to go.", have = have, left = WORDS - have),
            PhraseState::TooMany { have } => crate::trf!("{have} words: a recovery phrase has exactly 24.", have = have),
            PhraseState::UnknownWords(pos) => {
                let list: Vec<String> = pos.iter().take(4).map(|p| p.to_string()).collect();
                let more = if pos.len() > 4 { crate::i18n::tr(" and more") } else { "" };
                crate::trf!("Not a recovery word at position {list}{more}. Check the spelling.", list = list.join(", "), more = more)
            }
            PhraseState::BadChecksum => crate::i18n::tr("All 24 words are valid, but not together. A word is wrong or two are swapped.").into(),
            PhraseState::Valid => crate::i18n::tr("Looks right.").into(),
        }
    }
}

/// The phrase as a numbered list for display: `(1, "anchor"), (2, "velvet"), ...`.
pub fn numbered(phrase: &str) -> Vec<(usize, String)> {
    words(phrase).into_iter().enumerate().map(|(i, w)| (i + 1, w)).collect()
}

/// The default file name offered by "Save to file…".
pub const FILE_NAME: &str = "Hush recovery phrase.txt";

/// What "Save to file…" writes: a title, one warning line, then the numbered words. Plain text on purpose, so it
/// can be printed or kept offline; the warning travels with it. Windows line endings, for Notepad.
pub fn file_text(words: &[String]) -> String {
    let mut t = String::from(
        "Hush recovery phrase\r\n\
         Anyone with these words can rebuild your identity. Keep this file offline.\r\n\r\n",
    );
    for (i, w) in words.iter().enumerate() {
        t += &format!("{:>2}. {w}\r\n", i + 1);
    }
    t
}

/// The words back out of a file written by [`file_text`] (so a saved file can be checked).
pub fn from_file_text(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|l| {
            let (n, w) = l.trim().split_once(". ")?;
            n.trim().parse::<usize>().ok()?;
            Some(w.trim().to_owned())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A real, valid 24-word phrase (all-zero entropy with its checksum; a test vector, not anyone's secret).
    const VALID: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon \
                         abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon art";

    #[test]
    fn a_valid_phrase_is_accepted() {
        assert_eq!(check(VALID), PhraseState::Valid);
        assert!(check(VALID).is_valid());
    }

    #[test]
    fn pasted_formatting_is_tolerated() {
        let numbered: String = VALID.split(' ').enumerate().map(|(i, w)| format!("{}. {}\n", i + 1, w.to_uppercase())).collect();
        assert_eq!(check(&numbered), PhraseState::Valid, "numbering, capitals and newlines are all fine");
        assert_eq!(normalize(&numbered), VALID);
        assert_eq!(check(&VALID.replace(' ', ", ")), PhraseState::Valid);
        assert_eq!(check("  abandon\tabandon  "), PhraseState::NeedMore { have: 2 });
    }

    #[test]
    fn feedback_is_specific() {
        assert_eq!(check(""), PhraseState::Empty);
        assert_eq!(check("   \n "), PhraseState::Empty);
        assert_eq!(check("abandon abandon"), PhraseState::NeedMore { have: 2 });
        assert_eq!(check(&format!("{VALID} abandon")), PhraseState::TooMany { have: 25 });
        // A typo is reported by position, and takes priority over the count.
        assert_eq!(check("abandon abanddon abandon"), PhraseState::UnknownWords(vec![2]));
        // 24 real words that do not form a phrase: the last word is not the checksum word.
        let swapped = VALID.replace(" art", " zoo");
        assert_eq!(check(&swapped), PhraseState::BadChecksum);
    }

    #[test]
    fn messages_are_human_and_never_echo_the_words() {
        assert!(PhraseState::NeedMore { have: 7 }.message().contains("17 to go"));
        assert!(PhraseState::UnknownWords(vec![3, 9]).message().contains("position 3, 9"));
        // The text of the phrase must never be part of a message (it may end up in a log or a screenshot).
        assert!(!check("abandon abanddon").message().contains("abanddon"));
    }

    #[test]
    fn the_saved_file_has_numbered_words_and_a_warning() {
        let w: Vec<String> = words(VALID);
        let t = file_text(&w);
        let mut lines = t.lines();
        assert_eq!(lines.next(), Some("Hush recovery phrase"), "a title first");
        assert_eq!(lines.next(), Some("Anyone with these words can rebuild your identity. Keep this file offline."), "then the warning");
        assert!(t.contains(" 1. abandon\r\n") && t.contains("24. art\r\n"));
        assert_eq!(FILE_NAME, "Hush recovery phrase.txt");
        assert_eq!(from_file_text(&t), w, "what was saved can be read back, in order");
        assert!(check(&from_file_text(&t).join(" ")).is_valid());
    }

    #[test]
    fn the_grid_is_numbered_from_one() {
        let g = numbered(VALID);
        assert_eq!(g.len(), 24);
        assert_eq!(g[0], (1, "abandon".to_owned()));
        assert_eq!(g[23], (24, "art".to_owned()));
    }
}
