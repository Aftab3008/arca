# ADR 0004: Use a per-container monitor

- Status: Accepted
- Date: 2026-11-29

## Decision

Every running container is owned by one `arca-monitor` process. The monitor calls
Arca-owned APIs in `arca-runtime`, remains available to observe the container init
process, persists exit state, and eventually owns attach, signaling, health checks,
restart policy, and helper-process supervision.

`arca-core` remains the orchestration and recovery authority. It prepares resources,
records durable operation intent, launches the monitor, and reconciles the monitor's
observations with persistent metadata and operating-system state.

## Consequences

- Arca remains daemonless without abandoning detached-container supervision.
- Only the monitor mutates a running container's low-level runtime lifecycle.
- A monitor failure is observable independently from container, network, and health state.
- The initial monitor supports create, start, wait, atomic exit recording, and cleanup.
- A Unix control socket, attach, signal forwarding, health checks, restart policy,
  helper supervision, and startup reconciliation remain follow-up work.
