// Lens dashboard: the home page and the router. See dash.js for the marks and
// the session view.
(() => {
  'use strict';

  const D = window.Dash;
  const app = document.querySelector('[data-dash]');
  if (!app) return;
  const { $, $$, esc, int, fmt, plural, clock, dayName, client, dot, bar, act, acts, api, ST, view } = D;
  const params = new URLSearchParams(location.search);
  const root = document.documentElement;

  const { sum, clamp, text, svg, nice, round, midnight, daysAgo, span } = D;
  const DAY = 864e5;
  const LX = Math.log10;
  const PERIODS = [['today', 'Today', 'today'], ['7d', '7 days', 'in the last 7 days'], ['30d', '30 days', 'in the last 30 days'], ['all', 'All', 'in all logs']];

  // ---------------------------------------------------------------- figures
  // `FL` holds the filters. A chart ignores its own filter, so the choice
  // stays visible in its place.
  const HOME = { data: null, error: null, period: '7d', sort: ['burn', -1], rows: 200, race: false, pop: false, more: false, width: 0 };
  const FL = new Map();
  // Calls, failures and iterations come from whole logs, which Lens reads
  // after the counters. Until then a cell says so instead of showing zero.
  const wait = () => HOME.data.pending > 0;
  const day = () => FL.get('day')?.val;
  const inside = (at, key) => { const d = key === 'day' ? null : FL.get('day'); return !d || (at >= d.from && at < d.to); };
  const cache = new Map();
  // One session's figures inside the chosen days.
  const figures = (s, key) => {
    const id = `${key === 'day' ? 'day' : ''}|${s.id}`;
    if (cache.has(id)) return cache.get(id);
    const f = Object.fromEntries(HOME.data.keys.map((k) => [k, 0]));
    s.slots.forEach((r) => { if (inside(r.at, key)) for (const k of HOME.data.keys) f[k] += r[k] || 0; });
    cache.set(id, f);
    return f;
  };
  // Choosing a destination changes what is counted: every number of tokens on
  // the page then means only what went there.
  const cause = () => FL.get('cause')?.val;
  const about = () => (cause() ? D.est(cause()) : '');
  const amount = (r) => (cause() ? r[`b_${cause()}`] || 0 : r.burn);
  const val = (s, key) => amount(figures(s, key));
  const rows = (key) => HOME.data.sessions.filter((s) => figures(s, key).requests > 0 && [...FL].every(([k, f]) => k === key || k === 'day' || k === 'cause' || f.test(s)));
  const total = (L, key) => sum(L, (s) => val(s, key));
  const setF = (key, val0, label, test, extra = {}) => {
    if (val0 === null || FL.get(key)?.val === val0) FL.delete(key); else FL.set(key, { val: val0, label, test, ...extra });
    drawHome();
  };
  const on = (key, v) => FL.get(key)?.val === v;
  const quantile = (a, q = 0.5) => { const s = [...a].sort((x, y) => x - y); const i = (s.length - 1) * q; const f = Math.floor(i); return s.length ? s[f] + ((s[f + 1] ?? s[f]) - s[f]) * (i - f) : 0; };

  // Whole local days of the period; for long periods, weeks or months.
  const buckets = () => {
    const d = HOME.data;
    const first = d.since ?? Math.min(d.now, ...d.sessions.map((s) => s.slots[0].at));
    const days = Math.round((midnight(d.now) - midnight(first)) / DAY) + 1;
    const out = [];
    const at = new Date(midnight(first));
    const unit = days <= 31 ? 'day' : days <= 200 ? 'week' : 'month';
    if (unit === 'week') at.setDate(at.getDate() - ((at.getDay() + 6) % 7));
    if (unit === 'month') at.setDate(1);
    while (at.getTime() <= d.now) {
      const from = at.getTime();
      if (unit === 'month') at.setMonth(at.getMonth() + 1); else at.setDate(at.getDate() + (unit === 'week' ? 7 : 1));
      const f = new Date(from);
      const short = unit === 'month' ? f.toLocaleDateString('en-GB', { month: 'short' }) : days <= 7 ? dayName(from, d.now, true) : f.toLocaleDateString('en-GB', { day: 'numeric', month: 'short' });
      const long = unit === 'day' ? (daysAgo(from, d.now) < 7 ? dayName(from, d.now) : short) : unit === 'week' ? `Week from ${short}` : f.toLocaleDateString('en-GB', { month: 'long', year: 'numeric' });
      out.push({ from, to: at.getTime(), short, long, unit });
    }
    return out;
  };
  const F = {
    day: (b) => setF('day', b.from, b.long, () => true, b),
    project: (p) => setF('project', p, esc(p), (s) => s.project === p),
    agent: (a) => setF('agent', a, client(a), (s) => s.client === a),
    review: () => setF('review', 'hidden', 'Without automatic reviews', (s) => !s.review),
    q: (v) => setF('q', v || null, `“${esc(v || '')}”`, (s) => `${s.name} ${s.project}`.toLowerCase().includes(v.toLowerCase())),
    cause: (k) => setF('cause', k, `Only ${D.CAUSE[k].toLowerCase()}`, () => true),
    size: (i) => setF('size', i, `${binName(i)} burned`, (s) => val(s) >= BINS[i] && val(s) < BINS[i + 1]),
    failed: () => setF('failed', 'yes', 'With failed calls', (s) => figures(s).failed > 0),
    long: (n) => setF('long', n, `${n} requests or more`, (s) => s.requests >= n),
  };

  // ---------------------------------------------------------------- table
  const DEST = ['shell', 'files', 'browser', 'apps', 'web', 'agents', 'other'];
  const soon = '<span class="dx-dim" data-tip="Lens is still reading the logs">…</span>';
  const none = (why) => `<span class="dx-dim" data-tip="${why}">–</span>`;
  // Calls of one session, or why there is no number.
  const counted = (s, k) => (wait() ? soon : !s.facts ? none('Lens could not read this log to the end') : !s.facts.calls ? none('This agent does not log its calls') : figures(s)[k] ? int(figures(s)[k]) : dot);
  const failedCell = (s) => {
    const f = figures(s);
    if (wait() || !s.facts || !s.facts.calls) return counted(s, 'failed');
    if (f.calls && !f.judged) return none('This log does not say whether a call failed');
    return f.failed ? `<span class="dx-bad">✕ ${int(f.failed)}</span>` : dot;
  };
  const summed = (L, k) => (wait() ? soon : int(sum(L, (s) => figures(s)[k])));
  const heat = (s, k) => { const n = figures(s)[`n_${k}`]; return n && !wait() ? `<span class="dx-heat" style="background:color-mix(in srgb,var(--colors-series1) ${Math.round(8 + 40 * Math.sqrt(n / Math.max(1, HOME.most[k])))}%,transparent)">${int(n)}</span>` : counted(s, `n_${k}`); };
  // id, name, sort value, cell, total, left aligned
  const COLS = [
    ['title', 'Session', (s) => s.name, (s) => `<a class="dx-cut1" href="${D.base(s)}">${esc(s.name)}</a>`, (L) => plural(L.length, 'session'), 1],
    ['agent', 'Agent', (s) => client(s.client), (s) => client(s.client), () => '', 1],
    ['project', 'Project', (s) => s.project, (s) => `<span class="dx-cut1">${esc(s.project)}</span>`, () => '', 1],
    ['last', 'Last request', (s) => s.last, (s) => `${dayName(s.last, HOME.data.now, true)} ${clock(s.last)}`, () => ''],
    ['active', 'Worked', (s) => figures(s).active, (s) => (figures(s).active ? span(figures(s).active) : dot), (L) => span(sum(L, (s) => figures(s).active))],
    ['requests', 'Requests', (s) => figures(s).requests, (s) => int(figures(s).requests), (L) => int(sum(L, (s) => figures(s).requests))],
    ['its', 'Iterations', (s) => figures(s).its, (s) => (wait() ? soon : !s.facts ? none('Lens could not read this log to the end') : int(figures(s).its)), (L) => summed(L, 'its')],
    ['calls', 'Calls', (s) => figures(s).calls, (s) => counted(s, 'calls'), (L) => summed(L, 'calls')],
    ['failed', 'Failed', (s) => figures(s).failed, failedCell, (L) => summed(L, 'failed')],
    ['cuts', 'Compacted', (s) => figures(s).cuts, (s) => (figures(s).cuts ? int(figures(s).cuts) : dot), (L) => int(sum(L, (s) => figures(s).cuts))],
    ['burn', 'Burned', (s) => val(s), (s, L) => `<b>${about()}${fmt(val(s))}</b>${bar(val(s), L.max, cause() || 'start', 3)}`, (L) => about() + fmt(total(L))],
    ['whole', 'Whole session', (s) => s.total, (s) => (s.total === figures(s).burn ? dot : fmt(s.total)), () => ''],
  ];
  const mix = (s) => {
    const f = figures(s);
    const parts = D.ORDER.filter((k) => f[`b_${k}`] > 0);
    return `<span class="dx-mix" data-tip="${esc(parts.map((k) => `${D.SHORT[k]} ${D.pct(f[`b_${k}`], f.burn)}`).join('\n'))}">${parts.map((k) => `<i style="width:${(f[`b_${k}`] / f.burn) * 100}%;${D.bg(k)}"></i>`).join('')}</span>`;
  };
  const cap = (t) => t[0].toUpperCase() + t.slice(1);
  const EXTRA = [
    ['fresh', 'New', (s) => figures(s).known - figures(s).cached, (s) => (figures(s).known ? fmt(figures(s).known - figures(s).cached) : none('This log does not say what came from cache')), (L) => fmt(sum(L, (s) => figures(s).known - figures(s).cached))],
    ['subs', 'Subagents', (s) => figures(s).subs, (s) => (figures(s).subs ? `${int(figures(s).subs)}, ${fmt(figures(s).sub)}` : dot), (L) => { const n = sum(L, (s) => figures(s).subs); return n ? `${int(n)}, ${fmt(sum(L, (s) => figures(s).sub))}` : dot; }],
    // Claude Code records one price for a whole session, so it is not cut to
    // the period.
    ['price', 'API price', (s) => s.price?.usd ?? -1, (s) => (wait() ? soon : s.price?.usd != null ? `<span data-tip="At API prices, recorded by Claude Code for the whole session">~$${s.price.usd.toFixed(2)}</span>` : none(cap(D.priceWhy(s)))), (L) => { const P = L.filter((s) => s.price?.usd != null); return wait() ? soon : P.length ? `<span data-tip="Whole sessions, ${plural(P.length, 'price')} known of ${L.length}">~$${Math.round(sum(P, (s) => s.price.usd)).toLocaleString('en-US')}</span>` : dot; }],
    ['peak', 'Peak', (s) => s.peak, (s) => fmt(s.peak), () => ''],
    ['mix', 'What burned it', (s) => figures(s).b_start / Math.max(1, figures(s).burn), (s) => (wait() || !s.facts ? counted(s, 'its') : mix(s)), () => '', 1],
    ...DEST.map((k) => [`n_${k}`, D.SHORT[k], (s) => figures(s)[`n_${k}`], (s) => heat(s, k), (L) => summed(L, `n_${k}`)]),
  ];
  // The last column appears only when a session has requests outside the
  // counted days, so that its own page shows a larger number.
  const columns = (L) => [...COLS, ...(HOME.more ? EXTRA : [])].filter((c) => c[0] !== 'whole' || L.some((s) => s.total !== figures(s).burn));
  const table = () => {
    const L = rows();
    const [key, dir] = HOME.sort;
    const value = [...COLS, ...EXTRA].find((c) => c[0] === key)[2];
    L.sort((a, b) => { const x = value(a); const y = value(b); return (typeof x === 'string' ? x.localeCompare(y) : x - y) * dir; });
    L.max = Math.max(1, ...L.map((s) => val(s)));
    HOME.most = Object.fromEntries(DEST.map((k) => [k, Math.max(0, ...L.map((s) => figures(s)[`n_${k}`]))]));
    const C = columns(L);
    const head = C.map((c) => `<th class="${c[5] ? 'dx-l' : ''}"${key === c[0] ? ` aria-sort="${dir > 0 ? 'ascending' : 'descending'}"` : ''}><button type="button" ${act(`sort:${c[0]}`, () => { HOME.sort = [c[0], key === c[0] ? -dir : c[5] ? 1 : -1]; drawHome(); })}>${c[1]}${key === c[0] ? (dir > 0 ? ' ↑' : ' ↓') : ''}</button></th>`).join('');
    const shown = L.slice(0, HOME.rows);
    return `<div class="dx-th"><h2>Every session</h2><button class="lx-btn" type="button" aria-expanded="${HOME.more}" ${act('more', () => { HOME.more = !HOME.more; if (!HOME.more && EXTRA.some((c) => c[0] === key)) HOME.sort = ['burn', -1]; drawHome(); })}>${HOME.more ? 'Fewer columns' : 'More columns'}</button></div><div class="dx-ox"><table class="dx-table"><thead><tr>${head}</tr></thead><tbody><tr class="dx-sum">${C.map((c) => `<td class="${c[5] ? 'dx-l' : ''}">${c[4](L)}</td>`).join('')}</tr>${shown.map((s) => `<tr class="dx-row" data-s="${esc(s.id)}" data-go="${D.base(s)}">${C.map((c) => `<td class="dx-c-${c[0]}${c[5] ? ' dx-l' : ''}">${c[3](s, L)}</td>`).join('')}</tr>`).join('')}</tbody></table></div>${L.length ? '' : '<p class="dx-none">No session matches. Remove a filter above.</p>'}${L.length > shown.length ? `<p class="dx-none"><button class="lx-btn" type="button" ${act('rows', () => { HOME.rows = Infinity; drawHome(); })}>Show all ${int(L.length)} sessions</button> The total above already counts them.</p>` : ''}`;
  };

  // ---------------------------------------------------------------- charts
  const yAxis = (T, Y, l, w) => T.map((v) => `<line class="dx-grid" x1="${l}" x2="${l + w}" y1="${Y(v)}" y2="${Y(v)}"/>${text(l - 7, Y(v) + 4, round(v), 'text-anchor="end"')}`).join('');
  const hit = (key, f, x, y, w, h, tip, pressed) => `<rect class="dx-hb${pressed ? ' dx-on' : ''}" x="${x}" y="${y}" width="${Math.max(w, 1)}" height="${h}" role="button" tabindex="0" aria-pressed="${!!pressed}" aria-label="${esc(tip.replace(/\n/g, ', '))}" data-tip="${esc(tip)}\nClick to filter" ${act(key, f)}/>`;
  const overlap = (B, b) => B.some((o) => b.x < o.x + o.w && b.x + b.w > o.x && b.y < o.y + o.h && b.y + b.h > o.y);
  const LETTER = 6.4;
  const clip = (t, n) => (t.length > n ? `${t.slice(0, n - 1).trimEnd()}…` : t);

  // 1. Which sessions burn more than usual? The usual amount is a straight
  // line through all listed sessions on logarithmic axes.
  const work = { word: 'call', of: (s) => figures(s).calls };
  const ABOVE = LX(1.5);
  const usual = () => {
    if (cause()) return null;
    const P = HOME.data.sessions.filter((s) => work.of(s) >= 5 && val(s) > 0).map((s) => [LX(work.of(s)), LX(val(s))]);
    if (P.length < 8) return null;
    const mx = sum(P, (p) => p[0]) / P.length;
    const my = sum(P, (p) => p[1]) / P.length;
    const spread = sum(P, (p) => (p[0] - mx) ** 2);
    if (spread < 0.05) return null;
    const b = sum(P, (p) => (p[0] - mx) * (p[1] - my)) / spread;
    return (n) => my + b * (LX(n) - mx);
  };
  const progress = () => (HOME.done ? `Read ${int(HOME.done[0])} of ${int(HOME.done[1])} logs.` : 'Reading the logs…') + ' Lens keeps the numbers, so the next time is quick.';
  const over = (s, fit) => (fit && work.of(s) >= 5 && val(s) > 0 ? LX(val(s)) - fit(work.of(s)) : 0);
  const scatter = (W, H) => {
    const [l, t, b] = [46, 20, 34];
    const w = W - l - 16;
    const h = H - t - b;
    if (wait()) return `<div class="dx-msg dx-read" style="height:${H}px"><strong>Counting the calls</strong><p id="dx-prog">${progress()}</p></div>`;
    const show = rows('box').filter((s) => val(s) > 0 && work.of(s) > 0);
    if (!show.length) return empty(W, H);
    const pass = new Set(rows());
    const fit = usual();
    const xs = show.map((s) => LX(work.of(s)));
    const ys = show.map((s) => LX(val(s)));
    const x0 = Math.min(...xs) - 0.08;
    const x1 = Math.max(...xs, x0 + 0.5) + 0.08;
    const y0 = Math.min(...ys) - 0.12;
    const y1 = Math.max(...ys, y0 + 0.5) + 0.12;
    const X = (n) => l + ((LX(n) - x0) / (x1 - x0)) * w;
    const Y = (v) => t + h - ((LX(v) - y0) / (y1 - y0)) * h;
    const decades = (a, z, steps) => { const o = []; for (let e = Math.floor(a); e <= z; e++) steps.forEach((k) => { const v = LX(k) + e; if (v > a && v < z) o.push(k * 10 ** e); }); return o; };
    const line = fit ? [x0, x1].map((x) => [x, fit(10 ** x)]) : null;
    const many = show.length > 300;
    const r = many ? 3.5 : 6;
    const mark = (s) => {
      const x = X(work.of(s)).toFixed(1);
      const y = Y(val(s)).toFixed(1);
      const above = over(s, fit) >= ABOVE;
      const c = `class="dx-mk${above ? ' dx-above' : ''}${pass.has(s) ? '' : ' dx-faint'}" data-s="${esc(s.id)}" data-go="${D.base(s)}" role="button" tabindex="${many ? -1 : 0}" aria-label="Open ${esc(s.name)}" data-tip="${esc(s.name)}\n${client(s.client)}, ${esc(s.project)}\n${about()}${fmt(val(s))} burned, ${plural(work.of(s), work.word)}${above ? `\n${(10 ** over(s, fit)).toFixed(1)} times the usual` : ''}\nClick to open"`;
      const k = r * 1.25;
      return s.client === 'codex' ? `<path ${c} d="M${x},${y - k}l${k},${k}l${-k},${k}l${-k},${-k}Z"/>` : s.client === 'claude' ? `<circle ${c} cx="${x}" cy="${y}" r="${r}"/>` : `<rect ${c} x="${x - r}" y="${y - r}" width="${2 * r}" height="${2 * r}"/>`;
    };
    const B = many ? [] : show.map((s) => ({ x: X(work.of(s)) - 7, y: Y(val(s)) - 7, w: 14, h: 14 }));
    const named = new Set([...show].sort((a, c) => over(c, fit) - over(a, fit)).filter((s) => over(s, fit) >= ABOVE).slice(0, 3).concat([...show].sort((a, c) => val(c) - val(a)).slice(0, W > 700 ? 4 : 2)));
    const names = [...named].filter((s) => pass.has(s)).map((s) => {
      const label = clip(s.name, 34);
      const tw = label.length * LETTER;
      const cx = X(work.of(s));
      const cy = Y(val(s));
      for (const dy of [4, -9, 17]) for (const [bx, a] of [[cx - 11 - tw, 'end'], [cx + 11, 'start']]) {
        const bb = { x: bx, y: cy + dy - 12, w: tw, h: 15 };
        if (bx > l && bx + tw < l + w && cy + dy > t + 6 && !overlap(B, bb)) { B.push(bb); return text(a === 'end' ? cx - 11 : cx + 11, cy + dy, esc(label), `text-anchor="${a}" class="dx-name dx-halo"`); }
      }
      return '';
    }).join('');
    after.push(() => wireBrush({ l, t, w, h, x: (p) => 10 ** (x0 + ((p - l) / w) * (x1 - x0)), y: (p) => 10 ** (y0 + ((t + h - p) / h) * (y1 - y0)) }));
    return svg(W, H, `${decades(y0, y1, [1]).map((v) => `<line class="dx-grid" x1="${l}" x2="${l + w}" y1="${Y(v)}" y2="${Y(v)}"/>${text(l - 8, Y(v) + 4, round(v), 'text-anchor="end"')}`).join('')}${decades(x0, x1, x1 - x0 > 2.2 ? [1] : [1, 3]).map((v) => `<line class="dx-grid" y1="${t}" y2="${t + h}" x1="${X(v)}" x2="${X(v)}"/>${text(X(v), t + h + 16, round(v), 'text-anchor="middle"')}`).join('')}
      ${text(l + w, H - 3, `${work.word}s →`, 'text-anchor="end"')}${text(0, 11, '↑ tokens burned')}
      ${line ? `<clipPath id="dx-plot"><rect x="${l}" y="${t}" width="${w}" height="${h}"/></clipPath><line class="dx-trend" clip-path="url(#dx-plot)" x1="${l}" x2="${l + w}" y1="${Y(10 ** line[0][1])}" y2="${Y(10 ** line[1][1])}"/>` : ''}
      <rect class="dx-brush" id="dx-brush" x="${l}" y="${t}" width="${w}" height="${h}"/>${show.map(mark).join('')}${names}<rect id="dx-sel" class="dx-sel" width="0" height="0"/>`, `Sessions by ${work.word}s and tokens burned`);
  };
  const wireBrush = ({ l, t, w, h, x, y }) => {
    const g = $('#dx-brush');
    const sel = $('#dx-sel');
    if (!g) return;
    g.onpointerdown = (e) => {
      const R = g.ownerSVGElement.getBoundingClientRect();
      const a = e.clientX - R.left;
      const c = e.clientY - R.top;
      let box = null;
      g.setPointerCapture(e.pointerId);
      g.onpointermove = (m) => {
        const p = clamp(m.clientX - R.left, l, l + w);
        const q = clamp(m.clientY - R.top, t, t + h);
        box = [Math.min(a, p), Math.min(c, q), Math.max(a, p), Math.max(c, q)];
        Object.entries({ x: box[0], y: box[1], width: box[2] - box[0], height: box[3] - box[1] }).forEach(([k, v]) => sel.setAttribute(k, v));
      };
      g.onpointerup = () => {
        g.onpointermove = null;
        if (!box || box[2] - box[0] < 5 || box[3] - box[1] < 5) { sel.setAttribute('width', 0); return; }
        const [n0, n1, b0, b1] = [x(box[0]), x(box[2]), y(box[3]), y(box[1])];
        setF('box', box.join(), `${int(Math.ceil(n0))} to ${int(Math.floor(n1))} ${work.word}s, ${fmt(b0)} to ${fmt(b1)}`, (s) => work.of(s) >= n0 && work.of(s) <= n1 && val(s) >= b0 && val(s) <= b1);
      };
    };
  };

  // 2. Running total over the period, or day against day.
  const steps1 = (L, from, to) => {
    const at = new Map();
    L.forEach((s) => s.slots.forEach((r) => { if (r.at >= from && r.at < to) at.set(r.at, (at.get(r.at) || 0) + amount(r)); }));
    let v = 0;
    // A slot counts at its end, and never later than now.
    return [...at].sort((a, b) => a[0] - b[0]).map(([x, y]) => [Math.min(x + HOME.data.slotMs, HOME.data.now), (v += y)]);
  };
  const thin = (P, X) => { const o = []; let last = -9; P.forEach((p, i) => { const x = X(p[0]); if (x - last > 1.5 || i === P.length - 1) { o.push([x, p[1]]); last = x; } }); return o; };
  const canRace = () => HOME.period !== 'today';
  const raceDays = () => { const d = HOME.data; const o = []; for (let n = 0; n < 7; n++) { const f = new Date(midnight(d.now)); f.setDate(f.getDate() - n); const t = new Date(f); t.setDate(t.getDate() + 1); if (d.since === null || f.getTime() >= d.since) o.push({ from: f.getTime(), to: t.getTime(), long: dayName(f.getTime(), d.now), short: dayName(f.getTime(), d.now, true), unit: 'day' }); } return o; };
  const cumul = (W, H) => {
    const race = HOME.race && canRace();
    const [l, t, b] = [44, 14, 22];
    const w = W - l - (race ? 108 : 10);
    const h = H - t - b;
    const d = HOME.data;
    if (!race) {
      const Bk = buckets();
      const [from, to] = [Bk[0].from, Bk.at(-1).to];
      const all = steps1(d.sessions, from, to);
      const L = rows();
      const C = steps1(L, day() ? FL.get('day').from : from, day() ? FL.get('day').to : to);
      const mx = (all.at(-1)?.[1] || 1) * 1.04;
      const X = (at) => l + ((at - from) / (to - from)) * w;
      const Y = (v) => t + h - (v / mx) * h;
      const path = (P, close) => {
        const T = thin(P, X);
        if (!T.length) return '';
        return `M${T[0][0].toFixed(1)},${t + h}${T.map((p, i) => `${i ? `H${p[0].toFixed(1)}` : ''}V${Y(p[1]).toFixed(1)}`).join('')}H${Math.max(X(d.now), T.at(-1)[0]).toFixed(1)}${close ? `V${t + h}Z` : ''}`;
      };
      const every = Math.ceil(56 / (w / Bk.length));
      const B = [];
      const big = [...L].sort((x, y) => val(y) - val(x)).slice(0, W > 620 ? 4 : 2).map((s) => {
        const end = Math.max(...s.slots.filter((r) => inside(r.at)).map((r) => r.at)) + d.slotMs;
        const p = C.filter((q) => q[0] <= end).at(-1) || C[0];
        const label = clip(s.name, 30);
        const tw = label.length * LETTER;
        const [x, y] = [X(p[0]), Y(p[1])];
        const bb = { x: x - 8 - tw, y: y - 9, w: tw + 14, h: 15 };
        if (bb.x < l || overlap(B, bb)) return '';
        B.push(bb);
        return `<circle class="dx-ink" cx="${x}" cy="${y}" r="3.5"/>${text(x - 8, y + 3, esc(label), 'text-anchor="end" class="dx-name dx-halo"')}`;
      }).join('');
      return svg(W, H, `${yAxis(nice(mx), Y, l, w)}${FL.size ? `<path class="dx-ln0" d="${path(all)}"/>` : ''}<path class="dx-ar" d="${path(C, 1)}"/><path class="dx-ln" d="${path(C)}"/>
        ${Bk.map((k, i) => `${i && i % every === 0 ? `<line class="dx-grid" x1="${X(k.from)}" x2="${X(k.from)}" y1="${t}" y2="${H}"/>` : ''}${i % every === 0 && X(k.from) + 30 < l + w ? text(X(k.from) + 4, H - 6, k.short) : ''}`).join('')}${big}
        ${Bk.map((k) => { const T = C.filter((p) => p[0] <= k.to).at(-1)?.[1] || 0; return hit(`cd${k.from}`, () => F.day(k), X(k.from) + 0.5, 0, X(k.to) - X(k.from) - 1, H, `${k.long}\n${fmt(T)} in total by its end, ${fmt(sum(L, (s) => sum(s.slots.filter((r) => r.at >= k.from && r.at < k.to), (r) => amount(r))))} in it`, on('day', k.from)); }).join('')}`, 'Running total of tokens over the period');
    }
    const L = rows('day');
    const D1 = raceDays().map((k) => ({ ...k, P: steps1(L, k.from, k.to).map(([x, y]) => [x - k.from, y]) })).filter((k) => k.P.length);
    if (!D1.length) return empty(W, H);
    const mx = Math.max(1, ...D1.map((k) => k.P.at(-1)[1])) * 1.04;
    const X = (m) => l + clamp(m / DAY, 0, 1) * w;
    const Y = (v) => t + h - (v / mx) * h;
    const hot = day() ?? D1[0].from;
    const ys = [];
    const lab = new Map([...D1].sort((a, c) => a.P.at(-1)[1] - c.P.at(-1)[1]).map((k) => { let y = Y(k.P.at(-1)[1]) + 4; while (ys.some((v) => Math.abs(v - y) < 14)) y -= 1; ys.push(y); return [k.from, y]; }));
    const today = midnight(d.now);
    return svg(W, H, `${yAxis(nice(mx), Y, l, w)}${[0, 6, 12, 18].map((v) => text(X(v * 36e5), H - 6, `${v}:00`, `text-anchor="${v ? 'middle' : 'start'}"`)).join('')}${[...D1].sort((a) => (a.from === hot ? 1 : -1)).map((k) => {
      const T = thin(k.P, X);
      const p = `M${T[0][0].toFixed(1)},${t + h}${T.map((q, i) => `${i ? `H${q[0].toFixed(1)}` : ''}V${Y(q[1]).toFixed(1)}`).join('')}H${k.from === today ? X(d.now - today).toFixed(1) : l + w}`;
      const end = k.P.at(-1)[1];
      return `<g><path class="${k.from === hot ? 'dx-ln' : 'dx-ln0'}" d="${p}"/><path class="dx-lh" d="${p}" role="button" tabindex="0" aria-pressed="${on('day', k.from)}" aria-label="${k.long}, ${fmt(end)}" data-tip="${k.long}\n${fmt(end)} by ${k.from === today ? clock(d.now) : 'the end of the day'}\nClick to filter" ${act(`rd${k.from}`, () => F.day(k))}/>${text(l + w + 8, lab.get(k.from), `${k.short} ${fmt(end)}`, k.from === hot ? 'class="dx-name"' : '')}</g>`;
    }).join('')}`, 'Running total of each day');
  };

  // 3. When were the tokens burned? Two-hour columns for a week, whole days
  // or weeks for more.
  const when = (W, H) => {
    const d = HOME.data;
    const Bk = buckets();
    const [l, t, b] = [44, 34, 20];
    const w = W - l - 6;
    const h = H - t - b;
    const step = w / Bk.length;
    const fine = Bk.length <= 7 ? 12 : 1;
    const bins = (L, key) => { const o = Bk.map(() => Array(fine).fill(0)); L.forEach((s) => s.slots.forEach((r) => { if (!inside(r.at, key)) return; const i = Bk.findIndex((k) => r.at < k.to); if (i >= 0) o[i][Math.min(fine - 1, Math.floor(((r.at - Bk[i].from) / (Bk[i].to - Bk[i].from)) * fine))] += amount(r); })); return o; };
    const all = bins(rows('day'), 'day');
    const now = bins(rows());
    const mx = Math.max(1, ...all.flat()) * 1.04;
    const Y = (v) => t + h - (v / mx) * h;
    const pad = fine > 1 ? (step < 66 ? 3 : 6) : Math.min(3, step * 0.12);
    const bw = (step - pad * 2) / fine;
    const label = fine > 1 ? 1 : Math.ceil(52 / step);
    return svg(W, H, `${yAxis(nice(mx), Y, l, w)}${Bk.map((k, i) => {
      const x = l + i * step;
      const T = sum(all[i]);
      const cols = (o, c) => o[i].map((v, j) => (v ? `<rect class="${c}" x="${(x + pad + j * bw).toFixed(1)}" y="${Y(v).toFixed(1)}" width="${Math.max(1, bw - (step < 66 ? 0.6 : 2)).toFixed(1)}" height="${Math.max(1, t + h - Y(v)).toFixed(1)}" rx="1"/>` : '')).join('');
      const strong = on('day', k.from) ? 'class="dx-name"' : '';
      const head = i % label || (fine === 1 && x + 38 > W) ? '' : `${text(x + pad, 13, step < 58 && fine > 1 ? new Date(k.from).toLocaleDateString('en-GB', { weekday: 'short' }) : k.short, strong)}${fine > 1 ? text(x + pad, 28, T ? (step < 66 ? round(T >= 1e6 ? Math.round(T / 1e6) * 1e6 : T) : fmt(T)) : '–', T ? 'class="dx-name"' : '') : ''}`;
      return `${cols(all, 'dx-b0')}${cols(now, 'dx-b1')}${fine > 1 && i ? `<line class="dx-grid" x1="${x}" x2="${x}" y1="6" y2="${H}"/>` : ''}${head}${hit(`day${k.from}`, () => F.day(k), x + 0.5, 0, step - 1, H, `${k.long}\n${fmt(T)} burned, ${plural(rows('day').filter((s) => s.slots.some((r) => r.at >= k.from && r.at < k.to)).length, 'session')}`, on('day', k.from))}`;
    }).join('')}<line class="dx-axis" x1="${l}" x2="${l + w}" y1="${t + h}" y2="${t + h}"/>${fine > 1 ? text(l, H - 5, 'Each day from midnight to midnight') : ''}`, 'Tokens burned by time');
  };

  // 4. How much does a session burn?
  const BINS = [0, 1e6, 2e6, 5e6, 1e7, 2e7, 5e7, Infinity];
  const NB = BINS.length - 1;
  const binName = (i) => (!i ? 'Under 1M' : BINS[i + 1] === Infinity ? '50M and more' : `${round(BINS[i])} to ${round(BINS[i + 1])}`);
  const dist = (W, H) => {
    const [l, t, b] = [2, 20, 38];
    const w = W - 4;
    const h = H - t - b;
    const all = rows('size').filter((s) => val(s) > 0);
    const G = Array.from({ length: NB }, (_, i) => all.filter((s) => val(s) >= BINS[i] && val(s) < BINS[i + 1]));
    const mx = Math.max(1, ...G.map((g) => g.length));
    const T = total(all);
    const step = w / NB;
    const tiny = ['<1M', '1M+', '2M+', '5M+', '10M+', '20M+', '50M+'];
    const small = ['<1M', '1–2M', '2–5M', '5–10M', '10–20M', '20–50M', '50M+'];
    return svg(W, H, `${G.map((g, i) => {
      const x = l + i * step;
      const hh = (g.length / mx) * h;
      return `<rect class="${FL.has('size') && !on('size', i) ? 'dx-b0' : 'dx-b1'}" x="${x + 4}" y="${t + h - hh}" width="${step - 8}" height="${Math.max(hh, g.length ? 1 : 0)}" rx="2"/>${text(x + step / 2, t + h - hh - 6, g.length ? int(g.length) : '', 'text-anchor="middle" class="dx-name"')}${text(x + step / 2, t + h + 15, step > 78 ? binName(i) : step < 50 ? tiny[i] : small[i], 'text-anchor="middle"')}${text(x + step / 2, t + h + 31, D.pct(total(g), T), 'text-anchor="middle" class="dx-name"')}${hit(`size${i}`, () => F.size(i), x + 1, 0, step - 2, H, `${binName(i)}\n${plural(g.length, 'session')}, ${D.pct(total(g), T)} of the tokens`, on('size', i))}`;
    }).join('')}<line class="dx-axis" x1="${l}" x2="${l + w}" y1="${t + h}" y2="${t + h}"/>`, 'Sessions by tokens burned');
  };

  // 5. How fast does the context fill up? The median and the middle half, by
  // request number, for agents with enough sessions.
  const FEW = 5;
  const curveOf = (L) => { const o = []; for (let j = 0; j < HOME.data.ordinals.length; j++) { const v = L.filter((s) => s.curve.length > j).map((s) => s.curve[j]); if (v.length < FEW) break; o.push([HOME.data.ordinals[j], quantile(v), quantile(v, 0.25), quantile(v, 0.75), v.length]); } return o; };
  const fills = (W, H) => {
    const L = rows('long').filter((s) => !s.review);
    const C = Object.keys(D.CLIENTS).map((a) => { const A = L.filter((s) => s.client === a); return { a, P: curveOf(A), cuts: A.map((s) => s.firstCut).filter((n) => n) }; }).filter((c) => c.P.length > 2).sort((x, y) => y.P[0][4] - x.P[0][4]).slice(0, 2);
    if (!C.length) return empty(W, H, 'Too few sessions for a usual curve');
    const [l, t, b] = [52, 36, 34];
    const w = W - l - 96;
    const h = H - t - b;
    const N = Math.max(20, ...C.map((c) => c.P.at(-1)[0]));
    const mx = Math.max(...C.flatMap((c) => c.P.map((p) => p[3]))) * 1.06;
    const X = (n) => l + (n / N) * w;
    const Y = (v) => t + h - (v / mx) * h;
    const T = nice(N, 5);
    const ly = C.map((c) => Y(c.P.at(-1)[1]) + 4);
    if (ly.length === 2 && Math.abs(ly[0] - ly[1]) < 15) { if (ly[0] < ly[1]) ly[1] = ly[0] + 15; else ly[0] = ly[1] + 15; }
    return svg(W, H, `${yAxis(nice(mx), Y, l, w)}${T.map((n) => text(X(n), t + h + 16, round(n), 'text-anchor="middle"')).join('')}${text(l + w, H - 3, 'request →', 'text-anchor="end"')}<line class="dx-axis" x1="${l}" x2="${l + w}" y1="${t + h}" y2="${t + h}"/>
      ${C.map(({ a, P, cuts }, i) => {
        const tight = cuts.filter((n) => n <= N);
        return `<path class="dx-bd" d="M${P.map((p) => `${X(p[0]).toFixed(1)},${Y(p[3]).toFixed(1)}`).join('L')}L${[...P].reverse().map((p) => `${X(p[0]).toFixed(1)},${Y(p[2]).toFixed(1)}`).join('L')}Z"/><path class="dx-ln${i ? ' dx-ds' : ''}" d="M${P.map((p) => `${X(p[0]).toFixed(1)},${Y(p[1]).toFixed(1)}`).join('L')}"/>${text(Math.min(X(P.at(-1)[0]) + 7, W - 88), ly[i], client(a).replace(' CLI', ''), 'class="dx-name dx-halo"')}${tight.map((n) => `<path class="dx-fc" d="M${X(n).toFixed(1)},${3 + i * 15}v10"/>`).join('')}${tight.length ? text(l - 7, 12 + i * 15, client(a).split(' ')[0], 'text-anchor="end"') : ''}`;
      }).join('')}${C.some((c) => c.cuts.some((n) => n <= N)) ? `${text(W - 88, 12, 'first')}${text(W - 88, 27, 'compaction')}` : ''}
      ${T.map((n, i) => { const wide = X(T[0]) - l; return hit(`long${n}`, () => F.long(n), X(n) - wide / 2, t, wide - 1, h + 20, `At request ${n}\n${C.map(({ a, P }) => { const p = P.filter((q) => q[0] <= n).at(-1); return P.at(-1)[0] >= n ? `${client(a)}: half of the sessions between ${fmt(p[2])} and ${fmt(p[3])}` : `${client(a)}: fewer than ${FEW} sessions this long`; }).join('\n')}\nKeep sessions with ${n} requests or more`, on('long', n)); }).join('')}`, 'Context by request number');
  };
  // 6. What did the tokens go on? A result counts again every time the model
  // reads it, so this follows the burned total and not the size of results.
  const went = () => {
    const L = rows('cause');
    const T = sum(L, (s) => figures(s).burn);
    const by = Object.fromEntries(D.ORDER.map((k) => [k, sum(L, (s) => figures(s)[`b_${k}`])]));
    // A log that could not be read to the end explains nothing.
    by.gap += T - sum(Object.values(by));
    return { T, R: Object.entries(by).filter(([, v]) => v > 0).sort((a, b) => (a[0] === 'gap') - (b[0] === 'gap') || b[1] - a[1]) };
  };
  const what = (W, H) => {
    if (wait()) return `<div class="dx-msg dx-read" style="height:${H}px"><strong>Reading the logs</strong><p>This chart needs whole logs.</p></div>`;
    const { T, R } = went();
    if (!R.length) return empty(W, H);
    const l = 138;
    const w = W - l - 96;
    const st = Math.min(26, H / R.length);
    const mx = R.reduce((a, x) => Math.max(a, x[1]), 1);
    return svg(W, H, R.map(([k, v], i) => {
      const y = i * st;
      const h = Math.min(16, st - 6);
      const bw = Math.max(1.5, (v / mx) * w);
      return `<rect x="${l}" y="${y + (st - h) / 2}" width="${bw}" height="${h}" rx="3" fill="${D.COLOR[k]}"${cause() && cause() !== k ? ' opacity="0.3"' : ''}/>${text(0, y + st / 2 + 4, k === 'gap' ? D.SHORT.gap : D.CAUSE[k], on('cause', k) ? 'class="dx-name"' : '')}${text(l + bw + 8, y + st / 2 + 4, `<tspan class="dx-tb">${D.est(k)}${fmt(v)}</tspan> ${D.pct(v, T)}`)}${hit(`cause${k}`, () => F.cause(k), 0, y + 1, W, st - 2, `${D.CAUSE[k]}\n${D.est(k)}${fmt(v)}, ${D.pct(v, T)} of the tokens`, on('cause', k))}`;
    }).join(''), 'Tokens by destination');
  };
  const empty = (W, H, words = 'Nothing here with these filters') => svg(W, H, text(W / 2, H / 2, words, 'text-anchor="middle"'), words);
  // Work that needs the drawn marks, run after the page is in place.
  const after = [];

  // ---------------------------------------------------------------- answers
  const KEY = () => { const has = new Set(HOME.data.sessions.map((s) => s.client)); return `<span class="dx-key">${has.has('claude') ? '<svg width="11" height="11"><circle cx="5.5" cy="5.5" r="4.5"/></svg> Claude Code ' : ''}${has.has('codex') ? '<svg width="13" height="13"><path d="M6.5,0L13,6.5L6.5,13L0,6.5Z"/></svg> Codex ' : ''}${[...has].some((c) => c !== 'claude' && c !== 'codex') ? '<svg width="11" height="11"><rect x="1" y="1" width="9" height="9"/></svg> other agents' : ''}</span>`; };
  const without = () => { const n = rows().filter((s) => !work.of(s)).length; return n ? ` ${plural(n, 'session')} without calls ${n === 1 ? 'is' : 'are'} only in the table.` : ''; };
  const nowDays = () => raceDays().map((k) => sum(rows('day'), (s) => sum(s.slots.filter((r) => r.at >= k.from && r.at < Math.min(k.to, k.from + HOME.data.now - midnight(HOME.data.now))), (r) => amount(r))));
  const CH = {
    scatter: {
      q: () => 'Which sessions burn more than usual?', f: scatter,
      a: () => { if (wait()) return 'Not known yet'; if (cause()) return 'Usual is not known for one destination'; const fit = usual(); if (!fit) return 'Too few sessions to say what is usual'; const n = rows().filter((s) => over(s, fit) >= ABOVE).length; return n ? `${plural(n, 'session')} well above the line` : 'None of them stands out'; },
      n: () => `Each mark is a session. ${cause() ? 'Height is only what went to the chosen destination.' : `The dashed line is usual for that many ${work.word}s, dark marks burned at least 1.5 times as much.`} Click to open, drag a box to filter. ${KEY()}${wait() ? '' : without()}`,
    },
    cum: {
      q: () => (HOME.race && canRace() ? 'Is today ahead of other days?' : 'How did it add up?'), f: cumul, tools: () => (canRace() ? `<span class="dx-seg">${[[false, 'Whole period'], [true, 'Day by day']].map(([k, n]) => `<button class="dx-opt" type="button" aria-pressed="${HOME.race === k}" ${act(`race${k}`, () => { HOME.race = k; drawHome(); })}>${n}</button>`).join('')}</span>` : ''),
      a: () => {
        if (HOME.race && canRace()) { const [t0, ...rest] = nowDays(); return `${about()}${fmt(t0)} by ${clock(HOME.data.now)}, more than on ${rest.filter((v) => v < t0).length} of the ${rest.length} days before`; }
        const L = [...rows()].sort((a, b) => val(b) - val(a));
        return L.length > 2 ? `${about()}${fmt(total(L))}, ${D.pct(total(L.slice(0, 2)), total(L))} of it from two sessions` : about() + fmt(total(L));
      },
      n: () => (HOME.race && canRace() ? `Every line is a day, counted from midnight. Today stops at ${clock(HOME.data.now)}.` : 'The line grows with every request. Click a day to count only that day.'),
    },
    what: {
      q: () => 'What did the tokens go on?', f: what,
      a: () => { if (wait()) return 'Not known yet'; const { T, R } = went(); const k = R.find(([c]) => c !== 'gap'); return k ? `${D.CAUSE[k[0]]}, ${D.est(k[0])}${D.pct(k[1], T)}` : 'Nothing here'; },
    },
    when: {
      q: () => 'When were the tokens burned?', f: when,
      a: () => { const L = rows('day'); if (!L.length) return 'Nothing here'; const best = buckets().map((k) => [k, sum(L, (s) => sum(s.slots.filter((r) => r.at >= k.from && r.at < k.to), (r) => amount(r)))]).reduce((a, b) => (b[1] > a[1] ? b : a)); return `Most: ${best[0].long}, ${about()}${fmt(best[1])}`; },
    },
    dist: {
      q: () => 'How much does a session burn?', f: dist,
      a: () => { const L = rows().filter((s) => val(s) > 0); return L.length ? `Half burn less than ${about()}${fmt(quantile(L.map((s) => val(s))))}` : 'Nothing here'; },
    },
    fills: {
      q: () => 'How fast does the context fill up?', f: fills,
      a: () => { const L = rows().filter((s) => !s.review).map((s) => s.firstCut).filter((n) => n); return L.length ? `First compaction usually at request ${int(quantile(L))}` : 'None of them was compacted'; },
    },
  };
  const card = (k) => `<section class="dx-cd" data-c="${k}"><header><h2>${CH[k].q()}</h2>${CH[k].tools ? CH[k].tools() : ''}</header><p class="dx-an">${CH[k].a()}</p>${CH[k].n ? `<p class="dx-nt">${CH[k].n()}</p>` : ''}<div class="dx-viz" data-v="${k}"></div></section>`;

  // ---------------------------------------------------------------- page
  const filterBox = () => {
    const d = HOME.data;
    const pick = (name, key, list, f) => (list.length > 1 ? `<fieldset><legend>${name}</legend>${list.map(([v, n]) => `<button class="dx-opt" type="button" aria-pressed="${on(key, v)}" ${act(`f:${key}:${v}`, () => f(v))}>${esc(n)}</button>`).join('')}</fieldset>` : '');
    const by = new Map();
    d.sessions.forEach((s) => by.set(s.project, (by.get(s.project) || 0) + s.total));
    const projects = [...by].sort((a, b) => b[1] - a[1]).slice(0, 14).map(([p]) => [p, p]);
    const reviews = d.sessions.filter((s) => s.review).length;
    return `<div class="dx-pop" id="dx-pop"><input id="dx-q" type="search" placeholder="Session or project" aria-label="Search sessions" value="${esc(FL.get('q')?.val || '')}">${pick('Project, largest first', 'project', projects, F.project)}${pick('Agent', 'agent', Object.keys(D.CLIENTS).filter((c) => d.sessions.some((s) => s.client === c)).map((c) => [c, client(c)]), F.agent)}<fieldset><legend>Calls</legend><button class="dx-opt" type="button" aria-pressed="${on('failed', 'yes')}" ${act('f:failed', F.failed)}${wait() ? ' disabled' : ''}>With failed calls</button></fieldset>${reviews ? `<fieldset><legend>${plural(reviews, 'automatic approval review')} by Codex</legend><button class="dx-opt" type="button" aria-pressed="${on('review', 'hidden')}" ${act('f:review', F.review)}>Leave them out</button></fieldset>` : ''}</div>`;
  };
  // The charts and the table share one page. This switch stays in view and
  // scrolls between them.
  const jump = (n) => `<span class="dx-seg dx-jump" aria-label="Jump to"><button class="dx-opt" type="button" id="dx-j0" ${act('j0', () => scrollTo0(0))}>Charts</button><button class="dx-opt" type="button" id="dx-j1" ${act('j1', () => scrollTo0(1))}>Table, ${int(n)}</button></span>`;
  const scrollTo0 = (k) => { const box = $('#dx-scroll'); box.scrollTo({ top: k ? $('#dx-table').offsetTop - box.offsetTop : 0, behavior: matchMedia('(prefers-reduced-motion: reduce)').matches ? 'auto' : 'smooth' }); };
  const markJump = () => { const box = $('#dx-scroll'); const low = box.scrollTop + 60 >= Math.min($('#dx-table').offsetTop - box.offsetTop, box.scrollHeight - box.clientHeight); $('#dx-j0').setAttribute('aria-pressed', !low); $('#dx-j1').setAttribute('aria-pressed', low); };
  function drawHome() {
    const d = HOME.data;
    const el = $('#dx-home');
    if (!d) {
      el.innerHTML = HOME.error ? message('Lens could not load the sessions', HOME.error.message) : message('Loading sessions…', 'Lens reads the logs on this computer. The first time can take a minute.');
      return;
    }
    if (el.hidden || !el.clientWidth) return;
    HOME.width = el.clientWidth;
    cache.clear();
    const L = rows();
    const T = total(L);
    const known = sum(L, (s) => figures(s).known);
    const cached = sum(L, (s) => figures(s).cached);
    const words = PERIODS.find((p) => p[0] === HOME.period)[2];
    const focus = el.contains(document.activeElement) ? document.activeElement : null;
    const back = focus && (focus.id ? `#${focus.id}` : focus.dataset.a ? `[data-a="${CSS.escape(focus.dataset.a)}"]` : null);
    const caret = focus?.id === 'dx-q' ? focus.selectionStart : null;
    const top = $('#dx-scroll')?.scrollTop || 0;
    after.length = 0;
    const share = cause() ? `<small>only ${D.CAUSE[cause()].toLowerCase()}</small>` : !T || !known ? '' : `<small>${D.pct(cached, known)} of it read again from cache${known < T ? ', where the log says' : ''}</small>`;
    el.innerHTML = `<div class="dx-tools">${D.crumbs(null, null, null, d.sessions.length)}
      <span class="dx-seg" aria-label="Period">${PERIODS.map(([k, n]) => `<button class="dx-opt" type="button" aria-pressed="${HOME.period === k}" ${act(`p:${k}`, () => setPeriod(k))}>${n}</button>`).join('')}</span>
      <div class="dx-fw"><button class="lx-btn" type="button" id="dx-fbtn" aria-expanded="${HOME.pop}" ${act('pop', () => { HOME.pop = !HOME.pop; drawHome(); if (HOME.pop) $('#dx-q').focus(); })}>Filter</button>${HOME.pop ? filterBox() : ''}</div>
      ${[...FL].map(([k, f]) => `<button class="dx-chip" type="button" ${act(`x:${k}`, () => { FL.delete(k); drawHome(); })} aria-label="Remove filter ${f.label}">${f.label} <span aria-hidden="true">×</span></button>`).join('')}
      <span class="dx-sp"></span>${jump(L.length)}<p class="dx-tot"><b class="dx-big">${about()}${fmt(T)}</b> burned ${FL.size ? `in ${plural(L.length, 'session')}` : words}${share}</p></div>
      <div class="dx-col dx-grow" id="dx-scroll"><div class="dx-r1">${card('scatter')}${card('cum')}</div><div class="dx-r2">${['what', 'when', 'dist', 'fills'].map(card).join('')}</div><div class="dx-tw" id="dx-table">${table()}</div></div>
      <p class="dx-foot">Burned: everything the model read ${esc(words)}, repeats from cache and the work of subagents included. ~ is an estimate. Click a session to open it.${d.unreadable ? ` ${plural(d.unreadable, 'log')} could not be read.` : ''}${d.unreadSubagents ? ` ${plural(d.unreadSubagents, 'subagent log')} could not be read, so totals miss them.` : ''}${d.empty ? ` ${plural(d.empty, 'log')} without usage counters left out.` : ''}</p>`;
    $$('[data-v]', el).forEach((e) => { e.innerHTML = CH[e.dataset.v].f(e.clientWidth, e.clientHeight); });
    after.forEach((f) => f());
    $('#dx-scroll').scrollTop = top;
    $('#dx-scroll').addEventListener('scroll', markJump, { passive: true });
    markJump();
    if (back) { const n = $(back, el); n?.focus({ preventScroll: true }); if (n && caret != null) n.setSelectionRange(caret, caret); }
  }
  async function setPeriod(k) {
    HOME.period = k;
    HOME.rows = 200;
    FL.delete('day');
    FL.delete('box');
    FL.delete('cause');
    try { sessionStorage.setItem('lens.period', k); } catch { /* storage unavailable */ }
    $('#dx-status').textContent = 'Reading the logs…';
    await loadHome();
  }
  const message = (title, body, extra = '') => `<div class="dx-msg"><strong>${esc(title)}</strong><p>${esc(body)}</p>${extra}</div>`;

  // ---------------------------------------------------------------- routes
  // "#", "#s/<id>", "#s/<id>/i5", "#s/<id>/c12". The browser's Back works everywhere.
  const read = () => {
    const m = location.hash.match(/^#s\/([^/]+)(?:\/([ic])(\d+))?$/);
    if (!m) return { id: null, it: null, call: null };
    return { id: decodeURIComponent(m[1]), it: m[2] === 'i' ? m[3] - 1 : null, call: m[2] === 'c' ? m[3] - 1 : null };
  };
  const stories = new Map();
  let shown = null;
  function route() {
    const next = read();
    const was = { ...ST };
    if (next.id !== was.id) Object.assign(ST, { more: false, tab: app.dataset.tab || 'calls', top: app.dataset.tab === 'tree' ? 'tree' : 'its', sx: null, fit: false });
    // A call belongs to the iteration of the request that ran it.
    const known = stories.get(next.id);
    if (next.call !== null && known) {
      if (!known.all[next.call]) next.call = null; else next.it = D.placeOf(known, known.all[next.call]);
    }
    if (next.id !== was.id || next.it !== was.it) Object.assign(ST, { pt: null, bad: false });
    Object.assign(ST, next);
    if (next.id !== null && was.id === null) HOME.top = $('#dx-scroll')?.scrollTop || 0;
    $('#dx-home').hidden = next.id !== null;
    $('#dx-one').hidden = next.id === null;
    if (next.id === null) {
      document.title = 'Lens · Home';
      $('#dx-one').innerHTML = '';
      shown = null;
      if (HOME.data && $('#dx-scroll') && HOME.width === $('#dx-home').clientWidth) $('#dx-scroll').scrollTop = HOME.top || 0; else drawHome();
      // The session was read later than this page and has grown since.
      const row0 = HOME.data?.sessions.find((x) => x.id === was.id);
      if (row0 && view.s?.id === was.id && view.s.burn !== row0.total) loadHome();
      if (was.id !== null) {
        $$('.dx-last').forEach((x) => x.classList.remove('dx-last'));
        const row = $(`.dx-row[data-s="${CSS.escape(was.id)}"]`);
        row?.classList.add('dx-last');
        $('a', row || undefined)?.focus({ preventScroll: true });
      }
      return;
    }
    if (stories.has(next.id)) { draw(); focusBack(was); } else load(next.id);
  }
  const reveal = (el) => {
    const box = el?.closest('.dx-col');
    if (!box) return;
    const a = el.getBoundingClientRect();
    const b = box.getBoundingClientRect();
    if (a.top < b.top + 40 || a.bottom > b.bottom - 24) box.scrollTop += a.top - b.top - b.height * 0.35;
  };
  const focusBack = (was) => {
    const row = ST.call !== null ? $(`#dx-c${ST.call + 1}`) : was.call !== null && was.id === ST.id && was.it === ST.it ? $(`#dx-c${was.call + 1}`) : null;
    if (row) { reveal(row); if (ST.call === null) row.focus({ preventScroll: true }); return; }
    if (ST.it === null && was.id === ST.id && was.it !== null) {
      const row = $(`#it${was.it + 1}`);
      row?.scrollIntoView({ block: 'nearest' });
      row?.focus({ preventScroll: true });
    }
  };
  async function load(id) {
    const el = $('#dx-one');
    if (!stories.has(id)) el.innerHTML = `${D.crumbs(null, null, null)}${message('Reading the log…', 'A long session can take a few seconds.')}`;
    try {
      const s = D.model(await api.story(id));
      stories.clear();
      stories.set(id, s);
    } catch (error) {
      stories.delete(id);
      if (ST.id === id) el.innerHTML = `${D.crumbs(null, null, null)}${message('Lens could not open this session', error.message, '<a class="lx-btn" href="#">All sessions</a>')}`;
      return;
    }
    if (ST.id === id) { draw(); focusBack({ ...ST }); }
  }
  function draw() {
    const s = stories.get(ST.id);
    if (!s) return;
    const el = $('#dx-one');
    view.s = s;
    document.title = `Lens · ${s.name}`;
    if (!s.prompts.length) { el.innerHTML = `${D.crumbs(s)}${message('No requests in this log', 'Lens found the session, but its log has no usage counters.')}`; return; }
    if (ST.it !== null && !s.prompts[ST.it]) ST.it = null;
    if (ST.call !== null) { if (s.all[ST.call]) ST.it = D.placeOf(s, s.all[ST.call]); else ST.call = null; }
    const p = ST.it === null ? null : s.prompts[ST.it];
    const c = ST.call === null ? null : s.all[ST.call];
    // Its row is only in the tree.
    if (c?.own && ST.tab === 'calls') ST.tab = 'tree';
    const active = document.activeElement;
    const focus = shown === s && el.contains(active) && (active.id ? `#${active.id}` : active.dataset.a ? `[data-a="${CSS.escape(active.dataset.a)}"]` : active.getAttribute('aria-label') ? `[aria-label="${CSS.escape(active.getAttribute('aria-label'))}"]` : null);
    const keep = {};
    $$('[data-keep]', el).forEach((x) => { keep[x.dataset.keep] = x.scrollTop; });
    el.innerHTML = `${D.crumbs(s, p, c)}${D.sessionHtml(s, p, c)}`;
    D.afterSession(s, p, c);
    $$('[data-keep]', el).forEach((x) => { x.scrollTop = keep[x.dataset.keep] || 0; });
    if (focus) $(focus, el)?.focus({ preventScroll: true });
    shown = s;
  }
  const go = (hash, swap) => {
    if (!swap) { location.hash = hash; return; }
    history.replaceState(null, '', location.pathname + location.search + hash);
    route();
  };
  Object.assign(view, { go, draw });

  // ---------------------------------------------------------------- shell
  const THEME = 'lens.theme';
  try { const t = params.get('theme') || (root.dataset.theme ? null : sessionStorage.getItem(THEME)); if (t === 'light' || t === 'dark') root.dataset.theme = t; } catch { /* storage unavailable */ }
  const theme = () => root.dataset.theme || (matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light');
  app.innerHTML = `<header class="lx-topbar"><a class="lx-brand" href="#">lens</a>
    <nav class="lx-topnav" aria-label="Lens"><a href="#" aria-current="page">Home</a><a href="overview.html">Overview</a><a href="sessions.html">Request evidence</a></nav>
    <div class="lx-topbar-end"><span id="dx-status" role="status" aria-live="polite"></span><button class="lx-btn" type="button" id="dx-refresh">Refresh</button><button class="lx-btn" type="button" id="dx-theme">Light / dark</button></div></header>
    <main class="dx-app"><div id="dx-home"></div><div id="dx-one" hidden></div></main><div id="dx-tip" class="dx-tip" role="tooltip"></div>${D.DEFS}`;
  view.root = $('#dx-one');
  try { const p = sessionStorage.getItem('lens.period'); if (PERIODS.some((x) => x[0] === p)) HOME.period = p; } catch { /* storage unavailable */ }
  $('#dx-theme').onclick = () => {
    root.dataset.theme = theme() === 'dark' ? 'light' : 'dark';
    try { sessionStorage.setItem(THEME, root.dataset.theme); } catch { /* storage unavailable */ }
  };
  // Home's own counters and the figures from whole logs share the slots.
  const settle = (d) => {
    d.keys = [...d.slotFields.slice(1), ...d.factFields, ...d.classes.flatMap((c) => [`b_${c}`, `n_${c}`])];
    const names = ['at', ...d.factFields, ...d.classes.map((c) => `b_${c}`), ...d.classes.map((c) => `n_${c}`)];
    d.sessions.forEach((s) => {
      const extra = new Map((s.facts?.rows || []).map((r) => [r[0], r]));
      s.slots = s.slots.map((r) => {
        const slot = Object.fromEntries(d.slotFields.map((k, i) => [k, r[i]]));
        extra.get(slot.at)?.forEach((v, i) => { if (i) slot[names[i]] = v; });
        return slot;
      });
    });
    return d;
  };
  const pause = (t) => new Promise((ok) => { setTimeout(ok, t); });
  let turn = 0;
  async function loadHome() {
    const mine = ++turn;
    const period = HOME.period;
    const show = (d) => {
      HOME.data = settle(d);
      HOME.error = null;
      $('#dx-status').textContent = `Read at ${clock(d.now)}`;
      if (ST.id === null) drawHome(); else HOME.width = 0;
    };
    try {
      const d = await api.home({ period });
      if (mine !== turn) return;
      HOME.done = null;
      // One destination is known only after whole logs are read; the page keeps
      // the last complete read until then.
      if (d.pending && cause() && HOME.data) $('#dx-status').textContent = 'Reading the logs…'; else show(d);
      if (!d.pending) return;
      for (let left = Infinity; left; ) {
        const f = await api.facts({ period });
        if (mine !== turn) return;
        left = f.pending;
        HOME.done = [f.total - left, f.total];
        if ($('#dx-prog')) $('#dx-prog').textContent = progress();
        if (left) await pause(300);
      }
      const whole = await api.home({ period, settled: 1 });
      if (mine === turn) show({ ...whole, unreadable: d.unreadable });
    } catch (error) {
      if (mine !== turn) return;
      HOME.error = error;
      $('#dx-status').textContent = HOME.data ? `${error.message} The page shows the last read.` : '';
      if (ST.id === null && !HOME.data) drawHome();
    }
  }
  $('#dx-refresh').onclick = () => { if (ST.id === null) loadHome(); else load(ST.id); };

  const tip = $('#dx-tip');
  const showTip = (x, y, t) => {
    if (!t) { tip.style.display = 'none'; return; }
    tip.textContent = t;
    tip.style.display = 'block';
    tip.style.left = `${Math.max(6, Math.min(x + 14, innerWidth - tip.offsetWidth - 8))}px`;
    tip.style.top = `${Math.max(6, y + 16 + tip.offsetHeight > innerHeight ? y - tip.offsetHeight - 10 : y + 16)}px`;
  };
  addEventListener('mousemove', (e) => {
    const t = e.target.closest?.('[data-tip]');
    const h = e.target.closest?.('[data-hit]');
    showTip(e.clientX, e.clientY, t ? t.dataset.tip : h?.tipAt ? h.tipAt(e) : '');
  });
  const pinned = '.dx-ps,[role="button"][data-tip]';
  app.addEventListener('focusin', (e) => { const t = e.target.closest(pinned); if (t?.dataset.tip) { const r = t.getBoundingClientRect(); showTip(r.left, r.top - 84, t.dataset.tip); } });
  app.addEventListener('focusout', (e) => { if (e.target.closest(pinned)) showTip(0, 0, ''); });
  app.addEventListener('click', (e) => {
    const pause = e.target.closest('.dx-ps');
    if (pause) { showTip(e.clientX, e.clientY, pause.dataset.tip); return; }
    showTip(0, 0, '');
    const a = e.target.closest('[data-a]');
    const l = e.target.closest('a[href^="#"]');
    const g = e.target.closest('[data-go]');
    if (a) { acts[a.dataset.a]?.(e); return; }
    if (l) {
      if (e.metaKey || e.ctrlKey || e.shiftKey) return;
      e.preventDefault();
      go(l.getAttribute('href'), 'swap' in l.dataset);
      return;
    }
    if (g && !String(getSelection())) go(g.dataset.go);
  });
  addEventListener('keydown', (e) => {
    const t = e.target;
    if ((e.key === 'Enter' || e.key === ' ') && t.matches?.('svg [data-a],svg [data-go]')) { e.preventDefault(); t.dispatchEvent(new MouseEvent('click', { bubbles: true })); return; }
    if (e.key === 'Escape' && HOME.pop) { HOME.pop = false; drawHome(); $('#dx-fbtn').focus(); return; }
    if (e.key === 'Escape' && tip.style.display === 'block') { showTip(0, 0, ''); return; }
    if (/INPUT|SELECT/.test(t.tagName) || e.metaKey || e.ctrlKey || e.altKey || ST.id === null || !view.s) return;
    if (e.key === 'Escape') { go(ST.call !== null ? `${D.base(view.s)}/i${ST.it + 1}` : ST.it !== null ? D.base(view.s) : '#', ST.call !== null); return; }
    const d = { ArrowRight: 1, ArrowLeft: -1 }[e.key];
    const h = d && !t.closest?.('#dx-tsc') && D.stepTo(d);
    if (h) { e.preventDefault(); go(h, true); }
  });
  app.addEventListener('input', (e) => { if (e.target.id === 'dx-q') F.q(e.target.value); });
  document.addEventListener('pointerdown', (e) => { if (HOME.pop && !e.target.closest('#dx-pop,#dx-fbtn')) { HOME.pop = false; drawHome(); } });
  // A mark and its row light up together.
  app.addEventListener('mouseover', (e) => {
    const s = e.target.closest('[data-s]')?.dataset.s;
    $$('.dx-hot', app).forEach((x) => x.classList.remove('dx-hot'));
    if (s && ST.id === null) $$(`[data-s="${CSS.escape(s)}"]`, app).forEach((x) => x.classList.add('dx-hot'));
  });
  let timer;
  addEventListener('resize', () => { clearTimeout(timer); timer = setTimeout(() => (ST.id === null ? drawHome() : draw()), 80); });
  addEventListener('hashchange', route);
  if (app.dataset.tab) Object.assign(ST, { tab: app.dataset.tab, top: app.dataset.tab === 'tree' ? 'tree' : 'its' });
  if (app.dataset.open && !location.hash) history.replaceState(null, '', location.pathname + location.search + app.dataset.open);
  route();
  loadHome();
})();
