# arca-core

`arca-core` owns Arca's engine orchestration and domain model. Higher-level clients
use the types re-exported by `src/lib.rs`; low-level youki types remain isolated in
`arca-runtime`.

## Source layout

```text
src/
├── lib.rs                          Small public API and module boundary
├── engine/
│   └── mod.rs                      Engine construction and pull orchestration
├── paths/
│   ├── mod.rs                      XDG roots and derived storage paths
│   └── tests.rs                    Path derivation and directory tests
└── image/
    ├── mod.rs                      Image module API and test registration
    ├── reference.rs                Registry image-reference domain type
    ├── reference_tests.rs
    ├── digest.rs                   OCI SHA-256 content-digest domain type
    ├── digest_tests.rs
    ├── oci_layout.rs               Temporary OCI Image Layout validation
    ├── oci_layout_tests.rs
    ├── registry.rs                 Native registry-to-OCI transfer
    ├── registry_tests.rs
    ├── registry_auth.rs            Inline registry credential lookup
    ├── registry_auth_tests.rs
    ├── store.rs                    Verified, content-addressed blob storage
    └── store_tests.rs
```

## Module responsibilities

### `lib.rs`

Declares the private modules and re-exports Arca's supported public types. Callers
continue to import types from the crate root:

```rust
use arca_core::{Engine, ImageReference, StoredImage};
```

They do not depend on internal paths such as `arca_core::image::store`.

### `engine`

Coordinates services and owns operation sequencing. `Engine::pull_image` creates
isolated ingest storage, pulls a registry image with `oci-client`, and imports the
validated OCI layout into the content store. The engine depends on `paths`, `image`, and
`arca-runtime`; those modules do not depend on the engine.

### `paths`

Owns XDG runtime, data, and state resolution and all derived Arca filesystem paths.
It creates required directories but does not implement image or runtime operations.

### `image`

Contains the complete image bounded context:

- `reference`: validates user-provided registry references;
- `digest`: validates immutable SHA-256 content identities;
- `oci_layout`: validates temporary OCI layouts;
- `registry`: resolves manifests and streams verified registry blobs into ingest;
- `registry_auth`: resolves inline credentials without invoking helpers;
- `store`: verifies, deduplicates, and indexes durable image content.

Tests remain separate source files next to the implementation they cover. They are
registered with `#[cfg(test)]`, so they are excluded from production builds.

## Dependency direction

```text
arca-cli
    ↓
engine
    ├── paths
    ├── image
    │   ├── reference
    │   ├── digest
    │   ├── oci_layout
    │   ├── registry
    │   ├── registry_auth
    │   └── store
    └── arca-runtime
            ↓
      libcontainer
```

Keep orchestration in `engine`, reusable image behavior in `image`, and filesystem
location policy in `paths`. Add a new top-level module only when it represents a
separate domain such as containers, snapshots, networking, or persistent state.
