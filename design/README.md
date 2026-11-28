# Lens web dashboard — design plan

Give the operator a local browser page that shows which sessions pressure the
context window and explains one session at a glance, replacing hard-to-read
terminal views for analysis.

**Updated** 28 November 2026

**Next** Review the four frames on the board (`make design`) and settle the
open decisions below.

| Status | Step | Result or next check |
| --- | --- | --- |
| Done | Design bootstrap | Frameground board in `dashboard/`, tokens in DESIGN.md with light and dark themes, `make design` and `make check-design`. |
| Done | First proposal: Sessions → Session | Four interactive frames on synthetic data: session list with peak scatter and peak composition; session with growth chart, donut, call tree and request detail. |
| Planned | Operator review | Accept or revise the layout and the open decisions. Implementation waits for acceptance. |
| Planned | States pass | Indexing and stale index, refresh with a moved selection, Codex without a native startup report, model switch, several compactions, no recording, very long sessions. |
| Planned | Further views | Decide which of Time (approvals, slow tools, hooks), Baselines and Weekly review join the first release. |
| Planned | Data contract | JSON for the list, one session and its tree, derived from the existing index; record it in `business/*`. |
| Planned | `lens serve` implementation | Loopback-only server with embedded assets, then acceptance on real journals of both clients. |

## Open decisions

1. **Stack.** Recommended: keep the prototype's dependency-free HTML/JS and
   serve it from the binary with the existing `tiny_http`, so the board and
   the product share components. Alternative: a frontend framework and a
   build step.
2. **Prompt previews in the browser.** Lens holds display names and previews
   in memory only. Serving them to a loopback page keeps that invariant, but
   it is a new consumer and needs an explicit yes.
3. **Call tree width.** Now: everything the session added, so compacted
   context still counts. Alternative: only the segment that holds the
   selected request, which matches the donut exactly.
4. **Negative unattributed.** Now listed in request detail, not drawn. Decide
   whether the tree or donut should show it.
5. **Refresh.** A manual Refresh button, or a live update when a journal
   grows.
6. **Terminal.** Whether `lens watch` keeps its analysis views once the
   dashboard exists.

## Board

| Frame | Shows |
| --- | --- |
| [sessions](dashboard/sessions.html) | Period, client and search filters, six headline figures, peak scatter with the 150k threshold, composition of all peaks, sortable table |
| [session](dashboard/session.html) | Headline figures, context growth with peak, largest rise and compaction, donut for the selected request, call tree and By tool view, request detail, largest rises |
| sessions-dark, session-dark | The same pages in the dark theme |

[PROJECT.md](dashboard/PROJECT.md) lists the interactions and the mapping from
each figure to Lens data.
