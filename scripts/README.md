# Developer scripts

`scripts/` contains repeatable, non-destructive commands used during normal Arca
development.

- `check.sh` runs the same formatting, compilation, lint, and test checks as CI.
- `prepare-youki.sh` downloads the pinned upstream Youki archive for `ARCA_PACKAGE_ARCH=amd64` or `arm64`, verifies its SHA-256, and stages the binary and license under `target/packaging/` for nFPM. It does not install anything on the host.
- `run-bundle-example.sh` runs the low-level `arca-runtime` reference example.
- `run-bundle-monitor.sh` runs an OCI bundle under the production-oriented
  per-container monitor boundary.

Run scripts from any working directory; each script resolves the repository root.
