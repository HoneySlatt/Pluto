// What the four directions share: state, keys, drawing, and the parts whose content is the same
// everywhere (a request, an answer, a diff, the palette). Each direction gives its own window and look.
(() => {
  const D = window.DATA, ICONS = window.ICONS, LOGO = window.LOGO;
  const esc = (t) => String(t ?? "").replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
  const ic = (n, cls = "") => `<svg class="ic ${cls}" viewBox="${ICONS[n]?.[0] || "0 0 24 24"}" aria-hidden="true">${ICONS[n]?.[1] || ""}</svg>`;
  const mark = (agent) => `<span class="mark" title="${D.AGENTS[agent][0]}, ${D.AGENTS[agent][1]}">${ic(D.AGENTS[agent][2], "brand")}</span>`;
  const logo = (cls = "") => `<img class="logo ${cls}" src="${LOGO}" alt="Pluto" draggable="false">`;

  // The project's own logo, in the directions that show it.
  // Without one: two letters on a colour, both drawn from its name, as in today's client.
  const mono = (name) => { const w = name.match(/[\p{L}\p{N}]+/gu) || ["PR"], a = w[0], b = [...a].slice(1).find((c) => /\p{N}/u.test(c)) || (w.length > 1 ? w.at(-1)[0] : a.at(-1)); let h = 0; for (const c of name.toLowerCase()) h = (h * 31 + c.codePointAt(0)) % 18; return `<span class="pic mono" style="--h:${h * 20}">${esc((a[0] + b).toUpperCase())}</span>`; };
  const pic = (id) => window.PICS?.[id] || (window.LOGOS && id !== "pluto" && !LOGOS[id] ? mono((D.PROJECTS[id] || window.FAR?.project(id) || ["?"])[0]) : window.LOGOS ? `<img class="pic pic-${id}" src="${id === "pluto" ? LOGO : LOGOS[id]}" alt="" draggable="false">` : "");

  // A state is a shape first, a colour second. Nothing turns: what works is a ring three quarters drawn.
  const STATE = { waits: "Waits for you", works: "Works", failed: "Failed", unread: "Finished, not read", rest: "At rest" };
  const glyph = (s) => `<span class="g g-${s}" role="img" aria-label="${STATE[s]}"><svg viewBox="0 0 16 16">${{
    waits: '<circle cx="8" cy="8" r="7" class="f"/><path d="M8 4.2v4.4" class="k"/><circle cx="8" cy="11.4" r="1.05" class="kd"/>',
    works: '<circle cx="8" cy="8" r="5.6" class="o"/><path d="M8 2.4a5.6 5.6 0 1 1-5.6 5.6" class="a"/>',
    failed: '<path d="M4.4 4.4l7.2 7.2M11.6 4.4l-7.2 7.2" class="a"/>',
    unread: '<circle cx="8" cy="8" r="4" class="f"/>',
    rest: '<circle cx="8" cy="8" r="2" class="f"/>',
  }[s]}</svg></span>`;

  // --- Time: only what is on screen, and works, asks for a change, once a second ---------------------
  const span = (s) => (s < 60 ? `${s} s` : s < 3600 ? `${Math.floor(s / 60)} min` : s < 86400 ? `${Math.floor(s / 3600)} h` : `${Math.floor(s / 86400)} d`);
  const long = (s) => (s < 60 ? `${s} s` : s < 3600 ? `${Math.floor(s / 60)} min ${String(s % 60).padStart(2, "0")} s` : `${Math.floor(s / 3600)} h ${String(Math.floor((s % 3600) / 60)).padStart(2, "0")}`);
  const secs = (at) => Math.max(0, Math.floor((Date.now() - at) / 1000));
  const since = (at, live) => `<time data-at="${at}"${live ? " data-live" : ""}>${live ? long(secs(at)) : span(secs(at))}</time>`;
  setInterval(() => { if (!document.hidden) for (const t of document.querySelectorAll("time[data-at]")) { const v = t.hasAttribute("data-live") ? long(secs(+t.dataset.at)) : span(secs(+t.dataset.at)); if (t.textContent !== v) t.textContent = v; } }, 1000);

  // --- State ------------------------------------------------------------------------------------------
  const S = { place: "code", open: "t1", chat: "c1", side: "", over: "", theme: "", waits: D.WAITS.map((w) => w.id), said: {}, notes: {}, draft: {}, pick: {}, wide: {}, q: "", at: 0, model: "claude", access: "Full access", closed: {} };
  const KEEP = ["win", "find", "place", "open", "chat", "side", "theme", "mini", "full", "slim", "tab", "me", "art", "dir", "ver", "studio", "task", "w", "beside", "bside", "cp", "state", "over", "kid", "git", "flow", "dsel"];
  const read = () => { const p = new URLSearchParams(location.hash.slice(1)); for (const k of KEEP) if (p.has(k)) S[k] = p.get(k); };
  const write = () => { const p = new URLSearchParams(); for (const k of KEEP) if (S[k] && k !== "over") p.set(k, S[k]); history.replaceState(null, "", "#" + p); };
  const thread = (id) => D.T.find((t) => t.id === id);
  const waits = () => S.waits.map((id) => D.WAITS.find((w) => w.id === id));
  const waitOf = (tid) => waits().find((w) => w.thread === tid);
  // Who waits comes most pressing first, as in the list of requests; the rest, newest first.
  const by = (state) => { const l = D.T.filter((t) => t.state === state), o = S.waits.map((id) => D.WAITS.find((w) => w.id === id).thread); return state === "waits" ? l.sort((a, b) => o.indexOf(a.id) - o.indexOf(b.id)) : l.sort((a, b) => b.at - a.at); };

  // --- Drawing: the new tree is laid over the old one by key, so that focus, scroll, what is typed and a
  // motion under way all stay. An element with data-out leaves by its own motion.
  const calm = () => matchMedia("(prefers-reduced-motion: reduce)").matches;
  function morph(from, to) {
    for (const a of [...from.attributes]) if (!to.hasAttribute(a.name) && a.name !== "style" && !(a.name === "hidden" && from.classList.contains("below"))) from.removeAttribute(a.name);
    for (const a of to.attributes) if (from.getAttribute(a.name) !== a.value && !(a.name === "hidden" && from.classList.contains("below"))) from.setAttribute(a.name, a.value);
    if (from.nodeName === "TEXTAREA" || from.nodeName === "INPUT") { if (document.activeElement !== from) from.value = to.getAttribute("data-v") ?? ""; return; }
    if (from.nodeName === "TIME") { if (from.textContent !== to.textContent) from.textContent = to.textContent; return; }
    const keyed = new Map(); for (const c of from.children) if (c.dataset.k && !c.hasAttribute("data-leaving")) keyed.set(c.dataset.k, c);
    let cur = from.firstChild;
    const skip = () => { while (cur && cur.nodeType === 1 && cur.hasAttribute("data-leaving")) cur = cur.nextSibling; };
    for (const n of [...to.childNodes]) {
      skip(); const k = n.nodeType === 1 && n.dataset.k; let hit = null;
      if (k) { hit = keyed.get(k); if (hit && (hit.hasAttribute("data-leaving") || hit.nodeName !== n.nodeName)) hit = null; }
      else if (cur && cur.nodeType === n.nodeType && cur.nodeName === n.nodeName && !(cur.nodeType === 1 && cur.dataset.k)) hit = cur;
      if (!hit) { from.insertBefore(n, cur); continue; }
      if (hit === cur) cur = cur.nextSibling; else from.insertBefore(hit, cur);
      if (hit.nodeType === 1) morph(hit, n); else if (hit.nodeValue !== n.nodeValue) hit.nodeValue = n.nodeValue;
      keyed.delete(k);
    }
    skip();
    while (cur) { const next = cur.nextSibling; if (cur.nodeType === 1 && cur.dataset.out && !calm()) { if (!cur.hasAttribute("data-leaving")) { const el = cur; el.setAttribute("data-leaving", ""); el.inert = true; setTimeout(() => el.remove(), +el.dataset.out); } } else cur.remove(); cur = next; }
    for (const el of keyed.values()) if (el.parentNode === from && !el.hasAttribute("data-leaving") && ![...to.children].some((c) => c.dataset.k === el.dataset.k)) el.remove();
  }
  let view = () => "", last = "", hooks = [];
  const app = () => document.getElementById("app");
  function draw() {
    document.documentElement.dataset.theme = S.theme || (matchMedia("(prefers-color-scheme: light)").matches ? "light" : "dark");
    const box = document.createElement("div"); box.id = "app"; box.innerHTML = view() + layers();
    morph(app(), box); write();
    const here = window.OVERLAY && S.place === "waits" && last ? last : S.place + S.open + S.chat;
    if (here !== last) { last = here; for (const el of document.querySelectorAll("[data-end]")) { const l = [...el.querySelectorAll("[data-land]")].pop(); el.scrollTop = l ? l.offsetTop - (+el.dataset.end || 0) : el.scrollHeight; } }
    below();
    hooks.forEach((f) => f());
  }
  // A thread opens on its last answer; what goes on under it is one press away, never forced.
  const below = () => { for (const el of document.querySelectorAll("[data-end]")) { const on = el.scrollHeight - el.scrollTop - el.clientHeight > 60; const b = document.querySelector(".below"); if (b) b.hidden = !on; } };
  document.addEventListener("scroll", below, true); addEventListener("resize", below);
  const belowPill = (t) => `<button class="below" data-act="end" hidden>${t.state === "works" ? `${glyph("works")}<span class="ell">${esc(t.line)}</span>` : "<span>The end</span>"}${ic("arrow-down")}</button>`;
  const set = (patch, zoom) => { Object.assign(S, patch); if (zoom && document.startViewTransition && !calm() && !document.hidden) document.startViewTransition(draw).ready.catch(() => {}); else draw(); };

  // --- What an answer is made of ----------------------------------------------------------------------
  const rich = (t) => t.replace(/<c>/g, '<code class="in">').replace(/<\/c>/g, "</code>").replace(/<x>(.*?)<\/x>/g, (_, p) => ` <button class="loc" data-act="side" data-v="changes" title="Open ${p}">${p}</button>`).replace(/<s>(.*?)<\/s>/g, (_, n) => `<button class="cite" data-act="cite" data-v="${n}" aria-label="Source ${n}">${n}</button>`);
  const tint = (t) => esc(t).replace(/(\/\/.*$)/gm, '<i class="tc">$1</i>').replace(/\b(let|pub|async|fn|await|self|mut|for|in|if|return|impl|use|assert_eq)\b(?![^<]*<\/i>)/g, '<i class="tk">$1</i>').replace(/\b([a-z_0-9]+)(?=\()(?![^<]*<\/i>)/g, '<i class="tf">$1</i>').replace(/\b(\d+)\b(?![^<]*<\/i>)(?![^<]*>)/g, '<i class="tn">$1</i>');
  const block = ([kind, v, rows]) => ({
    h: () => `<h3>${v}</h3>`, p: () => `<p>${rich(v)}</p>`, l: () => `<ul>${v.map((x) => `<li>${rich(x)}</li>`).join("")}</ul>`,
    code: () => `<figure class="code"><figcaption>${v.name}${window.MSGS ? `<button class="ib s" data-act="mskeep" data-v="${esc(v.name + ":" + v.text)}" aria-label="Keep it as a file" title="Keep it as a file">${ic("download")}</button>` : ""}<button class="ib s" data-act="copy" data-v="${esc(v.text)}" aria-label="Copy the code">${ic("copy")}</button></figcaption><pre>${tint(v.text)}</pre></figure>`,
    t: () => `<div class="tbl9">${window.MSGS ? `<button class="ib s" data-act="mstable" aria-label="Copy the table" title="Copy the table">${ic("copy")}</button>` : ""}<div class="tbl"><table><thead><tr>${v.map((x) => `<th>${x}</th>`).join("")}</tr></thead><tbody>${rows.map((r) => `<tr>${r.map((x) => `<td>${x}</td>`).join("")}</tr>`).join("")}</tbody></table></div></div>`,
  })[kind]();
  const body = (blocks) => `<div class="md">${blocks.map(block).join("")}</div>`;
  const turnsOf = (t) => { const id = t.like || t.id, l = id === "t1" ? D.MAIN : D.TURNS[id] ? D.TURNS[id].concat() : [{ ask: t.asked || t.title, head: t.head0 ?? (["works", "waits"].includes(t.state) ? "" : t.line), live: t.state === "works" && !t.head0, short: true, steps: [["search", "Read 9 files", ""], ["pencil", "Edited 3 files", "+52 −14"]], facts: t.state === "failed" ? null : { time: "4 min 05 s", files: 3, add: 52, del: 14, cmds: 3, tests: "tests pass" }, body: [] }]; return t.like ? l.slice(0, (t.upto ?? 99) + 1).filter((y) => !y.live) : l; };
  const saidIn = (id) => (S.said[id] || []);
  const steps = (list) => `<ol class="steps">${list.map(([i, a, b]) => `<li>${ic(i)}<span>${a}</span><small>${b}</small></li>`).join("")}</ol>`;
  const nums = (add, del) => `<span class="num"><b class="add">+${add}</b> <b class="del">−${del}</b></span>`;
  const plan = (list) => `<ol class="plan">${list.map(([s, t]) => `<li class="${s}">${s === "done" ? ic("check") : s === "now" ? glyph("works") : '<i class="todo"></i>'}<span>${t}</span></li>`).join("")}</ol>`;

  // --- A request: the same content wherever it shows ---------------------------------------------------
  const KIND = { approval: ["shield-question-mark", "Approval"], edit: ["file-diff", "Edit"], question: ["message-circle-question-mark", "Question"], secret: ["lock", "Secret"], limit: ["gauge", "Limit"] };
  const from = (w) => { const t = w.thread && (thread(w.thread) || window.FAR?.thread(w.thread)); return (window.WHOSE?.(w) || "") + (t ? `<button class="from" data-act="open" data-v="${t.id}">${pic(t.project)}${esc(t.title)}</button>` : `<span class="from">${w.bot ? D.BOT.name : "4 threads"}</span>`); };
  // Its kinds are the server's: a command, an edit, one question or several, a secret, a limit, a message to send.
  const lines = (ls, at) => ls.map(([k, n, t]) => `<div class="ln ${k === "+" ? "p" : k === "-" ? "m" : ""}">${window.READ && at !== undefined ? `<button class="no" data-act="dline" data-v="${at}:${n}" title="Comment line ${n}" aria-label="Comment line ${n}">${n}</button>` : `<span class="no">${n}</span>`}<span class="sg">${k === " " ? "" : k === "-" ? "−" : "+"}</span><code>${tint(t)}</code></div>${at !== undefined && window.REMARK ? REMARK(at, n, k) : ""}`).join("");
  const request = (w, o = {}) => {
    const key = (n) => (n ? `${w.id}.${n}` : w.id), ask = w.opts ? [w, ...(w.more || [])] : [], lost = window.LOST?.() ? " disabled" : "";
    const options = (q, n) => `${n ? `<h4 class="q2">${q.title}</h4>` : ""}<div class="opts" role="radiogroup" aria-label="${esc(q.title)}">${q.opts.map(([a, b], i) => `<button role="radio" aria-checked="${S.pick[key(n)] === i}" class="opt" data-act="pick" data-v="${key(n)}:${i}"><kbd>${i + 1}</kbd><span><b>${a}</b><small>${b}</small></span></button>`).join("")}</div>`;
    const note = w.note ? `<p class="note">${w.note}</p>` : "";
    const mid = { message: () => `<textarea class="msg" rows="3" data-field="req-${w.id}" data-v="${esc(S.draft["req-" + w.id] ?? w.text)}" aria-label="What it sends">${esc(S.draft["req-" + w.id] ?? w.text)}</textarea>${note}`,
      approval: () => `<pre class="cmd" data-what><span class="ps">$</span> ${esc(w.cmd)}</pre>${note}`,
      edit: () => `<div class="edit0" data-what><p>${fname(w.path)}${nums(...w.nums)}</p><div class="hunk">${lines(w.lines)}</div></div>${note}`,
      secret: () => `<label class="key">${ic("lock")}<input type="password" autocomplete="off" placeholder="Paste the key" aria-label="${w.title}"></label>${note}` }[w.kind]?.() || (w.uses ? `<p class="uses0">${w.uses.map(thread).filter(Boolean).map((t) => `<button class="from" data-act="open" data-v="${t.id}">${pic(t.project)}<span class="ell">${esc(t.title)}</span></button>`).join("")}</p>` : "") + ask.map(options).join("");
    const go = { message: [w.go, "Sent"], approval: ["Allow once", "Allowed"], edit: ["Allow this edit", "Allowed"], secret: ["Give the key", "Key given"], question: [ask.length > 1 ? "Send the answers" : "Answer", "Answered"], limit: ["Do this", "Done"] }[w.kind];
    const no = (text) => `<button class="bt" data-act="answer" data-v="${w.id}:Declined"${lost}>${text}</button>`, other = (text) => (w.thread ? `<button class="bt quiet" data-act="instead" data-v="${w.id}">${text}</button>` : "");
    // Allowing a whole kind ends with the agent's session; the kind is the one the server names.
    const more = w.kind === "approval" && w.kinds ? `<span class="has"><button class="bt" data-act="over" data-v="al-${w.id}" aria-expanded="${S.over === "al-" + w.id}" aria-label="More ways to allow" title="More ways to allow"${lost}>${ic("chevron-down")}</button>${S.over === "al-" + w.id ? `<div class="pop al0" data-k="al" role="menu"><button class="mi" role="menuitem" data-act="answer" data-v="${w.id}:Allowed until its session ends"><span class="two0"><b>Allow every ${esc(w.kinds)}</b><small>In this thread, until its session ends</small></span></button></div>` : ""}</span>` : "";
    const wait = ask.some((_, n) => S.pick[key(n)] === undefined);
    return `<article class="req ${w.kind}" data-k="req-${w.id}" tabindex="-1" ${o.out ? `data-out="${o.out}"` : ""} aria-label="${esc(w.title)}">
      <header>${o.bare ? "" : `<span class="kind">${ic(KIND[w.kind][0])}${KIND[w.kind][1]}</span>`}${o.nofrom ? "" : from(w)}<span class="sp"></span>${since(w.at)}</header>
      <h4>${w.title}</h4>${w.why ? `<p class="why"><b>${w.by}</b> ${w.why}</p>` : `<p class="why"><b>${w.by}</b> asks before it goes on.</p>`}${mid}
      <footer>${w.kind === "message" ? no("Do not send") : w.kind === "secret" ? no("Go on without") : w.opts ? other("Something else…") : no("Decline") + other("Do this instead…")}<span class="sp"></span><button class="bt main" data-act="answer" data-v="${w.id}:${go[1]}"${wait ? " disabled" : lost}>${go[0]}</button>${more}</footer></article>`;
  };

  // --- The changes -------------------------------------------------------------------------------------
  const fname = (p) => { const i = p.lastIndexOf("/") + 1; return `<span class="path"><small>${p.slice(0, i)}</small><b>${p.slice(i)}</b></span>`; };
  const fileRow = (f, i, read) => `<button class="file${(S.file ?? 0) === i ? " on" : ""}${read ? " read0" : ""}" data-act="file" data-v="${i}">${ic(f.isNew ? "diffs-symbol-added" : "diffs-symbol-modified", "fs")}${fname(f.path)}${nums(f.add, f.del)}</button>`;
  const fileDiff = (f, i, read) => { const shut = S.closed["f" + i] ?? !f.open; return `<section class="df" data-k="df${i}" id="df${i}"><header><button class="fold" data-act="fold" data-v="f${i}" aria-expanded="${!shut}">${ic("chevron-right")}${fname(f.path)}</button>${nums(f.add, f.del)}${window.READ ? `<button class="ib s rd0" data-act="dread0" data-v="${i}" aria-pressed="${!!read}" aria-label="Read: ${esc(f.path)}" title="${read ? "Read. Mark as not read" : "Mark as read"}">${ic(read ? "circle-check" : "circle")}</button>` : ""}</header>${shut ? "" : f.hunks.map(([h, ls], n) => `<div class="hunk"><div class="hh">${h}${window.READ ? `<button class="ib s" data-act="hunkoff" data-v="${i}:${n}" aria-label="Undo this piece" title="Undo this piece">${ic("undo-2")}</button>` : ""}</div>${lines(ls, i)}</div>`).join("")}</section>`; };
  const files = () => D.DIFF.map((f, i) => fileRow(f, i)).join(""), diff = () => D.DIFF.map((f, i) => fileDiff(f, i)).join("");
  const sources = () => D.CHAT.sources.map(([who, title, host, date, say], i) => `<a class="src" data-k="src${i + 1}" id="src${i + 1}" href="#" data-act="none"><i>${i + 1}</i><span><b>${title}</b><small>${who}, ${date} · ${host}</small><em>${say}</em></span></a>`).join("");

  // --- The composer -------------------------------------------------------------------------------------
  // The name of a thread that has none yet: its first sentence, cut between two words.
  const named = (text) => { const one = text.trim().split(/(?<=[.!?])\s|\n/)[0].replace(/[.:]$/, ""); return one.length <= 70 ? one : one.slice(0, 70).replace(/\s+\S*$/, "") + "…"; };
  const composer = (key, hint, o = {}) => { const [name, model, brand] = D.AGENTS[S.model]; const works = S.place === "code" && thread(S.open)?.state === "works" && key !== "new";
    const live = window.LIVE?.(key); if (live) return live;
    if (o.chat && window.CHATBAR) return CHATBAR(key, hint, model, S.over === "model" ? menuModel() : "");
    if (window.CODEBAR) return CODEBAR(key, hint, S.over === "model" ? menuModel() : "", works);
    return `<div class="cmp${window.ARMED?.(key) ? " armed" : ""}" data-k="cmp">${window.CHIPS ? CHIPS(key) : ""}<textarea rows="1" data-field="${key}" data-v="${esc(S.draft[key] || "")}" placeholder="${hint}" aria-label="${hint}">${esc(S.draft[key] || "")}</textarea><div class="cmp-b"><button class="tx" data-act="over" data-v="model" aria-expanded="${S.over === "model"}">${ic(brand, "brand")}<span>${model}</span>${ic("chevron-down", "ch")}</button>${window.EFFORT ? EFFORT() : ""}${o.chat ? `<button class="tx" data-act="none">${ic("search")}<span>Research</span></button>` : `<button class="tx" data-act="over" data-v="access" aria-expanded="${S.over === "access"}">${ic(S.access === "Full access" ? "lock-open" : "lock")}<span>${S.access}</span>${ic("chevron-down", "ch")}</button>`}<span class="sp"></span>${window.METER ? METER(key) : ""}<button class="ib" data-act="none" aria-label="Attach a file">${ic("paperclip")}</button><button class="ib" data-act="none" aria-label="Dictate">${ic("mic")}</button>${works ? `<button class="go stop" data-act="stop" aria-label="Stop">${ic("stop-square")}</button>` : ""}<button class="go" data-act="send" data-v="${key}" aria-label="Send">${ic("arrow-up")}</button></div>${S.over === "model" ? menuModel() : S.over === "access" ? menuAccess() : ""}</div>`; };
  const menuModel = () => `<div class="pop up" data-k="pop" role="menu"><h5>Who answers</h5>${Object.entries(D.AGENTS).filter(([id]) => !window.ONLY || ONLY(id)).map(([id, [name, model, brand]]) => { const q = D.QUOTAS.find((x) => x[0] === id); return `<button role="menuitemradio" aria-checked="${S.model === id}" class="mi" data-act="model" data-v="${id}">${ic(brand, "brand")}<span><b>${model}</b><small>${name}</small></span><span class="sp"></span>${S.place === "chat" && window.CHATBAR ? "" : `<small class="left${q && q[2] > 90 ? " low" : ""}">${q ? `${100 - q[2]} % left` : "pay as you go"}</small>`}${S.model === id ? ic("check") : ""}</button>`; }).join("")}</div>`;
  const menuAccess = () => `<div class="pop up" data-k="pop2" role="menu"><h5>What it may do alone</h5>${[["Ask first", "Asks before each command and each edit"], ["Edits alone", "Edits files, asks before a command"], ["Full access", "Asks only for what leaves this machine"]].map(([a, b]) => `<button role="menuitemradio" aria-checked="${S.access === a}" class="mi" data-act="access" data-v="${a}"><span><b>${a}</b><small>${b}</small></span><span class="sp"></span>${S.access === a ? ic("check") : ""}</button>`).join("")}</div>`;

  // --- The palette --------------------------------------------------------------------------------------
  const found = () => {
    const q = S.q.toLowerCase().normalize("NFD").replace(/[\u0300-\u036f]/g, ""), has = (t) => t.toLowerCase().normalize("NFD").replace(/[\u0300-\u036f]/g, "").includes(q);
    const cmds = [["square-pen", "New thread", ACT.fresh ? "fresh:code" : "place:code", "N"], ["message-circle", "New chat", ACT.fresh ? "fresh:chat" : "place:chat", ""], ["shield-question-mark", "What waits for you", "place:waits", "3"], ["file-diff", "Show the changes", "side:changes", "D"], ["lightbulb", document.documentElement.dataset.theme === "light" ? "Use the dark look" : "Use the light look", "theme:", "L"]].concat(ACT.scheduled ? [["folder-tree", "Show the files", "tab:files", "F"], ["square-terminal", "Open the terminal", "tab:term", "T"], ["globe", "Open the browser", "tab:browser", "B"], ["panels-top-left", "Library", "artifacts:", ""], ["palette", "Make something new", "newdesign:", ""], ["calendar-clock", "Scheduled tasks", "scheduled:", ""], ...(ACT.dash ? [["horizon", "Dashboard", "dash:", "5"], ...(ACT.psettings ? Object.keys(D.PROJECTS).filter((id) => !["_", "designs"].includes(id)).map((id) => ["settings", `Settings of ${D.PROJECTS[id][0]}`, "psettings:" + id, ""]) : []), ["git-pull-request-arrow", "Pull requests", "gitpage:", ""]] : []), ["plus", "New scheduled task", "tnew:", ""]] : [], ACT.live && S.place === "chat" ? [["audio-lines", "Talk with the agent, live", "live:", "V"]] : [], ACT.settings ? [["settings", "Settings", "settings:", "Ctrl ,"], ["gauge", "Usage and limits", "settings:usage", ""]] : []).filter((c) => has(c[1])).concat(q.length > 1 && window.PREFFIND ? PREFFIND(S.q).slice(0, 5).map(([id, n, page]) => ["settings-2", n, `pfgo:${id}:${n}`, "", page]) : []);
    const th = [...D.T].sort((a, b) => ["waits", "works", "failed", "unread", "rest"].indexOf(a.state) - ["waits", "works", "failed", "unread", "rest"].indexOf(b.state)).filter((t) => has(t.title) || has(D.PROJECTS[t.project][0])).slice(0, q ? 8 : 5);
    const ch = D.CHATS.filter((c) => q && (!c.lock || S.unlocked) && has(c[1] ?? c.title)).slice(0, 4);
    return [...cmds.map(([i, t, a, k, s]) => ({ g: s ? "Settings" : "Do", i: ic(i), t, a, k, s })), ...th.map((t) => ({ g: "Threads", i: glyph(t.state), t: t.title, s: pic(t.project) + D.PROJECTS[t.project][0], a: "open:" + t.id })), ...ch.map((c) => ({ g: "Chats", i: ic("message-circle"), t: c.title, s: c.day, a: "chat:" + c.id })), ...(window.DEEP ? DEEP(S.q) : [])];
  };
  const palette = () => { const list = found(); let g = ""; return `<div class="veil" data-k="veil" data-out="140" data-act="close"><div class="pal" role="dialog" aria-label="Search and commands"><label class="pal-q">${ic("search")}<input id="pq" type="text" data-field="q" data-v="${esc(S.q)}" placeholder="A thread, a chat, a command" aria-label="Search" autocomplete="off"></label><div class="pal-l">${list.map((x, i) => `${x.g !== g ? `<h5>${(g = x.g)}</h5>` : ""}<button class="mi${i === S.at ? " on" : ""}" data-act="run" data-v="${i}">${x.i}<span class="ell">${esc(x.t)}</span>${x.s ? `<small>${x.s}</small>` : ""}<span class="sp"></span>${x.k ? `<kbd>${x.k}</kbd>` : ""}</button>`).join("") || `<p class="none">Nothing is named “${esc(S.q)}”.</p>`}</div></div></div>`; };
  const layers = () => (S.over === "palette" ? palette() : "") + (S.toast ? `<div class="toast" data-k="toast${S.toast[1]}" data-out="160" role="status">${ic("check")}${esc(S.toast[0])}${S.toast[2] ? `<button class="tx un" data-act="undo" >Undo</button>` : ""}</div>` : "");
  let toastT; const toast = (t, undo) => { clearTimeout(toastT); S.toast = [t, Date.now(), undo]; toastT = setTimeout(() => { S.toast = null; draw(); }, undo ? 7000 : 2600); };

  // --- What a press does --------------------------------------------------------------------------------
  const ACT = {
    none: () => {}, undo: () => { const f = S.toast?.[2]; if (f) { S.toast = null; f(); draw(); } }, end: () => { for (const e of document.querySelectorAll("[data-end]")) e.scrollTo({ top: e.scrollHeight, behavior: calm() ? "auto" : "smooth" }); }, place: (v) => set({ place: v, over: "", side: v === "waits" ? "" : S.side }, window.ZOOM),
    open: (v) => { const t = thread(v); if (t.state === "unread" && v !== S.open) t.state = "rest"; set({ place: "code", open: v, over: "", side: v === "t1" ? S.side : S.side && "changes" }, window.ZOOM); },
    chat: (v) => set({ place: "chat", chat: v, over: "" }), side: (v) => set({ side: S.side === v ? "" : v }), over: (v) => set({ over: S.over === v ? "" : v }), close: () => set({ over: "" }),
    cite: (n) => { set({ side: "sources", hot: n }); const el = document.getElementById("src" + n); if (el) { if (!calm()) { const c = getComputedStyle(el).getPropertyValue("--pick"); el.animate([{ background: c }, { background: c, offset: .45 }, {}], 1100); } el.focus({ preventScroll: true }); el.scrollIntoView({ block: "nearest" }); } },
    pick: (v) => { const [w, i] = v.split(":"); S.pick[w] = +i; draw(); },
    answer: (v) => { const [id, word] = v.split(":"), w = D.WAITS.find((x) => x.id === id); S.waits = S.waits.filter((x) => x !== id); const what = w.opts ? [w, ...(w.more || [])].map((q, n) => q.opts[S.pick[n ? `${id}.${n}` : id]][0]).join(", ") : word;
      if (w.thread) { const t = thread(w.thread); t.state = "works"; t.at = Date.now(); t.line = w.cmd || w.path ? (word === "Declined" ? "Looking for another way" : w.path ? "Editing " + w.path : "Running " + w.cmd) : "Going on with your answer"; (S.notes[w.thread] ||= []).push(`${w.title.replace(/\?$/, "").trim()}: ${what}`); }
      if (window.PAUSE && w.uses && S.pick[id] === 0) return PAUSE(w); toast(`${what}. ${w.thread ? "The agent goes on." : "Four threads follow."}`); draw(); },
    instead: (v) => { const w = D.WAITS.find((x) => x.id === v); if (w.thread) { set({ place: "code", open: w.thread, over: "" }); document.querySelector(".cmp textarea")?.focus(); } },
    send: (key) => { const text = (S.draft[key] || "").trim(); if (!text) return document.querySelector(`[data-field="${key}"]`)?.focus(); S.draft[key] = ""; const el = document.querySelector(`textarea[data-field="${key}"]`); if (el) { el.value = ""; size(el); }
      if (key === "new") { const id = "n" + Date.now(); D.T.unshift({ id, title: named(text), asked: text, project: S.project || "pluto", agent: S.model, state: "works", at: Date.now(), line: "Reading the project" }); last = ""; return set({ place: "code", open: id }, window.ZOOM); }
      if (key === "newchat") { const id = "n" + Date.now(); D.CHATS.unshift({ id, title: named(text), ask: text, day: "Today", at: Date.now() }); return set({ place: "chat", chat: id }); }
      (S.said[key] ||= []).push(text); const t = thread(key); if (t) { if (["rest", "unread"].includes(t.state)) t.head0 ??= t.line; if (t.state !== "works") t.at = Date.now(); t.state = "works"; } draw(); for (const e of document.querySelectorAll("[data-end]")) e.scrollTo({ top: e.scrollHeight, behavior: calm() ? "auto" : "smooth" }); },
    stop: () => { const t = thread(S.open); t.state = "rest"; t.line = "Stopped by you"; toast("Stopped. What it did is kept."); draw(); },
    file: (i) => { S.file = +i; S.closed["f" + i] = false; draw(); document.getElementById("df" + i)?.scrollIntoView({ block: "start", behavior: calm() ? "auto" : "smooth" }); },
    fold: (v) => { const i = +v.slice(1); S.closed[v] = !(S.closed[v] ?? (v[0] === "f" ? !D.DIFF[i].open : true)); draw(); },
    model: (v) => set({ model: v, over: "" }), access: (v) => set({ access: v, over: "" }), theme: () => set({ theme: document.documentElement.dataset.theme === "light" ? "dark" : "light", over: "" }),
    copy: (v) => { navigator.clipboard?.writeText(v).catch(() => {}); toast("Copied"); draw(); },
    settle: (v) => { const t = thread(v); t.state = "rest"; toast("Settled"); draw(); },
    run: (i) => { const x = found()[+i]; if (!x) return; const j = x.a.indexOf(":"); S.over = ""; ACT[x.a.slice(0, j)](x.a.slice(j + 1)); },
    set: (v) => { const [k, x] = v.split(":"); set({ [k]: S[k] === x ? "" : x }, window.ZOOM); },
  };
  const size = (el) => { el.style.height = "auto"; el.style.height = Math.min(el.scrollHeight, 200) + "px"; };
  document.addEventListener("click", (e) => { const b = e.target.closest("[data-act]"); if (!b) { if (S.over && !e.target.closest(".pop,.pal")) set({ over: "" }); return; } if (b.dataset.act === "close" && e.target !== b) return; if (b.nodeName === "A") e.preventDefault(); ACT[b.dataset.act]?.(b.dataset.v); });
  document.addEventListener("input", (e) => { const f = e.target.dataset?.field; if (!f) return; if (f === "q") { S.q = e.target.value; S.at = 0; draw(); } else { S.draft[f] = e.target.value; size(e.target); } });
  const openPalette = () => { set({ over: "palette", q: "", at: 0 }); const i = document.getElementById("pq"); i.value = ""; i.focus(); };
  ACT.palette = openPalette;
  document.addEventListener("keydown", (e) => {
    const typing = /^(TEXTAREA|INPUT)$/.test(e.target.nodeName);
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") { e.preventDefault(); return S.over === "palette" ? set({ over: "" }) : openPalette(); }
    if (S.over === "palette") { const n = found().length; if (e.key === "ArrowDown" || e.key === "ArrowUp") { e.preventDefault(); S.at = (S.at + (e.key === "ArrowDown" ? 1 : n - 1)) % n; draw(); document.querySelector(".pal .on")?.scrollIntoView({ block: "nearest" }); } else if (e.key === "Enter") { e.preventDefault(); ACT.run(S.at); } else if (e.key === "Escape") set({ over: "" }); return; }
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "z" && !typing && S.toast?.[2]) { e.preventDefault(); return ACT.undo(); }
    if (e.key === "Escape") { if (typing) e.target.blur(); if (window.ESC?.()) return; if (S.over || S.side) set(S.over ? { over: "" } : { side: "" }); return; }
    if (typing) { if (e.key === "Enter" && !e.shiftKey && e.target.nodeName === "TEXTAREA" && !e.target.matches(".msg")) { e.preventDefault(); ACT.send(e.target.dataset.field); } return; }
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    if (window.KEYS?.(e)) return e.preventDefault();
    const k = { 1: () => ACT.place("code"), 2: () => ACT.place("chat"), 3: () => ACT.place("waits"), d: () => ACT.side(S.place === "chat" ? "sources" : "changes"), l: () => ACT.theme(), "/": () => document.querySelector(".cmp textarea")?.focus(), j: () => step(1), k: () => step(-1) }[e.key.toLowerCase()];
    if (k) { e.preventDefault(); k(); }
  });
  const step = (d) => { const l = [...document.querySelectorAll("[data-row]")]; if (!l.length) return; const i = l.findIndex((x) => x.dataset.row === (S.place === "chat" ? S.chat : S.open)); l[(i + d + l.length) % l.length]?.click(); };
  addEventListener("hashchange", () => { read(); draw(); });
  matchMedia("(prefers-color-scheme: light)").addEventListener("change", draw);

  window.P = { fileRow, fileDiff, named, tint, pic, belowPill, D, S, ACT, esc, ic, mark, logo, glyph, STATE, since, span, secs, thread, waits, waitOf, by, body, turnsOf, saidIn, steps, nums, plan, request, KIND, files, diff, sources, composer, set, draw, toast, calm, proj: (t) => D.PROJECTS[t.project][0], hue: (t) => D.PROJECTS[t.project][1], start: (v, h) => { view = v; if (h) hooks.push(h); read(); draw(); } };
})();
