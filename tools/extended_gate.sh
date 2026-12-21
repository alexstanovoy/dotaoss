#!/usr/bin/env bash
# Extended merge/nightly gate: standard tools/gate.sh, allocation budgets,
# Kani extended formal proofs, minimal full-coverage determinism pins (128/128
# heroes, 100% items/neutrals, 100% map objectives), pinned top-2 public Git Workshop 5v5 determinism
# verification (Linux only), and optional local .dem conformance.
#
#   tools/extended_gate.sh                    full extended gate
#   EXTENDED_ONLY=1 tools/extended_gate.sh    skip standard tools/gate.sh
#   SKIP_KANI=1 tools/extended_gate.sh        skip Kani extended formal proofs
#   SKIP_COVERAGE=1 tools/extended_gate.sh    skip the full-coverage determinism check
#   SKIP_WORKSHOP=1 tools/extended_gate.sh    skip the 5v5 Workshop determinism check
#   SKIP_FUZZ_ASAN=1 tools/extended_gate.sh   skip the release-profile ASan fuzz smoke check
#   RECORD=1 tools/extended_gate.sh           record/re-pin Workshop baseline (NEVER prints EXTENDED-GATE-OK)
#   RECORD_COVERAGE=1 tools/extended_gate.sh  record/re-pin coverage baseline (NEVER prints EXTENDED-GATE-OK)
#
# Environment:
#   EXTENDED_ONLY=1                      skip tools/gate.sh (run extended checks only)
#   SKIP_KANI=1                          skip Kani extended formal proofs
#   SKIP_COVERAGE=1                      skip full-coverage determinism check
#   SKIP_WORKSHOP=1                      skip Workshop 5v5 determinism check
#   SKIP_FUZZ_ASAN=1                     skip release-profile ASan fuzz smoke check
#   RECORD=1                             explicit Workshop pin recording mode (prints EXTENDED-GATE-RECORDED)
#   RECORD_COVERAGE=1                    explicit coverage pin recording mode (prints EXTENDED-GATE-RECORDED)
#   RECORD_MAX_TICKS=N                   explicit Workshop horizon override in RECORD=1 mode
#   DOTAOSS_COVERAGE_PIN_FILE=FILE       coverage pin JSON (default: tools/coverage_determinism_pins.json;
#                                        custom pin qualifies final OK)
#   DOTAOSS_COVERAGE_TAPE_DIR=DIR        optional DWTAPE01 tape dir for exact-tick divergence reporting
#   DOTAOSS_COVERAGE_DUMP_TAPE_DIR=DIR   optional output dir for DWTAPE01 tapes in RECORD_COVERAGE=1 mode
#   DOTAOSS_WORKSHOP_PIN_FILE=FILE       Workshop pin JSON (default: tools/workshop_determinism_pin.json;
#                                        custom pin qualifies final OK)
#   DOTAOSS_WORKSHOP_CACHE_DIR=DIR       immutable <name>@<commit> checkout cache
#                                        (default: ${XDG_CACHE_HOME:-$HOME/.cache}/dotaoss/workshop-bots)
#   DOTAOSS_WORKSHOP_GIT_CACHE=DIR       optional local mirror dir containing <name> git repos (offline clone)
#   DOTAOSS_WORKSHOP_TAPE_FILE=FILE      optional DWTAPE01 tape for exact-tick divergence reporting
#                                        (explicitly set but missing/unreadable fails loudly in verify mode)
#   DOTAOSS_TEST_DEM_DIR=DIR             optional local .dem.zst corpus dir for parity_v3_s03 conformance
#
# Prints EXTENDED-GATE-OK only when every enabled verification step passes on the default committed pins
# (including COVERAGE-PINS-VERIFIED and WORKSHOP-PIN-VERIFIED sentinels), EXTENDED-GATE-OK (custom pin)
# or EXTENDED-GATE-OK (skipped: ...) when qualified, EXTENDED-GATE-RECORDED in RECORD/RECORD_COVERAGE
# mode, or EXTENDED-GATE-FAIL <step> on failure.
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
default_coverage_pin=$(abspath "$here/tools/coverage_determinism_pins.json")
coverage_pin_file=$(abspath "${DOTAOSS_COVERAGE_PIN_FILE:-$default_coverage_pin}")
custom_coverage_pin=0
if [ "$coverage_pin_file" != "$default_coverage_pin" ]; then
    custom_coverage_pin=1
