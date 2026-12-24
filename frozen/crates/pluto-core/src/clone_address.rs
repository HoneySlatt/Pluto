//! The address a repository is cloned from (T3's `cloneUrl.ts`, and the clone helpers of its
//! `operations/projects.ts`).
//!
//! What is typed there may hold a password or a token. [`CloneAddress`] sends it to the server and
//! shows it nowhere: not in a debug text, a title, a folder's name or an error.

use std::fmt;

use serde_json::Value;
use zeroize::Zeroizing;

use crate::media::percent_decode;

/// What stands in place of what may be a password or a token.
const HIDDEN: &str = "\u{2022}\u{2022}\u{2022}";
/// From this length, a user's name alone or a value of the query may be a token. A shorter one
/// ("git") is left in the errors, where hiding it would garble them.
const TOKEN_MIN: usize = 8;
/// From this length, or the one above when it has capitals, the user of an SSH address may be a token
/// too: the names of accounts have none, and are shorter.
const RANDOM_MIN: usize = 20;
/// How the tokens of GitHub, GitLab, Bitbucket and Hugging Face start.
const TOKENS: [&str; 16] = [
    "ghp_",
    "gho_",
    "ghu_",
    "ghs_",
    "ghr_",
    "github_pat_",
    "glpat-",
    "gldt-",
    "glrt-",
    "glptt-",
    "glcbt-",
    "gloas-",
    "ATBB",
    "ATCTT",
    "ATATT",
    "hf_",
];

/// An address to clone, with what it may hold of a login.
#[derive(Clone)]
pub struct CloneAddress(Zeroizing<String>);

impl fmt::Debug for CloneAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("CloneAddress").field(&self.shown()).finish()
    }
}

impl CloneAddress {
    /// `normalizePastedCloneUrl`: `owner/name` is on GitHub, and the address of a repository's
    /// page, copied from a browser, is that of the repository. Pluto: one copied with its
    /// `git clone` goes without it. `None` when nothing is typed.
    pub fn typed(text: &str) -> Option<Self> {
        let text = without_command(text.trim());
        if text.is_empty() {
            return None;
        }
        let address = if is_shorthand(text) {
            let end = if text.ends_with(".git") { "" } else { ".git" };
            format!("https://github.com/{text}{end}")
        } else {
            repository_of_page(text).unwrap_or_else(|| text.to_owned())
        };
        Some(Self(Zeroizing::new(address)))
    }

    /// `getDefaultCloneUrl` of what `sourceControl.lookupRepository` found on GitHub.
    pub fn found(repository: &Value) -> Option<Self> {
        let url = repository["url"].as_str()?.trim();
        (!url.is_empty()).then(|| Self::known(url))
    }

    /// An address as the server wrote it.
    pub fn known(url: &str) -> Self {
        Self(Zeroizing::new(url.to_owned()))
    }

    /// The address whole, for the server alone.
    pub fn whole(&self) -> &str {
        &self.0
    }

    /// The address without what may be a login or a token.
    pub fn shown(&self) -> String {
        clean(&self.0).shown
    }

    /// Whether it may hold a password or a token, which git then keeps in the clone's configuration.
    pub fn holds_secret(&self) -> bool {
        !clean(&self.0).secrets.is_empty()
    }

    /// `getCloneDirectoryPath`: the folder a clone gets below its base, `<repository>`, or
    /// `<host>/<owner>/<repository>` with `by_host` (T3's `ghqCloneLayout`). Empty when the address
    /// names no repository.
    pub fn directory(&self, by_host: bool) -> String {
        // From what is shown: a folder's name is.
        let shown = self.shown();
        let whole = by_host && !shown.contains(HIDDEN);
        let nested = whole.then(|| host_directory(&shown)).flatten();
        let name = nested.unwrap_or_else(|| directory_name(&shown));
        if name.contains(HIDDEN) {
            return String::new();
        }
        name
    }

    /// `text`, an answer of the server, without what the address holds of a login.
    pub fn scrub(&self, text: &str) -> String {
        let cleaned = clean(&self.0);
        let mut text = match self.whole().trim() {
            "" => text.to_owned(),
            whole => text.replace(whole, &cleaned.shown),
        };
        let mut secrets = cleaned.secrets;
        // The longest first: a shorter one may be a part of it.
        secrets.sort_by_key(|secret| std::cmp::Reverse(secret.len()));
        for secret in secrets {
            text = text.replace(secret, HIDDEN);
            text = text.replace(percent_decode(secret).as_str(), HIDDEN);
        }
        without_logins(&text)
    }
}

/// `text` without the `git clone` in front of an address copied from a page.
fn without_command(text: &str) -> &str {
    let after = |text: &'_ str, word: &str| {
        let rest = text.strip_prefix(word)?;
        let start = rest.trim_start();
        (start.len() < rest.len()).then_some(rest.len() - start.len() + word.len())
    };
    let Some(clone) = after(text, "git") else {
        return text;
    };
    let address = after(&text[clone..], "clone");
    address.map_or(text, |address| &text[clone + address..])
}

