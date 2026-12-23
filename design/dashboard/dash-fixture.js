// Board-only data for Home and the session view: an invented studio with five
// invented projects. A small simulation replays every request, so totals agree
// everywhere. `lens watch` never serves this file; the shapes match its API.
(() => {
'use strict';
const DEST = { shell: "Shell", files: "Files", browser: "Browser", apps: "Apps", web: "Web", agents: "Subagents" };
const REST = { start: "Instructions and tools", chat: "Messages and thinking", gap: "Not explained" };
const CAUSE = { ...DEST, ...REST };
const SIZE = { shell: 1900, files: 2900, browser: 1200, apps: 3100, web: 2500, agents: 1500 };
const TARGET = {
  shell: ["npm", "git", "rg", "sed", "cat", "node", "ls", "curl"], browser: ["screenshot", "read page", "click", "console"],
  apps: ["code host · get_change", "tracker · get_issue", "code host · list_changes", "tracker · search"], web: ["search", "fetch page"],
};
const FILES = {
  orchard: ["queue.ts", "sync.ts", "schema.json", "App.tsx", "sync.test.ts", "README.md"], tidepool: ["stations.csv", "import.py", "map.tsx", "tides.py", "test_import.py"],
  lantern: ["config.toml", "loader.rs", "main.rs", "CHANGELOG.md", "migrate.rs"], ferry: ["timetable.json", "routes.ts", "Booking.tsx", "price.ts", "seats.ts"], atlas: ["index.md", "build.js", "theme.css", "search.js"],
};
const MODEL = { o: ["Claude Code", "claude-opus-5-5"], f: ["Claude Code", "claude-fable-5-2"], h: ["Claude Code", "claude-haiku-5-5"], c: ["Codex", "gpt-6.3-astra"] };
const NOW = 14 * 60 + 20;
// project, model, title, days ago, then prompts: "h:mm minutes requests calls | text". Calls: s shell, f files, b browser, g GitHub, l Linear, w web.
const SPEC = [
  ["orchard", "o", "Harvest log works offline", 0, "9:10 24 40 s28 f14 l2 | Keep new entries on the phone when there is no connection", "9:52 34 64 s58 f16 w2 | Send the queue when the connection returns", "11:05 27 52 s49 f9 b8 | Entries arrive twice after a dropped connection. Find out why", "13:44 34 44 s25 f11 b18 | Show how many entries are waiting to send"],
  ["tidepool", "c", "Import tide tables", 0, "10:30 18 26 s30 | Read the new table format and list what changed", "11:20 46 74 s88 | Write the importer and test it on last year's tables", "13:50 29 34 s39 | Two stations are missing. Check the station names"],
  ["ferry", "f", "Seat map for the night boat", 0, "13:20 58 71 f22 b34 s25 | Draw the seat map for the night boat and make seats selectable"],
  ["lantern", "c", "New config format", 0, "10:05 32 46 s54 | Move the config to the new format, keep the old one readable", "11:10 22 28 s32 | Add a warning for old keys"],
  ["orchard", "o", "Faster start on old phones", 0, "12:02 27 36 s22 f8 b12 | The first screen takes four seconds. Measure what is slow", "12:40 19 22 s14 f9 | Load the map only when it is opened"],
  ["lantern", "o", "Review open pull requests", 0, "9:25 16 21 g19 s6 | Go through the open pull requests and tell me what blocks each one", "13:05 11 12 g9 s3 | @clock Scheduled check: did the checks pass?"],
  ["atlas", "h", "Fix broken links in the guide", 0, "11:40 9 14 f9 s6 | Find links that lead nowhere and fix them"],
  ["ferry", "c", "Round prices the same way everywhere", 0, "8:35 21 31 s36 | Prices differ by a cent between the list and the receipt"],
  ["orchard", "o", "Rewrite the sync engine", 1, "8:40 22 34 s26 f16 | Read the sync code and write down how it works today", "9:07 64 104 s98 f28 | Split sending and receiving into two parts", "10:14 9 14 s17 | @task The full test run finished with 2 failures", "10:25 41 60 s54 f16 w4 | Handle two phones editing the same entry", "12:50 71 118 s120 f26 | Old entries must still load. Add a migration", "14:06 12 18 s8 f3 b11 | Try it in the browser with a slow connection", "14:22 33 52 s53 f10 | The migration skips empty notes, fix it", "15:30 24 36 s36 f6 g3 | Split the change into three pull requests", "15:58 40 61 g14 s54 f6 | @peer The reviewer session left comments, please answer them"],
  ["lantern", "c", "Upgrade the build tools", 1, "14:00 65 98 s121 | Upgrade the build tools and fix what breaks"],
  ["orchard", "o", "Weekly export to spreadsheet", 1, "10:00 50 82 s66 f18 b14 | Export the week as a spreadsheet", "12:10 37 58 s55 f9 | @task The export job finished, totals are off by one day"],
  ["tidepool", "f", "Explain the tide formula", 1, "9:05 12 9 f6 w3 | Explain how the high tide time is calculated"],
  ["ferry", "o", "Booking confirmation email", 1, "11:30 34 45 s31 f13 b7 | Send a confirmation email after a booking", "13:10 18 24 s19 f5 | Add the boarding time to the email"],
  ["atlas", "h", "Rename the settings chapter", 1, "17:20 6 8 f7 s2 | Rename the settings chapter and update the links"],
  ["ferry", "c", "Timetable for the holidays", 1, "15:40 27 38 s45 | Add the holiday timetable from the spreadsheet"],
  ["tidepool", "o", "Map of stations", 2, "9:40 57 98 s50 f24 b46 w6 | Draw the stations on a map", "11:15 24 36 s16 f7 b22 | Group stations that are too close to each other"],
  ["lantern", "o", "Find the slow command", 2, "10:10 41 60 s67 f8 | The list command takes three seconds. Find out where the time goes", "13:45 22 31 s33 f5 | Read the index once, not per file"],
  ["orchard", "c", "Clean up unused code", 2, "14:20 38 55 s68 | Find code nobody calls and remove it"],
  ["ferry", "o", "Sold out boats still show seats", 2, "9:00 29 43 s34 f11 l3 | A sold out boat still shows free seats", "15:10 17 22 s18 f4 b6 | @clock Scheduled check on the real timetable"],
  ["atlas", "o", "Search in the guide", 2, "16:00 49 72 s44 f21 b19 | Add search to the guide", "17:05 13 18 s9 f6 b8 | Highlight the found words"],
  ["orchard", "h", "Write release notes", 2, "17:40 7 9 g6 s4 | Write the release notes from the merged pull requests"],
  ["tidepool", "c", "Tests fail on Mondays", 2, "11:30 26 39 s47 | One test fails only on Mondays"],
  ["lantern", "f", "Plan the plugin system", 2, "13:00 31 27 f16 w9 s6 | Suggest how plugins could work, compare three options"],
  ["orchard", "c", "Try a smaller image format", 4, "12:15 42 58 s70 | Compare three image formats on real photos"],
  ["orchard", "o", "Photo upload fails", 5, "9:30 44 66 s51 f15 b9 | Photo upload fails on large files", "11:00 25 34 s29 f6 | Retry only the part that failed"],
  ["ferry", "o", "Pay with a saved card", 5, "10:15 53 84 s60 f23 b16 w5 | Let people pay with a saved card", "14:00 36 51 s42 f10 b13 | The card list is empty after signing in again"],
  ["lantern", "c", "Shorter error messages", 5, "13:20 19 28 s33 | Make error messages fit on one line"],
  ["tidepool", "o", "Sort the backlog", 5, "15:30 14 19 l21 s2 | Sort the backlog and close what is done"],
  ["atlas", "c", "Dark theme for the guide", 5, "16:10 33 47 s56 | Add a dark theme to the guide"],
  ["ferry", "h", "Translate the ticket", 5, "9:10 8 11 f8 s3 | Translate the ticket into Finnish"],
  ["lantern", "o", "Plan the next release", 6, "11:00 26 34 l18 g15 s5 | Collect what is ready for the next release", "12:20 12 16 l9 g4 | Move the rest to the release after"],
  ["orchard", "c", "Move photos to new storage", 6, "13:40 61 92 s112 | Copy the photos to the new storage and compare the counts", "15:30 24 33 s38 | @task The copy finished, now remove the old upload path"],
  ["tidepool", "o", "Wrong time zone in alerts", 6, "9:45 32 48 s39 f12 | Alerts arrive one hour late in winter"],
  ["ferry", "c", "Load test the booking page", 6, "10:30 39 53 s64 | See how many bookings per minute the page can take"],
  ["atlas", "f", "Rewrite the first chapter", 6, "14:10 22 19 f14 w4 | Rewrite the first chapter for people who never used it"],
  ["lantern", "o", "Install script for Linux", 6, "16:00 28 41 s43 f6 w5 | Write an install script for Linux"],
];
// Which prompts start subagents, and what each one was asked. The calls replace some shell calls, so counts stay the same.
const AG = {
  "Rewrite the sync engine": { 0: [["Explore", "Find every place that sends an entry"]], 4: [["Explore", "Find how old entries are read today"], ["Review", "Check the migration for lost data"], ["Tests", "Write tests for ten broken entries"]], 8: [["Review", "Check the replies against the code"]] },
  "Plan the plugin system": { 0: [["Explore", "How do editors load plugins"], ["Explore", "How do build tools load plugins"], ["Explore", "What breaks when a plugin is old"]] },
  "Find the slow command": { 0: [["Explore", "List what runs before the first output"]] },
  "Pay with a saved card": { 0: [["Explore", "Find where the card is stored"], ["Review", "Check that the number is never logged"]] },
  "Harvest log works offline": { 1: [["Tests", "Write tests for a lost connection"]], 2: [["Explore", "Find every retry in the code"]] },
  "Review open pull requests": { 0: [["Review", "Read the largest pull request"], ["Review", "Read the oldest pull request"]] },
  "Upgrade the build tools": { 0: [["Worker", "Fix the warnings in the tests"]] },
};
let seed = 11;
const rnd = () => (seed = (seed * 16807) % 2147483647) / 2147483647;
const WAKE = { task: "Background task finished", peer: "Another session wrote", clock: "Schedule" };
// Seconds a call takes, and how often it fails.
const TOOK = { shell: 9, files: 0.4, browser: 3, apps: 1.4, web: 5, agents: 0 };
const FAIL = { npm: 0.16, node: 0.1, git: 0.03, curl: 0.09, click: 0.08, "code host · get_change": 0.05 };
const LETTER = { s: "shell", f: "files", b: "browser", g: "apps", l: "apps", w: "web" };
const KEYS = Object.keys(CAUSE), DK = Object.keys(DEST);
// How each iteration of the long session ended, invented like the rest.
const OUTCOME = { "Rewrite the sync engine": [["done", "Wrote a two page description of the sync. Three places can send the same entry twice."], ["done", "Sending and receiving are separate now. 212 tests pass, 2 fail."], ["done", "Both failures came from an old test clock. All tests pass."], ["asked", "The newer edit wins. Asked whether to keep a copy of the older one."], ["done", "Added a migration with 14 tests. Old entries load, in batches of 500."], ["stopped", "Found that empty notes disappear. You stopped it there."], ["done", "Empty notes are kept now, and a test covers it."], ["done", "Split into three pull requests, the first one is ready for review."], ["done", "Answered 11 comments, changed the code for 7 of them."]] };
const codex = (s) => s.agent === "Codex";
let seed2 = 77; const rs = () => (seed2 = (seed2 * 16807) % 2147483647) / 2147483647;
const subagent = (s, c, depth) => {
  const n = depth > 1 ? 5 : 8 + Math.floor(rs() * 11), a = { kind: c.target, task: c.task, parent: c, depth, p: c.p, at: c.at, reqs: [], calls: [], fresh: 0, out: 0 }; c.sub = a; s.subs.push(a);
  let ctx = 19000 + Math.round(rs() * 6000), prev = 0; const slot = (c.took / 60) * 0.97 / n;
  for (let j = 0; j < n; j++) {
    const at = c.at + j * slot, out = Math.round(150 + rs() ** 3 * 1500), q = { i: j, at, ctx, out, fresh: ctx - prev, calls: [] }; a.fresh += ctx - prev; a.out += out; prev = ctx;
    const m = j === n - 1 ? 0 : rs() < 0.24 ? 2 + (rs() < 0.4 ? 1 : 0) : 1;
    for (let k = 0; k < m; k++) { const nest = depth === 1 && c.target === "Review" && s.day === 1 && c.p === 4 && j === 4 && !k, dest = nest ? "agents" : ["files", "shell", "files", "shell", "web"][Math.floor(rs() * (s.agent === "Codex" ? 2 : 4.3))], F = dest === "files" ? FILES[s.project] : TARGET[dest], target = nest ? "Explore" : F[Math.floor(rs() ** 1.8 * F.length)]; const x = { s: s.id, n: 0, own: a, dest, target, task: nest ? "Find who else writes this field" : undefined, req: c.req, sreq: j, p: c.p, at: at + slot * 0.2, took: slot * 60 * (nest ? 0.75 : 0.05 + rs() * 0.6), failed: !nest && rs() < 0.05, args: Math.round(40 + rs() ** 4 * 500), size: Math.round((SIZE[dest] || 1500) * (0.1 + rs() ** 3 * 2.2)), reads: n - 1 - j }; q.calls.push(x); a.calls.push(x); }
    ctx += out * 0.6 + q.calls.reduce((v, x) => v + x.size + x.args, 0) | 0; a.reqs.push(q);
  }
  a.own = a.reqs.reduce((v, q) => v + q.ctx, 0); a.burn = a.own; a.failed = a.calls.filter((x) => x.failed).length; a.peak = Math.max(...a.reqs.map((q) => q.ctx));
  a.calls.filter((x) => x.dest === "agents").forEach((x) => subagent(s, x, depth + 1));
};
// A long day in one session: forty short iterations, appended last so the others stay the same.
const DAY40 = ["Open the new design and list the screens", "Start with the home screen", "The header is too tall", "Use the new icons", "Now the list of trees", "Rows need more space", "Show the last visit in each row", "Sort by last visit", "The date is wrong for old visits", "Add a search field", "Search should ignore accents", "Run the tests", "Fix the two that fail", "Now the tree page", "Photos should fill the width", "Add a button to share a tree", "The button hides behind the photo", "Make the notes easier to read", "Keep line breaks in notes", "Now the map", "Pins are too small", "Group pins that overlap", "The map jumps when it opens", "Now the settings page", "Move dangerous actions to the end", "Ask before deleting a tree", "Check every screen in dark mode", "The search field is too bright", "Check the smallest phone", "The tree page is cut off there", "Run all the tests again", "Update the screenshots", "Compare with the design once more", "The home title has the wrong weight", "Remove the old styles", "The build got larger, why", "Load the map only when needed", "Write a short summary", "Open a pull request", "The check failed, look at it"];
{ let t = 8 * 60 + 5, x = 5; const r = (n) => (x = (x * 48271 + 7) % 2147483647) % n; SPEC.push(["orchard", "o", "Move the app to the new design", 2, ...DAY40.map((text, i) => { const d = [4, 6, 9, 13, 7, 18, 5, 11][r(8)], n = Math.max(3, Math.round(d * 1.25)), c = Math.max(3, Math.round(n * 1.2)), f = Math.max(1, Math.round(c * 0.3)), b = r(3) ? Math.round(c * 0.2) : 0, line = `${Math.floor(t / 60)}:${String(t % 60).padStart(2, "0")} ${d} ${n} s${c - f - b} f${f}${b ? ` b${b}` : ""} | ${text}`; t += d + ({ 6: 22, 12: 71, 18: 34, 22: 18, 28: 46, 33: 25 }[i] || 1 + r(4)); return line; })]); }
const SESSIONS = SPEC.map(([project, m, title, day, ...lines], id) => {
  const [agent, model] = MODEL[m], cx = m === "c", start = cx ? 16200 : 45800;
  const s = { id, project, agent, model, title, day, prompts: [], reqs: [], calls: [] };
  let live = [], incoming = [], chat = 0, gap = 0, prev = 0, lastAt = null;
  lines.forEach((line, pi) => {
    const [head, text] = line.split(" | "), [t, dur, n, ...want] = head.split(" "), [h, mi] = t.split(":"), at = h * 60 + +mi, N = +n;
    const wm = text.match(/^@(\w+) (.*)/), p = { i: pi, at, dur: +dur, text: wm ? wm[2] : text, wake: wm ? wm[1] : null, reqs: [], from: s.reqs.length, calls: [], pause: lastAt === null ? 0 : at - lastAt };
    const queue = want.flatMap((w) => Array(+w.slice(1)).fill(LETTER[w[0]])).map((d) => [rnd(), d]).sort((a, b) => a[0] - b[0]).map((x) => x[1]), ag = AG[title]?.[pi];
    if (ag) { const sh = queue.map((d, i) => [d, i]).filter((x) => x[0] === "shell").map((x) => x[1]); ag.forEach((a, j) => { const k = title === "Plan the plugin system" ? j + 1 : Math.floor(((j + 0.55) * sh.length) / ag.length); queue[title === "Plan the plugin system" ? k : sh[k]] = ["agents", ...a]; }); }
    chat += 700;
    for (let r = 0; r < N; r++) {
      const i = s.reqs.length;
      incoming.forEach((c) => { c.in = i; live.push(c); });
      gap += Math.round(90 + rnd() * 190);
      const size = () => start + chat + gap + live.reduce((a, c) => a + c.size, 0);
      let ctx = size(), cut = null;
      if (ctx > (cx ? 225000 : 290000)) { cut = ctx; live = []; chat = 15000; gap = 900; ctx = size(); }
      const by = { start, chat, gap }; live.forEach((c) => { by[c.dest] = (by[c.dest] || 0) + c.size; c.reads++; });
      const cold = !i || cut || (r === 0 && p.pause > 60), out = Math.round(120 + rnd() ** 3 * 1900), when = at + (dur * r) / N;
      const q = { i, p: pi, at: when, ctx, by, cut, fresh: cold ? ctx : Math.max(ctx - prev, 0), out, calls: [] };
      incoming = queue.splice(0, Math.ceil(queue.length / (N - r))).map((want0) => {
        const [dest, kind, task] = Array.isArray(want0) ? want0 : [want0];
        const T = kind ? [kind] : dest === "files" ? FILES[project] : TARGET[dest], target = T[Math.floor(rnd() ** 1.8 * T.length)];
        return { s: id, n: 0, dest, target, task, req: i, p: pi, at: when, took: kind ? 130 + rnd() * 160 : TOOK[dest] * (0.15 + rnd() ** 4 * 14) * (target === "npm" ? 2.2 : 1), failed: rnd() < (FAIL[target] || 0.012) && !kind, args: Math.round(40 + rnd() ** 4 * 900), size: Math.round(SIZE[dest] * (0.08 + rnd() ** 4 * 4.4) * (target === "npm" ? 1.5 : 1)), reads: 0 };
      });
      q.calls = incoming; incoming.forEach((c) => { c.n = s.calls.push(c); p.calls.push(c); chat += c.args; });
      chat += Math.round(out * 0.6 + 60); prev = ctx; q.think = 5 + rnd() * 14; s.reqs.push(q); p.reqs.push(q);
    }
    p.to = s.reqs.length - 1;
    // Lay requests and calls on the clock: thinking, then the slowest of the parallel calls.
    const raw = p.reqs.map((q) => q.think + Math.max(0, ...q.calls.map((c) => c.took))), k = (dur * 60) / raw.reduce((a, b) => a + b, 0); let clk = at;
    p.reqs.forEach((q, j) => { q.at = clk; q.calls.forEach((c) => { c.took *= k; c.at = clk + (q.think * k) / 60; }); clk += (raw[j] * k) / 60; }); lastAt = at + +dur; s.prompts.push(p);
  });
  const add = (a, f) => a.reduce((x, y) => x + f(y), 0);
  // Subagents: own context, own requests and calls. Their tokens belong to the call that started them.
  s.subs = []; s.calls.filter((c) => c.dest === "agents").forEach((c) => subagent(s, c, 1)); s.all = [...s.calls, ...s.subs.flatMap((a) => a.calls)]; s.all.forEach((c, i) => (c.n = i + 1)); s.subCalls = s.all.length - s.calls.length;
  s.start = s.prompts[0].at; s.end = lastAt; s.live = !day && NOW - lastAt < 5;
  s.own = add(s.reqs, (r) => r.ctx); s.sub = add(s.subs, (a) => a.burn); s.burn = s.own + s.sub; s.fresh = add(s.reqs, (r) => r.fresh) + add(s.subs, (a) => a.fresh); s.out = add(s.reqs, (r) => r.out) + add(s.subs, (a) => a.out);
  s.reqs.forEach((r, i) => { if (r.cut && i) r.cut = s.reqs[i - 1].ctx; });
  s.peak = Math.max(...s.reqs.map((r) => r.cut || r.ctx)); s.cuts = s.reqs.filter((r) => r.cut).length; s.active = add(s.prompts, (p) => p.dur);
  s.failed = s.calls.filter((c) => c.failed).length; s.wakes = s.prompts.filter((p) => p.wake); s.span = s.end - s.start;
  s.calls.forEach((c) => { c.exit = codex(s) ? (c.failed ? [1, 1, 2, 127][c.n % 4] : 0) : null; });
  s.records = Math.round(s.reqs.length * 7.4 + s.calls.length * 2.1 + 38);
  s.cost = codex(s) ? null : (s.burn - s.fresh) * 5e-7 + s.fresh * 6.25e-6 + s.out * 2.5e-5;
  s.by = {}; s.reqs.forEach((r) => KEYS.forEach((k) => { if (r.by[k]) s.by[k] = (s.by[k] || 0) + r.by[k]; })); if (s.sub) s.by.agents = (s.by.agents || 0) + s.sub;
  s.count = {}; const T = {};
  s.calls.forEach((c) => { c.burn = c.size * c.reads; s.count[c.dest] = (s.count[c.dest] || 0) + 1; const t = T[c.dest + "|" + c.target] ||= { key: c.dest + "|" + c.target, dest: c.dest, target: c.target, n: 0, size: 0, burn: 0 }; t.n++; t.size += c.size; t.burn += c.burn; });
  s.targets = Object.values(T).sort((a, b) => b.burn - a.burn);
  s.pauses = s.prompts.filter((p) => p.pause > 15); s.top = KEYS.filter((k) => k !== "gap").reduce((a, k) => (s.by[k] || 0) > (s.by[a] || 0) ? k : a, "start");
  s.prompts.forEach((p) => { const R = s.reqs.slice(p.from, p.to + 1); p.subs = s.subs.filter((a) => a.p === p.i); p.sub = add(p.subs, (a) => a.burn); p.own = add(R, (r) => r.ctx); p.burn = p.own + p.sub; p.fresh = add(R, (r) => r.fresh); p.out = add(R, (r) => r.out); p.cuts = R.filter((r) => r.cut); p.open = R[0].ctx; p.close = R.at(-1).ctx; p.by = {}; p.count = {}; R.forEach((r) => KEYS.forEach((k) => { if (r.by[k]) p.by[k] = (p.by[k] || 0) + r.by[k]; })); if (p.sub) p.by.agents = (p.by.agents || 0) + p.sub; p.calls.forEach((c) => (p.count[c.dest] = (p.count[c.dest] || 0) + 1)); });
  s.prompts.forEach((p, i) => { const own = OUTCOME[title]?.[i], last = i === s.prompts.length - 1; p.failed = p.calls.filter((c) => c.failed).length; [p.state, p.outcome] = own || (s.live && last ? ["live", "No answer yet."] : [["done", "The change is in place and the checks pass."], ["done", "Done, with a short summary of what changed."], ["asked", "Found two ways to do it and asked which one you prefer."], ["done", "Finished. One open point is left for later."], ["stopped", "You stopped it before it gave an answer."], ["done", "Answered, with the places in the code that show it."]][(id * 5 + i * 7) % 6]); });
  return s;
});

const callText = (c) => {
  let x = (c.s + 3) * 7919 + c.n * 104729; const r = (n) => (x = (x * 48271 + 11) % 2147483647) % n, pick = (a) => a[r(a.length)], s = SESSIONS[c.s], f = pick(FILES[s.project]);
  const W = ["entry", "queue", "item", "state", "batch", "stamp", "retry", "total", "field", "limit", "cursor", "draft"], w = () => pick(W), cap = (v) => v[0].toUpperCase() + v.slice(1), n = Math.max(3, Math.round(c.size / 13)), L = [];
  const code = () => pick([() => `  const ${w()} = await load${cap(w())}(${w()}, { ${w()}: ${r(90)} });`, () => `  if (${w()}.${w()} > ${w()}.${w()}) return ${w()};`, () => `  // Keep the ${w()} until the server confirms the ${w()}.`, () => `  ${w()}.push({ id: ${r(9000)}, ${w()}: "${w()}", ${w()}: true });`, () => "}", () => "", () => `export function merge${cap(w())}(${w()}, ${w()}) {`, () => `  for (const ${w()} of ${w()}.${w()}s) ${w()}.add(${w()}.id);`])();
  const prose = () => `${cap(w())} and ${w()} are kept together, so a ${w()} never waits longer than the ${w()} allows.`;
  const make = {
    npm: [`npm test -- ${f.split(".")[0]}`, () => `  ${"✓"} ${pick(["keeps", "sends", "skips", "merges", "restores"])} the ${w()} when the ${w()} is ${pick(["empty", "late", "repeated", "full"])} (${r(80) + 1} ms)`],
    git: [`git diff main -- ${f}`, () => pick(["+", "-", " ", " "]) + code()], rg: [`rg -n "${w()}" src`, () => `src/${pick(FILES[s.project])}:${r(400) + 1}:${code()}`],
    sed: [`sed -n '${r(90) + 1},${r(200) + 140}p' ${f}`, code], cat: [`cat ${f}`, code], node: [`node scripts/check.js --${w()}`, () => `[${r(60)}s] ${w()} ${r(9000)} checked, ${r(9)} changed`], ls: ["ls -la src", () => `-rw-r--r--  1 dev  staff  ${String(r(90000)).padStart(6)}  ${w()}-${w()}.ts`],
    curl: [`curl -s -H "Authorization: Bearer ████████" https://api.example.com/${w()}s`, () => `    { "id": ${r(9000)}, "${w()}": "${w()}", "${w()}": ${r(500)} },`],
    screenshot: ['{ "action": "screenshot", "tab": 1 }', () => `[image] ${cap(w())} screen, 1440 by 900`], "read page": ['{ "action": "read_page", "filter": "visible" }', () => `${pick(["heading", "button", "link", "text"])} "${cap(w())} ${w()}"`], click: [`{ "action": "click", "target": "${cap(w())} button" }`, () => `Clicked, page changed: ${w()} is visible`], console: ['{ "action": "read_console" }', () => `[log] ${w()} ${w()} ${r(900)}`],
    search: [`{ "query": "how to retry a ${w()} safely" }`, prose], "fetch page": ['{ "url": "https://docs.example.com/guide" }', prose],
  }[c.target] || (c.dest === "agents" ? [`{ "agent": "${c.target}", "task": "${c.task}" }`, prose] : c.dest === "files" ? [`{ "path": "src/${c.target}", "from": 1, "lines": ${n} }`, code] : [`{ "tool": "${c.target}", "id": "${s.project.slice(0, 3).toUpperCase()}-${r(400) + 1}" }`, () => pick([() => `"${w()}": "${prose()}",`, () => `"${w()}_at": "2026-12-${10 + r(12)}T0${r(9)}:1${r(9)}:00Z",`, () => `## ${cap(w())} ${w()}`, prose])()]);
  for (let i = 0; i < n; i++) L.push(make[1]()); const bad = new Set();
  if (c.failed) { const at = Math.max(1, Math.round(n * 0.7)), E = c.target === "npm" ? [`  ✗ sends the ${w()} once after a dropped connection`, "    Error: expected 1 request, received 2", `      at src/${f}:${r(200) + 20}:14`] : [`error: ${w()} is not available`, `  at src/${f}:${r(200) + 20}`]; L.splice(at, 0, ...E); E.forEach((_, i) => bad.add(at + i)); }
  return { input: make[0], lines: L, bad };
};

// ---------------------------------------------------------------- API shape
const CLASSES = ["start", "shell", "files", "browser", "apps", "web", "agents", "other", "chat", "gap"];
const PAUSE_MS = 15 * 60000;
const ms = (s, m) => new Date(2026, 11, 23 - s.day, 0, 0).getTime() + Math.round(m * 60000);
const now = new Date(2026, 11, 23, 0, NOW).getTime();
const key = (s, c) => `${s.id}-${c.n}`;
const sid = (s) => `${codex(s) ? "codex" : "claude"}:board-${String(s.id).padStart(2, "0")}`;
const story = (id) => {
  const s = SESSIONS.find((x) => sid(x) === id);
  if (!s) throw new Error("No such session on the board");
  return {
    id, name: s.title, project: s.project, client: id.split(":")[0], model: s.model, now, idleGapMs: PAUSE_MS, linked: !codex(s), recordsCalls: true, classes: CLASSES,
    lastEvent: ms(s, s.end), cuts: s.reqs.filter((q) => q.cut).map((q) => q.i),
    requests: s.reqs.map((q) => { const known = Object.entries(q.by).reduce((a, [k, v]) => a + (k === "gap" ? 0 : v), 0); return [ms(s, q.at), q.ctx, q.ctx - q.fresh, q.out, CLASSES.map((k) => k === "gap" ? q.ctx - known : q.by[k] || 0)]; }),
    iterations: s.prompts.map((p) => ({ from: p.from, to: p.to, at: ms(s, p.at), end: ms(s, p.at + p.dur), text: p.text, by: p.wake ? "task" : "you", state: p.state === "live" ? "open" : p.state, outcome: p.outcome })),
    agents: s.subs.map((a) => ({ kind: a.kind, task: a.task, parent: key(s, a.parent), cuts: [], requests: a.reqs.map((q) => [ms(s, q.at), q.ctx, q.ctx - q.fresh, q.out]), calls: a.calls.map((c) => ({ key: key(s, c), at: ms(s, c.at), took: Math.round(c.took * 1000), failed: c.failed, exit: c.exit, to: c.dest, target: c.target, request: c.sreq, sent: c.args, returned: c.size, in: null, reads: 0 })) })), unreadSubagents: 0, price: codex(s) ? null : { covers: "all", usd: s.cost },
    calls: s.calls.map((c) => ({ key: key(s, c), at: ms(s, c.at), took: Math.round(c.took * 1000), failed: c.failed, exit: c.exit, to: c.dest, target: c.target, request: c.req, sent: c.args, returned: c.size, in: codex(s) || !c.reads ? null : c.in, reads: codex(s) ? 0 : c.reads })),
  };
};
const SLOT = 15 * 60000;
const ORDINALS = [...Array.from({ length: 10 }, (_, i) => 1 + 2 * i), ...Array.from({ length: 71 }, (_, i) => 21 + 4 * i)];
const FIELDS = ["at", "burn", "cached", "known", "requests", "cuts", "active", "sub", "subs"];
const home = (period = "7d") => {
  const since = period === "all" ? null : new Date(2026, 11, { today: 23, "7d": 17, "30d": -6 }[period]).getTime();
  const sessions = SESSIONS.map((s) => {
    const slots = new Map(); let before = null;
    s.reqs.forEach((q) => { const at = ms(s, q.at), k = Math.floor(at / SLOT) * SLOT; if (since !== null && at < since) return; const r = slots.get(k) || slots.set(k, FIELDS.map((f) => f === "at" ? k : 0)).get(k); [q.ctx, q.ctx - q.fresh, q.ctx, 1, q.cut ? 1 : 0, before !== null && at - before <= PAUSE_MS ? at - before : 0].forEach((v, i) => { r[i + 1] += v; }); before = at; });
    const data = story(sid(s)), rows = new Map(), slotOf = (i) => Math.floor(data.requests[i][0] / SLOT) * SLOT;
    const row = (i) => { const k = slotOf(i); return rows.get(k) || rows.set(k, [k, 0, 0, 0, 0, ...CLASSES.map(() => 0), ...CLASSES.map(() => 0)]).get(k); };
    data.requests.forEach((q, i) => q[4].forEach((v, c) => { row(i)[5 + c] += v; }));
    data.iterations.forEach((p) => { row(p.from)[1] += 1; });
    data.calls.forEach((c) => { const r = row(c.request); r[2] += 1; r[3] += c.failed ? 1 : 0; r[4] += 1; r[15 + CLASSES.indexOf(c.to)] += 1; });
    // Subagents join the same slots, like on the server.
    s.subs.forEach((a) => {
      const slotOf = (q) => Math.floor(ms(s, q.at) / SLOT) * SLOT;
      a.reqs.forEach((q, i) => { const k = slotOf(q); if (since !== null && k < since) return; const r = slots.get(k) || slots.set(k, FIELDS.map((f) => f === "at" ? k : 0)).get(k); [[1, q.ctx], [2, q.ctx - q.fresh], [3, q.ctx], [4, 1], [7, q.ctx], [8, i ? 0 : 1]].forEach(([j, v]) => { r[j] += v; }); const f = rows.get(k) || rows.set(k, [k, 0, 0, 0, 0, ...CLASSES.map(() => 0), ...CLASSES.map(() => 0)]).get(k); f[5 + 6] += q.ctx; });
      a.calls.forEach((c) => { const r = rows.get(slotOf(a.reqs[c.sreq])); r[2] += 1; r[3] += c.failed ? 1 : 0; r[4] += 1; r[15 + CLASSES.indexOf(c.dest)] += 1; });
    });
    return { id: sid(s), price: codex(s) ? null : { covers: "all", usd: s.cost }, facts: { calls: true, rows: [...rows.values()].filter((r) => since === null || r[0] >= since) }, name: s.title, project: s.project, client: codex(s) ? "codex" : "claude", review: false, first: ms(s, s.reqs[0].at), last: ms(s, s.reqs.at(-1).at), total: s.reqs.reduce((a, q) => a + q.ctx, 0) + s.subs.reduce((a, x) => a + x.reqs.reduce((b, q) => b + q.ctx, 0), 0), requests: s.reqs.length, peak: s.peak, firstCut: s.reqs.find((q) => q.cut)?.i ?? null, curve: ORDINALS.filter((n) => n <= s.reqs.length).map((n) => s.reqs[n - 1].ctx), slots: [...slots.values()].sort((a, b) => a[0] - b[0]) };
  }).filter((s) => s.slots.length);
  return { now, period, since, slotMs: SLOT, slotFields: FIELDS, ordinals: ORDINALS, sessions, factFields: ["its", "calls", "failed", "judged"], classes: CLASSES, pending: 0, empty: 0, unreadable: 0, roots: 2 };
};
// Like the server: masked text of one call and the number of hidden values.
const callOf = (id, k) => {
  const s = SESSIONS.find((x) => sid(x) === id), c = s && s.all.find((x) => key(s, x) === k);
  if (!c) throw new Error("No such call on the board");
  const t = callText(c), part = (text) => ({ text, hidden: (text.match(/\u2588+/g) || []).length, bytes: text.length, cut: false });
  return { key: k, input: part(t.input), output: part(t.lines.join("\n")) };
};
window.LensFixture = Object.assign(window.LensFixture || {}, { call: async (id, k) => callOf(id, k), story: async (id) => story(id), home: async ({ period } = {}) => home(period) });
})();
