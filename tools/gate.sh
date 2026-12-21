#!/usr/bin/env bash
# The merge gate of this repository: every check a change must pass, in order, stopping at the first failure.
#
#   tools/gate.sh                what the change can affect: the files changed since the merge-base with origin/main
#   GATE_FULL=1 tools/gate.sh    everything, whatever changed: for releases and after a batch of changes
#
# What a change affects is tools/test_groups.py's plan (the groups and routes are tools/test_groups.toml): the test groups
# its files run, and the crates to lint (the changed ones and every crate building on them). A step the change cannot affect
# is named with the reason; none is left out quietly.
# Steps: ignored-audit (every #[ignore]d test has a step that runs it), scenarios-layout (crates/dotaoss_scenarios/tests/
# domain layout, 128 hero bijection, shard partition, grab-bag ban), feature-forks (every test build resolves each
# dependency with the same features), tcb-audit (dotaoss_server normal dependency unsafe-token baseline in tools/tcb.toml), test-groups (every test in exactly one group, every
# file routed, at most 36 groups), fuzz-smoke (builds each fuzz package's bins in the unified fuzz workspace with sancov, type-checks fuzz examples, and runs bounded seed + mutated smoke budgets: fuzz/ and crates/*/fuzz/), clippy (workspace + isolated minimal and full-feature checks),
# doc-proto (rustdoc broken-link check on dotaoss_proto), panic-audit (nothing a peer sends reaches a panic in dotaoss_proto
# or dotaoss_wire, proved on the linked x86_64 code: tools/panic_audit.py), panic-audit-clippy, kani-fast (tools/kani.sh --lane gate
# when dotaoss_proto/dotaoss_wire/dotaoss_core or the runner changes or GATE_FULL=1), test (the groups: their tests in profile test-release, with server_profile in dev and dotaoss_wire in release, dotaoss_proto as the product builds it,
# dotaoss_radovid's end-to-end tests against the release dotaoss_server, the dummy bench's digest checks in test-release, the item importer's
# checks against a Dota 2 install, which must be there when they run), pending-contracts (the groups' pending parity
# contracts, ignored with a reason that starts `pv3 RED:`, are run with --ignored and each must still fail: one that passes
# has to be un-ignored by its fix wave), deny, import-clippy, then fmt, import-fmt and panic-audit-fmt (last: they change no code).
# Environment:
#   GATE_FULL=1              everything (a full pass also stands for the affected one)
#   GATE_BASE=REV            what the change is measured against (default origin/main, main without an origin)
#   GATE_STEP_LOG=FILE       append the seconds each step took to FILE (tab separated)
#   GATE_AGAIN=1             run although this tree already passed
#   GATE_SKIP="deny test"    steps left out (to iterate on one; the gate fails with them left out)
#   GATE_LOGS=DIR            where each step's output goes (default: temp/gate under the repository)
#   GATE_WASM=1              also run the opt-in wasm32 check matrix (tools/steps.sh wasm_steps)
#   DOTAOSS_DOTA_PATH=DIR       the Dota 2 install (a "dota 2 beta" folder, absolute) the item importer's checks read, else Steam's
# Prints GATE-OK when every step ran and passed, GATE-FAIL <step> (with the tail of its output) otherwise.
set -uo pipefail
here=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)
cd "$here" || exit 2
logs=${GATE_LOGS:-$here/temp/gate}
mkdir -p "$logs"
# shellcheck source=tools/stamp.sh
. "$here/tools/stamp.sh"
# shellcheck source=tools/steps.sh
. "$here/tools/steps.sh"
base=${GATE_BASE:-$(default_base)}
if [ "${GATE_FULL:-0}" = 1 ]; then mode=gate-full what=full selection=(--all); else mode=gate what=affected selection=(--base "$base"); fi
read_plan "${selection[@]}" || { echo "GATE-FAIL plan (tools/test_groups.py plan ${selection[*]})" >&2; exit 2; }
# The gate stamps a passing tree and selection so it does not re-run unnecessarily on the same tree
# (formatting is left out; a full pass stands for an affected one too). GATE_AGAIN=1 forces a rerun.
tree=$(tree_key) || exit 2
key=$tree-$scope
passed=$(stamp_has "$tree-full" gate-full)
[ "$mode" = gate-full ] || passed=${passed:-$(stamp_has "$key" gate)}
if [ "${GATE_AGAIN:-0}" != 1 ] && [ -n "$passed" ]; then
    echo "gate: this tree already passed the gate ($passed). GATE_AGAIN=1 runs it again." >&2
    exit 3
