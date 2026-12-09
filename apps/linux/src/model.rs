//! Display text and filtering for the pickers. No GTK here, so it is unit-testable.

use crate::i18n::{fmt, plural, tr};
use crate::ipc::{Clip, EntrySummary};

pub fn relative_time(now_ms: u64, then_ms: u64) -> String {
    let s = now_ms.saturating_sub(then_ms) / 1000;
    match s {
        0..=4 => tr("just now").into(),
        5..=59 => fmt(tr("%llus ago"), &[&s]),
        60..=3599 => fmt(tr("%llu min ago"), &[&(s / 60)]),
        3600..=86399 => fmt(tr("%llu h ago"), &[&(s / 3600)]),
        _ => plural("%llu d ago", s / 86400),
    }
}

/// "123456" as "123 456" (8 digits as 4 4), the way the other apps show a one-time code.
pub fn group_code(c: &str) -> String {
    let n = c.chars().count();
    if (6..=8).contains(&n) { format!("{} {}", &c[..n / 2], &c[n / 2..]) } else { c.to_string() }
}

pub fn human_size(n: u64) -> String {
    match n {
        0..=1023 => format!("{n} B"),
        1024..=1048575 => format!("{:.1} KB", n as f64 / 1024.0),
        _ => format!("{:.1} MB", n as f64 / 1048576.0),
    }
}

/// One line of preview. Secrets never show content.
pub fn clip_title(c: &Clip) -> String {
    if c.secret {
        return tr("Secret").into();
    }
    if let Some(n) = &c.name {
        return n.clone();
    }
    match &c.snippet {
        Some(s) if !s.trim().is_empty() => s.split_whitespace().collect::<Vec<_>>().join(" "),
        _ if c.mime.starts_with("image/") => tr("Image").into(),
        _ => fmt(if c.mime.starts_with("text/") { tr("Text, %@") } else { tr("File, %@") }, &[&human_size(c.size)]),
    }
}

/// A tray menu label for a clip: its kind, device and age, never its text or file name. Tray menus are published on
/// the session bus, where any program can read them (L23).
pub fn clip_tray_label(c: &Clip, now_ms: u64) -> String {
    let kind = if c.secret {
        tr("Secret")
    } else if c.mime.starts_with("image/") {
        tr("Image")
    } else if c.mime.starts_with("text/") {
        tr("Text")
    } else {
        tr("File")
    };
    format!("{kind} · {} · {}", c.origin_name, relative_time(now_ms, c.created_ms))
}

/// A path as one argument of a desktop entry's `Exec=` line: quoted, with `"`, `` ` ``, `$` and `\` escaped, so a
/// path with spaces still starts the right program (L18).
pub fn desktop_exec_arg(path: &str) -> String {
    if !path.chars().any(|c| c.is_whitespace() || "\"'\\><~|&;$*?#()`".contains(c)) {
        return path.to_owned();
    }
    let mut out = String::from("\"");
    for c in path.chars() {
        if matches!(c, '"' | '`' | '$' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('"');
    // The desktop entry format unescapes `\\` once before the Exec rules apply.
    out.replace('\\', "\\\\")
}

pub fn clip_matches(c: &Clip, query: &str) -> bool {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return true;
    }
    // Secrets are not searchable by content (there is none to search).
    let hay = format!("{} {}", if c.secret { String::new() } else { clip_title(c) }, c.origin_name).to_lowercase();
    q.split_whitespace().all(|w| hay.contains(w))
}

/// A hint about where the user is typing: an app name or a site. Entries whose title or URL
/// contain it come first and, if any do, only those are listed until the chip is dropped.
pub fn entry_matches_context(e: &EntrySummary, ctx: &str) -> bool {
    let c = ctx.trim().to_lowercase();
    if c.is_empty() {
        return false;
    }
    let title = e.title.trim().to_lowercase();
    let host = host_of(&e.url).to_lowercase();
    // "github.com" -> "github"; the label before the public suffix is what window titles carry.
    let label = host.rsplit('.').nth(1).unwrap_or(&host).to_string();
    (!title.is_empty() && (c.contains(&title) || title.contains(&c)))
        || (!host.is_empty() && (c.contains(&host) || host.contains(&c)))
        || (label.len() >= 3 && c.contains(&label))
}

pub fn entry_matches(e: &EntrySummary, query: &str) -> bool {
    let q = query.trim().to_lowercase();
    let hay = format!("{} {} {} {}", e.title, e.url, e.username, e.fields.join(" ")).to_lowercase();
    q.split_whitespace().all(|w| hay.contains(w))
}

/// Why hushd would refuse these fields (blank rows already dropped): a value without a label, or two fields with
/// the same label, translated.
pub fn field_problem(fields: &[crate::ipc::Field]) -> Option<&'static str> {
    use crate::i18n::tr;
    if fields.iter().any(|f| f.label.trim().is_empty()) {
        return Some(tr("Every field needs a label."));
    }
    let mut seen = std::collections::HashSet::new();
    if fields.iter().any(|f| !seen.insert(f.label.trim().to_lowercase())) {
        return Some(tr("Two fields have the same label."));
    }
    None
}

