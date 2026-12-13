//! A small blocking HTTP/1.1 client for background threads: plain HTTP or
//! TLS (rustls with the system's root certificates). GET follows up to five
//! redirects and joins chunked bodies; it serves project favicons, image
//! attachments and the images an answer shows. `get_public` is the GET of
//! what loads without a click (ADR-0022): every hop must pass the caller's
//! rule, and it never connects to a loopback, private or reserved address.
//! POST sends file attachments to the server's signed upload URLs. An
//! authorized GET reads the server's orchestration API (older thread
//! history). Each exchange has a size limit and one deadline for the whole of
//! it, which each byte moves on at the slowest steady rate it waits for; an
//! answer past either fails rather than being taken cut.

use std::io::{Read, Write};
use std::net::{IpAddr, TcpStream, ToSocketAddrs};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

/// The TLS client configuration, built once from the system roots.
fn tls_config() -> Option<Arc<rustls::ClientConfig>> {
    static CONFIG: OnceLock<Option<Arc<rustls::ClientConfig>>> = OnceLock::new();
    CONFIG
        .get_or_init(|| {
            let mut roots = rustls::RootCertStore::empty();
            for cert in rustls_native_certs::load_native_certs().certs {
                let _ = roots.add(cert);
            }
            let config = rustls::ClientConfig::builder_with_provider(Arc::new(
                rustls::crypto::ring::default_provider(),
            ))
            .with_safe_default_protocol_versions()
            .ok()?
            .with_root_certificates(roots)
            .with_no_client_auth();
            Some(Arc::new(config))
        })
        .clone()
}

/// The most a response may hold, and how long the exchange may take: `time`, plus one second for
/// each `rate` bytes sent or received. A steady transfer over a slow link goes on; a server that
/// sends a byte now and then runs out of time.
#[derive(Clone, Copy)]
struct Limits {
    bytes: u64,
    time: Duration,
    rate: u64,
}

/// The slowest steady transfer an exchange waits for, in bytes a second: a poor mobile link.
const SLOWEST_RATE: u64 = 16 * 1024;

/// An image, a favicon or a history page: a server that sends more is cut there.
const GET: Limits = Limits {
    bytes: 256 * 1024 * 1024,
    time: Duration::from_secs(10),
    rate: SLOWEST_RATE,
};

/// An image that loads by itself, which a client would not decode past
/// [`crate::media::MAX_IMAGE_BYTES`], and room for the answer's head.
const PUBLIC_IMAGE: Limits = Limits {
    bytes: crate::media::MAX_IMAGE_BYTES as u64 + 64 * 1024,
    time: Duration::from_secs(10),
    rate: SLOWEST_RATE,
};

/// A file attachment sent to the server, and its short answer.
const UPLOAD: Limits = Limits {
    bytes: 256 * 1024 * 1024,
    time: Duration::from_secs(120),
    rate: SLOWEST_RATE,
};

/// Which addresses a request may connect to.
#[derive(Clone, Copy, PartialEq)]
enum Reach {
    Any,
    /// Public addresses only: checked on the address the name resolved to,
    /// the one connected to, so a public name that resolves to a private
    /// address is refused too.
    PublicOnly,
}

/// Why a GET did not return a body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GetError {
    /// The rule for what loads without a click said no: a URL or a redirect
    /// the caller's `allow` rejected, or a name that resolves to no public
    /// address. Nothing was sent. A click may still fetch it.
    Refused,
    /// The request was allowed but failed: no connection, a bad answer or a
    /// status other than 200.
    Failed,
}

