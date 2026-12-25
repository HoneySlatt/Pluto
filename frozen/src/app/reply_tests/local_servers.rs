//! The local servers in the thread's details: whose they are, where each opens, how one stops, and
//! how long the server is asked for them.

use egui_kittest::kittest::Queryable;

use super::side_by_side::both;
use super::*;
use crate::app::PanelTab;
use crate::preview::FakeBrowser;

const LIST: &str = "discovered-servers";
/// The subscription neither started nor ended.
const UNCHANGED: [bool; 0] = [];

/// A server on `port`, started by the agent of `thread`.
pub(super) fn server(port: u16, thread: &str) -> Value {
    json!({"host": "localhost", "port": port, "url": format!("http://localhost:{port}/"),
        "processName": "vite", "pid": 1000 + u32::from(port), "terminal": null,
        "agent": {"threadId": thread}})
}

fn listed(desk: &mut Desk, servers: &[Value]) {
    let list = json!({"servers": servers, "scannedAt": AT});
    desk.receive(Event::Data(Route::Rpc(LIST.into()), list));
}

fn card(desk: &mut Desk, open: bool) {
    let menu = crate::ui::thread_details::MENU;
    desk.app().open_menu = open.then(|| menu.to_owned());
    desk.steps(3);
}

fn capable(desk: &mut Desk, capability: &str) {
    desk.app().state.config["environment"]["capabilities"][capability] = json!(true);
}

/// The window on `a`, its card open on `servers`, on a server that can stop them.
pub(super) fn opened(servers: &[Value]) -> Desk {
    let mut desk = Desk::new();
    capable(&mut desk, "localServerStop");
    card(&mut desk, true);
    listed(&mut desk, servers);
    desk.sent();
    desk
}

/// What the subscription was told: true when it starts, false when it ends.
fn followed(desk: &mut Desk) -> Vec<bool> {
    let sent = desk.sent().into_iter();
    sent.filter_map(|action| match action {
        Action::Stream {
            key,
            method,
            payload,
        } if key == LIST => {
            assert_eq!(method, "subscribeDiscoveredLocalServers");
            assert_eq!(payload, json!({}));
            Some(true)
        }
        Action::StopStream(key) if key == LIST => Some(false),
        _ => None,
    })
    .collect()
}

/// The payloads sent to `method`, with their keys.
fn asked(desk: &mut Desk, method: &str) -> Vec<(String, Value)> {
    let requests = desk.requests().into_iter();
    requests
        .filter(|(_, asked, _)| *asked == method)
        .map(|(key, _, payload)| (key, payload))
        .collect()
}

fn answered(desk: &mut Desk, key: &str, refusal: Option<&str>) {
    let route = Route::Rpc(key.into());
    desk.receive(match refusal {
        Some(message) => Event::Failed(route, message.into()),
        None => Event::Data(route, Value::Null),
    });
}

/// The card's servers, by their ports, from the top.
fn ports(desk: &Desk) -> Vec<String> {
    let texts = desk.texts().into_iter();
    let ports = texts.filter_map(|(text, _)| text.strip_prefix("localhost:").map(str::to_owned));
    ports.collect()
}

/// The place of the control that a screen reader calls `name`.
fn named(desk: &Desk, name: &str) -> egui::Pos2 {
    desk.harness.get_by_label(name).rect().center()
}

fn has(desk: &Desk, name: &str) -> bool {
    desk.harness.query_by_label(name).is_some()
}

fn press(desk: &mut Desk, at: egui::Pos2, button: egui::PointerButton, modifiers: egui::Modifiers) {
    desk.harness.event(egui::Event::PointerMoved(at));
    desk.steps(1);
    for pressed in [true, false] {
        desk.harness.event_modifiers(
            egui::Event::PointerButton {
                pos: at,
                button,
                pressed,
                modifiers,
            },
            modifiers,
        );
    }
    desk.steps(2);
}

