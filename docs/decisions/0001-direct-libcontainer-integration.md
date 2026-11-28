# ADR 0001: Integrate youki libcontainer directly

- Status: Accepted
- Date: 2026-11-28

## Decision

Arca calls youki's `libcontainer` library directly through the `arca-runtime` crate. The dependency is pinned to revision `4b4af1efe9feafcc1ffcc4a9b709ae909719bf01` and must not leak youki-owned types into other production crates.

## Consequences

- Arca can orchestrate the runtime without shelling out to a youki executable.
- `arca-runtime` absorbs upstream API changes and translates errors and state into Arca-owned types.
- Upgrading youki is an explicit, tested change.
- Examples and integration tests that use `libcontainer` directly remain inside the `arca-runtime` package.
