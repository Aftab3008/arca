# ADR 0003: Separate durable intent, observed state, and recovery operations

- Status: Accepted
- Date: 2026-11-28

## Decision

SQLite records Arca metadata, but it is not the sole source of truth. The engine reconciles desired state and database records with processes, runtime state, cgroups, mounts, networks, helper processes, and filesystem generations.

Operations spanning those resources use a durable journal with explicit phases and recovery actions. Initial phase vocabulary is:

```text
PREPARING
CREATING
DATA_DURABLE
DB_COMMITTED
MOUNT_VERIFIED
COMPLETE
```

No implementation may assume filesystem changes, SQLite transactions, mounts, and process creation are one atomic transaction.
