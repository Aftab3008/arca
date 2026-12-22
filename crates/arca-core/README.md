# arca-core

`arca-core` owns Arca's engine orchestration and domain model. Higher-level clients
use the types re-exported by `src/lib.rs`; external OCI runtime command handling stays in
`arca-runtime`.

## Source layout

```text
src/
├── lib.rs                          Small public API and module boundary
├── engine/
│   ├── mod.rs                      Engine construction, accessors and errors
│   ├── acquire.rs                  Policy-based local lookup and registry acquisition
│   └── pull.rs                     Registry transfer and import orchestration
├── paths/
│   └── mod.rs                      XDG roots and derived storage paths
├── image/
│   ├── mod.rs                      Image module API and test registration
│   ├── policy.rs                   Image acquisition policies
│   ├── reference.rs                Registry image-reference domain type
│   ├── digest.rs                   OCI SHA-256 content-digest domain type
│   ├── oci_layout.rs               Temporary OCI Image Layout validation
│   ├── registry.rs                 Native registry-to-OCI transfer
│   ├── registry_auth.rs            Inline registry credential lookup
│   └── store.rs                    Verified, content-addressed blob storage
└── tests/                          Unit tests named <module>_tests.rs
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

`Engine::ensure_image` applies `PullPolicy` before downloading. Local resolution
runs on Tokio's blocking pool because it reads the index and verifies the manifest.
Only a missing reference, not a storage error, allows `Missing` to fall back to a pull.

`Engine::pull_image` creates
isolated ingest storage, pulls a registry image with `oci-client`, and imports the
validated OCI layout into the content store. The engine depends on `paths`, `image`, and
`arca-runtime`; those modules do not depend on the engine.

### `paths`

Shares runtime root resolution with `arca-runtime` and owns XDG data, state and derived storage paths.
It creates required directories but does not implement image or runtime operations.

### `image`

Contains the complete image bounded context:

- `policy`: defines `Always`, `Missing` (default), and `Never`;
- `reference`: validates user-provided registry references;
- `digest`: validates immutable SHA-256 content identities;
- `oci_layout`: validates temporary OCI layouts;
- `registry`: resolves manifests and streams verified registry blobs into ingest;
- `registry_auth`: resolves inline credentials without invoking helpers;
- `store`: verifies, deduplicates, and indexes durable image content.

Unit tests live in `src/tests/` (for example, `store_tests.rs`). `#[cfg(test)]`
and `#[path]` register them inside the relevant module without exposing private APIs.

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
      OCI executable (via the monitor for lifecycle operations)
```

Keep orchestration in `engine`, reusable image behavior in `image`, and filesystem
location policy in `paths`. Add a new top-level module only when it represents a
separate domain such as containers, snapshots, networking, or persistent state.
