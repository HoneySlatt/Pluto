//! A server held by a test: the other end of the phone's connection.

use std::net::TcpListener;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, SyncSender};

use pluto_core::protocol::{Action, Connection, Event, Route};
use serde_json::{Value, json};
use zeroize::Zeroizing;

use crate::{Core, Listener};

struct Screen;

impl Listener for Screen {
    fn changed(&self) {}
}

pub(crate) fn core() -> Arc<Core> {
    Core::new(String::new(), true, Arc::new(Screen))
}

pub(crate) struct Server {
    pub actions: Receiver<Action>,
    events: SyncSender<Event>,
}

/// Gives `core` a synchronized connection the test holds, to an address that
/// fails at once when it is tried again.
pub(crate) fn online(core: &Core) -> Server {
    online_with(core, json!({"settings": {}}))
}

/// The same, from a server whose config is `config`.
pub(crate) fn online_with(core: &Core, config: Value) -> Server {
    online_at(core, "nowhere", config)
}

/// The same, to a server that is tried again at `address`.
pub(crate) fn online_at(core: &Core, address: &str, config: Value) -> Server {
    let (connection, actions, events) = Connection::fake(pluto_core::Repaint::new(|_| {}));
    let mut app = core.hub.lock();
    let link = &mut app.session.link;
    link.aim(address.into(), Some(Zeroizing::new("token".into())));
    link.hold(connection);
    drop(app);
    let server = Server { actions, events };
    let config = json!({"type": "snapshot", "config": config});
    server.says(core, Event::Data(Route::Config, config));
    assert!(core.online());
    server
}

/// A server that takes a connection and never answers, and its address: a try
/// there stays on its way for as long as the listener lives.
pub(crate) fn silent() -> (TcpListener, String) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    (listener, address)
}

impl Server {
    pub fn says(&self, core: &Core, event: Event) {
        self.events.send(event).unwrap();
        core.update(|app, hub| app.session.drain(hub, false));
    }

    pub fn hangs_up(self, core: &Core) {
        self.says(
            core,
            Event::Disconnected("The server closed the connection".into()),
        );
    }

    pub fn lists(&self, core: &Core, threads: Value) {
        let list = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 1,
            "projects": [{"id": "p", "title": "Demo", "workspaceRoot": "/fixture/demo"}],
            "threads": threads}});
        self.says(core, Event::Data(Route::Shell, list));
    }

    pub fn pinged(&self) -> bool {
        self.actions
            .try_iter()
            .any(|action| matches!(action, Action::Ping))
    }

    /// The requests sent since the last look: their key, method and payload.
    pub fn requests(&self) -> Vec<(String, &'static str, Value)> {
        self.actions
            .try_iter()
            .filter_map(|action| match action {
                Action::Request {
                    key,
                    method,
                    payload,
                } => Some((key, method, payload)),
                _ => None,
            })
            .collect()
    }

    pub fn commands(&self) -> Vec<Value> {
        self.actions
            .try_iter()
            .filter_map(|action| match action {
                Action::Dispatch(command) => Some(command),
                _ => None,
            })
            .collect()
    }

    /// The answer to the request `key`.
    pub fn replies(&self, core: &Core, key: &str, answer: Result<Value, &str>) {
        let route = Route::Rpc(key.to_owned());
        self.says(
            core,
            match answer {
                Ok(value) => Event::Data(route, value),
                Err(error) => Event::Failed(route, error.to_owned()),
            },
        );
    }
}
