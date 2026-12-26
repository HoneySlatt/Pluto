// What stands between a request and its answer. An answer can run a command on the owner's machine, so none is given
// by accident: not by a key meant for a field, a double press, or a card that has just taken the place of another.
window.ASKS = (x) => {
  const { S, ACT, D, thread, set } = P, WAKE = 600, born = new WeakMap(), ended = new WeakSet();
  let shown = "", moved = 0, known = null, after = null;
  const cards = () => [...document.querySelectorAll(".req:not([data-leaving])")], idOf = (c) => c.dataset.k.slice(4);

  // The whole of what is allowed has been on screen: every line of it, not its last one alone.
  const read = new WeakMap(), slice = (el) => { const b = el.getBoundingClientRect(); let top = 0, end = innerHeight; for (let p = el.parentElement; p; p = p.parentElement) if (getComputedStyle(p).overflowY !== "visible") { const r = p.getBoundingClientRect(); top = Math.max(top, r.top); end = Math.min(end, r.bottom); } return [Math.max(0, top - b.top), Math.min(b.height, end - b.top), b.height]; };
  const look = () => { for (const c of cards()) { const what = c.querySelector("[data-what]"); if (!what) { ended.add(c); continue; } const [from, to, all] = slice(what), had = read.get(c) || 0; if (all && to > had && from <= had + 1) read.set(c, to); if (all && (read.get(c) || 0) >= all - 1) ended.add(c); } };
  for (const on of ["scroll", "resize"]) addEventListener(on, look, { capture: true, passive: true });

  const mount = () => {
    const now = performance.now(), l = cards(), ids = l.map(idOf).join();
    for (const c of l) if (!born.has(c)) born.set(c, now);
    if (ids !== shown) { if (shown) moved = now; shown = ids; if (!P.calm()) for (const c of l) c.querySelector("footer")?.animate([{ opacity: .45 }, { opacity: 1 }], { duration: WAKE, easing: "ease-in" }); }
    look();
    // Once one is answered, the next one has the focus: no way to go again through the page.
    if (after !== null) { const to = l[Math.min(after, l.length - 1)]; after = null; if (to) { to.focus({ preventScroll: true }); to.scrollIntoView({ block: "nearest" }); } }
    // Said once, politely, to a screen reader.
    const all = x.every(); if (known) for (const w of all) if (!known.has(w.id)) voice.textContent = `${w.by || "An agent"}: ${w.title} ${all.length} wait for you.`; known = new Set(all.map((w) => w.id));
  };
  const voice = Object.assign(document.createElement("div"), { className: "vh", role: "status" }); document.body.append(voice);

  addEventListener("click", (e) => { const b = e.target.closest?.("[data-act=answer]"), c = b?.closest(".req"); if (!c) return;
    const no = () => { e.preventDefault(); e.stopImmediatePropagation(); };
    if (e.detail > 1 || performance.now() - Math.max(born.get(c) ?? Infinity, moved) < WAKE) return no();
    const key = c.querySelector("input[type=password]"); if (key && !key.value.trim() && !/:Declined$/.test(b.dataset.v)) { no(); return key.focus(); }
    look(); if (!ended.has(c) && !/:Declined$/.test(b.dataset.v)) { no(); const what = c.querySelector("[data-what]"), box = scroller(what), left = what.getBoundingClientRect().top + (read.get(c) || 0) - Math.max(0, box.getBoundingClientRect().top); box.scrollBy({ top: Math.max(40, left - 24), behavior: P.calm() ? "auto" : "smooth" }); P.toast("Read it to its end first. There is more below"); return P.draw(); }
    after = c.closest(".cap") ? null : cards().indexOf(c); }, true);

  const scroller = (el) => { for (let p = el.parentElement; p; p = p.parentElement) if (/auto|scroll/.test(getComputedStyle(p).overflowY) && p.scrollHeight > p.clientHeight) return p; return document.scrollingElement; };
  // Allowing takes two keys at once, so that words typed outside a field never do it.
  addEventListener("keydown", (e) => { const c = document.activeElement?.closest?.(".req"); if (e.key !== "Enter" || !(e.ctrlKey || e.metaKey) || !c) return; e.preventDefault(); e.stopImmediatePropagation(); if (!e.repeat) c.querySelector(".main:not(:disabled)")?.click(); }, true);
  // What asks for a second press does not take a double click for one.
  const TWICE = "prmerge unme tpdel seall".split(" "); let first = ["", 0];
  addEventListener("click", (e) => { const b = e.target.closest?.("[data-act]"); if (!b || !TWICE.includes(b.dataset.act)) return; const id = b.dataset.act + b.dataset.v, now = performance.now(), again = id === first[0] && now - first[1] < WAKE; first = [id, now]; if (again || e.detail > 1) { e.preventDefault(); e.stopImmediatePropagation(); } }, true);

  // A goes to the request. Digits, J and K belong to the request that has the focus.
  const key = (e) => { const k = e.key.toLowerCase(), l = cards(), c = document.activeElement?.closest?.(".req"); if (!l.length) return false;
    if (k === "a") { if (e.repeat || c) return true; l[0].focus({ preventScroll: true }); l[0].scrollIntoView({ block: "nearest" }); return true; }
    if (c && /^[1-9]$/.test(k)) { const g = [...c.querySelectorAll(".opts")], o = (g.find((y) => !y.querySelector("[aria-checked=true]")) || g.at(-1))?.querySelectorAll(".opt")[k - 1]; if (g.length) { o?.click(); return true; } }
    if ((k === "j" || k === "k") && S.place === "waits") { const i = l.indexOf(c), to = l[c ? Math.max(0, Math.min(l.length - 1, i + (k === "j" ? 1 : -1))) : 0]; to.focus({ preventScroll: true }); to.scrollIntoView({ block: "nearest" }); return true; }
    return false; };

  // "Do this instead" keeps the request above the field until the words are sent: they are its answer.
  S.instead = {};
  ACT.instead = (v) => { const w = D.WAITS.find((y) => y.id === v); if (!w.thread) return; S.instead[w.thread] = v; set({ place: "code", open: w.thread, over: "" }); document.querySelector(".cmp textarea")?.focus(); };
  ACT.uninstead = (id) => { delete S.instead[id]; P.draw(); };
  const instead = (key) => { const w = S.instead[key] && S.waits.includes(S.instead[key]) && D.WAITS.find((y) => y.id === S.instead[key]); return w || null; };
  const chips = window.CHIPS; window.CHIPS = (key) => { const w = instead(key); return (w ? `<div class="chips"><span class="chip" data-k="in-${w.id}">${P.ic("corner-up-right")}<span class="ell">Instead of: ${P.esc(w.title.replace(/\?$/, ""))}</span><button data-act="uninstead" data-v="${key}" aria-label="Answer it another way">${P.ic("x")}</button></span></div>` : "") + chips(key); };
  const send = ACT.send; ACT.send = (key) => { const w = instead(key), text = (S.draft[key] || "").trim(); if (w && text && !window.LOST?.()) { delete S.instead[key]; S.waits = S.waits.filter((y) => y !== w.id); Object.assign(thread(key), { state: "rest" }); (S.notes[key] ||= []).push(`${w.title.replace(/\?$/, "").trim()}: Do something else`); send(key); return Object.assign(thread(key), { state: "works", at: Date.now(), line: "Reading what you wrote" }), P.draw(); } return send(key); };

  // Without the server nothing that it would do can be said done.
  // What only shows, writes in a field or touches this window goes on. All the rest is refused, an act added later included.
  const FREE = new Set(`none undo end place open chat side over close cite copy fold theme set palette model access file link signin begin fopen fback fdir fline fsay shtab shfocus cp qrm tpname kid askside gittab gitpage propen issue flowtab flowat flowsee
    drange dtape dashout dash dsel dshow dsort psettings pjgo pjfold art dir version wide compare studio tab panel marking unmark buildin exportas artifacts newdesign make mkplan mkset flt scheduled task kind kdall bot bside whyof me ancopy ansay find fndx fndgo dscope turnfiles dread0 dline
    rvgive rvall rvdrop rvx msedit mscancel msver zoom planfix msquote mscopy msunquote msaside mstable mskeep msgo sgtake mopick moseveral momany napask lkask deep fast mention ask unfile attach upload temp liveback hang mute rekey settings pjacts leave flip choose instead uninstead send cur shut unmini
    project fresh within slim lists newproject npway run ponly tpwhere tpfrom cmsee cmapart webtab pfold pfgo pfpair howto may`.split(/\s+/));
  addEventListener("click", (e) => { const b = e.target.closest?.("[data-act]"); if (!b || !window.LOST?.() || FREE.has(b.dataset.act) || b.dataset.act === "tpdel" && S.sure !== b.dataset.v) return; e.preventDefault(); e.stopImmediatePropagation(); P.toast("Nothing was done: Pluto's server does not answer"); P.draw(); }, true);
  return { key, mount };
};
