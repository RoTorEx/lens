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

  const HOME = { data: null, error: null, sort: ['burn', -1] };
  const COLS = [
    ['title', 'Session', (s) => s.name, (s) => `<a class="dx-cut1" href="${D.base(s)}">${esc(s.name)}</a>`, (L) => plural(L.length, 'session'), 1],
    ['agent', 'Agent', (s) => client(s.client), (s) => client(s.client), () => '', 1],
    ['project', 'Project', (s) => s.project, (s) => `<span class="dx-cut1">${esc(s.project)}</span>`, () => '', 1],
    ['last', 'Last request', (s) => s.last, (s, d) => (s.last ? `${dayName(s.last, d.now, true)} ${clock(s.last)}` : dot), () => ''],
    ['requests', 'Requests', (s) => s.requests, (s) => int(s.requests), (L) => int(D.sum(L, (s) => s.requests))],
    ['cuts', 'Compacted', (s) => s.compactions, (s) => (s.compactions ? int(s.compactions) : dot), (L) => int(D.sum(L, (s) => s.compactions))],
    ['burn', 'Burned', (s) => s.sumInput, (s, d) => `<b>${fmt(s.sumInput)}</b>${bar(s.sumInput, d.max, 'start', 3)}`, (L) => fmt(D.sum(L, (s) => s.sumInput))],
  ];
  const table = () => {
    const d = HOME.data;
    const [key, dir] = HOME.sort;
    const value = COLS.find((c) => c[0] === key)[2];
    const L = [...d.sessions].sort((a, b) => { const x = value(a); const y = value(b); return (typeof x === 'string' ? x.localeCompare(y) : (x ?? 0) - (y ?? 0)) * dir; });
    d.max = Math.max(1, ...L.map((s) => s.sumInput));
    const head = COLS.map((c) => `<th class="${c[5] ? 'dx-l' : ''}"${key === c[0] ? ` aria-sort="${dir > 0 ? 'ascending' : 'descending'}"` : ''}><button type="button" ${act(`sort:${c[0]}`, () => { HOME.sort = [c[0], key === c[0] ? -dir : c[5] ? 1 : -1]; drawHome(); })}>${c[1]}${key === c[0] ? (dir > 0 ? ' ↑' : ' ↓') : ''}</button></th>`).join('');
    return `<table class="dx-table"><thead><tr>${head}</tr></thead><tbody><tr class="dx-sum">${COLS.map((c) => `<td class="${c[5] ? 'dx-l' : ''}">${c[4](L)}</td>`).join('')}</tr>${L.map((s) => `<tr class="dx-row" data-s="${esc(s.id)}" data-go="${D.base(s)}">${COLS.map((c) => `<td class="dx-c-${c[0]}${c[5] ? ' dx-l' : ''}">${c[3](s, d)}</td>`).join('')}</tr>`).join('')}</tbody></table>`;
  };
  function drawHome() {
    const d = HOME.data;
    const el = $('#dx-home');
    if (HOME.error) { el.innerHTML = message('Lens could not load the sessions', HOME.error.message); return; }
    if (!d) { el.innerHTML = message('Loading sessions…', 'Lens reads the logs on this computer. The first time can take a minute.'); return; }
    const top = $('#dx-table')?.scrollTop || 0;
    el.innerHTML = `<div class="dx-tools">${D.crumbs(null, null, null, d.sessions.length)}<span class="dx-sp"></span><p class="dx-tot"><b class="dx-big">${fmt(D.sum(d.sessions, (s) => s.sumInput))}</b> burned by sessions active in the last 7 days</p></div><div class="dx-col dx-grow" id="dx-table">${table()}</div><p class="dx-foot">Click a session to open it. Burned: everything the model read, repeats from cache included.</p>`;
    $('#dx-table').scrollTop = top;
  }
  const message = (title, body, extra = '') => `<div class="dx-msg"><strong>${esc(title)}</strong><p>${esc(body)}</p>${extra}</div>`;

  // ---------------------------------------------------------------- routes
  // "#", "#s/<id>", "#s/<id>/i5". The browser's Back works everywhere.
  const read = () => {
    const m = location.hash.match(/^#s\/([^/]+)(?:\/i(\d+))?$/);
    return m ? { id: decodeURIComponent(m[1]), it: m[2] ? m[2] - 1 : null } : { id: null, it: null };
  };
  const stories = new Map();
  let shown = null;
  function route() {
    const next = read();
    const was = { ...ST };
    if (next.id !== was.id) Object.assign(ST, { more: false, tab: 'ctx', sx: null, fit: false });
    if (next.id !== was.id || next.it !== was.it) ST.pt = null;
    Object.assign(ST, next);
    $('#dx-home').hidden = next.id !== null;
    $('#dx-one').hidden = next.id === null;
    if (next.id === null) {
      document.title = 'Lens · Home';
      $('#dx-one').innerHTML = '';
      shown = null;
      drawHome();
      if (was.id !== null) {
        const row = $(`[data-s="${CSS.escape(was.id)}"]`);
        row?.classList.add('dx-last');
        row?.scrollIntoView({ block: 'nearest' });
        $('a', row || undefined)?.focus({ preventScroll: true });
      }
      return;
    }
    if (stories.has(next.id)) { draw(); focusBack(was); } else load(next.id);
  }
  const focusBack = (was) => {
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
    if (ST.id === id) draw();
  }
  function draw() {
    const s = stories.get(ST.id);
    if (!s) return;
    const el = $('#dx-one');
    view.s = s;
    document.title = `Lens · ${s.name}`;
    if (!s.prompts.length) { el.innerHTML = `${D.crumbs(s)}${message('No requests in this log', 'Lens found the session, but its log has no usage counters.')}`; return; }
    if (ST.it !== null && !s.prompts[ST.it]) ST.it = null;
    const p = ST.it === null ? null : s.prompts[ST.it];
    const active = document.activeElement;
    const focus = shown === s && el.contains(active) && (active.id ? `#${active.id}` : active.dataset.a ? `[data-a="${CSS.escape(active.dataset.a)}"]` : active.getAttribute('aria-label') ? `[aria-label="${CSS.escape(active.getAttribute('aria-label'))}"]` : null);
    const keep = {};
    $$('[data-keep]', el).forEach((x) => { keep[x.dataset.keep] = x.scrollTop; });
    el.innerHTML = `${D.crumbs(s, p, null)}${D.sessionHtml(s, p)}`;
    D.afterSession(s, p);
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
  $('#dx-theme').onclick = () => {
    root.dataset.theme = theme() === 'dark' ? 'light' : 'dark';
    try { sessionStorage.setItem(THEME, root.dataset.theme); } catch { /* storage unavailable */ }
  };
  async function loadHome() {
    try { HOME.data = await api.home({ period: '7d' }); HOME.error = null; $('#dx-status').textContent = `Read at ${clock(HOME.data.now)}`; } catch (error) { HOME.error = error; }
    if (ST.id === null) drawHome();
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
    if (e.key === 'Escape' && tip.style.display === 'block') { showTip(0, 0, ''); return; }
    if (/INPUT|SELECT/.test(t.tagName) || e.metaKey || e.ctrlKey || e.altKey || ST.id === null || !view.s) return;
    if (e.key === 'Escape') { go(ST.it !== null ? D.base(view.s) : '#'); return; }
    const d = { ArrowRight: 1, ArrowLeft: -1 }[e.key];
    const h = d && !t.closest?.('#dx-tsc') && D.stepTo(d);
    if (h) { e.preventDefault(); go(h, true); }
  });
  let timer;
  addEventListener('resize', () => { clearTimeout(timer); timer = setTimeout(() => (ST.id === null ? drawHome() : draw()), 80); });
  addEventListener('hashchange', route);
  if (app.dataset.open && !location.hash) history.replaceState(null, '', location.pathname + location.search + app.dataset.open);
  route();
  loadHome();
})();
