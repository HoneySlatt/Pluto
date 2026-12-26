//! A server that is lost, until it is back: what the composer's notice says, when the tries go and
//! what stops them. The core's tests (`pluto_core::server_link`) hold the rule itself.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::time::{Duration, Instant};

use egui_kittest::kittest::Queryable;

use super::*;
use crate::app::{LOST_OFFERS_ANOTHER, LOST_SHOWS, Screen};

const REFUSED: &str = "Server refused the connection (HTTP 401). Check authentication and server \
                       compatibility.";

/// Another connection starts, which has not synchronized.
fn start(desk: &mut Desk) {
    let (connection, actions, events) = Connection::fake(crate::repaint(&desk.harness.ctx));
    desk.app().link.hold(connection);
    (desk.actions, desk.events) = (actions, events);
}

fn end(desk: &mut Desk, error: &str) {
    desk.receive(Event::Disconnected(error.into()));
}

/// The window on a server that failed eight times in a row: the next try is minutes away.
fn long_lost() -> Desk {
    let mut desk = Desk::new();
    end(&mut desk, "gone");
    for _ in 0..8 {
        start(&mut desk);
        end(&mut desk, "gone");
    }
    desk
}

fn wait(desk: &mut Desk) -> Option<Duration> {
    let at = desk.app().link.next_try()?;
    Some(at.saturating_duration_since(Instant::now()))
}

fn age(desk: &mut Desk, longer: Duration) {
    desk.app().link.lose_earlier(longer);
    desk.steps(2);
}

/// Whether a try went since the connections were `before`.
fn tried(desk: &mut Desk, before: u64) -> bool {
    desk.steps(2);
    desk.app().link.generation() > before
}

/// Whether the button that shows `label` has the keyboard.
fn has_keyboard(desk: &Desk, label: &str) -> bool {
    let ctx = &desk.harness.ctx;
    let focused = ctx.memory(|memory| memory.focused());
    let Some(button) = focused.and_then(|id| ctx.read_response(id)) else {
        return false;
    };
    let texts = desk.texts();
    let mut shown = texts.iter().filter(|(text, _)| text == label);
    shown.any(|(_, rect)| button.rect.contains_rect(*rect))
}

/// Goes with Tab to the button that shows `label`.
fn tab_to(desk: &mut Desk, label: &str) {
    for _ in 0..80 {
        desk.key(egui::Key::Tab, NONE);
        if has_keyboard(desk, label) {
            return;
        }
    }
    panic!("Tab does not reach {label:?}");
}

/// A server that refuses every key: its address, a word for each connection it took, and the way to
/// have it answer the last.
fn refusing() -> (String, mpsc::Receiver<()>, mpsc::Sender<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a free port");
    let address = format!("http://{}", listener.local_addr().expect("an address"));
    let (took, taken) = mpsc::channel();
    let (answer, answers) = mpsc::channel();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.expect("the client");
            let _ = stream.read(&mut [0; 4096]);
            if took.send(()).is_err() || answers.recv().is_err() {
                return;
            }
            let answer =
                "HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            let _ = stream.write_all(answer.as_bytes());
        }
    });
    (address, taken, answer)
}

fn focus(desk: &mut Desk, focused: bool) {
    desk.harness.input_mut().focused = focused;
    desk.harness.event(egui::Event::WindowFocused(focused));
    desk.steps(1);
}

#[test]
fn the_tries_slow_down_and_the_notice_says_when_the_next_one_comes() {
    let mut desk = Desk::new();
    end(&mut desk, "gone");
    assert!(!desk.shows("is reconnecting"));
    age(&mut desk, LOST_SHOWS);
    assert!(desk.shows("127.0.0.1:1 is reconnecting"));
    assert!(desk.shows("Next try within a minute"));
    assert!(desk.shows("Retry now") && !desk.shows("Change server"));

    let mut desk = long_lost();
    let next = wait(&mut desk).expect("a try");
    // Half of 256 s at least: it was 15 s at most.
    assert!(next > Duration::from_secs(120), "{next:?}");
    age(&mut desk, LOST_SHOWS);
    assert!(desk.shows("Next try at "), "{:?}", desk.texts());

    // A try on its way changes no word: it may fail at once.
    start(&mut desk);
    desk.steps(2);
    assert!(desk.shows("Next try within a minute") && desk.shows("Retry now"));
    end(&mut desk, "gone");

    // What appears later leaves the button to press where it was.
    let place = |desk: &Desk| {
        let texts = desk.texts();
        let retry = texts.iter().find(|(text, _)| text == "Retry now");
        retry.map(|(_, rect)| *rect).expect("the button")
    };
    let before = place(&desk);
    age(&mut desk, LOST_OFFERS_ANOTHER);
    assert!(desk.shows("Change server"));
    assert_eq!(place(&desk), before);
}

