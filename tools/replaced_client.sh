#!/usr/bin/env bash
# Build the client immediately preceding the definition-name removal, without admitting its wire.
set -euo pipefail
root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
base=783b53fd93802b700fd094bb277a025ecfa6feb7
cache=${CARGO_TARGET_DIR:-$root/target}/replaced_client
mkdir -p -- "$cache"
cache=$(cd -- "$cache" && pwd)
peer_src=$root/crates/dotaoss_server/tests/wire/replaced_peer.rs
stamp=$(printf '%s\n%s\n%s\n' "$base" "$(sha256sum "$peer_src" | awk '{print $1}')" "$(rustc -vV)" | sha256sum | awk '{print $1}')
if [ -x "$cache/peer" ] && [ -f "$cache/peer.stamp" ] && [ "$(cat "$cache/peer.stamp")" = "$stamp" ]; then
    exit 0
fi
work=$(mktemp -d "$cache/source.XXXXXX")
trap 'rm -rf -- "$work"' EXIT
mkdir "$work/replaced"
git -C "$root" archive "$base" | tar -x -C "$work/replaced"
ln -s -- "$root/../radovid" "$work/radovid"
# Historical commit 783b53fd pre-dates the bota -> dotaoss rename; its crate is bota_client_core.
mkdir -p "$work/replaced/crates/bota_client_core/examples"
cp "$peer_src" "$work/replaced/crates/bota_client_core/examples/replaced_peer.rs"
cargo build --offline --release --manifest-path "$work/replaced/Cargo.toml" \
    --target-dir "$cache/build" -p bota_client_core --example replaced_peer
cp "$cache/build/release/examples/replaced_peer" "$cache/peer.tmp.$$"
mv -f "$cache/peer.tmp.$$" "$cache/peer"
printf '%s\n' "$stamp" > "$cache/peer.stamp"
