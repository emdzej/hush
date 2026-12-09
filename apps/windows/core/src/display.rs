//! What a row says and how the lists are filtered. A port of `Display` and `ContextFilter` from the macOS
//! app (`apps/macos/Sources/HushKit/Display.swift`), so both apps read the same.

use hush_client::models::{ClipSummary, EntrySummary};

pub fn age(created_ms: u64, now_ms: u64) -> String {
    let s = now_ms.saturating_sub(created_ms) / 1000;
    match s {
        0..=4 => crate::i18n::tr("just now").into(),
        5..=59 => crate::trf!("{n}s ago", n = s),
        60..=3599 => crate::trf!("{n} min ago", n = s / 60),
        3600..=86_399 => crate::trf!("{n} h ago", n = s / 3600),
        _ => crate::trf!("{n} d ago", n = s / 86_400),
    }
}

pub fn size(bytes: u64) -> String {
    match bytes {
        0..=1023 => format!("{bytes} B"),
        1024..=1_048_575 => format!("{:.0} KB", bytes as f64 / 1024.0),
        1_048_576..=1_073_741_823 => format!("{:.1} MB", bytes as f64 / 1_048_576.0),
        _ => format!("{:.1} GB", bytes as f64 / 1_073_741_824.0),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Text,
    Image,
    File,
}

pub fn kind(mime: &str) -> Kind {
    if mime.starts_with("text/") {
        Kind::Text
    } else if mime.starts_with("image/") {
        Kind::Image
    } else {
        Kind::File
    }
}

/// First line of what the row shows: the preview if there is one, else the name or type, and size.
pub fn title(c: &ClipSummary) -> String {
    if let Some(s) = c.snippet.as_deref().filter(|s| !s.is_empty()) {
        return s.replace(['\r', '\n'], " ");
    }
    if let Some(n) = c.name.as_deref().filter(|n| !n.is_empty()) {
        return format!("{n}, {}", size(c.size));
    }
    match kind(&c.mime) {
        Kind::Text => crate::trf!("Text, {size}", size = size(c.size)),
        Kind::Image => crate::trf!("Image, {size}", size = size(c.size)),
        Kind::File => crate::trf!("File, {size}", size = size(c.size)),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipState {
    Ready,
    OnDemand,
    DeviceOffline,
}

/// Cached content pastes at once; otherwise it is fetched from the origin, which must be online.
pub fn state(c: &ClipSummary) -> ClipState {
    if c.cached {
        ClipState::Ready
    } else if c.online {
        ClipState::OnDemand
    } else {
        ClipState::DeviceOffline
    }
}

pub fn subtitle(c: &ClipSummary, now_ms: u64) -> String {
    let device = if c.origin_name.is_empty() { crate::i18n::tr("unknown device") } else { c.origin_name.as_str() };
    let mut s = format!("{device} · {}", age(c.created_ms, now_ms));
    match state(c) {
        ClipState::Ready => {}
        ClipState::OnDemand => s.push_str(&format!(" · {}", crate::i18n::tr("on demand"))),
        ClipState::DeviceOffline => s.push_str(&format!(" · {}", crate::i18n::tr("device offline"))),
    }
    if c.pinned {
        s.push_str(&format!(" · {}", crate::i18n::tr("pinned")));
    }
    s
}

/// Case-insensitive match on what the row displays plus device and type.
pub fn filter_clips(clips: &[ClipSummary], query: &str) -> Vec<ClipSummary> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return clips.to_vec();
    }
    clips
        .iter()
        .filter(|c| {
            [c.snippet.as_deref().unwrap_or(""), c.name.as_deref().unwrap_or(""), c.origin_name.as_str(), c.mime.as_str()]
                .iter()
                .any(|f| f.to_lowercase().contains(&q))
        })
        .cloned()
        .collect()
}

pub fn filter_entries(entries: &[EntrySummary], query: &str) -> Vec<EntrySummary> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return entries.to_vec();
    }
    entries
        .iter()
        .filter(|e| {
            [e.title.as_str(), e.url.as_str(), e.username.as_str()].iter().any(|f| f.to_lowercase().contains(&q))
                || e.fields.iter().any(|l| l.to_lowercase().contains(&q))
        })
        .cloned()
        .collect()
}

