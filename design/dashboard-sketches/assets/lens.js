{
const PAGES = [
  ["index", "index.html", "Overview"],
  ["answer", "01-answer.html", "Answer", "One sentence says what happened. The rest of the screen backs it up.",
    ["The biggest cause of today's burn, in plain words, then who is working.", "Single calls. Open a row to see which command or file it was.", "Shows totals, not order. You can't see when it happened.", "Medium. Causes have to be totalled per session and stored in the index."]],
  ["flow", "02-flow.html", "Flow", "Follow the tokens from agent to project to the place they went.",
    ["Which agent feeds which project, and where the thick streams end.", "Single sessions. Pick a node to list its heaviest ones.", "Good for a weekly look, poor for spotting one bad call.", "High. A custom chart, plus the same stored totals as Answer."]],
  ["lanes", "03-lanes.html", "Lanes", "One lane per agent through the day: how full its context was and what it called.",
    ["Who is working right now, who works in parallel, and where context climbs.", "Prompt text and call list, in the panel on the right.", "Works for one day. A week needs a different view.", "Medium. Lens already has the times and the context size of each request."]],
  ["drill", "04-drill.html", "Drill-down", "Like finding what fills a disk: open the biggest thing until you reach the cause.",
    ["The most expensive project, session, cause and call, already opened.", "Time and prompts. This view is only about size.", "Says little about what agents are doing now.", "Medium. Simple lists, but the last column needs totals per call target."]],
  ["story", "05-story.html", "Story", "One session told through your own prompts: what you asked, what it did, what it burned.",
    ["Which of your requests was expensive.", "The calls inside each prompt. Open one to read them in order.", "One session at a time. No answer for the whole day.", "Low. The session data Lens serves today already covers it."]],
];
const page = document.body.dataset.page, P = PAGES.find((p) => p[0] === page);
const el = (id) => document.getElementById(id), sum = (a, f = (x) => x) => a.reduce((n, x) => n + f(x), 0);
const esc = (s) => String(s).replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);
const fmt = (n) => n >= 1e8 ? Math.round(n / 1e6) + "M" : n >= 1e6 ? (n / 1e6).toFixed(1) + "M" : n >= 1000 ? Math.round(n / 1000) + "k" : Math.round(n) + "";
const pct = (a, b) => { const v = (a / b) * 100; return v > 0 && v < 1 ? "<1%" : Math.round(v) + "%"; };
const clock = (m) => `${Math.floor(m / 60)}:${String(Math.floor(m % 60)).padStart(2, "0")}`;
const plural = (n, w) => `${n} ${w}${n === 1 ? "" : "s"}`;
const color = (c) => `var(--${c})`, fill = (c) => c === "gap" ? 'class="c-gap"' : `style="background:${color(c)}"`;
const sw = (c) => `<span class="sw${c === "gap" ? " c-gap" : ""}" style="background:${color(c)}"></span>`;
const KEYS = Object.keys(CAUSES), DK = Object.keys(DESTS);
const burned = (reqs) => sum(reqs, (r) => r.ctx);
const split = (reqs) => { // tokens by cause and by "cause|target"
  const by = {}, sub = {};
  for (const r of reqs) for (const [k, v] of Object.entries(r.held)) { const c = k.split("|")[0]; by[c] = (by[c] || 0) + v; if (k.includes("|")) sub[k] = (sub[k] || 0) + v; }
  return { by, sub };
};
const reqsOf = (ss) => ss.flatMap((s) => s.requests), callsOf = (ss) => ss.flatMap((s) => s.calls);
const stack = (by) => { const t = sum(Object.values(by)); return `<div class="stack">${KEYS.filter((k) => by[k]).map((k) => `<i class="${k === "gap" ? "c-gap" : ""}" style="flex:${by[k] / t} 1 0;background:${color(k)}" data-tip="${CAUSES[k].name}\n${fmt(by[k])} tokens, ${pct(by[k], t)}"></i>`).join("")}</div>`; };
const legend = (keys) => `<div class="legend">${keys.map((k) => `<span>${sw(k)}${CAUSES[k].name}</span>`).join("")}</div>`;
const state = (s) => s.live ? '<span class="live">Working</span>' : s.day ? DAY(s.day) : `Last active ${clock(s.end)}`;
const DAY = (d) => ["Today", "Yesterday"][d] || new Date(2026, 11, 23 - d).toLocaleDateString("en-GB", { weekday: "long" });
const seg = (id, opts, cur) => `<span class="seg" id="${id}">${opts.map(([v, n]) => `<button data-v="${v}" aria-pressed="${v === cur}">${n}</button>`).join("")}</span>`;
const top = (extra = "") => `<div class="top"><strong>Lens</strong><span class="sp"></span>${extra}</div>`;
const FOOT = '<div class="foot">Burned counts everything the model read on each request, including what it re-read from cache. The split by cause is an estimate.</div>';
const wireSeg = (id, f) => el(id).addEventListener("click", (e) => { const b = e.target.closest("button"); if (b) f(b.dataset.v); });
const PERIOD = [["0", "Today"], ["6", "7 days"]], within = (p) => SESSIONS.filter((s) => s.day <= +p);
const click = (root, f) => root.addEventListener("click", (e) => { const b = e.target.closest("[data-k]"); if (b) f(b.dataset.k, b); });
const agentRow = (s, on) => `<button class="ag" data-k="s${s.id}" aria-pressed="${on}"><b class="cut">${esc(s.title)}</b><span class="num">${fmt(burned(s.requests))}</span><small class="cut">${s.agent} in ${s.project}</small><small>${state(s)}</small></button>`;

