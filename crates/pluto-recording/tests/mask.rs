//! The masker's contract (src/mask.rs): stripping, placeholders and shapes.

#![expect(
    clippy::unwrap_used,
    reason = "a test's helpers stop it on a failed step; clippy.toml's allowance reaches only tests"
)]

use pluto_recording::format::{Agent, Side};
use pluto_recording::mask::{self, Masker, Places};
use serde_json::{Value, json};

fn places() -> Places {
    Places {
        workspace: Some("/tmp/rec/project".to_owned()),
        homes: vec!["/tmp/rec/home".to_owned(), "/home/alice".to_owned()],
        user: Some("alice".to_owned()),
        host: Some("deskhost".to_owned()),
    }
}

fn claude() -> Masker {
    Masker::new(Agent::Claude, places())
}

fn grok() -> Masker {
    Masker::new(Agent::Grok, places())
}

fn text_of(value: &Value) -> String {
    serde_json::to_string(value).unwrap()
}

// --- Stripping ---------------------------------------------------------------------------------

#[test]
fn claude_account_fields_become_placeholders() {
    let mut frame = json!({"type": "control_response", "response": {"subtype": "success",
        "request_id": "r1", "response": {"account": {"email": "alice@corp.example",
        "organization": "Alice Corp", "subscriptionType": "max"}, "models": []}}});
    assert!(claude().frame(Side::Agent, &mut frame));
    let text = text_of(&frame);
    assert!(!text.contains("alice@corp"), "{text}");
    assert!(!text.contains("Alice Corp"), "{text}");
    assert!(frame["response"]["response"]["account"].is_object());
    assert!(frame["response"]["response"]["models"].is_array());
}

#[test]
fn claude_init_lists_are_emptied() {
    let mut frame = json!({"type": "system", "subtype": "init", "cwd": "/tmp/rec/project",
        "agents": ["reviewer"], "skills": ["delegate"], "slash_commands": ["/mine"],
        "plugins": [{"name": "p", "path": "/home/alice/.claude/plugins/p"}],
        "mcp_servers": [{"name": "personal", "status": "connected"}],
        "model": "claude-opus-5-5", "claude_code_version": "2.1.276"});
    assert!(claude().frame(Side::Agent, &mut frame));
    for list in [
        "agents",
        "skills",
        "slash_commands",
        "plugins",
        "mcp_servers",
    ] {
        assert_eq!(frame[list], json!([]), "{list}");
    }
    assert_eq!(frame["cwd"], "<workspace>");
    assert_eq!(frame["model"], "claude-opus-5-5");
    assert_eq!(frame["claude_code_version"], "2.1.276");
}

#[test]
fn claude_rate_limits_keep_only_their_status() {
    let mut frame = json!({"type": "rate_limit_event", "rate_limit_info": {"status": "allowed",
        "resetsAt": 1, "overageStatus": "x", "organizationId": "org-1"}, "session_id": "s"});
    claude().frame(Side::Agent, &mut frame);
    assert_eq!(frame["rate_limit_info"], json!({"status": "allowed"}));
}

#[test]
fn claude_memories_are_emptied() {
    let mut frame = json!({"type": "system", "subtype": "memory_recall",
        "memories": [{"path": "/home/alice/.claude/CLAUDE.md", "content": "my notes"}]});
    assert!(claude().frame(Side::Agent, &mut frame));
    assert!(!text_of(&frame).contains("my notes"));
}

#[test]
fn grok_machine_identity_and_user_commands_leave() {
    let mut frame = json!({"jsonrpc": "2.0", "id": 0, "result": {"protocolVersion": 1,
        "_meta": {"agentId": "a1b2", "agentInstanceId": "c3d4", "hostname": "deskhost",
        "availableCommands": [{"name": "mine", "_meta": {"scope": "user"}},
                              {"name": "help", "_meta": {"scope": "builtin"}}]}}});
    let mut masker = grok();
    masker.frame(
        Side::Client,
        &mut json!({"jsonrpc": "2.0", "id": 0, "method": "initialize",
        "params": {}}),
    );
    assert!(masker.frame(Side::Agent, &mut frame));
    let meta = &frame["result"]["_meta"];
    assert_eq!(meta["agentId"], "00000000-0000-4000-8000-000000000000");
    assert_eq!(
        meta["agentInstanceId"],
        "00000000-0000-4000-8000-000000000000"
    );
    assert_eq!(meta["hostname"], "<host>");
    assert_eq!(
        meta["availableCommands"],
        json!([{"name": "help", "_meta": {"scope": "builtin"}}])
    );
}

