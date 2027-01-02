"""The flow of tools/gate (what runs, what is remembered, what is refused), on a scratch repository where every tool and
cargo is a stand-in that writes down how it was called: no Rust is built."""

import contextlib
import fcntl
import os
from pathlib import Path
import re
import select
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import unittest
from unittest import mock

import gate_flow
import gate_rules
import gate_steps
from gate_steps import STATIC as STATIC_LANE, Step, fixed

TOOLS = Path(__file__).resolve().parent
INSTALL = ".steam/steam/steamapps/common/dota 2 beta/game/dota/pak01_dir.vpk"
OWN = ("gate", "gate_flow.py", "gate_steps.py")
STAND_INS = (
    "check_allow_reasons.py", "check_effect_modifiers.py", "check_macos.py", "check_measured.py", "codemods/access.py", "crate_graph.py", "debug_assert_audit.py", "feature_forks.py", "fuzz_asan.py", "fuzz_smoke.py", "gate_targets.py", "ignored_audit.sh", "kani.sh",
    "no_amp_snapshot.py", "no_hand_unitdefs.py", "no_systems_gameplay_consts.py", "no_wall_clock_tests.py", "panic_audit.py", "pins.py",
    "quic_browser.py", "red_ledger.py", "scenarios_layout.py", "stress_tests.py", "tcb_audit.py", "test_groups.py", "test_intervals.py",
)
# Each stand-in tells its name and arguments. FLOW_FAILS names the calls that fail, by any part of them.
STAND_IN = r'''#!/usr/bin/env python3
import hashlib, json, os, signal, subprocess, sys
from pathlib import Path
name, arguments = Path(sys.argv[0]).name, sys.argv[1:]
called = " ".join([name, *arguments])
if called.startswith("test_groups.py plan"):
    # The groups and crates of the change, and with --consumers those above it, too.
    groups, crates = os.environ.get("FLOW_GROUPS", "core"), os.environ.get("FLOW_CRATES", "")
    if "--direct" not in arguments:
        groups, crates = (" ".join([own, os.environ.get(above, "")]).strip() for own, above in ((groups, "FLOW_ABOVE_GROUPS"), (crates, "FLOW_ABOVE_CRATES")))
    reach, scope = os.environ.get("FLOW_ALL_REACH", "everything"), "full"
    if "--all" not in arguments:
        found = subprocess.run(["git", "merge-base", "HEAD", arguments[arguments.index("--base") + 1]], capture_output=True, text=True)
        if found.returncode != 0:
            sys.exit(found.stderr)
        reach = os.environ.get("FLOW_REACH", arguments[1].removeprefix("--"))
        scope = os.environ.get("FLOW_SCOPE", reach + "-" + hashlib.sha256((found.stdout + groups).encode()).hexdigest()[:16])
    print("reach", reach)
    print("groups", groups)
    print("crates", crates)
    print("fuzz", os.environ.get("FLOW_FUZZ", "0"))
    print("scope", scope)
    sys.exit(0)
if called.startswith("gate_targets.py plan"):
    tests = os.environ.get("FLOW_TARGETS", "sample lib (3 tests): the unit tests of sample, which changed")
    steps = [f"{step}:{crate}" for crate in os.environ.get("FLOW_CRATES", "").split() for step in ("clippy", "fmt")] + os.environ.get("FLOW_STEPS", "").split()
    skipped = set(os.environ["FLOW_RULED"].split()) - set(steps)
    print(os.environ.get("FLOW_TOLD") or json.dumps({"steps": dict.fromkeys(steps, "extra.rs changed"), "skipped": dict.fromkeys(sorted(skipped), "no change of it"),
                                                    "tests": [line for line in tests.split(";") if line],
                                                    "later": [line for line in os.environ.get("FLOW_LATER", "").split(";") if line]}))
    sys.exit(0)
with open(os.environ["FLOW_TRACE"], "a") as trace:
    trace.write(called + "\n")
leaked = sorted(key for key in os.environ if key.startswith(("DOTAOSS_COVERAGE_", "DOTAOSS_WORKSHOP_")) and not key.endswith("_CACHE_DIR"))
leaked += sorted(key for key in os.environ if key.endswith(("RUSTFLAGS", "ENCODED_RUSTDOCFLAGS")) or key.startswith(("FUZZ_", "KANI_")))
if leaked:
    sys.exit(f"leaked: {leaked}")
if os.environ.get("FLOW_WAITS") and os.environ["FLOW_WAITS"] in called:
    Path(os.environ["FLOW_TELL"]).write_text(str(os.getpid()))
    signal.pause()
if os.environ.get("FLOW_CHANGES") and os.environ["FLOW_CHANGES"] in called:
    Path(os.environ.get("FLOW_CHANGED", "written-meanwhile.txt")).write_text("by a step or by hand")
if os.environ.get("FLOW_NESTS") and os.environ["FLOW_NESTS"] in called:
    sys.exit(subprocess.run([sys.executable, "tools/gate", "extended"]).returncode)
if any(part in called for part in os.environ.get("FLOW_FAILS", "").split(";") if part):
    sys.exit(f"{name}: told to fail")
if called.startswith("cargo test"):
    print("test result: ok. 3 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out")
'''
STATIC = {
    "fmt": "cargo fmt --all --check", "import-fmt": "cargo fmt --manifest-path tools/import_items/Cargo.toml --check",
    "import-map-fmt": "cargo fmt --manifest-path tools/import_map/Cargo.toml --check",
    "panic-audit-fmt": "cargo fmt --manifest-path tools/panic_audit/Cargo.toml --check",
    "ignored-audit": "ignored_audit.sh", "scenarios-layout": "scenarios_layout.py", "intervals": "test_intervals.py",
    "debug-assert-audit": "debug_assert_audit.py", "check-allow-reasons": "check_allow_reasons.py",
    "no-hand-unitdefs": "no_hand_unitdefs.py", "check-measured": "check_measured.py", "check-effect-modifiers": "check_effect_modifiers.py",
    "no-systems-gameplay-consts": "no_systems_gameplay_consts.py", "no-amp-snapshot": "no_amp_snapshot.py",
    "no-wall-clock-tests": "no_wall_clock_tests.py", "red-ledger": "red_ledger.py check", "registries": "red_ledger.py registries", "crate-graph": "crate_graph.py",
    "feature-forks": "feature_forks.py", "tcb-audit": "tcb_audit.py", "test-groups": "test_groups.py check --no-build --all",
    "deny": "cargo deny check",
}
BUILT = "test_groups.py check --direct --base origin/main"
WHOLE = {"FLOW_CRATES": "dotaoss_bot dotaoss_bot_sdk dotaoss_client_sdk dotaoss_core dotaoss_dem_convert dotaoss_lua dotaoss_proto "
         "dotaoss_sim dotaoss_wire dotaoss_world", "FLOW_GROUPS": "core game_world game_determinism", "FLOW_FUZZ": "1"}


