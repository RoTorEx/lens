/* Interactive design-board proposal. The live dashboard does not load this file. */
(() => {
  'use strict';

  const root = document.querySelector('#app');
  const fixture = window.LensFixture;
  const page = root.dataset.page;
  const params = new URLSearchParams(location.search);
  const day = 864e5;
  const number = new Intl.NumberFormat('en-US');
  const compact = new Intl.NumberFormat('en-US', { notation: 'compact', maximumFractionDigits: 1 });
  const escape = (text) => String(text ?? '').replace(/[&<>"]/g, (c) => ({
    '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;',
  })[c]);
  const count = (value) => value == null ? '—' : number.format(value);
  const signed = (value) => value > 0 ? `+${count(value)}` : count(value);
  const estimate = (value) => value == null ? '—' : `~${count(value)}`;
  const age = (value, now) => {
    if (value == null) return '—';
    const days = (now - value) / day;
    if (days >= 1) return `~${Math.round(days)}d`;
    if (days * 24 >= 1) return `~${Math.round(days * 24)}h`;
    return `~${Math.max(1, Math.round(days * 1440))}m`;
  };
  function elapsed(ms) {
    if (ms == null) return 'Unavailable';
    if (ms < 1000) return `${ms} ms`;
    if (ms < 60000) return `${(ms / 1000).toFixed(1)} s`;
    const minutes = Math.floor(ms / 60000);
    if (minutes >= 60 * 24) return `${Math.floor(minutes / (60 * 24))}d ${Math.floor(minutes / 60) % 24}h`;
    if (minutes >= 60) return `${Math.floor(minutes / 60)}h ${minutes % 60}m`;
    return `${minutes}m ${Math.floor(ms / 1000) % 60}s`;
  }
  const client = (value) => value === 'claude' ? 'Claude Code' : 'Codex';
  const clientBadge = (value) => `<span class="lx-badge lx-beta-client"><i class="lx-swatch" aria-hidden="true"
    style="background:${value === 'claude' ? 'var(--colors-series2)' : 'var(--colors-series1)'}"></i>${client(value)}</span>`;
  const status = { recorded: 'Recorded', 'journal-only': 'Journal only', unavailable: 'Recording unavailable' };
  const boundary = {
    'first-request': 'First request', compaction: 'Compaction',
    'model-change': 'Model change', 'compaction-and-model-change': 'Compaction and model change',
    'request-source-change': 'Request source changed', 'insufficient-baseline': 'Comparison unavailable',
  };
  const categories = [
    ['startup', 'Startup'], ['system', 'System reminders'], ['result', 'Tool results'],
    ['prompt', 'User prompts'], ['attachment', 'Attachments'], ['call', 'Call arguments'],
    ['thinking', 'Thinking'], ['assistant', 'Assistant text'], ['summary', 'Compaction summary'],
  ];

  function url(view, overrides = {}, hash = '') {
    const next = new URLSearchParams(params);
    next.set('theme', resolveTheme());
    for (const [key, value] of Object.entries(overrides)) {
      if (value == null || value === '') next.delete(key);
      else next.set(key, value);
    }
    return `beta-${view}.html?${next}${hash}`;
  }

  function save(overrides) {
    for (const [key, value] of Object.entries(overrides)) {
      if (value == null || value === '') params.delete(key);
      else params.set(key, value);
    }
    history.replaceState(null, '', `?${params}${location.hash}`);
  }

  const resolveTheme = () => (params.get('theme') || document.documentElement.dataset.theme) === 'dark' ? 'dark' : 'light';
  document.documentElement.dataset.theme = resolveTheme();

  function shell(body, detail = null) {
    const back = url('sessions', { id: null, request: null }, detail ? `#row-${detail.short}` : '');
    root.innerHTML = `<header class="lx-topbar lx-beta-top">
      <a class="lx-brand" href="${escape(back)}">lens</a>
      ${detail ? `<a href="${escape(back)}">Sessions</a><span aria-hidden="true">/</span><span>${escape(detail.name)}</span>` : ''}
      <button class="lx-btn" data-theme-toggle type="button"></button>
    </header><main class="lx-page lx-beta-page">${body}</main>`;
    const toggle = root.querySelector('[data-theme-toggle]');
    const update = () => {
      toggle.textContent = resolveTheme() === 'dark' ? 'Light theme' : 'Dark theme';
      toggle.setAttribute('aria-label', `Switch to ${toggle.textContent.toLowerCase()}`);
    };
    toggle.onclick = () => {
      save({ theme: resolveTheme() === 'dark' ? 'light' : 'dark' });
      document.documentElement.dataset.theme = resolveTheme();
      root.querySelectorAll('a[href^="beta-"]').forEach((link) => {
        const target = new URL(link.href);
        target.searchParams.set('theme', resolveTheme());
        link.setAttribute('href', `${target.pathname.split('/').at(-1)}${target.search}${target.hash}`);
      });
      update();
    };
    update();
  }

  function list() {
    const periods = { '24h': 'Last 24 hours', '7d': 'Last 7 days', '30d': 'Last 30 days', all: 'All time' };
    const clients = { all: 'All clients', claude: 'Claude Code', codex: 'Codex' };
    const sorts = { last: 'Last request', peak: 'Peak input' };
    const state = {
      period: Object.hasOwn(periods, params.get('period')) ? params.get('period') : '7d',
      client: Object.hasOwn(clients, params.get('client')) ? params.get('client') : 'all',
      q: params.get('q') || '', sort: params.get('sort') === 'peak' ? 'peak' : 'last',
      direction: params.get('direction') === 'asc' ? 'asc' : 'desc',
      automated: params.get('automated') === '1',
    };
    const options = (values, value) => Object.entries(values).map(([key, text]) =>
      `<option value="${key}"${value === key ? ' selected' : ''}>${text}</option>`).join('');
    shell(`<div class="lx-header"><h1>Sessions</h1></div>
      <div class="lx-beta-filters">
        <label>Search<input type="search" name="q" value="${escape(state.q)}" placeholder="Session, project or ID"></label>
        <label>Period<select name="period">${options(periods, state.period)}</select></label>
        <label>Client<select name="client">${options(clients, state.client)}</select></label>
        <label class="lx-beta-checkbox"><input type="checkbox" name="automated"${state.automated ? ' checked' : ''}>
          <span data-automation></span></label>
      </div>
      <p class="lx-beta-summary" data-summary aria-live="polite"></p>
      <div class="lx-card lx-beta-table"><table class="lx-table lx-static" aria-label="Sessions"></table></div>`);
    const table = root.querySelector('table');

    function render() {
      const data = fixture.sessions({ period: state.period, client: state.client, state: params.get('state') });
      const q = state.q.trim().toLowerCase();
      const matching = data.sessions.filter((s) => `${s.name} ${s.project} ${s.id}`.toLowerCase().includes(q));
      const automated = matching.filter((s) => !!s.automation).length;
      const visible = matching.filter((s) => state.automated || !s.automation);
      const fields = visible.reduce((totals, s) => ({
        requests: totals.requests + s.periodUsage.requests,
        cached: totals.cached + s.periodUsage.cached,
        eligible: totals.eligible + s.periodUsage.cacheEligibleInput,
      }), { requests: 0, cached: 0, eligible: 0 });
      const cache = fields.eligible ? ` · ${Math.round(100 * fields.cached / fields.eligible)}% eligible cache share` : '';
      root.querySelector('[data-summary]').textContent = `${count(visible.length)} sessions · ${count(fields.requests)} requests in period${cache}`;
      root.querySelector('[data-automation]').textContent = `Show automated reviews (${count(automated)})`;
      const sort = state.sort;
      const sign = state.direction === 'asc' ? 1 : -1;
      visible.sort((a, b) => {
        if (a[sort] == null || b[sort] == null) return Number(a[sort] == null) - Number(b[sort] == null);
        return sign * (a[sort] - b[sort]);
      });
      const heading = (key) => {
        const active = sort === key;
        return `<th scope="col"${active ? ` aria-sort="${sign === 1 ? 'ascending' : 'descending'}"` : ''}>
          <button type="button" data-sort="${key}">${sorts[key]}${active ? (sign === 1 ? ' <span aria-hidden="true">↑</span>' : ' <span aria-hidden="true">↓</span>') : ''}</button></th>`;
      };
      table.innerHTML = `<thead><tr><th scope="col">Session</th><th scope="col">Client</th>
        ${heading('last')}${heading('peak')}<th scope="col" class="lx-beta-wide lx-right">Requests</th></tr></thead>
        <tbody>${visible.length ? visible.map((s) => `<tr>
          <td><a class="lx-beta-session-link" id="row-${escape(s.short)}" href="${escape(url('context', { id: s.id, request: null }))}">${escape(s.name)}</a>
            <span class="lx-beta-row-meta">${escape(s.project.split('/').slice(-2).join('/'))} · ${status[s.recordingStatus]}${s.automation ? ' · Automated review' : ''}</span></td>
          <td>${clientBadge(s.client)}<span class="lx-beta-row-meta">${escape(s.model || 'Model unavailable')}</span></td>
          <td class="lx-num">${age(s.last, data.now)}</td><td class="lx-num">${count(s.peak)}</td>
          <td class="lx-num lx-beta-wide lx-right">${count(s.requests)}</td></tr>`).join('')
          : '<tr><td colspan="5" class="lx-empty">No sessions in this view. Change the filters or include automated reviews.</td></tr>'}</tbody>`;
    }

    root.querySelectorAll('.lx-beta-filters input, .lx-beta-filters select').forEach((control) => {
      control.addEventListener(control.type === 'search' ? 'input' : 'change', () => {
        const value = control.type === 'checkbox' ? control.checked : control.value;
        state[control.name] = value;
        save({ [control.name]: control.type !== 'checkbox' ? value : value ? '1' : null });
        render();
      });
    });
    table.addEventListener('click', (event) => {
      const button = event.target.closest('[data-sort]');
      if (!button) return;
      state.direction = state.sort === button.dataset.sort && state.direction === 'desc' ? 'asc' : 'desc';
      state.sort = button.dataset.sort;
      save({ sort: state.sort, direction: state.direction });
      render();
      table.querySelector(`[data-sort="${state.sort}"]`).focus({ preventScroll: true });
    });
    render();
    const focused = document.getElementById(location.hash.slice(1));
    if (focused) focused.focus();
  }

  function sessionHeader(session) {
    const other = params.get('request');
    return `<div class="lx-header"><div><h1>${escape(session.name)}</h1>
      <div class="lx-meta">${clientBadge(session.client)} Latest model ${escape(session.model || 'unavailable')}
        · ${escape(session.project.split('/').slice(-2).join('/'))} · ${status[session.recordingStatus]}</div></div></div>
      <nav class="lx-beta-tabs" aria-label="Session views">
        ${['context', 'timing'].map((view) => `<a href="${escape(url(view, { id: session.id, request: other }))}"${page === view ? ' aria-current="page"' : ''}>${view === 'context' ? 'Context' : 'Timing'}</a>`).join('')}
      </nav>`;
  }

  function chart(host, rows, selected) {
    const w = Math.max(280, host.clientWidth);
    const h = 172;
    const left = 46, right = w - 16, top = 14, bottom = h - 26;
    const maxInput = rows.reduce((max, q) => Math.max(max, q.input || 0), 1);
    const scale = maxInput > 1000 ? 10 ** Math.floor(Math.log10(maxInput / 2)) : Math.max(1, Math.floor(maxInput / 4));
    const topValue = Math.ceil(maxInput / scale) * scale;
    const x = (i) => left + (right - left) * i / Math.max(1, rows.length - 1);
    const y = (value) => bottom - (bottom - top) * value / topValue;
    const axes = [0, 0.5, 1].map((p) =>
      `<line class="lx-grid-line" x1="${left}" x2="${right}" y1="${y(topValue * p)}" y2="${y(topValue * p)}"/>
       <text x="${left - 6}" y="${y(topValue * p) + 4}" text-anchor="end">${compact.format(topValue * p)}</text>`).join('');
    const coordinates = rows.map((q, i) => {
      if (q.input == null) return '';
      const instruction = i > 0 && !q.boundary && rows[i - 1].input != null ? 'H' : 'M';
      return instruction === 'H' ? `H${x(i)}V${y(q.input)}` : `M${x(i)},${y(q.input)}`;
    }).join(' ');
    const lines = rows.map((q, i) => i && q.boundary
      ? `<line class="lx-beta-boundary" x1="${x(i)}" x2="${x(i)}" y1="${top}" y2="${bottom}"><title>#${q.n} · ${boundary[q.boundary] || 'Boundary'}</title></line>` : '').join('');
    const step = Math.max(1, Math.ceil(rows.length / Math.max(2, (w - left) / 64)));
    const marks = rows.map((q, i) => i % step === 0 || i === rows.length - 1 && i % step > step / 2
      ? `<text x="${x(i)}" y="${bottom + 19}" text-anchor="middle">#${q.n}</text>` : '').join('');
    const i = rows.indexOf(selected);
    const xAt = x(i);
    const chosen = selected.input == null ? '' :
      `<circle class="lx-beta-selected" cx="${xAt}" cy="${y(selected.input)}" r="5"/>`;
    host.innerHTML = `<svg class="lx-chart lx-beta-context-chart" width="${w}" height="${h}" viewBox="0 0 ${w} ${h}"
        role="img" aria-label="Reported input by request. Use the request selector to choose a point.">
      ${axes}${lines}<path class="lx-beta-series" d="${coordinates}"/>${marks}
      <line class="lx-selected-line" x1="${xAt}" x2="${xAt}" y1="${top}" y2="${bottom}"/>${chosen}
      <rect class="lx-hit" x="${left}" y="${top}" width="${right - left}" height="${bottom - top}" data-plot/>
      </svg><div class="lx-tooltip" aria-hidden="true" data-point-tip></div>`;
    return (position) => rows[Math.min(rows.length - 1, Math.max(0, Math.round((position - left) / (right - left) * (rows.length - 1))))];
  }

  function categoriesRows(entries) {
    if (!entries.length) return '<p class="lx-secondary">There are no sized categories in this comparison.</p>';
    const max = Math.max(1, ...entries.map(([, value]) => Math.abs(value)));
    return `<dl class="lx-beta-bars">${entries.map(([label, value, residual]) => {
      const size = Math.abs(value) / max * 50;
      const left = value < 0 ? 50 - size : 50;
      return `<div><dt>${label}</dt><dd class="lx-num"><span class="lx-beta-bar" aria-hidden="true"><i${residual ? ' class="lx-beta-hatched"' : ''} style="left:${left}%;width:${size}%"></i></span>
        <span>${residual ? '' : '~'}${signed(value)}</span></dd></div>`;
    }).join('')}</dl>`;
  }

  function context(session) {
    const rows = session.requests;
    const requested = params.get('request');
    const fallback = rows.find((q) => q.key === session.largestRise?.key) || rows.at(-1);
    let current = rows.find((q) => q.key === requested) || fallback;
    const requestUrl = (key) => url('context', { id: session.id, request: key });
    const byTurn = Map.groupBy(rows, (q) => q.turn);
    shell(`${sessionHeader(session)}
      <div class="lx-beta-context-grid">
        <section class="lx-card lx-beta-card" aria-labelledby="chart-title">
          <div class="lx-beta-section-head"><h2 id="chart-title">Input by request</h2>
            <label>Request <select name="request">${rows.map((q) => `<option value="${escape(q.key)}">#${q.n}</option>`).join('')}</select></label></div>
          <div data-chart></div>
          <div class="lx-beta-chart-footer"><span>Tokens reported by provider</span>
          ${rows.some((q) => q.n > 1 && q.boundary) ? '<span><i class="lx-beta-dash" aria-hidden="true"></i>Comparison boundaries</span>' : ''}
          ${session.largestRise ? `<a data-request href="${escape(requestUrl(session.largestRise.key))}">Largest rise #${session.largestRise.n}</a>` : ''}</div>
          <div class="lx-beta-boundary-links">${rows.filter((q) => q.n > 1 && q.boundary).map((q) =>
            `<a data-request href="${escape(requestUrl(q.key))}">${boundary[q.boundary] || 'Boundary'} #${q.n}</a>`).join('')}</div>
        </section>
        <section class="lx-card lx-beta-card" aria-labelledby="change-title">
          <h2 id="change-title">Selected change</h2><div data-change aria-live="polite"></div>
        </section>
      </div>
      <section class="lx-card lx-beta-card" aria-labelledby="evidence-title">
        <h2 id="evidence-title" tabindex="-1">Tool calls that reached this request</h2><div data-evidence></div>
      </section>
      <div class="lx-beta-context-grid">
        <section class="lx-card lx-beta-card" aria-labelledby="iterations-title">
          <h2 id="iterations-title">Iterations</h2>
          <div class="lx-beta-iterations">${[...byTurn].reverse().map(([turn, reqs]) => `
            <details data-turn="${turn}"><summary><span>${escape(session.turns.find((t) => t.n === turn)?.prompt || 'Before the first recorded prompt')}</span>
              <span class="lx-beta-muted">#${reqs[0].n}–#${reqs.at(-1).n}</span></summary>
              <ul>${[...reqs].reverse().map((q) => `<li><a data-request href="${escape(requestUrl(q.key))}">#${q.n}</a>
                 <span class="lx-num">${count(q.input)}</span><span>${escape(boundary[q.boundary] || q.issued.map((call) => call.tool).join(' · ') || 'Model response')}
                 ${(session.followups || []).filter((f) => f.n === q.n).map((f) => `<span class="lx-beta-row-meta">Follow-up · ${escape(f.text)}</span>`).join('')}</span></li>`).join('')}</ul>
            </details>`).join('')}</div>
        </section>
        <section class="lx-card lx-beta-card" aria-labelledby="composition-title"><h2 id="composition-title">Request composition</h2><div data-composition></div></section>
      </div>`, session);

    const select = root.querySelector('select[name="request"]');
    const plot = root.querySelector('[data-chart]');
    let pointAt;
    const drawChart = () => { pointAt = chart(plot, rows, current); };

    function show() {
      select.value = current.key;
      drawChart();
      const evidence = fixture.context(session.id, current.n, session.revision, current.key);
      const change = evidence.change;
      const previous = rows.find((q) => q.key === change.fromKey);
      const reference = current.windowSource === 'baseline' ? ' reference' : '';
      const totals = current.ctx;
      const entries = categories.flatMap(([key, label]) => {
        const value = key === 'startup' ? change.startupDelta : change.categoryDeltas?.[key];
        return value == null || value === 0 ? [] : [[label, value]];
      });
      if (change.unattributedDelta != null) entries.push(['Unattributed', change.unattributedDelta, true]);
      const boundaryLabel = boundary[change.boundary];
      const whyUnavailable = change.membership === 'mixed' ? 'Comparison sources differ' : 'No comparable categories';
      root.querySelector('[data-change]').innerHTML = `
        <p class="lx-beta-amount">${boundaryLabel ? `<strong>${boundaryLabel}</strong>` :
          `<strong class="lx-mono">${signed(change.reportedDelta)}</strong>
          ${change.reportedDelta == null ? '<span>Reported change unavailable</span>' : '<span>reported tokens</span>'}`}</p>
        <p class="lx-beta-meta">${previous ? `<a data-request href="${escape(requestUrl(previous.key))}">#${previous.n}</a> → ` : ''}#${current.n} ·
          ${previous ? `${count(previous.input)} → ` : ''}${count(current.input)} input ·
          <span class="lx-beta-model">${escape(current.model || 'Model unavailable')}</span></p>
        ${change.categoryDeltas ? categoriesRows(entries) : `<p class="lx-secondary">${boundaryLabel ? '' : `${whyUnavailable}. `}Category changes unavailable.</p>`}
        ${change.categoryDeltas ? `<p class="lx-beta-note">${change.membership === 'snapshot' ? 'Recorded membership' : 'Journal order'} · ~ estimated sizes</p>` : ''}`;
      const toolRows = evidence.incoming.map((call) => {
        const hasSnapshot = call.resultMembership === 'snapshot';
        const args = hasSnapshot ? call.snapshotArgumentTokens : call.argumentTokens;
        const result = hasSnapshot ? call.snapshotResultTokens : call.resultTokens;
        const attachments = hasSnapshot ? call.snapshotAttachments : call.attach ? 1 : 0;
        return `<tr><td>${escape(call.description || call.tool)}${attachments ? `<span class="lx-beta-row-meta">Attachments present${hasSnapshot ? ` · ${count(attachments)}` : ''}</span>` : ''}</td>
          <td class="lx-num" title="${args == null ? 'Argument size unavailable' : 'Estimated argument tokens'}">${estimate(args)}</td>
          <td class="lx-num" title="${result == null ? 'Result text size unavailable' : 'Estimated result text tokens'}">${estimate(result)}</td>
          <td><a data-request href="${escape(requestUrl(call.fromKey))}">#${call.from} → #${current.n}</a></td>
          <td>${hasSnapshot ? 'Recorded membership' : 'Journal order'}</td></tr>`;
      }).join('');
      const sent = current.issued.map((call) => `<li>${escape(call.description || call.tool)} · args ${estimate(call.argumentTokens)} · result ${estimate(call.resultTokens)} ·
        ${call.toKey ? `<a data-request href="${escape(requestUrl(call.toKey))}">received at #${call.to}</a>` :
          call.state === 'unconfirmed' ? 'receipt unconfirmed' : 'receipt unavailable'}</li>`).join('');
      root.querySelector('[data-evidence]').innerHTML = `
        ${toolRows ? `<div class="lx-beta-tool-table"><table class="lx-table lx-static"><thead><tr><th scope="col">Tool</th>
          <th scope="col">Arguments</th><th scope="col">Result text</th><th scope="col">Request path</th><th scope="col">Evidence</th></tr></thead>
          <tbody>${toolRows}</tbody></table></div>` : '<p class="lx-secondary">No calls are linked to this request.</p>'}
        ${sent ? `<details class="lx-beta-issued"><summary>Calls issued by #${current.n}</summary><ul>${sent}</ul></details>` : ''}`;
      root.querySelector('[data-composition]').innerHTML = `
        <p class="lx-beta-meta">#${current.n} · ${count(current.input)} input${current.window ? ` · ${count(current.window)} window${reference}` : ''}</p>
        <dl class="lx-beta-composition">${categories.map(([key, label]) => {
          const value = key === 'startup' ? totals.startup : totals.tokens[key];
          const unsized = totals.unsized?.[key] || 0;
          return value == null || value === 0 && !unsized ? '' :
            `<div><dt>${label}${unsized ? ` · ${unsized} unsized` : ''}</dt><dd class="lx-num">${estimate(value)}</dd></div>`;
        }).join('')}<div><dt>Unattributed</dt><dd class="lx-num">${signed(totals.remainder)}</dd></div></dl>
        <p class="lx-beta-note">${totals.exact ? 'Recorded membership' : 'Journal order'} · ~ estimated sizes</p>`;
      root.querySelector(`[data-turn="${current.turn}"]`).open = true;
      root.querySelectorAll('[data-request]').forEach((link) => {
        const key = new URL(link.href).searchParams.get('request');
        if (key === current.key) link.setAttribute('aria-current', 'location');
        else link.removeAttribute('aria-current');
      });
    }

    function pick(request) {
      if (!request) return;
      current = request;
      save({ id: session.id, request: request.key });
      const timing = root.querySelector('.lx-beta-tabs a:last-child');
      timing.href = url('timing', { id: session.id });
      const notice = root.querySelector('[data-missing-request]');
      if (notice) notice.remove();
      show();
    }

    select.addEventListener('change', () => pick(rows.find((q) => q.key === select.value)));
    plot.addEventListener('click', (event) => {
      if (!event.target.hasAttribute('data-plot')) return;
      pick(pointAt(event.clientX - plot.getBoundingClientRect().left));
    });
    plot.addEventListener('pointermove', (event) => {
      const tip = plot.querySelector('[data-point-tip]');
      tip.classList.toggle('lx-show', event.target.hasAttribute('data-plot'));
      if (!event.target.hasAttribute('data-plot')) return;
      const x = event.clientX - plot.getBoundingClientRect().left;
      const q = pointAt(x);
      tip.textContent = `#${q.n} · ${count(q.input)} tokens${q.boundary ? ` · ${boundary[q.boundary] || 'Boundary'}` : ''}`;
      tip.style.left = `${Math.max(0, Math.min(x + 10, plot.clientWidth - tip.offsetWidth))}px`;
      tip.style.top = `${event.offsetY + 12}px`;
    });
    plot.addEventListener('pointerleave', () => plot.querySelector('[data-point-tip]').classList.remove('lx-show'));
    root.addEventListener('click', (event) => {
      if (event.button || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
      const link = event.target.closest('[data-request]');
      if (!link) return;
      event.preventDefault();
      const key = new URL(link.href).searchParams.get('request');
      const fromTree = link.closest('.lx-beta-iterations, [data-evidence]');
      pick(rows.find((q) => q.key === key));
      if (fromTree) root.querySelector('#evidence-title').focus();
      else select.focus({ preventScroll: true });
    });
    if (requested && requested !== current.key) {
      root.querySelector('.lx-beta-tabs').insertAdjacentHTML('afterend',
        '<p data-missing-request role="status">The linked request is unavailable. Showing the largest recorded rise.</p>');
    }
    new ResizeObserver(drawChart).observe(plot);
    show();
  }

  function timing(session) {
    const data = fixture.timing(session.id);
    const lanes = [
      ['Journal', 'Journal'], ['Span', 'Execution spans'], ['Log', 'Telemetry logs'],
      ['ApprovalStream', 'Host responses'], ['Harness', 'Harness hooks'],
    ];
    const events = [...data.events, ...data.approvals.map((a) => ({
      source: 'ApprovalStream', start: a.start, end: a.end, elapsedMs: a.end == null ? null : a.end - a.start,
      label: a.pending ? 'Awaiting host response' : 'Host response', outcome: a.resolution, clock: a.clock,
    }))].sort((a, b) => a.start - b.start);
    const at = events[0]?.start;
    const end = events.reduce((latest, event) => Math.max(latest, event.end ?? event.start), at ?? 0);
    const span = end - (at ?? end);
    const scale = Math.max(1, span);
    const formatEvent = (event) => event.source === 'Journal' && event.kind === 'Tool' ? `Call → result · ${event.label}` : event.label;
    const sourceNames = Object.fromEntries(lanes);
    const available = [
      ['Journal', data.sources.journal], ['Execution spans', data.sources.otlpTraces],
      ['Telemetry logs', data.sources.otlpLogs], ['Host responses', data.sources.approvalStream],
      ['Harness hooks', ['available', 'partial'].includes(data.sources.hooks)],
    ];
    shell(`${sessionHeader(session)}
      <dl class="lx-beta-time-facts lx-card">
        <div><dt>Journal span</dt><dd>${elapsed(data.journalSpanMs)}</dd></div>
        <div><dt>Permission wait</dt><dd>${elapsed(data.permissionWait.elapsedMs)}</dd></div>
        <div><dt>Host response</dt><dd>${elapsed(data.hostResponse.elapsedMs)}</dd></div>
        <div><dt>Recorded launches</dt><dd>${data.recordings.length || 'Unavailable'}</dd></div>
      </dl>
      <section class="lx-card lx-beta-card" aria-labelledby="timeline-title">
        <h2 id="timeline-title">Observed timeline</h2>
        <p class="lx-beta-meta">Elapsed since first observed event · points are timestamps · bars are recorded intervals</p>
        ${lanes.map(([source, name]) => {
          const items = events.flatMap((event, index) => (event.source === source ? [{ event, index }] : []));
          return `<div class="lx-beta-lane"><span>${name}</span><div class="lx-beta-track" aria-label="${name}">
            ${items.length ? items.map(({ event, index }) => {
              const position = (event.start - at) / scale * 100;
              const size = event.end != null ? (event.end - event.start) / scale * 100 : 0;
              return `<i aria-hidden="true" data-event="${index}" class="${size > 0 ? 'lx-beta-interval' : 'lx-beta-event'}" style="left:${position}%;width:${size}%"
                title="${escape(event.elapsedMs == null ? formatEvent(event) : `${formatEvent(event)} · ${elapsed(event.elapsedMs)}`)}"></i>`;
            }).join('') : '<span class="lx-beta-muted">No events available</span>'}</div></div>`;
        }).join('')}
        ${events.length ? `<div class="lx-beta-time-axis"><span>0 s</span><span>${elapsed(span)}</span></div>` : ''}
        <p class="lx-beta-note">Sources available · ${available.filter(([, present]) => present).map(([name]) => name).join(', ') || 'None'}
          ${data.sources.hooks === 'partial' ? ' · partial hook coverage' : ''}. A host response can be automated. Journal call-to-result time includes everything between those timestamps.</p>
      </section>
      <section class="lx-card lx-beta-card" aria-labelledby="events-title">
        <h2 id="events-title">Observed events</h2>
        <div class="lx-beta-tool-table lx-beta-event-list" role="region" tabindex="0" aria-labelledby="events-title">
          <table class="lx-table lx-static"><thead><tr><th scope="col">Elapsed</th><th scope="col">Event</th>
          <th scope="col">Duration</th><th scope="col">Source</th><th scope="col">Outcome</th></tr></thead><tbody>
          ${events.map((event, index) => {
            const n = event.source === 'Journal' && event.kind === 'Model' && data.revision === session.revision
              ? /^Request #(\d+)$/.exec(event.label)?.[1] : null;
            const request = n && session.requests.find((q) => q.n === Number(n));
            const label = escape(formatEvent(event));
            const loggedEvent = request ? `<a href="${escape(url('context', { id: session.id, request: request.key }))}">${label}</a>` : label;
            return `<tr id="event-${index}" tabindex="-1"><td class="lx-num">${elapsed(event.start - at)}</td><td>${loggedEvent}</td>
              <td class="lx-num">${event.elapsedMs == null ? '—' : elapsed(event.elapsedMs)}</td>
              <td>${sourceNames[event.source]}${event.clock ? ` · ${escape(event.clock)}` : ''}</td>
              <td>${escape(event.outcome ?? '—')}</td></tr>`;
          }).join('') || '<tr><td colspan="5" class="lx-empty">No observed events</td></tr>'}
        </tbody></table></div>
        ${data.recordings.length ? `<details class="lx-beta-issued"><summary>Launch durations</summary><ul>${data.recordings.map((run) =>
          `<li>Launch #${run.id} · ${elapsed(run.wallMs)} · ${count(run.sessionCount)} linked sessions · ${escape(run.status)}</li>`).join('')}</ul></details>` : ''}
      </section>`, session);
    root.querySelector('#timeline-title').closest('section').addEventListener('click', (input) => {
      const mark = input.target.closest('[data-event]');
      if (mark) root.querySelector(`#event-${mark.dataset.event}`).focus();
    });
  }

  if (page === 'sessions') list();
  else {
    const id = params.get('id') || (page === 'timing' ? 'c41d8e' : 'a3f9c1');
    const session = fixture.session(id);
    if (id !== session.id && id !== session.short) {
      shell('<div class="lx-card lx-empty"><strong>Session unavailable</strong><p>Open a session from the list.</p></div>');
    } else if (page === 'timing') timing(session);
    else context(session);
  }
})();