#[test]
fn grok_user_commands_leave_updates_too() {
    let mut frame = json!({"jsonrpc": "2.0", "method": "session/update", "params": {
        "sessionId": "s", "update": {"sessionUpdate": "available_commands_update",
        "availableCommands": [{"name": "mine", "_meta": {"scope": "user"}}, {"name": "help"}]}}});
    assert!(grok().frame(Side::Agent, &mut frame));
    assert_eq!(
        frame["params"]["update"]["availableCommands"],
        json!([{"name": "help"}])
    );
}

// --- Placeholders ------------------------------------------------------------------------------

#[test]
fn claude_session_id_from_the_arguments_is_a_placeholder_everywhere() {
    let mut masker = claude();
    let (argv, masked) = masker.argv(&[
        "/nix/store/abc-claude/bin/claude".to_owned(),
        "--output-format".to_owned(),
        "stream-json".to_owned(),
        "--session-id=3f1c2a9e-0000-4000-8000-123456789abc".to_owned(),
    ]);
    assert!(!masked);
    assert_eq!(argv[0], "claude");
    assert_eq!(argv[3], "--session-id=<id:1>");
    let mut frame = json!({"type": "system", "subtype": "init",
        "session_id": "3f1c2a9e-0000-4000-8000-123456789abc",
        "transcript": "/tmp/rec/home/.claude/projects/-tmp-rec-project/3f1c2a9e-0000-4000-8000-123456789abc.jsonl"});
    masker.frame(Side::Agent, &mut frame);
    assert_eq!(frame["session_id"], "<id:1>");
    assert_eq!(
        frame["transcript"], "<home>/.claude/projects/<workspace>/<id:1>.jsonl",
        "Claude's folder-name form of the workspace becomes <workspace> too"
    );
}

#[test]
fn claude_resume_takes_the_value_after_the_flag_too() {
    let mut masker = claude();
    let (argv, _) = masker.argv(&[
        "claude".to_owned(),
        "--resume".to_owned(),
        "abc-123-def-456".to_owned(),
    ]);
    assert_eq!(argv, ["claude", "--resume", "<id:1>"]);
}

#[test]
fn claude_client_ids_are_numbered_in_order_and_echoes_replaced() {
    let mut masker = claude();
    let mut init = json!({"type": "control_request", "request_id": "k2j3h4g5", "request": {"subtype": "initialize"}});
    masker.frame(Side::Client, &mut init);
    assert_eq!(init["request_id"], "<id:1>");
    let mut user = json!({"type": "user", "uuid": "u-778899", "session_id": "",
        "message": {"role": "user", "content": "hello"}});
    masker.frame(Side::Client, &mut user);
    assert_eq!(user["uuid"], "<id:2>");
    assert_eq!(user["session_id"], "", "an empty value is not an id");
    let mut answer = json!({"type": "control_response", "response": {"subtype": "success", "request_id": "k2j3h4g5"}});
    masker.frame(Side::Agent, &mut answer);
    assert_eq!(answer["response"]["request_id"], "<id:1>");
    let mut agent_request = json!({"type": "control_request", "request_id": "agent-req-1",
        "request": {"subtype": "can_use_tool", "tool_name": "Bash"}});
    masker.frame(Side::Agent, &mut agent_request);
    assert_eq!(
        agent_request["request_id"], "agent-req-1",
        "ids the agent chose stay"
    );
}

#[test]
fn acp_client_request_ids_become_placeholders_and_responses_follow() {
    let mut masker = grok();
    let mut request = json!({"jsonrpc": "2.0", "id": 7, "method": "session/new", "params": {"cwd": "/tmp/rec/project"}});
    masker.frame(Side::Client, &mut request);
    assert_eq!(request["id"], "<id:1>");
    assert_eq!(request["params"]["cwd"], "<workspace>");
    let mut response = json!({"jsonrpc": "2.0", "id": 7, "result": {"sessionId": "grok-s-1"}});
    masker.frame(Side::Agent, &mut response);
    assert_eq!(response["id"], "<id:1>");
    assert_eq!(
        response["result"]["sessionId"], "grok-s-1",
        "the agent's own ids stay"
    );
    let mut agent_request =
        json!({"jsonrpc": "2.0", "id": 7, "method": "session/request_permission", "params": {}});
    masker.frame(Side::Agent, &mut agent_request);
    assert_eq!(
        agent_request["id"], 7,
        "an agent request's id is the agent's, even if equal"
    );
    let mut count =
        json!({"jsonrpc": "2.0", "method": "session/update", "params": {"update": {"used": 7}}});
    masker.frame(Side::Agent, &mut count);
    assert_eq!(
        count["params"]["update"]["used"], 7,
        "numbers are replaced only as response ids"
    );
}

