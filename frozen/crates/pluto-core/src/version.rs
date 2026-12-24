//! The server's version beside another.

/// Whether `server` is behind `client` (`resolveVersionMismatch`): their
/// `major.minor.patch` compared, any suffix dropped; versions that do not
/// parse differ when they are not the same text.
pub fn server_behind(server: &str, client: &str) -> bool {
    let core = |v: &str| -> Option<(u64, u64, u64)> {
        let v = v.trim().trim_start_matches('v');
        let v = v.split(['-', '+']).next()?;
        let mut parts = v.split('.').map(|p| p.parse::<u64>().ok());
        Some((parts.next()??, parts.next()??, parts.next()??))
    };
    let (server, client) = (server.trim(), client.trim());
    if server.is_empty() || client.is_empty() {
        return false;
    }
    match (core(server), core(client)) {
        (Some(s), Some(c)) => s < c,
        _ => server != client,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_without_their_suffix() {
        assert!(server_behind("0.0.45", "0.1.0"));
        assert!(!server_behind("0.1.0", "0.1.0"));
        assert!(!server_behind("0.2.0-nightly", "0.1.0"));
        assert!(server_behind("dev", "0.1.0"));
        assert!(!server_behind("", "0.1.0"));
    }
}
