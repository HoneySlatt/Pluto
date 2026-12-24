//! What the pages of a forge have in common, whatever they are about: its people, its labels, the
//! comments left there, and its own words for a proposed change.
//!
//! All of it is written by people the owner did not choose. What is drawn on one line goes through
//! `one_line`, so that a title of a megabyte costs nothing and a character that would not show is
//! named. A word of the server's that this version does not know is kept as it came (`words!`).

use std::borrow::Cow;
use std::cell::RefCell;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use serde_json::Value;
use url::Url;

use crate::http::{self, GetError};
use crate::timeline::parse_time;
use crate::undrawn::named;

/// How much of a text is shown on one line. The forges cut a title at 255 characters or so.
const LINE: usize = 500;
/// `FAILURE_DETAIL_MAX_LENGTH`.
const FAILURE: usize = 320;
/// Where github.com sends whoever asks it for an image pasted in a text: its own store at Amazon,
/// whose name is a stranger's as far as its domain tells. It is no host of the forge's: only an
/// upload's redirect leads there (`Images::follows`), never an address that a text writes.
const GITHUB_UPLOADS: &str = "github-production-user-asset-6210df.s3.amazonaws.com";

/// An enum of the server's words, which keeps the ones it does not know.
macro_rules! words {
    ($(#[$doc:meta])* $name:ident { $($variant:ident = $word:literal),+ $(,)? }) => {
        $(#[$doc])*
        #[derive(Clone, Debug, PartialEq, Eq)]
        pub enum $name {
            $($variant,)+
            /// A word from a later server.
            Unknown(String),
        }

        impl $name {
            pub fn of(word: &str) -> Self {
                match word {
                    $($word => Self::$variant,)+
                    other => Self::Unknown(crate::forge::one_line(other)),
                }
            }

            pub fn word(&self) -> &str {
                match self {
                    $(Self::$variant => $word,)+
                    Self::Unknown(word) => word,
                }
            }
        }
    };
}
pub(crate) use words;

/// What a forge calls a proposed change (`ChangeRequestTerminology`), and its own name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Terms {
    pub short: &'static str,
    pub singular: &'static str,
    /// The forge's name; `None` for one this version does not know.
    pub forge: Option<&'static str>,
}

impl Terms {
    /// By the provider's kind. One left out is GitHub, as in T3.
    pub fn of(provider: &str) -> Self {
        let pull_request = |forge| Self {
            short: "PR",
            singular: "pull request",
            forge: Some(forge),
        };
        match provider {
            "" | "github" => pull_request("GitHub"),
            "forgejo" => pull_request("Forgejo"),
            "gitcafe" => pull_request("GitCafe"),
            "bitbucket" => pull_request("Bitbucket"),
            "azure-devops" => pull_request("Azure DevOps"),
            "gitlab" => Self {
                short: "MR",
                singular: "merge request",
                forge: Some("GitLab"),
            },
            _ => Self {
                short: "change request",
                singular: "change request",
                forge: None,
            },
        }
    }

    /// "Pull request", for the start of a sentence.
    pub fn title(&self) -> String {
        capitalized(self.singular)
    }

    /// "GitHub", or what stands for a forge without a known name.
    pub fn forge_name(&self) -> &'static str {
        self.forge.unwrap_or("its host")
    }
}

/// Whether the forge breaks a line where the text of a comment does. GitHub and Forgejo do.
pub fn breaks_lines(provider: &str) -> bool {
    matches!(provider, "" | "github" | "forgejo" | "gitcafe")
}

/// Where a forge keeps the images of its pages (ADR-0096). Those load by themselves: the forge knows
/// already that the page is read. Any other site would learn when and from where the owner reads,
/// so what it hosts waits for a click.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Images {
    provider: ImagesOf,
    /// The page they are on.
    page: Url,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ImagesOf {
    GitHub,
    GitLab,
    Forgejo,
    /// Nobody has said where this one keeps them: they all wait.
    Another,
}

