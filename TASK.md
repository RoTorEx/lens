# Tasks

See [the roadmap](ROADMAP.md) for the 0.4.0 beta outcome and acceptance.
The verified [dashboard task](tasks/20261129T110416.819Z--lens-beta-dashboard.md)
records its data contract and acceptance cases.

1. Publish 0.4.0 through the standard release workflow after operator approval.
   Verify the release assets and update through Toolbelt.
2. Diagnose recording coverage and wrapper duration. A 14-day local review on
   2026-12-02 found five Claude recordings with zero OTLP events, logs or spans.
   Of 26 Codex recordings, 22 reported wrapper lifetimes over 20 hours and all
   26 lacked an observed permission-wait duration. Reconcile one identified
   native session per client with its collector, process lifetime and recorded
   events. Show missing observations explicitly and distinguish wrapper elapsed
   time from observed work and waits. Check the same paths on a fresh recording.
