# Arca

**Time-travel containers powered by Rust and youki.**

Arca is a daemonless, rootless-first Linux container engine built around youki's `libcontainer`. Its defining feature is filesystem history: stopped-container snapshots, timelines, non-destructive rollback, branching, and logical diffs.

> Arca is in its initial development stage. The workspace, runtime boundary, and monitored foreground container lifecycle are established. Image acquisition and Arca-owned OCI bundle preparation are the next milestones.

## Repository layout

```text
arca/
├── .github/
│   └── workflows/
│       └── ci-cd.yml                    Validation, packages, and GitHub releases
├── crates/
│   ├── arca-cli/
│   │   └── src/main.rs                 `arca` command-line entry point
│   ├── arca-core/
│   │   ├── src/lib.rs                  Public domain API boundary
│   │   ├── src/engine/                 Engine operation orchestration
│   │   ├── src/paths/                  XDG and storage path policy
│   │   └── src/image/                  Pulling, OCI validation, and content store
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
├── nfpm.yaml                           Debian and RPM package metadata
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
| `arca-core`         | Engine orchestration and Arca-owned domain boundary      | [`crates/arca-core/README.md`](crates/arca-core/README.md), [architecture](docs/architecture/README.md)                                       |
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

## Pull an image

Pull a registry image into Arca's content-addressed OCI store:

```bash
cargo run -- pull docker.io/library/alpine:latest
```

Arca pulls directly from OCI and Docker Registry v2 registries over HTTPS using `oci-client`. The pull path does not invoke external image tools or require a container daemon. Pulls accept tags and SHA-256 digest references. For multi-platform images, Arca selects a manifest matching the host OS and architecture and stores that image, not the entire index.

For private images, supply a Docker- or containers-compatible auth file with inline credentials:

```bash
arca pull --authfile /path/to/auth.json registry.example.com/team/app:v1
```

Without `--authfile`, `REGISTRY_AUTH_FILE` takes precedence over the default XDG runtime and config `containers/auth.json` files and Docker `config.json`. Arca skips automatically discovered sources that require external credential helpers or identity-token exchanges, and pulls anonymously if it finds no usable credentials. Explicit auth files must not require those unsupported mechanisms. For private images, use `--authfile` with inline credentials; to force an anonymous pull, pass a file containing just `{}`. Arca does not read `registries.conf` or external signature policies. Use `--plain-http` only for a trusted registry that explicitly requires cleartext HTTP; credentials sent over that connection are not encrypted.

`arca pull` reports manifest resolution, config and layer download progress, verification, and local import on stderr. It shows live bars in a terminal and plain progress lines when redirected. Each verified blob leaves a completion line in terminal scrollback. Use `arca pull --quiet IMAGE` (`-q`) to silence progress without changing the final image and digest on stdout.

Arca streams up to four distinct blobs at once into an isolated OCI layout, checks sizes and SHA-256 digests, and preserves the selected manifest bytes and media type. It then imports verified content, deduplicates stored blobs, atomically replaces `images/index.json`, and removes temporary ingest data. Concurrent pull processes are not yet serialized; pull locking and durable recovery journaling remain follow-up work.

## Storage and state layout

Arca separates short-lived runtime files, durable content, and durable operational state according to the [XDG base-directory specification](https://specifications.freedesktop.org/basedir-spec/latest/). These paths must reside on the VM's native Linux filesystem because container root filesystems, OverlayFS, and snapshots require Linux filesystem semantics.

| Purpose               | Environment-based location | Default location            |
| --------------------- | -------------------------- | --------------------------- |
| Runtime root          | `$XDG_RUNTIME_DIR/arca`    | `/run/user/<uid>/arca`      |
| Data root             | `$XDG_DATA_HOME/arca`      | `$HOME/.local/share/arca`   |
| State root            | `$XDG_STATE_HOME/arca`     | `$HOME/.local/state/arca`   |
| Destructive test root | `$ARCA_TEST_ROOT`          | `/home/arca/arca-test-data` |

The current and planned layout is:

```text
/run/user/<uid>/arca/                    Short-lived state; removed after logout or reboot
├── <container-id>/                      libcontainer runtime state
└── monitors/
    └── <container-id>/
        └── exit.json                    Atomic monitor exit record

$HOME/.local/share/arca/                 Durable, potentially large content
├── images/
│   ├── blobs/sha256/                    Shared content-addressed OCI blobs
│   └── ingest/                          Temporary OCI ingest layouts
├── snapshots/                           Unpacked image and container filesystems
├── bundles/                             Arca-generated OCI runtime bundles
└── generations/                         Immutable container filesystem history

