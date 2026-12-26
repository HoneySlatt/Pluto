//! What stays in sight once a turn folds, read from the rows a reader gets.
use std::sync::Arc;

use serde_json::{Value, json};

use crate::model::{Detail, RunAttempt, RunSummary, Thread, TurnItem, VisibleItem};
use crate::timeline::{Expansion, Row, Showing, ToolCalls, rows_showing, unfold};

const AT: &str = "2026-12-20T10:00:00.000Z";
/// 200 characters of an answer, in one paragraph.
const ANSWER: &str = "Two of the three reports were already fixed: the crash on start came from an empty \
    list, and the wrong total from a rounding step. The third one is new, and its repair now waits \
    for a review by you.";

fn item(id: &str, kind: &str, fields: Value) -> VisibleItem {
    let mut raw = json!({"id": id, "threadId": "t", "runId": "r1", "ordinal": 0,
        "status": "completed", "title": null, "startedAt": AT, "completedAt": AT,
        "updatedAt": AT, "type": kind});
    for (key, value) in fields.as_object().expect("the item's fields") {
        raw[key] = value.clone();
    }
    let item: TurnItem = serde_json::from_value(raw).expect("an item");
    VisibleItem {
        visibility: "local".into(),
        source_thread_id: "t".into(),
        source_item_id: id.into(),
        item: Arc::new(item),
        ..Default::default()
    }
}

/// `item` with more fields, or other ones.
fn with(row: VisibleItem, fields: Value) -> VisibleItem {
    let mut raw = Value::Object(row.item.data.clone());
    raw["status"] = json!(row.item.status);
    raw["completedAt"] = json!(row.item.completed_at);
    for (key, value) in fields.as_object().expect("the fields") {
        raw[key] = value.clone();
    }
    item(&row.source_item_id, &row.item.kind, raw)
}

fn asks(id: &str) -> VisibleItem {
    item(id, "user_message", json!({"messageId": id, "text": "Go"}))
}

fn steers(id: &str) -> VisibleItem {
    with(asks(id), json!({"inputIntent": "steer"}))
}

fn says(id: &str, text: &str) -> VisibleItem {
    item(
        id,
        "assistant_message",
        json!({"messageId": id, "text": text, "streaming": false}),
    )
}

fn runs(id: &str) -> VisibleItem {
    item(id, "command_execution", json!({"input": "ls"}))
}

fn calls(id: &str, tool: &str) -> VisibleItem {
    item(
        id,
        "dynamic_tool",
        json!({"toolName": tool, "input": {}, "output": {}}),
    )
}

fn thinks(id: &str) -> VisibleItem {
    item(id, "reasoning", json!({"text": "Hm.", "streaming": false}))
}

fn question(id: &str) -> VisibleItem {
    let questions = json!([{"id": "n", "header": "Name", "question": "Which one?", "options": []}]);
    let answer = json!({"requestId": id, "answers": {"n": "Pluto"}});
    let fields = json!({"requestId": id, "questions": questions, "questionAnswer": answer});
    item(id, "user_input_request", fields)
}

fn subagent(id: &str, status: &str) -> VisibleItem {
    let fields = json!({"status": status, "subagentId": id, "childThreadId": null,
        "title": "Read the log", "prompt": "Read it", "origin": "app", "driver": "claudeAgent",
        "providerInstanceId": "claudeAgent", "result": null});
    item(id, "subagent", fields)
}

/// The thread once its turn `r1` ended.
fn settled() -> Thread {
    Thread {
        id: "t".into(),
        latest_run: Some(RunSummary {
            run_id: "r1".into(),
            status: "completed".into(),
            completed_at: Some(AT.into()),
            ..Default::default()
        }),
        ..Default::default()
    }
}

fn of(visible: Vec<VisibleItem>) -> Detail {
    Detail {
        visible,
        ..Default::default()
    }
}

