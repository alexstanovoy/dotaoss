#!/usr/bin/env bash
# Fast incremental inner-loop test runner (`test-fast` profile with sccache disabled so rustc incremental works).
set -euo pipefail
exec env RUSTC_WRAPPER="" cargo test --profile test-fast "$@"
