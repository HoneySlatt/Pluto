//! Drives the phone's core, without its screens, against a running fixture server
//! (`scripts/fixture-server.sh`), whose Claude calls no model: connects, lists the threads, sends a
//! prompt, approves a command, answers questions, reads a turn's diff, stops a turn, and comes back
//! by itself after the network is cut. Any step that does not end within 20 seconds fails.
//!
//! usage: cargo run -p pluto-ffi --example against_server -- <port> <token-file>
//!
//! Never against a real server: it starts turns.
use std::io;
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use pluto_ffi::{Core, Item, Listener, Target, ThreadView};

const PATIENCE: Duration = Duration::from_secs(20);

struct Silent;

impl Listener for Silent {
    fn changed(&self) {}
}

/// The network between the phone and the server: a relay that can be cut.
struct Wire {
    port: u16,
    cut: Arc<AtomicBool>,
    open: Arc<Mutex<Vec<TcpStream>>>,
}

impl Wire {
    fn to(server: u16) -> io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        let wire = Self {
            port: listener.local_addr()?.port(),
            cut: Arc::default(),
            open: Arc::default(),
        };
        let (cut, open) = (wire.cut.clone(), wire.open.clone());
        std::thread::spawn(move || {
            for phone in listener.incoming().flatten() {
                if cut.load(Ordering::SeqCst) {
                    continue;
                }
                let Ok(server) = TcpStream::connect(("127.0.0.1", server)) else {
                    continue;
                };
                relay(&phone, &server);
                relay(&server, &phone);
                if let Ok(mut open) = open.lock() {
                    open.extend([phone, server]);
                }
            }
        });
        Ok(wire)
    }

    fn cut(&self) {
        self.cut.store(true, Ordering::SeqCst);
        if let Ok(mut open) = self.open.lock() {
            for stream in open.drain(..) {
                let _ = stream.shutdown(Shutdown::Both);
            }
        }
    }

    fn mend(&self) {
        self.cut.store(false, Ordering::SeqCst);
    }
}

fn relay(from: &TcpStream, to: &TcpStream) {
    if let (Ok(mut from), Ok(mut to)) = (from.try_clone(), to.try_clone()) {
        std::thread::spawn(move || {
            let _ = io::copy(&mut from, &mut to);
            let _ = to.shutdown(Shutdown::Both);
        });
    }
}

/// Waits until `look` finds something, and says how long it took.
fn until<T>(what: &str, look: impl Fn() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(found) = look() {
            println!("ok  {what} ({} ms)", start.elapsed().as_millis());
            return found;
        }
        assert!(start.elapsed() < PATIENCE, "not seen: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Android's part in reconnecting (`RetryTimer.kt`): it waits, the core does not.
fn try_again_in_time(core: &Core) {
    if let Some(wait) = core.take_retry_wait() {
        std::thread::sleep(Duration::from_millis(wait));
        core.try_again();
    }
}

/// The text of the thread's answers.
fn answers(core: &Core, view: &ThreadView) -> String {
    let mut text = String::new();
    for item in &view.items {
        if let Item::Answer { key, .. } = item {
            for block in core.answer_blocks(key.clone()) {
                text.push_str(&format!("{block:?}\n"));
            }
        }
    }
    text
}

/// Sends `prompt` in the thread `id`, opened first.
fn say(core: &Core, id: &str, prompt: &str) {
    let sent = core.send(Target::Thread { id: id.to_owned() }, prompt.to_owned());
    assert_eq!(sent.error, None, "sending {prompt:?}");
}

fn main() {
    let mut args = std::env::args().skip(1);
    let (Some(port), Some(token)) = (args.next(), args.next()) else {
        eprintln!("usage: against_server <port> <token-file>");
        std::process::exit(2);
    };
    let port = port.parse().expect("a port");
    let token = std::fs::read_to_string(token).expect("the token's file");
    let wire = Wire::to(port).expect("a local port");
    let core = Core::new(String::new(), true, Arc::new(Silent));
    core.set_network(Some(1));

    core.connect(
        format!("http://127.0.0.1:{}", wire.port),
        token.trim().to_owned(),
        false,
    );
    until("connected", || core.online().then_some(()));
    core.set_chat(false);
    let threads = until("the threads are listed", || {
        let drawer = core.drawer(String::new());
        (!drawer.active.is_empty()).then_some(drawer.active.len())
    });
    println!("    {threads} active threads");

    let sent = core.send(Target::Code, "approve the first thing".to_owned());
    assert_eq!(sent.error, None);
    let id = sent.created.expect("a new thread");
    core.select(Some(id.clone()));
    let thread = || core.thread(id.clone());

    let approval = until("an approval shows", || thread().approvals.pop());
    if approval.detail.is_empty() {
        until("the approval names its command", || {
            let card = thread().approvals.pop()?;
            (!card.detail.is_empty()).then_some(())
        });
    }
    println!("    {approval:#?}");
    let approve = approval.pair.last().expect("Approve");
    core.respond(
        id.clone(),
        approval.request_id.clone(),
        approve.decision.clone(),
    );
    until("the command ran", || {
        answers(&core, &thread())
            .contains("cleaned and installed")
            .then_some(())
    });
    until("the turn ended", || (!thread().running).then_some(()));

    say(&core, &id, "ask me now");
    let card = until("the questions show", || thread().questions.pop());
    println!("    {card:#?}");
    let pick = |question: usize, option: usize| {
        let question = &card.questions[question];
        let value = question.options[option].value.clone();
        core.pick_answer(
            id.clone(),
            card.request_id.clone(),
            question.id.clone(),
            value,
        );
    };
    pick(0, 1);
    pick(1, 0);
    pick(1, 2);
    assert!(
        core.submit_answers(id.clone(), card.request_id.clone())
            .is_some()
    );
    until("the answers arrived", || {
        let text = answers(&core, &thread());
        ["blue", "server", "docs"]
            .iter()
            .all(|word| text.contains(word))
            .then_some(())
    });
    until("the turn ended", || (!thread().running).then_some(()));

    say(&core, &id, "edit the notes");
    let changes = until("the changed files show", || {
        thread().items.into_iter().find_map(|item| match item {
            Item::Answer { changes, .. } => changes,
            _ => None,
        })
    });
    println!("    {changes:?}");
    let files = until("the diff loads", || {
        core.ask_diff(id.clone(), None);
        let files = core.diff_files(core.diff(id.clone(), None).key?);
        (!files.is_empty()).then_some(files)
    });
    assert_eq!(files[0].name, "notes.md");

    say(&core, &id, "slow work");
    until("the work streams", || {
        answers(&core, &thread()).contains("Step 1").then_some(())
    });
    wire.cut();
    until("the cut is noticed", || (!core.online()).then_some(()));
    wire.mend();
    until("connected again by itself", || {
        try_again_in_time(&core);
        core.online().then_some(())
    });
    until("the work goes on", || {
        answers(&core, &thread()).contains("Step 5").then_some(())
    });
    core.stop(id.clone());
    until("the turn stopped", || (!thread().running).then_some(()));
    println!("all seen");
}
