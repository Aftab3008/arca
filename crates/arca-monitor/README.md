# `arca-monitor`

`arca-monitor` is Arca's internal per-container supervisor. It is not a public
user-facing command.

The first milestone owns one complete foreground lifecycle:

```text
validate request
→ create through arca-runtime
→ start
→ wait for the init process
→ atomically persist exit.json
→ force-clean runtime state
```

Run it against an existing non-interactive OCI bundle (`process.terminal: false`). Arca's `.deb` and `.rpm` include `youki`. For source builds, install `youki` or select a compatible executable with `--runtime crun`, `--runtime runc`, or `ARCA_RUNTIME=/absolute/path`. The flag takes precedence. The monitor becomes a Linux child subreaper before create so it can wait on the workload rather than the runtime command. The executable must support `--root`, `create --bundle ... --pid-file ... ID`, `start ID` and `delete --force ID`, and leave the init process waitable by the monitor.

```bash
cargo run -p arca-monitor -- \
  --container-id example \
  --bundle /absolute/path/to/bundle
```

By default it uses Arca's per-user runtime root. Override it for isolated tests:

```bash
cargo run -p arca-monitor -- \
  --container-id example \
  --bundle /absolute/path/to/bundle \
  --runtime-root /home/arca/arca-test-data/runtime
```

Exit records are written atomically to:

```text
<runtime-root>/monitors/<container-id>/exit.json
```

## Current limitations

This milestone deliberately does not yet provide detached launch, a Unix control
socket, attach/TTY forwarding, log persistence, signal forwarding, health checks,
restart policy, network-helper supervision, or startup reconciliation. Those
features must build on the monitor as the single owner of runtime lifecycle
mutations rather than invoking the OCI runtime concurrently from the CLI.
