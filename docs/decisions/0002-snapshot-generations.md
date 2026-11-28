# ADR 0002: Model snapshots as immutable filesystem generations

- Status: Accepted
- Date: 2026-11-28

## Decision

The initial implementation supports stopped-container filesystem snapshots. A snapshot seals an immutable OverlayFS generation and creates a new writable generation. Snapshots form a DAG so rollback and branching are non-destructive by default.

The MVP excludes process memory, open descriptors, network connections, bind mounts, named volumes, and tmpfs data. Rollback restores a filesystem and configuration view, then starts new processes; it is not process restoration.

## Initial OverlayFS profile

Use conservative options until compatibility tests prove otherwise:

```text
metacopy=off
redirect_dir=off
index=off
nfs_export=off
volatile=off
```

Raw upper directories remain backend-private. Logical diffs compare mounted filesystem views rather than treating upper directories as portable OCI layers.
