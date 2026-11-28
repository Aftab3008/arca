# Developer scripts

`scripts/` contains repeatable, non-destructive commands used during normal Arca
development.

- `check.sh` runs the same formatting, compilation, lint, and test checks as CI.
- `run-bundle-example.sh` runs the `arca-runtime` lifecycle example against an
  existing OCI bundle.

Run scripts from any working directory; each script resolves the repository root.
