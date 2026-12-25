//! The changes to who may use the server: `POST` requests of its HTTP API, on their caller's
//! thread, which must not be the interface's (T3's `state/auth.ts`). One of them is a new device's
//! own, which has no token yet: a link's code gives it one (`pair`).
//!
//! `crate::http` has no `POST` that carries a credential and hands over the answer, so this has a
//! small one of its own. It follows no redirect, which would send the token elsewhere.

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{Value, json};
use tungstenite::stream::MaybeTlsStream;
use zeroize::Zeroizing;

use super::Link;
use crate::peer_links;
use crate::protocol::{UNKNOWN_REQUEST, socket_url};

/// `ACCESS_REQUEST_TIMEOUT_MS`, for the whole exchange.
const PATIENCE: Duration = Duration::from_secs(8);
/// The most an answer may hold. They are a few hundred bytes.
const LARGEST: usize = 64 * 1024;
const UNREACHABLE: &str = "The server could not be reached.";
const UNANSWERED: &str = "The server gave no answer.";
const UNREADABLE: &str = "The server's answer could not be read.";

#[derive(Clone, Debug, PartialEq)]
pub enum Call {
    CreateLink {
        label: String,
        scopes: Vec<String>,
    },
    RevokeLink {
        id: String,
    },
    RevokeClient {
        id: String,
    },
    /// Every client but the one that asks.
    RevokeOthers,
}

impl Call {
    fn path(&self) -> &'static str {
        match self {
            Self::CreateLink { .. } => "/api/auth/pairing-token",
            Self::RevokeLink { .. } => "/api/auth/pairing-links/revoke",
            Self::RevokeClient { .. } => "/api/auth/clients/revoke",
            Self::RevokeOthers => "/api/auth/clients/revoke-others",
        }
    }

    fn body(&self) -> Option<Value> {
        match self {
            Self::CreateLink { label, scopes } => {
                let mut body = json!({"scopes": scopes});
                if !label.trim().is_empty() {
                    body["label"] = label.trim().into();
                }
                Some(body)
            }
            Self::RevokeLink { id } => Some(json!({"id": id})),
            Self::RevokeClient { id } => Some(json!({"sessionId": id})),
            Self::RevokeOthers => None,
        }
    }
}

/// A new link (`AuthPairingCredentialResult`).
pub struct Created {
    pub link: Link,
    /// The credential itself.
    pub code: Zeroizing<String>,
}

/// Without the code, which must reach no log.
impl std::fmt::Debug for Created {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Created")
            .field("link", &self.link.id)
            .finish_non_exhaustive()
    }
}

#[derive(Debug)]
pub enum Answer {
    Created(Created),
    Revoked,
    /// There was nothing to revoke any more: the link was used or gone, or the client was gone.
    Gone,
    /// How many.
    RevokedOthers(u64),
}

/// Why a call has no answer to act on, in words.
#[derive(Clone, Debug, PartialEq)]
pub enum Failure {
    /// Nothing changed: the server refused it, or never got it.
    Refused(String),
    /// The server got it and said nothing that can be read: it may have made the change.
    Unsaid(String),
}

fn unreadable() -> Failure {
    Failure::Unsaid(UNREADABLE.into())
}

/// Why a link's code gave no token, in words.
#[derive(Clone, Debug, PartialEq)]
pub enum Unpaired {
    /// The server refuses the code: only another one helps.
    Refused(String),
    /// The server was not reached, or said nothing that can be read: the same code may serve.
    Failed(String),
}

