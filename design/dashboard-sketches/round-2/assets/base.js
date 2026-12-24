// Helpers shared by the five sketches: formatting, charts, tooltip, theme, board bar.
const PAGES = [
  ["reader", "01-reader.html", "Reader", "Two panes", "Like a mail app. The list stays on the left, the session reads top to bottom on the right.", "The list is narrow, so it compares sessions on three facts, not ten."],
  ["table", "02-table.html", "Table", "Two screens", "Everything is a table: one row per session, then one row per call. Sort, filter and group both.", "Exact but dry. The order of events is harder to feel than in the others."],
  ["calendar", "03-calendar.html", "Calendar", "Two real windows", "Sessions sit where they happened in the week. Each opens in its own window, so two can be compared.", "Hard to rank by size, and with two windows open the week is mostly covered."],
  ["shapes", "04-shapes.html", "Shapes", "Two screens and a strip", "Every session is drawn as its own picture of filling context. Open one and see what lies inside at any moment.", "You have to learn to read the shapes. Text details come second."],
  ["outline", "05-outline.html", "Outline", "One window", "One long list that unfolds in place: day, session, prompt, call. The columns mean the same at every level.", "A long session pushes its neighbours far away."],
];
const page = document.body.dataset.page, params = new URLSearchParams(location.search);
const $ = (id) => document.getElementById(id), sum = (a, f = (x) => x) => a.reduce((n, x) => n + f(x), 0);
const esc = (s) => String(s).replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);
const fmt = (n) => n >= 1e8 ? Math.round(n / 1e6) + "M" : n >= 1e6 ? (n / 1e6).toFixed(1) + "M" : n >= 1e4 ? Math.round(n / 1000) + "k" : n >= 1000 ? (n / 1000).toFixed(1) + "k" : Math.round(n) + "";
const pct = (a, b) => { const v = (a / b) * 100; return v > 0 && v < 1 ? "<1%" : Math.round(v) + "%"; };
const clock = (m) => `${Math.floor(m / 60)}:${String(Math.floor(m % 60)).padStart(2, "0")}`;
const span = (m) => m >= 60 ? `${Math.floor(m / 60)}h ${m % 60 ? (m % 60) + "m" : ""}`.trim() : m + "m";
const plural = (n, w) => `${n.toLocaleString("en-US")} ${w}${n === 1 ? "" : "s"}`;
const DAYNAME = (d) => ["Today", "Yesterday"][d] || new Date(2026, 11, 23 - d).toLocaleDateString("en-GB", { weekday: "long" });
const DAYDATE = (d) => new Date(2026, 11, 23 - d).toLocaleDateString("en-GB", { day: "numeric", month: "short" });
const col = (k) => `var(--${k})`, bg = (k) => k === "gap" ? "background:var(--hatch)" : `background:${col(k)}`;
const sw = (k) => `<i class="sw" style="${bg(k)}"></i>`;
const state = (s) => s.live ? '<span class="live">Working</span>' : `${clock(s.start)} to ${clock(s.end)}`;
const when = (s) => s.live ? '<span class="live">Working</span>' : s.day ? `${DAYNAME(s.day).slice(0, s.day === 1 ? 9 : 3)} ${clock(s.start)}` : `Today ${clock(s.start)}`;
const MAXBURN = Math.max(...SESSIONS.map((s) => s.burn)), YMAX = 305000;
const PROJECTS = [...new Set(SESSIONS.map((s) => s.project))].sort(), AGENTS = [...new Set(SESSIONS.map((s) => s.agent))];
const mix = (by, h = 8) => { const t = sum(Object.values(by)); return `<span class="mix" style="height:${h}px">${KEYS.filter((k) => by[k]).map((k) => `<i style="flex:${by[k] / t} 1 0;${bg(k)}" data-tip="${CAUSE[k]}\n${fmt(by[k])}, ${pct(by[k], t)}"></i>`).join("")}</span>`; };
const bar = (v, max, k = "start", h = 7) => `<span class="bar" style="height:${h}px"><i style="width:${(v / max) * 100}%;${bg(k)}"></i></span>`;
const counts = (c) => DK.filter((k) => c[k]).sort((a, b) => c[b] - c[a]).map((k) => `<span class="cnt">${sw(k)}${DEST[k]} ${c[k]}</span>`).join("");
const legend = (keys) => `<div class="legend">${keys.map((k) => `<span>${sw(k)}${CAUSE[k]}</span>`).join("")}</div>`;
const ORDER = ["start", ...DK, "chat", "gap"];