/// Entries to show: narrowed by `context` when it matches something, then by the search text.
pub fn filter_entries<'a>(all: &'a [EntrySummary], query: &str, context: Option<&str>) -> Vec<&'a EntrySummary> {
    let ctx_hits: Vec<&EntrySummary> = match context {
        Some(c) => all.iter().filter(|e| entry_matches_context(e, c)).collect(),
        None => vec![],
    };
    let pool: Vec<&EntrySummary> = if ctx_hits.is_empty() { all.iter().collect() } else { ctx_hits };
    pool.into_iter().filter(|e| entry_matches(e, query)).collect()
}

/// Shorten "https://www.github.com/login" to "github.com".
pub fn host_of(url: &str) -> String {
    let u = url.split("://").nth(1).unwrap_or(url);
    let h = u.split(['/', '?', '#']).next().unwrap_or("");
    h.strip_prefix("www.").unwrap_or(h).to_string()
}

/// Numbered words for showing a recovery phrase: `[(1, "hour"), (2, "fatal"), ...]`.
pub fn numbered_words(phrase: &str) -> Vec<(usize, String)> {
    phrase.split_whitespace().enumerate().map(|(i, w)| (i + 1, w.to_string())).collect()
}

/// A recovery phrase has exactly 24 words (the engine validates the words themselves).
pub fn phrase_looks_complete(s: &str) -> bool {
    s.split_whitespace().count() == 24
}