/// `REPOSITORY_SHORTHAND`: `owner/name`.
fn is_shorthand(text: &str) -> bool {
    let Some((owner, name)) = text.split_once('/') else {
        return false;
    };
    owner.len() <= 39
        && owner.starts_with(|c: char| c.is_ascii_alphanumeric())
        && owner.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        && !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

/// `INCOMPLETE_GITHUB_OWNER_PATH`: an owner whose repository is not typed yet, `owner/`.
pub fn misses_repository(text: &str) -> bool {
    let text = text.trim();
    let owner = text.trim_end_matches('/');
    owner.len() < text.len()
        && owner.len() <= 39
        && owner.starts_with(|c: char| c.is_ascii_alphanumeric())
        && owner
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
}

/// `repositoryUrlFromPage`: the repository whose page `url` is, on GitHub, Bitbucket, and any
/// GitLab. Its login and port stay: a private clone needs them.
fn repository_of_page(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    if !matches!(scheme, "http" | "https") {
        return None;
    }
    let (authority, rest) = rest.split_once('/')?;
    let path = rest.split(['?', '#']).next().unwrap_or_default();
    let host = authority.rsplit('@').next().unwrap_or_default();
    let host = host.split(':').next().unwrap_or_default().to_lowercase();
    let on = |name: &str| host.split('.').any(|label| label == name);
    let segments: Vec<&str> = path.split('/').collect();
    let pages: &[&str] = if on("github") {
        &["tree", "blob", "pull", "issues", "commit"]
    } else if on("bitbucket") {
        &["src", "pull-requests", "commits"]
    } else {
        &[]
    };
    let depth = match segments.as_slice() {
        [owner, name, page, below, ..]
            if !owner.is_empty()
                && !name.is_empty()
                && !below.is_empty()
                && pages.contains(page) =>
        {
            2
        }
        // GitLab puts its pages below `/-/`, however deep the group.
        _ => segments
            .iter()
            .position(|segment| *segment == "-")
            .filter(|at| *at >= 2 && *at + 1 < segments.len())
            .filter(|at| segments[..*at].iter().all(|segment| !segment.is_empty()))?,
    };
    let repository = segments[..depth].join("/");
    Some(format!("{scheme}://{authority}/{repository}"))
}

/// The two halves of git's `<helper>::<address>`.
fn helper(address: &str) -> Option<(&str, &str)> {
    let (name, _) = address.split_once("::")?;
    let is_name = name.starts_with(|c: char| c.is_ascii_alphabetic())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'));
    is_name.then(|| address.split_at(name.len() + 2))
}

/// The scheme of `address`, with its `://`, and what follows.
fn scheme(address: &str) -> Option<(&str, &str)> {
    let (name, _) = address.split_once("://")?;
    let is_name = name.starts_with(|c: char| c.is_ascii_alphabetic())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'));
    is_name.then(|| address.split_at(name.len() + 3))
}

/// Whether git reaches an address of this scheme, or of none, over SSH. It compares them exactly.
fn over_ssh(scheme: &str) -> bool {
    matches!(scheme, "" | "ssh://" | "git+ssh://" | "ssh+git://")
}

/// Whether `text` starts like the tokens of a known service.
fn is_known_token(text: &str) -> bool {
    text.len() >= 12 && TOKENS.iter().any(|start| text.starts_with(start))
}

/// Whether `text`, of `min` letters or more, looks drawn at random.
fn looks_random(text: &str, min: usize) -> bool {
    text.len() >= min
        && text.contains(|c: char| c.is_ascii_digit())
        && text.contains(|c: char| c.is_ascii_alphabetic())
}

/// Where the last `@` of `text` is, escaped or not, and its length.
fn last_at(text: &str) -> Option<(usize, usize)> {
    let plain = text.rfind('@').map(|at| (at, 1));
    let escaped = text.rfind("%40").map(|at| (at, 3));
    plain.max(escaped)
}

/// A path of the server, which holds no login: git reads its `@` as that of any name.
fn is_local(text: &str) -> bool {
    let start = text.get(..8).unwrap_or_default();
    let path = if start.eq_ignore_ascii_case("file:///") {
        &text[7..]
    } else if is_windows_drive(text) {
        &text[2..]
    } else {
        text
    };
    let login = last_at(path).is_some_and(|(at, _)| path[..at].contains([':', '%']));
    (path.len() < text.len()
        || path.starts_with(['/', '~', '\\'])
        || path.starts_with("./")
        || path.starts_with("../"))
        && !path.contains("//")
        && !login
}

/// The user of `user@host:path`, the one form without a scheme that git takes, when it holds
/// nothing else.
fn scp_user(text: &str) -> Option<&str> {
    let (user, place) = text.split_once('@')?;
    let (_, path) = host_of(place)?;
    let plain = !user.is_empty()
        && !user.contains([':', '/', '\\', '=', '%'])
        && !is_token(user)
        && last_at(place).is_none()
        && path.starts_with(':');
    plain.then_some(user)
}

/// Whether the user of an SSH address looks like a token rather than a name.
fn is_token(user: &str) -> bool {
    let mixed = user.contains(|c: char| c.is_ascii_uppercase());
    let min = if mixed { TOKEN_MIN } else { RANDOM_MIN };
    looks_random(user, min)
}

/// An address as it may be shown, and what may be secret in the rest.
#[derive(Default)]
struct Cleaned<'a> {
    shown: String,
    secrets: Vec<&'a str>,
}

/// Every address shown goes through here (T3's `withoutRemoteUrlCredentials`, which leaves out what
/// a remote can carry as a login, and keeps the user of an SSH address). Unlike T3's, it takes no
/// address for well written: what it cannot tell from a password or a token is hidden.
fn clean(text: &str) -> Cleaned<'_> {
    let mut cleaned = Cleaned::default();
    let text = without_command(text.trim());
    let words = text.split_whitespace();
    if is_local(text) || words.clone().nth(1).is_none() {
        cleaned.address(text);
        return cleaned;
    }
    // A command: its options may hold anything.
    for word in words {
        if word.contains("://") || last_at(word).is_some() {
            cleaned.space();
            cleaned.address(word);
        } else if !cleaned.shown.ends_with(HIDDEN) {
            cleaned.space();
            cleaned.hide(word);
        } else {
            cleaned.secret(word);
        }
    }
    cleaned
}

