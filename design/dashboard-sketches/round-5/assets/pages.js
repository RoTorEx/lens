// The overview page and the page that compares the design with the real Lens.
{
const B = (k, t) => `<span class="fitb f-${k}">${t || { yes: "In Lens today", part: "Partly in Lens", calc: "Can be computed", no: "Not in the logs" }[k]}</span>`;
const fig = (h, v, n, img) => `<figure><figcaption>${n}</figcaption><a href="${h}?${v}"><img src="previews/${img}.webp" alt="${n}"></a></figure>`;
if (page === "index") $("#app").innerHTML = `<h1>Lens, round 5</h1><p class="lead">One design, grown from Tabs. The home view comes in three arrangements of the same six charts; the session view is the same in all of them. The data is invented. <a href="fit.html"><u>How this fits the real Lens</u></a></p>
<div class="pan"><h2>Choose a home view</h2><p class="dim">Same charts, same table, same filters. Only what you see first differs.</p><div class="g3">${PAGES.map((p, i) => `<section><h3><a href="${p[1]}">${i + 1}. ${p[2]}</a></h3>${fig(p[1], "view=home", p[3], p[0] + "-home")}<p>${p[4]}</p><p class="dim"><b>Weak spot.</b> ${p[5]}</p></section>`).join("")}</div></div>
<div class="pan"><h2>One session</h2><p class="dim">Iterations sit on one line under the waves. A pause is a dark segment of a fixed size; point at it or tab to it for its length.</p><div class="g3">${[["view=session", "Nine iterations", "session"], ["view=many", "Forty iterations: the line scrolls, the strip above shows the whole session", "many"], ["view=session&top=tree", "The whole session as a tree", "tree-all"], ["view=iteration", "Iteration 5, calls", "calls"], ["view=iteration&tab=ctx", "Iteration 5, context", "ctx"], ["view=iteration&tab=tree", "Iteration 5, tree of 146 calls and four subagents", "tree"], ["view=call", "One call open", "call"], ["view=sub", "A call made by a subagent", "sub"], ["view=home&cum=day&chart=cum&fit=1", "What Lens has, marked on the charts", "marks"]].map(([v, n, i]) => fig("home-2-questions.html", v, n, i)).join("")}</div></div>`;
// what, where, Claude Code, Codex, Lens today
const FIT = [
  ["Home"],
  ["Sessions by calls and tokens", ["yes", "Tokens"], ["yes", "Tokens"], ["part"], "Tokens and requests are indexed. Calls are counted only when a session is opened. Until that changes, the scatter can use requests."],
  ["Running total, tokens by hour", ["yes"], ["yes"], ["yes"], "Hourly totals exist, but per agent, not per session. The filters need them per session."],
  ["Tokens per session", ["yes"], ["yes"], ["yes"], "Total input of every session is already sent to the page."],
  ["How the context fills up", ["yes"], ["yes"], ["yes"], "The curve exists for all agents together. Splitting it by agent is new."],
  ["What the tokens went on", ["calc", "Computable, estimate"], ["calc", "Computable, estimate"], ["part"], "Known for one open session. For the home view it must be stored with each request."],
  ["Table: agent, project, started, worked, compacted, burned", ["yes"], ["yes"], ["yes"], ""],
  ["Table: iterations, calls, failed", ["calc"], ["calc"], ["part"], "Iterations and calls exist per open session. Failures of calls are not on the session page."],
  ["API price", ["part", "Session total only"], ["no"], ["no", "Not read"], "Claude Code writes a total cost in 198 of 221 session logs. No price per iteration or request."],
  ["Session"],
  ["Context waves by destination", ["calc", "Computable, estimate"], ["calc", "Computable, estimate"], ["part"], "Lens draws context by kind of message. Shell, files and the rest come from tool names, which it knows."],
  ["Compacted, before and after", ["yes", "Exact"], ["part", "From nearby requests"], ["yes"], "Lens compares the requests on both sides. Claude Code also logs exact sizes, which Lens does not read yet."],
  ["Iterations and pauses", ["yes"], ["yes"], ["yes"], "Lens already uses the same limit: a pause is more than 15 minutes."],
  ["Who started an iteration", ["calc", "In the logs"], ["part", "Not verified"], ["part"], "Claude Code names a person, a finished task or another session. Codex has a field for it; its values were not checked."],
  ["Finished, stopped, asked you", ["part", "Partly logged"], ["part", "Partly logged"], ["no", "Not read"], "Stopped is logged by both. A question is logged only when the agent uses its question form, otherwise it is a guess."],
  ["The agent's answer in words", ["calc", "In the logs"], ["calc", "In the logs"], ["no", "Not read"], "Private text. Read it only when the iteration is opened and never store it."],
  ["Call: tool, size, place in the context", ["yes", "Estimate"], ["yes", "Estimate"], ["yes"], ""],
  ["Call: how long it took", ["calc", "From two times"], ["yes", "Logged"], ["part", "In Timing"], "For Claude Code it includes waiting for your permission."],
  ["Call: failed", ["yes", "Yes or no"], ["yes", "With exit code"], ["part", "In Timing"], "Claude Code does not log an exit code."],
  ["Call: input and output", ["calc", "In the logs"], ["calc", "In the logs"], ["no", "Not shown"], "Lens promises never to store them. Reading one call when you open it keeps that promise. Likely keys must be hidden."],
  ["Tree"],
  ["Prompt → request → call", ["yes", "Logged"], ["part", "By order"], ["yes"], "Claude Code ties each call to its request. Codex ties a call to the iteration; the request comes from the order in the log."],
  ["Calls sent together", ["yes", "Logged"], ["no"], ["yes", "For Claude Code"], "Only Claude Code shows which calls one request sent. The design draws no frames for Codex."],
  ["Call → subagent and its calls", ["yes", "Logged"], ["part", "Logged, rare"], ["no", "Skipped"], "All 122 Claude Code subagent logs with a call id match a call. Codex names the parent; only one such session was found in the last 400 logs."],
  ["Codex script → command", ["no", "Does not apply"], ["no"], ["no"], "28,493 commands and tool runs checked, none names the script that ran it. The tree lists them in order without a parent."],
  ["Tokens of subagents", ["yes", "Logged"], ["yes", "Logged"], ["no", "Skipped"], "Lens leaves them out of every total. In your Claude Code logs they are 2.9% of all input, and up to 78% in one session."],
];
const STEPS = [
  ["The iteration line.", "Named compactions, equal pause segments and scrolling on the chart Lens already has. No new data."],
  ["The new home view with what is ready.", "Running total, hours, tokens per session, the context curve, and the scatter by requests. The one change to the data: hours per session."],
  ["Calls, failures and iterations in the index.", "They fill the table columns and turn the scatter to calls."],
  ["The call list with time and errors, then one open call.", "Input and output are read on opening and never stored. Hiding likely keys comes in the same step, not later."],
  ["The tree without subagents.", "Prompt, requests and calls, with the honest Codex version."],
  ["Subagents.", "Read their logs, add them to the tree and to the totals. Every total will grow, so the page should say so once."],
  ["What the tokens went on, for all sessions.", "Store the split with each request. The largest change to the index, so it comes late."],
  ["API price for Claude Code.", "A session total only. Codex stays “not logged”."],
];
if (page === "fit") $("#app").innerHTML = `<h1>How this fits the real Lens</h1><p class="lead">Checked against the Lens code and against field names in your local logs. No contents were printed or copied. Numbers come from the logs on this Mac on 23 December 2026.</p>
<div class="pan"><h2>Every chart and field</h2><p class="dim">The first two columns say what the logs hold. The third says what Lens does with it now.</p><table class="ft"><thead><tr><th>In the design</th><th>Claude Code logs</th><th>Codex logs</th><th>Lens today</th><th>What to know</th></tr></thead><tbody>${FIT.map((r) => r.length === 1 ? `<tr class="gr"><td colspan="5">${r[0]}</td></tr>` : `<tr><td>${r[0]}</td>${[1, 2, 3].map((i) => `<td>${B(r[i][0], r[i][1] || (i < 3 && r[i][0] === "yes" ? "In the logs" : ""))}</td>`).join("")}<td>${r[4]}</td></tr>`).join("")}</tbody></table><p class="dim" style="margin-top:12px">Lens also reads Qwen, Kimi, Gemini and Antigravity. Their logs were not checked for this design.</p></div>
<div class="pan"><h2>Build order</h2><p class="dim">Each step is useful on its own and can be released alone.</p><ol class="so">${STEPS.map(([a, b]) => `<li><b>${a}</b> ${b}</li>`).join("")}</ol></div>`;
}
