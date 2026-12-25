//! A pairing link, scanned as a QR code or pasted: what it says, then its code traded for a
//! session token (`pluto_core::access::pair`).
//!
//! The code never comes back to Kotlin, whose records print all they hold: it stays in a
//! [`Pairing`], which only gives the address.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use pluto_core::access::{Unpaired, pair};
use pluto_core::peer_links::{holds_pairing_code, written_pairing_link};
use pluto_core::protocol::socket_url;
use zeroize::Zeroizing;

use super::{Net, Session};
use crate::{Core, Hub};

/// The way to a server that a pairing link gives, for one use.
#[derive(uniffi::Object)]
pub struct Pairing {
    address: String,
    /// None once the server took it or refused it, and while it is on its way there: two presses,
    /// or two pictures of one code, pair once.
    code: Mutex<Option<Zeroizing<String>>>,
    /// Set once the server took it or refused it.
    spent: AtomicBool,
}

impl Pairing {
    fn code(&self) -> std::sync::MutexGuard<'_, Option<Zeroizing<String>>> {
        self.code.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[uniffi::export]
impl Pairing {
    /// Where the code goes, and nowhere else: the scheme and the host.
    pub fn address(&self) -> String {
        self.address.clone()
    }

    /// Whether the code can no longer serve. One on its way may still come back.
    pub fn spent(&self) -> bool {
        self.spent.load(Ordering::Acquire)
    }
}

/// What a scanned or pasted text says.
#[derive(uniffi::Enum)]
pub enum Scanned {
    Link {
        pairing: Arc<Pairing>,
    },
    /// Not a way to a server, in words that never quote it.
    Refused {
        why: String,
        /// It holds a pairing code all the same, so a field must not show it.
        secret: bool,
    },
}

/// Reads `text` and sends nothing. Every text without a pairing link to an address this app
/// connects to is refused, and one that holds a code all the same is told as secret.
#[uniffi::export]
pub fn scanned(text: String) -> Scanned {
    let text = Zeroizing::new(text);
    let link = written_pairing_link(&text).and_then(|link| Some((link.origin?, link.code)));
    let Some((address, code)) = link else {
        return Scanned::Refused {
            why: "This is not a Pluto pairing code.".into(),
            secret: holds_pairing_code(&text),
        };
    };
    if let Err(why) = socket_url(&address) {
        return Scanned::Refused { why, secret: true };
    }
    let code = Mutex::new(Some(code));
    let pairing = Arc::new(Pairing {
        address,
        code,
        spent: AtomicBool::new(false),
    });
    Scanned::Link { pairing }
}

#[uniffi::export]
impl Core {
    /// Trades the code of `pairing` for a session token, connects with it, and gives it for the
    /// phone to remember. Waits for the server, so never on the interface's thread. None when the
    /// code is already on its way or spent, when the session went elsewhere meanwhile, and when
    /// the server gives no token, which `Net::Disconnected` then says.
    pub fn pair(&self, pairing: Arc<Pairing>) -> Option<String> {
        let code = pairing.code().take()?;
        let server = &pairing.address;
        let attempt = self.update(|app, hub| app.session.start_pairing(hub, server));
        let answer = pair(server, &code);
        match &answer {
            Err(Unpaired::Failed(_)) => *pairing.code() = Some(code),
            Ok(_) | Err(Unpaired::Refused(_)) => pairing.spent.store(true, Ordering::Release),
        }
        self.update(|app, hub| app.session.paired(hub, attempt, answer))
    }
}

impl Session {
    /// The session waits for a token of `server`. Returns this attempt, for `paired`.
    fn start_pairing(&mut self, hub: &Arc<Hub>, server: &str) -> u64 {
        self.server = server.to_owned();
        self.token = None;
        self.established = false;
        self.retries.start_over();
        self.launch = None;
        self.net = Net::Connecting;
        // Without a token this only ends the connection there was.
        self.open(hub, false);
        self.generation
    }