fn shown(rows: Vec<Row>) -> Vec<String> {
    rows.into_iter()
        .map(|row| match row {
            Row::User(message) | Row::Assistant { message, .. } => message.id,
            Row::TurnFold { .. } => "fold".into(),
            Row::AttemptFold { .. } => "cut off".into(),
            Row::Work { id, .. } | Row::Event { id, .. } => id,
            other => format!("{other:?}"),
        })
        .collect()
}

/// What is in sight of a finished turn that did `items`, by id, behind its prompt.
fn folded(items: Vec<VisibleItem>) -> Vec<String> {
    folded_with(ToolCalls::ShowAll, items)
}

fn folded_with(calls: ToolCalls, items: Vec<VisibleItem>) -> Vec<String> {
    let mut all = vec![asks("prompt")];
    all.extend(items);
    let showing = Showing {
        calls,
        revealed: None,
    };
    let mut ids = shown(rows_showing(
        &settled(),
        &of(all),
        &Expansion::default(),
        &showing,
    ));
    assert_eq!(ids.remove(0), "prompt");
    ids
}

/// The control: what an agent says on its way is behind the fold.
#[test]
fn a_word_on_the_way_folds() {
    let turn = vec![
        says("a", "Let me look."),
        runs("w"),
        says("b", "The answer."),
    ];
    assert_eq!(folded(turn), ["fold", "b"]);
}

#[test]
fn what_was_said_before_a_question_stays_in_sight() {
    let turn = |before: VisibleItem| {
        vec![
            says("early", "I look at the code."),
            runs("w"),
            before,
            thinks("t"),
            calls("asked", "AskUserQuestion"),
            question("q"),
            runs("x"),
            says("last", "It is named Pluto."),
        ]
    };
    let names = || says("names", "Three names came up: Mars, Pluto and Ceres.");
    assert_eq!(folded(turn(names())), ["fold", "names", "q", "last"]);
    // The agent itself says that this was no answer.
    let aside = with(names(), json!({"phase": "commentary"}));
    assert_eq!(folded(turn(aside)), ["fold", "q", "last"]);
}

#[test]
fn an_answered_question_stays_in_sight() {
    let turn = vec![runs("w"), question("q"), runs("x"), says("last", "Done.")];
    assert_eq!(folded(turn), ["fold", "q", "last"]);
}

/// The cases of T3's `turnFoldReplies.test.ts`.
#[test]
fn an_answer_that_a_short_sign_off_followed_stays_in_sight() {
    let turn = |between: Vec<VisibleItem>, answer: &str| {
        let mut items = vec![runs("w"), says("answer", answer)];
        items.extend(between);
        items.push(says("last", "The review is asked for."));
        folded(items)
    };
    let watch = |id: &str| calls(id, "mcp__t3-code__watch_pull_request");
    let kept = ["fold", "answer", "last"];
    let gone = ["fold", "last"];
    assert_eq!(turn(vec![watch("x")], ANSWER), kept);
    assert_eq!(turn(vec![thinks("x")], ANSWER), kept);
    assert_eq!(
        turn(vec![watch("x"), says("y", "It is watched.")], ANSWER),
        kept
    );
    // Tidying up is not endless.
    let tidying = |count: usize| {
        (0..count)
            .map(|n| watch(&format!("x{n}")))
            .collect::<Vec<_>>()
    };
    assert_eq!(turn(tidying(4), ANSWER), kept);
    assert_eq!(turn(tidying(5), ANSWER), gone);
    // It opens like a word on the way, and is none.
    for opening in [
        "Let me know if you want more.",
        "Now I'm confident of the repair.",
    ] {
        assert_eq!(turn(vec![watch("x")], &format!("{opening} {ANSWER}")), kept);
    }
    let findings =
        format!("I'm reviewing it. Findings:\n\n- **One:** {ANSWER}\n- **Two:** {ANSWER}");
    assert_eq!(turn(vec![watch("x")], &findings), kept);
    assert_eq!(
        turn(vec![watch("x")], &format!("Let me check. {ANSWER}")),
        gone
    );
    // One call of another kind, and only past an answer that is long.
    assert_eq!(turn(vec![runs("x")], &findings), kept);
    assert_eq!(turn(vec![runs("x")], &"é".repeat(400)), kept);
    assert_eq!(turn(vec![runs("x")], &"é".repeat(399)), gone);
    assert_eq!(turn(vec![runs("x"), runs("y")], &findings), gone);
    assert_eq!(turn(vec![runs("x")], ANSWER), gone);
}