fi
coverage_tape_dir=""
if [ -n "${DOTAOSS_COVERAGE_TAPE_DIR:-}" ]; then
    coverage_tape_dir=$(abspath "$DOTAOSS_COVERAGE_TAPE_DIR")
fi
coverage_dump_tape_dir=""
if [ -n "${DOTAOSS_COVERAGE_DUMP_TAPE_DIR:-}" ]; then
    coverage_dump_tape_dir=$(abspath "$DOTAOSS_COVERAGE_DUMP_TAPE_DIR")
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

tmp_logs=()
tmp_dirs=()
record_token=""
cleanup() {
    local f
    for f in "${tmp_logs[@]}"; do
        if [ -n "$f" ] && [ -f "$f" ]; then
            rm -f "$f"
        fi
    done
    for f in "${tmp_dirs[@]}"; do
        if [ -n "$f" ] && [ -d "$f" ]; then
            rm -rf "$f"
        fi
    done
    if [ -n "$record_token" ] && [ -f "$record_token" ]; then
        rm -f "$record_token"
    fi
}
trap cleanup EXIT

resolve_asan_nightly() {
    local explicit=${NIGHTLY_TOOLCHAIN:-} candidate
    if [ -n "$explicit" ]; then
        if rustc +"$explicit" -vV >/dev/null 2>&1; then
            echo "$explicit"
            return 0
        fi
        return 1
    fi
    if rustc +nightly -vV >/dev/null 2>&1; then
        echo "nightly"
        return 0
    fi
    if command -v rustup >/dev/null 2>&1; then
        while IFS= read -r candidate; do
            [ -n "$candidate" ] || continue
            if rustc +"$candidate" -vV >/dev/null 2>&1; then
                echo "$candidate"
                return 0
            fi
        done < <(rustup toolchain list | awk '/^nightly-/{print $1}' | sort -r)
    fi
    return 1
}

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

if [ "${RECORD:-0}" = 1 ] && [ "${RECORD_COVERAGE:-0}" = 1 ]; then
    echo "extended: cannot combine RECORD=1 and RECORD_COVERAGE=1 in one invocation" >&2
    fail_step record-mode
fi

# Explicit Workshop record mode: records pin + optional tape, NEVER prints EXTENDED-GATE-OK.
if [ "${RECORD:-0}" = 1 ]; then
    fetch_workshop_packs 1
    tmp_log=$(mktemp "${TMPDIR:-/tmp}/dotaoss-workshop-record.XXXXXX")
    tmp_logs+=("$tmp_log")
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

# Explicit coverage record mode: records full-coverage manifest + optional tapes, NEVER prints EXTENDED-GATE-OK.
if [ "${RECORD_COVERAGE:-0}" = 1 ]; then
    tmp_log=$(mktemp "${TMPDIR:-/tmp}/dotaoss-coverage-record.XXXXXX")
    tmp_logs+=("$tmp_log")
    record_token=$(mktemp "${TMPDIR:-/tmp}/dotaoss-coverage-record-token.XXXXXX")
    rec_env=(
        -u DOTAOSS_COVERAGE_VERIFY
        -u DOTAOSS_COVERAGE_PIN
        -u DOTAOSS_COVERAGE_DUMP_TICK
        -u DOTAOSS_COVERAGE_STOP_AFTER_DUMP
        -u DOTAOSS_COVERAGE_TAPE_DIR
    )
    if [ -z "$coverage_dump_tape_dir" ]; then
        rec_env+=(-u DOTAOSS_COVERAGE_DUMP_TAPE_DIR)
    fi
    rec_env+=(
        "DOTAOSS_COVERAGE_RECORD_PIN=1"
        "DOTAOSS_COVERAGE_RECORD_TOKEN=$record_token"
        "DOTAOSS_COVERAGE_PIN_FILE=$coverage_pin_file"
    )
    if [ -n "$coverage_dump_tape_dir" ]; then
        rec_env+=("DOTAOSS_COVERAGE_DUMP_TAPE_DIR=$coverage_dump_tape_dir")
    fi
    echo "== extended:coverage-record"
    echo "   pin:     $coverage_pin_file"
    began=$SECONDS
    env "${rec_env[@]}" cargo test --profile test-release -p dotaoss_world --features bench \
        --test coverage_determinism full_coverage_determinism_pins \
        -- --exact --nocapture | tee "$tmp_log"
    rc=${PIPESTATUS[0]}
    if [ "$rc" -ne 0 ] || ! grep -q '^COVERAGE-PINS-RECORDED 0x[0-9a-f]\{16\}$' "$tmp_log"; then
        echo "extended:coverage-record failed or missing COVERAGE-PINS-RECORDED sentinel (rc=$rc)" >&2
        fail_step coverage-record
    fi
    cov_pin_sha=$(sha256_file "$coverage_pin_file")
    echo "   recorded coverage pin sha256:$cov_pin_sha"
    echo "   extended:coverage-record ok ($((SECONDS - began))s)"
    echo "EXTENDED-GATE-RECORDED"
    exit 0
