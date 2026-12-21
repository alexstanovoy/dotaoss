#!/usr/bin/env bash
# Builds the fuzz targets with libFuzzer's coverage instrumentation on stable
# Rust (or under AddressSanitizer + UBSan with a nightly toolchain via `asan`).
#
#   fuzz/fuzz.sh build                    build every target
#   fuzz/fuzz.sh check                    only type-check every target (seconds; no instrumented build): what the merge gate runs
#   fuzz/fuzz.sh run <target> [args...]   fuzz one target; extra arguments go to libFuzzer
#                                         (e.g. -max_total_time=3600)
#   fuzz/fuzz.sh asan <target> [args...]  fuzz one target under AddressSanitizer + sancov
#                                         using NIGHTLY_TOOLCHAIN (default: nightly) and
#                                         ASan/UBSan-instrumented C dependencies
#   fuzz/fuzz.sh asan-build <targets...>  build one or more targets under AddressSanitizer +
#                                         sancov without executing them
#   fuzz/fuzz.sh campaign <seconds> [jobs] every target at once for that long, each in fork mode
#                                         with `jobs` processes (default 1), past crashes, hangs
#                                         and memory blowups, all of which land in artifacts/;
#                                         an input slower than FUZZ_TIMEOUT seconds (30) is a hang
#
# crates/dotaoss_lua/fuzz/fuzz.sh is a link to this script and does the same for the target of the bot-script host, which has
# a fuzz workspace of its own.
#
# Each target keeps its corpus in fuzz/corpus/<target> and writes what it
# finds to fuzz/artifacts/<target> (override for `run`/`asan` via FUZZ_CORPUS_DIR / FUZZ_ARTIFACTS_DIR).
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
workspace_root=$(cd "$(dirname -- "$(readlink -f "$0")")" && pwd)
sancov_flags="-Cpasses=sancov-module -Cllvm-args=-sanitizer-coverage-level=4 \
-Cllvm-args=-sanitizer-coverage-inline-8bit-counters -Cllvm-args=-sanitizer-coverage-pc-table \
-Cllvm-args=-sanitizer-coverage-trace-compares --cfg fuzzing -Cdebug-assertions -Coverflow-checks"
target_root=${CARGO_TARGET_DIR:-$workspace_root/target}
# An explicit target keeps the flags off build scripts and proc macros.
host_triple() {
    rustc -vV | sed -n 's/^host: //p'
}
# Pass extra flags via Cargo `--config` when neither RUSTFLAGS nor
# CARGO_ENCODED_RUSTFLAGS is set so host target rustflags from `.cargo/config.toml`
# (e.g. linker or target-cpu) are preserved. Always drop blank RUSTFLAGS /
# CARGO_ENCODED_RUSTFLAGS so an exported empty variable never shadows `--config`.
cargo_with_target_flags() {
    local triple=$1 flags=$2
    shift 2
    if [ -n "${CARGO_ENCODED_RUSTFLAGS:-}" ]; then
        local encoded
        encoded=$(python3 -c 'import os, sys; sep = "\x1f"; parts = [p for p in os.environ["CARGO_ENCODED_RUSTFLAGS"].split(sep) if p]; print(sep.join(parts + sys.argv[1].split()), end="")' "$flags")
        CARGO_ENCODED_RUSTFLAGS="$encoded" "$@"
    elif [ -n "${RUSTFLAGS:-}" ] && [ -n "${RUSTFLAGS//[[:space:]]/}" ]; then
        env -u CARGO_ENCODED_RUSTFLAGS RUSTFLAGS="$RUSTFLAGS $flags" "$@"
    else
        local json_flags
        json_flags=$(python3 -c 'import json, sys; print(json.dumps(sys.argv[1].split()))' "$flags")
        env -u RUSTFLAGS -u CARGO_ENCODED_RUSTFLAGS "$@" --config "target.$triple.rustflags=$json_flags"
    fi
}
build() {
    local triple
    triple=$(host_triple)
    cargo_with_target_flags "$triple" "$sancov_flags" \
        cargo build --manifest-path "$here/Cargo.toml" --release --bins --target "$triple"
}
asan_build() {
    local toolchain=${NIGHTLY_TOOLCHAIN:-nightly}
    if ! rustc +"$toolchain" -vV >/dev/null 2>&1; then
        echo "fuzz.sh asan: toolchain '$toolchain' is not installed (set NIGHTLY_TOOLCHAIN=<nightly-YYYY-MM-DD>)" >&2
        exit 2
    fi
    local asan_triple
    asan_triple=$(rustc +"$toolchain" -vV | sed -n 's/^host: //p')
    local asan_target_dir="$target_root/asan"
    local profile=${FUZZ_ASAN_PROFILE:-release}
    local profile_args=(--release)
    if [ "$profile" != "release" ]; then
        profile_args=(--profile "$profile")
    fi
    local bin_args=()
    local t
    for t in "$@"; do
        bin_args+=(--bin "$t")
    done
    # Instrument Rust via -Zsanitizer=address and C dependencies (zstd-sys, ring) via CFLAGS.
    # Never export UBSan in CXXFLAGS: libfuzzer-sys compiles libFuzzer's own C++ and C++ vptr
    # UBSan checks require libubsan's C++ runtime which rustc's ASan runtime does not ship.
    CFLAGS="${CFLAGS:+$CFLAGS }-fsanitize=address,undefined" \
        cargo_with_target_flags "$asan_triple" "$sancov_flags -Zsanitizer=address" \
        cargo +"$toolchain" build --manifest-path "$here/Cargo.toml" "${profile_args[@]}" \
            "${bin_args[@]}" --target "$asan_triple" --target-dir "$asan_target_dir"
}
case "${1:-}" in
build) build ;;
check)
    triple=$(host_triple)
    cargo_with_target_flags "$triple" "--cfg fuzzing" \
        cargo check --manifest-path "$here/Cargo.toml" --all-targets --target "$triple"
    ;;
