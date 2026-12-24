#!/usr/bin/env node
// Stands for Claude's CLI on the disposable server of fixture-server.sh: speaks its stream-json
// protocol and calls no model, so a turn can be watched without an account.
//
// A word of the prompt chooses what it does:
//   approve   asks to run a command that hides a character, then says it ran
//   ask       asks two questions, five seconds later, and repeats the answers
//   edit      adds a line to notes.md in the thread's folder
//   slow      works in small steps for ten minutes
//   stubborn  the same, and ignores a request to stop
// Any other prompt is repeated.
//
// FIXTURE_AGENT_LOG names a file that receives every line the server sends.
import { randomUUID } from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { createInterface } from "node:readline";

const VERSION = "2.1.276";
const args = process.argv.slice(2);
if (args.includes("--version") || args.includes("-v")) {
  console.log(`${VERSION} (Claude Code)`);
  process.exit(0);
}
if (args[0] === "auth") {
  console.log(JSON.stringify({ loggedIn: true, email: "tester@example.invalid" }));
  process.exit(0);
}
// A prompt given as plain text, for a thread's title: no title, the server keeps its own.
if (!flag("--input-format")) process.exit(1);

const session = flag("--session-id") ?? flag("--resume") ?? randomUUID();
const model = flag("--model") ?? "claude-haiku-5-5";
const cwd = process.cwd();
rememberSession();

const usage = {
  input_tokens: 3,
  cache_creation_input_tokens: 0,
  cache_read_input_tokens: 9455,
  output_tokens: 12,
  service_tier: "standard",
};
/** The requests sent to the server, each with what resolves its answer. */
const answers = new Map();
let stopped = false;
let stubborn = false;
let started = false;

function flag(name) {
  const joined = args.find((arg) => arg.startsWith(`${name}=`));
  if (joined) return joined.slice(name.length + 1);
  const index = args.indexOf(name);
  return index < 0 ? undefined : args[index + 1];
}

/** The server resumes a session only when its file exists. */
function rememberSession() {
  const home = process.env.CLAUDE_CONFIG_DIR ?? path.join(process.env.HOME, ".claude");
  const folder = path.join(home, "projects", "fixture");
  fs.mkdirSync(folder, { recursive: true });
  const line = { type: "user", message: { role: "user", content: "x" }, sessionId: session };
  fs.appendFileSync(path.join(folder, `${session}.jsonl`), `${JSON.stringify(line)}\n`);
}

const send = (frame) => process.stdout.write(`${JSON.stringify(frame)}\n`);
const say = (frame) =>
  send({ ...frame, session_id: session, parent_tool_use_id: null, uuid: randomUUID() });
const wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

/** One message of the agent, streamed as the CLI streams it. */
async function message(block, stopReason, deltas) {
  const base = {
    model,
    id: `msg_${randomUUID()}`,
    type: "message",
    role: "assistant",
    stop_sequence: null,
    usage,
  };
  const event = (event) => say({ type: "stream_event", event });
  event({ type: "message_start", message: { ...base, content: [], stop_reason: null } });
  const empty = block.type === "text" ? { type: "text", text: "" } : { ...block, input: {} };
  event({ type: "content_block_start", index: 0, content_block: empty });
  for (const delta of deltas) {
    if (stopped) break;
    event({ type: "content_block_delta", index: 0, delta });
    await wait(30);
  }
  event({ type: "content_block_stop", index: 0 });
  say({ type: "assistant", message: { ...base, content: [block], stop_reason: null } });
  event({
    type: "message_delta",
    delta: { stop_reason: stopReason, stop_sequence: null },
    usage: { output_tokens: 12 },
  });
  event({ type: "message_stop" });
}

function text(words) {
  const deltas = words.match(/.{1,12}/gs).map((part) => ({ type: "text_delta", text: part }));
  return message({ type: "text", text: words }, "end_turn", deltas);
}

/** A tool's call, approved first when `ask`; `run` gives its output. */
async function tool(name, input, run, { ask }) {
  const id = `toolu_${randomUUID().replaceAll("-", "")}`;
  await message({ type: "tool_use", id, name, input }, "tool_use", [
    { type: "input_json_delta", partial_json: JSON.stringify(input) },
  ]);
  let response = { behavior: "allow", updatedInput: input };
  if (ask) {
    const requestId = randomUUID();
    const answer = new Promise((resolve) => answers.set(requestId, resolve));
    send({
      type: "control_request",
      request_id: requestId,
      request: {
        subtype: "can_use_tool",
        tool_name: name,
        input,
        permission_suggestions: [],
        tool_use_id: id,
        decision_reason: input.description,
      },
    });
    response = await answer;
    answers.delete(requestId);
  }
  const allowed = response.behavior === "allow";
  const output = allowed
    ? run(response.updatedInput ?? input)
    : (response.message ?? "refused");
  const result = { tool_use_id: id, type: "tool_result", content: output, is_error: !allowed };
  say({ type: "user", message: { role: "user", content: [result] } });
  return response;
}