/// Connects to `url`'s host, to a public address only when `reach` says so.
/// The address checked is the one connected to, so a public name that
/// resolves to a private address is refused.
fn connect(url: &url::Url, host: &str, reach: Reach) -> Result<TcpStream, GetError> {
    let port = url.port_or_known_default().ok_or(GetError::Failed)?;
    let addresses: Vec<_> = (host, port)
        .to_socket_addrs()
        .map_err(|_| GetError::Failed)?
        .collect();
    let allowed: Vec<_> = addresses
        .iter()
        .filter(|address| reach == Reach::Any || is_public_ip(address.ip()))
        .collect();
    if !addresses.is_empty() && allowed.is_empty() {
        return Err(GetError::Refused);
    }
    // Every allowed address in turn (a broken IPv6 route falls back to
    // IPv4), like the socket's connection.
    allowed
        .into_iter()
        .find_map(|address| TcpStream::connect_timeout(address, Duration::from_secs(5)).ok())
        .ok_or(GetError::Failed)
}

/// One request: the status, the raw headers and the body. `upload` is a
/// POST body with its content type; `headers` are extra header lines, each
/// ending in CRLF.
fn request(
    url: &url::Url,
    upload: Option<(&str, &[u8])>,
    headers: &str,
    reach: Reach,
    limits: Limits,
) -> Result<(u16, String, Vec<u8>), GetError> {
    let host = url
        .host_str()
        .ok_or(GetError::Failed)?
        .trim_matches(['[', ']'])
        .to_owned();
    let stream = connect(url, &host, reach)?;
    exchange(url, &host, stream, upload, headers, limits).ok_or(GetError::Failed)
}

/// Sends the request on a connected stream and reads the answer.
fn exchange(
    url: &url::Url,
    host: &str,
    stream: TcpStream,
    upload: Option<(&str, &[u8])>,
    headers: &str,
    limits: Limits,
) -> Option<(u16, String, Vec<u8>)> {
    let stream = Deadline {
        stream,
        started: Instant::now(),
        limits,
        transferred: 0,
    };
    let path = match url.query() {
        Some(query) => format!("{}?{query}", url.path()),
        None => url.path().to_owned(),
    };
    // RFC 9112 §3.2: the URL's authority, an IPv6 address in brackets, the port when it is not
    // the scheme's default. `host` stays bare for the TLS server name.
    let authority = match url.port() {
        Some(port) => format!("{}:{port}", url.host_str()?),
        None => url.host_str()?.to_owned(),
    };
    let request = match upload {
        None => format!(
            "GET {path} HTTP/1.1\r\nHost: {authority}\r\nUser-Agent: pluto\r\nAccept: */*\r\n{headers}Connection: close\r\n\r\n"
        ),
        Some((content_type, body)) => format!(
            "POST {path} HTTP/1.1\r\nHost: {authority}\r\nUser-Agent: pluto\r\nAccept: */*\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\n{headers}Connection: close\r\n\r\n",
            body.len()
        ),
    }
    .into_bytes();
    // The extra headers may carry a credential.
    let mut request = zeroize::Zeroizing::new(request);
    if let Some((_, body)) = upload {
        request.extend_from_slice(body);
    }
    let mut response = Vec::new();
    match url.scheme() {
        "http" => {
            let mut stream = stream;
            stream.write_all(&request).ok()?;
            read_capped(&mut stream, limits.bytes, &mut response).ok()?;
        }
        "https" => {
            let name = rustls::pki_types::ServerName::try_from(host.to_owned()).ok()?;
            let connection = rustls::ClientConnection::new(tls_config()?, name).ok()?;
            let mut tls = rustls::StreamOwned::new(connection, stream);
            tls.write_all(&request).ok()?;
            match read_capped(&mut tls, limits.bytes, &mut response) {
                // Servers may close without a TLS close_notify; keep what arrived.
                Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => {}
                result => result.ok()?,
            }
        }
        _ => return None,
    }
    let split = response.windows(4).position(|w| w == b"\r\n\r\n")?;
    let head = String::from_utf8_lossy(&response[..split]).to_string();
    let status = head.split_whitespace().nth(1)?.parse().ok()?;
    // The body stays in the response's buffer: an image is never held twice.
    let mut body = response;
    body.drain(..split + 4);
    if header(&head, "transfer-encoding").is_some_and(|v| v.eq_ignore_ascii_case("chunked")) {
        dechunk(&mut body);
    }
    Some((status, head, body))
}

