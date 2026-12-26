#!/bin/sh
# Stage the upstream static runtime for nFPM, never on the installation host.
set -eu

repo_root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
version=0.9.0
case "${ARCA_PACKAGE_ARCH:-}" in
    amd64)
        arch=x86_64
        sha256=5b6b60af78be6b153253c695eab98aa4aa711db80dcc1bc03566a5dad1dbffc2
        ;;
    arm64)
        arch=aarch64
        sha256=1cbd7ed6e38af7fd0a132c11ff72762636a31e304cfc6dd3706bda70f2f3b752
        ;;
    *)
        echo 'Set ARCA_PACKAGE_ARCH to amd64 or arm64.' >&2
        exit 1
        ;;
esac

if [ "$(uname -m)" != "$arch" ]; then
    echo "ARCA_PACKAGE_ARCH must match the native build host ($arch required)." >&2
    exit 1
fi

stage="$repo_root/target/packaging"
mkdir -p "$stage"
tmp=$(mktemp -d "$stage/.youki.XXXXXXXX")
trap 'rm -rf -- "$tmp"' EXIT
cd "$tmp"
curl --fail --location --silent --show-error --proto '=https' --retry 3 --max-time 120 \
    "https://github.com/youki-dev/youki/releases/download/v$version/youki-$version-$arch-musl.tar.gz" \
    --output youki.tar.gz
printf '%s  youki.tar.gz\n' "$sha256" | sha256sum --check --strict
tar -xzf youki.tar.gz --no-same-owner youki LICENSE
./youki --version | grep -Fx "youki version: $version"
install -m 0755 youki "$stage/youki"
install -m 0644 LICENSE "$stage/youki-LICENSE"
