# Lens web dashboard — design plan

Give the operator a local browser page that shows which sessions pressure the
context window and explains one session at a glance, replacing hard-to-read
terminal views for analysis.

**Updated** 29 November 2026

**Next** Review the beta candidate before the 0.4.0 release. The
[dashboard task](../tasks/20261129T110416.819Z--lens-beta-dashboard.md)
records its data contract and acceptance cases.

| Status | Step | Result or next check |
| --- | --- | --- |
| Verified | Design bootstrap | Frameground board in `dashboard/`, tokens in DESIGN.md with light and dark themes, `make design` and `make check-design`. |
| Verified | Sessions → Session proposal | Accepted by the operator on 28 November 2026. |
| Done | `lens watch` serves the dashboard | Loopback server with embedded board components and live index data. Checked on 658 real sessions from seven days and a 777-request session; an integration test covers pages, API, Host check and redaction. Daily operator use is still due. |
| Done | Data integrity | Claude requests rebuilt from snapshots, images and thinking sized, estimates calibrated, Codex reasoning and replacement history counted. Median unexplained share of peak input 38% → 5% on 30 real sessions, reviewed with a Codex adviser. |
| Done | Session iterations | Served by `lens watch`: iteration bands, compaction resets, a /context-style panel and the iteration tree, from API version 2. Checked on a real 777-request Claude session and a 3614-request Codex session. Open questions are in [TASK.md](../TASK.md). |
| Planned | Live refresh | Decide whether journal growth should update an open page without Refresh. |
| Verified | Sessions → Context → Timing | The packaged renderer and all six production board frames passed the browser workflows in both themes. |

## Decisions

- **Stack.** Dependency-free HTML and JavaScript from the board, compiled into
  the binary and served with `tiny_http`. The board and the product share
  `tokens.css`, `components.css` and `lens.js`. The fixture and the beta
  proposal are board-only.
- **Command.** `lens watch` takes no options, starts the server and prints
  the link; filters live in the browser. `lens` with no command keeps the
  terminal viewer.
- **Prompt previews.** Sent only to the loopback page, as accepted with the
  design. The server checks the Host header and sends no cross-origin headers.
- **List data.** Index data only. Real use showed hundreds of sessions per
  week, so per-session tool attribution waits until a session is opened.
- **Composition.** See [BUSINESS.md](../BUSINESS.md#dashboard) for snapshot
  and journal-order provenance, separate tool estimates and the signed
  remainder.
- **Timing.** The backend provides the same linked evidence as Time. The
  browser draws the observed intervals and points in source lanes.

## Board

Run `make design` and open the [dashboard canvas](http://127.0.0.1:5176/p/dashboard).
Open the [production renderer with synthetic data](http://127.0.0.1:5176/frames/dashboard/sessions.html)
to exercise the full list-to-evidence flow in one browser tab.

| Frame | Shows |
| --- | --- |
| [Sessions](dashboard/sessions.html) | Search, period, client, sortable queue, automated-review filter and focus restoration |
| [Context](dashboard/session.html) | Stepped input, selected change, linked tool evidence, composition and newest-first iterations |
| [Timing](dashboard/session-timing.html) | Source lanes, measured intervals, hooks, event list and separate launch timing |
| sessions-dark, session-dark, session-timing-dark | The same pages in the dark theme |
| beta-sessions, beta-context, beta-timing and their dark variants | The reviewed proposal retained for visual reference |

[PROJECT.md](dashboard/PROJECT.md) lists the interactions and the mapping from
each figure to Lens data.
