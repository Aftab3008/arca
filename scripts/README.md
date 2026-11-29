# Developer scripts

`scripts/` contains repeatable, non-destructive commands used during normal Arca
development.

- `check.sh` runs the same formatting, compilation, lint, and test checks as CI.
- `run-bundle-example.sh` runs the low-level `arca-runtime` reference example.
- `run-bundle-monitor.sh` runs an OCI bundle under the production-oriented
  per-container monitor boundary.

Run scripts from any working directory; each script resolves the repository root.