/// Between the two, a page or a card is work as a call is: an answer before it has to be long.
#[test]
fn a_page_or_a_card_counts_as_work_after_an_answer() {
    let turn = |between: Vec<VisibleItem>, answer: &str| {
        let mut items = vec![runs("w"), says("answer", answer)];
        items.extend(between);
        items.push(says("last", "Done."));
        folded(items).contains(&"answer".to_owned())
    };
    let page = |id: &str| {
        let output = json!({"htmlRender": {"attachmentId": id, "title": "Sales", "height": 300}});
        with(calls(id, "html_render"), json!({"output": output}))
    };
    let card = |id: &str| {
        item(
            id,
            "handoff",
            json!({"fromProviderInstanceIds": ["a"], "toProviderInstanceId": "b"}),
        )
    };
    let long = ANSWER.repeat(3);
    let each: [&dyn Fn(&str) -> VisibleItem; 3] = [&page, &card, &|id| sends(id, "send_to_user")];
    for (index, one) in each.iter().enumerate() {
        assert!(!turn(vec![one("x")], ANSWER), "{index}");
        assert!(turn(vec![one("x")], &long), "{index}");
        assert!(!turn(vec![one("x"), one("y")], &long), "{index}");
    }
}

/// An agent that says what each reply is has said that this one is not its last word.
#[test]
fn an_answer_that_its_agent_called_a_step_folds_before_a_sign_off() {
    let turn = |phase: Value| {
        folded(vec![
            runs("w"),
            with(says("answer", ANSWER), json!({"phase": phase})),
            thinks("x"),
            says("last", "Done."),
        ])
    };
    assert_eq!(turn(Value::Null), ["fold", "answer", "last"]);
    assert_eq!(turn(json!("commentary")), ["fold", "last"]);
    assert_eq!(turn(json!("partial")), ["fold", "last"]);
}

/// An answer says at least half as much again as the sign-off after it.
#[test]
fn an_answer_folds_before_a_sign_off_nearly_as_long() {
    let turn = |sign_off: usize| {
        folded(vec![
            runs("w"),
            says("answer", &"a".repeat(180)),
            thinks("x"),
            says("last", &"b".repeat(sign_off)),
        ])
    };
    assert_eq!(turn(120), ["fold", "answer", "last"]);
    assert_eq!(turn(121), ["fold", "last"]);
}

#[test]
fn an_answer_folds_before_one_that_says_as_much() {
    let last = |text: &str| {
        folded(vec![
            says("answer", ANSWER),
            calls("x", "watch_pull_request"),
            says("last", text),
        ])
    };
    assert_eq!(last("Watched."), ["fold", "answer", "last"]);
    // A real answer of its own, long or built.
    for text in [
        ANSWER.repeat(2).as_str(),
        "## Done\n\nWatched.",
        "- One\n- Two",
    ] {
        assert_eq!(last(text), ["fold", "last"], "{text}");
    }
}

