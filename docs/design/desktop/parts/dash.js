// The dashboard: a desk for whoever runs many agents at once. What it measures on top, the work of the last hour, every
// agent and subagent in one table that sorts, the ticket of the row chosen, and each operation as it happens.
window.DASH = (x) => {
  const { D, S, ACT, ic, esc, set, glyph, since, thread, waits } = P, MIN = 6e4, N = 60;
  const at = (k) => x.crew.state(k), kids = (t) => x.crew.kids(t.id), works = (t) => kids(t).filter((k) => at(k) === "works"), live = (t) => kids(t).filter((k) => at(k) !== "rest");
  const RANK = { waits: 0, works: 1, failed: 2, unread: 3 }, state = (t) => (t.state !== "waits" && works(t).length ? "works" : t.state), plural = (n, w) => `${n} ${w}${n !== 1 ? "s" : ""}`;
  const k = (n) => (n >= 1e6 ? (n / 1e6).toFixed(2) + "M" : n >= 1e4 ? Math.round(n / 1e3) + "k" : n >= 1e3 ? (n / 1e3).toFixed(1) + "k" : String(Math.round(n)));
  const clock = (ms, s) => new Date(ms).toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit", ...(s ? { second: "2-digit" } : {}) });

  // --- What is measured. Invented here, and steady: the same thread always shows the same hour ---------------------------------
  const M = {}, CHANGED = { t1: [34, 9], t2: [210, 48], t3: [12, 3], t5: [0, 0], t6: [18, 22], t7: [112, 4], t11: [64, 12], t12: [41, 37], t13: [23, 5], s1: [77, 0] };
  const meter = (id, when, st) => { if (M[id]) return M[id]; let r = [...id].reduce((a, c) => (a * 31 + c.charCodeAt(0)) >>> 0, 11) % 2147483646 + 1; const rnd = () => (r = (r * 16807) % 2147483647) / 2147483647, ago = Math.max(0, (Date.now() - when) / MIN), on = Array(N).fill(0);
    const born = /^[nd]\d{10,}$/.test(id), from = st === "works" ? N - 1 - Math.floor(ago) : -1, stop = st === "works" ? N : N - 1 - Math.floor(ago); let burst = 0;
    for (let i = born ? Math.max(0, from) : 0; i < N; i++) { const now = st === "works" && i >= from; if (!now && --burst < -3 - rnd() * 9) burst = 3 + rnd() * 8; const busy = now || (i < Math.min(stop, st === "works" ? from - 3 : N) && burst > 0) || (st !== "works" && i <= stop && i > stop - 6); on[i] = busy ? 700 + rnd() * 3400 : 0; }
    return (M[id] = { on, used: on.reduce((a, b) => a + b, 0) + (born ? 0 : 3e4 + rnd() * 9e4), full: born ? 2 : Math.round(14 + rnd() * 58), add: CHANGED[id]?.[0] || 0, del: CHANGED[id]?.[1] || 0 }); };
  const m = (t) => meter(t.id, t.at, t.state), used = (y) => { const n = parseFloat(y.used); return meter(y.id, y.at, y.state === "works" ? "works" : "rest").kid ??= n * 1e3; };

  // --- The rows -------------------------------------------------------------------------------------------------------------------
  let sort = ["state", 1], show = "", hover = -1;
  const mine = () => D.T.filter((t) => D.PROJECTS[t.project] && !t.nap && state(t) in RANK), loose = () => waits().filter((w) => w && !w.thread);
  const BY = { state: (t) => RANK[state(t)] * 1e14 - (state(t) === "works" ? -t.at : t.at), name: (t) => t.title.toLowerCase(), agent: (t) => D.AGENTS[t.agent][1], time: (t) => -t.at, used: (t) => m(t).used, rate: (t) => (state(t) === "works" ? m(t).on[N - 1] : -1), full: (t) => m(t).full, diff: (t) => m(t).add + m(t).del };
  const rows = () => { const f = BY[sort[0]], l = mine().filter((t) => !show || (show === "end" ? ["failed", "unread"].includes(state(t)) : state(t) === show)); return l.sort((a, b) => (f(a) < f(b) ? -1 : f(a) > f(b) ? 1 : 0) * sort[1]); };
  let was = ""; // the thread whose request is shown: once answered, the ticket goes to the next one
  // What the owner writes to, or is about to answer, stays in front whatever arrives.
  const inUse = () => { const a = document.activeElement, f = a?.dataset?.field, q = a?.closest?.(".tk0 .req")?.dataset.k.slice(4); if (f?.startsWith("dash-")) return f.slice(5); if (q) return waits().find((w) => w?.id === q)?.thread || q; return Object.keys(S.draft).find((y) => y.startsWith("dash-") && S.draft[y]?.trim())?.slice(5); };
  const chosen = () => { if (!S.dsel) S.dsel = inUse() || ""; if (S.dsel?.[0] === "w") { const w = waits().find((y) => y?.id === S.dsel); if (w) return { w }; S.dsel = ""; } let t = S.dsel && mine().find((y) => y.id === S.dsel); if (t && was === t.id && !P.waitOf(t.id)) { t = null; S.dsel = ""; }
    t ||= (!show && sort[0] === "state" ? rows() : [...mine()].sort((a, b) => BY.state(a) - BY.state(b)))[0]; if (!t && loose()[0]) return { w: loose()[0] }; const w = t && P.waitOf(t.id); was = w ? t.id : ""; return t ? { t, w } : {}; };
  const hour = (t) => { const { on } = m(t), s = state(t), n = tall.matches ? 60 : 30, gone = Math.min(n, Math.floor((Date.now() - t.at) / MIN * n / N)); return `<svg class="hr" preserveAspectRatio="none" viewBox="0 0 ${n * 4} 16" aria-hidden="true">${Array.from({ length: n }, (_, i) => { const v = n === N ? on[i] : Math.max(on[i * 2], on[i * 2 + 1]), h = v ? Math.min(16, Math.max(2, v / 4200 * 15)) : 1; return `<rect x="${i * 4}" y="${(16 - h).toFixed(1)}" width="3" height="${h.toFixed(1)}" class="${v ? "v" : s === "waits" && i >= n - gone ? "wt" : "z"}"/>`; }).join("")}</svg>`; };
  const num = (key, v, cls = "") => `<td class="u0 ${cls}" data-flash="${key}">${v}</td>`;
  const diff = (a, d) => (a || d ? `<span class="ad">+${a}</span> <span class="de">−${d}</span>` : `<span class="no">–</span>`);
  const row = (t, on) => { const s = state(t), y = m(t), p = t.id === "t1" && s === "works" && D.MAIN[1].plan;
    return `<tr class="r s-${s}${on ? " on" : ""}" data-k="r-${t.id}" data-pick="${t.id}"><td class="g0">${glyph(s)}</td><td class="nm"><button title="${esc(t.title)}" data-nav data-act="dsel" data-v="${t.id}" aria-pressed="${!!on}">${x.pic(t.project)}<span class="ell">${esc(t.title)}<small class="stamp0">${esc(D.PROJECTS[t.project][0])}</small></span></button></td><td class="now0" title="${esc(t.line)}">${p ? `<em>${p.filter(([z]) => z === "done").length + 1}/${p.length}</em>` : ""}<span>${esc(t.line)}</span></td><td class="ag" title="${esc(D.AGENTS[t.agent][1])}">${ic(D.AGENTS[t.agent][2], "brand")}<span>${esc(D.AGENTS[t.agent][1])}</span></td><td class="hh0">${hour(t)}</td><td class="u0">${since(t.at)}</td>${num("u" + t.id, k(y.used))}${num("r" + t.id, s === "works" ? k(y.on[N - 1]) : `<span class="no">–</span>`, "rt")}<td class="u0 fl0"><i style="--v:${y.full}%"></i>${y.full}%</td>${num("d" + t.id, diff(y.add, y.del), "df0")}</tr>
      ${live(t).map((q) => `<tr class="r kid0 s-${at(q)}" data-k="r-${q.id}" data-pick="${t.id}"><td class="g0"></td><td class="nm"><button data-nav data-act="kid" data-v="${q.id}">${glyph(at(q))}<span class="ell">${esc(q.name)}<small class="stamp0">Subagent</small></span></button></td><td class="now0" title="${esc(q.line)}"><span>${esc(q.line)}</span></td><td class="ag" title="${esc(q.model)}">${x.crew.brand(q)}<span>${esc(q.model)}</span></td><td class="hh0"></td><td class="u0">${since(q.at)}</td>${num("u" + q.id, k(used(q)))}<td class="u0 rt"></td><td class="u0 fl0"></td><td class="u0 df0"></td></tr>`).join("")}`; };
  const free = (w, on) => `<tr class="r s-waits${on ? " on" : ""}" data-k="r-${w.id}" data-pick="${w.id}"><td class="g0">${glyph("waits")}</td><td class="nm"><button data-nav data-act="dsel" data-v="${w.id}" aria-pressed="${!!on}">${ic(P.KIND[w.kind][0])}<span class="ell">${w.title}</span></button></td><td class="now0"><span>${esc(w.bot ? D.BOT.name + " asks" : w.why || "")}</span></td><td class="ag"></td><td class="hh0"></td><td class="u0">${since(w.at)}</td><td class="u0"></td><td class="u0 rt"></td><td class="u0 fl0"></td><td class="u0 df0"></td></tr>`;
  const head = (id, name, cls = "") => `<th scope="col" class="${cls}"${sort[0] === id ? ` aria-sort="${sort[1] > 0 ? "ascending" : "descending"}"` : ""}>${id ? `<button aria-label="${{ state: "State", name: "Thread", agent: "Model", time: "For", used: "Tokens", rate: "Per min", full: "Context", diff: "Changes" }[id]}, sort" data-act="dsort" data-v="${id}">${name}${sort[0] === id && id !== "state" ? ic(sort[1] > 0 ? "chevron-up" : "chevron-down") : ""}</button>` : name}</th>`;
  const table = (c) => { const l = mine(), n = (s) => l.filter((t) => state(t) === s).length, w = loose(), withLoose = (!show || show === "waits") ? w : [], tabs = [["", "All", l.length + w.length], ["waits", "Waiting", n("waits") + w.length], ["works", "At work", n("works")], ["end", "Finished", n("failed") + n("unread")]], r = rows(), firstWait = r.findIndex((t) => state(t) !== "waits"), cut = sort[0] === "state" && firstWait >= 0 ? firstWait : r.length, loosed = withLoose.map((y) => free(y, !c.t && c.w === y)).join("");
    return `<section class="pane tb" data-k="tb" aria-label="Agents"><header class="ph0"><nav class="tabs0" aria-label="What to show">${tabs.map(([v, name, q]) => `<button class="${show === v ? "on" : ""}" data-act="dshow" data-v="${v}" aria-pressed="${show === v}">${name}<small>${q}</small></button>`).join("")}</nav><span class="sp"></span>${n("unread") ? `<button class="tx" data-act="dread">Mark finished as read</button>` : ""}</header><div class="scroll"><table><thead><tr>${head("state", `<span class="sr0">State</span>${ic("arrow-down-up")}`, "g0")}${head("name", "Thread")}${head("", "Now", "now0")}${head("agent", `${ic("bot")}<span>Model</span>`, "ag")}${head("", "Last hour", "hh0")}${head("time", "For", "u0")}${head("used", "Tokens", "u0")}${head("rate", "Per min", "u0 rt")}${head("full", "Context", "u0 fl0")}${head("diff", "Changes", "u0 df0")}</tr></thead><tbody>${r.slice(0, cut).map((t) => row(t, c.t === t)).join("")}${loosed}${r.slice(cut).map((t) => row(t, c.t === t)).join("")}</tbody></table>${r.length + withLoose.length ? "" : `<p class="none0">Nothing here.</p>`}</div></section>`; };

  // --- On top: the figures, then the hour ---------------------------------------------------------------------------------------------
  // The hour moves with the clock, whether or not someone works. The last point is the rate of the last sixty seconds, so it carries on.
  let minute = 0; const roll = () => { const now = Math.floor(Date.now() / MIN), by = minute ? Math.min(N, now - minute) : 0; minute = now; if (by < 1) return; for (const id of Object.keys(M)) { const { on } = M[id], t = thread(id), last = t?.state === "works" ? on[N - 1] : 0; on.copyWithin(0, by); on.fill(last, N - by); } };
  // What a thread did in the hour stays counted once it is stopped or read.
  const past = () => { const l = mine(); return [...l, ...D.T.filter((t) => M[t.id] && D.PROJECTS[t.project] && !l.includes(t))]; };
  const total = () => { const s = Array(N).fill(0); for (const t of past()) m(t).on.forEach((v, i) => { s[i] += v; }); return s; };
  const fig = (name, v, end = "", cls = "") => `<div class="fig ${cls}"><small>${name}</small><b data-flash="f-${name}">${v}</b>${end ? `<span>${end}</span>` : ""}</div>`;
  const figures = () => { const l = mine(), on = l.filter((t) => t.state === "works").length, q = l.reduce((n, t) => n + works(t).length, 0), w = waits().filter(Boolean).length, far = x.away(), s = total(), now = s[N - 1], mean = s.slice(N - 11, N - 1).reduce((a, b) => a + b, 0) / 10, up = mean ? Math.round((now / mean - 1) * 100) : 0, add = past().reduce((n, t) => n + m(t).add, 0), del = past().reduce((n, t) => n + m(t).del, 0);
    const lim = Object.keys(D.AGENTS).filter((id) => !window.ONLY || ONLY(id)).map((id) => [id, [...x.plan()[id]].sort((a, b) => b[1] - a[1])[0]]).filter(([, y]) => y);
    return `<section class="pane figs" data-k="figs" aria-label="Figures">${fig("Agents at work", on, q ? `+ ${plural(q, "subagent")}` : "")}${fig("Waiting for you", w + far[0], far[1], w + far[0] ? "amb0" : "")}${fig("Tokens per minute", k(now), now && mean ? `${up ? (up > 0 ? "+" : "−") + Math.abs(up) + "% vs" : "≈"} 10m avg` : "")}${fig("Last hour", k(s.reduce((a, b) => a + b, 0)))}${fig("Changes", diff(add, del))}<button class="lims" data-act="settings" data-v="usage" aria-label="Usage limits">${lim.map(([id, [n, v, when]]) => `<span class="lim0${v > 90 ? " low" : ""}" title="${D.AGENTS[id][0]}, ${n.toLowerCase()}. ${when}"><small>${ic(D.AGENTS[id][2], "brand")}${D.AGENTS[id][0].split(" ")[0]}</small><b>${100-v}% left</b><i style="--v:${100-v}%"></i><span>${when.replace("Resets tomorrow at", "Tomorrow").replace("Resets at", "Resets")}</span></span>`).join("")}</button></section>`; };

  let range = N, readout;
  const tall = matchMedia("(min-width: 2200px) and (min-height: 1250px)");
  tall.addEventListener("change", () => { if (S.place === "dash") P.draw(); });
  const chart = (c) => {
    const s = total(), from = N - range, values = s.slice(from), own = c.t && m(c.t).on;
    const top = Math.max(12000, Math.ceil(Math.max(...values) / 6000) * 6000);
    const now = Date.now(), time = i => clock(now - (N - 1 - i) * MIN);
    const events = mine().filter(t => state(t) !== "works");
    const bin = t => N - 1 - Math.floor((now - t.at) / MIN);
    const xpos = i => (i - from) / (range - 1) * 100;
    const ypos = v => (100 - v / top * 100).toFixed(2);
    const points = values.map((v, i) => `${xpos(i + from)},${ypos(v)}`).join(" ");

    // A taller desk can compare the current threads on the same minute scale.
    const sum = l => l.reduce((a,b) => a+b, 0);
    const peak = Math.max(...values);
    const lanes = tall.matches
      ? mine().filter(t => state(t) === "works").map(t => {
        const y = m(t);
        return `<button class="lane0" data-act="dsel" data-v="${t.id}" aria-pressed="${t === c.t}" title="${esc(t.title)}">
          ${x.pic(t.project)}<span class="ell">${esc(t.title)}</span>
          <span class="strips0">${y.on.slice(from).map((v,i) => `<i style="left:${xpos(i+from)}%;opacity:${v ? Math.min(1,.17+v/5800).toFixed(2) : 0}"></i>`).join("")}</span>
          <span class="u0">${k(y.on[N-1])}</span>
        </button>`;
      }).join("") : "";
    // Scrubbing changes only the readout, not the table or the WebGL canvas.
    readout = i => {
      const cursor = i >= from ? i : N - 1;
      const ticks = [0,1,2,3].filter(j => Math.abs(j/3 - s[cursor]/top) > .16).map(j => `<small style="bottom:${j / 3 * 100}%">${k(top * j / 3)}</small>`).join("");
      const rate = `${ticks}<div class="readout0" style="top:${ypos(s[cursor])}%;--x:${xpos(cursor)}%"><b>${k(s[cursor])}</b></div>`;
      if (i < from) return rate;
      const here = events.filter(t => bin(t) === i);
      const l = past().map(t => [t, m(t).on[i]]).filter(([, v]) => v).sort((a, b) => b[1] - a[1]);
      return `${rate}<div class="lens0" style="left:${xpos(i)}%"></div>
        <div class="tip" style="--x:${xpos(i)}%;--offset:${i < from + range / 2 ? "12px" : "calc(-100% - 12px)"}">
          <p><b>${time(i)}</b><span class="u0">${k(s[i])} / min</span></p>
          ${here.map(t => `<p>${glyph(state(t))}<span class="ell">${esc(t.title)}</span></p>`).join("")}
          ${l.slice(0, 5).map(([t, v]) => `<p>${x.pic(t.project)}<span class="ell">${esc(t.title)}</span><span class="u0">${k(v)}</span></p>`).join("")}
          ${l.length > 5 ? `<p class="no9">${l.length - 5} more</p>` : ""}
        </div>`;
    };
    return `<section class="pane ch0" data-k="ch0" aria-label="Token activity">
      <div class="survey0" style="--bins:${range}">
        <header class="ph0"><b>Tokens per minute</b><span class="legend0">All threads</span>
          ${own ? `<span class="key0 s-${state(c.t)}"><i></i><span class="ell">${esc(c.t.title)}</span></span>` : ""}
          <nav class="range0" aria-label="Chart range">${[15, 30, 60].map(n => `<button data-act="drange" data-v="${n}" aria-pressed="${range === n}">${n === N ? "1h" : n + "m"}</button>`).join("")}</nav>${S.win ? "" : `<button class="ib s out9" data-act="dashout" aria-label="Open the Dashboard in its own window" title="Open in its own window">${ic("square-arrow-out-up-right")}</button>`}
        </header>
        <div class="plot" data-plot role="group" aria-label="All threads over ${range} minutes, current rate ${k(s[N - 1])} tokens per minute">
          ${lanes ? `<div class="signal0">
            <div>Peak at ${time(from + values.indexOf(peak))}<b>${k(peak)}</b></div>
            <div>Average per minute<b>${k(sum(values)/range)}</b></div>
            ${own ? `<div>Selected tokens · ${range}m<b>${k(sum(own.slice(from)))}</b></div>` : ""}
          </div>` : ""}
          ${[0, 1, 2, 3].map(i => `<span class="gr" style="--y:${i/3}"></span>`).join("")}
          <svg class="trace0" viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden="true">
            <defs><linearGradient id="tally0" x2="0" y2="1"><stop stop-color="currentColor" stop-opacity=".23"/><stop offset="1" stop-color="currentColor" stop-opacity=".015"/></linearGradient></defs>
            <polygon points="0,100 ${points} 100,100" fill="url(#tally0)"/>
            <polyline points="${points}" fill="none" vector-effect="non-scaling-stroke" stroke="currentColor" stroke-linejoin="round" stroke-width="1.5"/>
          </svg>
          <div class="bars ${own ? "s-" + state(c.t) : ""}">${values.map((v, i) => {
            const j = from + i, mark = events.find(t => bin(t) === j);
            return `<i style="left:${xpos(j)}%;--t:${ypos(v)}%;--o:${(own?.[j] || 0) / top * 100}%">${mark ? `<u class="s-${state(mark)}"></u>` : ""}</i>`;
          }).join("")}</div>
          <div class="zone0">${readout(hover)}</div>
        </div>
        <div class="ax">${[0, 1, 2, 3, 4, 5].map(i => `<small>${i === 5 ? "Now" : time(from + Math.round((range - 1) * i / 5))}</small>`).join("")}</div>
        ${lanes ? `<div class="bands0">${lanes}</div>` : ""}
      </div>
    </section>`;
  };
  // --- The ticket: what the chosen row needs, or what can be done with it ----------------------------------------------------------------
  const kbd = (y) => `<kbd>${y}</kbd>`;
  const subagents = t => live(t).map(q => `<button class="track0 s-${at(q)}" data-act="kid" data-v="${q.id}">${x.crew.brand(q)}<span class="ell">${esc(q.name)}</span><small>${esc(q.line)}</small></button>`).join("");
  const ticket = ({ t, w }) => { if (!t && !w) return `<section class="pane tk0" data-k="tk0" aria-label="Chosen"><p class="none0">Nothing runs and nothing waits.</p><button class="bt main" data-act="fresh" data-v="code">${ic("square-pen")}New thread</button></section>`;
    if (!t) return `<section class="pane tk0 ask0" data-k="tk0" aria-label="Chosen"><div class="scroll" data-k="tk-${w.id}">${P.request(w)}</div></section>`;
    const s = state(t), p = t.id === "t1" && s === "works" && D.MAIN[1].plan, other = s === "failed" && Object.keys(D.AGENTS).find((a) => a !== t.agent && (!window.ONLY || ONLY(a)));
    return `<section class="pane tk0${w ? " ask0" : ""}" data-k="tk0" aria-label="Chosen"><div class="scroll" data-k="tk-${t.id}"><div class="who1">${x.pic(t.project)}${esc(D.PROJECTS[t.project][0])}<span class="sp"></span>${ic(D.AGENTS[t.agent][2], "brand")}${esc(D.AGENTS[t.agent][1])}</div><h2>${esc(t.title)}</h2>
      ${w ? P.request(w, { nofrom: 1 }) : `<p class="ln0">${glyph(s)}<span>${esc(t.line)}</span>${since(t.at, s === "works")}</p>${p ? P.plan(p) : ""}${subagents(t)}`}</div>
      <footer>${s === "works" || (S.draft["dash-" + t.id] || "").trim() || document.activeElement?.dataset?.field === "dash-" + t.id ? `<div class="dsay" data-k="dsay"><textarea rows="1" data-field="dash-${t.id}" data-v="${esc(S.draft["dash-" + t.id] || "")}" placeholder="Write to ${esc(D.AGENTS[t.agent][0])}" aria-label="Write to this thread">${esc(S.draft["dash-" + t.id] || "")}</textarea></div>` : ""}<div class="ft0"><button class="bt" data-act="open" data-v="${t.id}">Open${kbd("↵")}</button>${s === "works" ? `<button class="bt" data-act="dstop" data-v="${t.id}">Stop${kbd("X")}</button>` : s === "failed" ? `<button class="bt main" data-act="again" data-v="${t.id}">Try again</button>${other ? `<button class="bt" data-act="other" data-v="${t.id}:${other}">With ${D.AGENTS[other][0].split(" ")[0]}</button>` : ""}` : w?.cmd ? `<span class="sp"></span><small>${kbd("A")} goes to it, ${kbd("Ctrl ↵")} allows</small>` : ""}</div></footer></section>`; };

  // --- The tape: one line for each operation, the newest on top -----------------------------------------------------------------------------
  const DOES = { t1: [["square-terminal", "cargo test panels", "48 passed"], ["pencil", "src/ui/panels.rs", [6, 2]], ["search", "src/ui/surfaces.rs"], ["square-terminal", "cargo clippy", "0 warnings"]], t6: [["square-terminal", "bench glass --size 3840x2160", "0.42 ms"], ["pencil", "src/glass/blur.rs", [3, 5]], ["search", "src/render/host.rs"]], t7: [["pencil", "tests/queue_v3.rs", [14, 0]], ["square-terminal", "cargo test queue", "11 passed"], ["search", "src/queue/file.rs"]], t8: [["image", "shadow_low_sun_14.png", "0.3% differs"], ["search", "src/shadows/cascade.rs"]], t9: [["globe", "zed.dev/releases"], ["globe", "github.com/helix-editor/helix"], ["pencil", "notes/week.md", [9, 0]]], a1: [["search", "src/ui/files.rs"], ["text-search", "clear()", "31 places"]], a5: [["image", "shadow_09.png", "same"]], a6: [["image", "shadow_17.png", "same"]] };
  const ANY = [["search", "3 files"], ["square-terminal", "cargo check", "ok"], ["pencil", "src/lib.rs", [4, 1]]]; let TAPE = null, turn = 0, hold = false, seq = 0;
  const doing = () => mine().flatMap((t) => [...(t.state === "works" ? [[t, t.id]] : []), ...works(t).map((q) => [t, q.id])]);
  const op = (when) => { const l = doing(); if (!l.length) return; const [t, id] = l[(turn * (l.length % 5 ? 5 : 1) + 3) % l.length], d = DOES[id] || ANY, [i, what, end] = d[turn++ % d.length]; TAPE.unshift({ id: "o" + seq++, when, t: t.id, sub: id !== t.id, i, what, end }); if (TAPE.length > 80) TAPE.pop(); return [t, id, end]; };
  let selectedOnly = false, heldOps = null;
  const tape = (c) => { if (!TAPE || TAPE.me !== D.T) { TAPE = []; TAPE.me = D.T; heldOps = null; for (let i = tall.matches ? 60 : 40; i > 0; i--) op(Date.now() - i * 4200 - (i * i % 7) * 500); }
    return `<section class="pane tp0" data-k="tp0" aria-label="Operations"><header class="ph0"><b>Operations</b><span class="sp"></span>${hold ? "<small>Held</small>" : ""}${c.t ? `<button class="tx" data-act="dtape" aria-pressed="${selectedOnly}">This thread</button>` : ""}</header><div class="scroll" data-hold>${(heldOps || TAPE).filter((o) => thread(o.t) && (!selectedOnly || !c.t || c.t.id === o.t)).map((o) => `<button class="o" data-k="${o.id}" data-act="${thread(o.t).state === "rest" && !works(thread(o.t)).length ? "open" : "dsel"}" data-v="${o.t}" title="${esc(thread(o.t).title)} · ${esc(o.what)}"><time>${clock(o.when, 1)}</time>${x.pic(thread(o.t).project)}${ic(o.i)}<span class="ell">${esc(o.what)}</span>${Array.isArray(o.end) ? diff(...o.end) : o.end ? `<small>${esc(o.end)}</small>` : ""}</button>`).join("") || `<p class="none0">Nothing has run yet.</p>`}</div></section>`; };

  let apart = null; if (/\bwin=1/.test(location.hash)) for (const [k, say] of [["open", "The thread is open"], ["place", ""], ["settings", "The settings are open"], ["chat", ""], ["bot", ""], ["fresh", ""], ["within", ""]]) queueMicrotask(() => { ACT[k] = () => { P.toast(`${say || "It is open"} in Pluto's window`); P.draw(); }; });
  const page = () => { roll(); const c = chosen(), l = mine().filter((t) => t.state === "works").length; return `<section class="talk dash" data-k="dash"><h1 class="sr0">Dashboard: ${plural(l, "agent")} at work</h1>${figures()}${chart(c)}${table(c)}<div class="side0" data-k="side0">${ticket(c)}${tape(c)}</div></section>`; };

  // A figure that changes lights up for an instant. Nothing moves when nothing happens.
  const seen = {}, mount = () => { schedule(); if (S.place !== "dash") { hold = false; heldOps = null; hover = -1; return; } for (const el of document.querySelectorAll(".dash [data-flash]")) { const id = el.dataset.flash, v = el.textContent; if (seen[id] !== undefined && seen[id] !== v && !P.calm()) el.animate([{ background: "color-mix(in srgb,var(--work) 26%,transparent)" }, { background: "transparent" }], { duration: 230, easing: "cubic-bezier(.2,0,0,1)" }); seen[id] = v; } };
  // In this prototype an agent does something every two seconds; Pluto would redraw on what its server says, at most four times a second.
  let timer = 0;
  const schedule = () => {
    if (S.place !== "dash" || S.mini || document.hidden || S.over || !doing().length) {
      clearTimeout(timer);
      timer = 0;
    } else if (!timer) timer = setTimeout(tick, 2000);
  };
  document.addEventListener("visibilitychange", schedule);
  const tick = () => {
    timer = 0;
    const did = op(Date.now());
    if (!did) return;
    const [t, id, end] = did, y = m(t), n = 180 + (turn * 137) % 620;
    y.used += n;
    y.on[N - 1] += (900 + (turn * 947) % 3300 - y.on[N - 1]) * .22;
    if (Array.isArray(end)) { y.add += end[0]; y.del += end[1]; }
    if (id !== t.id) {
      const q = kids(t).find(z => z.id === id);
      used(q);
      M[id].kid += n;
      const g = q.line.match(/^Image (\d+) of (\d+)$/);
      if (g && +g[1] < +g[2] && turn % 3 === 0) q.line = `Image ${+g[1] + 1} of ${g[2]}`;
    }
    P.draw();
  };
  const scrub = i => {
    hover = i;
    const plot = document.querySelector(".dash [data-plot]");
    if (plot) plot.querySelector(".zone0").innerHTML = readout(i);
  };
  document.addEventListener("pointerleave", () => {
    if (S.place !== "dash") return;
    if (hover >= 0) scrub(-1);
    if (hold) { hold = false; heldOps = null; P.draw(); }
  });
  document.addEventListener("pointermove", (e) => { if (S.place !== "dash") return; const p = e.target.closest?.("[data-plot]"), r = p?.querySelector(".bars").getBoundingClientRect(), i = r && e.clientX >= r.left && e.clientX < r.right ? N - range + Math.round((e.clientX - r.left) / r.width * (range - 1)) : -1, h = !!e.target.closest?.("[data-hold]"); if (i !== hover) scrub(i); if (h !== hold) { hold = h; heldOps = h ? TAPE.slice() : null; P.draw(); } });
  document.addEventListener("click", (e) => { const r = S.place === "dash" && !e.target.closest("[data-act]") && e.target.closest("[data-pick]"); if (r) ACT.dsel(r.dataset.pick); });
  document.addEventListener("dblclick", (e) => { const r = S.place === "dash" && e.target.closest("[data-pick]"); if (r && !e.target.closest("[data-act=kid]") && thread(r.dataset.pick)) ACT.open(r.dataset.pick); });

  const stopped = (l, change, text) => { l.forEach(change); P.toast(text); P.draw(); }; // an agent stopped cannot be un-stopped: no Undo
  const undoable = (l, change, text) => { const old = l.map((o) => [o, { ...o }]); l.forEach(change); P.toast(text, () => old.forEach(([o, v]) => { for (const y of Object.keys(o)) delete o[y]; Object.assign(o, v); })); P.draw(); };
  Object.assign(ACT, {
    drange: v => { range = +v; hover = -1; P.draw(); },
    dtape: () => { selectedOnly = !selectedOnly; P.draw(); },
    // The Dashboard alone may leave for a window of its own, on another screen. Pluto keeps one window for all the rest.
    dashout: () => { const p = new URLSearchParams({ place: "dash", win: "1", theme: document.documentElement.dataset.theme }); apart = window.open(location.href.split("#")[0] + "#" + p, "pluto-dashboard", "popup,width=1600,height=900"); if (!apart) P.toast("The browser refused the second window"); else ACT.place("code"); P.draw(); },
    dash: () => { if (apart && !apart.closed) return apart.focus(); apart = null; if (x.here() !== "code") ACT.place("code"); x.here(); set({ place: "dash", over: "", mini: "", cap: "", dsel: "" }); },
    dsel: (id) => { was = ""; set({ dsel: id }); }, dshow: (v) => { show = v; const list = rows(); if (v && !list.some(t => t.id === S.dsel)) S.dsel = list[0]?.id || (v === "waits" && loose()[0]?.id) || ""; P.draw(); }, dsort: (id) => { sort = [id, sort[0] === id ? -sort[1] : ["name", "agent", "state"].includes(id) ? 1 : -1]; if (id === "state") sort = ["state", 1]; P.draw(); },
    dstop: (id) => stopped([thread(id), ...live(thread(id))], (o) => Object.assign(o, { state: "rest", line: "Stopped by you", ...(o.ask ? { stopped: true, took: "stopped" } : {}) }), kids(thread(id)).length ? "Stopped, with its subagents. What it did is kept." : "Stopped. What it did is kept."),
    dread: () => undoable(mine().filter((t) => t.state === "unread"), (t) => { t.state = "rest"; }, "All read"),
  });
  const send = (key) => { const id = key.slice(5), text = (S.draft[key] || "").trim(), f = document.querySelector(".dsay textarea"); if (!text) return f?.focus(); if (window.LOST?.()) { P.toast("It stays here until the server answers"); return P.draw(); } S.draft[key] = ""; if (f) f.value = ""; (S.said[id] ??= []).push(text); P.toast("Sent. It reads it before its next step."); P.draw(); };
  const back = () => { if (S.place !== "dash" || !S.dsel) return false; set({ dsel: "" }); return true; };

  // Up and down choose a row, and the ticket follows. Enter opens it, W writes to it, X stops it, A allows what it asks.
  const key = (e) => { const y = e.key.toLowerCase(), c = chosen(), press = (s) => { const b = document.querySelector(s); if (!b) return false; b.click(); return true; };
    if (y === "x") return press(".tk0 [data-act=dstop]"); if (y === "w") { const f = document.querySelector(".dsay textarea"); f?.focus(); return !!f; }
    if (y === "enter") { if (document.activeElement?.closest("button:not([data-nav]),a")) return false; if (document.activeElement?.dataset.act === "kid") return false; return press(".tk0 [data-act=open]"); }
    const d = { j: 1, k: -1, arrowdown: 1, arrowup: -1 }[y]; if (!d) return false; const l = [...document.querySelectorAll(".dash tr[data-pick]:not(.kid0)")]; if (!l.length) return true; const i = l.findIndex((r) => r.classList.contains("on")), to = l[Math.max(0, Math.min(l.length - 1, i + d))]; ACT.dsel(to.dataset.pick); const b = document.querySelector(`tr[data-k="${to.dataset.k}"] button`); b?.focus({ preventScroll: true }); b?.scrollIntoView({ block: "nearest" }); return true; };
  return { page, key, send, mount, esc: back, count: () => D.T.filter((t) => D.PROJECTS[t.project]).reduce((n, t) => n + (t.state === "works") + works(t).length, 0) || "" };
};