/// Reads to the end, failing on more than `limit` bytes: an answer cut at the limit would be
/// taken whole.
fn read_capped(reader: &mut impl Read, limit: u64, response: &mut Vec<u8>) -> std::io::Result<()> {
    reader.take(limit + 1).read_to_end(response)?;
    if response.len() as u64 > limit {
        return Err(std::io::Error::other("the answer is larger than its limit"));
    }
    Ok(())
}

/// A stream whose reads and writes all end by one deadline, which each byte moves on by
/// `1 / limits.rate` seconds. A socket's own timeout counts for each read, so a server that sends
/// a byte now and then would never meet it; one deadline fixed at the start would fail a slow
/// link that works.
struct Deadline {
    stream: TcpStream,
    started: Instant,
    limits: Limits,
    /// The bytes read and written so far.
    transferred: u64,
}

impl Deadline {
    /// The time left, or `TimedOut` once the deadline has passed.
    fn left(&self) -> std::io::Result<Duration> {
        let earned = Duration::from_secs_f64(self.transferred as f64 / self.limits.rate as f64);
        let at = self.started + self.limits.time + earned;
        let left = at.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(std::io::ErrorKind::TimedOut.into());
        }
        Ok(left)
    }
}

impl Read for Deadline {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        self.stream.set_read_timeout(Some(self.left()?))?;
        let read = self.stream.read(buffer)?;
        self.transferred += read as u64;
        Ok(read)
    }
}

impl Write for Deadline {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        self.stream.set_write_timeout(Some(self.left()?))?;
        let written = self.stream.write(buffer)?;
        self.transferred += written as u64;
        Ok(written)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.stream.flush()
    }
}

/// The body of a successful GET, after redirects.
pub fn get(url: &url::Url) -> Option<Vec<u8>> {
    follow(
        url,
        |_| true,
        |url| request(url, None, "", Reach::Any, GET).ok(),
    )
}

/// The body of a successful GET of what loads without a click: `allow`
/// must accept the URL and every redirect's target, only public addresses
/// are connected to, and nothing past an image's size limit is read.
pub fn get_public(url: &url::Url, allow: impl Fn(&url::Url) -> bool) -> Option<Vec<u8>> {
    try_get_public(url, allow).ok()
}

/// `get_public`, telling a refusal by the rule from a failure.
pub fn try_get_public(
    url: &url::Url,
    allow: impl Fn(&url::Url) -> bool,
) -> Result<Vec<u8>, GetError> {
    try_follow(url, allow, |url| {
        request(url, None, "", Reach::PublicOnly, PUBLIC_IMAGE)
    })
}

/// `try_follow` for a fetch that only says whether it failed.
fn follow(
    url: &url::Url,
    allow: impl Fn(&url::Url) -> bool,
    mut fetch: impl FnMut(&url::Url) -> Option<(u16, String, Vec<u8>)>,
) -> Option<Vec<u8>> {
    try_follow(url, allow, |url| fetch(url).ok_or(GetError::Failed)).ok()
}

/// Follows up to five redirects from `url`, each hop accepted by `allow`
/// before it is fetched.
fn try_follow(
    url: &url::Url,
    allow: impl Fn(&url::Url) -> bool,
    mut fetch: impl FnMut(&url::Url) -> Result<(u16, String, Vec<u8>), GetError>,
) -> Result<Vec<u8>, GetError> {
    let mut url = url.clone();
    for _ in 0..5 {
        if !allow(&url) {
            return Err(GetError::Refused);
        }
        let (status, head, body) = fetch(&url)?;
        match status {
            200 => return Ok(body),
            301 | 302 | 303 | 307 | 308 => {
                url = header(&head, "location")
                    .and_then(|location| url.join(location).ok())
                    .ok_or(GetError::Failed)?;
            }
            _ => return Err(GetError::Failed),
        }
    }
    Err(GetError::Failed)
}