/// Hidden calls still count as work between two replies.
#[test]
fn a_hidden_call_still_parts_two_replies() {
    let long = format!("## Findings\n\n{ANSWER}\n\n{ANSWER}");
    let turn = |calls: usize| {
        let mut items = vec![says("answer", &long)];
        items.extend((0..calls).map(|n| runs(&format!("x{n}"))));
        items.push(says("last", "Done."));
        items
    };
    assert_eq!(folded_with(ToolCalls::HideAll, turn(1)), ["answer", "last"]);
    assert_eq!(folded_with(ToolCalls::HideAll, turn(2)), ["fold", "last"]);
    // Zen has no folds, and keeps the same replies.
    assert_eq!(folded_with(ToolCalls::Zen, turn(1)), ["answer", "last"]);
    assert_eq!(folded_with(ToolCalls::Zen, turn(2)), ["last"]);
}

#[test]
fn what_a_steer_spoke_to_stays_in_sight() {
    let turn = |before: &str| {
        folded(vec![
            runs("w"),
            says("before", before),
            steers("steer"),
            runs("x"),
            says("last", ANSWER),
        ])
    };
    assert_eq!(turn(ANSWER), ["fold", "before", "steer", "last"]);
    assert_eq!(turn("Let me look."), ["fold", "steer", "last"]);
    // A word on the way, however long.
    let way = format!("Let me check the reports. {ANSWER}");
    assert_eq!(turn(&way), ["fold", "steer", "last"]);
    // The answer that followed a request of the agent, however short.
    let asked = folded(vec![
        runs("w"),
        says("before", "Two names came up."),
        calls("asked", "mcp__t3-code__request_secret"),
        steers("steer"),
        says("last", ANSWER),
    ]);
    assert_eq!(asked, ["fold", "before", "steer", "last"]);
}

#[test]
fn a_citation_opens_no_fold_for_a_reply_in_sight() {
    let detail = of(vec![
        asks("prompt"),
        says("way", "Let me look."),
        says("answer", ANSWER),
        thinks("x"),
        says("last", "Done."),
    ]);
    let opened = |id: &str| {
        let mut open = Expansion::default();
        let any = unfold(&settled(), &detail, &Showing::default(), id, &mut open);
        assert_eq!(any, open != Expansion::default());
        assert!(open.groups.is_empty());
        open.turns.into_iter().collect::<Vec<_>>()
    };
    assert_eq!(opened("way"), ["r1"]);
    assert_eq!(opened("answer"), [""; 0]);
}

/// A turn whose first attempt did `did` until a steer replaced it.
fn cut_off(did: Vec<VisibleItem>) -> Detail {
    let within = |node: &str, row: VisibleItem| with(row, json!({"nodeId": node}));
    let mut rows = vec![asks("prompt")];
    rows.extend(did.into_iter().map(|row| within("first", row)));
    rows.push(within("second", steers("steer")));
    rows.push(within("second", says("last", ANSWER)));
    let attempt = |node: &str, status: &str| RunAttempt {
        id: format!("attempt-{node}"),
        run_id: "r1".into(),
        root_node_id: node.into(),
        status: status.into(),
        completed_at: Some(AT.into()),
        ..Default::default()
    };
    Detail {
        attempts: vec![
            attempt("first", "superseded"),
            attempt("second", "completed"),
        ],
        ..of(rows)
    }
}

/// `before`, a short answer that ended before the steer came.
fn short_answer() -> VisibleItem {
    let ended = json!({"completedAt": "2026-12-20T09:59:00.000Z"});
    with(says("before", "Short."), ended)
}

/// A steer replaced the attempt that wrote these.
#[test]
fn an_answer_that_a_steer_cut_off_stays_only_if_it_was_one() {
    let cut = |phase: Value| {
        let detail = cut_off(vec![
            runs("w"),
            with(short_answer(), json!({"phase": phase})),
        ]);
        let rows = rows_showing(
            &settled(),
            &detail,
            &Expansion::default(),
            &Showing::default(),
        );
        shown(rows)
    };
    let kept = ["prompt", "fold", "before", "steer", "last"];
    let gone = ["prompt", "fold", "steer", "last"];
    // A server that says no phase: it ended before the steer, so it is one.
    assert_eq!(cut(Value::Null), kept);
    assert_eq!(cut(json!("final_answer")), kept);
    assert_eq!(cut(json!("commentary")), gone);
}