#[test]
fn folders_are_replaced_in_plain_and_encoded_forms_without_counting_as_masked() {
    let mut masker = claude();
    let mut frame = json!({"type": "assistant", "message": {"content": [{"type": "text",
        "text": "See /tmp/rec/project/src/main.rs and /home/alice/notes and file:///tmp/rec/home/x and %2Ftmp%2Frec%2Fproject%2Fa"}]}});
    let masked = masker.frame(Side::Agent, &mut frame);
    assert!(!masked, "placeholders are not masking");
    assert_eq!(
        frame["message"]["content"][0]["text"],
        "See <workspace>/src/main.rs and <home>/notes and file://<home>/x and <workspace>%2Fa"
    );
}

// --- Masking by shape --------------------------------------------------------------------------

#[test]
fn known_token_shapes_are_masked() {
    let samples = [
        "sk-ant-api03-AbCdEfGhIjKlMnOpQrStUvWxYz0123456789",
        "sk-proj-AbCdEfGhIjKlMnOpQrStUvWxYz0123456789",
        "xai-AbCdEfGhIjKlMnOpQrStUvWxYz0123456789",
        "ghp_AbCdEfGhIjKlMnOpQrStUvWxYz0123456789",
        "github_pat_11AbCdEfG0123456789_AbCdEfGhIjKlMnOpQrStUvWxYz",
        "glpat-AbCdEfGhIjKlMnOpQrSt",
        "AKIAIOSFODNN7EXAMPLE",
        "xoxb-1234567890-abcdefghij",
        "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U",
    ];
    for secret in samples {
        let mut frame = json!({"type": "user", "message": {"content": [{"type": "tool_result",
            "content": format!("KEY={secret} done")}]}});
        assert!(claude().frame(Side::Agent, &mut frame), "{secret}");
        let text = text_of(&frame);
        assert!(!text.contains(secret), "{secret} left in {text}");
        assert!(text.contains("<masked:"), "{text}");
        assert!(text.contains("done"), "the rest of the text stays: {text}");
    }
}

#[test]
fn a_pem_private_key_is_masked_whole() {
    let key = "-----BEGIN OPENSSH PRIVATE KEY-----\nb3BlbnNzaC1rZXktdjEAAAAABG5vbmU=\n-----END OPENSSH PRIVATE KEY-----";
    let (text, masked) = claude().line(&format!("cat id: {key} end"));
    assert!(masked);
    assert!(!text.contains("b3BlbnNzaC1rZXktdjEAAAAABG5vbmU"), "{text}");
    assert!(text.ends_with(" end"), "{text}");
}

#[test]
fn bearer_values_and_secret_keys_are_masked_but_counts_stay() {
    let mut masker = claude();
    let mut frame = json!({"type": "control_request", "request_id": "q1", "request": {
        "subtype": "mcp_set_servers", "servers": {"t3-code": {"type": "http",
        "url": "http://127.0.0.1:43123/mcp",
        "headers": {"Authorization": "Bearer dummy-mcp-credential-1234"}}}}});
    assert!(masker.frame(Side::Client, &mut frame));
    let text = text_of(&frame);
    assert!(!text.contains("dummy-mcp-credential-1234"), "{text}");
    let mut usage = json!({"type": "result", "usage": {"input_tokens": 12, "output_tokens": 3,
        "cache_read_input_tokens": 9}, "token": "s3cr3t-value", "api_key": "plainvalue",
        "password": 42});
    assert!(masker.frame(Side::Agent, &mut usage));
    assert_eq!(usage["usage"]["input_tokens"], 12);
    assert_eq!(usage["usage"]["output_tokens"], 3);
    assert_eq!(usage["usage"]["cache_read_input_tokens"], 9);
    assert!(usage["token"].as_str().unwrap().starts_with("<masked:"));
    assert!(usage["api_key"].as_str().unwrap().starts_with("<masked:"));
    assert_eq!(
        usage["password"], 42,
        "only string values of secret keys are masked"
    );
}

#[test]
fn a_value_masked_once_is_masked_everywhere_after() {
    let mut masker = claude();
    let mut set = json!({"type": "control_request", "request_id": "q1", "request": {
        "subtype": "mcp_set_servers", "servers": {"s": {"headers": {"Authorization": "Bearer echoed-secret-777"}}}}});
    masker.frame(Side::Client, &mut set);
    let mut echo = json!({"type": "system", "subtype": "status", "error": "header was echoed-secret-777, rejected"});
    assert!(masker.frame(Side::Agent, &mut echo));
    assert!(!text_of(&echo).contains("echoed-secret-777"));
    let (line, masked) = masker.line("stderr: echoed-secret-777");
    assert!(masked);
    assert!(!line.contains("echoed-secret-777"));
}