impl<'a> Cleaned<'a> {
    fn space(&mut self) {
        if !self.shown.is_empty() {
            self.shown.push(' ');
        }
    }

    /// Shows `text`, but for the tokens known by their names.
    fn show(&mut self, text: &'a str) {
        let in_token = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_');
        for piece in text.split_inclusive(|c| !in_token(c)) {
            let word = piece.trim_end_matches(|c| !in_token(c));
            if is_known_token(word) {
                self.shown.push_str(HIDDEN);
                self.secrets.push(word);
                self.shown.push_str(&piece[word.len()..]);
            } else {
                self.shown.push_str(piece);
            }
        }
    }

    /// Hides `text`, a login or what may hold one.
    fn hide(&mut self, text: &'a str) {
        self.shown.push_str(HIDDEN);
        self.secret(text);
    }

    /// Keeps, of a `text` that is not shown, what an error may hold of it.
    fn secret(&mut self, text: &'a str) {
        let login = text.rsplit("//").next().unwrap_or_default();
        let marks = [":", "%3A", "%3a"].into_iter();
        // A password may hold the mark that ends the user's name.
        let passwords = marks.flat_map(|mark| [login.split_once(mark), login.rsplit_once(mark)]);
        let passwords = passwords.flatten().map(|(_, password)| password);
        let pieces = text.split([':', '/', '\\', '@', '=', '&', '?', '#', '%']);
        let pieces = pieces.filter(|piece| piece.len() >= TOKEN_MIN);
        let secrets = [text].into_iter().chain(passwords).chain(pieces);
        self.secrets
            .extend(secrets.filter(|secret| !secret.is_empty()));
    }

    fn address(&mut self, text: &'a str) {
        if is_local(text) {
            return self.show(text);
        }
        if let Some((name, inner)) = helper(text) {
            self.show(name);
            return self.address(inner);
        }
        if let Some((scheme, rest)) = scheme(text) {
            self.shown.push_str(scheme);
            return self.remote(rest, over_ssh(scheme));
        }
        if let Some(user) = scp_user(text) {
            self.show(&text[..=user.len()]);
            return self.path(&text[user.len() + 1..], true);
        }
        if let Some((at, mark)) = last_at(text) {
            self.hide(&text[..at]);
            self.shown.push('@');
            return self.path(&text[at + mark..], false);
        }
        let nested = scheme_at(text).filter(|start| *start > 0);
        if let Some(start) = nested {
            // Anything may be named before an address: `url=`, a quote.
            self.hide(&text[..start]);
            return self.address(&text[start..]);
        }
        self.path(text, true);
    }

    /// What follows a scheme. A login may contain `@`, `#` and `?`: the last `@` ends it.
    fn remote(&mut self, rest: &'a str, over_ssh: bool) {
        let Some((at, mark)) = last_at(rest) else {
            return self.place(rest, over_ssh);
        };
        let login = &rest[..at];
        let place = &rest[at + mark..];
        // Not where git reads a login: this may be a password with a slash in it, an address in
        // another's, or only a name in a path. Or it is hidden already.
        if login.contains(['/', '\\']) || login == HIDDEN {
            self.hide(login);
            self.shown.push('@');
            return self.place(place, over_ssh);
        }
        let (user, password) = login.split_once(':').unwrap_or((login, ""));
        self.secret(password);
        if over_ssh && !user.is_empty() {
            if is_token(user) {
                self.hide(user);
            } else {
                self.show(user);
            }
            self.shown.push('@');
        } else if user.len() >= TOKEN_MIN {
            self.secret(user);
        }
        self.place(place, over_ssh);
    }

    /// The host and the path of an address, once its login is cut off.
    fn place(&mut self, place: &'a str, over_ssh: bool) {
        let end = place.find(['/', '\\', '?', '#']).unwrap_or(place.len());
        let (host, path) = place.split_at(end);
        let after = host.rsplit_once(']').map_or(host, |(_, after)| after);
        let port = after.split_once(':').map_or("", |(_, port)| port);
        if port.bytes().all(|b| b.is_ascii_digit()) {
            self.show(host);
        } else {
            // No port: a login whose `@` is missing.
            self.hide(host);
        }
        self.path(path, over_ssh);
    }

    /// The path of an address, its query and its fragment, which `lenient` keeps when they look
    /// harmless: over SSH, `?` and `#` are letters of a path like the others.
    fn path(&mut self, path: &'a str, lenient: bool) {
        let end = path.find(['?', '#']).unwrap_or(path.len());
        let (names, mut rest) = path.split_at(end);
        match scheme_at(names) {
            // An address in another's, as a mirror's are.
            Some(start) => {
                self.show(&names[..start]);
                self.address(&names[start..]);
            }
            None => self.show(names),
        }
        while !rest.is_empty() {
            let end = rest[1..].find(['?', '#']).map_or(rest.len(), |at| at + 1);
            let (piece, after) = rest.split_at(end);
            let text = &piece[1..];
            let word = |c: char| c.is_ascii_lowercase() || c == '-';
            let harmless = if lenient {
                let mut names = text.split(['/', '.']);
                !text.contains('=') && !names.any(|name| looks_random(name, TOKEN_MIN))
            } else {
                piece.starts_with('#') && text.chars().all(word)
            };
            if harmless {
                self.show(piece);
            } else {
                self.values(text);
            }
            rest = after;
        }
    }