fi
if [ "$mode" = gate ] && only_docs_changed "$base"; then
    echo "GATE-OK (documents only: nothing to confirm)"
    stamp_put "$key" "$mode"
    exit 0
fi
echo "gate: $what (${selection[*]}): groups ${groups:-none}; crates ${crates:-none}"
skip=" ${GATE_SKIP:-} "
# leaving anything out, even a step this change does not run or one that does not exist, is not a pass
skipped=0
[ -z "${skip// /}" ] || skipped=1

installs() { # the Dota 2 installs the importer would find: DOTAOSS_DOTA_PATH's, else as heatel looks for them
    local library
    if [ -n "${DOTAOSS_DOTA_PATH:-}" ]; then
        case $DOTAOSS_DOTA_PATH in
            /*) ;;
            *) echo "gate: DOTAOSS_DOTA_PATH must be an absolute path, not $DOTAOSS_DOTA_PATH" >&2; return 0 ;;
        esac
        [ -f "$DOTAOSS_DOTA_PATH/game/dota/pak01_dir.vpk" ] && [ -f "$DOTAOSS_DOTA_PATH/game/dota/steam.inf" ] && echo "$DOTAOSS_DOTA_PATH"
        return 0
    fi
    for library in "$HOME/.var/app/com.valvesoftware.Steam/.local/share/Steam" "$HOME/.steam/steam" \
        "$HOME/.local/share/Steam"; do
        [ -f "$library/steamapps/common/dota 2 beta/game/dota/pak01_dir.vpk" ] && echo "$library"
    done
}

step() { # name command...
    local name=$1
    shift
    case "$skip" in *" $name "*) echo "== $name: skipped"; skipped=1; return 0 ;; esac
    echo "== $name"
    local began=$SECONDS
    "$@" > "$logs/$name.log" 2>&1 < /dev/null
    local rc=$?
    # GATE_STEP_LOG=FILE: one line per step (time, repository directory, step, seconds, exit code), to see where a gate spends its minutes
    [ -z "${GATE_STEP_LOG:-}" ] || printf '%s\t%s\t%s\t%s\t%s\n' "$(date +%FT%T)" "$(basename -- "$here")" "$name" "$((SECONDS - began))" "$rc" >> "$GATE_STEP_LOG"
    if [ $rc -ne 0 ]; then
        tail -n 40 "$logs/$name.log"
        echo "GATE-FAIL $name (full output: $logs/$name.log)"
        exit 1
    fi
    grep -E '^test result' "$logs/$name.log" | awk '{p += $4; f += $6; i += $8} END {if (NR) print "   " p " passed, " f " failed, " i " ignored"}'
}

step_if() { # condition reason name command...: the step when the condition holds, its name and the reason otherwise
    local condition=$1 reason=$2
    shift 2
    if eval "$condition"; then step "$@"; else echo "== $1: not affected ($reason)"; fi
}

run_steps() { # the lines of lint_steps or fuzz_matrix (tools/steps.sh) on stdin: the needed steps run, the others are named
    local name need reason command words
    while IFS=$'\t' read -r name need reason command; do
        read -ra words <<< "$command"
        if [ "$need" = 1 ]; then step "$name" "${words[@]}"; else echo "== $name: not affected ($reason)"; fi
    done
}

step ignored-audit tools/ignored_audit.sh
step scenarios-layout python3 tools/scenarios_layout.py
step debug-assert-audit python3 tools/debug_assert_audit.py
step no-hand-unitdefs python3 tools/no_hand_unitdefs.py
step no-systems-gameplay-consts python3 tools/no_systems_gameplay_consts.py
step no-amp-snapshot python3 tools/no_amp_snapshot.py
step red-ledger python3 tools/red_ledger.py check
step crate-graph python3 tools/crate_graph.py
step feature-forks python3 tools/feature_forks.py
step tcb-audit python3 tools/tcb_audit.py
# shellcheck disable=SC2086
step test-groups python3 tools/test_groups.py check "${selection[@]}"
run_steps < <(fuzz_matrix "$fuzz")
run_steps < <(lint_steps "$crates")
step_if 'has "$crates" dotaoss_proto' "dotaoss_proto is unchanged" doc-proto env RUSTDOCFLAGS="-D rustdoc::broken_intra_doc_links" cargo doc --no-deps --locked -p dotaoss_proto
if [ "${GATE_WASM:-0}" = 1 ]; then
    run_steps < <(wasm_steps "$crates")
fi
changed=$(changed_files "$base")
run_steps < <(panic_audit_steps "$crates" "$changed")
step_if 'has "$crates" dotaoss_proto || has "$crates" dotaoss_wire || has "$crates" dotaoss_core || grep -q "^tools/kani\.sh$" <<< "$changed" || [ "${GATE_FULL:-0}" = 1 ]' "dotaoss_proto, dotaoss_wire, dotaoss_core and tools/kani.sh are unchanged" kani-fast tools/kani.sh --lane gate
for importer in import_items import_map; do
    if has "$groups" "$importer" && [ -z "$(installs)" ]; then
        echo "GATE-FAIL test (group $importer runs, and there is no Dota 2 install: its committed tables cannot be checked against it)"
        exit 1
    fi
done
# Scrub coverage-determinism debug/record/filter overrides so standard gate verification is fail-closed.
unset DOTAOSS_COVERAGE_PIN DOTAOSS_COVERAGE_PIN_FILE DOTAOSS_COVERAGE_RECORD_PIN \
    DOTAOSS_COVERAGE_RECORD_TOKEN DOTAOSS_COVERAGE_DUMP_TICK DOTAOSS_COVERAGE_STOP_AFTER_DUMP \
    DOTAOSS_COVERAGE_DUMP_TAPE_DIR DOTAOSS_COVERAGE_TAPE_DIR
# shellcheck disable=SC2086
step_if '[ -n "$groups" ]' "no test group" test python3 tools/test_groups.py run $groups
step_if 'has "$crates" dotaoss_client' "dotaoss_client and what it builds on are unchanged" test-client-default cargo test --profile test-release -p dotaoss_client --no-default-features --lib --quiet
step_if 'has "$crates" dotaoss_dem_convert' "dotaoss_dem_convert and what it builds on are unchanged" test-dem-convert-minimal cargo test --profile test-release -p dotaoss_dem_convert --no-default-features --quiet
# shellcheck disable=SC2086
step_if '[ -n "$groups" ]' "no test group" pending-contracts python3 tools/test_groups.py pending $groups
step deny cargo deny check

# The importers read the install with heatel.
importer=(--manifest-path tools/import_items/Cargo.toml)
map_importer=(--manifest-path tools/import_map/Cargo.toml)
step_if 'has "$groups" import_items' "group import_items does not run" import-clippy cargo clippy "${importer[@]}" --all-targets -- -D warnings
step_if 'has "$groups" import_map' "group import_map does not run" import-map-clippy cargo clippy "${map_importer[@]}" --all-targets -- -D warnings
# Formatting changes no code, so it comes last: a gate that fails only here needs `cargo fmt` and an amend, not a rerun.
step fmt cargo fmt --all --check
step import-fmt cargo fmt "${importer[@]}" --check
step import-map-fmt cargo fmt "${map_importer[@]}" --check
step panic-audit-fmt cargo fmt --manifest-path tools/panic_audit/Cargo.toml --check

if [ "$skipped" = 1 ]; then
    echo "GATE-FAIL steps were skipped (GATE_SKIP): that is not a pass"
    exit 1
fi
# What passed is what was checked: a tree changed by a step or by hand meanwhile gets no stamp.
now=$(tree_key) || exit 2
if [ "$now" != "$tree" ]; then
    echo "GATE-FAIL the tree changed while the gate ran (git status --short):"
    git status --short
    exit 1
fi
echo "GATE-OK ($what: $(wc -w <<< "$groups") groups)"
stamp_put "$key" "$mode"
