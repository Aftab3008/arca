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

Run it against an existing OCI bundle:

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
mutations rather than calling `libcontainer` concurrently from the CLI.
