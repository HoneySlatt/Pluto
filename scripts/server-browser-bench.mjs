// Measures the browser that the server runs (its tabs streamed as pictures): frames a second while
// scrolling and on an animated page, the time from a click to its frame, and the memory of its
// processes. It plays the desktop client: it opens a tab, takes the panel's size, answers each frame.
//
// usage: node scripts/server-browser-bench.mjs <server-url> <bearer-file> [--panel=1000x1300]
//   [--scale=1.5] [--cap=<width>x<height>] [--seconds=6] [--clicks=30]
//   [--pid=<the server's process>]
// The panel is in points; --cap is the largest frame asked for (by default the client's).
// Use a disposable server, on a quiet machine: the load is printed with the figures.
import fs from "node:fs";
import http from "node:http";
import { setTimeout as sleep } from "node:timers/promises";

const [serverUrl, bearerFile, ...flags] = process.argv.slice(2);
const flag = (name, fallback) =>
  flags.find((f) => f.startsWith(`--${name}=`))?.slice(name.length + 3) ?? fallback;
const pair = (text) => text.split("x").map(Number);
if (!serverUrl || !bearerFile) {
  console.error("usage: node scripts/server-browser-bench.mjs <server-url> <bearer-file> [flags]");
  process.exit(1);
}
const [width, height] = pair(flag("panel", "1000x1300"));
const scale = Number(flag("scale", "1.5"));
const cap = pair(flag("cap", `${2 * Math.round(width * scale)}x${2 * Math.round(height * scale)}`));
const seconds = Number(flag("seconds", "6"));
const clicks = Number(flag("clicks", "30"));
const serverPid = flag("pid");
const authorization = `Bearer ${fs.readFileSync(bearerFile, "utf8").trim()}`;

// Text, cards with shadows and gradients, a picture drawn once: an ordinary long page.
const article = Array.from({ length: 220 }, (_, i) => `
  <section><h2>Part ${i}</h2><p>${"The quick brown fox jumps over the lazy dog. ".repeat(9)}</p>
  <div class="row">${[1, 2, 3].map((n) => `<div class="card" style="--h:${(i * 47 + n * 60) % 360}">
  <b>Card ${n}</b><p>Some words on a coloured ground.</p></div>`).join("")}</div></section>`).join("");
const PAGES = {
  "/scroll": `<!doctype html><title>scroll</title><style>body{font:16px/1.6 sans-serif;margin:0 40px}
    .row{display:flex;gap:16px}.card{flex:1;padding:16px;border-radius:12px;
    background:linear-gradient(135deg,hsl(var(--h) 80% 70%),hsl(var(--h) 80% 45%));
    box-shadow:0 6px 24px #0004}</style>${article}`,
  "/click": `<!doctype html><title>click</title><style>body{margin:0;font:16px sans-serif}
    div{height:100vh;background:#fff}div.on{background:#246}</style><div></div>
    <script>const d=document.querySelector("div");onmousedown=()=>d.classList.toggle("on")</script>`,
  "/animated": `<!doctype html><title>animated</title><style>body{margin:0;background:#123}
    i{position:absolute;width:160px;height:160px;border-radius:50%;background:#fc3;
    animation:go 2s infinite alternate ease-in-out}@keyframes go{to{transform:translate(70vw,70vh)
    rotate(1turn)}}</style>${Array.from({ length: 12 }, (_, i) =>
      `<i style="animation-delay:-${i * 0.3}s;left:${i * 2}%"></i>`).join("")}`,
};
const site = http.createServer((request, response) => {
  response.setHeader("content-type", "text/html; charset=utf-8");
  response.end(PAGES[request.url] ?? "");
});
await new Promise((resolve) => site.listen(0, "127.0.0.1", resolve));
const page = (path) => `http://127.0.0.1:${site.address().port}${path}`;

const socketTo = async (url) => {
  const socket = new WebSocket(url.replace(/^http/, "ws"), { headers: { authorization} });
  socket.binaryType = "arraybuffer";
  await new Promise((resolve, reject) => {
    socket.onopen = resolve;
    socket.onerror = (event) => reject(new Error(`${url}: ${event.message ?? "refused"}`));
  });
  return socket;
};

const rpc = await socketTo(`${serverUrl}/ws?orchestrationProtocol=2`);
let requests = 0;
const answers = new Map();
rpc.onmessage = ({ data }) => {
  for (const message of [JSON.parse(data)].flat()) {
    if (message._tag !== "Exit") continue;
    const { resolve, reject } = answers.get(message.requestId) ?? {};
    if (message.exit._tag === "Success") resolve?.(message.exit.value);
    else reject?.(new Error(JSON.stringify(message.exit.cause)));
  }
};
const ask = (tag, payload) =>
  new Promise((resolve, reject) => {
    const id = String(++requests);
    answers.set(id, { resolve, reject });
    rpc.send(JSON.stringify({ _tag: "Request", id, tag, payload, headers: [] }));
  });

/** The size a JPEG says it has. */
const sizeOf = (bytes) => {
  for (let at = 2; at < bytes.length; at += 2 + ((bytes[at + 2] << 8) | bytes[at + 3])) {
    if (bytes[at + 1] >= 0xc0 && bytes[at + 1] <= 0xc2) {
      return `${(bytes[at + 7] << 8) | bytes[at + 8]}x${(bytes[at + 5] << 8) | bytes[at + 6]}`;
    }
  }
  return "?";
};