run)
    target=${2:?which target}
    shift 2
    triple=$(host_triple)
    build
    corpus_dir=${FUZZ_CORPUS_DIR:-$here/corpus/$target}
    artifacts_dir=${FUZZ_ARTIFACTS_DIR:-$here/artifacts/$target}
    mkdir -p "$corpus_dir" "$artifacts_dir"
    seed_args=()
    if [ -d "$here/seeds/$target" ]; then
        seed_args+=("$here/seeds/$target")
    fi
    exec "$target_root/$triple/release/$target" -artifact_prefix="$artifacts_dir/" \
        "$corpus_dir" "${seed_args[@]}" "$@"
    ;;
asan-build)
    shift 1
    if [ "$#" -lt 1 ]; then
        echo "fuzz.sh asan-build: specify at least one target" >&2
        exit 2
    fi
    asan_build "$@"
    ;;
asan)
    target=${2:?which target}
    shift 2
    asan_build "$target"
    toolchain=${NIGHTLY_TOOLCHAIN:-nightly}
    asan_triple=$(rustc +"$toolchain" -vV | sed -n 's/^host: //p')
    asan_target_dir="$target_root/asan"
    asan_profile=${FUZZ_ASAN_PROFILE:-release}
    asan_dir=$asan_profile
    if [ "$asan_profile" = "dev" ]; then
        asan_dir="debug"
    fi
    corpus_dir=${FUZZ_CORPUS_DIR:-$here/corpus/$target}
    artifacts_dir=${FUZZ_ARTIFACTS_DIR:-$here/artifacts/$target}
    mkdir -p "$corpus_dir" "$artifacts_dir"
    seed_args=()
    if [ -d "$here/seeds/$target" ]; then
        seed_args+=("$here/seeds/$target")
    fi
    exec "$asan_target_dir/$asan_triple/$asan_dir/$target" \
        -artifact_prefix="$artifacts_dir/" \
        "$corpus_dir" "${seed_args[@]}" "$@"
    ;;
campaign)
    seconds=${2:?how long}
    jobs=${3:-1}
    triple=$(host_triple)
    build
    for bin in "$here"/fuzz_targets/*.rs; do
        target=$(basename "$bin" .rs)
        mkdir -p "$here/corpus/$target" "$here/artifacts/$target"
        seed_args=()
        if [ -d "$here/seeds/$target" ]; then
            seed_args+=("$here/seeds/$target")
        fi
        "$target_root/$triple/release/$target" -artifact_prefix="$here/artifacts/$target/" \
            -fork="$jobs" -ignore_crashes=1 -ignore_timeouts=1 -ignore_ooms=1 \
            -max_total_time="$seconds" -timeout="${FUZZ_TIMEOUT:-30}" -rss_limit_mb=2048 -malloc_limit_mb=2048 \
            "$here/corpus/$target" "${seed_args[@]}" >"$here/artifacts/$target.log" 2>&1 &
    done
    wait
    find "$here/artifacts" -mindepth 2 -type f | sort
    ;;
*)
    sed -n '2,20p' "$0"
    exit 2
    ;;
esac