impl Images {
    /// Of a page at `address` on a forge.
    pub fn of(provider: &str, address: &str) -> Option<Self> {
        let page = Url::parse(address).ok()?;
        let web = matches!(page.scheme(), "http" | "https") && page.has_host();
        let provider = match provider {
            // A GitHub of one's own keeps them elsewhere.
            "" | "github" if page.host_str() == Some("github.com") => ImagesOf::GitHub,
            "gitlab" => ImagesOf::GitLab,
            "forgejo" => ImagesOf::Forgejo,
            _ => ImagesOf::Another,
        };
        web.then_some(Self { provider, page })
    }

    /// Whether the image at `url` is the forge's own. Hosts are compared parsed, whole or by a
    /// suffix that starts with a dot.
    pub fn own(&self, url: &Url) -> bool {
        let scheme =
            url.scheme() == "https" || url.scheme() == "http" && self.page.scheme() == "http";
        // What stands before an `@` reads like a host and is none.
        if !scheme || !url.username().is_empty() || url.password().is_some() {
            return false;
        }
        let Some(host) = url.host_str() else {
            return false;
        };
        match self.provider {
            ImagesOf::GitHub => {
                url.port().is_none()
                    && (host.ends_with(".githubusercontent.com")
                        || host == "github.com" && is_github_upload(url.path()))
            }
            // Another port is another server.
            ImagesOf::GitLab | ImagesOf::Forgejo => {
                self.page.host_str() == Some(host) && self.page.port() == url.port()
            }
            ImagesOf::Another => false,
        }
    }

    /// The address of an image from what the text names it with: GitLab and Forgejo write their
    /// uploads without their host. `None` for what is nowhere on the web, such as another path.
    pub fn address(&self, source: &str) -> Option<Url> {
        let at_forge = |base: &str| {
            let path = format!("{}{source}", base.trim_end_matches('/'));
            self.page.join(&path).ok()
        };
        match self.provider {
            ImagesOf::GitLab if source.starts_with("/uploads/") => {
                // They are below the project: `/group/project/-/merge_requests/1`.
                let path = self.page.path();
                let end = path.find("/-/").or(path.find("/merge_requests/"))?;
                at_forge(&path[..end])
            }
            ImagesOf::Forgejo if source.starts_with("/attachments/") => at_forge(""),
            _ => crate::media::remote_image_url(source),
        }
    }

    /// Fetches one of the forge's own images, from the first address to the last it redirects to:
    /// one that leads out of the forge is `Refused`, and waits for a click. The request names this
    /// client and nothing else: no cookie, no token, no page it comes from.
    pub fn fetch(&self, url: &Url) -> Result<Vec<u8>, GetError> {
        match self.provider {
            ImagesOf::GitHub => http::try_get_public(url, self.way()),
            _ => http::try_get_known(url, self.way()),
        }
    }

    /// Says of each address of one fetch, in their order, whether it may be asked.
    fn way(&self) -> impl Fn(&Url) -> bool {
        let last: RefCell<Option<Url>> = RefCell::new(None);
        move |hop| {
            let from = last.replace(Some(hop.clone()));
            self.follows(from.as_ref(), hop)
        }
    }

    /// Whether `to` may be asked, when `from` led there or when it is the first.
    fn follows(&self, from: Option<&Url>, to: &Url) -> bool {
        let stored = |url: &Url| {
            url.scheme() == "https"
                && url.username().is_empty()
                && url.password().is_none()
                && url.port().is_none()
                && url.host_str() == Some(GITHUB_UPLOADS)
        };
        match from {
            // What it stores is the image itself: it leads nowhere.
            Some(from) if stored(from) => false,
            Some(from) if self.provider == ImagesOf::GitHub && stored(to) => {
                from.host_str() == Some("github.com") && is_github_upload(from.path())
            }
            _ => self.own(to),
        }
    }
}

/// Whether a path of github.com is an image that someone pasted in a text: `/user-attachments/…`,
/// or, for the older ones, `/<owner>/<repository>/assets/<number>/<name>`.
fn is_github_upload(path: &str) -> bool {
    if path.starts_with("/user-attachments/") {
        return true;
    }
    let parts: Vec<&str> = path.split('/').collect();
    let ["", owner, repository, "assets", account, name] = parts[..] else {
        return false;
    };
    let number = !account.is_empty() && account.bytes().all(|byte| byte.is_ascii_digit());
    number && ![owner, repository, name].contains(&"")
}

