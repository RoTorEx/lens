// Synthetic data for the design board, shaped exactly like the `lens watch`
// API (/api/sessions, /api/overview and /api/session). Loaded only by board frames; the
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
    ['ae2b60', 'Approval review', 'finance/tracker', 'codex', 'codex-auto-review', 23, 6, 0.1],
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
    ['2ab519', 'Inspect workspace tests', 'dev-tools/lens', 'qwen', 'qwen3-coder', 620, 28, 0.6],
    ['e24754', 'Read the sample repository', 'workflows/grist', 'kimi', 'kimi-k2.5', 850, 36, 0.8],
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
    qwen: [
      ['read_file', 60, [1200, 11000], ['src/index.rs', 'README.md']],
      ['run_shell_command', 40, [100, 5000], ['make check', 'git status']],
    ],
    kimi: [
      ['ReadFile', 60, [1800, 14000], ['src/journal.rs', 'README.md']],
      ['Shell', 40, [50, 2200], ['cargo test', 'git status']],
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

  const summary = (d, cutoff) => {
    const inputs = d.requests.map((q) => q.input);
    const peak = Math.max(...inputs);
    const inPeriod = d.requests.filter((q) => q.at >= cutoff);
    return {
      id: d.id, short: d.short, name: d.name, project: d.project, client: d.client, model: d.model,
      created: d.created, last: d.last, requests: d.requests.length, peak,
      peakRequest: inputs.indexOf(peak) + 1, sumInput: d.sumInput, cacheShare: d.cacheShare,
      compactions: d.compactions.length, span: d.span, growth: inputs, recorded: d.recorded,
      recordingStatus: d.recordingStatus,
      automation: d.model === 'codex-auto-review' ? 'approval-review' : null,
      periodUsage: {
        requests: inPeriod.length,
        input: inPeriod.reduce((sum, q) => sum + q.input, 0),
        cached: inPeriod.reduce((sum, q) => sum + (q.cached ?? 0), 0),
        cacheEligibleInput: inPeriod.reduce((sum, q) => sum + (q.cached == null ? 0 : q.input), 0),
      },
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

  const KINDS = ['prompt', 'system', 'assistant', 'call', 'thinking', 'result', 'attachment', 'summary'];

  function buildV2(row) {
    const [id, name, project, client, model, ageMin, durMin, size] = row;
    const r = rng(hash(`${id}:v2`));
    const last = NOW - ageMin * MIN;
    const created = last - durMin * MIN;
    const groups = (STARTUP_GROUPS[client] || []).map(([group, items]) => ({ group, items: items.map(([n, tokens]) => ({ name: n, tokens })) }));
    const startup = groups.length ? groups.reduce((t, g) => t + g.items.reduce((u, x) => u + x.tokens, 0), 0) : null;
    const initialInput = startup ?? 18000;
    const window = client === 'kimi' ? null : client === 'codex' ? 475000 : client === 'qwen' ? 262144 : 1000000;
    const compactAt = client === 'codex' ? 440000 : 230000;
    const tiny = size === 0;
    const turnCount = tiny ? 1 : Math.max(2, Math.round((5 + r() * 7) * size));
    const requests = [];
    const requestKey = (n) => `${id}/${n}`;
    const messages = [];
    const turns = [];
    const compactions = [];
    const background = [];
    const deferred = new Map();
    const evidenceCase = id === 'a3f9c1';
    let context = initialInput;
    let carry = [];
    for (let t = 0; t < turnCount; t++) {
      const prompt = tiny ? 'hi' : PROMPTS[(hash(id) + t * 5) % PROMPTS.length];
      turns.push({ n: t + 1, prompt });
      const count = tiny ? 1 : 3 + Math.floor(r() * 10 * Math.min(size, 1.3));
      for (let k = 0; k < count; k++) {
        const n = requests.length + 1;
        const arriving = [...carry, ...(deferred.get(n) || [])];
        carry = [];
        if (client === 'qwen' && n === 3) {
          const description = 'Background task output · run_shell_command';
          const resultTokens = 840;
          background.push({ from: 1, to: n, description, resultTokens });
          arriving.push({ kind: 'result', tool: 'Background task output', label: description, tokens: resultTokens });
          arriving.push(...Array.from({ length: 2 }, () => ({ kind: 'attachment', label: 'Attachment', tokens: null })));
        }
        if (k === 0) arriving.push({ kind: 'prompt', label: prompt, tokens: tiny ? 4 : between(r, [40, 1600]) });
        let segmentStart = false;
        if (compactions.length && compactions[compactions.length - 1] === n - 1) {
          segmentStart = true;
          context = initialInput;
          arriving.push({ kind: 'summary', label: 'Compaction summary', tokens: null });
        }
        const visible = arriving.reduce((u, m) => u + (m.tokens ?? 0), 0);
        const remainder = segmentStart ? between(r, [9000, 16000]) : Math.max(0, Math.round((r() - 0.35) * 700));
        const hidden = evidenceCase && n === 18 ? -120 : remainder;
        context += visible + hidden;
        for (const m of arriving) messages.push({ ...m, n });
        const issued = [];
        const callCount = tiny ? 0 : (k === count - 1 ? 0 : 1 + Math.floor(r() * 3.4));
        for (let c = 0; c < callCount; c++) {
          const tool = weighted(r, TOOLS[client]);
          const sampleTarget = pick(r, tool[3]);
          const sampleValue = between(r, tool[2]);
          const write = evidenceCase && n === 16 && c === 0;
          const delayed = evidenceCase && n === 14 && c === 0;
          const unconfirmed = evidenceCase && n === 16 && c === 1;
          const name = write ? 'Write' : tool[0];
          const target = write ? 'dashboard.js' : sampleTarget;
          const value = write ? 67 : sampleValue;
          const attach = !write && !!tool[4];
          const description = `${name} · ${target}${attach ? ' · 1 image' : ''}`;
          const lost = r() < 0.03 && !write && !delayed && !unconfirmed;
          const sampleArgs = between(r, [30, 260]);
          const argumentTokens = write ? 28019 : sampleArgs;
          const to = lost || unconfirmed ? null : delayed ? n + 5 : n + 1;
          issued.push({
            key: `${requestKey(n)}:${c + 1}`, from: n, fromKey: requestKey(n), tool: name, description,
            argumentTokens, resultTokens: lost ? null : value, value: lost ? null : value,
            to, toKey: to == null ? null : requestKey(to),
            state: unconfirmed ? 'unconfirmed' : lost ? 'unlinked' : 'linked', attach,
          });
          carry.push({ kind: 'call', tool: name, label: description, tokens: argumentTokens });
          if (to != null) {
            const receipt = { kind: attach ? 'attachment' : 'result', tool: name, label: description, tokens: attach ? null : value };
            if (delayed) deferred.set(to, [receipt]);
            else carry.push(receipt);
          }
        }
        const output = tiny ? 9 : between(r, [120, 1500]);
        const text = Math.round(output * (0.3 + r() * 0.4));
        carry.push({ kind: 'assistant', label: 'Assistant text', tokens: text });
        const sized = r() < 0.25;
        carry.push({ kind: 'thinking', label: 'Thinking', tokens: sized ? output - text : null });
        const previous = requests[requests.length - 1];
        const delta = previous ? context - previous.input : null;
        const requestModel = evidenceCase && n >= 55 ? 'claude-sonnet-5-5' : model;
        const modelChanged = !!previous && previous.model !== requestModel;
        const boundary = !previous ? 'first-request' : segmentStart && modelChanged ? 'compaction-and-model-change'
          : segmentStart ? 'compaction' : modelChanged ? 'model-change' : null;
        requests.push({
          n, key: requestKey(n), at: 0, model: requestModel, input: context, output, cached: Math.round(context * 0.94),
          window, windowSource: client === 'kimi' ? null : client === 'claude' ? 'baseline' : 'journal',
          delta, comparable: boundary == null, boundary,
          segmentStart, modelChanged, turn: t + 1, issued,
        });
        if (context > compactAt) compactions.push(n);
      }
    }
    requests.forEach((q, i) => { q.at = Math.round(created + ((i + 0.5) / requests.length) * (last - created)); });
    // Per-request context sums and item ranges, as the API computes them.
    const ranges = [];
    let running = null;
    let start = 0;
    let cursor = 0;
    for (const q of requests) {
      if (!running || q.segmentStart) {
        running = { tokens: Object.fromEntries(KINDS.map((k) => [k, 0])), unsized: {} };
        start = messages.findIndex((m) => m.n >= q.n);
        if (start < 0) start = messages.length;
        cursor = start;
      }
      while (cursor < messages.length && messages[cursor].n <= q.n) {
        const m = messages[cursor];
        if (m.tokens == null) running.unsized[m.kind] = (running.unsized[m.kind] || 0) + 1;
        else running.tokens[m.kind] += m.tokens;
        cursor += 1;
      }
      const known = startup + Object.values(running.tokens).reduce((total, tokens) => total + tokens, 0);
      const exact = client === 'claude' && !(evidenceCase && q.n === 52);
      q.ctx = {
        tokens: { ...running.tokens }, unsized: { ...running.unsized }, missing: 0,
        exact, startup, known, remainder: q.input - known,
        startupSource: exact ? 'request-shape' : startup == null ? 'unavailable' : 'journal-estimate',
        shape: exact ? 0 : null,
      };
      ranges.push([start, cursor]);
    }
    const recorded = id === 'c41d8e' || hash(id) % 3 === 0;
    const rise = requests.filter((q) => q.comparable && q.delta > 0)
      .reduce((best, q) => (!best || q.delta > best.delta ? q : best), null);
    return {
      ranges, messages,
      now: NOW, version: 2, id: `${client}:${id}`, revision: 'fixture-v2', status: 'available',
      short: id, name, client, model: requests.at(-1).model, created, last,
      project: `~/Documents/WorkSpace/Development/personal/projects/${project}`,
      recorded, recordingStatus: recorded ? 'recorded' : 'journal-only',
      span: last - created, cacheShare: tiny ? null : 0.86 + r() * 0.11,
      sumInput: requests.reduce((u, q) => u + q.input, 0),
      startup: client === 'codex' ? { source: 'estimate', groups } : { source: 'unavailable', groups: [] },
      shapes: client === 'claude' ? [groups] : [],
      requests, compactions, observedCompactions: compactions.length, turns, messages, background,
      largestRise: rise ? { n: rise.n, key: rise.key, delta: rise.delta } : null,
      followups: tiny ? [] : turns.slice(1, 3).map((t, k) => ({ n: requests.find((q) => q.turn === t.n + 1 - 1)?.n + 2 + k, text: k ? 'And keep the old layout as a fallback' : 'Also check the dark theme' })).filter((x) => x.n && x.n <= requests.length),
      membership: client === 'claude' ? 'snapshot' : 'journal-order',
      pendingFollowups: evidenceCase ? [{ text: 'Then rerun the screenshots' }] : [],
      gaps: evidenceCase ? { unmatched: 1, partial: 0, unassignedCalls: 0 } : { unmatched: 0, partial: 0, unassignedCalls: 0 },
    };
  }

  const DETAILS_V2 = ROWS.map(buildV2);

  // Errors mirror the API: an HTTP status and a stable `code`.
  const fail = (status, code, message) => Object.assign(new Error(message), { status, code });

  // Board scenarios for Refresh, chosen with ?fixture=… on a session frame:
  //   append    each Refresh appends one request and a new revision
  //   rewrite   each Refresh rewrites the journal: every request key changes
  //   fail-once the first Refresh fails, later ones succeed
  //   missing   the session ID is unknown (session-unavailable)
  // ?request=<key> opens a saved request link; an unknown key falls back.
  const scenario = new URLSearchParams(location.search).get('fixture');
  const reads = new Map();
  function revise(d, read) {
    if (!read || !['append', 'rewrite'].includes(scenario)) return d;
    if (scenario === 'rewrite') {
      const key = (q) => `${d.short}/r${read}/${q.n}`;
      const remap = (k) => (k ? k.replace(/\/(?:r\d+\/)?(\d+)$/, (_, n) => `/r${read}/${n}`) : k);
      const requests = d.requests.map((q) => ({
        ...q, key: key(q),
        issued: q.issued.map((c) => ({ ...c, fromKey: remap(c.fromKey), toKey: remap(c.toKey) })),
      }));
      return { ...d, revision: `fixture-rewrite-${read}`, requests, largestRise: d.largestRise && { ...d.largestRise, key: key(d.largestRise) } };
    }
    const requests = [...d.requests];
    for (let k = 0; k < read; k++) {
      const last = requests.at(-1);
      const n = last.n + 1;
      const input = last.input + 900 + k * 40;
      requests.push({
        ...last, n, key: `${d.short}/${n}`, at: last.at + MIN, input, delta: input - last.input,
        comparable: true, boundary: null, segmentStart: false, modelChanged: false, issued: [],
        ctx: { ...last.ctx, remainder: last.ctx.remainder + 900 + k * 40 },
      });
    }
    return { ...d, revision: `fixture-append-${read}`, requests, last: requests.at(-1).at, ranges: [...d.ranges, ...requests.slice(d.requests.length).map(() => d.ranges.at(-1))] };
  }
  const current = new Map();
  const find = (id) => DETAILS_V2.find((x) => x.id === id || x.short === id);

  // /api/overview: the same lifetime figures, hourly activity, typical input
  // curve and Harness launches the API derives from the index.
  const IDLE_GAP = 15 * MIN;
  const HARNESS = [
    { label: '2026-11-14.1', firstLaunch: NOW - 14 * 1440 * MIN, launches: 9 },
    { label: '2026-11-21.2', firstLaunch: NOW - 7.2 * 1440 * MIN, launches: 14 },
    { label: '2026-11-26.1', firstLaunch: NOW - 2.4 * 1440 * MIN, launches: 6 },
  ];
  const activeMs = (requests) => {
    let total = null;
    for (let i = 1; i < requests.length; i++) {
      const gap = requests[i].at - requests[i - 1].at;
      if (gap >= 0) total = (total || 0) + (gap <= IDLE_GAP ? gap : 0);
    }
    return total;
  };
  const quantile = (sorted, q) => {
    const at = q * (sorted.length - 1);
    const lo = Math.floor(at);
    return sorted[lo] + (sorted[Math.ceil(at)] - sorted[lo]) * (at - lo);
  };
  const ORDINALS = [...Array.from({ length: 20 }, (_, i) => i + 1), 25, 30, 35, 40, 45, 50, 55, 60, 65, 70, 75, 80, 85, 90, 95, 100, 110, 120, 130, 140, 150, 160, 170, 180, 190, 200];

  window.LensFixture = {
    overview({ period = '7d', client = 'all', automated = false, state } = {}) {
      const days = { '24h': 1, '7d': 7, '30d': 30, all: Infinity }[period] ?? 7;
      const cutoff = Number.isFinite(days) ? NOW - days * 1440 * MIN : null;
      const listed = state === 'empty' ? [] : DETAILS_V2.filter((d) => (cutoff == null || d.last >= cutoff) && (client === 'all' || d.client === client));
      const hidden = automated ? 0 : listed.filter((d) => d.model === 'codex-auto-review').length;
      const shown = automated ? listed : listed.filter((d) => d.model !== 'codex-auto-review');
      const hours = new Map();
      const sessions = shown.map((d) => {
        const inPeriod = d.requests.filter((q) => cutoff == null || q.at >= cutoff);
        for (const q of inPeriod) {
          const key = `${Math.floor(q.at / 3600e3) * 3600e3}|${d.client}`;
          const h = hours.get(key) || [0, 0, 0];
          h[0] += 1; h[1] += q.input; h[2] += q.output;
          hours.set(key, h);
        }
        const firstPoint = d.compactions.find((n) => n < d.requests.length);
        const harness = d.recorded ? [...HARNESS].reverse().find((h) => h.firstLaunch <= d.created)?.label ?? null : null;
        const inputs = d.requests.map((q) => q.input);
        const peak = Math.max(...inputs);
        return {
          id: d.id, short: d.short, name: d.name, project: d.project, client: d.client, model: d.model,
          created: d.created, last: d.last, automation: d.model === 'codex-auto-review' ? 'approval-review' : null,
          recordingStatus: d.recordingStatus, harness,
          requests: d.requests.length, first: inputs[0], peak, peakRequest: inputs.indexOf(peak) + 1,
          sumInput: d.sumInput, sumOutput: d.requests.reduce((t, q) => t + q.output, 0),
          compactions: d.observedCompactions,
          firstCompaction: firstPoint ? {
            n: firstPoint, elapsedMs: d.requests[firstPoint - 1].at - d.requests[0].at,
            activeMs: activeMs(d.requests.slice(0, firstPoint)),
          } : null,
          span: d.span, requestSpan: d.requests.at(-1).at - d.requests[0].at, activeMs: activeMs(d.requests),
          periodUsage: {
            requests: inPeriod.length,
            input: inPeriod.reduce((t, q) => t + q.input, 0),
            output: inPeriod.reduce((t, q) => t + q.output, 0),
            cached: inPeriod.reduce((t, q) => t + (q.cached ?? 0), 0),
            cacheEligibleInput: inPeriod.reduce((t, q) => t + (q.cached == null ? 0 : q.input), 0),
          },
        };
      });
      const curve = [];
      for (const n of ORDINALS) {
        const values = shown.map((d) => d.requests[n - 1]?.input).filter((v) => v != null).sort((a, b) => a - b);
        if (values.length < 10) break;
        curve.push({ n, sessions: values.length, p25: Math.round(quantile(values, 0.25)), median: Math.round(quantile(values, 0.5)), p75: Math.round(quantile(values, 0.75)) });
      }
      return {
        now: NOW, periodStart: cutoff, sessions, hiddenAutomated: hidden,
        activity: [...hours.entries()].map(([key, [requests, input, output]]) => { const [hour, c] = key.split('|'); return [Number(hour), c, requests, input, output]; }).sort((a, b) => a[0] - b[0]),
        curve, harness: HARNESS, idleGapMs: IDLE_GAP, unreadable: 0, roots: 2,
      };
    },
    sessions({ period = '7d', client = 'all', state } = {}) {
      const days = { '24h': 1, '7d': 7, '30d': 30, all: Infinity }[period] ?? 7;
      const sessions = state === 'empty' ? [] : DETAILS_V2
        .filter((d) => (NOW - d.last) / (1440 * MIN) <= days && (client === 'all' || d.client === client))
        .map((d) => summary(d, NOW - days * 1440 * MIN));
      return { now: NOW, periodStart: Number.isFinite(days) ? NOW - days * 1440 * MIN : null, sessions, empty: 0, unreadable: 0, roots: 2 };
    },
    // n is the ordinal lookup; request (a key) takes precedence, as in the API.
    context(id, n, revision, request) {
      const base = find(id);
      if (!base) throw fail(404, 'session-unavailable', 'The session is unavailable.');
      const d = current.get(base.id) || base;
      if (revision != null && revision !== d.revision) throw fail(409, 'session-changed', 'The session changed. Refresh it before reopening the request.');
      if (request != null) n = d.requests.find((q) => q.key === request)?.n;
      const q = d.requests[n - 1];
      if (!q) throw fail(404, 'request-unavailable', 'The selected request is unavailable.');
      const [from, to] = d.ranges[n - 1] || [0, 0];
      const before = d.requests[n - 2];
      const change = { from: before?.n, fromKey: before?.key, reportedDelta: q.delta, boundary: q.boundary };
      const membership = q.ctx.exact ? 'snapshot' : 'journal-order';
      if (q.comparable) {
        change.membership = q.ctx.exact === before.ctx.exact ? membership : 'mixed';
        change.startupDelta = q.ctx.startup - before.ctx.startup;
        if (change.membership !== 'mixed') {
          change.categoryDeltas = Object.fromEntries(KINDS.map((kind) => [kind, q.ctx.tokens[kind] - before.ctx.tokens[kind]]));
          change.unattributedDelta = q.ctx.remainder - before.ctx.remainder;
          change.unsizedAttachmentDelta = (q.ctx.unsized.attachment || 0) - (before.ctx.unsized.attachment || 0);
        }
      }
      return {
        n, key: q.key, revision: d.revision, membership, change,
        items: d.messages.slice(from, to).map(({ kind, tool, label, tokens }) => ({ kind, tool, label, tokens })),
        incoming: d.requests.slice(0, n - 1).flatMap((q) => q.issued)
          .filter((call) => call.to === n)
          .map((call) => ({
            ...call, resultMembership: membership,
            ...(q.ctx.exact && {
              snapshotArgumentTokens: call.argumentTokens,
              snapshotResultTokens: call.attach ? null : call.resultTokens,
              snapshotAttachments: Number(call.attach),
            }),
          })).concat(d.background.filter((result) => result.to === n).map((result) => ({
            ...result, key: q.key + '/background', background: true,
            tool: 'Background task output', fromKey: d.requests[result.from - 1].key,
            toKey: q.key, argumentTokens: null, value: result.resultTokens,
            state: 'linked', resultMembership: 'journal-order', attach: false,
          }))),
      };
    },
    session(id) {
      const base = find(id);
      if (!id) throw fail(400, 'session-id-required', 'A session ID is required.');
      if (!base || scenario === 'missing') throw fail(404, 'session-unavailable', 'The session is unavailable.');
      const read = reads.get(base.id) ?? 0;
      reads.set(base.id, read + 1);
      if (scenario === 'fail-once' && read === 1) throw fail(500, null, 'The journal could not be read (board scenario).');
      const d = revise(base, read);
      current.set(base.id, d);
      return d;
    },
    timing(id) {
      const base = find(id);
      if (!base) throw fail(404, 'session-unavailable', 'The session is unavailable.');
      const d = current.get(base.id) || base;
      const measured = d.short === 'c41d8e';
      const start = d.requests[0].at;
      return {
        id: d.id, revision: d.revision, recordingStatus: d.recordingStatus, journalSpanMs: d.span,
        recordings: d.recorded ? [{
          id: 8, started: d.created, wallMs: d.span + MIN, live: false, status: 'Finished',
          exitCode: 0, sessionCount: 2, captureRequested: true, logsReceived: measured,
          tracesReceived: false, rejected: measured ? 1 : 0, clientVersion: '0.0.0',
          harnessVersion: null, kernelVersion: null,
        }] : [],
        sources: { journal: true, hooks: measured ? 'partial' : 'missing', otlpLogs: measured, otlpTraces: false, approvalStream: measured },
        permissionWait: measured ? { samples: 1, elapsedMs: 9400 } : { samples: 0, elapsedMs: null },
        hostResponse: { pending: measured ? 0 : null, elapsedMs: measured ? 2600 : null },
        approvals: measured ? [{ run: 8, start, end: start + 2600, clock: 'native', resolution: 'allow', pending: false }] : [],
        events: [
          ...d.requests.map((q) => ({
            source: 'Journal', run: null, kind: 'Model', start: q.at, end: q.at,
            elapsedMs: null, outcome: null, label: `Request #${q.n}`,
          })),
          ...[1, 2, 4].flatMap((index) => {
            const q = d.requests[index];
            const call = q?.issued[0];
            const next = d.requests[index + 1];
            if (!call || !next) return [];
            const ms = Math.round((next.at - q.at) * 0.75);
            return [{ source: 'Journal', run: null, kind: 'Tool', start: q.at, end: q.at + ms,
              elapsedMs: ms, outcome: null, label: call.tool }];
          }),
          ...(measured ? [{
            source: 'Harness', run: null, kind: 'Hook', start, end: start,
            elapsedMs: null, outcome: 'Ok', label: 'Guide observed',
          }, {
            source: 'Journal', run: null, kind: 'Command', start: d.requests[3].at, end: d.requests[3].at + 42000,
            elapsedMs: 42000, outcome: 'Failed', label: 'make check',
          }, {
            source: 'Log', run: 8, kind: 'Wait', start: d.requests[2].at, end: d.requests[2].at + 9400,
            elapsedMs: 9400, outcome: 'Allowed', label: 'Permission wait',
          }, {
            source: 'Log', run: 8, kind: 'Turn', start: d.requests[4].at, end: d.requests[6].at,
            elapsedMs: d.requests[6].at - d.requests[4].at, outcome: 'Ok', label: 'Turn completed',
          }] : []),
        ].sort((a, b) => a.start - b.start),
      };
    },
  };
})();
