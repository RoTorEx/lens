// Invented sessions. A small simulation replays each request, so every total on every page adds up.
// Burned = input tokens the model read on each request, cached re-reads included.
const DESTS = {
  shell:   { name: "Shell",   size: 2300, targets: ["npm", "git", "rg", "sed", "cat"] },
  files:   { name: "Files",   size: 3000, targets: ["queue.ts", "schema.json", "App.tsx", "sync.test.ts", "README.md"] },
  browser: { name: "Browser", size: 1100, targets: ["screenshot", "read page", "click"] },
  github:  { name: "GitHub",  size: 3600, targets: ["pull request", "job log", "issue"] },
  linear:  { name: "Linear",  size: 3200, targets: ["get issue", "search issues"] },
  web:     { name: "Web",     size: 2600, targets: ["search", "fetch page"] },
};
const OTHER = {
  start: { name: "Instructions and tool list" },
  chat:  { name: "Conversation and thinking" },
  gap:   { name: "Not explained" },
};
const CAUSES = { ...DESTS, ...OTHER };
const NOW = 14 * 60 + 20;
// [project, agent, title, days ago, steps]; step = [start "h:mm", minutes, requests, prompt, {destination: calls}]
const SPEC = [
  ["orchard", "Claude Code", "Harvest log works offline", 0, [
    ["9:10", 24, 38, "Keep new entries on the phone when there is no connection", { shell: 26, files: 14, linear: 2 }],
    ["9:52", 41, 64, "Send the queue when the connection returns", { shell: 58, files: 16, web: 2 }],
    ["11:05", 33, 52, "Entries arrive twice after a dropped connection. Find out why", { shell: 49, files: 9, browser: 8 }],
    ["13:38", 41, 46, "Show how many entries are waiting to send", { shell: 25, files: 11, browser: 18 }]]],
  ["tidepool", "Codex", "Import tide tables", 0, [
    ["10:30", 18, 24, "Read the new table format and list what changed", { shell: 27, web: 6 }],
    ["11:20", 46, 71, "Write the importer and test it on last year's tables", { shell: 84 }],
    ["13:50", 29, 33, "Two stations are missing. Check the station names", { shell: 38 }]]],
  ["lantern", "Codex", "New config format", 0, [
    ["10:05", 32, 45, "Move the config to the new format, keep the old one readable", { shell: 52 }],
    ["11:10", 22, 28, "Add a warning for old keys", { shell: 31 }]]],
  ["orchard", "Claude Code", "Faster start on old phones", 0, [
    ["12:02", 27, 34, "The first screen takes four seconds. Measure what is slow", { shell: 22, files: 8, browser: 12 }],
    ["12:40", 19, 22, "Load the map only when it is opened", { shell: 14, files: 9 }]]],
  ["lantern", "Claude Code", "Review open pull requests", 0, [
    ["9:25", 16, 21, "Go through the open pull requests and tell me what blocks each one", { github: 19, shell: 6 }],
    ["13:05", 11, 12, "Did the checks pass now?", { github: 9, shell: 3 }]]],
  ["tidepool", "Kimi Code", "Translate the settings screen", 0, [
    ["11:40", 9, 11, "Translate the settings screen into Polish", { files: 9, shell: 3 }]]],
  ["orchard", "Claude Code", "Weekly export to spreadsheet", 1, [
    ["10:00", 50, 82, "Export the week as a spreadsheet", { shell: 66, files: 18, browser: 14 }],
    ["12:10", 37, 58, "Totals are off by one day, fix it", { shell: 55, files: 9 }]]],
  ["lantern", "Codex", "Upgrade the build tools", 1, [["14:00", 65, 96, "Upgrade the build tools and fix what breaks", { shell: 118 }]]],
  ["tidepool", "Claude Code", "Map of stations", 2, [["9:40", 70, 118, "Draw the stations on a map", { shell: 60, files: 28, browser: 52, web: 6 }]]],
  ["orchard", "Codex", "Photo upload fails", 5, [["15:10", 44, 66, "Photo upload fails on large files", { shell: 79 }]]],
  ["lantern", "Claude Code", "Plan the next release", 6, [["11:00", 26, 30, "Collect what is ready for the next release", { linear: 18, github: 15, shell: 5 }]]],
];
let seed = 7;
const rnd = () => (seed = (seed * 16807) % 2147483647) / 2147483647;
const mins = (t) => { const [h, m] = t.split(":"); return h * 60 + +m; };
const SESSIONS = SPEC.map(([project, agent, title, day, steps], id) => {
  const start = agent === "Claude Code" ? 46000 : agent === "Codex" ? 16000 : 21000;
  const first = () => ({ start, chat: 1500 });
  let held = first(), incoming = [];
  const s = { id, project, agent, title, day, steps: [], requests: [], calls: [] };
  steps.forEach(([at, dur, n, prompt, want], si) => {
    const step = { i: si, at: mins(at), dur, prompt, requests: [], calls: [], cuts: [] };
    const queue = Object.entries(want).flatMap(([d, k]) => Array(k).fill(d)).map((d) => [rnd(), d]).sort((a, b) => a[0] - b[0]).map((x) => x[1]);
    held.chat += 600;
    for (let r = 0; r < n; r++) {
      incoming.forEach((c) => { const k = c.dest + "|" + c.target; held[k] = (held[k] || 0) + c.tokens; });
      held.chat += 280 + rnd() * 500; held.gap = (held.gap || 0) + 120 + rnd() * 160;
      let ctx = Object.values(held).reduce((a, b) => a + b, 0), compact = false;
      if (ctx > (agent === "Codex" ? 200000 : 270000)) {
        const from = ctx; held = first(); held.chat += 14000; compact = true;
        ctx = Object.values(held).reduce((a, b) => a + b, 0); step.cuts.push({ from, to: ctx });
      }
      const take = Math.ceil(queue.length / (n - r)), calls = queue.splice(0, take).map((dest) => {
        const T = DESTS[dest].targets, target = T[Math.floor(rnd() ** 1.7 * T.length)];
        return { dest, target, tokens: Math.round(DESTS[dest].size * (0.15 + rnd() ** 3 * 3.6)), at: step.at + (dur * r) / n, step: si, s };
      });
      const q = { at: step.at + (dur * r) / n, ctx, held: { ...held }, calls, compact, step: si };
      step.requests.push(q); step.calls.push(...calls); s.requests.push(q); s.calls.push(...calls); incoming = calls;
    }
    s.steps.push(step);
  });
  const last = s.steps.at(-1); s.end = last.at + last.dur; s.start = s.steps[0].at;
  s.live = day === 0 && NOW - s.end < 5;
  return s;
});