/// `text` with its first letter in capitals.
pub fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// A word of the server's for people: `merge_queue-locked` reads "Merge queue locked".
pub fn humanized(word: &str) -> String {
    capitalized(&word.trim().replace(['_', '-'], " ").to_lowercase())
}

/// A stranger's text for one line: its white space collapsed, cut where no line goes, and what
/// would not show named.
pub fn one_line(text: &str) -> String {
    let mut line = String::new();
    let mut length = 0;
    let mut space = false;
    for c in text.trim_start().chars() {
        if c.is_whitespace() {
            space = true;
            continue;
        }
        if length + usize::from(space) >= LINE {
            line.push('…');
            break;
        }
        if std::mem::take(&mut space) {
            line.push(' ');
            length += 1;
        }
        line.push(c);
        length += 1;
    }
    match line.chars().any(|c| !c.is_ascii() || c.is_ascii_control()) {
        true => named(&line),
        false => line,
    }
}

/// The text of `value`, for one line; empty when there is none.
pub(crate) fn line_of(value: &Value) -> String {
    value.as_str().map(one_line).unwrap_or_default()
}

/// The text of `value`, as it is, when there is some.
pub(crate) fn filled(value: &Value) -> Option<String> {
    let text = value.as_str()?.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

/// An instant of the server's in milliseconds, for sorting: the forges write their own offsets.
pub fn instant(iso: &str) -> Option<i64> {
    parse_time(iso).map(|time| time.timestamp_millis())
}

/// Someone on a forge (`PullRequestActor`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Person {
    pub login: String,
    pub name: Option<String>,
    /// Their picture, which `Images` says whether to load.
    pub avatar_url: Option<String>,
    pub bot: bool,
}

impl Person {
    /// `None` for an account that is gone, or one the server did not name.
    pub fn read(value: &Value) -> Option<Self> {
        Some(Self {
            login: Some(line_of(&value["login"])).filter(|login| !login.is_empty())?,
            name: Some(line_of(&value["name"])).filter(|name| !name.is_empty()),
            avatar_url: filled(&value["avatarUrl"]),
            bot: value["isBot"] == true,
        })
    }

    pub(crate) fn read_all(value: &Value) -> Vec<Self> {
        let people = value.as_array().into_iter().flatten();
        people.filter_map(Self::read).collect()
    }

    /// "Ada Lovelace (@ada)", or "@ada".
    pub fn full(&self) -> String {
        match &self.name {
            Some(name) => format!("{name} (@{})", self.login),
            None => format!("@{}", self.login),
        }
    }

    /// Their page on the forge, when it has one at a known place (`authorProfileUrl`).
    pub fn page(&self, provider: &str, url: &str) -> Option<String> {
        let page = Url::parse(url).ok()?;
        let known = match provider {
            "github" => !self.bot,
            "gitlab" => true,
            _ => false,
        };
        // A login goes into an address: only what a login is made of.
        let plain = self
            .login
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
        (known && plain && matches!(page.scheme(), "http" | "https"))
            .then(|| format!("{}/{}", page.origin().ascii_serialization(), self.login))
    }
}

/// A label of a repository (`PullRequestLabel`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Label {
    pub name: String,
    pub color: Option<[u8; 3]>,
    pub description: Option<String>,
}

impl Label {
    pub fn read_all(value: &Value) -> Vec<Self> {
        let labels = value.as_array().into_iter().flatten();
        labels
            .filter_map(|label| {
                Some(Self {
                    name: Some(line_of(&label["name"])).filter(|name| !name.is_empty())?,
                    color: label["color"].as_str().and_then(hex_color),
                    description: Some(line_of(&label["description"])).filter(|d| !d.is_empty()),
                })
            })
            .collect()
    }
}

/// `d73a4a` or `#d73a4a`.
fn hex_color(text: &str) -> Option<[u8; 3]> {
    let hex = text.trim().trim_start_matches('#');
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let [_, r, g, b] = u32::from_str_radix(hex, 16).ok()?.to_be_bytes();
    Some([r, g, b])
}

/// How many people gave a reaction, and who (`PullRequestReaction`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reaction {
    /// Its emoji, or the server's word for one this version does not know.
    pub shown: String,
    pub count: u64,
    pub people: Vec<String>,
}