/// A call that the reader hid is no word after the answer: nothing on screen says that it was cut off.
#[test]
fn a_call_that_is_hidden_folds_no_answer_that_a_steer_cut_off() {
    let detail = cut_off(vec![short_answer(), runs("w")]);
    let look = |calls: ToolCalls| {
        let showing = Showing {
            calls,
            revealed: None,
        };
        let mut open = Expansion::default();
        let hidden = unfold(&settled(), &detail, &showing, "before", &mut open);
        let rows = rows_showing(&settled(), &detail, &Expansion::default(), &showing);
        (shown(rows), hidden)
    };
    let kept = ["prompt", "before", "steer", "last"].map(str::to_owned);
    for calls in [ToolCalls::HideSuccessful, ToolCalls::HideAll] {
        assert_eq!(look(calls), (kept.to_vec(), false), "{calls:?}");
    }
    let gone = ["prompt", "fold", "steer", "last"].map(str::to_owned);
    assert_eq!(look(ToolCalls::ShowAll), (gone.to_vec(), true));
}

#[test]
fn a_subagent_that_failed_or_waits_stays_in_sight() {
    let turn = |status: &str| {
        folded(vec![
            runs("w"),
            subagent("s", "completed"),
            subagent("s2", status),
            says("last", "Here is what I found."),
        ])
    };
    assert_eq!(turn("completed"), ["fold", "last"]);
    assert_eq!(turn("failed"), ["fold", "s2", "last"]);
    // A batch with one that still works stays whole.
    assert_eq!(turn("waiting"), ["fold", "s", "last"]);
}

/// The subagents that failed are nothing to fold.
#[test]
fn a_fold_never_stands_over_nothing() {
    let turn = vec![
        subagent("s", "failed"),
        question("q"),
        says("last", "Done."),
    ];
    assert_eq!(folded(turn), ["s", "q", "last"]);
}

#[test]
fn an_answer_that_started_a_run_is_its_prompt() {
    let turns = |run: &str| {
        let rows = rows_showing(
            &settled(),
            &of(vec![
                asks("prompt"),
                question("q"),
                says("go on", "I go on meanwhile."),
                with(
                    asks("async-answer:q"),
                    json!({"text": "Pluto", "runId": run}),
                ),
                with(says("last", "It is named Pluto."), json!({"runId": run})),
            ]),
            &Expansion::default(),
            &Showing::default(),
        );
        shown(rows)
    };
    // Given while the turn went on: the question shows it.
    assert!(!turns("r1").contains(&"async-answer:q".to_owned()));
    let two = turns("r2");
    assert_eq!(two, ["prompt", "q", "go on", "async-answer:q", "last"]);
}

const DRAFT: &str = "Here is the draft: Pluto follows T3 Code.";

/// A call of `send_to_user`, as the server keeps it once the text was shown.
fn sends(id: &str, tool: &str) -> VisibleItem {
    let fields = json!({"toolName": tool, "input": {"message": DRAFT},
        "output": {"sentMessage": DRAFT}});
    item(id, "dynamic_tool", fields)
}

/// The rows of a finished turn that sent its draft with `sent`, then ended with a short word.
fn turn_that(sent: VisibleItem) -> Vec<Row> {
    let turn = vec![
        asks("prompt"),
        runs("w"),
        sent,
        says("last", "Shall I send it?"),
    ];
    rows_showing(
        &settled(),
        &of(turn),
        &Expansion::default(),
        &Showing::default(),
    )
}

/// The words of the agent among `rows`, by the id a citation names.
fn words(rows: &[Row]) -> Vec<(&str, &str)> {
    rows.iter()
        .filter_map(|row| match row {
            Row::Assistant { message, .. } => Some((message.id.as_str(), message.text.as_str())),
            _ => None,
        })
        .collect()
}

