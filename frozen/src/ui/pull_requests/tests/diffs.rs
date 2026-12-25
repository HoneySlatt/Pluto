//! The side of the server that gives diffs, which is HTTP (`apps/server/src/pullRequest/http.ts`):
//! it answers each read as a test says, and tells what it was asked.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

use eframe::egui::Rect;
use serde_json::{Value, json};

use super::fake::Forge;

/// What the client is signed in with.
pub const TOKEN: &str = "a-bearer-nobody-else-reads";

pub const HUNK: &str = "@@ -10,3 +10,4 @@ fn turn() {\n     let wind = 3;\n-    let mill = wind;\n\
                        +    let mill = wind * 2;\n+    turn(mill);\n     done();\n";

/// A file of a patch as `git diff` writes it.
pub fn patch_of(path: &str, body: &str) -> String {
    format!(
        "diff --git a/{path} b/{path}\nindex 1111111..2222222 100644\n\
         --- a/{path}\n+++ b/{path}\n{body}"
    )
}

/// The only page of a diff (`PullRequestDiff`).
pub fn page(patch: &str) -> Value {
    json!({"patch": patch, "truncated": false, "nextCursor": null})
}

/// The one of a few files that most tests read.
pub fn small() -> Value {
    page(
        &[
            patch_of("src/mill.rs", HUNK),
            patch_of("src/wind/north.rs", "@@ -1 +1,2 @@\n-calm\n+storm\n+gust\n"),
            patch_of("tests/turning.rs", "@@ -0,0 +1 @@\n+#[test]\n"),
        ]
        .concat(),
    )
}

pub struct Diffs {
    heard: Receiver<(String, Value)>,
}

/// One read: its head, then its body whole.
fn read(stream: &TcpStream) -> Option<(String, Value)> {
    let mut stream = BufReader::new(stream);
    let mut head = String::new();
    let mut length = 0;
    loop {
        let mut line = String::new();
        stream.read_line(&mut line).ok()?;
        if line.trim().is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse().ok()?;
        }
        head += &line;
    }
    let mut body = vec![0; length];
    stream.read_exact(&mut body).ok()?;
    Some((head, serde_json::from_slice(&body).ok()?))
}

fn serve(
    mut stream: TcpStream,
    answer: &dyn Fn(&Value) -> Option<(u16, String)>,
    asked: &Sender<(String, Value)>,
) {
    let Some((head, payload)) = read(&stream) else {
        return;
    };
    // The test may have ended.
    let _ = asked.send((head, payload.clone()));
    // Without an answer the connection closes.
    let Some((status, body)) = answer(&payload) else {
        return;
    };
    let length = body.len();
    let head = format!(
        "HTTP/1.1 {status} Said\r\nContent-Type: application/json\r\nContent-Length: {length}\r\n\
         Connection: close\r\n\r\n"
    );
    // Whoever asked may have given up.
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body.as_bytes());
}

impl Diffs {
    /// The client's server answers from now on as `answer` says of each payload: a status and a
    /// body, or nothing for a connection that breaks. Each is answered on its own: one may wait.
    pub fn say(
        forge: &mut Forge,
        answer: impl Fn(&Value) -> Option<(u16, String)> + Send + Sync + 'static,
    ) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
        let origin = format!("http://{}", listener.local_addr().expect("its address"));
        let (asked, heard) = channel();
        let answer = Arc::new(answer);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let (answer, asked) = (answer.clone(), asked.clone());
                let stream = stream.expect("a connection");
                std::thread::spawn(move || serve(stream, &*answer, &asked));
            }
        });
        let app = forge.app();
        app.connect.server = origin;
        app.connect.token = TOKEN.to_owned().into();
        Self { heard }
    }

    /// The same page whatever is asked.
    pub fn always(forge: &mut Forge, answer: Value) -> Self {
        Self::say(forge, move |_| Some((200, answer.to_string())))
    }

    /// What was asked since the last look, besides which pull request it is of.
    pub fn asked(&self) -> Vec<Value> {
        let asked = self.heard.try_iter().map(|(head, mut payload)| {
            assert!(head.starts_with("POST /api/pull-requests/diff "), "{head}");
            let own = payload.as_object_mut().expect("a payload");
            let place = ["projectId", "host", "repository", "number"].map(|key| own.remove(key));
            assert!(place.iter().all(Option::is_some), "{place:?}");
            payload
        });
        asked.collect()
    }

    /// The heads of the requests since the last look.
    pub fn heads(&self) -> Vec<String> {
        self.heard.try_iter().map(|(head, _)| head).collect()
    }
}

impl Forge {
    /// Draws until no page of a diff is on its way.
    pub fn read_diffs(&mut self) {
        self.client.steps(3);
        self.serve();
        self.client.wait(|app| app.prs.fetches.is_empty());
        self.serve();
        self.client.steps(3);
        self.client.wait(|app| app.prs.fetches.is_empty());
    }

    /// Where the page has its Code tab: the sidebar has another word like it.
    pub fn code_tab(&self) -> Option<Rect> {
        let texts = self.client.texts();
        let (_, beside) = texts.iter().rfind(|(text, _)| text == "Timeline")?;
        let row = beside.center().y;
        let own =
            |(text, at): &&(String, Rect)| text == "Code" && (at.center().y - row).abs() < 4.0;
        texts.iter().find(own).map(|(_, at)| *at)
    }

    /// Goes to the Code tab of the page.
    pub fn show_code(&mut self) {
        let tab = self.code_tab().expect("the Code tab");
        self.client.click_at(tab.center());
    }

    /// Opens number 12 at its Code tab.
    pub fn open_code(&mut self) {
        self.open(12);
        self.show_code();
        self.read_diffs();
    }
}
