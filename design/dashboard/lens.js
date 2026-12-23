// Lens dashboard: renderers for the Sessions and Session pages. Data comes
// from the `lens watch` API, or from window.LensFixture on the design board.
// Colours come only from tokens.css through var(); see DESIGN.md.
(() => {
  'use strict';

  const MIN = 60e3;
  const PAGE = 100;
  let NOW = Date.now();

  const CLIENTS = {
    claude: { label: 'Claude Code', fill: 'var(--colors-series2)' },
    codex: { label: 'Codex', fill: 'var(--colors-series1)' },
    qwen: { label: 'Qwen Code', fill: 'var(--colors-series3)' },
    kimi: { label: 'Kimi Code', fill: 'var(--colors-series7)' },
    antigravity: { label: 'Antigravity CLI', fill: 'var(--colors-series4)' },
    gemini: { label: 'Gemini CLI', fill: 'var(--colors-series5)' },
  };
  const RECORDING = { recorded: 'Recorded', 'journal-only': 'Journal only', unavailable: 'Recording unavailable' };
  const BOUNDARY = {
    'first-request': 'First request',
    compaction: 'Compaction',
    'model-change': 'Model change',
    'compaction-and-model-change': 'Compaction and model change',
    'request-source-change': 'Request source changed',
    'insufficient-baseline': 'No comparable baseline',
  };

  // ---------------------------------------------------------------- data
  // Errors carry the API `code` (session-changed, request-unavailable,
  // session-unavailable, journal-unavailable, session-ambiguous,
  // session-id-required) and the HTTP status so views can recover.
  const params = new URLSearchParams(location.search);
  class ApiError extends Error {
    constructor(message, status, code) { super(message); this.status = status; this.code = code || null; }
  }
  const fetchJson = async (url) => {
    let response;
    try {
      response = await fetch(url, { headers: { Accept: 'application/json' } });
    } catch (error) {
      throw new ApiError('Lens is not reachable. Check that lens watch is still running.', 0, 'offline');
    }
    const body = await response.json().catch(() => ({ error: `HTTP ${response.status}` }));
    if (!response.ok || body.error) throw new ApiError(body.error || `HTTP ${response.status}`, response.status, body.code);
    return body;
  };
  const fixture = window.LensFixture;
  const source = fixture
    ? {
      sessions: async (q) => fixture.sessions(q),
      overview: async (q) => fixture.overview(q),
      session: async (id) => fixture.session(id),
      context: async (id, request, revision) => fixture.context(id, null, revision, request),
      timing: async (id) => fixture.timing(id),
    }
    : {
      sessions: (q) => fetchJson(`/api/sessions?${new URLSearchParams({ period: q.period, client: q.client })}`),
      overview: (q) => fetchJson(`/api/overview?${new URLSearchParams({ period: q.period, client: q.client, automated: q.automated ? 'all' : 'hidden' })}`),
      session: (id) => fetchJson(`/api/session?${new URLSearchParams({ id })}`),
      context: (id, request, revision) => fetchJson(`/api/context?${new URLSearchParams({ id, request, revision })}`),
      timing: (id) => fetchJson(`/api/timing?${new URLSearchParams({ id })}`),
    };

  const sum = (list, f) => list.reduce((t, x) => t + f(x), 0);

  // ---------------------------------------------------------------- format
  const esc = (s) => String(s ?? '').replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));
  const tok = (v) => {
    if (v == null) return '—';
    const a = Math.abs(v);
    const s = a >= 1e9 ? `${(a / 1e9).toFixed(a >= 1e10 ? 0 : 1)}B` : a >= 1e6 ? `${(a / 1e6).toFixed(a >= 1e7 ? 0 : 1)}M` : a >= 1e3 ? `${(a / 1e3).toFixed(a >= 1e5 ? 0 : 1)}k` : `${Math.round(a)}`;
    return v < 0 ? `−${s}` : s;
  };
  const signed = (v) => (v == null ? '—' : v > 0 ? `+${tok(v)}` : tok(v));
  const NUMBER = new Intl.NumberFormat('en-US');
  // Exact counts for evidence; `−` keeps a negative sign legible in mono.
  const count = (v) => (v == null ? '—' : v < 0 ? `−${NUMBER.format(-v)}` : NUMBER.format(v));
  const signedCount = (v) => (v == null ? '—' : v > 0 ? `+${count(v)}` : count(v));
  const est = (v) => (v == null ? '—' : `~${count(v)}`);
  const elapsed = (ms) => {
    if (ms == null) return 'Unavailable';
    if (ms < 1000) return `${Math.round(ms)} ms`;
    if (ms < 60e3) return `${(ms / 1000).toFixed(ms < 10e3 ? 1 : 0)} s`;
    const m = Math.floor(ms / 60e3);
    if (m < 60) return `${m}m ${pad(Math.floor(ms / 1000) % 60)}s`;
    if (m < 1440) return `${Math.floor(m / 60)}h ${pad(m % 60)}m`;
    return `${Math.floor(m / 1440)}d ${Math.floor(m / 60) % 24}h`;
  };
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

  // ---------------------------------------------------------------- statistics
  // Quantiles interpolate linearly between ranks, as in the overview API.
  const finite = (list) => list.filter((v) => v != null && Number.isFinite(v));
  const quantile = (list, q) => {
    const v = finite(list).sort((a, b) => a - b);
    if (!v.length) return null;
    const at = q * (v.length - 1);
    const lo = Math.floor(at);
    const hi = Math.ceil(at);
    return v[lo] + (v[hi] - v[lo]) * (at - lo);
  };
  const median = (list) => quantile(list, 0.5);
  const mean = (list) => { const v = finite(list); return v.length ? sum(v, (x) => x) / v.length : null; };
  const rounded = (v) => (v == null ? null : Math.round(v));
  // Counts values into buckets with ascending inclusive upper bounds; the
  // last bucket (max: null) is open.
  const histogram = (values, buckets) => buckets.map((b, i) => {
    const lo = i ? buckets[i - 1].max : -Infinity;
    return { ...b, value: finite(values).filter((v) => v > lo && (b.max == null || v <= b.max)).length };
  });
  // A pause between requests longer than this is idle time (overview API:
  // IDLE_GAP_MS); active time sums only the shorter pauses.
  const IDLE_GAP = 15 * MIN;
  const activeTime = (requests) => {
    let total = null;
    let previous = null;
    for (const q of requests) {
      if (q.at == null) continue;
      if (previous != null && q.at >= previous) total = (total || 0) + (q.at - previous <= IDLE_GAP ? q.at - previous : 0);
      previous = q.at;
    }
    return total;
  };
  const plural = (n, word, many = `${word}s`) => `${count(n)} ${n === 1 ? word : many}`;

  // ---------------------------------------------------------------- shared UI
  const ICON = {
    lens: '<svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"><circle cx="10.5" cy="10.5" r="6.5"/><path d="M15.5 15.5 21 21"/><path d="M7.5 12.5l2-3 2 2 2-3" stroke-width="1.8"/></svg>',
    search: '<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"><circle cx="11" cy="11" r="7"/><path d="M20 20l-3.5-3.5"/></svg>',
    theme: '<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M21 12.8A9 9 0 1 1 11.2 3a7 7 0 0 0 9.8 9.8z"/></svg>',
    refresh: '<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"><path d="M20 11a8 8 0 1 0-2.3 5.7"/><path d="M20 4v7h-7"/></svg>',
    warn: '<svg width="12" height="12" viewBox="0 0 24 24" fill="currentColor"><path d="M12 2 1 21h22L12 2zm1 15h-2v-2h2v2zm0-4h-2V9h2v4z"/></svg>',
    copy: '<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><rect x="9" y="9" width="12" height="12" rx="2"/><path d="M5 15V5a2 2 0 0 1 2-2h10"/></svg>',
  };

  // The theme lives in the URL (and the session storage of this tab) so it
  // survives navigation between Sessions and a session.
  const THEME_KEY = 'lens.theme';
  function applyTheme() {
    let theme = params.get('theme');
    // A board frame fixes its theme in markup; only the served page restores
    // the tab's last choice.
    try { if (!theme && !document.documentElement.dataset.theme) theme = sessionStorage.getItem(THEME_KEY); } catch { /* storage unavailable */ }
    if (theme === 'light' || theme === 'dark') document.documentElement.dataset.theme = theme;
  }
  const currentTheme = () => document.documentElement.dataset.theme
    || (matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light');
  const link = (page, extra = {}) => {
    const q = new URLSearchParams();
    for (const [k, v] of Object.entries(extra)) if (v != null && v !== '') q.set(k, v);
    if (document.documentElement.dataset.theme) q.set('theme', document.documentElement.dataset.theme);
    const s = `${q}`;
    return s ? `${page}?${s}` : page;
  };
  // Replace the current URL query without adding history entries.
  function saveParams(values) {
    for (const [k, v] of Object.entries(values)) {
      if (v == null || v === '') params.delete(k); else params.set(k, v);
    }
    const s = `${params}`;
    history.replaceState(history.state, '', `${location.pathname}${s ? `?${s}` : ''}${location.hash}`);
  }

  // The list remembers its query so the breadcrumb can return to it.
  const LIST_KEY = 'lens.sessions';
  const listHref = (focus) => {
    let saved = '';
    try { saved = sessionStorage.getItem(LIST_KEY) || ''; } catch { /* storage unavailable */ }
    const q = new URLSearchParams(saved);
    q.delete('theme');
    if (focus) q.set('focus', focus); else q.delete('focus');
    return link('sessions.html', Object.fromEntries(q));
  };

  // Overview shares the list's period, client and automation choice.
  const overviewHref = () => {
    let saved = '';
    try { saved = sessionStorage.getItem(LIST_KEY) || ''; } catch { /* storage unavailable */ }
    const q = new URLSearchParams(saved);
    return link('overview.html', { period: q.get('period'), client: q.get('client'), automated: q.get('automated') });
  };
  function refreshNav(root) {
    root.querySelector('[data-role="nav-overview"]')?.setAttribute('href', overviewHref());
    root.querySelector('[data-role="back"]')?.setAttribute('href', listHref());
  }

  function topbar(crumbs, current) {
    return `<header class="lx-topbar">
      <a class="lx-brand" href="${esc(listHref())}" data-role="home">${ICON.lens}lens</a>
      <nav class="lx-topnav" aria-label="Lens">
        <a href="${esc(link('home.html'))}">Home</a>
        <a href="${esc(overviewHref())}" data-role="nav-overview"${current === 'overview' ? ' aria-current="page"' : ''}>Overview</a>
        <a href="${esc(listHref())}" data-role="back"${current === 'sessions' ? ' aria-current="page"' : ''}>Sessions</a>
      </nav>
      <span class="lx-muted" title="Home also counts the work of subagents">Main agent only</span>
      <nav class="lx-crumbs" aria-label="Breadcrumb">${crumbs}</nav>
      <div class="lx-topbar-end">
        <span data-role="status" role="status" aria-live="polite"></span>
        <button class="lx-btn" type="button" data-action="refresh">${ICON.refresh}Refresh</button>
        <button class="lx-btn lx-icon" type="button" data-action="theme" aria-label="Switch to the ${currentTheme() === 'dark' ? 'light' : 'dark'} theme">${ICON.theme}</button>
      </div>
    </header>`;
  }
  function bindTopbar(root, refresh, onTheme) {
    const toggle = root.querySelector('[data-action="theme"]');
    toggle.addEventListener('click', () => {
      const theme = currentTheme() === 'dark' ? 'light' : 'dark';
      document.documentElement.dataset.theme = theme;
      try { sessionStorage.setItem(THEME_KEY, theme); } catch { /* storage unavailable */ }
      saveParams({ theme });
      toggle.setAttribute('aria-label', `Switch to the ${theme === 'dark' ? 'light' : 'dark'} theme`);
      root.querySelectorAll('a[href*=".html"]').forEach((a) => {
        const url = new URL(a.getAttribute('href'), location.href);
        url.searchParams.set('theme', theme);
        a.setAttribute('href', `${url.pathname.split('/').pop()}${url.search}${url.hash}`);
      });
      onTheme?.();
    });
    root.querySelector('[data-action="refresh"]').addEventListener('click', refresh);
  }
  function status(root, text, ok = true) {
    root.querySelector('[data-role="status"]').innerHTML = text ? `<span class="lx-dot${ok ? '' : ' lx-dot-bad'}" aria-hidden="true"></span> ${esc(text)}` : '';
  }
  const loading = (what) => `<div class="lx-card"><div class="lx-empty"><strong>Loading ${esc(what)}…</strong>Lens reads the local journals. A first import can take a minute.</div></div>`;
  const ERROR_TEXT = {
    'session-unavailable': ['Session unavailable', 'Lens has no session with this ID. Return to Sessions and open it from the list.'],
    'journal-unavailable': ['Journal unavailable', 'The session journal moved or cannot be read. Refresh Sessions to find its current location.'],
    'session-ambiguous': ['Ambiguous session ID', 'More than one session starts with this ID. Open the session from the list.'],
    'session-id-required': ['No session selected', 'Open a session from the list.'],
    offline: ['Lens is not reachable', 'Start lens watch again, then use Refresh.'],
  };
  const failure = (error, back = true) => {
    const [title, text] = ERROR_TEXT[error?.code] || ['Lens could not load this view', error?.message || String(error)];
    return `<div class="lx-card"><div class="lx-empty"><strong>${esc(title)}</strong>${esc(text)}${back ? `<div class="lx-empty-actions"><a class="lx-btn" href="${esc(listHref())}">Back to Sessions</a></div>` : ''}</div></div>`;
  };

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

  const hatchSwatch = '<svg class="lx-swatch" viewBox="0 0 10 10" aria-hidden="true"><rect width="10" height="10" style="fill:var(--colors-structure1)"/><path d="M-2 8l10-10M2 12 12 2" style="stroke:var(--colors-hatch);stroke-width:2"/></svg>';
  const hatchDefs = (id) => `<defs><pattern id="${id}" width="6" height="6" patternUnits="userSpaceOnUse" patternTransform="rotate(45)"><rect width="6" height="6" style="fill:var(--colors-structure1)"/><line x1="0" y1="0" x2="0" y2="6" style="stroke:var(--colors-hatch);stroke-width:2"/></pattern></defs>`;
  const clientBadge = (c) => (CLIENTS[c] ? `<span class="lx-badge"><span class="lx-swatch" style="background:${CLIENTS[c].fill}" aria-hidden="true"></span>${CLIENTS[c].label}</span>` : esc(c));
  const recordingBadge = (value) => `<span class="lx-badge lx-rec-${esc(value || 'unavailable')}">${esc(RECORDING[value] || RECORDING.unavailable)}</span>`;

  // ---------------------------------------------------------------- sessions page
  // A calm queue: filters, a one-line period summary and the table. Filter,
  // sort, automation and the returning row are kept in the URL and in this
  // tab's session storage for the breadcrumb.
  function sessionsPage(root) {
    applyTheme();
    const SORTS = ['name', 'last', 'peak', 'requests', 'compactions'];
    const pick = (value, allowed, fallback) => (allowed.includes(value) ? value : fallback);
    const state = {
      query: params.get('q') || '',
      period: pick(params.get('period'), Object.keys(PERIODS), '7d'),
      client: pick(params.get('client'), CLIENT_KEYS, 'all'),
      sort: { key: pick(params.get('sort'), SORTS, 'last'), dir: params.get('dir') === 'asc' ? 1 : -1 },
      automated: params.get('automated') === 'all',
      focus: params.get('focus'),
      shown: PAGE, data: null,
    };
    let scrollY = Number(params.get('y')) || 0;
    root.innerHTML = `${topbar('', 'sessions')}
      <main class="lx-page lx-list-page">
        <div class="lx-list-head"><h1>Sessions</h1><p class="lx-summary" data-role="summary" aria-live="polite"></p></div>
        <div class="lx-filters" role="search">
          <label class="lx-search">${ICON.search}<span class="lx-sr">Search</span><input type="search" placeholder="Search name, project or ID" data-role="query" value="${esc(state.query)}" aria-keyshortcuts="/"></label>
          <span class="lx-filter-label" id="period-label">Period</span>
          <div class="lx-seg" data-role="period" role="group" aria-labelledby="period-label">${Object.entries(PERIODS).map(([p, l]) => `<button type="button" data-value="${p}">${l}</button>`).join('')}</div>
          <span class="lx-filter-label" id="client-label">Client</span>
          <div class="lx-seg" data-role="client" role="group" aria-labelledby="client-label">${CLIENT_KEYS.map((client) => `<button type="button" data-value="${client}">${CLIENTS[client]?.label || 'All'}</button>`).join('')}</div>
          <span class="lx-spacer"></span>
          <span class="lx-automation" data-role="automation"></span>
        </div>
        <div data-role="body">${loading('sessions')}</div>
      </main>`;
    const body = root.querySelector('[data-role="body"]');
    let loadId = 0;

    const persist = () => {
      const values = {
        q: state.query.trim() || null, period: state.period === '7d' ? null : state.period,
        client: state.client === 'all' ? null : state.client,
        sort: state.sort.key === 'last' ? null : state.sort.key,
        dir: state.sort.dir === (state.sort.key === 'name' ? 1 : -1) ? null : (state.sort.dir > 0 ? 'asc' : 'desc'),
        automated: state.automated ? 'all' : null,
      };
      saveParams({ ...values, focus: null, y: null });
      const q = new URLSearchParams();
      for (const [k, v] of Object.entries(values)) if (v != null) q.set(k, v);
      try { sessionStorage.setItem(LIST_KEY, `${q}`); } catch { /* storage unavailable */ }
      refreshNav(root);
    };
    // Remember the opened row and scroll position for the return trip.
    const remember = (id) => {
      try {
        const q = new URLSearchParams(sessionStorage.getItem(LIST_KEY) || '');
        q.set('y', String(Math.round(window.scrollY)));
        sessionStorage.setItem(LIST_KEY, `${q}`);
      } catch { /* storage unavailable */ }
      saveParams({ focus: id, y: String(Math.round(window.scrollY)) });
    };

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
        NOW = data.now || Date.now();
        status(root, data.unreadable ? `Partial index · ${clock(NOW)}` : `Index current · ${clock(NOW)}`, !data.unreadable);
        state.shown = PAGE;
        render();
        restore();
      } catch (error) {
        if (id !== loadId) return;
        status(root, state.data ? 'Refresh failed · showing earlier results' : 'Load failed', false);
        if (!state.data) body.innerHTML = failure(error, false);
      }
    }
    bindTopbar(root, load);

    const sortValue = {
      last: (s) => s.last, requests: (s) => s.requests, peak: (s) => s.peak,
      compactions: (s) => s.compactions, name: (s) => s.name.toLowerCase(),
    };

    function render() {
      const q = state.query.trim().toLowerCase();
      const matching = state.data.sessions.filter((s) => !q || `${s.name} ${s.project} ${s.id}`.toLowerCase().includes(q));
      const automated = matching.filter((s) => s.automation).length;
      const list = state.automated ? matching : matching.filter((s) => !s.automation);
      const requests = sum(list, (s) => s.periodUsage.requests);
      const eligible = sum(list, (s) => s.periodUsage.cacheEligibleInput);
      const cache = eligible ? sum(list, (s) => s.periodUsage.cached) / eligible : null;
      root.querySelector('[data-role="summary"]').innerHTML = `<b>${count(list.length)}</b> session${list.length === 1 ? '' : 's'}
        · <b>${count(requests)}</b> requests in period${cache == null ? '' : ` · <b>${pct(cache)}</b> cache reads of cache-eligible input`}`;
      const auto = root.querySelector('[data-role="automation"]');
      auto.innerHTML = automated
        ? `<span class="lx-secondary">${count(automated)} automated review${automated === 1 ? '' : 's'} ${state.automated ? 'shown' : 'hidden'}</span>
          <button class="lx-btn" type="button" aria-pressed="${state.automated}" data-action="automation">${state.automated ? 'Hide automated' : 'Show all'}</button>`
        : '';
      auto.querySelector('button')?.addEventListener('click', () => {
        state.automated = !state.automated; persist(); render();
        root.querySelector('[data-action="automation"]')?.focus();
      });

      const { key, dir } = state.sort;
      const sorted = [...list].sort((a, b) => {
        const va = sortValue[key](a);
        const vb = sortValue[key](b);
        if (va == null || vb == null) return Number(va == null) - Number(vb == null);
        return (va < vb ? -1 : va > vb ? 1 : 0) * dir;
      });
      if (state.focus) {
        const at = sorted.findIndex((s) => s.id === state.focus);
        if (at >= state.shown) state.shown = Math.ceil((at + 1) / PAGE) * PAGE;
      }
      const th = (k, label, cls = '') => {
        const active = key === k;
        return `<th scope="col" class="${cls}"${active ? ` aria-sort="${dir < 0 ? 'descending' : 'ascending'}"` : ''}><button type="button" class="lx-sort" data-sort="${k}">${label}<span aria-hidden="true">${active ? (dir < 0 ? ' ↓' : ' ↑') : ''}</span></button></th>`;
      };
      const rows = sorted.slice(0, state.shown);
      const emptyText = state.data.roots === 0
        ? 'Lens found no supported agent journal directories.'
        : matching.length && !list.length ? `All ${count(matching.length)} matching sessions are automated reviews. Use Show all to include them.`
          : state.query ? 'No session matches the search in this period.'
            : 'Lens has not indexed a session in this period. Widen the period or start one with <span class="lx-mono">lens -- claude</span>.';
      body.innerHTML = `<div class="lx-card lx-table-card">
          <table class="lx-table lx-queue" aria-label="Sessions" aria-describedby="lifetime-note">
            <thead><tr>${th('name', 'Session')}<th scope="col">Client · model</th>${th('last', 'Last request')}${th('peak', 'Peak input', 'lx-right')}${th('requests', 'Requests', 'lx-right')}${th('compactions', 'Compactions', 'lx-right')}<th scope="col">Recording</th></tr></thead>
            <tbody>${rows.length ? rows.map((s) => `<tr data-id="${esc(s.id)}">
              <td class="lx-queue-name"><a class="lx-row-link" href="${esc(link('session.html', { id: s.id }))}" data-id="${esc(s.id)}">${esc(s.name)}</a>
                <span class="lx-row-meta">${esc(shortPath(s.project))} · <span class="lx-mono">${esc(s.short)}</span>${s.automation ? ' · <span class="lx-tag">Automated review</span>' : ''}</span></td>
              <td>${clientBadge(s.client)}<span class="lx-row-meta lx-mono">${esc(s.model || 'Model unavailable')}</span></td>
              <td class="lx-num" title="${esc(stamp(s.last))}">${ago(s.last)}<span class="lx-row-meta">${esc(stamp(s.last))}</span></td>
              <td class="lx-num lx-right">${count(s.peak)}${s.peakRequest ? `<span class="lx-row-meta">at #${s.peakRequest}</span>` : ''}</td>
              <td class="lx-num lx-right">${count(s.requests)}</td>
              <td class="lx-num lx-right">${s.compactions ? count(s.compactions) : '<span class="lx-muted">0</span>'}</td>
              <td>${recordingBadge(s.recordingStatus)}</td></tr>`).join('')
              : `<tr><td colspan="7"><div class="lx-empty"><strong>No sessions</strong>${emptyText}</div></td></tr>`}</tbody>
          </table>
          <div data-role="more"></div>
        </div>
        <p class="lx-footnote" id="lifetime-note">Peak input, requests and compactions describe each whole session. The period selects sessions active in it; the summary counts only requests timestamped inside the period. Input counts come from provider usage samples.</p>`;
      const more = body.querySelector('[data-role="more"]');
      more.innerHTML = sorted.length > state.shown
        ? `<div class="lx-more"><button class="lx-btn" type="button">Show ${Math.min(PAGE, sorted.length - state.shown)} more of ${sorted.length - state.shown}</button></div>` : '';
      more.querySelector('button')?.addEventListener('click', () => { state.shown += PAGE; render(); });
      body.querySelectorAll('[data-sort]').forEach((h) => h.addEventListener('click', () => {
        const k = h.dataset.sort;
        state.sort = { key: k, dir: state.sort.key === k ? -state.sort.dir : (k === 'name' ? 1 : -1) };
        persist(); render();
        body.querySelector(`[data-sort="${k}"]`)?.focus();
      }));
      // The whole row is a target; the name link carries keyboard focus and
      // middle-click.
      body.querySelectorAll('tbody tr[data-id]').forEach((tr) => tr.addEventListener('click', (e) => {
        if (e.target.closest('a')) return;
        if (getSelection()?.toString()) return;
        remember(tr.dataset.id);
        location.href = tr.querySelector('a').href;
      }));
      body.querySelectorAll('a.lx-row-link').forEach((a) => a.addEventListener('click', () => remember(a.dataset.id)));
    }

    // Return to the row that was opened, at the saved scroll position.
    function restore() {
      if (!state.focus) return;
      const target = body.querySelector(`a.lx-row-link[data-id="${CSS.escape(state.focus)}"]`);
      if (scrollY) window.scrollTo(0, scrollY);
      if (target) {
        target.focus({ preventScroll: !!scrollY });
        if (!scrollY) target.scrollIntoView({ block: 'center' });
        target.closest('tr').classList.add('lx-hot');
      }
      state.focus = null;
      scrollY = 0;
      saveParams({ focus: null, y: null });
    }

    root.querySelector('[data-role="query"]').addEventListener('input', (e) => { state.query = e.target.value; persist(); if (state.data) render(); });
    root.querySelectorAll('[data-role="period"] button').forEach((b) => b.addEventListener('click', () => { state.period = b.dataset.value; persist(); load(); }));
    root.querySelectorAll('[data-role="client"] button').forEach((b) => b.addEventListener('click', () => { state.client = b.dataset.value; persist(); load(); }));
    document.addEventListener('keydown', (e) => {
      if (e.key === '/' && !e.target.closest?.('input, select, textarea')) {
        e.preventDefault();
        root.querySelector('[data-role="query"]').focus();
      }
    });
    persist();
    load();
  }

  // ---------------------------------------------------------------- overview page
  // The period at a glance: how many sessions, in which state, what they
  // consumed, how long they lasted, when they compacted, how the cold start
  // moved across Harness versions, and a session length to aim for. Built
  // from /api/overview (index counters only).
  const PERIODS = { '24h': '24h', '7d': '7d', '30d': '30d', all: 'All' };
  const CLIENT_KEYS = ['all', ...Object.keys(CLIENTS)];
  const pickValue = (value, allowed, fallback) => (allowed.includes(value) ? value : fallback);
  // A recommendation needs this many sessions with a first compaction; it
  // uses their lower quartile so three in four compacted later.
  const RECOMMEND_MIN = 5;
  const RECOMMEND_Q = 0.25;
  const DAY = 864e5;

  const LENGTH_BUCKETS = [
    { label: '1', max: 1 }, { label: '2–5', max: 5 }, { label: '6–10', max: 10 }, { label: '11–25', max: 25 },
    { label: '26–50', max: 50 }, { label: '51–100', max: 100 }, { label: '101–200', max: 200 },
    { label: '201–500', max: 500 }, { label: '500+', max: null },
  ];
  const TIME_BUCKETS = [
    { label: '<1m', max: MIN }, { label: '1–5m', max: 5 * MIN }, { label: '5–15m', max: 15 * MIN },
    { label: '15–30m', max: 30 * MIN }, { label: '30m–1h', max: 60 * MIN }, { label: '1–2h', max: 120 * MIN },
    { label: '2–4h', max: 240 * MIN }, { label: '4–8h', max: 480 * MIN }, { label: '8h+', max: null },
  ];
  const PEAK_BUCKETS = [
    { label: '<25k', max: 25e3 }, { label: '25–50k', max: 50e3 }, { label: '50–100k', max: 100e3 },
    { label: '100–150k', max: 150e3 }, { label: '150–200k', max: 200e3 }, { label: '200–300k', max: 300e3 },
    { label: '300–500k', max: 500e3 }, { label: '500k–1M', max: 1e6 }, { label: '1M+', max: null },
  ];
  const COMPACTION_BUCKETS = [
    { label: '0', max: 0 }, { label: '1', max: 1 }, { label: '2', max: 2 }, { label: '3', max: 3 },
    { label: '4', max: 4 }, { label: '5–9', max: 9 }, { label: '10+', max: null },
  ];
  const harnessShort = (label) => (label.length > 18 ? `${label.slice(0, 17)}…` : label);
  const dayLabel = (t) => { const d = new Date(t); return `${MONTHS[d.getMonth()]} ${d.getDate()}`; };
  const startOfDay = (t) => { const d = new Date(t); d.setHours(0, 0, 0, 0); return d.getTime(); };
  const startOfWeek = (t) => { const d = new Date(startOfDay(t)); d.setDate(d.getDate() - ((d.getDay() + 6) % 7)); return d.getTime(); };
  const nextDay = (t) => { const d = new Date(t); d.setDate(d.getDate() + 1); return d.getTime(); };
  const nextWeek = (t) => { const d = new Date(t); d.setDate(d.getDate() + 7); return d.getTime(); };
  const perRequest = (r) => (r.requests ? r.sumInput / r.requests : null);

  // The recommended length: the lower quartile of requests and active time
  // before the first compaction, with the evidence behind it.
  function recommendation(rows, curve) {
    const compacted = rows.filter((r) => r.firstCompaction);
    const out = { compacted: compacted.length, sessions: rows.length };
    if (compacted.length >= RECOMMEND_MIN) {
      out.requests = Math.max(1, Math.round(quantile(compacted.map((r) => r.firstCompaction.n), RECOMMEND_Q)));
      out.medianRequests = rounded(median(compacted.map((r) => r.firstCompaction.n)));
      out.active = quantile(compacted.map((r) => r.firstCompaction.activeMs), RECOMMEND_Q);
      out.medianActive = median(compacted.map((r) => r.firstCompaction.activeMs));
      out.shorter = rows.filter((r) => r.requests < out.requests).length / Math.max(1, rows.length);
    }
    if (curve.length) {
      const cold = curve[0].median;
      out.cold = cold;
      out.doubles = curve.find((p) => p.median >= cold * 2)?.n ?? null;
      if (out.requests) out.atRecommended = curve.reduce((a, b) => (Math.abs(b.n - out.requests) < Math.abs(a.n - out.requests) ? b : a));
    }
    return out;
  }

  function overviewPage(root) {
    applyTheme();
    const state = {
      period: pickValue(params.get('period'), Object.keys(PERIODS), '7d'),
      client: pickValue(params.get('client'), CLIENT_KEYS, 'all'),
      automated: params.get('automated') === 'all',
      activity: 'requests', duration: 'active', data: null,
    };
    root.innerHTML = `${topbar('', 'overview')}
      <main class="lx-page lx-list-page lx-overview">
        <div class="lx-list-head"><h1>Overview</h1><p class="lx-summary" data-role="summary" aria-live="polite"></p></div>
        <div class="lx-filters">
          <span class="lx-filter-label" id="period-label">Period</span>
          <div class="lx-seg" data-role="period" role="group" aria-labelledby="period-label">${Object.entries(PERIODS).map(([p, l]) => `<button type="button" data-value="${p}">${l}</button>`).join('')}</div>
          <span class="lx-filter-label" id="client-label">Client</span>
          <div class="lx-seg" data-role="client" role="group" aria-labelledby="client-label">${CLIENT_KEYS.map((c) => `<button type="button" data-value="${c}">${CLIENTS[c]?.label || 'All'}</button>`).join('')}</div>
          <span class="lx-spacer"></span>
          <span class="lx-automation" data-role="automation"></span>
        </div>
        <div data-role="body" class="lx-view">${loading('the overview')}</div>
      </main>`;
    const body = root.querySelector('[data-role="body"]');
    let loadId = 0;

    // The list and the overview share period, client and automation.
    const persist = () => {
      const values = {
        period: state.period === '7d' ? null : state.period,
        client: state.client === 'all' ? null : state.client,
        automated: state.automated ? 'all' : null,
      };
      saveParams(values);
      try {
        const q = new URLSearchParams(sessionStorage.getItem(LIST_KEY) || '');
        for (const [k, v] of Object.entries(values)) if (v == null) q.delete(k); else q.set(k, v);
        q.delete('focus'); q.delete('y');
        sessionStorage.setItem(LIST_KEY, `${q}`);
      } catch { /* storage unavailable */ }
      refreshNav(root);
    };

    async function load() {
      const id = ++loadId;
      root.querySelectorAll('[data-role="period"] button').forEach((b) => b.setAttribute('aria-pressed', b.dataset.value === state.period));
      root.querySelectorAll('[data-role="client"] button').forEach((b) => b.setAttribute('aria-pressed', b.dataset.value === state.client));
      status(root, 'Reading the index…');
      if (!state.data) body.innerHTML = loading('the overview');
      try {
        const data = await source.overview({ period: state.period, client: state.client, automated: state.automated, state: params.get('state') });
        if (id !== loadId) return;
        state.data = data;
        NOW = data.now || Date.now();
        status(root, data.unreadable ? `Partial index · ${clock(NOW)}` : `Index current · ${clock(NOW)}`, !data.unreadable);
        render();
      } catch (error) {
        if (id !== loadId) return;
        status(root, state.data ? 'Refresh failed · showing earlier results' : 'Load failed', false);
        if (!state.data) body.innerHTML = failure(error, false);
      }
    }
    bindTopbar(root, load, () => { if (state.data) render(); });

    const sessionHref = (r) => link('session.html', { id: r.id });

    function render() {
      const d = state.data;
      const rows = d.sessions;
      const auto = root.querySelector('[data-role="automation"]');
      auto.innerHTML = d.hiddenAutomated || state.automated
        ? `<span class="lx-secondary">${state.automated ? 'Automated reviews included' : `${plural(d.hiddenAutomated, 'automated review')} hidden`}</span>
          <button class="lx-btn" type="button" aria-pressed="${state.automated}" data-action="automation">${state.automated ? 'Hide automated' : 'Show all'}</button>` : '';
      auto.querySelector('button')?.addEventListener('click', () => {
        state.automated = !state.automated; persist(); load();
        root.querySelector('[data-action="automation"]')?.focus();
      });
      const periodRequests = sum(rows, (r) => r.periodUsage.requests);
      const eligible = sum(rows, (r) => r.periodUsage.cacheEligibleInput);
      const cache = eligible ? sum(rows, (r) => r.periodUsage.cached) / eligible : null;
      root.querySelector('[data-role="summary"]').innerHTML = rows.length
        ? `<b>${count(rows.length)}</b> session${rows.length === 1 ? '' : 's'} active · <b>${count(periodRequests)}</b> requests · <b>${tok(sum(rows, (r) => r.periodUsage.input))}</b> input processed${cache == null ? '' : ` · <b>${pct(cache)}</b> from cache`}`
        : '';
      if (!rows.length) {
        body.innerHTML = `<div class="lx-card"><div class="lx-empty"><strong>No sessions in this period</strong>${d.roots === 0 ? 'Lens found no supported agent journal directories.' : 'Widen the period or choose another client.'}</div></div>`;
        return;
      }

      // ---- figures
      const idle = d.idleGapMs || IDLE_GAP;
      const age = (r) => (r.last == null ? Infinity : NOW - r.last);
      const active = rows.filter((r) => age(r) <= idle).length;
      const today = rows.filter((r) => age(r) > idle && age(r) <= DAY).length;
      const earlier = rows.length - active - today;
      const started = rows.filter((r) => r.created != null && (d.periodStart == null || r.created >= d.periodStart)).length;
      const compactions = sum(rows, (r) => r.compactions);
      const compacted = rows.filter((r) => r.compactions > 0).length;
      const inputs = rows.map((r) => r.sumInput);
      const outputs = rows.map((r) => r.sumOutput);
      const colds = rows.map((r) => r.first);
      const actives = rows.map((r) => r.activeMs);
      const rec = recommendation(rows, d.curve || []);
      const kpi = (label, value, note, extra = '', title = '') => `<div class="lx-kpi"${title ? ` title="${esc(title)}"` : ''}><div class="lx-kpi-label">${label}</div><div class="lx-kpi-value">${value}</div><div class="lx-kpi-note">${note}</div>${extra}</div>`;
      const stateBar = `<div class="lx-meter" role="img" aria-label="${active} active, ${today} today, ${earlier} earlier">
          <i style="flex:${active};background:var(--colors-series3)"></i><i style="flex:${today};background:var(--colors-series1)"></i><i style="flex:${earlier};background:var(--colors-structure2)"></i></div>`;

      body.innerHTML = `
        <section class="lx-kpis lx-kpis-fluid" aria-label="Period figures">
          ${kpi('Sessions', count(rows.length), `${count(active)} active now · ${count(started)} started`, stateBar, `Active: a request within the last ${duration(idle)}. Today: within 24 hours. The rest are idle.`)}
          ${kpi('Requests', count(periodRequests), `median ${count(rounded(median(rows.map((r) => r.requests))))} per session`)}
          ${kpi('Input / session', tok(median(inputs)), `mean ${tok(mean(inputs))} · p75 ${tok(quantile(inputs, 0.75))}`, '', 'Provider-reported input summed over each session’s requests, including cache reads')}
          ${kpi('Output / session', tok(median(outputs)), `mean ${tok(mean(outputs))}`)}
          ${kpi('Input / request', tok(median(rows.map(perRequest))), `mean ${tok(mean(rows.map(perRequest)))}`, '', 'Each session’s mean input per request; the median across sessions')}
          ${kpi('Compactions', count(compactions), `${count(compacted)} sessions · ${pct(compacted / rows.length)}`)}
          ${kpi('Cold start', tok(median(colds)), `p25 ${tok(quantile(colds, 0.25))} · p75 ${tok(quantile(colds, 0.75))}`, '', 'First recorded input of each session')}
          ${kpi('Active time', duration(median(actives)), `median per session · mean ${duration(mean(actives))}`, '', `Time between requests, excluding pauses over ${duration(idle)}`)}
        </section>

        <div class="lx-grid">
          <section class="lx-card lx-span-8" aria-labelledby="activity-title">
            <div class="lx-card-head"><h2 id="activity-title">Activity</h2><span class="lx-sub" data-role="activity-sub"></span>
              <div class="lx-card-head-end"><div class="lx-seg" data-role="activity" role="group" aria-label="Activity measure">
                <button type="button" data-value="requests">Requests</button><button type="button" data-value="sessions">Sessions started</button><button type="button" data-value="input">Input</button></div></div></div>
            <div class="lx-chart-host" data-role="activity-chart"></div>
            <div class="lx-chart-foot"><div class="lx-legend" data-role="activity-legend"></div></div>
          </section>
          <section class="lx-card lx-span-4 lx-recommend" aria-labelledby="rec-title">${recommendCard(rec)}</section>
        </div>

        <div class="lx-grid">
          <section class="lx-card lx-span-8" aria-labelledby="curve-title">
            <div class="lx-card-head"><h2 id="curve-title">Context by request number</h2><span class="lx-sub">Reported input at each request · median with p25–p75 · log scale</span></div>
            <div class="lx-chart-host" data-role="curve-chart"></div>
            <div class="lx-chart-foot"><div class="lx-legend"><span><span class="lx-swatch-line lx-swatch-median" aria-hidden="true"></span>Median</span><span><span class="lx-swatch" style="background:var(--colors-chart-area)" aria-hidden="true"></span>Middle half of sessions</span>${rec.requests ? '<span><span class="lx-swatch-line lx-swatch-marker" aria-hidden="true"></span>Recommended length</span>' : ''}</div>
              <div class="lx-secondary">${rec.doubles ? `The median session doubles its cold start by request #${rec.doubles}.` : ''}</div></div>
          </section>
          <section class="lx-card lx-span-4" aria-labelledby="cmp-title">
            <div class="lx-card-head"><h2 id="cmp-title">Compactions per session</h2></div>
            <div data-role="compaction-chart"></div>
            <p class="lx-footnote">${count(compacted)} of ${plural(rows.length, 'session')} compacted at least once; ${count(compactions)} compaction${compactions === 1 ? '' : 's'} in total.</p>
          </section>
        </div>

        <div class="lx-grid">
          <section class="lx-card lx-span-4" aria-labelledby="len-title">
            <div class="lx-card-head"><h2 id="len-title">Session length</h2><span class="lx-sub">Requests per session</span></div>
            <div data-role="length-chart"></div>
            <p class="lx-footnote">Median ${count(rounded(median(rows.map((r) => r.requests))))} · mean ${count(rounded(mean(rows.map((r) => r.requests))))} · p90 ${count(rounded(quantile(rows.map((r) => r.requests), 0.9)))} requests</p>
          </section>
          <section class="lx-card lx-span-4" aria-labelledby="dur-title">
            <div class="lx-card-head"><h2 id="dur-title">Session duration</h2>
              <div class="lx-card-head-end"><div class="lx-seg" data-role="duration" role="group" aria-label="Duration measure"><button type="button" data-value="active">Active</button><button type="button" data-value="wall">Wall clock</button></div></div></div>
            <div data-role="duration-chart"></div>
            <p class="lx-footnote" data-role="duration-note"></p>
          </section>
          <section class="lx-card lx-span-4" aria-labelledby="peak-title">
            <div class="lx-card-head"><h2 id="peak-title">Peak input</h2><span class="lx-sub">Largest request per session</span></div>
            <div data-role="peak-chart"></div>
            <p class="lx-footnote">Median ${tok(median(rows.map((r) => r.peak)))} · mean ${tok(mean(rows.map((r) => r.peak)))} · p90 ${tok(quantile(rows.map((r) => r.peak), 0.9))}</p>
          </section>
        </div>

        <div class="lx-grid">
          <section class="lx-card lx-span-7" aria-labelledby="cold-title">
            <div class="lx-card-head"><h2 id="cold-title">Cold start over time</h2><span class="lx-sub">First recorded input of sessions started in the period · log scale</span></div>
            <div class="lx-chart-host" data-role="cold-chart"></div>
            <div class="lx-chart-foot"><div class="lx-legend" data-role="cold-legend"></div></div>
            <p class="lx-footnote" data-role="cold-note">A resumed, forked or compacted journal can start with earlier context, so its first input is not a clean startup. Compare like with like in the table.</p>
          </section>
          <section class="lx-card lx-span-5" aria-labelledby="harness-title">
            <div class="lx-card-head"><h2 id="harness-title">By Harness version</h2><span class="lx-sub">Recorded sessions only</span></div>
            <div data-role="harness"></div>
          </section>
        </div>

        <div class="lx-grid">
          <section class="lx-card lx-span-7 lx-table-card" aria-labelledby="heavy-title">
            <div class="lx-card-head lx-card-head-pad"><h2 id="heavy-title">Heaviest sessions</h2><span class="lx-sub">By input processed in the period</span></div>
            <div data-role="heavy"></div>
          </section>
          <section class="lx-card lx-span-5 lx-table-card" aria-labelledby="clients-title">
            <div class="lx-card-head lx-card-head-pad"><h2 id="clients-title">By client</h2><span class="lx-sub">Medians per session</span></div>
            <div data-role="clients"></div>
          </section>
        </div>
        <p class="lx-footnote">Lifetime figures (input, output, length, peak, compactions, cold start) describe each whole session active in the period; requests and input processed count only requests timestamped inside it. Counts come from provider usage samples in the index. The recommendation is a guide drawn from your own compactions, not a provider limit.</p>`;

      body.querySelectorAll('[data-role="activity"] button').forEach((b) => b.addEventListener('click', () => { state.activity = b.dataset.value; drawActivity(); }));
      body.querySelectorAll('[data-role="duration"] button').forEach((b) => b.addEventListener('click', () => { state.duration = b.dataset.value; drawDuration(); }));
      renderTables(rows, d);
      drawCharts();
    }

    function recommendCard(rec) {
      if (!rec.requests) {
        return `<div class="lx-card-head"><h2 id="rec-title">Recommended session length</h2></div>
          <div class="lx-rec-figure lx-muted">Not enough compactions</div>
          <p class="lx-secondary">A recommendation needs at least ${RECOMMEND_MIN} sessions that compacted in this period; ${plural(rec.compacted, 'session')} did. Widen the period.</p>
          ${rec.doubles ? `<dl class="lx-rec-facts"><div><dt>Median cold start</dt><dd class="lx-num">${tok(rec.cold)}</dd></div><div><dt>Context doubles by</dt><dd class="lx-num">request #${rec.doubles}</dd></div></dl>` : ''}`;
      }
      return `<div class="lx-card-head"><h2 id="rec-title">Recommended session length</h2><span class="lx-sub">From your compactions</span></div>
        <div class="lx-rec-figure"><span class="lx-num">≈ ${count(rec.requests)}</span> requests${rec.active != null ? `<span class="lx-rec-or">or</span><span class="lx-num">${duration(rec.active)}</span> active` : ''}</div>
        <p class="lx-secondary">Start a fresh session around this point. Three in four of the ${count(rec.compacted)} sessions with a compaction between two requests compacted later; ${pct(rec.shorter)} of all sessions end before it.</p>
        <dl class="lx-rec-facts">
          <div><dt>Requests to first compaction</dt><dd class="lx-num">p25 ${count(rec.requests)} · median ${count(rec.medianRequests)}</dd></div>
          <div><dt>Active time to first compaction</dt><dd class="lx-num">p25 ${duration(rec.active)} · median ${duration(rec.medianActive)}</dd></div>
          ${rec.atRecommended ? `<div><dt>Typical input at #${rec.atRecommended.n}</dt><dd class="lx-num">${tok(rec.atRecommended.median)} · ${(rec.atRecommended.median / rec.cold).toFixed(1)}× cold start</dd></div>` : ''}
          ${rec.doubles ? `<div><dt>Context doubles by</dt><dd class="lx-num">request #${rec.doubles}</dd></div>` : ''}
        </dl>`;
    }

    function activityBuckets() {
      const d = state.data;
      const hourly = state.period === '24h';
      const earliest = Math.min(...d.activity.map((a) => a[0]), ...d.sessions.map((r) => r.created ?? Infinity), NOW);
      const from = d.periodStart ?? earliest;
      const weekly = !hourly && (NOW - from) / DAY > 120;
      const start = hourly ? Math.floor(from / 3600e3) * 3600e3 : weekly ? startOfWeek(from) : startOfDay(from);
      const step = hourly ? (t) => t + 3600e3 : weekly ? nextWeek : nextDay;
      const buckets = [];
      for (let t = start; t <= NOW; t = step(t)) buckets.push({ t, end: step(t), clients: {} });
      const at = (t) => {
        let lo = 0; let hi = buckets.length - 1;
        if (!buckets.length || t < buckets[0].t) return null;
        while (lo < hi) { const mid = (lo + hi + 1) >> 1; if (buckets[mid].t <= t) lo = mid; else hi = mid - 1; }
        return buckets[lo];
      };
      for (const [hour, client, requests, input] of d.activity) {
        const b = at(hour);
        if (!b) continue;
        const c = (b.clients[client] ||= { requests: 0, input: 0, sessions: 0 });
        c.requests += requests; c.input += input;
      }
      for (const r of d.sessions) {
        if (r.created == null || (d.periodStart != null && r.created < d.periodStart)) continue;
        const b = at(r.created);
        if (!b) continue;
        (b.clients[r.client] ||= { requests: 0, input: 0, sessions: 0 }).sessions += 1;
      }
      return { buckets, hourly, weekly };
    }

    function drawActivity() {
      const host = body.querySelector('[data-role="activity-chart"]');
      if (!host) return;
      body.querySelectorAll('[data-role="activity"] button').forEach((b) => b.setAttribute('aria-pressed', b.dataset.value === state.activity));
      const { buckets, hourly, weekly } = activityBuckets();
      const key = state.activity;
      const fmt = key === 'input' ? tok : count;
      const clients = Object.keys(CLIENTS).filter((c) => buckets.some((b) => b.clients[c]?.[key]));
      const name = (b) => (hourly ? `${clock(b.t)}` : weekly ? `Week of ${dayLabel(b.t)}` : dayLabel(b.t));
      const measure = { requests: 'Requests', sessions: 'Sessions started', input: 'Input' }[key];
      const bars = buckets.map((b) => {
        const total = sum(clients, (c) => b.clients[c]?.[key] || 0);
        return {
          label: hourly ? clock(b.t) : dayLabel(b.t),
          segs: clients.map((c) => ({ value: b.clients[c]?.[key] || 0, fill: CLIENTS[c].fill })),
          tip: `<b>${esc(name(b))}</b>${state.data.periodStart != null && b.t < state.data.periodStart ? `<div class="lx-tt-muted">Partial: the period starts at ${esc(stamp(state.data.periodStart))}</div>` : ''}${ttRow(measure.toLowerCase(), fmt(total))}${clients.filter((c) => b.clients[c]?.[key]).map((c) => ttRow(CLIENTS[c].label, fmt(b.clients[c][key]))).join('')}`,
        };
      });
      barChart(host, bars, { height: 220, integer: key !== 'input', format: fmt, label: `${measure} per ${hourly ? 'hour' : weekly ? 'week' : 'day'}`, labelWidth: hourly ? 44 : 52 });
      body.querySelector('[data-role="activity-sub"]').textContent = `${measure} per ${hourly ? 'hour' : weekly ? 'week' : 'day'}${key === 'input' ? ' · provider-reported, including cache' : ''}`;
      const totals = Object.fromEntries(clients.map((c) => [c, sum(buckets, (b) => b.clients[c]?.[key] || 0)]));
      body.querySelector('[data-role="activity-legend"]').innerHTML = clients.map((c) => `<span><span class="lx-swatch" style="background:${CLIENTS[c].fill}" aria-hidden="true"></span>${CLIENTS[c].label} <span class="lx-num lx-muted">${fmt(totals[c])}</span></span>`).join('');
    }

    function drawDuration() {
      const host = body.querySelector('[data-role="duration-chart"]');
      if (!host) return;
      body.querySelectorAll('[data-role="duration"] button').forEach((b) => b.setAttribute('aria-pressed', b.dataset.value === state.duration));
      const rows = state.data.sessions;
      const pick = state.duration === 'active' ? (r) => r.activeMs : (r) => r.span;
      const values = rows.map(pick);
      distribution(host, values, TIME_BUCKETS, state.duration === 'active' ? 'Active time' : 'Wall clock');
      const measured = finite(values).length;
      body.querySelector('[data-role="duration-note"]').textContent = `Median ${duration(median(values))} · mean ${duration(mean(values))} · p90 ${duration(quantile(values, 0.9))}${measured < rows.length ? ` · ${count(rows.length - measured)} without a measurement` : ''}`;
    }

    function drawCharts() {
      const d = state.data;
      const rows = d.sessions;
      drawActivity();
      drawDuration();
      distribution(body.querySelector('[data-role="length-chart"]'), rows.map((r) => r.requests), LENGTH_BUCKETS, 'Requests');
      distribution(body.querySelector('[data-role="peak-chart"]'), rows.map((r) => r.peak), PEAK_BUCKETS, 'Peak');
      distribution(body.querySelector('[data-role="compaction-chart"]'), rows.map((r) => r.compactions), COMPACTION_BUCKETS, 'Compactions');
      const rec = recommendation(rows, d.curve || []);
      const curveHost = body.querySelector('[data-role="curve-chart"]');
      if ((d.curve || []).length > 1) {
        curveChart(curveHost, d.curve, {
          label: 'Reported input by request number',
          marker: rec.requests ? { n: rec.requests, label: `recommended ≈ #${rec.requests}` } : null,
          tip: (p) => `<b>Request #${p.n}</b>${ttRow('median', tok(p.median))}${ttRow('p25–p75', `${tok(p.p25)}–${tok(p.p75)}`)}${ttRow('sessions reaching it', count(p.sessions))}`,
        });
      } else curveHost.innerHTML = '<div class="lx-empty">Fewer than three sessions have two requests.</div>';
      const fresh = rows.filter((r) => r.first > 0 && r.created != null && (d.periodStart == null || r.created >= d.periodStart));
      const days = new Map();
      for (const r of fresh) { const day = startOfDay(r.created); days.set(day, (days.get(day) || []).concat(r.first)); }
      const trend = [...days.entries()].sort((a, b) => a[0] - b[0]).map(([day, list]) => ({ t: Math.max(d.periodStart ?? day, Math.min(NOW, day + DAY / 2)), v: median(list) }));
      const points = fresh.map((r) => ({
        t: r.created, v: r.first, fill: CLIENTS[r.client]?.fill || 'var(--colors-ink-muted)', href: sessionHref(r),
        tip: `<b>${esc(clip(r.name, 48))}</b><div class="lx-tt-muted">${esc(CLIENTS[r.client]?.label || r.client)} · ${esc(stamp(r.created))}</div>${ttRow('first input', count(r.first))}${r.harness ? ttRow('harness', esc(r.harness)) : ''}${ttRow('requests', count(r.requests))}`,
      }));
      const coldHost = body.querySelector('[data-role="cold-chart"]');
      if (points.length) {
        const from = d.periodStart ?? Math.min(...points.map((p) => p.t));
        timeScatter(coldHost, points, {
          from, to: NOW, trend, label: 'First recorded input per session over time',
          markers: (d.harness || []).map((h) => ({ t: h.firstLaunch, label: harnessShort(h.label), title: `Harness ${h.label} · first recorded launch ${stamp(h.firstLaunch)} · ${plural(h.launches, 'launch', 'launches')}` })),
        });
        const shown = [...new Set(rows.map((r) => r.client))].filter((c) => CLIENTS[c]);
        body.querySelector('[data-role="cold-legend"]').innerHTML = shown.map((c) => `<span><span class="lx-swatch" style="background:${CLIENTS[c].fill};border-radius:50%" aria-hidden="true"></span>${CLIENTS[c].label}</span>`).join('')
          + (trend.length > 1 ? '<span><span class="lx-swatch-line lx-swatch-trend" aria-hidden="true"></span>Daily median</span>' : '')
          + ((d.harness || []).length ? '<span><span class="lx-swatch-line lx-swatch-marker" aria-hidden="true"></span>First recorded launch of a Harness version</span>' : '');
      } else coldHost.innerHTML = '<div class="lx-empty">No session with a dated first request started in this period.</div>';
    }

    function renderTables(rows, d) {
      // By Harness version: recorded sessions grouped by their launch label.
      const order = new Map((d.harness || []).map((h, i) => [h.label, i]));
      const groups = new Map();
      for (const r of rows) if (r.harness) (groups.get(r.harness) || groups.set(r.harness, []).get(r.harness)).push(r);
      const labels = [...groups.keys()].sort((a, b) => (order.get(a) ?? 1e9) - (order.get(b) ?? 1e9) || a.localeCompare(b));
      let previous = null;
      const harnessRows = labels.map((label) => {
        const list = groups.get(label);
        const cold = median(list.map((r) => r.first));
        const change = previous && cold != null ? (cold - previous) / previous : null;
        previous = cold ?? previous;
        const small = list.length < 3;
        return `<tr${small ? ' class="lx-row-quiet"' : ''}><td class="lx-mono" title="${esc(label)}">${esc(harnessShort(label))}</td>
          <td class="lx-num lx-right">${count(list.length)}</td>
          <td class="lx-num lx-right">${tok(cold)}${change == null ? '' : ` <span class="lx-delta-chip">${change > 0 ? '+' : change < 0 ? '−' : '±'}${Math.abs(Math.round(change * 100))}%</span>`}</td>
          <td class="lx-num lx-right">${tok(median(list.map(perRequest)))}</td>
          <td class="lx-num lx-right">${count(rounded(median(list.map((r) => r.requests))))}</td>
          <td class="lx-num lx-right">${pct(list.filter((r) => r.compactions).length / list.length)}</td></tr>`;
      }).join('');
      const unlabelled = rows.filter((r) => !r.harness).length;
      body.querySelector('[data-role="harness"]').innerHTML = labels.length
        ? `<div class="lx-table-scroll"><table class="lx-table lx-static lx-compact"><thead><tr><th scope="col">Harness</th><th scope="col" class="lx-right">Sessions</th><th scope="col" class="lx-right" title="Median first recorded input; change against the previous version">Cold start</th><th scope="col" class="lx-right" title="Median of each session's mean input per request">Input / req</th><th scope="col" class="lx-right">Requests</th><th scope="col" class="lx-right">Compacted</th></tr></thead><tbody>${harnessRows}</tbody></table></div>
          <p class="lx-footnote">Medians per session. ${count(unlabelled)} session${unlabelled === 1 ? '' : 's'} without a recorded Harness label are not grouped. Versions with fewer than three sessions are muted.</p>`
        : `<div class="lx-empty"><strong>No recorded Harness labels</strong>Sessions started with <span class="lx-mono">lens -- claude</span> or <span class="lx-mono">lens -- codex</span> carry the Harness version of their launch.</div>`;

      const heavy = [...rows].sort((a, b) => b.periodUsage.input - a.periodUsage.input).slice(0, 8);
      body.querySelector('[data-role="heavy"]').innerHTML = `<div class="lx-table-scroll"><table class="lx-table lx-compact" aria-label="Heaviest sessions"><thead><tr><th scope="col">Session</th><th scope="col">Client</th><th scope="col" class="lx-right">Requests</th><th scope="col" class="lx-right">Input in period</th><th scope="col" class="lx-right">Input / req</th><th scope="col" class="lx-right">Peak</th><th scope="col" class="lx-right">Compactions</th></tr></thead>
        <tbody>${heavy.map((r) => `<tr data-href="${esc(sessionHref(r))}"><td class="lx-queue-name"><a href="${esc(sessionHref(r))}">${esc(clip(r.name, 60))}</a><span class="lx-row-meta">${esc(shortPath(r.project))} · <span class="lx-mono">${esc(r.short)}</span></span></td>
          <td>${clientBadge(r.client)}</td><td class="lx-num lx-right">${count(r.periodUsage.requests)}</td><td class="lx-num lx-right">${tok(r.periodUsage.input)}</td>
          <td class="lx-num lx-right">${tok(perRequest(r))}</td><td class="lx-num lx-right">${tok(r.peak)}</td><td class="lx-num lx-right">${r.compactions ? count(r.compactions) : '<span class="lx-muted">0</span>'}</td></tr>`).join('')}</tbody></table></div>`;

      const clients = Object.keys(CLIENTS).filter((c) => rows.some((r) => r.client === c));
      body.querySelector('[data-role="clients"]').innerHTML = `<div class="lx-table-scroll"><table class="lx-table lx-static lx-compact"><thead><tr><th scope="col">Client</th><th scope="col" class="lx-right">Sessions</th><th scope="col" class="lx-right">Input</th><th scope="col" class="lx-right">Cold start</th><th scope="col" class="lx-right">Requests</th><th scope="col" class="lx-right">Compacted</th></tr></thead>
        <tbody>${clients.map((c) => { const list = rows.filter((r) => r.client === c); return `<tr><td>${clientBadge(c)}</td><td class="lx-num lx-right">${count(list.length)}</td><td class="lx-num lx-right">${tok(median(list.map((r) => r.sumInput)))}</td><td class="lx-num lx-right">${tok(median(list.map((r) => r.first)))}</td><td class="lx-num lx-right">${count(rounded(median(list.map((r) => r.requests))))}</td><td class="lx-num lx-right">${pct(list.filter((r) => r.compactions).length / list.length)}</td></tr>`; }).join('')}</tbody></table></div>`;
      body.querySelectorAll('tr[data-href]').forEach((tr) => tr.addEventListener('click', (e) => {
        if (e.target.closest('a') || getSelection()?.toString()) return;
        location.href = tr.dataset.href;
      }));
    }

    root.querySelectorAll('[data-role="period"] button').forEach((b) => b.addEventListener('click', () => { state.period = b.dataset.value; persist(); load(); }));
    root.querySelectorAll('[data-role="client"] button').forEach((b) => b.addEventListener('click', () => { state.client = b.dataset.value; persist(); load(); }));
    let resizeFrame = 0;
    window.addEventListener('resize', () => {
      cancelAnimationFrame(resizeFrame);
      resizeFrame = requestAnimationFrame(() => { if (state.data?.sessions.length) drawCharts(); });
    });
    persist();
    load();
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
  const ctxSwatch = (cat) => (CTX[cat].fill === 'hatch' ? hatchSwatch
    : CTX[cat].fill === 'free' ? '<span class="lx-swatch lx-cell-free" aria-hidden="true"></span>'
      : `<span class="lx-swatch" style="background:${CTX[cat].fill}" aria-hidden="true"></span>`);

  function hydrateV2(d) {
    const turnPrompt = (t) => (t > 0 && d.turns[t - 1] ? d.turns[t - 1].prompt : (d.membership === 'unavailable' ? 'Prompt unavailable' : 'Before the first recorded prompt'));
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
    const byKey = new Map(reqs.map((q) => [q.key, q]));
    return {
      ...d, requests: reqs, peak, iterations, shapes: d.shapes || [], followups, followupsAt, byKey,
      pendingFollowups: d.pendingFollowups || [], gaps: d.gaps || {}, startup: d.startup || { groups: [] },
    };
  }

  // Session: one browser tab with Context and Timing views. The selected
  // request travels as its stable key (`request`), the view as `view`.
  function sessionPage(root) {
    applyTheme();
    // Board frames name their synthetic session and view on the root; the
    // served page always takes them from the URL.
    const id = params.get('id') || (fixture && root.dataset.boardSession) || '';
    const view = params.get('view') || (fixture && root.dataset.boardView);
    const state = {
      s: null, key: null, view: ['timing', 'summary'].includes(view) ? view : 'context',
      itMetric: 'input', itAll: false, summary: null,
      mode: 'input', open: new Set(), openReq: new Set(), expanded: new Set(['result']),
      ctx: new Map(), timing: null, timingFilter: 'all', notice: null, staleRetry: false,
    };
    root.innerHTML = `${topbar(`<span aria-hidden="true">/</span><span class="lx-current" data-role="crumb">${esc(id || 'Session')}</span>`, 'session')}
      <main class="lx-page lx-session-page" data-role="body">${loading('the session')}</main>`;
    root.querySelector('[data-role="back"]').setAttribute('href', listHref(id));
    const body = root.querySelector('[data-role="body"]');
    let loadId = 0;
    let timingId = 0;

    const current = () => state.s?.byKey.get(state.key) || null;
    const requestHref = (key) => link('session.html', { id: state.s.id, request: key });
    const viewHref = (view) => link('session.html', { id: state.s?.id || id, request: state.key, view: view === 'context' ? null : view });
    const reqLink = (key, n) => `<a href="${esc(requestHref(key))}" data-key="${esc(key)}">#${n}</a>`;
    const defaultKey = (s) => (s.largestRise && s.byKey.has(s.largestRise.key) ? s.largestRise.key : s.peak.key);

    async function load() {
      const token = ++loadId;
      if (!id) { status(root, ''); body.innerHTML = failure({ code: 'session-id-required' }); return; }
      status(root, 'Reading the journal…');
      try {
        const raw = await source.session(id);
        if (token !== loadId) return;
        accept(raw);
      } catch (error) {
        if (token !== loadId) return;
        if (state.s) {
          status(root, 'Refresh failed · showing earlier results', false);
          showNotice(`Refresh failed: ${error.message}. This view shows the last successful read; use Refresh to try again.`, 'error');
        } else {
          status(root, 'Load failed', false);
          body.innerHTML = failure(error);
        }
        return;
      }
      if (state.view === 'timing') loadTiming();
    }
    bindTopbar(root, load);

    function accept(raw) {
      NOW = raw.now || Date.now();
      const s = hydrateV2(raw);
      const previous = state.s;
      if (previous?.revision !== s.revision) state.ctx.clear();
      state.s = s;
      document.title = `Lens · ${s.name}`;
      root.querySelector('[data-role="crumb"]').textContent = s.name;
      root.querySelector('[data-role="back"]').setAttribute('href', listHref(s.id));
      root.querySelector('[data-role="home"]').setAttribute('href', listHref(s.id));
      state.notice = null;
      if (!s.requests.length) {
        state.key = null;
        status(root, 'No recorded usage', false);
        renderShell();
        return;
      }
      let wanted = state.key || params.get('request');
      if (!wanted && params.get('n')) wanted = s.requests[Number(params.get('n')) - 1]?.key;
      const found = wanted && s.byKey.has(wanted);
      if (wanted && !found) {
        state.notice = {
          text: previous
            ? 'The selected request is no longer in this journal revision. Showing the largest rise instead.'
            : 'The linked request is not in this journal. Showing the largest rise instead.',
          tone: 'warn',
        };
      }
      state.key = found ? wanted : defaultKey(s);
      const q = current();
      state.open.add(q.turn);
      state.openReq.add(q.n);
      saveParams({ request: state.key, n: null });
      status(root, s.gaps.unavailable ? 'Tool evidence unavailable' : `Journal read · ${clock(NOW)}`, !s.gaps.unavailable);
      renderShell();
    }

    function showNotice(text, tone = 'warn') {
      state.notice = text ? { text, tone } : null;
      renderNotice();
    }
    function renderNotice() {
      const host = body.querySelector('[data-role="notice"]');
      if (!host) return;
      const n = state.notice;
      host.innerHTML = n ? `<div class="lx-notice lx-notice-${n.tone}" role="status">${ICON.warn}<span>${esc(n.text)}</span>
        <button class="lx-btn lx-btn-quiet" type="button" data-action="dismiss" aria-label="Dismiss">×</button></div>` : '';
    }

    function renderShell() {
      const { s } = state;
      body.innerHTML = `<div class="lx-header lx-session-head"><div>
          <h1>${esc(s.name)}</h1>
          <div class="lx-meta">${clientBadge(s.client)}${recordingBadge(s.recordingStatus)}
            <span class="lx-mono" title="Latest logged model">${esc(s.model || 'Model unavailable')}</span>
            <span><span class="lx-label">Project</span><span class="lx-mono lx-wrap">${esc(s.project)}</span></span>
            <span><span class="lx-label">ID</span><span class="lx-mono">${esc(s.short)}</span><button class="lx-btn lx-btn-quiet lx-icon" type="button" data-action="copy" aria-label="Copy the full session ID" title="Copy the full session ID">${ICON.copy}</button></span>
            <span><span class="lx-label">Created</span>${stamp(s.created)}</span>
            <span><span class="lx-label">Journal span</span>${duration(s.span)}</span>
            ${s.peak ? `<span><span class="lx-label">Peak</span><span class="lx-num">${count(s.peak.input)}</span> at ${reqLink(s.peak.key, s.peak.n)}</span>` : ''}
          </div></div></div>
        <nav class="lx-tabs" aria-label="Session views">
          <a href="${esc(viewHref('context'))}" data-view="context"${state.view === 'context' ? ' aria-current="page"' : ''}>Context</a>
          <a href="${esc(viewHref('summary'))}" data-view="summary"${state.view === 'summary' ? ' aria-current="page"' : ''}>Summary</a>
          <a href="${esc(viewHref('timing'))}" data-view="timing"${state.view === 'timing' ? ' aria-current="page"' : ''}>Timing</a>
          <span class="lx-tabs-end">${count(s.requests.length)} requests · ${count(s.iterations.length)} iterations · ${s.observedCompactions ? `${count(s.observedCompactions)} compaction${s.observedCompactions === 1 ? '' : 's'} observed` : 'no compaction observed'}</span>
        </nav>
        <div data-role="notice"></div>
        <div data-role="view" class="lx-view"></div>`;
      renderNotice();
      renderView();
    }

    function renderView() {
      if (state.view === 'timing') { renderTiming(); return; }
      if (state.view === 'summary') { renderSummary(); return; }
      if (!state.s.requests.length) {
        body.querySelector('[data-role="view"]').innerHTML = '<div class="lx-card"><div class="lx-empty"><strong>No recorded model requests yet</strong>The journal has no usage sample. Use Refresh after the client sends a request.</div></div>';
        return;
      }
      renderContext();
    }

    function switchView(view, focusTab = true) {
      if (view === state.view) return;
      state.view = view;
      saveParams({ view: view === 'context' ? null : view });
      renderShell();
      if (view === 'timing') loadTiming();
      if (focusTab) body.querySelector(`.lx-tabs [data-view="${view}"]`)?.focus();
    }

    // ------------------------------------------------------------ summary
    // The whole session on one page: lifetime figures, the context curve with
    // its compactions, what each iteration cost and did, tool use, repeated
    // calls, skills and instruction reads, and the pacing of requests.
    // Shell calls are labelled by program only (`Bash · git`, Codex
    // `exec ↳ sed`), so two calls with one label can run different commands:
    // they are not repeats.
    const SHELL = /^(Bash|Shell|shell|shell_command|exec|exec_command|run_shell_command|run_terminal_command|Terminal)$/;
    const subjectOf = (c) => c.description.replace(/^[^·↳]*[·↳]\s*/, '');
    const targeted = (c) => c.description && c.description !== c.tool && !SHELL.test(c.tool);
    const INSTRUCTION = /(^|[\/\s·])(AGENTS|CLAUDE|SKILL|BUSINESS|DESIGN|GEMINI|QWEN)\.md\b|\/guides\/|\/skills\/|\.vibe\/kernel\/|ROUTING\.md/i;
    const PACING_BUCKETS = [
      { label: '≤5s', max: 5e3 }, { label: '5–15s', max: 15e3 }, { label: '15–30s', max: 30e3 }, { label: '30s–1m', max: 60e3 },
      { label: '1–2m', max: 120e3 }, { label: '2–5m', max: 300e3 }, { label: '5–15m', max: 900e3 }, { label: 'idle', max: null },
    ];
    const ITERATION_METRICS = {
      input: { label: 'Input processed', value: (it) => it.inputSum, format: tok, integer: false },
      requests: { label: 'Requests', value: (it) => it.requests.length, format: count, integer: true },
      calls: { label: 'Tool calls', value: (it) => it.calls, format: count, integer: true },
      growth: { label: 'Context growth', value: (it) => Math.max(0, it.growthEnd), format: tok, integer: false },
      active: { label: 'Active time', value: (it) => it.active || 0, format: duration, integer: false },
    };

    function sessionSummary(s) {
      const reqs = s.requests;
      const calls = reqs.flatMap((q) => q.issued.map((c) => ({ ...c, n: q.n, key: q.key })));
      const gaps = [];
      for (let i = 1; i < reqs.length; i++) if (reqs[i].at != null && reqs[i - 1].at != null && reqs[i].at >= reqs[i - 1].at) gaps.push(reqs[i].at - reqs[i - 1].at);
      const compactions = reqs.filter((q) => q.n > 1 && q.segmentStart).map((q) => {
        const before = reqs[q.n - 2];
        return { n: q.n, key: q.key, beforeN: before.n, beforeKey: before.key, before: before.input, after: q.input, at: q.at, window: before.window };
      });
      const iterations = s.iterations.map((it) => {
        const tools = new Map();
        for (const q of it.requests) for (const c of q.issued) tools.set(c.tool, (tools.get(c.tool) || 0) + 1);
        const previous = reqs[it.first.n - 2];
        return {
          ...it,
          inputSum: sum(it.requests, (q) => q.input),
          outputSum: sum(it.requests, (q) => q.output || 0),
          calls: sum(it.requests, (q) => q.issued.length),
          tools: [...tools.entries()].sort((a, b) => b[1] - a[1]),
          active: activeTime(it.requests),
          wall: it.last.at != null && it.first.at != null ? it.last.at - it.first.at : null,
          startInput: previous ? previous.input : null,
          growthEnd: previous ? it.last.input - previous.input : it.last.input,
          compacted: it.requests.some((q) => q.n > 1 && q.segmentStart),
        };
      });
      return { reqs, calls, gaps, compactions, iterations, active: activeTime(reqs) };
    }

    function renderSummary() {
      const { s } = state;
      const host = body.querySelector('[data-role="view"]');
      if (!s.requests.length) {
        host.innerHTML = '<div class="lx-card"><div class="lx-empty"><strong>No recorded model requests yet</strong>The journal has no usage sample. Use Refresh after the client sends a request.</div></div>';
        return;
      }
      const z = sessionSummary(s);
      state.summary = z;
      const inputs = z.reqs.map((q) => q.input);
      const outputs = z.reqs.map((q) => q.output || 0);
      const cap = s.peak.window;
      const freed = sum(z.compactions, (c) => Math.max(0, c.before - c.after));
      const distinct = new Set(z.calls.map((c) => c.tool)).size;
      const named = z.calls.filter(targeted);
      const repeatCount = new Map();
      for (const c of named) repeatCount.set(c.description, (repeatCount.get(c.description) || 0) + 1);
      const repeated = [...repeatCount.values()].filter((v) => v > 1).reduce((t, v) => t + v - 1, 0);
      const kpi = (label, value, note, title = '') => `<div class="lx-kpi"${title ? ` title="${esc(title)}"` : ''}><div class="lx-kpi-label">${label}</div><div class="lx-kpi-value">${value}</div><div class="lx-kpi-note">${note}</div></div>`;
      host.innerHTML = `
        <section class="lx-kpis lx-kpis-fluid" aria-label="Session figures">
          ${kpi('Requests', count(z.reqs.length), `${plural(s.iterations.length, 'iteration')} · ${count(rounded(z.reqs.length / Math.max(1, s.iterations.length)))} per iteration`)}
          ${kpi('Input processed', tok(sum(inputs, (v) => v)), 'provider-reported, including cache', 'The sum of reported input over every request: what the session sent in total')}
          ${kpi('Input / request', tok(median(inputs)), `mean ${tok(mean(inputs))}`)}
          ${kpi('Output', tok(sum(outputs, (v) => v)), `median ${tok(median(outputs))} per request`)}
          ${kpi('Peak', tok(s.peak.input), cap ? `${pct(s.peak.input / cap)} of ${tok(cap)} at #${s.peak.n}` : `at request #${s.peak.n}`)}
          ${kpi('Compactions', count(s.observedCompactions), z.compactions.length ? `~${tok(freed)} freed in total` : 'none observed')}
          ${kpi('Active time', duration(z.active), `journal span ${duration(s.span)}`, `Time between requests, excluding pauses over ${duration(IDLE_GAP)}`)}
          ${kpi('Tool calls', count(z.calls.length), `${plural(distinct, 'tool')} · ${count(repeated)} repeated targets`, 'A repeat is a second call of the same tool on the same file or target; shell calls are excluded because their labels name only the program')}
        </section>

        <div class="lx-grid">
          <section class="lx-card lx-span-8" aria-labelledby="sum-chart-title">
            <div class="lx-card-head"><h2 id="sum-chart-title">Context over the session</h2><span class="lx-sub">Reported input per request · iterations shaded · click a request to inspect it</span></div>
            <div class="lx-chart-host" data-role="summary-chart"></div>
          </section>
          <section class="lx-card lx-span-4" aria-labelledby="sum-cmp-title">
            <div class="lx-card-head"><h2 id="sum-cmp-title">Compactions</h2><span class="lx-sub">Input before → after</span></div>
            <div data-role="summary-compactions"></div>
          </section>
        </div>

        <section class="lx-card" aria-labelledby="sum-it-title">
          <div class="lx-card-head"><h2 id="sum-it-title">Iterations</h2><span class="lx-sub">One bar per prompt and the requests it started · click to open its last request</span>
            <div class="lx-card-head-end"><div class="lx-seg" data-role="it-metric" role="group" aria-label="Iteration measure">${Object.entries(ITERATION_METRICS).map(([k, m]) => `<button type="button" data-value="${k}">${m.label}</button>`).join('')}</div></div></div>
          <div class="lx-chart-host" data-role="it-chart"></div>
          <div class="lx-chart-foot"><div class="lx-legend"><span><span class="lx-swatch" style="background:var(--colors-series1)" aria-hidden="true"></span>Iteration</span><span><span class="lx-swatch" style="background:var(--colors-ink-secondary)" aria-hidden="true"></span>Iteration with a compaction</span><span><span class="lx-swatch lx-swatch-sel" aria-hidden="true"></span>Holds the selected request</span></div></div>
          <div data-role="it-table"></div>
        </section>

        <div class="lx-grid">
          <section class="lx-card lx-span-7" aria-labelledby="sum-tools-title">
            <div class="lx-card-head"><h2 id="sum-tools-title">Tools</h2><span class="lx-sub">Calls issued · ~ estimated visible result text</span></div>
            <div data-role="summary-tools"></div>
          </section>
          <section class="lx-card lx-span-5" aria-labelledby="sum-rep-title">
            <div class="lx-card-head"><h2 id="sum-rep-title">Repeated calls</h2><span class="lx-sub">The same tool and target more than once</span></div>
            <div data-role="summary-repeats"></div>
          </section>
        </div>

        <div class="lx-grid">
          <section class="lx-card lx-span-7" aria-labelledby="sum-pace-title">
            <div class="lx-card-head"><h2 id="sum-pace-title">Request pacing</h2><span class="lx-sub">Time between consecutive requests</span></div>
            <div data-role="summary-pacing"></div>
            <p class="lx-footnote" data-role="pacing-note"></p>
          </section>
          <section class="lx-card lx-span-5" aria-labelledby="sum-skill-title">
            <div class="lx-card-head"><h2 id="sum-skill-title">Skills and instructions</h2><span class="lx-sub">Skill calls and reads of rule files</span></div>
            <div data-role="summary-skills"></div>
          </section>
        </div>`;
      host.querySelectorAll('[data-role="it-metric"] button').forEach((b) => b.addEventListener('click', () => { state.itMetric = b.dataset.value; drawIterations(); }));
      renderSummaryTables();
      drawSummaryCharts();
    }

    function drawSummaryCharts() {
      const { s } = state;
      const host = body.querySelector('[data-role="summary-chart"]');
      if (!host) return;
      stepChart(host, s, s.peak.n, false, (n) => select(s.requests[n - 1].key, { focus: 'chart' }));
      drawIterations();
      const z = state.summary;
      const pace = body.querySelector('[data-role="summary-pacing"]');
      if (z.gaps.length) {
        distribution(pace, z.gaps, PACING_BUCKETS.map((b) => (b.max == null ? { ...b, fill: 'var(--colors-structure2)' } : b)), 'Pause', 'pauses');
        const idle = z.gaps.filter((g) => g > IDLE_GAP).length;
        body.querySelector('[data-role="pacing-note"]').textContent = `Median ${elapsed(median(z.gaps))} · p90 ${elapsed(quantile(z.gaps, 0.9))} between requests · ${plural(idle, 'idle pause')} over ${duration(IDLE_GAP)}. A pause includes model time, tool execution and waiting for you.`;
      } else pace.innerHTML = '<div class="lx-empty">Fewer than two dated requests.</div>';
    }

    function drawIterations() {
      const host = body.querySelector('[data-role="it-chart"]');
      if (!host) return;
      const metric = ITERATION_METRICS[state.itMetric] ? state.itMetric : 'input';
      body.querySelectorAll('[data-role="it-metric"] button').forEach((b) => b.setAttribute('aria-pressed', b.dataset.value === metric));
      const m = ITERATION_METRICS[metric];
      const its = state.summary.iterations;
      const q = current();
      const bars = its.map((it) => ({
        label: it.turn ? `${it.turn}` : '·',
        segs: [{ value: m.value(it), fill: it.compacted ? 'var(--colors-ink-secondary)' : 'var(--colors-series1)' }],
        key: it.last.key,
        tip: `<b>Iteration ${it.turn || '—'}</b> · #${it.first.n}–#${it.last.n}<div class="lx-tt-muted">${esc(clip(it.prompt, 60))}</div>${ttRow('requests', count(it.requests.length))}${ttRow('input processed', tok(it.inputSum))}${ttRow('context', `${tok(it.startInput ?? it.first.input)} → ${tok(it.last.input)}`)}${ttRow('tool calls', count(it.calls))}${it.tools.length ? ttRow('top tools', esc(it.tools.slice(0, 3).map(([t, n]) => `${t} ×${n}`).join(', '))) : ''}${ttRow('active', duration(it.active))}${it.compacted ? ttRow('compaction', 'inside this iteration') : ''}${it.followups ? ttRow('follow-ups', count(it.followups)) : ''}`,
      }));
      barChart(host, bars, {
        height: 180, integer: m.integer, format: m.format, labelWidth: 28, label: `${m.label} per iteration`,
        selected: its.findIndex((it) => it.requests.includes(q)),
        onClick: (bar) => select(bar.key, { focus: 'change' }),
      });
    }

    function renderSummaryTables() {
      const { s } = state;
      const z = state.summary;
      const cmp = body.querySelector('[data-role="summary-compactions"]');
      if (z.compactions.length) {
        const top = Math.max(...z.compactions.map((c) => c.before));
        cmp.innerHTML = `<div class="lx-cmp-list">${z.compactions.map((c) => `<div class="lx-cmp-row">
            <div class="lx-cmp-head">${reqLink(c.beforeKey, c.beforeN)} → ${reqLink(c.key, c.n)} <span class="lx-muted">${clock(c.at)}</span><span class="lx-num lx-right">${c.before ? `−${pct((c.before - c.after) / c.before)}` : ''}</span></div>
            <div class="lx-cmp-bars" role="img" aria-label="${count(c.before)} before, ${count(c.after)} after"><span class="lx-cmp-before" style="width:${(c.before / top * 100).toFixed(1)}%"></span><span class="lx-cmp-after" style="width:${(c.after / top * 100).toFixed(1)}%"></span></div>
            <div class="lx-cmp-nums lx-num"><span>${count(c.before)}</span><span class="lx-muted">→</span><span>${count(c.after)}</span>${c.window ? `<span class="lx-muted">${pct(c.before / c.window)} of window before</span>` : ''}</div>
          </div>`).join('')}</div>
          ${s.observedCompactions > z.compactions.length ? `<p class="lx-footnote">${plural(s.observedCompactions - z.compactions.length, 'compaction')} without a request on both sides ${s.observedCompactions - z.compactions.length === 1 ? 'is' : 'are'} counted but not drawn.</p>` : ''}`;
      } else {
        cmp.innerHTML = `<div class="lx-empty"><strong>No compaction</strong>${s.observedCompactions ? `${plural(s.observedCompactions, 'compaction')} observed without a request on both sides.` : `The context grew to ${tok(s.peak.input)}${s.peak.window ? `, ${pct(s.peak.input / s.peak.window)} of the window` : ''}, without a compaction.`}</div>`;
      }

      // Iteration table, chronological like the chart.
      const its = z.iterations;
      const shown = state.itAll ? its : its.slice(0, 30);
      body.querySelector('[data-role="it-table"]').innerHTML = `<div class="lx-table-scroll"><table class="lx-table lx-compact lx-it-table" aria-label="Iterations">
        <thead><tr><th scope="col">#</th><th scope="col">Prompt</th><th scope="col" class="lx-right">Requests</th><th scope="col" class="lx-right">Active</th><th scope="col">Tools</th><th scope="col" class="lx-right">Context</th><th scope="col" class="lx-right">Input processed</th><th scope="col" class="lx-right">Output</th></tr></thead>
        <tbody>${shown.map((it) => `<tr data-key="${esc(it.last.key)}"><td class="lx-num">${it.turn || '·'}</td>
          <td class="lx-it-prompt"><a href="${esc(requestHref(it.last.key))}" data-key="${esc(it.last.key)}">${esc(clip(it.prompt, 90))}</a><span class="lx-row-meta lx-mono">#${it.first.n}–#${it.last.n} · ${clock(it.first.at)}${it.followups ? ` · ${plural(it.followups, 'follow-up')}` : ''}${it.compacted ? ' · <span class="lx-tag lx-tag-boundary">compacted</span>' : ''}</span></td>
          <td class="lx-num lx-right">${count(it.requests.length)}</td><td class="lx-num lx-right">${duration(it.active)}</td>
          <td class="lx-it-tools">${it.tools.length ? it.tools.slice(0, 4).map(([t, n]) => `<span class="lx-chip">${esc(t)} <b>${n}</b></span>`).join('') + (it.tools.length > 4 ? `<span class="lx-muted">+${it.tools.length - 4}</span>` : '') : '<span class="lx-muted">none</span>'}</td>
          <td class="lx-num lx-right">${tok(it.startInput ?? it.first.input)} → ${tok(it.last.input)}${it.growth != null ? `<span class="lx-row-meta">${signed(it.growth)}</span>` : ''}</td>
          <td class="lx-num lx-right">${tok(it.inputSum)}</td><td class="lx-num lx-right">${tok(it.outputSum)}</td></tr>`).join('')}</tbody></table></div>
        ${its.length > shown.length ? `<div class="lx-more"><button class="lx-btn" type="button" data-action="it-all">Show all ${count(its.length)} iterations</button></div>` : ''}`;
      body.querySelector('[data-action="it-all"]')?.addEventListener('click', () => { state.itAll = true; renderSummaryTables(); });
      body.querySelectorAll('.lx-it-table tbody tr[data-key]').forEach((tr) => tr.addEventListener('click', (e) => {
        if (e.target.closest('a') || getSelection()?.toString()) return;
        select(tr.dataset.key, { focus: 'change' });
      }));

      // Tools by calls, with estimated result text.
      const tools = new Map();
      for (const c of z.calls) {
        const t = tools.get(c.tool) || { tool: c.tool, calls: 0, result: 0, args: 0, max: 0, sized: 0 };
        t.calls += 1;
        if (c.resultTokens != null) { t.result += c.resultTokens; t.sized += 1; t.max = Math.max(t.max, c.resultTokens); }
        if (c.argumentTokens != null) t.args += c.argumentTokens;
        tools.set(c.tool, t);
      }
      const toolRows = [...tools.values()].sort((a, b) => b.calls - a.calls || b.result - a.result);
      body.querySelector('[data-role="summary-tools"]').innerHTML = toolRows.length
        ? `<div class="lx-table-scroll"><table class="lx-table lx-static lx-compact"><thead><tr><th scope="col">Tool</th><th scope="col">Calls</th><th scope="col" class="lx-right">~Result text</th><th scope="col" class="lx-right">~Largest</th><th scope="col" class="lx-right">~Arguments</th></tr></thead>
          <tbody>${toolRows.slice(0, 14).map((t) => `<tr><td class="lx-mono lx-ellipsis" title="${esc(t.tool)}">${esc(clip(t.tool, 42))}</td>
            <td class="lx-bar-cell"><span class="lx-hbar"><i style="width:${(t.calls / toolRows[0].calls * 100).toFixed(1)}%;background:var(--colors-series2)"></i></span><span class="lx-num">${count(t.calls)}</span></td>
            <td class="lx-num lx-right">${t.sized ? est(t.result) : '—'}</td><td class="lx-num lx-right">${t.sized ? est(t.max) : '—'}</td><td class="lx-num lx-right">${est(t.args)}</td></tr>`).join('')}</tbody></table></div>
          ${toolRows.length > 14 ? `<p class="lx-footnote">${plural(toolRows.length - 14, 'more tool')} with fewer calls.</p>` : ''}`
        : `<div class="lx-empty">${s.gaps.unavailable ? 'Tool evidence is unavailable for this journal.' : 'No tool calls recorded.'}</div>`;

      // Repeated calls: the same named target more than once.
      const repeats = new Map();
      for (const c of z.calls) {
        if (!targeted(c)) continue;
        const r = repeats.get(c.description) || { label: c.description, calls: [], result: 0 };
        r.calls.push(c);
        r.result += c.resultTokens || 0;
        repeats.set(c.description, r);
      }
      const repeatRows = [...repeats.values()].filter((r) => r.calls.length > 1).sort((a, b) => b.calls.length - a.calls.length || b.result - a.result);
      const programs = new Map();
      for (const c of z.calls) {
        if (!SHELL.test(c.tool)) continue;
        const program = c.description && c.description !== c.tool ? subjectOf(c) : 'unrecognised command';
        const p = programs.get(program) || { label: program, value: 0, result: 0 };
        p.value += 1;
        p.result += c.resultTokens || 0;
        programs.set(program, p);
      }
      const programRows = [...programs.values()].sort((a, b) => b.value - a.value).slice(0, 8)
        .map((p) => ({ ...p, fill: 'var(--colors-series2)', note: est(p.result) }));
      body.querySelector('[data-role="summary-repeats"]').innerHTML = (repeatRows.length
        ? `<div class="lx-rep-list">${repeatRows.slice(0, 8).map((r) => `<div class="lx-rep-row"><span class="lx-mono lx-ellipsis" title="${esc(r.label)}">${esc(r.label)}</span><span class="lx-num">×${r.calls.length}</span><span class="lx-num lx-muted">${est(r.result)}</span>
            <span class="lx-rep-links">${r.calls.slice(0, 6).map((c) => reqLink(c.key, c.n)).join(' ')}${r.calls.length > 6 ? ` <span class="lx-muted">+${r.calls.length - 6}</span>` : ''}</span></div>`).join('')}</div>
          <p class="lx-footnote">${plural(repeatRows.length, 'file or target')} called more than once. A repeat can be legitimate (an edit after a read) or a sign of lost context.</p>`
        : '<div class="lx-empty">No file or target was called twice.</div>')
        + (programRows.length ? `<h3 class="lx-subhead">Shell commands by program</h3>${shareRows(programRows, (v) => `×${count(v)}`)}<p class="lx-footnote">Shell calls are grouped by program; their arguments differ, so they are not counted as repeats.</p>` : '');

      // Skills and instruction files.
      const skills = new Map();
      const rules = new Map();
      for (const c of z.calls) {
        if (/skill/i.test(c.tool)) {
          const name = c.description && c.description !== c.tool ? subjectOf(c) : c.tool;
          skills.set(name, (skills.get(name) || []).concat(c));
        } else if (c.description && INSTRUCTION.test(c.description)) {
          const name = subjectOf(c);
          rules.set(name, (rules.get(name) || []).concat(c));
        }
      }
      const listOf = (map, tag) => [...map.entries()].sort((a, b) => b[1].length - a[1].length).slice(0, 8).map(([name, list]) => ({
        label: name, value: list.length, tag, fill: tag === 'skill' ? 'var(--colors-series7)' : 'var(--colors-series3)', note: est(sum(list, (c) => c.resultTokens || 0)),
      }));
      const skillRows = [...listOf(skills, 'skill'), ...listOf(rules, 'rules')];
      body.querySelector('[data-role="summary-skills"]').innerHTML = skillRows.length
        ? `${shareRows(skillRows, (v) => `×${count(v)}`)}<p class="lx-footnote">${plural(sum([...skills.values()], (l) => l.length), 'skill call')} · ${plural(sum([...rules.values()], (l) => l.length), 'rule-file read')}. Rule files: AGENTS, CLAUDE, SKILL and similar Markdown, guides and kernel files named in a call.</p>`
        : '<div class="lx-empty">No skill call or rule-file read was recorded.</div>';
    }

    // ------------------------------------------------------------ context
    function renderContext() {
      const { s } = state;
      const host = body.querySelector('[data-role="view"]');
      const stackable = s.membership === 'snapshot';
      host.innerHTML = `<div class="lx-ctx-grid">
          <section class="lx-card lx-chart-card" aria-labelledby="chart-title">
            <div class="lx-card-head"><h2 id="chart-title">Input by request</h2><span class="lx-sub">Provider-reported, including cache</span>
              <div class="lx-card-head-end">
                <div class="lx-stepper">
                  <button class="lx-btn lx-icon" type="button" data-step="-1" aria-label="Previous request">‹</button>
                  <label><span class="lx-sr">Selected request</span><select data-role="picker">${s.requests.map((q) => `<option value="${esc(q.key)}">#${q.n}</option>`).join('')}</select></label>
                  <button class="lx-btn lx-icon" type="button" data-step="1" aria-label="Next request">›</button>
                </div>
                <div class="lx-seg" data-role="mode" role="group" aria-label="Chart"><button type="button" data-value="input">Input</button><button type="button" data-value="stack"${stackable ? '' : ' disabled title="This journal does not record which items each request contained"'}>Composition</button></div>
              </div></div>
            <div class="lx-chart-host" data-role="chart" tabindex="0" role="group" aria-labelledby="chart-title" aria-describedby="chart-help"></div>
            <p class="lx-sr" id="chart-help">Left and right arrows choose the previous or next request. Home and End choose the first or last.</p>
            <div class="lx-chart-foot"><div class="lx-legend" data-role="chart-legend"></div><div class="lx-jumps" data-role="jumps"></div></div>
          </section>
          <section class="lx-card lx-change-card" aria-labelledby="change-title" data-role="change"></section>
        </div>
        <section class="lx-card" id="evidence" aria-labelledby="evidence-title" data-role="evidence"></section>
        <div class="lx-grid lx-lower">
          <section class="lx-card lx-span-7" aria-labelledby="tree-title"><div class="lx-card-head"><h2 id="tree-title">Iterations</h2><span class="lx-sub">Newest first · calls in execution order</span>
            <div class="lx-card-head-end"><button class="lx-btn" type="button" data-action="expand">Expand all</button><button class="lx-btn" type="button" data-action="collapse">Collapse all</button></div></div>
            <div class="lx-tree" data-role="tree"></div></section>
          <section class="lx-card lx-span-5 lx-panel" data-role="panel" aria-labelledby="panel-title"></section>
        </div>`;
      host.querySelector('[data-role="picker"]').addEventListener('change', (e) => select(e.target.value));
      host.querySelectorAll('[data-step]').forEach((b) => b.addEventListener('click', () => step(Number(b.dataset.step))));
      host.querySelectorAll('[data-role="mode"] button').forEach((b) => b.addEventListener('click', () => { if (b.disabled) return; state.mode = b.dataset.value; renderChart(); }));
      host.querySelector('[data-action="expand"]').addEventListener('click', () => { s.iterations.forEach((it) => state.open.add(it.turn)); renderTree(); });
      host.querySelector('[data-action="collapse"]').addEventListener('click', () => { state.open.clear(); state.openReq.clear(); renderTree(); });
      renderJumps();
      renderSelection();
    }

    function renderJumps() {
      const { s } = state;
      const links = [];
      if (s.largestRise && s.byKey.has(s.largestRise.key)) links.push(`<a href="${esc(requestHref(s.largestRise.key))}" data-key="${esc(s.largestRise.key)}">Largest rise #${s.largestRise.n} <span class="lx-num">${signed(s.largestRise.delta)}</span></a>`);
      links.push(`<a href="${esc(requestHref(s.peak.key))}" data-key="${esc(s.peak.key)}">Peak #${s.peak.n} <span class="lx-num">${tok(s.peak.input)}</span></a>`);
      const bounds = s.requests.filter((q) => q.n > 1 && q.boundary && q.boundary !== 'insufficient-baseline');
      for (const q of bounds.slice(0, 5)) links.push(`<a href="${esc(requestHref(q.key))}" data-key="${esc(q.key)}">${esc(BOUNDARY[q.boundary])} #${q.n}</a>`);
      if (bounds.length > 5) links.push(`<span class="lx-muted">+${bounds.length - 5} more boundaries in the tree</span>`);
      body.querySelector('[data-role="jumps"]').innerHTML = links.join('');
    }

    function step(delta) {
      const q = current();
      const next = q && state.s.requests[q.n - 1 + delta];
      if (next) select(next.key);
    }

    function select(key, opts = {}) {
      const q = state.s?.byKey.get(key);
      if (!q) return;
      state.key = key;
      if (state.notice?.tone !== 'error') state.notice = null;
      state.open.add(q.turn);
      state.openReq.add(q.n);
      saveParams({ request: key, n: null });
      if (state.view !== 'context') {
        state.view = 'context';
        saveParams({ view: null });
        renderShell();
      } else {
        renderNotice();
        renderSelection(opts.reveal);
      }
      body.querySelectorAll('.lx-tabs [data-view]').forEach((a) => a.setAttribute('href', viewHref(a.dataset.view)));
      if (opts.focus === 'change') {
        const title = body.querySelector('#change-title');
        title?.focus({ preventScroll: true });
        title?.closest('section').scrollIntoView({ block: 'nearest' });
      } else if (opts.focus === 'chart') body.querySelector('[data-role="chart"]')?.focus({ preventScroll: true });
    }

    function renderSelection(reveal = false) {
      const q = current();
      const picker = body.querySelector('[data-role="picker"]');
      if (picker) picker.value = q.key;
      body.querySelector('[data-step="-1"]').disabled = q.n === 1;
      body.querySelector('[data-step="1"]').disabled = q.n === state.s.requests.length;
      ensureContext(q.key);
      renderChart();
      renderDetail();
      renderTree();
      if (reveal) revealInTree(q.n);
    }

    // Change, evidence and composition depend on /api/context.
    function renderDetail() {
      renderChange();
      renderEvidence();
      renderPanel();
    }

    function renderChart() {
      const { s } = state;
      const host = body.querySelector('[data-role="chart"]');
      if (!host) return;
      body.querySelectorAll('[data-role="mode"] button').forEach((b) => b.setAttribute('aria-pressed', b.dataset.value === state.mode));
      const stack = state.mode === 'stack';
      const q = current();
      host.setAttribute('aria-label', `Input by request. Selected #${q.n}, ${count(q.input)} tokens.`);
      const hasWindow = stepChart(host, s, q.n, stack, (n) => select(s.requests[n - 1].key, { focus: 'chart' }));
      const breaks = s.requests.some((r) => r.n > 1 && r.boundary && r.boundary !== 'insufficient-baseline');
      body.querySelector('[data-role="chart-legend"]').innerHTML = (stack
        ? [...CTX_ORDER, 'unattr'].map((c) => `<span>${ctxSwatch(c)}${CTX[c].label}</span>`).join('')
        : `<span><span class="lx-swatch" style="background:var(--colors-series1)" aria-hidden="true"></span>Reported input</span>${hasWindow ? `<span><span class="lx-swatch-line lx-swatch-window" aria-hidden="true"></span>Window${s.requests.some((r) => r.windowSource === 'baseline') ? ' (reference)' : ''}</span>` : ''}`)
        + (breaks ? '<span><span class="lx-swatch-line lx-swatch-boundary" aria-hidden="true"></span>Boundary</span>' : '')
        + (s.followups.length ? '<span><span class="lx-swatch lx-swatch-followup" aria-hidden="true"></span>Follow-up</span>' : '');
    }

    function ensureContext(key) {
      const { s } = state;
      const hit = state.ctx.get(key);
      if (hit && hit.status !== 'error') return;
      const entry = { status: 'loading' };
      state.ctx.set(key, entry);
      const revision = s.revision;
      source.context(s.id, key, revision).then((data) => {
        if (state.ctx.get(key) !== entry || state.s.revision !== revision) return;
        entry.status = 'ok';
        entry.data = data;
        state.staleRetry = false;
        if (state.key === key && state.view === 'context') renderDetail();
      }).catch((error) => {
        if (state.ctx.get(key) !== entry) return;
        entry.status = 'error';
        entry.error = error;
        if (error.code === 'session-changed' && !state.staleRetry) {
          // The journal advanced: reread it, then reopen the same key.
          state.staleRetry = true;
          status(root, 'Journal changed · refreshing…');
          load();
          return;
        }
        if (state.key === key && state.view === 'context') renderDetail();
      });
    }

    const contextError = (error) => {
      if (error?.code === 'request-unavailable') return 'This request is unavailable in the current journal revision. Choose another request or use Refresh.';
      if (error?.code === 'session-changed') return 'The journal changed again while Lens read it. Use Refresh to reopen this request.';
      return `Lens could not read this request: ${error?.message || error}`;
    };

    // Sizes for one call: snapshot-calibrated when the snapshot observed the
    // call, otherwise the journal estimates. Both stay visible.
    function callSizes(call) {
      const snap = call.snapshotArgumentTokens !== undefined || call.snapshotResultTokens !== undefined || call.snapshotAttachments !== undefined;
      return {
        snap,
        args: snap ? call.snapshotArgumentTokens ?? null : call.argumentTokens ?? null,
        result: snap ? call.snapshotResultTokens ?? null : call.resultTokens ?? null,
        journalArgs: call.argumentTokens ?? null,
        journalResult: call.resultTokens ?? null,
        attachments: snap ? call.snapshotAttachments || 0 : null,
        attach: snap ? (call.snapshotAttachments || 0) > 0 : !!call.attach,
      };
    }
    const callWeight = (call) => { const z = callSizes(call); return Math.max(z.args || 0, z.result || 0); };

    const WHY = {
      'first-request': 'The first request has no earlier request to compare.',
      compaction: 'A compaction separates these requests. Categories are compared only within one compaction segment.',
      'model-change': 'The model changed. Categories and windows are compared only within one model.',
      'compaction-and-model-change': 'A compaction and a model change separate these requests, so categories are not compared.',
      'request-source-change': 'The recorded request source changed, so these requests are not comparable.',
      'insufficient-baseline': 'The previous request has no usable usage sample, so categories are not compared.',
    };

    function renderChange() {
      const host = body.querySelector('[data-role="change"]');
      if (!host) return;
      const { s } = state;
      const q = current();
      const prev = s.requests[q.n - 2];
      const entry = state.ctx.get(q.key);
      const data = entry?.status === 'ok' ? entry.data : null;
      const change = data?.change;
      const reported = change ? change.reportedDelta : q.delta;
      const boundary = change ? change.boundary : q.boundary;
      let breakdown;
      if (entry?.status === 'error') breakdown = `<p class="lx-inline-error" role="alert">${esc(contextError(entry.error))}</p>`;
      else if (!data) breakdown = '<p class="lx-secondary">Loading estimates…</p>';
      else if (change.categoryDeltas) breakdown = deltaBars(change);
      else {
        const why = boundary ? WHY[boundary] || 'These requests are not comparable.'
          : change.membership === 'mixed' ? 'Mixed sources: one request has recorded membership and the other journal order. The reported change stands; category changes are unavailable.'
            : 'Category changes are unavailable for this pair.';
        breakdown = `<p class="lx-change-why">${esc(why)}</p>`;
      }
      host.innerHTML = `<div class="lx-card-head"><h2 id="change-title" tabindex="-1">Change at #${q.n}</h2>
          <span class="lx-sub">${q.turn ? `Iteration ${q.turn}` : 'Before the first prompt'} · ${clock(q.at)}</span></div>
        ${boundary
    // Across a boundary the difference is not a comparable change: lead
    // with the boundary and the two separate usage values.
    ? `<div class="lx-change-figure"><span class="lx-change-value">${esc(BOUNDARY[boundary] || 'Boundary')}</span></div>
          <div class="lx-change-figure">${prev && boundary !== 'first-request'
    ? `<span class="lx-secondary">#${prev.n}</span> <span class="lx-num">${count(prev.input)}</span><span class="lx-secondary">· #${q.n}</span> <span class="lx-num">${count(q.input)}</span><span class="lx-secondary">reported input, not compared</span>`
    : `<span class="lx-num">${count(q.input)}</span><span class="lx-secondary">reported input</span>`}</div>`
    : `<div class="lx-change-figure"><span class="lx-change-value lx-num">${reported == null ? '—' : signedCount(reported)}</span>
          <span class="lx-secondary">${reported == null ? 'reported change unavailable' : 'reported input tokens'}</span></div>`}
        <p class="lx-change-path">${prev ? `${reqLink(prev.key, prev.n)} → ` : ''}<b>#${q.n}</b> · <span class="lx-num">${prev ? `${count(prev.input)} → ` : ''}${count(q.input)}</span> input${q.window ? ` · ${pct(q.input / q.window)} of ${tok(q.window)}${q.windowSource === 'baseline' ? ' reference' : ''} window` : ''}
          · <span class="lx-mono lx-nowrap">${esc(q.model || 'Model unavailable')}</span></p>
        ${breakdown}
        ${nextAction(data, q)}`;
    }

    function deltaBars(change) {
      const rows = [];
      if (change.startupDelta) rows.push(['startup', change.startupDelta]);
      for (const cat of CTX_ORDER) {
        if (cat === 'startup') continue;
        const v = change.categoryDeltas[cat];
        if (v) rows.push([cat, v]);
      }
      const residual = change.unattributedDelta;
      const max = Math.max(1, ...rows.map(([, v]) => Math.abs(v)), Math.abs(residual || 0));
      const bar = (v, fill, hatched) => {
        if (v === 0) return '<span class="lx-delta-bar" aria-hidden="true"></span>';
        const w = (Math.abs(v) / max) * 50;
        return `<span class="lx-delta-bar" aria-hidden="true"><i class="${hatched ? 'lx-cell-hatch' : ''}" style="left:${v < 0 ? 50 - w : 50}%;width:${Math.max(w, 0.5)}%${hatched ? '' : `;background:${fill}`}"></i></span>`;
      };
      const list = rows.length ? rows.map(([cat, v]) => `<div class="lx-delta-row"><span class="lx-cat">${ctxSwatch(cat)}${esc(CTX[cat].label)}</span>${bar(v, CTX[cat].fill)}<span class="lx-num lx-right">~${signedCount(v)}</span></div>`).join('')
        : '<p class="lx-secondary">No estimated category changed.</p>';
      const resid = `<div class="lx-delta-row lx-delta-residual" title="Reported change minus the estimated category changes. It includes sources the journal cannot attribute and estimation error.">
          <span class="lx-cat">${hatchSwatch}Unattributed residual</span>${residual == null ? '<span class="lx-muted">startup size known on one side only</span>' : bar(residual, null, true)}
          <span class="lx-num lx-right">${residual == null ? '—' : signedCount(residual)}</span></div>`;
      const notes = [change.membership === 'snapshot' ? 'Recorded membership: compared by message identity.' : 'Journal order: messages counted by their position in the journal.', '~ marks local estimates of visible text.'];
      if (change.added || change.removed) {
        const total = (x) => sum(Object.values(x?.tokens || {}), (v) => v);
        const missing = (change.added?.missing || 0) + (change.removed?.missing || 0);
        notes.push(`Messages added ~${count(total(change.added))}, removed ~${count(total(change.removed))}${missing ? `; ${count(missing)} referenced bodies missing` : ''}.`);
      }
      const unsized = change.unsizedAttachmentDelta || 0;
      const attachments = unsized ? `<p class="lx-secondary">${count(Math.abs(unsized))} attachment${Math.abs(unsized) === 1 ? '' : 's'} ${unsized > 0 ? 'added' : 'removed'} · token count unavailable</p>` : '';
      return `<div class="lx-delta-list">${list}${resid}</div>${attachments}<p class="lx-footnote">${esc(notes.join(' '))}</p>`;
    }

    function callOrigin(call) {
      if (call.fromKey) return reqLink(call.fromKey, call.from);
      return call.from == null ? '<span class="lx-muted">Origin unavailable</span>' : `#${call.from}`;
    }

    function nextAction(data, q) {
      if (!data) return '';
      const incoming = data.incoming || [];
      const jump = (text) => `<a href="#evidence" data-jump="evidence">${text}</a>`;
      if (!incoming.length) {
        return `<div class="lx-next"><span class="lx-secondary">No tool results are linked to #${q.n}.</span>${q.issued.length ? ` ${jump(`${q.issued.length} call${q.issued.length === 1 ? '' : 's'} issued here ↓`)}` : ''}</div>`;
      }
      const top = [...incoming].sort((a, b) => callWeight(b) - callWeight(a))[0];
      const z = callSizes(top);
      return `<div class="lx-next"><div class="lx-next-label">${top.background ? 'Largest background result' : 'Largest linked call'}</div>
        <div class="lx-next-call"><span class="lx-mono">${esc(top.description || top.tool)}</span></div>
        <div class="lx-next-sizes">${top.background ? '' : `<span>arguments <b class="lx-num">${est(z.args)}</b></span>`}<span>result text <b class="lx-num">${z.result == null && z.attach ? 'attachment' : est(z.result)}</b></span><span>${top.from == null ? '' : 'issued at '}${callOrigin(top)}</span></div>
        ${jump(`All ${incoming.length} result${incoming.length === 1 ? '' : 's'} ↓`)}</div>`;
    }

    function renderEvidence() {
      const host = body.querySelector('[data-role="evidence"]');
      if (!host) return;
      const { s } = state;
      const q = current();
      const entry = state.ctx.get(q.key);
      const data = entry?.status === 'ok' ? entry.data : null;
      const gaps = s.gaps || {};
      const membership = (call) => (call.resultMembership === 'snapshot' ? 'Recorded snapshot' : 'Journal order');
      let incoming;
      if (gaps.unavailable) incoming = '<p class="lx-secondary">Lens could not read tool calls from this journal. Reported input is unaffected.</p>';
      else if (entry?.status === 'error') incoming = `<p class="lx-inline-error">${esc(contextError(entry.error))}</p>`;
      else if (!data) incoming = '<p class="lx-secondary">Loading linked calls…</p>';
      else if (!data.incoming.length) incoming = `<p class="lx-secondary">No tool results are linked to #${q.n}.</p>`;
      else {
        const rows = [...data.incoming].sort((a, b) => callWeight(b) - callWeight(a)).map((call) => {
          const z = callSizes(call);
          const meta = [];
          if (z.attach) meta.push(z.attachments ? `${z.attachments} attachment${z.attachments === 1 ? '' : 's'}` : 'attachment present');
          if (call.from != null && q.n - call.from > 1) meta.push(`arrived ${q.n - call.from} requests after the call`);
          const journal = (snapValue, journalValue) => (z.snap && journalValue != null && journalValue !== snapValue ? `<span class="lx-row-meta">journal ~${count(journalValue)}</span>` : '');
          return `<tr><td class="lx-ev-call"><span class="lx-mono">${esc(call.description || call.tool)}</span>${meta.length ? `<span class="lx-row-meta">${esc(meta.join(' · '))}</span>` : ''}</td>
            <td class="lx-num lx-right" title="${z.snap ? 'Snapshot-calibrated estimate' : 'Journal estimate'} of the arguments">${est(z.args)}${journal(z.args, z.journalArgs)}</td>
            <td class="lx-num lx-right" title="${z.snap ? 'Snapshot-calibrated estimate' : 'Journal estimate'} of the visible result text">${z.result == null && z.attach ? '<span class="lx-muted">attachment</span>' : est(z.result)}${journal(z.result, z.journalResult)}</td>
            <td class="lx-num lx-nowrap">${callOrigin(call)} → #${q.n}</td>
            <td>${membership(call)}</td></tr>`;
        }).join('');
        incoming = `<div class="lx-table-scroll"><table class="lx-table lx-static lx-ev-table"><thead><tr><th scope="col">Call</th><th scope="col" class="lx-right">Arguments</th><th scope="col" class="lx-right">Result text</th><th scope="col">Issued → received</th><th scope="col">Membership</th></tr></thead><tbody>${rows}</tbody></table></div>`;
      }
      const receipt = (call) => {
        if (call.toKey) return `${reqLink(call.toKey, call.to)}${call.to - q.n > 1 ? ` <span class="lx-muted">${call.to - q.n} later</span>` : ''}`;
        if (call.state === 'unconfirmed') return '<span class="lx-muted" title="Recorded membership did not establish which request received this result">Receipt unconfirmed</span>';
        if (call.state === 'unlinked') return '<span class="lx-muted">Result without a request link</span>';
        return '<span class="lx-muted">Result not observed</span>';
      };
      const issued = q.issued.length
        ? `<div class="lx-table-scroll"><table class="lx-table lx-static lx-ev-table"><thead><tr><th scope="col">Call</th><th scope="col" class="lx-right">Arguments</th><th scope="col" class="lx-right">Result text</th><th scope="col">Received at</th></tr></thead><tbody>${q.issued.map((call) => `<tr>
            <td class="lx-ev-call"><span class="lx-mono">${esc(call.description || call.tool)}</span>${call.attach ? '<span class="lx-row-meta">attachment present</span>' : ''}</td>
            <td class="lx-num lx-right">${est(call.argumentTokens)}</td>
            <td class="lx-num lx-right">${call.resultTokens == null && call.attach ? '<span class="lx-muted">attachment</span>' : est(call.resultTokens)}</td>
            <td class="lx-num">${receipt(call)}</td></tr>`).join('')}</tbody></table></div>`
        : `<p class="lx-secondary">${gaps.unavailable ? 'Tool calls are unavailable.' : `#${q.n} issued no tool calls.`}</p>`;
      const gapText = [];
      if (gaps.unmatched) gapText.push(`${count(gaps.unmatched)} tool result${gaps.unmatched === 1 ? '' : 's'} in this journal lack a matching request`);
      if (gaps.partial) gapText.push(`${count(gaps.partial)} lack some visible text`);
      if (gaps.unassignedCalls) gapText.push(`${count(gaps.unassignedCalls)} call${gaps.unassignedCalls === 1 ? '' : 's'} lack an issuing request`);
      host.innerHTML = `<div class="lx-card-head"><h2 id="evidence-title" tabindex="-1">Tool evidence for #${q.n}</h2><span class="lx-sub">Arguments and result text are estimated separately</span></div>
        <div class="lx-evidence-grid">
          <div><h3>Reached #${q.n}${data ? ` <span class="lx-muted">${data.incoming.length}</span>` : ''}</h3>${incoming}</div>
          <div><h3>Issued by #${q.n} <span class="lx-muted">${q.issued.length}</span></h3>${issued}</div>
        </div>
        ${gapText.length ? `<p class="lx-footnote">${esc(`Session gaps: ${gapText.join('; ')}.`)}</p>` : ''}`;
    }

    function renderPanel() {
      const { s } = state;
      const q = current();
      const panel = body.querySelector('[data-role="panel"]');
      if (!panel) return;
      const entry = state.ctx.get(q.key);
      const window = q.window;
      const denominator = window || q.input;
      // When the estimates exceed the reported input, the grid shows their
      // proportions within the reported input; the list keeps the estimates.
      const fit = q.known > q.input ? q.input / q.known : 1;
      const unattrLabel = CTX.unattr.label;
      const parts = [...CTX_ORDER.map((c) => ({ cat: c, value: q.comp[c] || 0 })), { cat: 'unattr', value: Math.max(0, q.remainder) }];
      if (window) parts.push({ cat: 'free', value: Math.max(0, window - q.input) });
      const cells = allocate(parts.map((p) => (p.cat === 'free' || p.cat === 'unattr' ? p : { ...p, value: p.value * fit })), denominator, 100);
      // null while loading, undefined when the request could not be read.
      const loaded = entry?.status === 'ok' ? entry.data.items : entry?.status === 'loading' ? null : undefined;
      const startupGroups = q.ctx.shape != null ? (s.shapes[q.ctx.shape] || [])
        : q.ctx.startupSource === 'journal-estimate' ? s.startup.groups : [];
      const grouped = (cat) => {
        if (cat === 'startup') {
          if (!startupGroups.length) return [{ label: q.seg === 1 ? 'First request input' : 'Startup', value: q.comp.startup }];
          return startupGroups.map((g) => ({ label: g.group, value: sum(g.items, (x) => x.tokens), children: [...g.items].sort((a, b) => b.tokens - a.tokens).slice(0, 8).map((x) => ({ label: x.name, value: x.tokens })) }));
        }
        if (!loaded) return [{ label: loaded === null ? 'Loading…' : 'Items unavailable', value: null }];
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
      const rows = parts.filter((p) => p.value > 0 || q.unsized[p.cat] || (p.cat === 'unattr' && q.remainder)).map((p) => {
        const expandable = p.cat !== 'unattr' && p.cat !== 'free';
        const sub = expandable && state.expanded.has(p.cat) ? grouped(p.cat) : [];
        const est = p.cat === 'unattr' || p.cat === 'free' ? '' : '~';
        const name = p.cat === 'unattr' ? unattrLabel : CTX[p.cat].label;
        const tag = expandable ? 'button' : 'div';
        return `<${tag} class="lx-ctx-row${expandable ? ' lx-expandable' : ''}" data-cat="${p.cat}" title="${esc(CTX[p.cat].note)}"${expandable ? ` type="button" aria-expanded="${state.expanded.has(p.cat)}"` : ''}>
            <span class="lx-caret" aria-hidden="true">${expandable ? (state.expanded.has(p.cat) ? '▾' : '▸') : ''}</span>
            <span class="lx-cat">${ctxSwatch(p.cat)}${esc(name)}${unsizedNote(p.cat)}</span>
            <span class="lx-num lx-right">${p.cat === 'unattr' ? signed(q.remainder) : p.value ? est + tok(p.value) : '—'}</span>
            <span class="lx-num lx-right lx-muted">${p.value ? pct(p.value / denominator) : ''}</span></${tag}>
          ${sub.map((x) => `<div class="lx-ctx-row lx-ctx-sub"><span></span><span class="lx-ellipsis">${esc(x.label)}</span><span class="lx-num lx-right">${x.value == null ? '' : est + tok(x.value)}</span><span></span></div>
            ${(x.children || []).map((c) => `<div class="lx-ctx-row lx-ctx-sub2"><span></span><span class="lx-ellipsis lx-mono">${esc(c.label)}</span><span class="lx-num lx-right lx-muted">${est}${tok(c.value)}</span><span></span></div>`).join('')}`).join('')}`;
      }).join('');
      const notes = [];
      notes.push(q.exact
        ? (q.missing ? 'Rebuilt from the journal’s request snapshot; some bodies are missing.' : 'Exact request contents from the journal’s request snapshot.')
        : s.membership === 'unavailable' ? 'Message composition is unavailable for this journal.' : 'Contents are estimated from journal order.');
      if (s.calibration && Math.abs(s.calibration - 1) > 0.05) notes.push(`Text estimates are scaled ×${s.calibration.toFixed(2)} to match this session’s provider output counts.`);
      if (s.client === 'claude' && q.exact && q.comp.attachment) notes.push('The image estimate uses one token per 28×28 px patch with a maximum long edge of 2576 px.');
      if (q.missing) notes.push(`${q.missing} message ${q.missing === 1 ? 'body is' : 'bodies are'} referenced but not stored in the journal.`);
      if (q.ctx.startup == null) notes.push('Startup size is unavailable for this request.');
      if (q.remainder < 0) notes.push(`The estimates exceed the reported input by ${tok(-q.remainder)} (${pct(-q.remainder / q.input)}).`);
      const results = loaded ? grouped('result') : [];
      const messagesKnown = q.known - q.comp.startup;
      const topTool = results[0];
      panel.innerHTML = `<div class="lx-card-head"><h2 id="panel-title">Composition at #${q.n}</h2><span class="lx-sub lx-mono">${esc(q.model || s.model || '')}</span></div>
        <div class="lx-ctx-top">
          <div class="lx-cells" role="img" aria-label="Context window fill">${cells.map((c) => `<span class="lx-cell${c === 'free' ? ' lx-cell-free' : c === 'unattr' ? ' lx-cell-hatch' : ''}"${c !== 'free' && c !== 'unattr' ? ` style="background:${CTX[c].fill}"` : ''} title="${c === 'unattr' ? unattrLabel : CTX[c].label}"></span>`).join('')}</div>
          <div class="lx-ctx-summary"><div class="lx-req-figure">${tok(q.input)}${window ? `<span class="lx-muted"> / ${tok(window)}</span>` : ''}</div>
            <div class="lx-secondary">${window ? `${pct(q.input / window)} of the window${q.windowSource === 'baseline' ? ' (reference)' : ''}` : 'Share of reported input; window not recorded'}</div>
            <div class="lx-secondary">${q.known > q.input ? `Estimates exceed the input by ${pct((q.known - q.input) / q.input)}` : `Explained ${pct(q.known / q.input)}`} · ${q.seg === 1 ? 'since the session start' : `since the compaction before #${q.seg}`}</div></div>
        </div>
        <div class="lx-ctx-list">${rows}</div>
        ${topTool && messagesKnown > 0 ? `<div class="lx-gap-note">${ICON.warn}<div><b>${esc(topTool.label)} results are ~${pct(topTool.value / messagesKnown)} of the estimated messages</b> (~${tok(topTool.value)} of ~${tok(messagesKnown)}).</div></div>` : ''}
        <div class="lx-footnote">${notes.map(esc).join(' ')}</div>`;
      panel.querySelectorAll('.lx-expandable').forEach((row) => row.addEventListener('click', () => {
        const c = row.dataset.cat;
        if (state.expanded.has(c)) state.expanded.delete(c); else state.expanded.add(c);
        renderPanel();
        panel.querySelector(`.lx-expandable[data-cat="${c}"]`)?.focus();
      }));
    }

    // Newest first: iterations and their requests run from the latest down.
    // Calls inside a request keep their execution order.
    function renderTree() {
      const { s } = state;
      const tree = body.querySelector('[data-role="tree"]');
      if (!tree) return;
      const sel = current();
      const receipt = (c) => (c.toKey ? `<a href="${esc(requestHref(c.toKey))}" data-key="${esc(c.toKey)}">→ #${c.to}</a>`
        : `<span class="lx-muted">${c.state === 'unconfirmed' ? 'unconfirmed' : c.state === 'unlinked' ? 'no link' : 'no result'}</span>`);
      const pending = s.pendingFollowups.map((f) => `<div class="lx-followup lx-followup-pending" title="Sent while the agent was working; no usage sample has recorded it yet"><span>↳ pending</span><span class="lx-ellipsis">“${esc(f.text)}”</span><span class="lx-num lx-muted">no request yet</span></div>`).join('');
      const html = [...s.iterations].reverse().map((it) => {
        const open = state.open.has(it.turn);
        const hasSel = it.requests.includes(sel);
        const head = `<button type="button" class="lx-it${hasSel ? ' lx-it-sel' : ''}" data-turn="${it.turn}" aria-expanded="${open}">
            <span class="lx-caret" aria-hidden="true">${open ? '▾' : '▸'}</span>
            <span class="lx-it-title"><b>${it.turn ? `Iteration ${it.turn}` : 'Before the first prompt'}</b> <span class="lx-ellipsis">“${esc(it.prompt)}”</span></span>
            <span class="lx-num lx-muted">#${it.first.n}${it.last.n !== it.first.n ? `–#${it.last.n}` : ''}</span>
            <span class="lx-num lx-muted">${it.requests.length} req${it.followups ? ` · <span class="lx-followup-count" title="Messages sent while the agent was working">${it.followups} follow-up${it.followups > 1 ? 's' : ''}</span>` : ''}</span>
            <span class="lx-num">${tok(it.peak)}</span>
            <span class="lx-num lx-right" title="${it.growth == null ? 'Not comparable: the iteration crosses a boundary' : 'Reported input change across the iteration'}">${it.growth == null ? '<span class="lx-muted">n/c</span>' : signed(it.growth)}</span></button>`;
        if (!open) return head;
        const rows = [...it.requests].reverse().map((q) => {
          const ropen = state.openReq.has(q.n);
          const prev = s.requests[q.n - 2];
          const cut = q.segmentStart && prev ? `<div class="lx-cut"><span>compacted · ${tok(prev.input)} → ${tok(q.input)}</span></div>`
            : q.modelChanged ? `<div class="lx-cut lx-cut-soft"><span>model · ${esc(prev?.model || '—')} → ${esc(q.model || '—')}</span></div>` : '';
          const calls = ropen ? (q.issued.length ? q.issued.map((c, i) => `<div class="lx-call"><span class="lx-num lx-muted">${i + 1}</span>
              <span class="lx-cat">${ctxSwatch(c.attach ? 'attachment' : 'result')}<span class="lx-mono lx-ellipsis" title="${esc(c.description)}">${esc(c.description)}</span></span>
              <span class="lx-num lx-right" title="Estimated arguments">${c.argumentTokens == null ? '—' : `~${tok(c.argumentTokens)}`}</span>
              <span class="lx-num lx-right" title="Estimated result text">${c.resultTokens == null ? `<span class="lx-muted">${c.attach ? 'attach' : '—'}</span>` : `~${tok(c.resultTokens)}`}</span>
              <span class="lx-num">${receipt(c)}</span></div>`).join('')
            : `<div class="lx-call lx-muted"><span></span><span>${s.gaps.unavailable ? 'Tool evidence unavailable' : 'No tool calls recorded'}</span></div>`) : '';
          const isSel = q === sel;
          return `<button type="button" class="lx-rq${isSel ? ' lx-rq-sel' : ''}" data-req="${q.n}"${isSel ? ' aria-current="true"' : ''}${q.issued.length ? ` aria-expanded="${ropen}"` : ''}>
              <span class="lx-caret" aria-hidden="true">${q.issued.length ? (ropen ? '▾' : '▸') : ''}</span>
              <span class="lx-num">#${q.n}</span><span class="lx-num lx-muted">${clock(q.at)}</span>
              <span class="lx-num">${tok(q.input)}</span>
              <span class="lx-num lx-muted">${q.segmentStart ? 'reset' : q.comparable ? signed(q.delta) : 'n/c'}</span>
              <span class="lx-muted lx-ellipsis">${q.issued.length ? q.issued.map((c) => esc(c.tool)).join(' · ') : 'text'}</span>
              <span class="lx-num lx-muted lx-right">out ${tok(q.output)}</span></button>${calls}${(s.followupsAt.get(q.n) || []).map((f) => `<div class="lx-followup" title="Sent while the agent was working; next recorded request #${q.n}"><span>↳ follow-up</span><span class="lx-ellipsis">“${esc(f.text)}”</span><span class="lx-num lx-muted">→ #${q.n}</span></div>`).join('')}${cut}`;
        }).join('');
        return `${head}<div class="lx-it-body">${rows}</div>`;
      }).join('');
      const focused = document.activeElement && tree.contains(document.activeElement)
        ? (document.activeElement.dataset.req ? `[data-req="${document.activeElement.dataset.req}"]` : document.activeElement.dataset.turn != null ? `[data-turn="${document.activeElement.dataset.turn}"]` : null) : null;
      tree.innerHTML = pending + html;
      if (focused) tree.querySelector(focused)?.focus({ preventScroll: true });
    }

    function revealInTree(n) {
      const tree = body.querySelector('[data-role="tree"]');
      const row = tree?.querySelector(`[data-req="${n}"]`);
      if (!row) return;
      const top = row.offsetTop - tree.offsetTop;
      if (top < tree.scrollTop) tree.scrollTop = top - 8;
      else if (top + row.offsetHeight > tree.scrollTop + tree.clientHeight) tree.scrollTop = top + row.offsetHeight - tree.clientHeight + 8;
    }

    // ------------------------------------------------------------ timing
    async function loadTiming() {
      const s = state.s;
      if (!s) return;
      const token = ++timingId;
      if (state.view === 'timing') renderTiming();
      status(root, 'Reading timing…');
      try {
        const data = await source.timing(s.id);
        if (token !== timingId) return;
        state.timing = { data, error: null };
        status(root, `Timing read · ${clock(Date.now())}`);
      } catch (error) {
        if (token !== timingId) return;
        if (state.timing?.data) {
          state.timing.error = error;
          status(root, 'Timing refresh failed · showing earlier results', false);
        } else state.timing = { data: null, error };
      }
      if (state.view === 'timing') renderTiming();
    }

    const LANES = [
      ['Journal', 'Journal'], ['Span', 'Execution spans'], ['Log', 'Telemetry logs'],
      ['ApprovalStream', 'Host approval stream'], ['Harness', 'Harness hooks'],
    ];
    const LANE_NAME = Object.fromEntries(LANES);
    const OUTCOME = { Ok: 'OK', Failed: 'Failed', Allowed: 'Allowed', Denied: 'Denied', Cancelled: 'Cancelled', allow: 'Allowed', deny: 'Denied', cancel: 'Cancelled', reply: 'Replied', resolve: 'Resolved', end: 'Ended' };
    const failed = (e) => ['Failed', 'Denied', 'deny'].includes(e.outcome) || e.kind === 'Failure';
    const describe = (e) => {
      if (e.source === 'Journal' && (e.kind === 'Tool' || e.kind === 'Question')) return 'journal call → result, includes waiting';
      if (e.source === 'Span') return 'execution span';
      if (e.source === 'ApprovalStream') return 'host response, may be automatic';
      if (e.kind === 'Wait') return 'verified permission wait';
      if (e.source === 'Log') return 'telemetry log';
      if (e.source === 'Harness') return 'hook log';
      return 'journal';
    };

    function sourceStates(d) {
      const recorded = d.recordings.length > 0;
      const hooks = { available: ['Available', 'ok'], partial: ['Partial', 'partial'], missing: ['Not recorded', 'off'], unavailable: ['Unreadable', 'bad'] }[d.sources.hooks] || ['Unknown', 'off'];
      return {
        Journal: d.sources.journal ? ['Available', 'ok'] : ['Unreadable', 'bad'],
        Span: d.sources.otlpTraces ? ['Available', 'ok'] : [recorded ? 'Not received' : 'No recording', 'off'],
        Log: d.sources.otlpLogs ? ['Available', 'ok'] : [recorded ? 'Not received' : 'No recording', 'off'],
        ApprovalStream: d.sources.approvalStream ? ['Available', 'ok'] : ['Not observed', 'off'],
        Harness: hooks,
      };
    }

    function renderTiming() {
      const host = body.querySelector('[data-role="view"]');
      if (!host) return;
      const { s } = state;
      const t = state.timing;
      if (!t) { host.innerHTML = loading('timing'); return; }
      if (!t.data) {
        host.innerHTML = `${failure(t.error, false)}<div class="lx-more"><button class="lx-btn" type="button" data-action="timing-retry">Try again</button></div>`;
        host.querySelector('[data-action="timing-retry"]').addEventListener('click', loadTiming);
        return;
      }
      const d = t.data;
      const aligned = d.revision === s.revision;
      const states = sourceStates(d);
      const events = [
        ...d.events.map((e) => ({ ...e })),
        ...d.approvals.map((a) => ({
          source: 'ApprovalStream', kind: 'Approval', run: a.run, start: a.start, end: a.end ?? a.start,
          elapsedMs: a.end == null ? null : a.end - a.start, outcome: a.resolution, clock: a.clock, pending: a.pending,
          label: a.pending ? 'Awaiting host response' : 'Host response',
        })),
      ].sort((a, b) => a.start - b.start || (a.end ?? a.start) - (b.end ?? b.start));
      events.forEach((e, i) => { e.i = i; });
      const t0 = events.length ? events[0].start : null;
      const t1 = events.reduce((m, e) => Math.max(m, e.end ?? e.start), t0 ?? 0);
      const span = Math.max(1, t1 - (t0 ?? t1));
      const runs = d.recordings;
      const fact = (label, value, note) => `<div class="lx-fact"><dt>${label}</dt><dd><span class="lx-fact-value">${value}</span><span class="lx-fact-note">${note}</span></dd></div>`;
      const launch = runs.length === 1
        ? fact('Launch wall time', esc(runs[0].wallMs == null ? (runs[0].live ? 'Running' : 'Unavailable') : elapsed(runs[0].wallMs)), esc(`launch #${runs[0].id}${runs[0].sessionCount > 1 ? ` · covers ${runs[0].sessionCount} sessions` : ''} · off the journal scale`))
        : runs.length ? fact('Launch wall time', `${runs.length} launches`, 'listed below · off the journal scale') : fact('Launch wall time', 'No recorded launch', esc(RECORDING[d.recordingStatus] || ''));
      const wait = d.permissionWait;
      const hostR = d.hostResponse;
      const facts = `<dl class="lx-card lx-facts">
          ${fact('Journal span', esc(elapsed(d.journalSpanMs)), 'first to last journal activity')}
          ${launch}
          ${fact('Permission wait', esc(elapsed(wait.elapsedMs)), wait.samples ? `${count(wait.samples)} verified wait span${wait.samples === 1 ? '' : 's'}, overlaps merged` : 'no verified wait span')}
          ${fact('Host response', esc(elapsed(hostR.elapsedMs)), hostR.pending == null ? 'no approval stream' : `host replies, may be automatic${hostR.pending ? ` · ${count(hostR.pending)} pending` : ''}`)}
        </dl>`;
      const tickCount = 4;
      const ticks = events.length ? Array.from({ length: tickCount + 1 }, (_, k) => {
        const at = t0 + (span * k) / tickCount;
        return `<span style="left:${(k / tickCount) * 100}%"><b>${esc(k ? `+${elapsed(at - t0)}` : '0')}</b>${clock(at)}</span>`;
      }).join('') : '';
      const mark = (e) => {
        const left = ((e.start - t0) / span) * 100;
        const width = e.end != null && e.end > e.start ? ((e.end - e.start) / span) * 100 : 0;
        const cls = ['lx-mark', width ? 'lx-mark-interval' : 'lx-mark-point'];
        if (e.kind === 'Wait' || e.source === 'ApprovalStream') cls.push('lx-mark-wait');
        if (failed(e)) cls.push('lx-mark-failed');
        if (e.source === 'Journal' && e.kind === 'Model') cls.push('lx-mark-request');
        return `<i class="${cls.join(' ')}" data-event="${e.i}" style="left:${left.toFixed(3)}%${width ? `;width:${width.toFixed(3)}%` : ''}"></i>`;
      };
      const lanes = LANES.map(([key, name]) => {
        const items = events.filter((e) => e.source === key);
        const [label, tone] = states[key];
        return `<div class="lx-lane"><div class="lx-lane-name"><span>${name}</span><span class="lx-source lx-source-${tone}">${label}</span></div>
          <div class="lx-track">${items.length ? items.map(mark).join('') : `<span class="lx-track-empty">${tone === 'ok' ? 'No events in this session' : 'No events'}</span>`}</div></div>`;
      }).join('');
      const slow = events.filter((e) => e.elapsedMs != null && !(e.source === 'Journal' && e.kind === 'Model')).sort((a, b) => b.elapsedMs - a.elapsedMs).slice(0, 8);
      const checks = events.filter((e) => e.kind === 'Hook' || e.kind === 'Command');
      const checkFails = checks.filter(failed);
      const evLink = (e, text) => `<a href="#ev-${e.i}" data-event-link="${e.i}">${esc(text)}</a>`;
      const present = LANES.filter(([key]) => events.some((e) => e.source === key));
      const filter = present.some(([key]) => key === state.timingFilter) ? state.timingFilter : 'all';
      const listed = filter === 'all' ? events : events.filter((e) => e.source === filter);
      const label = (e) => {
        const m = aligned && e.source === 'Journal' && e.kind === 'Model' ? /^Request #(\d+)$/.exec(e.label) : null;
        const q = m && s.requests[Number(m[1]) - 1];
        return q ? `<a href="${esc(requestHref(q.key))}" data-key="${esc(q.key)}">${esc(e.label)}</a>` : esc(e.label);
      };
      const notes = [
        'Elapsed time starts at the first observed event. Points are timestamps; bars are recorded intervals. Gaps stay blank: Lens does not infer active time from them.',
        'Journal call → result time includes everything between the call and its result, waiting too. Execution spans come from native telemetry.',
        'A host response can be automatic, so it describes the host rather than a person.',
      ];
      if (!aligned) notes.unshift('Timing was read from a different journal revision than Context, so request events are not linked. Use Refresh to align them.');
      host.innerHTML = `${t.error ? `<div class="lx-notice lx-notice-error" role="status">${ICON.warn}<span>${esc(`Timing refresh failed: ${t.error.message}. Showing the last successful read.`)}</span></div>` : ''}
        ${facts}
        <section class="lx-card" aria-labelledby="timeline-title">
          <div class="lx-card-head"><h2 id="timeline-title">Observed timeline</h2><span class="lx-sub">${events.length ? `${count(events.length)} events over ${esc(elapsed(t1 - t0))}` : 'No observed events'}</span>
            <div class="lx-card-head-end lx-legend"><span><span class="lx-swatch lx-mark-point-key" aria-hidden="true"></span>Point</span><span><span class="lx-swatch" style="background:var(--colors-series1)" aria-hidden="true"></span>Interval</span><span><span class="lx-swatch" style="background:var(--colors-series4)" aria-hidden="true"></span>Wait or host response</span><span><span class="lx-swatch" style="background:var(--colors-status-critical)" aria-hidden="true"></span>Failed or denied</span></div></div>
          <div class="lx-timeline" data-role="timeline">${lanes}${events.length ? `<div class="lx-lane lx-axis"><div></div><div class="lx-ticks">${ticks}</div></div>` : ''}</div>
          <div class="lx-footnote">${notes.map(esc).join(' ')}</div>
        </section>
        <div class="lx-grid">
          <section class="lx-card lx-span-7" aria-labelledby="slow-title"><div class="lx-card-head"><h2 id="slow-title">Longest intervals</h2><span class="lx-sub">What each interval measures is stated beside it</span></div>
            ${slow.length ? `<table class="lx-table lx-static"><tbody>${slow.map((e) => `<tr><td class="lx-ev-call">${evLink(e, e.label)}<span class="lx-row-meta">${esc(describe(e))}</span></td><td class="lx-num lx-right">${esc(elapsed(e.elapsedMs))}</td><td>${e.outcome ? esc(OUTCOME[e.outcome] || e.outcome) : '<span class="lx-muted">—</span>'}</td></tr>`).join('')}</tbody></table>` : '<p class="lx-secondary">No measured interval in this session.</p>'}</section>
          <section class="lx-card lx-span-5" aria-labelledby="checks-title"><div class="lx-card-head"><h2 id="checks-title">Hooks and checks</h2><span class="lx-sub">${checks.length ? `${count(checks.length)} observed · ${count(checkFails.length)} failed` : states.Harness[0]}</span></div>
            ${checks.length ? `<table class="lx-table lx-static"><tbody>${[...checkFails, ...checks.filter((e) => !failed(e))].slice(0, 8).map((e) => `<tr><td class="lx-ev-call">${evLink(e, e.label)}<span class="lx-row-meta">${esc(e.kind === 'Hook' ? 'hook' : 'check command')} · ${clock(e.start)}</span></td><td>${e.outcome ? `<span class="${failed(e) ? 'lx-outcome-bad' : ''}">${esc(OUTCOME[e.outcome] || e.outcome)}</span>` : '<span class="lx-muted">no outcome</span>'}</td></tr>`).join('')}</tbody></table>${checks.length > 8 ? `<p class="lx-footnote">${count(checks.length - 8)} more in the event list.</p>` : ''}` : `<p class="lx-secondary">${d.sources.hooks === 'missing' ? 'No hook log for this session.' : d.sources.hooks === 'unavailable' ? 'The hook log could not be read.' : 'No hook or check command observed.'}</p>`}</section>
        </div>
        <section class="lx-card" aria-labelledby="events-title">
          <div class="lx-card-head"><h2 id="events-title">Observed events</h2><span class="lx-sub">Chronological</span>
            <div class="lx-card-head-end"><div class="lx-seg" role="group" aria-label="Event source" data-role="event-filter"><button type="button" data-value="all" aria-pressed="${filter === 'all'}">All</button>${present.map(([key, name]) => `<button type="button" data-value="${key}" aria-pressed="${filter === key}">${name}</button>`).join('')}</div></div></div>
          <div class="lx-table-scroll lx-event-list" role="region" tabindex="0" aria-labelledby="events-title">
            <table class="lx-table lx-static"><thead><tr><th scope="col" class="lx-right">Elapsed</th><th scope="col">Time</th><th scope="col">Event</th><th scope="col" class="lx-right">Duration</th><th scope="col">Source</th><th scope="col">Outcome</th></tr></thead>
            <tbody>${listed.length ? listed.map((e) => `<tr id="ev-${e.i}" tabindex="-1"${failed(e) ? ' class="lx-row-bad"' : ''}><td class="lx-num lx-right">${esc(elapsed(e.start - t0))}</td><td class="lx-num lx-muted">${clock(e.start)}</td>
              <td class="lx-ev-call">${label(e)}${e.elapsedMs != null ? `<span class="lx-row-meta">${esc(describe(e))}</span>` : ''}</td>
              <td class="lx-num lx-right">${e.elapsedMs == null ? (e.pending ? 'pending' : '<span class="lx-muted">—</span>') : esc(elapsed(e.elapsedMs))}</td>
              <td>${esc(LANE_NAME[e.source] || e.source)}${e.clock === 'stream-arrival' ? '<span class="lx-row-meta">stream arrival time</span>' : ''}</td>
              <td>${e.outcome ? `<span class="${failed(e) ? 'lx-outcome-bad' : ''}">${esc(OUTCOME[e.outcome] || e.outcome)}</span>` : '<span class="lx-muted">—</span>'}</td></tr>`).join('')
              : '<tr><td colspan="6"><div class="lx-empty">No observed events</div></td></tr>'}</tbody></table></div>
        </section>
        ${runs.length ? `<section class="lx-card" aria-labelledby="runs-title"><div class="lx-card-head"><h2 id="runs-title">Recorded launches</h2><span class="lx-sub">A launch can include several sessions; its wall time covers the whole client process</span></div>
          <div class="lx-table-scroll"><table class="lx-table lx-static"><thead><tr><th scope="col">Launch</th><th scope="col">Started</th><th scope="col" class="lx-right">Wall time</th><th scope="col" class="lx-right">Sessions</th><th scope="col">Status</th><th scope="col">Telemetry</th><th scope="col">Versions</th></tr></thead>
          <tbody>${runs.map((r) => `<tr><td class="lx-num">#${r.id}</td><td class="lx-num">${stamp(r.started)}</td><td class="lx-num lx-right">${esc(r.wallMs == null ? (r.live ? 'running' : '—') : elapsed(r.wallMs))}</td><td class="lx-num lx-right">${count(r.sessionCount)}</td>
            <td>${esc(r.status)}${r.exitCode != null && r.exitCode !== 0 ? `<span class="lx-row-meta">exit ${r.exitCode}</span>` : ''}</td>
            <td>${r.captureRequested ? esc([r.logsReceived ? 'logs' : null, r.tracesReceived ? 'traces' : null].filter(Boolean).join(' + ') || 'none received') : 'not requested'}${r.rejected ? `<span class="lx-row-meta">${count(r.rejected)} rejected</span>` : ''}</td>
            <td class="lx-mono lx-secondary">${esc([r.clientVersion && `client ${r.clientVersion}`, r.harnessVersion && `harness ${r.harnessVersion}`, r.kernelVersion && `kernel ${r.kernelVersion}`].filter(Boolean).join(' · ') || '—')}</td></tr>`).join('')}</tbody></table></div></section>` : ''}`;
      host.querySelectorAll('[data-role="event-filter"] button').forEach((b) => b.addEventListener('click', () => {
        state.timingFilter = b.dataset.value;
        renderTiming();
        body.querySelector(`[data-role="event-filter"] [data-value="${b.dataset.value}"]`)?.focus();
      }));
      const timeline = host.querySelector('[data-role="timeline"]');
      timeline.addEventListener('mousemove', (ev) => {
        const m = ev.target.closest?.('[data-event]');
        if (!m) { tooltip(null); return; }
        const e = events[Number(m.dataset.event)];
        tooltip(`<b>${esc(e.label)}</b><div class="lx-tt-muted">${esc(LANE_NAME[e.source] || e.source)} · ${esc(describe(e))}</div>${ttRow('at', `+${esc(elapsed(e.start - t0))} · ${clock(e.start)}`)}${e.elapsedMs != null ? ttRow('duration', esc(elapsed(e.elapsedMs))) : ''}${e.outcome ? ttRow('outcome', esc(OUTCOME[e.outcome] || e.outcome)) : ''}<div class="lx-tt-muted">Click to find it in the list</div>`, ev);
      });
      timeline.addEventListener('mouseleave', () => tooltip(null));
      timeline.addEventListener('click', (ev) => {
        const m = ev.target.closest?.('[data-event]');
        if (m) focusEvent(Number(m.dataset.event));
      });
    }

    function focusEvent(i) {
      let row = body.querySelector(`#ev-${i}`);
      if (!row && state.timingFilter !== 'all') { state.timingFilter = 'all'; renderTiming(); row = body.querySelector(`#ev-${i}`); }
      if (!row) return;
      body.querySelectorAll('.lx-event-list tr.lx-hot').forEach((r) => r.classList.remove('lx-hot'));
      row.classList.add('lx-hot');
      const list = row.closest('.lx-event-list');
      list.scrollTop = row.offsetTop - list.clientHeight / 3;
      list.scrollIntoView({ block: 'nearest' });
      row.focus({ preventScroll: true });
    }

    // ------------------------------------------------------------ shared events
    body.addEventListener('click', (e) => {
      if (e.button || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return;
      const req = e.target.closest('a[data-key]');
      if (req) {
        e.preventDefault();
        const fromTree = !!req.closest('[data-role="tree"]');
        select(req.dataset.key, fromTree ? { reveal: true } : { focus: 'change' });
        if (fromTree) body.querySelector(`[data-req="${state.s.byKey.get(req.dataset.key)?.n}"]`)?.focus({ preventScroll: true });
        return;
      }
      const tab = e.target.closest('.lx-tabs a[data-view]');
      if (tab) { e.preventDefault(); switchView(tab.dataset.view); return; }
      const jump = e.target.closest('[data-jump="evidence"]');
      if (jump) {
        e.preventDefault();
        const title = body.querySelector('#evidence-title');
        title?.closest('section').scrollIntoView({ block: 'start' });
        title?.focus({ preventScroll: true });
        return;
      }
      const ev = e.target.closest('[data-event-link]');
      if (ev) { e.preventDefault(); focusEvent(Number(ev.dataset.eventLink)); return; }
      if (e.target.closest('[data-action="dismiss"]')) { showNotice(null); return; }
      if (e.target.closest('[data-action="copy"]')) {
        const done = () => status(root, 'Session ID copied');
        if (navigator.clipboard) navigator.clipboard.writeText(state.s.id).then(done, () => status(root, 'Copy failed', false));
        return;
      }
      const it = e.target.closest('.lx-it');
      if (it) {
        const t = Number(it.dataset.turn);
        if (state.open.has(t)) state.open.delete(t); else state.open.add(t);
        renderTree();
        return;
      }
      const rq = e.target.closest('.lx-rq');
      if (rq) {
        const q = state.s.requests[Number(rq.dataset.req) - 1];
        if (q === current() && q.issued.length) {
          if (state.openReq.has(q.n)) state.openReq.delete(q.n); else state.openReq.add(q.n);
          renderTree();
          return;
        }
        select(q.key);
      }
    });

    document.addEventListener('keydown', (e) => {
      if (!state.s?.requests.length || state.view !== 'context') return;
      if (e.altKey || e.metaKey || e.ctrlKey || e.shiftKey) return;
      if (e.target.closest?.('input, select, textarea, .lx-tabs, .lx-seg')) return;
      const q = current();
      const inChart = !!e.target.closest?.('[data-role="chart"]');
      const last = state.s.requests.length;
      let n = null;
      if (e.key === 'ArrowRight') n = q.n + 1;
      else if (e.key === 'ArrowLeft') n = q.n - 1;
      else if (inChart && e.key === 'Home') n = 1;
      else if (inChart && e.key === 'End') n = last;
      if (n == null || n < 1 || n > last || n === q.n) return;
      e.preventDefault();
      const inTree = !!e.target.closest?.('[data-role="tree"]');
      select(state.s.requests[n - 1].key, { reveal: true, focus: inChart ? 'chart' : null });
      if (inTree) body.querySelector(`[data-req="${n}"]`)?.focus({ preventScroll: true });
    });
    let resizeFrame = 0;
    window.addEventListener('resize', () => {
      cancelAnimationFrame(resizeFrame);
      resizeFrame = requestAnimationFrame(() => {
        if (!state.s?.requests.length) return;
        if (state.view === 'context') renderChart();
        if (state.view === 'summary' && state.summary) drawSummaryCharts();
      });
    });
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
    const W = host.clientWidth || 860;
    const H = 236;
    const m = { l: 48, r: 8, t: 24, b: 24 };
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
    // The line breaks across a compaction or a model change.
    const segments = [];
    for (const q of reqs) { if (!segments.length || q.segmentStart || q.modelChanged) segments.push([]); segments[segments.length - 1].push(q); }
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
    // Observed boundaries: a labelled dashed line before the first request
    // of the new segment, model or request source.
    const BREAKS = { compaction: 'compacted', 'model-change': 'model', 'compaction-and-model-change': 'compacted · model', 'request-source-change': 'source' };
    let lastLabel = -Infinity;
    const cuts = reqs.filter((q) => q.n > 1 && BREAKS[q.boundary]).map((q) => {
      const cx = m.l + band * (q.n - 1);
      const label = cx - lastLabel > 16 ? `<text class="lx-cut-label" transform="translate(${cx - 4} ${m.t + 6}) rotate(-90)" text-anchor="end">${BREAKS[q.boundary]}</text>` : '';
      if (label) lastLabel = cx;
      return `<line class="lx-cut-line${q.boundary === 'request-source-change' ? ' lx-cut-soft' : ''}" x1="${cx}" x2="${cx}" y1="${m.t}" y2="${y(0)}"><title>#${q.n} · ${esc(BOUNDARY[q.boundary])}</title></line>${label}`;
    }).join('');
    const followMarks = (s.followups || []).map((f) => `<path class="lx-followup-mark" d="M${x(f.n - 1) - 4} ${m.t - 6} L${x(f.n - 1) + 4} ${m.t - 6} L${x(f.n - 1)} ${m.t} Z"><title>Follow-up before #${f.n}: ${esc(f.text)}</title></path>`).join('');
    const every = Math.max(1, Math.ceil(reqs.length / Math.max(4, Math.floor((W - m.l) / 72))));
    const xTicks = reqs.filter((_, i) => i % every === 0).map((q) => `<text x="${x(q.n - 1)}" y="${H - 6}" text-anchor="middle">#${q.n}</text>`).join('');
    const sel = reqs[selected - 1];
    const sx = x(sel.n - 1);
    host.innerHTML = `<svg class="lx-chart" width="${W}" height="${H}" viewBox="0 0 ${W} ${H}" aria-hidden="true">
      ${bands}${grid}${marks}${windows}${cuts}${followMarks}
      <rect class="lx-sel-band" x="${m.l + band * (sel.n - 1)}" y="${m.t}" width="${Math.max(2, band)}" height="${y(0) - m.t}"/>
      <line class="lx-selected-line" x1="${sx}" x2="${sx}" y1="${m.t}" y2="${y(0)}"/>
      <circle class="lx-sel-dot" cx="${sx}" cy="${y(sel.input)}" r="5"/>
      <text class="lx-sel-label" x="${Math.min(W - m.r - 4, Math.max(m.l + 4, sx))}" y="${Math.max(m.t + 12, y(sel.input) - 10)}" text-anchor="${sx > W - 80 ? 'end' : sx < m.l + 80 ? 'start' : 'middle'}">#${sel.n} · ${tok(sel.input)}</text>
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
      tooltip(`<b>Request #${q.n}</b> · iteration ${q.turn || '—'}<div class="lx-tt-muted">${esc(clip(q.prompt, 52))}</div>${ttRow('input', tok(q.input))}${q.window ? ttRow(q.windowSource === 'baseline' ? 'reference window' : 'window', `${pct(q.input / q.window)} of ${tok(q.window)}`) : ''}${ttRow('change', q.comparable ? signed(q.delta) : esc(BOUNDARY[q.boundary] || 'unavailable'))}${ttRow('tool calls', q.issued.length ? esc(q.issued.map((c) => c.tool).join(', ')) : 'none recorded')}${(s.followupsAt?.get(q.n) || []).map((f) => ttRow('follow-up', esc(clip(f.text, 40)))).join('')}${ttRow('time', clock(q.at))}`, ev);
    });
    hit.addEventListener('mouseleave', () => { cross.style.display = 'none'; tooltip(null); });
    hit.addEventListener('click', (ev) => onSelect(reqs[at(ev)].n));
    return windowSegments.length > 0;
  }

  // ---------------------------------------------------------------- charts
  // Shared SVG charts for Overview and Summary. One axis each, a hover layer
  // with a tooltip, and colours only through tokens.
  const yAxis = (yMax, integer) => {
    if (integer && yMax <= 4) return Array.from({ length: Math.max(1, yMax) + 1 }, (_, i) => i);
    return [0, 0.25, 0.5, 0.75, 1].map((f) => f * yMax);
  };
  // Four whole, round steps: 0/60/120/180/240 rather than 0/63/126/….
  const countCeil = (v) => (v <= 4 ? Math.max(1, Math.ceil(v)) : 4 * Math.max(1, Math.ceil(niceCeil(v / 4))));

  // Vertical bars stacked by segment. bar: { label, segs: [{ value, fill }],
  // tip, key? }. opts: height, integer, format, onClick(bar), selected (index),
  // label (aria), markers: [{ at (bar index, fractional), label }].
  function barChart(host, bars, opts = {}) {
    const W = host.clientWidth || 600;
    const H = opts.height || 200;
    const fmt = opts.format || (opts.integer ? count : tok);
    const m = { l: opts.integer ? 40 : 48, r: 8, t: opts.markers?.length ? 22 : 10, b: 24 };
    const totals = bars.map((b) => sum(b.segs, (g) => g.value || 0));
    const top = Math.max(0, ...totals);
    const yMax = opts.integer ? countCeil(top) : niceCeil(Math.max(1, top) * 1.05);
    const plotW = W - m.l - m.r;
    const band = plotW / Math.max(1, bars.length);
    const barW = Math.max(1, Math.min(band - Math.min(6, band * 0.28), 56));
    const y = (v) => m.t + (1 - v / yMax) * (H - m.t - m.b);
    const grid = yAxis(yMax, opts.integer).map((v) => `<line class="lx-grid-line" x1="${m.l}" x2="${W - m.r}" y1="${y(v)}" y2="${y(v)}"/><text x="${m.l - 8}" y="${y(v) + 4}" text-anchor="end">${fmt(v)}</text>`).join('');
    const widest = Math.max(0, ...bars.map((b) => String(b.label).length)) * 7 + 8;
    const every = Math.max(1, Math.ceil(Math.max(widest, opts.labelWidth || 0) / band));
    const marks = bars.map((b, i) => {
      const x0 = m.l + band * i + (band - barW) / 2;
      let base = 0;
      const rects = b.segs.filter((g) => g.value > 0).map((g) => {
        const r = `<rect x="${x0.toFixed(1)}" y="${y(base + g.value).toFixed(1)}" width="${barW.toFixed(1)}" height="${Math.max(0.5, y(base) - y(base + g.value)).toFixed(1)}" style="fill:${g.fill}"/>`;
        base += g.value;
        return r;
      }).join('');
      const label = i % every === 0 ? `<text x="${(m.l + band * (i + 0.5)).toFixed(1)}" y="${H - 6}" text-anchor="middle">${esc(b.label)}</text>` : '';
      return `<g class="lx-bar${opts.selected === i ? ' lx-bar-sel' : ''}" data-i="${i}">${rects}${label}</g>`;
    }).join('');
    const markers = (opts.markers || []).map((k) => {
      const x = m.l + band * k.at;
      return `<line class="lx-marker-line" x1="${x}" x2="${x}" y1="${m.t - 4}" y2="${y(0)}"/><text class="lx-marker-label" x="${Math.min(W - m.r, x + 4)}" y="${m.t - 8}" text-anchor="${x > W - 120 ? 'end' : 'start'}">${esc(k.label)}</text>`;
    }).join('');
    host.innerHTML = `<svg class="lx-chart${opts.onClick ? ' lx-clickable' : ''}" width="${W}" height="${H}" viewBox="0 0 ${W} ${H}" role="img" aria-label="${esc(opts.label || '')}">
      ${grid}${marks}${markers}<line class="lx-axis-line" x1="${m.l}" x2="${W - m.r}" y1="${y(0)}" y2="${y(0)}"/>
      ${bars.map((_, i) => `<rect class="lx-hit" data-hit="${i}" x="${m.l + band * i}" y="${m.t}" width="${band}" height="${y(0) - m.t}"/>`).join('')}
    </svg>`;
    const svg = host.querySelector('svg');
    svg.querySelectorAll('[data-hit]').forEach((r) => {
      const i = Number(r.dataset.hit);
      r.addEventListener('mousemove', (ev) => {
        svg.querySelectorAll('.lx-bar-hot').forEach((g) => g.classList.remove('lx-bar-hot'));
        svg.querySelector(`[data-i="${i}"]`)?.classList.add('lx-bar-hot');
        tooltip(bars[i].tip, ev);
      });
      r.addEventListener('mouseleave', () => { svg.querySelector(`[data-i="${i}"]`)?.classList.remove('lx-bar-hot'); tooltip(null); });
      if (opts.onClick) r.addEventListener('click', () => { tooltip(null); opts.onClick(bars[i], i); });
    });
  }

  // Quartile band and median line by request number, on a log x axis so the
  // first requests stay legible beside long sessions.
  function curveChart(host, points, opts = {}) {
    const W = host.clientWidth || 700;
    const H = opts.height || 230;
    const m = { l: 48, r: 12, t: 18, b: 24 };
    const xMax = Math.max(2, points[points.length - 1].n);
    const lx = (n) => Math.log(n) / Math.log(xMax);
    const x = (n) => m.l + lx(n) * (W - m.l - m.r);
    const yMax = niceCeil(Math.max(...points.map((p) => p.p75)) * 1.06);
    const y = (v) => m.t + (1 - v / yMax) * (H - m.t - m.b);
    const grid = [0, 0.25, 0.5, 0.75, 1].map((f) => f * yMax).map((v) => `<line class="lx-grid-line" x1="${m.l}" x2="${W - m.r}" y1="${y(v)}" y2="${y(v)}"/><text x="${m.l - 8}" y="${y(v) + 4}" text-anchor="end">${tok(v)}</text>`).join('');
    const ticks = [1, 2, 5, 10, 20, 50, 100, 200, 500, 1000].filter((n) => n <= xMax).map((n) => `<line class="lx-grid-line" x1="${x(n)}" x2="${x(n)}" y1="${m.t}" y2="${y(0)}"/><text x="${x(n)}" y="${H - 6}" text-anchor="middle">#${n}</text>`).join('');
    const line = (f) => points.map((p, i) => `${i ? 'L' : 'M'}${x(p.n).toFixed(1)} ${y(f(p)).toFixed(1)}`).join(' ');
    const bandPath = `${line((p) => p.p75)} ${[...points].reverse().map((p) => `L${x(p.n).toFixed(1)} ${y(p.p25).toFixed(1)}`).join(' ')} Z`;
    const marker = opts.marker && opts.marker.n <= xMax
      ? `<line class="lx-marker-line" x1="${x(opts.marker.n)}" x2="${x(opts.marker.n)}" y1="${m.t - 6}" y2="${y(0)}"/><text class="lx-marker-label" x="${x(opts.marker.n) + 4}" y="${m.t - 6}" text-anchor="${x(opts.marker.n) > W - 160 ? 'end' : 'start'}">${esc(opts.marker.label)}</text>` : '';
    host.innerHTML = `<svg class="lx-chart" width="${W}" height="${H}" viewBox="0 0 ${W} ${H}" role="img" aria-label="${esc(opts.label || '')}">
      ${grid}${ticks}<path d="${bandPath}" style="fill:var(--colors-chart-area)"/>
      <path d="${line((p) => p.p75)}" style="fill:none;stroke:var(--colors-series1);stroke-width:1;stroke-opacity:0.45"/>
      <path d="${line((p) => p.p25)}" style="fill:none;stroke:var(--colors-series1);stroke-width:1;stroke-opacity:0.45"/>
      <path d="${line((p) => p.median)}" style="fill:none;stroke:var(--colors-series1);stroke-width:2"/>
      ${marker}<line class="lx-axis-line" x1="${m.l}" x2="${W - m.r}" y1="${y(0)}" y2="${y(0)}"/>
      <line class="lx-crosshair" data-role="cross" x1="0" x2="0" y1="${m.t}" y2="${y(0)}" style="display:none"/>
      <circle class="lx-sel-dot" data-role="dot" r="4" cx="0" cy="0" style="display:none"/>
      <rect class="lx-hit" x="${m.l}" y="${m.t}" width="${W - m.l - m.r}" height="${y(0) - m.t}"/>
    </svg>`;
    const svg = host.querySelector('svg');
    const cross = svg.querySelector('[data-role="cross"]');
    const dot = svg.querySelector('[data-role="dot"]');
    const hit = svg.querySelector('.lx-hit');
    hit.addEventListener('mousemove', (ev) => {
      const box = svg.getBoundingClientRect();
      const px = ((ev.clientX - box.left) / box.width) * W;
      const p = points.reduce((a, b) => (Math.abs(x(b.n) - px) < Math.abs(x(a.n) - px) ? b : a));
      cross.setAttribute('x1', x(p.n)); cross.setAttribute('x2', x(p.n)); cross.style.display = '';
      dot.setAttribute('cx', x(p.n)); dot.setAttribute('cy', y(p.median)); dot.style.display = '';
      tooltip(opts.tip(p), ev);
    });
    hit.addEventListener('mouseleave', () => { cross.style.display = 'none'; dot.style.display = 'none'; tooltip(null); });
  }

  // Points on a time axis with a log token axis, so clean starts and
  // resumed journals stay legible together. point: { t, v, fill, tip, href }.
  // opts.trend: [{ t, v }] draws a line (the daily median); markers:
  // [{ t, label, title }] are labelled dashed lines.
  function timeScatter(host, points, opts = {}) {
    const W = host.clientWidth || 700;
    const H = opts.height || 240;
    const m = { l: 48, r: 12, t: 30, b: 24 };
    const t0 = opts.from;
    const t1 = Math.max(opts.to, t0 + 3600e3);
    const x = (t) => m.l + ((t - t0) / (t1 - t0)) * (W - m.l - m.r);
    const LADDER = [1e3, 2e3, 5e3, 1e4, 2e4, 5e4, 1e5, 2e5, 5e5, 1e6, 2e6, 5e6, 1e7];
    const values = finite(points.map((p) => p.v)).filter((v) => v > 0);
    const lo = [...LADDER].reverse().find((v) => v <= Math.min(...values)) || LADDER[0];
    const hi = LADDER.find((v) => v >= Math.max(...values)) || LADDER[LADDER.length - 1];
    const y = (v) => m.t + (1 - (Math.log(Math.max(v, lo)) - Math.log(lo)) / (Math.log(hi) - Math.log(lo))) * (H - m.t - m.b);
    const grid = LADDER.filter((v) => v >= lo && v <= hi).map((v) => `<line class="lx-grid-line" x1="${m.l}" x2="${W - m.r}" y1="${y(v)}" y2="${y(v)}"/><text x="${m.l - 8}" y="${y(v) + 4}" text-anchor="end">${tok(v)}</text>`).join('');
    const span = t1 - t0;
    const step = [3600e3, 3 * 3600e3, 6 * 3600e3, 12 * 3600e3, 864e5, 2 * 864e5, 7 * 864e5, 14 * 864e5, 30 * 864e5].find((s) => span / s <= Math.max(3, Math.floor((W - m.l) / 90))) || 60 * 864e5;
    const first = new Date(t0);
    first.setMinutes(0, 0, 0);
    if (step >= 864e5) first.setHours(0);
    const ticks = [];
    for (let t = first.getTime(); t <= t1; t += step) {
      if (t < t0) continue;
      const d = new Date(t);
      ticks.push(`<text x="${x(t)}" y="${H - 6}" text-anchor="middle">${step >= 864e5 ? `${MONTHS[d.getMonth()]} ${d.getDate()}` : clock(t)}</text>`);
    }
    let lastLabel = -Infinity;
    const markers = (opts.markers || []).filter((k) => k.t >= t0 && k.t <= t1).map((k) => {
      const mx = x(k.t);
      const show = mx - lastLabel > 80;
      if (show) lastLabel = mx;
      const end = mx > W - m.r - 140;
      return `<line class="lx-marker-line" x1="${mx}" x2="${mx}" y1="${m.t - 6}" y2="${y(lo)}"><title>${esc(k.title || k.label)}</title></line>${show ? `<text class="lx-marker-label" x="${end ? mx - 3 : mx + 3}" y="${m.t - 10}" text-anchor="${end ? 'end' : 'start'}">${esc(k.label)}</text>` : ''}`;
    }).join('');
    const trend = (opts.trend || []).length > 1
      ? `<path d="${opts.trend.map((p, i) => `${i ? 'L' : 'M'}${x(p.t).toFixed(1)} ${y(p.v).toFixed(1)}`).join(' ')}" class="lx-trend-line"/>${opts.trend.map((p) => `<circle cx="${x(p.t).toFixed(1)}" cy="${y(p.v).toFixed(1)}" r="2.5" class="lx-trend-dot"/>`).join('')}` : '';
    const dots = points.map((p, i) => `<circle class="lx-dot-mark" data-p="${i}" cx="${x(p.t).toFixed(1)}" cy="${y(p.v).toFixed(1)}" r="4" style="fill:${p.fill}"/>`).join('');
    host.innerHTML = `<svg class="lx-chart" width="${W}" height="${H}" viewBox="0 0 ${W} ${H}" role="img" aria-label="${esc(opts.label || '')}">
      ${grid}${markers}<line class="lx-axis-line" x1="${m.l}" x2="${W - m.r}" y1="${y(lo)}" y2="${y(lo)}"/>${ticks.join('')}${dots}${trend}
    </svg>`;
    host.querySelectorAll('[data-p]').forEach((el) => {
      const p = points[Number(el.dataset.p)];
      el.addEventListener('mousemove', (ev) => tooltip(p.tip, ev));
      el.addEventListener('mouseleave', () => tooltip(null));
      if (p.href) el.addEventListener('click', () => { location.href = p.href; });
    });
  }

  // Horizontal distribution rows: bucket, bar, count and share.
  function distribution(host, values, buckets, what, unit = 'sessions') {
    const total = finite(values).length;
    const rows = histogram(values, buckets);
    const top = Math.max(1, ...rows.map((r) => r.value));
    host.innerHTML = `<div class="lx-dist" role="table" aria-label="${esc(what)} distribution">${rows.map((r) => `<div class="lx-dist-row" role="row" title="${esc(`${what} ${r.label}: ${count(r.value)} ${unit}`)}">
        <span class="lx-num lx-dist-label" role="rowheader">${esc(r.label)}</span>
        <span class="lx-hbar" role="cell"><i style="width:${(r.value / top * 100).toFixed(1)}%;background:${r.fill || 'var(--colors-ink-muted)'}"></i></span>
        <span class="lx-num lx-right" role="cell">${count(r.value)}</span>
        <span class="lx-num lx-right lx-muted" role="cell">${pct(total ? r.value / total : null)}</span>
      </div>`).join('')}</div>`;
  }

  // A horizontal share bar list. row: { label, value, fill, note, tip, href }.
  const shareRows = (rows, format = count) => {
    const top = Math.max(1, ...rows.map((r) => r.value || 0));
    return `<div class="lx-hbars">${rows.map((r) => `<div class="lx-hbar-row">
        <span class="lx-ellipsis" title="${esc(r.title || r.label)}">${r.href ? `<a href="${esc(r.href)}">${esc(r.label)}</a>` : esc(r.label)}${r.tag ? ` <span class="lx-tag">${esc(r.tag)}</span>` : ''}</span>
        <span class="lx-hbar"><i style="width:${((r.value || 0) / top * 100).toFixed(1)}%;background:${r.fill || 'var(--colors-ink-muted)'}"></i></span>
        <span class="lx-num lx-right">${format(r.value)}</span>
        <span class="lx-num lx-right lx-muted">${r.note ?? ''}</span>
      </div>`).join('')}</div>`;
  };

  window.Lens = { sessions: sessionsPage, session: sessionPage, overview: overviewPage };
  const app = document.querySelector('[data-lens-page]');
  if (app?.dataset.lensPage === 'overview') overviewPage(app);
  if (app?.dataset.lensPage === 'sessions') sessionsPage(app);
  if (app?.dataset.lensPage === 'session') sessionPage(app);
})();