#[test]
fn what_an_agent_sent_is_read_as_its_own_words() {
    // Every provider's spelling of the tool, and the script of OpenCode that called it.
    for tool in [
        "mcp__t3-code__send_to_user",
        "mcp__t3-code-direct__send_to_user",
        "t3-code-direct.send_to_user",
        "t3-code.send_to_user",
        "t3-code-thread_1_send_to_user",
        "send_to_user",
        "execute",
    ] {
        let rows = turn_that(sends("s", tool));
        let last = ("last", "Shall I send it?");
        assert_eq!(words(&rows), [("s", DRAFT), last], "{tool}");
        // Once: neither its call nor a fold holds it too.
        assert_eq!(format!("{rows:?}").matches(DRAFT).count(), 1, "{tool}");
    }
}

/// Copying it, reading it aloud and quoting it are those of an answer; the answer of the turn
/// stays the one that ended it.
#[test]
fn what_an_agent_sent_can_be_copied_and_cited() {
    let rows = turn_that(sends("s", "send_to_user"));
    let marks: Vec<(&str, bool)> = rows
        .iter()
        .filter_map(|row| match row {
            Row::Assistant {
                message, show_meta, ..
            } => Some((message.id.as_str(), *show_meta)),
            _ => None,
        })
        .collect();
    assert_eq!(marks, [("s", true), ("last", true)]);
    let role = crate::timeline::message_role(&of(vec![sends("s", "send_to_user")]), "s");
    assert_eq!(role.as_deref(), Some("assistant"));
}

#[test]
fn what_was_not_sent_stays_a_call() {
    let refused = json!({"output": {"isError": true, "sentMessage": DRAFT}});
    let foreign = with(
        sends("s", "x"),
        json!({"toolName": "mcp__github__send_to_user"}),
    );
    for call in [
        with(
            sends("s", "send_to_user"),
            json!({"status": "running", "output": null}),
        ),
        with(
            sends("s", "send_to_user"),
            json!({"status": "failed", "output": null}),
        ),
        with(sends("s", "send_to_user"), refused),
        with(sends("s", "send_to_user"), json!({"output": {}})),
        with(
            sends("s", "send_to_user"),
            json!({"output": {"sentMessage": " \n"}}),
        ),
        with(
            sends("s", "send_to_user"),
            json!({"output": {"sentMessage": 4}}),
        ),
        foreign,
    ] {
        let name = format!("{:?}", call.item);
        let rows = turn_that(call);
        assert_eq!(words(&rows), [("last", "Shall I send it?")], "{name}");
        assert!(
            rows.iter().any(|row| matches!(row, Row::TurnFold { .. })),
            "{name}"
        );
    }
}

/// An agent that sent its answer has nothing left to say: its empty reply is no "(empty response)".
#[test]
fn an_empty_reply_after_what_an_agent_sent_leaves_no_row() {
    let turn = |sent: VisibleItem| {
        let rows = vec![asks("prompt"), runs("w"), sent, says("last", " \n")];
        rows_showing(
            &settled(),
            &of(rows),
            &Expansion::default(),
            &Showing::default(),
        )
    };
    assert_eq!(words(&turn(sends("s", "send_to_user"))), [("s", DRAFT)]);
    // It said nothing at all.
    let failed = with(sends("s", "send_to_user"), json!({"status": "failed"}));
    assert_eq!(words(&turn(failed)), [("last", " \n")]);
}

