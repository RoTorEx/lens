// Invented sessions, shared by all five sketches. A small simulation replays every request, so totals agree everywhere.
// Shapes follow what Lens reads from session logs: request counters, prompts, calls with estimated result sizes, cleanups.
const DEST = { shell: "Shell", files: "Files", browser: "Browser", github: "GitHub", linear: "Linear", web: "Web" };
const REST = { start: "Instructions and tools", chat: "Messages and thinking", gap: "Not explained" };
const CAUSE = { ...DEST, ...REST };
const SIZE = { shell: 1900, files: 2900, browser: 1200, github: 3300, linear: 2900, web: 2500 };
const TARGET = {
  shell: ["npm", "git", "rg", "sed", "cat", "node", "ls", "curl"], browser: ["screenshot", "read page", "click", "console"],
  github: ["get pull request", "job log", "list pull requests", "get issue"], linear: ["get issue", "search issues", "list comments"], web: ["search", "fetch page"],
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
  ["lantern", "o", "Review open pull requests", 0, "9:25 16 21 g19 s6 | Go through the open pull requests and tell me what blocks each one", "13:05 11 12 g9 s3 | Did the checks pass now?"],
  ["atlas", "h", "Fix broken links in the guide", 0, "11:40 9 14 f9 s6 | Find links that lead nowhere and fix them"],
  ["ferry", "c", "Round prices the same way everywhere", 0, "8:35 21 31 s36 | Prices differ by a cent between the list and the receipt"],
  ["orchard", "o", "Rewrite the sync engine", 1, "8:40 38 62 s48 f26 | Read the sync code and write down how it works today", "9:25 47 78 s74 f21 | Split sending and receiving into two parts", "10:20 41 66 s69 f12 | Make the tests pass again", "11:15 33 49 s44 f14 w4 | Handle two phones editing the same entry", "13:30 52 81 s83 f17 | Old entries must still load. Add a migration", "14:35 36 54 s51 f8 b11 | Try it in the browser with a slow connection", "15:20 28 41 s39 f9 | The migration skips empty notes, fix it", "16:05 31 47 s46 f7 g3 | Split the change into three pull requests", "16:50 14 19 g14 s9 | Answer the review comments"],
  ["lantern", "c", "Upgrade the build tools", 1, "14:00 65 98 s121 | Upgrade the build tools and fix what breaks"],
  ["orchard", "o", "Weekly export to spreadsheet", 1, "10:00 50 82 s66 f18 b14 | Export the week as a spreadsheet", "12:10 37 58 s55 f9 | Totals are off by one day, fix it"],
  ["tidepool", "f", "Explain the tide formula", 1, "9:05 12 9 f6 w3 | Explain how the high tide time is calculated"],
  ["ferry", "o", "Booking confirmation email", 1, "11:30 34 45 s31 f13 b7 | Send a confirmation email after a booking", "13:10 18 24 s19 f5 | Add the boarding time to the email"],
  ["atlas", "h", "Rename the settings chapter", 1, "17:20 6 8 f7 s2 | Rename the settings chapter and update the links"],
  ["ferry", "c", "Timetable for the holidays", 1, "15:40 27 38 s45 | Add the holiday timetable from the spreadsheet"],
  ["tidepool", "o", "Map of stations", 2, "9:40 57 98 s50 f24 b46 w6 | Draw the stations on a map", "11:15 24 36 s16 f7 b22 | Group stations that are too close to each other"],
  ["lantern", "o", "Find the slow command", 2, "10:10 41 60 s67 f8 | The list command takes three seconds. Find out where the time goes", "13:45 22 31 s33 f5 | Read the index once, not per file"],
  ["orchard", "c", "Clean up unused code", 2, "14:20 38 55 s68 | Find code nobody calls and remove it"],
  ["ferry", "o", "Sold out boats still show seats", 2, "9:00 29 43 s34 f11 l3 | A sold out boat still shows free seats", "15:10 17 22 s18 f4 b6 | Check it on the real timetable"],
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
  ["orchard", "c", "Move photos to new storage", 6, "13:40 61 92 s112 | Copy the photos to the new storage and compare the counts", "15:30 24 33 s38 | Remove the old upload path"],
  ["tidepool", "o", "Wrong time zone in alerts", 6, "9:45 32 48 s39 f12 | Alerts arrive one hour late in winter"],
  ["ferry", "c", "Load test the booking page", 6, "10:30 39 53 s64 | See how many bookings per minute the page can take"],
  ["atlas", "f", "Rewrite the first chapter", 6, "14:10 22 19 f14 w4 | Rewrite the first chapter for people who never used it"],
  ["lantern", "o", "Install script for Linux", 6, "16:00 28 41 s43 f6 w5 | Write an install script for Linux"],
];
let seed = 11;
const rnd = () => (seed = (seed * 16807) % 2147483647) / 2147483647;
const LETTER = { s: "shell", f: "files", b: "browser", g: "github", l: "linear", w: "web" };
const KEYS = Object.keys(CAUSE), DK = Object.keys(DEST);
const SESSIONS = SPEC.map(([project, m, title, day, ...lines], id) => {
  const [agent, model] = MODEL[m], codex = m === "c", start = codex ? 16200 : 45800;
  const s = { id, project, agent, model, title, day, prompts: [], reqs: [], calls: [] };
  let live = [], incoming = [], chat = 0, gap = 0, prev = 0, lastAt = null;
  lines.forEach((line, pi) => {
    const [head, text] = line.split(" | "), [t, dur, n, ...want] = head.split(" "), [h, mi] = t.split(":"), at = h * 60 + +mi, N = +n;
    const p = { i: pi, at, dur: +dur, text, from: s.reqs.length, calls: [], pause: lastAt === null ? 0 : at - lastAt };
    const queue = want.flatMap((w) => Array(+w.slice(1)).fill(LETTER[w[0]])).map((d) => [rnd(), d]).sort((a, b) => a[0] - b[0]).map((x) => x[1]);
    chat += 700;
    for (let r = 0; r < N; r++) {
      const i = s.reqs.length;
      incoming.forEach((c) => { c.in = i; live.push(c); });
      gap += Math.round(90 + rnd() * 190);
      const size = () => start + chat + gap + live.reduce((a, c) => a + c.size, 0);
      let ctx = size(), cut = null;
      if (ctx > (codex ? 225000 : 290000)) { cut = ctx; live = []; chat = 15000; gap = 900; ctx = size(); }
      const by = { start, chat, gap }; live.forEach((c) => { by[c.dest] = (by[c.dest] || 0) + c.size; c.reads++; });
      const cold = !i || cut || (r === 0 && p.pause > 60), out = Math.round(120 + rnd() ** 3 * 1900), when = at + (dur * r) / N;
      const q = { i, p: pi, at: when, ctx, by, cut, fresh: cold ? ctx : Math.max(ctx - prev, 0), out, calls: [] };
      incoming = queue.splice(0, Math.ceil(queue.length / (N - r))).map((dest) => {
        const T = dest === "files" ? FILES[project] : TARGET[dest], target = T[Math.floor(rnd() ** 1.8 * T.length)];
        return { s: id, n: 0, dest, target, req: i, p: pi, at: when, args: Math.round(40 + rnd() ** 4 * 900), size: Math.round(SIZE[dest] * (0.08 + rnd() ** 4 * 4.4) * (target === "npm" ? 1.5 : 1)), reads: 0 };
      });
      q.calls = incoming; incoming.forEach((c) => { c.n = s.calls.push(c); p.calls.push(c); chat += c.args; });
      chat += Math.round(out * 0.6 + 60); prev = ctx; s.reqs.push(q);
    }
    p.to = s.reqs.length - 1; lastAt = at + +dur; s.prompts.push(p);
  });
  const add = (a, f) => a.reduce((x, y) => x + f(y), 0);
  s.start = s.prompts[0].at; s.end = lastAt; s.live = !day && NOW - lastAt < 5;
  s.burn = add(s.reqs, (r) => r.ctx); s.fresh = add(s.reqs, (r) => r.fresh); s.out = add(s.reqs, (r) => r.out);
  s.peak = Math.max(...s.reqs.map((r) => r.cut || r.ctx)); s.cuts = s.reqs.filter((r) => r.cut).length; s.active = add(s.prompts, (p) => p.dur);
  s.by = {}; s.reqs.forEach((r) => KEYS.forEach((k) => { if (r.by[k]) s.by[k] = (s.by[k] || 0) + r.by[k]; }));
  s.count = {}; const T = {};
  s.calls.forEach((c) => { c.burn = c.size * c.reads; s.count[c.dest] = (s.count[c.dest] || 0) + 1; const t = T[c.dest + "|" + c.target] ||= { key: c.dest + "|" + c.target, dest: c.dest, target: c.target, n: 0, size: 0, burn: 0 }; t.n++; t.size += c.size; t.burn += c.burn; });
  s.targets = Object.values(T).sort((a, b) => b.burn - a.burn);
  s.prompts.forEach((p) => { const R = s.reqs.slice(p.from, p.to + 1); p.burn = add(R, (r) => r.ctx); p.fresh = add(R, (r) => r.fresh); p.out = add(R, (r) => r.out); p.cuts = R.filter((r) => r.cut); p.open = R[0].ctx; p.close = R.at(-1).ctx; p.by = {}; p.count = {}; R.forEach((r) => KEYS.forEach((k) => { if (r.by[k]) p.by[k] = (p.by[k] || 0) + r.by[k]; })); p.calls.forEach((c) => (p.count[c.dest] = (p.count[c.dest] || 0) + 1)); });
  // Plain-language reasons to open a session, strongest first.
  const notes = [], pc = (v) => Math.round((v / s.burn) * 100) + "%", big = s.targets[0], file = s.targets.filter((t) => t.dest === "files").sort((a, b) => b.n - a.n)[0], cold = s.prompts.find((p) => p.pause > 60), heavy = [...s.prompts].sort((a, b) => b.burn - a.burn)[0];
  if (s.cuts > 1) notes.push(`Context filled up ${s.cuts} times`);
  if (big && big.burn / s.burn > 0.13) notes.push(`${big.target} output is ${pc(big.burn)} of the burn`);
  if (cold && s.reqs[cold.from].fresh > 90000) notes.push(`${Math.round(s.reqs[cold.from].fresh / 1000)}k sent again after a pause`);
  if (file && file.n > 4) notes.push(`Opened ${file.target} ${file.n} times`);
  if (s.by.start / s.burn > 0.5) notes.push(`Instructions are ${pc(s.by.start)} of the burn`);
  if (s.prompts.length > 2 && heavy.burn / s.burn > 0.35) notes.push(`One prompt took ${pc(heavy.burn)}`);
  s.notes = notes.length ? notes : [`${DEST[big.dest]} results are ${pc(s.by[big.dest])} of the burn`];
  return s;
});
