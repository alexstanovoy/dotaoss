#!/usr/bin/env bash
# Build the client immediately preceding the definition-name removal, without admitting its wire.
set -euo pipefail
root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
base=0bb400bad81a3d614f02a31417b31dbc4eac4b66
cache=${CARGO_TARGET_DIR:-$root/target}/replaced_client
mkdir -p -- "$cache"
cache=$(cd -- "$cache" && pwd)
peer_src=$root/crates/bota_server/tests/wire/replaced_peer.rs
stamp=$(printf '%s\n%s\n%s\n' "$base" "$(sha256sum "$peer_src" | awk '{print $1}')" "$(rustc -vV)" | sha256sum | awk '{print $1}')
if [ -x "$cache/peer" ] && [ -f "$cache/peer.stamp" ] && [ "$(cat "$cache/peer.stamp")" = "$stamp" ]; then
    exit 0
fi
work=$(mktemp -d "$cache/source.XXXXXX")
trap 'rm -rf -- "$work"' EXIT
mkdir "$work/bota"
git -C "$root" archive "$base" | tar -x -C "$work/bota"
ln -s -- "$root/../radovid" "$work/radovid"
mkdir -p "$work/bota/crates/bota_client_core/examples"
cp "$peer_src" "$work/bota/crates/bota_client_core/examples/replaced_peer.rs"
cargo build --offline --release --manifest-path "$work/bota/Cargo.toml" \
    --target-dir "$cache/build" -p bota_client_core --example replaced_peer
cp "$cache/build/release/examples/replaced_peer" "$cache/peer.tmp.$$"
mv -f "$cache/peer.tmp.$$" "$cache/peer"
printf '%s\n' "$stamp" > "$cache/peer.stamp"
