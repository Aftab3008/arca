#!/bin/sh
set -eu

repo_root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$repo_root"

cargo doc -p arca-runtime --no-deps
printf 'Runtime adapter documentation: %s\n' "$repo_root/target/doc/arca_runtime/index.html"