#[test]
fn user_and_host_are_masked_only_in_paths_urls_and_user_at_host() {
    let mut masker = claude();
    let (line, masked) = masker.line("alice@deskhost ssh://deskhost:22/x /srv/alice/data ok");
    assert!(masked);
    assert!(!line.contains("alice"), "{line}");
    assert!(!line.contains("deskhost"), "{line}");
    let (plain, masked) = masker.line("Alice met the deskhost team");
    assert!(!masked, "ordinary words stay: {plain}");
    assert_eq!(plain, "Alice met the deskhost team");
}

#[test]
fn secrets_inside_json_in_a_string_are_found() {
    let mut frame = json!({"type": "assistant", "message": {"content": [{"type": "tool_use",
        "input": {"command": "{\"api_key\":\"sk-ant-api03-NestedSecretValue0123456789\"}"}}]}});
    assert!(claude().frame(Side::Agent, &mut frame));
    assert!(!text_of(&frame).contains("NestedSecretValue"));
}

#[test]
fn a_document_is_masked_by_places_and_shapes() {
    let mut reference = json!({"messages": [{"text": "wrote /tmp/rec/project/a.rs with sk-ant-api03-AbCdEfGhIjKlMnOpQrStUvWxYz0123456789"}]});
    assert!(mask::document(&places(), &mut reference));
    assert_eq!(
        reference["messages"][0]["text"]
            .as_str()
            .unwrap()
            .split(" with ")
            .next()
            .unwrap(),
        "wrote <workspace>/a.rs"
    );
    assert!(!text_of(&reference).contains("AbCdEfGh"));
}

#[test]
fn a_clean_frame_is_untouched() {
    let original = json!({"type": "assistant", "message": {"id": "msg_01ABCdef", "content": [
        {"type": "text", "text": "Done: 3 files changed."}]}});
    let mut frame = original.clone();
    assert!(!claude().frame(Side::Agent, &mut frame));
    assert_eq!(frame, original);
}

#[test]
fn claude_account_commands_and_agents_are_emptied() {
    let mut answer = json!({"type": "control_response", "response": {"subtype": "success",
        "request_id": "r1", "response": {"commands": [{"name": "obsidian-vault",
        "description": "(Desktop Commander) Organize Obsidian vaults"}],
        "agents": [{"name": "statusline-setup"}], "models": [{"value": "claude-haiku-5-5"}]}}});
    assert!(claude().frame(Side::Agent, &mut answer));
    assert_eq!(answer["response"]["response"]["commands"], json!([]));
    assert_eq!(answer["response"]["response"]["agents"], json!([]));
    assert_eq!(
        answer["response"]["response"]["models"][0]["value"],
        "claude-haiku-5-5"
    );
    let mut changed = json!({"type": "system", "subtype": "commands_changed",
        "commands": [{"name": "obsidian-vault"}]});
    assert!(claude().frame(Side::Agent, &mut changed));
    assert_eq!(changed["commands"], json!([]));
    let mut init =
        json!({"type": "system", "subtype": "init", "terminal_slash_commands": ["mine"]});
    assert!(claude().frame(Side::Agent, &mut init));
    assert_eq!(init["terminal_slash_commands"], json!([]));
}

#[test]
fn account_keys_are_replaced_anywhere_in_either_agent() {
    let mut result = json!({"type": "result", "subtype": "success",
        "credential_expires_at": "2026-12-08T09:11:31.872Z", "usage": {"input_tokens": 3}});
    assert!(claude().frame(Side::Agent, &mut result));
    assert_eq!(result["credential_expires_at"], "<account>");
    assert_eq!(result["usage"]["input_tokens"], 3);
    let mut settings = json!({"jsonrpc": "2.0", "method": "_x.ai/settings/update", "params": {
        "subscription_tier_display": "SuperGrok", "tips": ["Press Ctrl+B"]}});
    assert!(grok().frame(Side::Agent, &mut settings));
    assert_eq!(settings["params"]["subscription_tier_display"], "<account>");
    assert_eq!(settings["params"]["tips"][0], "Press Ctrl+B");
}

// --- What stripping reports --------------------------------------------------------------------
//
// The recorder writes whether masking changed a frame (the record's `masked`). Each stripping rule
// alone must report it, and so must two rules on one frame. Every frame here holds nothing else
// that masking would change, so the flag comes from stripping alone.

