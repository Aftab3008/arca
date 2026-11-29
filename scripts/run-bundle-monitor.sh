#!/bin/sh
set -eu

if [ "$#" -ne 2 ]; then
    printf 'usage: %s <container-id> <absolute-oci-bundle>\n' "$0" >&2
    exit 2
fi

container_id=$1
bundle=$2

if [ ! -f "$bundle/config.json" ]; then
    printf 'error: OCI config not found: %s/config.json\n' "$bundle" >&2
    exit 1
fi

repo_root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$repo_root"

cargo run -p arca-monitor -- \
    --container-id "$container_id" \
    --bundle "$bundle"