impl Reaction {
    pub(crate) fn read_all(value: &Value) -> Vec<Self> {
        let reactions = value.as_array().into_iter().flatten();
        reactions
            .filter_map(|reaction| {
                let word = reaction["content"].as_str()?;
                let people = reaction["actors"].as_array().into_iter().flatten();
                Some(Self {
                    shown: match word {
                        "thumbs-up" => "👍".to_owned(),
                        "thumbs-down" => "👎".to_owned(),
                        "laugh" => "😄".to_owned(),
                        "hooray" => "🎉".to_owned(),
                        "confused" => "😕".to_owned(),
                        "heart" => "❤️".to_owned(),
                        "rocket" => "🚀".to_owned(),
                        "eyes" => "👀".to_owned(),
                        other => humanized(&one_line(other)),
                    },
                    count: reaction["count"].as_u64().unwrap_or(0),
                    people: people
                        .map(|person| match person.as_str() {
                            Some(login) => one_line(login),
                            None => line_of(&person["login"]),
                        })
                        .filter(|login| !login.is_empty())
                        .collect(),
                })
            })
            .filter(|reaction| reaction.count > 0)
            .collect()
    }
}

/// What a review said (`pullRequestReviewOutcome`), in the words of any forge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Approved,
    ChangesRequested,
    Dismissed,
}

/// A comment, a review or a remark on a line (`PullRequestComment`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Comment {
    pub id: String,
    /// `None` for an account that is gone.
    pub author: Option<Person>,
    /// Its text, which a blank one or one of markers alone does not have.
    pub body: Option<Body>,
    pub created_at: String,
    pub edited: bool,
    pub url: Option<String>,
    pub path: Option<String>,
    /// The forge's word for the review it is.
    pub review: Option<String>,
    pub reactions: Vec<Reaction>,
}

impl Comment {
    /// `None` without an id: nothing could tell it from another.
    pub fn read(value: &Value) -> Option<Self> {
        Some(Self {
            id: filled(&value["id"])?,
            author: Person::read(&value["author"]),
            body: Body::read(value["body"].as_str().unwrap_or_default()),
            created_at: line_of(&value["createdAt"]),
            edited: value["editedAt"].is_string(),
            url: filled(&value["url"]),
            path: Some(line_of(&value["path"])).filter(|path| !path.is_empty()),
            review: Some(line_of(&value["reviewState"]))
                .filter(|state| !state.is_empty())
                .or((value["kind"] == "review").then(|| "commented".to_owned())),
            reactions: Reaction::read_all(&value["reactions"]),
        })
    }

    pub fn outcome(&self) -> Option<Outcome> {
        let word = self.review.as_deref()?.trim().to_lowercase();
        match word.replace('_', "-").as_str() {
            "approved" => Some(Outcome::Approved),
            "changes-requested" => Some(Outcome::ChangesRequested),
            "dismissed" => Some(Outcome::Dismissed),
            _ => None,
        }
    }

    pub fn by_bot(&self) -> bool {
        self.author.as_ref().is_some_and(|author| author.bot)
    }
}

/// A stranger's text of several lines, in Markdown, with a key that tells it from another: one of
/// a megabyte is not read again each time it is drawn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Body {
    key: u64,
    text: Arc<str>,
}

impl Body {
    /// `None` when nothing of it would show.
    pub fn read(text: &str) -> Option<Self> {
        visible_body(text).map(|text| Self::new(&text))
    }

    pub fn new(text: &str) -> Self {
        let mut hasher = DefaultHasher::new();
        text.hash(&mut hasher);
        Self {
            key: hasher.finish(),
            text: text.into(),
        }
    }

    pub fn key(&self) -> u64 {
        self.key
    }

    pub fn text(&self) -> &Arc<str> {
        &self.text
    }
}

