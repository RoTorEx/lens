# Tasks

Accepted dashboard work in queue order. Each task needs an operator decision
or a board review before implementation unless it says otherwise.
[Design plan](design/README.md) · [Dashboard rules](BUSINESS.md#dashboard)

## Simplify the Sessions list

### Background

Real use showed 682 sessions in seven days, 318 of them Codex approval
reviewers (`codex-auto-review`) and dozens of automated harness probes. The
peak scatter mostly shows that long sessions are long, and the 150k line is
crossed by any normal working session.

### Value

The operator finds their own work quickly and opens the right session
without reading charts that do not lead to an action.

### Outcome

- Draw the simplified list on the board first: one searchable table with
  project, client and model, Recorded or Journal only, last request, peak and
  compactions, sortable by recency or peak.
- Hide automated sessions by default with a visible count and an **All**
  switch. Treat `codex-auto-review` as automated; mark probes only from
  explicit provenance and keep ambiguous sessions visible.
- Decide which current tiles, the scatter and the Projects card stay.

### Verification

On a real week the default view lists only working sessions, the count of
hidden ones is shown, and `make check` passes.

## Decide what the 150k threshold means

### Background

`business/stage-4.md` uses a 150,000-token peak as the starting point for
inspection. Peaks now reach about 970k on 1M windows and 177 of 661 sessions
cross the line.

### Value

A visible threshold should point at sessions worth inspecting.

### Outcome

Choose one: a share of the model's window (needs a verified window per
model), a filter instead of a line, or removal. Update `business/stage-4.md`
and the dashboard together.

### Verification

The chosen rule flags a small, explainable set of sessions on a real week.

## Break down Claude startup without a matching baseline

### Background

Claude journals do not record the window or the startup categories. The
Session page now uses the newest saved Claude baseline of the same model as a
labelled reference, or shows the first request input as one block. Request
snapshots in the journal expose system text and tool definitions.

### Value

The `/context`-style panel shows system prompt, tools, MCP, memory files and
skills for every Claude session, not only when a baseline exists.

### Outcome

Estimate startup groups from the first request snapshot. Decide how a
historical session is matched to a baseline before calling it verified.

### Verification

On a real Claude session the startup groups sum close to the first request
input, and the panel labels the source.

## Reconstruct exact request membership for Codex

### Background

Codex does not record which items a request contained. The panel uses
journal order and the Composition chart mode is disabled for Codex.

### Value

A trustworthy composition over time for Codex sessions.

### Outcome

Replay replacement history and deduplicate items by ID, as the adviser
review suggested; enable Composition only if the result fits reported input.

### Verification

For sampled Codex requests the reconstructed estimates do not exceed the
reported input and gaps stay labelled.

## Show recorded timing in the Session page

### Background

30 of 682 sessions have a Lens recording. The Session page marks them
Recorded but still shows only the journal span.

### Value

Wall time, approval waits and slow tools appear where they were measured.

### Outcome

Decide where timing sits in the iteration view and draw it on the board.
Then decide which of Time, Baselines and Weekly review move from the terminal
viewer.

### Verification

A recorded session shows measured waits that match `lens time`.

## Decide on live refresh

### Background

The page rereads the journal on Refresh. Journals grow while a session runs.

### Value

An open page follows a running session without manual refresh.

### Outcome

Choose between manual Refresh and a push or polling update, considering the
cost of re-reading a large journal.

### Verification

A growing journal updates the open page within the chosen interval without
losing the selected request.