fi

# 1. Standard merge gate (unless EXTENDED_ONLY=1)
if [ "${EXTENDED_ONLY:-0}" = 1 ]; then
    echo "== extended:gate: skipped (EXTENDED_ONLY=1)"
else
    run_step gate tools/gate.sh
fi

# 2. Bench-profile digest check (`[profile.bench]` has overflow-checks=false, debug-assertions=false)
run_step bench-dummy-digests cargo bench -q -p dotaoss_world --features bench --bench dummy -- --test

# 3. Release-profile ASan fuzz smoke (`fuzz/fuzz.sh asan` defaults to `--release`)
if [ "${SKIP_FUZZ_ASAN:-0}" = 1 ]; then
    echo "== extended:fuzz-asan-release: skipped (SKIP_FUZZ_ASAN=1)"
else
    asan_toolchain=$(resolve_asan_nightly) || {
        echo "extended:fuzz-asan-release: no nightly toolchain installed (set NIGHTLY_TOOLCHAIN or SKIP_FUZZ_ASAN=1)" >&2
        fail_step fuzz-asan-release
    }
    asan_tmp=$(mktemp -d "${TMPDIR:-/tmp}/dotaoss-asan-release.XXXXXX")
    tmp_dirs+=("$asan_tmp")
    asan_log=$(mktemp "${TMPDIR:-/tmp}/dotaoss-asan-release-log.XXXXXX")
    tmp_logs+=("$asan_log")
    echo "== extended:fuzz-asan-release (toolchain=$asan_toolchain)"
    began=$SECONDS
    env \
        "NIGHTLY_TOOLCHAIN=$asan_toolchain" \
        "FUZZ_ASAN_PROFILE=release" \
        "FUZZ_CORPUS_DIR=$asan_tmp/corpus" \
        "FUZZ_ARTIFACTS_DIR=$asan_tmp/artifacts" \
        "$here/fuzz/fuzz.sh" asan preamble_decode -runs=1 >"$asan_log" 2>&1
    rc=$?
    if [ "$rc" -ne 0 ] || ! grep -q 'Loaded [0-9]\+ modules.*([1-9][0-9]* inline 8-bit counters)' "$asan_log"; then
        tail -n 40 "$asan_log" >&2
        echo "extended:fuzz-asan-release failed or missing sancov instrumentation after $((SECONDS - began))s (rc=$rc)" >&2
        fail_step fuzz-asan-release
    fi
    echo "   extended:fuzz-asan-release ok ($((SECONDS - began))s)"
fi

# 4. Allocation regression checks
run_step alloc-budgets cargo test --profile test-release -p dotaoss_world --features bench \
    --test steady_state_alloc --test laning_alloc_budget

# 5. Kani extended formal proofs (unless SKIP_KANI=1)
if [ "${SKIP_KANI:-0}" = 1 ]; then
    echo "== extended:kani-ext: skipped (SKIP_KANI=1)"
else
    run_step kani-ext tools/kani.sh --lane ext
fi

# 6. Full-coverage determinism pins (unless SKIP_COVERAGE=1)
if [ "${SKIP_COVERAGE:-0}" = 1 ]; then
    echo "== extended:coverage-determinism: skipped (SKIP_COVERAGE=1)"