const threadId = "bench";
const { tabId } = await ask("preview.open", { threadId, url: page("/scroll"), runtime: "server" });
const query = new URLSearchParams({ threadId, tabId, maxWidth: cap[0], maxHeight: cap[1] });
const stream = await socketTo(`${serverUrl}/api/preview-stream/ws?${query}`);
let frames = [];
let next = () => {};
stream.onmessage = ({ data }) => {
  if (typeof data === "string") return;
  stream.send('{"type":"ack"}');
  if (data.byteLength === 0) return;
  const frame = { at: performance.now(), bytes: new Uint8Array(data) };
  frames.push(frame);
  next(frame);
};
const send = (message) => stream.send(JSON.stringify(message));
const go = async (path) => {
  send({ type: "navigate", url: page(path) });
  await sleep(2500);
};
await sleep(1500);
send({ type: "takeControl" });
send({ type: "resize", width, height });
await sleep(1500);

const quantile = (values, q) =>
  values.toSorted((a, b) => a - b)[Math.min(values.length - 1, Math.floor(values.length * q))];
const described = (name, seen, from) => {
  const gaps = seen.slice(1).map((frame, i) => frame.at - seen[i].at);
  const sizes = Map.groupBy(seen, (frame) => sizeOf(frame.bytes));
  const kilobytes = seen.reduce((sum, frame) => sum + frame.bytes.length, 0) / seen.length / 1000;
  const shown = [...sizes].map(([size, of]) => `${size} (${of.length})`).join(", ");
  console.log(`${name}: ${((1000 * seen.length) / (performance.now() - from)).toFixed(1)} frames/s, ` +
    `gap p95 ${quantile(gaps, 0.95)?.toFixed(0)} ms, ${kilobytes.toFixed(0)} KB each, ${shown}`);
};

const load = () => {
  const busy = fs.readdirSync("/sys/class/drm")
    .map((name) => `/sys/class/drm/${name}/device/gpu_busy_percent`)
    .filter((file) => /card\d+\/device/.test(file) && fs.existsSync(file))
    .map((file) => fs.readFileSync(file, "utf8").trim());
  return `load ${fs.readFileSync("/proc/loadavg", "utf8").split(" ")[0]}, GPUs busy ${busy.join(" and ") || "?"} %`;
};
/** The proportional memory of the server's browsers, and of the server itself. */
const memory = () => {
  const parents = new Map();
  for (const pid of fs.readdirSync("/proc").filter((name) => /^\d+$/.test(name))) {
    try {
      parents.set(pid, fs.readFileSync(`/proc/${pid}/stat`, "utf8").split(") ").pop().split(" ")[1]);
    } catch {}
  }
  const under = (pid) => pid === serverPid || (parents.has(pid) && under(parents.get(pid)));
  let own = 0;
  let browser = 0;
  for (const pid of parents.keys()) {
    if (!under(pid)) continue;
    try {
      const pss = Number(/^Pss:\s+(\d+)/m.exec(fs.readFileSync(`/proc/${pid}/smaps_rollup`, "utf8"))?.[1] ?? 0);
      if (pid === serverPid) own += pss;
      else browser += pss;
    } catch {}
  }
  return `the server ${(own / 1024).toFixed(0)} MB, its browser ${(browser / 1024).toFixed(0)} MB (PSS)`;
};

console.log(`panel ${width}x${height} points at ${scale}: ${width * scale}x${height * scale} pixels, ` +
  `frames of at most ${cap.join("x")}; ${load()}`);
if (serverPid) console.log(`memory, a tab open: ${memory()}`);
await go("/scroll");
frames = [];
let from = performance.now();
for (let i = 0; performance.now() - from < 1000 * seconds; i += 1) {
  send({ type: "wheel", x: 300, y: 300, deltaX: 0, deltaY: i % 700 < 350 ? 40 : -40, modifiers: 0 });
  await sleep(16);
}
described("scrolling", frames, from);

await go("/click");
const delays = [];
for (let i = 0; i < clicks; i += 1) {
  const button = { type: "mouse", x: 200, y: 200, button: "left", clickCount: 1, modifiers: 0 };
  const seen = new Promise((resolve) => (next = resolve));
  const at = performance.now();
  send({ ...button, action: "down", buttons: 1 });
  send({ ...button, action: "up", buttons: 0 });
  const frame = await Promise.race([seen, sleep(2000)]);
  next = () => {};
  delays.push(frame ? frame.at - at : 2000);
  await sleep(500 + 40 * (i % 7));
}
console.log(`click to its frame: median ${quantile(delays, 0.5).toFixed(0)} ms, ` +
  `p95 ${quantile(delays, 0.95).toFixed(0)} ms, ${sizeOf(frames.at(-1).bytes)}`);

await go("/animated");
frames = [];
from = performance.now();
await sleep(1000 * seconds);
described("animated page", frames, from);
if (serverPid) console.log(`memory, after: ${memory()}`);
console.log(load());
await ask("preview.close", { threadId, tabId });
process.exit(0);
