//! The scan's contract (src/scan.rs): its detectors and the joined streams.

use pluto_recording::format::{Agent, Header, Record, Recording, Side, Stream};
use pluto_recording::scan;
use serde_json::{Value, json};

fn recording(frames: Vec<Value>) -> Recording {
    Recording {
        header: Header::new(Agent::Claude, "turn", "2026-11-12"),
        records: frames
            .into_iter()
            .enumerate()
            .map(|(index, json)| Record::Frame {
                process: 0,
                t_ms: index as u64,
                from: Side::Agent,
                json,
                masked: false,
            })
            .collect(),
    }
}

fn detectors(found: &[scan::Finding]) -> Vec<&'static str> {
    found.iter().map(|finding| finding.detector).collect()
}

fn text(value: &str) -> Value {
    json!({"type": "assistant", "message": {"content": [{"type": "text", "text": value}]}})
}

#[test]
fn a_clean_recording_has_no_finding() {
    let clean = recording(vec![
        text("Edited <workspace>/src/main.rs; see <home>/.config. Mail recorder@example.invalid."),
        json!({"type": "assistant", "message": {"id": "msg_01XyZaBcDeFgHiJkLmNoPqRsTuVw",
            "content": [{"type": "tool_use", "id": "toolu_01AbCdEfGhIjKlMnOpQrStUvWx"}]}}),
        json!({"type": "assistant", "message": {"content": [{"type": "thinking", "thinking": "hm",
            "signature": "EqQBCkgIBhABGAIiQL7xZp0Kq3N2vB8mW4tY9cR1sD6fG5hJ2kL8nM0pQ3rS7tU1vW4xY6zA"}]}}),
        text(
            "commit 9fceb02d0ae598e95dc970b74767f19372d61af8 and 3f1c2a9e-0000-4000-8000-123456789abc",
        ),
        text("Co-Authored-By: someone <noreply@anthropic.com>"),
    ]);
    assert_eq!(scan::recording(&clean), vec![]);
}

#[test]
fn an_email_is_found_with_its_line_and_without_its_value() {
    let found = scan::recording(&recording(vec![
        text("ok"),
        text("write to alice@corp.example"),
    ]));
    assert_eq!(detectors(&found), ["email"]);
    assert_eq!(found[0].line, 3, "the header is line 1");
    assert!(!found[0].hint.contains("corp.example"), "{}", found[0].hint);
}

#[test]
fn home_paths_in_every_form_are_found() {
    for leak in [
        "/home/alice/project",
        "/Users/alice/project",
        "/root/.ssh",
        "%2Fhome%2Falice%2Fx",
        "projects/-home-alice-project/s.jsonl",
    ] {
        let found = scan::recording(&recording(vec![text(leak)]));
        assert_eq!(detectors(&found), ["home-path"], "{leak}");
    }
}

#[test]
fn known_key_shapes_are_found() {
    let found = scan::recording(&recording(vec![text(
        "key sk-ant-api03-AbCdEfGhIjKlMnOpQrStUvWxYz0123456789",
    )]));
    assert!(detectors(&found).contains(&"key-shape"), "{found:?}");
}

#[test]
fn a_random_token_is_found_but_not_hex_or_uuids() {
    let found = scan::recording(&recording(vec![text(
        "token Zx9Qw3Er7Ty1Ui5Op2As8Df4Gh6Jk0Lz3Xc",
    )]));
    assert_eq!(detectors(&found), ["random"]);
    let hex = scan::recording(&recording(vec![text(
        "a1b2c3d4e5f60718293a4b5c6d7e8f9012345678abcdef",
    )]));
    assert_eq!(hex, vec![]);
}

#[test]
fn a_secret_split_across_streamed_deltas_is_found() {
    let delta = |text: &str| {
        json!({"type": "stream_event", "event": {"type": "content_block_delta", "index": 0,
            "delta": {"type": "text_delta", "text": text}}})
    };
    let split = recording(vec![
        json!({"type": "stream_event", "event": {"type": "content_block_start", "index": 0,
            "content_block": {"type": "text", "text": ""}}}),
        delta("mail me at alice@co"),
        delta("rp.exa"),
        delta("mple please"),
    ]);
    assert_eq!(detectors(&scan::recording(&split)), ["email"]);
}