fn toasts(desk: &mut Desk) -> Vec<String> {
    let titles = desk.app().toasts.titles().into_iter();
    titles.map(str::to_owned).collect()
}

#[test]
fn a_thread_shows_its_own_servers_while_its_card_is_open() {
    let mut desk = Desk::new();
    assert_eq!(followed(&mut desk), UNCHANGED, "nothing shows them");
    card(&mut desk, true);
    assert_eq!(followed(&mut desk), [true]);
    assert!(!desk.shows("Servers"), "none runs");
    let mut terminal = server(4000, "b");
    terminal["terminal"] = json!({"threadId": "a", "terminalId": "t"});
    terminal["processName"] = json!(null);
    listed(&mut desk, &[server(5173, "a"), server(9000, "b"), terminal]);
    assert!(desk.shows("Servers"));
    assert_eq!(ports(&desk), ["5173", "4000"], "in the server's order");
    assert!(desk.shows("Agent · vite") && desk.shows("Terminal"));
    // They follow the machine while the card shows, with one subscription.
    listed(&mut desk, &[server(9000, "b")]);
    assert!(!desk.shows("Servers"));
    desk.steps(5);
    assert_eq!(followed(&mut desk), UNCHANGED);
    card(&mut desk, false);
    assert_eq!(followed(&mut desk), [false]);
    // What was on its way belongs to nobody.
    listed(&mut desk, &[server(5173, "a")]);
    assert!(desk.app().discovered_servers.is_empty());
    desk.steps(5);
    assert_eq!(followed(&mut desk), UNCHANGED);
    card(&mut desk, true);
    assert_eq!(followed(&mut desk), [true]);
}

/// Left out of the card in Settings → Appearance, they are not asked for either.
#[test]
fn a_hidden_section_follows_nothing() {
    let mut desk = opened(&[server(5173, "a")]);
    assert!(desk.shows("Servers"));
    desk.app().client_settings["threadDetailsItems"] = json!({"servers": false});
    desk.steps(3);
    assert!(!desk.shows("Servers"));
    assert_eq!(followed(&mut desk), [false]);
    card(&mut desk, false);
    card(&mut desk, true);
    assert_eq!(followed(&mut desk), UNCHANGED);
    desk.app().client_settings["threadDetailsItems"] = json!({});
    desk.steps(3);
    assert_eq!(followed(&mut desk), [true]);
}

#[test]
fn the_card_and_the_empty_browser_tab_share_one_subscription() {
    let mut desk = Desk::new();
    capable(&mut desk, "serverBrowser");
    // Nothing answers there, and no thread is started to try it.
    desk.app().connect.server = "junk".into();
    let tab = json!({"threadId": "a", "tabId": "new", "runtime": "server",
        "navStatus": {"_tag": "Idle"}, "canGoBack": false, "canGoForward": false, "updatedAt": AT});
    let tabs = json!({"serverEpoch": "e", "revision": 1, "sessions": [tab]});
    desk.receive(Event::Data(Route::Rpc("preview-list:a".into()), tabs));
    let id = desk.app().server_browser.id_of("a", "new").expect("a tab");
    let panel = desk.app().panels.entry("a".into()).or_default();
    panel.show(PanelTab::Browser { id }, |_| false);
    panel.open = true;
    desk.steps(3);
    assert_eq!(followed(&mut desk), [true]);
    listed(&mut desk, &[server(5173, "a"), server(9000, "b")]);
    assert!(desk.shows("Local servers"));
    assert_eq!(
        ports(&desk),
        ["5173", "9000"],
        "the tab shows the machine's"
    );
    // It runs beside them: their localhost is its own.
    desk.click("localhost:5173");
    assert_eq!(toasts(&mut desk), [""; 0]);
    card(&mut desk, true);
    assert_eq!(ports(&desk).len(), 3, "and the card the thread's");
    assert_eq!(followed(&mut desk), UNCHANGED);
    desk.app().panels.get_mut("a").expect("a panel").open = false;
    desk.steps(3);
    assert_eq!(ports(&desk), ["5173"]);
    assert_eq!(followed(&mut desk), UNCHANGED, "the card still shows them");
    card(&mut desk, false);
    assert_eq!(followed(&mut desk), [false]);
}

