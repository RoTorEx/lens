// One session: waves and the iteration line on top; under them the list, or the chosen iteration as calls, context or tree.
const SHUT = new Set(), WIDE = 100;
const many = (s) => s.prompts.length * WIDE > $("#one").clientWidth - 48 - YL, tall = (p, c) => (c ? 150 : p ? 190 : 250);
const curOf = (s, p, c) => c ? c.req : p && ST.tab === "ctx" ? ptOf(s, p) : null;

/* A strip with the whole session. It is the scroll bar of the timeline: drag it, or click a place. */
const miniBar = (s) => `<div class="mrow">${ST.fit ? `<span class="dim">All ${s.prompts.length} iterations at once. Zoom in to read their names.</span>` : '<div class="mini" id="mini"></div>'}<button class="btn sm" ${act("fit", () => { ST.fit = !ST.fit; ST.sx = null; draw(); })}>${ST.fit ? "Zoom in" : `Fit all ${s.prompts.length}`}</button></div>`;
const drawMini = (s, sc, t) => {
  const el = $("#mini"); if (!el) return; const W = el.clientWidth, H = 30, m = axis(s, W, 0, 0, s.prompts.length - 1, 2), Y = (v) => H - (v / YMAX) * H, k = W / t.W;
  const runs = []; s.reqs.forEach((q, i) => { if (!i || q.cut || s.reqs[i - 1].p !== q.p) runs.push([]); runs.at(-1).push(i); });
  el.innerHTML = `${svg(W, H, `${runs.map((R) => `<path class="ms${ST.it === s.reqs[R[0]].p ? " on" : ""}" d="M${m(R[0])},${H}L${R.map((i) => `${m(i).toFixed(1)},${Y(s.reqs[i].ctx).toFixed(1)}`).join("L")}L${m.end(R.at(-1)).toFixed(1)},${Y(s.reqs[R.at(-1)].ctx).toFixed(1)}V${H}Z"/>`).join("")}${s.reqs.filter((q) => q.cut).map((q) => `<line class="cutl" x1="${m(q.i)}" x2="${m(q.i)}" y1="0" y2="${H}"/>`).join("")}`, "Whole session")}<div class="win"></div>`;
  // Both axes hold the same iterations, so the frame is placed by iteration, not by a plain ratio.
  const win = $(".win", el), map = (from, to, x) => { const P = s.prompts, p = P.find((q) => x <= from.X[q.i] + from.w[q.i]) || P.at(-1); return to.X[p.i] + clamp((x - from.X[p.i]) / from.w[p.i], 0, 1) * to.w[p.i]; };
  const place = () => { const a = map(t, m, sc.scrollLeft), b = map(t, m, sc.scrollLeft + sc.clientWidth); win.style.left = a + "px"; win.style.width = Math.max(8, b - a) + "px"; };
  sc.addEventListener("scroll", () => { ST.sx = sc.scrollLeft; place(); }); place();
  el.onpointerdown = (e) => { el.setPointerCapture(e.pointerId); const mv = (x) => (sc.scrollLeft = map(m, t, clamp(x.clientX - el.getBoundingClientRect().left, 0, W)) - sc.clientWidth / 2); mv(e); el.onpointermove = mv; el.onpointerup = () => (el.onpointermove = null); };
};
const drawTimeline = (s, p, c) => {
  const el = $("#wv"), view = el.clientWidth - YL, wide = many(s) && !ST.fit, W = wide ? Math.max(view, s.prompts.length * WIDE) : view, t = axis(s, W, 0, 0, s.prompts.length - 1, wide ? 62 : 26); t.view = view;
  el.innerHTML = timeline(s, t, { h: tall(p, c), sel: p ? p.i : null, cur: curOf(s, p, c) }); const sc = $("#tsc"); wireChart($(".tl", sc), s, t);
  if (wide) { const x = p ? t.X[p.i] : 0, w = p ? t.w[p.i] : 0; sc.scrollLeft = ST.sx ?? 0; if (p && (x < sc.scrollLeft + 10 || x + w > sc.scrollLeft + view - 10)) sc.scrollLeft = x - (view - w) / 2; ST.sx = sc.scrollLeft; }
  drawMini(s, sc, t);
};

