// The bot: one conversation that never closes, for each profile. What it follows and what it did stay beside it.
// A line that wakes no model says so, and a message it sends by itself always names what woke it.
window.BOT = (x) => {
  const { D, S, ACT, ic, esc, set, thread, since } = P;
  const min = (n) => Date.now() - n * 60000, hm = (at) => new Date(at).toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" });

  // Its face: a small moon without a colour, and two eyes. The eyes say how it is; they move when that changes, and never at rest.
  // watch, tell (it wants a word), sleep (paused or not set up), think, joy.
  const EYES = '<g class="eyes"><rect x="7.7" y="10.2" width="2.5" height="4.8" rx="1.25"/><rect x="13.8" y="10.2" width="2.5" height="4.8" rx="1.25"/></g><path class="joys" d="M7.4 13.6q1.5-2.9 3 0M13.6 13.6q1.5-2.9 3 0"/>';
  const FACES = { white: "White", black: "Black", yellow: "Yellow", orange: "Orange", pink: "Pink", violet: "Violet", blue: "Blue", green: "Green" };
  const face = (mood, cls = "", kind = D.BOT.face || "white") => `<svg class="cha k-${kind} ${cls} m-${mood}" viewBox="0 0 24 24" aria-hidden="true"><circle class="ball" cx="12" cy="12" r="10.5"/><path class="dusk" d="M20.47 5.8A10.5 10.5 0 0 1 3.53 18.2A13.4 13.4 0 0 0 20.47 5.8"/><circle class="pit" cx="17.9" cy="18" r="1.3"/><circle class="pit" cx="14.6" cy="4.6" r="1.2"/><circle class="pit" cx="5.2" cy="15.2" r=".9"/>${EYES}</svg>`;

  const LEVELS = [["Only what you asked for", "It writes about what you asked it to follow, and nothing else."], ["It may suggest", "And twice a day at most, an idea of its own."], ["Free", "It wakes a few times a day and decides whether to write. It gains no other right."]];
  const KINDS = { thread: ["square-terminal", "Thread"], tests: ["flask-conical", "Tests"], page: ["globe", "Page"], release: ["package", "Releases"], reminder: ["clock", "Reminder"] };
  const none = () => ({ on: false, name: "Bot", level: 0, items: [], follows: [], log: [], fresh: 0, paused: false, cap: "$0.50", quiet: "23:00 to 08:00", model: "", trust: [] });
  const mine = { on: true, name: "Bot", level: 1, fresh: 2, paused: false, cap: "$0.50", quiet: "23:00 to 08:00", model: "DeepSeek V4.1 Flash", trust: ["pluto"],
    items: [
      { day: "Yesterday" },
      { at: min(1500), you: "Préviens-moi quand une nouvelle version de T3 Code sort." },
      { at: min(1500), it: "C'est noté. Je regarde leur page des versions toutes les quatre heures, et je ne t'écris que s'il y en a une." },
      { at: min(130), you: "Et le fil sur la première image de Pluto, tu me dis quand il a fini ? Ensuite, rappelle-moi d'appeler le garage demain à 14 h." },
      { at: min(130), it: "Oui pour les deux." },
      { day: "Today" },
      { sys: "The computer slept from 01:10 to 08:32. Four things were looked at again: nothing new." },
      { id: "m1", by: "thread", ref: "t12", from: "Why the first frame takes 125 ms", at: min(55), text: "Il a fini. La moitié de l'attente venait des polices : 125 ms avant, 72 ms maintenant.", go: ["Open the thread", "open", "t12"], why: ["The end of a thread you asked it to follow", "The thread's last answer", "$0.01"] },
      { id: "m2", by: "idea", from: "Its own idea", at: min(34), text: "Quatre fils t'attendent, et « Publier la branche a2-timeline » est le seul qui bloque les autres. Si tu n'en vois qu'un, prends celui-là.", go: ["Open the thread", "open", "t2"], why: ["Its first look of the day", "The names and states of your threads", "$0.02"] },
      { id: "m3", by: "tests", from: "Tests of uwui, on main", at: min(12), text: "Les tests ne passent plus sous Windows depuis le dernier commit. Linux et macOS vont bien.", ask: "w6", why: ["A check, every 15 minutes, that saw a change", "The list of runs, and the end of the failed one", "$0.03"] },
    ],
    follows: [
      { id: "f1", kind: "tests", title: "Tests of uwui, on main", say: "Failing on Windows", at: min(12), bad: 1 },
      { id: "f2", kind: "release", title: "New versions of T3 Code", say: "Nothing new", at: min(47) },
      { id: "f3", kind: "thread", title: "Glass: the blur read from the host's image", say: "At work", at: min(3), ref: "t6" },
      { id: "f4", kind: "page", title: "Ouverture de la billetterie", say: "Could not look: the page asks to sign in", at: min(180), bad: 1 },
      { id: "f5", kind: "reminder", title: "Appeler le garage", say: "Today at 14:00" },
    ],
    log: [
      { at: min(12), woke: "Tests of uwui, on main", did: "Wrote to you", cost: "$0.03" },
      { at: min(34), woke: "Its first look of the day", did: "Wrote to you", cost: "$0.02" },
      { at: min(47), woke: "New versions of T3 Code", did: "Nothing new", cost: "" },
      { at: min(55), woke: "Why the first frame takes 125 ms", did: "Wrote to you", cost: "$0.01" },
      { at: min(180), woke: "Ouverture de la billetterie", did: "Could not look", cost: "" },
      { at: min(181), woke: "The computer started", did: "Looked again at four things", cost: "" },
    ] };
  D.BOT = mine; D.WAITS.push({ id: "w6", thread: null, kind: "message", bot: 1, get by() { return D.BOT.name === "Bot" ? "Your bot" : D.BOT.name; }, why: "asks first: you have not let it write alone in uwui.", at: min(12), title: "Start a thread in uwui?", text: "Les tests Windows de main échouent depuis le dernier commit. Trouve la cause et corrige-la, sans toucher aux tests eux-mêmes.", note: "Claude, Opus 5.6, full access. It is sent as written here.", go: "Start the thread" });
  P.KIND.message = ["message-circle", "Message"];
  const B = () => D.BOT, spent = () => B().log.reduce((n, l) => n + (+l.cost.slice(1) || 0), 0), wants = () => S.waits.includes("w6") && x.who() === "honey";
  let mood = "", rest = 0; const feel = (m, ms) => { clearTimeout(rest); mood = m; if (ms) rest = setTimeout(() => { mood = ""; P.draw(); }, ms); };
  const phase = () => (mood || (!B().on || B().paused ? "sleep" : wants() || B().fresh ? "tell" : "watch"));
  const state = () => (B().paused ? "Paused" : (B().follows.length ? `Follows ${B().follows.length} thing${B().follows.length > 1 ? "s" : ""}` : "Follows nothing yet"));

  const toThread = (r) => (r && thread(r) ? ` data-act="open" data-v="${r}"` : "");
  const line = (m, i) => { const w = m.ask && P.waits().find((y) => y.id === m.ask), open = S.whyof === m.id;
    return `<section class="b-say" data-k="${m.id}"><header>${m.by === "idea" ? ic("lightbulb") : ic((KINDS[m.by] || KINDS.page)[0])}${toThread(m.ref) ? `<button class="ell"${toThread(m.ref)}>${esc(m.from)}</button>` : `<span class="ell">${esc(m.from)}</span>`}<time>${hm(m.at)}</time><button class="b-why" data-act="whyof" data-v="${m.id}" aria-expanded="${open}">Why${ic("chevron-right", "ch")}</button></header>${open ? `<dl data-k="why">${[["Woken by", m.why[0]], ["Read", m.why[1]], ["Cost", m.why[2]]].map(([a, b]) => `<dt>${a}</dt><dd>${esc(b)}</dd>`).join("")}</dl>` : ""}<p>${esc(m.text)}</p>${m.did ? `<p class="did">${ic("check")}<span>${esc(m.did[0])}</span>${m.did[1] ? `<button class="lk" data-act="open" data-v="${m.did[1]}">Open it${ic("chevron-right", "ch")}</button>` : ""}</p>` : w ? P.request(w, { nofrom: 1, bare: 1, out: 160 }) : m.go ? `<div class="b-go"><button class="bt" data-act="${m.go[1]}" data-v="${m.go[2]}">${m.go[0]}</button>${m.by === "idea" ? `<button class="bt quiet" data-act="lessof" data-v="${m.id}">Fewer like this</button>` : ""}</div>` : ""}</section>`; };
  // To follow a page, it needs an address from you: it never chooses where to look by itself.
  const form = (m) => `<form class="b-form" data-form="follow" data-k="${m.id}"><b>Follow a page</b><label>Address<input id="bf-u" type="text" autocomplete="off" spellcheck="false" placeholder="example.org/releases"></label><label>Tell me when<input id="bf-w" type="text" autocomplete="off" value="${esc(m.form)}" data-v="${esc(m.form)}"></label><footer><small>Looked at every hour, without a model until it changes.</small><span class="sp"></span><button type="button" class="bt quiet" data-act="unfollow">Cancel</button><button class="bt main">Follow</button></footer></form>`;
  const item = (m, i) => m.day ? `<h5 class="b-day">${m.day}</h5>` : m.sys ? `<p class="b-sys">${esc(m.sys)}</p>` : m.you ? YOU(m.you, { at: m.at }) : m.it ? `<section class="turn"><div class="md"><p>${esc(m.it)}</p></div>${BRIEF(m.it, m.at)}</section>` : m.form !== undefined ? form(m) : line(m, i);

  const choices = () => `<div class="opts b-lv" role="radiogroup" aria-label="When it writes first">${LEVELS.map(([a, b], i) => `<button role="radio" aria-checked="${B().level === i}" class="opt" data-act="level" data-v="${i}"><span><b>${a}</b><small>${b}</small></span>${B().level === i ? ic("check") : ""}</button>`).join("")}</div>`;
  const meet = () => `<section class="talk new" data-k="meet">${x.stars}<div class="foot b-meet">${face("tell", "b-big")}<h1>${B().name === "Bot" ? "Meet your bot" : `Meet ${esc(B().name)}`}</h1><p>One conversation that stays open. It follows your threads, watches what you name, and remembers.</p><h2>When may it write first?</h2>${choices()}<button class="bt main" data-act="meet">Start</button></div></section>`;
  const talk = () => { const b = B(); if (!b.on) return meet(); b.fresh = 0;
    return `<section class="talk b-talk" data-k="bot"><header class="b-hd"><h1>${esc(b.name)}</h1><small>${state()}</small><span class="sp"></span><button class="tx" data-act="botpause">${ic(b.paused ? "play" : "pause")}<span>${b.paused ? "Resume" : "Pause"}</span></button><button class="ib" data-act="settings" data-v="bot" aria-label="Settings of ${esc(b.name)}" title="Settings">${ic("settings-2")}</button>${S.bside ? "" : `<button class="ib" data-act="bside" data-v="${S.blast || "follows"}" aria-label="Show what it follows (D)" title="What it follows">${ic("panel-right")}</button>`}</header>
      <div class="scroll rel" data-end="26"><div class="col">${b.items.length ? b.items.map(item).join("") : `<div class="md"><p>Tell it what to follow: a thread, a page, the tests of a project, a time.</p></div>`}${x.said("bot")}${b.paused ? `<p class="b-sys">Paused. Nothing wakes it, and it can touch none of your threads.</p>` : ""}</div></div><div class="foot"><span class="b-up">${face(phase())}</span><div class="box">${P.composer("bot", `Write to ${b.name === "Bot" ? "your bot" : b.name}`, { chat: 1 })}</div></div></section>`; };

  const follows = () => B().follows.length ? B().follows.map((f) => `<div class="b-f${f.bad ? " bad" : ""}" data-k="${f.id}">${ic(KINDS[f.kind][0])}<div>${toThread(f.ref) ? `<button class="ell"${toThread(f.ref)}>${esc(f.title)}</button>` : `<b class="ell">${esc(f.title)}</b>`}<small>${esc(f.say)}${f.at ? ` · ${B().paused ? "last looked" : "looked"} ${since(f.at)} ago` : ""}</small></div><button class="ib" data-act="botstop" data-v="${f.id}" aria-label="Stop following ${esc(f.title)}" title="Stop following">${ic("x")}</button></div>`).join("") : `<p class="calm0 b-none">It follows nothing. Ask it in the conversation.</p>`;
  const journal = () => { const top = +B().cap.slice(1) || 1, n = spent(); return `<div class="lim b-cost"><p><b>By itself today</b><span class="sp"></span><span>$${n.toFixed(2)} of ${B().cap}</span></p><div class="bar"><i style="width:${Math.min(100, n / top * 100)}%"></i></div></div>${B().log.map((l) => `<div class="b-l"><time>${hm(l.at)}</time><div><b class="ell">${esc(l.woke)}</b><small>${l.did}</small></div><span>${l.cost || "no model"}</span></div>`).join("") || `<p class="calm0 b-none">It has not woken yet.</p>`}`; };
  const panel = () => `<aside class="bar-r b-side" data-k="panel" data-out="220"><header class="ptabs"><nav aria-label="Beside the conversation">${[["follows", "Follows", "eye"], ["journal", "Journal", "list-checks"]].map(([k, n, i]) => `<button class="tx${S.bside === k ? " on" : ""}" data-act="bside" data-v="${k}"${S.bside === k ? ` aria-current="page"` : ""}>${ic(i)}${n}</button>`).join("")}</nav><span class="sp"></span><button class="ib" data-act="bside" data-v="" aria-label="Close" title="Close">${ic("x")}</button></header><div class="scroll" data-k="b-${S.bside}">${S.bside === "journal" ? journal() : follows()}</div></aside>`;

  const row = () => { const b = B(); return `<button class="row b-row${S.place === "bot" ? " on" : ""}" data-act="bot">${face(phase())}<span class="ell">${esc(b.name)}</span><small>${!b.on ? "Set up" : b.paused ? "Paused" : b.fresh ? `${b.fresh} new` : ""}</small></button>`; };
  const rail = () => `<button class="ib${S.place === "bot" ? " on" : ""}" data-act="bot" aria-label="${esc(B().name)}" title="${esc(B().name)}">${face(phase())}</button>`;

  // Its settings. The model that wakes it alone is chosen apart from the one that answers you.
  const ROUTES = [["DeepSeek V4.1 Flash", "Paid by use, about 2 to 4 cents each time. Your short memory and the names of your threads go to DeepSeek."], ["Local model", "Free, and nothing leaves this machine. It uses the graphics card each time."], ["Opus 5.6", "Counts in your Claude limits. Anthropic's rules for this use are not clear."], ["GPT-6.3", "Counts in your ChatGPT limits. OpenAI's rules for this use are not clear."]];
  const page = () => { const b = B(), r = ROUTES.find(([n]) => n === b.model), l = x.real();
    if (!b.on) return [["", `<p class="calm0">It is not set up in this profile.</p><button class="bt main b-set" data-act="bot">Set it up</button>`]];
    return [["", [["Name", "", `<input class="inp" id="botname" type="text" maxlength="24" autocomplete="off" spellcheck="false" aria-label="Its name" data-v="${esc(b.name)}" value="${esc(b.name)}">`], ["Face", "", `<span class="b-faces" role="radiogroup" aria-label="Its face">${Object.entries(FACES).map(([k, n]) => `<button role="radio" aria-checked="${(b.face || "white") === k}" data-act="botface" data-v="${k}" aria-label="${n}" title="${n}">${face("watch", "", k)}</button>`).join("")}</span>`]]], ["When it writes first", choices()],
      ["When it wakes by itself", [["Model", r ? r[1] : "Choose who pays for it. Until then, only what needs no model runs.", x.sel("Bot model", ROUTES.map(([n]) => n), b.model || "Choose")], ["Limit for a day", "Once reached, it sleeps until tomorrow. Your own questions still go through.", x.sel("Bot cap", ["$0.25", "$0.50", "$1.00", "$2.00"], b.cap)], ["Quiet hours", "What can wait is told in one message after.", x.sel("Bot quiet", ["23:00 to 08:00", "22:00 to 09:00", "Never"], b.quiet)]]],
      ...(l.length ? [["Projects where it may write without asking", l.map((id) => [`${x.pic(id)}${esc(D.PROJECTS[id][0])}`, "", `<button class="sw" role="switch" aria-checked="${b.trust.includes(id)}" aria-label="${esc(D.PROJECTS[id][0])}" data-act="trust" data-v="${id}"><i></i></button>`])]] : []),
      ["", [["Always asks", "To pay, to send or publish, to delete for good, to change an account. It never answers another agent for you.", ic("lock")], ["Turn it off", "Its conversation is kept.", `<button class="bt" data-act="botoff">Turn off</button>`]]]]; };

  // What you write. Two things it does by itself: a reminder with its time, a page to follow. The rest says that this is a prototype.
  const say = (m) => B().items.push({ at: Date.now(), ...m }), end = () => { for (const e of document.querySelectorAll("[data-end]")) e.scrollTo({ top: e.scrollHeight, behavior: P.calm() ? "auto" : "smooth" }); };
  const heard = (text) => { say({ you: text }); feel("think"); P.draw(); end();
    setTimeout(() => { feel(""); const at = text.match(/\b(\d{1,2})\s*(?:h|:)\s*(\d{2})?/i), fr = /[éèêàç]|\b(le|la|les|moi|quand|un|une)\b/i.test(text);
      if (at && /rappel|remind/i.test(text)) { const t = `${at[1].padStart(2, "0")}:${at[2] || "00"}`, what = text.replace(/^.*?(rappelle[- ]moi|remind me)\s*(de |d'|to )?/i, "").replace(/\s*(demain|tomorrow|today|aujourd'hui)?\s*(à|at)?\s*\d{1,2}\s*(h|:)\s*(\d{2})?.*$/i, "").trim() || text, day = /demain|tomorrow/i.test(text) ? "Tomorrow" : "Today";
        B().follows.push({ id: "f" + Date.now(), kind: "reminder", title: what[0].toUpperCase() + what.slice(1), say: `${day} at ${t}` }); say({ it: fr ? `Je te le rappelle ${day === "Today" ? "" : "demain "}à ${t}.` : `I will remind you ${day.toLowerCase()} at ${t}.` }); }
      else if (/pr[ée]viens|surveille|dis-moi quand|tell me when|watch/i.test(text)) say({ id: "m" + Date.now(), form: text.replace(/^(pr[ée]viens[- ]moi|dis-moi|surveille|tell me|watch)\s*(quand|si|when|if)?\s*/i, "") });
      else say({ it: fr ? "Dans ce prototype, je sais seulement noter un rappel avec une heure, ou suivre une page." : "In this prototype I only note a reminder with its time, or follow a page." });
      P.draw(); end(); }, 700); };
  const started = (title, text) => { const id = "n" + Date.now(); D.T.unshift({ id, title: P.named(text), project: "uwui", agent: "claude", state: "works", at: Date.now(), line: `Started by ${B().name}` }); return id; };

  const answer = ACT.answer; ACT.answer = (v) => { const [id, word] = v.split(":"), w = D.WAITS.find((y) => y.id === id); if (!w.bot) return answer(v); S.waits = S.waits.filter((y) => y !== id); const m = B().items.find((y) => y.ask === id), yes = word !== "Declined", text = document.querySelector(`[data-field="req-${id}"]`)?.value.trim() || w.text;
    if (yes) { w.text = text; const t = started(w.title, text); m.did = ["Thread started in uwui", t]; feel("joy", 1800); B().follows.push({ id: "f" + t, kind: "thread", title: thread(t).title, say: "At work", at: Date.now(), ref: t }); } else m.did = ["Not sent"]; P.toast(m.did[0]); P.draw(); };
  Object.assign(ACT, {
    bot: () => { x.here(); B().fresh = 0; if (S.bside === undefined) S.bside = innerWidth > 1240 ? "follows" : ""; set({ place: "bot", over: "", mini: "", cap: "" }); },
    bside: (v) => set({ bside: v, blast: v || S.bside }), whyof: (v) => set({ whyof: S.whyof === v ? "" : v }), level: (v) => { B().level = +v; P.draw(); },
    lessof: (id) => { B().items.find((m) => m.id === id).did = ["Noted. Fewer ideas about the order of your threads"]; P.draw(); },
    botpause: () => { B().paused = !B().paused; P.draw(); }, botstop: (id) => { const f = B().follows.find((y) => y.id === id); B().follows = B().follows.filter((y) => y !== f); P.toast(`No longer follows: ${f.title}`); P.draw(); },
    botface: (k) => { B().face = k; feel("joy", 900); P.draw(); }, trust: (id) => { const b = B(); b.trust = b.trust.includes(id) ? b.trust.filter((y) => y !== id) : [...b.trust, id]; P.draw(); }, meet: () => { B().on = true; feel("joy", 1800); ACT.bot(); document.querySelector(".cmp textarea")?.focus(); }, botoff: () => { B().on = false; P.draw(); },
    unfollow: () => { B().items = B().items.filter((m) => m.form === undefined); P.draw(); },
  });
  document.addEventListener("input", (e) => { if (e.target.id === "botname" && e.target.value.trim()) { B().name = e.target.value.trim(); P.draw(); } });
  return { talk, panel, row, rail, page, none, face, heard,
    pick: (k, v) => { B()[k] = v; },
    submit: () => { const u = document.getElementById("bf-u"), w = document.getElementById("bf-w").value.trim(); if (!u.value.trim()) return u.focus(); const host = u.value.trim().replace(/^https?:\/\//, ""); B().items = B().items.filter((m) => m.form === undefined); B().follows.push({ id: "f" + Date.now(), kind: "page", title: w || host, say: host, at: Date.now() }); say({ sys: `Follows ${host}, every hour.` }); P.draw(); } };
};