/// Whether an address is on the public internet: not loopback, private,
/// link-local, shared (100.64/10), benchmarking (198.18/15, also some
/// proxies' fake addresses), reserved (240/4), unspecified, broadcast or
/// documentation. For IPv6, only global unicast (2000::/3), which leaves
/// out IPv4 mapped into IPv6, less the ranges that embed an IPv4 address
/// (Teredo 2001::/32, 6to4 2002::/16) and documentation (2001:db8::/32).
pub fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let [first, second, ..] = v4.octets();
            !(v4.is_private()
                || v4.is_loopback()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_documentation()
                || first == 0
                || first >= 240
                || first == 100 && (64..128).contains(&second)
                || first == 198 && (18..20).contains(&second))
        }
        IpAddr::V6(v6) => {
            let [first, second, ..] = v6.segments();
            (first & 0xe000) == 0x2000
                && first != 0x2002
                && !(first == 0x2001 && (second == 0 || second == 0xdb8))
        }
    }
}

/// Whether a URL's host may be public: an address that is, or a dotted name
/// outside the local and reserved ones (`localhost`, `.local`, `.internal`,
/// `.test`…). A name is checked again on the address it resolves to.
pub fn is_public_host(host: &str) -> bool {
    let host = host
        .trim_matches(['[', ']'])
        .trim_end_matches('.')
        .to_ascii_lowercase();
    if let Ok(ip) = host.parse::<IpAddr>() {
        return is_public_ip(ip);
    }
    let reserved = [
        "localhost",
        "local",
        "alt",
        "example",
        "internal",
        "invalid",
        "onion",
        "test",
        "home",
        "lan",
    ];
    !host.is_empty()
        && host.contains('.')
        && !reserved
            .iter()
            .any(|suffix| host == *suffix || host.ends_with(&format!(".{suffix}")))
}

/// POSTs `body` to `url`; Ok on a 2xx answer, else the server's reason.
pub fn post(url: &url::Url, content_type: &str, body: &[u8]) -> Result<(), String> {
    let (status, _, answer) = request(url, Some((content_type, body)), "", Reach::Any, UPLOAD)
        .map_err(|_| "The server could not be reached, or did not answer in time.")?;
    if (200..300).contains(&status) {
        Ok(())
    } else {
        let reason = String::from_utf8_lossy(&answer).trim().to_owned();
        Err(if reason.is_empty() {
            format!("The server answered {status}.")
        } else {
            reason
        })
    }
}

/// The body of a 2xx answer to a GET with extra `headers` (no redirects),
/// else why it failed.
pub fn get_with_headers(url: &url::Url, headers: &str) -> Result<Vec<u8>, String> {
    let (status, _, body) = request(url, None, headers, Reach::Any, GET)
        .map_err(|_| "The server could not be reached, or did not answer in time.")?;
    if (200..300).contains(&status) {
        Ok(body)
    } else {
        Err(format!("The server answered {status}."))
    }
}

/// A header's value (names compare without case).
fn header<'a>(head: &'a str, name: &str) -> Option<&'a str> {
    head.lines().skip(1).find_map(|line| {
        let (key, value) = line.split_once(':')?;
        key.trim().eq_ignore_ascii_case(name).then(|| value.trim())
    })
}

/// Fuzzing's entry point (`crate::fuzzing::core_http`): an answer as the network gives it, its
/// head read and its body joined, which never grows.
#[cfg(any(test, feature = "fuzzing"))]
pub(crate) fn fuzz(response: &[u8]) {
    let split = response.windows(4).position(|w| w == b"\r\n\r\n");
    let head = String::from_utf8_lossy(&response[..split.unwrap_or(0)]);
    let _ = header(&head, "transfer-encoding");
    let mut body = response.to_vec();
    dechunk(&mut body);
    assert!(body.len() <= response.len());
}

