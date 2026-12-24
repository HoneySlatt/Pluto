//! What several test files share.

/// A masked recording of an agent that speaks ACP, over two processes: an approved tool call, then
/// the session loaded again. The harness drives Claude alone, so no recording in the crate's
/// folders holds this protocol; its format, masks, scan and replay are checked on this one. Written
/// by hand after Grok's frames.
pub const ACP: &str = r#"{"format":"pluto-agent-recording","version":1,"agent":"grok","protocol":"acp-json-rpc","recorded_on":"2026-11-11","scenario":"resume","meta":{"sdk":"synthetic: hand-written"}}
{"kind":"spawn","process":0,"t_ms":0,"argv":["grok","--permission-mode","default","agent","stdio"]}
{"kind":"frame","process":0,"t_ms":0,"from":"client","json":{"jsonrpc":"2.0","method":"initialize","params":{"protocolVersion":2,"clientInfo":{"name":"t3-code","version":"0.0.0"}},"id":"<id:1>"}}
{"kind":"frame","process":0,"t_ms":120,"from":"agent","json":{"jsonrpc":"2.0","id":"<id:1>","result":{"protocolVersion":1,"agentCapabilities":{"loadSession":true},"authMethods":[{"id":"cached_token","name":"cached_token","description":"Cached token from <home>/.grok/auth.json"}],"_meta":{"currentWorkingDirectory":"<workspace>","agentVersion":"1.0.44","agentId":"00000000-0000-4000-8000-000000000000","agentInstanceId":"00000000-0000-4000-8000-000000000000","hostname":"<host>"}}},"masked":true}
{"kind":"frame","process":0,"t_ms":132,"from":"client","json":{"jsonrpc":"2.0","method":"session/new","params":{"cwd":"<workspace>","mcpServers":[]},"id":"<id:2>"}}
{"kind":"frame","process":0,"t_ms":182,"from":"agent","json":{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"019a6f1e-3c2b-7d4e-8f50-6a7b8c9d0e1f","update":{"sessionUpdate":"available_commands_update","availableCommands":[{"name":"compact","description":"Compress conversation history to save context window"}]}}}}
{"kind":"frame","process":0,"t_ms":217,"from":"agent","json":{"jsonrpc":"2.0","id":"<id:2>","result":{"sessionId":"019a6f1e-3c2b-7d4e-8f50-6a7b8c9d0e1f"}}}
{"kind":"frame","process":0,"t_ms":219,"from":"client","json":{"jsonrpc":"2.0","method":"session/prompt","params":{"sessionId":"019a6f1e-3c2b-7d4e-8f50-6a7b8c9d0e1f","prompt":[{"type":"text","text":"Create a file named hello.txt containing exactly: hi"},{"type":"text","text":"A second part."}]},"id":"<id:3>"}}
{"kind":"frame","process":0,"t_ms":729,"from":"agent","json":{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"019a6f1e-3c2b-7d4e-8f50-6a7b8c9d0e1f","update":{"sessionUpdate":"tool_call","toolCallId":"call-1","title":"write","rawInput":{"file_path":"<workspace>/hello.txt","content":"hi"}}}}}
{"kind":"frame","process":0,"t_ms":738,"from":"agent","json":{"jsonrpc":"2.0","id":0,"method":"session/request_permission","params":{"sessionId":"019a6f1e-3c2b-7d4e-8f50-6a7b8c9d0e1f","toolCall":{"toolCallId":"call-1","kind":"edit","title":"Write `<workspace>/hello.txt`"},"options":[{"optionId":"allow-once","name":"Allow once","kind":"allow_once"}]}}}
{"kind":"action","name":"approve","detail":{"decision":"accept"}}
{"kind":"frame","process":0,"t_ms":778,"from":"client","json":{"jsonrpc":"2.0","id":0,"result":{"outcome":{"outcome":"selected","optionId":"allow-once"}}}}
{"kind":"frame","process":0,"t_ms":849,"from":"agent","json":{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"019a6f1e-3c2b-7d4e-8f50-6a7b8c9d0e1f","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Created hello.tx"}}}}}
{"kind":"frame","process":0,"t_ms":909,"from":"agent","json":{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"019a6f1e-3c2b-7d4e-8f50-6a7b8c9d0e1f","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"t containing hi."}}}}}
{"kind":"frame","process":0,"t_ms":920,"from":"agent","json":{"jsonrpc":"2.0","id":"<id:3>","result":{"stopReason":"end_turn"}}}
{"kind":"frame","process":0,"t_ms":1120,"from":"client","json":{"jsonrpc":"2.0","method":"session/close","params":{"sessionId":"019a6f1e-3c2b-7d4e-8f50-6a7b8c9d0e1f"},"id":"<id:4>"}}
{"kind":"frame","process":0,"t_ms":1140,"from":"agent","json":{"jsonrpc":"2.0","id":"<id:4>","result":{}}}
{"kind":"action","name":"resume","detail":{"session":2}}
{"kind":"spawn","process":1,"t_ms":0,"argv":["grok","--permission-mode","default","agent","stdio"]}
{"kind":"frame","process":1,"t_ms":0,"from":"client","json":{"jsonrpc":"2.0","method":"initialize","params":{"protocolVersion":2,"clientInfo":{"name":"t3-code","version":"0.0.0"}},"id":"<id:1>"}}
{"kind":"frame","process":1,"t_ms":120,"from":"agent","json":{"jsonrpc":"2.0","id":"<id:1>","result":{"protocolVersion":1,"agentCapabilities":{"loadSession":true}}}}
{"kind":"frame","process":1,"t_ms":132,"from":"client","json":{"jsonrpc":"2.0","method":"session/load","params":{"sessionId":"019a6f1e-3c2b-7d4e-8f50-6a7b8c9d0e1f","cwd":"<workspace>","mcpServers":[]},"id":"<id:2>"}}
{"kind":"frame","process":1,"t_ms":217,"from":"agent","json":{"jsonrpc":"2.0","id":"<id:2>","result":{}}}
{"kind":"frame","process":1,"t_ms":219,"from":"client","json":{"jsonrpc":"2.0","method":"session/prompt","params":{"sessionId":"019a6f1e-3c2b-7d4e-8f50-6a7b8c9d0e1f","prompt":[{"type":"text","text":"Which file did you create?"}]},"id":"<id:3>"}}
{"kind":"frame","process":1,"t_ms":289,"from":"agent","json":{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"019a6f1e-3c2b-7d4e-8f50-6a7b8c9d0e1f","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"hello.txt"}}}}}
{"kind":"frame","process":1,"t_ms":360,"from":"agent","json":{"jsonrpc":"2.0","id":"<id:3>","result":{"stopReason":"end_turn"}}}
{"kind":"stdin_closed","process":1,"t_ms":560}
{"kind":"exit","process":1,"t_ms":561,"signal":15}
"#;
