# Changelog

## [Unreleased]

## [0.1.0] - 2026-11-24

- Add the Lens session list and request timeline for Claude Code and Codex.
- Show local tool output estimates alongside provider-reported request usage.
- Refresh a local SQLite index incrementally from current and archived journals.
- Install and update the local binary in Toolbelt with `make local`.
- Browse sessions by last request in a two-pane view with session names,
  short IDs, creation dates and relative request ages.
- Read metadata, tool activity, usage and the request timeline in separate
  sections of a scrollable detail pane. Dates and times use the local clock.
- Identify tool calls and Codex script references alongside request usage.
  Link the largest tool results to the requests that issued and received them.
- Keep the session list compact and give wider windows to the request table.
- Publish checked Apple Silicon binaries and SHA-256 files through GitHub
  Releases. Install them into Toolbelt with `make install` or `lens update`.
- Show the installed version with `lens version` or `lens --version`.