    /// The values of a query that is not shown.
    fn values(&mut self, query: &'a str) {
        for pair in query.split('&') {
            let (key, value) = pair.split_once('=').unwrap_or(("", pair));
            let key = key.to_ascii_lowercase();
            let names = [
                "token",
                "key",
                "secret",
                "pass",
                "auth",
                "sig",
                "credential",
            ];
            let named = names.iter().any(|name| key.contains(name)) && !value.is_empty();
            if named || value.len() >= TOKEN_MIN {
                self.secret(value);
            }
        }
    }
}

/// Where the first address with a scheme starts in `text`.
fn scheme_at(text: &str) -> Option<usize> {
    let mark = text.find("://")?;
    let named = |c: char| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-');
    let before = text[..mark].trim_end_matches(named).len();
    // A name starts with a letter.
    let name = &text[before..mark];
    let digits = name.len()
        - name
            .trim_start_matches(|c: char| !c.is_ascii_alphabetic())
            .len();
    (digits < name.len()).then_some(before + digits)
}

/// `text` with every address in it as it may be shown.
pub fn without_logins(text: &str) -> String {
    const QUOTES: [char; 5] = ['\'', '"', '`', '(', '<'];
    let mut out = String::with_capacity(text.len());
    for piece in text.split_inclusive(char::is_whitespace) {
        let word = piece.trim_end();
        // Neither `me@example.com` nor `git@github.com:a/b` has one.
        let login = || last_at(word).is_some_and(|(at, _)| word[..at].contains([':', '/', '%']));
        let quoted = || word.len() - word.trim_start_matches(QUOTES).len();
        let Some(start) = scheme_at(word).or_else(|| login().then(quoted)) else {
            out.push_str(piece);
            continue;
        };
        // The punctuation that follows the address is the sentence's.
        let ends = ['\'', '"', '`', ':', ',', '.', ')', ';', '>'];
        let address = word[start..].trim_end_matches(ends);
        out.push_str(&piece[..start]);
        out.push_str(&clean(address).shown);
        out.push_str(&piece[start + address.len()..]);
    }
    out
}

/// What `parseCloneUrl` reads of an address over SSH or HTTP.
struct Remote<'a> {
    over_ssh: bool,
    /// `user@host:path`, whose path git sends as it is written.
    scp: bool,
    host: &'a str,
    path: &'a str,
}

fn is_windows_drive(text: &str) -> bool {
    match text.as_bytes() {
        [drive, b':'] | [drive, b':', b'/' | b'\\', ..] => drive.is_ascii_alphabetic(),
        _ => false,
    }
}

/// A host at the start of `text`, an IPv6 one in its brackets, and what follows.
fn host_of(text: &str) -> Option<(&str, &str)> {
    let end = if text.starts_with('[') {
        text.find(']')? + 1
    } else {
        text.find([':', '/']).unwrap_or(text.len())
    };
    let (host, rest) = text.split_at(end);
    let inside = host.trim_start_matches('[').trim_end_matches(']');
    let valid = !inside.is_empty()
        && !inside.contains(|c: char| c.is_whitespace() || matches!(c, '[' | ']' | '@' | '/'));
    valid.then_some((host, rest))
}

fn parse(address: &str) -> Option<Remote<'_>> {
    if is_windows_drive(address) {
        return None;
    }
    if let Some((scheme, rest)) = address.split_once("://") {
        let over_ssh = scheme == "ssh";
        if !over_ssh && !matches!(scheme, "http" | "https") {
            return None;
        }
        let (authority, path) = rest.split_once('/')?;
        let (host, port) = host_of(authority.rsplit('@').next()?)?;
        let number = port.strip_prefix(':').unwrap_or_default();
        let has_port = !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit());
        return ((port.is_empty() || has_port) && !path.is_empty()).then_some(Remote {
            over_ssh,
            scp: false,
            host,
            path,
        });
    }
    let after_user = address
        .split_once('@')
        .filter(|(user, _)| !user.is_empty())
        .filter(|(user, _)| !user.contains(|c: char| c == '/' || c.is_whitespace()))
        .map(|(_, rest)| rest);
    let scp = |text| {
        let (host, rest) = host_of(text)?;
        let path = rest.strip_prefix(':')?;
        (!path.is_empty() && !path.starts_with("//")).then_some((host, path))
    };
    let (host, path) = after_user.and_then(scp).or_else(|| scp(address))?;
    Some(Remote {
        over_ssh: true,
        scp: true,
        host,
        path,
    })
}

/// `withoutScpQuery`: git sends the path of `host:path` as it is, but one copied from a browser may
/// end with a query. What is shown keeps none with a value: only the last `?` may start one.
fn without_scp_query(path: &str) -> &str {
    let query = path.rsplit_once('?');
    let query = query.filter(|(_, tail)| !tail.trim_end_matches('/').contains('/'));
    query.map_or(path, |(before, _)| before)
}

/// `getCloneDirectoryName`: the last part of an address as it is shown, or empty when it names no
/// repository.
fn directory_name(address: &str) -> String {
    let address = address.trim();
    let local = !address.contains("://")
        && (address.starts_with(['/', '~', '\\'])
            || address.starts_with("./")
            || address.starts_with("../")
            || is_windows_drive(address));
    let remote = parse(address);
    let bare = match &remote {
        _ if local => address,
        Some(remote) if remote.scp => without_scp_query(address),
        Some(remote) if remote.over_ssh => address.split('?').next().unwrap_or_default(),
        _ => address.split(['?', '#']).next().unwrap_or_default(),
    };
    let scheme = bare.split_once("://");
    let has_host = scheme.is_some() && !bare.to_ascii_lowercase().starts_with("file:///")
        || !local && remote.as_ref().is_some_and(|remote| remote.scp) && bare.contains('@');
    let path = scheme.map_or(bare, |(_, path)| path);
    let segments: Vec<&str> = path
        .split(['/', '\\', ':'])
        .map(str::trim)
        .filter(|segment| !segment.is_empty())
        .collect();
    let last = segments.last().copied().unwrap_or_default();
    let port = segments.len() == 2 && last.bytes().all(|b| b.is_ascii_digit());
    if has_host && (segments.len() < 2 || port) {
        return String::new();
    }
    let name = last.strip_suffix(".git").unwrap_or(last);
    if matches!(name, "." | "..") {
        return String::new();
    }
    name.to_owned()
}