/// What stands under a turn's answer stands under what it sent when it has no other.
#[test]
fn what_a_turn_made_stands_under_the_only_text_it_sent() {
    let turn = |last: &str, status: &str| {
        let child = json!({"targetThreadId": "child", "title": "Child"});
        let mut detail = of(vec![
            asks("prompt"),
            item("c", "thread_created", child),
            sends("early", "send_to_user"),
            sends("s", "send_to_user"),
            says("last", last),
        ]);
        let checkpoint = json!({"id": "k", "scopeId": "root", "runId": "r1", "appRunOrdinal": 1,
            "status": "ready", "files": [{"path": "src/app.rs", "kind": "modified",
                "additions": 1, "deletions": 0}]});
        detail.checkpoints = vec![serde_json::from_value(checkpoint).expect("a checkpoint")];
        detail.messages = vec![json!({"id": "last", "runId": "r1", "role": "assistant"})];
        let mut thread = settled();
        if let Some(run) = &mut thread.latest_run {
            run.status = status.into();
        }
        let rows = rows_showing(&thread, &detail, &Expansion::default(), &Showing::default());
        let changed = rows.iter().filter_map(|row| match row {
            Row::Assistant {
                message,
                run_changes: Some(_),
                ..
            } => Some(message.id.clone()),
            _ => None,
        });
        let changed: Vec<String> = changed.collect();
        (shown(rows), changed)
    };
    let (rows, changed) = turn("", "completed");
    assert_eq!(rows, ["prompt", "fold", "early", "s", "summary:c"]);
    assert_eq!(changed, ["s"]);
    let (rows, changed) = turn("Done.", "completed");
    let whole = ["prompt", "fold", "early", "s", "last", "summary:c"];
    assert_eq!(
        (&rows[..], &changed[..]),
        (&whole.map(str::to_owned)[..], &["last".to_owned()][..])
    );
    // Nothing goes under it while the answer may still come.
    let (rows, _) = turn("", "running");
    assert_eq!(rows, ["prompt", "c", "early", "s"]);
}

/// Whatever the reader hides, and while the turn still works.
#[test]
fn what_an_agent_sent_always_shows() {
    let working = || Thread {
        latest_run: Some(RunSummary {
            run_id: "r1".into(),
            status: "running".into(),
            ..Default::default()
        }),
        runtime: Some(crate::model::RuntimeSummary {
            status: "running".into(),
            active_run_id: Some("r1".into()),
            ..Default::default()
        }),
        ..settled()
    };
    for calls in [
        ToolCalls::ShowAll,
        ToolCalls::HideSuccessful,
        ToolCalls::HideAll,
        ToolCalls::Zen,
    ] {
        for thread in [settled(), working()] {
            let showing = Showing {
                calls,
                revealed: None,
            };
            let turn = of(vec![asks("prompt"), sends("s", "send_to_user"), runs("w")]);
            let rows = rows_showing(&thread, &turn, &Expansion::default(), &showing);
            assert_eq!(words(&rows), [("s", DRAFT)], "{calls:?}");
        }
    }
}

/// A steer cut off the attempt that sent it.
#[test]
fn what_an_agent_sent_before_a_steer_stays_in_sight() {
    let detail = cut_off(vec![runs("w"), sends("s", "send_to_user")]);
    let rows = rows_showing(
        &settled(),
        &detail,
        &Expansion::default(),
        &Showing::default(),
    );
    assert_eq!(words(&rows)[0], ("s", DRAFT));
    // The rest of the attempt still folds.
    assert!(!shown(rows).contains(&"w".to_owned()));
}

/// The threads a turn made are listed once, under the answer that ended it.
#[test]
fn the_threads_a_turn_made_are_not_listed_under_what_it_sent() {
    let turn = of(vec![
        asks("prompt"),
        item(
            "c",
            "thread_created",
            json!({"targetThreadId": "child", "title": "Child"}),
        ),
        sends("s", "send_to_user"),
        says("last", "Done."),
    ]);
    let rows = rows_showing(
        &settled(),
        &turn,
        &Expansion::default(),
        &Showing::default(),
    );
    assert_eq!(shown(rows), ["prompt", "fold", "s", "last", "summary:c"]);
}