/// The panel's browser runs beside the server: its localhost is the right one. The machine's own
/// gets the address with Ctrl, with the middle button, and from the keyboard.
#[test]
fn a_server_opens_in_the_panel_or_in_the_browser() {
    let mut desk = opened(&[server(5173, "a")]);
    capable(&mut desk, "serverBrowser");
    let row = "localhost:5173 Agent · vite";
    let ctrl = egui::Modifiers::COMMAND;
    for (button, modifiers) in [
        (egui::PointerButton::Primary, ctrl),
        (egui::PointerButton::Middle, NONE),
    ] {
        let at = named(&desk, row);
        press(&mut desk, at, button, modifiers);
        let page = "http://localhost:5173/".to_owned();
        assert_eq!(std::mem::take(&mut desk.app().local_servers.opened), [page]);
        assert!(has(&desk, row), "the card stays");
    }
    desk.harness.get_by_label(row).focus();
    desk.steps(2);
    let enter = |desk: &mut Desk, modifiers| {
        desk.harness
            .key_press_modifiers(modifiers, egui::Key::Enter);
        desk.steps(2);
    };
    enter(&mut desk, ctrl);
    assert_eq!(desk.app().local_servers.opened.len(), 1);
    assert_eq!(asked(&mut desk, "preview.open"), []);
    enter(&mut desk, NONE);
    let page = json!({"threadId": "a", "runtime": "server", "url": "http://localhost:5173/"});
    let opened = asked(&mut desk, "preview.open");
    assert_eq!(opened, [("preview-open:a".to_owned(), page)]);
    assert_eq!(desk.app().local_servers.opened.len(), 1);
    assert!(!has(&desk, row), "the card gives its place to the panel");
}

#[test]
fn a_server_of_another_machine_is_not_looked_for_on_this_one() {
    let mut desk = opened(&[server(5173, "a")]);
    let ctrl = egui::Modifiers::COMMAND;
    let row = "localhost:5173 Agent · vite";
    // A tunnel: the address is this machine's, the name says that the server is not.
    desk.app().state.config["hostname"] = json!("some-other-machine");
    let at = named(&desk, row);
    press(&mut desk, at, egui::PointerButton::Primary, ctrl);
    assert_eq!(toasts(&mut desk), ["Unable to open in browser"]);
    assert!(desk.shows("localhost:5173 runs on another machine, and port forwarding"));
    let at = named(&desk, row);
    press(&mut desk, at, egui::PointerButton::Primary, NONE);
    let said = toasts(&mut desk);
    assert_eq!(
        said,
        ["Unable to open in browser", "Unable to open preview"]
    );
    assert!(desk.app().local_servers.opened.is_empty());
    assert!(desk.app().panels.get("a").is_none_or(|p| p.tabs.is_empty()));
    // On a private network the machine has an address of its own.
    desk.app().connect.server = "http://192.168.1.4:3773".into();
    card(&mut desk, true);
    listed(&mut desk, &[server(5173, "a")]);
    let at = named(&desk, row);
    press(&mut desk, at, egui::PointerButton::Primary, ctrl);
    let page = "http://192.168.1.4:5173/".to_owned();
    assert_eq!(desk.app().local_servers.opened, [page]);
}

