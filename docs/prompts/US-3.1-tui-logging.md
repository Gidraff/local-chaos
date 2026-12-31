# Prompt: US-3.1 — Three-Pane Ratatui Layout & File Logging
Branch: `feat/US-3.1-tui-logging`
Read first: `AGENTS.md`, `.github/copilot-instructions.md`, `docs/specs.md`.

## Scope
- `src/main.rs` and `src/tui/` (raw-mode setup, panic hook restoring terminal, 3-pane layout: sidebar, main panel, footer).
- File-based `tracing` initialization (zero output to stdout/stderr).

## Acceptance Criteria
- TUI renders all 3 panes without panicking on standard terminal sizes.
- Panic hook restores terminal state before printing any error.
- Logs write strictly to a file, never stdout/stderr.

## Verification
- `cargo fmt --check` && `cargo clippy --all-targets -- -D warnings` && `cargo test`