class GateFlow(unittest.TestCase):
    def setUp(self):
        scratch = Path(subprocess.check_output(["git", "rev-parse", "--show-toplevel"], cwd=TOOLS, text=True).strip()) / "temp"
        scratch.mkdir(exist_ok=True)
        directory = tempfile.TemporaryDirectory(dir=scratch)
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.repo = self.root / "repo"
        for name in OWN:
            self.write(f"tools/{name}", (TOOLS / name).read_text(), executable=True)
        for name in ("gate.sh", "precheck.sh", "extended_gate.sh"):
            self.write(f"tools/{name}", (TOOLS / name).read_text(), executable=True)
        for name in STAND_INS:
            self.write(f"tools/{name}", STAND_IN, executable=True)
        for name in ("fuzz/Cargo.toml", "crates/dotaoss_lua/fuzz/Cargo.toml"):
            self.write(name, "")
        self.write("crates/sample/src/lib.rs", "fn sample() {}\n")
        self.write(".gitignore", "/temp/\n__pycache__/\n")
        self.write("README.md", "dotaoss\n")
        (self.root / "bin").mkdir()
        (self.root / "bin/cargo").write_text(STAND_IN)
        (self.root / "bin/cargo").chmod(0o755)
        (self.root / "home" / INSTALL).parent.mkdir(parents=True)
        (self.root / "home" / INSTALL).touch()
        self.trace = self.root / "trace"
        self.trace.touch()
        # Install discovery must use the fixture home even under a host's pinned install.
        clean = {name: value for name, value in os.environ.items()
                 if not name.startswith(("DOTAOSS_", "GATE_", "FLOW_", "HEAVY_", "RECORD", "CARGO_TARGET_DIR", "FUZZ_", "KANI_")) and not name.endswith("FLAGS")}
        self.environment = clean | {
            "PATH": f"{self.root / 'bin'}{os.pathsep}{os.environ['PATH']}", "HOME": str(self.root / "home"),
            "FLOW_TRACE": str(self.trace), "GIT_CONFIG_GLOBAL": os.devnull, "FLOW_RULED": " ".join(gate_rules.STEPS),
        }
        self.git("init", "-q", "-b", "work")
        self.commit()
        self.git("update-ref", "refs/remotes/origin/main", "HEAD")
        self.write("crates/sample/src/extra.rs", "fn extra() {}\n")  # the change under check

    def write(self, name, text, executable=False):
        path = self.repo / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)
        if executable:
            path.chmod(0o755)

    def git(self, *arguments):
        return subprocess.check_output(["git", "-c", "user.name=t", "-c", "user.email=t@example.invalid", *arguments], cwd=self.repo,
                                       env=self.environment, text=True)

    def neighbour(self, name="neighbour", repository=True):
        """A crate beside the repository, in a repository of its own or in none."""
        directory = self.root / name
        self.write(f"../{name}/Cargo.toml", f'[package]\nname = "{name}"\n')
        self.write(f"../{name}/src/lib.rs", "fn near() {}\n")
        if repository:
            for command in (["init", "-q", "-b", "main"], ["add", "."], ["-c", "user.name=t", "-c", "user.email=t@example.invalid", "commit", "-qm", "base"]):
                subprocess.run(["git", *command], cwd=directory, env=self.environment, check=True)
        return directory

    def commit(self, *arguments):
        self.git("add", ".")
        self.git("commit", "-qm", "base", *arguments)

    def gate(self, *arguments, **environment):
        return subprocess.run([sys.executable, "tools/gate", *arguments], cwd=self.repo, env=self.environment | environment, capture_output=True, text=True)

    def passes(self, *arguments, **environment):
        """The calls a passing gate made, in one order."""
        self.trace.write_text("")
        done = self.gate(*arguments, **environment)
        self.assertEqual(done.returncode, 0, done.stdout + done.stderr)
        self.assertRegex(done.stdout.splitlines()[-1], r"^GATE-OK (pregate|standard|extended|full) \(")
        self.told = done.stdout
        return sorted(self.trace.read_text().splitlines())

    def refused(self, status, message, *arguments, **environment):
        self.trace.write_text("")
        done = self.gate(*arguments, **environment)
        self.assertEqual(done.returncode, status, done.stdout + done.stderr)
        self.assertIn(message, done.stdout + done.stderr)
        self.assertNotIn("GATE-OK", done.stdout)
        return done.stdout + done.stderr

    # --- what a tier runs

    def test_a_standard_gate_runs_every_static_check_and_the_affected_groups(self):
        self.assertEqual(self.passes(), sorted([*STATIC.values(), BUILT, "test_groups.py run core", "test_groups.py pending core"]))
        self.assertIn("GATE-OK standard (25 steps ran, 0 had passed", self.told)

    def test_every_static_check_runs_whatever_is_selected(self):
        for selection in (("standard", "--all"), ("extended", "--all"), ("full",), ("standard", "--base", "work")):
            with self.subTest(selection=selection):
                self.assertLessEqual(set(STATIC.values()), set(self.passes(*selection, "--again")))
                self.assertNotRegex(self.told, r"--      (%s):" % "|".join(STATIC))

    def test_each_check_that_fails_stops_the_gate_by_its_name(self):
        for name, call in STATIC.items():
            with self.subTest(step=name):
                self.refused(1, f"GATE-FAIL {name} after", "--again", FLOW_FAILS=call)
        for name, call, environment in (
            ("test-groups-built", BUILT, {}), ("test", "test_groups.py run core", {}), ("pending-contracts", "test_groups.py pending", {}),
            ("clippy", "cargo clippy -p dotaoss_wire", {"FLOW_CRATES": "dotaoss_wire"}), ("fuzz-smoke", "fuzz_smoke.py", {"FLOW_FUZZ": "1"}),
            ("panic-audit", "panic_audit.py", {"FLOW_CRATES": "dotaoss_wire"}), ("kani-gate", "kani.sh", {"FLOW_CRATES": "dotaoss_core"}),
        ):
            with self.subTest(step=name):
                self.refused(1, f"GATE-FAIL {name} after", "--again", FLOW_FAILS=call, **environment)

    def test_a_document_runs_the_static_checks_alone(self):
        (self.repo / "crates/sample/src/extra.rs").unlink()
        self.write("README.md", "dotaoss, told better\n")
        self.assertEqual(self.passes(FLOW_GROUPS=""), sorted([*STATIC.values(), BUILT]))

    def test_the_features_a_plain_build_leaves_out_are_linted_and_tested_for_the_crates_that_changed(self):
        calls = self.passes(FLOW_CRATES="dotaoss_client_sdk dotaoss_dem_convert dotaoss_lua")
        for call in (
            "cargo clippy -p dotaoss_client_sdk -p dotaoss_dem_convert --features "
            "dotaoss_client_sdk/replay,dotaoss_client_sdk/tokio,dotaoss_client_sdk/websocket,dotaoss_client_sdk/test-support --all-targets --keep-going -- -D warnings",
            "cargo clippy -p dotaoss_client_sdk --no-default-features --all-targets -- -D warnings",
            "cargo clippy -p dotaoss_client_sdk --features tokio --all-targets -- -D warnings",
            "cargo clippy -p dotaoss_dem_convert --no-default-features --all-targets -- -D warnings",
            "cargo clippy -p dotaoss_lua --all-features --all-targets -- -D warnings",
            "cargo test --profile test-release -p dotaoss_client_sdk --no-default-features --lib --quiet",
            "cargo test --profile test-release -p dotaoss_dem_convert --no-default-features --quiet",
        ):
            self.assertIn(call, calls)
        self.assertFalse([call for call in calls if "dotaoss_bot" in call or "dotaoss_world" in call])
        self.assertIn("test-client-default", self.told)
        self.assertIn("(3 passed, 0 failed, 1 ignored)", self.told)

    def test_the_fuzz_targets_run_when_the_plan_says_so(self):
        self.assertFalse([call for call in self.passes() if "fuzz" in call])
        self.assertIn("fuzz-smoke: not affected (no fuzz target changed; extended fuzzes the crates they build on)", self.told)
        self.assertEqual([call for call in self.passes(FLOW_FUZZ="1") if "fuzz" in call], ["fuzz_smoke.py fuzz/Cargo.toml crates/dotaoss_lua/fuzz/Cargo.toml"])

    def test_the_panic_audit_runs_for_what_a_peer_reaches_and_for_itself(self):
        lint = "cargo clippy --manifest-path tools/panic_audit/Cargo.toml --locked -- -D warnings"
        self.assertNotIn("panic_audit.py", self.passes(FLOW_CRATES="dotaoss_core dotaoss_client_sdk"))
        self.assertIn("panic-audit: not affected (dotaoss_proto, dotaoss_wire, dotaoss_delta_stream and the audit are unchanged)", self.told)
        self.assertIn("panic_audit.py", self.passes(FLOW_CRATES="dotaoss_proto"))
        self.write("crates/sample/src/extra.rs", "fn extra() { again() }\n")
        calls = self.passes(FLOW_CRATES="dotaoss_client_sdk dotaoss_wire")
        self.assertIn("panic_audit.py", calls)
        self.assertIn(lint, calls)
        for name in ("tools/panic_audit.py", "tools/panic_audit/indirect.toml"):
            before = (self.repo / name).read_text() if (self.repo / name).exists() else ""
            self.write(name, before + "# changed\n", executable=True)
            self.assertIn("panic_audit.py", self.passes(), name)

    def test_the_proofs_run_for_a_proved_crate_or_their_runner_and_for_nothing_else(self):
        def proofs(calls):
            return [call for call in calls if call.startswith("kani")]

        for crates in ("dotaoss_client_sdk dotaoss_server", "dotaoss_bot", "dotaoss_scenarios"):
            for tier in ("standard", "extended"):
                self.assertEqual(proofs(self.passes(tier, FLOW_CRATES=crates)), [], (crates, tier))
        self.assertEqual(proofs(self.passes(FLOW_CRATES="dotaoss_sim dotaoss_server")), ["kani.sh --lane gate --crate dotaoss_sim"])
        for crate in ("dotaoss_proto", "dotaoss_wire", "dotaoss_core", "dotaoss_sim", "dotaoss_delta_stream"):
            self.assertEqual(proofs(self.passes("--again", FLOW_CRATES=crate)), [f"kani.sh --lane gate --crate {crate} --again"])
            self.assertEqual(proofs(self.passes("extended", "--again", FLOW_CRATES=crate)), ["kani.sh --lane ext --affected --base origin/main --again"])
        self.write("tools/kani_budgets.tsv", "changed\n")
        self.assertEqual(proofs(self.passes()), ["kani.sh --lane gate --affected --base origin/main"])
        self.assertEqual(proofs(self.passes("--all", FLOW_CRATES="dotaoss_core")), ["kani.sh --lane gate"])

    def test_wasm32_is_only_type_checked_and_only_when_asked(self):
        def wasm(calls):
            return [call for call in calls if "wasm32" in call]

        crates = {"FLOW_CRATES": "dotaoss_client_sdk dotaoss_world dotaoss_lua dotaoss_bot"}
        for tier in ("standard", "extended"):
            self.assertEqual(wasm(self.passes(tier, **crates)), [])
            self.assertNotIn("wasm", self.told)
        calls = wasm(self.passes("extended", "--wasm", **crates))
        self.assertEqual(len(calls), 5, calls)
        self.assertEqual(wasm(self.passes("standard", "--wasm", **crates)), [], "extended checked them")
        self.assertFalse([call for call in calls if "--release" in call or not call.startswith("cargo check ")])
        calls = wasm(self.passes("--arch", "all", **crates))
        self.assertEqual(len(calls), 5, "the development checks passed already")
        self.assertFalse([call for call in calls if not call.startswith("cargo check --release --target wasm32-unknown-unknown ")])

    def test_no_debug_or_record_override_reaches_a_step(self):
        self.passes("extended", DOTAOSS_COVERAGE_PIN="x", DOTAOSS_COVERAGE_RECORD_PIN="1", DOTAOSS_COVERAGE_PIN_FILE="/x", DOTAOSS_WORKSHOP_MAX_TICKS="9",
                    DOTAOSS_WORKSHOP_CACHE_DIR="/cache", **WHOLE)

    def test_no_step_runs_with_the_limits_or_the_compiler_flags_of_the_caller(self):
        for name in ("FUZZ_SMOKE_RUNS", "FUZZ_SMOKE_PROFILE", "KANI_MEM_LIMIT_KB", "KANI_HARNESS_TIMEOUT", "RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS",
                     "CARGO_BUILD_RUSTFLAGS", "CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUSTFLAGS", "HEAVY_EXTRA_RUSTFLAGS", "CARGO_ENCODED_RUSTDOCFLAGS"):
            with self.subTest(name=name):
                self.passes("extended", "--again", **WHOLE, **{name: "1"})

    def test_the_importers_need_an_install_when_they_run(self):
        shutil.rmtree(self.root / "home/.steam")
        self.passes()
        self.refused(1, "group import_items runs, and there is no Dota 2 install", FLOW_GROUPS="core import_items")
        for tier in (("full",), ("standard", "--all")):
            done = self.gate(*tier, "--dry-run", FLOW_GROUPS="core import_items")
            self.assertEqual(done.returncode, 0, done.stderr)
            self.assertIn("  would   test: python3 tools/test_groups.py run import_items\n", done.stdout)
        install = self.root / "elsewhere"
        for name in ("pak01_dir.vpk", "steam.inf"):
            (install / "game/dota").mkdir(parents=True, exist_ok=True)
            (install / "game/dota" / name).touch()
        self.refused(2, "must be an absolute path", FLOW_GROUPS="import_items", DOTAOSS_DOTA_PATH="elsewhere")
        self.passes(FLOW_GROUPS="import_items", DOTAOSS_DOTA_PATH=str(install))

    # --- the quick look after an edit

    PREGATE_TESTS = "gate_targets.py run --base origin/main"

    def test_pregate_runs_the_checks_that_look_at_the_change_and_its_tests_and_tells_which_and_why(self):
        calls = self.passes("pregate", FLOW_CRATES="dotaoss_core", FLOW_STEPS="red-ledger kani-gate:dotaoss_core", FLOW_LATER="new.txt: it has no test of its own")
        self.assertEqual(calls, sorted([
            "cargo fmt -p dotaoss_core --check", STATIC["red-ledger"], "cargo clippy -p dotaoss_core --all-targets --keep-going -- -D warnings",
            "kani.sh --lane gate --crate dotaoss_core", self.PREGATE_TESTS]))
        self.assertIn("  tests   sample lib (3 tests): the unit tests of sample, which changed\n  later   new.txt: it has no test of its own\n", self.told)
        self.assertIn("  --      deny: not affected (no change of it)\n", self.told)
        self.assertRegex(self.told, r"GATE-OK pregate \(5 steps ran, .*\); tools/gate standard checks the rest, and nothing twice\n$")

    def test_a_step_without_a_rule_always_runs(self):
        ruled = " ".join(set(gate_rules.STEPS) - {"deny"})
        self.assertIn(STATIC["deny"], self.passes("pregate", FLOW_RULED=ruled))

    def test_the_plan_tells_every_step_with_its_reason_and_runs_none(self):
        done = self.gate("pregate", "--plan", FLOW_CRATES="dotaoss_core dotaoss_lua", FLOW_STEPS="deny", FLOW_LATER="new.txt: it has no test of its own")
        self.assertEqual((done.returncode, done.stderr, self.trace.read_text()), (0, "", ""))
        self.assertEqual(re.findall(r"^\w+$", done.stdout, re.MULTILINE), ["fmt", "static", "clippy", "tests", "benchmarks", "targets"])
        for told in ("run   fmt dotaoss_core: extra.rs changed", "run   deny: extra.rs changed", "skip  red-ledger: no change of it", "run   clippy dotaoss_core: extra.rs changed",
                     "run   sample lib (3 tests): the unit tests of sample, which changed", "skip  new.txt: it has no test of its own", "skip  bench-pins: no change of it",
                     "skip  kani-gate: no proof uses what changed"):
            self.assertIn(f"  {told}\n", done.stdout)
        names = {step.name for step in gate_steps.pregate_steps(gate_flow.targets_of('{"steps": {}, "skipped": {}, "tests": [], "later": []}', "main", ()), wasm=False)}
        self.assertEqual({name for name in names - {"pregate-tests"} if not re.search(rf"^  (?:run|skip)\s+{re.escape(name)}[ :]", done.stdout, re.MULTILINE)}, set())
        self.assertEqual(self.gate("standard", "--plan").returncode, 2)

    def test_what_pregate_passed_is_not_checked_again_but_for_its_tests(self):
        crate = {"FLOW_CRATES": "dotaoss_core"}
        pregate = self.passes("pregate", FLOW_STEPS="red-ledger tcb-audit kani-gate:dotaoss_core", **crate)
        self.assertEqual(self.passes("pregate", **crate), [])
        standard = self.passes(**crate)
        self.assertEqual(set(pregate) & set(standard), {"kani.sh --lane gate --crate dotaoss_core"}, "the proofs remember on their own what they proved")
        self.assertLessEqual({"cargo deny check", BUILT, "test_groups.py run core", "test_groups.py pending core", "kani.sh --lane gate --crate dotaoss_core"}, set(standard))
        self.assertEqual(self.passes("extended", **crate)[:1], ["access.py --check"])

    def test_pregate_starts_no_test_when_a_check_or_clippy_fails(self):
        for failing, named in ((f"cargo fmt;{STATIC['red-ledger']}", {"fmt", "red-ledger"}), ("cargo clippy", {"clippy", "clippy-lua", "clippy-lua-native"})):
            with self.subTest(failing=failing):
                told = self.refused(1, "not started, because that failed: ", "pregate", "--again", FLOW_FAILS=failing, FLOW_CRATES="dotaoss_core dotaoss_lua", FLOW_STEPS="red-ledger")
                self.assertEqual(set(self.failures(told)), named)
                self.assertNotIn(self.PREGATE_TESTS, self.trace.read_text())
        self.refused(1, "GATE-FAIL pregate-tests after", "pregate", FLOW_FAILS=self.PREGATE_TESTS)

    def test_pregate_without_a_test_for_the_change_says_so(self):
        self.assertNotIn(self.PREGATE_TESTS, self.passes("pregate", FLOW_TARGETS=""))
        self.assertIn("  --      pregate-tests: not affected (the change calls for no test)", self.told)

    def test_pregate_looks_at_a_change_and_not_at_everything(self):
        self.refused(2, "argument --all: not allowed with pregate", "pregate", "--all")
        for told in ("[]", "{", '{"steps": {}, "tests": [], "later": []}', '{"steps": [], "skipped": {}, "tests": [], "later": []}',
                     '{"steps": {"deny": 1}, "skipped": {}, "tests": [], "later": []}'):
            with self.subTest(told=told):
                self.refused(2, "GATE-FAIL plan (tools/gate_targets.py plan --base origin/main): ", "pregate", FLOW_TOLD=told)

    # --- in which order

    def failures(self, told):
        """The steps that a gate names at its end as failed."""
        return re.findall(r"^GATE-FAIL (\S+) after", told[told.rindex("\n  --      not started"):], re.MULTILINE)

    def test_every_static_check_that_fails_is_told_in_one_go_and_nothing_is_linted_or_built(self):
        for tier in ("standard", "extended", "full"):
            with self.subTest(tier=tier):
                failing = {"fmt": STATIC["fmt"], "red-ledger": STATIC["red-ledger"], "tcb-audit": STATIC["tcb-audit"], "deny": STATIC["deny"]}
                told = self.refused(1, "tcb_audit.py: told to fail", tier, "--again", FLOW_FAILS=";".join(failing.values()), **WHOLE)
                self.assertEqual(set(self.failures(told)), set(failing))
                self.assertEqual(sorted(self.trace.read_text().splitlines()), sorted(STATIC.values()), "the others ran to their end")
                waiting = re.search(r"^  --      not started, because that failed: (.*)", told, re.MULTILINE)[1].split(", ")
                self.assertLessEqual({"clippy", "doc-proto", "test", "fuzz-smoke"}, set(waiting))
        self.assertEqual(self.passes(), sorted([STATIC[name] for name in failing] + [BUILT, "test_groups.py run core", "test_groups.py pending core"]),
                         "what passed beside a failure is remembered")

    def test_every_lint_that_fails_is_told_in_one_go_and_nothing_is_tested(self):
        for tier in ("standard", "extended", "full"):
            with self.subTest(tier=tier):
                told = self.refused(1, "GATE-FAIL clippy after", tier, "--again", FLOW_FAILS="cargo clippy -p dotaoss_bot ;--manifest-path tools/panic_audit/Cargo.toml --locked", **WHOLE)
                self.assertEqual(self.failures(told), ["clippy", "clippy-bot-default", "clippy-bot-cli", "panic-audit-clippy"])
                calls = set(self.trace.read_text().splitlines()) - set(STATIC.values())
                self.assertFalse([call for call in calls if not call.startswith(("cargo clippy", "cargo doc", "access.py"))])
                self.assertIn("cargo clippy -p dotaoss_lua --all-features --all-targets -- -D warnings", calls)
                self.assertTrue([call for call in calls if call.startswith("cargo doc")])

    def test_what_builds_starts_after_the_last_lint_and_that_after_the_last_static_check(self):
        self.passes("full", **WHOLE)
        order = self.trace.read_text().splitlines()
        lints = [number for number, call in enumerate(order) if call.startswith(("cargo clippy", "cargo doc", "access.py"))]
        self.assertEqual(sorted(order[:len(STATIC)]), sorted(STATIC.values()))
        self.assertEqual(lints, list(range(len(STATIC), len(STATIC) + len(lints))))
        self.assertGreater(len(order), len(STATIC) + len(lints))

    def test_a_tree_that_changes_under_a_static_check_stops_the_others(self):
        """What they would find is of neither tree."""
        told = self.refused(1, "the tree changed while it ran", FLOW_CHANGES="ignored_audit.sh", FLOW_WAITS="cargo deny", FLOW_TELL=os.devnull)
        self.assertEqual(len(set(re.findall(r"^GATE-FAIL .*", told, re.MULTILINE))), 1)

    # --- what is remembered

    def test_nothing_that_passed_runs_again_with_the_same_tree(self):
        self.passes()
        self.assertEqual(self.passes(), [])
        self.assertIn("GATE-OK standard (0 steps ran, 25 had passed", self.told)
        self.assertEqual(len(self.passes("--again")), 25)
        self.assertEqual(len(self.passes("--no-cache")), 25)

    def test_a_run_after_a_failure_goes_on_where_it_stopped(self):
        # The fuzzers still run when the gate fails, and are stopped.
        told = self.refused(1, "GATE-FAIL pending-contracts", FLOW_FAILS="pending", FLOW_FUZZ="1", FLOW_WAITS="fuzz_smoke.py", FLOW_TELL=os.devnull)
        passed = set(re.findall(r"^  ok +(\S+)", told, re.MULTILINE))
        self.assertEqual(passed, {*STATIC, "test-groups-built", "test"})
        calls = self.passes(FLOW_FUZZ="1")
        self.assertEqual(calls, ["fuzz_smoke.py fuzz/Cargo.toml crates/dotaoss_lua/fuzz/Cargo.toml", "test_groups.py pending core"])
        self.assertEqual(set(re.findall(r"^  passed  (\S+):", self.told, re.MULTILINE)), passed)

    def test_extended_and_full_run_only_what_no_earlier_tier_did(self):
        standard = self.passes(**WHOLE)
        self.assertFalse([call for call in standard if call.startswith(("access.py", "pins.py", "quic_browser.py", "stress_tests.py", "fuzz_asan.py", "cargo bench")) or "wasm32" in call])
        extended = self.passes("extended", **WHOLE)
        self.assertEqual(extended, sorted([
            "access.py --check", "cargo bench -q -p dotaoss_world --features bench --bench dummy --bench creeps_only -- --test", "fuzz_asan.py",
            "fuzz_smoke.py --apart fuzz/Cargo.toml crates/dotaoss_lua/fuzz/Cargo.toml", "kani.sh --lane ext --affected --base origin/main",
            "pins.py verify sohai --ticks 6000", "pins.py verify workshop --ticks 9000", "stress_tests.py --base origin/main", "test_groups.py check --consumers --base origin/main",
        ]), "the allocation budgets and the coverage pins passed with their test groups")
        full = self.passes("full", **WHOLE)
        self.assertFalse(set(full) & (set(standard) | set(extended)), "nothing is repeated")
        self.assertIn("kani.sh --lane all --again", full)
        self.assertIn("pins.py verify workshop", full)
        self.assertEqual(sum("cargo check --release --target wasm32" in call for call in full), 6)
        self.assertEqual(sum("cargo check --target wasm32" in call for call in full), 6)
        self.assertEqual(self.passes("full", **WHOLE), [])
        self.assertEqual(self.passes("extended", "--all", **WHOLE), [], "a release stands for what comes before it")

    def test_extended_checks_what_builds_on_the_change_and_takes_the_change_itself_as_standard_left_it(self):
        change = {"FLOW_CRATES": "dotaoss_core", "FLOW_GROUPS": "core", "FLOW_ABOVE_CRATES": "dotaoss_world dotaoss_lua", "FLOW_ABOVE_GROUPS": "game_world lua"}
        standard = self.passes(**change)
        self.assertIn("test_groups.py run core", standard)
        self.assertIn("cargo clippy -p dotaoss_core --all-targets --keep-going -- -D warnings", standard)
        self.assertFalse([call for call in standard if "dotaoss_world" in call or "dotaoss_lua" in call])
        extended = self.passes("extended", **change)
        for call in ("test_groups.py run game_world lua", "test_groups.py pending game_world lua", "test_groups.py check --consumers --base origin/main",
                     "cargo clippy -p dotaoss_world --all-targets --keep-going -- -D warnings", "cargo clippy -p dotaoss_lua --all-features --all-targets -- -D warnings"):
            self.assertIn(call, extended)
        self.assertFalse(set(standard) & set(extended), "nothing is repeated")
        self.assertEqual(self.passes("extended", **change), [])

    def test_extended_checks_itself_what_no_test_group_did(self):
        calls = self.passes("extended")
        for call in ("pins.py verify coverage",
                     "cargo test --profile test-release -p dotaoss_world --features bench --test steady_state_alloc --test laning_alloc_budget"):
            self.assertIn(call, calls)
        self.assertNotIn("quic_browser.py", calls)
        stream_calls = self.passes("extended", "--again", FLOW_CRATES="dotaoss_delta_stream")
        self.assertIn("quic_browser.py", stream_calls)

    def test_a_pass_of_everything_stands_for_a_part_and_not_the_other_way_round(self):
        self.passes()
        self.assertEqual(self.passes("--all"), ["test_groups.py check --all"], "only what depends on the selection")
        self.assertEqual(self.passes(), [])
        self.assertEqual(self.passes(FLOW_GROUPS="core lua"), ["test_groups.py pending lua", "test_groups.py run lua"])

    def test_a_new_merge_base_checks_the_selection_again(self):
        self.passes()
        self.git("commit", "--allow-empty", "-qm", "later")
        self.git("update-ref", "refs/remotes/origin/main", "HEAD")
        self.assertEqual(self.passes(), [BUILT])

    def test_any_change_of_the_tree_checks_it_anew_and_going_back_does_not(self):
        self.passes()
        self.write("tools/import_items/src/main.rs", "fn main() {}\n")
        self.assertEqual(len(self.passes()), 25)
        (self.repo / "tools/import_items/src/main.rs").unlink()
        self.assertEqual(self.passes(), [])
        self.commit()
        self.assertEqual(self.passes(), [], "a commit changes no content")

    def test_a_change_in_a_repository_the_crates_build_on_checks_everything_anew(self):
        near = self.neighbour()
        self.write("Cargo.toml", '[workspace.dependencies]\nneighbour = { path = "../neighbour", default-features = false }\n')
        self.passes("--all")
        kept = {path: path.read_bytes() for path in (near / ".git").rglob("*") if path.is_file()}
        self.assertEqual(self.passes("--all"), [])
        (near / "src/lib.rs").write_text("fn near() { changed() }\n")
        self.assertEqual(len(self.passes("--all")), 25)
        (near / "src/more.rs").write_text("fn more() {}\n")
        self.assertEqual(len(self.passes("--all")), 25, "a file it does not track yet counts, too")
        (near / "src/more.rs").unlink()
        (near / "src/lib.rs").write_text("fn near() {}\n")
        self.assertEqual(self.passes("--all"), [])
        self.assertEqual(kept, {path: path.read_bytes() for path in (near / ".git").rglob("*") if path.is_file()}, "the gate wrote into it")

    def test_a_crate_that_another_repository_builds_on_counts_with_or_without_a_repository_of_its_own(self):
        self.neighbour("far", repository=False)
        near = self.neighbour()
        with open(near / "Cargo.toml", "a") as manifest:
            manifest.write('[target."cfg(unix)".dev-dependencies]\nfar = { path = "../far" }\nabsent = { path = "../absent", optional = true }\n')
        self.write("tools/import_items/Cargo.toml", '[dependencies]\nneighbour = { path = "../../../neighbour" }\n')
        self.passes()
        self.assertEqual(self.passes(), [])
        self.write("../far/src/lib.rs", "fn far() {}\n")
        self.assertEqual(len(self.passes()), 25)
        self.neighbour("absent")
        self.assertEqual(len(self.passes()), 25, "a crate that was not there is there now")

    def test_a_source_file_that_a_target_takes_from_outside_counts(self):
        self.neighbour("shared", repository=False)
        self.write("crates/sample/Cargo.toml", '[[bin]]\nname = "sample"\npath = "../../../shared/src/lib.rs"\n')
        self.passes()
        self.write("../shared/src/lib.rs", "fn shared() {}\n")
        self.assertEqual(len(self.passes()), 25)

    def test_a_neighbour_that_changes_while_it_is_built_on_does_not_pass(self):
        self.neighbour()
        self.write("Cargo.toml", '[workspace.dependencies]\nneighbour = { path = "../neighbour" }\n')
        self.refused(1, "the tree changed while it ran, so what it checked is not known (git status --short, here and in neighbour)",
                     FLOW_CHANGES="test_groups.py run", FLOW_CHANGED="../neighbour/src/lib.rs")

    def test_a_manifest_that_cannot_be_read_is_refused(self):
        self.write("crates/sample/Cargo.toml", "[package\n")
        self.refused(2, "GATE-FAIL crates/sample/Cargo.toml: ")

    def test_an_edit_in_the_second_in_which_the_index_was_written_is_seen(self):
        """Such an edit of the same length changes no date and no size that the index holds: git reads the file again because
        it is as new as the index."""
        self.git("config", "core.trustctime", "false")
        edited = self.repo / "crates/sample/src/extra.rs"
        edited.write_text("fn extra() { 1 }\n")
        os.utime(edited, (10**9, 10**9))
        self.git("add", ".")
        os.utime(self.repo / ".git/index", (10**9, 10**9))
        self.passes()
        edited.write_text("fn extra() { 2 }\n")
        os.utime(edited, (10**9, 10**9))
        self.assertEqual(len(self.passes()), 25)

    def test_a_tree_that_changes_while_it_is_checked_does_not_pass(self):
        self.refused(1, "the tree changed while it ran", FLOW_CHANGES="test_groups.py run")
        (self.repo / "written-meanwhile.txt").unlink()
        self.assertIn("test_groups.py run core", self.passes())

    def test_one_step_alone_is_no_pass(self):
        self.refused(3, "GATE-PARTIAL standard: only deny", "--only", "deny")
        self.assertEqual(self.trace.read_text(), "cargo deny check\n")
        self.refused(2, "no such step in standard: no-such-step", "--only", "no-such-step")
        self.refused(2, "those of the browser need --wasm", "--only", "wasm-lua")

    def test_a_file_that_selects_every_crate_and_group_is_named(self):
        self.passes(FLOW_REACH="everything Cargo.toml", FLOW_SCOPE="full")
        self.assertIn("gate: every crate and group is selected, because Cargo.toml changed\n", self.told)
        self.passes("--again")
        self.assertNotIn("is selected, because", self.told)

    def test_a_dry_run_says_what_would_run_and_runs_nothing(self):
        done = self.gate("extended", "--dry-run")
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertEqual(self.trace.read_text(), "")
        self.assertIn("  would   pins", done.stdout.replace("workshop-pin-prefix", "pins"))
        self.assertNotIn("GATE-OK", done.stdout)
        self.assertEqual(len(self.passes()), 25)

    # --- what is refused

    def test_an_incomplete_plan_or_a_missing_base_is_refused(self):
        self.refused(2, "GATE-FAIL plan", FLOW_FUZZ="unknown")
        self.refused(2, "GATE-FAIL plan", FLOW_REACH="consumers")
        self.refused(2, "GATE-FAIL plan", "extended", FLOW_REACH="direct")
        self.refused(2, "GATE-FAIL plan", FLOW_SCOPE="consumers-0123456789abcdef")
        self.refused(2, "GATE-FAIL plan", FLOW_SCOPE="full")
        for tier in ("standard", "extended"):  # everything, and no file that is why
            self.refused(2, "GATE-FAIL plan", tier, FLOW_REACH="everything", FLOW_SCOPE="full")
        self.refused(2, "GATE-FAIL plan", "--all", FLOW_ALL_REACH="everything Cargo.toml")
        self.git("update-ref", "-d", "refs/remotes/origin/main")
        self.refused(2, "GATE-FAIL plan")

    def test_a_file_that_cannot_be_read_is_refused(self):
        self.write("unreadable.txt", "cannot be indexed")
        (self.repo / "unreadable.txt").chmod(0)
        self.refused(2, "GATE-FAIL git add")

    def test_a_second_gate_is_refused_at_once_with_the_first_ones_process_and_tier(self):
        lock = self.repo / ".git/gate.lock"
        with open(lock, "w") as held:
            fcntl.flock(held, fcntl.LOCK_EX)
            held.write("PID 4711, tier extended\n")
            held.flush()
            self.refused(75, "a gate already runs in this worktree (PID 4711, tier extended)")
            self.assertEqual(self.trace.read_text(), "")
        self.passes()

    def test_a_gate_within_a_gate_is_refused(self):
        self.refused(1, "GATE-FAIL test after", FLOW_NESTS="test_groups.py run")
        self.assertRegex((self.repo / "temp/gate/standard/test.log").read_text(), r"a gate already runs in this worktree \(PID \d+, tier standard\)")

    def test_a_gate_that_is_stopped_stops_its_steps(self):
        told = self.root / "told"
        os.mkfifo(told)
        waits = {"FLOW_WAITS": "test_groups.py run", "FLOW_TELL": str(told)}
        gate = subprocess.Popen([sys.executable, "tools/gate"], cwd=self.repo, env=self.environment | waits, stdout=subprocess.PIPE, text=True)
        step = os.pidfd_open(int(told.read_text()))
        self.addCleanup(os.close, step)
        gate.send_signal(signal.SIGTERM)
        out, _ = gate.communicate(timeout=600)
        self.assertEqual(gate.returncode, 1, out)
        self.assertIn("GATE-FAIL interrupted by SIGTERM", out)
        self.assertEqual(select.select([step], [], [], 600)[0], [step], "the step outlived its gate")
        self.assertIn("test_groups.py run core", self.passes())

    def test_a_signal_during_the_audit_of_the_builds_stops_the_gate(self):
        home, told = self.root / "governor", self.root / "told"
        home.mkdir()
        (home / "build_audit.py").write_text(STAND_IN)
        os.mkfifo(told)
        waits = {"HEAVY_HOME": str(home), "FLOW_WAITS": "build_audit.py check", "FLOW_TELL": str(told)}
        gate = subprocess.Popen([sys.executable, "tools/gate"], cwd=self.repo, env=self.environment | waits, stdout=subprocess.PIPE, text=True)
        told.read_text()
        gate.send_signal(signal.SIGINT)
        out, _ = gate.communicate(timeout=600)
        self.assertEqual(gate.returncode, 1, out)
        self.assertIn("GATE-FAIL interrupted by SIGINT", out)
        self.assertNotIn("GATE-OK", out)

    def test_the_old_scripts_name_the_command_that_replaced_them(self):
        for script, environment, command in (
            ("precheck.sh", {}, "tools/gate standard"), ("gate.sh", {}, "tools/gate extended"), ("gate.sh", {"GATE_FULL": "1"}, "tools/gate extended --all"),
            ("extended_gate.sh", {}, "tools/gate extended"), ("extended_gate.sh", {"RECORD": "1"}, "tools/pins.py record workshop"),
            ("extended_gate.sh", {"RECORD_COVERAGE": "1"}, "tools/pins.py record coverage"),
        ):
            with self.subTest(script=script, environment=environment):
                done = subprocess.run(["bash", f"tools/{script}"], cwd=self.repo, env=self.environment | environment, capture_output=True, text=True)
                self.assertEqual((done.returncode, done.stdout, done.stderr), (64, "", f"{script} is gone. Run: {command}\n"))
        self.assertEqual(self.trace.read_text(), "")

    # --- the audit of the builds

    def test_the_builds_are_audited_where_heavy_is_there(self):
        self.passes()
        self.assertIn("build-audit: skipped (no build_audit.py in $HEAVY_HOME or ../heavy)", self.told)
        home = self.root / "governor"
        home.mkdir()
        (home / "build_audit.py").write_text(STAND_IN)
        calls = [call for call in self.passes("--again", HEAVY_HOME=str(home)) if call.startswith("build_audit.py")]
        self.assertRegex(calls[0], rf"^build_audit.py check --baseline \S+ --workspace {self.repo.resolve()} --target-dir {self.repo.resolve()}/target ")
        self.assertRegex(calls[1], r"^build_audit.py snapshot --out \S+$")
        self.refused(1, "GATE-FAIL build-audit", "--again", HEAVY_HOME=str(home), FLOW_FAILS="build_audit.py check")
        self.passes(HEAVY_HOME=str(home))
        self.assertIn("build-audit: skipped (nothing was built)", self.told)

    def test_how_much_came_from_the_cache_is_told_and_not_judged(self):
        home = self.root / "governor"
        home.mkdir()
        (home / "build_audit.py").write_text(
            "import sys\nif sys.argv[1] == 'check':\n    assert sys.argv[-2:] == ['--min-hit-rate', '0'], 'a changed crate is new to every cache'\n"
            "    print('build audit: 281 units in debug, test-release; cache 55 hits, 119 misses; no problem(s)')\n")
        self.passes(HEAVY_HOME=str(home))
        self.assertRegex(self.told, r"ok      build-audit \S+ s \(281 units in debug, test-release; cache 55 hits, 119 misses\)")

    def test_a_gate_that_compiled_nothing_passes_and_an_audit_that_broke_does_not(self):
        home = self.root / "governor"
        home.mkdir()
        answers = "import sys\nif sys.argv[1] == 'check':\n    print('build audit: {}', file=sys.stderr)\n    sys.exit(2)\n"
        (home / "build_audit.py").write_text(answers.format("nothing was built in target"))
        self.passes(HEAVY_HOME=str(home))
        self.assertRegex(self.told, r"ok      build-audit \S+ s \(nothing was built\)")
        (home / "build_audit.py").write_text(answers.format("the counters of the cache cannot be read"))
        self.refused(1, "GATE-FAIL build-audit", "--again", HEAVY_HOME=str(home))

    def test_the_documentation_is_built_apart_from_the_builds_that_are_audited(self):
        for environment, target in (({}, "target"), ({"CARGO_TARGET_DIR": "/elsewhere"}, "/elsewhere")):
            with self.subTest(target=target):
                calls = self.passes("--again", **WHOLE, **environment)
                self.assertIn(f"cargo doc --no-deps --locked -p dotaoss_proto --target-dir {target}/docs", calls)


