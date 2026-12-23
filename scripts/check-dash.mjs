// Checks how the dashboard turns a session into pauses, compactions and the
// call tree. The session is invented; the code is the one the app serves.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

globalThis.window = globalThis;
(0, eval)(readFileSync(new URL('../design/dashboard/dash.js', import.meta.url), 'utf8'));
const { Dash } = globalThis;

const MIN = 60_000;
const classes = ['start', 'shell', 'files', 'browser', 'apps', 'web', 'agents', 'other', 'chat', 'gap'];
const split = (input) => classes.map((name) => (name === 'chat' ? input : 0));
const call = (request, to, target, failed = false) => ({
  key: `${request}-${target}`, at: request * MIN, took: 1_000, failed, exit: null, to, target, request, sent: 1, returned: 10, in: request + 1, reads: 1,
});
const story = (linked) => ({
  id: 'claude:orchard', name: 'Orchard', project: 'orchard', client: linked ? 'claude' : 'codex', now: 400 * MIN, lastEvent: 0,
  idleGapMs: 15 * MIN, linked, recordsCalls: true, classes, cuts: [3],
  requests: [[0, 100], [1, 200], [40, 300], [41, 50], [300, 90]].map(([at, input]) => [at * MIN, input, 0, 1, split(input)]),
  iterations: [
    { from: 0, to: 1, at: 0, end: 2 * MIN, text: 'Water the trees', by: 'you', state: 'done', outcome: 'Done.' },
    { from: 2, to: 3, at: 40 * MIN, end: 42 * MIN, text: 'Count the plums', by: 'you', state: 'done', outcome: null },
    { from: 4, to: 4, at: 300 * MIN, end: 301 * MIN, text: 'Export', by: 'task', state: 'stopped', outcome: null },
  ],
  calls: [call(0, 'shell', 'git status'), call(0, 'files', 'Read log.ts', true), call(1, 'shell', 'npm test'), call(2, 'shell', 'ls'), call(3, 'web', 'search')],
});
const count = (text, part) => text.split(part).length - 1;

const s = Dash.model(story(true));
// Pauses take one width, whatever their length: 38 minutes and 258 minutes.
const axis = Dash.axis(s, 900);
const gap = (i) => axis.X[i] - axis.X[i - 1] - axis.w[i - 1];
assert.deepEqual(s.pauses.map((p) => p.i), [1, 2]);
assert.ok(s.prompts[2].pause > 5 * s.prompts[1].pause);
assert.equal(gap(1).toFixed(6), gap(2).toFixed(6));
// The compaction names both sizes and stays inside its iteration.
assert.deepEqual([s.reqs[3].cut, s.reqs[3].ctx, s.prompts[1].cuts.length], [300, 50, 1]);

// The tree keeps the order of requests and frames calls of one request.
const tree = Dash.treeView(s, s.prompts[0], 900);
assert.equal(count(tree, 'class="dx-tog"'), 1);
assert.equal(count(tree, 'class="dx-arr"'), 1);
assert.equal(count(tree, 'class="dx-chp'), 3);
assert.equal(count(tree, 'dx-no"'), 1);
assert.ok(tree.indexOf('git status') < tree.indexOf('Read log.ts') && tree.indexOf('Read log.ts') < tree.indexOf('npm test'));
assert.equal(count(Dash.treeView(s, s.prompts[1], 900), 'Compacted 300 → 50'), 1);
assert.equal(count(Dash.treeAll(s, 1200), 'class="dx-tp"'), 3);

// Codex names no script for a command: no arrows and no frames.
const plain = Dash.model(story(false));
const flat = Dash.treeView(plain, plain.prompts[0], 900);
assert.equal(count(flat, 'class="dx-tog"') + count(flat, 'class="dx-arr"'), 0);
assert.equal(count(flat, 'class="dx-chp'), 3);
assert.match(flat, /does not log which script/);

// A subagent opens under the call that started it and grows every total; one
// without a link stays visible and says so.
const sub = (parent, input) => ({
  kind: 'Explore', task: 'Look for ripe plums', parent, cuts: [], requests: [[2 * MIN, input, 0, 1]],
  calls: [{ ...call(0, 'files', `Read ${input}.ts`, true), key: `sub-${input}` }],
});
const whole = Dash.model({ ...story(true), agents: [sub('1-npm test', 1_000), sub('sub-1000', 70), sub(null, 5)] });
assert.deepEqual([whole.burn, whole.all.length, whole.failed], [100 + 200 + 300 + 50 + 90 + 1_075, 8, 4]);
assert.equal(whole.prompts[0].burn, 100 + 200 + 1_075);
assert.equal(whole.prompts.reduce((n, p) => n + p.burn, 0), whole.burn);
assert.equal(whole.prompts.reduce((n, p) => n + p.count, 0), whole.all.length);
assert.deepEqual(whole.agents.map((a) => [a.p, a.depth]), [[0, 1], [0, 2], [0, 1]]);
const nested = Dash.treeView(whole, whole.prompts[0], 900);
assert.equal(count(nested, 'class="dx-sub"'), 3);
assert.equal(count(nested, 'no link to a call'), 1);
assert.ok(nested.indexOf('npm test') < nested.indexOf('Read 1000.ts') && nested.indexOf('Read 1000.ts') < nested.indexOf('Read 70.ts'));
assert.equal(Dash.placeOf(whole, whole.all[6]), 0);

console.log('Checked pauses, compactions and the call tree');
