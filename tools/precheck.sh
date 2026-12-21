#!/usr/bin/env bash
# The fast check to run while working, before tools/gate.sh: it stops at the first thing that is wrong.
#
#   tools/precheck.sh [BASE]     BASE: what the work is compared with (default: origin/main, main without an origin)
#
# Formatting is no part of it: it changes no code, and is checked last, by the gate.
# Steps, each only for what the work touches (the files changed since the merge-base with BASE, committed or not; what that
# affects is tools/test_groups.py's plan, the same as the gate's):
#   clippy       the crates with a changed file and every crate of the repository that depends on them (the bot-script host,
#                crates/dotaoss_lua, with all its features too)
#   scenarios-layout  domain-organized layout of crates/dotaoss_scenarios/tests/ (tools/scenarios_layout.py)
#   feature-forks  every test build resolves each dependency with the same features (tools/feature_forks.py; reads Cargo's
#                graph, builds nothing)
#   test-groups  every test in exactly one group and every file routed (source-level --no-build check; the gate runs the compiled check)
#   fuzz-check   the fuzz targets of every fuzz crate (fuzz/, crates/*/fuzz/) compile and run a fixed smoke budget, when a
#                crate they build on or they changed
#   test         the test groups the change runs; the groups that failed in the last run go first, and the run stops at the
#                first failure (defaults to --profile test-fast for inner-loop speed; set PRECHECK_FAST=0 for test-release)
#   pending      the pending parity contracts of those groups (ignored with a reason that starts `pv3 RED:`) run with
#                --ignored: each must still fail, and one that passes has to be un-ignored by its fix wave
#   wasm         the browser build checks, only when a crate they cover changed
# A warm checkout takes a few minutes at most for a typical change. The gate stays the confirmation: a failure there that
# this would have caught is a process bug. PRECHECK_ALL=1 takes everything. The groups that failed are kept in
# $(git rev-parse --git-path precheck-failed) and cleared by a green run. A green run stamps the tree (tools/stamp.sh), and
# tools/gate.sh starts only on a stamped tree.
set -uo pipefail
cd -- "$(git rev-parse --show-toplevel)" || exit 2
# shellcheck source=tools/stamp.sh
. "$(dirname -- "${BASH_SOURCE[0]}")/stamp.sh"
# shellcheck source=tools/steps.sh
. "$(dirname -- "${BASH_SOURCE[0]}")/steps.sh"
base=${1:-${PRECHECK_BASE:-$(default_base)}}
if [ "${PRECHECK_ALL:-0}" = 1 ]; then selection=(--all); else selection=(--base "$base"); fi

record=$(git rev-parse --git-path precheck-failed)
started=$SECONDS
step() { local name=$1 t=$SECONDS; shift; echo "== $name"; "$@" < /dev/null || { echo "PRECHECK-FAIL $name ($((SECONDS - t)) s)"; return 1; }; echo "   $name $((SECONDS - t)) s"; }
run_steps() { # the lines of lint_steps, fuzz_matrix or wasm_steps (tools/steps.sh) on stdin: the needed steps
    local name need reason command words
    while IFS=$'\t' read -r name need reason command; do
        read -ra words <<< "$command"
        [ "$need" = 1 ] || continue
        step "$name" "${words[@]}" || return 1
    done
}

[ ! -d crates/dotaoss_scenarios/tests ] || step intervals python3 tools/test_intervals.py "$base" || exit 1
step scenarios-layout python3 tools/scenarios_layout.py || exit 1
read_plan "${selection[@]}" || { echo "PRECHECK-FAIL plan (tools/test_groups.py plan ${selection[*]})" >&2; exit 2; }
# the stamp names the tree checked and the selection it was checked with (tools/stamp.sh)
tree=$(tree_key) || exit 2
if [ -z "$groups" ] && [ -z "$crates" ] && [ "$fuzz" != 1 ]; then
    echo "precheck: no crate, no test group and no fuzz target touched"
    stamp_put "$tree-$scope" precheck
    echo "PRECHECK-OK ($((SECONDS - started)) s)"
    exit 0
