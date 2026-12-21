"""The gate's and the precheck's flow (stamps, selection, refusals), run on a scratch repository with cargo and
tools/test_groups.py replaced by stand-ins: no Rust is built."""

import os
import subprocess
import tempfile
import unittest
from pathlib import Path

TOOLS = Path(__file__).resolve().parent
INSTALL = ".steam/steam/steamapps/common/dota 2 beta/game/dota/pak01_dir.vpk"

# `cargo fmt --emit stdout` is what tree_key hashes the crates' Rust by; every other call is only traced.
CARGO = """#!/usr/bin/env python3
import os, sys
from pathlib import Path
if sys.argv[1:2] == ["fmt"] and "--emit" in sys.argv:
    if os.environ.get("FLOW_FMT_FAILS"):
        sys.exit("error: expected item, found `}`")
    if os.environ.get("FLOW_FMT_MUTATES"):
        marker = Path(os.environ["FLOW_FMT_MUTATES"])
        if marker.exists():
            print("fn sample() { /* sibling path dep edited mid-run */ }")
        else:
            marker.write_text("seen")
            print("fn sample() {}")
    else:
        print("fn sample() {}")
with open(os.environ["FLOW_TRACE"], "a") as trace:
    print("cargo", *sys.argv[1:], file=trace)
"""

# plan prints what FLOW_GROUPS asks for and a scope made like the real one; check and run succeed unless told otherwise.
GROUPS = """import hashlib, os, subprocess, sys
from pathlib import Path
arguments = sys.argv[1:]
with open(os.environ["FLOW_TRACE"], "a") as trace:
    print("test_groups", *arguments, file=trace)
if arguments[0] == "plan":
    if "--all" in arguments:
        scope = "full"
    else:
        base = arguments[arguments.index("--base") + 1]
        found = subprocess.run(["git", "merge-base", "HEAD", base], capture_output=True, text=True)
        if found.returncode != 0:
            sys.exit(found.stderr)
        groups = os.environ.get("FLOW_GROUPS", "core")
        scope = "affected-" + hashlib.sha256((found.stdout + groups).encode()).hexdigest()[:16]
        scope = os.environ.get("FLOW_SCOPE", scope)  # the real plan says full when a change selects everything
    print("groups", os.environ.get("FLOW_GROUPS", "core"))
    print("crates", os.environ.get("FLOW_CRATES", ""))
    print("fuzz", os.environ.get("FLOW_FUZZ", "0"))
    print("scope", scope)
elif arguments[0] == "check" and os.environ.get("FLOW_CHECK_FAILS"):
    sys.exit("test-groups: a test in no group")
elif arguments[0] == "run" and os.environ.get("FLOW_FAIL_ON_COV_ENV"):
    leaked = sorted(k for k in os.environ if k.startswith("DOTAOSS_COVERAGE_") and k != "DOTAOSS_COVERAGE_VERIFY")
    if leaked:
        sys.exit(f"leaked coverage env: {leaked}")
elif arguments[0] == "run" and os.environ.get("FLOW_MUTATES"):
    Path("mutation.txt").write_text("written while the checks ran")
elif arguments[0] == "run" and os.environ.get("FLOW_UNREADABLE"):
    target = Path("unreadable.txt")
    target.write_text("cannot be indexed")
    target.chmod(0)
elif arguments[0] == "run" and os.environ.get("FLOW_FAILS") in arguments:
    Path(arguments[arguments.index("--record") + 1]).write_text(os.environ["FLOW_FAILS"] + "\\n")
    sys.exit(1)
elif arguments[0] == "pending" and os.environ.get("FLOW_PENDING_FAILS"):
    sys.exit("test-groups: a pending parity contract passes")
"""