/// Whether a folder of this name stays where it is made, on any system (`UNSAFE_SEGMENT`,
/// `WINDOWS_DEVICE_NAME`).
fn is_safe_folder(name: &str) -> bool {
    let unsafe_char =
        |c: char| c.is_control() || matches!(c, '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|');
    let stem = name.split('.').next().unwrap_or_default();
    let stem = stem.trim_end_matches(' ').to_lowercase();
    let numbered = |prefix: &str| {
        let number = stem.strip_prefix(prefix).map(|rest| rest.chars());
        number.is_some_and(|mut rest| {
            let digit = |c: char| c.is_ascii_digit() || matches!(c, '\u{b9}' | '\u{b2}' | '\u{b3}');
            rest.next().is_some_and(digit) && rest.next().is_none()
        })
    };
    let device = matches!(
        stem.as_str(),
        "con" | "prn" | "aux" | "nul" | "conin$" | "conout$"
    );
    !name.is_empty()
        && !name.contains(unsafe_char)
        && !name.ends_with([' ', '.'])
        && !device
        && !numbered("com")
        && !numbered("lpt")
}

/// `cloneUrlRepositoryPath`: the `<host>/<owner>/<repository>` folders ghq clones into. `None` for
/// an address without a host, and when a folder could leave the base.
fn host_directory(address: &str) -> Option<String> {
    let remote = parse(address)?;
    let path = if remote.scp {
        without_scp_query(remote.path).to_owned()
    } else {
        let marks: &[char] = if remote.over_ssh { &['?'] } else { &['?', '#'] };
        let path = remote.path.split(marks).next().unwrap_or_default();
        let decoded = percent_decode(path);
        // An escape that is not text stays as it is written: no name comes from it.
        if decoded == path && has_escape(path) {
            return None;
        }
        decoded
    };
    let mut segments = vec![remote.host];
    segments.extend(path.split('/').filter(|segment| !segment.is_empty()));
    if segments.len() < 2 {
        return None;
    }
    if let Some(last) = segments.last_mut() {
        *last = last.strip_suffix(".git").unwrap_or(last);
    }
    let safe = segments.iter().all(|segment| is_safe_folder(segment));
    safe.then(|| segments.join("/"))
}