/// Minutes from the next try, the window draws no more than it does with a server that answers.
#[test]
fn a_server_that_stays_lost_draws_nothing_at_rest() {
    let mut desk = long_lost();
    desk.app().link.lose_earlier(LOST_OFFERS_ANOTHER);
    desk.steps(60);
    let windows = &desk.harness.output().viewport_output;
    let rest = windows[&egui::ViewportId::ROOT].repaint_delay;
    assert!(rest > Duration::from_secs(5), "{rest:?}");

    // Nor does it miss the frame where the notice changes, four seconds from here.
    let mut desk = long_lost();
    let soon = LOST_OFFERS_ANOTHER - Duration::from_secs(4);
    desk.app().link.lose_earlier(soon);
    desk.steps(60);
    let since = desk.app().link.lost().expect("lost").since;
    let left = LOST_OFFERS_ANOTHER.saturating_sub(since.elapsed());
    desk.steps(1);
    let windows = &desk.harness.output().viewport_output;
    let rest = windows[&egui::ViewportId::ROOT].repaint_delay;
    // A machine so slow that these frames took it past that has nothing to say.
    assert!(rest <= left || left.is_zero(), "{rest:?}, {left:?}");
}

#[test]
fn a_try_goes_at_once_when_asked_and_when_the_window_is_back() {
    // By the pointer, then by the keyboard.
    for keyboard in [false, true] {
        let mut desk = long_lost();
        age(&mut desk, LOST_SHOWS);
        desk.read();
        let before = desk.app().link.generation();
        if keyboard {
            tab_to(&mut desk, "Retry now");
            desk.key(egui::Key::Enter, NONE);
        } else {
            desk.click("Retry now");
        }
        assert!(tried(&mut desk, before), "{keyboard}");
        // The delays start over too.
        let next = wait(&mut desk);
        assert!(next < Some(Duration::from_secs(3)), "{next:?}");
    }

    let mut desk = long_lost();
    let before = desk.app().link.generation();
    focus(&mut desk, false);
    assert!(!tried(&mut desk, before));
    focus(&mut desk, true);
    assert!(tried(&mut desk, before));
}

#[test]
fn a_refused_key_is_said_at_once_and_tried_again_when_asked() {
    let mut desk = Desk::new();
    end(&mut desk, REFUSED);
    assert!(desk.shows("127.0.0.1:1 is offline") && desk.shows("(HTTP 401)"));
    assert!(desk.shows("Change server"));
    assert_eq!(wait(&mut desk), None);
    let before = desk.app().link.generation();
    assert!(!tried(&mut desk, before));
    desk.click("Reconnect");
    assert!(tried(&mut desk, before));

    // The connection screen takes another key.
    let mut desk = Desk::new();
    end(&mut desk, REFUSED);
    desk.click("Change server");
    assert!(desk.app().screen == Screen::Connect);
}

/// Over a real socket: one try at each return to the window, never two at once, none by itself.
#[test]
fn a_refused_key_is_tried_once_at_each_return_to_the_window() {
    let (address, taken, answer) = refusing();
    let mut desk = Desk::new();
    let key = zeroize::Zeroizing::new("this-key".to_owned());
    desk.app().link.aim(address, Some(key));
    start(&mut desk);
    end(&mut desk, REFUSED);
    // An hour later, still none.
    age(&mut desk, Duration::from_secs(3600));
    std::thread::sleep(Duration::from_millis(300));
    desk.steps(20);
    assert!(taken.try_recv().is_err());
    for time in 0..5 {
        let before = desk.app().link.generation();
        focus(&mut desk, false);
        focus(&mut desk, true);
        let went = taken.recv_timeout(Duration::from_secs(10));
        went.expect("a try at the return");
        // It is refused until the server says otherwise, and says why.
        assert!(desk.shows("(HTTP 401)"), "{time}");
        focus(&mut desk, false);
        focus(&mut desk, true);
        desk.steps(5);
        assert_eq!(desk.app().link.generation(), before + 1, "{time}: at once");
        answer.send(()).expect("the server");
        let until = Instant::now() + Duration::from_secs(10);
        while desk.app().link.connection().is_some() {
            assert!(Instant::now() < until, "{time}: no answer");
            std::thread::sleep(Duration::from_millis(5));
            desk.steps(1);
        }
        desk.steps(5);
        assert!(
            desk.shows("is offline") && desk.shows("Reconnect"),
            "{time}"
        );
        assert_eq!(
            desk.app().link.generation(),
            before + 1,
            "{time}: by itself"
        );
        assert!(taken.try_recv().is_err(), "{time}");
    }
}

