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
      session: async (id) => fixture.session(id),
      context: async (id, request, revision) => fixture.context(id, null, revision, request),
      timing: async (id) => fixture.timing(id),
    }
    : {
      sessions: (q) => fetchJson(`/api/sessions?${new URLSearchParams({ period: q.period, client: q.client })}`),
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
    const s = a >= 1e9 ? `${(a / 1e9).toFixed(a >= 1e10 ? 0 : 1)}B` : a >= 1e6 ? `${(a / 1e6).toFixed(a >= 1e7 ? 0 : 1)}M` : a >= 1e3 ? `${(a / 1e3).toFixed(a >= 1e5 ? 0 : 1)}k` : `${a}`;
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

  function topbar(crumbs) {
    return `<header class="lx-topbar">
      <a class="lx-brand" href="${esc(listHref())}" data-role="home">${ICON.lens}lens</a>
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
    const PERIODS = { '24h': '24h', '7d': '7d', '30d': '30d', all: 'All' };
    const CLIENT_KEYS = ['all', ...Object.keys(CLIENTS)];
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
    root.innerHTML = `${topbar('<span class="lx-current">Sessions</span>')}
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
      s: null, key: null, view: view === 'timing' ? 'timing' : 'context',
      mode: 'input', open: new Set(), openReq: new Set(), expanded: new Set(['result']),
      ctx: new Map(), timing: null, timingFilter: 'all', notice: null, staleRetry: false,
    };
    root.innerHTML = `${topbar(`<a href="${esc(listHref(id))}" data-role="back">Sessions</a><span aria-hidden="true">/</span><span class="lx-current" data-role="crumb">${esc(id || 'Session')}</span>`)}
      <main class="lx-page lx-session-page" data-role="body">${loading('the session')}</main>`;
    const body = root.querySelector('[data-role="body"]');
    let loadId = 0;
    let timingId = 0;

    const current = () => state.s?.byKey.get(state.key) || null;
    const requestHref = (key) => link('session.html', { id: state.s.id, request: key });
    const viewHref = (view) => link('session.html', { id: state.s?.id || id, request: state.key, view: view === 'timing' ? 'timing' : null });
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
      if (!state.s.requests.length) {
        body.querySelector('[data-role="view"]').innerHTML = '<div class="lx-card"><div class="lx-empty"><strong>No recorded model requests yet</strong>The journal has no usage sample. Use Refresh after the client sends a request.</div></div>';
        return;
      }
      renderContext();
    }

    function switchView(view, focusTab = true) {
      if (view === state.view) return;
      state.view = view;
      saveParams({ view: view === 'timing' ? 'timing' : null });
      renderShell();
      if (view === 'timing') loadTiming();
      if (focusTab) body.querySelector(`.lx-tabs [data-view="${view}"]`)?.focus();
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
      resizeFrame = requestAnimationFrame(() => { if (state.s?.requests.length && state.view === 'context') renderChart(); });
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

  window.Lens = { sessions: sessionsPage, session: sessionPage };
  const app = document.querySelector('[data-lens-page]');
  if (app?.dataset.lensPage === 'sessions') sessionsPage(app);
  if (app?.dataset.lensPage === 'session') sessionPage(app);
})();