#[test]
fn acp_message_chunks_are_joined_too() {
    let chunk = |text: &str| {
        json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s",
            "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}}}})
    };
    let mut split = recording(vec![chunk("see /ho"), chunk("me/alice/x")]);
    split.header = Header::new(Agent::Grok, "turn", "2026-11-12");
    assert_eq!(detectors(&scan::recording(&split)), ["home-path"]);
}

#[test]
fn stderr_lines_and_arguments_are_scanned() {
    let mut leaky = recording(vec![]);
    leaky.records.push(Record::Spawn {
        process: 0,
        t_ms: 0,
        argv: vec![
            "claude".to_owned(),
            "--settings=/home/alice/s.json".to_owned(),
        ],
    });
    leaky.records.push(Record::Line {
        process: 0,
        t_ms: 1,
        from: Stream::Stderr,
        text: "fail at /home/alice/x".to_owned(),
        masked: false,
    });
    assert_eq!(
        detectors(&scan::recording(&leaky)),
        ["home-path", "home-path"]
    );
}

#[test]
fn a_document_is_scanned() {
    let found = scan::document(&json!({"a": ["alice@corp.example"]}));
    assert_eq!(detectors(&found), ["email"]);
    assert_eq!(found[0].line, 1);
}

// --- Mutants left alive, and why ---------------------------------------------------------------
//
// `cargo mutants` on src/scan.rs, run after the tests below, leaves these four alive. No input
// tells each one from the original code:
//
// - scan.rs:183:38, `<` to `<=` in `detect` (`overlaps_a_key`): a key shape that begins where a
//   random run ends. A random run is a maximal run of `[A-Za-z0-9+/=_-]`, so such a key shape
//   would begin with a byte outside that class. Only a Bearer value can (it may begin with `.` or
//   `~`), and the byte before it is a space, a tab or the `0` of `%20`, which leaves a run of two
//   characters at most. A URL password is set off by `:`, not a run byte either.
// - scan.rs:496:61, `>` to `>=` in `token_starts` (after an escape), and scan.rs:498:24, `>` to
//   `>=` (after a URL encoding). They differ only for a word of exactly one (or two) characters
//   after the escape (or the encoding): the token that starts there is empty, and an empty token
//   is never a key shape.
// - scan.rs:733:33, `&` to `^` in `bits_per_char`. For a byte below 128, `byte ^ 0x7f` is another
//   index in the same table, one to one with `byte & 0x7f`; the entropy is the same. The run's
//   bytes are all ASCII.
//
// `+=` to `*=` at scan.rs:633:51 loops for ever and times out: caught.
// Every other mutant of scan.rs is caught by the tests below or by the earlier ones.

fn found_in(value: &str) -> Vec<scan::Finding> {
    scan::document(&json!(value))
}

fn hints(found: &[scan::Finding]) -> Vec<&str> {
    found.iter().map(|finding| finding.hint.as_str()).collect()
}

#[test]
fn a_random_run_right_after_a_web_token_with_no_signature_is_still_found() {
    // The token's shape ends on its second `.`, where the run begins.
    let text = "eyJhbGciOi.eyJzdWIiOi./Zx9Qw3Er7Ty1Ui5Op2As8Df4Gh6Jk0Lz3Xc";
    assert_eq!(detectors(&found_in(text)), ["key-shape", "random"]);
}

#[test]
fn a_scheme_glued_to_the_next_word_is_not_an_authorization() {
    for text in ["bearers_and_holders", "Bearer12345678", "BasicABCD1234"] {
        assert!(found_in(text).is_empty(), "{text}");
    }
}

#[test]
fn a_random_run_next_to_a_key_shape_is_still_found_on_its_own() {
    let key = "sk-ant-api03-AbCdEfGhIjKlMnOpQrStUvWxYz0123456789";
    let run = "Zx9Qw3Er7Ty1Ui5Op2As8Df4Gh6Jk0Lz3Xc";
    assert_eq!(
        detectors(&found_in(&format!("{key} then {run}"))),
        ["key-shape", "random"]
    );
    assert_eq!(
        detectors(&found_in(&format!("{run} then {key}"))),
        ["random", "key-shape"]
    );
}

