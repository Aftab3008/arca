# Arca architecture

Arca is a daemonless, rootless-first Linux container engine with filesystem history, rollback, and branching.

## Dependency direction

```text
arca-cli
   |
   v
arca-core
   |
   | launches one per running container
   v
arca-monitor
   |
   v
arca-runtime
   |
   v
youki libcontainer
```

- `arca-cli` translates user input into engine operations.
- `arca-core` owns orchestration, desired/observed state, metadata, snapshots, recovery, and Arca's domain model.
- `arca-monitor` is the per-container lifecycle owner. Its first milestone creates, starts, waits for, records the exit of, and cleans up one container.
- `arca-runtime` is the only production crate allowed to depend directly on youki `libcontainer`.
- `arca-test-support` provides shared fixtures and rootless integration-test helpers.
- Runnable `libcontainer` examples stay under `arca-runtime`, preserving the runtime integration boundary.

The monitor is not yet integrated into `arca-core`; it is currently runnable as an internal binary against an existing OCI bundle. Future lifecycle commands must communicate with the monitor rather than mutating the same container concurrently.

## Planned subsystems

As behavior is implemented, `arca-core` will be organized by responsibility rather than pre-creating empty modules:

- lifecycle and observed/desired state;
- durable operation journal and reconciliation;
- OCI configuration and bundle preparation;
- image transport and unpacking;
- storage generations and snapshot DAG;
- logical filesystem diff;
- networking and helper-process supervision;
- garbage collection and retention.

See `docs/decisions/` for binding architectural decisions.
