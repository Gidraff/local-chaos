# Prompt: US-1.1 — Docker Container Discovery
Branch: `feat/US-1.1-docker-discovery`
Read first: `AGENTS.md`, `.github/copilot-instructions.md`, `docs/specs.md`.

## Scope
- `src/adapters/` discovery trait and `bollard` implementation returning ID, name, image, status, IP/network mode, and labels.

## Acceptance Criteria
- Async discovery does not block UI rendering.
- Daemon connection errors map to typed errors with actionable context.

## Verification
- Mocked trait unit tests; `cargo fmt --check` && `cargo clippy --all-targets -- -D warnings` && `cargo test`.