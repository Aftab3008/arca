# Arca

**A daemonless, rootless-first Linux container engine written in Rust.**

Arca aims to replace Docker or Podman for everyday Linux container workflows. It uses `youki` by default and supports other compatible OCI executables, including `crun` and `runc`. Filesystem history and time travel come after the core engine is stable.

> **Today:** Arca can pull images and supervise an existing non-interactive OCI bundle. **Next:** `arca run` will prepare a bundle from a stored image and launch it through the monitor.

## Repository layout

```text
arca/
├── .github/
│   └── workflows/
│       └── ci-cd.yml                    Validation, packages, and GitHub releases
├── crates/
│   ├── arca-cli/
│   │   ├── src/main.rs                 CLI parsing and exit status
│   │   └── src/commands/               Command dispatch, handlers, and pull progress
│   ├── arca-core/
│   │   ├── src/lib.rs                  Public domain API boundary
│   │   ├── src/engine/mod.rs           Engine construction, accessors, and errors
│   │   ├── src/engine/acquire.rs       Local resolution and pull policy
│   │   ├── src/engine/pull.rs          Registry transfer and import orchestration
│   │   ├── src/paths/                  XDG and storage path policy
│   │   └── src/image/                  Pulling, OCI validation, and content store
│   ├── arca-monitor/
│   │   ├── src/main.rs                 Monitor arguments and runtime selection
│   │   ├── src/supervisor.rs           Container lifecycle and cleanup
│   │   ├── src/process.rs              Workload waiting and shell exit status
│   │   └── src/lib.rs                  Atomic monitor exit records
│   ├── arca-runtime/
│   │   ├── examples/run_bundle.rs      External OCI lifecycle example
│   │   ├── src/lib.rs                  Runtime and managed container APIs
│   │   ├── src/command.rs              OCI command construction and execution
│   │   ├── src/config.rs               Executable and runtime root selection
│   │   └── src/error.rs                Runtime errors
│   └── arca-test-support/
│       └── src/lib.rs                  Shared integration-test helpers
├── hack/                               Maintainer-only utilities
├── scripts/                            Routine development commands
├── tests/                              Rust end-to-end tests of built binaries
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
arca-cli -> arca-core -> arca-monitor -> arca-runtime -> youki / crun / runc
```

`arca-core` prepares resources and launches one monitor per running container. The monitor owns runtime lifecycle mutation and exit collection. Only `arca-runtime` constructs OCI runtime commands. Tokio drives registry transfers, not container supervision.

## Module documentation

### Arca workspace modules

