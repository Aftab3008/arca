#!/bin/sh
set -eu

repo_root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$repo_root"

cargo doc -p libcontainer --no-deps
printf 'libcontainer documentation: %s\n' "$repo_root/target/doc/libcontainer/index.html"