$HOME/.local/state/arca/                 Durable operational metadata
├── arca.db                              Planned SQLite metadata database
└── journal/                             Planned durable multi-resource operation journal
```

The directory names below each root describe the intended ownership boundaries and may be refined as their domain types are implemented. In particular:

- `images/blobs/sha256/` stores immutable manifests, configurations, and compressed layers once by digest so images can share content.
- `images/ingest/` isolates partial registry pulls as temporary OCI Image Layouts until validation and import complete.
- `snapshots/` stores unpacked image layers and container filesystem snapshots separately from compressed registry content.
- `bundles/` stores generated OCI `config.json` files and root filesystem mount points used to launch containers.
- `generations/` stores immutable container filesystem history independently of transient runtime state.
- `arca.db` stores queryable metadata, not the sole truth about running processes or Linux resources.
- `journal/` makes interrupted operations recoverable before SQLite and observed system state are reconciled.
- The runtime root contains only ephemeral process, monitor, and `libcontainer` state; it is not durable container history.

## Packages and releases

The unified [`CI/CD`](.github/workflows/ci-cd.yml) GitHub Actions workflow enforces this dependency chain:

```text
validate ──> package amd64 ──┐
         └─> package arm64 ──┴─> release (version tags only)
```

The `package` matrix declares `needs: validate`, so no package build starts unless formatting, Clippy, and the complete workspace test suite all pass. The `release` job declares `needs: package`, so GitHub publishes nothing unless both architectures successfully produce and inspect their Debian and RPM packages.

| Trigger                          | Validation | Packages                                        | GitHub Release |
| -------------------------------- | ---------- | ----------------------------------------------- | -------------- |
| Pull request targeting `main`    | Yes        | No                                              | No             |
| Push to `main`                   | Yes        | Yes; retained as workflow artifacts for 14 days | No             |
| Manual run on `main`             | Yes        | Yes; retained as workflow artifacts for 14 days | No             |
| Push or manual run on a `v*` tag | Yes        | Yes                                             | Yes            |

The package stage builds `arca` and `arca-monitor` natively on GitHub's `amd64` and `arm64` Ubuntu runners. It smoke-tests the release binaries, downloads the pinned nFPM `2.49.0` binary for the runner architecture, verifies its SHA-256 checksum, uses [`nfpm.yaml`](nfpm.yaml) to generate `.deb` and `.rpm` files, and inspects each package before uploading it. Native runners avoid fragile cross-linking around Arca's `libseccomp` integration.

To publish version `0.1.3`, first commit the version bump and merge or push it to `main`. Then tag the release commit on `main`:

```bash
git switch main
git pull --ff-only origin main
git tag -a v0.1.3 -m "Release v0.1.3"
git push origin v0.1.3
```

For tag builds, the validation gate verifies that the tagged commit belongs to `main` and that the tag equals `v` plus the Cargo package version. You can also start a run from **Actions → CI/CD → Run workflow**: select the tag to publish a release, or `main` to build packages as workflow artifacts only.

To enforce CI before merging, configure a GitHub ruleset or branch-protection rule for `main` that requires pull requests and the **Validate** status check. The workflow defines the check, while the repository rule prevents maintainers from merging around it.

Package runtime dependencies include system CA certificates for HTTPS registry pulls and the native libraries observed in the release binaries. To create packages locally after installing nFPM:

```bash
cargo build --release --locked -p arca-cli -p arca-monitor
ARCA_VERSION=0.1.3 ARCA_PACKAGE_ARCH=amd64 nfpm package --config nfpm.yaml --packager deb --target dist/
ARCA_VERSION=0.1.3 ARCA_PACKAGE_ARCH=amd64 nfpm package --config nfpm.yaml --packager rpm --target dist/
```

Use `ARCA_PACKAGE_ARCH=arm64` on an ARM64 host.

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

1. Add `OciBundle` and wrap umoci to unpack a selected stored image into `snapshots/` and prepare a runtime bundle.
2. Generate a non-interactive OCI `config.json` with the requested process arguments.
3. Integrate monitor launch into `arca-core` and implement a foreground path such as `arca run docker.io/library/alpine:latest echo hello-from-arca`.
4. Add pull locking, SQLite reference metadata, durable operation journaling, garbage collection, and startup reconciliation.
5. Implement immutable filesystem generations, stopped-container snapshots, timeline, non-destructive rollback, branching, and diff.
6. Add rootless networking and reconcile network resources alongside processes, cgroups, mounts, and helper processes.
7. Add detached containers, signal forwarding, attach, restart policy, health checks, and the monitor Unix control socket when lifecycle commands need to reach a running monitor.
8. Add the external API and desktop timeline interface after the engine lifecycle and recovery model are stable.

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
