#!/usr/bin/env bash
# Extended merge/nightly gate: standard tools/gate.sh, allocation budgets,
# pinned top-2 public Git Workshop 5v5 determinism verification (Linux only),
# and optional local .dem conformance.
#
#   tools/extended_gate.sh                    full extended gate
#   EXTENDED_ONLY=1 tools/extended_gate.sh    skip standard tools/gate.sh
#   SKIP_WORKSHOP=1 tools/extended_gate.sh    skip the 5v5 Workshop determinism check
#   RECORD=1 tools/extended_gate.sh           record/re-pin baseline (NEVER prints EXTENDED-GATE-OK)
#
# Environment:
#   EXTENDED_ONLY=1                   skip tools/gate.sh (run extended checks only)
#   SKIP_WORKSHOP=1                   skip Workshop 5v5 determinism check
#   RECORD=1                          explicit pin recording mode (creates one-shot token, prints EXTENDED-GATE-RECORDED)
#   RECORD_MAX_TICKS=N                explicit horizon override in RECORD=1 mode (leaked DOTAOSS_WORKSHOP_MAX_TICKS is scrubbed)
#   DOTAOSS_WORKSHOP_PIN_FILE=FILE    pin JSON (default: tools/workshop_determinism_pin.json; custom pin qualifies final OK)
#   DOTAOSS_WORKSHOP_CACHE_DIR=DIR    immutable <name>@<commit> checkout cache
#                                     (default: ${XDG_CACHE_HOME:-$HOME/.cache}/dotaoss/workshop-bots)
#   DOTAOSS_WORKSHOP_GIT_CACHE=DIR    optional local mirror dir containing <name> git repos (offline clone)
#   DOTAOSS_WORKSHOP_TAPE_FILE=FILE   optional DWTAPE01 tape for exact-tick divergence reporting
#                                     (explicitly set but missing/unreadable fails loudly in verify mode)
#   DOTAOSS_TEST_DEM_DIR=DIR          optional local .dem.zst corpus dir for parity_v3_s03 conformance
#
# Prints EXTENDED-GATE-OK only when every enabled verification step passes on the default committed pin
# (including the WORKSHOP-PIN-VERIFIED sentinel), EXTENDED-GATE-OK (custom pin) or
# EXTENDED-GATE-OK (skipped: workshop) when qualified, EXTENDED-GATE-RECORDED in RECORD=1 mode, or
# EXTENDED-GATE-FAIL <step> on failure.
set -uo pipefail

abspath() {
    python3 -c 'import os, sys; print(os.path.abspath(sys.argv[1]))' "$1"
}

sha256_file() {
    python3 -c 'import hashlib, pathlib, sys; print(hashlib.sha256(pathlib.Path(sys.argv[1]).read_bytes()).hexdigest())' "$1"
}

# Resolve caller-provided paths against the caller's cwd BEFORE changing directory to repo root.
here=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)
default_pin=$(abspath "$here/tools/workshop_determinism_pin.json")
pin_file=$(abspath "${DOTAOSS_WORKSHOP_PIN_FILE:-$default_pin}")
custom_pin=0
if [ "$pin_file" != "$default_pin" ]; then
    custom_pin=1
fi
cache_dir=$(abspath "${DOTAOSS_WORKSHOP_CACHE_DIR:-${XDG_CACHE_HOME:-$HOME/.cache}/dotaoss/workshop-bots}")
git_cache=""
if [ -n "${DOTAOSS_WORKSHOP_GIT_CACHE:-}" ]; then
    git_cache=$(abspath "$DOTAOSS_WORKSHOP_GIT_CACHE")
fi
tape_file=""
if [ -n "${DOTAOSS_WORKSHOP_TAPE_FILE:-}" ]; then
    tape_file=$(abspath "$DOTAOSS_WORKSHOP_TAPE_FILE")
fi
dem_dir=""
if [ -n "${DOTAOSS_TEST_DEM_DIR:-}" ]; then
    dem_dir=$(abspath "$DOTAOSS_TEST_DEM_DIR")
fi

cd "$here" || exit 2

tmp_log=""
record_token=""
cleanup() {
    if [ -n "$tmp_log" ] && [ -f "$tmp_log" ]; then
        rm -f "$tmp_log"
    fi
    if [ -n "$record_token" ] && [ -f "$record_token" ]; then
        rm -f "$record_token"
    fi
}
trap cleanup EXIT

