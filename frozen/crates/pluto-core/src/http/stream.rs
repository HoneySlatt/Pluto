//! An answer whose body is taken as it comes, for as long as the other side sends it: a sound that
//! is still being made.

use std::io::{ErrorKind, Read, Write};
use std::time::Duration;

use super::{Cancel, Reach, connect, header, target, tls_config};

/// A longer head, or size of a chunk, is no answer of a server.
const LONGEST_HEAD: usize = 64 * 1024;

/// Why a body was not taken whole.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cut {
    /// No answer came: no connection, or something else than HTTP.
    Unreachable,
    /// The server answered with this status.
    Refused(u16),
    /// The answer stopped before its end, or nothing came for too long.
    Broken,
    /// Whoever took it wanted no more, or gave it up.
    Left,
}

/// Gets `url`, and gives `take` each piece of its body until it returns false. It fails when
/// nothing comes for `idle`, however long the whole takes, and when the body stops before its end:
/// a sound cut in the middle does not pass for one that ended. The request holds no credential but
/// what `url` has, and follows no redirect.
pub fn stream(
    url: &url::Url,
    idle: Duration,
    cancel: &Cancel,
    take: &mut dyn FnMut(&[u8]) -> bool,
) -> Result<(), Cut> {
    let host = url.host_str().ok_or(Cut::Unreachable)?;
    let host = host.trim_matches(['[', ']']).to_owned();
    let socket = connect(url, &host, Reach::Any).map_err(|_| Cut::Unreachable)?;
    if !cancel.watch(&socket) {
        return Err(Cut::Left);
    }
    let timed = socket.set_read_timeout(Some(idle));
    let timed = timed.and_then(|()| socket.set_write_timeout(Some(idle)));
    let result = match url.scheme() {
        _ if timed.is_err() => Err(Cut::Unreachable),
        "http" => receive(url, socket, take),
        "https" => {
            let secured = || {
                let name = rustls::pki_types::ServerName::try_from(host).ok()?;
                let connection = rustls::ClientConnection::new(tls_config()?, name).ok()?;
                Some(rustls::StreamOwned::new(connection, socket))
            };
            let secured = secured().ok_or(Cut::Unreachable);
            secured.and_then(|secured| receive(url, secured, take))
        }
        _ => Err(Cut::Unreachable),
    };
    cancel.release();
    // Its connection was closed on this side: that is no failure of the server.
    if cancel.cancelled() {
        Err(Cut::Left)
    } else {
        result
    }
}

fn receive(
    url: &url::Url,
    mut stream: impl Read + Write,
    take: &mut dyn FnMut(&[u8]) -> bool,
) -> Result<(), Cut> {
    let (path, authority) = target(url).ok_or(Cut::Unreachable)?;
    let request = format!(
        "GET {path} HTTP/1.1\r\nHost: {authority}\r\nUser-Agent: pluto\r\nAccept: */*\r\nConnection: close\r\n\r\n"
    );
    let sent = stream.write_all(request.as_bytes());
    sent.map_err(|_| Cut::Unreachable)?;
    let mut buffer = vec![0; 16 * 1024];
    let mut head = Vec::new();
    let body = loop {
        let read = read(&mut stream, &mut buffer).map_err(|()| Cut::Unreachable)?;
        head.extend_from_slice(&buffer[..read]);
        if let Some(end) = head.windows(4).position(|w| w == b"\r\n\r\n") {
            break head.split_off(end + 4);
        }
        if read == 0 || head.len() > LONGEST_HEAD {
            return Err(Cut::Unreachable);
        }
    };
    let head = String::from_utf8_lossy(&head);
    let status = head.split_whitespace().nth(1);
    let status = status.and_then(|status| status.parse().ok());
    match status {
        Some(200) => {}
        Some(status) => return Err(Cut::Refused(status)),
        None => return Err(Cut::Unreachable),
    }
    let mut body_left = Body::new(&head);
    let mut piece = body.as_slice();
    loop {
        match body_left.read(piece, take) {
            Step::More => {}
            Step::Ended => return Ok(()),
            Step::Malformed => return Err(Cut::Broken),
            Step::Left => return Err(Cut::Left),
        }
        let read = read(&mut stream, &mut buffer).map_err(|()| Cut::Broken)?;
        if read == 0 {
            // Only a body that says no size ends with its connection.
            return match body_left {
                Body::Unsized => Ok(()),
                _ => Err(Cut::Broken),
            };
        }
        piece = &buffer[..read];
    }
}