/// Joins a chunked body in place.
fn dechunk(body: &mut Vec<u8>) {
    // Each chunk moves left, over the size lines already read, so `written <= start` holds.
    let (mut read, mut written) = (0, 0);
    while let Some(line) = body[read..].windows(2).position(|w| w == b"\r\n") {
        let line = read + line;
        // The size, before any chunk extension (`1a;name=value`).
        let head = String::from_utf8_lossy(&body[read..line]);
        let size =
            usize::from_str_radix(head.split(';').next().unwrap_or("").trim(), 16).unwrap_or(0);
        // The size comes from the server: one past the body, or past `usize`, ends the body.
        let start = line + 2;
        let Some(end) = start.checked_add(size).filter(|&end| end <= body.len()) else {
            break;
        };
        if size == 0 {
            break;
        }
        body.copy_within(start..end, written);
        written += size;
        read = (end + 2).min(body.len());
    }
    body.truncate(written);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headers_keep_their_casing() {
        let head = "HTTP/1.1 301 Moved\r\nLocation: https://cdn.example.org/icon?size=2\r\nTransfer-Encoding: chunked";
        assert_eq!(
            header(head, "location"),
            Some("https://cdn.example.org/icon?size=2")
        );
        assert_eq!(header(head, "TRANSFER-ENCODING"), Some("chunked"));
        assert_eq!(header(head, "content-type"), None);
    }

    #[test]
    fn public_addresses_and_hosts() {
        for public in [
            "93.184.215.14",
            "198.20.0.1",
            "2606:4700::1111",
            "2001:4860::8888",
            "github.com",
            "docs.rs.",
        ] {
            assert!(is_public_host(public), "{public}");
        }
        for private in [
            "127.0.0.1",
            "10.1.2.3",
            "172.16.0.1",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "198.18.0.1",
            "198.19.255.254",
            "240.0.0.1",
            "0.0.0.0",
            "0.1.2.3",
            "255.255.255.255",
            "[::1]",
            "::",
            "fe80::1",
            "fd00::1",
            "::ffff:127.0.0.1",
            "2002:7f00:1::",
            "2001:0:4136:e378::1",
            "2001:db8::1",
            "localhost",
            "printer.local",
            "router.lan",
            "intranet",
            "app.internal",
            "",
        ] {
            assert!(!is_public_host(private), "{private}");
        }
    }

    #[test]
    fn redirects_are_checked_at_every_hop() {
        let allow = |url: &url::Url| url.host_str() == Some("a.example.org");
        let start = url::Url::parse("https://a.example.org/image.png").unwrap();
        let redirect = |to: &'static str| {
            move |url: &url::Url| {
                Some(if url.path() == "/image.png" {
                    (
                        302,
                        format!("HTTP/1.1 302 Found\r\nLocation: {to}"),
                        Vec::new(),
                    )
                } else {
                    (200, "HTTP/1.1 200 OK".to_owned(), b"bytes".to_vec())
                })
            }
        };
        assert_eq!(
            follow(&start, allow, redirect("/moved.png")),
            Some(b"bytes".to_vec())
        );
        assert_eq!(
            follow(&start, allow, redirect("https://b.example.org/x.png")),
            None
        );
        let refused = url::Url::parse("https://b.example.org/image.png").unwrap();
        let mut fetched = false;
        let none = follow(&refused, allow, |_| {
            fetched = true;
            None
        });
        assert!(none.is_none() && !fetched);
    }

    #[test]
    fn public_gets_never_reach_a_local_server() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let url = url::Url::parse(&format!("http://127.0.0.1:{port}/image.png")).unwrap();
        assert_eq!(get_public(&url, |_| true), None);
        assert!(listener.accept().is_err());
    }

    #[test]
    fn a_refusal_is_told_from_a_failure() {
        let allow_a = |url: &url::Url| url.host_str() == Some("a.example.org");
        let start = url::Url::parse("https://a.example.org/image.png").unwrap();
        let moved = |to: &'static str| {
            move |_: &url::Url| {
                Ok((
                    302,
                    format!("HTTP/1.1 302 Found\r\nLocation: {to}"),
                    Vec::new(),
                ))
            }
        };
        // A redirect out of the allowed set is a refusal; nothing is fetched there.
        assert_eq!(
            try_follow(&start, allow_a, moved("https://b.example.org/x.png")),
            Err(GetError::Refused)
        );
        // A network error, a bad status and a redirect without a target fail.
        assert_eq!(
            try_follow(&start, allow_a, |_| Err(GetError::Failed)),
            Err(GetError::Failed)
        );
        assert_eq!(
            try_follow(&start, allow_a, |_| Ok((
                404,
                "HTTP/1.1 404 Not Found".to_owned(),
                Vec::new()
            ))),
            Err(GetError::Failed)
        );
        assert_eq!(
            try_follow(&start, allow_a, |_| Ok((
                302,
                "HTTP/1.1 302 Found".to_owned(),
                Vec::new()
            ))),
            Err(GetError::Failed)
        );
        // The refusal comes from `get_public` itself.
        let outside = url::Url::parse("https://b.example.org/x.png").unwrap();
        assert_eq!(try_get_public(&outside, allow_a), Err(GetError::Refused));
    }

    #[test]
    fn a_name_that_resolves_to_a_local_address_is_a_refusal() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        // `localhost` is a name; the refusal comes from the address it resolves to.
        for host in ["127.0.0.1", "localhost"] {
            let url = url::Url::parse(&format!("http://{host}:{port}/image.png")).unwrap();
            assert_eq!(try_get_public(&url, |_| true), Err(GetError::Refused));
        }
        assert!(listener.accept().is_err());
    }

    fn dechunked(body: &[u8]) -> Vec<u8> {
        let mut body = body.to_vec();
        dechunk(&mut body);
        body
    }

    #[test]
    fn chunked_bodies_join() {
        assert_eq!(dechunked(b"3\r\nabc\r\n2\r\nde\r\n0\r\n\r\n"), b"abcde");
    }

    /// A size line as large as `usize` allows, from any host an image may come from: what came
    /// before it is kept, and nothing panics.
    #[test]
    fn a_chunk_size_past_the_body_ends_it() {
        assert_eq!(dechunked(b"3\r\nabc\r\nffffffffffffffff\r\nde\r\n"), b"abc");
        assert_eq!(dechunked(b"fffffffffffffffe\r\n"), b"");
    }

    /// A one-shot local server: answers `status` and hands back the request.
    fn serve_once(status: &'static str) -> (url::Url, std::thread::JoinHandle<Vec<u8>>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_millis(500)))
                .unwrap();
            let mut request = Vec::new();
            let mut buffer = [0; 4096];
            while let Ok(read) = stream.read(&mut buffer) {
                if read == 0 {
                    break;
                }
                request.extend_from_slice(&buffer[..read]);
                if request.ends_with(b"payload") {
                    break;
                }
            }
            stream.write_all(status.as_bytes()).unwrap();
            request
        });
        let url =
            url::Url::parse(&format!("http://127.0.0.1:{port}/api/attachments/upload/t")).unwrap();
        (url, handle)
    }

    /// A local server that answers 200 with `body`, written in `pieces` with `pause` between
    /// them, then closes.
    fn serve_body(body: Vec<u8>, pieces: usize, pause: Duration) -> (url::Url, TcpStream) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            // The request is read first: closing with it unread would reset the connection.
            let mut request = Vec::new();
            let mut buffer = [0; 4096];
            while !request.ends_with(b"\r\n\r\n") {
                match stream.read(&mut buffer) {
                    Ok(0) | Err(_) => return,
                    Ok(read) => request.extend_from_slice(&buffer[..read]),
                }
            }
            let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", body.len());
            let _ = stream.write_all(head.as_bytes());
            for piece in body.chunks(body.len().div_ceil(pieces).max(1)) {
                std::thread::sleep(pause);
                if stream.write_all(piece).is_err() {
                    return;
                }
            }
        });
        let url = url::Url::parse(&format!("http://127.0.0.1:{port}/image.png")).unwrap();
        let stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        (url, stream)
    }

    /// A server that sends a byte now and then never lets a single read wait out its timeout:
    /// the whole exchange has one deadline.
    #[test]
    fn a_slow_server_meets_one_deadline_for_the_whole_answer() {
        let limits = Limits {
            bytes: 1024,
            time: Duration::from_millis(400),
            rate: 16 * 1024,
        };
        let (url, stream) = serve_body(vec![b'x'; 20], 20, Duration::from_millis(100));
        let started = std::time::Instant::now();
        let answer = exchange(&url, "127.0.0.1", stream, None, "", limits);
        assert!(answer.is_none(), "a late answer was taken");
        assert!(started.elapsed() < Duration::from_millis(1500));
    }

    /// A slow but steady answer that takes longer than `time` arrives whole: each byte buys time.
    #[test]
    fn a_slow_steady_answer_is_taken_whole() {
        let limits = Limits {
            bytes: 1024 * 1024,
            time: Duration::from_millis(400),
            rate: 16 * 1024,
        };
        // 64 KiB over about 800 ms: 80 KiB a second, five times the slowest rate.
        let (url, stream) = serve_body(vec![b'x'; 64 * 1024], 16, Duration::from_millis(50));
        let (status, _, body) =
            exchange(&url, "127.0.0.1", stream, None, "", limits).expect("a steady answer failed");
        assert_eq!((status, body.len()), (200, 64 * 1024));
    }

    /// An answer larger than the limit fails rather than being taken cut; one at the limit is
    /// taken whole.
    #[test]
    fn an_answer_past_the_limit_fails() {
        let limits = Limits {
            bytes: 4096,
            time: Duration::from_secs(5),
            rate: 16 * 1024,
        };
        let head = "HTTP/1.1 200 OK\r\nContent-Length: 4096\r\n\r\n".len();
        let (url, stream) = serve_body(vec![b'x'; 4096 - head], 1, Duration::ZERO);
        let (status, _, body) = exchange(&url, "127.0.0.1", stream, None, "", limits).unwrap();
        assert_eq!((status, body.len()), (200, 4096 - head));
        let (url, stream) = serve_body(vec![b'x'; 4096], 1, Duration::ZERO);
        assert!(exchange(&url, "127.0.0.1", stream, None, "", limits).is_none());
    }

    #[test]
    fn posts_the_body_with_its_length() {
        let (url, server) = serve_once("HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n");
        assert_eq!(post(&url, "application/pdf", b"payload"), Ok(()));
        let request = String::from_utf8(server.join().unwrap()).unwrap();
        assert!(request.starts_with("POST /api/attachments/upload/t HTTP/1.1\r\n"));
        assert!(request.contains("Content-Type: application/pdf\r\n"));
        assert!(request.contains("Content-Length: 7\r\n"));
        assert!(request.ends_with("\r\n\r\npayload"));
        // RFC 9112 §3.2: the authority, its port included when it is not the scheme's default.
        let port = url.port().unwrap();
        assert!(
            request.contains(&format!("\r\nHost: 127.0.0.1:{port}\r\n")),
            "{request}"
        );

        let (url, _) = serve_once(
            "HTTP/1.1 400 Bad Request\r\nConnection: close\r\n\r\nContent-Length must match the upload size.",
        );
        assert_eq!(
            post(&url, "text/plain", b"payload"),
            Err("Content-Length must match the upload size.".to_owned())
        );
    }
}
