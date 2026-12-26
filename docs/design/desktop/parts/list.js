// The list, for those who have many conversations: several chosen at once, a card under the pointer, put away until a chosen time,
// chats kept behind a password. And the one search, which reads what was said and what the files hold.
window.LISTS = (x) => {
  const { D, S, ACT, ic, esc, set, thread } = P, flat = (t) => t.toLowerCase().normalize("NFD").replace(/[\u0300-\u036f]/g, "");

  // --- Several at once: Ctrl or Shift and a click -----------------------------------------------------------------------------------
  let last = ""; const sel = () => (S.sel || []).filter((id) => thread(id) || D.CHATS.some((c) => c.id === id));
  document.addEventListener("click", (e) => { const r = e.target.closest?.("[data-row]"); if (!r) return; const id = r.dataset.row; if (!(e.ctrlKey || e.metaKey || e.shiftKey)) { last = id; if (sel().length) S.sel = []; return; }
    e.preventDefault(); e.stopImmediatePropagation(); const l = [...document.querySelectorAll("[data-row]")].map((y) => y.dataset.row), have = sel();
    if (e.shiftKey && l.includes(last)) { const [a, b] = [l.indexOf(last), l.indexOf(id)].sort((p, q) => p - q); S.sel = [...new Set([...have, ...l.slice(a, b + 1)])]; } else { S.sel = have.includes(id) ? have.filter((y) => y !== id) : [...have, id]; last = id; } P.draw(); }, true);
  addEventListener("keydown", (e) => { if (e.key === "Escape" && sel().length && !S.over) { e.preventDefault(); e.stopImmediatePropagation(); S.sel = []; P.draw(); } }, true);
  const bar = () => { const n = sel().length; if (!n) return ""; const b = (i, t, a, v = "") => `<button class="ib s" data-act="${a}" data-v="${v}" aria-label="${t}" title="${t}">${ic(i)}</button>`, code = sel().some((id) => thread(id));
    return `<div class="se9" data-k="se9" role="toolbar" aria-label="${n} chosen"><b>${n} chosen</b><span class="sp"></span>${code ? b("circle-check", "Mark as read", "seall", "read") + b("alarm-clock", "Put away until tomorrow", "seall", "nap") + b("archive", "Archive", "seall", "arch") : b("trash-2", "Delete", "seall", "del")}${b("x", "Choose none", "seall", "none")}</div>`; };
  ACT.seall = (how) => { const ids = sel(), n = ids.length, held = { T: D.T, CHATS: D.CHATS, waits: S.waits, open: S.open, place: S.place, chat: S.chat }, was = ids.map((id) => thread(id)).filter(Boolean).map((t) => [t, t.state, t.nap]); S.sel = []; if (how === "none") return P.draw(); const l = was.map((y) => y[0]);
    if (how === "read") for (const t of l) if (t.state === "unread") t.state = "rest"; if (how === "nap") for (const t of l) { t.nap = true; t.napped = "Tomorrow"; }
    if (how === "arch" || how === "del") { D.T = D.T.filter((t) => !ids.includes(t.id)); D.CHATS = D.CHATS.filter((c) => !ids.includes(c.id)); S.waits = S.waits.filter((w) => !ids.includes(D.WAITS.find((y) => y.id === w)?.thread)); if (S.place === "code" && ids.includes(S.open)) ACT.fresh("code"); if (S.place === "chat" && ids.includes(S.chat)) ACT.fresh("chat"); }
    P.toast(`${n} ${{ read: "marked as read", nap: "put away until tomorrow", arch: "archived", del: "deleted" }[how]}`, () => { D.T = held.T; D.CHATS = held.CHATS; Object.assign(S, { waits: held.waits, open: held.open, place: held.place, chat: held.chat }); for (const [t, s, nap] of was) Object.assign(t, { state: s, nap }); }); P.draw(); };

  // --- A card under the pointer, after half a second. It takes no click and leaves with the pointer. ---------------------------------------------
  const card = Object.assign(document.createElement("div"), { className: "hc9", hidden: true }); document.body.append(card); let wait = 0, on = "";
  const hide = () => { clearTimeout(wait); on = ""; card.hidden = true; };
  document.addEventListener("pointerover", (e) => { const r = e.target.closest?.(".bar-l [data-row]"), id = r?.dataset.row; if (!id || e.pointerType === "touch") return on && hide(); if (id === on) return; hide(); on = id; const t = thread(id); if (!t) return;
    wait = setTimeout(() => { if (on !== id || !r.isConnected || S.over) return; const g = x.git(id), [name, model, brand] = D.AGENTS[t.agent], w = P.waitOf(id), m = x.numbers?.(t);
      card.innerHTML = `<b>${esc(t.title)}</b><p class="${t.state === "failed" ? "bad" : ""}">${P.glyph(t.state)}<span>${esc(w ? w.title : t.line || "At rest")}</span></p><dl><dt>${ic(brand, "brand")}</dt><dd>${esc(t.model || model)}, ${esc(name)}</dd><dt>${ic(g.tree ? "folder-git-2" : "git-branch")}</dt><dd>${esc(g.on)}${g.tree ? ", its own worktree" : ""}</dd>${g.files ? `<dt>${ic("file-diff")}</dt><dd>${g.files} files ${P.nums(g.add, g.del)}, not committed</dd>` : ""}${g.pr ? `<dt>${ic("git-pull-request-arrow")}</dt><dd>Pull request ${g.pr}</dd>` : ""}<dt>${ic("clock")}</dt><dd>${esc(x.when(t.at))}${t.napped ? `. Comes back: ${esc(t.napped.toLowerCase())}` : ""}</dd></dl>`;
      card.hidden = false; const b = r.getBoundingClientRect(), box = r.closest(".bar-l").getBoundingClientRect(); card.style.left = `${box.right + 8}px`; card.style.top = `${Math.max(10, Math.min(innerHeight - card.offsetHeight - 10, b.top - 10))}px`; }, 550); });
  for (const k of ["pointerdown", "keydown", "scroll", "wheel"]) document.addEventListener(k, hide, true); document.addEventListener("pointerleave", hide);

  // --- Put away until: the times chosen in the settings -------------------------------------------------------------------------------------------------
  const naps = (id) => x.naps().map((n) => `<button class="mi" role="menuitem" data-act="napat" data-v="${id}:${n}">${ic("alarm-clock")}<span>${n}</span></button>`).join("");
  ACT.napask = (id) => set({ napask: S.napask === id ? "" : id }); ACT.napat = (v) => { const i = v.indexOf(":"), t = thread(v.slice(0, i)), n = v.slice(i + 1); t.nap = true; t.napped = n; S.napask = ""; set({ over: "" }); P.toast(`Put away: ${n.toLowerCase()}`, () => { t.nap = false; t.napped = ""; }); P.draw(); };

  // --- Chats behind a password: out of the list, out of the search -----------------------------------------------------------------------------------------
  const locked = () => D.CHATS.filter((c) => c.lock), shown = (c) => !c.lock || S.unlocked;
  const vault = () => { const l = locked(); return l.length ? `<section data-k="lk9"><button class="more nap" data-act="lkask" aria-expanded="${!!S.unlocked}">${ic(S.unlocked ? "lock-open" : "lock")}${l.length} locked</button>${S.over === "lkask" ? `<form class="add9" data-k="lkf" data-form="lk9"><input id="lkp" type="password" autocomplete="off" placeholder="Your session's password" aria-label="Your session's password"><kbd>↵</kbd></form>` : ""}${S.unlocked ? l.map((c) => `<button class="row chat${S.place === "chat" && S.chat === c.id ? " on" : ""}" data-k="lk-${c.id}" data-row="${c.id}" data-act="chat" data-v="${c.id}"><span class="ell">${esc(c.title)}</span></button>`).join("") : ""}</section>` : ""; };
  ACT.lkask = () => { if (S.unlocked) { const c = D.CHATS.find((y) => y.id === S.chat); S.unlocked = ""; if (S.place === "chat" && c?.lock) return ACT.fresh("chat"); return P.draw(); } set({ over: "lkask" }); document.getElementById("lkp")?.focus(); };
  ACT.lkchat = (id) => { const c = D.CHATS.find((y) => y.id === id); c.lock = !c.lock; set({ over: "" }); if (c.lock && S.place === "chat" && S.chat === id && !S.unlocked) ACT.fresh("chat"); P.toast(c.lock ? "Locked. It is out of the list and of the search" : "Back in the list", () => { c.lock = !c.lock; }); P.draw(); };
  document.addEventListener("submit", (e) => { if (e.target.dataset.form !== "lk9") return; e.preventDefault(); e.stopImmediatePropagation(); if (!document.getElementById("lkp").value) return; S.unlocked = "1"; set({ over: "" }); }, true);
  document.addEventListener("click", (e) => { if (S.over === "lkask" && e.target.closest("[data-k=lk9]")) e.stopImmediatePropagation(); }, false);

  // --- The one search: what was said, the files, the code -----------------------------------------------------------------------------------------------------
  const bare = (t) => String(t).replace(/<[sx]>.*?<\/[sx]>/g, "").replace(/<[^>]+>/g, "");
  const texts = (b) => (b || []).flatMap(([k, v, r]) => (k === "l" ? v : k === "t" ? [v, ...r].map((y) => y.join(" ")) : k === "code" ? [v.text] : [v])).map(bare);
  const cut = (t, q) => { const i = flat(t).indexOf(q), a = Math.max(0, i - 28); return `${a ? "…" : ""}${t.slice(a, i + 60).replace(/\s+/g, " ")}${i + 60 < t.length ? "…" : ""}`; };
  window.DEEP = (text) => { const q = flat(text.trim()); if (q.length < 2) return []; const out = [];
    const hit = (l, make) => { const t = l.find((y) => y && flat(y).includes(q)); if (t) out.push(make(cut(t, q))); };
    for (const t of D.T) { const turns = x.turnsOf(t); hit([...turns.flatMap((y) => [y.ask, y.head, ...texts(y.body)]), ...P.saidIn(t.id)].filter((y) => y !== t.title), (say) => ({ g: "Said", i: ic("message-square"), t: say, s: t.title, a: "deep:open:" + t.id })); }
    for (const c of D.CHATS.filter(shown)) hit([...(c.id === "c1" ? [D.CHAT.ask, D.CHAT.head, ...texts(D.CHAT.body)] : []), ...P.saidIn(c.id)], (say) => ({ g: "Said", i: ic("message-circle"), t: say, s: c.title, a: "deep:chat:" + c.id }));
    const said = out.splice(0).slice(0, 6), files = D.DIFF.filter((f) => flat(f.path).includes(q)).map((f) => ({ g: "Files", i: ic("file-text"), t: f.path.split("/").pop(), s: f.path, a: "side:changes" })).slice(0, 4);
    const code = D.DIFF.flatMap((f) => f.hunks.flatMap(([, l]) => l.map((y) => [f, y]))).filter(([, y]) => y[0] !== "-" && flat(y[2]).includes(q)).slice(0, 4).map(([f, y]) => ({ g: "Code", i: ic("code-xml"), t: y[2].trim(), s: `${f.path.split("/").pop()}:${y[1]}`, a: "side:changes" }));
    return [...said, ...files, ...code]; };
  ACT.deep = (v) => { const [act, id] = v.split(":"), q = S.q; ACT[act](id); ACT.find(); const f = document.getElementById("fnd"); if (f) { f.value = q; f.dispatchEvent(new Event("input", { bubbles: true })); } };

  return { sel, bar, naps, vault, shown };
};
