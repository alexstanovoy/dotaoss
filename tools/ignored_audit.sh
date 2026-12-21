#!/usr/bin/env bash
# Every #[ignore]d test needs a named gate step or a documented reason to run it by hand.
# Fixture recorders may require an older source tree or a separate setup.
# List each manual recorder by test name in MANUAL_RECORDERS in tools/test_groups.py.
# A pending parity contract (#[ignore = "pv3 RED: ..."], red until its fix wave lands) is run by the gate's pending step
# (tools/test_groups.py pending), so a file whose every #[ignore] is one needs no entry below.
#
#   tools/ignored_audit.sh
set -euo pipefail
here=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)
cd "$here"
bad=0
pending_only() { # file: every #[ignore] in it is a pending parity contract
    [ "$(grep -o '#\[ignore' -- "$1" | wc -l)" = "$(grep -o '#\[ignore = "pv3 RED:' -- "$1" | wc -l)" ]
}
while IFS= read -r file; do
    case "$file" in
        crates/dotaoss_lua/tests/runtime_sandbox/local_scripts.rs) ;; # explicit optional tools/test_lua_local.sh, gated by DOTAOSS_LUA_LOCAL_PACK
        crates/dotaoss_lua/tests/workshop_determinism.rs) ;; # extended gate (LOCAL_CONFORMANCE in tools/test_groups.py), run via tools/extended_gate.sh
        crates/dotaoss_world/tests/coverage_determinism.rs) ;; # extended gate (LOCAL_CONFORMANCE in tools/test_groups.py), run via tools/extended_gate.sh
        crates/dotaoss_dem_convert/tests/parity_v3_s03.rs) ;;    # optional local conformance (LOCAL_CONFORMANCE in tools/test_groups.py), gated by DOTAOSS_TEST_DEM_DIR
        crates/dotaoss_gym/src/game.rs) ;;                        # group gym: --include-ignored
        crates/dotaoss_server/src/game_loop.rs) ;;                # group server_net: --include-ignored
        tools/import_items/src/main.rs|tools/import_items/src/nav_hulls.rs) ;; # group import_items (tools/test_groups.toml): --include-ignored
        tools/import_map/src/main.rs) ;;                       # group import_map (tools/test_groups.toml): --include-ignored
        crates/dotaoss_world/src/game/tests/determinism.rs) ;;   # print_pins, print_blind_pins: recorders (cargo test print_pins -- --ignored --nocapture)
        tools/import_items/src/neutral.rs|tools/import_items/src/boss.rs) ;;                # group import_items (tools/test_groups.toml): --include-ignored
        crates/dotaoss_world/src/game/tests/fixtures/creep_bounty_fixture.rs)
            # Recorder requires the 638e52d3 rules. Install its test module in that source archive as its header describes.
            # From the extracted tree, with its tarball saved as base.tar:
            # DOTAOSS_BOUNTY_FIXTURE_BASE="$(git get-tar-commit-id < base.tar)" cargo test \
            #   --profile test-release --locked -p dotaoss_server --lib capture_creep_bounty_fixture -- --ignored --nocapture \
            #   | sed -n 's/^FIXTURE //p' > creep_bounties_025607d6.txt
            ;;
        *) pending_only "$file" || { echo "ignored_audit: $file has ignored tests that no gate step runs"; bad=1; } ;;
    esac
done < <(git ls-files '*.rs' | xargs grep -l '#\[ignore')
[ "$bad" = 0 ] && echo "ignored_audit: every ignored test is classified"
exit "$bad"