/// Trades the code of a pairing link for a token of this device's own, which lasts as long as the
/// server says (T3's `bootstrapRemoteBearerSession`). The code serves once.
pub fn pair(server: &str, code: &str) -> Result<Zeroizing<String>, Unpaired> {
    #[derive(Deserialize)]
    struct Wire {
        access_token: String,
        token_type: String,
    }
    let mut url = origin(server).map_err(Unpaired::Failed)?;
    url.set_path("/oauth/token");
    let about = [
        (
            "grant_type",
            "urn:ietf:params:oauth:grant-type:token-exchange",
        ),
        (
            "subject_token_type",
            "urn:t3:params:oauth:token-type:environment-bootstrap",
        ),
        (
            "requested_token_type",
            "urn:ietf:params:oauth:token-type:access_token",
        ),
        // How the server's list of clients names it.
        ("client_label", "Pluto"),
        ("client_device_type", "mobile"),
        ("client_os", "Android"),
    ];
    // More than it takes, each byte of the code being three at most: a text that grows leaves
    // copies of the code behind.
    let form = String::with_capacity(512 + 3 * code.len());
    let mut form = url::form_urlencoded::Serializer::new(form);
    form.extend_pairs(about).append_pair("subject_token", code);
    let form = Zeroizing::new(form.finish());

    let sent = Some(("application/x-www-form-urlencoded", form.as_str()));
    let (status, answer) = post(&url, None, sent).map_err(|failure| match failure {
        Failure::Refused(words) | Failure::Unsaid(words) => Unpaired::Failed(words),
    })?;
    match status {
        200..300 => {}
        401 => {
            let words = "The server refused this code: it was already used, or it has expired. \
                         Create another link.";
            return Err(Unpaired::Refused(words.into()));
        }
        _ => {
            let words = peer_links::failure(&refusal(status, &answer), code);
            return Err(Unpaired::Failed(words));
        }
    }
    let unreadable = || Unpaired::Failed(UNREADABLE.into());
    let wire: Wire = serde_json::from_slice(&answer).map_err(|_| unreadable())?;
    let token = Zeroizing::new(wire.access_token);
    // One bound to a key is worth nothing without it, and one with a space or a line's end would
    // break the header that carries it.
    let usable = wire.token_type.eq_ignore_ascii_case("bearer")
        && !token.is_empty()
        && token.bytes().all(|byte| byte.is_ascii_graphic());
    usable.then_some(token).ok_or_else(unreadable)
}

/// Makes `call` on `server` with the client's `token`.
pub fn send(server: &str, token: &str, call: &Call) -> Result<Answer, Failure> {
    let mut url = origin(server).map_err(Failure::Refused)?;
    url.set_path(call.path());
    let body = call.body().map(|body| body.to_string());
    let sent = body.as_deref().map(|body| ("application/json", body));
    let (status, answer) = post(&url, Some(token), sent)?;
    if !(200..300).contains(&status) {
        return Err(Failure::Refused(refusal(status, &answer)));
    }
    match call {
        Call::CreateLink { scopes, .. } => {
            /// The code goes straight to its place, and the rest is read as the lists' links are.
            #[derive(Deserialize)]
            struct Wire {
                credential: String,
                #[serde(flatten)]
                link: Value,
            }
            let wire: Wire = serde_json::from_slice(&answer).map_err(|_| unreadable())?;
            let code = Zeroizing::new(wire.credential);
            let mut link = Link::read(&wire.link).ok_or_else(unreadable)?;
            link.scopes.clone_from(scopes);
            Ok(Answer::Created(Created { link, code }))
        }
        Call::RevokeLink { .. } | Call::RevokeClient { .. } => {
            let answer: Value = serde_json::from_slice(&answer).map_err(|_| unreadable())?;
            match answer["revoked"].as_bool() {
                Some(true) => Ok(Answer::Revoked),
                Some(false) => Ok(Answer::Gone),
                None => Err(unreadable()),
            }
        }
        Call::RevokeOthers => {
            let answer: Value = serde_json::from_slice(&answer).map_err(|_| unreadable())?;
            let count = answer["revokedCount"].as_u64().ok_or_else(unreadable)?;
            Ok(Answer::RevokedOthers(count))
        }
    }
}

/// The server's HTTP origin, by the connection's own rules: the token crosses no public network
/// in clear.
pub(super) fn origin(server: &str) -> Result<url::Url, String> {
    let mut url = socket_url(server)?;
    let scheme = if url.scheme() == "wss" {
        "https"
    } else {
        "http"
    };
    url.set_scheme(scheme).map_err(|()| "Invalid URL scheme")?;
    url.set_path("/");
    url.set_query(None);
    Ok(url)
}

