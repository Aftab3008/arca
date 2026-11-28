# Workspace test scenarios

Ordinary Rust unit and integration tests remain next to their owning crates so
`cargo test --workspace` discovers them. This directory is reserved for
cross-crate and destructive Linux runtime scenarios.

- `rootless-runtime.sh <bundle>` verifies that unprivileged user namespaces are
  available and runs the `arca-runtime` lifecycle example with a unique ID.

Runtime scenarios require Linux, cgroup v2, a valid OCI bundle, and storage on a
local Linux filesystem. Use `/home/arca/arca-test-data` or set `ARCA_TEST_ROOT`;
do not use host-shared or network filesystems for bundles and container data.
