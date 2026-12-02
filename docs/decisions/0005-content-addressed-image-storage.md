# ADR 0005: Use content-addressed OCI image storage

- Status: Accepted
- Date: 2026-11-29

## Decision

Arca stores image manifests, configurations, and compressed layers as immutable,
content-addressed blobs. SHA-256 is the initially supported digest algorithm. Image
names and tags are mutable references to immutable manifest digests; they are not
used as filesystem paths or permanent image identities.

Arca pulls directly from the registry into a unique temporary OCI Image Layout
under `images/ingest/` and validates the layout before importing blobs into the shared
`images/blobs/sha256/` store. A failed or interrupted pull must not make partial
content visible as a complete image.

Compressed image content, unpacked filesystem snapshots, generated runtime bundles,
and transient runtime state remain separate:

```text
$XDG_DATA_HOME/arca/
├── images/
│   ├── blobs/sha256/
│   └── ingest/
├── snapshots/
├── bundles/
└── generations/

$XDG_STATE_HOME/arca/
├── arca.db
└── journal/

$XDG_RUNTIME_DIR/arca/
├── <container-id>/
└── monitors/
```

Arca owns this store. It does not write into Podman's `containers/storage` or
Docker's private storage directories. SQLite will index references and relationships,
but blob files and their verified digests remain independently observable and
reconcilable.

## Consequences

- Images sharing a manifest, configuration, or layer can share one stored blob.
- Pulls require temporary ingest, digest verification, atomic promotion, and cleanup.
- Deleting a tag does not necessarily delete content; garbage collection removes only
  blobs unreachable from images, containers, snapshots, generations, or active work.
- Unpacked layers and writable container filesystems are managed separately from
  compressed registry content.
- Reference updates and concurrent pulls require durable metadata, locking, and
  recovery work in later milestones.
