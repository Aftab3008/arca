# Workspace test scenarios

Ordinary Rust unit and integration tests remain next to their owning crates so
`cargo test --workspace` discovers them. This directory is reserved for
CLI smoke tests and destructive Linux runtime scenarios.

- `python3 tests/native-pull.py target/release/arca` pulls from an in-process
  loopback registry with an empty `PATH` and checks the published image store.
  The packaging jobs run this against each release binary.
- `rootless-runtime.sh <bundle>` verifies that unprivileged user namespaces are
  available and runs the bundle under `arca-monitor` with a unique ID.

Runtime scenarios require Linux, cgroup v2, a valid OCI bundle, and storage on a
local Linux filesystem. Use `/home/arca/arca-test-data` or set `ARCA_TEST_ROOT`;
do not use host-shared or network filesystems for bundles and container data.