class GateFlow(unittest.TestCase):
    def setUp(self):
        scratch = Path(subprocess.check_output(["git", "rev-parse", "--show-toplevel"], cwd=TOOLS, text=True).strip()) / "temp"
        scratch.mkdir(exist_ok=True)
        directory = tempfile.TemporaryDirectory(dir=scratch)
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.repo = self.root / "repo"
        for name in ("gate.sh", "precheck.sh", "stamp.sh", "steps.sh"):
            self.write(f"tools/{name}", (TOOLS / name).read_text(), executable=True)
        self.write("tools/test_groups.py", GROUPS)
        self.write("tools/scenarios_layout.py", 'import os, sys\nsys.exit(int("FLOW_LAYOUT_FAILS" in os.environ))\n')
        self.write("tools/debug_assert_audit.py", 'import os, sys\nsys.exit(int("FLOW_DEBUG_ASSERT_FAILS" in os.environ))\n')
        self.write("tools/no_hand_unitdefs.py", 'import os, sys\nsys.exit(int("FLOW_HAND_UNITDEFS_FAILS" in os.environ))\n')
        self.write("tools/no_systems_gameplay_consts.py", 'import os, sys\nsys.exit(int("FLOW_SYSTEMS_CONSTS_FAILS" in os.environ))\n')
        self.write("tools/no_amp_snapshot.py", 'import os, sys\nsys.exit(int("FLOW_NO_AMP_SNAPSHOT_FAILS" in os.environ))\n')
        self.write("tools/red_ledger.py", 'import os, sys\nsys.exit(int("FLOW_RED_LEDGER_FAILS" in os.environ))\n')
        self.write("tools/crate_graph.py", 'import os, sys\nsys.exit(int("FLOW_GRAPH_FAILS" in os.environ))\n')
        self.write("tools/feature_forks.py", "import sys\nsys.exit(0)\n")
        self.write("tools/tcb_audit.py", 'import os, sys\nsys.exit(int("FLOW_TCB_FAILS" in os.environ))\n')
        self.write("tools/panic_audit.py", """import os, sys
with open(os.environ['FLOW_TRACE'], 'a') as trace:
    print('panic_audit', *sys.argv[1:], file=trace)
sys.exit(int('FLOW_PANIC_AUDIT_FAILS' in os.environ))
""")
        self.write(
            "tools/kani.sh",
            '#!/bin/sh\necho "kani.sh $*" >> "$FLOW_TRACE"\n[ -z "$FLOW_KANI_FAILS" ]\n',
            executable=True,
        )
        self.write("tools/ignored_audit.sh", "#!/bin/sh\n", executable=True)
        self.write("tools/fuzz_smoke.py", """import os, sys
with open(os.environ['FLOW_TRACE'], 'a') as trace:
    print('smoke', *sys.argv[1:], file=trace)
sys.exit(int('FLOW_SMOKE_FAILS' in os.environ))
""")
        self.write("fuzz/Cargo.toml", "")
        self.write("crates/dotaoss_lua/fuzz/Cargo.toml", "")
        self.write("fuzz/fuzz.sh", '#!/bin/sh\necho "fuzz.sh $*" >> "$FLOW_TRACE"\n[ -z "$FLOW_FUZZ_FAILS" ]\n', executable=True)
        self.write("crates/dotaoss_lua/fuzz/fuzz.sh", '#!/bin/sh\necho "lua-fuzz.sh $*" >> "$FLOW_TRACE"\n[ -z "$FLOW_LUA_FUZZ_FAILS" ]\n', executable=True)
        self.write("tools/import_items/src/main.rs", "fn main() {}\n")
        self.write("crates/sample/src/lib.rs", "fn sample() {}\n")
        self.write(".gitignore", "/temp/\n")
        self.write("README.md", "dotaoss\n")
        (self.root / "bin").mkdir()
        (self.root / "bin/cargo").write_text(CARGO)
        (self.root / "bin/cargo").chmod(0o755)
        (self.root / "home" / INSTALL).parent.mkdir(parents=True)
        (self.root / "home" / INSTALL).touch()
        self.trace = self.root / "trace"
        self.trace.touch()
        # Install discovery must use the fixture home even under a host's pinned install.
        clean = {k: v for k, v in os.environ.items()
                 if k != "DOTAOSS_DOTA_PATH" and not k.startswith(("GATE_", "PRECHECK_", "FLOW_"))}
        self.environment = clean | {
            "PATH": f"{self.root / 'bin'}{os.pathsep}{os.environ['PATH']}",
            "HOME": str(self.root / "home"),
            "FLOW_TRACE": str(self.trace),
            "GIT_CONFIG_GLOBAL": os.devnull,
        }
        self.git("init", "-q", "-b", "work")
        self.git("-c", "user.name=t", "-c", "user.email=t@example.invalid", "add", ".")
        self.git("-c", "user.name=t", "-c", "user.email=t@example.invalid", "commit", "-qm", "base")
        self.git("update-ref", "refs/remotes/origin/main", "HEAD")
        self.write("crates/sample/src/extra.rs", "fn extra() {}\n")  # the change under check

    def write(self, name, text, executable=False):
        path = self.repo / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)
        if executable:
            path.chmod(0o755)

    def git(self, *arguments):
        return subprocess.check_output(["git", *arguments], cwd=self.repo, env=self.environment, text=True)

    def run_script(self, script, **environment):
        return subprocess.run(["bash", f"tools/{script}.sh"], cwd=self.repo, env=self.environment | environment,
                              capture_output=True, text=True)

    def passes(self, script, **environment):
        result = self.run_script(script, **environment)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        return result

    def refused(self, script, code, message, **environment):
        result = self.run_script(script, **environment)
        self.assertEqual(result.returncode, code, result.stdout + result.stderr)
        self.assertIn(message, result.stdout + result.stderr)

    def test_an_unapproved_edge_stops_both_checks(self):
        self.refused("precheck", 1, "PRECHECK-FAIL crate-graph", FLOW_GRAPH_FAILS="1")
        self.passes("precheck")
        self.refused("gate", 1, "GATE-FAIL crate-graph", FLOW_GRAPH_FAILS="1")

    def test_side_effecting_debug_assert_stops_both_checks(self):
        self.refused("precheck", 1, "PRECHECK-FAIL debug-assert-audit", FLOW_DEBUG_ASSERT_FAILS="1")
        self.passes("precheck")
        self.refused("gate", 1, "GATE-FAIL debug-assert-audit", FLOW_DEBUG_ASSERT_FAILS="1")

    def test_a_scenarios_layout_violation_stops_both_checks(self):
        self.refused("precheck", 1, "PRECHECK-FAIL scenarios-layout", FLOW_LAYOUT_FAILS="1")
        self.passes("precheck")
        self.refused("gate", 1, "GATE-FAIL scenarios-layout", FLOW_LAYOUT_FAILS="1")

    def test_a_tcb_audit_violation_stops_the_gate(self):
        self.refused("gate", 1, "GATE-FAIL tcb-audit", FLOW_TCB_FAILS="1")
        self.passes("gate")

    def test_the_gate_audits_for_panics_when_a_crate_that_peers_reach_or_the_audit_changes_and_not_otherwise(self):
        lint = "cargo clippy --manifest-path tools/panic_audit/Cargo.toml --locked -- -D warnings"
        output = self.passes("gate", FLOW_CRATES="dotaoss_core dotaoss_client").stdout
        self.assertIn("== panic-audit: not affected (dotaoss_wire, what it builds on and the audit are unchanged)", output)
        self.assertEqual(self.traced("panic_audit"), [])
        self.assertNotIn(lint, self.traced("cargo clippy"))

        self.passes("gate", FLOW_CRATES="dotaoss_client dotaoss_wire", GATE_AGAIN="1")
        self.assertEqual(self.traced("panic_audit"), ["panic_audit"])
        self.assertIn(lint, self.traced("cargo clippy"))

        for name in ("tools/panic_audit.py", "tools/panic_audit/indirect.toml"):
            self.trace.write_text("")
            text = (self.repo / name).read_text() if (self.repo / name).exists() else ""
            self.write(name, text + "# changed\n")
            self.passes("gate")
            self.assertEqual(self.traced("panic_audit"), ["panic_audit"], name)

    def test_a_panic_within_reach_of_a_peer_stops_the_gate(self):
        self.refused("gate", 1, "GATE-FAIL panic-audit", FLOW_CRATES="dotaoss_wire", FLOW_PANIC_AUDIT_FAILS="1")
        self.passes("gate", FLOW_CRATES="dotaoss_wire")

    def test_kani_fast_runs_only_for_verified_crates_the_runner_or_full_gate(self):
        self.write("tools/test_kani_gate.py", "# changed\n")
        output = self.passes("gate", FLOW_CRATES="dotaoss_client").stdout
        unchanged = "dotaoss_proto, dotaoss_wire, dotaoss_core and tools/kani.sh are unchanged"
        self.assertIn(f"== kani-fast: not affected ({unchanged})", output)
        self.assertEqual(self.traced("kani.sh"), [])
        for crate in ("dotaoss_proto", "dotaoss_wire", "dotaoss_core"):
            self.trace.write_text("")
            self.passes("gate", FLOW_CRATES=crate, GATE_AGAIN="1")
            self.assertEqual(self.traced("kani.sh"), ["kani.sh --lane gate"])
        self.trace.write_text("")
        self.passes("gate", GATE_FULL="1", GATE_AGAIN="1")
        self.assertEqual(self.traced("kani.sh"), ["kani.sh --lane gate"])
        self.refused("gate", 1, "GATE-FAIL kani-fast", FLOW_CRATES="dotaoss_proto", FLOW_KANI_FAILS="1", GATE_AGAIN="1")
        self.trace.write_text("")
        self.write("tools/kani.sh", (self.repo / "tools/kani.sh").read_text() + "# changed\n", executable=True)
        self.passes("gate", FLOW_CRATES="dotaoss_client")
        self.assertEqual(self.traced("kani.sh"), ["kani.sh --lane gate"])

    def test_default_client_is_linted_and_tested_when_client_changes(self):
        self.passes("precheck", FLOW_CRATES="dotaoss_client")
        self.assertIn(
            "cargo clippy -p dotaoss_client --no-default-features --all-targets -- -D warnings",
            self.traced("cargo clippy"),
        )
        self.assertIn(
            "cargo clippy -p dotaoss_client --features tokio --all-targets -- -D warnings",
            self.traced("cargo clippy"),
        )
        self.assertIn(
            "cargo test --profile test-fast -p dotaoss_client --no-default-features --lib --quiet",
            self.traced("cargo test"),
        )
        self.trace.write_text("")
        self.passes("gate", FLOW_CRATES="dotaoss_client")
        self.assertIn(
            "cargo test --profile test-release -p dotaoss_client --no-default-features --lib --quiet",
            self.traced("cargo test"),
        )

    def test_minimal_dem_convert_is_linted_and_tested_when_dem_convert_changes(self):
        self.passes("precheck", FLOW_CRATES="dotaoss_dem_convert")
        self.assertIn(
            "cargo clippy -p dotaoss_dem_convert --no-default-features --all-targets -- -D warnings",
            self.traced("cargo clippy"),
        )
        self.assertIn(
            "cargo test --profile test-fast -p dotaoss_dem_convert --no-default-features --quiet",
            self.traced("cargo test"),
        )
        self.trace.write_text("")
        self.passes("gate", FLOW_CRATES="dotaoss_dem_convert")
        self.assertIn(
            "cargo clippy -p dotaoss_dem_convert --no-default-features --all-targets -- -D warnings",
            self.traced("cargo clippy"),
        )
        self.assertIn(
            "cargo test --profile test-release -p dotaoss_dem_convert --no-default-features --quiet",
            self.traced("cargo test"),
        )

    def test_both_scripts_refuse_an_invalid_plan_before_stamping(self):
        for script in ("precheck", "gate"):
            self.refused(script, 2, "FAIL plan", FLOW_FUZZ="unknown")

    def test_the_gate_starts_directly_and_runs_once_per_tree(self):
        self.assertIn("GATE-OK (affected: 1 groups)", self.passes("gate").stdout)
        self.refused("gate", 3, "already passed")

    def test_an_affected_gate_pass_does_not_stand_for_a_full_gate(self):
        self.passes("gate")
        self.assertIn("GATE-OK (full: 1 groups)", self.passes("gate", GATE_FULL="1").stdout)

    def test_a_full_gate_pass_stands_for_an_affected_one(self):
        self.assertIn("GATE-OK (full: 1 groups)", self.passes("gate", GATE_FULL="1").stdout)
        self.refused("gate", 3, "already passed")

    def test_a_change_that_selects_everything_is_a_full_check(self):
        self.passes("gate", FLOW_SCOPE="full")
        self.refused("gate", 3, "already passed", FLOW_SCOPE="full")

    def test_a_gate_pass_of_another_selection_does_not_stand_for_a_different_selection(self):
        self.passes("gate")
        self.passes("gate", FLOW_GROUPS="core server")

    def test_a_new_merge_base_invalidates_the_gate_stamp(self):
        self.passes("gate")
        self.git("-c", "user.name=t", "-c", "user.email=t@example.invalid", "commit", "--allow-empty", "-qm", "later")
        self.git("update-ref", "refs/remotes/origin/main", "HEAD")
        self.passes("gate")

    def test_a_change_to_rust_outside_the_crates_invalidates_the_gate_stamp(self):
        self.passes("gate")
        self.write("tools/import_items/src/main.rs", "fn main() { todo!() }\n")
        self.passes("gate")

    def test_any_step_left_out_fails_the_gate_and_stamps_nothing(self):
        self.passes("precheck")
        for skip in ("deny", "a-step-that-does-not-exist"):
            self.refused("gate", 1, "GATE-FAIL steps were skipped", GATE_SKIP=skip)
        self.passes("gate")

    def test_both_gates_run_the_seed_corpus_of_each_affected_fuzz_workspace(self):
        self.passes("precheck")
        self.assertEqual(self.traced("smoke"), [])
        self.passes("precheck", FLOW_FUZZ="1")
        self.assertEqual(self.traced("smoke"), ["smoke fuzz/Cargo.toml crates/dotaoss_lua/fuzz/Cargo.toml"])
        self.refused("gate", 1, "GATE-FAIL fuzz-smoke", FLOW_FUZZ="1", FLOW_SMOKE_FAILS="1")

    def test_the_precheck_runs_fuzz_smoke_when_the_plan_says_so(self):
        self.passes("precheck", FLOW_FUZZ="1")
        self.assertEqual(self.traced("smoke"), ["smoke fuzz/Cargo.toml crates/dotaoss_lua/fuzz/Cargo.toml"])

    def test_the_precheck_leaves_the_fuzz_targets_alone_when_nothing_they_build_on_changed(self):
        self.passes("precheck", FLOW_FUZZ="0")
        self.assertEqual(self.traced("smoke"), [])

    def test_a_failing_fuzz_smoke_stops_the_precheck(self):
        self.refused("precheck", 1, "PRECHECK-FAIL fuzz-smoke", FLOW_FUZZ="1", FLOW_SMOKE_FAILS="1")

    def test_a_change_to_the_fuzz_targets_alone_is_still_checked_by_the_precheck(self):
        (self.repo / "crates/sample/src/extra.rs").unlink()
        self.write("fuzz/fuzz_targets/sample.rs", "fn main() {}\n")
        self.passes("precheck", FLOW_GROUPS="", FLOW_FUZZ="1")
        self.assertEqual(self.traced("smoke"), ["smoke fuzz/Cargo.toml crates/dotaoss_lua/fuzz/Cargo.toml"])

    def test_the_gate_runs_fuzz_smoke_when_the_plan_says_so_and_not_otherwise(self):
        self.passes("precheck", FLOW_FUZZ="1")
        self.trace.write_text("")
        self.passes("gate", FLOW_FUZZ="1")
        self.assertEqual(self.traced("smoke"), ["smoke fuzz/Cargo.toml crates/dotaoss_lua/fuzz/Cargo.toml"])
        self.passes("precheck", FLOW_FUZZ="0", PRECHECK_ALL="1")
        self.trace.write_text("")
        self.assertIn("fuzz-smoke: not affected", self.passes("gate", FLOW_FUZZ="0", GATE_AGAIN="1").stdout)
        self.assertEqual(self.traced("smoke"), [])

    def traced(self, prefix):
        return [line for line in self.trace.read_text().splitlines() if line.startswith(prefix)]

    def test_every_fuzz_crate_is_covered_when_the_plan_says_so_the_bot_script_hosts_too(self):
        self.passes("precheck", FLOW_FUZZ="1")
        self.assertEqual(self.traced("smoke"), ["smoke fuzz/Cargo.toml crates/dotaoss_lua/fuzz/Cargo.toml"])

    def test_the_bot_script_host_is_checked_with_all_its_features_where_the_plan_names_it(self):
        self.passes("precheck", FLOW_CRATES="dotaoss_core dotaoss_lua")
        self.assertIn(
            "cargo clippy -p dotaoss_lua --all-targets --all-features -- -D warnings",
            self.traced("cargo clippy"),
        )

    def test_isolated_full_feature_clippy_steps_run_for_bot_radovid_and_lua(self):
        self.passes("precheck", FLOW_CRATES="dotaoss_bot dotaoss_bot_sdk dotaoss_lua dotaoss_radovid")
        traced = self.traced("cargo clippy")
        self.assertIn(
            "cargo clippy -p dotaoss_bot -p dotaoss_bot_sdk --all-targets -- -D warnings",
            traced,
        )
        self.assertIn(
            "cargo clippy -p dotaoss_bot_sdk --no-default-features --all-targets -- -D warnings",
            traced,
        )
        self.assertIn(
            "cargo clippy -p dotaoss_bot_sdk --all-targets --all-features -- -D warnings",
            traced,
        )
        self.assertIn(
            "cargo clippy -p dotaoss_bot --no-default-features --all-targets -- -D warnings",
            traced,
        )
        self.assertIn(
            "cargo clippy -p dotaoss_bot --all-targets --all-features -- -D warnings",
            traced,
        )
        self.assertIn(
            "cargo clippy -p dotaoss_radovid --all-targets --features e2e -- -D warnings",
            traced,
        )
        self.assertIn(
            "cargo clippy -p dotaoss_lua --all-targets --all-features -- -D warnings",
            traced,
        )

    def test_standard_precheck_and_gate_omit_wasm32_checks_and_gate_wasm_opts_in(self):
        self.passes("precheck", FLOW_CRATES="dotaoss_client dotaoss_world dotaoss_lua dotaoss_radovid")
        self.assertEqual([line for line in self.traced("cargo") if "wasm32" in line], [])
        self.trace.write_text("")
        self.passes("gate", FLOW_CRATES="dotaoss_client dotaoss_world dotaoss_lua dotaoss_radovid")
        self.assertEqual([line for line in self.traced("cargo") if "wasm32" in line], [])
        self.trace.write_text("")
        self.passes("gate", GATE_AGAIN="1", GATE_WASM="1", FLOW_CRATES="dotaoss_client dotaoss_world dotaoss_lua dotaoss_radovid")
        wasm_traced = [line for line in self.traced("cargo") if "wasm32" in line]
        self.assertIn("cargo check --target wasm32-unknown-unknown -p dotaoss_client -p dotaoss_proto", wasm_traced)
        self.assertIn("cargo check --target wasm32-unknown-unknown -p dotaoss_radovid --features web", wasm_traced)

    def test_the_bot_script_host_is_left_alone_where_the_plan_does_not_name_it(self):
        self.passes("precheck", FLOW_CRATES="dotaoss_core")
        self.assertEqual(self.traced("lua-fuzz.sh"), [])
        self.assertFalse([line for line in self.traced("cargo") if "dotaoss_lua" in line])

    def test_a_failing_group_check_fails_the_gate(self):
        self.passes("precheck")
        self.refused("gate", 1, "GATE-FAIL test-groups", FLOW_CHECK_FAILS="1")

    def test_a_tree_changed_while_the_checks_ran_gets_no_stamp(self):
        self.refused("precheck", 1, "PRECHECK-FAIL the tree changed", FLOW_MUTATES="1")
        (self.repo / "mutation.txt").unlink()
        self.trace.write_text("")
        self.passes("precheck")
        # Both start and end recompute full `tree_key()` so edits to sibling path deps are caught.
        self.assertEqual(
            [line for line in self.traced("cargo fmt") if "--emit stdout" in line],
            ["cargo fmt --all -- --emit stdout", "cargo fmt --all -- --emit stdout"],
        )
        self.refused("gate", 1, "GATE-FAIL the tree changed", FLOW_MUTATES="1")
        stamps = (self.repo / ".git/checked-trees").glob("*")
        self.assertFalse(any(" gate " in f" {stamp.read_text()}" for stamp in stamps))

    def test_a_sibling_dependency_change_in_cargo_fmt_output_gets_no_stamp(self):
        marker = self.root / "fmt-seen"
        self.refused("precheck", 1, "PRECHECK-FAIL the tree changed", FLOW_FMT_MUTATES=str(marker))
        marker.unlink()
        self.refused("gate", 1, "GATE-FAIL the tree changed", FLOW_FMT_MUTATES=str(marker))
        stamps = list((self.repo / ".git/checked-trees").glob("*"))
        self.assertEqual(stamps, [])

    def test_an_unreadable_file_created_mid_run_fails_closed_and_gets_no_stamp(self):
        unreadable = self.repo / "unreadable.txt"

        def restore_perms():
            if unreadable.exists():
                unreadable.chmod(0o600)

        self.addCleanup(restore_perms)
        self.refused("precheck", 2, "git index snapshot failed", FLOW_UNREADABLE="1")
        restore_perms()
        unreadable.unlink()
        self.refused("gate", 2, "git index snapshot failed", FLOW_UNREADABLE="1")
        restore_perms()
        unreadable.unlink()
        stamps = list((self.repo / ".git/checked-trees").glob("*"))
        self.assertEqual(stamps, [])

    def test_the_importer_needs_a_dota_install_only_when_its_group_runs(self):
        (self.root / "home" / INSTALL).unlink()
        self.passes("precheck")
        self.passes("gate")
        self.passes("precheck", FLOW_GROUPS="import_items")
        self.refused("gate", 1, "no Dota 2 install", FLOW_GROUPS="import_items")

    def test_the_groups_that_failed_run_first_next_time(self):
        self.refused("precheck", 1, "PRECHECK-FAIL test", FLOW_GROUPS="core server", FLOW_FAILS="server")
        self.trace.write_text("")
        self.passes("precheck", FLOW_GROUPS="core server")
        runs = [line.split()[-1] for line in self.trace.read_text().splitlines() if line.startswith("test_groups run")]
        self.assertEqual(runs, ["server", "core"])

    def test_a_tree_cargo_fmt_cannot_read_has_no_stamp(self):
        self.refused("precheck", 2, "`cargo fmt --all` failed", FLOW_FMT_FAILS="1")

    def test_without_its_base_the_precheck_fails_closed(self):
        self.git("update-ref", "-d", "refs/remotes/origin/main")  # and there is no main either
        self.refused("precheck", 2, "PRECHECK-FAIL plan")

    def test_a_documents_only_change_passes_the_gate_at_once_and_is_stamped(self):
        # The documents-only path once printed GATE-OK and then died on an unset variable, unstamped.
        (self.repo / "crates/sample/src/extra.rs").unlink()
        self.write("README.md", "DotaOSS, a simulator\n")
        self.passes("precheck")
        self.git("-c", "user.name=t", "-c", "user.email=t@example.invalid", "commit", "-qam", "words")
        self.trace.write_text("")
        self.assertIn("GATE-OK (documents only", self.passes("gate").stdout)
        self.assertNotIn("test_groups check", self.trace.read_text())
        self.refused("gate", 3, "already passed")

    def test_the_precheck_uses_source_level_group_check_and_the_gate_keeps_the_full_check(self):
        self.passes("precheck")
        precheck_checks = self.traced("test_groups check")
        self.assertEqual(len(precheck_checks), 1, precheck_checks)
        self.assertIn("--no-build", precheck_checks[0].split())
        self.trace.write_text("")
        self.passes("gate")
        gate_checks = self.traced("test_groups check")
        self.assertEqual(len(gate_checks), 1, gate_checks)
        self.assertNotIn("--no-build", gate_checks[0].split())

    def test_precheck_fast_passes_test_fast_profile_to_test_groups_run(self):
        self.passes("precheck")
        runs = self.traced("test_groups run")
        self.assertEqual(len(runs), 1, runs)
        self.assertIn("--profile test-fast", runs[0])
        self.trace.write_text("")
        self.passes("precheck", PRECHECK_FAST="0")
        runs = self.traced("test_groups run")
        self.assertEqual(len(runs), 1, runs)
        self.assertNotIn("--profile test-fast", runs[0])

    def test_the_gate_checks_that_the_pending_contracts_of_its_groups_still_fail_after_their_tests(self):
        self.passes("precheck", FLOW_GROUPS="core server")
        self.trace.write_text("")
        self.passes("gate", FLOW_GROUPS="core server")
        calls = [line for line in self.traced("test_groups") if line.startswith(("test_groups run", "test_groups pending"))]
        self.assertEqual(calls, ["test_groups run core server", "test_groups pending core server"])

    def test_a_pending_contract_that_passes_fails_the_gate_and_the_precheck(self):
        self.refused("precheck", 1, "PRECHECK-FAIL pending", FLOW_PENDING_FAILS="1")
        self.passes("precheck")
        self.refused("gate", 1, "GATE-FAIL pending-contracts", FLOW_PENDING_FAILS="1")

    def test_a_change_that_runs_no_group_checks_no_pending_contract(self):
        self.passes("precheck", FLOW_GROUPS="")
        self.trace.write_text("")
        self.assertIn("== pending-contracts: not affected (no test group)", self.passes("gate", FLOW_GROUPS="").stdout)
        self.assertEqual(self.traced("test_groups pending"), [])

    def test_the_precheck_runs_the_pending_contracts_in_the_profile_of_its_tests(self):
        self.passes("precheck")
        self.assertEqual(self.traced("test_groups pending"), ["test_groups pending --profile test-fast core"])
        self.trace.write_text("")
        self.passes("precheck", PRECHECK_FAST="0")
        self.assertEqual(self.traced("test_groups pending"), ["test_groups pending core"])

    def test_gate_and_precheck_scrub_coverage_determinism_overrides(self):
        leaked = {
            "DOTAOSS_COVERAGE_PIN": "heroes_00",
            "DOTAOSS_COVERAGE_PIN_FILE": "/tmp/custom.json",
            "DOTAOSS_COVERAGE_RECORD_PIN": "1",
            "DOTAOSS_COVERAGE_RECORD_TOKEN": "/tmp/tok",
            "DOTAOSS_COVERAGE_DUMP_TICK": "10",
            "DOTAOSS_COVERAGE_STOP_AFTER_DUMP": "1",
            "DOTAOSS_COVERAGE_DUMP_TAPE_DIR": "/tmp/dump",
            "DOTAOSS_COVERAGE_TAPE_DIR": "/tmp/tapes",
            "FLOW_FAIL_ON_COV_ENV": "1",
        }
        self.passes("precheck", **leaked)
        self.passes("gate", **leaked)

    def test_no_amp_snapshot_and_red_ledger_failures_stop_both_checks(self):
        self.refused("precheck", 1, "PRECHECK-FAIL no-amp-snapshot", FLOW_NO_AMP_SNAPSHOT_FAILS="1")
        self.refused("gate", 1, "GATE-FAIL no-amp-snapshot", FLOW_NO_AMP_SNAPSHOT_FAILS="1")
        self.refused("precheck", 1, "PRECHECK-FAIL red-ledger", FLOW_RED_LEDGER_FAILS="1")
        self.refused("gate", 1, "GATE-FAIL red-ledger", FLOW_RED_LEDGER_FAILS="1")


