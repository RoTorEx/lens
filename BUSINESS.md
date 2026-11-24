# Business

## Purpose

Lens helps the operator of Claude Code and Codex see which sessions put the most
pressure on the context window and identify concrete sources of large tool output.
Its first milestone implements [VPM-52](https://linear.app/posaas-labs/issue/VPM-52/stage-0-list-sessions-and-per-request-token-growth-from-claude-code).

## Workflows

1. Browse local sessions in the terminal and select one to see its request timeline.
2. Identify the project, request and tool result associated with a jump.
3. Compare a later session after changing the workflow.

A session ID identifies a whole client journal. A numbered request is a distinct
usage sample in that journal. The session detail shows the latest logged model,
and the timeline marks switches between request models. Tool estimates refer
to visible result text. The estimated size of a result can differ from how much
of it entered a request. Tool activity connects the issuing request to the later
request associated with its result. The timeline lists issued calls separately
from the size of incoming tool results.

## Invariants

- The index is derived from read-only local journals. It stores metadata,
  counters and source positions. It contains neither prompts nor tool output.
- A repeated token sample does not create another request. A Claude Code sample
  includes uncached input plus cache reads and cache creation. A Codex sample
  uses the recorded total input and cache-read subset.
- An incomplete last record is eligible when a later refresh sees its newline.
  A replaced or truncated journal is reindexed transactionally.
- Local estimates never replace journal counters. Compaction, model changes
  and missing evidence limit what the remainder can tell the operator.
- A Codex script can refer to multiple named tools. Lens labels those references
  and estimates the wrapper result once.
- The interactive list sorts by the latest recorded model request. Its age
  approximates the time since that request, and its creation date comes from
  the first recorded activity. Lens stores timestamps in UTC and presents
  them in the machine's local time. Project details display one path using
  the local Git root when available. The text list ranks sessions by peak input.
- Display names use client titles or compact first-message previews. Lens
  holds them in memory and preserves client records as read-only sources.
  Claude Code child journals and sidechain events are skipped.

## Decisions

| Value | Meaning | Source |
| --- | --- | --- |
| Seven days | Default rolling report window, based on last recorded activity | Stage 0 use case |
| Thirty days | Minimum real-journal history for initial verification | VPM-52 |
| Under one minute | Target for a complete first import on the operator's Mac | VPM-52 |
| Five sessions | Sample for exact request counter verification across both clients | VPM-52 |
| Six characters | Typical short session ID length in the TUI, extended when needed for unambiguous lookup | Keep more room for the session name |
| Two weeks | Check whether the reports have caused a concrete workflow change before investing further | VPM-52 |

## Stage boundary

Stage 0 is local journal analysis for Claude Code and Codex. Startup prompt
composition, approval timing, launching agents and request interception are
separate capabilities.

## Code map

- src/journal.rs reads and normalizes the client records.
- src/index.rs maintains the derived local index.
- src/detail.rs associates and estimates visible tool results.
- src/main.rs owns the terminal entry point and session list.
- src/titles.rs reads client titles and derives display previews in memory.
- src/tui.rs handles navigation and the layout. Modules under src/tui own the
  session grid and the sectioned reader.
