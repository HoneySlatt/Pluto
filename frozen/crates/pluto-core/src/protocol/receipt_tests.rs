//! The receipts of what is sent again under the same ids, against a server on this computer.

use super::following_tests::Server;
use super::*;

/// Sends the same message once more: the request it goes by.
fn sends(server: &Server, message: &Value) -> Value {
    server.connection.send(Action::Dispatch(message.clone()));
    server.request("orchestration.dispatchCommand")
}

fn ends(server: &Server, request: &Value, exit: Value) {
    server.answer(json!({"_tag": "Exit", "requestId": request["id"], "exit": exit}));
}

fn message() -> (Value, Route) {
    let message = crate::commands::message_dispatch("t", "hi", &json!({}), "auto");
    let id = message["commandId"].as_str().expect("an id").to_owned();
    (message, Route::Command(id))
}

#[test]
fn the_receipt_of_one_try_is_that_of_all() {
    let server = Server::new();
    let (message, route) = message();
    let tries = [(); 2].map(|()| sends(&server, &message));
    let refusal = json!({"_tag": "Failure", "cause": [{"_tag": "Fail",
        "error": {"message": "Previously rejected"}}]});
    ends(&server, &tries[1], refusal.clone());
    ends(&server, &tries[0], refusal);
    // Another command ends the wait: nothing came between the two.
    let (other, next) = self::message();
    let other = sends(&server, &other);
    ends(
        &server,
        &other,
        json!({"_tag": "Success", "value": {"sequence": 4}}),
    );
    assert!(matches!(server.event(), Event::Failed(told, why)
        if told == route && why == "Previously rejected"));
    assert!(matches!(server.event(), Event::Data(told, _) if told == next));
}

#[test]
fn a_command_that_the_server_stopped_is_not_refused() {
    let server = Server::new();
    let (message, route) = message();
    let tries = [(); 2].map(|()| sends(&server, &message));
    let stopped = json!({"_tag": "Failure", "cause": [{"_tag": "Interrupt", "fiberId": 1}]});
    ends(&server, &tries[0], stopped.clone());
    assert!(matches!(server.event(), Event::Failed(told, why)
        if told == route && why == STOPPED));
    // The other try goes on.
    ends(
        &server,
        &tries[1],
        json!({"_tag": "Success", "value": {"sequence": 4}}),
    );
    assert!(matches!(server.event(), Event::Data(told, _) if told == route));
    // What starts no turn fails as before.
    server
        .connection
        .send(Action::Dispatch(crate::model::command("thread.pin", "t")));
    let pin = server.request("orchestration.dispatchCommand");
    ends(&server, &pin, stopped);
    assert!(matches!(server.event(), Event::Failed(_, why) if why == UNNAMED_ERROR));
}

/// Nor is one that makes the thread of a message, or the images and the new thread, which the
/// server no longer works on.
#[test]
fn what_a_message_goes_after_is_not_refused_when_the_server_stops() {
    let stopped = json!({"_tag": "Failure", "cause": [{"_tag": "Interrupt", "fiberId": 1}]});
    let fork = json!({"type": "thread.fork", "commandId": "c", "targetThreadId": "t"});
    let launch = Action::Request {
        key: "launch:t".into(),
        method: "orchestration.launchThread",
        payload: json!({"commandId": "c", "threadId": "t"}),
    };
    for (action, method) in [
        (Action::Dispatch(fork), "orchestration.dispatchCommand"),
        (launch, "orchestration.launchThread"),
    ] {
        let server = Server::new();
        server.connection.send(action);
        let request = server.request(method);
        ends(&server, &request, stopped.clone());
        let Event::Failed(_, why) = server.event() else {
            panic!("no answer: {method}");
        };
        assert_eq!(why, STOPPED, "{method}");
    }
}
