//! What is typed in the address bar: an address, or words to search for (`resolveAddressBarInput`,
//! packages/shared/src/preview.ts).

/// T3's search engine by default.
const SEARCH: &str = "https://duckduckgo.com/";

/// Schemes that name something other than a site: never searched for, never opened.
const OTHER_SCHEMES: [&str; 14] = [
    "about",
    "blob",
    "chrome",
    "data",
    "file",
    "ftp",
    "javascript",
    "mailto",
    "sms",
    "ssh",
    "tel",
    "view-source",
    "ws",
    "wss",
];

/// Where `typed` leads: to the site it names, else to a search for it. None for nothing, and for an
/// address that is not a site's.
pub(super) fn resolve(typed: &str) -> Option<String> {
    let typed = typed.trim();
    if typed.is_empty() {
        return None;
    }
    let lower = typed.to_ascii_lowercase();
    if names_its_scheme(&lower) && !typed.contains(char::is_whitespace)
        || lower.starts_with("http:/")
        || lower.starts_with("https:/")
    {
        return site(typed);
    }
    let address = typed.strip_prefix("//").unwrap_or(typed);
    let scheme = lower.split_once(':').map(|(scheme, _)| scheme);
    if scheme.is_some_and(|scheme| OTHER_SCHEMES.contains(&scheme)) && !address.contains(' ') {
        return None;
    }
    let end = address.find(['/', '?', '#']).unwrap_or(address.len());
    let (authority, rest) = address.split_at(end);
    let host = authority.rsplit('@').next().unwrap_or_default();
    let (name, port) = match host.rsplit_once(':') {
        Some((name, port))
            if !port.is_empty() && port.bytes().all(|digit| digit.is_ascii_digit()) =>
        {
            (name, true)
        }
        _ => (host, false),
    };
    let named = if typed.contains(char::is_whitespace) {
        // Words, unless a server of this machine or an address with its port comes first, then a
        // path.
        !rest.is_empty() && (loopback_name(name) || port && is_address(name))
    } else {
        let dotted = name.contains('.') && name.split('.').all(|part| !part.is_empty());
        port && !name.is_empty() && !name.contains(':')
            || loopback_name(name)
            || is_address(name)
            || dotted && !name.contains(':')
    };
    let site = named.then(|| site(address)).flatten();
    site.or_else(|| {
        let search = url::Url::parse_with_params(SEARCH, [("q", typed)]).ok()?;
        Some(search.to_string())
    })
}

/// Whether `address` starts with a scheme and `://`; one may stand further on, in its query.
fn names_its_scheme(address: &str) -> bool {
    address.split_once("://").is_some_and(|(scheme, _)| {
        let known = |c: char| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.');
        scheme.starts_with(|c: char| c.is_ascii_alphabetic()) && scheme.chars().all(known)
    })
}

fn loopback_name(host: &str) -> bool {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    host == "localhost" || host.ends_with(".localhost")
}

fn is_address(host: &str) -> bool {
    host.parse::<std::net::Ipv4Addr>().is_ok()
        || host
            .strip_prefix('[')
            .and_then(|host| host.strip_suffix(']'))
            .is_some_and(|host| host.parse::<std::net::Ipv6Addr>().is_ok())
}

/// `normalizePreviewUrl`: a server of this machine is asked by `http`, any other by `https`, unless
/// the address says. Only sites open.
fn site(address: &str) -> Option<String> {
    let lower = address.to_ascii_lowercase();
    let said =
        lower.starts_with("http:/") || lower.starts_with("https:/") || names_its_scheme(&lower);
    let candidate = if said {
        address.to_owned()
    } else {
        let parsed = url::Url::parse(&format!("http://{address}")).ok()?;
        let here = match parsed.host()? {
            url::Host::Ipv4(ip) => ip.is_loopback() || ip.is_unspecified(),
            url::Host::Ipv6(ip) => ip.is_loopback() || ip.is_unspecified(),
            url::Host::Domain(name) => loopback_name(name),
        };
        format!("{}://{address}", if here { "http" } else { "https" })
    };
    let parsed = url::Url::parse(&candidate).ok()?;
    let site = matches!(parsed.scheme(), "http" | "https") && parsed.host().is_some();
    site.then(|| parsed.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_opens() {
        for (typed, site) in [
            ("localhost:5173", "http://localhost:5173/"),
            ("127.0.0.1:3000/a b", "http://127.0.0.1:3000/a%20b"),
            ("[::1]:80/x", "http://[::1]/x"),
            ("0.0.0.0:8080", "http://0.0.0.0:8080/"),
            ("app.localhost", "http://app.localhost/"),
            ("nas:3773", "https://nas:3773/"),
            ("example.com/docs", "https://example.com/docs"),
            ("docs.rs", "https://docs.rs/"),
            ("https://a.b", "https://a.b/"),
            ("http://a.b?q=x y", "http://a.b/?q=x%20y"),
            ("//example.com/x", "https://example.com/x"),
            (
                "localhost:4035/login?next=http://localhost:4035/a",
                "http://localhost:4035/login?next=http://localhost:4035/a",
            ),
            ("a.b/?to=https://c.d", "https://a.b/?to=https://c.d"),
        ] {
            assert_eq!(resolve(typed).as_deref(), Some(site), "{typed}");
        }
    }

    #[test]
    fn words_are_searched_for() {
        for (typed, query) in [
            ("rust egui", "rust+egui"),
            ("weather", "weather"),
            ("std::vector", "std%3A%3Avector"),
            ("16:9/4:3 ratio", "16%3A9%2F4%3A3+ratio"),
            (
                "10.0.0.0/8 vs 172.16.0.0/12",
                "10.0.0.0%2F8+vs+172.16.0.0%2F12",
            ),
            ("what is https://", "what+is+https%3A%2F%2F"),
            ("c++ & rust?", "c%2B%2B+%26+rust%3F"),
            ("été", "%C3%A9t%C3%A9"),
        ] {
            let search = format!("https://duckduckgo.com/?q={query}");
            assert_eq!(resolve(typed), Some(search), "{typed}");
        }
    }

    #[test]
    fn what_is_neither_opens_nothing() {
        for typed in [
            "  ",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "mailto:a@b.c",
            "about:blank",
            "foo://bar",
        ] {
            assert_eq!(resolve(typed), None, "{typed}");
        }
    }
}
