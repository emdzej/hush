//! Translations for the text the app builds in Rust (messages, the picker, the tray). The window's own text is
//! translated by Slint (`@tr` in the .slint files, `app/i18n/<lang>/LC_MESSAGES/hush-win.po`).
//!
//! The source language is English; `i18n/<lang>.json` maps each English string to its translation. Templates
//! use named placeholders (`{name}`), filled by [`trf!`]. Until [`set_language`] picks a language, or for one
//! without a table, every string is returned as written.

use std::collections::HashMap;
use std::sync::OnceLock;

static TABLE: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();

const POLISH: &str = include_str!("../../i18n/pl.json");

/// `lang` is a locale such as "pl-PL" or "en-US"; only the language part counts. Call once, at startup.
pub fn set_language(lang: &str) {
    let primary = lang.split(['-', '_']).next().unwrap_or("").to_ascii_lowercase();
    let source = match primary.as_str() {
        "pl" => POLISH,
        _ => return,
    };
    let map: HashMap<String, String> = serde_json::from_str(source).expect("i18n table is valid JSON");
    let leaked = map.into_iter().map(|(k, v)| (&*Box::leak(k.into_boxed_str()), &*Box::leak(v.into_boxed_str()))).collect();
    let _ = TABLE.set(leaked);
}

/// The translation of an English string, or the string itself.
pub fn tr(s: &'static str) -> &'static str {
    TABLE.get().and_then(|t| t.get(s).copied()).unwrap_or(s)
}

/// The language picked, "" for English.
pub fn language() -> &'static str {
    if TABLE.get().is_some() { "pl" } else { "" }
}

/// Translate a template and fill its `{placeholders}`: `trf!("Sent {name}.", name = file)`.
#[macro_export]
macro_rules! trf {
    ($t:literal $(, $k:ident = $v:expr)* $(,)?) => {{
        #[allow(unused_mut)]
        let mut s = $crate::i18n::tr($t).to_owned();
        $( s = s.replace(concat!("{", stringify!($k), "}"), &($v).to_string()); )*
        s
    }};
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_template_keeps_its_placeholders_and_the_table_is_complete() {
        let pl: std::collections::HashMap<String, String> = serde_json::from_str(super::POLISH).unwrap();
        let holes = |s: &str| {
            let mut v: Vec<String> = s.split('{').skip(1).filter_map(|p| p.split_once('}').map(|(h, _)| h.to_owned())).collect();
            v.sort();
            v
        };
        for (en, t) in &pl {
            assert_eq!(holes(en), holes(t), "placeholders differ for {en:?}");
            assert!(!t.is_empty(), "empty translation for {en:?}");
        }
    }

    #[test]
    fn untranslated_text_passes_through_and_templates_fill_in() {
        assert_eq!(super::tr("No such string anywhere"), "No such string anywhere");
        let n = 3;
        assert_eq!(trf!("{n} things", n = n), "3 things");
    }
}
