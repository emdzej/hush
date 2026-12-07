//! Which saved logins belong to the site asking (M7).
//!
//! Two addresses are the same site when their registrable domains, by the Public Suffix List, are equal: a login
//! for `github.com` fills on `api.github.com`, but one for `alice.github.io` never fills on `mallory.github.io`, as
//! `github.io` is a public suffix. IP addresses and names the list does not know must match exactly.

/// The host of a URL or bare domain, lower-case, without `www.`, user info, port or a trailing dot. Empty when there
/// is none. `https://bank.com:x@evil.example/` is `evil.example`, as a browser reads it.
pub fn host(url_or_domain: &str) -> String {
    let s = url_or_domain.trim().to_lowercase();
    let rest = match s.find("://") {
        Some(i) => &s[i + 3..],
        None => &s[..],
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    // User info ends at the last '@' of the authority.
    let hostport = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    let host = if let Some(v6) = hostport.strip_prefix('[') {
        v6.split(']').next().unwrap_or("")
    } else {
        hostport.split(':').next().unwrap_or("")
    };
    let host = host.trim_end_matches('.');
    host.strip_prefix("www.").unwrap_or(host).to_owned()
}

/// The registrable domain ("eTLD+1") of a host, if the Public Suffix List gives one.
pub fn registrable(host: &str) -> Option<String> {
    if host.parse::<std::net::IpAddr>().is_ok() {
        return None;
    }
    let d = psl::domain(host.as_bytes())?;
    // A name made only of a public suffix ("github.io", "co.uk") is not a site of its own.
    if d.suffix().is_known() {
        std::str::from_utf8(d.as_bytes()).ok().map(str::to_owned)
    } else {
        None
    }
}

/// Whether a login saved for `entry_url` belongs to the site `service` (what AutoFill or the browser reports).
pub fn same_site(entry_url: &str, service: &str) -> bool {
    let (a, b) = (host(entry_url), host(service));
    if a.is_empty() || b.is_empty() {
        return false;
    }
    if a == b {
        return true;
    }
    matches!((registrable(&a), registrable(&b)), (Some(x), Some(y)) if x == y)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts_are_read_as_a_browser_reads_them() {
        assert_eq!(host("https://www.Example.com/login?x=1"), "example.com");
        assert_eq!(host("example.com"), "example.com");
        assert_eq!(host("https://bank.com:x@evil.example/"), "evil.example");
        assert_eq!(host("https://user@site.test:8443/a"), "site.test");
        assert_eq!(host("http://[::1]:8080/"), "::1");
        assert_eq!(host("site.test."), "site.test");
        assert_eq!(host(""), "");
    }

    #[test]
    fn the_same_registrable_domain_matches() {
        assert!(same_site("https://github.com", "api.github.com"));
        assert!(same_site("https://accounts.google.com/", "https://mail.google.com"));
        assert!(same_site("https://bbc.co.uk", "www.bbc.co.uk"));
    }

    #[test]
    fn public_suffixes_and_look_alikes_do_not() {
        assert!(!same_site("https://alice.github.io", "mallory.github.io"));
        assert!(!same_site("https://github.io", "mallory.github.io"));
        assert!(!same_site("https://bbc.co.uk", "evil.co.uk"));
        assert!(!same_site("https://github.com", "github.com.evil.example"));
        assert!(!same_site("https://github.com", "evilgithub.com"));
        assert!(!same_site("https://bank.com:x@evil.example/", "bank.com"));
    }

    #[test]
    fn addresses_and_unknown_names_match_only_exactly() {
        assert!(same_site("http://192.168.1.1/", "192.168.1.1"));
        assert!(!same_site("http://192.168.1.1/", "192.168.1.2"));
        assert!(same_site("http://router.lan/", "router.lan"));
        assert!(!same_site("http://a.router.lan/", "b.router.lan"));
    }
}
