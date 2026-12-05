#!/usr/bin/env bash
set -euo pipefail
cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.."

target=x86_64-unknown-linux-gnu
if [[ $(uname -s) != Linux || $(uname -m) != x86_64 ]]; then
    echo "Build the beta on Linux x86-64" >&2
    exit 1
fi
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-target}"
cargo build --release --locked --target "$target"
bin="$CARGO_TARGET_DIR/$target/release/pockettrace"
version=$("$bin" --version)
version=${version#pockettrace }
if [[ ! $version =~ ^[0-9]+\.[0-9]+\.[0-9]+-beta\.[0-9]+$ ]]; then
    echo "Expected a beta version, got $version" >&2
    exit 1
fi

name="pockettrace-$version-linux-x86_64"
out="$CARGO_TARGET_DIR/beta"
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
mkdir -p -- "$out" "$tmp/$name"
install -m 0755 "$bin" "$tmp/$name/pockettrace"
install -m 0644 LICENSE "$tmp/$name/LICENSE"
install -m 0644 examples/traces.json "$tmp/$name/traces.json"
install -m 0644 docs/BETA.md "$tmp/$name/README.md"
cargo metadata --locked --format-version 1 --filter-platform "$target" \
    | python3 scripts/third-party-notices.py > "$tmp/$name/THIRD-PARTY-NOTICES.txt"

tar -C "$tmp" -czf "$out/$name.tar.gz" "$name"
(cd "$out" && sha256sum "$name.tar.gz" > "$name.tar.gz.sha256")
printf '%s\n' "$out/$name.tar.gz"
