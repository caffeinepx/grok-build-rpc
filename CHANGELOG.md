# Changelog

## [0.1.3] - 2026-12-23

### Changed

- Default `large_image` is now `grok-original`, the white Grok mark on a dark tile.
- The default config lists the other logo keys: `grok` (white, transparent) and `grok-black` (black, transparent).

## [0.1.2] - 2026-12-23

Fixes for Grok Build's unified channel. Sessions now live under `~/.grok/agent-host/`, and the old session-folder lookup left model, tokens, and version blank.

### Fixed

- Find unified session data in `~/.grok/agent-host/sessions/<id>/` instead of treating the agent transcript folder as the session dir.
- Read model, effort, and title from `grok-session-model`, `grok-session-effort`, and `meta.json`. Legacy `summary.json` still works.
- Read token totals from the unified `usage.json`. `{cost}` still appears only when Grok records `costUsdTicks`.
- Show the running unified Grok version from `agent-host-version.json` (`2.0.25`) instead of a stale `version.json`.
- Refresh session stats on every hook event so token counts can update during a turn.
- Recognize current tool names such as `Read`, `Shell`, `Grep`, `Glob`, `Write`, and `TodoWrite`.

### Notes

- File names and command names already worked on unified hook payloads (`target_file`, `command`).
- Cost stays hidden on unified OAuth sessions that do not write a cost.

## [0.1.1] - 2026-11-06

Previous release.

## [0.1.0] - 2026-11-02

First release.