pub fn mask(n: usize) -> String {
    "•".repeat(n)
}

/// Narrows the credentials picker to the app or site in front, so it shows a handful of logins, not all.
pub mod context {
    use super::EntrySummary;

    const NOISE: &[&str] = &[
        "www", "com", "org", "net", "the", "and", "http", "https", "app", "safari", "chrome", "google", "firefox", "arc",
        "brave", "edge", "microsoft", "apple", "untitled", "window", "new", "tab", "page", "login", "sign", "exe",
        "windows", "explorer",
    ];

    /// Lower-case words from the foreground window title and process name that could name a service.
    pub fn terms(app_name: Option<&str>, window_title: Option<&str>) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for src in [window_title, app_name].into_iter().flatten() {
            for w in src.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()) {
                if w.chars().count() >= 3 && !NOISE.contains(&w) && !out.iter().any(|o| o == w) {
                    out.push(w.to_owned());
                }
            }
        }
        out
    }

    pub fn host(url: &str) -> String {
        let u = url.to_lowercase();
        let stripped = u.replace("https://", "").replace("http://", "");
        stripped.chars().take_while(|c| *c != '/' && *c != ':').collect()
    }

    pub fn matches(e: &EntrySummary, terms: &[String]) -> bool {
        let hay = format!("{} {}", e.title, host(&e.url)).to_lowercase();
        terms.iter().any(|t| hay.contains(t.as_str()))
    }

    /// The entries that match and the term that did, or `None` when nothing matches (show everything, no chip).
    pub fn narrow(entries: &[EntrySummary], terms: &[String]) -> Option<(Vec<EntrySummary>, String)> {
        for t in terms {
            let m: Vec<EntrySummary> = entries.iter().filter(|e| matches(e, std::slice::from_ref(t))).cloned().collect();
            if !m.is_empty() {
                return Some((m, t.clone()));
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clip(snippet: Option<&str>, mime: &str, cached: bool, online: bool) -> ClipSummary {
        ClipSummary {
            id: "c1".into(),
            origin: "o".into(),
            origin_name: "iPad".into(),
            created_ms: 1_000_000,
            mime: mime.into(),
            size: 2048,
            name: None,
            secret: false,
            snippet: snippet.map(str::to_owned),
            cached,
            pinned: false,
            online,
        }
    }

    fn entry(title: &str, url: &str, user: &str) -> EntrySummary {
        EntrySummary { id: format!("id-{title}"), title: title.into(), url: url.into(), username: user.into(), has_otp: false, wifi: false, fields: vec![], has_password: true }
    }

    #[test]
    fn ages_read_naturally() {
        assert_eq!(age(10_000, 12_000), "just now");
        assert_eq!(age(0, 59_000), "59s ago");
        assert_eq!(age(0, 5 * 60_000), "5 min ago");
        assert_eq!(age(0, 3 * 3_600_000), "3 h ago");
        assert_eq!(age(0, 2 * 86_400_000), "2 d ago");
        assert_eq!(age(9_000, 1_000), "just now", "a clock behind the origin must not underflow");
    }

    #[test]
    fn sizes_use_the_right_unit() {
        assert_eq!(size(18), "18 B");
        assert_eq!(size(42_300), "41 KB");
        assert_eq!(size(2 * 1_048_576), "2.0 MB");
        assert_eq!(size(3 * 1_073_741_824), "3.0 GB");
    }

    #[test]
    fn titles_prefer_preview_then_name_then_type() {
        assert_eq!(title(&clip(Some("hello\nworld"), "text/plain", true, true)), "hello world");
        assert_eq!(title(&clip(None, "image/png", true, true)), "Image, 2 KB");
        assert_eq!(title(&clip(None, "application/pdf", true, true)), "File, 2 KB");
        assert_eq!(title(&clip(None, "text/plain", true, true)), "Text, 2 KB");
        let mut named = clip(None, "application/pdf", true, true);
        named.name = Some("invoice-2026-11.pdf".into());
        assert_eq!(title(&named), "invoice-2026-11.pdf, 2 KB");
        assert_eq!(title(&clip(Some(""), "image/png", true, true)), "Image, 2 KB", "an empty preview counts as none");
    }

    #[test]
    fn state_and_subtitle_tell_the_user_what_will_happen() {
        assert_eq!(state(&clip(None, "text/plain", true, false)), ClipState::Ready);
        assert_eq!(state(&clip(None, "text/plain", false, true)), ClipState::OnDemand);
        assert_eq!(state(&clip(None, "text/plain", false, false)), ClipState::DeviceOffline);
        let mut c = clip(None, "text/plain", false, true);
        c.pinned = true;
        assert_eq!(subtitle(&c, 1_000_000 + 120_000), "iPad · 2 min ago · on demand · pinned");
        c.origin_name.clear();
        c.online = false;
        assert!(subtitle(&c, 1_000_000).starts_with("unknown device · just now · device offline"));
    }

    #[test]
    fn filters_match_every_displayed_field() {
        let mut a = clip(Some("https://example.com/pricing"), "text/plain", true, true);
        a.id = "a".into();
        let mut b = clip(None, "application/pdf", true, true);
        b.id = "b".into();
        b.name = Some("Invoice.pdf".into());
        b.origin_name = "Pixel 9".into();
        let all = [a, b];
        assert_eq!(filter_clips(&all, "PRICING").len(), 1);
        assert_eq!(filter_clips(&all, "invoice")[0].id, "b");
        assert_eq!(filter_clips(&all, "pixel")[0].id, "b", "device name");
        assert_eq!(filter_clips(&all, "pdf")[0].id, "b", "mime");
        assert_eq!(filter_clips(&all, "  ").len(), 2, "blank query shows everything");
        assert!(filter_clips(&all, "zzz").is_empty());

        let e = [entry("GitHub", "https://github.com", "alex"), entry("Bank", "https://bank.example.com", "alex-4821")];
        assert_eq!(filter_entries(&e, "4821")[0].title, "Bank");
        assert_eq!(filter_entries(&e, "GITHUB.com").len(), 1);
    }

    #[test]
    fn context_terms_skip_noise_and_short_words() {
        let t = context::terms(Some("chrome.exe"), Some("GitHub - Sign in to GitHub · Google Chrome"));
        assert_eq!(t, vec!["github".to_owned()]);
        let t = context::terms(Some("Code"), Some("main.rs - hush - Visual Studio Code"));
        assert!(t.contains(&"visual".to_owned()) && t.contains(&"studio".to_owned()) && t.contains(&"code".to_owned()));
        assert!(!t.contains(&"rs".to_owned()), "two-letter words are dropped");
        assert!(context::terms(None, None).is_empty());
    }

    #[test]
    fn context_narrowing_picks_the_first_term_that_matches() {
        let entries = [
            entry("GitHub", "https://github.com", "alex@example.com"),
            entry("GitHub (work)", "https://github.com", "alex.work"),
            entry("Bank", "https://bank.example.com", "alex-4821"),
        ];
        let (m, chip) = context::narrow(&entries, &["nothing".into(), "github".into()]).unwrap();
        assert_eq!(chip, "github");
        assert_eq!(m.len(), 2);
        assert!(context::narrow(&entries, &["notepad".into()]).is_none(), "no match: show everything, no chip");
        assert_eq!(context::host("https://Bank.Example.com:8443/login"), "bank.example.com");
        assert_eq!(context::host("example.org/path"), "example.org");
    }
}
