# Arca architecture

Arca is a daemonless, rootless-first Linux container engine with filesystem history, rollback, and branching.

## Dependency direction

```text
arca-cli
   |
   v
arca-core
   |
   v
arca-runtime
   |
   v
youki libcontainer
```

- `arca-cli` translates user input into engine operations.
- `arca-core` owns orchestration, lifecycle state, metadata, snapshots, recovery, and Arca's domain model.
- `arca-runtime` is the only production crate allowed to depend directly on youki `libcontainer`.
- `arca-test-support` provides shared fixtures and rootless integration-test helpers.
- Runnable `libcontainer` examples stay under `arca-runtime`, preserving the runtime integration boundary.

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