fail_step() {
    echo "EXTENDED-GATE-FAIL $1" >&2
    exit 1
}

run_step() {
    local step_name=$1
    shift
    echo "== extended:$step_name"
    local began=$SECONDS
    "$@"
    local rc=$?
    if [ "$rc" -ne 0 ]; then
        echo "extended:$step_name failed after $((SECONDS - began))s (rc=$rc)" >&2
        fail_step "$step_name"
    fi
    echo "   extended:$step_name ok ($((SECONDS - began))s)"
}

fetch_workshop_packs() {
    local no_verify_digest=$1
    local fetch_args=(--pin "$pin_file" --cache-dir "$cache_dir" --format lines)
    if [ -n "$git_cache" ]; then
        fetch_args+=(--git-cache "$git_cache")
    fi
    if [ "$no_verify_digest" = 1 ]; then
        fetch_args+=(--no-verify-digest)
    fi

    echo "== extended:workshop-fetch"
    local began=$SECONDS
    local fetch_out rc
    fetch_out=$(python3 "$here/tools/bisect_workshop_determinism.py" fetch "${fetch_args[@]}")
    rc=$?
    if [ "$rc" -ne 0 ]; then
        echo "extended:workshop-fetch failed (rc=$rc)" >&2
        fail_step workshop-fetch
    fi
    mapfile -t pack_dirs <<< "$fetch_out"
    if [ "${#pack_dirs[@]}" -ne 2 ] || [ -z "${pack_dirs[0]}" ] || [ -z "${pack_dirs[1]}" ]; then
        echo "extended:workshop-fetch returned unexpected output (${#pack_dirs[@]} lines)" >&2
        fail_step workshop-fetch
    fi
    rad_dir=${pack_dirs[0]}
    dire_dir=${pack_dirs[1]}
    echo "   radiant: $rad_dir"
    echo "   dire:    $dire_dir"
    echo "   extended:workshop-fetch ok ($((SECONDS - began))s)"
}

# Explicit record mode: records pin + optional tape, NEVER prints EXTENDED-GATE-OK.
if [ "${RECORD:-0}" = 1 ]; then
    fetch_workshop_packs 1
    tmp_log=$(mktemp "${TMPDIR:-/tmp}/dotaoss-workshop-record.XXXXXX")
    record_token=$(mktemp "${TMPDIR:-/tmp}/dotaoss-workshop-record-token.XXXXXX")
    rec_env=(
        -u DOTAOSS_WORKSHOP_DUMP_TICK
        -u DOTAOSS_WORKSHOP_STOP_AFTER_DUMP
        -u DOTAOSS_WORKSHOP_DUMP_TAPE
        -u DOTAOSS_WORKSHOP_MAX_TICKS
    )
    if [ -z "$tape_file" ]; then
        rec_env+=(-u DOTAOSS_WORKSHOP_TAPE_FILE)
    fi
    rec_env+=(
        "DOTAOSS_WORKSHOP_RECORD_PIN=1"
        "DOTAOSS_WORKSHOP_RECORD_TOKEN=$record_token"
        "DOTAOSS_WORKSHOP_PACK_RADIANT=$rad_dir"
        "DOTAOSS_WORKSHOP_PACK_DIRE=$dire_dir"
        "DOTAOSS_WORKSHOP_PIN_FILE=$pin_file"
    )
    if [ -n "${RECORD_MAX_TICKS:-}" ]; then
        echo "   WARNING: RECORD_MAX_TICKS=$RECORD_MAX_TICKS overrides pin horizon!" >&2
        rec_env+=("DOTAOSS_WORKSHOP_MAX_TICKS=$RECORD_MAX_TICKS")
    fi
    if [ -n "$tape_file" ]; then
        rec_env+=("DOTAOSS_WORKSHOP_TAPE_FILE=$tape_file")
    fi
    echo "== extended:workshop-record"
    echo "   pin:     $pin_file"
    began=$SECONDS
    env "${rec_env[@]}" cargo test --profile test-release -p dotaoss_lua --features native \
        --test workshop_determinism workshop_top2_5v5_determinism_pin \
        -- --ignored --exact --nocapture | tee "$tmp_log"
    rc=${PIPESTATUS[0]}
    if [ "$rc" -ne 0 ] || ! grep -q '^WORKSHOP-PIN-RECORDED 0x[0-9a-f]\{16\}$' "$tmp_log"; then
        echo "extended:workshop-record failed or missing WORKSHOP-PIN-RECORDED sentinel (rc=$rc)" >&2
        fail_step workshop-record
    fi
    pin_sha=$(sha256_file "$pin_file")
    echo "   recorded pin sha256:$pin_sha"
    echo "   extended:workshop-record ok ($((SECONDS - began))s)"
    echo "EXTENDED-GATE-RECORDED"
    exit 0