// Context by request, stacked by cause. Text sits outside the SVG so it never stretches.
const area = (s, points = 700, A = 0, B = s.reqs.length) => {
  const N = B, step = Math.max(1, (B - A) / points), ix = []; for (let x = A; x < N; x += step) ix.push(Math.floor(x)); if (ix.at(-1) !== N - 1) ix.push(N - 1);
  const base = ix.map(() => 0);
  return `<svg class="area" viewBox="${A} 0 ${N - A} ${YMAX}" preserveAspectRatio="none">${ORDER.filter((k) => s.by[k]).map((k) => {
    const lo = [...base]; ix.forEach((r, j) => (base[j] += s.reqs[r].by[k] || 0));
    let up = "", down = ""; ix.forEach((r, j) => { const x1 = ix[j + 1] ?? N; up += `L${r},${YMAX - base[j]}L${x1},${YMAX - base[j]}`; down = `L${x1},${YMAX - lo[j]}L${r},${YMAX - lo[j]}` + down; });
    return `<path d="M${up.slice(1)}${down}Z" fill="${k === "gap" ? "var(--gap)" : col(k)}"/>`;
  }).join("")}</svg>`;
};
// Full chart: area, prompt numbers, cleanups, one lane per destination, a marker on the picked request.
const chart = (s, { h = 170, lanes = true, sel = null, only = null } = {}) => {
  const N = s.reqs.length, used = DK.filter((k) => s.count[k]), L = 14, at = (i) => (i / N) * 100;
  const marks = lanes ? `<div class="lanes"><div class="lnames">${used.map((k) => `<span>${DEST[k]}</span>`).join("")}</div><svg viewBox="0 0 ${N} ${used.length * L}" preserveAspectRatio="none" style="height:${used.length * L}px">${s.calls.filter((c) => !only || only(c)).map((c) => { const m = 2 + Math.min(1, Math.sqrt(c.size / 9000)) * (L - 4); return `<rect x="${c.req}" y="${(used.indexOf(c.dest) + 1) * L - m - 1}" width=".82" height="${m}" fill="${col(c.dest)}"/>`; }).join("")}</svg></div>` : "";
  return `<div class="chart" data-chart="${s.id}"><div class="plot" style="height:${h}px"><span class="ylab" style="bottom:${(200000 / YMAX) * 100}%"><b>200k</b></span><span class="ylab" style="bottom:${(100000 / YMAX) * 100}%"><b>100k</b></span>${area(s)}${s.prompts.map((p) => `<span class="pm" style="left:${at(p.from)}%"><b>${p.i + 1}</b></span>`).join("")}${s.reqs.filter((r) => r.cut).map((r) => `<span class="cm" style="left:${at(r.i)}%" data-tip="Context cleaned up at ${clock(r.at)}\n${fmt(r.cut)} down to ${fmt(r.ctx)}"></span>`).join("")}</div>${marks}${sel === null ? "" : `<span class="cur" style="left:${at(sel + 0.5)}%"></span>`}</div>`;
};
const reqTip = (s, i) => { const r = s.reqs[i]; return `Request ${i + 1} of ${s.reqs.length}, ${clock(r.at)}\nContext ${fmt(r.ctx)}, ${fmt(r.fresh)} new${r.cut ? "\nCleaned up here" : ""}${r.calls.length ? "\nCalled " + r.calls.map((c) => `${c.target} ~${fmt(c.size)}`).join(", ") : ""}`; };
const hitReq = (e, box) => { const s = SESSIONS[box.dataset.chart], b = box.getBoundingClientRect(); return [s, Math.max(0, Math.min(s.reqs.length - 1, Math.floor(((e.clientX - b.left) / b.width) * s.reqs.length)))]; };

