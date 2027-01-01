# Prompt: US-4.1 — Serialized ChaosOrchestrator & Rollback Journal
Branch: `feat/US-4.1-orchestrator-journal`
Read first: `AGENTS.md`, `.github/copilot-instructions.md`, `docs/specs.md`.

## Scope
- `src/engine/` (`FaultCommand`, `FaultStatus`, `ChaosOrchestrator`, per-target conflict checks, `tokio::sync::mpsc` wiring).
- `src/journal/` (`JournalEntry`, atomic write/read/remove, injectable path for tests).

## Acceptance Criteria
- Conflicting mutations on the same target are serialized/rejected cleanly.
- Journal entries record target ID, fault ID, rollback commands, and timestamps.
- Entries are removed only after confirmed rollback.

## Verification
- Unit tests in `src/journal/` and `src/engine/` using `tempfile`.
- `cargo fmt --check` && `cargo clippy --all-targets -- -D warnings` && `cargo test`