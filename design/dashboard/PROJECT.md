# Lens dashboard

A proposed local web dashboard for Lens (`lens serve`, loopback only). It
replaces reading context growth in the terminal with two linked pages:

1. **Sessions** — every indexed Claude Code and Codex session in a period,
   with its headline metadata, a peak-input overview chart and a sortable
   table. A row or a chart point opens the session.
2. **Session** — one journal explained: headline figures, context growth per
   request, the composition of the selected request as a donut, and the
   whole session as a call tree (session → turn → request → tool result)
   sized by contributed tokens.

The board is a proposal. The data is a deterministic synthetic fixture in
`lens.js` shaped like the Lens index; no real prompts, paths or tool output
are stored here.

## Frames

| Frame | State |
| --- | --- |
| sessions | Light theme, last 7 days, sorted by recent activity |
| sessions-dark | The same in the dark theme |
| session | Light theme, the largest session with the peak request selected |
| session-dark | The same in the dark theme |

Every frame is interactive. On Sessions: search, period, client and sort
controls; hover the scatter; click a row or point to open the session. On
Session: hover or click the growth chart to select a request, hover the
donut, hover and click the call tree to zoom (breadcrumb or Esc to go up),
switch the tree to **By tool**, and use the theme toggle. Query parameters:
`?theme=light|dark`, `?id=<session>`, `?state=empty` on Sessions.

## Data mapping

| Shown | Lens source |
| --- | --- |
| Peak input, delta, request count, compactions | Provider usage samples in the index |
| Startup context | Startup categories of the first request (Codex estimates; Claude native report when captured) |
| Tool results, attachments | Visible-text estimates of linked results (`~`) |
| Conversation | Prompt and assistant text estimates |
| Unattributed | Signed difference between the reported rise and linked estimates; negative values are listed, not drawn |
| Cache share, input processed | Cache-read share of eligible input; sum of recorded input |
| Wall time, waiting | Recording timing and verified permission waits, when a recording exists |