#[test]
fn each_stripping_rule_alone_reports_the_frame_masked() {
    let claude_frames = [
        // `tokenSource` is no account key: only the account's own rule replaces it.
        json!({"type": "control_response", "response": {"response":
            {"account": {"tokenSource": "claude.ai"}}}}),
        json!({"type": "control_response", "response": {"response":
            {"commands": [{"name": "mine"}]}}}),
        json!({"type": "system", "subtype": "init", "agents": ["reviewer"]}),
        json!({"type": "system", "subtype": "commands_changed", "commands": [{"name": "mine"}]}),
        json!({"type": "system", "subtype": "memory_recall", "memories": [{"content": "notes"}]}),
        json!({"type": "rate_limit_event", "rate_limit_info": {"status": "allowed", "resetsAt": 1}}),
        json!({"type": "result", "subscriptionType": "max"}),
    ];
    for mut frame in claude_frames {
        let before = frame.clone();
        assert!(claude().frame(Side::Agent, &mut frame), "{before}");
    }
    let grok_frames = [
        json!({"jsonrpc": "2.0", "id": 0, "result": {"_meta": {"agentId": "a1b2"}}}),
        json!({"jsonrpc": "2.0", "id": 0, "result": {"_meta": {"agentInstanceId": "c3d4"}}}),
        json!({"jsonrpc": "2.0", "id": 0, "result": {"_meta": {"hostname": "box-7"}}}),
        json!({"jsonrpc": "2.0", "method": "session/update", "params": {"update":
            {"availableCommands": [{"name": "mine", "_meta": {"scope": "user"}}]}}}),
        json!({"jsonrpc": "2.0", "method": "_x.ai/settings/update",
            "params": {"subscription_tier": "heavy"}}),
    ];
    for mut frame in grok_frames {
        let before = frame.clone();
        assert!(grok().frame(Side::Agent, &mut frame), "{before}");
    }
}

#[test]
fn two_stripping_rules_on_one_frame_still_report_it_masked() {
    let mut account_and_lists = json!({"type": "control_response", "response": {"response":
        {"account": {"tokenSource": "claude.ai"}, "commands": [{"name": "mine"}]}}});
    assert!(claude().frame(Side::Agent, &mut account_and_lists));
    let mut list_and_account_key = json!({"type": "system", "subtype": "init",
        "agents": ["reviewer"], "email": "o@corp.example"});
    assert!(claude().frame(Side::Agent, &mut list_and_account_key));
    assert_eq!(list_and_account_key["email"], "recorder@example.invalid");

    let mut identity_and_commands = json!({"jsonrpc": "2.0", "id": 0, "result": {"_meta":
        {"agentId": "a1b2", "availableCommands": [{"name": "mine", "_meta": {"scope": "user"}}]}}});
    assert!(grok().frame(Side::Agent, &mut identity_and_commands));
    let mut identity_and_account_key = json!({"jsonrpc": "2.0", "id": 0, "result":
        {"_meta": {"hostname": "box-7"}, "subscription_tier": "heavy"}});
    assert!(grok().frame(Side::Agent, &mut identity_and_account_key));
    let user = json!([{"name": "mine", "_meta": {"scope": "user"}}]);
    let mut two_lists = json!({"jsonrpc": "2.0", "method": "session/update", "params":
        {"updates": [{"availableCommands": user}, {"availableCommands": user}]}});
    assert!(grok().frame(Side::Agent, &mut two_lists));
    assert_eq!(
        two_lists["params"]["updates"][1]["availableCommands"],
        json!([])
    );
}

#[test]
fn a_frame_stripping_leaves_as_it_was_is_not_reported_masked() {
    let claude_frames = [
        json!({"type": "rate_limit_event", "rate_limit_info": {"status": "allowed"}}),
        json!({"type": "system", "subtype": "init", "agents": []}),
        json!({"type": "result", "subscriptionType": "<account>"}),
        json!({"type": "control_response", "response": {"response": {"account":
            {"email": "recorder@example.invalid", "tokenSource": "<account>"}}}}),
    ];
    for mut frame in claude_frames {
        let before = frame.clone();
        assert!(!claude().frame(Side::Agent, &mut frame), "{before}");
        assert_eq!(frame, before);
    }
    let grok_frames = [
        json!({"jsonrpc": "2.0", "id": 0, "result": {"_meta":
            {"agentId": "00000000-0000-4000-8000-000000000000", "hostname": "<host>"}}}),
        json!({"jsonrpc": "2.0", "method": "session/update", "params": {"update":
            {"availableCommands": [{"name": "help", "_meta": {"scope": "builtin"}}]}}}),
    ];
    for mut frame in grok_frames {
        let before = frame.clone();
        assert!(!grok().frame(Side::Agent, &mut frame), "{before}");
        assert_eq!(frame, before);
    }
}

// --- Masking pinned down: boundaries, placeholders and whole masked texts ----------------------
//
// Mutants left alive, and why
//
// One mutant of `src/mask.rs` that `cargo mutants` generates no test can kill:
//
// - line 788, `>` to `>=` in `after_bearer` (`bytes.len() > 7`): it differs only for a value of
//   exactly 7 bytes, `Bearer ` with nothing after it. The original answers `None`; the mutant
//   answers `Some("")`. The only caller, `Scrubber::learn`, passes the answer to `learn_one`,
//   which drops any value of fewer than 8 characters, and the empty string is one. Nothing
//   observable differs, whatever the input.
//
// The other mutants of the file are caught by the tests below or by the tests that stood before
// them, or time out (a timeout counts as caught).