/// What goes on in the thread hides a server that comes back by itself, never a refused key.
#[test]
fn a_refused_key_comes_before_what_goes_on() {
    let mut desk = Desk::new();
    let mut thread = row("a");
    let task = json!({"taskId": "t", "kind": "command", "description": "npm run dev"});
    thread["pendingBackgroundTasks"] = json!([task]);
    super::side_by_side::list(&mut desk, thread);
    assert!(desk.shows("npm run dev"), "{:?}", desk.texts());
    end(&mut desk, "gone");
    age(&mut desk, LOST_OFFERS_ANOTHER);
    assert!(desk.shows("npm run dev") && !desk.shows("is reconnecting"));
    start(&mut desk);
    end(&mut desk, REFUSED);
    for wanted in ["is offline", "(HTTP 401)", "Reconnect", "Change server"] {
        assert!(desk.shows(wanted), "{wanted}: {:?}", desk.texts());
    }
    assert!(!desk.shows("npm run dev"));
    // While it is tried again too.
    start(&mut desk);
    desk.steps(2);
    assert!(desk.shows("(HTTP 401)") && !desk.shows("npm run dev"));
}

#[test]
fn words_that_a_refused_key_stops_come_back_and_say_why() {
    let mut desk = Desk::new();
    end(&mut desk, REFUSED);
    // Send is off: the words stay where they are, and Enter says why.
    desk.send("my words");
    assert_eq!(desk.app().composer, "my words");
    let why = "The server refused this client's key. Message not sent.";
    let texts = desk.texts();
    assert!(texts.iter().any(|(text, _)| text == why), "{texts:?}");
    // A message on its way already, then the same while the key is tried again.
    for again in [false, true] {
        if again {
            start(&mut desk);
        }
        let app = desk.app();
        app.composer = "my words".into();
        let draft = app.take_composer();
        assert_eq!(app.composer, "");
        app.hold_sent("command:c".into(), "a".into(), draft);
        app.dispatch(json!({"type": "message.dispatch", "commandId": "c", "threadId": "a"}));
        desk.steps(3);
        assert_eq!(desk.app().composer, "my words", "{again}");
        let said = "The server refused this client's key. Message not sent. Your text is back in \
                    the composer.";
        // These words alone, said once.
        let texts = desk.texts();
        assert!(texts.iter().any(|(text, _)| text == said), "{texts:?}");
    }
}

/// The button says another thing while its try is on its way, and stays the same button.
#[test]
fn the_notices_button_keeps_the_keyboard() {
    let mut desk = Desk::new();
    end(&mut desk, REFUSED);
    // Whatever the try hears, the notice stays.
    age(&mut desk, LOST_OFFERS_ANOTHER);
    tab_to(&mut desk, "Reconnect");
    desk.key(egui::Key::Enter, NONE);
    start(&mut desk);
    desk.steps(2);
    assert!(has_keyboard(&desk, "Retry now"), "{:?}", desk.texts());
    end(&mut desk, REFUSED);
    assert!(has_keyboard(&desk, "Reconnect"));
    // It shows where it is, and has a name for a screen reader.
    let button = desk.harness.get_by_label("Reconnect").rect();
    let ring = egui::Stroke::new(2.0, crate::theme::primary());
    let mut drawn = desk.harness.output().shapes.iter().map(|it| &it.shape);
    assert!(drawn.any(|shape| matches!(shape, egui::Shape::Rect(it)
        if it.stroke == ring && it.rect == button.expand(1.0))));
    let named = |label: &str| desk.harness.query_all_by_label(label).count();
    assert_eq!((named("Reconnect"), named("Change server")), (1, 1));
    desk.picture("refused-key-keyboard");
}

/// The hour told is past, or not the right one, once the machine slept: a try goes.
#[test]
fn a_machine_that_wakes_up_tries_again() {
    let mut desk = long_lost();
    age(&mut desk, LOST_SHOWS);
    assert!(desk.shows("Next try at "));
    let before = desk.app().link.generation();
    assert!(!tried(&mut desk, before));
    desk.app().link.sleep_through(Duration::from_secs(3600));
    assert!(tried(&mut desk, before));
    assert!(!desk.shows("Next try at "));
    // The delays start over too.
    assert!(wait(&mut desk) < Some(Duration::from_secs(3)));
}

#[test]
fn leaving_a_lost_server_ends_the_tries() {
    let mut desk = Desk::new();
    end(&mut desk, "gone");
    assert!(wait(&mut desk).is_some());
    desk.app().change_server();
    let before = desk.app().link.generation();
    // Past the 250 ms that the first try waits at most.
    std::thread::sleep(Duration::from_millis(300));
    assert!(!tried(&mut desk, before));
    assert!(desk.app().link.lost().is_none() && wait(&mut desk).is_none());
    assert!(desk.app().screen == Screen::Connect);
}

