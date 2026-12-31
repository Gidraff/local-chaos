# Local Chaos & Fault-Injection Controller — Specifications

## 1. Overview
A Rust terminal UI (TUI) application for injecting controlled faults (latency, packet loss, CPU/disk I/O throttling, and container lifecycle actions) into local Docker Compose and KinD targets while displaying live telemetry and enforcing rollback safety[cite: 1].

### Module Boundaries (`src/`)
- `src/adapters/`: Traits and implementations for Docker discovery (`bollard`), container/host `exec`, `tc`/`iptables`, and cgroup/lifecycle mutations.
- `src/engine/`: `ChaosOrchestrator`, state machine, conflict checks, TTL timers, and abort/rollback coordination.
- `src/journal/`: Atomic JSON rollback journal (`JournalEntry`, persistence, recovery loader).
- `src/telemetry/`: `bollard` stats + `sysinfo` samplers, bounded channels, and `VecDeque` ring buffers.
- `src/tui/`: `ratatui` + `crossterm` layout, raw-mode lifecycle, panic hook, controls, and sparklines.

## 2. Functional Specifications (FR)
- **FR-1.1 Container Discovery:** Enumerate local Docker containers (ID, name, image, status, IP/network mode, labels) via `src/adapters/`.
- **FR-1.2 KinD Metadata Detection:** Flag KinD node/pod targets (e.g., `io.kubernetes.pod.name`).
- **FR-1.3 Capability Pre-Flight:** Check `CAP_NET_ADMIN` / namespace prerequisites before network fault injection and surface warnings.
- **FR-2.1 Network Latency:** Inject configurable delay (and optional jitter) via `tc netem`.
- **FR-2.2 Packet Loss:** Inject configurable packet loss (`0..=100%`) with teardown support.
- **FR-2.3 CPU & Disk I/O Throttling:** Snapshot baseline limits and apply/restore CPU and block I/O constraints.
- **FR-2.4 Lifecycle Faults:** Support `PAUSE`, `UNPAUSE`, `STOP`, `RESTART`, and `KILL`.
- **FR-2.5 Timed Faults & Manual Stop:** Support per-fault TTL timers, early cancellation, and status transitions (`PENDING`, `ACTIVE`, `RESTORED`, `FAILED`).
- **FR-3.1 Three-Pane TUI & File Logging:** Sidebar (targets), main panel (controls + sparklines), footer (active faults, keybindings, status); `tracing` writes to file only.
- **FR-3.2 Interactive Controls:** Keyboard navigation (plus optional mouse support) for sliders/toggles and optimistic badges reconciled by orchestrator events.
- **FR-3.3 Live Sparklines:** Bounded ring buffers feeding `ratatui::widgets::Sparkline` for CPU, memory, and fault/latency indicators.
- **FR-4.1 Serialized Orchestration:** Serialize conflicting per-target mutations over `tokio::sync::mpsc`.
- **FR-4.2 Rollback Journal:** Persist active faults and teardown commands before/at injection; remove only after confirmed rollback.
- **FR-4.3 Panic Abort & Signals:** `Esc`/panic key, `SIGINT`, `SIGTERM`, and panic hook block new injections, cancel timers, restore raw mode, and run idempotent rollbacks.
- **FR-4.4 CLI Recovery:** `local-chaos recover` replays orphaned journal entries after `SIGKILL` or crash.

## 3. Non-Functional Specifications (NFR)
- **NFR-1.1 Non-Blocking Render Loop:** Never block UI rendering or input handling on Docker/exec calls.
- **NFR-1.2 Bounded Backpressure:** Bounded telemetry channels drop/coalesce stale frames instead of stalling producers or OOMing.
- **NFR-1.3 Bounded History:** Fixed capacity $N$ per-container ring buffers.
- **NFR-2.1 Idempotent Rollbacks:** Re-running teardown on already-clean targets succeeds as a no-op.
- **NFR-2.2 Partial-Failure Reporting:** Preserve remaining journal entries on partial rollback failure, log context, and exit non-zero.
- **NFR-3.1 Blast-Radius Containment:** Explicitly display target ID, interface, fault type, and remaining TTL.
- **NFR-4.1 Testability:** Traits in `src/adapters/` allow offline unit tests plus Compose integration checks (`tests/compose/docker-compose.yml`).