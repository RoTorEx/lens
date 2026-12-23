// Lens dashboard: Home and one session on one page. This file holds the
// shared marks and the session view; home.js holds the charts, the table and
// the router. Data comes from the `lens watch` API, or from
// window.LensFixture on the design board. Colours come only from tokens.css.
window.Dash = (() => {
  'use strict';

  const MIN = 60e3;
  const $ = (s, r = document) => r.querySelector(s);
  const $$ = (s, r = document) => [...r.querySelectorAll(s)];
  const sum = (a, f = (x) => x) => a.reduce((n, x) => n + f(x), 0);
  const clamp = (v, a, b) => Math.max(a, Math.min(b, v));
  const esc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);
  const pad2 = (v) => String(v).padStart(2, '0');

  // ---------------------------------------------------------------- words
  const int = (n) => Math.round(n).toLocaleString('en-US');
  const fmt = (n) => (n >= 1e10 ? `${(n / 1e9).toFixed(0)}B` : n >= 1e9 ? `${(n / 1e9).toFixed(1)}B`
    : n >= 1e8 ? `${Math.round(n / 1e6)}M` : n >= 1e6 ? `${(n / 1e6).toFixed(1)}M`
      : n >= 1e4 ? `${Math.round(n / 1e3)}k` : n >= 1e3 ? `${(n / 1e3).toFixed(1)}k` : `${Math.round(n)}`);
  const pct = (a, b) => { const v = b ? (a / b) * 100 : 0; return v > 0 && v < 1 ? '<1%' : `${Math.round(v)}%`; };
  const plural = (n, w) => `${int(n)} ${w}${n === 1 ? '' : 's'}`;
  const times = (n) => (n === 1 ? 'once' : n === 2 ? 'twice' : `${int(n)} times`);
  const clock = (at, seconds) => {
    if (at == null) return 'no time';
    const d = new Date(at);
    return `${d.getHours()}:${pad2(d.getMinutes())}${seconds ? `:${pad2(d.getSeconds())}` : ''}`;
  };
  const span = (ms) => {
    const m = Math.round(ms / MIN);
    if (m >= 60) return `${Math.floor(m / 60)}h${m % 60 ? ` ${m % 60}m` : ''}`;
    return m ? `${m}m` : `${Math.max(1, Math.round(ms / 1e3))}s`;
  };
  const took = (ms) => (ms == null ? 'not logged' : ms < 100 ? '<0.1s' : ms >= 10 * MIN ? span(ms) : Math.round(ms / 1e3) >= 60 ? `${Math.floor(Math.round(ms / 1e3) / 60)}m ${Math.round(ms / 1e3) % 60}s`
    : ms >= 1e4 ? `${Math.round(ms / 1e3)}s` : `${(ms / 1e3).toFixed(1)}s`);
  const midnight = (at) => new Date(at).setHours(0, 0, 0, 0);
  const daysAgo = (at, now) => Math.round((midnight(now) - midnight(at)) / 864e5);
  const dayName = (at, now, short) => {
    const n = daysAgo(at, now);
    if (n === 0) return 'Today';
    if (n === 1) return 'Yesterday';
    if (n < 7) return new Date(at).toLocaleDateString('en-GB', { weekday: short ? 'short' : 'long' });
    return new Date(at).toLocaleDateString('en-GB', { day: 'numeric', month: 'short' });
  };

  const CLIENTS = { claude: 'Claude Code', codex: 'Codex', qwen: 'Qwen Code', kimi: 'Kimi Code', antigravity: 'Antigravity CLI', gemini: 'Gemini CLI' };
  const client = (id) => CLIENTS[id] || id;
  const DEST = { shell: 'Shell', files: 'Files', browser: 'Browser', apps: 'Apps', web: 'Web', agents: 'Subagents', other: 'Other tools' };
  const SHORT = { ...DEST, start: 'Instructions', chat: 'Messages', gap: 'Not explained' };
  const CAUSE = {
    start: 'Instructions and tools', shell: 'Shell output', files: 'Files', browser: 'Browser pages', apps: 'Connected apps',
    web: 'Web pages', agents: 'Subagents', other: 'Other tools', chat: 'Messages and replies', gap: 'Not explained by the log',
  };
  const ORDER = Object.keys(CAUSE);
  const COLOR = {
    start: 'var(--colors-ink-muted)', shell: 'var(--colors-series1)', files: 'var(--colors-series2)', browser: 'var(--colors-series3)',
    apps: 'var(--colors-series4)', web: 'var(--colors-series6)', agents: 'var(--colors-series7)', other: 'var(--colors-series5)',
    chat: 'var(--colors-structure2)', gap: 'url(#dx-hatch)',
  };
  // What is not explained is a remainder of estimates, so it is one too.
  const est = (k) => (k ? '~' : '');
  const bg = (k) => (k === 'gap'
    ? 'background:repeating-linear-gradient(135deg,var(--colors-structure1) 0 3px,var(--colors-hatch) 3px 4px)'
    : `background:${COLOR[k]}`);
  const swatch = (k) => `<i class="dx-sw" style="${bg(k)}"></i>`;
  const STATE = { done: '✓ Finished', asked: '? Ended with a question', stopped: '■ Stopped', live: 'Working', open: 'No end in the log' };
  const BY = { you: 'You asked', task: 'A background task finished', none: 'No prompt in the log' };
  const dot = '<span class="lx-muted">·</span>';
  const failedMark = (n) => (n ? `<span class="dx-bad">✕ ${int(n)}</span>` : dot);
  const bar = (v, max, k = 'start', h = 6) => `<span class="dx-bar" style="height:${h}px"><i style="width:${(v / (max || 1)) * 100}%;${bg(k)}"></i></span>`;
  const legend = (keys) => `<span class="dx-lg">${ORDER.filter((k) => keys.has(k)).map((k) => `<span>${swatch(k)}${SHORT[k]}</span>`).join('')}</span>`;

  // ---------------------------------------------------------------- svg
  const text = (x, y, t, o = '') => `<text x="${x}" y="${y}" ${o}>${t}</text>`;
  const svg = (W, H, body, label) => `<svg class="dx-svg" width="${W}" height="${H}" viewBox="0 0 ${W} ${H}" role="group" aria-label="${esc(label)}">${body}</svg>`;
  const DEFS = '<svg width="0" height="0" class="dx-defs" aria-hidden="true"><defs><pattern id="dx-hatch" width="6" height="6" patternUnits="userSpaceOnUse" patternTransform="rotate(45)"><rect width="6" height="6" fill="var(--colors-structure1)"/><rect width="1.5" height="6" fill="var(--colors-hatch)"/></pattern></defs></svg>';
  // Round values below `max`, about `n` of them.
  const nice = (max, n = 3) => {
    const e = 10 ** Math.floor(Math.log10(max / n || 1));
    const step = [1, 2, 5, 10].map((k) => k * e).find((v) => max / v <= n + 0.6) || max;
    const out = [];
    for (let v = step; v < max; v += step) out.push(v);
    return out;
  };
  const round = (v) => fmt(v).replace(/\.0(?=[kMB])/, '');

  // Buttons and rows register their handler under a key, so a redraw can
  // give the focus back to the same control.
  const acts = {};
  const act = (key, f) => { acts[key] = f; return `data-a="${esc(key)}"`; };

  // ---------------------------------------------------------------- data
  class ApiError extends Error {
    constructor(message, status, code) { super(message); this.status = status; this.code = code; }
  }
  const getJson = async (url) => {
    let response;
    try {
      response = await fetch(url, { headers: { Accept: 'application/json' } });
    } catch {
      throw new ApiError('Lens is not reachable. Check that lens watch is still running, then refresh.', 0, 'offline');
    }
    const body = await response.json().catch(() => ({ error: `HTTP ${response.status}` }));
    if (!response.ok || body.error) throw new ApiError(body.error || `HTTP ${response.status}`, response.status, body.code);
    return body;
  };
  const fixture = window.LensFixture;
  const api = {
    home: (q) => (fixture ? fixture.home(q) : getJson(`/api/home?${new URLSearchParams(q)}`)),
    facts: (q) => getJson(`/api/facts?${new URLSearchParams(q)}`),
    call: (id, call) => (fixture ? fixture.call(id, call) : getJson(`/api/call?${new URLSearchParams({ id, call })}`)),
    story: (id) => (fixture ? fixture.story(id) : getJson(`/api/story?${new URLSearchParams({ id })}`)),
  };

  const PAUSE_WORD = 'Pause';
  // Turns the API's compact rows into what the views read.
  const model = (raw) => {
    const s = { ...raw, cutSet: new Set(raw.cuts), live: false };
    s.reqs = raw.requests.map(([at, input, cached, output, split], i) => ({
      i, at, ctx: input, cached, output, by: Object.fromEntries(raw.classes.map((k, j) => [k, split[j]]).filter(([, v]) => v > 0)),
      cut: s.cutSet.has(i) && i ? raw.requests[i - 1][1] : 0, calls: [],
    }));
    // Subagents keep their own requests and calls. Their calls continue the
    // numbering, and `own` names the subagent that made one.
    s.agents = (raw.agents || []).map((a, i) => ({
      ...a, i, own: true, calls: [], subs: [], reqs: a.requests.map(([at, input, cached, output], j) => ({ i: j, at, ctx: input, cached, output, cut: a.cuts.includes(j) && j ? a.requests[j - 1][1] : 0, calls: [] })),
    }));
    let last = null;
    for (const q of s.reqs) { if (q.at == null) q.at = last ?? raw.requests.find((r) => r[0] != null)?.[0] ?? null; last = q.at; }
    s.calls = raw.calls.map((c, n) => ({ ...c, n }));
    s.calls.forEach((c) => s.reqs[c.request].calls.push(c));
    s.all = [...s.calls];
    s.agents.forEach((a, i) => raw.agents[i].calls.forEach((x) => { const c = { ...x, n: s.all.length, own: a }; s.all.push(c); a.calls.push(c); a.reqs[c.request].calls.push(c); }));
    const byKey = new Map(s.all.map((c) => [c.key, c]));
    s.agents.forEach((a) => {
      a.parent = byKey.get(a.parent) || null;
      if (a.parent) (a.parent.subs ??= []).push(a);
      a.at = a.reqs.find((q) => q.at != null)?.at ?? a.parent?.at ?? s.reqs[0]?.at;
      a.burn = sum(a.reqs, (q) => q.ctx);
      a.failed = a.calls.filter((c) => c.failed).length;
    });
    s.prompts = raw.iterations.map((it, i) => {
      const reqs = s.reqs.slice(it.from, it.to + 1);
      const calls = reqs.flatMap((q) => q.calls);
      const at = it.at ?? reqs[0].at;
      const end = Math.max(it.end ?? at, ...calls.map((c) => (c.at ?? at) + (c.took ?? 0)), at + 1e3);
      reqs.forEach((q) => { q.p = i; });
      return {
        ...it, i, at, end, dur: end - at, calls, failed: calls.filter((c) => c.failed).length, burn: sum(reqs, (q) => q.ctx),
        cuts: reqs.filter((q) => q.cut), text: it.text || (it.by === 'task' ? 'Background task finished' : 'No prompt in the log'),
      };
    });
    // A subagent belongs to the iteration of the call that started it; one
    // without a link belongs to the iteration in which it started.
    s.prompts.forEach((p) => { p.subs = []; p.own = p.burn; p.badOwn = p.failed; p.count = p.calls.length; });
    s.agents.forEach((a) => {
      let top = a;
      a.depth = 1;
      while (top.parent?.own && a.depth < 20) { top = top.parent.own; a.depth += 1; }
      const p = top.parent ? s.prompts[s.reqs[top.parent.request].p] : s.prompts.filter((x) => x.at <= a.at).at(-1) || s.prompts[0];
      if (!p) return;
      Object.assign(a, { p: p.i, root: top.parent || null });
      p.subs.push(a);
      p.burn += a.burn;
      p.failed += a.failed;
      p.count += a.calls.length;
    });
    s.prompts.forEach((p, i) => { p.pause = i ? Math.max(0, p.at - s.prompts[i - 1].end) : 0; });
    const final = s.prompts.at(-1);
    if (final?.state === 'open' && raw.now - (raw.lastEvent ?? 0) < 5 * MIN) { final.state = 'live'; s.live = true; }
    s.sub = sum(s.agents, (a) => a.burn);
    s.burn = sum(s.reqs, (q) => q.ctx) + s.sub;
    s.failed = s.all.some((c) => c.failed != null) ? s.all.filter((c) => c.failed).length : null;
    s.peak = Math.max(1, ...s.reqs.map((q) => q.ctx));
    s.top = s.peak * 1.08;
    s.used = new Set(s.reqs.flatMap((q) => Object.keys(q.by)));
    s.pauses = s.prompts.filter((p) => p.pause > raw.idleGapMs);
    s.fresh = s.reqs.every((q) => q.cached == null) ? null : sum([...s.reqs, ...s.agents.flatMap((a) => a.reqs)], (q) => q.ctx - (q.cached ?? 0));
    return s;
  };

  // ---------------------------------------------------------------- state
  // `it` is an iteration index, `call` a call number from 0, `pt` the request
  // whose context is open, `bad` the filter for failed calls.
  const ST = { id: null, it: null, call: null, pt: null, tab: 'calls', top: 'its', bad: false, sx: null, fit: false, more: false };
  // The text of the open call. It is dropped when the call is closed.
  const OPEN = { key: null, data: null, error: null, full: false };
  const view = { s: null, root: null, go: () => {}, draw: () => {} };
  const base = (s) => `#s/${encodeURIComponent(s.id)}`;

  // ---------------------------------------------------------------- waves
  // Stacked context by class. A compaction starts a new shape, so the drop
  // is a cut and not a slope.
  const waves = (s, t, V, from, to, H) => {
    const runs = [];
    let run = [];
    for (let i = from; i <= to; i++) {
      if (run.length && s.reqs[i].cut) { runs.push(run); run = []; }
      run.push(i);
    }
    runs.push(run);
    const k = V / s.top;
    return `<g transform="matrix(1 0 0 -1 0 ${H})">${runs.map((R) => {
      const step = Math.max(1, Math.floor(R.length / 260));
      const ix = R.map((_, j) => j).filter((j) => j % step === 0 || j === R.length - 1);
      const low = ix.map(() => 0);
      return ORDER.map((c) => {
        if (!ix.some((j) => s.reqs[R[j]].by[c])) return '';
        const P = ix.map((j, n) => { const lo = low[n]; low[n] += s.reqs[R[j]].by[c] || 0; return [t(R[j]), low[n] * k, lo * k]; });
        const z = P.at(-1);
        P.push([t.end(R.at(-1)), z[1], z[2]]);
        const top = P.map((p) => `${p[0].toFixed(1)},${p[1].toFixed(1)}`).join('L');
        const bottom = P.reverse().map((p) => `${p[0].toFixed(1)},${p[2].toFixed(1)}`).join('L');
        return `<path class="dx-wv" d="M${top}L${bottom}Z" fill="${COLOR[c]}"/>`;
      }).join('');
    }).join('')}</g>`;
  };

  // ---------------------------------------------------------------- time axis
  // Iterations follow each other in proportion to their length. A pause takes
  // one fixed place, whatever its length: the context does not change in it.
  const PW = 16;
  const GAP = 3;
  const axis = (s, W, least = 30) => {
    const P = s.prompts;
    const long = (p) => p.pause > s.idleGapMs;
    const gap = P.map((p, i) => (i ? (long(p) ? PW : GAP) : 0));
    const room = Math.max(P.length, W - sum(gap));
    const min = Math.min(least, room / P.length);
    const small = new Set();
    let k = 0;
    for (let n = 0; n < P.length; n++) {
      k = (room - small.size * min) / Math.max(1, sum(P, (p) => (small.has(p.i) ? 0 : p.dur)));
      const add = P.filter((p) => !small.has(p.i) && p.dur * k < min);
      if (!add.length) break;
      add.forEach((p) => small.add(p.i));
    }
    const X = [];
    const w = [];
    let x = 0;
    P.forEach((p, i) => { x += gap[i]; X[i] = x; w[i] = small.has(i) ? min : p.dur * k; x += w[i]; });
    const t = (i) => { const p = P[s.reqs[i].p]; return X[p.i] + clamp((s.reqs[i].at - p.at) / p.dur, 0, 1) * w[p.i]; };
    const end = (i) => {
      const p = P[s.reqs[i].p];
      if (i !== p.to) return t(i + 1);
      return X[p.i + 1] === undefined ? X[p.i] + w[p.i] : X[p.i + 1] - GAP;
    };
    // The request under a horizontal position.
    const at = (px) => {
      let a = 0;
      let b = s.reqs.length - 1;
      while (a < b) { const m = Math.ceil((a + b) / 2); if (t(m) <= px) a = m; else b = m - 1; }
      return a;
    };
    return Object.assign(t, { X, w, W, end, at, long });
  };

  const cutText = (q) => `Compacted ${fmt(q.cut)} → ${fmt(q.ctx)}`;
  const YL = 44;
  const LINE = 34;
  const pauseText = (s, p) => `${PAUSE_WORD}, ${span(p.pause)}\n${clock(p.at - p.pause)} to ${clock(p.at)}, before iteration ${p.i + 1}`;
  const LABEL = 162;

  // The one timeline: context, named compactions, the line of iterations with
  // its pauses. The scale stays on the left, the rest may scroll.
  const timeline = (s, t, { h, sel, cur }) => {
    const C = s.reqs.filter((q) => q.cut);
    // Many compactions close together: names where they fit in two rows, a
    // line with a tooltip for the rest.
    const lanes = [];
    const labels = [];
    C.forEach((q) => {
      const x = t(q.i);
      const left = clamp(x - 9, 0, t.W - LABEL);
      let k = 0;
      while (lanes[k] > left - 6) k++;
      if (k > 1) return;
      lanes[k] = left + LABEL;
      labels.push({ q, left, k });
    });
    const LH = Math.max(lanes.length, 1) * 22;
    const y0 = LH + 4;
    const y1 = h - 20 - LINE;
    const V = y1 - y0;
    const Y = (v) => y1 - (v / s.top) * V;
    const ticks = nice(s.top, 3);
    const named = new Map(labels.map((l) => [l.q, l]));
    const cutTip = (q) => `${cutText(q)}\n${clock(q.at)}. The context was full, a summary replaced it.\nIteration ${q.p + 1} went on`;
    let lastTick = -99;
    let lastDay = null;
    const tick = (p) => {
      const x = t.X[p.i];
      const day = midnight(p.at);
      const label = day === lastDay || lastDay === null ? clock(p.at) : `${dayName(p.at, s.now, true)} ${clock(p.at)}`;
      if (x - lastTick < 40 + (label.length - 5) * 6 || x > t.W - label.length * 6.5) return '';
      lastTick = x + (label.length - 5) * 6;
      lastDay = day;
      return text(x + 1, y1 + 14, label);
    };
    const scale = svg(YL, h, ticks.map((v) => text(YL - 7, Y(v) + 4, round(v), 'text-anchor="end"')).join(''), 'Tokens in context');
    const body = `<g class="dx-wh" data-y0="${y0}">${ticks.map((v) => `<line class="dx-grid" x1="0" x2="${t.W}" y1="${Y(v)}" y2="${Y(v)}"/>`).join('')}
      <g transform="translate(0 ${y0})">${s.prompts.map((p) => `<g class="${sel !== null && sel !== p.i ? 'dx-off' : ''}">${waves(s, t, V, p.from, p.to, V)}</g>`).join('')}</g></g>
      ${C.map((q) => { const l = named.get(q); return `<line class="dx-cut" x1="${t(q.i)}" x2="${t(q.i)}" y1="${l ? y0 - LH + l.k * 22 + 18 : y0}" y2="${y1}"/>${l ? '' : `<rect class="dx-hit" x="${t(q.i) - 4}" y="${y0}" width="8" height="${V}" data-tip="${esc(cutTip(q))}"/>`}`; }).join('')}
      ${cur !== null && s.reqs[cur] ? `<line class="dx-cur" x1="${t(cur)}" x2="${t(cur)}" y1="${y0}" y2="${y1}"/><path class="dx-ink" d="M${t(cur) - 5},${y1 + 7}h10l-5,-7z"/>` : ''}
      ${s.prompts.map(tick).join('')}`;
    const line = s.prompts.map((p, i) => {
      const pause = i && t.long(p) ? `<button class="dx-ps" type="button" style="left:${t.X[i] - PW + GAP}px;width:${PW - 2 * GAP}px" data-tip="${esc(pauseText(s, p))}" aria-label="${esc(pauseText(s, p).replace('\n', ', '))}"></button>` : '';
      const on = sel === i;
      const tip = `Iteration ${i + 1}\n${p.text}\n${span(p.dur)}, ${plural(p.count, 'call')}, ${fmt(p.burn)} burned`;
      return `${pause}<a class="dx-ib${on ? ' dx-on' : ''}" href="${base(s)}${on ? '' : `/i${i + 1}`}"${on ? ' aria-current="true"' : ''} style="left:${t.X[i]}px;width:${t.w[i]}px" aria-label="Iteration ${i + 1}, ${esc(p.text)}" data-tip="${esc(tip)}">${t.w[i] > 15 ? `<b>${i + 1}</b>` : ''}${t.w[i] > 78 ? `<span class="dx-cut1">${esc(p.text)}</span>` : ''}</a>`;
    }).join('');
    return `<div class="dx-yl">${scale}</div>
      <div class="dx-tsc" id="dx-tsc" tabindex="${t.W > t.view + 1 ? 0 : -1}" aria-label="Timeline"><div class="dx-tl" style="height:${h}px;width:${t.W}px">${svg(t.W, h, body, 'Context over time')}
      ${labels.map(({ q, left, k }) => `<span class="dx-cl${sel !== null && sel !== q.p ? ' dx-faded' : ''}" style="left:${left}px;top:${y0 - LH + k * 22 - 2}px" data-tip="${esc(cutTip(q))}">${cutText(q)}</span>`).join('')}
      <div class="dx-line" style="top:${h - LINE}px">${line}</div></div></div>`;
  };

  // Hover and click on the chart: another iteration is chosen; inside the
  // chosen one the context at that moment opens.
  const wireChart = (box, s, t) => {
    const g = $('.dx-wh', box);
    const r = document.createElementNS('http://www.w3.org/2000/svg', 'rect');
    const y0 = Number(g.dataset.y0);
    Object.entries({ x: 0, y: y0, width: t.W, height: box.clientHeight - y0 - 20 - LINE, fill: 'transparent' }).forEach(([k, v]) => r.setAttribute(k, v));
    g.append(r);
    const at = (e) => t.at(e.clientX - box.getBoundingClientRect().left);
    g.dataset.hit = '';
    g.tipAt = (e) => {
      const q = s.reqs[at(e)];
      return `Iteration ${q.p + 1}, ${clock(q.at)}\n${fmt(q.ctx)} in context\n${ST.it === q.p ? 'Click to see what filled it' : 'Click to choose this iteration'}`;
    };
    g.onclick = (e) => {
      const i = at(e);
      const p = s.reqs[i].p;
      if (ST.it !== p) return view.go(`${base(s)}/i${p + 1}`, ST.it !== null);
      ST.pt = i;
      ST.tab = 'ctx';
      return ST.call ? view.go(`${base(s)}/i${p + 1}`, true) : view.draw();
    };
  };

  // A strip with the whole session. It is the scroll bar of the timeline:
  // drag it, or click a place.
  const WIDE = 100;
  const crowded = (s) => s.prompts.length * WIDE > view.root.clientWidth - 48 - YL;
  const strip = (s) => `<div class="dx-mrow">${ST.fit
    ? `<span class="lx-muted">All ${s.prompts.length} iterations at once. Zoom in to read their names.</span>`
    : '<div class="dx-mini" id="dx-mini"></div>'}<button class="lx-btn" type="button" ${act('fit', () => { ST.fit = !ST.fit; ST.sx = null; view.draw(); })}>${ST.fit ? 'Zoom in' : `Fit all ${s.prompts.length}`}</button></div>`;
  const drawStrip = (s, scroller, t) => {
    const el = $('#dx-mini');
    if (!el) return;
    const W = el.clientWidth;
    const H = 30;
    const m = axis(s, W, 2);
    const Y = (v) => H - (v / s.top) * H;
    const runs = [];
    s.reqs.forEach((q, i) => { if (!i || q.cut || s.reqs[i - 1].p !== q.p) runs.push([]); runs.at(-1).push(i); });
    el.innerHTML = `${svg(W, H, `${runs.map((R) => {
      const step = Math.max(1, Math.floor(R.length / 60));
      const pts = R.filter((_, j) => j % step === 0 || j === R.length - 1).map((i) => `${m(i).toFixed(1)},${Y(s.reqs[i].ctx).toFixed(1)}`).join('L');
      return `<path class="dx-ms${ST.it === s.reqs[R[0]].p ? ' dx-on' : ''}" d="M${m(R[0]).toFixed(1)},${H}L${pts}L${m.end(R.at(-1)).toFixed(1)},${Y(s.reqs[R.at(-1)].ctx).toFixed(1)}V${H}Z"/>`;
    }).join('')}${s.reqs.filter((q) => q.cut).map((q) => `<line class="dx-cut" x1="${m(q.i)}" x2="${m(q.i)}" y1="0" y2="${H}"/>`).join('')}`, 'Whole session')}<div class="dx-win"></div>`;
    // Both axes hold the same iterations, so the frame is placed by iteration.
    const win = $('.dx-win', el);
    const map = (from, to, x) => {
      const p = s.prompts.find((q) => x <= from.X[q.i] + from.w[q.i]) || s.prompts.at(-1);
      return to.X[p.i] + clamp((x - from.X[p.i]) / from.w[p.i], 0, 1) * to.w[p.i];
    };
    const place = () => {
      const a = map(t, m, scroller.scrollLeft);
      const b = map(t, m, scroller.scrollLeft + scroller.clientWidth);
      win.style.left = `${a}px`;
      win.style.width = `${Math.max(8, b - a)}px`;
    };
    scroller.addEventListener('scroll', () => { ST.sx = scroller.scrollLeft; place(); });
    place();
    el.onpointerdown = (e) => {
      el.setPointerCapture(e.pointerId);
      const move = (x) => { scroller.scrollLeft = map(m, t, clamp(x.clientX - el.getBoundingClientRect().left, 0, W)) - scroller.clientWidth / 2; };
      move(e);
      el.onpointermove = move;
      el.onpointerup = () => { el.onpointermove = null; };
    };
  };
  const tall = (p, c) => (c ? 150 : p ? 190 : 250);
  const drawTimeline = (s, p, c) => {
    const el = $('#dx-wv');
    const width = el.clientWidth - YL;
    const wide = crowded(s) && !ST.fit;
    const t = axis(s, wide ? Math.max(width, s.prompts.length * WIDE) : width, wide ? 62 : 26);
    t.W = wide ? Math.max(width, s.prompts.length * WIDE) : width;
    t.view = width;
    el.innerHTML = timeline(s, t, { h: tall(p, c), sel: p ? p.i : null, cur: c ? (c.own ? c.own.root?.request ?? null : c.request) : p && ST.tab === 'ctx' ? pointOf(s, p) : null });
    const scroller = $('#dx-tsc');
    wireChart($('.dx-tl', scroller), s, t);
    if (wide) {
      const x = p ? t.X[p.i] : 0;
      const w = p ? t.w[p.i] : 0;
      // A live session opens at its newest part, a finished one at its start.
      scroller.scrollLeft = ST.sx ?? (s.live ? t.W : 0);
      if (p && (x < scroller.scrollLeft + 10 || x + w > scroller.scrollLeft + width - 10)) scroller.scrollLeft = x - (width - w) / 2;
      ST.sx = scroller.scrollLeft;
    }
    drawStrip(s, scroller, t);
  };

  // ---------------------------------------------------------------- context
  const pack = (items, X, Y, W, H) => {
    const out = [];
    let [x, y, w, h] = [X, Y, W, H];
    let rest = items.filter((i) => i.v > 0).sort((a, b) => b.v - a.v);
    let left = sum(rest, (i) => i.v);
    while (rest.length && w > 0 && h > 0) {
      const side = Math.min(w, h);
      const k = (w * h) / left;
      let row = [];
      let best = Infinity;
      for (const it of rest) {
        const T = [...row, it];
        const a = sum(T, (i) => i.v) * k;
        const worst = Math.max(...T.map((i) => Math.max((side * side * i.v * k) / (a * a), (a * a) / (side * side * i.v * k))));
        if (worst > best) break;
        best = worst;
        row = T;
      }
      const v = sum(row, (i) => i.v);
      const d = (v * k) / side;
      let o = 0;
      for (const i of row) {
        const l = (i.v / v) * side;
        out.push(w >= h ? { ...i, x, y: y + o, w: d, h: l } : { ...i, x: x + o, y, w: l, h: d });
        o += l;
      }
      if (w >= h) { x += d; w -= d; } else { y += d; h -= d; }
      rest = rest.slice(row.length);
      left -= v;
    }
    return out;
  };
  const held = (s, i) => s.calls.filter((c) => c.reads && c.returned && c.in <= i && c.in + c.reads > i);
  const placeOf = (s, c) => (c.own ? c.own.p : s.reqs[c.request].p);
  const callHref = (s, c) => `${base(s)}/c${c.n + 1}`;
  // Whether a short text surely fits a box this wide. A cut number would read
  // as another number, so it is left to the tooltip instead.
  const fits = (t, w) => t.length * 7.6 + 14 <= w;
  const treemap = (s, i, W, H) => {
    const q = s.reqs[i];
    const inside = held(s, i);
    const boxes = pack(ORDER.filter((k) => q.by[k]).map((k) => ({ k, v: q.by[k] })), 0, 0, W, H);
    return `<div class="dx-map" style="height:${H}px">${boxes.map((g) => {
      const C = inside.filter((c) => c.to === g.k).sort((a, b) => b.returned - a.returned);
      const head = g.h > 46 && g.w > 58 ? 19 : 0;
      // A log can drop results from a request; cells then share the box.
      const total = Math.max(g.v, sum(C, (c) => c.returned));
      const big = C.filter((c) => (c.returned / total) * g.w * (g.h - head) > 1100).slice(0, 14);
      const rest = C.slice(big.length);
      const box = `left:${g.x}px;top:${g.y}px;width:${g.w}px;height:${g.h}px`;
      const label = `<b class="dx-cut1">${SHORT[g.k]}${fits(`${SHORT[g.k]} ${est(g.k)}${fmt(g.v)}`, g.w) ? ` <span class="dx-num">${est(g.k)}${fmt(g.v)}</span>` : ''}</b>`;
      const tip = `${CAUSE[g.k]}\n${est(g.k)}${fmt(g.v)}, ${pct(g.v, q.ctx)} of the context${C.length ? `\n${plural(C.length, 'result')}` : ''}`;
      const soft = g.k === 'chat' || g.k === 'gap' ? ' dx-soft' : g.k === 'start' ? ' dx-deep' : '';
      if (!big.length) return `<div class="dx-mg${soft}" style="${box};${bg(g.k)}" data-tip="${esc(tip)}">${g.w > 58 && g.h > 18 ? label : ''}</div>`;
      const other = total - sum(big, (c) => c.returned);
      const cells = pack([...big.map((c) => ({ c, v: c.returned })), { rest: rest.length, v: other }], 0, head, g.w, g.h - head);
      return `<div class="dx-mg" style="${box};background:color-mix(in srgb,${COLOR[g.k]} 62%,var(--colors-surface))" data-tip="${esc(tip)}">${head ? label : ''}${cells.map((b) => {
        const at = `left:${b.x}px;top:${b.y}px;width:${b.w}px;height:${b.h}px`;
        if (!b.c) return `<span class="dx-mr" style="${at}" data-tip="${b.rest ? `${plural(b.rest, 'smaller result')}, ` : 'Older results without a call here, '}~${fmt(b.v)}">${b.rest && fits(`${b.rest} more`, b.w) && b.h > 17 ? `${b.rest} more` : ''}</span>`;
        return cell(s, b, at, bg(g.k));
      }).join('')}</div>`;
    }).join('')}</div>`;
  };
  const cell = (s, b, at, fill) => `<a class="dx-mc${ST.call === b.c.n ? ' dx-on' : ''}" href="${callHref(s, b.c)}"${ST.call !== null ? ' data-swap' : ''} aria-label="Open call ${esc(b.c.target)}" style="${at};${fill}" data-tip="${esc(b.c.target)}, ~${fmt(b.c.returned)}\nCalled at ${clock(b.c.at)}. Click to open">${b.w > 46 && b.h > 17 ? `<span class="dx-cut1">${b.c.failed ? '✕ ' : ''}${esc(b.c.target)}</span>${b.h > 33 && fits(`~${fmt(b.c.returned)}`, b.w) ? `<span class="dx-num">~${fmt(b.c.returned)}</span>` : ''}` : ''}</a>`;

  // ---------------------------------------------------------------- places
  const stepTo = (d) => {
    const { s } = view;
    if (ST.call !== null) { const c = s.all[ST.call + d]; return c && c.own === s.all[ST.call].own ? callHref(s, c) : null; }
    if (ST.it !== null) return s.prompts[ST.it + d] ? `${base(s)}/i${ST.it + d + 1}` : null;
    return null;
  };
  const steps = (word) => {
    const b = (d, t) => { const h = stepTo(d); return h ? `<a class="lx-btn" href="${h}" data-swap aria-label="${d < 0 ? 'Previous' : 'Next'} ${word}">${t}</a>` : `<span class="lx-btn dx-dis">${t}</span>`; };
    return `<span class="dx-st">${b(-1, `‹ Previous ${word}`)}${b(1, `Next ${word} ›`)}</span>`;
  };
  // The same spot on every level says where this is and leads back.
  const crumbs = (s, p, c, count) => {
    const L = [['All sessions', '#', count == null ? 'Home' : plural(count, 'session')]];
    if (s) L.push([esc(s.name), base(s), 'One session']);
    if (p) L.push([`Iteration ${p.i + 1}`, `${base(s)}/i${p.i + 1}`, `One iteration of ${s.prompts.length}`]);
    if (c) L.push(c.own ? [`Call ${c.own.calls.indexOf(c) + 1}`, '', `One call of ${c.own.calls.length} in a subagent`] : [`Call ${c.n + 1}`, '', `One call of ${s.calls.length}`]);
    return `<nav class="dx-crumbs" aria-label="Where you are">${L.map(([n, h, sub], i) => `${i ? '<span class="dx-sep">›</span>' : ''}${i === L.length - 1
      ? `<div class="dx-here"><small>${sub}</small><h1 class="dx-cut1">${n}</h1></div>`
      : `<a href="${h}"><small>${sub}</small><span class="dx-cut1">${i === 0 ? '‹ ' : ''}${n}</span></a>`}`).join('')}</nav>`;
  };

  // ---------------------------------------------------------------- session
  // Why there is a price, or why there is none.
  const priceWhy = (s) => (s.client !== 'claude' ? `${client(s.client)} does not log a price` : !s.price ? 'not in this log' : {
    all: 'recorded by Claude Code',
    part: 'the log prices only a part of this session',
    more: 'the recorded price includes another session',
    unknown: 'the log misses the price of one model',
  }[s.price.covers]);
  const about = (s) => {
    const first = s.prompts[0];
    const last = s.prompts.at(-1);
    const from = `${dayName(first.at, s.now).replace(/^(Today|Yesterday)/, (w) => w.toLowerCase())} ${clock(first.at)}`;
    const until = daysAgo(first.at, s.now) === daysAgo(last.end, s.now) ? clock(last.end) : `${dayName(last.end, s.now)} ${clock(last.end)}`;
    const active = sum(s.reqs, (q) => { const d = q.i ? q.at - s.reqs[q.i - 1].at : 0; return d > 0 && d <= s.idleGapMs ? d : 0; });
    const failed = s.failed == null ? '' : s.failed ? `, <span class="dx-bad">✕ ${int(s.failed)} failed</span>` : ', none failed';
    const facts = [
      ['Worked', span(active), `of ${span(last.end - first.at)}, ${plural(s.pauses.length, 'long pause')}`],
      ['Requests', int(s.reqs.length + sum(s.agents, (a) => a.reqs.length)), 'to the model'],
      ...(s.agents.length ? [['Subagents', int(s.agents.length), `${plural(s.all.length - s.calls.length, 'call')}, ${fmt(s.sub)} burned`]] : []),
      ['New tokens', s.fresh == null ? 'not logged' : fmt(s.fresh), s.fresh == null ? '' : 'not from cache'],
      ['Largest context', fmt(s.peak), ''],
      ['Started by you', int(s.prompts.filter((p) => p.by === 'you').length), s.prompts.some((p) => p.by === 'task') ? `background tasks, ${int(s.prompts.filter((p) => p.by === 'task').length)}` : ''],
      ['API price', s.price?.usd != null ? `~$${s.price.usd.toFixed(2)}` : '–', priceWhy(s)],
      ['Model', esc(s.model || 'not logged'), ''],
    ];
    return `<div class="dx-ab"><p>${client(s.client)} in ${esc(s.project)}, ${s.live ? `still working, since ${from}` : `${from} to ${until}`}. <b>${plural(s.prompts.length, 'iteration')}</b>, ${plural(s.all.length, 'call')}${failed}, ${s.cuts.length ? `compacted ${times(s.cuts.length)}` : 'never compacted'}, <b>${fmt(s.burn)} burned</b>.</p><button class="dx-lnk" type="button" aria-expanded="${ST.more}" ${act('about', () => { ST.more = !ST.more; view.draw(); })}>${ST.more ? 'Fewer numbers' : 'More numbers'}</button></div>
      ${ST.more ? `<dl class="dx-nums">${facts.map(([a, b, d]) => `<div><dt>${a}</dt><dd>${b}<small>${d}</small></dd></div>`).join('')}</dl>` : ''}`;
  };
  const stateMark = (p) => (p.state ? `<span class="dx-is-${p.state}">${STATE[p.state]}</span>` : dot);
  const failedOf = (s, p) => (s.failed == null ? '<span class="lx-muted">–</span>' : failedMark(p.failed));
  const iterationTable = (s) => {
    const max = Math.max(...s.prompts.map((p) => p.burn));
    const days = daysAgo(s.prompts[0].at, s.now) !== daysAgo(s.prompts.at(-1).end, s.now);
    return `<table class="dx-table dx-itt"><thead><tr><th></th><th class="dx-l">Iteration</th><th class="dx-l">Result</th><th>Started</th><th>Took</th><th>Calls</th><th>Failed</th><th>Compacted</th><th>Burned</th></tr></thead><tbody>${s.prompts.map((p) => `<tr class="dx-row" data-go="${base(s)}/i${p.i + 1}"><td><span class="dx-pn">${p.i + 1}</span></td><td class="dx-l dx-nm"><a class="dx-cut1" id="it${p.i + 1}" href="${base(s)}/i${p.i + 1}">${esc(p.text)}</a></td><td class="dx-l">${stateMark(p)}</td><td>${days ? `${dayName(p.at, s.now, true)} ` : ''}${clock(p.at)}</td><td>${span(p.dur)}</td><td>${p.count || dot}</td><td>${failedOf(s, p)}</td><td>${p.cuts.length ? times(p.cuts.length) : dot}</td><td class="dx-burn"><b>${fmt(p.burn)}</b>${bar(p.burn, max, 'start', 3)}</td></tr>`).join('')}</tbody></table>`;
  };
  const iterationHead = (s, p) => {
    const facts = [['Took', span(p.dur)], ['Calls', `${int(p.count)}${p.subs.length ? `<small>${int(p.count - p.calls.length)} in ${plural(p.subs.length, 'subagent')}</small>` : ''}`], ['Failed', s.failed == null ? 'not logged' : p.failed ? `<span class="dx-bad">✕ ${p.failed}</span>` : 'none'], ['Compacted', p.cuts.length ? times(p.cuts.length) : 'no'], ['Burned', fmt(p.burn)]];
    return `<header class="dx-ih"><div><small>${BY[p.by] || BY.you}, ${clock(p.at)} to ${clock(p.end)}</small><h2>${esc(p.text)}</h2>${p.state || p.outcome ? `<p class="dx-oc">${p.state ? `<b>${stateMark(p)}</b> ` : ''}${esc(p.outcome || '')}</p>` : ''}</div>
      <dl class="dx-fa">${facts.map(([a, b]) => `<div><dt>${a}</dt><dd>${b}</dd></div>`).join('')}</dl>${steps('iteration')}</header>`;
  };
  const pointOf = (s, p) => (ST.pt !== null && ST.pt >= p.from && ST.pt <= p.to ? ST.pt : p.cuts.length ? Math.max(p.from, p.cuts[0].i - 1) : p.to);
  const moments = (p) => {
    const L = [['Start', p.from]];
    // Many compactions: the first and the last two keep the row readable.
    const shown = p.cuts.length > 4 ? [0, p.cuts.length - 1] : p.cuts.map((_, i) => i);
    shown.forEach((i) => {
      const q = p.cuts[i];
      const n = p.cuts.length > 1 ? ` ${i + 1}` : '';
      if (q.i > p.from) L.push([`Before compaction${n}`, q.i - 1]);
      L.push([`After compaction${n}`, q.i]);
    });
    L.push(['End', p.to]);
    return L.filter(([, j], i) => L.findIndex((x) => x[1] === j) === i);
  };
  const contextView = (s, p) => {
    const i = pointOf(s, p);
    const q = s.reqs[i];
    return `<div class="dx-mo">${moments(p).map(([n, j]) => `<button class="dx-opt" type="button" aria-pressed="${i === j}" ${act(`m${j}`, () => { ST.pt = j; view.draw(); })}>${n}</button>`).join('')}<span class="lx-muted"><b class="dx-ink1">${fmt(q.ctx)}</b> in context at ${clock(q.at)}, request ${q.i + 1} of ${s.reqs.length}. Sizes with ~ are estimates.</span></div><div id="dx-tm"></div>`;
  };

  // ---------------------------------------------------------------- calls
  const onlyBad = (s) => ST.bad && (ST.call === null || s.all[ST.call].failed);
  const callRow = (s, c, max) => `<a class="dx-cr${ST.call === c.n ? ' dx-on' : ''}" id="dx-c${c.n + 1}" href="${callHref(s, c)}"${ST.call !== null ? ' data-swap' : ''}${ST.call === c.n ? ' aria-current="true"' : ''}><span class="dx-num lx-muted">${clock(c.at)}</span><span class="dx-cut1">${swatch(c.to)}${DEST[c.to]}</span><span class="dx-cut1 dx-nm">${c.failed ? '<span class="dx-bad">✕ failed</span> ' : ''}${esc(c.target)}</span><span class="dx-num">${c.took == null ? '–' : took(c.took)}</span>${bar(c.returned || 0, max, c.to, 5)}<span class="dx-num">${c.returned == null ? '–' : `~${fmt(c.returned)}`}</span></a>`;
  const callsView = (s, p) => {
    if (!p.calls.length) return `<p class="dx-none">${s.recordsCalls ? 'The agent called nothing in this iteration.' : `${client(s.client)} does not log its calls.`}</p>`;
    const max = Math.max(1, ...p.calls.map((c) => c.returned || 0));
    const bad = onlyBad(s);
    const gaps = [p.calls.every((c) => c.took == null) && 'how long a call took', s.failed == null && 'whether it failed', p.calls.every((c) => c.returned == null) && 'what it returned'].filter(Boolean);
    return `${gaps.length ? `<p class="dx-note">This log does not say ${gaps.join(' or ')}.</p>` : ''}<div class="dx-cr dx-hd"><span>Time</span><span>Where</span><span>What</span><span class="dx-num">Took</span><span></span><span class="dx-num">Returned</span></div>${s.reqs.slice(p.from, p.to + 1).map((q) => `${q.cut ? `<p class="dx-cutn"><b>${cutText(q)}</b> at ${clock(q.at)}. The same iteration goes on.</p>` : ''}${q.calls.filter((c) => !bad || c.failed).map((c) => callRow(s, c, max)).join('')}`).join('')}`;
  };
  const callTools = (s, p) => (p.badOwn ? `<button class="dx-fb" type="button" aria-pressed="${!!onlyBad(s)}" ${act('bad', () => { ST.bad = !onlyBad(s); view.draw(); })}>${onlyBad(s) ? `Show all ${plural(p.calls.length, 'call')}` : `Show only the ${p.badOwn} failed`}</button>` : '');
  // What the log ties this call to.
  const sits = (s, c) => {
    const started = (c.subs || []).map((a) => ` It started a subagent: ${plural(a.reqs.length, 'request')}, ${plural(a.calls.length, 'call')}, ${fmt(a.burn)} burned. <button class="dx-lnk" type="button" ${act(`sub${a.i}`, () => { ST.tab = 'tree'; SHUT.delete(a.i); view.draw(); $(`#dx-c${c.n + 1}`)?.scrollIntoView({ block: 'center' }); })}>Show it in the tree</button>`).join('');
    if (c.own) return `Sent by request ${c.request + 1} of ${c.own.reqs.length} of the subagent ${c.own.parent ? `<a href="${callHref(s, c.own.parent)}" data-swap>${esc(c.own.task)}</a>` : `“${esc(c.own.task)}”`}.${started}`;
    const of = `request ${c.request + 1} of ${s.reqs.length}`;
    if (!s.linked) return `Ran at ${of}. ${client(s.client)} does not log which script ran it.`;
    const mates = s.reqs[c.request].calls.filter((x) => x !== c);
    const shown = mates.slice(0, 6).map((x) => `<a href="${callHref(s, x)}" data-swap>${esc(x.target)}</a>`).join(', ');
    return `Sent by ${of}${mates.length ? `, together with ${shown}${mates.length > 6 ? ` and ${mates.length - 6} more` : ''}` : ''}.${started}`;
  };
  const stayed = (s, c) => {
    if (c.own) return '';
    if (!s.linked || !c.returned) return '';
    if (!c.reads) {
      const next = s.reqs[c.request + 1];
      if (s.client !== 'claude') return 'The log does not show when the model read this result.';
      return !next ? 'No later request in the log has read this result.' : next.cut ? 'Compacted away before the model could read it.' : 'The log does not show when the model read this result.';
    }
    const after = s.reqs[c.in + c.reads];
    return `Stayed in the context for ${plural(c.reads, 'request')}, ${after?.cut ? `until the compaction at ${clock(after.at)}` : s.live ? 'and is still there' : 'until the session ended'}. That burned ~${fmt(c.returned * c.reads)}.`;
  };
  const ERROR = /\b(error|failed|failure|fatal|panic(?:ked)?|exception|traceback|denied|not found|no such)\b|✗|✕/i;
  const hiddenNote = (part) => (part?.hidden ? `${plural(part.hidden, 'value')} that look${part.hidden === 1 ? 's' : ''} like a key ${part.hidden === 1 ? 'is' : 'are'} hidden. ` : '');
  const callText = (c) => {
    if (OPEN.error) return `<p class="dx-note">${esc(OPEN.error)}</p>`;
    if (!OPEN.data) return '<p class="dx-note">Reading the log…</p>';
    const { input, output } = OPEN.data;
    const lines = output ? output.text.replace(/\n$/, '').split('\n') : [];
    const n = lines.length;
    const bad = c.failed ? lines.findIndex((l) => ERROR.test(l)) : -1;
    const row = (i) => `<li value="${i + 1}"${i === bad ? ' class="dx-err" id="dx-err"' : ''}>${esc(lines[i]) || ' '}</li>`;
    const range = (a, b) => { let h = ''; for (let i = a; i < b; i++) h += row(i); return h; };
    const fold = (a, b) => (b > a ? `<li class="dx-fold"><button type="button" ${act('full', () => { OPEN.full = true; view.draw(); })}>Show ${int(b - a)} more lines</button></li>` : '');
    let body;
    if (OPEN.full || n <= 60) body = range(0, n);
    else if (bad >= 0) { const a = Math.max(24, bad - 6); const b = Math.min(n, Math.max(a, bad + 12)); body = range(0, 24) + fold(24, a) + range(a, b) + fold(b, n); }
    else body = range(0, 40) + fold(40, n - 12) + range(n - 12, n);
    const empty = !output ? 'This log does not hold the result of the call.' : !output.text ? 'The call returned no text.' : '';
    return `<h3>Input</h3><pre class="dx-in" tabindex="0">${esc(input.text) || ' '}</pre>
      <p class="dx-note">${hiddenNote({ hidden: input.hidden + (output?.hidden || 0) })}Lens hides what looks like a key and can miss one. The text comes from the log on this computer and is not stored or sent anywhere.</p>
      <h3>Output${bad >= 0 ? ` <button class="dx-fb" type="button" ${act('jump', () => $('#dx-err').scrollIntoView({ block: 'center' }))}>✕ Go to line ${bad + 1}, it mentions an error</button>` : ''}</h3>
      ${empty ? `<p class="dx-note">${empty}</p>` : `<ol class="dx-out">${body}</ol>`}
      ${input.cut || output?.cut ? `<p class="dx-note">Only the first 1 MB of ${fmt(Math.max(input.bytes, output?.bytes || 0))} bytes is shown.</p>` : ''}`;
  };
  const callView = (s, c) => {
    const lines = OPEN.data?.output?.text ? OPEN.data.output.text.replace(/\n$/, '').split('\n').length : 0;
    const facts = [
      ['Result', c.failed == null ? 'Not logged' : c.failed ? '<span class="dx-bad">✕ Failed</span>' : '✓ Done', c.exit != null ? `exit code ${c.exit}` : c.failed && c.to === 'shell' ? 'no exit code in this log' : ''],
      ['Started', c.at == null ? '–' : clock(c.at, true), ''],
      ['Took', c.took == null ? '–' : took(c.took), c.took == null ? 'not logged' : ''],
      ['Sent', c.sent == null ? '–' : `~${fmt(c.sent)}`, 'tokens'],
      ['Returned', c.returned == null ? '–' : `~${fmt(c.returned)}`, c.returned == null ? 'not logged' : `tokens${lines ? `, ${plural(lines, 'line')}` : ''}`],
    ];
    return `<article class="dx-call" aria-label="Call ${c.n + 1}"><header><h2 class="dx-cut1">${swatch(c.to)}${DEST[c.to]}, ${esc(c.target)}</h2><span class="dx-sp"></span>${steps('call')}<a class="lx-btn dx-close" href="${base(s)}/i${ST.it + 1}" data-swap>Close</a></header>
      <dl class="dx-fa">${facts.map(([a, b, d]) => `<div><dt>${a}</dt><dd>${b}${d ? `<small>${d}</small>` : ''}</dd></div>`).join('')}</dl><p class="dx-sit">${sits(s, c)}</p>${callText(c)}<p class="dx-note">${stayed(s, c)}</p></article>`;
  };
  // Asks for the text once per opened call.
  const readCall = async (s, c) => {
    if (!c) { Object.assign(OPEN, { key: null, data: null, error: null, full: false }); return; }
    if (OPEN.key === c.key) return;
    Object.assign(OPEN, { key: c.key, data: null, error: null, full: false });
    let got;
    try { got = { data: await api.call(s.id, c.key) }; } catch (error) { got = { error: error.message }; }
    if (OPEN.key !== c.key) return;
    Object.assign(OPEN, got);
    view.draw();
  };

  // ---------------------------------------------------------------- tree
  // Only what the log records: the prompt, its requests in order and the
  // calls each request sent. Without a link to the request no arrow is drawn.
  const chip = (s, c) => `<a class="dx-chp${ST.call === c.n ? ' dx-on' : ''}${c.failed ? ' dx-no' : ''}" id="dx-c${c.n + 1}" href="${callHref(s, c)}"${ST.call !== null ? ' data-swap' : ''} data-tip="${DEST[c.to]}, ${esc(c.target)}${c.failed ? ', failed' : ''}\n${clock(c.at)}, took ${took(c.took)}${c.returned == null ? '' : `, returned ~${fmt(c.returned)}`}\nClick to open">${swatch(c.to)}${c.failed ? '✕ ' : ''}${c.subs ? 'Subagent ' : ''}${esc(chipText(c))}</a>`;
  const chipText = (c) => (c.target.length > 34 ? `${c.target.slice(0, 33).trimEnd()}…` : c.target);
  const chipWidth = (c) => (chipText(c).length + (c.failed ? 2 : 0) + (c.subs ? 9 : 0)) * 7.4 + 32;
  // Closed subagents, by number.
  const SHUT = new Set();
  const branch = (s, a, W) => {
    const open = !SHUT.has(a.i);
    return `<section class="dx-sub"><button class="dx-sh" type="button" aria-expanded="${open}" ${act(`shut${a.i}`, () => { if (open) SHUT.add(a.i); else SHUT.delete(a.i); view.draw(); })}><i>${open ? '▾' : '▸'}</i><b>${esc(a.kind)}</b> <span>${esc(a.task)}</span><small>${a.parent ? '' : 'no link to a call in the log, '}${plural(a.reqs.length, 'request')}, ${plural(a.calls.length, 'call')}${a.failed ? `, <span class="dx-bad">✕ ${a.failed}</span>` : ''}, ${fmt(a.burn)} burned</small></button>${open ? flow(s, a.reqs, W, false) : ''}</section>`;
  };
  const flow = (s, reqs, W, plain) => {
    let out = '';
    let row = [];
    let w = 0;
    let at = null;
    const flush = () => {
      if (row.length) out += `<div class="dx-tr"><span class="dx-num lx-muted">${clock(at)}</span><div class="dx-flw">${row.join(plain ? '' : '<i class="dx-arr">→</i>')}</div></div>`;
      row = [];
      w = 0;
    };
    reqs.forEach((q) => {
      if (q.cut) { flush(); out += `<p class="dx-cutn"><b>${cutText(q)}</b> at ${clock(q.at)}. The same iteration goes on.</p>`; }
      if (!q.calls.length) return;
      (plain ? q.calls.map((c) => [c]) : [q.calls]).forEach((G) => {
        const need = sum(G, chipWidth) + (G.length > 1 ? 14 + G.length * 4 : 0) + (plain ? 6 : 24);
        if (w + need > W - 52) flush();
        if (!row.length) at = G[0].at ?? q.at;
        row.push(G.length > 1 ? `<span class="dx-tog" data-tip="${G.length} calls sent by one request">${G.map((c) => chip(s, c)).join('')}</span>` : chip(s, G[0]));
        w += need;
      });
      const started = q.calls.flatMap((c) => c.subs || []);
      if (started.length) { flush(); started.forEach((a) => { out += branch(s, a, Math.max(260, W - 84)); }); }
    });
    flush();
    return out;
  };
  const used = (calls) => legend(new Set(calls.map((c) => c.to)));
  const treeView = (s, p, W) => {
    const R = s.reqs.slice(p.from, p.to + 1);
    if (!p.count) return callsView(s, p);
    const silent = R.filter((q) => !q.calls.length).length;
    const how = s.linked
      ? `${plural(R.length, 'request')}, ${plural(p.calls.length, 'call')}. An arrow leads to the next request. Calls in one frame were sent by the same request.${silent ? ` ${plural(silent, 'request')} without calls ${silent === 1 ? 'is' : 'are'} left out.` : ''}${p.subs.length ? ` ${plural(p.subs.length, 'subagent')} ${p.subs.length === 1 ? 'opens' : 'open'} under the call that started ${p.subs.length === 1 ? 'it' : 'them'}.` : ''}`
      : `${plural(R.length, 'request')}, ${plural(p.calls.length, 'call')}, in the order they ran. ${client(s.client)} does not log which script ran which command, so no such line is drawn.`;
    return `<p class="dx-key1">${how} ${used(p.calls)}</p><div class="dx-tree"><p class="dx-nd"><b>${BY[p.by] || BY.you}</b> ${esc(p.text)}</p>${flow(s, R, W - 20, !s.linked)}${p.subs.filter((a) => !a.parent).map((a) => branch(s, a, Math.max(260, W - 104))).join('')}${p.state || p.outcome ? `<p class="dx-nd">${p.state ? `<b>${stateMark(p)}</b> ` : ''}${esc(p.outcome || '')}</p>` : ''}</div>`;
  };
  // The same tree for the whole session, one line per iteration.
  const treeAll = (s, W) => {
    const most = Math.max(...s.prompts.map((p) => p.to - p.from + 1));
    const room = W - (W > 1100 ? 640 : 470);
    const st = clamp(room / most, 2, 9);
    const sq = Math.min(6, st - 0.6);
    // A very long iteration keeps its order: several requests share a column.
    const per = Math.max(1, Math.ceil((most * st) / room));
    const H = 24;
    const strip = (p) => {
      const cols = [];
      s.reqs.slice(p.from, p.to + 1).forEach((q, j) => { const k = Math.floor(j / per); (cols[k] ??= { cut: false, calls: [] }).calls.push(...q.calls); cols[k].cut ||= !!q.cut; });
      return svg(cols.length * st + 4, H, cols.map((q, j) => {
        // A failed call is never hidden behind the others.
        const calls = [...q.calls].sort((a, b) => !!b.failed - !!a.failed).slice(0, 3);
        return `${q.cut ? `<line class="dx-cut" x1="${j * st}" x2="${j * st}" y1="0" y2="${H}"/>` : ''}${calls.map((c, k) => (c.failed
          ? `<path class="dx-fx" d="M${j * st + 0.5},${H - 7 - k * 7.5}l${Math.max(sq, 4)},6m0,-6l-${Math.max(sq, 4)},6"/>`
          : `<rect x="${j * st + 0.5}" y="${H - 7 - k * 7.5}" width="${sq}" height="6" rx="1" fill="${COLOR[c.to]}"/>`)).join('')}`;
      }).join(''), plural(p.to - p.from + 1, 'request'));
    };
    const column = per > 1 ? `A column is ${per} requests` : 'A column is a request';
    return `<p class="dx-key1">${column}, a square is a call ${s.linked ? 'it sent' : 'that ran at it'}, up to three in a column. A cross is a failed call, a tall line is a compaction. ${used(s.calls)}</p><div class="dx-tall">${s.prompts.map((p) => `<button class="dx-tp" type="button" id="it${p.i + 1}" ${act(`ti${p.i}`, () => { ST.tab = 'tree'; view.go(`${base(s)}/i${p.i + 1}`); })}><span class="dx-pn">${p.i + 1}</span><b class="dx-cut1">${esc(p.text)}</b><span class="dx-num lx-muted">${plural(p.count, 'call')}${p.failed ? `, <span class="dx-bad">✕ ${p.failed}</span>` : ''}</span>${strip(p)}</button>${p.subs.map((a) => `<button class="dx-tsb" type="button" style="margin-left:${24 + Math.min(a.depth, 5) * 20}px" ${act(`ta${a.i}`, () => { ST.tab = 'tree'; SHUT.delete(a.i); view.go(a.parent ? callHref(s, a.parent) : `${base(s)}/i${p.i + 1}`); })}>${swatch('agents')}<b>${esc(a.kind)}</b> <span class="dx-cut1">${esc(a.task)}</span> <span class="dx-num lx-muted">${plural(a.calls.length, 'call')}, ${fmt(a.burn)} burned</span></button>`).join('')}`).join('')}</div>`;
  };

  // Views of one iteration, one at a time.
  const TABS = [
    { id: 'calls', name: (s, p) => `Calls <span class="lx-muted">${int(p.calls.length)}</span>`, body: callsView, tools: callTools },
    { id: 'ctx', name: () => 'Context', body: contextView },
    { id: 'tree', name: () => 'Tree', body: () => '<div id="dx-tree"></div>' },
  ];
  const tabOf = () => TABS.find((t) => t.id === ST.tab) || TABS[0];
  const iterationBody = (s, p) => {
    const tab = tabOf();
    return `<div class="dx-tabs" role="tablist">${TABS.map((t) => `<button role="tab" type="button" aria-selected="${t === tab}" ${act(`t:${t.id}`, () => { ST.tab = t.id; view.draw(); })}>${t.name(s, p)}</button>`).join('')}${tab.tools ? tab.tools(s, p) : ''}</div><div class="dx-col dx-ibd" data-keep="b${p.i}${tab.id}" id="dx-ibd">${tab.body(s, p)}</div>`;
  };
  const sessionHtml = (s, p, c) => `${p ? '' : about(s)}
    <div class="dx-pad">${p ? '' : `<div class="dx-cap"><h2>Context over time</h2>${legend(s.used)}</div>`}${crowded(s) && !c ? strip(s) : ''}<div class="dx-cw" id="dx-wv" style="height:${tall(p, c)}px"></div></div>
    ${p ? `<section class="dx-sheet${c ? ' dx-two' : ''}"><div class="dx-main">${c ? '' : iterationHead(s, p)}${iterationBody(s, p)}</div>${c ? `<aside class="dx-col dx-dr" data-keep="c${c.n}">${callView(s, c)}</aside>` : ''}</section>`
    : `<div class="dx-tabs dx-pad" role="tablist">${[['its', 'Iterations'], ['tree', 'Tree']].map(([k, n]) => `<button role="tab" type="button" aria-selected="${ST.top === k}" ${act(`top:${k}`, () => { ST.top = k; view.draw(); })}>${n}</button>`).join('')}<span class="lx-muted dx-end">Choose an iteration here or on the line above.</span></div><div class="dx-col dx-pad dx-grow" data-keep="its${ST.top}" id="dx-ibd">${ST.top === 'tree' ? '<div id="dx-tree"></div>' : iterationTable(s)}</div>`}`;
  const afterSession = (s, p, c) => {
    readCall(s, c);
    drawTimeline(s, p, c);
    const tree = $('#dx-tree');
    if (tree) tree.innerHTML = p ? treeView(s, p, tree.clientWidth) : treeAll(s, tree.clientWidth);
    const map = $('#dx-tm');
    if (map) map.innerHTML = treemap(s, pointOf(s, p), map.clientWidth, clamp($('#dx-ibd').clientHeight - 66, 170, 420));
  };

  return {
    MIN, $, $$, sum, clamp, esc, int, fmt, pct, plural, times, clock, span, took, midnight, daysAgo, dayName, client, CLIENTS,
    DEST, SHORT, CAUSE, ORDER, COLOR, est, bg, swatch, dot, failedMark, bar, legend, text, svg, DEFS, nice, round, acts, act, api,
    model, ST, view, base, stepTo, steps, crumbs, sessionHtml, afterSession, axis, treeView, treeAll, placeOf, priceWhy,
  };
})();
