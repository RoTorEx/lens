---
version: beta
name: Lens dashboard
description: Local web dashboard for coding-agent session analytics. Dense, calm, evidence-first.
colors:
  canvas: '#f5f6f7'
  surface: '#ffffff'
  sunken: '#f0f2f3'
  hover: '#eef1f3'
  selected: '#e6f0fc'
  border: '#e3e6e8'
  borderStrong: '#cfd4d8'
  ink: '#191c1f'
  inkSecondary: '#4f5a62'
  inkMuted: '#69737b'
  onSeries: '#101214'
  accent: '#2370cd'
  accentSoft: '#e6f0fc'
  focus: '#338ced'
  series1: '#257de0'
  series2: '#f47230'
  series3: '#00b894'
  series4: '#f2a600'
  series5: '#ee7fac'
  series6: '#008a17'
  series7: '#6a4ce2'
  structure1: '#e4e8eb'
  structure2: '#d3d9de'
  hatch: '#8c969e'
  chartGrid: '#eceef0'
  chartAxis: '#c4cacf'
  chartArea: '#257de01f'
  statusWarning: '#fbb315'
  statusCritical: '#dc3c3d'
  tooltip: '#191c1f'
  onTooltip: '#f2f4f5'
  tooltipMuted: '#a9b1b8'
  bad: '#b3261e'
  good: '#0a7a2a'
dark:
  canvas: '#111315'
  surface: '#191b1e'
  sunken: '#151719'
  hover: '#202327'
  selected: '#1b2a3d'
  border: '#2a2e33'
  borderStrong: '#3a3f45'
  ink: '#eceef0'
  inkSecondary: '#a9b1b8'
  inkMuted: '#868f97'
  onSeries: '#101214'
  accent: '#519ced'
  accentSoft: '#1b2a3d'
  focus: '#519ced'
  series1: '#338ced'
  series2: '#e76624'
  series3: '#00a888'
  series4: '#d28e05'
  series5: '#e24d8b'
  series6: '#0aac23'
  series7: '#9887ef'
  structure1: '#2a2e33'
  structure2: '#363b41'
  hatch: '#6b747c'
  chartGrid: '#24272b'
  chartAxis: '#3a3f45'
  chartArea: '#338ced26'
  statusWarning: '#fbb315'
  statusCritical: '#dc3c3d'
  tooltip: '#eceef0'
  onTooltip: '#191b1e'
  tooltipMuted: '#4f5a62'
  bad: '#ff8a80'
  good: '#4fcf6b'
font:
  sans: '-apple-system, BlinkMacSystemFont, "Inter", "Segoe UI", sans-serif'
  mono: 'ui-monospace, "SF Mono", "JetBrains Mono", Menlo, monospace'
text:
  xs: 11px
  sm: 12px
  md: 13px
  base: 14px
  lg: 15px
  xl: 20px
  xxl: 26px
weight:
  regular: 400
  medium: 500
  semibold: 600
rounded:
  xs: 2px
  sm: 4px
  md: 6px
  lg: 10px
  pill: 999px
spacing:
  1: 4px
  2: 8px
  3: 12px
  4: 16px
  5: 20px
  6: 24px
  8: 32px
shadow:
  popover: '0 8px 24px rgb(0 0 0 / 0.18)'
motion:
  fast: 120ms
  base: 180ms
  ease: cubic-bezier(0.2, 0, 0, 1)
---

# Lens dashboard design system

## Product frame

A local, single-operator analytics page served by `lens watch` on loopback. It
answers two questions: which sessions put pressure on the context window,
and what inside one session produced that pressure. The operator reads it on
a desktop display; the target frame width is 1440px. The page follows the
system theme and offers a light/dark toggle.

## Colour

- Neutrals carry the interface. Accent blue marks interactive state and the
  selected request; it is never a data category.
- `series1`–`series4` are the first four slots of the validated reference
  categorical palette, light and dark steps selected separately and checked
  against both surfaces. Order is fixed:
  1. Start of segment (first request, or first request after a compaction)
  2. Tool results (visible text estimates)
  3. Assistant output (reported output of earlier requests)
  4. Attachments (results with images or documents)
- Unattributed growth is not a category colour. It is a hatched neutral
  (`hatch` on `structure1`) because it is a measurement gap, not a source.
- Clients keep fixed colours wherever they are compared. Codex uses `series1`
  (blue), Claude Code `series2` (orange), Qwen Code `series3` (teal)
  and Kimi Code `series7` (purple).
- `structure1`/`structure2` fill non-leaf nodes in the call tree (session,
  turn, request).
- Status colours are reserved for warnings and failures (a failed check, a
  denied approval, a failed refresh). They always appear with an icon or
  glyph and a label. The global 150k inspection threshold is retired.
- Overview and Summary: activity bars stack by client colour; single-series
  distributions use neutral `inkMuted` rows, never a client colour. The
  typical-input curve and per-iteration input use `series1` like reported
  input. The cold-start daily median is an `ink` line; Harness launches and
  the recommended length are labelled dashed `inkSecondary` markers.
- Timing marks: points `inkSecondary`, intervals `series1`, waits and host
  responses `series4`, failures `statusCritical`; every lane is labelled
  with its source and coverage, and the event list repeats each mark as text.

## Data visualisation

- One axis per chart. Context growth, peak and threshold share one token
  scale.
- Every chart with two or more series has a legend; the donut legend carries
  values and shares, so identity is never colour-alone.
- Fills are separated by a 2px surface gap. Lines are 2px. Markers are at
  least 8px.
- Every chart has a hover layer: a crosshair and tooltip on the growth
  chart, per-mark tooltips on the donut, the scatter and the call tree.
- Labels distinguish provider counters (input, delta, peak) from local
  estimates of visible text (prefixed `~`).

## Typography

System sans for interface text, system mono for IDs, paths, tool targets
and every numeric column. Numbers use tabular figures. Sizes: 11 axis and
captions, 12 table and secondary, 13 body, 15 card titles, 20 page title,
26 headline figures.

## Spacing and layout

4px base. Page gutter 24px. Cards sit on the canvas with 16px gaps and 16px
inner padding. A 12-column grid; charts take full card width.

## Shape and elevation

Cards use `rounded.lg` and a 1px border, no shadow. Only floating layers
(tooltip, popover) take `shadow.popover`.

## Motion

Hover and selection transitions use `motion.fast` with `motion.ease`.
Zooming the call tree re-lays it instantly in the prototype; an animated
zoom over `motion.base` is an open decision. No other motion.

## Components

Top bar with Overview and Sessions navigation, page header, filter bar (search, segmented controls, select),
session queue, card, data table with sortable header buttons, client and
recording badges, tag, notice, tabs, request stepper, growth chart with
labelled boundaries, signed delta bars with a hatched residual row, next
evidence block, evidence tables, iteration tree, composition panel, timing
facts, source lanes, event list, tooltip. Overview and Summary add fluid
KPI tiles with a state meter, stacked bar charts, a quartile curve on a log
axis, a log-scale time scatter with labelled markers, distribution rows, a
recommendation card, compaction before and after bars, tool chips and share
rows. The sparkline and the peak bar remain in `components.css` for reuse.
Styles live in `components.css` under the `lx-`
prefix; hover, focus, selected and disabled states stay with the component.
