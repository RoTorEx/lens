# Lens web dashboard — design plan

Give the operator a local browser page that shows which sessions pressure the
context window and explains one session at a glance, replacing hard-to-read
terminal views for analysis.

**Updated** 29 November 2026

**Next** Draw and review the remaining beta dashboard states from the
[dashboard task](../tasks/20261129T110416.819Z--lens-beta-dashboard.md).

| Status | Step | Result or next check |
| --- | --- | --- |
| Verified | Design bootstrap | Frameground board in `dashboard/`, tokens in DESIGN.md with light and dark themes, `make design` and `make check-design`. |
| Verified | Sessions → Session proposal | Accepted by the operator on 28 November 2026. |
| Done | `lens watch` serves the dashboard | Loopback server with embedded board components and live index data. Checked on 658 real sessions from seven days and a 777-request session; an integration test covers pages, API, Host check and redaction. Daily operator use is still due. |
| Done | Data integrity | Claude requests rebuilt from snapshots, images and thinking sized, estimates calibrated, Codex reasoning and replacement history counted. Median unexplained share of peak input 38% → 5% on 30 real sessions, reviewed with a Codex adviser. |
| Done | Session iterations | Served by `lens watch`: iteration bands, compaction resets, a /context-style panel and the iteration tree, from API version 2. Checked on a real 777-request Claude session and a 3614-request Codex session. Open questions are in [TASK.md](../TASK.md). |
| Planned | States pass | Very long sessions in the call tree, Codex sessions with many automated reviews, model switches, sessions without prompts. |
| Planned | Further views | Decide which of Time (approvals, slow tools, hooks), Baselines and Weekly review move from the terminal viewer. |
| Planned | Live refresh | Decide whether journal growth should update an open page without Refresh. |

## Decisions

- **Stack.** Dependency-free HTML and JavaScript from the board, compiled into
  the binary and served with `tiny_http`. The board and the product share
  `tokens.css`, `components.css` and `lens.js`; only `fixture.js` is
  board-only.
- **Command.** `lens watch` takes no options, starts the server and prints
  the link; filters live in the browser. `lens` with no command keeps the
  terminal viewer.
- **Prompt previews.** Sent only to the loopback page, as accepted with the
  design. The server checks the Host header and sends no cross-origin headers.
- **List data.** Index data only. Real use showed hundreds of sessions per
  week, so per-session tool attribution waits until a session is opened. The
  board's "What fills the peaks" donut became a Projects card.
- **Composition.** See [BUSINESS.md](../BUSINESS.md#dashboard) for snapshot
  and journal-order provenance, separate tool estimates and the signed
  remainder.
- **Timing.** The backend provides the same linked evidence as Time. The
  dashboard task owns its placement and presentation.

## Board

| Frame | Shows |
| --- | --- |
| [sessions](dashboard/sessions.html) | Period, client and search filters, six headline figures, peak scatter with the 150k threshold, projects, sortable table |
| [session](dashboard/session.html) | Headline figures, context growth with peak, largest rise and compaction, donut for the selected request, call tree and By tool view, request detail, largest rises |
| sessions-dark, session-dark | The same pages in the dark theme |

[PROJECT.md](dashboard/PROJECT.md) lists the interactions and the mapping from
each figure to Lens data.
