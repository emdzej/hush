//! Translations. English is the source text; Polish comes from `apps/l10n/pl.json` (shared with the other apps)
//! through `data/gen-i18n.py`, which writes `i18n_table.rs`. The language follows the usual gettext variables:
//! `LANGUAGE`, `LC_ALL`, `LC_MESSAGES`, `LANG`; anything that is not Polish stays English.

use std::collections::HashMap;
use std::fmt::Display;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

include!("i18n_table.rs");

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang { En, Pl }

/// 0 = follow the environment, 1 = English, 2 = Polish (tests).
static FORCED: AtomicU8 = AtomicU8::new(0);

pub fn force(l: Lang) { FORCED.store(if l == Lang::En { 1 } else { 2 }, Ordering::Relaxed); }

/// The language named by the locale variables (the first non-empty of LANGUAGE, LC_ALL, LC_MESSAGES, LANG).
pub fn parse_locale(language: &str, lc_all: &str, lc_messages: &str, lang: &str) -> Lang {
    let first_language = language.split(':').find(|s| !s.is_empty()).unwrap_or("");
    let v = [first_language, lc_all, lc_messages, lang].into_iter().find(|s| !s.is_empty()).unwrap_or("");
    if v.to_ascii_lowercase().starts_with("pl") { Lang::Pl } else { Lang::En }
}

pub fn lang() -> Lang {
    match FORCED.load(Ordering::Relaxed) { 1 => return Lang::En, 2 => return Lang::Pl, _ => {} }
    static L: OnceLock<Lang> = OnceLock::new();
    *L.get_or_init(|| {
        let e = |k: &str| std::env::var(k).unwrap_or_default();
        parse_locale(&e("LANGUAGE"), &e("LC_ALL"), &e("LC_MESSAGES"), &e("LANG"))
    })
}

fn table() -> &'static HashMap<&'static str, &'static str> {
    static T: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    T.get_or_init(|| PL.iter().copied().collect())
}

/// The text in the user's language, or the English source if there is no translation.
pub fn tr(s: &'static str) -> &'static str {
    if lang() == Lang::Pl { table().get(s).copied().unwrap_or(s) } else { s }
}

/// Fills `%@`, `%lld`, `%llu`, `%u`, `%d`, `%s` (or numbered `%1$@`) in order from `args`.
pub fn fmt(template: &str, args: &[&dyn Display]) -> String {
    let mut out = String::with_capacity(template.len() + 16);
    let mut it = template.char_indices().peekable();
    let mut next = 0usize;
    while let Some((i, ch)) = it.next() {
        if ch != '%' { out.push(ch); continue; }
        let rest = &template[i + 1..];
        // %1$@ style
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        let (idx, skip) = if !digits.is_empty() && rest[digits.len()..].starts_with('$') { (Some(digits.parse::<usize>().unwrap_or(1) - 1), digits.len() + 1) } else { (None, 0) };
        let spec = &rest[skip..];
        let len = ["lld", "llu", "@", "u", "d", "s"].iter().find(|p| spec.starts_with(**p)).map(|p| p.len());
        match len {
            Some(l) => {
                let n = idx.unwrap_or_else(|| { let n = next; next += 1; n });
                if let Some(a) = args.get(n) { out.push_str(&a.to_string()); }
                for _ in 0..(skip + l) { it.next(); }
            }
            None if rest.starts_with('%') => { out.push('%'); it.next(); }
            None => out.push('%'),
        }
    }
    out
}

/// Polish plural category (CLDR) for a count.
pub fn pl_category(n: u64) -> usize {
    // 0 one, 1 few, 2 many, 3 other
    if n == 1 { 0 } else if (2..=4).contains(&(n % 10)) && !(12..=14).contains(&(n % 100)) { 1 } else { 2 }
}

/// A counted message: `key` is the English "other" form with `%lld` / `%u` in it.
pub fn plural(key: &'static str, n: u64) -> String {
    if lang() == Lang::Pl {
        if let Some((_, forms)) = PLURALS.iter().find(|(k, _)| *k == key) { return fmt(forms.pl[pl_category(n)], &[&n]); }
    }
    match PLURALS.iter().find(|(k, _)| *k == key) {
        Some((_, forms)) => fmt(if n == 1 { forms.en_one } else { forms.en_other }, &[&n]),
        None => fmt(key, &[&n]),
    }
}

pub struct Forms { pub en_one: &'static str, pub en_other: &'static str, pub pl: [&'static str; 3] }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locale_variables() {
        assert_eq!(parse_locale("", "", "", "pl_PL.UTF-8"), Lang::Pl);
        assert_eq!(parse_locale("pl:en", "", "", "en_US.UTF-8"), Lang::Pl);
        assert_eq!(parse_locale("", "en_GB.UTF-8", "", "pl_PL.UTF-8"), Lang::En, "LC_ALL wins over LANG");
        assert_eq!(parse_locale("", "", "", "C"), Lang::En);
        assert_eq!(parse_locale("", "C", "", "pl_PL"), Lang::En, "C means untranslated");
        assert_eq!(parse_locale("", "", "", ""), Lang::En);
    }

    #[test]
    fn placeholders() {
        assert_eq!(fmt("Join %@", &[&"Mac"]), "Join Mac");
        assert_eq!(fmt("%2$@ via %1$@", &[&"a", &"b"]), "b via a");
        assert_eq!(fmt("%llu min ago", &[&5u64]), "5 min ago");
        assert_eq!(fmt("100%% sure %@", &[&"x"]), "100% sure x");
    }

    #[test]
    fn polish_plural_categories() {
        let c: Vec<usize> = [1u64, 2, 4, 5, 12, 14, 21, 22, 25, 112].iter().map(|n| pl_category(*n)).collect();
        assert_eq!(c, vec![0, 1, 1, 2, 2, 2, 2, 1, 2, 2]);
    }

    #[test]
    fn polish_table_covers_what_the_source_asks_for() {
        force(Lang::Pl);
        assert_eq!(tr("Cancel"), "Anuluj");
        assert_eq!(tr("a string with no translation"), "a string with no translation");
        force(Lang::En);
        assert_eq!(tr("Cancel"), "Cancel");
    }
}