class WatchedPassed(gate_flow.Passed):
    """Refuses to tell what passed to a thread that does not hold the lock."""

    @property
    def units(self):
        assert self.lock.locked(), "read while another thread may add to it"
        return self.known

    @units.setter
    def units(self, units):
        self.known = units


class RunnerAlone(unittest.TestCase):
    """The parts of the runner that several threads, several gates or a signal reach at once."""

    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.directory = Path(directory.name)
        self.enterContext(mock.patch.object(gate_flow, "tree_key", lambda: "tree"))
        self.enterContext(contextlib.redirect_stdout(None))

    def runner(self, passed=gate_flow.Passed):
        return gate_flow.Runner(passed(self.directory / "passed", "tree"), "tree", self.directory, again=False)

    def test_what_passed_is_read_only_under_its_lock(self):
        with contextlib.closing(self.runner(WatchedPassed)) as runner:
            step = Step("test", STATIC_LANE, fixed("true"), units=("core", "lua"), also_checked_by=("test:full",))
            self.assertEqual(runner.left(step), ("core", "lua"))
            runner.passed.add(["test:lua"])
            self.assertEqual(runner.left(step), ("core",))
            runner.passed.add(["test:full"])
            self.assertEqual(runner.left(step), ())

    def test_what_another_gate_pruned_first_is_no_failure(self):
        passed = gate_flow.Passed(self.directory, "tree")
        for number in range(gate_flow.TREES_KEPT + 3):
            (self.directory / f"{number}").touch()
            os.utime(self.directory / f"{number}", (number, number))
        listed = Path.iterdir
        with mock.patch.object(Path, "iterdir", lambda directory: iter([directory / "pruned meanwhile", *listed(directory)])):
            passed.add(["fmt"])
        self.assertEqual({path.name for path in self.directory.iterdir()}, {"tree", *map(str, range(4, gate_flow.TREES_KEPT + 3))})

    def test_a_signal_does_not_wait_for_a_lock_that_its_own_thread_holds(self):
        """In a process of its own, which a handler that waits would never leave."""
        code = f"""if True:
            import contextlib, signal
            from pathlib import Path
            import gate_flow
            from gate_steps import STATIC, Step, fixed
            directory = Path({str(self.directory)!r})
            with contextlib.closing(gate_flow.Runner(gate_flow.Passed(directory, "tree"), "tree", directory, again=False)) as runner:
                with gate_flow.stopped_by_signals(runner), runner.lock:
                    signal.raise_signal(signal.SIGTERM)
                    signal.raise_signal(signal.SIGINT)
                print(runner.run([Step("fmt", STATIC, fixed("touch", "{self.directory}/ran"))]), runner.outcome())
        """
        done = subprocess.run([sys.executable, "-B", "-c", code], cwd=TOOLS, capture_output=True, text=True, timeout=600)
        self.assertEqual(done.stdout.splitlines(), ["GATE-FAIL interrupted by SIGTERM", "False GATE-FAIL interrupted by SIGTERM"], done.stderr)
        self.assertFalse((self.directory / "ran").exists())

    def test_a_signal_stops_the_steps_although_the_main_thread_sleeps_through_it(self):
        """Python runs a handler in the main thread alone, and nothing wakes that for a signal that came just before it slept."""
        stopping = []

        def elsewhere():
            signal.pthread_kill(threading.get_ident(), signal.SIGTERM)
            stopping.append(runner.is_stopping())

        with contextlib.closing(self.runner()) as runner, gate_flow.stopped_by_signals(runner):
            thread = threading.Thread(target=elsewhere)
            thread.start()
            thread.join()
            self.assertEqual(stopping, [True])
            self.assertEqual(runner.outcome(), "GATE-FAIL interrupted by SIGTERM")

    def test_a_gate_that_another_signal_has_stopped_does_not_pass(self):
        """Any signal with a handler wakes what waits, so the steps stop. Nothing was checked by them."""
        earlier = signal.signal(signal.SIGUSR1, lambda *_: None)
        self.addCleanup(signal.signal, signal.SIGUSR1, earlier)
        with contextlib.closing(self.runner()) as runner, gate_flow.stopped_by_signals(runner):
            signal.raise_signal(signal.SIGUSR1)
            self.assertFalse(runner.run([Step("fmt", STATIC_LANE, fixed("true"))]))
            self.assertEqual(runner.outcome(), "GATE-FAIL stopped by signal")
            self.assertEqual(runner.tally.ran, [])

    def test_a_runner_leaves_no_descriptor_open_whether_it_passes_or_fails(self):
        before = os.listdir("/proc/self/fd")
        for command, passes in (("true", True), ("false", False)):
            with self.subTest(command=command), contextlib.closing(self.runner()) as runner:
                self.assertEqual(runner.run([Step(command, STATIC_LANE, fixed(command))]), passes)
            self.assertEqual(os.listdir("/proc/self/fd"), before)

    def test_a_step_that_is_gone_when_it_is_stopped_is_no_failure_of_the_gate(self):
        with contextlib.closing(self.runner()) as runner:
            step = subprocess.Popen(["cat"], stdin=subprocess.PIPE, start_new_session=True)

            def gone(_group, _number):
                step.stdin.close()
                raise ProcessLookupError

            runner.interrupt(signal.SIGTERM)
            with mock.patch.object(os, "killpg", gone):
                self.assertIsNone(runner.wait(step))


if __name__ == "__main__":
    unittest.main()