/// Digits only, so "109 991" and "109991" compare equal.
pub fn digits(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_digit()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clip(snippet: Option<&str>, secret: bool) -> Clip {
        Clip { id: "a".into(), origin_name: "mac".into(), created_ms: 0, mime: "text/plain".into(), size: 2048, name: None, secret, snippet: snippet.map(Into::into), cached: true, pinned: false, online: true, origin: String::new() }
    }

    #[test]
    fn tray_labels_never_carry_clip_text() {
        crate::i18n::force(crate::i18n::Lang::En);
        let l = clip_tray_label(&clip(Some("my bank pin 4821"), false), 60_000);
        assert!(!l.contains("4821") && l.contains("mac"), "{l}");
        assert!(clip_tray_label(&clip(None, true), 0).starts_with("Secret"));
    }

    #[test]
    fn autostart_exec_quotes_a_path_with_spaces() {
        assert_eq!(desktop_exec_arg("/usr/bin/hush-gtk"), "/usr/bin/hush-gtk");
        assert_eq!(desktop_exec_arg("/home/zoe/My Apps/hush-gtk"), "\"/home/zoe/My Apps/hush-gtk\"");
        assert_eq!(desktop_exec_arg("/opt/a$b"), "\"/opt/a\\\\$b\"");
    }
    fn entry(t: &str, u: &str, n: &str) -> EntrySummary {
        EntrySummary { id: t.into(), title: t.into(), url: u.into(), username: n.into(), has_otp: false, wifi: false, fields: vec![], has_password: true }
    }

    #[test]
    fn times_and_sizes() {
        crate::i18n::force(crate::i18n::Lang::En);
        assert_eq!(relative_time(10_000, 9_000), "just now");
        assert_eq!(relative_time(100_000, 40_000), "1 min ago");
        assert_eq!(relative_time(7_300_000, 0), "2 h ago");
        assert_eq!(human_size(1536), "1.5 KB");
    }

    #[test]
    fn secrets_show_no_content_and_are_not_searchable() {
        crate::i18n::force(crate::i18n::Lang::En);
        let c = clip(Some("hunter2"), true);
        assert_eq!(clip_title(&c), "Secret");
        assert!(!clip_matches(&c, "hunter2"));
        assert!(clip_matches(&c, "mac"));
    }

    #[test]
    fn clip_preview_collapses_whitespace() {
        crate::i18n::force(crate::i18n::Lang::En);
        assert_eq!(clip_title(&clip(Some("a\n  b\tc"), false)), "a b c");
        assert_eq!(clip_title(&clip(None, false)), "Text, 2.0 KB");
        assert!(clip_matches(&clip(Some("Pricing page https://example.com"), false), "PRICING example"));
    }

    #[test]
    fn context_narrows_until_dropped_and_falls_back_when_nothing_matches() {
        let all = vec![entry("GitHub", "https://github.com", "me"), entry("Bank", "https://bank.example", "me2")];
        assert_eq!(filter_entries(&all, "", Some("github")).len(), 1);
        assert_eq!(filter_entries(&all, "", None).len(), 2);
        assert_eq!(filter_entries(&all, "", Some("nothing-matches")).len(), 2, "no hit: show everything");
        assert_eq!(filter_entries(&all, "me2", None)[0].title, "Bank");
    }

    #[test]
    fn window_titles_match_entries() {
        let gh = entry("GitHub", "https://github.com/login", "me");
        let bank = entry("Bank", "https://my.bank.example", "j");
        assert!(entry_matches_context(&gh, "Sign in to GitHub \u{b7} GitHub \u{2014} Mozilla Firefox"));
        assert!(!entry_matches_context(&bank, "Sign in to GitHub \u{2014} Mozilla Firefox"));
        assert!(entry_matches_context(&bank, "Online banking - bank.example"));
        assert!(!entry_matches_context(&gh, ""));
    }

    #[test]
    fn codes_are_grouped() {
        assert_eq!(group_code("123456"), "123 456");
        assert_eq!(group_code("12345678"), "1234 5678");
        assert_eq!(group_code("123"), "123");
    }

    #[test]
    fn hosts() {
        assert_eq!(host_of("https://www.github.com/login?x=1"), "github.com");
        assert_eq!(host_of("bank.example"), "bank.example");
    }

    #[test]
    fn recovery_words_are_numbered_and_counted() {
        crate::i18n::force(crate::i18n::Lang::En);
        assert_eq!(numbered_words("hour fatal"), vec![(1, "hour".to_string()), (2, "fatal".to_string())]);
        assert!(phrase_looks_complete(&vec!["a"; 24].join(" ")));
        assert!(!phrase_looks_complete("a b c"));
        assert_eq!(digits("109 991"), digits("109991"));
    }

    #[test]
    fn field_problems_match_what_hushd_refuses() {
        let f = |l: &str, v: &str| crate::ipc::Field { label: l.into(), value: v.into(), secret: true };
        assert_eq!(field_problem(&[f("Access key ID", "A"), f("Secret", "S")]), None);
        assert_eq!(field_problem(&[f(" ", "orphan")]), Some(crate::i18n::tr("Every field needs a label.")));
        assert_eq!(field_problem(&[f("Key", "a"), f("key ", "b")]), Some(crate::i18n::tr("Two fields have the same label.")));
        let mut e = entry("AWS", "", "");
        e.fields = vec!["Access key ID".into()];
        assert!(entry_matches(&e, "access"), "field labels are searchable");
    }

}
