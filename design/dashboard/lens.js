// Lens dashboard prototype: a deterministic synthetic fixture shaped like the
// Lens index, and the renderers for the Sessions and Session pages. Colours
// come only from tokens.css through var(); see DESIGN.md.
(() => {
  'use strict';

  // ---------------------------------------------------------------- fixture
  const NOW = Date.UTC(2026, 10, 28, 16, 40);
  const MIN = 60e3;
  const DAY = 1440 * MIN;
  const WINDOW = 200000;
  const THRESHOLD = 150000;
  const COMPACT_AT = 0.82 * WINDOW;

  const CATS = {
    startup: { label: 'Startup context', fill: 'var(--colors-series1)', note: 'Instructions, skills, tool schemas, system' },
    tools: { label: 'Tool results', fill: 'var(--colors-series2)', note: 'Visible text of linked results' },
    conv: { label: 'Conversation', fill: 'var(--colors-series3)', note: 'Prompts and assistant output' },
    attach: { label: 'Attachments', fill: 'var(--colors-series4)', note: 'Images and documents' },
    unattr: { label: 'Unattributed', fill: 'hatch', note: 'Reported rise minus linked estimates' },
  };
  const CAT_ORDER = ['startup', 'tools', 'conv', 'attach', 'unattr'];
  const CLIENTS = {
    claude: { label: 'Claude Code', fill: 'var(--colors-series1)' },
    codex: { label: 'Codex', fill: 'var(--colors-series2)' },
  };

  // id, name, project, client, model, minutes since last request, duration (min), size
  const ROWS = [
    ['a3f9c1', 'Design the analytics dashboard', 'dev-tools/lens', 'claude', 'claude-opus-5-5', 38, 124, 1.3],
    ['7be204', 'Attachment evidence in request view', 'dev-tools/lens', 'claude', 'claude-opus-5-5', 190, 96, 0.9],
    ['c41d8e', 'Wallet edit flow and validation', 'finance/tracker', 'codex', 'gpt-5.5-codex', 320, 71, 0.8],
    ['19fa77', 'Port quota charts to the nest board', 'sandbox/ai-crows-nest', 'claude', 'claude-sonnet-5-5', 1560, 142, 1.1],
    ['e2c0b9', 'Release v0.3.3', 'dev-tools/lens', 'codex', 'gpt-5.5-codex', 1800, 34, 0.35],
    ['5d6e13', 'Weekly harness review', 'config', 'claude', 'claude-opus-5-5', 2640, 58, 0.7],
    ['0a92fd', 'Codex journal reader refactor', 'dev-tools/lens', 'codex', 'gpt-5.5-codex', 3000, 165, 1.35],
    ['b8317a', 'Calendar busy-time dedupe', 'workflows/slot-sync', 'codex', 'gpt-5.5-codex', 4520, 48, 0.55],
    ['f07c42', 'Deck import and card review', 'learning/anki', 'claude', 'claude-sonnet-5-5', 4920, 63, 0.6],
    ['6e5b90', 'Notification copy revision', 'dev-tools/ai-fleet', 'claude', 'claude-opus-5-5', 5850, 88, 0.95],
    ['2c7d31', 'hi', 'dev-tools/lens', 'claude', 'claude-opus-5-5', 6160, 1, 0],
    ['d93a06', 'iTerm launcher signing', 'dev-tools/lens', 'codex', 'gpt-5.5-codex', 6480, 52, 0.6],
    ['8f14e5', 'Hop routing for archive scope', 'dev-tools/hop', 'claude', 'claude-sonnet-5-5', 7300, 37, 0.45],
    ['41bc6d', 'Home screen plan progress', 'finance/tracker', 'claude', 'claude-opus-5-5', 7700, 131, 1.15],
    ['ab0e77', 'Session timeline hook events', 'dev-tools/lens', 'claude', 'claude-opus-5-5', 8100, 176, 1.4],
    ['3e8a52', 'Treadmill sync script', 'workflows/grist', 'codex', 'gpt-5.5-codex', 8700, 29, 0.4],
    ['97d2c4', 'Kernel proposal loop', 'platform/vibecoding-kernel', 'claude', 'claude-opus-5-5', 9020, 74, 0.75],
    ['c5f1a8', 'Docket inbox triage', 'dev-tools/docket', 'codex', 'gpt-5.5-codex', 9640, 45, 0.5],
    ['e61b3f', 'Startup baseline comparison', 'dev-tools/lens', 'codex', 'gpt-5.5-codex', 12960, 92, 0.9],
    ['4a7c09', 'Recipe extraction from a clip', 'workflows/recipes', 'claude', 'claude-sonnet-5-5', 17280, 40, 0.5],
    ['d0f8b2', 'Index rebuild under contention', 'dev-tools/lens', 'claude', 'claude-opus-5-5', 24480, 150, 1.3],
    ['72e9ad', 'Invoice matching rules', 'business/jdg', 'claude', 'claude-opus-5-5', 33120, 66, 0.7],
  ];

  const PROMPTS = [
    'Look at how design boards work in the other repos',
    'Collect the plan and the bootstrap',
    'Why does input jump after the compaction?',
    'Run make check and fix the clippy warnings',
    'Add dark theme tokens and validate the palette',
    'Compare the layout with the tracker board',
    'Link the call tree to the donut selection',
    'Write the changelog entry',
    'Check the narrow pane layout',
    'Explain the unattributed growth on this request',
    'Commit and push',
    'Review the diff once more',
    'Port the chart legend from the reference',
    'Split request evidence into its own view',
    'Add a fixture with two compactions',
  ];

  const STARTUP = {
    claude: [['CLAUDE.md and rules', 4200], ['Skills catalog', 2600], ['Tool schemas', 11800], ['System prompt', 3100]],
    codex: [['AGENTS.md envelope', 5200], ['Skills catalog', 1900], ['Tool schemas', 7400], ['System context', 2400]],
  };
  const TOOLS = {
    claude: [
      ['Read', 'tools', 30, [1200, 15000], ['src/tui/context.rs', 'src/index.rs', 'BUSINESS.md', 'design/AGENTS.md', 'src/journal.rs', 'README.md']],
      ['Bash', 'tools', 22, [150, 9000], ['cargo test --locked', 'make check', 'git diff --stat', 'rg -n compaction src', 'gh pr view']],
      ['Grep', 'tools', 14, [120, 3600], ['"compaction" src/', '"peak" src/tui', 'fn render']],
      ['Edit', 'tools', 14, [100, 900], ['src/tui/context.rs', 'components.css', 'ROADMAP.md']],
      ['Glob', 'tools', 6, [60, 900], ['design/**/*.html', 'src/**/*.rs']],
      ['WebFetch', 'tools', 5, [2500, 12500], ['ratatui.rs/concepts', 'frameground README']],
      ['mcp__linear', 'tools', 4, [700, 5400], ['VPM-57', 'VPM-51']],
      ['Screenshot', 'attach', 5, [1300, 1800], ['board.png', 'terminal.png']],
    ],
    codex: [
      ['shell', 'tools', 46, [150, 13000], ['cargo test --locked', 'sed -n 1,200p src/index.rs', 'rg -n usage src', 'make check', 'git log --oneline -20']],
      ['apply_patch', 'tools', 22, [100, 1200], ['src/journal.rs', 'src/review.rs', 'Makefile']],
      ['view_image', 'attach', 5, [1300, 1800], ['screenshot.png']],
      ['web_search', 'tools', 6, [2000, 8000], ['sqlite wal reader contention']],
      ['mcp linear', 'tools', 5, [700, 5000], ['VPM-56']],
      ['update_plan', 'tools', 8, [60, 300], ['plan']],
    ],
  };

  const hash = (s) => { let h = 2166136261; for (const c of s) h = Math.imul(h ^ c.charCodeAt(0), 16777619); return h >>> 0; };
  const rng = (seed) => { let s = seed >>> 0; return () => { s = (Math.imul(s, 1664525) + 1013904223) >>> 0; return s / 4294967296; }; };
  const between = (r, [a, b]) => Math.round(a + (b - a) * r() * r());
  const pick = (r, list) => list[Math.floor(r() * list.length)];
  const weighted = (r, list) => {
    let roll = r() * list.reduce((t, x) => t + x[2], 0);
    for (const item of list) { roll -= item[2]; if (roll <= 0) return item; }
    return list[list.length - 1];
  };
  const total = (acc) => CAT_ORDER.reduce((t, k) => t + acc[k], 0);

  function buildSession(row) {
    const [id, name, project, client, model, ageMin, durMin, size] = row;
    const r = rng(hash(id));
    const last = NOW - ageMin * MIN;
    const created = last - durMin * MIN;
    const startupItems = STARTUP[client];
    const startupTotal = startupItems.reduce((t, [, v]) => t + v, 0);
    const tiny = size === 0;
    const turnCount = tiny ? 1 : Math.max(2, Math.round((5 + r() * 6) * size));
    const requests = [];
    const compactions = [];
    const turns = [];
    let acc = { startup: startupTotal, tools: 0, conv: 0, attach: 0, unattr: 0 };
    let n = 0;
    for (let t = 0; t < turnCount; t++) {
      const prompt = tiny ? 'hi' : PROMPTS[(hash(id) + t * 7) % PROMPTS.length];
      const promptTokens = tiny ? 4 : between(r, [60, 1400]);
      acc.conv += promptTokens;
      const turn = { kind: 'turn', name: prompt, turn: t + 1, children: [{ kind: 'leaf', name: 'Prompt', cat: 'conv', value: promptTokens }] };
      const count = tiny ? 1 : 2 + Math.floor(r() * 8 * Math.min(size, 1.2));
      for (let k = 0; k < count; k++) {
        n += 1;
        const calls = [];
        const callCount = tiny || k === 0 ? 0 : Math.floor(r() * 3.2);
        for (let c = 0; c < callCount; c++) {
          const tool = weighted(r, TOOLS[client]);
          const roll = r();
          const call = { tool: tool[0], cat: tool[1], target: pick(r, tool[4]), value: between(r, tool[3]), status: roll < 0.05 ? 'failed' : roll < 0.09 ? 'unlinked' : 'linked' };
          calls.push(call);
          acc[call.cat] += call.value;
        }
        const out = tiny ? 9 : between(r, [80, 1100]);
        acc.conv += out;
        let un = tiny ? 0 : Math.round((r() - 0.5) * 1400);
        if (!tiny && r() < 0.05) un = between(r, [2500, 7000]);
        acc.unattr = Math.max(0, acc.unattr + un);
        const input = total(acc);
        const prev = requests[requests.length - 1];
        const afterCompaction = compactions.length > 0 && compactions[compactions.length - 1].after === n - 1;
        requests.push({ n, turn: t + 1, prompt, input, delta: prev ? input - prev.input : null, afterCompaction, calls, out, un, comp: { ...acc } });
        const children = calls.map((c) => ({ kind: 'leaf', name: c.tool, detail: c.target, cat: c.cat, value: c.value, req: n }));
        children.push({ kind: 'leaf', name: 'Assistant output', cat: 'conv', value: out, req: n });
        if (un > 0) children.push({ kind: 'leaf', name: 'Unattributed', cat: 'unattr', value: un, req: n });
        turn.children.push({ kind: 'request', name: `#${n}`, req: n, children });
        if (input > COMPACT_AT) {
          compactions.push({ after: n, before: input });
          acc = { startup: startupTotal, tools: 0, conv: between(r, [6000, 11000]), attach: 0, unattr: 0 };
        }
      }
      turns.push(turn);
    }
    requests.forEach((q, i) => { q.at = created + ((i + 0.5) / requests.length) * (last - created); });

    const peak = requests.reduce((a, b) => (b.input > a.input ? b : a));
    const rises = requests.filter((q) => q.delta > 0 && !q.afterCompaction).sort((a, b) => b.delta - a.delta);
    const toolTotals = new Map();
    for (const q of requests) for (const c of q.calls) {
      const t = toolTotals.get(c.tool) || { name: c.tool, cat: c.cat, value: 0, calls: 0 };
      t.value += c.value; t.calls += 1; toolTotals.set(c.tool, t);
    }
    const tools = [...toolTotals.values()].sort((a, b) => b.value - a.value);
    const toolEst = tools.reduce((t, x) => t + x.value, 0);
    const recorded = r() < 0.7;
    const root = {
      kind: 'session', name,
      children: [
        { kind: 'startup', name: 'Startup context', cat: 'startup', children: startupItems.map(([label, value]) => ({ kind: 'leaf', name: label, cat: 'startup', value })) },
        ...turns,
      ],
    };
    sumTree(root, null);
    return {
      id, name, project: `~/…/${project}`, client, model, created, last,
      requests, compactions, turns: turnCount, root, tools, toolEst,
      calls: tools.reduce((t, x) => t + x.calls, 0),
      peak, rise: rises[0] || null, rises: rises.slice(0, 5),
      sumInput: requests.reduce((t, q) => t + q.input, 0),
      cacheShare: tiny ? 0 : 0.86 + r() * 0.11,
      wall: recorded ? durMin : null,
      wait: recorded ? Math.round(durMin * (0.02 + r() * 0.08)) : null,
    };
  }

  function sumTree(node, parent) {
    node.parent = parent;
    if (node.children) node.value = node.children.reduce((t, c) => t + sumTree(c, node), 0);
    return node.value;
  }

  const SESSIONS = ROWS.map(buildSession);
  const byId = (id) => SESSIONS.find((s) => s.id === id);

  // ---------------------------------------------------------------- format
  const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));
  const tok = (v) => {
    const a = Math.abs(v);
    const s = a >= 1e6 ? `${(a / 1e6).toFixed(a >= 1e7 ? 0 : 1)}M` : a >= 1e3 ? `${(a / 1e3).toFixed(a >= 1e5 ? 0 : 1)}k` : `${a}`;
    return v < 0 ? `−${s}` : s;
  };
  const signed = (v) => (v == null ? '—' : v > 0 ? `+${tok(v)}` : tok(v));
  const pct = (v) => `${Math.round(v * 100)}%`;
  const ago = (t) => {
    const m = Math.round((NOW - t) / MIN);
    return m < 60 ? `~${m}m` : m < 1440 ? `~${Math.round(m / 60)}h` : `~${Math.round(m / 1440)}d`;
  };
  const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];
  const pad = (v) => String(v).padStart(2, '0');
  const stamp = (t) => { const d = new Date(t); return `${MONTHS[d.getMonth()]} ${d.getDate()}, ${pad(d.getHours())}:${pad(d.getMinutes())}`; };
  const clock = (t) => { const d = new Date(t); return `${pad(d.getHours())}:${pad(d.getMinutes())}`; };
  const duration = (m) => (m == null ? '—' : m < 60 ? `${m}m` : `${Math.floor(m / 60)}h ${pad(m % 60)}m`);
  const clip = (s, chars) => (s.length > chars ? `${s.slice(0, Math.max(1, chars - 1))}…` : s);

  // ---------------------------------------------------------------- shared UI
  const params = new URLSearchParams(location.search);
  const ICON = {
    lens: '<svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"><circle cx="10.5" cy="10.5" r="6.5"/><path d="M15.5 15.5 21 21"/><path d="M7.5 12.5l2-3 2 2 2-3" stroke-width="1.8"/></svg>',
    search: '<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"><circle cx="11" cy="11" r="7"/><path d="M20 20l-3.5-3.5"/></svg>',
    theme: '<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M21 12.8A9 9 0 1 1 11.2 3a7 7 0 0 0 9.8 9.8z"/></svg>',
    refresh: '<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"><path d="M20 11a8 8 0 1 0-2.3 5.7"/><path d="M20 4v7h-7"/></svg>',
    warn: '<svg width="12" height="12" viewBox="0 0 24 24" fill="currentColor"><path d="M12 2 1 21h22L12 2zm1 15h-2v-2h2v2zm0-4h-2V9h2v4z"/></svg>',
    copy: '<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><rect x="9" y="9" width="12" height="12" rx="2"/><path d="M5 15V5a2 2 0 0 1 2-2h10"/></svg>',
    term: '<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M4 17l6-5-6-5M12 19h8"/></svg>',
    fail: '<svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="3" stroke-linecap="round"><path d="M6 6l12 12M18 6 6 18"/></svg>',
    ok: '<svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="3" stroke-linecap="round"><path d="M5 12l5 5 9-10"/></svg>',
  };

  function applyTheme() {
    const theme = params.get('theme');
    if (theme === 'light' || theme === 'dark') document.documentElement.dataset.theme = theme;
  }
  const currentTheme = () => document.documentElement.dataset.theme
    || (matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light');
  const link = (page, extra = {}) => {
    const q = new URLSearchParams({ ...extra, theme: currentTheme() });
    return `${page}?${q}`;
  };

  function topbar(crumbs) {
    return `<header class="lx-topbar">
      <a class="lx-brand" href="${link('sessions.html')}">${ICON.lens}lens</a>
      <nav class="lx-crumbs">${crumbs}</nav>
      <div class="lx-topbar-end">
        <span><span class="lx-dot"></span> Index current · refreshed 2 min ago</span>
        <button class="lx-btn" type="button">${ICON.refresh}Refresh</button>
        <button class="lx-btn lx-icon" type="button" data-action="theme" aria-label="Toggle theme">${ICON.theme}</button>
      </div>
    </header>`;
  }
  function bindTopbar(root) {
    root.querySelector('[data-action="theme"]').addEventListener('click', () => {
      document.documentElement.dataset.theme = currentTheme() === 'dark' ? 'light' : 'dark';
    });
  }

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
  const clientBadge = (c) => `<span class="lx-badge"><span class="lx-swatch" style="background:${CLIENTS[c].fill}"></span>${CLIENTS[c].label}</span>`;

  function kpi(label, value, note, bar) {
    const barHtml = bar ? `<div class="lx-kpi-bar"><span style="width:${Math.min(100, bar.value * 100)}%"></span><i style="left:${bar.mark * 100}%"></i></div>` : '';
    return `<div class="lx-kpi"><div class="lx-kpi-label">${label}</div><div class="lx-kpi-value">${value}</div><div class="lx-kpi-note">${note}</div>${barHtml}</div>`;
  }

  // ---------------------------------------------------------------- donut
  function donut(host, comp, center, options = {}) {
    const entries = CAT_ORDER.map((cat) => ({ cat, value: comp[cat] })).filter((e) => e.value > 0);
    const sum = entries.reduce((t, e) => t + e.value, 0);
    const size = 200;
    const R = 92;
    const r0 = 62;
    const hid = `hatch-${Math.random().toString(36).slice(2, 8)}`;
    let a = -Math.PI / 2;
    const arcs = entries.map((e) => {
      const sweep = (e.value / sum) * Math.PI * 2;
      const a0 = a;
      const a1 = a + sweep;
      a = a1;
      const large = sweep > Math.PI ? 1 : 0;
      const p = (rad, ang) => `${(size / 2 + rad * Math.cos(ang)).toFixed(2)} ${(size / 2 + rad * Math.sin(ang)).toFixed(2)}`;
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
        <td><span class="lx-cat">${swatch(e.cat)}${CATS[e.cat].label}</span></td>
        <td class="lx-right">${e.cat === 'startup' || e.cat === 'unattr' ? '' : '~'}${tok(e.value)}</td>
        <td class="lx-right lx-pct">${pct(e.value / sum)}</td></tr>`).join('')}</table>
    </div>`;
    const svg = host.querySelector('svg');
    const set = (cat) => {
      svg.classList.toggle('lx-dim', !!cat);
      host.querySelectorAll('[data-cat]').forEach((el) => el.classList.toggle('lx-on', el.dataset.cat === cat));
    };
    host.querySelectorAll('[data-cat]').forEach((el) => {
      const e = entries.find((x) => x.cat === el.dataset.cat);
      el.addEventListener('mouseenter', () => set(e.cat));
      el.addEventListener('mousemove', (ev) => tooltip(`<b>${CATS[e.cat].label}</b><div class="lx-tt-muted">${CATS[e.cat].note}</div>${ttRow('tokens', tok(e.value))}${ttRow('share', pct(e.value / sum))}${options.scope ? ttRow('scope', esc(options.scope)) : ''}`, ev));
      el.addEventListener('mouseleave', () => { set(null); tooltip(null); });
    });
  }

  // ---------------------------------------------------------------- sessions page
  function sessionsPage(root) {
    applyTheme();
    const state = { query: '', period: '7d', client: 'all', sort: { key: 'last', dir: -1 }, empty: params.get('state') === 'empty' };
    const PERIODS = { '24h': 1, '7d': 7, '30d': 30, all: Infinity };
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
        <section class="lx-kpis" data-role="kpis"></section>
        <section class="lx-grid">
          <div class="lx-card lx-span-8"><div class="lx-card-head"><h2>Peak input by session</h2><span class="lx-sub">Each point is a session at its last request</span>
            <div class="lx-card-head-end lx-legend"><span><span class="lx-swatch" style="background:${CLIENTS.claude.fill}"></span>Claude Code</span><span><span class="lx-swatch" style="background:${CLIENTS.codex.fill}"></span>Codex</span><span><span class="lx-swatch-line"></span>150k inspection threshold</span></div></div>
            <div data-role="scatter"></div></div>
          <div class="lx-card lx-span-4"><div class="lx-card-head"><h2>What fills the peaks</h2><span class="lx-sub">Composition at each session’s peak</span></div><div data-role="mix"></div></div>
          <div class="lx-card lx-span-12" style="padding:0"><table class="lx-table" data-role="table"></table></div>
        </section>
      </main>`;
    bindTopbar(root);

    const visible = () => {
      if (state.empty) return [];
      const q = state.query.trim().toLowerCase();
      return SESSIONS.filter((s) => (NOW - s.last) / DAY <= PERIODS[state.period]
        && (state.client === 'all' || s.client === state.client)
        && (!q || `${s.name} ${s.project} ${s.id}`.toLowerCase().includes(q)));
    };
    const sortValue = {
      last: (s) => s.last, created: (s) => s.created, requests: (s) => s.requests.length,
      peak: (s) => s.peak.input, compactions: (s) => s.compactions.length, wall: (s) => s.wall ?? -1, name: (s) => s.name.toLowerCase(),
    };
    const open = (id) => { location.href = link('session.html', { id }); };

    function render() {
      root.querySelectorAll('[data-role="period"] button').forEach((b) => b.setAttribute('aria-pressed', b.dataset.value === state.period));
      root.querySelectorAll('[data-role="client"] button').forEach((b) => b.setAttribute('aria-pressed', b.dataset.value === state.client));
      const list = visible();
      const reqs = list.reduce((t, s) => t + s.requests.length, 0);
      const peaks = list.map((s) => s.peak.input).sort((a, b) => a - b);
      const median = peaks.length ? peaks[Math.floor(peaks.length / 2)] : 0;
      const over = list.filter((s) => s.peak.input >= THRESHOLD).length;
      const eligible = list.filter((s) => s.cacheShare > 0);
      const cache = eligible.reduce((t, s) => t + s.cacheShare * s.sumInput, 0) / Math.max(1, eligible.reduce((t, s) => t + s.sumInput, 0));
      const est = list.reduce((t, s) => t + s.toolEst, 0);
      root.querySelector('[data-role="kpis"]').innerHTML = [
        kpi('Sessions', list.length, `${list.filter((s) => s.client === 'claude').length} Claude Code · ${list.filter((s) => s.client === 'codex').length} Codex`),
        kpi('Requests', reqs.toLocaleString('en-US'), `${list.reduce((t, s) => t + s.turns, 0)} prompts`),
        kpi('Median peak', list.length ? tok(median) : '—', 'of the 200k window', list.length ? { value: median / WINDOW, mark: THRESHOLD / WINDOW } : null),
        kpi('Over 150k', over, over ? `<span class="lx-flag">${ICON.warn} worth inspecting</span>` : 'none in period'),
        kpi('Cache share', eligible.length ? pct(cache) : '—', 'cache reads of eligible input'),
        kpi('Tool results', list.length ? `~${tok(est)}` : '—', `${list.reduce((t, s) => t + s.calls, 0)} calls, visible text`),
      ].join('');

      const mix = { startup: 0, tools: 0, conv: 0, attach: 0, unattr: 0 };
      for (const s of list) for (const k of CAT_ORDER) mix[k] += s.peak.comp[k];
      const mixHost = root.querySelector('[data-role="mix"]');
      if (list.length) donut(mixHost, mix, { value: tok(total(mix)), label: `${list.length} peaks` }, { scope: 'sum of session peaks' });
      else mixHost.innerHTML = '<div class="lx-empty">No peaks to compose</div>';

      scatter(root.querySelector('[data-role="scatter"]'), list, PERIODS[state.period], open);

      const sorted = [...list].sort((a, b) => {
        const va = sortValue[state.sort.key](a);
        const vb = sortValue[state.sort.key](b);
        return (va < vb ? -1 : va > vb ? 1 : 0) * state.sort.dir;
      });
      const th = (key, label, right) => {
        const active = state.sort.key === key;
        return `<th class="lx-sortable${right ? ' lx-right' : ''}" data-sort="${key}"${active ? ` aria-sort="${state.sort.dir < 0 ? 'descending' : 'ascending'}"` : ''}>${label}${active ? (state.sort.dir < 0 ? ' ↓' : ' ↑') : ''}</th>`;
      };
      const table = root.querySelector('[data-role="table"]');
      table.innerHTML = `<thead><tr>${th('name', 'Session')}<th>Client</th><th>Model</th>${th('last', 'Last request')}${th('created', 'Created')}${th('requests', 'Requests', true)}${th('peak', 'Peak input', true)}<th>Growth</th><th>Top tool</th>${th('compactions', 'Compactions', true)}${th('wall', 'Wall time', true)}</tr></thead>
        <tbody>${sorted.length ? sorted.map((s) => {
          const top = s.tools[0];
          return `<tr data-id="${s.id}">
            <td><div class="lx-name">${esc(s.name)}</div><div class="lx-path">${s.id} · ${esc(s.project)}</div></td>
            <td>${clientBadge(s.client)}</td>
            <td class="lx-mono lx-secondary" style="font-size:var(--text-xs)">${s.model}</td>
            <td class="lx-num">${ago(s.last)}</td>
            <td class="lx-num lx-secondary">${stamp(s.created)}</td>
            <td class="lx-num lx-right">${s.requests.length}</td>
            <td class="lx-right"><div class="lx-peak">${s.peak.input >= THRESHOLD ? `<span class="lx-flag" title="Over the 150k inspection threshold">${ICON.warn}</span>` : ''}<span class="lx-num">${tok(s.peak.input)}</span><span class="lx-peakbar"><span style="width:${(s.peak.input / WINDOW) * 100}%"></span><i style="left:${(THRESHOLD / WINDOW) * 100}%"></i></span></div></td>
            <td>${sparkline(s)}</td>
            <td>${top ? `<span class="lx-share">${swatch(top.cat)}<span>${esc(top.name)}</span><span class="lx-num lx-muted">${pct(top.value / s.toolEst)}</span></span>` : '<span class="lx-muted">—</span>'}</td>
            <td class="lx-num lx-right">${s.compactions.length || '<span class="lx-muted">0</span>'}</td>
            <td class="lx-num lx-right">${s.wall == null ? '<span class="lx-muted" title="No Lens recording">—</span>' : duration(s.wall)}</td></tr>`;
        }).join('') : `<tr><td colspan="11"><div class="lx-empty"><strong>No sessions match</strong>${state.empty ? 'Lens has not indexed a Claude Code or Codex journal in this period. Start one with <span class="lx-mono">lens -- claude</span> or widen the period.' : 'Try another period, client or search.'}</div></td></tr>`}</tbody>`;
      table.querySelectorAll('[data-sort]').forEach((h) => h.addEventListener('click', () => {
        const key = h.dataset.sort;
        state.sort = { key, dir: state.sort.key === key ? -state.sort.dir : (key === 'name' ? 1 : -1) };
        render();
      }));
      table.querySelectorAll('tbody tr[data-id]').forEach((tr) => tr.addEventListener('click', () => open(tr.dataset.id)));
    }

    root.querySelector('[data-role="query"]').addEventListener('input', (e) => { state.query = e.target.value; render(); });
    root.querySelectorAll('[data-role="period"] button').forEach((b) => b.addEventListener('click', () => { state.period = b.dataset.value; render(); }));
    root.querySelectorAll('[data-role="client"] button').forEach((b) => b.addEventListener('click', () => { state.client = b.dataset.value; render(); }));
    render();
    window.addEventListener('resize', render);
  }

  function sparkline(s) {
    const w = 96; const h = 24;
    const max = Math.max(...s.requests.map((q) => q.input));
    const n = Math.max(1, s.requests.length - 1);
    const pts = s.requests.map((q, i) => `${((i / n) * (w - 4) + 2).toFixed(1)},${(h - 2 - (q.input / max) * (h - 6)).toFixed(1)}`);
    const pi = s.requests.indexOf(s.peak);
    const [px, py] = pts[pi].split(',');
    return `<svg width="${w}" height="${h}" viewBox="0 0 ${w} ${h}" aria-hidden="true"><polyline points="${pts.join(' ')}" style="fill:none;stroke:var(--colors-ink-muted);stroke-width:1.5;stroke-linejoin:round"/><circle cx="${px}" cy="${py}" r="2.5" style="fill:var(--colors-series1)"/></svg>`;
  }

  function scatter(host, list, days, open) {
    const W = host.clientWidth || 880;
    const H = 260;
    const m = { l: 48, r: 16, t: 12, b: 28 };
    const span = Number.isFinite(days) ? days * DAY : (NOW - Math.min(...SESSIONS.map((s) => s.last))) + DAY;
    const x0 = NOW - span;
    const yMax = 200000;
    const x = (t) => m.l + ((t - x0) / span) * (W - m.l - m.r);
    const y = (v) => m.t + (1 - v / yMax) * (H - m.t - m.b);
    const grid = [0, 50000, 100000, 150000, 200000].map((v) => `<line class="lx-grid-line" x1="${m.l}" x2="${W - m.r}" y1="${y(v)}" y2="${y(v)}"/><text x="${m.l - 8}" y="${y(v) + 4}" text-anchor="end">${tok(v)}</text>`).join('');
    const ticks = [];
    const stepDays = span <= DAY ? null : Math.max(1, Math.round(span / DAY / 7));
    if (stepDays) for (let t = NOW; t >= x0; t -= stepDays * DAY) ticks.push(t);
    else for (let t = NOW; t >= x0; t -= 4 * 60 * MIN) ticks.push(t);
    const xl = ticks.map((t) => `<text x="${x(t)}" y="${H - 8}" text-anchor="middle">${stepDays ? (t === NOW ? 'now' : `${MONTHS[new Date(t).getMonth()]} ${new Date(t).getDate()}`) : clock(t)}</text>`).join('');
    const pts = list.map((s) => `<circle class="lx-point" data-id="${s.id}" cx="${x(s.last).toFixed(1)}" cy="${y(s.peak.input).toFixed(1)}" r="6" style="fill:${CLIENTS[s.client].fill}"/>`).join('');
    host.innerHTML = `<svg class="lx-chart" width="${W}" height="${H}" viewBox="0 0 ${W} ${H}" role="img" aria-label="Peak input by session">
      ${grid}<line class="lx-axis-line" x1="${m.l}" x2="${W - m.r}" y1="${y(0)}" y2="${y(0)}"/>
      <line class="lx-threshold" x1="${m.l}" x2="${W - m.r}" y1="${y(THRESHOLD)}" y2="${y(THRESHOLD)}"/>
      ${xl}${pts}
      ${list.length ? '' : `<text x="${W / 2}" y="${H / 2}" text-anchor="middle">No sessions in this period</text>`}
    </svg>`;
    host.querySelectorAll('.lx-point').forEach((el) => {
      const s = byId(el.dataset.id);
      el.addEventListener('mousemove', (ev) => {
        tooltip(`<b>${esc(s.name)}</b><div class="lx-tt-muted">${CLIENTS[s.client].label} · ${s.model}</div>${ttRow('peak input', `${tok(s.peak.input)} · #${s.peak.n}`)}${ttRow('requests', s.requests.length)}${ttRow('last request', ago(s.last))}<div class="lx-tt-muted" style="margin-top:4px">Click to open</div>`, ev);
        host.closest('.lx-page').querySelector(`tr[data-id="${s.id}"]`)?.classList.add('lx-hot');
      });
      el.addEventListener('mouseleave', () => { tooltip(null); host.closest('.lx-page').querySelectorAll('tr.lx-hot').forEach((tr) => tr.classList.remove('lx-hot')); });
      el.addEventListener('click', () => open(s.id));
    });
  }

  // ---------------------------------------------------------------- session page
  function sessionPage(root) {
    applyTheme();
    const s = byId(params.get('id')) || SESSIONS[0];
    const state = { req: s.peak.n, zoom: s.root, view: 'tree' };
    const reqOf = (n) => s.requests[n - 1];
    const lastComp = s.compactions[s.compactions.length - 1];
    const top = s.tools[0];

    root.innerHTML = `${topbar(`<a href="${link('sessions.html')}">Sessions</a><span>/</span><span class="lx-current">${esc(s.name)}</span>`)}
      <main class="lx-page">
        <div class="lx-header"><div>
          <h1>${esc(s.name)}</h1>
          <div class="lx-meta">${clientBadge(s.client)}
            <span class="lx-mono">${s.model}</span>
            <span><span class="lx-label">Project</span><span class="lx-mono">${esc(s.project)}</span></span>
            <span><span class="lx-label">ID</span><span class="lx-mono">${s.id}</span></span>
            <span><span class="lx-label">Created</span>${stamp(s.created)}</span>
            <span><span class="lx-label">Last request</span>${stamp(s.last)} · ${ago(s.last)}</span>
          </div></div>
          <div class="lx-header-end"><button class="lx-btn" type="button">${ICON.copy}Copy ID</button><button class="lx-btn" type="button">${ICON.term}Open in lens watch</button></div>
        </div>
        <section class="lx-kpis">
          ${kpi('Peak input', tok(s.peak.input), `#${s.peak.n} · ${pct(s.peak.input / WINDOW)} of window`, { value: s.peak.input / WINDOW, mark: THRESHOLD / WINDOW })}
          ${kpi('Requests', s.requests.length, `${s.turns} ${s.turns === 1 ? 'prompt' : 'prompts'}`)}
          ${kpi('Compactions', s.compactions.length, lastComp ? `last after #${lastComp.after}` : 'none observed')}
          ${kpi('Input processed', tok(s.sumInput), s.cacheShare ? `${pct(s.cacheShare)} cache reads` : 'no cache value')}
          ${kpi('Tool results', s.toolEst ? `~${tok(s.toolEst)}` : '—', top ? `${s.calls} calls · ${esc(top.name)} ${pct(top.value / s.toolEst)}` : 'no linked results')}
          ${kpi('Wall time', duration(s.wall), s.wall == null ? 'no Lens recording' : `${duration(s.wait)} waiting on approvals`)}
        </section>
        <section class="lx-grid">
          <div class="lx-card lx-span-8"><div class="lx-card-head"><h2>Context growth</h2><span class="lx-sub">Input per request, including cache</span>
            <div class="lx-card-head-end lx-legend"><span><span class="lx-swatch" style="background:var(--colors-series1)"></span>Input</span><span><span class="lx-swatch-line"></span>150k threshold</span><span><span class="lx-swatch-ring"></span>Largest rise</span></div></div>
            <div data-role="growth"></div>
            <div class="lx-footnote">Click a request to inspect it. Dotted lines mark observed compactions; a rise across a compaction or model change is not comparable.</div></div>
          <div class="lx-card lx-span-4"><div class="lx-card-head"><h2>Context at <span data-role="donut-title"></span></h2></div><div data-role="donut"></div>
            <div class="lx-footnote">Since the last compaction. Tool results, conversation and attachments are estimates of visible text; unattributed is the remainder of the reported input.</div></div>
          <div class="lx-card lx-span-12"><div class="lx-card-head"><h2>Where the tokens went</h2><span class="lx-sub">Everything the session added to context, sized by tokens</span>
            <div class="lx-card-head-end"><div class="lx-legend">${CAT_ORDER.map((c) => `<span>${swatch(c)}${CATS[c].label}</span>`).join('')}</div>
            <div class="lx-seg" data-role="view"><button type="button" data-value="tree">Call tree</button><button type="button" data-value="tools">By tool</button></div></div></div>
            <div class="lx-tree-crumbs" data-role="crumbs"></div>
            <div data-role="tree"></div>
            <div class="lx-footnote" data-role="tree-note"></div></div>
          <div class="lx-card lx-span-7" data-role="detail"></div>
          <div class="lx-card lx-span-5"><div class="lx-card-head"><h2>Largest rises</h2><span class="lx-sub">Comparable requests within a segment</span></div><table class="lx-table" data-role="rises"></table></div>
        </section>
      </main>`;
    bindTopbar(root);

    const select = (n) => { state.req = n; renderAll(); };

    function renderAll() {
      const q = reqOf(state.req);
      growth(root.querySelector('[data-role="growth"]'), s, state.req, select);
      root.querySelector('[data-role="donut-title"]').textContent = `request #${q.n}`;
      donut(root.querySelector('[data-role="donut"]'), q.comp, { value: tok(q.input), label: `input · #${q.n}` }, { scope: `request #${q.n}` });
      renderTree();
      renderDetail(q);
      renderRises();
    }

    function renderTree() {
      root.querySelectorAll('[data-role="view"] button').forEach((b) => b.setAttribute('aria-pressed', b.dataset.value === state.view));
      const path = [];
      for (let n = state.zoom; n; n = n.parent) path.unshift(n);
      root.querySelector('[data-role="crumbs"]').innerHTML = path.map((n, i) => (i === path.length - 1
        ? `<span class="lx-current">${esc(nodeLabel(n))} <span class="lx-mono lx-muted">${tok(n.value)}</span></span>`
        : `<button type="button" data-depth="${i}">${esc(clip(nodeLabel(n), 40))}</button><span>›</span>`)).join('');
      root.querySelectorAll('[data-role="crumbs"] button').forEach((b) => b.addEventListener('click', () => { state.zoom = path[Number(b.dataset.depth)]; renderTree(); }));
      const host = root.querySelector('[data-role="tree"]');
      const note = root.querySelector('[data-role="tree-note"]');
      if (state.view === 'tree') {
        icicle(host, s, state, {
          zoom: (node) => { state.zoom = node; if (node.req) state.req = node.req; renderAll(); },
          select,
        });
        note.textContent = 'Session › turn › request › linked result. Click a block to zoom in, a breadcrumb or Esc to go back. Widths add up contributions, so compacted context still counts here.';
      } else {
        byTool(host, state.zoom);
        note.textContent = 'Linked tool results inside the current scope, summed by tool. Sizes estimate visible result text.';
      }
    }

    function renderDetail(q) {
      const prompts = s.requests.filter((r) => r.turn === q.turn);
      const linked = q.calls.reduce((t, c) => t + c.value, 0);
      const status = (c) => (c.status === 'failed' ? `<span class="lx-status">${ICON.fail} failed</span>`
        : c.status === 'unlinked' ? '<span class="lx-status lx-muted">recorded, no link</span>' : `<span class="lx-status">${ICON.ok} linked</span>`);
      root.querySelector('[data-role="detail"]').innerHTML = `<div class="lx-card-head"><h2>Request #${q.n}</h2><span class="lx-sub">Turn ${q.turn} of ${s.turns} · ${clock(q.at)} · ${s.model}</span>
          <div class="lx-card-head-end"><button class="lx-btn" type="button" data-step="-1"${q.n === 1 ? ' disabled' : ''}>←</button><button class="lx-btn" type="button" data-step="1"${q.n === s.requests.length ? ' disabled' : ''}>→</button></div></div>
        <div class="lx-secondary" style="margin-bottom:var(--spacing-3)">“${esc(q.prompt)}” · request ${q.n - prompts[0].n + 1} of ${prompts.length} in this turn</div>
        <div class="lx-req-head">
          <div><div class="lx-kpi-label">Input</div><div class="lx-req-figure">${tok(q.input)}</div></div>
          <div><div class="lx-kpi-label">Change</div><div class="lx-req-figure">${q.afterCompaction ? '<span class="lx-muted" title="Across a compaction">n/c</span>' : signed(q.delta)}</div></div>
          <div><div class="lx-kpi-label">Linked results</div><div class="lx-req-figure">${linked ? `~${tok(linked)}` : '—'}</div></div>
          <div><div class="lx-kpi-label">Assistant output</div><div class="lx-req-figure">~${tok(q.out)}</div></div>
        </div>
        <table class="lx-table lx-static"><thead><tr><th>Tool</th><th>Target</th><th class="lx-right">Estimate</th><th>Result</th></tr></thead><tbody>
          ${q.calls.length ? q.calls.map((c) => `<tr><td><span class="lx-share">${swatch(c.cat)}${esc(c.tool)}</span></td><td class="lx-mono" style="font-size:var(--text-xs)">${esc(c.target)}</td><td class="lx-num lx-right">~${tok(c.value)}</td><td>${status(c)}</td></tr>`).join('')
            : '<tr><td colspan="4" class="lx-muted">No tool results linked to this input. The change comes from the prompt and assistant text.</td></tr>'}
        </tbody></table>
        ${q.un !== 0 ? `<div class="lx-gap-note">${swatch('unattr')}<div><b>Unattributed ${signed(q.un)}</b> — the reported rise minus linked visible estimates. It can include thinking, hidden system context and estimation error${q.un < 0 ? '; a negative value means the estimates exceed the reported rise' : ''}.</div></div>` : ''}`;
      root.querySelectorAll('[data-step]').forEach((b) => b.addEventListener('click', () => select(q.n + Number(b.dataset.step))));
    }

    function renderRises() {
      const t = root.querySelector('[data-role="rises"]');
      t.innerHTML = `<thead><tr><th>Request</th><th>Prompt</th><th class="lx-right">Change</th><th>Largest result</th></tr></thead><tbody>${s.rises.length ? s.rises.map((q) => {
        const big = [...q.calls].sort((a, b) => b.value - a.value)[0];
        return `<tr data-n="${q.n}"${q.n === state.req ? ' class="lx-hot"' : ''}><td class="lx-num">#${q.n}</td><td><div class="lx-name" style="max-width:200px">${esc(q.prompt)}</div></td><td class="lx-num lx-right">${signed(q.delta)}</td><td>${big ? `<span class="lx-share">${swatch(big.cat)}${esc(big.tool)} <span class="lx-num lx-muted">~${tok(big.value)}</span></span>` : '<span class="lx-muted">text only</span>'}</td></tr>`;
      }).join('') : '<tr><td colspan="4" class="lx-muted">No comparable rise in this session.</td></tr>'}</tbody>`;
      t.querySelectorAll('tr[data-n]').forEach((tr) => tr.addEventListener('click', () => select(Number(tr.dataset.n))));
    }

    root.querySelectorAll('[data-role="view"] button').forEach((b) => b.addEventListener('click', () => { state.view = b.dataset.value; renderTree(); }));
    document.addEventListener('keydown', (e) => {
      if (e.key === 'Escape' && state.zoom.parent) { state.zoom = state.zoom.parent; renderTree(); }
      if (e.key === 'ArrowRight' && state.req < s.requests.length) select(state.req + 1);
      if (e.key === 'ArrowLeft' && state.req > 1) select(state.req - 1);
    });
    window.addEventListener('resize', renderAll);
    renderAll();
  }

  const nodeLabel = (n) => (n.kind === 'turn' ? `Turn ${n.turn} · ${n.name}` : n.kind === 'request' ? `Request ${n.name}` : n.detail ? `${n.name} · ${n.detail}` : n.name);

  function growth(host, s, selected, onSelect) {
    const W = host.clientWidth || 880;
    const H = 280;
    const m = { l: 48, r: 16, t: 24, b: 28 };
    const reqs = s.requests;
    const N = Math.max(2, reqs.length);
    const step = s.peak.input > 120000 ? 50000 : s.peak.input > 40000 ? 25000 : 10000;
    const yMax = Math.max(step, Math.ceil((Math.max(s.peak.input, THRESHOLD * (s.peak.input > 100000 ? 1.05 : 0)) * 1.08) / step) * step);
    const x = (i) => m.l + (i / (N - 1)) * (W - m.l - m.r);
    const y = (v) => m.t + (1 - v / yMax) * (H - m.t - m.b);
    const grid = [];
    for (let v = 0; v <= yMax; v += step) grid.push(`<line class="lx-grid-line" x1="${m.l}" x2="${W - m.r}" y1="${y(v)}" y2="${y(v)}"/><text x="${m.l - 8}" y="${y(v) + 4}" text-anchor="end">${tok(v)}</text>`);
    const line = reqs.map((q, i) => `${i ? 'L' : 'M'}${x(i).toFixed(1)} ${y(q.input).toFixed(1)}`).join(' ');
    const area = `${line} L${x(reqs.length - 1).toFixed(1)} ${y(0)} L${x(0).toFixed(1)} ${y(0)} Z`;
    const xTicks = [];
    const every = Math.max(1, Math.ceil(reqs.length / 10));
    for (let i = 0; i < reqs.length; i += every) xTicks.push(`<text x="${x(i)}" y="${H - 8}" text-anchor="middle">#${reqs[i].n}</text>`);
    const comps = s.compactions.map((c) => { const cx = (x(c.after - 1) + x(c.after)) / 2; return `<line class="lx-compaction" x1="${cx}" x2="${cx}" y1="${m.t - 8}" y2="${y(0)}"/><text x="${cx + 4}" y="${m.t - 10}" class="lx-annot">compacted</text>`; }).join('');
    const pi = s.peak.n - 1;
    const peakLabelRight = pi < reqs.length * 0.7;
    const rise = s.rise;
    const sel = selected - 1;
    const threshold = yMax >= THRESHOLD ? `<line class="lx-threshold" x1="${m.l}" x2="${W - m.r}" y1="${y(THRESHOLD)}" y2="${y(THRESHOLD)}"/><text x="${m.l + 6}" y="${y(THRESHOLD) - 6}" class="lx-annot">150k inspection threshold</text>` : '';
    host.innerHTML = `<svg class="lx-chart" width="${W}" height="${H}" viewBox="0 0 ${W} ${H}" role="img" aria-label="Input per request">
      ${grid.join('')}<line class="lx-axis-line" x1="${m.l}" x2="${W - m.r}" y1="${y(0)}" y2="${y(0)}"/>
      ${threshold}${comps}
      <path d="${area}" style="fill:var(--colors-chart-area)"/>
      <path d="${line}" style="fill:none;stroke:var(--colors-series1);stroke-width:2;stroke-linejoin:round"/>
      ${rise ? `<circle cx="${x(rise.n - 1)}" cy="${y(rise.input)}" r="6" style="fill:var(--colors-surface);stroke:var(--colors-ink-secondary);stroke-width:2"/><text x="${x(rise.n - 1)}" y="${y(rise.input) - 12}" text-anchor="middle" class="lx-annot">rise ${signed(rise.delta)}</text>` : ''}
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
      const linked = q.calls.reduce((t, c) => t + c.value, 0);
      tooltip(`<b>Request #${q.n}</b><div class="lx-tt-muted">${esc(clip(q.prompt, 48))}</div>${ttRow('input', tok(q.input))}${ttRow('change', q.afterCompaction ? 'after compaction' : signed(q.delta))}${ttRow('linked results', linked ? `~${tok(linked)} · ${q.calls.length}` : '—')}${ttRow('time', clock(q.at))}`, ev);
    });
    hit.addEventListener('mouseleave', () => { cross.style.display = 'none'; tooltip(null); });
    hit.addEventListener('click', (ev) => onSelect(reqs[at(ev)].n));
  }

  function icicle(host, s, state, on) {
    const W = host.clientWidth || 1360;
    const rowH = 32;
    const cells = [];
    const lay = (node, x0, x1, depth) => {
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
    const html = cells.filter((c) => c.x1 - c.x0 >= 0.6).map((c, i) => {
      const n = c.node;
      const w = c.x1 - c.x0;
      const chars = Math.floor((w - 12) / 6.4);
      const est = n.cat && n.cat !== 'startup' && n.cat !== 'unattr' ? '~' : '';
      const text = chars >= 4 ? clip(`${nodeLabel(n)}  ${est}${tok(n.value)}`, chars) : '';
      const onSeries = n.cat && n.cat !== 'unattr';
      const selectedReq = n.req && n.req === state.req;
      const cls = selectedReq && (n.kind === 'request' || n.kind === 'leaf') ? 'lx-node-selected' : (state.req && n.req && n.req !== state.req && state.zoom.kind !== 'request' ? '' : '');
      return `<g data-i="${i}" class="${cls}"><rect x="${c.x0.toFixed(1)}" y="${c.depth * rowH}" width="${Math.max(0.6, w).toFixed(1)}" height="${rowH - 2}" rx="3" style="fill:${fill(n)}"/>${text ? `<text x="${(c.x0 + 6).toFixed(1)}" y="${c.depth * rowH + 19}" class="${onSeries ? 'lx-on-series' : 'lx-on-structure'}">${esc(text)}</text>` : ''}</g>`;
    });
    const shown = cells.filter((c) => c.x1 - c.x0 >= 0.6);
    host.innerHTML = `<svg class="lx-icicle" width="${W}" height="${H}" viewBox="0 0 ${W} ${H}" role="img" aria-label="Call tree">${hatchDefs(hid)}${html.join('')}</svg>`;
    host.querySelectorAll('g[data-i]').forEach((g) => {
      const { node: n } = shown[Number(g.dataset.i)];
      const scopeTotal = state.zoom.value;
      g.addEventListener('mousemove', (ev) => {
        const est = n.cat && n.cat !== 'startup' && n.cat !== 'unattr' ? '~' : '';
        tooltip(`<b>${esc(nodeLabel(n))}</b>${n.cat ? `<div class="lx-tt-muted">${CATS[n.cat].label}</div>` : ''}${ttRow('tokens', est + tok(n.value))}${n.parent ? ttRow('of parent', pct(n.value / n.parent.value)) : ''}${ttRow('of scope', pct(n.value / scopeTotal))}${ttRow('of session', pct(n.value / s.root.value))}${n.req ? ttRow('request', `#${n.req}`) : ''}${n.children ? '<div class="lx-tt-muted" style="margin-top:4px">Click to zoom</div>' : ''}`, ev);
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
    const sum = rows.reduce((t, r) => t + r.value, 0);
    host.innerHTML = rows.length ? `<div class="lx-tools">${rows.map((r) => `<div class="lx-tool-row">
        <span class="lx-share">${swatch(r.cat)}<b style="font-weight:var(--weight-medium)">${esc(r.name)}</b><span class="lx-muted">${r.calls} ${r.calls === 1 ? 'call' : 'calls'}</span></span>
        <span class="lx-bar"><span style="width:${(r.value / max) * 100}%;background:${CATS[r.cat].fill}"></span></span>
        <span class="lx-num lx-right">~${tok(r.value)}</span><span class="lx-num lx-right lx-muted">${pct(r.value / sum)}</span></div>`).join('')}</div>`
      : '<div class="lx-empty">No tool results in this scope</div>';
  }

  window.Lens = { sessions: sessionsPage, session: sessionPage };
})();
