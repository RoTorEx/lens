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
    ? { sessions: async (q) => window.LensFixture.sessions(q), session: async (id) => window.LensFixture.session(id), context: async (id, n) => window.LensFixture.context(id, n) }
    : {
      sessions: (q) => fetchJson(`/api/sessions?${new URLSearchParams({ period: q.period, client: q.client })}`),
      session: (id) => fetchJson(`/api/session?${new URLSearchParams({ id })}`),
      context: (id, n, revision, request) => fetchJson(`/api/context?${new URLSearchParams({ id, n, revision, request })}`),
    };

  const sum = (list, f) => list.reduce((t, x) => t + f(x), 0);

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
    let loadId = 0;

    async function load() {
      const id = ++loadId;
      root.querySelectorAll('[data-role="period"] button').forEach((b) => b.setAttribute('aria-pressed', b.dataset.value === state.period));
      root.querySelectorAll('[data-role="client"] button').forEach((b) => b.setAttribute('aria-pressed', b.dataset.value === state.client));
      status(root, 'Reading journals…');
      if (!state.data) body.innerHTML = loading('sessions');
      try {
        const data = await source.sessions({ period: state.period, client: state.client, state: params.get('state') });
        if (id !== loadId) return;
        state.data = data;
        NOW = state.data.now || Date.now();
        status(root, data.unreadable ? `Partial index · ${clock(NOW)}` : `Index current · ${clock(NOW)}`, !data.unreadable);
        state.shown = PAGE;
        render();
      } catch (error) {
        if (id !== loadId) return;
        status(root, state.data ? 'Refresh failed · showing earlier results' : 'Load failed', false);
        if (!state.data) body.innerHTML = failure(error);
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
      const eligibleInput = sum(list, (s) => s.periodUsage.cacheEligibleInput);
      const cache = eligibleInput ? sum(list, (s) => s.periodUsage.cached) / eligibleInput : null;
      const maxPeak = Math.max(THRESHOLD * 1.25, ...peaks);
      body.innerHTML = `<section class="lx-kpis">
          ${kpi('Sessions', list.length, `${list.filter((s) => s.client === 'claude').length} Claude Code · ${list.filter((s) => s.client === 'codex').length} Codex`)}
          ${kpi('Requests', sum(list, (s) => s.periodUsage.requests).toLocaleString('en-US'), 'recorded in selected period')}
          ${kpi('Median peak', list.length ? tok(median) : '—', 'peak input per session')}
          ${kpi('Over 150k', over, over ? `<span class="lx-flag">${ICON.warn} worth inspecting</span>` : 'none in this view')}
          ${kpi('Cache share', pct(cache), 'cache reads of eligible input in period')}
          ${kpi('Input processed', list.length ? tok(sum(list, (s) => s.periodUsage.input)) : '—', 'recorded input in selected period')}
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
  // Iterations, a stepped input chart, a /context-style panel and the
  // iteration tree.
  const CTX = {
    startup: { label: 'Startup', fill: 'var(--colors-series1)', note: 'System prompt and tool definitions' },
    system: { label: 'System reminders', fill: 'var(--colors-ink-muted)', note: 'Memory files, skill lists, hook output and other injected system text' },
    result: { label: 'Tool results', fill: 'var(--colors-series2)', note: 'Estimated visible text of tool results' },
    prompt: { label: 'User prompts', fill: 'var(--colors-series3)', note: 'Text of user messages' },
    attachment: { label: 'Attachments', fill: 'var(--colors-series4)', note: 'Images estimated from their pixel size; documents unsized' },
    call: { label: 'Call arguments', fill: 'var(--colors-series5)', note: 'Arguments the model sent with its tool calls' },
    thinking: { label: 'Thinking', fill: 'var(--colors-series6)', note: 'Visible thinking text, or the provider count when the text is hidden' },
    assistant: { label: 'Assistant text', fill: 'var(--colors-series7)', note: 'Visible assistant text' },
    summary: { label: 'Compaction summary', fill: 'var(--colors-structure2)', note: 'The summary and kept messages that replaced earlier context' },
    unattr: { label: 'Unattributed', fill: 'hatch', note: 'Reported input that the estimates do not cover' },
    free: { label: 'Free space', fill: 'free', note: 'Window minus reported input; reserves are not split out' },
  };
  const CTX_ORDER = ['startup', 'system', 'result', 'prompt', 'attachment', 'call', 'thinking', 'assistant', 'summary'];
  const ctxSwatch = (cat) => (CTX[cat].fill === 'hatch' ? swatch('unattr')
    : CTX[cat].fill === 'free' ? '<span class="lx-swatch lx-cell-free"></span>'
      : `<span class="lx-swatch" style="background:${CTX[cat].fill}"></span>`);

  function hydrateV2(d) {
    const turnPrompt = (t) => (t > 0 && d.turns[t - 1] ? d.turns[t - 1].prompt : 'Before the first recorded prompt');
    let seg = 1;
    const reqs = d.requests.map((q) => {
      if (q.segmentStart) seg = q.n;
      const c = q.ctx;
      const comp = { ...c.tokens, startup: c.startup };
      return {
        ...q, prompt: turnPrompt(q.turn), seg, comp, known: c.known, unsized: c.unsized || {}, missing: c.missing || 0, exact: c.exact,
        remainder: c.remainder,
      };
    });
    const peak = reqs.reduce((a, b) => (!a || b.input > a.input ? b : a), null);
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
      it.growth = it.requests.some((q) => !q.comparable) || !before ? null : it.last.input - before.input;
    }
    const followups = (d.followups || []).map((f) => ({ ...f, turn: reqs[f.n - 1]?.turn ?? 0 }));
    const followupsAt = new Map();
    for (const f of followups) {
      if (!followupsAt.has(f.n)) followupsAt.set(f.n, []);
      followupsAt.get(f.n).push(f);
    }
    for (const it of iterations) it.followups = sum(it.requests, (q) => (followupsAt.get(q.n) || []).length);
    return { ...d, requests: reqs, peak, iterations, shapes: d.shapes || [], followups, followupsAt };
  }

  function sessionPageV2(root) {
    applyTheme();
    const id = params.get('id') || '';
    root.innerHTML = `${topbar(`<a href="${link('sessions.html')}">Sessions</a><span>/</span><span class="lx-current" data-role="crumb">${esc(id)}</span>`)}
      <main class="lx-page" data-role="body">${loading('the session')}</main>`;
    const body = root.querySelector('[data-role="body"]');
    let state = null;
    let loadId = 0;

    async function load() {
      const idAtStart = ++loadId;
      status(root, 'Reading the journal…');
      try {
        const raw = await source.session(id);
        if (idAtStart !== loadId) return;
        const s = hydrateV2(raw);
        NOW = s.now || Date.now();
        if (!s.peak) {
          state = null;
          status(root, 'No recorded usage', false);
          body.innerHTML = failure('This journal has no recorded model requests yet.');
          return;
        }
        const previous = state?.s.requests[state.req - 1];
        const selected = previous && s.requests.find((q) => q.key === previous.key);
        const req = selected?.n ?? s.peak.n;
        const it = s.requests[req - 1].turn;
        const sameRevision = state?.s.revision === s.revision;
        const open = sameRevision ? state.open : new Set();
        const openReq = sameRevision ? state.openReq : new Set();
        state = { s, req, mode: state?.mode || 'input', open, openReq, expanded: state?.expanded || new Set(['result']), items: new Map() };
        open.add(it);
        openReq.add(req);
        status(root, s.gaps?.unavailable ? 'Tool evidence unavailable' : `Journal read · ${clock(NOW)}`, !s.gaps?.unavailable);
        document.title = `Lens · ${s.name}`;
        render();
      } catch (error) {
        if (idAtStart !== loadId) return;
        status(root, state ? 'Refresh failed · showing earlier results' : 'Load failed', false);
        if (!state) body.innerHTML = failure(error);
      }
    }
    bindTopbar(root, load);

    function render() {
      const { s } = state;
      root.querySelector('[data-role="crumb"]').textContent = s.name;
      const cap = s.peak.window;
      const stackable = s.membership === 'snapshot';
      body.innerHTML = `<div class="lx-header"><div>
          <h1>${esc(s.name)}</h1>
          <div class="lx-meta">${clientBadge(s.client)}
            <span class="lx-badge">${s.recordingStatus === 'unavailable' ? 'Recording unavailable' : s.recorded ? 'Recorded' : 'Journal only'}</span>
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
          ${kpi('Compactions', s.observedCompactions, s.compactions.length ? `compared after #${s.compactions.join(', #')}` : s.observedCompactions ? 'no comparable pairs' : 'none observed')}
          ${kpi('Window', cap ? tok(cap) : '—', cap ? (s.peak.windowSource === 'journal' ? 'recorded in the journal' : 'reference from a startup baseline') : 'not recorded')}
          ${kpi('Journal span', duration(s.span), s.recorded ? 'timing recorded by Lens' : 'first to last activity')}
        </section>
        <div class="lx-card"><div class="lx-card-head"><h2>Context by request</h2><span class="lx-sub">Shaded bands are iterations: one user message and everything until the next</span>
          <div class="lx-card-head-end"><div class="lx-legend" data-role="chart-legend"></div>
          <div class="lx-seg" data-role="mode"><button type="button" data-value="input">Input</button><button type="button" data-value="stack"${stackable ? '' : ' disabled title="This journal does not record which items each request contained"'}>Composition</button></div></div></div>
          <div data-role="chart"></div></div>
        <section class="lx-grid">
          <div class="lx-card lx-span-7"><div class="lx-card-head"><h2>Iterations</h2><span class="lx-sub">Newest first, with the tools each request called in order</span>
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
      const hasWindow = stepChart(body.querySelector('[data-role="chart"]'), s, state.req, stack, select);
      body.querySelector('[data-role="chart-legend"]').innerHTML = stack
        ? [...CTX_ORDER, 'unattr'].map((c) => `<span>${ctxSwatch(c)}${CTX[c].label}</span>`).join('')
        : `<span><span class="lx-swatch" style="background:var(--colors-series1)"></span>Reported input</span>${hasWindow ? `<span><span class="lx-swatch-line" style="border-color:var(--colors-ink-muted)"></span>Window</span>` : ''}`;
    }

    function fetchItems(n) {
      const active = state;
      if (active.items.has(n)) return;
      active.items.set(n, null);
      const request = active.s.requests[n - 1];
      source.context(active.s.id, n, active.s.revision, request.key).then((r) => {
        if (state !== active) return;
        state.items.set(n, r.items);
        if (state.req === n) renderPanel();
      }).catch(() => { if (state === active) active.items.delete(n); });
    }

    function renderPanel() {
      const { s } = state;
      const q = s.requests[state.req - 1];
      const window = q.window;
      const denominator = window || q.input;
      // When the estimates exceed the reported input, the grid shows their
      // proportions within the reported input; the list keeps the estimates.
      const fit = q.known > q.input ? q.input / q.known : 1;
      const unattrLabel = CTX.unattr.label;
      const parts = [...CTX_ORDER.map((c) => ({ cat: c, value: q.comp[c] || 0 })), { cat: 'unattr', value: Math.max(0, q.remainder) }];
      if (window) parts.push({ cat: 'free', value: Math.max(0, window - q.input) });
      const cells = allocate(parts.map((p) => (p.cat === 'free' || p.cat === 'unattr' ? p : { ...p, value: p.value * fit })), denominator, 100);
      const loaded = state.items.get(q.n);
      if (loaded === undefined && state.expanded.size) fetchItems(q.n);
      const startupGroups = q.ctx.shape != null ? (s.shapes[q.ctx.shape] || [])
        : q.ctx.startupSource === 'journal-estimate' ? s.startup.groups : [];
      const grouped = (cat) => {
        if (cat === 'startup') {
          if (!startupGroups.length) return [{ label: q.seg === 1 ? 'First request input' : 'Startup', value: q.comp.startup }];
          return startupGroups.map((g) => ({ label: g.group, value: sum(g.items, (x) => x.tokens), children: [...g.items].sort((a, b) => b.tokens - a.tokens).slice(0, 8).map((x) => ({ label: x.name, value: x.tokens })) }));
        }
        if (!loaded) return loaded === null ? [{ label: 'Loading…', value: null }] : [];
        const list = loaded.filter((m) => m.kind === cat);
        const byKey = (m) => (['result', 'call', 'attachment'].includes(cat) ? (m.tool || 'tool') : m.label);
        const top = new Map();
        for (const m of list) {
          const t = top.get(byKey(m)) || { label: byKey(m), value: 0, count: 0, children: new Map() };
          t.value += m.tokens || 0; t.count += 1;
          const c = t.children.get(m.label) || { label: m.label, value: 0, count: 0 };
          c.value += m.tokens || 0; c.count += 1; t.children.set(m.label, c);
          top.set(byKey(m), t);
        }
        const nested = ['result', 'call', 'attachment'].includes(cat);
        return [...top.values()].sort((a, b) => b.value - a.value).slice(0, 8).map((t) => ({
          label: t.count > 1 ? `${t.label} ×${t.count}` : t.label, value: t.value,
          children: nested ? [...t.children.values()].sort((a, b) => b.value - a.value).slice(0, 4).map((c) => ({ label: c.count > 1 ? `${c.label} ×${c.count}` : c.label, value: c.value })) : [],
        }));
      };
      const unsizedNote = (cat) => {
        const n = q.unsized[cat];
        if (!n) return '';
        return ` <span class="lx-muted">${n} unsized</span>`;
      };
      const rows = parts.filter((p) => p.value > 0 || q.unsized[p.cat]).map((p) => {
        const expandable = p.cat !== 'unattr' && p.cat !== 'free';
        const sub = expandable && state.expanded.has(p.cat) ? grouped(p.cat) : [];
        const est = p.cat === 'unattr' || p.cat === 'free' ? '' : '~';
        const name = p.cat === 'unattr' ? unattrLabel : CTX[p.cat].label;
        return `<div class="lx-ctx-row${expandable ? ' lx-expandable' : ''}" data-cat="${p.cat}" title="${esc(CTX[p.cat].note)}">
            <span class="lx-caret">${expandable ? (state.expanded.has(p.cat) ? '▾' : '▸') : ''}</span>
            <span class="lx-cat">${ctxSwatch(p.cat)}${esc(name)}${unsizedNote(p.cat)}</span>
            <span class="lx-num lx-right">${p.value ? est + tok(p.value) : '—'}</span>
            <span class="lx-num lx-right lx-muted">${p.value ? pct(p.value / denominator) : ''}</span></div>
          ${sub.map((x) => `<div class="lx-ctx-row lx-ctx-sub"><span></span><span class="lx-ellipsis">${esc(x.label)}</span><span class="lx-num lx-right">${x.value == null ? '' : est + tok(x.value)}</span><span></span></div>
            ${(x.children || []).map((c) => `<div class="lx-ctx-row lx-ctx-sub2"><span></span><span class="lx-ellipsis lx-mono">${esc(c.label)}</span><span class="lx-num lx-right lx-muted">${est}${tok(c.value)}</span><span></span></div>`).join('')}`).join('')}`;
      }).join('');
      const notes = [];
      notes.push(q.exact
        ? (q.missing ? 'Rebuilt from the journal’s request snapshot; some bodies are missing.' : 'Exact request contents from the journal’s request snapshot.')
        : `Contents follow journal order${s.client === 'codex' ? '; Codex does not record each request’s exact items' : ''}.`);
      if (s.calibration && Math.abs(s.calibration - 1) > 0.05) notes.push(`Text estimates are scaled ×${s.calibration.toFixed(2)} to match this session’s provider output counts.`);
      if (q.comp.attachment) notes.push('Images are sized at one token per 28×28 px patch, long edge up to 2576 px; provider deltas confirmed this scale.');
      if (q.missing) notes.push(`${q.missing} message ${q.missing === 1 ? 'body is' : 'bodies are'} referenced but not stored in the journal.`);
      if (q.ctx.startup == null) notes.push('Startup size is unavailable for this request.');
      if (q.remainder < 0) notes.push(`The estimates exceed the reported input by ${tok(-q.remainder)} (${pct(-q.remainder / q.input)}).`);
      const results = loaded ? grouped('result') : [];
      const messagesKnown = q.known - q.comp.startup;
      const topTool = results[0];
      body.querySelector('[data-role="panel"]').innerHTML = `<div class="lx-card-head"><h2>Context at request #${q.n}</h2><span class="lx-sub">${esc(q.model || s.model || '')}</span></div>
        <div class="lx-ctx-top">
          <div class="lx-cells" role="img" aria-label="Context window fill">${cells.map((c) => `<span class="lx-cell${c === 'free' ? ' lx-cell-free' : c === 'unattr' ? ' lx-cell-hatch' : ''}"${c !== 'free' && c !== 'unattr' ? ` style="background:${CTX[c].fill}"` : ''} title="${c === 'unattr' ? unattrLabel : CTX[c].label}"></span>`).join('')}</div>
          <div class="lx-ctx-summary"><div class="lx-req-figure">${tok(q.input)}${window ? `<span class="lx-muted"> / ${tok(window)}</span>` : ''}</div>
            <div class="lx-secondary">${window ? `${pct(q.input / window)} of the window${q.windowSource === 'baseline' ? ' (reference)' : ''}` : 'Share of reported input; window not recorded'}</div>
            <div class="lx-secondary">${q.known > q.input ? `Estimates exceed the input by ${pct((q.known - q.input) / q.input)}` : `Explained ${pct(q.known / q.input)}`} · ${q.seg === 1 ? 'since the session start' : `since the compaction before #${q.seg}`}</div></div>
        </div>
        <div class="lx-ctx-list">${rows}</div>
        ${topTool && messagesKnown > 0 ? `<div class="lx-gap-note">${ICON.warn}<div><b>${esc(topTool.label)} results are ~${pct(topTool.value / messagesKnown)} of the estimated messages</b> (~${tok(topTool.value)} of ~${tok(messagesKnown)}).</div></div>` : ''}
        <div class="lx-footnote">${notes.map(esc).join(' ')}</div>`;
      body.querySelectorAll('[data-role="panel"] .lx-expandable').forEach((row) => row.addEventListener('click', () => {
        const c = row.dataset.cat;
        if (state.expanded.has(c)) state.expanded.delete(c); else state.expanded.add(c);
        renderPanel();
      }));
    }

    function renderTree() {
      const { s } = state;
      const comp = new Set(s.compactions);
      // Newest first: iterations and their requests run from the latest down.
      // Calls inside a request keep their execution order.
      const html = [...s.iterations].reverse().map((it) => {
        const open = state.open.has(it.turn);
        const hasSel = it.requests.some((q) => q.n === state.req);
        const head = `<div class="lx-it${hasSel ? ' lx-it-sel' : ''}" data-turn="${it.turn}">
            <span class="lx-caret">${open ? '▾' : '▸'}</span>
            <span class="lx-it-title"><b>${it.turn ? `Iteration ${it.turn}` : 'Before the first prompt'}</b> <span class="lx-ellipsis">“${esc(it.prompt)}”</span></span>
            <span class="lx-num lx-muted">#${it.first.n}${it.last.n !== it.first.n ? `–#${it.last.n}` : ''}</span>
            <span class="lx-num lx-muted">${it.requests.length} req${it.followups ? ` · <span class="lx-followup-count" title="Messages sent while the agent was working">${it.followups} follow-up${it.followups > 1 ? 's' : ''}</span>` : ''}</span>
            <span class="lx-num">${tok(it.peak)}</span>
            <span class="lx-num lx-right">${it.growth == null ? '<span class="lx-muted">n/c</span>' : signed(it.growth)}</span></div>`;
        if (!open) return head;
        const rows = [...it.requests].reverse().map((q) => {
          const ropen = state.openReq.has(q.n);
          const cut = q.segmentStart ? `<div class="lx-cut"><span>compacted · ${tok(s.requests[q.n - 2].input)} → ${tok(q.input)}</span></div>` : '';
          const calls = ropen ? (q.issued.length ? q.issued.map((c, i) => `<div class="lx-call"><span class="lx-num lx-muted">${i + 1}</span>
              <span class="lx-cat">${ctxSwatch(c.attach ? 'attachment' : 'result')}<span class="lx-mono lx-ellipsis">${esc(c.description)}</span></span>
              <span class="lx-num lx-right">${c.value == null ? `<span class="lx-muted">${c.attach ? 'image' : '—'}</span>` : `~${tok(c.value)}`}</span>
              <span class="lx-num lx-muted">${c.to ? `→ #${c.to}` : c.state === 'unconfirmed' ? 'unconfirmed' : c.state === 'unlinked' ? 'no link' : 'no result'}</span></div>`).join('')
            : `<div class="lx-call lx-muted"><span></span><span>${s.gaps?.unavailable ? 'Tool evidence unavailable' : 'No tool calls recorded'}</span></div>`) : '';
          return `<div class="lx-rq${q.n === state.req ? ' lx-rq-sel' : ''}" data-req="${q.n}">
              <span class="lx-caret">${q.issued.length ? (ropen ? '▾' : '▸') : ''}</span>
              <span class="lx-num">#${q.n}</span><span class="lx-num lx-muted">${clock(q.at)}</span>
              <span class="lx-num">${tok(q.input)}</span>
              <span class="lx-num lx-muted">${q.segmentStart ? 'reset' : q.comparable ? signed(q.delta) : 'n/c'}</span>
              <span class="lx-muted lx-ellipsis">${q.issued.length ? q.issued.map((c) => esc(c.tool)).join(' · ') : 'text'}</span>
              <span class="lx-num lx-muted lx-right">out ${tok(q.output)}</span></div>${calls}${(s.followupsAt.get(q.n) || []).map((f) => `<div class="lx-followup" title="Sent while the agent was working; next recorded request #${q.n}"><span>↳ follow-up</span><span class="lx-ellipsis">“${esc(f.text)}”</span><span class="lx-num lx-muted">→ #${q.n}</span></div>`).join('')}${cut}`;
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
        const fit = (q) => (q.known > q.input ? q.input / q.known : 1);
        for (const cat of layers) {
          // Requests without an exact snapshot are drawn as unattributed input.
          const v = cat === 'unattr' ? (q) => (q.exact ? Math.max(0, q.remainder) : q.input) : (q) => (q.exact ? (q.comp[cat] || 0) * fit(q) : 0);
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
    const windowSegments = [];
    let run = [];
    for (const q of reqs) {
      if (q.boundary || !q.window || q.window > yMax) {
        if (run.length) windowSegments.push(run);
        run = [];
      }
      if (q.window && q.window <= yMax) run.push(q);
    }
    if (run.length) windowSegments.push(run);
    const windows = windowSegments.map((seg) => `<path d="${stepPath(seg, (q) => q.window)}" style="fill:none;stroke:var(--colors-ink-muted);stroke-width:1.5;stroke-dasharray:6 4"/>`).join('');
    const cuts = s.compactions.map((after) => {
      const cx = m.l + band * after;
      return `<line class="lx-cut-line" x1="${cx}" x2="${cx}" y1="${m.t - 4}" y2="${y(0)}"/><text class="lx-cut-label" transform="translate(${cx - 6} ${m.t + 8}) rotate(-90)" text-anchor="end">compacted</text>`;
    }).join('');
    const followMarks = (s.followups || []).map((f) => `<path class="lx-followup-mark" d="M${x(f.n - 1) - 5} ${m.t - 2} L${x(f.n - 1) + 5} ${m.t - 2} L${x(f.n - 1)} ${m.t + 6} Z"><title>Follow-up before #${f.n}: ${esc(f.text)}</title></path>`).join('');
    const every = Math.max(1, Math.ceil(reqs.length / 12));
    const xTicks = reqs.filter((_, i) => i % every === 0).map((q) => `<text x="${x(q.n - 1)}" y="${H - 8}" text-anchor="middle">#${q.n}</text>`).join('');
    const sel = reqs[selected - 1];
    host.innerHTML = `<svg class="lx-chart" width="${W}" height="${H}" viewBox="0 0 ${W} ${H}" role="img" aria-label="Context by request">
      ${bands}${grid}${marks}${windows}${cuts}${followMarks}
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
      tooltip(`<b>Request #${q.n}</b> · iteration ${q.turn || '—'}<div class="lx-tt-muted">${esc(clip(q.prompt, 52))}</div>${ttRow('input', tok(q.input))}${q.window ? ttRow(q.windowSource === 'baseline' ? 'reference window' : 'window', `${pct(q.input / q.window)} of ${tok(q.window)}`) : ''}${ttRow('change', q.comparable ? signed(q.delta) : esc(q.boundary || 'unavailable'))}${ttRow('tool calls', q.issued.length ? esc(q.issued.map((c) => c.tool).join(', ')) : 'none recorded')}${(s.followupsAt?.get(q.n) || []).map((f) => ttRow('follow-up', esc(clip(f.text, 40)))).join('')}${ttRow('time', clock(q.at))}`, ev);
    });
    hit.addEventListener('mouseleave', () => { cross.style.display = 'none'; tooltip(null); });
    hit.addEventListener('click', (ev) => onSelect(reqs[at(ev)].n));
    return windowSegments.length > 0;
  }

  window.Lens = { sessions: sessionsPage, session: sessionPageV2 };
  const app = document.querySelector('[data-lens-page]');
  if (app?.dataset.lensPage === 'sessions') sessionsPage(app);
  if (app?.dataset.lensPage === 'session') sessionPageV2(app);
})();