async function approve() {
  const input = {
    command: "rm -rf /srv/\u200bbuild && make install",
    description: "Clean the old build before installing",
  };
  const { behavior } = await tool("Bash", input, () => "done", { ask: true });
  await text(behavior === "allow" ? "The build was cleaned and installed." : "I left it as it was.");
}

async function ask() {
  await wait(5000);
  const option = (label, description) => ({ label, description });
  const questions = [
    {
      question: "Which colour do you prefer?",
      header: "Colour",
      multiSelect: false,
      options: [option("red", "The colour red"), option("blue", "The colour blue")],
    },
    {
      question: "Which parts change?",
      header: "Parts",
      multiSelect: true,
      options: [
        option("server", "The server"),
        option("client", "The client"),
        option("docs", "The documents"),
      ],
    },
  ];
  const response = await tool("AskUserQuestion", { questions }, () => "answered", { ask: true });
  await text(`You answered: ${JSON.stringify(response.updatedInput?.answers ?? {})}`);
}

async function edit() {
  const file = path.join(cwd, "notes.md");
  // Never the same text twice: a turn that changes nothing has no changed files to show.
  const before = fs.existsSync(file) ? fs.readFileSync(file, "utf8") : "# Notes\n\n";
  const input = { file_path: file, content: `${before}Written by the fixture, ${randomUUID()}.\n` };
  const write = ({ file_path, content }) => {
    fs.writeFileSync(file_path, content);
    return `File created successfully at: ${file_path}`;
  };
  await tool("Write", input, write, { ask: false });
  await text("I wrote `notes.md`.");
}

async function work() {
  for (let step = 1; step < 400 && !stopped; step++) {
    await text(`Step ${step} of a long piece of work.`);
    await wait(1500);
  }
}

async function turn(prompt) {
  stopped = false;
  stubborn = /stubborn/i.test(prompt);
  if (!started) {
    started = true;
    say({
      type: "system",
      subtype: "init",
      cwd,
      tools: ["Bash", "Write", "AskUserQuestion"],
      mcp_servers: [],
      model,
      permissionMode: "default",
      slash_commands: [],
      apiKeySource: "none",
      claude_code_version: VERSION,
      output_style: "default",
      agents: [],
      skills: [],
      plugins: [],
      fast_mode_state: "off",
    });
  }
  if (/approve/i.test(prompt)) await approve();
  else if (/ask/i.test(prompt)) await ask();
  else if (/edit/i.test(prompt)) await edit();
  else if (/slow|stubborn/i.test(prompt)) await work();
  else await text(`**Understood.** You said: ${prompt.slice(0, 200)}`);
  say({
    type: "result",
    subtype: stopped ? "error_during_execution" : "success",
    is_error: false,
    duration_ms: 1000,
    duration_api_ms: 900,
    num_turns: 1,
    total_cost_usd: 0,
    usage,
    permission_denials: [],
    result: "",
    stop_reason: "end_turn",
  });
}

/** What the server asks of the CLI itself: its answer, by the request's subtype. */
function controlAnswer(request) {
  switch (request.subtype) {
    case "initialize":
      return {
        commands: [],
        agents: [],
        output_style: "default",
        available_output_styles: ["default"],
        models: [
          { value: "default", displayName: "Default", description: "The recommended model" },
          { value: "haiku", displayName: "Haiku", description: "Haiku 5.5" },
        ],
        account: { email: "tester@example.invalid", subscriptionType: "max" },
      };
    case "mcp_set_servers":
      return { added: Object.keys(request.servers ?? {}), removed: [], errors: {} };
    case "mcp_status":
      return { mcpServers: [] };
    default:
      return {};
  }
}

let turns = Promise.resolve();
createInterface({ input: process.stdin })
  .on("line", (line) => {
    if (!line.trim()) return;
    const log = process.env.FIXTURE_AGENT_LOG;
    if (log) fs.appendFileSync(log, `${line}\n`);
    const frame = JSON.parse(line);
    if (frame.type === "control_response") {
      answers.get(frame.response.request_id)?.(frame.response.response);
    } else if (frame.type === "control_request") {
      if (frame.request.subtype === "interrupt") {
        if (stubborn) return;
        stopped = true;
        for (const answer of answers.values()) answer({ behavior: "deny", message: "interrupted" });
      }
      const response = controlAnswer(frame.request);
      send({
        type: "control_response",
        response: { subtype: "success", request_id: frame.request_id, response },
      });
    } else if (frame.type === "user") {
      const { content } = frame.message;
      const prompt =
        typeof content === "string"
          ? content
          : content
              .filter((block) => block.type === "text")
              .map((block) => block.text)
              .join("\n");
      turns = turns
        .then(() => turn(prompt))
        .catch((error) => {
          console.error(error);
          process.exit(1);
        });
    }
  })
  .on("close", () => process.exit(0));