/// What comes next, and nothing once the connection closed. A server may close without the
/// goodbye of TLS: the body itself says whether it was whole.
fn read(stream: &mut impl Read, buffer: &mut [u8]) -> Result<usize, ()> {
    loop {
        match stream.read(buffer) {
            Ok(read) => return Ok(read),
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(error) if error.kind() == ErrorKind::UnexpectedEof => return Ok(0),
            Err(_) => return Err(()),
        }
    }
}

/// What is left of a body, by the way its head says where it ends.
enum Body {
    Chunked(Chunks),
    Sized(u64),
    Unsized,
}

#[derive(Debug, PartialEq)]
enum Step {
    More,
    Ended,
    Malformed,
    /// Nobody takes the rest.
    Left,
}

impl Body {
    fn new(head: &str) -> Self {
        let chunked = header(head, "transfer-encoding");
        if chunked.is_some_and(|value| value.eq_ignore_ascii_case("chunked")) {
            return Self::Chunked(Chunks::default());
        }
        let length = header(head, "content-length").and_then(|length| length.parse().ok());
        length.map_or(Self::Unsized, Self::Sized)
    }

    fn read(&mut self, piece: &[u8], take: &mut dyn FnMut(&[u8]) -> bool) -> Step {
        let mut give = |piece: &[u8]| piece.is_empty() || take(piece);
        match self {
            Self::Chunked(chunks) => chunks.read(piece, &mut give),
            Self::Sized(left) => {
                let here = usize::try_from(*left).map_or(piece.len(), |left| left.min(piece.len()));
                *left -= here as u64;
                match give(&piece[..here]) {
                    false => Step::Left,
                    true if *left == 0 => Step::Ended,
                    true => Step::More,
                }
            }
            Self::Unsized if give(piece) => Step::More,
            Self::Unsized => Step::Left,
        }
    }
}

/// A chunked body as it comes: what `dechunk` joins, whatever pieces the network makes of it.
#[derive(Default)]
struct Chunks {
    /// The line of a size, until its end came.
    line: Vec<u8>,
    /// What is left of the chunk, with the line break that ends it.
    left: usize,
    ended: bool,
}

impl Chunks {
    fn read(&mut self, mut piece: &[u8], take: &mut dyn FnMut(&[u8]) -> bool) -> Step {
        const BREAK: usize = 2;
        while !self.ended {
            if self.left > 0 {
                let here = self.left.min(piece.len());
                let sound = self.left.saturating_sub(BREAK).min(here);
                self.left -= here;
                if !take(&piece[..sound]) {
                    return Step::Left;
                }
                piece = &piece[here..];
            }
            if piece.is_empty() {
                return Step::More;
            }
            let known = self.line.len();
            // One byte at a time: the line is a few bytes long, and may be cut anywhere.
            let mut bytes = piece.iter();
            while !self.line.ends_with(b"\r\n")
                && let Some(byte) = bytes.next()
            {
                self.line.push(*byte);
                if self.line.len() > LONGEST_HEAD {
                    return Step::Malformed;
                }
            }
            piece = &piece[self.line.len() - known..];
            let Some(line) = self.line.strip_suffix(b"\r\n") else {
                return Step::More;
            };
            // The size, before any chunk extension (`1a;name=value`).
            let line = String::from_utf8_lossy(line);
            let size = line.split(';').next().unwrap_or("").trim();
            let size = usize::from_str_radix(size, 16).ok();
            let Some(size) = size.and_then(|size| size.checked_add(BREAK)) else {
                return Step::Malformed;
            };
            self.line.clear();
            // Fields may follow the last one: nothing here reads them.
            self.ended = size == BREAK;
            self.left = size;
        }
        Step::Ended
    }
}

