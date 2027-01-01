#!/usr/bin/env bash
# Profile-guided release builds, reproducible from a commit.
#
#   tools/build_pgo.sh build  [server|lua] [COMMIT]   # -> out/ with the PGO builds, and *-base ones with PGO_BASELINE=1
#   tools/build_pgo.sh verify [server|lua]            # the same simulation results under the PGO builds
#
# server, the default: dotaoss_server and the `dummy` benchmark, in $PGO_WORK. The instrumented benchmark runs the tick loop, the
#     Map2 skirmish, the micro cases and the local match example. `verify` runs the determinism pins and the benchmark's digests.
# lua: dotaoss_lua, which plays a pack of bot scripts, and the `sohai_vs_sohai` benchmark, in $PGO_WORK/lua. The instrumented
#     benchmark plays the first 4,000 ticks of seed 2. `verify` plays the whole match of seed 1, which the profile has not seen,
#     and holds it to its pin. Takes the scripts from DOTAOSS_SOHAI_DIR, else fetches them. Because `dotaoss_lua` is built
#     alongside the bench to share PGO symbols, `out/dotaoss_lua` carries the bench's dev-dependency features rather than the
#     minimal standalone release feature set.
#
# The profiles are merged with llvm-profdata (rustup component add llvm-tools) and the build is made again with -Cprofile-use.
# PGO changes only code layout and inlining; simulation results stay bit-identical.
# Wrap it in your resource wrapper if you have one: HEAVY="path/to/wrapper" (default: run directly).
# Environment: PGO_WORK (default <repo>/target/pgo), PGO_BASELINE=1 (also build the normal binaries).
# RUSTFLAGS replaces cargo config rustflags, so BASE_FLAGS (default "-C target-cpu=native") is repeated here.
# The merged profile is named by its content hash so a compiler cache can never serve a stale profile build. It belongs to one
# compiler and one state of the sources: make it anew for each release, and never check it in.
set -euo pipefail

repo=$(cd "$(dirname "$0")/.." && pwd)
work=${PGO_WORK:-$repo/target/pgo}
base_flags=${BASE_FLAGS:--C target-cpu=native}
read -r -a heavy <<<"${HEAVY:-}"
usage="usage: build_pgo.sh build [server|lua] [COMMIT] | verify [server|lua]"
cmd=${1:?$usage}
shift
target=server
case ${1:-} in
    server | lua) target=$1; shift ;;
esac
[ "$target" = server ] || work=$work/$target

LUA_TRAINING=(--seeds 2 --max-ticks 4000)
LUA_UNSEEN=(--seeds 1 --verify)

llvm_profdata() {
    echo "$(rustc --print sysroot)/lib/rustlib/$(rustc -vV | sed -n 's/^host: //p')/bin/llvm-profdata"
}

# Path of the benchmark NAME, which the cargo command after it builds with the current RUSTFLAGS and target dir.
# Built under the release profile so its CFG (including workspace `overflow-checks = true`)
# matches the shipped binary and LLVM never drops hot sim profiles on hash mismatch.
bench_exe() {
    local name=$1 exe
    shift
    exe=$("${heavy[@]}" cargo "$@" --message-format=json-render-diagnostics |
        sed -n "s/.*\"executable\":\"\([^\"]*\/$name-[0-9a-f]*\)\".*/\1/p" | tail -1) || return
    realpath "$exe"
}

build_dummy() {
    bench_exe dummy bench --profile release -p dotaoss_world --features bench --bench dummy --no-run
}

# One command builds both: alone, dotaoss_lua would have other features in the crates below it, and so other symbols than the
# profile of the benchmark names.
build_lua() {
    bench_exe sohai_vs_sohai build --release -p dotaoss_lua --features native --bin dotaoss_lua --bench sohai_vs_sohai
}

# The commit in a worktree of its own, beside the sources that the workspace takes from sibling directories.
check_out() {
    local commit=$1 src=$work/src/dotaoss sibling
    if [ -e "$src/.git" ]; then git -C "$src" checkout --quiet --force --detach "$commit"
    else git -C "$repo" worktree add --detach "$src" "$commit" >/dev/null; fi
    for sibling in dotadem heatel luagee; do
        local link=$work/src/$sibling
        if [ -d "$repo/../$sibling" ] && { [ -L "$link" ] || [ ! -e "$link" ]; }; then
            ln -sfn "$(realpath "$repo/../$sibling")" "$link"
        fi
    done
    cd "$src"
}