class IgnoredAudit(unittest.TestCase):
    """tools/ignored_audit.sh on a scratch repository: what it accepts and what it names."""

    PENDING = '#[test]\n#[ignore = "pv3 RED: un-ignored by its fix wave"]\nfn red() {}\n'

    def audit(self, files):
        scratch = Path(subprocess.check_output(["git", "rev-parse", "--show-toplevel"], cwd=TOOLS, text=True).strip()) / "temp"
        scratch.mkdir(exist_ok=True)
        directory = tempfile.TemporaryDirectory(dir=scratch)
        self.addCleanup(directory.cleanup)
        repo = Path(directory.name)
        for name, text in {"tools/ignored_audit.sh": (TOOLS / "ignored_audit.sh").read_text(), **files}.items():
            (repo / name).parent.mkdir(parents=True, exist_ok=True)
            (repo / name).write_text(text)
        subprocess.run(["git", "init", "-q"], cwd=repo, check=True)
        subprocess.run(["git", "add", "."], cwd=repo, check=True)
        result = subprocess.run(["bash", "tools/ignored_audit.sh"], cwd=repo, capture_output=True, text=True)
        return result.returncode, result.stdout + result.stderr

    def test_a_file_whose_every_ignore_is_a_pending_parity_contract_is_classified(self):
        code, out = self.audit({"crates/a/tests/parity_v3_s01.rs": self.PENDING * 3})
        self.assertEqual((code, out), (0, "ignored_audit: every ignored test is classified\n"))

    def test_a_file_with_one_other_ignore_beside_pending_contracts_is_named(self):
        for other in ('#[test]\n#[ignore]\nfn slow() {}\n', '#[test]\n#[ignore = "takes minutes"]\nfn slow() {}\n'):
            with self.subTest(other=other):
                code, out = self.audit({"crates/a/tests/parity_v3_s01.rs": self.PENDING + other})
                self.assertEqual(code, 1)
                self.assertIn("ignored_audit: crates/a/tests/parity_v3_s01.rs has ignored tests that no gate step runs", out)

    def test_a_reason_that_only_resembles_the_pending_one_is_named(self):
        for reason in ("pv3 REDX: wave", "see pv3 RED: wave", "pv3 red: wave"):
            with self.subTest(reason=reason):
                code, out = self.audit({"crates/a/tests/t.rs": f'#[test]\n#[ignore = "{reason}"]\nfn red() {{}}\n'})
                self.assertEqual(code, 1, out)
                self.assertIn("crates/a/tests/t.rs", out)

    def test_a_file_with_an_ignore_and_no_pending_contract_is_named(self):
        code, out = self.audit({"crates/a/src/lib.rs": '#[test]\n#[ignore = "slow"]\nfn slow() {}\n'})
        self.assertEqual(code, 1)
        self.assertIn("crates/a/src/lib.rs", out)

    def test_the_replay_conversion_witness_that_needs_a_local_corpus_is_classified(self):
        local = '#[test]\n#[ignore = "needs DOTAOSS_TEST_DEM_DIR holding a replay; run with --ignored"]\nfn dem() {}\n'
        code, out = self.audit({"crates/dotaoss_dem_convert/tests/parity_v3_s03.rs": local})
        self.assertEqual(code, 0, out)

    def test_this_repositorys_own_ignored_tests_are_all_classified(self):
        result = subprocess.run(["bash", str(TOOLS / "ignored_audit.sh")], capture_output=True, text=True)
        self.assertEqual((result.returncode, result.stdout), (0, "ignored_audit: every ignored test is classified\n"), result.stderr)


if __name__ == "__main__":
    unittest.main()