const VIEWS = {
  answer(w) {
    let period = "0", pick = null, open = "shell";
    const draw = () => {
      const all = within(period), ss = pick === null ? all : all.filter((s) => s.id === pick), R = reqsOf(ss), C = callsOf(ss), t = burned(R), { by, sub } = split(R);
      const rows = Object.entries(by).sort((a, b) => b[1] - a[1]), lead = rows[0], what = CAUSES[lead[0]].name + (DESTS[lead[0]] ? " output" : ""), max = rows[0][1];
      const when = period === "0" ? "today" : "this week", big = [...all].sort((a, b) => burned(b.requests) - burned(a.requests))[0];
      const h = pick === null ? `${what} took ${pct(lead[1], t)} of the ${fmt(t)} tokens burned ${when}.` : `“${esc(ss[0].title)}” burned ${fmt(t)} tokens, ${pct(lead[1], t)} of it on ${what[0].toLowerCase() + what.slice(1)}.`;
      const line = pick === null ? `The heaviest session was “${esc(big.title)}” with ${fmt(burned(big.requests))}. ${plural(all.filter((s) => s.live).length, "agent")} working now.` : `${ss[0].agent} in ${ss[0].project}. ${plural(R.length, "request")}, ${plural(C.length, "call")}.`;
      const row = ([k, v]) => { const n = C.filter((c) => c.dest === k).length, kids = Object.entries(sub).filter(([x]) => x.startsWith(k + "|")).sort((a, b) => b[1] - a[1]);
        const inner = `<span class="cut">${sw(k)}${CAUSES[k].name}</span><span class="meter"><i class="${k === "gap" ? "c-gap" : ""}" style="width:${(v / max) * 100}%;background:${color(k)}"></i></span><span class="num">${fmt(v)}</span><span class="num dim">${n || "–"}</span>`;
        if (!kids.length) return `<div class="cr">${inner}</div>`;
        return `<button class="cr" data-k="${k}" aria-expanded="${open === k}">${inner}</button>${open === k ? `<div class="kids">${kids.map(([x, y]) => `<div class="cr"><span class="cut">${x.split("|")[1]}</span><span class="meter"><i style="width:${(y / max) * 100}%;background:${color(k)}"></i></span><span class="num">${fmt(y)}</span><span class="num">${C.filter((c) => c.dest + "|" + c.target === x).length}</span></div>`).join("")}</div>` : ""}`; };
      w.innerHTML = top(seg("per", PERIOD, period)) + `<div class="say"><h2>${h}</h2><p>${line}</p>${stack(by)}</div><div class="two"><section><h3>What burned the tokens</h3><div class="cr hd"><span></span><span></span><span class="num">Tokens</span><span class="num">Calls</span></div>${rows.map(row).join("")}</section><section><h3>Agents</h3>${[...all].sort((a, b) => b.live - a.live || a.day - b.day || b.end - a.end).map((s) => agentRow(s, s.id === pick)).join("")}</section></div>` + FOOT;
      wireSeg("per", (v) => { period = v; pick = null; draw(); });
    };
    click(w, (k) => { if (/^s\d/.test(k)) pick = pick === +k.slice(1) ? null : +k.slice(1); else open = open === k ? null : k; draw(); });
    draw();
  },

  flow(w) {
    let period = "0", unit = "tokens", pick = "c:shell";
    const draw = () => {
      const ss = within(period), L = [], add = (a, b, v, c) => { if (!v) return; const l = L.find((x) => x.a === a && x.b === b); l ? l.v += v : L.push({ a, b, v, c }); };
      for (const s of ss) { const a = "a:" + s.agent, p = "p:" + s.project;
        if (unit === "tokens") { const { by } = split(s.requests); add(a, p, burned(s.requests)); for (const k of KEYS) add(p, "c:" + k, by[k], k); }
        else { add(a, p, s.calls.length); for (const k of DK) add(p, "c:" + k, s.calls.filter((c) => c.dest === k).length, k); } }
      const W = 1240, H = 500, X = [170, 600, 1000], total = sum(ss, (s) => unit === "tokens" ? burned(s.requests) : s.calls.length), N = {};
      const ids = [[...new Set(ss.map((s) => "a:" + s.agent))], [...new Set(ss.map((s) => "p:" + s.project))], KEYS.map((k) => "c:" + k).filter((k) => L.some((l) => l.b === k))];
      if (!ids.flat().includes(pick)) pick = "c:shell";
      ids.forEach((col, ci) => { const val = (id) => sum(L.filter((l) => (ci ? l.b : l.a) === id), (l) => l.v), gap = ci === 2 ? 17 : 34, k = (H - 17 * 8 - 30) / total;
        if (ci < 2) col.sort((a, b) => val(b) - val(a)); let y = (H - sum(col, (i) => Math.max(val(i) * k, 3)) - gap * (col.length - 1)) / 2;
        col.forEach((id) => { const v = val(id), h = Math.max(v * k, 3); N[id] = { x: X[ci], y, h, v, ci, k, o: y, i: y }; y += h + gap; }); });
      const pos = (l, end) => N[end ? l.b : l.a].y, paths = L.map((l) => ({ ...l }));
      [...paths].sort((a, b) => pos(a, 1) - pos(b, 1)).forEach((l) => { l.y0 = N[l.a].o; N[l.a].o += l.v * N[l.a].k; });
      [...paths].sort((a, b) => pos(a, 0) - pos(b, 0)).forEach((l) => { l.y1 = N[l.b].i; N[l.b].i += l.v * N[l.a].k; });
      const kind = pick[0], pv = pick.slice(2), projs = kind === "p" ? [pv] : kind === "a" ? ss.filter((s) => s.agent === pv).map((s) => s.project) : L.filter((l) => l.b === pick).map((l) => l.a.slice(2));
      const lit = (l) => kind === "p" ? l.a === pick || l.b === pick : kind === "c" ? l.b === pick : l.a === pick;
      const name = (id) => id[0] === "c" ? CAUSES[id.slice(2)].name : id.slice(2), val = (v) => unit === "tokens" ? fmt(v) : v + "";
      const svg = `<svg viewBox="0 -34 ${W} ${H + 34}" aria-label="Flow from agents through projects to destinations"><defs><pattern id="hx" width="6" height="6" patternUnits="userSpaceOnUse" patternTransform="rotate(45)"><rect width="6" height="6" fill="var(--gap)"/><rect width="2" height="6" fill="var(--chat)"/></pattern></defs><g font-weight="600"><text x="158" y="-16" text-anchor="end">Agent</text><text x="588" y="-16" text-anchor="end">Project</text><text x="1024" y="-16">${unit === "tokens" ? "What burned the tokens" : "Where the calls went"}</text></g>${paths.map((l) => { const x0 = N[l.a].x + 12, x1 = N[l.b].x, m = (x0 + x1) / 2, t = l.v * N[l.a].k; return `<path class="${lit(l) ? "" : "off"}" data-k="${l.c ? l.b : l.a}" data-tip="${esc(name(l.a))} to ${esc(name(l.b))}\n${val(l.v)} ${unit}" d="M${x0},${l.y0}C${m},${l.y0} ${m},${l.y1} ${x1},${l.y1}V${l.y1 + t}C${m},${l.y1 + t} ${m},${l.y0 + t} ${x0},${l.y0 + t}Z" fill="${l.c ? color(l.c) : "var(--start)"}" fill-opacity="${lit(l) ? .55 : .8}"/>`; }).join("")}${Object.entries(N).map(([id, n]) => { const left = n.ci < 2, tx = left ? n.x - 12 : n.x + 24, a = left ? "end" : "start", mid = n.y + n.h / 2, one = n.ci === 2; return `<g role="button" tabindex="0" data-k="${esc(id)}"><rect x="${left ? n.x - 130 : n.x - 6}" y="${mid - Math.max(n.h, 24) / 2}" width="${left ? 142 : 240}" height="${Math.max(n.h, 24)}" fill="transparent"/><rect x="${n.x}" y="${n.y}" width="12" height="${n.h}" rx="3" fill="${one ? (id === "c:gap" ? "url(#hx)" : color(id.slice(2))) : "var(--ink)"}"/><text x="${tx}" y="${one ? mid + 5 : mid - 2}" text-anchor="${a}" font-weight="${id === pick ? 700 : 500}">${esc(name(id))}${one ? `<tspan class="s" dx="8">${val(n.v)}</tspan>` : ""}</text>${one ? "" : `<text class="s" x="${tx}" y="${mid + 16}" text-anchor="${a}">${val(n.v)}</text>`}</g>`; }).join("")}</svg>`;
      const share = (s) => kind === "c" ? (unit === "tokens" ? split(s.requests).by[pv] || 0 : s.calls.filter((c) => c.dest === pv).length) : unit === "tokens" ? burned(s.requests) : s.calls.length;
      const list = ss.filter((s) => kind === "c" || s.agent === pv || s.project === pv).map((s) => [s, share(s)]).filter((x) => x[1]).sort((a, b) => b[1] - a[1]).slice(0, 4), mx = list[0]?.[1];
      w.innerHTML = top(seg("unit", [["tokens", "Tokens"], ["calls", "Calls"]], unit) + seg("per", PERIOD, period)) + `<div class="flow">${svg}</div><div class="pickbar"><div><h3>${esc(name(pick))}</h3><div class="big">${val(N[pick].v)}</div><span class="dim">${unit}, ${pct(N[pick].v, total)} of the total</span></div><div><h3 style="font-size:16px">Heaviest sessions</h3>${list.map(([s, v]) => `<div class="cr"><span class="cut">${esc(s.title)} <span class="dim">${s.agent}</span></span><span class="meter"><i style="width:${(v / mx) * 100}%;background:${kind === "c" ? color(pv) : "var(--start)"}"></i></span><span class="num">${val(v)}</span><span class="num dim">${s.day ? DAY(s.day).slice(0, 9) : "Today"}</span></div>`).join("")}</div></div>` + FOOT;
      wireSeg("per", (v) => { period = v; draw(); }); wireSeg("unit", (v) => { unit = v; draw(); });
    };
    click(w, (k) => { pick = k; draw(); });
    w.addEventListener("keydown", (e) => { const g = e.target.closest("g[data-k]"); if (g && (e.key === "Enter" || e.key === " ")) { e.preventDefault(); pick = g.dataset.k; draw(); } });
    draw();
  },

  lanes(w) {
    const ss = SESSIONS.filter((s) => !s.day).sort((a, b) => b.live - a.live || b.end - a.end), T0 = 9 * 60, T1 = 14.5 * 60, W = 760, x = (m) => ((m - T0) / (T1 - T0)) * W, MAX = 285000;
    let pick = [0, 2];
    const draw = () => {
      const lane = (s) => { const y = (v) => 66 - (v / MAX) * 60;
        const area = s.steps.map((st) => { let d = `M${x(st.at)},66`; st.requests.forEach((r, i) => { const nx = x(st.requests[i + 1]?.at ?? st.at + st.dur); d += `L${x(r.at)},${y(r.ctx)}L${nx},${y(r.ctx)}`; }); return `<path d="${d}L${x(st.at + st.dur)},66Z" fill="var(--start)" fill-opacity=".38"/>`; }).join("");
        const calls = s.calls.map((c) => `<rect x="${x(c.at)}" y="${74 + DK.indexOf(c.dest) * 3}" width="2.4" height="5" fill="${color(c.dest)}"/>`).join("");
        const cuts = s.requests.filter((r) => r.compact).map((r) => `<line x1="${x(r.at)}" x2="${x(r.at)}" y1="4" y2="66" stroke="var(--ink)" stroke-dasharray="3 3"/><text x="${x(r.at) + (x(r.at) > W - 100 ? -5 : 5)}" y="13" text-anchor="${x(r.at) > W - 100 ? "end" : "start"}">cleaned up</text>`).join("");
        const hits = s.steps.map((st) => `<rect class="hit${pick[0] === s.id && pick[1] === st.i ? " on" : ""}" role="button" tabindex="0" data-k="${s.id},${st.i}" data-tip="${esc(st.prompt)}\n${clock(st.at)} to ${clock(st.at + st.dur)}\n${fmt(burned(st.requests))} tokens, ${st.calls.length} calls" x="${x(st.at) - 2}" y="0" width="${x(st.dur + T0) + 4}" height="96" rx="4"/>`).join("");
        return `<div class="lane"><div><b style="display:block;line-height:1.25">${esc(s.title)}</b><small class="dim">${s.agent} in ${s.project}<br>${state(s)}, ${fmt(burned(s.requests))}</small></div><div style="padding-left:0"><svg viewBox="0 0 ${W} 96" preserveAspectRatio="none"><line x1="0" x2="${W}" y1="66" y2="66" stroke="var(--rule)"/>${area}${calls}${cuts}<line x1="${x(NOW)}" x2="${x(NOW)}" y1="0" y2="96" stroke="var(--live)" stroke-width="1.5"/>${hits}</svg></div></div>`; };
      const s = SESSIONS[pick[0]], st = s.steps[pick[1]], { by } = split(st.requests), n = {}; st.calls.forEach((c) => n[c.dest] = (n[c.dest] || 0) + 1);
      const heavy = [...st.calls].sort((a, b) => b.tokens - a.tokens).slice(0, 4), live = ss.filter((q) => q.live).length;
      w.innerHTML = top(`<span class="dim">Today, <span class="live">${live} working</span>, ${fmt(burned(reqsOf(ss)))} burned</span>`) + `<div class="lanes"><div><div class="lane"><div style="padding-block:14px 4px" class="dim">Grey: context size</div><div style="padding:14px 12px 0 0"><svg class="axis" viewBox="0 0 ${W} 28">${[9, 10, 11, 12, 13, 14].map((h) => `<text x="${x(h * 60)}" y="16">${h}:00</text>`).join("")}</svg></div></div>${ss.map(lane).join("")}<div style="padding:14px 28px">${legend(DK)}</div></div><aside><span class="dim">${clock(st.at)} to ${clock(st.at + st.dur)}, ${esc(s.title)}</span><h3>${esc(st.prompt)}</h3><div class="big">${fmt(burned(st.requests))}</div><p class="dim">tokens in ${plural(st.requests.length, "request")}</p><div style="margin:12px 0 16px" class="tall">${stack(by).replaceAll("flex:", "height:14px;flex:")}</div><div class="kv"><b>Where it went</b><b>Calls</b>${Object.entries(n).sort((a, b) => b[1] - a[1]).map(([k, v]) => `<span>${sw(k)}${DESTS[k].name}</span><span class="num">${v}</span>`).join("")}</div><div class="kv"><b>Largest results</b><b>Tokens</b>${heavy.map((c) => `<span class="cut">${sw(c.dest)}${c.target} <span class="dim">${clock(c.at)}</span></span><span class="num">~${(c.tokens / 1000).toFixed(1)}k</span>`).join("")}</div><div class="kv"><span>Largest context</span><span class="num">${fmt(Math.max(...st.requests.map((r) => r.ctx)))}</span></div></aside></div>` + FOOT;
    };
    click(w, (k) => { pick = k.split(",").map(Number); draw(); });
    w.addEventListener("keydown", (e) => { const g = e.target.closest("rect[data-k]"); if (g && (e.key === "Enter" || e.key === " ")) { e.preventDefault(); pick = g.dataset.k.split(",").map(Number); draw(); } });
    draw();
  },

  drill(w) {
    let period = "0", path = [];
    const draw = () => {
      const ss = within(period), total = burned(reqsOf(ss)), sort = (a) => a.sort((p, q) => q.v - p.v);
      const c1 = sort([...new Set(ss.map((s) => s.project))].map((p) => { const q = ss.filter((s) => s.project === p); return { k: p, n: p, v: burned(reqsOf(q)), sub: plural(q.length, "session") }; }));
      const p = c1.find((r) => r.k === path[0]) || c1[0];
      const c2 = sort(ss.filter((s) => s.project === p.k).map((s) => ({ k: "" + s.id, n: s.title, v: burned(s.requests), sub: `${s.agent}, ${s.live ? "working" : s.day ? DAY(s.day) : "until " + clock(s.end)}` })));
      const s1 = c2.find((r) => r.k === path[1]) || c2[0], S = SESSIONS[+s1.k], { by, sub } = split(S.requests);
      const c3 = sort(Object.entries(by).map(([k, v]) => { const n = S.calls.filter((c) => c.dest === k).length; return { k, n: CAUSES[k].name, v, c: k, sub: n ? plural(n, "call") : k === "start" ? `Sent with all ${S.requests.length} requests` : "" }; }));
      const k3 = c3.find((r) => r.k === path[2]) || c3.find((r) => DESTS[r.k]);
      const c4 = sort(Object.entries(sub).filter(([k]) => k.startsWith(k3.k + "|")).map(([k, v]) => ({ k, n: k.split("|")[1], v, c: k3.k, sub: plural(S.calls.filter((c) => c.dest + "|" + c.target === k).length, "call") })));
      const k4 = c4.find((r) => r.k === path[3]) || c4[0], cur = [p.k, s1.k, k3.k, k4?.k];
      const col = (t, rows, i) => `<div><h3>${t}</h3>${rows.map((r) => `<button class="dr" data-k="${i}:${esc(r.k)}" aria-pressed="${r.k === cur[i]}"><span class="cut">${esc(r.n)}</span><span class="num">${fmt(r.v)}</span><span class="meter"><i class="${r.c === "gap" ? "c-gap" : ""}" style="width:${(r.v / rows[0].v) * 100}%;background:${r.c ? color(r.c) : "var(--start)"}"></i></span>${r.sub ? `<small>${r.sub}</small>` : ""}</button>`).join("") || '<p class="dim" style="padding:8px 10px">No calls behind this one.</p>'}</div>`;
      let tell;
      if (k4) { const cc = S.calls.filter((c) => c.dest + "|" + c.target === k4.k), raw = sum(cc, (c) => c.tokens); tell = `${plural(cc.length, "call")} to ${esc(k4.n)} returned about ${fmt(raw)} tokens. They stayed in context, and later requests read them about ${Math.round(k4.v / raw)} times over.`; }
      else tell = `${k3.n} made up ${pct(k3.v, s1.v)} of this session.`;
      w.innerHTML = top(`<span class="dim">${fmt(total)} burned</span>` + seg("per", PERIOD, period)) + `<div class="drill">${col("Project", c1, 0)}${col("Session", c2, 1)}${col("What burned the tokens", c3, 2)}${col(DESTS[k3.k] ? "Calls to " + k3.n.toLowerCase() : "Calls", c4, 3)}</div><div class="sum"><div class="big">${fmt((k4 || k3).v)}</div><p>${tell}</p></div>` + FOOT;
      wireSeg("per", (v) => { period = v; path = []; draw(); });
      click1(cur);
    };
    let last = []; const click1 = (c) => last = c;
    click(w, (k) => { const i = +k[0]; path = [...last.slice(0, i), k.slice(2)]; draw(); });
    draw();
  },

  story(w) {
    let pick = 0, open = 2;
    const draw = () => {
      const s = SESSIONS[pick], mx = Math.max(...s.steps.map((q) => burned(q.requests))), t = burned(s.requests), days = [...new Set(SESSIONS.map((q) => q.day))], worst = s.steps.find((q) => burned(q.requests) === mx);
      const step = (st) => { const b = burned(st.requests), n = {}; st.calls.forEach((c) => n[c.dest] = (n[c.dest] || 0) + 1); const does = Object.entries(n).sort((a, c) => c[1] - a[1]).map(([k, v]) => `${DESTS[k].name} ${v}`).join(", ");
        return `<div class="step"><button class="q" data-k="t${st.i}" aria-expanded="${open === st.i}"><span class="num dim">${clock(st.at)}</span><b>${esc(st.prompt)}</b><b class="num">${fmt(b)}</b></button><div class="in"><div style="width:${(b / mx) * 100}%">${stack(split(st.requests).by)}</div><p>${st.dur} min, ${plural(st.calls.length, "call")}: ${does}</p>${st.cuts.map((c) => `<span class="cut2">Context was full at ${fmt(c.from)} and got cleaned up to ${fmt(c.to)}</span>`).join(" ")}${open === st.i ? `<div class="calls">${[...st.calls].sort((a, c) => c.tokens - a.tokens).slice(0, 8).sort((a, c) => a.at - c.at).map((c) => `<span class="num dim">${clock(c.at)}</span><span>${sw(c.dest)}${DESTS[c.dest].name}</span><span class="cut">${c.target}</span><span class="num">~${(c.tokens / 1000).toFixed(1)}k</span>`).join("")}</div><p>The ${Math.min(8, st.calls.length)} largest of ${st.calls.length} calls, in order.</p>` : ""}</div></div>`; };
      w.innerHTML = top() + `<div class="story"><nav>${days.map((d) => `<h3>${DAY(d)}</h3>${SESSIONS.filter((q) => q.day === d).sort((a, b) => b.live - a.live || b.end - a.end).map((q) => agentRow(q, q.id === pick)).join("")}`).join("")}</nav><div class="tale"><h2>${esc(s.title)}</h2><p class="dim" style="margin:4px 0 14px">${s.agent} in ${s.project}. ${state(s)}. ${fmt(t)} tokens${s.steps.length > 1 ? `, ${pct(mx, t)} of them on the prompt at ${clock(worst.at)}` : ""}.</p>${legend(KEYS.filter((k) => split(s.requests).by[k]))}<div style="height:16px"></div>${s.steps.map(step).join("")}</div></div>` + FOOT;
    };
    click(w, (k) => { const n = +k.slice(1); if (k[0] === "s") { pick = n; open = 0; } else open = open === n ? null : n; draw(); });
    draw();
  },
};

const app = document.createElement("div");
app.innerHTML = `<header class="board"><b>Lens</b>${PAGES.map(([k, h, n], i) => `<a href="${h}"${k === page ? " aria-current=page" : ""}>${i ? i + " " : ""}${n}</a>`).join("")}<button id="theme">Light / dark</button></header><main>${page === "index"
  ? `<div class="head"><h1>Five ways to rebuild Lens</h1><p>Three questions to answer: who is working, what burns tokens, where calls go.</p></div><div class="cards">${PAGES.slice(1).map((p, i) => `<a href="${p[1]}"><img src="previews/${p[1].replace(".html", ".webp")}" alt="${p[2]} sketch"><h2>${i + 1}. ${p[2]}</h2><p>${p[3]}</p></a>`).join("")}<div class="why"><h2 style="margin:0">Pick</h2><ul><li><b>Answer</b> as the home screen, <b>Story</b> as the page a session opens into. Together they answer all three questions. Today's charts, Context and Timing go.</li><li><b>Lanes</b> instead of Answer if you mostly want to watch agents live.</li><li><b>Drill-down</b> if the only goal is to cut the burn.</li></ul><p style="margin-top:18px">All sessions and numbers here are invented. The totals agree across the five sketches.</p></div></div>`
  : `<div class="head"><h1>${PAGES.indexOf(P)}. ${P[2]}</h1><p>${P[3]}</p></div><div class="win" id="win"></div><dl class="notes">${["You see first", "Tucked away", "Weak spot", "Build cost"].map((t, i) => `<div><dt>${t}</dt><dd>${P[4][i]}</dd></div>`).join("")}</dl>`}</main><div id="tip"></div>`;
document.body.prepend(app);
const root = document.documentElement, q = new URLSearchParams(location.search).get("theme");
let saved; try { saved = localStorage.getItem("lens-theme"); } catch {}
root.dataset.theme = q || saved || (matchMedia("(prefers-color-scheme:dark)").matches ? "dark" : "light");
el("theme").onclick = () => { root.dataset.theme = root.dataset.theme === "dark" ? "light" : "dark"; try { localStorage.setItem("lens-theme", root.dataset.theme); } catch {} };
addEventListener("mousemove", (e) => { const t = e.target.closest?.("[data-tip]"), b = el("tip"); if (!t) return void (b.style.display = "none"); b.textContent = t.dataset.tip; b.style.display = "block"; b.style.left = Math.min(e.clientX + 14, innerWidth - b.offsetWidth - 8) + "px"; b.style.top = Math.min(e.clientY + 14, innerHeight - b.offsetHeight - 8) + "px"; });
if (VIEWS[page]) VIEWS[page](el("win"));
}