// Replace a region without losing scroll positions or focus.
const put = (el, html) => {
  const keep = {}, a = document.activeElement, id = a?.id, key = a?.dataset?.k, pos = a?.selectionStart; el.querySelectorAll("[data-keep]").forEach((x) => (keep[x.dataset.keep] = [x.scrollTop, x.scrollLeft]));
  const had = el.contains(a); el.innerHTML = html;
  el.querySelectorAll("[data-keep]").forEach((x) => { const v = keep[x.dataset.keep]; if (v) [x.scrollTop, x.scrollLeft] = v; });
  if (had) { const n = id ? $(id) : key ? el.querySelector(`[data-k="${CSS.escape(key)}"]`) : null; n?.focus({ preventScroll: true }); if (n && pos != null && n.setSelectionRange && n.type !== "range") n.setSelectionRange(pos, pos); }
};
const SORTS = { recent: ["Newest first", (a, b) => b.live - a.live || a.day - b.day || b.end - a.end], burn: ["Most burned", (a, b) => b.burn - a.burn], calls: ["Most calls", (a, b) => b.calls.length - a.calls.length], peak: ["Largest context", (a, b) => b.peak - a.peak], cuts: ["Most cleanups", (a, b) => b.cuts - a.cuts || b.burn - a.burn], name: ["Name", (a, b) => a.title.localeCompare(b.title)] };
const F = { q: "", sort: "recent", project: "", agent: "" };
const pickList = () => SESSIONS.filter((s) => (!F.project || s.project === F.project) && (!F.agent || s.agent === F.agent) && (!F.q || (s.title + s.project + s.prompts.map((p) => p.text).join(" ")).toLowerCase().includes(F.q.toLowerCase()))).sort(SORTS[F.sort][1]);
const select = (id, cur, opts) => `<select id="${id}" aria-label="${id}">${opts.map(([v, n]) => `<option value="${v}"${v === cur ? " selected" : ""}>${n}</option>`).join("")}</select>`;
const filters = (sort = true) => `<input id="q" type="search" placeholder="Search name or prompt" aria-label="Search" value="${esc(F.q)}">${sort ? select("sort", F.sort, Object.entries(SORTS).map(([k, v]) => [k, v[0]])) : ""}${select("project", F.project, [["", "All projects"], ...PROJECTS.map((p) => [p, p])])}${select("agent", F.agent, [["", "All agents"], ...AGENTS.map((p) => [p, p])])}`;
const onFilters = (el, f) => { const h = (e) => { if (e.target.id in F) { F[e.target.id] = e.target.value; f(); } }; el.addEventListener("input", h); };
const onKey = (el, f) => el.addEventListener("click", (e) => { const b = e.target.closest("[data-k]"); if (b && el.contains(b)) f(b.dataset.k, b, e); });
const NONE = '<p class="none">No session matches. Clear the search or the filters.</p>';
const FOOT = "Burned: everything the model read on each request, repeats from cache included. New: the part that was not in cache. Sizes with ~ and the split by cause are estimates.";