/// `visibleBody`: a text without its surrounding blank lines, or `None` when nothing of it would
/// show. A forge's bots keep their marks in HTML comments.
fn visible_body(body: &str) -> Option<String> {
    let mut rest = body;
    let mut blank = true;
    while let Some(start) = rest.find("<!--") {
        blank &= rest[..start].trim().is_empty();
        match rest[start..].find("-->").filter(|_| blank) {
            Some(end) => rest = &rest[start + end + 3..],
            None => break,
        }
    }
    if blank && rest.trim().is_empty() {
        return None;
    }
    let body: Cow<str> = match body.contains('\r') {
        true => body.replace("\r\n", "\n").replace('\r', "\n").into(),
        false => body.into(),
    };
    let body = body.trim_end();
    // Four spaces open a block of code: only whole blank lines go.
    let start = body.find(|c: char| !c.is_whitespace()).unwrap_or(0);
    let line = body[..start].rfind('\n').map_or(0, |at| at + 1);
    Some(body[line..].to_owned())
}

/// `readableFailure`: what a forge's tool said, without what T3 puts before it, and cut.
pub fn readable_failure(said: &str) -> String {
    let mut said = said.trim();
    for noun in ["Pull request operation ", "Issue operation "] {
        if let Some(rest) = said.strip_prefix(noun)
            && let Some((_, detail)) = rest.split_once(" failed:")
        {
            said = detail.trim();
        }
    }
    match said.char_indices().nth(FAILURE - 1) {
        Some((end, _)) if said.chars().nth(FAILURE).is_some() => {
            named(&format!("{}…", said[..end].trim_end()))
        }
        _ => named(said),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn each_forge_has_its_words() {
        let words = |kind| {
            let terms = Terms::of(kind);
            (terms.short, terms.title(), terms.forge_name())
        };
        assert_eq!(words("github"), ("PR", "Pull request".into(), "GitHub"));
        assert_eq!(words("gitlab"), ("MR", "Merge request".into(), "GitLab"));
        assert_eq!(words("forgejo"), ("PR", "Pull request".into(), "Forgejo"));
        let later = ("change request", "Change request".into(), "its host");
        assert_eq!(words("sourcehut"), later);
        assert!(breaks_lines("github") && breaks_lines("forgejo") && !breaks_lines("gitlab"));
    }

    fn own(images: &Images, address: &str) -> bool {
        images.own(&Url::parse(address).unwrap())
    }

    #[test]
    fn github_keeps_its_images_in_two_places() {
        let images = Images::of("github", "https://github.com/a/b/pull/1").unwrap();
        for its_own in [
            "https://github.com/user-attachments/assets/0f1e",
            // Pasted before 2024.
            "https://github.com/a/b/assets/3325447/0d0b44e2-8f4a",
            "https://avatars.githubusercontent.com/u/1?v=4",
            "https://private-user-images.githubusercontent.com/1/2.png?jwt=x",
        ] {
            assert!(own(&images, its_own), "{its_own}");
        }
        for not in [
            // The names that only look like the forge's.
            "https://githubusercontent.com.evil.example/x.png",
            "https://avatars.githubusercontent.com.evil.example/u/1",
            "https://evilgithubusercontent.com/x.png",
            "https://github.com.evil.example/user-attachments/assets/1",
            "https://github.com@evil.example/user-attachments/assets/1",
            "https://avatars.githubusercontent.com@evil.example/x.png",
            // The forge's, with a user part or a port.
            "https://ada@github.com/user-attachments/assets/1",
            "https://:pass@avatars.githubusercontent.com/u/1",
            "https://github.com:8443/user-attachments/assets/1",
            "https://avatars.githubusercontent.com:444/u/1",
            // The rest of the site, whatever way it is written.
            "https://github.com/a/b/raw/main/x.png",
            "https://github.com/a/b/assets/main/x.png",
            "https://github.com/a/b/assets/1/2/x.png",
            "https://github.com/a/b/assets/1/",
            "https://github.com//b/assets/1/x.png",
            "https://github.com/a/assets/1/x.png",
            "https://github.com/user-attachments/../a/b/raw/x.png",
            "https://github.com/user-attachments%2F..%2Fx.png",
            // Never in the clear.
            "http://github.com/user-attachments/assets/1",
            "http://avatars.githubusercontent.com/u/1",
            "https://cdn.example.org/x.png",
            // Its store at Amazon, which only a redirect leads to.
            "https://github-production-user-asset-6210df.s3.amazonaws.com/1/x.png",
        ] {
            assert!(!own(&images, not), "{not}");
        }
        // A GitHub of one's own is not covered, nor is a forge nobody has looked at.
        for (provider, page) in [
            ("github", "https://github.example/a/b/pull/1"),
            ("bitbucket", "https://bitbucket.org/a/b/pull-requests/1"),
        ] {
            let images = Images::of(provider, page).unwrap();
            assert!(!own(
                &images,
                "https://github.com/user-attachments/assets/1"
            ));
            assert!(!own(&images, &page.replace("/a/b", "/x.png")), "{page}");
        }
        assert_eq!(Images::of("gitlab", "file:///etc/passwd"), None);
        assert_eq!(Images::of("gitlab", "not an address"), None);
    }

    #[test]
    fn a_forge_of_ones_own_keeps_its_images_on_its_host() {
        for provider in ["gitlab", "forgejo"] {
            let page = "https://git.example:3000/a/b/pulls/1";
            let images = Images::of(provider, page).unwrap();
            assert!(own(
                &images,
                "https://git.example:3000/avatars/1.png?size=2"
            ));
            assert!(own(&images, "https://GIT.example:3000/x.png"));
            for not in [
                "https://git.example/x.png",
                "https://git.example:3001/x.png",
                "https://git.example.evil.example:3000/x.png",
                "https://cdn.git.example:3000/x.png",
                "https://evilgit.example:3000/x.png",
                "https://git.example:3000@evil.example/x.png",
                "https://ada@git.example:3000/x.png",
                // Over https, the forge is never asked in the clear.
                "http://git.example:3000/x.png",
            ] {
                assert!(!own(&images, not), "{provider}: {not}");
            }
            let clear = Images::of(provider, "http://git.example/a/b/pulls/1").unwrap();
            assert!(own(&clear, "http://git.example/x.png"));
            assert!(!own(&clear, "http://cdn.example.org/x.png"));
        }
    }

    #[test]
    fn an_upload_without_its_host_is_on_the_forge() {
        let gitlab = Images::of("gitlab", "https://gl.example/g/sub/p/-/merge_requests/4").unwrap();
        let forgejo = Images::of("forgejo", "https://fj.example/a/b/pulls/4").unwrap();
        let github = Images::of("github", "https://github.com/a/b/pull/1").unwrap();
        let at = |images: &Images, source: &str| images.address(source).map(String::from);
        assert_eq!(
            at(&gitlab, "/uploads/1f/x.png").unwrap(),
            "https://gl.example/g/sub/p/uploads/1f/x.png"
        );
        assert_eq!(
            at(&forgejo, "/attachments/1f").unwrap(),
            "https://fj.example/attachments/1f"
        );
        // Any other path would be a file of the server's machine.
        for path in [
            "/etc/passwd",
            "/uploads.png",
            "x.png",
            "file:///etc/passwd",
            "C:\\x.png",
        ] {
            assert_eq!(at(&gitlab, path), None, "{path}");
            assert_eq!(at(&github, path), None, "{path}");
        }
        assert_eq!(at(&github, "/uploads/x.png"), None);
        assert_eq!(
            at(&github, "//cdn.example/x.png").unwrap(),
            "https://cdn.example/x.png"
        );
    }

    /// A server on this machine that gives each connection the next answer, and what it was asked.
    fn serve(answers: Vec<String>) -> (String, std::sync::mpsc::Receiver<String>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let (asked, heard) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for answer in answers {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = [0; 2048];
                let read = stream.read(&mut request).unwrap();
                asked
                    .send(String::from_utf8_lossy(&request[..read]).into_owned())
                    .unwrap();
                stream.write_all(answer.as_bytes()).unwrap();
            }
        });
        (origin, heard)
    }

    #[test]
    fn a_fetch_stays_on_the_forge_and_says_nothing_of_the_reader() {
        let moved = |to: &str| format!("HTTP/1.1 302 Found\r\nLocation: {to}\r\n\r\n");
        let image = "HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\npng".to_owned();
        // To another path of the forge: followed. Neither request tells more than its path.
        let (origin, heard) = serve(vec![moved("/there.png"), image]);
        let images = Images::of("forgejo", &format!("{origin}/a/b/pulls/1")).unwrap();
        let here = Url::parse(&format!("{origin}/here.png")).unwrap();
        assert_eq!(images.fetch(&here), Ok(b"png".to_vec()));
        for path in ["/here.png", "/there.png"] {
            let request = heard.recv().unwrap();
            let host = origin.trim_start_matches("http://");
            let expected = format!(
                "GET {path} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: pluto\r\nAccept: */*\r\n\
                 Connection: close\r\n\r\n"
            );
            assert_eq!(request, expected);
        }
        // Out of the forge: refused, and nothing is asked there.
        let (elsewhere, unheard) = serve(vec!["HTTP/1.1 200 OK\r\n\r\npng".to_owned()]);
        let (origin, heard) = serve(vec![moved(&format!("{elsewhere}/x.png"))]);
        let images = Images::of("gitlab", &format!("{origin}/a/b/-/merge_requests/1")).unwrap();
        let here = Url::parse(&format!("{origin}/here.png")).unwrap();
        assert_eq!(images.fetch(&here), Err(GetError::Refused));
        assert!(heard.recv().is_ok());
        assert!(unheard.try_recv().is_err());
        // One the forge does not give is a failure: only a refusal waits for a click.
        let (origin, _heard) = serve(vec!["HTTP/1.1 404 Not Found\r\n\r\n".to_owned()]);
        let images = Images::of("gitlab", &format!("{origin}/a/b/-/merge_requests/1")).unwrap();
        let here = Url::parse(&format!("{origin}/here.png")).unwrap();
        assert_eq!(images.fetch(&here), Err(GetError::Failed));
        // A page of one forge asks nothing of another.
        let github = Images::of("github", "https://github.com/a/b/pull/1").unwrap();
        assert_eq!(github.fetch(&here), Err(GetError::Refused));
    }

    /// Whether each address of a fetch, in their order, may be asked.
    fn way(images: &Images, addresses: &[&str]) -> Vec<bool> {
        let way = images.way();
        let addresses = addresses.iter().map(|one| Url::parse(one).unwrap());
        addresses.map(|one| way(&one)).collect()
    }

    #[test]
    fn a_pasted_image_is_followed_to_where_github_stores_it() {
        let github = Images::of("github", "https://github.com/a/b/pull/1").unwrap();
        let upload = "https://github.com/user-attachments/assets/0f1e";
        let store = "https://github-production-user-asset-6210df.s3.amazonaws.com/1/x.png?sig=1";
        assert_eq!(way(&github, &[upload, store]), [true, true]);
        let older = "https://github.com/a/b/assets/3325447/0f1e";
        assert_eq!(way(&github, &[older, store]), [true, true]);
        // Written in the text, it waits for a click like any other.
        assert_eq!(way(&github, &[store]), [false]);
        // Nothing else leads there: not the rest of the site, nor another of the forge's hosts.
        for from in [
            "https://github.com/a/b/raw/main/x.png",
            "https://github.com/a/b/pull/1",
            "https://avatars.githubusercontent.com/user-attachments/assets/1",
        ] {
            assert!(!way(&github, &[from, store])[1], "{from}");
        }
        // Those that look like it.
        for not in [
            "https://github-production-user-asset-6210de.s3.amazonaws.com/x.png",
            "https://evil.s3.amazonaws.com/x.png",
            "https://s3.amazonaws.com/github-production-user-asset-6210df/x.png",
            "https://x.github-production-user-asset-6210df.s3.amazonaws.com/x.png",
            "https://evilgithub-production-user-asset-6210df.s3.amazonaws.com/x.png",
            "https://github-production-user-asset-6210df.s3.amazonaws.com.evil.example/x.png",
            "https://github-production-user-asset-6210df.s3.amazonaws.com@evil.example/x.png",
            "https://ada@github-production-user-asset-6210df.s3.amazonaws.com/x.png",
            "https://github-production-user-asset-6210df.s3.amazonaws.com:8443/x.png",
            "http://github-production-user-asset-6210df.s3.amazonaws.com/x.png",
        ] {
            assert_eq!(way(&github, &[upload, not]), [true, false], "{not}");
        }
        // It leads nowhere, not even back.
        for next in [upload, store, "https://avatars.githubusercontent.com/u/1"] {
            assert_eq!(way(&github, &[upload, store, next]), [true, true, false]);
        }
        // It is GitHub's alone.
        let gitlab = Images::of("gitlab", "https://github.com/a/b/-/merge_requests/1").unwrap();
        assert_eq!(way(&gitlab, &[upload, store]), [true, false]);
    }

    #[test]
    fn a_line_is_short_and_hides_nothing() {
        assert_eq!(one_line("  Fix\r\n the\tbug "), "Fix the bug");
        let long = one_line(&"a".repeat(1_000_000));
        assert_eq!(long.chars().count(), LINE + 1);
        assert!(long.ends_with('…'));
        // A right-to-left override would show `gpj.exe` as `exe.jpg`.
        assert_eq!(one_line("x\u{202e}gpj.exe"), "xU+202Egpj.exe");
    }

    #[test]
    fn a_person_without_a_login_is_nobody() {
        assert_eq!(Person::read(&json!(null)), None);
        assert_eq!(Person::read(&json!({"name": "Ada"})), None);
        assert_eq!(Person::read(&json!({"login": 7})), None);
        let ada = Person::read(&json!({"login": "ada", "name": "Ada L.", "isBot": false})).unwrap();
        assert_eq!(ada.full(), "Ada L. (@ada)");
        let page =
            |provider: &str, who: &Person| who.page(provider, "https://git.example:3000/a/b");
        assert_eq!(
            page("gitlab", &ada).unwrap(),
            "https://git.example:3000/ada"
        );
        assert_eq!(
            page("github", &ada).unwrap(),
            "https://git.example:3000/ada"
        );
        assert_eq!(page("forgejo", &ada), None);
        let bot = Person {
            bot: true,
            ..ada.clone()
        };
        assert_eq!(page("github", &bot), None);
        let odd = Person {
            login: "../../evil?x".into(),
            ..ada
        };
        assert_eq!(page("gitlab", &odd), None);
    }

    #[test]
    fn labels_and_reactions_keep_what_they_do_not_know() {
        let labels = Label::read_all(&json!([
            {"name": "bug", "color": "d73a4a", "description": "Broken"},
            {"name": "odd", "color": "papayawhip"}, {"color": "000000"}, null,
        ]));
        assert_eq!(labels.len(), 2);
        assert_eq!(labels[0].color, Some([0xd7, 0x3a, 0x4a]));
        assert_eq!(labels[1].color, None);
        let reactions = Reaction::read_all(&json!([
            {"content": "heart", "count": 2, "actors": ["ada", {"login": "bob"}]},
            {"content": "party_parrot", "count": 1},
            {"content": "eyes", "count": 0},
        ]));
        assert_eq!(reactions.len(), 2);
        assert_eq!(reactions[0].people, ["ada", "bob"]);
        assert_eq!(reactions[1].shown, "Party parrot");
    }

    #[test]
    fn a_body_of_markers_alone_is_no_body() {
        assert_eq!(visible_body(" \n<!-- bot:1 -->\n<!-- x -->\n"), None);
        assert_eq!(visible_body(""), None);
        let kept = visible_body("\r\n\r\n    code\r\n<!-- x -->  ").unwrap();
        assert_eq!(kept, "    code\n<!-- x -->");
        // One left open is not a comment: its text shows.
        assert!(visible_body("<!-- open").is_some());
        assert!(visible_body("<!-- a --> words <!-- b -->").is_some());
    }

    #[test]
    fn a_long_failure_is_cut() {
        let said = readable_failure("Pull request operation detail failed: HTTP 502");
        assert_eq!(said, "HTTP 502");
        let long = readable_failure(&"é".repeat(400));
        assert_eq!(long.chars().count(), FAILURE);
        assert_eq!(readable_failure(&"é".repeat(320)).chars().count(), 320);
    }

    #[test]
    fn a_review_reads_in_any_forges_words() {
        let outcome = |state: &str| {
            let comment = json!({"id": "1", "reviewState": state});
            Comment::read(&comment).unwrap().outcome()
        };
        assert_eq!(
            outcome("CHANGES_REQUESTED"),
            Some(Outcome::ChangesRequested)
        );
        assert_eq!(outcome(" approved "), Some(Outcome::Approved));
        assert_eq!(outcome("COMMENTED"), None);
        assert_eq!(Comment::read(&json!({"body": "no id"})), None);
    }
}
