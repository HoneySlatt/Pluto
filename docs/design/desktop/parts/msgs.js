// What stands under each message, and what one does with a piece of it: its hour, a copy, a change, another try, a copy of the
// conversation from there, a quotation, an image seen large, the output of a command, the way through a long thread.
window.MSGS = (x) => {
  const { D, S, ACT, ic, esc, set, thread } = P, conv = () => (S.place === "chat" ? S.chat : S.open), two = (n) => String(n).padStart(2, "0");

  // --- When ---------------------------------------------------------------------------------------------------------
  const MONTH = "January February March April May June July August September October November December".split(" "), WEEK = "Sunday Monday Tuesday Wednesday Thursday Friday Saturday".split(" ");
  const hour = (ms) => { const d = new Date(ms), h = d.getHours(); return x.val("Hours", "As the system") === "12 h" ? `${h % 12 || 12}:${two(d.getMinutes())} ${h < 12 ? "AM" : "PM"}` : `${two(h)}:${two(d.getMinutes())}`; };
  // Today the hour is enough. It never counts the seconds since: nothing is drawn while one reads.
  const when = (ms) => { const d = new Date(ms), t = new Date(), days = Math.round((new Date(t.getFullYear(), t.getMonth(), t.getDate()) - new Date(d.getFullYear(), d.getMonth(), d.getDate())) / 864e5); return `${days < 1 ? "" : days === 1 ? "Yesterday, " : days < 7 ? WEEK[d.getDay()] + ", " : `${d.getDate()} ${MONTH[d.getMonth()].slice(0, 3)}, `}${hour(ms)}`; };
  const whole = (ms, by) => { const d = new Date(ms); return `${WEEK[d.getDay()]} ${d.getDate()} ${MONTH[d.getMonth()]} ${d.getFullYear()}, ${hour(ms)}${by ? `. ${by}` : ""}`; };
  const time = (ms, by) => (ms ? `<time class="hr9" title="${esc(whole(ms, by))}">${when(ms)}</time>` : "");
  const spent = (t) => { const m = (t.facts?.time || "").match(/(?:(\d+) h)?\s*(?:(\d+) min)?\s*(?:(\d+) s)?/) || []; return ((+m[1] || 0) * 3600 + (+m[2] || 0) * 60 + (+m[3] || 0)) * 1e3 || 9e4; };
  const hours = (th, t, i, n) => { const end = th.at - (n - 1 - i) * 47 * 6e4; return t.live ? [th.at, 0] : [end - spent(t), end]; };
  const SENT = {}; const sentAt = (id, i) => { const l = (SENT[id] ??= []), n = P.saidIn(id).length; l.length = Math.min(l.length, n); while (l.length < n) l.push(Date.now()); return l[i]; };

  // --- Under a message ------------------------------------------------------------------------------------------------
  const ib = (icon, label, act, v, off) => `<button class="ib s" data-act="${act}" data-v="${esc(v)}" aria-label="${label}" title="${label}"${off ? " disabled" : ""}>${ic(icon)}</button>`;
  const words = (text) => { const l = text.split("\n"), q = []; while (l[0]?.startsWith("> ")) q.push(l.shift().slice(2)); return `${q.map((y) => `<q>${esc(y)}</q>`).join("")}${esc(l.join("\n").trim())}`; };
  // Yours: the hour, a copy, and a change. o: { at, k (a turn of a chat, changed in place), back (a turn of a thread), files }
  const you = (text, o = {}) => { if (edit?.k && edit.k === o.k) return changing();
    return `<div class="said9">${(o.files || []).length ? `<div class="fl9">${o.files.map(clip).join("")}</div>` : ""}<div class="you">${words(text)}</div><div class="ms9">${time(o.at)}${ib("copy", "Copy", "copy", text)}${o.back || (o.k ? ib("pencil", "Change it, and ask again", "msedit", o.k) : "")}</div></div>`; };
  // The agent's: a copy, the voice, another try, a copy of the conversation that goes on from there, the hour.
  const again = (k, by) => { const id = "ag-" + k, on = S.over === id; return `<span class="has"><button class="ib s" data-act="over" data-v="${id}" aria-expanded="${on}" aria-label="Try again" title="Try again">${ic("rotate-cw")}</button>${on ? `<div class="pop dn lf9" data-k="ag9" role="menu"><h5>Answer again with</h5>${x.models().map(([a, m, b]) => `<button class="mi" role="menuitem" data-act="msagain" data-v="${k}:${a}:${esc(m)}">${ic(b, "brand")}<span>${esc(m)}</span><span class="sp"></span>${m === by ? "<small>The same</small>" : ""}</button>`).join("")}</div>` : ""}</span>`; };
  const under = (i, o = {}) => { const v = o.k && VERS[o.k], id = conv() + i;
    return `<div class="ans0${o.last ? " last9" : ""}">${v?.l.length > 1 ? `<span class="vr9">${ib("chevron-left", "The version before", "msver", o.k + ":-1", !v.at)}<span aria-label="Version ${v.at + 1} of ${v.l.length}">${v.at + 1} / ${v.l.length}</span>${ib("chevron-right", "The next version", "msver", o.k + ":1", v.at === v.l.length - 1)}</span>` : ""}${ib("copy", "Copy the answer", "ancopy", i)}${S.saying === id ? ib("stop-square", "Stop reading", "ansay", i) : ib("volume-2", "Read it aloud", "ansay", i)}${o.k ? again(o.k, o.by) : ""}${o.fork === false ? "" : ib("git-fork", "Go on from here, in a copy", "msfork", i)}${time(o.at, o.by && `Answered by ${o.by}`)}</div>`; };
  const brief = (text, at) => `<div class="ans0 last9">${ib("copy", "Copy", "copy", text)}${time(at)}</div>`;

  // --- A turn of a chat: changed in place, answered again, each version kept -----------------------------------------------
  const VERS = {}; let edit = null; const wait = {};
  const changing = () => `<form class="ed9" data-k="ed9" data-form="msed"><textarea id="msed" class="msg" rows="2" aria-label="Your message" data-v="${esc(edit.text)}">${esc(edit.text)}</textarea><footer><small>The first version is kept.</small><span class="sp"></span><button type="button" class="bt quiet" data-act="mscancel">Cancel</button><button class="bt main">Send</button></footer></form>`;
  const turn = (k, base) => { const v = (VERS[k] ??= { at: 0, l: [base] }); if (v.at === 0) v.l[0] = base; return v.l[v.at]; };
  const answer = (k, ask, by) => { const v = VERS[k], base = v.l[0]; v.l.push({ ask, by, at: Date.now(), asked: ask === v.l[v.at].ask ? v.l[v.at].asked : Date.now(), wait: 1 }); v.at = v.l.length - 1; const mine = v.l[v.at]; clearTimeout(wait[k]);
    wait[k] = setTimeout(() => { Object.assign(mine, { wait: 0, at: Date.now(), ...(x.second(k, mine) || { head: base.head, body: base.body }) }); P.draw(); }, 1300); set({ over: "" }); };
  Object.assign(ACT, {
    msedit: (k) => { edit = { k, text: turn(k, VERS[k].l[0]).ask }; set({ over: "" }); const f = document.getElementById("msed"); f?.focus(); f?.setSelectionRange(f.value.length, f.value.length); }, mscancel: () => { edit = null; P.draw(); },
    msver: (v) => { const i = v.lastIndexOf(":"), w = VERS[v.slice(0, i)]; w.at = Math.max(0, Math.min(w.l.length - 1, w.at + +v.slice(i + 1))); P.draw(); },
    msagain: (v) => { const [, k, , m] = v.match(/^(.*?:\d+):(\w+):(.*)$/); answer(k, VERS[k].l[VERS[k].at].ask, m); },
    msfork: (i) => { if (S.place === "chat") { const c = D.CHATS.find((y) => y.id === S.chat), n = { ...c, id: "n" + Date.now(), title: c.title + ", copy", at: Date.now(), day: "Today", like: c.like || c.id, from: c.id }; D.CHATS.unshift(n); for (const w in WITH) if (w.startsWith(c.id + ":")) WITH[n.id + w.slice(c.id.length)] = WITH[w]; S.said[n.id] = [...P.saidIn(c.id)]; ACT.chat(n.id); } else { const t = thread(S.open), n = { ...t, id: "n" + Date.now(), title: t.title + ", copy", state: "rest", line: t.line, like: t.like || t.id, upto: +i, from: "", copied: t.id, pin: false, paused: "" }; D.T.unshift(n); ACT.open(n.id); } P.toast("A copy that goes on from here. The first one stays as it is"); P.draw(); },
  });
  const sendEdit = () => { const f = document.getElementById("msed"), text = f.value.trim(), k = edit.k; if (!text) return f.focus(); const same = text === VERS[k].l[VERS[k].at].ask; edit = null; if (same) return P.draw(); answer(k, text, VERS[k].l[VERS[k].at].by); };
  document.addEventListener("input", (e) => { if (e.target.id === "msed" && edit) { edit.text = e.target.value; e.target.style.height = "auto"; e.target.style.height = e.target.scrollHeight + "px"; } });
  document.addEventListener("submit", (e) => { if (e.target.dataset.form === "msed") { e.preventDefault(); e.stopImmediatePropagation(); sendEdit(); } }, true);
  document.addEventListener("keydown", (e) => { if (e.target.id !== "msed") return; if (e.key === "Enter" && !e.shiftKey) { e.preventDefault(); e.stopImmediatePropagation(); sendEdit(); } if (e.key === "Escape") { e.preventDefault(); e.stopImmediatePropagation(); ACT.mscancel(); } }, true);
  const copied = (t) => (t?.copied || (t?.from && D.CHATS.includes(t)) ? `<p class="frk9">${ic("git-fork")}<span>Goes on from</span><button class="lk" data-act="${t.copied ? "open" : "chat"}" data-v="${t.copied || t.from}">${esc((thread(t.copied) || D.CHATS.find((c) => c.id === t.from))?.title || "a conversation that was deleted")}</button></p>` : "");

  // --- What a command said ----------------------------------------------------------------------------------------------------
  const steps = (list) => `<ol class="steps">${list.map(([i, a, b, runs]) => (runs ? `<li class="rn9">${ic(i)}<button data-act="set" data-v="ran:${S.ran === a ? "" : esc(a)}" aria-expanded="${S.ran === a}"><span>${a}</span><small>${b}</small>${ic("chevron-right", "ch")}</button>${S.ran === a ? `<div class="ru9">${runs.map(([cmd, took, out, bad], n) => `<section><header><code>${esc(cmd)}</code><span class="sp"></span><small${bad ? ' class="bad"' : ""}>${bad ? `code ${bad}, ` : ""}${took}</small>${ib("copy", "Copy what it said", "copy", out)}${ib("play", "Run it again, in the terminal", "tprun", cmd)}</header><pre>${esc(out)}</pre></section>`).join("")}</div>` : ""}</li>` : `<li>${ic(i)}<span>${a}</span><small>${b}</small></li>`)).join("")}</ol>`;

  // --- A plan, before the work: you agree, you change it, or it starts elsewhere ---------------------------------------------------
  const plan = (t) => { const p = t.planned; if (!p) return ""; return `<section class="pn0" data-k="pn-${t.id}"><header><b>The plan</b><span class="sp"></span>${p.ok ? `<small>${ic("check")}You agreed</small>` : ib("copy", "Copy the plan", "copy", p.l.map((y, i) => `${i + 1}. ${y}`).join("\n"))}</header><ol>${p.l.map((y) => `<li>${esc(y)}</li>`).join("")}</ol>${p.ok ? "" : `<footer><button class="bt main" data-act="plango" data-v="${t.id}">Do it</button><button class="bt" data-act="planelse" data-v="${t.id}">In a new thread</button><span class="sp"></span><button class="bt quiet" data-act="planfix">Change something…</button></footer>`}</section>`; };
  Object.assign(ACT, {
    plango: (id) => { const t = thread(id); t.planned.ok = 1; Object.assign(t, { state: "works", at: Date.now(), line: `1/${t.planned.l.length} ${t.planned.l[0]}` }); P.draw(); }, planfix: () => { const f = document.querySelector(".cmp textarea"); f.placeholder = "What should change in the plan?"; f.focus(); },
    planelse: (id) => { const t = thread(id), n = { ...t, id: "n" + Date.now(), state: "works", at: Date.now(), line: `1/${t.planned.l.length} ${t.planned.l[0]}`, planned: { ...t.planned, ok: 1 }, copied: t.id }; t.state = "rest"; D.T.unshift(n); ACT.open(n.id); },
  });
  const plans = (id, change) => setTimeout(() => { const t = thread(id); if (!t || t.planned) return; t.planned = { l: [change ? "Start from what you just asked to change" : "Read what exists, and what depends on it", "Write a test that fails", "Change it, in the smallest number of files", "Run every check, then sum up"] }; Object.assign(t, { state: S.open === id && S.place === "code" ? "rest" : "unread", line: "Its plan waits for your word" }); P.draw(); if (S.place === "code" && S.open === id) ACT.end(); }, 1600);

  // --- Files with a message, images seen large -------------------------------------------------------------------------------------
  const PICS = {}, WITH = {}; const clip = (n) => (PICS[n] ? `<button class="im9" data-act="zoom" data-v="${esc(n)}" aria-label="See ${esc(n)}"><img src="${PICS[n]}" alt="${esc(n)}"></button>` : `<span class="chip">${ic("file-text")}<span class="ell">${esc(n)}</span></span>`);
  ACT.zoom = (n) => set({ over: "zoom", zoom: n });
  const large = () => { if (S.over !== "zoom" || !PICS[S.zoom]) return ""; const l = Object.keys(PICS), i = l.indexOf(S.zoom); return `<div class="veil zm9" data-k="zm" data-out="140" data-act="close"><img src="${PICS[S.zoom]}" alt="${esc(S.zoom)}"><footer><span class="ell">${esc(S.zoom)}</span>${l.length > 1 ? `<small>${i + 1} / ${l.length}</small>` : ""}<button class="ib s" data-act="close" aria-label="Close" title="Close">${ic("x")}</button></footer></div>`; };
  addEventListener("keydown", (e) => { if (S.over !== "zoom" || !/^Arrow(Left|Right)$/.test(e.key)) return; e.preventDefault(); e.stopImmediatePropagation(); const l = Object.keys(PICS), i = l.indexOf(S.zoom); set({ zoom: l[(i + (e.key === "ArrowRight" ? 1 : l.length - 1)) % l.length] }); }, true);

  // --- A piece of the text: quoted in the message, asked about beside, copied ---------------------------------------------------------
  const QUOTE = {}; let held = ""; const bar = Object.assign(document.createElement("div"), { className: "qt9", hidden: true, role: "toolbar", ariaLabel: "The text you chose" });
  bar.innerHTML = [["quote", "Quote", "msquote"], ["message-circle", "Ask beside", "msaside"], ["copy", "Copy", "mscopy"]].map(([i, n, a]) => `<button class="tx" data-act="${a}">${ic(i)}<span>${n}</span></button>`).join(""); document.body.append(bar);
  const offer = () => { const s = getSelection(), text = s?.toString().trim().replace(/\s*\n\s*/g, " "), at = s?.anchorNode?.parentElement?.closest(".talk .turn .md,.talk .turn .lead0,.talk .turn h2,.b-say"); if (!text || !at || s.isCollapsed) { bar.hidden = true; return; }
    held = text; const r = s.getRangeAt(0).getBoundingClientRect(); bar.hidden = false; const w = bar.offsetWidth, top = r.top - 46; bar.style.left = `${Math.max(8, Math.min(innerWidth - w - 8, r.left + r.width / 2 - w / 2))}px`; bar.style.top = `${top < 60 ? r.bottom + 8 : top}px`; };
  document.addEventListener("pointerup", (e) => { if (!bar.contains(e.target)) setTimeout(offer); }); document.addEventListener("keyup", (e) => { if (e.shiftKey || e.key === "Shift") offer(); }); document.addEventListener("selectionchange", () => { if (getSelection()?.isCollapsed) bar.hidden = true; }); document.addEventListener("scroll", () => { bar.hidden = true; }, true);
  bar.addEventListener("pointerdown", (e) => e.preventDefault()); // the text stays chosen until the button acts
  const away = () => { bar.hidden = true; getSelection()?.removeAllRanges(); };
  Object.assign(ACT, { msquote: () => { (QUOTE[conv()] ??= []).push(held); away(); P.draw(); document.querySelector(".cmp textarea")?.focus(); }, mscopy: () => { ACT.copy(held); away(); }, msunquote: (v) => { const i = v.lastIndexOf(":"); QUOTE[v.slice(0, i)].splice(+v.slice(i + 1), 1); P.draw(); },
    msaside: () => { const text = held; away(); ACT.askside(); S.draft.aside = `> ${text}\n`; P.draw(); const f = document.querySelector('[data-field="aside"]'); if (f) { f.value = S.draft.aside; f.dispatchEvent(new Event("input", { bubbles: true })); f.focus(); } } });
  const chips = window.CHIPS; window.CHIPS = (key) => (chips?.(key) || "") + (QUOTE[key]?.length ? `<div class="chips">${QUOTE[key].map((t, i) => `<span class="chip" data-k="qt-${i}">${ic("quote")}<span class="ell" title="${esc(t)}">${esc(t)}</span><button data-act="msunquote" data-v="${key}:${i}" aria-label="Take out this quotation">${ic("x")}</button></span>`).join("")}</div>` : "");
  const flush = (key) => { const l = QUOTE[key], text = (S.draft[key] || "").trim(); if (l?.length && text) { S.draft[key] = `${l.map((t) => `> ${t}`).join("\n")}\n${text}`; QUOTE[key] = []; } };

  // A table goes to a spreadsheet as cells, and anywhere else as Markdown.
  ACT.mstable = (v, el) => { const t = (el || document.activeElement).closest(".tbl9")?.querySelector("table"); if (!t) return; const rows = [...t.rows].map((r) => [...r.cells].map((c) => c.innerText.trim())), md = rows.map((r) => `| ${r.join(" | ")} |`); md.splice(1, 0, `|${rows[0].map(() => " --- ").join("|")}|`);
    try { navigator.clipboard.write([new ClipboardItem({ "text/html": new Blob([t.outerHTML], { type: "text/html" }), "text/plain": new Blob([md.join("\n")], { type: "text/plain" }) })]).catch(() => {}); } catch { navigator.clipboard?.writeText(md.join("\n")).catch(() => {}); } P.toast("The table is copied"); P.draw(); };
  ACT.mskeep = (v) => { const i = v.indexOf(":"), a = document.createElement("a"); a.href = URL.createObjectURL(new Blob([v.slice(i + 1)])); a.download = v.slice(0, i); a.click(); URL.revokeObjectURL(a.href); P.toast(`${v.slice(0, i)} is in your downloads`); P.draw(); };

  // --- The way through a long conversation: a mark for each of your messages ----------------------------------------------------------------
  const mine = () => [...document.querySelectorAll(".talk .scroll .said9")];
  const rail = () => (S.marks?.length > 2 ? `<nav class="ol9" data-k="ol9" aria-label="Your messages">${S.marks.map((t, i) => `<button data-act="msgo" data-v="${i}"><i></i><span class="ell">${esc(t)}</span></button>`).join("")}</nav>` : "");
  ACT.msgo = (i) => mine()[+i]?.scrollIntoView({ block: "start", behavior: P.calm() ? "auto" : "smooth" });
  const step = (d) => { const box = document.querySelector(".talk .scroll"), l = mine(); if (!box || !l.length) return; const y = box.getBoundingClientRect().top, at = l.map((e) => e.getBoundingClientRect().top - y); const i = d > 0 ? at.findIndex((v) => v > 40) : at.findLastIndex((v) => v < -8); if (i >= 0) ACT.msgo(i); else box.scrollTo({ top: d > 0 ? box.scrollHeight : 0, behavior: P.calm() ? "auto" : "smooth" }); };
  addEventListener("keydown", (e) => { if ((e.ctrlKey || e.metaKey) && (e.key === "ArrowUp" || e.key === "ArrowDown") && ["code", "chat"].includes(S.place) && !(S.draft[conv()] || "").trim() && !S.over) { e.preventDefault(); e.stopImmediatePropagation(); step(e.key === "ArrowUp" ? -1 : 1); } }, true);
  const mount = () => { const l = mine().map((e) => e.querySelector(".you")?.innerText.trim().slice(0, 80) || "…"); if (l.join("\n") !== (S.marks || []).join("\n")) { const had = S.marks?.length > 2; S.marks = l; if (had || l.length > 2) queueMicrotask(P.draw); } };

  window.YOU = you; window.BRIEF = brief;
  return { flush, you, under, brief, time, when, hours, sentAt, turn, steps, plan, plans, copied, large, rail, mount, words, PICS, WITH, clip };
};
