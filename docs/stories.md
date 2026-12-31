# Local Chaos Controller — User Stories & Execution Order

## Execution Waves (One Story = One Branch / PR)
1. **Wave 1:** `US-3.1` (`feat/US-3.1-tui-logging`), `US-4.1` (`feat/US-4.1-orchestrator-journal`)
2. **Wave 2:** `US-1.1` (`feat/US-1.1-docker-discovery`), `US-1.2` (`feat/US-1.2-kind-preflight`)
3. **Wave 3:** `US-2.1` (`feat/US-2.1-latency-netem`), `US-2.2` (`feat/US-2.2-packet-loss`), `US-2.3` (`feat/US-2.3-cpu-io-throttle`), `US-2.4` (`feat/US-2.4-lifecycle-ttl`)
4. **Wave 4:** `US-3.2` (`feat/US-3.2-controls-optimistic-state`), `US-3.3` (`feat/US-3.3-sparkline-telemetry`)
5. **Wave 5:** `US-4.2` (`feat/US-4.2-panic-recover`)

## Story Index
- **US-3.1:** Three-pane `ratatui` layout, raw-mode panic hook, file-only `tracing` logger.
- **US-4.1:** `ChaosOrchestrator` command/state contracts, per-target conflict checks, atomic rollback journal.
- **US-1.1:** `bollard` container discovery behind a trait in `src/adapters/`.
- **US-1.2:** KinD pod/node metadata detection and `CAP_NET_ADMIN` pre-flight warnings.
- **US-2.1:** `tc netem` latency + optional jitter worker and rollback command.
- **US-2.2:** Packet-loss injection (`0..=100%`) worker and teardown.
- **US-2.3:** CPU and disk/block I/O throttling with baseline snapshot/restore.
- **US-2.4:** Container lifecycle faults (`PAUSE`, `UNPAUSE`, `STOP`, `RESTART`, `KILL`) and TTL timers.
- **US-3.2:** Sliders, toggles, key/mouse input handling, optimistic `PENDING` -> `ACTIVE`/`FAILED` badges.
- **US-3.3:** `sysinfo` + `bollard` stats pipeline, bounded `mpsc`, ring buffers, `Sparkline` widgets.
- **US-4.2:** Global abort, `SIGINT`/`SIGTERM` teardown, idempotent rollback, `local-chaos recover`.