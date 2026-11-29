# Arca

**Time-travel containers powered by Rust and youki.**

Arca is a daemonless, rootless-first Linux container engine built around youki's `libcontainer`. Its defining feature is filesystem history: stopped-container snapshots, timelines, non-destructive rollback, branching, and logical diffs.

> Arca is in its initial development stage. The workspace, runtime boundary, and monitored foreground container lifecycle are established. Image acquisition and Arca-owned OCI bundle preparation are the next milestones.

## Repository layout

```text
arca/
├── .github/
│   └── workflows/ci.yml                Formatting, lint, build, and test checks
├── crates/
│   ├── arca-cli/
│   │   └── src/main.rs                 `arca` command-line entry point
│   ├── arca-core/
│   │   └── src/lib.rs                  Engine orchestration and domain boundary
│   ├── arca-monitor/
│   │   ├── src/lib.rs                  Durable monitor exit-state records
│   │   └── src/main.rs                 Per-container lifecycle supervisor
│   ├── arca-runtime/
│   │   ├── examples/run_bundle.rs      Direct `libcontainer` lifecycle example
│   │   ├── src/lib.rs                  Private youki `libcontainer` adapter
│   │   └── tests/runtime_config.rs     Runtime adapter integration tests
│   └── arca-test-support/
│       └── src/lib.rs                  Shared integration-test helpers
├── docs/
│   ├── architecture/README.md          Current architecture overview
│   └── decisions/                      Architecture decision records (ADRs)
├── hack/                               Maintainer-only utilities
├── scripts/                            Routine development commands
├── tests/                              Rootless and destructive test scenarios
├── infra/
│   ├── README.md                       Development VM and recovery guide
│   └── cloud-init/                     VM provisioning configuration
├── Cargo.toml                          Workspace and pinned dependencies
├── LICENSE                             Apache License 2.0
└── rust-toolchain.toml                 Rust toolchain selection
```

The target production control flow is:

```text
arca-cli -> arca-core -> arca-monitor -> arca-runtime -> youki libcontainer
```

`arca-core` prepares resources and launches one monitor per running container. The monitor owns runtime lifecycle mutation and exit collection. Only `arca-runtime` may depend directly on `libcontainer`; neither core nor the monitor exposes upstream runtime types.

## Module documentation

### Arca workspace modules