| Module              | Purpose                                                  | Documentation                                                                                               |
| ------------------- | -------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------- |
| `arca-cli`          | User-facing command-line interface                       | [`crates/arca-cli/src/main.rs`](crates/arca-cli/src/main.rs), [`clap` docs](https://docs.rs/clap/4.5/clap/) |
| `arca-core`         | Engine orchestration and Arca-owned domain boundary      | [`crates/arca-core/README.md`](crates/arca-core/README.md)                                                  |
| `arca-monitor`      | Per-container lifecycle and exit supervision             | [`crates/arca-monitor/README.md`](crates/arca-monitor/README.md)                                            |
| `arca-runtime`      | Adapter for external OCI executables                     | [`crates/arca-runtime/src/lib.rs`](crates/arca-runtime/src/lib.rs)                                          |
| `arca-test-support` | Shared paths and fixtures for destructive/rootless tests | [`crates/arca-test-support/src/lib.rs`](crates/arca-test-support/src/lib.rs)                                |
| Runtime examples    | Runnable references kept inside the runtime boundary     | [`crates/arca-runtime/examples/run_bundle.rs`](crates/arca-runtime/examples/run_bundle.rs)                  |
| Maintainer tools    | Dependency documentation and repository maintenance      | [`hack/README.md`](hack/README.md)                                                                          |
| Developer scripts   | Repeatable local validation and example launchers        | [`scripts/README.md`](scripts/README.md)                                                                    |
| Runtime scenarios   | Rust end-to-end and opt-in rootless checks               | [`tests/README.md`](tests/README.md)                                                                        |

## Selecting an OCI runtime

Starting with Arca `0.1.6`, the official Linux `.deb` and `.rpm` packages include [Youki 0.9.0](https://github.com/youki-dev/youki/releases/tag/v0.9.0) as `/usr/bin/youki`. Check it with `youki --version`. Youki remains a separate OCI executable, not a Rust library linked into Arca. `cargo install`, source builds and packages through `0.1.5` require a separate runtime for container execution.

You can still select [crun](https://github.com/containers/crun), [runc](https://github.com/opencontainers/runc) or another executable supporting the [monitor's command contract](crates/arca-monitor/README.md). OCI bundle compatibility alone does not guarantee compatible command flags or process parenting. `pull` and `info` do not require an installed runtime.

```bash
ARCA_RUNTIME=crun arca info
ARCA_RUNTIME=crun scripts/run-bundle-monitor.sh example /absolute/path/to/bundle
cargo run -p arca-monitor -- --runtime /usr/bin/runc --container-id example --bundle /absolute/path/to/bundle
```

`--runtime` on the monitor overrides `ARCA_RUNTIME`. Supply a single trusted executable name or path, not a shell command. `arca info` reports the configured choice without running it. Use a non-interactive bundle (`process.terminal: false`) with suitable rootless mappings.

## Sample: direct OCI lifecycle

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

`pull` and `run` automatically look for matching inline credentials. **No `--authfile` is required.** Public repositories can be pulled anonymously. If you need to select a specific Docker- or containers-compatible file, use:

```bash
arca pull --authfile /path/to/auth.json registry.example.com/team/app:v1
```

`--authfile` or, if omitted, `REGISTRY_AUTH_FILE` selects a single file. Otherwise Arca searches these locations in order on Linux:

1. `$XDG_RUNTIME_DIR/containers/auth.json` (Podman session credentials).
2. `$XDG_CONFIG_HOME/containers/auth.json` (defaults to `~/.config/containers/auth.json`).
3. `$DOCKER_CONFIG/config.json` (defaults to `~/.docker/config.json`).

Arca reads inline `auth` or `registrytoken` entries. It skips automatically discovered sources requiring external credential helpers or identity-token exchanges; explicitly selected files requiring these mechanisms are errors. To request anonymous access explicitly, select a file containing `{}`. If the registry rejects the selected credentials, Arca fails instead of silently switching identities. An anonymous denial can also mean a misspelled image name: check the resolved reference before changing credentials.

Arca does not read `registries.conf` or external signature policies. Use `--plain-http` only for a trusted registry that explicitly requires cleartext HTTP; credentials sent over that connection are not encrypted.

`arca pull` reports manifest resolution, config and layer download progress, verification, and local import on stderr. It shows live bars in a terminal and plain progress lines when redirected. Each verified blob leaves a completion line in terminal scrollback. Use `arca pull --quiet IMAGE` (`-q`) to silence progress without changing the final image and digest on stdout.

Arca streams up to four distinct blobs at once into an isolated OCI layout, checks sizes and SHA-256 digests, and preserves the selected manifest bytes and media type. It then imports verified content, deduplicates stored blobs, atomically replaces `images/index.json`, and removes temporary ingest data. A per-store `index.lock` serializes reference updates across processes without serializing downloads. Import checks the selected manifest, image configuration, layer descriptors and reachable files; compressed layer diff IDs must still be verified at unpack time.

## Image acquisition for `run` (in development)

**`arca run` currently stops after image acquisition.** A successful exit means the image is available locally, not that a container ran. The CLI reports the image and digest on stderr and reserves stdout for the future workload.

```bash
arca run alpine                 # Use the exact local reference, or pull if missing
arca run --pull=never alpine    # Local only; fail if absent
arca run --pull=always alpine   # Pull even when already stored
```

`--pull=missing` is the default. A local lookup verifies the manifest size and digest; duplicate references or damaged metadata are errors, not reasons to pull. `--authfile`, `--plain-http`, and `--quiet` work as for `arca pull`. Explicit `arca pull` still always contacts the registry.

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
├── <container-id>/                      Selected OCI runtime state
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
- The runtime root contains only ephemeral process, monitor, and OCI runtime state; it is not durable container history.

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

The package stage builds `arca` and `arca-monitor` natively on GitHub's `amd64` and `arm64` Ubuntu runners. It downloads pinned, SHA-256-verified builds of nFPM and the static Youki runtime. [`nfpm.yaml`](nfpm.yaml) includes Youki and its license in both formats. CI extracts each package, compares the packaged files with the verified originals and runs `youki --version`. Installation requires no post-install download. If another package already owns `/usr/bin/youki`, do not force an overwrite; use a source build with the existing runtime instead.

To publish version `0.1.6`, first commit the version bump and merge or push it to `main`. Then tag the release commit on `main`:

```bash
git switch main
git pull --ff-only origin main
git tag -a v0.1.6 -m "Release v0.1.6"
git push origin v0.1.6
```

For tag builds, the validation gate verifies that the tagged commit belongs to `main` and that the tag equals `v` plus the Cargo package version. You can also start a run from **Actions → CI/CD → Run workflow**: select the tag to publish a release, or `main` to build packages as workflow artifacts only.

To enforce CI before merging, configure a GitHub ruleset or branch-protection rule for `main` that requires pull requests and the **Validate** status check. The workflow defines the check, while the repository rule prevents maintainers from merging around it.

To create packages locally on Linux, install nFPM, curl, tar, and coreutils. Use `ARCA_PACKAGE_ARCH=arm64` instead on an ARM64 host. Run from the repository root:

```bash
export ARCA_VERSION=0.1.6 ARCA_PACKAGE_ARCH=amd64
cargo build --release --locked -p arca-cli -p arca-monitor
scripts/prepare-youki.sh
mkdir -p dist
nfpm package --config nfpm.yaml --packager deb --target dist/
nfpm package --config nfpm.yaml --packager rpm --target dist/
```

On AMD64 Ubuntu, install or upgrade from the directory containing the downloaded package:

```bash
sudo apt install ./arca_0.1.6-1_amd64.deb
/usr/bin/arca --version
/usr/bin/youki --version
```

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

## Roadmap

### First: a dependable general-purpose engine

1. **Foreground `arca run`** — resolve locally, pull only on a miss, prepare an isolated writable rootfs and OCI bundle, launch the monitor and propagate the workload's exit status.
2. **Lifecycle and recovery** — persist container identity, runtime selection and state; support create, start, list, inspect, wait, stop, restart and remove. Reconcile interrupted operations.
3. **Supervision and interaction** — add detached execution, signal forwarding, logs, exec, attach, TTYs, health checks and restart policies.
4. **Storage, isolation and networking** — support persistent writable layers, volumes, bind mounts, resource limits, rootless networks, DNS and published ports.
5. **Image and application workflows** — manage, build, import, export and push images; define and test the supported CLI, API and Compose workflows against Docker and Podman.
6. **Stabilize** — exercise upgrades, crash recovery, concurrent operations and long-running workloads on supported platforms and OCI runtimes. Publish tested compatibility and known differences, not a blanket drop-in compatibility claim.

### Then: Arca-specific filesystem history

Start versioned filesystem generations, stopped-container snapshots, timelines, non-destructive rollback, branching, logical diffs and the desktop timeline only after the engine passes the stability checks above. Ordinary writable storage and recovery belong to the core engine and are not deferred.

## Design constraints

- A container uses the same OCI executable and root for its entire lifecycle.
- SQLite metadata is reconciled with real processes, cgroups, mounts, networks, helpers, and runtime state.
- Multi-resource operations use a durable recovery journal.
- Rollback is non-destructive by default.
- Initial snapshots exclude process memory and external volume data.
- Filesystem rollback is not process restoration.
- Rootless behavior is tested continuously.

## License

Arca is licensed under the [Apache License, Version 2.0](LICENSE).