fn arguments(args: &[&str]) -> Vec<String> {
    args.iter().map(|arg| (*arg).to_owned()).collect()
}

fn token(value: &str) -> Value {
    json!({"type": "result", "token": value})
}

#[test]
fn an_id_flag_with_no_value_is_left_as_it_is() {
    let (argv, masked) = claude().argv(&arguments(&["claude", "--session-id=", "--resume", ""]));
    assert!(!masked);
    assert_eq!(argv, ["claude", "--session-id=", "--resume", ""]);
}

#[test]
fn an_argument_that_holds_a_secret_reports_the_masking() {
    let secret = "sk-ant-api03-AbCdEfGhIjKlMnOpQrStUvWxYz0123456789";
    let (argv, masked) = claude().argv(&arguments(&["claude", "--header", secret]));
    assert!(masked);
    assert_eq!(argv[2], "<masked:token>");
}

#[test]
fn an_argument_that_names_the_user_in_a_path_reports_the_masking() {
    let (argv, masked) = claude().argv(&arguments(&["claude", "--add-dir=/srv/alice/data"]));
    assert!(masked);
    assert_eq!(argv[1], "--add-dir=/srv/<masked:user>/data");
}

#[test]
fn a_longer_client_id_is_replaced_before_the_shorter_one_it_holds() {
    let mut masker = claude();
    let mut user = json!({"type": "user", "uuid": "abcdefgh", "session_id": "abcdefgh-and-more"});
    masker.frame(Side::Client, &mut user);
    let mut answer =
        json!({"type": "system", "subtype": "status", "note": "see abcdefgh-and-more"});
    masker.frame(Side::Agent, &mut answer);
    assert_eq!(answer["note"], "see <id:2>");
}

#[test]
fn client_ids_of_one_length_are_replaced_in_the_order_they_were_chosen() {
    let mut masker = claude();
    for id in ["abcdefgh", "bcdefghi"] {
        let mut request = json!({"type": "control_request", "request_id": id});
        masker.frame(Side::Client, &mut request);
    }
    // The two overlap in this text: the one chosen first takes its place.
    let mut answer = json!({"type": "system", "subtype": "status", "note": "x abcdefghi y"});
    masker.frame(Side::Agent, &mut answer);
    assert_eq!(answer["note"], "x <id:1>i y");
}

#[test]
fn a_document_that_holds_only_a_secret_is_reported_changed() {
    let mut document = json!({"note": "key sk-ant-api03-AbCdEfGhIjKlMnOpQrStUvWxYz0123456789"});
    assert!(mask::document(&places(), &mut document));
    assert_eq!(document["note"], "key <masked:token>");
}

#[test]
fn a_document_that_holds_only_a_folder_is_reported_changed_in_each_form_of_it() {
    for (written, replaced) in [
        ("/tmp/rec/project/a", "<workspace>/a"),
        ("%2Ftmp%2Frec%2Fproject%2Fa", "<workspace>%2Fa"),
        ("-tmp-rec-project/a", "<workspace>/a"),
    ] {
        let mut document = json!({"path": written});
        assert!(mask::document(&places(), &mut document), "{written}");
        assert_eq!(document["path"], replaced);
    }
}

#[test]
fn a_clean_document_is_not_reported_changed() {
    let original = json!({"note": "nothing to hide, 100% sure", "count": 3});
    let mut document = original.clone();
    assert!(!mask::document(&places(), &mut document));
    assert_eq!(document, original);
}

#[test]
fn a_clean_line_after_a_secret_was_learned_is_not_reported_masked() {
    let mut masker = claude();
    let mut frame = token("s3cr3t-value");
    assert!(masker.frame(Side::Agent, &mut frame));
    let (line, masked) = masker.line("nothing to hide here");
    assert!(!masked);
    assert_eq!(line, "nothing to hide here");
}

#[test]
fn the_user_is_masked_in_a_path_that_ends_with_it() {
    let (line, masked) = claude().line("cd /srv/alice");
    assert!(masked);
    assert_eq!(line, "cd /srv/<masked:user>");
}

#[test]
fn the_host_is_masked_in_a_url_and_before_a_slash() {
    let (url, masked) = claude().line("ssh://deskhost:22/x");
    assert!(masked);
    assert_eq!(url, "ssh://<masked:host>:22/x");
    let (before_slash, masked) = claude().line("deskhost/x");
    assert!(masked);
    assert_eq!(before_slash, "<masked:host>/x");
}