else
    cov_pin_sha=$(sha256_file "$coverage_pin_file") || fail_step coverage-determinism
    tmp_log=$(mktemp "${TMPDIR:-/tmp}/dotaoss-coverage-verify.XXXXXX")
    tmp_logs+=("$tmp_log")
    # Scrub every debug/record/filter override so verify mode is strictly fail-closed.
    cov_verify_env=(
        -u DOTAOSS_COVERAGE_RECORD_PIN
        -u DOTAOSS_COVERAGE_RECORD_TOKEN
        -u DOTAOSS_COVERAGE_PIN
        -u DOTAOSS_COVERAGE_DUMP_TICK
        -u DOTAOSS_COVERAGE_STOP_AFTER_DUMP
        -u DOTAOSS_COVERAGE_DUMP_TAPE_DIR
    )
    if [ -z "$coverage_tape_dir" ]; then
        cov_verify_env+=(-u DOTAOSS_COVERAGE_TAPE_DIR)
    fi
    cov_verify_env+=(
        "DOTAOSS_COVERAGE_VERIFY=1"
        "DOTAOSS_COVERAGE_PIN_FILE=$coverage_pin_file"
    )
    if [ -n "$coverage_tape_dir" ]; then
        cov_verify_env+=("DOTAOSS_COVERAGE_TAPE_DIR=$coverage_tape_dir")
    fi
    echo "== extended:coverage-determinism"
    echo "   pin:     $coverage_pin_file (sha256:$cov_pin_sha)"
    began=$SECONDS
    env "${cov_verify_env[@]}" cargo test --profile test-release -p dotaoss_world --features bench \
        --test coverage_determinism full_coverage_determinism_pins \
        -- --exact --nocapture | tee "$tmp_log"
    rc=${PIPESTATUS[0]}
    if [ "$rc" -ne 0 ]; then
        echo "extended:coverage-determinism failed after $((SECONDS - began))s (rc=$rc)" >&2
        fail_step coverage-determinism
    fi
    if ! grep -q '^COVERAGE-PINS-VERIFIED 0x[0-9a-f]\{16\}$' "$tmp_log"; then
        echo "extended:coverage-determinism did not emit COVERAGE-PINS-VERIFIED sentinel (0 tests ran or skipped?)" >&2
        fail_step coverage-determinism
    fi
    echo "   extended:coverage-determinism ok ($((SECONDS - began))s)"
fi

# 7. Top-2 public Git Workshop 5v5 determinism gate (unless SKIP_WORKSHOP=1)
if [ "${SKIP_WORKSHOP:-0}" = 1 ]; then
    echo "== extended:workshop-determinism: skipped (SKIP_WORKSHOP=1)"
else
    fetch_workshop_packs 0
    pin_sha=$(sha256_file "$pin_file") || fail_step workshop-determinism
    tmp_log=$(mktemp "${TMPDIR:-/tmp}/dotaoss-workshop-verify.XXXXXX")
    tmp_logs+=("$tmp_log")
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

# 8. Optional local .dem conformance
if [ -n "$dem_dir" ]; then
    run_step dem-conformance env "DOTAOSS_TEST_DEM_DIR=$dem_dir" \
        cargo test --profile test-release -p dotaoss_dem_convert \
        --test parity_v3_s03 -- --ignored --nocapture
else
    echo "== extended:dem-conformance: skipped (DOTAOSS_TEST_DEM_DIR unset)"
fi

skipped_steps=()
if [ "${SKIP_FUZZ_ASAN:-0}" = 1 ]; then
    skipped_steps+=("fuzz-asan")
fi
if [ "${SKIP_KANI:-0}" = 1 ]; then
    skipped_steps+=("kani")
fi
if [ "${SKIP_COVERAGE:-0}" = 1 ]; then
    skipped_steps+=("coverage")
fi
if [ "${SKIP_WORKSHOP:-0}" = 1 ]; then
    skipped_steps+=("workshop")
fi

any_custom_pin=0
if [ "${SKIP_COVERAGE:-0}" != 1 ] && [ "$custom_coverage_pin" = 1 ]; then
    any_custom_pin=1
fi
if [ "${SKIP_WORKSHOP:-0}" != 1 ] && [ "$custom_pin" = 1 ]; then
    any_custom_pin=1
fi

if [ "${#skipped_steps[@]}" -gt 0 ]; then
    joined="${skipped_steps[0]}"
    for ((i = 1; i < ${#skipped_steps[@]}; i++)); do
        joined+=", ${skipped_steps[i]}"
    done
    if [ "$any_custom_pin" = 1 ]; then
        echo "EXTENDED-GATE-OK (skipped: $joined; custom pin)"
    else
        echo "EXTENDED-GATE-OK (skipped: $joined)"
    fi
elif [ "$any_custom_pin" = 1 ]; then
    echo "EXTENDED-GATE-OK (custom pin)"
else
    echo "EXTENDED-GATE-OK"
fi