/* Tree. Only what the logs record: prompt, its requests in order, the calls each request sent, the subagent a call started. */
const chip = (s, c) => `<a class="chp${ST.call === c.n ? " on" : ""}${c.failed ? " no" : ""}" id="r${c.n}" href="#s${s.id}/c${c.n}"${ST.call ? " data-swap" : ""} data-tip="${DEST[c.dest]}, ${esc(c.target)}${c.failed ? ", failed" : ""}\n${clock(c.at)}, took ${took(c.took)}, returned ~${fmt(c.size)}\nClick to open">${sw(c.dest)}${c.failed ? "✕ " : ""}${c.sub ? "Subagent " : ""}${esc(c.target)}</a>`;
const chipW = (c) => (c.target.length + (c.failed ? 2 : 0) + (c.sub ? 9 : 0)) * 7.3 + 32;
const flow = (s, reqs, W, plain) => {
  let out = "", row = [], w = 0, at = null; const flush = () => { if (row.length) out += `<div class="tr"><span class="num dim">${clock(at)}</span><div class="flw">${row.join(plain ? "" : '<i class="arr">→</i>')}</div></div>`; row = []; w = 0; };
  reqs.forEach((q) => {
    if (q.cut) { flush(); out += `<p class="cutn"><b>${cutText(q)}</b> at ${clock(q.at)}. The same iteration goes on.</p>`; }
    const C = q.calls, A = C.filter((c) => c.sub); if (!C.length) return;
    (plain ? C.map((c) => [c]) : [C]).forEach((G) => { const need = sum(G, chipW) + (G.length > 1 ? 14 + G.length * 4 : 0) + (plain ? 6 : 24); if (w + need > W - 52) flush(); if (!row.length) at = G[0].at; row.push(G.length > 1 ? `<span class="tog" data-tip="${G.length} calls sent by one request">${G.map((c) => chip(s, c)).join("")}</span>` : chip(s, G[0])); w += need; });
    if (A.length) { flush(); A.forEach((c) => (out += branch(s, c, W - 34))); }
  });
  flush(); return out;
};
const branch = (s, c, W) => { const a = c.sub, open = !SHUT.has(c.n); return `<section class="sub"><button class="sh" aria-expanded="${open}" ${act("shut" + c.n, () => { open ? SHUT.add(c.n) : SHUT.delete(c.n); draw(); })}><i>${open ? "▾" : "▸"}</i><b>${esc(a.kind)}</b> <span>${esc(a.task)}</span><small>${plural(a.reqs.length, "request")}, ${plural(a.calls.length, "call")}${a.failed ? `, <span class="bad">✕ ${a.failed}</span>` : ""}, ${fmt(a.burn)} burned</small></button>${open ? flow(s, a.reqs, W, codex(s)) : ""}</section>`; };
const treeView = (s, p, W) => {
  const R = s.reqs.slice(p.from, p.to + 1), cx = codex(s);
  return `<p class="dim key1">${cx ? `${plural(R.length, "request")}, ${plural(p.calls.length, "command")}, in the order they ran. Codex does not log which script ran which command, so no such line is drawn.` : `${plural(R.length, "request")}, ${plural(p.calls.length, "call")}. An arrow leads to the next request. Calls in one frame were sent by the same request.`} ${legend(p.count)}</p>${badge(cx ? "part" : "yes", cx ? "Lens knows the order. No log names the script that ran a command." : "Lens already links prompts, requests and calls.")} ${p.subs.length ? badge("calc", "Subagents are in the logs, but Lens skips their files today.").replace("Must be computed", "Subagents: must be read") : ""}<div class="tree"><p class="nd"><b>${by(p)}</b> ${esc(p.text)}</p>${flow(s, R, W - 20, cx)}<p class="nd"><b class="st-${p.state}">${STATE[p.state]}</b> ${esc(p.outcome)}</p></div>`;
};
// The same tree for the whole session, one line per iteration: a column is a request, a square is a call.
const treeAll = (s, W) => {
  const mx = Math.max(...s.prompts.map((p) => p.to - p.from + 1)), room = W - (W > 1100 ? 640 : 470), st = clamp(room / mx, 2, 9), sq = Math.min(6, st - 0.6), open = (p) => act("ti" + p.i, () => { ST.tab = "tree"; go(`#s${s.id}/i${p.i + 1}`); });
  const strip = (p) => { const R = s.reqs.slice(p.from, p.to + 1), H = 24; return svg(R.length * st + 4, H, R.map((q, j) => `${q.cut ? `<line class="cutl" x1="${j * st}" x2="${j * st}" y1="0" y2="${H}"/>` : ""}${q.calls.slice(0, 3).map((c, k) => c.failed ? `<path class="fx1" d="M${j * st + 0.5},${H - 7 - k * 7.5}l${Math.max(sq, 4)},6m0,-6l-${Math.max(sq, 4)},6"/>` : `<rect x="${j * st + 0.5}" y="${H - 7 - k * 7.5}" width="${sq}" height="6" rx="1" fill="${col(c.dest)}"/>`).join("")}`).join(""), `${R.length} requests`); };
  return `<p class="dim key1">${codex(s) ? "A column is a request, a square is a command that ran at it." : "A column is a request, a square is a call it sent."} A cross is a failed call, a tall line is a compaction. ${legend(s.count)}</p><div class="tall">${s.prompts.map((p) => `<button class="tp" id="it${p.i + 1}" ${open(p)}><span class="pn">${p.i + 1}</span><b class="cut">${esc(p.text)}</b><span class="num dim">${plural(p.calls.length, "call")}${p.failed ? `, <span class="bad">✕ ${p.failed}</span>` : ""}</span>${strip(p)}</button>${p.subs.map((a) => `<a class="tsb" style="margin-left:${20 + a.depth * 22}px" href="#s${s.id}/c${a.parent.n}">${sw("agents")}<b>${esc(a.kind)}</b> <span class="cut">${esc(a.task)}</span> <span class="dim num">${plural(a.calls.length, "call")}, ${fmt(a.burn)} burned</span></a>`).join("")}`).join("")}</div>`;
};
const pane = (s, c) => c ? `<aside class="col dr" data-keep="c${c.n}">${callView(s, c)}</aside>` : "";
VIEW.one = {
  html: (s, p, c) => `${p ? "" : about(s)}<div class="pad">${p ? "" : `<div class="cap"><h2>Context over time</h2>${badge("part", "Lens draws context by kind of message. The split into shell, files and the rest must be computed.")}${legend(Object.assign({}, ...s.reqs.map((q) => q.by)))}</div>`}${many(s) && !c ? miniBar(s) : ""}<div class="cw" id="wv" style="height:${tall(p, c)}px"></div></div>${p ? `<section class="sheet${c ? " two" : ""}"><div class="main">${c ? "" : itHead(s, p)}${itBody(s, p)}</div>${pane(s, c)}</section>` : `<div class="tabs t0" role="tablist">${[["its", "Iterations"], ["tree", "Tree"]].map(([k, n]) => `<button role="tab" aria-selected="${ST.top === k}" ${act("top:" + k, () => { ST.top = k; draw(); })}>${n}</button>`).join("")}<span class="sp"></span><span class="dim">Choose an iteration: on the line above or here.</span></div><div class="col pad grow" data-keep="its${ST.top}" id="ibd">${ST.top === "tree" ? '<div id="tree"></div>' : itTable(s)}</div>`}`,
  after(s, p, c) { drawTimeline(s, p, c); const el = $("#tree"); if (el) el.innerHTML = p ? treeView(s, p, el.clientWidth) : treeAll(s, el.clientWidth); if (p) fillMap(s, p); },
};