/// A real try, over a socket: to the server that the connection screen gave, with its key.
#[test]
fn a_try_goes_to_the_server_in_use_with_its_key() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a free port");
    let address = listener.local_addr().expect("an address");
    let (heard, requests) = mpsc::channel();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut request = [0; 4096];
            let read = stream.and_then(|mut stream| stream.read(&mut request));
            let request = String::from_utf8_lossy(&request[..read.unwrap_or(0)]).to_lowercase();
            // Each is hung up on, like by a server that starts and stops.
            if heard.send(request).is_err() {
                return;
            }
        }
    });
    let mut desk = Desk::new();
    desk.app().change_server();
    desk.app().connect.server = format!("http://{address}");
    desk.app().connect.token = zeroize::Zeroizing::new("this-key".into());
    let ctx = desk.harness.ctx.clone();
    desk.app().connect_now(&ctx);
    let first = requests.recv_timeout(Duration::from_secs(10));
    assert!(first.expect("a connection").starts_with("get /ws?"));
    // It answers, then goes.
    start(&mut desk);
    desk.receive(Event::Data(
        Route::Config,
        json!({"type": "snapshot", "config": {"settings": {}}}),
    ));
    assert!(desk.app().connected());
    end(&mut desk, "gone");

    let until = Instant::now() + Duration::from_secs(20);
    let mut tries = Vec::new();
    while tries.len() < 2 {
        assert!(Instant::now() < until, "{} tries", tries.len());
        desk.steps(1);
        tries.extend(requests.try_recv());
        std::thread::sleep(Duration::from_millis(5));
    }
    for asked in tries {
        assert!(asked.starts_with("get /ws?"), "{asked}");
        assert!(asked.contains("authorization: bearer this-key\r\n"));
    }
    assert!(desk.app().screen == Screen::Main);
}

/// Whatever server answers there, what the client follows is followed again, and what an older
/// connection says late is not heard.
#[test]
fn a_server_that_is_back_is_followed_again_whichever_it_is() {
    let config = |id: &str| {
        let environment = json!({"environmentId": id});
        let config = json!({"type": "snapshot", "config": {"environment": environment}});
        Event::Data(Route::Config, config)
    };
    let mut desk = Desk::new();
    start(&mut desk);
    desk.receive(config("one"));
    end(&mut desk, "gone");
    for id in ["one", "another"] {
        start(&mut desk);
        let late = desk.events.clone();
        end(&mut desk, "gone");
        start(&mut desk);
        assert!(late.send(Event::Disconnected("late".into())).is_err());
        desk.app().composer = "a draft".into();
        desk.receive(config(id));
        assert!(desk.app().connected() && desk.app().link.lost().is_none());
        assert_eq!(desk.app().link.environment(), Some(id));
        assert_eq!(desk.app().toasts.titles().last(), Some(&"Reconnected"));
        let sent = desk.sent();
        let followed = sent
            .iter()
            .any(|action| matches!(action, Action::Select(Some(id)) if id == "a"));
        assert!(followed, "{id}: {} actions", sent.len());
        assert_eq!(desk.app().composer, "a draft");
        end(&mut desk, "gone");
    }
}

/// The notice at every width, in the folder that `PLUTO_SETTINGS_SNAPSHOT_DIR` names.
#[test]
fn the_notice_of_a_lost_server_fits_every_width() {
    for (name, error, title) in [
        ("lost-server", "gone", "is reconnecting"),
        ("refused-key", REFUSED, "is offline"),
    ] {
        for width in [1440.0, 720.0, 360.0] {
            let mut desk = long_lost();
            start(&mut desk);
            end(&mut desk, error);
            desk.app().link.lose_earlier(LOST_OFFERS_ANOTHER);
            desk.harness.set_size(egui::vec2(width, 900.0));
            desk.steps(8);
            let retry = if error == REFUSED {
                "Reconnect"
            } else {
                "Retry now"
            };
            for button in [retry, "Change server"] {
                let texts = desk.texts();
                let found = texts.iter().find(|(text, _)| text == button);
                let (_, rect) = found.unwrap_or_else(|| panic!("{button} at {width}: {texts:?}"));
                assert!(
                    rect.left() >= 0.0 && rect.right() <= width,
                    "{button} at {width}"
                );
            }
            assert!(desk.shows("127.0.0.1:1"), "{title} at {width}");
            desk.picture(name);
        }
    }
}