fi
echo "precheck: crates ${crates:-none}; groups ${groups:-none}; fuzz targets $([ "$fuzz" = 1 ] && echo checked || echo untouched)"

run_steps < <(lint_steps "$crates") || exit 1
# shellcheck disable=SC2086
step debug-assert-audit python3 tools/debug_assert_audit.py || exit 1
step no-hand-unitdefs python3 tools/no_hand_unitdefs.py || exit 1
step no-systems-gameplay-consts python3 tools/no_systems_gameplay_consts.py || exit 1
step no-amp-snapshot python3 tools/no_amp_snapshot.py || exit 1
step red-ledger python3 tools/red_ledger.py check || exit 1
step crate-graph python3 tools/crate_graph.py || exit 1
step feature-forks python3 tools/feature_forks.py || exit 1
step test-groups python3 tools/test_groups.py check --no-build "${selection[@]}" || exit 1
run_steps < <(fuzz_matrix "$fuzz") || exit 1

run_profile=()
[ "${PRECHECK_FAST:-1}" != 0 ] && run_profile=(--profile test-fast)

run_groups() { # the groups that failed last time first, then the rest
    local first=() rest=() g
    for g in $groups; do
        if [ -s "$record" ] && grep -qx "$g" "$record"; then first+=("$g"); else rest+=("$g"); fi
    done
    if [ ${#first[@]} -gt 0 ]; then
        echo "   first, the groups that failed last time: ${first[*]}"
        python3 tools/test_groups.py run "${run_profile[@]}" --record "$record" "${first[@]}" || return 1
    fi
    if [ ${#rest[@]} -gt 0 ]; then python3 tools/test_groups.py run "${run_profile[@]}" --record "$record" "${rest[@]}" || return 1; fi
    rm -f "$record"
}
# Scrub coverage-determinism debug/record/filter overrides so standard precheck verification is fail-closed.
unset DOTAOSS_COVERAGE_PIN DOTAOSS_COVERAGE_PIN_FILE DOTAOSS_COVERAGE_RECORD_PIN \
    DOTAOSS_COVERAGE_RECORD_TOKEN DOTAOSS_COVERAGE_DUMP_TICK DOTAOSS_COVERAGE_STOP_AFTER_DUMP \
    DOTAOSS_COVERAGE_DUMP_TAPE_DIR DOTAOSS_COVERAGE_TAPE_DIR
if [ -n "$groups" ]; then step test run_groups || exit 1; fi
if has "$crates" dotaoss_client; then
    if [ "${PRECHECK_FAST:-1}" != 0 ]; then
        step test-client-default env RUSTC_WRAPPER="" cargo test --profile test-fast -p dotaoss_client --no-default-features --lib --quiet || exit 1
    else
        step test-client-default cargo test --profile test-release -p dotaoss_client --no-default-features --lib --quiet || exit 1
    fi
fi
if has "$crates" dotaoss_dem_convert; then
    if [ "${PRECHECK_FAST:-1}" != 0 ]; then
        step test-dem-convert-minimal env RUSTC_WRAPPER="" cargo test --profile test-fast -p dotaoss_dem_convert --no-default-features --quiet || exit 1
    else
        step test-dem-convert-minimal cargo test --profile test-release -p dotaoss_dem_convert --no-default-features --quiet || exit 1
    fi
fi
# shellcheck disable=SC2086
run_pending() { python3 tools/test_groups.py pending "${run_profile[@]}" $groups; }
if [ -n "$groups" ]; then step pending run_pending || exit 1; fi

run_steps < <(wasm_steps "$crates") || exit 1
now=$(tree_key) || exit 2
if [ "$now" != "$tree" ]; then
    echo "PRECHECK-FAIL the tree changed while the precheck ran (git status --short):"
    git status --short
    exit 1
fi
stamp_put "$tree-$scope" precheck
echo "PRECHECK-OK ($((SECONDS - started)) s)"
