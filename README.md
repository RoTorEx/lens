# Lens

Lens is a local Rust CLI for finding expensive Claude Code and Codex sessions and
seeing which tool results appeared before their context grew.

    lens
    lens list --since 30d --client codex
    lens list --all
    lens show <session-id>

In an interactive terminal, `lens` shows one row per session, newest request
first. The compact list shows ID, name, creation date and elapsed time since
the last recorded model request. An age such as `~5m` is approximate.
Creation dates use MM-DD in the current local calendar year and YY-MM-DD for
older years. Longer names end in an ellipsis. Details shows the full display
name, project path, client, model, and separate creation and last-request times.
Lens reads titles from the client when available and uses a short
first-message preview otherwise. Display names and previews are held in
memory.

Use ↑ and ↓ to move the selection, Tab to change pane focus, and Page Up or
Page Down to scroll the details. Home and End jump to the start or end of the
focused pane. The mouse wheel acts on the pane under the pointer. The
scrollbar in Details shows the visible position. Quit with q, Esc, or Ctrl+C.

Select a session and start with Tool activity. A row such as
`#2 → #3  ~9,630  exec ↳ git status` connects the request that issued a
call to the request that received its result. The result contains about
9,630 tokens of visible text. The `↳` marker identifies tool names or
shell commands found in a wrapper script. A script can invoke several
tools whose journal entry contains one combined result.

Find request #3 in the timeline to compare `Δ Input` with `Tool in~`.
The former is the change in recorded input since the previous request.
The latter estimates the tool results received there. `Called` names the
tools issued at each row. On wider windows they fit beside the local
timestamp. Use `lens show <session-id>` for the full labels. Usage shows
the largest recorded input to one request, cache share and compactions.

Sessions cover the last seven days by default. Reopen Lens to import newly
recorded requests. Use `lens list` for the text table ranked by peak input.
Noninteractive output also defaults to that table. `lens show` accepts an
unambiguous short ID or the full session ID. Lens displays dates and times
in the system's local time without a zone suffix.
The reported span is first to last recorded activity, including idle time
between events.

Lens refreshes its SQLite index on demand. It reads Claude Code project journals,
Codex session journals and Codex archives. It respects CLAUDE_CONFIG_DIR and
CODEX_HOME. The default index is ~/.toolbelt/lens/index.sqlite3. Use --db PATH
for another index. Only metadata, token counters and source positions are kept
in SQLite. Tool result text is read from the original journals when showing a
session.

Request input, cache read and output are provider-reported counts. Input includes
cached context. For Claude Code, Lens adds uncached input, cache reads and cache
creation from the journal. Cache percentage is weighted by request input over
requests that contain a cache-read count.

Tool result sizes are local o200k estimates of visible text. A file label or
short command can identify a result. The remainder is the observed
input increase minus the tool estimates when that difference is nonnegative and
the comparison stays within the same model and compaction segment. A dash marks
an unavailable value or a comparison that does not support a remainder. The
journal can omit data that the client actually sent to the model.

## Development

Run `make local` from the checkout to install a development build in
`~/.toolbelt/lens/bin/lens`. Run `make check` before committing changes.

Product scope and accounting rules are in [BUSINESS.md](BUSINESS.md). Run
make vibe-pull to refresh the local Vibecoding Kernel files when needed.

## Install and update

On Apple Silicon macOS, run `make install` from the checkout to install the
latest GitHub release into `~/.toolbelt/lens/bin/lens`. GitHub CLI (`gh`)
must be signed into an account with access to the Lens repository. The personal
Zsh configuration discovers Toolbelt bin directories at startup.

    lens version
    lens --version
    lens --help
    lens update

The updater checks the archive's SHA-256 and the binary version before
replacing the installed binary. Use `lens update --force` to reinstall a
release with the same version. To install a specific release from the checkout,
run `make install-release LENS_RELEASE_TAG=v0.1.0` with the desired tag.

## Release

On clean `main`, run `make release` and enter the version at the prompt.
Once the annotated tag and release commit are ready, run `make release-push`.
The Release workflow checks and packages the Apple Silicon binary. The
publisher verifies the archive and checksum on all runs and attaches both to
the GitHub release on a version tag. Verify that the tagged workflow succeeds
and both assets appear on the [Releases page](https://github.com/RoTorEx/lens/releases).
