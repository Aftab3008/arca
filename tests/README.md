# Rust tests

- `crates/<crate>/src/tests/<module>_tests.rs`: unit tests, registered with `#[cfg(test)]` in the owning crate. Use the directory name for `mod.rs`, e.g. `paths_tests.rs`.
- `crates/<crate>/tests/`: Cargo integration tests of a crate's public interface or a binary with a fake backend.
- `tests/`: end-to-end tests that launch actual binaries. The workspace root is a virtual manifest, so each file is registered as a `[[test]]` target in the corresponding binary package. Cargo supplies `CARGO_BIN_EXE_arca` or `CARGO_BIN_EXE_arca-monitor`.

```bash
cargo test --workspace --locked
cargo test --locked -p arca-core store_tests
cargo test --release --locked -p arca-cli --test native_pull
```

`native_pull` uses the shared loopback registry, isolated XDG directories, an empty `PATH` and a pseudo-terminal. It checks progress, `NO_COLOR`, quiet mode, stored bytes, and failure cleanup without contacting a public registry.

## Opt-in rootless execution

Use a trusted, disposable, non-interactive OCI bundle on a local Linux filesystem. Its workload actually runs and can write to its rootfs. Run as an unprivileged user with user namespaces and an installed OCI runtime. The example expects a workload that exits with code 7; `ARCA_EXPECTED_EXIT` defaults to 0.

```bash
ARCA_RUNTIME=crun ARCA_TEST_BUNDLE=/home/arca/arca-test-data/bundles/alpine ARCA_EXPECTED_EXIT=7 \
  cargo test --locked -p arca-monitor --test rootless_runtime -- --ignored
```

Temporary runtime state goes under `ARCA_TEST_ROOT` (default `/home/arca/arca-test-data`). The test checks the monitor's exit status, `exit.json` and runtime cleanup.