/// The empty tab lists the machine's servers too: a page of this machine is not one of them.
#[test]
fn an_empty_tab_does_not_open_this_machines_port_for_another_machines_server() {
    let mut desk = Desk::new();
    let (preview, browser) = FakeBrowser::new();
    desk.app().preview.engine = Some(preview);
    let panel = desk.app().panels.entry("a".into()).or_default();
    panel.show(PanelTab::Browser { id: 1 }, |_| false);
    panel.open = true;
    desk.steps(3);
    listed(&mut desk, &[server(5173, "b")]);
    desk.click("localhost:5173");
    assert_eq!(browser.visited(), ["http://localhost:5173/"]);
    assert_eq!(toasts(&mut desk), [""; 0]);
    // Through a tunnel, then on a private network.
    desk.app().state.config["hostname"] = json!("some-other-machine");
    desk.click("localhost:5173");
    assert_eq!(browser.visited(), [""; 0]);
    assert_eq!(toasts(&mut desk), ["Unable to open preview"]);
    assert!(desk.shows("localhost:5173 runs on another machine, and port forwarding"));
    // The pages of a server there have a browser of their own (ADR-0109).
    let server = "http://192.168.1.4:3773";
    desk.app().connect.server = server.into();
    let (preview, browser) = FakeBrowser::serving(server);
    desk.app().preview.engine = Some(preview);
    desk.click("localhost:5173");
    assert_eq!(browser.visited(), ["http://192.168.1.4:5173/"]);
}

#[test]
fn one_server_stops_at_a_time() {
    let mut desk = opened(&[server(5173, "a"), server(4000, "a")]);
    let stop = |desk: &mut Desk, port: u16| {
        let at = named(desk, &format!("Stop localhost:{port}"));
        press(desk, at, egui::PointerButton::Primary, NONE);
        asked(desk, "preview.stopLocalServer")
    };
    let sent = stop(&mut desk, 5173);
    let [(key, payload)] = sent.as_slice() else {
        panic!("{sent:?}");
    };
    assert_eq!(*payload, json!({"pid": 6173, "port": 5173}));
    assert_eq!(stop(&mut desk, 5173), []);
    assert_eq!(stop(&mut desk, 4000), []);
    // A refusal is told, and another may be asked.
    let reason = "This server is no longer running.";
    answered(&mut desk, key, Some(reason));
    assert_eq!(toasts(&mut desk), ["Could not stop server"]);
    assert!(desk.shows(reason));
    desk.app().toasts = Default::default();
    let second = stop(&mut desk, 4000);
    assert_eq!(second[0].1, json!({"pid": 5000, "port": 4000}));
    // The first one's answer, come again, is not the second's.
    answered(&mut desk, key, None);
    assert_eq!(stop(&mut desk, 5173), []);
    answered(&mut desk, &second[0].0, None);
    assert_eq!(
        toasts(&mut desk),
        [""; 0],
        "a server that stops says nothing"
    );
    // The connection took the answer away.
    assert_eq!(stop(&mut desk, 5173).len(), 1);
    desk.drop_connection();
    listed(&mut desk, &[server(5173, "a")]);
    assert_eq!(stop(&mut desk, 5173).len(), 1);
    assert_eq!(toasts(&mut desk), [""; 0]);
}

#[test]
fn a_server_stops_and_opens_only_where_it_may() {
    let stop = "Stop localhost:5173";
    let grant = |desk: &mut Desk, permissions: Value| {
        let session = json!({"authenticated": true, "permissions": permissions});
        desk.app().access.set_session(&Ok(session));
        desk.steps(2);
    };
    let mut desk = opened(&[server(5173, "a")]);
    assert!(has(&desk, stop));
    grant(&mut desk, json!(["orchestration:read", "preview:operate"]));
    assert!(!has(&desk, stop), "the scope terminal:operate");
    grant(&mut desk, json!(["orchestration:read", "terminal:operate"]));
    assert!(has(&desk, stop));
    let at = named(&desk, "localhost:5173 Agent · vite") - egui::vec2(60.0, 0.0);
    press(
        &mut desk,
        at,
        egui::PointerButton::Primary,
        egui::Modifiers::COMMAND,
    );
    press(&mut desk, at, egui::PointerButton::Primary, NONE);
    assert!(
        desk.app().local_servers.opened.is_empty(),
        "preview:operate"
    );
    assert!(desk.shows("localhost:5173"));
    // A process that the machine does not tell.
    let mut hidden = server(5173, "a");
    hidden["pid"] = json!(null);
    listed(&mut desk, &[hidden]);
    assert!(!has(&desk, stop));
    // An older server.
    let mut desk = Desk::new();
    card(&mut desk, true);
    listed(&mut desk, &[server(5173, "a")]);
    assert!(desk.shows("localhost:5173") && !has(&desk, stop));
}