#[test]
fn a_streamed_finding_has_the_line_of_the_frame_it_starts_in() {
    let delta = |text: &str| {
        json!({"type": "stream_event", "event": {"type": "content_block_delta", "index": 0,
            "delta": {"type": "text_delta", "text": text}}})
    };
    let found = scan::recording(&recording(vec![
        delta("hello "),
        delta("alice@co"),
        delta("rp.example"),
    ]));
    assert_eq!(detectors(&found), ["email"]);
    assert_eq!(found[0].line, 3, "the header is line 1, the first frame 2");
}

#[test]
fn text_of_two_streamed_blocks_is_not_joined() {
    let start = json!({"type": "stream_event", "event": {"type": "content_block_start",
        "index": 0, "content_block": {"type": "text", "text": ""}}});
    let stop = json!({"type": "stream_event", "event": {"type": "content_block_stop", "index": 0}});
    let delta = |text: &str| {
        json!({"type": "stream_event", "event": {"type": "content_block_delta", "index": 0,
            "delta": {"type": "text_delta", "text": text}}})
    };
    let two_blocks = recording(vec![
        start.clone(),
        delta("write to alice@co"),
        stop,
        start,
        delta("rp.example please"),
    ]);
    assert_eq!(scan::recording(&two_blocks), vec![]);
}

#[test]
fn an_at_sign_with_nothing_before_it_is_not_an_email() {
    assert_eq!(found_in("ask @corp.example"), vec![]);
}

#[test]
fn a_home_folder_without_a_name_is_not_a_home_path() {
    assert_eq!(
        found_in("the /home/ folder, -home- and %2Fhome%2F alone"),
        vec![]
    );
}

#[test]
fn a_token_after_an_escape_or_a_url_encoding_is_a_key_shape() {
    let token = "sk-AbCdEfGhIjKlMnOpQrStUv";
    assert_eq!(
        detectors(&found_in(&format!("x=%3D{token}"))),
        ["key-shape"]
    );
    assert_eq!(
        detectors(&found_in(&format!("line\\n{token}"))),
        ["key-shape"]
    );
}

#[test]
fn a_word_that_only_ends_like_a_key_shape_is_not_one() {
    let token = "sk-AbCdEfGhIjKlMnOpQrStUv";
    // `n` and `00` look like an escape's letter and an encoding's digits, but nothing marks them.
    assert_eq!(found_in(&format!("n{token}")), vec![]);
    assert_eq!(found_in(&format!("00{token}")), vec![]);
}

#[test]
fn an_authentication_scheme_after_an_escape_or_a_url_encoding_is_read() {
    let credentials = "dXNlcjpwYXNzd29yZA==";
    for text in [
        format!("xyz\\nBasic {credentials}"),
        format!("ab%3DBasic {credentials}"),
    ] {
        assert_eq!(detectors(&found_in(&text)), ["key-shape"], "{text}");
    }
}

#[test]
fn an_authentication_scheme_inside_another_word_is_not_one() {
    let credentials = "dXNlcjpwYXNzd29yZA==";
    // Each prefix looks like an escape or an encoding, or is made of hexadecimal digits, without
    // being one.
    for prefix in ["x", "xn", "0", "abc", "ab%3"] {
        let text = format!("{prefix}basic {credentials}");
        assert_eq!(found_in(&text), vec![], "{text}");
    }
    assert_eq!(found_in("rebearer abcdefgh12"), vec![]);
}

#[test]
fn slack_tokens_are_key_shapes() {
    assert_eq!(
        detectors(&found_in("xoxb-123456789-abcdefghij")),
        ["key-shape"]
    );
    assert_eq!(found_in("xoxb-abc"), vec![]);
    assert_eq!(found_in("xoxb_123456789-abcdefghij"), vec![]);
}

#[test]
fn aws_access_keys_are_key_shapes() {
    assert_eq!(detectors(&found_in("AKIAIOSFODNN7EXAMPLE")), ["key-shape"]);
    assert_eq!(found_in("AKIAIOSFODNN7EXAMPLE1"), vec![]);
}