# Where the instrumented programs that follow leave their profiles: none of an earlier build, whose functions may be others.
start_training() {
    echo "== training workloads"
    find "$work/prof" -name '*.profraw' -delete
    export LLVM_PROFILE_FILE="$work/prof/%m-%p.profraw"
}

train_server() {
    "${heavy[@]}" cargo build --release -p dotaoss_server --example local_match
    local gen
    gen=$(build_dummy)
    start_training
    "${heavy[@]}" "$gen" --bench --profile-time 6 'tick_loop'
    "${heavy[@]}" "$gen" --bench --profile-time 12 'match/map2_skirmish'
    "${heavy[@]}" "$gen" --bench --profile-time 4 'micro'
    "${heavy[@]}" "$CARGO_TARGET_DIR/release/examples/local_match" >/dev/null
}

train_lua() {
    local gen
    gen=$(build_lua)
    start_training
    "${heavy[@]}" "$gen" --bench "${LUA_TRAINING[@]}"
}

# What is kept of a build with the current RUSTFLAGS, each name with the SUFFIX given.
keep_server() {
    "${heavy[@]}" cargo build --release -p dotaoss_server --bin dotaoss_server
    cp "$CARGO_TARGET_DIR/release/dotaoss_server" "$work/out/dotaoss_server$1"
    local exe
    exe=$(build_dummy)
    cp "$exe" "$work/out/dummy-bench$1"
}

keep_lua() {
    local exe
    exe=$(build_lua)
    cp "$exe" "$work/out/sohai_vs_sohai$1"
    cp "$CARGO_TARGET_DIR/release/dotaoss_lua" "$work/out/dotaoss_lua$1"
}

build() {
    local commit
    commit=$(git -C "$repo" rev-parse --verify "${1:-HEAD}^{commit}")
    mkdir -p "$work/src" "$work/out" "$work/prof"
    check_out "$commit"

    echo "== instrumented build"
    export CARGO_TARGET_DIR=$work/target-gen RUSTFLAGS="$base_flags -Cprofile-generate=$work/prof"
    "train_$target"
    unset LLVM_PROFILE_FILE

    echo "== merge"
    "${heavy[@]}" "$(llvm_profdata)" merge -o "$work/merged.profdata" "$work"/prof/*.profraw
    local hash
    hash=$(sha256sum "$work/merged.profdata" | cut -c1-12)
    cp "$work/merged.profdata" "$work/out/dotaoss-$hash.profdata"

    echo "== PGO build"
    export CARGO_TARGET_DIR=$work/target-use RUSTFLAGS="$base_flags -Cprofile-use=$work/out/dotaoss-$hash.profdata -Cllvm-args=-pgo-warn-missing-function=false"
    "keep_$target" ""
    if [ "${PGO_BASELINE:-0}" = 1 ]; then
        echo "== baseline build"
        export CARGO_TARGET_DIR=$work/target-base RUSTFLAGS="$base_flags"
        "keep_$target" -base
    fi
    echo "built $work/out (commit $commit, profile $hash)"
}

# The pins run as tests compiled with the PGO profile; the benchmark asserts its own digests before it measures.
verify_server() {
    local profile
    profile=$(ls -t "$work"/out/dotaoss-*.profdata | head -1)
    cd "$work/src/dotaoss"
    export CARGO_TARGET_DIR=$work/target-use RUSTFLAGS="$base_flags -Cprofile-use=$profile -Cllvm-args=-pgo-warn-missing-function=false"
    "${heavy[@]}" cargo test --release -p dotaoss_world --features testing --lib game::tests::determinism
    "${heavy[@]}" cargo test --release -p dotaoss_server --lib
    "${heavy[@]}" "$work/out/dummy-bench" --bench --profile-time 1 'tick_loop|map2_skirmish|plan'
}

verify_lua() {
    "${heavy[@]}" "$work/out/sohai_vs_sohai" --bench "${LUA_UNSEEN[@]}"
}

case $cmd in
    build) build "$@" ;;
    verify) "verify_$target"; echo IDENTICAL ;;
    *) echo "unknown command $cmd; $usage" >&2; exit 2 ;;
esac