    fn paired(
        &mut self,
        hub: &Arc<Hub>,
        attempt: u64,
        answer: Result<Zeroizing<String>, Unpaired>,
    ) -> Option<String> {
        if self.generation != attempt {
            return None;
        }
        let refused = matches!(answer, Err(Unpaired::Refused(_)));
        match answer {
            Ok(token) => {
                self.connect(hub, self.server.clone(), token.clone(), false);
                Some(token.to_string())
            }
            Err(Unpaired::Refused(why) | Unpaired::Failed(why)) => {
                self.net = Net::Disconnected {
                    error: Some(why),
                    refused,
                };
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};

    use super::super::fake_server::{core, online};
    use super::*;

    const CODE: &str = "PAIRCODE7Q2X";
    const TOKEN: &str = "session-token-1f3a";

    fn read(text: &str) -> Result<Arc<Pairing>, (String, bool)> {
        match scanned(text.into()) {
            Scanned::Link { pairing } => Ok(pairing),
            Scanned::Refused { why, secret } => Err((why, secret)),
        }
    }

    fn net(core: &Core) -> Net {
        core.shell().net
    }

    /// A server that the test answers for, and a way to it.
    fn server() -> (TcpListener, Arc<Pairing>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let pairing = read(&format!("{address}/pair#token={CODE}")).unwrap();
        assert!(pairing.address() == address && !pairing.spent());
        (listener, pairing)
    }

    /// Takes one request, whole for what these tests ask.
    fn request(listener: &TcpListener) -> (TcpStream, String) {
        let (mut stream, _) = listener.accept().unwrap();
        let mut text = String::new();
        let mut buffer = [0; 4096];
        while !text.contains("\r\n\r\n") || text.contains("/oauth/") && !text.contains(CODE) {
            let size = stream.read(&mut buffer).unwrap();
            assert!(size > 0, "{text}");
            text.push_str(std::str::from_utf8(&buffer[..size]).unwrap());
        }
        (stream, text)
    }

    /// Answers, then hangs up as the request asks.
    fn answer(mut stream: TcpStream, status: &str, body: &str) {
        let size = body.len();
        let head = format!("HTTP/1.1 {status}\r\nContent-Length: {size}\r\n\r\n");
        stream.write_all((head + body).as_bytes()).unwrap();
    }

    fn gives_a_token(stream: TcpStream) {
        let body = format!(r#"{{"access_token":"{TOKEN}","token_type":"Bearer"}}"#);
        answer(stream, "200 OK", &body);
    }

    #[test]
    fn a_link_gives_its_address_and_keeps_its_code() {
        for (text, address) in [
            (
                "http://192.168.1.4:3773/pair#token=PAIRCODE7Q2X",
                "http://192.168.1.4:3773",
            ),
            (
                " https://box.example/pair#token=PAIRCODE7Q2X\n",
                "https://box.example",
            ),
            (
                "t3code://pair?pairingUrl=http%3A%2F%2F10.0.0.2%3A3773%2Fpair%23token%3DPAIRCODE7Q2X",
                "http://10.0.0.2:3773",
            ),
            // What it says before the @ is no address.
            (
                "https://good.example@box.example/pair#token=PAIRCODE7Q2X",
                "https://box.example",
            ),
        ] {
            let pairing = read(text).unwrap();
            assert_eq!(pairing.address(), address);
            assert_eq!(***pairing.code().as_ref().unwrap(), *CODE);
        }
    }

    #[test]
    fn any_other_code_is_refused_in_words_that_do_not_quote_it() {
        let long = format!("https://box.example/pair#token={}", "A".repeat(3_969));
        assert_eq!(long.len(), 4_000);
        for other in [
            "",
            "Hello, world",
            "https://shop.example/",
            "https://shop.example/?token=PAIRCODE7Q2X",
            "pluto://thread/7",
            "pluto://pair#token=PAIRCODE7Q2X",
            "http://192.168.1.4:3773/pair",
            "http://192.168.1.4:3773/pair#token=",
            "http://192.168.1.4:99999/pair#token=PAIRCODE7Q2X",
            &long,
        ] {
            let why = read(other).err().expect(other);
            let expected = ("This is not a Pluto pairing code.".to_owned(), false);
            assert_eq!(why, expected, "{other}");
        }
        // Its code would cross a public network in clear.
        let why = read("http://box.example.org/pair#token=PAIRCODE7Q2X");
        let (why, secret) = why.err().unwrap();
        assert!(
            secret && why.contains("HTTPS") && !why.contains(CODE),
            "{why}"
        );
    }

    /// Never a third way, where a field would show the code, or the server get words with it.
    #[test]
    fn a_text_that_holds_a_code_gives_it_alone_or_is_secret() {
        const LINK: &str = "http://192.168.1.4:3773/pair#token=PAIRCODE7Q2X";
        for text in [
            "http://192.168.1.4:3773/pair/#token=PAIRCODE7Q2X".to_owned(),
            format!("Pair here: {LINK}"),
            format!("{LINK} see you"),
        ] {
            let pairing = read(&text).unwrap_or_else(|refusal| panic!("{text}: {refusal:?}"));
            assert_eq!(pairing.address(), "http://192.168.1.4:3773", "{text}");
            assert_eq!(***pairing.code().as_ref().unwrap(), *CODE, "{text}");
        }
        for text in [
            // Where the code ends cannot be told.
            format!("{LINK}+see+you"),
            format!("{LINK}%20see%20you"),
            format!("Pair here: {LINK}</a"),
            // They lead to no address that the app connects to.
            format!("Pair here: ftp://192.168.1.4/pair#token={CODE}"),
            format!("Pair here: http://box.example.org/pair#token={CODE}"),
            format!("t3code://pair?pairingUrl=ftp%3A%2F%2Fbox%2Fpair%23token%3D{CODE}"),
        ] {
            let (why, secret) = read(&text).err().unwrap_or_else(|| panic!("{text}"));
            assert!(secret && !why.contains(CODE), "{text}: {why}");
        }
    }

    #[test]
    fn a_code_pairs_once_and_its_token_connects() {
        let (listener, pairing) = server();
        let core = core();
        std::thread::scope(|scope| {
            let paired = scope.spawn(|| core.pair(pairing.clone()));
            let (stream, text) = request(&listener);
            assert!(text.starts_with("POST /oauth/token ") && text.contains(CODE));
            assert_eq!(net(&core), Net::Connecting);
            // Another press, or another picture of the same code.
            assert_eq!(core.pair(pairing.clone()), None);
            assert_eq!(net(&core), Net::Connecting);
            gives_a_token(stream);
            assert_eq!(paired.join().unwrap().as_deref(), Some(TOKEN));
        });
        // The next that comes is the session's, with the token.
        let (_stream, text) = request(&listener);
        assert!(text.starts_with("GET ") && text.contains(&format!("Bearer {TOKEN}")));
        assert!(!text.contains(CODE));
        assert_eq!(net(&core), Net::Connecting);
        assert!(pairing.spent());
        assert_eq!(core.pair(pairing), None);
        listener.set_nonblocking(true).unwrap();
        assert!(listener.accept().is_err());
    }

    #[test]
    fn a_refused_code_is_spent_and_the_screen_says_so() {
        let (listener, pairing) = server();
        let core = core();
        std::thread::scope(|scope| {
            let paired = scope.spawn(|| core.pair(pairing.clone()));
            answer(request(&listener).0, "401 Unauthorized", "{}");
            assert_eq!(paired.join().unwrap(), None);
        });
        assert!(pairing.spent());
        let Net::Disconnected { error, refused } = net(&core) else {
            panic!("{:?}", net(&core));
        };
        let error = error.unwrap();
        assert!(refused && error.contains("already used") && !error.contains(CODE));
    }

    #[test]
    fn a_code_that_did_not_arrive_serves_again() {
        let (listener, pairing) = server();
        let address = listener.local_addr().unwrap();
        drop(listener);
        let core = core();
        assert_eq!(core.pair(pairing.clone()), None);
        let failed = Net::Disconnected {
            error: Some("The server could not be reached.".into()),
            refused: false,
        };
        assert_eq!(net(&core), failed);
        assert!(!pairing.spent());

        let listener = TcpListener::bind(address).unwrap();
        std::thread::scope(|scope| {
            let paired = scope.spawn(|| core.pair(pairing.clone()));
            gives_a_token(request(&listener).0);
            assert_eq!(paired.join().unwrap().as_deref(), Some(TOKEN));
        });
    }

    /// The screen drops a link that is spent, and the code of this one may come back.
    #[test]
    fn a_code_on_its_way_is_not_spent() {
        let (listener, pairing) = server();
        let core = core();
        std::thread::scope(|scope| {
            let paired = scope.spawn(|| core.pair(pairing.clone()));
            let (stream, _) = request(&listener);
            assert!(!pairing.spent());
            // Another press on Connect.
            assert_eq!(core.pair(pairing.clone()), None);
            assert!(!pairing.spent());
            // The server goes without a word.
            drop(stream);
            assert_eq!(paired.join().unwrap(), None);
            assert!(!pairing.spent());

            let paired = scope.spawn(|| core.pair(pairing.clone()));
            gives_a_token(request(&listener).0);
            assert_eq!(paired.join().unwrap().as_deref(), Some(TOKEN));
            assert!(pairing.spent());
        });
    }

    #[test]
    fn the_last_servers_token_does_not_go_to_the_new_one() {
        let (listener, pairing) = server();
        let core = core();
        let _last = online(&core);
        std::thread::scope(|scope| {
            let paired = scope.spawn(|| core.pair(pairing.clone()));
            let (stream, text) = request(&listener);
            assert!(
                text.starts_with("POST ") && !text.contains("Bearer"),
                "{text}"
            );
            let connects = core.hub.lock().session.connection.is_some();
            assert!(!connects, "with the token of the last server");
            answer(stream, "401 Unauthorized", "{}");
            assert_eq!(paired.join().unwrap(), None);
        });
        // Nor when something tries the connection again.
        core.retry();
        assert!(core.hub.lock().session.connection.is_none());
    }

    /// A remembered server's launch has screens of its own, which hold no link.
    #[test]
    fn a_pairing_after_a_refused_launch_is_no_launch() {
        let (listener, pairing) = server();
        let core = core();
        core.connect(pairing.address(), "expired".into(), true);
        answer(request(&listener).0, "401 Unauthorized", "");
        let start = std::time::Instant::now();
        while net(&core) == Net::Connecting {
            assert!(start.elapsed().as_secs() < 10);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(matches!(
            net(&core),
            Net::Disconnected { refused: true, .. }
        ));
        assert_eq!(core.shell().launch, Some(false));
        std::thread::scope(|scope| {
            let paired = scope.spawn(|| core.pair(pairing.clone()));
            let (stream, _) = request(&listener);
            assert_eq!(net(&core), Net::Connecting);
            assert_eq!(core.shell().launch, None);
            answer(stream, "401 Unauthorized", "{}");
            assert_eq!(paired.join().unwrap(), None);
        });
    }

    #[test]
    fn a_late_token_changes_nothing_once_the_session_went_elsewhere() {
        let (listener, pairing) = server();
        let core = core();
        std::thread::scope(|scope| {
            let paired = scope.spawn(|| core.pair(pairing.clone()));
            let (stream, _) = request(&listener);
            core.disconnect();
            let other = online(&core);
            gives_a_token(stream);
            assert_eq!(paired.join().unwrap(), None);
            assert!(core.online());
            drop(other);
        });
        listener.set_nonblocking(true).unwrap();
        assert!(listener.accept().is_err());
    }
}
