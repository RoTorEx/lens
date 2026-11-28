// Lens dashboard: renderers for the Sessions and Session pages. Data comes
// from the `lens watch` API, or from window.LensFixture on the design board.
// Colours come only from tokens.css through var(); see DESIGN.md.
(() => {
  'use strict';

  const MIN = 60e3;
  const THRESHOLD = 150000;
  const PAGE = 100;
  let NOW = Date.now();

  const CATS = {
    startup: { label: 'First request', fill: 'var(--colors-series1)', note: 'Startup context and the first prompt' },
    tools: { label: 'Tool results', fill: 'var(--colors-series2)', note: 'Estimated visible text of linked results' },
    conv: { label: 'Assistant output', fill: 'var(--colors-series3)', note: 'Reported output of earlier requests in the segment' },
    attach: { label: 'Attachments', fill: 'var(--colors-series4)', note: 'Estimated text of results with images or documents' },
    unattr: { label: 'Unattributed', fill: 'hatch', note: 'Reported input not explained by the parts above' },
  };
  const CAT_ORDER = ['startup', 'tools', 'conv', 'attach', 'unattr'];
  const ESTIMATED = new Set(['tools', 'attach']);
  const CLIENTS = {
    claude: { label: 'Claude Code', fill: 'var(--colors-series2)' },
    codex: { label: 'Codex', fill: 'var(--colors-series1)' },
  };

  // ---------------------------------------------------------------- data
  const params = new URLSearchParams(location.search);
  const fetchJson = async (url) => {
    const response = await fetch(url, { headers: { Accept: 'application/json' } });
    const body = await response.json().catch(() => ({ error: `HTTP ${response.status}` }));
    if (!response.ok || body.error) throw new Error(body.error || `HTTP ${response.status}`);
    return body;
  };
  const source = window.LensFixture
    ? { sessions: async (q) => window.LensFixture.sessions(q), session: async (id) => window.LensFixture.session(id) }
    : {
      sessions: (q) => fetchJson(`/api/sessions?${new URLSearchParams({ period: q.period, client: q.client })}`),
      session: (id) => fetchJson(`/api/session?${new URLSearchParams({ id })}`),
    };

  const sum = (list, f) => list.reduce((t, x) => t + f(x), 0);

  // Turns the session API payload into the structure the page renders:
  // per-request composition, the call tree, rises and tool totals.
  function hydrate(d) {
    const turnPrompt = (t) => (t > 0 && d.turns[t - 1] ? d.turns[t - 1].prompt : 'Before the first recorded prompt');
    const reqs = d.requests.map((q) => ({
      ...q,
      prompt: turnPrompt(q.turn),
      calls: q.results.map((x) => ({ tool: x.tool, cat: x.attach ? 'attach' : 'tools', target: x.description, value: x.value ?? 0, known: x.value != null, from: x.from, partial: x.partial })),
      issued: q.calls,
    }));
    let seg = 0;
    reqs.forEach((q, i) => {
      if (i === 0 || q.segmentStart) seg = i;
      q.seg = seg;
      const base = reqs[seg].input;
      const span = reqs.slice(seg + 1, i + 1);
      const tools = sum(span, (x) => sum(x.calls.filter((c) => c.cat === 'tools'), (c) => c.value));
      const attach = sum(span, (x) => sum(x.calls.filter((c) => c.cat === 'attach'), (c) => c.value));
      const conv = sum(reqs.slice(seg, i), (x) => x.output);
      const remainder = q.input - base - tools - attach - conv;
      q.comp = { startup: base, tools, conv, attach, unattr: Math.max(0, remainder) };
      q.remainder = remainder;
      q.baseLabel = seg === 0 ? 'First request' : 'After compaction';
    });

    const startupItems = d.startup.items || [];
    const first = reqs[0];
    const outside = first.input - sum(startupItems, (x) => x.tokens);
    const startupChildren = startupItems.length
      ? [...startupItems.map((x) => ({ kind: 'leaf', name: x.name, cat: 'startup', value: x.tokens, estimated: true })),
        ...(outside > 0 ? [{ kind: 'leaf', name: 'Outside the estimate', cat: 'unattr', value: outside }] : [])]
      : [{ kind: 'leaf', name: 'First request input', cat: 'startup', value: first.input }];
    const turnNodes = new Map();
    reqs.forEach((q, i) => {
      if (i === 0) return;
      let children;
      if (q.segmentStart) children = [{ kind: 'leaf', name: 'Input after compaction', cat: 'startup', value: q.input, req: q.n }];
      else {
        const previous = reqs[i - 1];
        const linked = sum(q.calls, (c) => c.value);
        const growthTokens = q.delta ?? 0;
        const rest = growthTokens - linked - previous.output;
        children = [
          ...q.calls.filter((c) => c.value > 0).map((c) => ({ kind: 'leaf', name: c.tool, detail: c.target, cat: c.cat, value: c.value, req: q.n, estimated: true })),
          ...(previous.output > 0 && growthTokens > 0 ? [{ kind: 'leaf', name: `Output of #${previous.n}`, cat: 'conv', value: previous.output, req: q.n }] : []),
          ...(rest > 0 ? [{ kind: 'leaf', name: 'Unattributed', cat: 'unattr', value: rest, req: q.n }] : []),
        ];
      }
      if (!children.length) return;
      if (!turnNodes.has(q.turn)) turnNodes.set(q.turn, { kind: 'turn', turn: q.turn, name: q.prompt, children: [] });
      turnNodes.get(q.turn).children.push({ kind: 'request', name: `#${q.n}`, req: q.n, children });
    });
    const root = {
      kind: 'session', name: d.name,
      children: [{ kind: 'startup', name: startupItems.length ? 'Startup estimate' : 'First request', cat: 'startup', children: startupChildren }, ...turnNodes.values()],
    };
    sumTree(root, null);

    const toolTotals = new Map();
    for (const q of reqs) for (const c of q.calls) {
      const t = toolTotals.get(c.tool) || { name: c.tool, cat: c.cat, value: 0, calls: 0 };
      t.value += c.value; t.calls += 1; toolTotals.set(c.tool, t);
    }
    const tools = [...toolTotals.values()].sort((a, b) => b.value - a.value);
    const peak = reqs.reduce((a, b) => (b.input > a.input ? b : a));
    const rises = reqs.filter((q) => q.comparable && q.delta > 0).sort((a, b) => b.delta - a.delta).slice(0, 5);
    return {
      ...d, requests: reqs, compactions: d.compactions.map((after) => ({ after })), turnCount: d.turns.length,
      root, tools, toolEst: sum(tools, (t) => t.value), calls: sum(tools, (t) => t.calls), peak, rise: rises[0] || null, rises,
    };
  }

  function sumTree(node, parent) {
    node.parent = parent;
    if (node.children) {
      node.children = node.children.filter((c) => sumTree(c, node) > 0);
      node.value = sum(node.children, (c) => c.value);
    }
    return node.value;
  }

  // ---------------------------------------------------------------- format
  const esc = (s) => String(s ?? '').replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));
  const tok = (v) => {
    if (v == null) return '—';
    const a = Math.abs(v);
    const s = a >= 1e9 ? `${(a / 1e9).toFixed(a >= 1e10 ? 0 : 1)}B` : a >= 1e6 ? `${(a / 1e6).toFixed(a >= 1e7 ? 0 : 1)}M` : a >= 1e3 ? `${(a / 1e3).toFixed(a >= 1e5 ? 0 : 1)}k` : `${a}`;
    return v < 0 ? `−${s}` : s;
  };
  const signed = (v) => (v == null ? '—' : v > 0 ? `+${tok(v)}` : tok(v));
  const pct = (v) => (v == null || !Number.isFinite(v) ? '—' : `${Math.round(v * 100)}%`);
  const ago = (t) => {
    if (t == null) return '—';
    const m = Math.max(0, Math.round((NOW - t) / MIN));
    return m < 60 ? `~${m}m` : m < 1440 ? `~${Math.round(m / 60)}h` : `~${Math.round(m / 1440)}d`;
  };
  const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];
  const pad = (v) => String(v).padStart(2, '0');
  const stamp = (t) => { if (t == null) return '—'; const d = new Date(t); return `${MONTHS[d.getMonth()]} ${d.getDate()}, ${pad(d.getHours())}:${pad(d.getMinutes())}`; };
  const clock = (t) => { if (t == null) return '—'; const d = new Date(t); return `${pad(d.getHours())}:${pad(d.getMinutes())}`; };
  const duration = (ms) => {
    if (ms == null) return '—';
    const m = Math.round(ms / MIN);
    if (m < 60) return `${m}m`;
    if (m < 2880) return `${Math.floor(m / 60)}h ${pad(m % 60)}m`;
    return `${Math.floor(m / 1440)}d ${Math.floor((m % 1440) / 60)}h`;
  };
  const shortPath = (p) => { const parts = String(p).split('/'); return parts.length > 4 ? `…/${parts.slice(-2).join('/')}` : p; };
  const clip = (s, chars) => (s.length > chars ? `${s.slice(0, Math.max(1, chars - 1))}…` : s);
  const niceCeil = (v) => {
    const step = 10 ** Math.floor(Math.log10(Math.max(1, v)));
    return [1, 1.2, 1.5, 2, 2.5, 3, 4, 5, 6, 8, 10].map((m) => m * step).find((x) => x >= v) || v;
  };

  // ---------------------------------------------------------------- shared UI
  const ICON = {
    lens: '<svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"><circle cx="10.5" cy="10.5" r="6.5"/><path d="M15.5 15.5 21 21"/><path d="M7.5 12.5l2-3 2 2 2-3" stroke-width="1.8"/></svg>',
    search: '<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"><circle cx="11" cy="11" r="7"/><path d="M20 20l-3.5-3.5"/></svg>',
    theme: '<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M21 12.8A9 9 0 1 1 11.2 3a7 7 0 0 0 9.8 9.8z"/></svg>',
    refresh: '<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"><path d="M20 11a8 8 0 1 0-2.3 5.7"/><path d="M20 4v7h-7"/></svg>',
    warn: '<svg width="12" height="12" viewBox="0 0 24 24" fill="currentColor"><path d="M12 2 1 21h22L12 2zm1 15h-2v-2h2v2zm0-4h-2V9h2v4z"/></svg>',
    copy: '<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><rect x="9" y="9" width="12" height="12" rx="2"/><path d="M5 15V5a2 2 0 0 1 2-2h10"/></svg>',
  };

  function applyTheme() {
    const theme = params.get('theme');
    if (theme === 'light' || theme === 'dark') document.documentElement.dataset.theme = theme;
  }
  const currentTheme = () => document.documentElement.dataset.theme
    || (matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light');
  const link = (page, extra = {}) => {
    const q = new URLSearchParams(extra);
    if (document.documentElement.dataset.theme) q.set('theme', document.documentElement.dataset.theme);
    return `${page}?${q}`;
  };

  function topbar(crumbs) {
    return `<header class="lx-topbar">
      <a class="lx-brand" href="${link('sessions.html')}">${ICON.lens}lens</a>
      <nav class="lx-crumbs">${crumbs}</nav>
      <div class="lx-topbar-end">
        <span data-role="status"></span>
        <button class="lx-btn" type="button" data-action="refresh">${ICON.refresh}Refresh</button>
        <button class="lx-btn lx-icon" type="button" data-action="theme" aria-label="Toggle theme">${ICON.theme}</button>
      </div>
    </header>`;
  }
  function bindTopbar(root, refresh) {
    root.querySelector('[data-action="theme"]').addEventListener('click', () => {
      document.documentElement.dataset.theme = currentTheme() === 'dark' ? 'light' : 'dark';
    });
    root.querySelector('[data-action="refresh"]').addEventListener('click', refresh);
  }
  function status(root, text, ok = true) {
    root.querySelector('[data-role="status"]').innerHTML = text ? `<span class="lx-dot"${ok ? '' : ' style="background:var(--colors-status-critical)"'}></span> ${esc(text)}` : '';
  }
  const loading = (what) => `<div class="lx-card"><div class="lx-empty"><strong>Loading ${esc(what)}…</strong>Lens reads the local journals. A first import can take a minute.</div></div>`;
  const failure = (error) => `<div class="lx-card"><div class="lx-empty"><strong>Lens could not load this view</strong>${esc(error.message || error)}</div></div>`;

  let tip;
  function tooltip(html, event) {
    if (!tip) { tip = document.createElement('div'); tip.className = 'lx-tooltip'; document.body.appendChild(tip); }
    if (!html) { tip.classList.remove('lx-show'); return; }
    tip.innerHTML = html;
    tip.classList.add('lx-show');
    const { innerWidth: w, innerHeight: h } = window;
    const box = tip.getBoundingClientRect();
    let x = event.clientX + 14;
    let y = event.clientY + 14;
    if (x + box.width > w - 8) x = event.clientX - box.width - 14;
    if (y + box.height > h - 8) y = event.clientY - box.height - 14;
    tip.style.left = `${x}px`;
    tip.style.top = `${y}px`;
  }
  const ttRow = (label, value) => `<div class="lx-tt-row"><span class="lx-tt-muted">${esc(label)}</span><span>${value}</span></div>`;

  const swatch = (cat) => (CATS[cat].fill === 'hatch'
    ? '<svg class="lx-swatch" viewBox="0 0 10 10"><rect width="10" height="10" style="fill:var(--colors-structure1)"/><path d="M-2 8l10-10M2 12 12 2" style="stroke:var(--colors-hatch);stroke-width:2"/></svg>'
    : `<span class="lx-swatch" style="background:${CATS[cat].fill}"></span>`);
  const hatchDefs = (id) => `<defs><pattern id="${id}" width="6" height="6" patternUnits="userSpaceOnUse" patternTransform="rotate(45)"><rect width="6" height="6" style="fill:var(--colors-structure1)"/><line x1="0" y1="0" x2="0" y2="6" style="stroke:var(--colors-hatch);stroke-width:2"/></pattern></defs>`;
  const catFill = (cat, hatchId) => (CATS[cat].fill === 'hatch' ? `url(#${hatchId})` : CATS[cat].fill);
  const clientBadge = (c) => (CLIENTS[c] ? `<span class="lx-badge"><span class="lx-swatch" style="background:${CLIENTS[c].fill}"></span>${CLIENTS[c].label}</span>` : esc(c));
  const overFlag = (v) => (v >= THRESHOLD ? `<span class="lx-flag" title="At or over the 150k inspection threshold">${ICON.warn}</span>` : '');

  function kpi(label, value, note) {
    return `<div class="lx-kpi"><div class="lx-kpi-label">${label}</div><div class="lx-kpi-value">${value}</div><div class="lx-kpi-note">${note}</div></div>`;
  }

  // ---------------------------------------------------------------- donut
  function donut(host, comp, center, options = {}) {
    const labels = { ...Object.fromEntries(CAT_ORDER.map((c) => [c, CATS[c].label])), ...(options.labels || {}) };
    const entries = CAT_ORDER.map((cat) => ({ cat, value: comp[cat] })).filter((e) => e.value > 0);
    const total = sum(entries, (e) => e.value);
    const size = 200;
    const R = 92;
    const r0 = 62;
    const hid = `hatch-${Math.random().toString(36).slice(2, 8)}`;
    let a = -Math.PI / 2;
    const p = (rad, ang) => `${(size / 2 + rad * Math.cos(ang)).toFixed(2)} ${(size / 2 + rad * Math.sin(ang)).toFixed(2)}`;
    const arcs = entries.map((e) => {
      const sweep = (e.value / total) * Math.PI * 2;
      const a0 = a;
      const a1 = a + sweep;
      a = a1;
      const large = sweep > Math.PI ? 1 : 0;
      const d = sweep >= Math.PI * 2 - 1e-6
        ? `M${p(R, 0)} A${R} ${R} 0 1 1 ${p(R, Math.PI)} A${R} ${R} 0 1 1 ${p(R, 0)} M${p(r0, 0)} A${r0} ${r0} 0 1 0 ${p(r0, Math.PI)} A${r0} ${r0} 0 1 0 ${p(r0, 0)}Z`
        : `M${p(R, a0)} A${R} ${R} 0 ${large} 1 ${p(R, a1)} L${p(r0, a1)} A${r0} ${r0} 0 ${large} 0 ${p(r0, a0)}Z`;
      return `<path data-cat="${e.cat}" d="${d}" style="fill:${catFill(e.cat, hid)}"/>`;
    }).join('');
    host.innerHTML = `<div class="lx-donut-wrap">
      <svg class="lx-donut" width="${size}" height="${size}" viewBox="0 0 ${size} ${size}" role="img" aria-label="Context composition">
        ${hatchDefs(hid)}${arcs}
        <text class="lx-donut-total" x="100" y="100" text-anchor="middle">${center.value}</text>
        <text class="lx-donut-label" x="100" y="120" text-anchor="middle">${esc(center.label)}</text>
      </svg>
      <table class="lx-breakdown">${entries.map((e) => `<tr data-cat="${e.cat}">
        <td><span class="lx-cat">${swatch(e.cat)}${esc(labels[e.cat])}</span></td>
        <td class="lx-right">${ESTIMATED.has(e.cat) ? '~' : ''}${tok(e.value)}</td>
        <td class="lx-right lx-pct">${pct(e.value / total)}</td></tr>`).join('')}</table>
    </div>`;
    const svg = host.querySelector('svg');
    const set = (cat) => {
      svg.classList.toggle('lx-dim', !!cat);
      host.querySelectorAll('[data-cat]').forEach((el) => el.classList.toggle('lx-on', el.dataset.cat === cat));
    };
    host.querySelectorAll('[data-cat]').forEach((el) => {
      const e = entries.find((x) => x.cat === el.dataset.cat);
      el.addEventListener('mouseenter', () => set(e.cat));
      el.addEventListener('mousemove', (ev) => tooltip(`<b>${esc(labels[e.cat])}</b><div class="lx-tt-muted">${esc((options.notes || {})[e.cat] || CATS[e.cat].note)}</div>${ttRow('tokens', (ESTIMATED.has(e.cat) ? '~' : '') + tok(e.value))}${ttRow('share', pct(e.value / total))}`, ev));
      el.addEventListener('mouseleave', () => { set(null); tooltip(null); });
    });
  }

  // ---------------------------------------------------------------- sessions page
  function sessionsPage(root) {
    applyTheme();
    const PERIODS = { '24h': 1, '7d': 7, '30d': 30, all: Infinity };
    const state = {
      query: '', period: PERIODS[params.get('period')] ? params.get('period') : '7d', client: 'all',
      sort: { key: 'last', dir: -1 }, shown: PAGE, data: null,
    };
    root.innerHTML = `${topbar('<span class="lx-current">Sessions</span>')}
      <main class="lx-page">
        <div class="lx-header"><div><h1>Sessions</h1><p>Local Claude Code and Codex journals. Input counts come from provider usage samples; <span class="lx-mono">~</span> marks local estimates of visible text.</p></div></div>
        <div class="lx-filters">
          <label class="lx-search">${ICON.search}<input type="search" placeholder="Search name, project or ID" data-role="query"></label>
          <span class="lx-filter-label">Period</span>
          <div class="lx-seg" data-role="period">${Object.keys(PERIODS).map((p) => `<button type="button" data-value="${p}">${p === 'all' ? 'All' : p}</button>`).join('')}</div>
          <span class="lx-filter-label">Client</span>
          <div class="lx-seg" data-role="client"><button type="button" data-value="all">All</button><button type="button" data-value="claude">Claude Code</button><button type="button" data-value="codex">Codex</button></div>
        </div>
        <div data-role="body">${loading('sessions')}</div>
      </main>`;
    const body = root.querySelector('[data-role="body"]');
    const open = (id) => { location.href = link('session.html', { id }); };

    async function load() {
      root.querySelectorAll('[data-role="period"] button').forEach((b) => b.setAttribute('aria-pressed', b.dataset.value === state.period));
      root.querySelectorAll('[data-role="client"] button').forEach((b) => b.setAttribute('aria-pressed', b.dataset.value === state.client));
      status(root, 'Reading journals…');
      if (!state.data) body.innerHTML = loading('sessions');
      try {
        state.data = await source.sessions({ period: state.period, client: state.client, state: params.get('state') });
        NOW = state.data.now || Date.now();
        status(root, `Index current · ${clock(NOW)}`);
        state.shown = PAGE;
        render();
      } catch (error) {
        status(root, 'Load failed', false);
        body.innerHTML = failure(error);
      }
    }
    bindTopbar(root, load);

    const sortValue = {
      last: (s) => s.last ?? 0, created: (s) => s.created ?? 0, requests: (s) => s.requests,
      peak: (s) => s.peak ?? 0, compactions: (s) => s.compactions, span: (s) => s.span ?? -1,
      cache: (s) => s.cacheShare ?? -1, name: (s) => s.name.toLowerCase(),
    };

    function render() {
      const q = state.query.trim().toLowerCase();
      const list = state.data.sessions.filter((s) => !q || `${s.name} ${s.project} ${s.id}`.toLowerCase().includes(q));
      const peaks = list.map((s) => s.peak ?? 0).sort((a, b) => a - b);
      const median = peaks.length ? peaks[Math.floor(peaks.length / 2)] : 0;
      const over = list.filter((s) => (s.peak ?? 0) >= THRESHOLD).length;
      const eligible = list.filter((s) => s.cacheShare != null);
      const cache = sum(eligible, (s) => s.cacheShare * s.sumInput) / Math.max(1, sum(eligible, (s) => s.sumInput));
      const maxPeak = Math.max(THRESHOLD * 1.25, ...peaks);
      body.innerHTML = `<section class="lx-kpis">
          ${kpi('Sessions', list.length, `${list.filter((s) => s.client === 'claude').length} Claude Code · ${list.filter((s) => s.client === 'codex').length} Codex`)}
          ${kpi('Requests', sum(list, (s) => s.requests).toLocaleString('en-US'), 'recorded usage samples')}
          ${kpi('Median peak', list.length ? tok(median) : '—', 'peak input per session')}
          ${kpi('Over 150k', over, over ? `<span class="lx-flag">${ICON.warn} worth inspecting</span>` : 'none in this view')}
          ${kpi('Cache share', eligible.length ? pct(cache) : '—', 'cache reads of eligible input')}
          ${kpi('Input processed', list.length ? tok(sum(list, (s) => s.sumInput)) : '—', 'sum of recorded input')}
        </section>
        <section class="lx-grid" style="margin-top:var(--spacing-4)">
          <div class="lx-card lx-span-8"><div class="lx-card-head"><h2>Peak input by session</h2><span class="lx-sub">Each point is a session at its last request</span>
            <div class="lx-card-head-end lx-legend"><span><span class="lx-swatch" style="background:${CLIENTS.claude.fill}"></span>Claude Code</span><span><span class="lx-swatch" style="background:${CLIENTS.codex.fill}"></span>Codex</span><span><span class="lx-swatch-line"></span>150k inspection threshold</span></div></div>
            <div data-role="scatter"></div></div>
          <div class="lx-card lx-span-4"><div class="lx-card-head"><h2>Projects</h2><span class="lx-sub">Most sessions in this view</span></div><div data-role="projects"></div></div>
          <div class="lx-card lx-span-12" style="padding:0;overflow-x:auto"><table class="lx-table" data-role="table"></table><div data-role="more"></div></div>
        </section>`;
      scatter(body.querySelector('[data-role="scatter"]'), list, PERIODS[state.period], open);
      projects(body.querySelector('[data-role="projects"]'), list, (project) => {
        state.query = project; root.querySelector('[data-role="query"]').value = project; render();
      });

      const sorted = [...list].sort((a, b) => {
        const va = sortValue[state.sort.key](a);
        const vb = sortValue[state.sort.key](b);
        return (va < vb ? -1 : va > vb ? 1 : 0) * state.sort.dir;
      });
      const th = (key, label, right) => {
        const active = state.sort.key === key;
        return `<th class="lx-sortable${right ? ' lx-right' : ''}" data-sort="${key}"${active ? ` aria-sort="${state.sort.dir < 0 ? 'descending' : 'ascending'}"` : ''}>${label}${active ? (state.sort.dir < 0 ? ' ↓' : ' ↑') : ''}</th>`;
      };
      const table = body.querySelector('[data-role="table"]');
      const rows = sorted.slice(0, state.shown);
      const emptyText = state.data.roots === 0
        ? 'Lens found no Claude Code or Codex journal directory.'
        : state.query ? 'No session matches the search in this period.' : 'Lens has not indexed a session in this period. Widen the period or start one with <span class="lx-mono">lens -- claude</span>.';
      table.innerHTML = `<thead><tr>${th('name', 'Session')}<th>Client</th><th>Model</th>${th('last', 'Last request')}${th('created', 'Created')}${th('requests', 'Requests', true)}${th('peak', 'Peak input', true)}<th>Growth</th>${th('cache', 'Cache', true)}${th('compactions', 'Compactions', true)}${th('span', 'Active span', true)}</tr></thead>
        <tbody>${rows.length ? rows.map((s) => `<tr data-id="${esc(s.id)}">
            <td><div class="lx-name">${esc(s.name)}</div><div class="lx-path" title="${esc(s.project)}">${esc(s.short)} · ${esc(shortPath(s.project))}</div></td>
            <td>${clientBadge(s.client)}</td>
            <td class="lx-mono lx-secondary" style="font-size:var(--text-xs)">${esc(s.model || '—')}</td>
            <td class="lx-num">${ago(s.last)}</td>
            <td class="lx-num lx-secondary">${stamp(s.created)}</td>
            <td class="lx-num lx-right">${s.requests.toLocaleString('en-US')}</td>
            <td class="lx-right"><div class="lx-peak">${overFlag(s.peak ?? 0)}<span class="lx-num">${tok(s.peak)}</span><span class="lx-peakbar"><span style="width:${((s.peak ?? 0) / maxPeak) * 100}%"></span><i style="left:${(THRESHOLD / maxPeak) * 100}%"></i></span></div></td>
            <td>${sparkline(s)}</td>
            <td class="lx-num lx-right">${pct(s.cacheShare)}</td>
            <td class="lx-num lx-right">${s.compactions || '<span class="lx-muted">0</span>'}</td>
            <td class="lx-num lx-right">${duration(s.span)}</td></tr>`).join('')
          : `<tr><td colspan="11"><div class="lx-empty"><strong>No sessions</strong>${emptyText}</div></td></tr>`}</tbody>`;
      const more = body.querySelector('[data-role="more"]');
      more.innerHTML = sorted.length > state.shown
        ? `<div class="lx-empty" style="padding:var(--spacing-3)"><button class="lx-btn" type="button">Show ${Math.min(PAGE, sorted.length - state.shown)} more of ${sorted.length - state.shown}</button></div>` : '';
      more.querySelector('button')?.addEventListener('click', () => { state.shown += PAGE; render(); });
      table.querySelectorAll('[data-sort]').forEach((h) => h.addEventListener('click', () => {
        const key = h.dataset.sort;
        state.sort = { key, dir: state.sort.key === key ? -state.sort.dir : (key === 'name' ? 1 : -1) };
        render();
      }));
      table.querySelectorAll('tbody tr[data-id]').forEach((tr) => tr.addEventListener('click', () => open(tr.dataset.id)));
    }

    root.querySelector('[data-role="query"]').addEventListener('input', (e) => { state.query = e.target.value; if (state.data) render(); });
    root.querySelectorAll('[data-role="period"] button').forEach((b) => b.addEventListener('click', () => { state.period = b.dataset.value; load(); }));
    root.querySelectorAll('[data-role="client"] button').forEach((b) => b.addEventListener('click', () => { state.client = b.dataset.value; load(); }));
    window.addEventListener('resize', () => state.data && render());
    load();
  }

  function sparkline(s) {
    const w = 96; const h = 24;
    const g = s.growth.length ? s.growth : [0];
    const max = Math.max(1, ...g);
    const n = Math.max(1, g.length - 1);
    const pts = g.map((v, i) => [((i / n) * (w - 4) + 2), (h - 2 - (v / max) * (h - 6))]);
    const pi = g.indexOf(Math.max(...g));
    return `<svg width="${w}" height="${h}" viewBox="0 0 ${w} ${h}" aria-hidden="true"><polyline points="${pts.map(([x, y]) => `${x.toFixed(1)},${y.toFixed(1)}`).join(' ')}" style="fill:none;stroke:var(--colors-ink-muted);stroke-width:1.5;stroke-linejoin:round"/><circle cx="${pts[pi][0].toFixed(1)}" cy="${pts[pi][1].toFixed(1)}" r="2.5" style="fill:var(--colors-series1)"/></svg>`;
  }

  function projects(host, list, onPick) {
    const by = new Map();
    for (const s of list) {
      const p = by.get(s.project) || { project: s.project, sessions: 0, peak: 0 };
      p.sessions += 1; p.peak = Math.max(p.peak, s.peak ?? 0); by.set(s.project, p);
    }
    const rows = [...by.values()].sort((a, b) => b.sessions - a.sessions || b.peak - a.peak).slice(0, 9);
    const max = rows[0]?.sessions || 1;
    host.innerHTML = rows.length ? `<table class="lx-table">${rows.map((p) => `<tr data-project="${esc(p.project)}" title="${esc(p.project)}">
        <td style="padding-left:0"><div class="lx-name" style="max-width:190px">${esc(p.project.split('/').pop() || p.project)}</div></td>
        <td style="width:40%"><span class="lx-peakbar" style="width:100%;display:block"><span style="width:${(p.sessions / max) * 100}%"></span></span></td>
        <td class="lx-num lx-right">${p.sessions}</td>
        <td class="lx-num lx-right lx-muted" title="Largest peak">${tok(p.peak)}</td></tr>`).join('')}</table>`
      : '<div class="lx-empty">No projects in this view</div>';
    host.querySelectorAll('tr[data-project]').forEach((tr) => tr.addEventListener('click', () => onPick(tr.dataset.project)));
  }

  function scatter(host, list, days, open) {
    const W = host.clientWidth || 880;
    const H = 260;
    const m = { l: 52, r: 16, t: 12, b: 28 };
    const lasts = list.map((s) => s.last).filter((t) => t != null);
    const DAYMS = 1440 * MIN;
    const span = Number.isFinite(days) ? days * DAYMS : Math.max(DAYMS, NOW - Math.min(NOW - DAYMS, ...lasts)) * 1.02;
    const x0 = NOW - span;
    const yMax = niceCeil(Math.max(200000, ...list.map((s) => s.peak ?? 0)));
    const x = (t) => m.l + ((t - x0) / span) * (W - m.l - m.r);
    const y = (v) => m.t + (1 - v / yMax) * (H - m.t - m.b);
    const grid = [0, 0.25, 0.5, 0.75, 1].map((f) => f * yMax).map((v) => `<line class="lx-grid-line" x1="${m.l}" x2="${W - m.r}" y1="${y(v)}" y2="${y(v)}"/><text x="${m.l - 8}" y="${y(v) + 4}" text-anchor="end">${tok(v)}</text>`).join('');
    const ticks = [];
    const dayStep = span <= DAYMS ? 0 : Math.max(1, Math.round(span / DAYMS / 7));
    if (dayStep) for (let t = NOW; t >= x0; t -= dayStep * DAYMS) ticks.push(t);
    else for (let t = NOW; t >= x0; t -= 4 * 60 * MIN) ticks.push(t);
    const xl = ticks.map((t) => `<text x="${x(t)}" y="${H - 8}" text-anchor="middle">${dayStep ? (t === NOW ? 'now' : `${MONTHS[new Date(t).getMonth()]} ${new Date(t).getDate()}`) : clock(t)}</text>`).join('');
    const r = list.length > 150 ? 4 : 6;
    const pts = list.filter((s) => s.last != null).map((s) => `<circle class="lx-point" data-id="${esc(s.id)}" cx="${x(s.last).toFixed(1)}" cy="${y(s.peak ?? 0).toFixed(1)}" r="${r}" style="fill:${(CLIENTS[s.client] || CLIENTS.claude).fill}"/>`).join('');
    host.innerHTML = `<svg class="lx-chart" width="${W}" height="${H}" viewBox="0 0 ${W} ${H}" role="img" aria-label="Peak input by session">
      ${grid}<line class="lx-axis-line" x1="${m.l}" x2="${W - m.r}" y1="${y(0)}" y2="${y(0)}"/>
      <line class="lx-threshold" x1="${m.l}" x2="${W - m.r}" y1="${y(THRESHOLD)}" y2="${y(THRESHOLD)}"/>
      ${xl}${pts}
      ${list.length ? '' : `<text x="${W / 2}" y="${H / 2}" text-anchor="middle">No sessions in this view</text>`}
    </svg>`;
    const byId = new Map(list.map((s) => [s.id, s]));
    const page = host.closest('.lx-page');
    host.querySelectorAll('.lx-point').forEach((el) => {
      const s = byId.get(el.dataset.id);
      el.addEventListener('mousemove', (ev) => {
        tooltip(`<b>${esc(s.name)}</b><div class="lx-tt-muted">${CLIENTS[s.client]?.label || s.client} · ${esc(s.model || '—')}</div>${ttRow('peak input', `${tok(s.peak)}${s.peakRequest ? ` · #${s.peakRequest}` : ''}`)}${ttRow('requests', s.requests)}${ttRow('last request', ago(s.last))}<div class="lx-tt-muted" style="margin-top:4px">Click to open</div>`, ev);
        page.querySelector(`tr[data-id="${CSS.escape(s.id)}"]`)?.classList.add('lx-hot');
      });
      el.addEventListener('mouseleave', () => { tooltip(null); page.querySelectorAll('tr.lx-hot').forEach((tr) => tr.classList.remove('lx-hot')); });
      el.addEventListener('click', () => open(s.id));
    });
  }

  // ---------------------------------------------------------------- session page
  function sessionPage(root) {
    applyTheme();
    const id = params.get('id') || '';
    root.innerHTML = `${topbar(`<a href="${link('sessions.html')}">Sessions</a><span>/</span><span class="lx-current" data-role="crumb">${esc(id)}</span>`)}
      <main class="lx-page" data-role="body">${loading('the session')}</main>`;
    const body = root.querySelector('[data-role="body"]');
    let state = null;

    async function load() {
      status(root, 'Reading the journal…');
      try {
        const s = hydrate(await source.session(id));
        NOW = s.now || Date.now();
        const keep = state && s.requests[state.req - 1] ? state.req : s.peak.n;
        state = { s, req: keep, zoom: s.root, view: state?.view || 'tree' };
        status(root, `Journal read · ${clock(NOW)}`);
        document.title = `Lens · ${s.name}`;
        render();
      } catch (error) {
        status(root, 'Load failed', false);
        body.innerHTML = failure(error);
      }
    }
    bindTopbar(root, load);

    function render() {
      const { s } = state;
      const lastComp = s.compactions[s.compactions.length - 1];
      const top = s.tools[0];
      root.querySelector('[data-role="crumb"]').textContent = s.name;
      body.innerHTML = `<div class="lx-header"><div>
          <h1>${esc(s.name)}</h1>
          <div class="lx-meta">${clientBadge(s.client)}
            <span class="lx-mono">${esc(s.model || '—')}</span>
            <span><span class="lx-label">Project</span><span class="lx-mono">${esc(s.project)}</span></span>
            <span><span class="lx-label">ID</span><span class="lx-mono">${esc(s.short)}</span></span>
            <span><span class="lx-label">Created</span>${stamp(s.created)}</span>
            <span><span class="lx-label">Last request</span>${stamp(s.last)} · ${ago(s.last)}</span>
          </div></div>
          <div class="lx-header-end"><button class="lx-btn" type="button" data-action="copy">${ICON.copy}Copy ID</button></div>
        </div>
        <section class="lx-kpis">
          ${kpi('Peak input', `${tok(s.peak.input)}`, `${overFlag(s.peak.input)} request #${s.peak.n}`)}
          ${kpi('Requests', s.requests.length.toLocaleString('en-US'), `${s.turnCount} ${s.turnCount === 1 ? 'prompt' : 'prompts'} recorded`)}
          ${kpi('Compactions', s.compactions.length, lastComp ? `last after #${lastComp.after}` : 'none observed')}
          ${kpi('Input processed', tok(s.sumInput), s.cacheShare != null ? `${pct(s.cacheShare)} cache reads` : 'no cache value')}
          ${kpi('Tool results', s.toolEst ? `~${tok(s.toolEst)}` : '—', top ? `${s.calls} linked · ${esc(top.name)} ${pct(top.value / Math.max(1, s.toolEst))}` : 'no linked results')}
          ${kpi('Active span', duration(s.span), 'first to last journal activity')}
        </section>
        <section class="lx-grid">
          <div class="lx-card lx-span-8"><div class="lx-card-head"><h2>Context growth</h2><span class="lx-sub">Input per request, including cache</span>
            <div class="lx-card-head-end lx-legend"><span><span class="lx-swatch" style="background:var(--colors-series1)"></span>Input</span><span><span class="lx-swatch-line"></span>150k threshold</span><span><span class="lx-swatch-ring"></span>Largest rise</span></div></div>
            <div data-role="growth"></div>
            <div class="lx-footnote">Click a request to inspect it, or use ← and →. Dotted lines mark observed compactions; a rise across a compaction or model change is not comparable.</div></div>
          <div class="lx-card lx-span-4"><div class="lx-card-head"><h2>Context at <span data-role="donut-title"></span></h2></div><div data-role="donut"></div>
            <div class="lx-footnote" data-role="donut-note"></div></div>
          <div class="lx-card lx-span-12"><div class="lx-card-head"><h2>Where the tokens went</h2><span class="lx-sub">What each request added, sized by tokens</span>
            <div class="lx-card-head-end"><div class="lx-legend">${CAT_ORDER.map((c) => `<span>${swatch(c)}${c === 'startup' ? 'Start of segment' : CATS[c].label}</span>`).join('')}</div>
            <div class="lx-seg" data-role="view"><button type="button" data-value="tree">Call tree</button><button type="button" data-value="tools">By tool</button></div></div></div>
            <div class="lx-tree-crumbs" data-role="crumbs"></div>
            <div data-role="tree"></div>
            <div class="lx-footnote" data-role="tree-note"></div></div>
          <div class="lx-card lx-span-7" data-role="detail"></div>
          <div class="lx-card lx-span-5"><div class="lx-card-head"><h2>Largest rises</h2><span class="lx-sub">Comparable requests within a segment</span></div><table class="lx-table" data-role="rises"></table></div>
        </section>`;
      body.querySelector('[data-action="copy"]').addEventListener('click', () => navigator.clipboard?.writeText(s.id));
      body.querySelectorAll('[data-role="view"] button').forEach((b) => b.addEventListener('click', () => { state.view = b.dataset.value; renderTree(); }));
      renderSelection();
    }

    const select = (n) => { state.req = n; renderSelection(); };

    function renderSelection() {
      const { s } = state;
      const q = s.requests[state.req - 1];
      growth(body.querySelector('[data-role="growth"]'), s, state.req, select);
      body.querySelector('[data-role="donut-title"]').textContent = `request #${q.n}`;
      donut(body.querySelector('[data-role="donut"]'), q.comp, { value: tok(q.input), label: `input · #${q.n}` }, {
        labels: { startup: q.baseLabel },
        notes: { startup: q.seg === 0 ? 'Input of the first request: startup context and the first prompt' : `Input of request #${s.requests[q.seg].n}, the first after a compaction` },
      });
      body.querySelector('[data-role="donut-note"]').innerHTML = `Since ${q.seg === 0 ? 'the first request' : `the compaction before #${s.requests[q.seg].n}`}. Assistant output is the reported output of earlier requests; unattributed is the rest of the reported input${q.remainder < 0 ? `. The parts exceed the reported input by ${tok(-q.remainder)}, for example when thinking is not resent` : ''}.`;
      renderTree();
      renderDetail(q);
      renderRises();
    }

    function renderTree() {
      body.querySelectorAll('[data-role="view"] button').forEach((b) => b.setAttribute('aria-pressed', b.dataset.value === state.view));
      const path = [];
      for (let n = state.zoom; n; n = n.parent) path.unshift(n);
      body.querySelector('[data-role="crumbs"]').innerHTML = path.map((n, i) => (i === path.length - 1
        ? `<span class="lx-current">${esc(nodeLabel(n))} <span class="lx-mono lx-muted">${tok(n.value)}</span></span>`
        : `<button type="button" data-depth="${i}">${esc(clip(nodeLabel(n), 40))}</button><span>›</span>`)).join('');
      body.querySelectorAll('[data-role="crumbs"] button').forEach((b) => b.addEventListener('click', () => { state.zoom = path[Number(b.dataset.depth)]; renderTree(); }));
      const host = body.querySelector('[data-role="tree"]');
      const note = body.querySelector('[data-role="tree-note"]');
      if (state.view === 'tree') {
        icicle(host, state, {
          zoom: (node) => { state.zoom = node; if (node.req) state.req = node.req; renderSelection(); },
          select,
        });
        note.textContent = 'Session › turn › request › what it added: linked tool results, the previous output and the unattributed rest. Click a block to zoom in, a breadcrumb or Esc to go back. Compacted context still counts here.';
      } else {
        byTool(host, state.zoom);
        note.textContent = 'Linked tool results inside the current scope, summed by tool. Sizes estimate visible result text.';
      }
    }

    function renderDetail(q) {
      const { s } = state;
      const inTurn = s.requests.filter((r) => r.turn === q.turn);
      const linked = sum(q.calls, (c) => c.value);
      const previous = s.requests[q.n - 2];
      const nc = q.segmentStart ? 'after a compaction' : q.modelChanged ? 'after a model change' : null;
      body.querySelector('[data-role="detail"]').innerHTML = `<div class="lx-card-head"><h2>Request #${q.n}</h2><span class="lx-sub">${q.turn ? `Turn ${q.turn} of ${s.turnCount}` : 'Before the first prompt'} · ${clock(q.at)} · ${esc(q.model || s.model || '—')}</span>
          <div class="lx-card-head-end"><button class="lx-btn" type="button" data-step="-1"${q.n === 1 ? ' disabled' : ''}>←</button><button class="lx-btn" type="button" data-step="1"${q.n === s.requests.length ? ' disabled' : ''}>→</button></div></div>
        <div class="lx-secondary" style="margin-bottom:var(--spacing-3)">“${esc(q.prompt)}” · request ${inTurn.indexOf(q) + 1} of ${inTurn.length} in this turn</div>
        <div class="lx-req-head">
          <div><div class="lx-kpi-label">Input</div><div class="lx-req-figure">${tok(q.input)}</div></div>
          <div><div class="lx-kpi-label">Change</div><div class="lx-req-figure">${nc ? `<span class="lx-muted" title="Not comparable ${nc}">n/c</span>` : signed(q.delta)}</div></div>
          <div><div class="lx-kpi-label">Linked results</div><div class="lx-req-figure">${linked ? `~${tok(linked)}` : '—'}</div></div>
          <div><div class="lx-kpi-label">Previous output</div><div class="lx-req-figure">${previous ? tok(previous.output) : '—'}</div></div>
          <div><div class="lx-kpi-label">Cached</div><div class="lx-req-figure">${tok(q.cached)}</div></div>
        </div>
        <table class="lx-table lx-static"><thead><tr><th>Linked result</th><th class="lx-right">Estimate</th><th>Route</th></tr></thead><tbody>
          ${q.calls.length ? q.calls.map((c) => `<tr><td><span class="lx-share">${swatch(c.cat)}<span class="lx-mono" style="font-size:var(--text-xs);white-space:normal">${esc(c.target)}</span></span></td><td class="lx-num lx-right">${c.known ? `~${tok(c.value)}` : '<span class="lx-muted">—</span>'}</td><td class="lx-num lx-muted">${c.from ? `#${c.from} → #${q.n}` : `— → #${q.n}`}</td></tr>`).join('')
            : '<tr><td colspan="3" class="lx-muted">No tool result is linked to this input.</td></tr>'}
        </tbody></table>
        ${q.issued ? `<div class="lx-footnote" style="font-size:var(--text-sm)"><span class="lx-muted">Calls issued by this request:</span> <span class="lx-mono" style="font-size:var(--text-xs)">${esc(q.issued)}</span></div>` : ''}
        ${q.unattributed != null ? `<div class="lx-gap-note">${swatch('unattr')}<div><b>Unattributed ${signed(q.unattributed)}</b> — the reported rise minus linked estimates. It includes the previous assistant output, the prompt, and sources the journal cannot attribute.</div></div>` : ''}`;
      body.querySelectorAll('[data-step]').forEach((b) => b.addEventListener('click', () => select(q.n + Number(b.dataset.step))));
    }

    function renderRises() {
      const { s } = state;
      const t = body.querySelector('[data-role="rises"]');
      t.innerHTML = `<thead><tr><th>Request</th><th>Prompt</th><th class="lx-right">Change</th><th>Largest result</th></tr></thead><tbody>${s.rises.length ? s.rises.map((q) => {
        const big = [...q.calls].sort((a, b) => b.value - a.value)[0];
        return `<tr data-n="${q.n}"${q.n === state.req ? ' class="lx-hot"' : ''}><td class="lx-num">#${q.n}</td><td><div class="lx-name" style="max-width:200px">${esc(q.prompt)}</div></td><td class="lx-num lx-right">${signed(q.delta)}</td><td>${big && big.value ? `<span class="lx-share">${swatch(big.cat)}${esc(big.tool)} <span class="lx-num lx-muted">~${tok(big.value)}</span></span>` : '<span class="lx-muted">no linked result</span>'}</td></tr>`;
      }).join('') : '<tr><td colspan="4" class="lx-muted">No comparable rise in this session.</td></tr>'}</tbody>`;
      t.querySelectorAll('tr[data-n]').forEach((tr) => tr.addEventListener('click', () => select(Number(tr.dataset.n))));
    }

    document.addEventListener('keydown', (e) => {
      if (!state || e.target.closest?.('input')) return;
      if (e.key === 'Escape' && state.zoom.parent) { state.zoom = state.zoom.parent; renderTree(); }
      if (e.key === 'ArrowRight' && state.req < state.s.requests.length) select(state.req + 1);
      if (e.key === 'ArrowLeft' && state.req > 1) select(state.req - 1);
    });
    window.addEventListener('resize', () => state && renderSelection());
    load();
  }

  const nodeLabel = (n) => (n.kind === 'turn' ? (n.turn ? `Turn ${n.turn} · ${n.name}` : n.name) : n.kind === 'request' ? `Request ${n.name}` : n.detail || n.name);

  function growth(host, s, selected, onSelect) {
    const W = host.clientWidth || 880;
    const H = 280;
    const m = { l: 52, r: 16, t: 24, b: 28 };
    const reqs = s.requests;
    const N = Math.max(2, reqs.length);
    const yMax = niceCeil(Math.max(s.peak.input, s.peak.input > 100000 ? THRESHOLD : 0) * 1.08);
    const x = (i) => m.l + (reqs.length === 1 ? 0 : (i / (N - 1)) * (W - m.l - m.r));
    const y = (v) => m.t + (1 - v / yMax) * (H - m.t - m.b);
    const grid = [0, 0.25, 0.5, 0.75, 1].map((f) => f * yMax).map((v) => `<line class="lx-grid-line" x1="${m.l}" x2="${W - m.r}" y1="${y(v)}" y2="${y(v)}"/><text x="${m.l - 8}" y="${y(v) + 4}" text-anchor="end">${tok(v)}</text>`).join('');
    const line = reqs.map((q, i) => `${i ? 'L' : 'M'}${x(i).toFixed(1)} ${y(q.input).toFixed(1)}`).join(' ');
    const area = `${line} L${x(reqs.length - 1).toFixed(1)} ${y(0)} L${x(0).toFixed(1)} ${y(0)} Z`;
    const every = Math.max(1, Math.ceil(reqs.length / 10));
    const xTicks = [];
    for (let i = 0; i < reqs.length; i += every) xTicks.push(`<text x="${x(i)}" y="${H - 8}" text-anchor="middle">#${reqs[i].n}</text>`);
    const comps = s.compactions.map((c) => { const cx = (x(c.after - 1) + x(c.after)) / 2; return `<line class="lx-compaction" x1="${cx}" x2="${cx}" y1="${m.t - 8}" y2="${y(0)}"/>`; }).join('')
      + (s.compactions.length ? `<text x="${(x(s.compactions[0].after - 1) + x(s.compactions[0].after)) / 2 + 4}" y="${m.t - 10}" class="lx-annot">compacted${s.compactions.length > 1 ? ` ×${s.compactions.length}` : ''}</text>` : '');
    const pi = s.peak.n - 1;
    const peakLabelRight = x(pi) < W * 0.7;
    const rise = s.rise;
    const sel = selected - 1;
    const threshold = yMax >= THRESHOLD ? `<line class="lx-threshold" x1="${m.l}" x2="${W - m.r}" y1="${y(THRESHOLD)}" y2="${y(THRESHOLD)}"/>` : '';
    host.innerHTML = `<svg class="lx-chart" width="${W}" height="${H}" viewBox="0 0 ${W} ${H}" role="img" aria-label="Input per request">
      ${grid}<line class="lx-axis-line" x1="${m.l}" x2="${W - m.r}" y1="${y(0)}" y2="${y(0)}"/>
      ${threshold}${comps}
      <path d="${area}" style="fill:var(--colors-chart-area)"/>
      <path d="${line}" style="fill:none;stroke:var(--colors-series1);stroke-width:2;stroke-linejoin:round"/>
      ${rise ? `<circle cx="${x(rise.n - 1)}" cy="${y(rise.input)}" r="6" style="fill:var(--colors-surface);stroke:var(--colors-ink-secondary);stroke-width:2"/><text x="${x(rise.n - 1)}" y="${y(rise.input) - 12}" text-anchor="${x(rise.n - 1) < m.l + 40 ? 'start' : x(rise.n - 1) > W - m.r - 40 ? 'end' : 'middle'}" class="lx-annot">rise ${signed(rise.delta)}</text>` : ''}
      <circle cx="${x(pi)}" cy="${y(s.peak.input)}" r="5" style="fill:var(--colors-series1);stroke:var(--colors-surface);stroke-width:2"/>
      <text x="${x(pi) + (peakLabelRight ? 10 : -10)}" y="${y(s.peak.input) - 8}" text-anchor="${peakLabelRight ? 'start' : 'end'}" class="lx-annot">peak ${tok(s.peak.input)} · #${s.peak.n}</text>
      <line class="lx-selected-line" x1="${x(sel)}" x2="${x(sel)}" y1="${m.t}" y2="${y(0)}"/>
      <circle cx="${x(sel)}" cy="${y(reqs[sel].input)}" r="5" style="fill:var(--colors-accent);stroke:var(--colors-surface);stroke-width:2"/>
      <line class="lx-crosshair" data-role="cross" x1="0" x2="0" y1="${m.t}" y2="${y(0)}" style="display:none"/>
      ${xTicks.join('')}
      <rect class="lx-hit" x="${m.l}" y="${m.t}" width="${W - m.l - m.r}" height="${y(0) - m.t}"/>
    </svg>`;
    const svg = host.querySelector('svg');
    const cross = svg.querySelector('[data-role="cross"]');
    const at = (ev) => {
      const box = svg.getBoundingClientRect();
      const px = ((ev.clientX - box.left) / box.width) * W;
      return Math.max(0, Math.min(reqs.length - 1, Math.round(((px - m.l) / (W - m.l - m.r)) * (N - 1))));
    };
    const hit = svg.querySelector('.lx-hit');
    hit.addEventListener('mousemove', (ev) => {
      const i = at(ev);
      const q = reqs[i];
      cross.setAttribute('x1', x(i)); cross.setAttribute('x2', x(i)); cross.style.display = '';
      const linked = sum(q.calls, (c) => c.value);
      tooltip(`<b>Request #${q.n}</b><div class="lx-tt-muted">${esc(clip(q.prompt, 48))}</div>${ttRow('input', tok(q.input))}${ttRow('change', q.segmentStart ? 'after compaction' : signed(q.delta))}${ttRow('linked results', linked ? `~${tok(linked)} · ${q.calls.length}` : '—')}${ttRow('time', clock(q.at))}`, ev);
    });
    hit.addEventListener('mouseleave', () => { cross.style.display = 'none'; tooltip(null); });
    hit.addEventListener('click', (ev) => onSelect(reqs[at(ev)].n));
  }

  function icicle(host, state, on) {
    const W = host.clientWidth || 1360;
    const rowH = 32;
    const cells = [];
    const lay = (node, x0, x1, depth) => {
      if (x1 - x0 < 0.6) return;
      cells.push({ node, x0, x1, depth });
      if (!node.children) return;
      let x = x0;
      const k = (x1 - x0) / node.value;
      for (const c of node.children) { const w = c.value * k; lay(c, x, x + w, depth + 1); x += w; }
    };
    lay(state.zoom, 0, W, 0);
    const depth = Math.max(...cells.map((c) => c.depth)) + 1;
    const H = depth * rowH;
    const hid = 'hatch-tree';
    const fill = (n) => (n.cat ? catFill(n.cat, hid) : n.kind === 'request' ? 'var(--colors-structure2)' : 'var(--colors-structure1)');
    const html = cells.map((c, i) => {
      const n = c.node;
      const w = c.x1 - c.x0;
      const chars = Math.floor((w - 12) / 6.4);
      const est = n.estimated ? '~' : '';
      const text = chars >= 4 ? clip(`${nodeLabel(n)}  ${est}${tok(n.value)}`, chars) : '';
      const onSeries = n.cat && n.cat !== 'unattr';
      const cls = n.req && n.req === state.req && n.kind !== 'turn' ? 'lx-node-selected' : '';
      return `<g data-i="${i}" class="${cls}"><rect x="${c.x0.toFixed(1)}" y="${c.depth * rowH}" width="${w.toFixed(1)}" height="${rowH - 2}" rx="3" style="fill:${fill(n)}"/>${text ? `<text x="${(c.x0 + 6).toFixed(1)}" y="${c.depth * rowH + 19}" class="${onSeries ? 'lx-on-series' : 'lx-on-structure'}">${esc(text)}</text>` : ''}</g>`;
    });
    host.innerHTML = `<svg class="lx-icicle" width="${W}" height="${H}" viewBox="0 0 ${W} ${H}" role="img" aria-label="Call tree">${hatchDefs(hid)}${html.join('')}</svg>`;
    let top = state.zoom;
    while (top.parent) top = top.parent;
    host.querySelectorAll('g[data-i]').forEach((g) => {
      const { node: n } = cells[Number(g.dataset.i)];
      g.addEventListener('mousemove', (ev) => {
        const est = n.estimated ? '~' : '';
        tooltip(`<b>${esc(nodeLabel(n))}</b>${n.cat ? `<div class="lx-tt-muted">${n.cat === 'startup' ? 'Start of segment' : CATS[n.cat].label}</div>` : ''}${ttRow('tokens', est + tok(n.value))}${n.parent ? ttRow('of parent', pct(n.value / n.parent.value)) : ''}${ttRow('of scope', pct(n.value / state.zoom.value))}${ttRow('of session', pct(n.value / top.value))}${n.req ? ttRow('request', `#${n.req}`) : ''}${n.children ? '<div class="lx-tt-muted" style="margin-top:4px">Click to zoom</div>' : ''}`, ev);
      });
      g.addEventListener('mouseleave', () => tooltip(null));
      g.addEventListener('click', () => { tooltip(null); if (n.children && n !== state.zoom) on.zoom(n); else if (n.req) on.select(n.req); });
    });
  }

  function byTool(host, scope) {
    const sums = new Map();
    const walk = (n) => {
      if (n.children) { n.children.forEach(walk); return; }
      if (n.cat !== 'tools' && n.cat !== 'attach') return;
      const t = sums.get(n.name) || { name: n.name, cat: n.cat, value: 0, calls: 0 };
      t.value += n.value; t.calls += 1; sums.set(n.name, t);
    };
    walk(scope);
    const rows = [...sums.values()].sort((a, b) => b.value - a.value);
    const max = rows[0]?.value || 1;
    const total = sum(rows, (r) => r.value);
    host.innerHTML = rows.length ? `<div class="lx-tools">${rows.map((r) => `<div class="lx-tool-row">
        <span class="lx-share">${swatch(r.cat)}<b style="font-weight:var(--weight-medium)">${esc(r.name)}</b><span class="lx-muted">${r.calls} ${r.calls === 1 ? 'result' : 'results'}</span></span>
        <span class="lx-bar"><span style="width:${(r.value / max) * 100}%;background:${CATS[r.cat].fill}"></span></span>
        <span class="lx-num lx-right">~${tok(r.value)}</span><span class="lx-num lx-right lx-muted">${pct(r.value / total)}</span></div>`).join('')}</div>`
      : '<div class="lx-empty">No tool results in this scope</div>';
  }

  // ---------------------------------------------------------------- session page v2
  // Iterations, a stepped input chart, a /context-style panel and the
  // iteration tree. Board-only until the API serves the version 2 payload.
  const CTX = {
    startup: { label: 'Startup', fill: 'var(--colors-series1)', note: 'System prompt, tools, MCP, memory files and skills' },
    result: { label: 'Tool results', fill: 'var(--colors-series2)', note: 'Estimated visible text of tool results' },
    prompt: { label: 'User prompts', fill: 'var(--colors-series3)', note: 'Estimated text of user messages' },
    attachment: { label: 'Attachments', fill: 'var(--colors-series4)', note: 'Images and documents; size unavailable' },
    call: { label: 'Tool calls', fill: 'var(--colors-series5)', note: 'Estimated call arguments' },
    thinking: { label: 'Thinking', fill: 'var(--colors-series6)', note: 'Sized only where the journal keeps the text' },
    assistant: { label: 'Assistant text', fill: 'var(--colors-series7)', note: 'Estimated visible assistant text' },
    unattr: { label: 'Unattributed', fill: 'hatch', note: 'Reported input not covered by the estimates: hidden context, summaries, unsized blocks and estimation error' },
    free: { label: 'Free space', fill: 'free', note: 'Window minus reported input; reserves are not split out' },
  };
  const CTX_ORDER = ['startup', 'result', 'prompt', 'attachment', 'call', 'thinking', 'assistant'];
  const ctxSwatch = (cat) => (CTX[cat].fill === 'hatch' ? swatch('unattr')
    : CTX[cat].fill === 'free' ? '<span class="lx-swatch lx-cell-free"></span>'
      : `<span class="lx-swatch" style="background:${CTX[cat].fill}"></span>`);

  function hydrateV2(d) {
    const turnPrompt = (t) => (t > 0 && d.turns[t - 1] ? d.turns[t - 1].prompt : 'Before the first recorded prompt');
    const startupTotal = sum(d.startup.groups, (g) => sum(g.items, (x) => x.tokens));
    const byRequest = new Map();
    for (const m of d.messages) {
      if (!byRequest.has(m.n)) byRequest.set(m.n, []);
      byRequest.get(m.n).push(m);
    }
    let sums = null;
    let seg = 1;
    const reqs = d.requests.map((q) => {
      if (!sums || q.segmentStart) { sums = Object.fromEntries(CTX_ORDER.map((c) => [c, 0])); sums.unsized = 0; sums.opaque = 0; seg = q.n; }
      for (const m of byRequest.get(q.n) || []) {
        if (m.kind === 'summary') sums.opaque += 1;
        else if (m.tokens == null) sums.unsized += 1;
        else sums[m.kind] += m.tokens;
      }
      const comp = { ...sums, startup: startupTotal };
      const known = sum(CTX_ORDER, (c) => comp[c]);
      const window = q.window ?? d.capacity?.tokens ?? null;
      return {
        ...q, prompt: turnPrompt(q.turn), seg, comp, remainder: q.input - known, window,
        windowSource: q.window ? 'journal' : d.capacity?.source || null,
      };
    });
    const peak = reqs.reduce((a, b) => (b.input > a.input ? b : a));
    const iterations = [];
    for (const q of reqs) {
      let it = iterations[iterations.length - 1];
      if (!it || it.turn !== q.turn) { it = { turn: q.turn, prompt: q.prompt, requests: [] }; iterations.push(it); }
      it.requests.push(q);
    }
    for (const it of iterations) {
      it.first = it.requests[0];
      it.last = it.requests[it.requests.length - 1];
      it.peak = Math.max(...it.requests.map((q) => q.input));
      const before = reqs[it.first.n - 2];
      it.growth = it.requests.some((q) => q.segmentStart) || !before ? null : it.last.input - before.input;
    }
    return { ...d, requests: reqs, peak, iterations, startupTotal, byRequest };
  }

  function sessionPageV2(root) {
    applyTheme();
    const id = params.get('id') || '';
    root.innerHTML = `${topbar(`<a href="${link('sessions.html')}">Sessions</a><span>/</span><span class="lx-current" data-role="crumb">${esc(id)}</span>`)}
      <main class="lx-page" data-role="body">${loading('the session')}</main>`;
    const body = root.querySelector('[data-role="body"]');
    let state = null;

    async function load() {
      status(root, 'Reading the journal…');
      try {
        const raw = window.LensFixture?.sessionV2 ? window.LensFixture.sessionV2(id) : await fetchJson(`/api/session?${new URLSearchParams({ id, version: 2 })}`);
        const s = hydrateV2(raw);
        NOW = s.now || Date.now();
        const req = state && s.requests[state.req - 1] ? state.req : s.peak.n;
        const it = s.requests[req - 1].turn;
        state = { s, req, mode: state?.mode || 'input', open: new Set([it]), openReq: new Set([req]), expanded: new Set(['result']) };
        status(root, `Journal read · ${clock(NOW)}`);
        document.title = `Lens · ${s.name}`;
        render();
      } catch (error) {
        status(root, 'Load failed', false);
        body.innerHTML = failure(error);
      }
    }
    bindTopbar(root, load);

    function render() {
      const { s } = state;
      root.querySelector('[data-role="crumb"]').textContent = s.name;
      const cap = s.capacity?.tokens;
      const stackable = s.membership === 'snapshot';
      body.innerHTML = `<div class="lx-header"><div>
          <h1>${esc(s.name)}</h1>
          <div class="lx-meta">${clientBadge(s.client)}
            <span class="lx-badge">${s.recorded ? 'Recorded' : 'Journal only'}</span>
            <span class="lx-mono">${esc(s.model || '—')}</span>
            <span><span class="lx-label">Project</span><span class="lx-mono">${esc(s.project)}</span></span>
            <span><span class="lx-label">ID</span><span class="lx-mono">${esc(s.short)}</span></span>
            <span><span class="lx-label">Created</span>${stamp(s.created)}</span>
          </div></div>
          <div class="lx-header-end"><button class="lx-btn" type="button" data-action="copy">${ICON.copy}Copy ID</button></div>
        </div>
        <section class="lx-kpis" style="grid-template-columns:repeat(5,1fr)">
          ${kpi('Peak input', tok(s.peak.input), `request #${s.peak.n}${s.peak.window ? ` · ${pct(s.peak.input / s.peak.window)} of window` : ''}`)}
          ${kpi('Iterations', s.iterations.length, `${s.requests.length} requests`)}
          ${kpi('Compactions', s.compactions.length, s.compactions.length ? `after #${s.compactions.join(', #')}` : 'none observed')}
          ${kpi('Window', cap ? tok(cap) : '—', cap ? (s.capacity.source === 'journal' ? 'recorded in the journal' : 'reference from a startup baseline') : 'not recorded')}
          ${kpi('Journal span', duration(s.span), s.recorded ? 'timing recorded by Lens' : 'first to last activity')}
        </section>
        <div class="lx-card"><div class="lx-card-head"><h2>Context by request</h2><span class="lx-sub">Shaded bands are iterations: one user message and everything until the next</span>
          <div class="lx-card-head-end"><div class="lx-legend" data-role="chart-legend"></div>
          <div class="lx-seg" data-role="mode"><button type="button" data-value="input">Input</button><button type="button" data-value="stack"${stackable ? '' : ' disabled title="Codex does not record which items a request contained"'}>Composition</button></div></div></div>
          <div data-role="chart"></div></div>
        <section class="lx-grid">
          <div class="lx-card lx-span-7"><div class="lx-card-head"><h2>Iterations</h2><span class="lx-sub">Requests in order, with the tools each one called</span>
            <div class="lx-card-head-end"><button class="lx-btn" type="button" data-action="expand">Expand all</button><button class="lx-btn" type="button" data-action="collapse">Collapse</button></div></div>
            <div class="lx-tree" data-role="tree"></div></div>
          <div class="lx-card lx-span-5" data-role="panel"></div>
        </section>`;
      body.querySelector('[data-action="copy"]').addEventListener('click', () => navigator.clipboard?.writeText(s.id));
      body.querySelectorAll('[data-role="mode"] button').forEach((b) => b.addEventListener('click', () => { if (b.disabled) return; state.mode = b.dataset.value; renderChart(); }));
      body.querySelector('[data-action="expand"]').addEventListener('click', () => { s.iterations.forEach((it) => state.open.add(it.turn)); renderTree(); });
      body.querySelector('[data-action="collapse"]').addEventListener('click', () => { state.open.clear(); state.openReq.clear(); renderTree(); });
      renderAll();
    }

    const select = (n, reveal = true) => {
      state.req = n;
      const it = state.s.requests[n - 1].turn;
      state.open.add(it);
      state.openReq.add(n);
      renderAll(reveal);
    };

    function renderAll(reveal = false) {
      renderChart();
      renderPanel();
      renderTree();
      if (reveal) body.querySelector(`[data-req="${state.req}"]`)?.scrollIntoView({ block: 'nearest' });
    }

    function renderChart() {
      const { s } = state;
      body.querySelectorAll('[data-role="mode"] button').forEach((b) => b.setAttribute('aria-pressed', b.dataset.value === state.mode));
      const stack = state.mode === 'stack';
      body.querySelector('[data-role="chart-legend"]').innerHTML = stack
        ? [...CTX_ORDER, 'unattr'].map((c) => `<span>${ctxSwatch(c)}${CTX[c].label}</span>`).join('')
        : `<span><span class="lx-swatch" style="background:var(--colors-series1)"></span>Reported input</span>${s.capacity ? `<span><span class="lx-swatch-line" style="border-color:var(--colors-ink-muted)"></span>Window</span>` : ''}`;
      stepChart(body.querySelector('[data-role="chart"]'), s, state.req, stack, select);
    }

    function renderPanel() {
      const { s } = state;
      const q = s.requests[state.req - 1];
      const window = q.window;
      const denominator = window || q.input;
      const parts = [...CTX_ORDER.map((c) => ({ cat: c, value: q.comp[c] })), { cat: 'unattr', value: Math.max(0, q.remainder) }];
      if (window) parts.push({ cat: 'free', value: Math.max(0, window - q.input) });
      const cells = allocate(parts, denominator, 100);
      const items = (cat) => {
        if (cat === 'startup') return s.startup.groups.map((g) => ({ label: g.group, value: sum(g.items, (x) => x.tokens), children: g.items.map((x) => ({ label: x.name, value: x.tokens })) }));
        const list = [];
        for (let n = q.seg; n <= q.n; n++) for (const m of s.byRequest.get(n) || []) if (m.kind === cat) list.push(m);
        if (cat === 'result' || cat === 'call') {
          const byTool = new Map();
          for (const m of list) {
            const t = byTool.get(m.tool) || { label: m.tool, value: 0, children: new Map() };
            t.value += m.tokens || 0;
            const c = t.children.get(m.label) || { label: m.label, value: 0, count: 0 };
            c.value += m.tokens || 0; c.count += 1; t.children.set(m.label, c);
            byTool.set(m.tool, t);
          }
          return [...byTool.values()].sort((a, b) => b.value - a.value).slice(0, 6).map((t) => ({ ...t, children: [...t.children.values()].sort((a, b) => b.value - a.value).slice(0, 4).map((c) => ({ ...c, label: c.count > 1 ? `${c.label} ×${c.count}` : c.label })) }));
        }
        if (cat === 'prompt') return list.map((m) => ({ label: m.label, value: m.tokens }));
        return [];
      };
      const unsizedThinking = (() => { let n = 0; let total = 0; for (let i = q.seg; i <= q.n; i++) for (const m of s.byRequest.get(i) || []) if (m.kind === 'thinking') { total += 1; if (m.tokens == null) n += 1; } return { n, total }; })();
      const attachments = (() => { let n = 0; for (let i = q.seg; i <= q.n; i++) for (const m of s.byRequest.get(i) || []) if (m.kind === 'attachment') n += 1; return n; })();
      const messagesKnown = sum(['result', 'prompt', 'call', 'thinking', 'assistant'], (c) => q.comp[c]);
      const topTool = items('result')[0];
      const rows = parts.filter((p) => p.value > 0 || (p.cat === 'attachment' && attachments) || (p.cat === 'thinking' && unsizedThinking.total)).map((p) => {
        const sub = state.expanded.has(p.cat) ? items(p.cat) : [];
        const expandable = ['startup', 'result', 'call', 'prompt'].includes(p.cat);
        const est = ['result', 'prompt', 'call', 'thinking', 'assistant'].includes(p.cat) ? '~' : '';
        const extra = p.cat === 'thinking' && unsizedThinking.n ? ` <span class="lx-muted">${unsizedThinking.n} of ${unsizedThinking.total} blocks unsized</span>`
          : p.cat === 'attachment' ? ` <span class="lx-muted">${attachments} · size unavailable</span>` : '';
        return `<div class="lx-ctx-row${expandable ? ' lx-expandable' : ''}" data-cat="${p.cat}" title="${esc(CTX[p.cat].note)}">
            <span class="lx-caret">${expandable ? (state.expanded.has(p.cat) ? '▾' : '▸') : ''}</span>
            <span class="lx-cat">${ctxSwatch(p.cat)}${CTX[p.cat].label}${extra}</span>
            <span class="lx-num lx-right">${p.value ? est + tok(p.value) : '—'}</span>
            <span class="lx-num lx-right lx-muted">${p.value ? pct(p.value / denominator) : ''}</span></div>
          ${sub.map((x) => `<div class="lx-ctx-row lx-ctx-sub"><span></span><span class="lx-ellipsis">${esc(x.label)}</span><span class="lx-num lx-right">${est}${tok(x.value)}</span><span></span></div>
            ${(x.children || []).map((c) => `<div class="lx-ctx-row lx-ctx-sub2"><span></span><span class="lx-ellipsis lx-mono">${esc(c.label)}</span><span class="lx-num lx-right lx-muted">${est}${tok(c.value)}</span><span></span></div>`).join('')}`).join('')}`;
      }).join('');
      body.querySelector('[data-role="panel"]').innerHTML = `<div class="lx-card-head"><h2>Context at request #${q.n}</h2><span class="lx-sub">${esc(q.model || s.model || '')}</span></div>
        <div class="lx-ctx-top">
          <div class="lx-cells" role="img" aria-label="Context window fill">${cells.map((c) => `<span class="lx-cell${c === 'free' ? ' lx-cell-free' : c === 'unattr' ? ' lx-cell-hatch' : ''}"${c !== 'free' && c !== 'unattr' ? ` style="background:${CTX[c].fill}"` : ''} title="${CTX[c].label}"></span>`).join('')}</div>
          <div class="lx-ctx-summary"><div class="lx-req-figure">${tok(q.input)}${window ? `<span class="lx-muted"> / ${tok(window)}</span>` : ''}</div>
            <div class="lx-secondary">${window ? `${pct(q.input / window)} of the window${q.windowSource === 'baseline' ? ' (reference)' : ''}` : 'Share of reported input; window not recorded'}</div>
            <div class="lx-muted" style="margin-top:var(--spacing-2)">${q.seg === 1 ? 'Since the session start' : `Since the compaction before #${q.seg}`}${s.membership === 'snapshot' ? '' : ' · Codex membership estimated from journal order'}</div></div>
        </div>
        <div class="lx-ctx-list">${rows}</div>
        ${q.remainder < 0 ? `<div class="lx-gap-note">The estimates exceed the reported input by ${tok(-q.remainder)}.</div>` : ''}
        ${topTool && messagesKnown ? `<div class="lx-gap-note">${ICON.warn}<div><b>${esc(topTool.label)} results are ~${pct(topTool.value / messagesKnown)} of estimated message tokens</b> (~${tok(topTool.value)} of ~${tok(messagesKnown)}${unsizedThinking.n ? `; ${unsizedThinking.n} thinking blocks unsized` : ''}). Open the largest results below the list or in the tree.</div></div>` : ''}`;
      body.querySelectorAll('[data-role="panel"] .lx-expandable').forEach((row) => row.addEventListener('click', () => {
        const c = row.dataset.cat;
        if (state.expanded.has(c)) state.expanded.delete(c); else state.expanded.add(c);
        renderPanel();
      }));
    }

    function renderTree() {
      const { s } = state;
      const comp = new Set(s.compactions);
      const html = s.iterations.map((it) => {
        const open = state.open.has(it.turn);
        const hasSel = it.requests.some((q) => q.n === state.req);
        const head = `<div class="lx-it${hasSel ? ' lx-it-sel' : ''}" data-turn="${it.turn}">
            <span class="lx-caret">${open ? '▾' : '▸'}</span>
            <span class="lx-it-title"><b>${it.turn ? `Iteration ${it.turn}` : 'Before the first prompt'}</b> <span class="lx-ellipsis">“${esc(it.prompt)}”</span></span>
            <span class="lx-num lx-muted">#${it.first.n}${it.last.n !== it.first.n ? `–#${it.last.n}` : ''}</span>
            <span class="lx-num lx-muted">${it.requests.length} req</span>
            <span class="lx-num">${tok(it.peak)}</span>
            <span class="lx-num lx-right">${it.growth == null ? '<span class="lx-muted">n/c</span>' : signed(it.growth)}</span></div>`;
        if (!open) return head;
        const rows = it.requests.map((q) => {
          const ropen = state.openReq.has(q.n);
          const cut = q.segmentStart ? `<div class="lx-cut"><span>compacted · ${tok(s.requests[q.n - 2].input)} → ${tok(q.input)}</span></div>` : '';
          const calls = ropen ? (q.issued.length ? q.issued.map((c, i) => `<div class="lx-call"><span class="lx-num lx-muted">${i + 1}</span>
              <span class="lx-cat">${ctxSwatch(c.attach ? 'attachment' : 'result')}<span class="lx-mono lx-ellipsis">${esc(c.description)}</span></span>
              <span class="lx-num lx-right">${c.value == null ? '<span class="lx-muted">—</span>' : `~${tok(c.value)}`}</span>
              <span class="lx-num lx-muted">${c.to ? `→ #${c.to}` : c.state === 'unlinked' ? 'no link' : 'no result'}</span></div>`).join('')
            : '<div class="lx-call lx-muted"><span></span><span>No tool calls: the request answered with text</span></div>') : '';
          return `${cut}<div class="lx-rq${q.n === state.req ? ' lx-rq-sel' : ''}" data-req="${q.n}">
              <span class="lx-caret">${q.issued.length ? (ropen ? '▾' : '▸') : ''}</span>
              <span class="lx-num">#${q.n}</span><span class="lx-num lx-muted">${clock(q.at)}</span>
              <span class="lx-num">${tok(q.input)}</span>
              <span class="lx-num lx-muted">${q.segmentStart ? 'reset' : signed(q.delta)}</span>
              <span class="lx-muted lx-ellipsis">${q.issued.length ? q.issued.map((c) => esc(c.tool)).join(' · ') : 'text'}</span>
              <span class="lx-num lx-muted lx-right">out ${tok(q.output)}</span></div>${calls}`;
        }).join('');
        const after = comp.has(it.last.n) ? '' : '';
        return head + `<div class="lx-it-body">${rows}${after}</div>`;
      }).join('');
      const tree = body.querySelector('[data-role="tree"]');
      tree.innerHTML = html;
      tree.querySelectorAll('.lx-it').forEach((el) => el.addEventListener('click', () => {
        const t = Number(el.dataset.turn);
        if (state.open.has(t)) state.open.delete(t); else state.open.add(t);
        renderTree();
      }));
      tree.querySelectorAll('.lx-rq').forEach((el) => el.addEventListener('click', () => {
        const n = Number(el.dataset.req);
        if (state.req === n && state.openReq.has(n)) { state.openReq.delete(n); renderTree(); return; }
        select(n, false);
      }));
    }

    document.addEventListener('keydown', (e) => {
      if (!state || e.target.closest?.('input')) return;
      if (e.key === 'ArrowRight' && state.req < state.s.requests.length) select(state.req + 1);
      if (e.key === 'ArrowLeft' && state.req > 1) select(state.req - 1);
    });
    window.addEventListener('resize', () => state && renderChart());
    load();
  }

  // Largest-remainder allocation of `slots` cells to parts of `total`.
  function allocate(parts, total, slots) {
    const raw = parts.map((p) => ({ cat: p.cat, exact: total > 0 ? (p.value / total) * slots : 0 }));
    const cells = raw.map((r) => ({ cat: r.cat, n: Math.floor(r.exact), rest: r.exact - Math.floor(r.exact) }));
    let left = Math.min(slots, Math.round(raw.reduce((t, r) => t + r.exact, 0))) - cells.reduce((t, c) => t + c.n, 0);
    for (const c of [...cells].sort((a, b) => b.rest - a.rest)) { if (left <= 0) break; c.n += 1; left -= 1; }
    const out = cells.flatMap((c) => Array(c.n).fill(c.cat));
    while (out.length < slots) out.push('free');
    return out.slice(0, slots);
  }

  function stepChart(host, s, selected, stack, onSelect) {
    const W = host.clientWidth || 1360;
    const H = 320;
    const m = { l: 56, r: 16, t: 30, b: 30 };
    const reqs = s.requests;
    const N = Math.max(2, reqs.length);
    const ceiling = Math.max(...reqs.map((q) => q.window || 0));
    const yMax = niceCeil(Math.max(s.peak.input * 1.08, ceiling && ceiling < s.peak.input * 3 ? ceiling * 1.02 : 0));
    const band = (W - m.l - m.r) / N;
    const x = (i) => m.l + band * (i + 0.5);
    const y = (v) => m.t + (1 - v / yMax) * (H - m.t - m.b);
    const grid = [0, 0.25, 0.5, 0.75, 1].map((f) => f * yMax).map((v) => `<line class="lx-grid-line" x1="${m.l}" x2="${W - m.r}" y1="${y(v)}" y2="${y(v)}"/><text x="${m.l - 8}" y="${y(v) + 4}" text-anchor="end">${tok(v)}</text>`).join('');
    const bands = s.iterations.map((it, k) => {
      const x0 = m.l + band * (it.first.n - 1);
      const x1 = m.l + band * it.last.n;
      const label = x1 - x0 > 22 ? `<text x="${(x0 + x1) / 2}" y="${m.t - 10}" text-anchor="middle" class="lx-annot">${it.turn || '·'}</text>` : '';
      return `<rect class="lx-band${k % 2 ? ' lx-band-odd' : ''}" data-turn="${it.turn}" x="${x0}" y="${m.t}" width="${x1 - x0}" height="${y(0) - m.t}"/>${label}<line class="lx-step" x1="${x0}" x2="${x0}" y1="${y(0)}" y2="${y(0) + 6}"/>`;
    }).join('');
    // Segments break at compactions.
    const segments = [];
    for (const q of reqs) { if (!segments.length || q.segmentStart) segments.push([]); segments[segments.length - 1].push(q); }
    const stepPath = (seg, value) => seg.map((q, i) => {
      const xa = m.l + band * (q.n - 1);
      const xb = m.l + band * q.n;
      return `${i ? 'L' : 'M'}${xa.toFixed(1)} ${y(value(q)).toFixed(1)} L${xb.toFixed(1)} ${y(value(q)).toFixed(1)}`;
    }).join(' ');
    let marks = '';
    if (stack) {
      const hid = 'hatch-step';
      for (const seg of segments) {
        let lower = () => 0;
        const layers = [...CTX_ORDER, 'unattr'];
        for (const cat of layers) {
          const v = cat === 'unattr' ? (q) => Math.max(0, q.remainder) : (q) => q.comp[cat];
          const lo = lower;
          const hi = (q) => lo(q) + v(q);
          const top = stepPath(seg, hi);
          const bottom = [...seg].reverse().map((q) => `L${(m.l + band * q.n).toFixed(1)} ${y(lo(q)).toFixed(1)} L${(m.l + band * (q.n - 1)).toFixed(1)} ${y(lo(q)).toFixed(1)}`).join(' ');
          marks += `<path d="${top} ${bottom} Z" style="fill:${cat === 'unattr' ? `url(#${hid})` : CTX[cat].fill}"/>`;
          lower = hi;
        }
      }
      marks = hatchDefs(hid) + marks;
    } else {
      for (const seg of segments) {
        const top = stepPath(seg, (q) => q.input);
        const first = seg[0];
        const lastQ = seg[seg.length - 1];
        marks += `<path d="${top} L${(m.l + band * lastQ.n).toFixed(1)} ${y(0)} L${(m.l + band * (first.n - 1)).toFixed(1)} ${y(0)} Z" style="fill:var(--colors-chart-area)"/><path d="${top}" style="fill:none;stroke:var(--colors-series1);stroke-width:2"/>`;
      }
    }
    const windows = segments.map((seg) => (seg.some((q) => q.window) ? `<path d="${stepPath(seg.filter((q) => q.window), (q) => q.window)}" style="fill:none;stroke:var(--colors-ink-muted);stroke-width:1.5;stroke-dasharray:6 4"/>` : '')).join('')
      + (!ceiling && s.capacity?.tokens && s.capacity.tokens <= yMax ? `<line x1="${m.l}" x2="${W - m.r}" y1="${y(s.capacity.tokens)}" y2="${y(s.capacity.tokens)}" style="stroke:var(--colors-ink-muted);stroke-width:1.5;stroke-dasharray:6 4"/><text x="${W - m.r}" y="${y(s.capacity.tokens) - 6}" text-anchor="end" class="lx-annot">reference window ${tok(s.capacity.tokens)}</text>` : '')
      + (ceiling ? `<text x="${W - m.r}" y="${y(ceiling) - 6}" text-anchor="end" class="lx-annot">window ${tok(ceiling)}</text>` : '');
    const cuts = s.compactions.map((after) => {
      const cx = m.l + band * after;
      return `<line class="lx-cut-line" x1="${cx}" x2="${cx}" y1="${m.t - 4}" y2="${y(0)}"/><text class="lx-cut-label" transform="translate(${cx - 6} ${m.t + 8}) rotate(-90)" text-anchor="end">compacted</text>`;
    }).join('');
    const every = Math.max(1, Math.ceil(reqs.length / 12));
    const xTicks = reqs.filter((_, i) => i % every === 0).map((q) => `<text x="${x(q.n - 1)}" y="${H - 8}" text-anchor="middle">#${q.n}</text>`).join('');
    const sel = reqs[selected - 1];
    host.innerHTML = `<svg class="lx-chart" width="${W}" height="${H}" viewBox="0 0 ${W} ${H}" role="img" aria-label="Context by request">
      ${bands}${grid}${marks}${windows}${cuts}
      <rect x="${m.l + band * (sel.n - 1)}" y="${m.t}" width="${Math.max(2, band)}" height="${y(0) - m.t}" style="fill:none;stroke:var(--colors-accent);stroke-width:2"/>
      <line class="lx-axis-line" x1="${m.l}" x2="${W - m.r}" y1="${y(0)}" y2="${y(0)}"/>${xTicks}
      <line class="lx-crosshair" data-role="cross" x1="0" x2="0" y1="${m.t}" y2="${y(0)}" style="display:none"/>
      <rect class="lx-hit" x="${m.l}" y="${m.t}" width="${W - m.l - m.r}" height="${y(0) - m.t}"/>
    </svg>`;
    const svg = host.querySelector('svg');
    const cross = svg.querySelector('[data-role="cross"]');
    const at = (ev) => {
      const box = svg.getBoundingClientRect();
      const px = ((ev.clientX - box.left) / box.width) * W;
      return Math.max(0, Math.min(reqs.length - 1, Math.floor((px - m.l) / band)));
    };
    const hit = svg.querySelector('.lx-hit');
    hit.addEventListener('mousemove', (ev) => {
      const q = reqs[at(ev)];
      cross.setAttribute('x1', x(q.n - 1)); cross.setAttribute('x2', x(q.n - 1)); cross.style.display = '';
      tooltip(`<b>Request #${q.n}</b> · iteration ${q.turn || '—'}<div class="lx-tt-muted">${esc(clip(q.prompt, 52))}</div>${ttRow('input', tok(q.input))}${q.window ? ttRow('window', `${pct(q.input / q.window)} of ${tok(q.window)}`) : ''}${ttRow('change', q.segmentStart ? 'after compaction' : signed(q.delta))}${ttRow('tool calls', q.issued.length ? q.issued.map((c) => c.tool).join(', ') : 'none')}${ttRow('time', clock(q.at))}`, ev);
    });
    hit.addEventListener('mouseleave', () => { cross.style.display = 'none'; tooltip(null); });
    hit.addEventListener('click', (ev) => onSelect(reqs[at(ev)].n));
  }

  window.Lens = { sessions: sessionsPage, session: sessionPage, sessionV2: sessionPageV2 };
})();
