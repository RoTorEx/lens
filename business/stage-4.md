# Stage 4 · Harness supervisor

[VPM-57](https://linear.app/posaas-labs/issue/VPM-57/stage-4-create-a-harness-supervisor-skill-that-reviews-vibe-stat-and)
turns the evidence in Lens into an operator decision about one useful fix
and a later check of its effect.

## Workflow

| Step | Operator outcome |
| --- | --- |
| Collect evidence | `lens review` shows the period, sample sizes and source coverage. The JSON supplies exact session and request references. |
| Review the week | The on-request `harness-supervisor` skill adds retained hook observations and a current core comparison. It writes a local report with a verdict, six scorecard axes and up to five ranked fixes. |
| Decide on a recommendation | The report gives evidence, an owner, the proposed change and the metric to recheck. Operator approval governs any separate implementation or filing. |
| Remeasure | The next review connects the prior decision to application evidence and repeats the check on a comparable scope. It records the actual outcome or the missing evidence. |

The skill is owned by `config/dotfiles/agents/skills/harness-supervisor` and
installed by the scoped mirror workflow. Lens performs deterministic
measurement. The skill interprets the evidence and drafts proposals without
changing rules, hook settings or the proposal register. A weekly review runs
on request using local history.

## Measurement rules

- Use the timestamp of each request and compaction marker. The period is
  absolute UTC milliseconds, inclusive start and exclusive end. By default
  it spans seven days. Earlier or later portions of a resumed session fall
  outside the period. Unknown timestamps and empty placeholders are counted
  separately. Request numbers still refer to their complete journal.
- An active journal can be a subagent or a resumed session and can cover
  multiple tasks. Cache share uses the eligible input of requests with a
  recorded cache value. Per-model observations retain that same denominator.
  The sum of input revisits previous context. Quota and cost outcomes
  require separate evidence.
- A 150,000-token peak is the issue's starting threshold for inspection.
  Context window pressure also depends on the recorded model and settings.
  The three largest eligible rises in distinct journals per client keep the
  manual review bounded. Both samples must be in period with a positive
  prior input and no observed model or compaction change. An identified
  native request-source change is also excluded. Linked visible estimates
  and reported input change remain separate.
- Saved startup baselines retain the client, harness, measured date,
  control status and estimate method. Repeated entries come from a single
  recorded catalog. An applicable Lens startup comparison uses the
  existing matched-setup check. Deferred categories are unavailable.
- Timing covers recordings that start in the period. Log-derived decisions
  require retained logs. A host approval can be automatic. Overlapping
  sampled wait intervals count once within a launch. Launch wall time
  includes user idle time. The timing database is read in place.
  The JSON field `capture_enabled` records whether the wrapper started
  its telemetry receiver. A disabled Claude receiver can coexist with an
  active native journal. Log-only Codex recordings leave sampled span
  waits unknown. Compare the observed event interval with the entire
  wrapper lifetime when investigating long recordings.
- Guide frequency uses overlap with distinct checked sessions in the
  retained event sample. The sample dates and counts bound the claim.
  Current core drift is a separate point-in-time comparison. Quality
  requires user-labelled corrections or explicit task-linked Git evidence.

## Acceptance

- An isolated fixture has five known observations. The supervisor must
  identify at least four with correct evidence and keep unknowns visible.
- A first report uses a full seven-day interval of real data and keeps its
  sample limitations visible. Dated journals can cover more of the week
  than recorded timings or hooks.
- The operator decides on the first report's proposals. A later report
  records the application and comparable remeasurement of accepted fixes.
  A fixture comparison tests the workflow. It leaves the real effects
  pending until measured.

## Installed rules follow-up

On 29 November 2026, the shared English-correction rule was present verbatim
in the configuration snapshot and in the four installed copies checked in the
first report. Codex, Claude Code, Kimi Code and Gemini all reported rules
version `2026-11-28.2`. The baseline had one mismatch in four copies.
The follow-up found zero in four, and `./mirror.sh check --local --only rules`
confirmed that the installed rules match the checkout. This measures the
installation on this Mac. Token savings and agent response quality require
separate evidence.
