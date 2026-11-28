# Arca

**Time-travel containers powered by Rust and youki.**

Arca is a daemonless, rootless-first Linux container engine built around youki's `libcontainer`. Its defining feature is filesystem history: stopped-container snapshots, timelines, non-destructive rollback, branching, and logical diffs.

> Arca is in its initial development stage. The workspace and runtime boundary are established; container lifecycle operations are the next milestone.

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

The production dependency direction is:

```text
arca-cli -> arca-core -> arca-runtime -> youki libcontainer
```

Only `arca-runtime` may depend directly on `libcontainer`. Runnable examples are package targets under `arca-runtime`, so the same integration boundary applies to both production code and reference code.

## Module documentation

### Arca workspace modules

| Module              | Purpose                                                  | Documentation                                                                                                                                 |
| ------------------- | -------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------- |
| `arca-cli`          | User-facing command-line interface                       | [`crates/arca-cli/src/main.rs`](crates/arca-cli/src/main.rs), [`clap` docs](https://docs.rs/clap/4.5/clap/)                                   |
| `arca-core`         | Engine orchestration and Arca-owned domain boundary      | [`crates/arca-core/src/lib.rs`](crates/arca-core/src/lib.rs), [architecture](docs/architecture/README.md)                                     |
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

It demonstrates `ContainerBuilder`, creation, `Container::start`, status inspection, and forced cleanup. It deliberately does not implement production supervision or exit-status handling; those behaviors will be added behind Arca-owned APIs in `arca-runtime`.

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

1. Translate create, start, wait, state, and delete into Arca-owned APIs in `arca-runtime`.
2. Implement `arca dev run-bundle <bundle> [command...]`.
3. Generate OCI configurations and run unpacked images.
4. Add image transport, persistent state, process supervision, and recovery.
5. Implement stopped-container snapshot generations, timeline, rollback, branching, and diff.
6. Add rootless networking, the API, and desktop interface.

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