/// The messages of T3's `environmentHttp.ts`, which the server sends as codes.
fn refusal(status: u16, answer: &[u8]) -> String {
    let error: Value = serde_json::from_slice(answer).unwrap_or_default();
    let text = |key: &str| error[key].as_str().filter(|text| !text.trim().is_empty());
    let reason = text("reason").unwrap_or("no reason given");
    match text("_tag") {
        Some("EnvironmentRequestInvalidError") => {
            format!("The environment rejected the request ({reason}).")
        }
        Some("EnvironmentAuthInvalidError") => {
            let reason = text("credentialFailureReason").unwrap_or(reason);
            format!("The environment rejected this client's credentials ({reason}).")
        }
        Some("EnvironmentScopeRequiredError") => {
            let scope = text("requiredPermission").or_else(|| text("requiredScope"));
            let scope = scope.unwrap_or("right");
            format!("This request needs the {scope} scope, which this client does not have.")
        }
        Some("EnvironmentOperationForbiddenError") => {
            format!("The environment refused this operation ({reason}).")
        }
        Some("EnvironmentInternalError") => text("detail").map_or_else(
            || format!("The environment failed to answer this request ({reason})."),
            str::to_owned,
        ),
        _ => match (text("message"), status) {
            (Some(message), _) => message.to_owned(),
            (None, 404) => UNKNOWN_REQUEST.into(),
            (None, _) => format!("The server answered {status}."),
        },
    }
}

/// The status and the body of the answer to `sent`, a content type and its body.
fn post(
    url: &url::Url,
    token: Option<&str>,
    sent: Option<(&str, &str)>,
) -> Result<(u16, Zeroizing<Vec<u8>>), Failure> {
    let deadline = Instant::now() + PATIENCE;
    let unreachable = || Failure::Refused(UNREACHABLE.into());
    let host = url.host_str().ok_or_else(unreachable)?;
    let name = host.trim_matches(['[', ']']);
    let stream = connect(url, name, deadline).ok_or_else(unreachable)?;

    let port = url
        .port()
        .map(|port| format!(":{port}"))
        .unwrap_or_default();
    let kind = sent.map(|(kind, _)| format!("Content-Type: {kind}\r\n"));
    let (_, body) = sent.unwrap_or_default();
    let bearer = token.map_or("", |_| "\r\nAuthorization: Bearer ");
    let head = [
        &format!("POST {} HTTP/1.1\r\nHost: {host}{port}\r\n", url.path()),
        "User-Agent: pluto\r\nAccept: application/json\r\nConnection: close\r\n",
        kind.as_deref().unwrap_or_default(),
        &format!("Content-Length: {}", body.len()),
        bearer,
    ];
    // Its whole size at once: a text that grows leaves copies of the token behind.
    let token = token.unwrap_or_default();
    let size = head.iter().map(|part| part.len()).sum::<usize>() + token.len() + 4 + body.len();
    let mut request = Zeroizing::new(String::with_capacity(size));
    for part in head.into_iter().chain([token, "\r\n\r\n", body]) {
        request.push_str(part);
    }

    // From here on the server may have it all, whatever happens to its answer.
    let answer = exchange(stream, request.as_bytes());
    let answer = answer.ok_or_else(|| Failure::Unsaid(UNANSWERED.into()))?;
    parse(&answer).ok_or_else(unreadable)
}