#[test]
fn four_servers_show_at_first() {
    let many: Vec<Value> = (1..=9).map(|n| server(3000 + n, "a")).collect();
    let mut desk = opened(&many);
    assert_eq!(ports(&desk).len(), 4);
    desk.click("Show 4 more");
    assert_eq!(ports(&desk).len(), 8);
    desk.click("Show 1 more");
    assert_eq!(ports(&desk).len(), 9);
    desk.click("Show less");
    assert_eq!(ports(&desk).len(), 4);
    desk.click("Show 4 more");
    card(&mut desk, false);
    card(&mut desk, true);
    listed(&mut desk, &many);
    assert_eq!(ports(&desk).len(), 4, "a card opens short");
}

#[test]
fn a_refused_list_is_not_asked_again_at_each_frame() {
    let mut desk = Desk::new();
    card(&mut desk, true);
    assert_eq!(followed(&mut desk), [true]);
    let refused = Event::Failed(Route::Rpc(LIST.into()), "Unknown method".into());
    desk.receive(refused);
    desk.steps(5);
    assert_eq!(followed(&mut desk), UNCHANGED);
    assert_eq!(toasts(&mut desk), [""; 0], "an older server is no error");
    card(&mut desk, false);
    assert_eq!(followed(&mut desk), UNCHANGED);
    card(&mut desk, true);
    assert_eq!(followed(&mut desk), [true]);
    listed(&mut desk, &[server(5173, "a")]);
    // A list that says nothing changes nothing.
    desk.receive(Event::Data(Route::Rpc(LIST.into()), json!({"servers": 3})));
    assert!(desk.shows("localhost:5173"));
    // The connection comes back, and the list with it, once.
    desk.receive(Event::Disconnected("gone".into()));
    let (connection, actions, events) = Connection::fake(crate::repaint(&desk.harness.ctx));
    desk.app().connection = Some(connection);
    (desk.actions, desk.events) = (actions, events);
    let config = json!({"type": "snapshot", "config": {"settings": {}}});
    desk.receive(Event::Data(Route::Config, config));
    assert_eq!(followed(&mut desk), [true]);
}

#[test]
fn another_servers_machine_runs_other_servers() {
    let mut desk = opened(&[server(5173, "a")]);
    let at = named(&desk, "Stop localhost:5173");
    press(&mut desk, at, egui::PointerButton::Primary, NONE);
    let sent = asked(&mut desk, "preview.stopLocalServer");
    desk.app().forget_server();
    assert!(desk.app().discovered_servers.is_empty());
    desk.connect();
    desk.load();
    desk.open("a", json!({}));
    capable(&mut desk, "localServerStop");
    card(&mut desk, true);
    assert!(followed(&mut desk).contains(&true));
    listed(&mut desk, &[server(5173, "a")]);
    // The answer of the first one is nobody's here.
    answered(&mut desk, &sent[0].0, Some("late"));
    assert_eq!(toasts(&mut desk), [""; 0]);
    let at = named(&desk, "Stop localhost:5173");
    press(&mut desk, at, egui::PointerButton::Primary, NONE);
    assert_eq!(asked(&mut desk, "preview.stopLocalServer").len(), 1);
}

/// The subagent beside the thread has servers of its own.
#[test]
fn a_card_beside_a_subagent_lists_its_threads_servers() {
    let mut desk = both();
    card(&mut desk, true);
    listed(&mut desk, &[server(5173, "a"), server(4000, "s")]);
    assert_eq!(ports(&desk), ["5173"]);
    desk.app().in_panel_pane(|app| {
        let section = app.thread_servers("s", None);
        assert!(section.is_some(), "the machine's list serves both");
    });
}
