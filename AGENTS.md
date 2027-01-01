# Local Chaos Controller — Agent Rules

- Implement ONE user story per branch/PR.
- Keep `bollard` Docker discovery/exec and `tc`/`iptables`/cgroup mutations behind traits in `src/adapters/`.
- Never write `tracing` or diagnostic output to `stdout`/`stderr` while TUI raw mode is active; log to file only.
- Record rollback commands in the journal before/at injection and delete entries only after confirmed rollback.
- Run `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, and `cargo test` before finishing.
- After completing a story or workflow change and passing verification, commit on the current feature branch, push to `origin`, and open a PR against `main` via `gh pr create` containing a brief summary of changes and exact local verification commands.