#[test]
fn the_names_stay_as_words_when_a_slash_is_elsewhere_in_the_text() {
    let text = "Alice wrote a/b and the deskhost team";
    let (line, masked) = claude().line(text);
    assert!(!masked, "{line}");
    assert_eq!(line, text);
}

#[test]
fn a_name_inside_a_longer_word_is_not_the_name() {
    let text = "/srv/alice2/data /srv/xalice/data deskhost2/y a@deskhostx";
    let (line, masked) = claude().line(text);
    assert!(!masked, "{line}");
    assert_eq!(line, text);
}

#[test]
fn a_secret_of_eight_characters_is_learned_and_one_of_seven_is_not() {
    let mut masker = claude();
    let mut frame = json!({"type": "result", "password": "pass1234", "token": "abcd123"});
    assert!(masker.frame(Side::Agent, &mut frame));
    let (line, masked) = masker.line("again pass1234 and abcd123");
    assert!(masked);
    assert_eq!(line, "again <masked:learned> and abcd123");
}

#[test]
fn a_longer_learned_value_is_masked_before_the_shorter_one_it_holds() {
    let mut masker = claude();
    for value in ["learnedsecret", "learnedsecret-extended"] {
        masker.frame(Side::Agent, &mut token(value));
    }
    let (line, _) = masker.line("oops learnedsecret-extended");
    assert_eq!(line, "oops <masked:learned>");
}

#[test]
fn learned_values_of_one_length_are_masked_in_the_order_they_were_learned() {
    let mut masker = claude();
    for value in ["abcdefgh", "bcdefghi"] {
        masker.frame(Side::Agent, &mut token(value));
    }
    // The two overlap in this text: the one learned first takes its place, and the other's last
    // character stays visible. Learned values are replaced one after the other, so two that
    // overlap are never both masked whole (a limit, in docs/debt.md).
    let (line, _) = masker.line("abcdefghi");
    assert_eq!(line, "<masked:learned>i");
}

#[test]
fn a_secret_key_whose_value_is_already_masked_is_left_alone() {
    let mut document = json!({"token": "<masked:token>"});
    assert!(!mask::document(&places(), &mut document));
    assert_eq!(document["token"], "<masked:token>");
}

#[test]
fn a_secret_that_only_resembles_a_masked_value_is_masked() {
    for value in ["p4ss-word>", "<masked:p4ss-word"] {
        let mut document = json!({"password": value});
        assert!(mask::document(&places(), &mut document), "{value}");
        assert_eq!(document["password"], "<masked:secret-key>");
    }
}

#[test]
fn a_token_after_a_url_encoded_equals_sign_is_masked() {
    let (line, masked) =
        claude().line("xyz%3Dsk-ant-api03-AbCdEfGhIjKlMnOpQrStUvWxYz0123456789 end");
    assert!(masked);
    assert_eq!(line, "xyz%3D<masked:token> end");
}

#[test]
fn a_slack_lookalike_that_is_too_short_stays() {
    let text = "xoxb-1234 and xoxp-999";
    let (line, masked) = claude().line(text);
    assert!(!masked, "{line}");
    assert_eq!(line, text);
}

#[test]
fn a_text_that_ends_in_an_escape_or_an_encoding_is_left_as_it_is() {
    for text in [
        "it ends in a newline\\n",
        "it ends in an equals sign %3D",
        "\\n",
        "%3D",
    ] {
        let (line, masked) = claude().line(text);
        assert!(!masked, "{line}");
        assert_eq!(line, text);
    }
}

// The shapes below are checked by what the text becomes, whole: a check that only looks for the
// secret's absence cannot tell a secret masked whole from one masked in part.

#[test]
fn bearer_aws_and_slack_tokens_are_masked_whole() {
    for (text, expected) in [
        (
            "auth Bearer abcdefgh.ijk/l+m~n= ok",
            "auth Bearer <masked:bearer> ok",
        ),
        ("KEY=AKIAIOSFODNN7EXAMPLE done", "KEY=<masked:token> done"),
        (
            "KEY=xoxb-1234567890-abcdefghij done",
            "KEY=<masked:token> done",
        ),
    ] {
        let (line, masked) = claude().line(text);
        assert!(masked, "{text}");
        assert_eq!(line, expected);
    }
}

#[test]
fn a_json_web_token_is_masked_whole_with_or_without_its_signature() {
    let header_and_payload = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0";
    let signed =
        format!("KEY={header_and_payload}.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U done");
    assert_eq!(
        claude().line(&signed),
        ("KEY=<masked:token> done".to_owned(), true)
    );
    let unsigned = format!("jwt {header_and_payload} y");
    assert_eq!(
        claude().line(&unsigned),
        ("jwt <masked:token> y".to_owned(), true)
    );
}