/// `body` in pieces gives what it gives whole (`super::fuzz`).
#[cfg(any(test, feature = "fuzzing"))]
pub(super) fn fuzz(body: &[u8], whole: Option<&[u8]>) {
    for size in [1, 7, body.len().max(1)] {
        let mut taken = Vec::new();
        let mut chunks = Chunks::default();
        let mut step = Step::More;
        for piece in body.chunks(size) {
            step = chunks.read(piece, &mut |piece| {
                taken.extend_from_slice(piece);
                true
            });
            if step != Step::More {
                break;
            }
        }
        assert_eq!(step == Step::Ended, whole.is_some());
        assert!(whole.is_none_or(|whole| taken == whole));
    }
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;

    use super::*;

    /// A server that sends each of `pieces` by itself, then closes.
    fn serve(pieces: Vec<Vec<u8>>) -> url::Url {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream.set_nodelay(true).unwrap();
            let mut request = Vec::new();
            let mut byte = [0];
            while !request.ends_with(b"\r\n\r\n") {
                stream.read_exact(&mut byte).unwrap();
                request.push(byte[0]);
            }
            assert!(request.starts_with(b"GET /sound?token=secret HTTP/1.1\r\n"));
            for piece in pieces {
                if stream.write_all(&piece).is_err() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(2));
            }
        });
        format!("http://{address}/sound?token=secret")
            .parse()
            .unwrap()
    }

    const IDLE: Duration = Duration::from_secs(20);

    fn taken(url: &url::Url) -> (Vec<u8>, Result<(), Cut>) {
        let mut taken = Vec::new();
        let result = stream(url, IDLE, &Cancel::default(), &mut |piece| {
            taken.extend_from_slice(piece);
            true
        });
        (taken, result)
    }

    const CHUNKED: &str = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n";

    #[test]
    fn a_body_comes_piece_by_piece_wherever_the_network_cuts_it() {
        let answer = format!("{CHUNKED}5\r\nhello\r\n7;a=b\r\n, world\r\n0\r\n\r\n");
        for size in [1, 3, 50, 200] {
            let pieces = answer.as_bytes().chunks(size).map(<[u8]>::to_vec);
            let (body, result) = taken(&serve(pieces.collect()));
            assert_eq!(body, b"hello, world");
            assert_eq!(result, Ok(()));
        }
    }

    #[test]
    fn a_body_that_stops_before_its_end_is_told_from_one_that_ended() {
        let sized = "HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\n";
        for (answer, body, result) in [
            (
                format!("{CHUNKED}5\r\nhello\r\n"),
                "hello",
                Err(Cut::Broken),
            ),
            (format!("{CHUNKED}5\r\nhel"), "hel", Err(Cut::Broken)),
            (format!("{CHUNKED}zz\r\nhello\r\n"), "", Err(Cut::Broken)),
            (format!("{sized}hello, and more"), "hello", Ok(())),
            (format!("{sized}hel"), "hel", Err(Cut::Broken)),
            ("HTTP/1.1 200 OK\r\n\r\nhello".into(), "hello", Ok(())),
            (
                "HTTP/1.1 404 No\r\n\r\nhello".into(),
                "",
                Err(Cut::Refused(404)),
            ),
            ("HTTP/1.1 200 OK\r\n".into(), "", Err(Cut::Unreachable)),
            (String::new(), "", Err(Cut::Unreachable)),
        ] {
            let got = taken(&serve(vec![answer.clone().into_bytes()]));
            assert_eq!(got, (body.as_bytes().to_vec(), result), "{answer}");
        }
    }

    #[test]
    fn a_server_that_says_nothing_more_is_left() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let quiet = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream.write_all(CHUNKED.as_bytes()).unwrap();
            // Open until the other side leaves.
            let _ = std::io::copy(&mut stream, &mut std::io::sink());
        });
        let idle = Duration::from_millis(200);
        let result = stream(&url.parse().unwrap(), idle, &Cancel::default(), &mut |_| {
            true
        });
        assert_eq!(result, Err(Cut::Broken));
        quiet.join().unwrap();
    }

    #[test]
    fn whoever_takes_it_can_leave() {
        let answer = || format!("{CHUNKED}5\r\nhello\r\n").into_bytes();
        // By wanting no more.
        let mut pieces = 0;
        let result = stream(
            &serve(vec![answer()]),
            IDLE,
            &Cancel::default(),
            &mut |_| {
                pieces += 1;
                false
            },
        );
        assert_eq!((pieces, result), (1, Err(Cut::Left)));
        // From another thread, while nothing comes.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url: url::Url = format!("http://{}/", listener.local_addr().unwrap())
            .parse()
            .unwrap();
        let cancel = Cancel::default();
        let given_up = cancel.clone();
        let quiet = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream.write_all(&answer()).unwrap();
            let _ = std::io::copy(&mut stream, &mut std::io::sink());
        });
        let result = stream(&url, IDLE, &cancel, &mut |_| {
            let given_up = given_up.clone();
            std::thread::spawn(move || given_up.cancel());
            true
        });
        assert_eq!(result, Err(Cut::Left));
        quiet.join().unwrap();
        // Before it began.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let result = stream(&url.parse().unwrap(), IDLE, &cancel, &mut |_| true);
        assert_eq!(result, Err(Cut::Left));
    }
}