// The step-by-step body used by Reader and Calendar: prompts, each with its calls.
const promptBlock = (s, p, open, sel) => `<li class="prompt${sel !== null && s.reqs[sel].p === p.i ? " here" : ""}" id="p${s.id}-${p.i}">${p.pause > 60 ? `<p class="gapnote">${span(p.pause)} pause${s.reqs[p.from].fresh > 90000 ? `, then ${fmt(s.reqs[p.from].fresh)} were sent again as new` : ""}</p>` : ""}<button class="ph" data-k="p${p.i}" aria-expanded="${open}"><span class="pn">${p.i + 1}</span><span class="pt">${esc(p.text)}</span><b class="num">${fmt(p.burn)}</b></button><div class="pb"><div style="width:${Math.max(4, (p.burn / Math.max(...s.prompts.map((x) => x.burn))) * 100)}%">${mix(p.by)}</div><div class="pm2"><span class="num">${clock(p.at)}, ${span(p.dur)}</span><span class="num">Context ${fmt(p.open)} to ${fmt(p.close)}</span>${counts(p.count)}</div>${p.cuts.map((r) => `<span class="cutnote">Full at ${fmt(r.cut)}, cleaned up to ${fmt(r.ctx)} at ${clock(r.at)}</span>`).join("")}${open ? callList(s, p, sel) : ""}</div></li>`;
const callList = (s, p, sel) => { const mx = Math.max(...p.calls.map((c) => c.burn)); return `<div class="calls"><div class="call hd"><span>Time</span><span>Went to</span><span></span><span class="num">Result</span><span class="num">Times read</span><span></span><span class="num">Burned</span></div>${p.calls.map((c) => `<button class="call${sel === c.req ? " on" : ""}" data-k="r${c.req}"><span class="num dim">${clock(c.at)}</span><span>${sw(c.dest)}${DEST[c.dest]}</span><span class="cut">${esc(c.target)}</span><span class="num">~${fmt(c.size)}</span><span class="num dim">${c.reads}×</span>${bar(c.burn, mx, c.dest, 6)}<span class="num">~${fmt(c.burn)}</span></button>`).join("")}</div>`; };
const facts = (s) => `<dl class="facts">${[["Burned", fmt(s.burn)], ["New", fmt(s.fresh)], ["Written", fmt(s.out)], ["Requests", s.reqs.length], ["Calls", s.calls.length], ["Largest context", fmt(s.peak)], ["Cleanups", s.cuts], ["Active", span(s.active)]].map(([a, b]) => `<div><dt>${a}</dt><dd>${b}</dd></div>`).join("")}</dl>`;

// Board bar, theme, tooltip.
{
  const bar = document.createElement("header"); bar.className = "board";
  bar.innerHTML = `<b>Lens, round 2</b><a href="index.html"${page === "index" ? " aria-current=page" : ""}>Overview</a>${PAGES.map((p, i) => `<a href="${p[1]}"${p[0] === page ? " aria-current=page" : ""}>${i + 1} ${p[2]}</a>`).join("")}<button id="theme">Light / dark</button>`;
  const app = document.createElement("main"), tip = document.createElement("div"); app.id = "app"; app.className = "v-" + page; tip.id = "tip"; document.body.prepend(bar, app, tip);
  const root = document.documentElement; let saved; try { saved = localStorage.getItem("lens-theme"); } catch {}
  root.dataset.theme = params.get("theme") || saved || (matchMedia("(prefers-color-scheme:dark)").matches ? "dark" : "light");
  $("theme").onclick = () => { root.dataset.theme = root.dataset.theme === "dark" ? "light" : "dark"; try { localStorage.setItem("lens-theme", root.dataset.theme); } catch {} };
  addEventListener("mousemove", (e) => {
    const t = e.target.closest?.("[data-tip]"), c = !t && e.target.closest?.("[data-chart]"); document.querySelectorAll(".hov").forEach((x) => x.remove());
    if (!t && !c) return void (tip.style.display = "none");
    if (c) { const [s, i] = hitReq(e, c), l = document.createElement("span"); l.className = "hov"; l.style.left = ((i + 0.5) / s.reqs.length) * 100 + "%"; c.append(l); tip.textContent = reqTip(s, i); } else tip.textContent = t.dataset.tip;
    tip.style.display = "block"; tip.style.left = Math.min(e.clientX + 14, innerWidth - tip.offsetWidth - 8) + "px"; tip.style.top = Math.min(e.clientY + 16, innerHeight - tip.offsetHeight - 8) + "px";
  });
}