| Module              | Purpose                                                  | Documentation                                                                                                                                 |
| ------------------- | -------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------- |
| `arca-cli`          | User-facing command-line interface                       | [`crates/arca-cli/src/main.rs`](crates/arca-cli/src/main.rs), [`clap` docs](https://docs.rs/clap/4.5/clap/)                                   |
| `arca-core`         | Engine orchestration and Arca-owned domain boundary      | [`crates/arca-core/src/lib.rs`](crates/arca-core/src/lib.rs), [architecture](docs/architecture/README.md)                                     |
| `arca-monitor`      | Per-container lifecycle and exit supervision             | [`crates/arca-monitor/README.md`](crates/arca-monitor/README.md)                                                                              |
| `arca-runtime`      | Arca-owned adapter around youki                          | [`crates/arca-runtime/src/lib.rs`](crates/arca-runtime/src/lib.rs), [integration ADR](docs/decisions/0001-direct-libcontainer-integration.md) |
| `arca-test-support` | Shared paths and fixtures for destructive/rootless tests | [`crates/arca-test-support/src/lib.rs`](crates/arca-test-support/src/lib.rs)                                                                  |
| Runtime examples    | Runnable references kept inside the runtime boundary     | [`crates/arca-runtime/examples/run_bundle.rs`](crates/arca-runtime/examples/run_bundle.rs)                                                    |
| Maintainer tools    | Dependency documentation and repository maintenance      | [`hack/README.md`](hack/README.md)                                                                                                            |
| Developer scripts   | Repeatable local validation and example launchers        | [`scripts/README.md`](scripts/README.md)                                                                                                      |
| Runtime scenarios   | Manual rootless and destructive integration checks       | [`tests/README.md`](tests/README.md)                                                                                                          |

### youki `libcontainer` references

Arca uses the published `libcontainer` crate and pins the dependency exactly to `0.8.0`. Cargo will not select another version until the workspace manifest is explicitly updated.

| API area                      | Versioned documentation                                                                                              |
| ----------------------------- | -------------------------------------------------------------------------------------------------------------------- |
| Complete crate/module index   | [`libcontainer` 0.8.0](https://docs.rs/libcontainer/0.8.0/libcontainer/)                                             |
| Container lifecycle and state | [`container`](https://docs.rs/libcontainer/0.8.0/libcontainer/container/)                                            |
| Container ID validation       | [`validate_id`](https://docs.rs/libcontainer/0.8.0/libcontainer/container/fn.validate_id.html)                       |
| Container construction        | [`ContainerBuilder`](https://docs.rs/libcontainer/0.8.0/libcontainer/container/builder/struct.ContainerBuilder.html) |
| Linux syscall abstraction     | [`syscall`](https://docs.rs/libcontainer/0.8.0/libcontainer/syscall/)                                                |
| Workload execution            | [`workload`](https://docs.rs/libcontainer/0.8.0/libcontainer/workload/)                                              |
| Namespace setup               | [`namespaces`](https://docs.rs/libcontainer/0.8.0/libcontainer/namespaces/)                                          |

Generate browsable Rustdoc for the exact dependency locally with:

```bash
cargo doc -p libcontainer --open
```

## Sample: direct `libcontainer` lifecycle

The compile-ready example in [`arca-runtime`](crates/arca-runtime/examples/run_bundle.rs) accepts a container ID and an existing OCI bundle:

```bash
cargo run -p arca-runtime --example run_bundle -- arca-example /absolute/path/to/bundle
```

The convenience launcher performs basic bundle validation first:

```bash
scripts/run-bundle-example.sh arca-example /absolute/path/to/bundle
```

The production-oriented path runs the same bundle under `arca-monitor`:

```bash
scripts/run-bundle-monitor.sh arca-example /absolute/path/to/bundle
```

The monitor creates and starts the container through Arca-owned `arca-runtime` APIs, waits for the init process, atomically records its exit result, propagates the workload's shell-compatible exit status, and cleans runtime state. See [`crates/arca-monitor/README.md`](crates/arca-monitor/README.md) for current limitations.

## Storage and state layout

Arca separates short-lived runtime files, durable content, and durable operational state according to the [XDG base-directory specification](https://specifications.freedesktop.org/basedir-spec/latest/). These paths must reside on the VM's native Linux filesystem because container root filesystems, OverlayFS, and snapshots require Linux filesystem semantics.

| Purpose               | Environment-based location | Default location            |
| --------------------- | -------------------------- | --------------------------- |
| Runtime root          | `$XDG_RUNTIME_DIR/arca`    | `/run/user/<uid>/arca`      |
| Data root             | `$XDG_DATA_HOME/arca`      | `$HOME/.local/share/arca`   |
| State root            | `$XDG_STATE_HOME/arca`     | `$HOME/.local/state/arca`   |
| Destructive test root | `$ARCA_TEST_ROOT`          | `/home/arca/arca-test-data` |

The planned layout is:

```text
/run/user/<uid>/arca/                    Short-lived state; removed after logout or reboot
├── <container-id>/                      libcontainer runtime state
└── monitors/
    └── <container-id>/
        └── exit.json                    Atomic monitor exit record

$HOME/.local/share/arca/                 Durable, potentially large content
├── images/                              Pulled OCI image layouts and content-addressed blobs
├── bundles/                             Arca-generated OCI bundles and root filesystems
└── generations/                         Immutable filesystem generations and snapshots

$HOME/.local/state/arca/                 Durable operational metadata
├── arca.db                              Planned SQLite metadata database
└── journal/                             Planned durable multi-resource operation journal
```

The directory names below each root describe the intended ownership boundaries and may be refined as their domain types are implemented. In particular:

- `images/` stores registry content in OCI-compatible form; SQLite will index it but will not contain image blobs.
- `bundles/` stores generated `config.json` files and unpacked root filesystems used to launch containers.
- `generations/` stores immutable filesystem history independently of transient runtime state.
- `arca.db` stores queryable metadata, not the sole truth about running processes or Linux resources.
- `journal/` makes interrupted operations recoverable before SQLite and observed system state are reconciled.
- The runtime root contains only ephemeral process, monitor, and `libcontainer` state; it is not durable container history.

## Development

Develop and test inside the `arca-dev` Ubuntu VM. Open `/home/arca/src/arca` through Zed's remote SSH support. Keep bundles, image data, OverlayFS directories, snapshots, state, and test storage on the guest's native ext4 filesystem.

See [`infra/README.md`](infra/README.md) for VM details and recovery instructions.

```bash
cargo fmt --all --check
cargo check --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run -- info
```

Destructive integration tests must use `/home/arca/arca-test-data` or set `ARCA_TEST_ROOT` to another path on a suitable local Linux filesystem.

## Near-term milestones

1. Add Arca-owned path and image domain types in `arca-core`: `EnginePaths`, `ImageReference`, `OciImageLayout`, and `OciBundle`.
2. Wrap Skopeo with `std::process::Command` to copy a registry image into `images/` as an OCI image layout.
3. Wrap umoci to unpack the selected image into `bundles/`, then generate a non-interactive OCI `config.json` with the requested command.
4. Integrate monitor launch into `arca-core` and implement a foreground path such as `arca run docker.io/library/alpine:latest echo hello-from-arca`.
5. Add SQLite metadata only after the image and container domain types stabilize; then add durable operation journaling and startup reconciliation.
6. Implement immutable filesystem generations, stopped-container snapshots, timeline, non-destructive rollback, branching, and diff.
7. Add rootless networking and reconcile network resources alongside processes, cgroups, mounts, and helper processes.
8. Add detached containers, signal forwarding, attach, restart policy, health checks, and the monitor Unix control socket when lifecycle commands need to reach a running monitor.
9. Add the external API and desktop timeline interface after the engine lifecycle and recovery model are stable.

## Design constraints

- The `libcontainer` version is pinned exactly; upgrades are explicit, tested changes.
- SQLite metadata is reconciled with real processes, cgroups, mounts, networks, helpers, and runtime state.
- Multi-resource operations use a durable recovery journal.
- Rollback is non-destructive by default.
- Initial snapshots exclude process memory and external volume data.
- Filesystem rollback is not process restoration.
- Rootless behavior is tested continuously.

See [`docs/decisions/`](docs/decisions/) for accepted architectural decisions.

## License

Arca is licensed under the [Apache License, Version 2.0](LICENSE).
