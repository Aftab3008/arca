#!/bin/sh
set -eu

if [ "$#" -ne 1 ]; then
    printf 'usage: %s <absolute-oci-bundle>\n' "$0" >&2
    exit 2
fi

bundle=$1
if [ ! -f "$bundle/config.json" ]; then
    printf 'error: OCI config not found: %s/config.json\n' "$bundle" >&2
    exit 1
fi

if ! unshare --user --map-root-user true; then
    printf 'error: unprivileged user namespaces are unavailable\n' >&2
    exit 1
fi

repo_root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
container_id="arca-rootless-test-$$"

"$repo_root/scripts/run-bundle-example.sh" "$container_id" "$bundle"
