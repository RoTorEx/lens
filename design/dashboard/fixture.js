// Synthetic data for the design board, shaped exactly like the `lens watch`
// API (/api/sessions and /api/session). Loaded only by board frames; the
// served dashboard reads the real API instead.
(() => {
  'use strict';

  const NOW = Date.UTC(2026, 10, 28, 16, 40);
  const MIN = 60e3;
  const COMPACT_AT = 164000;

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
    claude: [],
    codex: [['Instruction envelope', 5200], ['Skill catalog', 1900], ['Tool schemas', 7400], ['Opening messages', 900]],
  };
  const TOOLS = {
    claude: [
      ['Read', 30, [1200, 15000], ['src/tui/context.rs', 'src/index.rs', 'BUSINESS.md', 'design/AGENTS.md', 'src/journal.rs', 'README.md']],
      ['Bash', 22, [150, 9000], ['cargo test --locked', 'make check', 'git diff --stat', 'rg -n compaction src', 'gh pr view']],
      ['Grep', 14, [120, 3600], ['"compaction" src/', '"peak" src/tui', 'fn render']],
      ['Edit', 14, [100, 900], ['src/tui/context.rs', 'components.css', 'ROADMAP.md']],
      ['Glob', 6, [60, 900], ['design/**/*.html', 'src/**/*.rs']],
      ['WebFetch', 5, [2500, 12500], ['ratatui.rs/concepts', 'frameground README']],
      ['mcp__linear', 4, [700, 5400], ['VPM-57', 'VPM-51']],
      ['Read', 5, [300, 900], ['board.png', 'terminal.png'], true],
    ],
    codex: [
      ['exec_command', 46, [150, 13000], ['cargo test --locked', 'sed -n 1,200p src/index.rs', 'rg -n usage src', 'make check', 'git log --oneline -20']],
      ['apply_patch', 22, [100, 1200], ['src/journal.rs', 'src/review.rs', 'Makefile']],
      ['view_image', 5, [200, 600], ['screenshot.png'], true],
      ['web_search', 6, [2000, 8000], ['sqlite wal reader contention']],
      ['update_plan', 8, [60, 300], ['plan']],
    ],
  };

  const hash = (s) => { let h = 2166136261; for (const c of s) h = Math.imul(h ^ c.charCodeAt(0), 16777619); return h >>> 0; };
  const rng = (seed) => { let s = seed >>> 0; return () => { s = (Math.imul(s, 1664525) + 1013904223) >>> 0; return s / 4294967296; }; };
  const between = (r, [a, b]) => Math.round(a + (b - a) * r() * r());
  const pick = (r, list) => list[Math.floor(r() * list.length)];
  const weighted = (r, list) => {
    let roll = r() * list.reduce((t, x) => t + x[1], 0);
    for (const item of list) { roll -= item[1]; if (roll <= 0) return item; }
    return list[list.length - 1];
  };

  function build(row) {
    const [id, name, project, client, model, ageMin, durMin, size] = row;
    const r = rng(hash(id));
    const last = NOW - ageMin * MIN;
    const created = last - durMin * MIN;
    const startupItems = STARTUP[client];
    const startup = client === 'codex' ? startupItems.reduce((t, [, v]) => t + v, 0) + 2100 : 21700;
    const tiny = size === 0;
    const turnCount = tiny ? 1 : Math.max(2, Math.round((5 + r() * 6) * size));
    const requests = [];
    const compactions = [];
    const turns = [];
    let input = 0;
    let previousOutput = 0;
    let compactNext = false;
    for (let t = 0; t < turnCount; t++) {
      const prompt = tiny ? 'hi' : PROMPTS[(hash(id) + t * 7) % PROMPTS.length];
      turns.push({ n: t + 1, prompt });
      const promptTokens = tiny ? 4 : between(r, [60, 1400]);
      const count = tiny ? 1 : 2 + Math.floor(r() * 8 * Math.min(size, 1.2));
      for (let k = 0; k < count; k++) {
        const n = requests.length + 1;
        const results = [];
        const callCount = tiny || k === 0 ? 0 : Math.floor(r() * 3.2);
        for (let c = 0; c < callCount; c++) {
          const tool = weighted(r, TOOLS[client]);
          const target = pick(r, tool[3]);
          results.push({ tool: tool[0], description: `${tool[0]} · ${target}${tool[4] ? ' · 1 image' : ''}`, value: between(r, tool[2]), attach: !!tool[4], from: n - 1, partial: false });
        }
        const linked = results.reduce((t, x) => t + x.value, 0);
        const noise = tiny ? 0 : (r() < 0.05 ? between(r, [2500, 7000]) : Math.round((r() - 0.4) * 900));
        const previous = requests[requests.length - 1];
        let segmentStart = false;
        if (!previous) input = startup + promptTokens;
        else if (compactNext) { input = startup + between(r, [6000, 11000]); segmentStart = true; compactNext = false; }
        else input = input + linked + previousOutput + (k === 0 ? promptTokens : 0) + noise;
        const delta = previous ? input - previous.input : null;
        const comparable = !!previous && !segmentStart && delta > 0;
        const output = tiny ? 9 : between(r, [80, 1100]);
        requests.push({
          n, at: 0, model, input, output, cached: Math.round(input * 0.93), delta, comparable, segmentStart,
          modelChanged: false, turn: t + 1, results,
          calls: '', unattributed: comparable ? delta - linked : null,
        });
        previousOutput = output;
        if (input > COMPACT_AT) { compactions.push(n); compactNext = true; }
      }
    }
    requests.forEach((q, i) => { q.at = Math.round(created + ((i + 0.5) / requests.length) * (last - created)); });
    requests.forEach((q, i) => {
      const next = requests[i + 1];
      if (next) q.calls = next.results.map((x) => x.description).join('  ·  ');
    });
    return {
      now: NOW, id: `${client}:${id}`, short: id, name, project: `~/Documents/WorkSpace/Development/personal/projects/${project}`,
      client, model, created, last, cacheShare: tiny ? null : 0.86 + r() * 0.11,
      sumInput: requests.reduce((t, q) => t + q.input, 0), span: last - created,
      requests, compactions, turns,
      startup: client === 'codex'
        ? { method: 'estimate', coldStart: true, items: startupItems.map(([n, tokens]) => ({ name: n, tokens })) }
        : { method: 'first-request', items: [] },
      gaps: { unmatched: 0, partial: 0, unassignedCalls: 0 },
    };
  }

  const DETAILS = ROWS.map(build);

  const summary = (d) => {
    const inputs = d.requests.map((q) => q.input);
    const peak = Math.max(...inputs);
    return {
      id: d.id, short: d.short, name: d.name, project: d.project, client: d.client, model: d.model,
      created: d.created, last: d.last, requests: d.requests.length, peak,
      peakRequest: inputs.indexOf(peak) + 1, sumInput: d.sumInput, cacheShare: d.cacheShare,
      compactions: d.compactions.length, span: d.span, growth: inputs,
    };
  };

  // Version 2 payload: what the session page needs for the iteration tree,
  // the /context-style panel and the composition chart. Messages are listed
  // once with the request whose input first includes them.
  const STARTUP_GROUPS = {
    claude: [
      ['System prompt', [['System prompt', 4500]]],
      ['System tools', [['Built-in tool definitions', 21700]]],
      ['MCP tools', [['claude-in-chrome', 316], ['linear', 1240]]],
      ['MCP server instructions', [['claude-in-chrome', 1700]]],
      ['Memory files', [['~/.claude/CLAUDE.md', 7300], ['AGENTS.md', 535]]],
      ['Skills', [['develop-create-personal-repository', 120], ['admin-jdg', 110], ['dataviz', 480], ['code-review', 410], ['claude-api', 390], ['Other 31 skills', 4500]]],
    ],
    codex: [
      ['Instructions', [['Base instructions', 3100], ['AGENTS.md', 2100]]],
      ['Tool schemas', [['Built-in tools', 6100], ['MCP: linear', 1300]]],
      ['Skills', [['Skill catalog', 1900]]],
    ],
  };

  function buildV2(row) {
    const [id, name, project, client, model, ageMin, durMin, size] = row;
    const r = rng(hash(`${id}:v2`));
    const last = NOW - ageMin * MIN;
    const created = last - durMin * MIN;
    const groups = STARTUP_GROUPS[client].map(([group, items]) => ({ group, items: items.map(([n, tokens]) => ({ name: n, tokens })) }));
    const startup = groups.reduce((t, g) => t + g.items.reduce((u, x) => u + x.tokens, 0), 0);
    const window = client === 'codex' ? 475000 : 1000000;
    const compactAt = client === 'codex' ? 440000 : 230000;
    const tiny = size === 0;
    const turnCount = tiny ? 1 : Math.max(2, Math.round((5 + r() * 7) * size));
    const requests = [];
    const messages = [];
    const turns = [];
    const compactions = [];
    let context = startup;
    let carry = [];
    for (let t = 0; t < turnCount; t++) {
      const prompt = tiny ? 'hi' : PROMPTS[(hash(id) + t * 5) % PROMPTS.length];
      turns.push({ n: t + 1, prompt });
      const count = tiny ? 1 : 3 + Math.floor(r() * 10 * Math.min(size, 1.3));
      for (let k = 0; k < count; k++) {
        const n = requests.length + 1;
        const arriving = [...carry];
        carry = [];
        if (k === 0) arriving.push({ kind: 'prompt', label: prompt, tokens: tiny ? 4 : between(r, [40, 1600]) });
        let segmentStart = false;
        if (compactions.length && compactions[compactions.length - 1] === n - 1) {
          segmentStart = true;
          context = startup;
          arriving.push({ kind: 'summary', label: 'Compaction summary', tokens: null });
        }
        const visible = arriving.reduce((u, m) => u + (m.tokens ?? 0), 0);
        const hidden = segmentStart ? between(r, [9000, 16000]) : Math.max(0, Math.round((r() - 0.35) * 700));
        context += visible + hidden;
        for (const m of arriving) messages.push({ ...m, n });
        const issued = [];
        const callCount = tiny ? 0 : (k === count - 1 ? 0 : 1 + Math.floor(r() * 3.4));
        for (let c = 0; c < callCount; c++) {
          const tool = weighted(r, TOOLS[client]);
          const target = pick(r, tool[3]);
          const value = between(r, tool[2]);
          const description = `${tool[0]} · ${target}${tool[4] ? ' · 1 image' : ''}`;
          const lost = r() < 0.03;
          issued.push({ tool: tool[0], description, value: lost ? null : value, to: lost ? null : n + 1, state: lost ? 'unlinked' : 'linked', attach: !!tool[4] });
          carry.push({ kind: 'call', tool: tool[0], label: description, tokens: between(r, [30, 260]) });
          if (!lost) carry.push({ kind: tool[4] ? 'attachment' : 'result', tool: tool[0], label: description, tokens: tool[4] ? null : value });
        }
        const output = tiny ? 9 : between(r, [120, 1500]);
        const text = Math.round(output * (0.3 + r() * 0.4));
        carry.push({ kind: 'assistant', label: 'Assistant text', tokens: text });
        const sized = r() < 0.25;
        carry.push({ kind: 'thinking', label: 'Thinking', tokens: sized ? output - text : null });
        const previous = requests[requests.length - 1];
        const delta = previous ? context - previous.input : null;
        requests.push({
          n, at: 0, model, input: context, output, cached: Math.round(context * 0.94), window: client === 'codex' ? window : null,
          delta, comparable: !!previous && !segmentStart && delta > 0, segmentStart, modelChanged: false, turn: t + 1, issued,
        });
        if (context > compactAt) compactions.push(n);
      }
    }
    requests.forEach((q, i) => { q.at = Math.round(created + ((i + 0.5) / requests.length) * (last - created)); });
    return {
      now: NOW, version: 2, id: `${client}:${id}`, short: id, name, client, model, created, last,
      project: `~/Documents/WorkSpace/Development/personal/projects/${project}`,
      recorded: hash(id) % 3 === 0, span: last - created,
      capacity: client === 'codex' ? { tokens: window, source: 'journal' } : { tokens: window, source: 'baseline' },
      startup: { source: client === 'codex' ? 'estimate' : 'baseline', groups },
      requests, compactions, turns, messages,
      membership: client === 'claude' ? 'snapshot' : 'journal-order',
    };
  }

  const DETAILS_V2 = ROWS.map(buildV2);

  window.LensFixture = {
    sessions({ period = '7d', client = 'all', state } = {}) {
      const days = { '24h': 1, '7d': 7, '30d': 30, all: Infinity }[period] ?? 7;
      const sessions = state === 'empty' ? [] : DETAILS
        .filter((d) => (NOW - d.last) / (1440 * MIN) <= days && (client === 'all' || d.client === client))
        .map(summary);
      return { now: NOW, sessions, empty: 0, unreadable: 0, roots: 2 };
    },
    sessionV2(id) {
      return DETAILS_V2.find((d) => d.id === id || d.short === id) || DETAILS_V2[0];
    },
    session(id) {
      const found = DETAILS.find((d) => d.id === id || d.short === id) || DETAILS[0];
      return found;
    },
  };
})();