fn has_escape(path: &str) -> bool {
    path.match_indices('%').any(|(at, _)| {
        let digits = path.as_bytes().get(at + 1..at + 3);
        digits.is_some_and(|digits| digits.iter().all(u8::is_ascii_hexdigit))
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn typed(text: &str) -> CloneAddress {
        CloneAddress::typed(text).expect("an address")
    }

    fn name(text: &str) -> String {
        typed(text).directory(false)
    }

    #[test]
    fn logins_are_left_out_like_upstream() {
        for (whole, shown) in [
            (
                "https://user:pa@ss@git.example.com/repo.git?token=1",
                "https://git.example.com/repo.git",
            ),
            (
                "ssh://git@git.example.com/repo.git",
                "ssh://git@git.example.com/repo.git",
            ),
            (
                "ssh://git:pa@ss@git.example.com:2222/repo.git",
                "ssh://git@git.example.com:2222/repo.git",
            ),
            (
                "git+ssh://git:secret@git.example.com/repo.git",
                "git+ssh://git@git.example.com/repo.git",
            ),
            (
                "notssh://token@git.example.com/repo.git",
                "notssh://git.example.com/repo.git",
            ),
            (
                "ftp://git.example.com/repo.git?token=1",
                "ftp://git.example.com/repo.git",
            ),
            (
                "https://user:pa#ss@git.example.com/repo.git",
                "https://git.example.com/repo.git",
            ),
            (
                "ssh://git:pa?ss@git.example.com/repo.git",
                "ssh://git@git.example.com/repo.git",
            ),
            (
                "  https://user:secret@git.example.com/repo.git",
                "https://git.example.com/repo.git",
            ),
            (
                "https://git.example.com/repo.git?a=1#readme",
                "https://git.example.com/repo.git#readme",
            ),
            (
                "git@git.example.com:team/repo.git",
                "git@git.example.com:team/repo.git",
            ),
            (
                "helper::https://user:secret@git.example.com/repo.git",
                "helper::https://git.example.com/repo.git",
            ),
            (
                "https://user:secret@git.example.com",
                "https://git.example.com",
            ),
        ] {
            assert_eq!(clean(whole).shown, shown, "{whole}");
        }
    }

    /// Where upstream shows more, or shows a password.
    #[test]
    fn what_may_be_a_login_is_hidden() {
        for (whole, shown) in [
            (
                "ssh://git:secret@git.example.com/repo.git?token=1",
                "ssh://git@git.example.com/repo.git",
            ),
            (
                "git@git.example.com:team/repo.git?token=1",
                "git@git.example.com:team/repo.git",
            ),
            // A login that is not where git reads it: what stands before its `@` goes.
            (
                "https://user:se/cr@et@git.example.com/repo.git",
                "https://•••@git.example.com/repo.git",
            ),
            (
                "https://user:secret/@git.example.com",
                "https://•••@git.example.com",
            ),
            (
                "user:secret@git.example.com/repo.git",
                "•••@git.example.com/repo.git",
            ),
            ("https:/me:secret@h/a", "•••@h/a"),
            ("https//me:secret@h/a", "•••@h/a"),
            ("//me:secret@h/a", "•••@h/a"),
            ("url=https://me:secret@h/a", "•••@h/a"),
            ("https://mirror/https://me:secret@h/a", "https://•••@h/a"),
            ("https://me%3Asecret%40h/a", "https://h/a"),
            ("ext::helper https://me:secret@h/a", "••• https://h/a"),
            // Its `@` is missing, or something stands in place of the port.
            ("https://me:secret/h/a", "https://•••/h/a"),
            ("https://me@h:secret/a", "https://•••/a"),
            (
                "https://mirror/https://me:secret/a",
                "https://mirror/https://•••/a",
            ),
            ("url=https://h/a", "•••https://h/a"),
            // A path may hold an `@`: nothing tells it from the end of a login.
            ("host:team/a@b", "•••@b"),
            ("https://host:8080/@someone/a", "https://•••@someone/a"),
            // A command.
            ("git clone https://me:secret@h/a", "https://h/a"),
            ("-c http.extraHeader=secret https://h/a", "••• https://h/a"),
            // Tokens by their names.
            ("https://h/ghp_0123456789abcdef/a", "https://h/•••/a"),
            ("glpat-0123456789abcdef@h:a", "•••@h:a"),
            ("https://h/a#access_token=secret", "https://h/a"),
            ("https://h/a#Secret-123456", "https://h/a"),
            ("https://h/a?secret", "https://h/a"),
            ("ssh://glpat-abcdefghijkl@h/a", "ssh://•••@h/a"),
            // A login in front of `host:path`, and in a path of the server.
            ("me:secret@h:a", "•••@h:a"),
            ("me%3asecret@h:a", "•••@h:a"),
            ("team\\secret@h:a", "•••@h:a"),
            ("team/secret@h:a", "•••@h:a"),
            ("token=secret@h:a", "•••@h:a"),
            ("/srv/me%3Asecret@h/a", "•••@h/a"),
            ("git@h:a#Secret-123456", "git@h:a"),
        ] {
            assert_eq!(clean(whole).shown, shown, "{whole}");
        }
        for plain in [
            "git@github.com:me/x.git",
            "github.com:me/x.git",
            "ssh://git@h:22/team#1/spec#2026.git",
            "git@h:team/what?.git",
            "https://[::1]:80/a",
            "https://mirror/https://h/a",
            "/srv/a@b.git",
            "/srv/my work/a.git",
            "~/a@b",
            "../a@b",
            "C:\\a@b",
            "file:///srv/a@b.git",
            "file://host/srv/a.git",
            "",
        ] {
            let cleaned = clean(plain);
            assert_eq!(cleaned.shown, plain);
            assert!(cleaned.secrets.is_empty(), "{plain}");
        }
    }

    #[test]
    fn an_address_never_shows_its_secret() {
        let shorter = json!({"url": "https://someone:hunter2@example.com/a/b"});
        for address in [
            typed("https://someone:hunter2@example.com/a/b.git"),
            typed("https://hunter2hunter2@example.com/a/b.git"),
            typed("https://example.com/a/b.git?private_token=hunter2hunter2"),
            typed("https://someone:hunter2@github.com/a/b/tree/main"),
            typed("https://someone:hunter2@example.com"),
            typed("someone:hunter2@example.com/a/b"),
            typed("https://hunter2hunter2:x-oauth-basic@example.com/a/b"),
            typed("https://example.com?access_token=hunter2hunter2"),
            typed("helper::https://someone:hunter2@example.com/a/b"),
            CloneAddress::found(&shorter).expect("an address"),
            typed("git clone https://someone:hunter2@example.com/a/b.git"),
            typed("git  clone --depth 1 https://someone:hunter2@example.com/a/b.git b"),
            typed("https://mirror.example/https://someone:hunter2@example.com/a/b"),
            typed("https:/someone:hunter2@example.com/a/b.git"),
            typed("https//someone:hunter2@example.com/a/b.git"),
            typed("https:someone:hunter2@example.com/a/b.git"),
            typed("url=https://someone:hunter2@example.com/a/b.git"),
            typed("\"https://someone:hunter2@example.com/a/b.git\""),
            typed("https://someone:12/hunter2hunter2@example.com/a/b.git"),
            typed("https://hunter2hunter2/hunter2hunter2@example.com/a/b.git"),
            typed("https://someone:hunter2/example.com/a/b.git"),
            typed("https://someone%3Ahunter2%40example.com/a/b.git"),
            typed("https://example.com/a/b.git#access_token=hunter2hunter2"),
            typed("https://example.com/a/b.git?token=hunter2"),
            typed("ssh://git@example.com/a/b.git?token=hunter2hunter2"),
            typed("git@example.com:a/b.git?token=hunter2hunter2"),
            typed("git@example.com:a/b.git#hunter2hunter2"),
            typed("example.com:a/b.git?token=hunter2hunter2"),
            typed("ext::git-remote-https https://someone:hunter2@example.com/a/b"),
            typed("-c http.extraHeader=hunter2hunter2 https://example.com/a/b"),
            typed("https:\\\\someone:hunter2@example.com\\a"),
        ] {
            assert!(address.whole().contains("hunter2"));
            assert!(address.holds_secret(), "{address:?}");
            let answer = format!("fatal: {} refused hunter2hunter2", address.whole());
            for text in [
                address.shown(),
                format!("{address:?}"),
                address.directory(false),
                address.directory(true),
                address.scrub(&answer),
                // As git writes it, on a server that does not clean it.
                address.scrub(
                    "Authentication failed for 'https://someone:hunter2@example.com/a/b.git/'",
                ),
            ] {
                let hidden = !text.contains("hunter2");
                assert!(hidden, "{}: {text}", address.whole());
            }
        }
        for plain in [
            "https://github.com/a/b.git?ref=main",
            "https://bob@example.com/a/b.git",
            "https://host.example:8080/a.git#readme",
            "someone-deploying@github.com:a/b.git",
            "ssh://someone-deploying@github.com/a/b.git",
            "git clone git@github.com:a/b.git",
            "a/b",
            "/srv/a.git",
        ] {
            assert!(!typed(plain).holds_secret(), "{plain}");
        }
    }

    /// However a login is written, and whatever stands before it.
    #[test]
    fn no_way_to_write_a_login_shows_it() {
        const SECRET: &str = "hunter2-Token";
        let before = [
            "",
            "git clone ",
            "git clone -b main ",
            "url=",
            "'",
            "https://mirror.example/",
            "ssh://git@mirror.example/",
            "git@mirror.example:",
            "https://mirror.example/?of=",
            "https://mirror.example/a#",
            "helper::",
            "/srv/",
        ];
        let schemes = [
            "https://",
            "HTTP://",
            "https:/",
            "https//",
            "https:",
            "https:\\\\",
            "//",
            "ssh://",
            "git+ssh://",
            "ftp://",
            "h2+tls://",
            "",
        ];
        let logins = [
            "me:SECRET@",
            ":SECRET@",
            "me:SECRET:x-oauth@",
            "me:12/SECRET@",
            "me:SECRET/3@",
            "me:SECRET/@",
            "me:a@SECRET@",
            "me%3ASECRET@",
            "me:SECRET%40",
            "me@corp.example:SECRET@",
            "oauth2/SECRET@",
        ];
        for before in before {
            for scheme in schemes {
                // `/srv/oauth2/name@host` is a path like any other.
                if (before, scheme) == ("/srv/", "") {
                    continue;
                }
                for login in logins {
                    for host in ["h.example/a/b.git", "h.example:8080/a", "h.example"] {
                        let login = login.replace("SECRET", SECRET);
                        let address = format!("{before}{scheme}{login}{host}");
                        let address = typed(&address);
                        let error = format!("no {} ({SECRET})", address.whole());
                        for text in [
                            address.shown(),
                            address.directory(false),
                            address.directory(true),
                            address.scrub(&error),
                            without_logins(&format!("no '{}'.", address.whole())),
                        ] {
                            let whole = address.whole();
                            assert!(!text.contains(SECRET), "{whole} shows {text}");
                        }
                        assert!(address.holds_secret(), "{}", address.whole());
                        // What is hidden stays so, and is not taken for another login.
                        let shown = address.shown();
                        assert_eq!(clean(&shown).shown, shown, "{}", address.whole());
                    }
                }
            }
        }
    }

    #[test]
    fn nothing_typed_is_too_odd_to_read() {
        let pieces = [
            "git clone ",
            "https://",
            "ssh://",
            "file:///",
            "C:\\",
            "::",
            ":",
            "/",
            "\\",
            "@",
            "%40",
            "%",
            "?",
            "#",
            "=",
            "[",
            "]",
            " ",
            ".git",
            "a",
            "\u{e9}",
            HIDDEN,
        ];
        for first in pieces {
            for second in pieces {
                for third in pieces {
                    let text = format!("{first}{second}{third}\u{e9}");
                    let address = typed(&text);
                    address.directory(true);
                    address.scrub(&text);
                    assert_eq!(clean(&address.shown()).shown, address.shown(), "{text}");
                }
            }
        }
    }

    #[test]
    fn an_error_keeps_its_words() {
        let address = typed("https://git:s%23cret@example.com/a/git.git");
        assert_eq!(
            address.scrub(
                "git could not read s#cret from https://git:s%23cret@example.com/a/git.git."
            ),
            "git could not read \u{2022}\u{2022}\u{2022} from https://example.com/a/git.git."
        );
        assert_eq!(
            without_logins("See ftp://u:p@h/x?k=v), then 'https://a:b@h/y': no. \u{e9}https://t@h"),
            "See ftp://h/x), then 'https://h/y': no. \u{e9}https://h"
        );
        assert_eq!(
            without_logins("denied to 'me:secret@h/a': ask git@h:a, at 12:30"),
            "denied to '•••@h/a': ask git@h:a, at 12:30"
        );
        assert_eq!(without_logins(" nothing  here\n"), " nothing  here\n");
        // The password is a part of the name.
        let address = typed("https://hunter22-and-more:hunter22@h/a");
        assert_eq!(address.scrub("no hunter22-and-more"), "no •••");
    }

    #[test]
    fn what_is_typed_becomes_a_clone_address_like_upstream() {
        for (text, address) in [
            ("imputnet/helium", "https://github.com/imputnet/helium.git"),
            (
                "  pingdotgg/t3code.git ",
                "https://github.com/pingdotgg/t3code.git",
            ),
            (
                "https://gitlab.com/group/project.git",
                "https://gitlab.com/group/project.git",
            ),
            (
                "git@github.com:owner/repo.git",
                "git@github.com:owner/repo.git",
            ),
            ("group/subgroup/project", "group/subgroup/project"),
            ("git clone  owner/repo", "https://github.com/owner/repo.git"),
            (
                "git clone git@github.com:owner/repo.git",
                "git@github.com:owner/repo.git",
            ),
            ("/srv/git/repo.git", "/srv/git/repo.git"),
            (
                "https://github.com/pingdotgg/t3code/tree/main",
                "https://github.com/pingdotgg/t3code",
            ),
            (
                "https://github.com/pingdotgg/pull/pull/3/files",
                "https://github.com/pingdotgg/pull",
            ),
            (
                "https://github.com/pingdotgg/t3code/issues",
                "https://github.com/pingdotgg/t3code/issues",
            ),
            (
                "https://gitlab.com/a/b/c/-/tree/main?x=1#y",
                "https://gitlab.com/a/b/c",
            ),
            (
                "https://bitbucket.org/workspace/pull-requests",
                "https://bitbucket.org/workspace/pull-requests",
            ),
            (
                "https://alice:example@bitbucket.org:8443/workspace/repo/src/master/",
                "https://alice:example@bitbucket.org:8443/workspace/repo",
            ),
            (
                "https://scm.example.test/acme/tools/src/branch/worker.git",
                "https://scm.example.test/acme/tools/src/branch/worker.git",
            ),
        ] {
            assert_eq!(typed(text).whole(), address);
        }
        assert!(CloneAddress::typed("  ").is_none());
        assert!(CloneAddress::found(&json!({"url": " "})).is_none());
        assert!(CloneAddress::found(&json!(null)).is_none());
    }

    #[test]
    fn the_folder_is_named_like_upstream() {
        for (address, folder) in [
            ("https://github.com/owner/repo.git", "repo"),
            ("https://github.com/owner/repo/", "repo"),
            ("git@github.com:owner/repo.git", "repo"),
            ("ssh://git@github.com:22/owner/repo.git", "repo"),
            ("https://dev.azure.com/org/project/_git/repo", "repo"),
            ("https://github.com/owner/repo.git?ref=main#readme", "repo"),
            ("/srv/git/repo.git", "repo"),
            ("C:\\src\\repo.git", "repo"),
            ("git@github.com:repo.git", "repo"),
            ("git@forge.example:team/spec#2026.git", "spec#2026"),
            ("forge.example:team#1/spec.git", "spec"),
            (
                "ssh://git@forge.example:2222/team#1/spec#2026.git?ref=main",
                "spec#2026",
            ),
            ("ssh://git@forge.example/repos#2026/..", ""),
            ("ssh://git@forge.example/repos#2026/...git", ""),
            ("/srv/git/firmware#2.git", "firmware#2"),
            ("~/git/what?.git", "what?"),
            ("../firmware#2.git", "firmware#2"),
            ("github.com:owner/repo.git?ref=main", "repo"),
            ("github.com:owner/repo?branch=a/b.git", "repo"),
            ("forge.example:what?/repo.git", "repo"),
            ("forge.example:team/repo?main/", "repo"),
            ("https://github.com", ""),
            ("https://github.com:8080", ""),
            ("host:\u{e9}quipe/d\u{e9}p\u{f4}t.git", "d\u{e9}p\u{f4}t"),
            // Nothing is named from what is hidden.
            ("https://mirror/https://me:secret@h/team/repo", "repo"),
            ("host:team/secret@b", ""),
        ] {
            assert_eq!(name(address), folder, "{address}");
        }
    }

    #[test]
    fn the_folders_by_host_never_leave_the_base() {
        let path = |text: &str| host_directory(text).unwrap_or_default();
        for (address, folder) in [
            ("https://github.com/acme/repo.git", "github.com/acme/repo"),
            (
                "ssh://git@gitlab.com:2222/group/sub/repo.git",
                "gitlab.com/group/sub/repo",
            ),
            (
                "https://host.example/Research%20Tools/r%C3%A9sum%C3%A9.git",
                "host.example/Research Tools/r\u{e9}sum\u{e9}",
            ),
            (
                "https://host.example/team/repo%2520name.git",
                "host.example/team/repo%20name",
            ),
            (
                "git@forge.example:team#1/spec#2026.git",
                "forge.example/team#1/spec#2026",
            ),
            (
                "ssh://git@forge.example/team/spec#100%.git",
                "forge.example/team/spec#100%",
            ),
            (
                "git@host.example:team/repo%20name.git",
                "host.example/team/repo%20name",
            ),
            ("https://u:p@host.example/a/b", "host.example/a/b"),
        ] {
            assert_eq!(path(address), folder, "{address}");
        }
        for address in [
            "C:/repos/project.git",
            "/srv/git/repo.git",
            "https://host.example/team/%2e%2e/repo.git",
            "https://host.example/team/repo%20.git",
            "https://host.example/team/bad%FF.git",
            "git@host.example:../../repo.git",
            "https://github.com/CON/repo.git",
            "https://github.com/owner/com\u{b9}.git",
            "https://github.com/aux .txt/repo.git",
            "https://nul.txt/owner/repo.git",
            "https://github.com/",
        ] {
            assert_eq!(host_directory(address), None, "{address}");
        }
        // The folder by its name alone stands in.
        assert_eq!(typed("/srv/git/repo.git").directory(true), "repo");
        let hidden = "https://mirror/https://me:secret@h/team/repo";
        assert_eq!(typed(hidden).directory(true), "repo");
    }

    #[test]
    fn an_owner_alone_is_not_a_repository() {
        for incomplete in ["owner/", " my_org// "] {
            assert!(misses_repository(incomplete), "{incomplete}");
        }
        for complete in ["owner/repo", "repo", "https://github.com/", "/", ""] {
            assert!(!misses_repository(complete), "{complete}");
        }
    }
}
