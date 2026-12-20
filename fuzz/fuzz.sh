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
#   fuzz/fuzz.sh campaign <seconds> [jobs] every target at once for that long, each in fork mode
#                                         with `jobs` processes (default 1), past crashes, hangs
#                                         and memory blowups, all of which land in artifacts/;
#                                         an input slower than FUZZ_TIMEOUT seconds (30) is a hang
#
# crates/dotaoss_lua/fuzz/fuzz.sh is a link to this script and does the same for the target of the bot-script host, which has
# a fuzz workspace of its own.
#
# Each target keeps its corpus in fuzz/corpus/<target> and writes what it
# finds to fuzz/artifacts/<target>.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
sancov_flags="-Cpasses=sancov-module -Cllvm-args=-sanitizer-coverage-level=4 \
-Cllvm-args=-sanitizer-coverage-inline-8bit-counters -Cllvm-args=-sanitizer-coverage-pc-table \
-Cllvm-args=-sanitizer-coverage-trace-compares --cfg fuzzing -Cdebug-assertions -Coverflow-checks"
export RUSTFLAGS="$sancov_flags"
# An explicit target keeps the flags off build scripts and proc macros.
triple=$(rustc -vV | sed -n 's/^host: //p')
target_root=${CARGO_TARGET_DIR:-$here/target}
build() {
    cargo build --manifest-path "$here/Cargo.toml" --release --bins --target "$triple"
}
case "${1:-}" in
build) build ;;
check) RUSTFLAGS="--cfg fuzzing" cargo check --manifest-path "$here/Cargo.toml" --all-targets ;;
run)
    target=${2:?which target}
    shift 2
    build
    mkdir -p "$here/corpus/$target" "$here/artifacts/$target"
    exec "$target_root/$triple/release/$target" -artifact_prefix="$here/artifacts/$target/" \
        "$here/corpus/$target" "$@"
    ;;
asan)
    target=${2:?which target}
    shift 2
    toolchain=${NIGHTLY_TOOLCHAIN:-nightly}
    if ! rustc +"$toolchain" -vV >/dev/null 2>&1; then
        echo "fuzz.sh asan: toolchain '$toolchain' is not installed (set NIGHTLY_TOOLCHAIN=<nightly-YYYY-MM-DD>)" >&2
        exit 2
    fi
    asan_triple=$(rustc +"$toolchain" -vV | sed -n 's/^host: //p')
    asan_target_dir="$target_root/asan"
    RUSTFLAGS="$sancov_flags -Zsanitizer=address" \
    CFLAGS="${CFLAGS:+$CFLAGS }-fsanitize=address,undefined" \
    CXXFLAGS="${CXXFLAGS:+$CXXFLAGS }-fsanitize=address,undefined" \
        cargo +"$toolchain" build --manifest-path "$here/Cargo.toml" --release \
            --bin "$target" --target "$asan_triple" --target-dir "$asan_target_dir"
    mkdir -p "$here/corpus/$target" "$here/artifacts/$target"
    exec "$asan_target_dir/$asan_triple/release/$target" \
        -artifact_prefix="$here/artifacts/$target/" \
        "$here/corpus/$target" "$@"
    ;;
campaign)
    seconds=${2:?how long}
    jobs=${3:-1}
    build
    for bin in "$here"/fuzz_targets/*.rs; do
        target=$(basename "$bin" .rs)
        mkdir -p "$here/corpus/$target" "$here/artifacts/$target"
        "$target_root/$triple/release/$target" -artifact_prefix="$here/artifacts/$target/" \
            -fork="$jobs" -ignore_crashes=1 -ignore_timeouts=1 -ignore_ooms=1 \
            -max_total_time="$seconds" -timeout="${FUZZ_TIMEOUT:-30}" -rss_limit_mb=2048 -malloc_limit_mb=2048 \
            "$here/corpus/$target" >"$here/artifacts/$target.log" 2>&1 &
    done
    wait
    find "$here/artifacts" -mindepth 2 -type f | sort
    ;;
*)
    sed -n '2,18p' "$0"
    exit 2
    ;;
esac