/// A way to the server that is ready for a request, its certificate checked where it has one.
fn connect(url: &url::Url, name: &str, deadline: Instant) -> Option<MaybeTlsStream<Timed>> {
    let mut addresses = (name, url.port_or_known_default()?)
        .to_socket_addrs()
        .ok()?;
    let stream = addresses.find_map(|address| {
        let left = deadline.checked_duration_since(Instant::now())?;
        TcpStream::connect_timeout(&address, left).ok()
    })?;
    let mut stream = Timed { stream, deadline };
    match url.scheme() {
        "http" => Some(MaybeTlsStream::Plain(stream)),
        "https" => {
            let name = rustls::pki_types::ServerName::try_from(name.to_owned()).ok()?;
            let mut session = rustls::ClientConnection::new(tls()?, name).ok()?;
            // Until the handshake ends.
            session.complete_io(&mut stream).ok()?;
            let stream = rustls::StreamOwned::new(session, stream);
            Some(MaybeTlsStream::Rustls(stream))
        }
        _ => None,
    }
}

fn exchange(mut stream: impl Read + Write, request: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
    stream.write_all(request).ok()?;
    stream.flush().ok()?;
    // The answer holds a new link's code, so this one never grows either.
    let mut answer = Zeroizing::new(Vec::with_capacity(LARGEST + 1));
    match stream.take(LARGEST as u64 + 1).read_to_end(&mut answer) {
        Ok(_) => {}
        // A server may close without TLS's farewell: `parse` tells a whole answer from a cut one.
        Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => {}
        Err(_) => return None,
    }
    Some(answer)
}

/// Splits an answer that the connection's end finished; none when it is cut or too long.
fn parse(answer: &[u8]) -> Option<(u16, Zeroizing<Vec<u8>>)> {
    if answer.len() > LARGEST {
        return None;
    }
    let split = answer.windows(4).position(|end| end == b"\r\n\r\n")?;
    let head = std::str::from_utf8(&answer[..split]).ok()?;
    let status = head.split_whitespace().nth(1)?.parse().ok()?;
    let header = |name: &str| {
        head.lines().skip(1).find_map(|line| {
            let (key, value) = line.split_once(':')?;
            key.trim().eq_ignore_ascii_case(name).then(|| value.trim())
        })
    };
    let body = &answer[split + 4..];
    let chunked =
        header("transfer-encoding").is_some_and(|how| how.eq_ignore_ascii_case("chunked"));
    if chunked {
        return Some((status, joined(body)?));
    }
    let size = match header("content-length") {
        Some(size) => size.parse().ok()?,
        None => body.len(),
    };
    Some((status, Zeroizing::new(body.get(..size)?.to_vec())))
}

/// A chunked body in one piece; none when it is cut.
fn joined(mut body: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
    let mut whole = Zeroizing::new(Vec::with_capacity(body.len()));
    loop {
        let end = body.windows(2).position(|end| end == b"\r\n")?;
        let size = std::str::from_utf8(&body[..end]).ok()?;
        let size = size.split(';').next()?.trim();
        let size = usize::from_str_radix(size, 16).ok()?;
        if size == 0 {
            return Some(whole);
        }
        let from = end + 2;
        let to = from.checked_add(size)?;
        whole.extend_from_slice(body.get(from..to)?);
        body = body.get(to.checked_add(2)?..)?;
    }
}

fn tls() -> Option<Arc<rustls::ClientConfig>> {
    let mut roots = rustls::RootCertStore::empty();
    for certificate in rustls_native_certs::load_native_certs().certs {
        // The system may keep one that rustls refuses; the others serve.
        let _ = roots.add(certificate);
    }
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .ok()?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Some(Arc::new(config))
}

/// A stream whose reads and writes all end at one time: a socket's own timeout counts for each
/// read, which a server that sends a byte now and then never meets.
struct Timed {
    stream: TcpStream,
    deadline: Instant,
}

impl Timed {
    fn left(&self) -> std::io::Result<Option<Duration>> {
        let left = self.deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(std::io::ErrorKind::TimedOut.into());
        }
        Ok(Some(left))
    }
}

impl Read for Timed {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        self.stream.set_read_timeout(self.left()?)?;
        self.stream.read(buffer)
    }
}

impl Write for Timed {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        self.stream.set_write_timeout(self.left()?)?;
        self.stream.write(buffer)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.stream.flush()
    }
}
