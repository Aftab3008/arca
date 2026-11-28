# Maintainer utilities

`hack/` contains repository-maintenance helpers. These commands are useful while
changing dependencies or generated documentation, but they are not part of the
Arca user interface.

- `libcontainer-docs.sh` generates Rustdoc for the exact `libcontainer` version
  selected by the workspace and prints the generated index path.

Normal build and test commands belong in `scripts/`; destructive runtime scenarios
belong in `tests/`.