#[test]
fn a_json_web_token_whose_parts_are_the_shortest_allowed_is_masked() {
    let (line, masked) = claude().line("a eyJhbGciOi.eyJzdWIiOi.abc b");
    assert!(masked);
    assert_eq!(line, "a <masked:token> b");
}

#[test]
fn what_is_too_short_to_be_a_json_web_token_stays() {
    // Each stands after a prefix: a length measured from the start of the text would pass them.
    for text in [
        "a long prefix eyJhbGciO.eyJzdWIiOiIxMjM0NTY3ODkwIn0.abc",
        "a long prefix eyJhbGciOiJIUzI1NiJ9.eyJzdWIiO.abc",
        "a long prefix eyJhbGciOiJIUzI1NiJ9.notapayload12345 x",
    ] {
        let (line, masked) = claude().line(text);
        assert!(!masked, "{line}");
        assert_eq!(line, text);
    }
}

#[test]
fn basic_credentials_are_masked_after_their_scheme() {
    let (line, masked) = claude().line("sent Basic dXNlcjpwYXNzd29yZA== ok");
    assert!(masked);
    assert_eq!(line, "sent Basic <masked:token> ok");
}

#[test]
fn a_urls_password_is_masked_and_its_user_stays() {
    let (line, masked) = claude().line("https://user:hunter2pw@example.org/x");
    assert!(masked);
    assert_eq!(line, "https://user:<masked:token>@example.org/x");
}

#[test]
fn a_url_with_no_password_stays() {
    for text in [
        "https://user:@example.org/x",
        "see https://example.org/docs and user:note@example.org",
        "see https://example.org and user:note@example.org",
    ] {
        let (line, masked) = claude().line(text);
        assert!(!masked, "{line}");
        assert_eq!(line, text);
    }
}

#[test]
fn a_secret_key_with_no_value_in_text_stays() {
    for text in [
        "{\"token\":\"\"}",
        "export TOKEN=",
        "password=;x",
        "token=<masked:token>",
    ] {
        let (line, masked) = claude().line(text);
        assert!(!masked, "{line}");
        assert_eq!(line, text);
    }
}

#[test]
fn a_secret_key_in_text_takes_its_value_up_to_the_next_space() {
    let (line, masked) = claude().line("password=hunter2xyz and more");
    assert!(masked);
    assert_eq!(line, "password=<masked:secret-key> and more");
}

#[test]
fn an_authorization_value_that_ends_at_a_comma_does_not_take_what_follows() {
    let (line, masked) = claude().line("Authorization: abcdef123,x");
    assert!(masked);
    assert_eq!(line, "Authorization: <masked:secret-key>,x");
}

#[test]
fn a_secret_key_written_as_json_inside_a_string_is_masked_whatever_its_value() {
    let (line, masked) = claude().line(r#"{\"api_key\":\"plainvalue123\"}"#);
    assert!(masked);
    assert_eq!(line, r#"{\"api_key\":\"<masked:secret-key>\"}"#);
}

#[test]
fn a_pem_private_key_is_masked_from_its_first_line_to_its_last() {
    let key = "-----BEGIN RSA PRIVATE KEY-----\nMIIEow\n-----END RSA PRIVATE KEY-----";
    let (line, masked) = claude().line(&format!("before {key} after"));
    assert!(masked);
    assert_eq!(line, "before <masked:private-key> after");
}

#[test]
fn a_token_shape_inside_a_longer_word_is_not_a_token_but_one_after_an_escape_is() {
    let glued = "tsk-AbCdEfGhIjKlMnOpQrStUvWxYz0123456789";
    let (line, masked) = claude().line(glued);
    assert!(!masked, "{line}");
    assert_eq!(line, glued);
    // The same letters after a `\t` written in text: the tab ends the word before them.
    let (line, masked) = claude().line(&format!("a\\{glued}"));
    assert!(masked);
    assert_eq!(line, "a\\t<masked:token>");
}

#[test]
fn a_scheme_with_no_space_after_it_takes_no_value() {
    for text in ["Bearerabcdefghij1234", "BasicdXNlcjpwYXNzd29yZA=="] {
        let (line, masked) = claude().line(text);
        assert!(!masked, "{line}");
        assert_eq!(line, text);
    }
}

#[test]
fn a_pem_key_whose_end_line_cannot_be_found_is_masked_to_the_end() {
    // The dashes that close the begin line are not the dashes that open an end line.
    let (line, masked) = claude().line("x -----BEGIN PRIVATE KEY-----END PRIVATE KEY----- tail");
    assert!(masked);
    assert_eq!(line, "x <masked:private-key>");
}
