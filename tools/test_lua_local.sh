#!/usr/bin/env bash
# Explicit optional local-source conformance; no sources are fetched or recorded.
set -euo pipefail
: "${DOTAOSS_LUA_LOCAL_PACK:?set DOTAOSS_LUA_LOCAL_PACK to a local source directory}"
cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.."
cargo test -p dotaoss_lua --profile test-release --features native --test runtime_sandbox local_scripts:: -- --ignored
