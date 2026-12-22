# Maintainer utilities

`hack/` contains repository-maintenance helpers. These commands are useful while
changing dependencies or generated documentation, but they are not part of the
Arca user interface.

- `runtime-docs.sh` generates Rustdoc for the OCI runtime adapter and prints the generated index path.

Normal build and test commands belong in `scripts/`; destructive runtime scenarios
belong in `tests/`.