#[test]
fn a_json_web_token_is_found_whole_with_or_without_its_signature() {
    let header = "eyJhbGciOiJIUzI1NiJ9";
    let payload = "eyJzdWIiOiIxMjM0NTY3ODkwIn0";
    let signature = "dBjftJeZ4CVPmB92K27uh";
    let signed = format!("token {header}.{payload}.{signature} done");
    let found = found_in(&signed);
    assert_eq!(detectors(&found), ["key-shape"]);
    assert_eq!(hints(&found), ["eyJh…(70 chars)"]);
    let unsigned = format!("token {header}.{payload} done");
    let found = found_in(&unsigned);
    assert_eq!(detectors(&found), ["key-shape"]);
    assert_eq!(hints(&found), ["eyJh…(48 chars)"]);
}

#[test]
fn the_shortest_json_web_token_is_found() {
    assert_eq!(
        hints(&found_in("eyJhbGciOi.eyJzdWIiOi")),
        ["eyJh…(21 chars)"]
    );
}

#[test]
fn something_that_is_not_a_json_web_token_is_not_found() {
    for text in [
        // A header too short.
        "eyJhbGci.eyJzdWIiOiIxMjM0NTY3ODkwIn0.abc",
        // A header not followed by a dot.
        "eyJhbGciOiJIUzI1NiJ9 eyJzdWIiOiIxMjM0NTY3ODkwIn0",
        // A payload that does not start like one.
        "eyJhbGciOiJIUzI1NiJ9.notapayloadofajwt.abc",
        // A payload too short.
        "eyJhbGciOiJIUzI1NiJ9.eyJhbGc.abc",
    ] {
        assert_eq!(found_in(text), vec![], "{text}");
    }
}

#[test]
fn a_private_key_is_reported_up_to_the_end_of_its_armour_line() {
    let found = found_in("-----BEGIN EC PRIVATE KEY-----\nMHcCAQEE");
    assert_eq!(hints(&found), ["----…(30 chars)"]);
}

#[test]
fn a_bearer_value_stops_where_its_characters_stop() {
    let found = found_in("Authorization: Bearer abcdefgh12 and more");
    assert_eq!(hints(&found), ["abcd…(10 chars)"]);
}

#[test]
fn basic_credentials_stop_where_their_characters_stop() {
    let found = found_in("Authorization: Basic dXNlcjpwYXNzd29yZA== and more");
    assert_eq!(hints(&found), ["dXNl…(20 chars)"]);
}

#[test]
fn basic_credentials_with_one_padding_character_or_none_are_found() {
    // "user:password1" and "user:passwor" in base64.
    for credentials in ["dXNlcjpwYXNzd29yZDE=", "dXNlcjpwYXNzd29y"] {
        let text = format!("Basic {credentials}");
        assert_eq!(detectors(&found_in(&text)), ["key-shape"], "{text}");
    }
}

#[test]
fn basic_credentials_may_be_upper_case_but_a_lower_case_word_is_prose() {
    assert_eq!(detectors(&found_in("Basic ABCD1234")), ["key-shape"]);
    assert_eq!(found_in("Basic requirements"), vec![]);
}

#[test]
fn a_url_password_is_reported_alone_and_an_empty_one_is_not() {
    let found = found_in("https://bob:pw12@git.example.com/");
    assert_eq!(hints(&found), ["pw12…(4 chars)"]);
    assert_eq!(found_in("https://bob:@git.example.com/"), vec![]);
}

#[test]
fn a_mixed_case_uuid_is_not_a_random_token() {
    assert_eq!(found_in("id 3F1a2B9c-De4f-4A0b-8C1d-5E6f7A8b9C0D"), vec![]);
}

#[test]
fn a_random_token_of_the_length_of_a_uuid_is_found() {
    let token = "Zx9Qw3Er7Ty1Ui5Op2As8Df4Gh6Jk0Lz3XcA";
    assert_eq!(token.len(), 36);
    assert_eq!(detectors(&found_in(token)), ["random"]);
}