fi

# 1. Standard merge gate (unless EXTENDED_ONLY=1)
if [ "${EXTENDED_ONLY:-0}" = 1 ]; then
    echo "== extended:gate: skipped (EXTENDED_ONLY=1)"
else
    run_step gate tools/gate.sh
fi

# 2. Allocation regression checks
run_step alloc-budgets cargo test --profile test-release -p dotaoss_world \
    --test steady_state_alloc --test laning_alloc_budget

# 3. Top-2 public Git Workshop 5v5 determinism gate (unless SKIP_WORKSHOP=1)
if [ "${SKIP_WORKSHOP:-0}" = 1 ]; then
    echo "== extended:workshop-determinism: skipped (SKIP_WORKSHOP=1)"
else
    fetch_workshop_packs 0
    pin_sha=$(sha256_file "$pin_file") || fail_step workshop-determinism
    tmp_log=$(mktemp "${TMPDIR:-/tmp}/dotaoss-workshop-verify.XXXXXX")
    # Scrub every debug/record override so verify mode is strictly fail-closed.
    verify_env=(
        -u DOTAOSS_WORKSHOP_RECORD_PIN
        -u DOTAOSS_WORKSHOP_RECORD_TOKEN
        -u DOTAOSS_WORKSHOP_DUMP_TICK
        -u DOTAOSS_WORKSHOP_STOP_AFTER_DUMP
        -u DOTAOSS_WORKSHOP_DUMP_TAPE
        -u DOTAOSS_WORKSHOP_MAX_TICKS
    )
    if [ -z "$tape_file" ]; then
        verify_env+=(-u DOTAOSS_WORKSHOP_TAPE_FILE)
    fi
    verify_env+=(
        "DOTAOSS_WORKSHOP_PACK_RADIANT=$rad_dir"
        "DOTAOSS_WORKSHOP_PACK_DIRE=$dire_dir"
        "DOTAOSS_WORKSHOP_PIN_FILE=$pin_file"
    )
    if [ -n "$tape_file" ]; then
        verify_env+=("DOTAOSS_WORKSHOP_TAPE_FILE=$tape_file")
    fi
    echo "== extended:workshop-determinism"
    echo "   pin:     $pin_file (sha256:$pin_sha)"
    began=$SECONDS
    env "${verify_env[@]}" cargo test --profile test-release -p dotaoss_lua --features native \
        --test workshop_determinism workshop_top2_5v5_determinism_pin \
        -- --ignored --exact --nocapture | tee "$tmp_log"
    rc=${PIPESTATUS[0]}
    if [ "$rc" -ne 0 ]; then
        echo "extended:workshop-determinism failed after $((SECONDS - began))s (rc=$rc)" >&2
        fail_step workshop-determinism
    fi
    if ! grep -q '^WORKSHOP-PIN-VERIFIED 0x[0-9a-f]\{16\}$' "$tmp_log"; then
        echo "extended:workshop-determinism did not emit WORKSHOP-PIN-VERIFIED sentinel (0 tests ran or skipped?)" >&2
        fail_step workshop-determinism
    fi
    echo "   extended:workshop-determinism ok ($((SECONDS - began))s)"
fi

# 4. Optional local .dem conformance
if [ -n "$dem_dir" ]; then
    run_step dem-conformance env "DOTAOSS_TEST_DEM_DIR=$dem_dir" \
        cargo test --profile test-release -p dotaoss_dem_convert \
        --test parity_v3_s03 -- --ignored --nocapture
else
    echo "== extended:dem-conformance: skipped (DOTAOSS_TEST_DEM_DIR unset)"
fi

if [ "${SKIP_WORKSHOP:-0}" = 1 ]; then
    echo "EXTENDED-GATE-OK (skipped: workshop)"
elif [ "$custom_pin" = 1 ]; then
    echo "EXTENDED-GATE-OK (custom pin)"
else
    echo "EXTENDED-GATE-OK"
fi
