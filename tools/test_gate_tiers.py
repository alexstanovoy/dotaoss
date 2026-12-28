"""What each tier of tools/gate checks for a change of this repository: its own routing (tools/test_groups.toml), the gate's own
steps and its own memory of what passed. Nothing is run; tools/test_gate_flow.py tells how steps run."""

import contextlib
import functools
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import tomllib
import unittest

sys.dont_write_bytecode = True
import gate_flow  # noqa: E402
import gate_steps  # noqa: E402
import test_groups  # noqa: E402

CRATES, GROUPS, ROUTES = test_groups.load()
ROUTER = test_groups.Router(CRATES, GROUPS, ROUTES)
CORE = "crates/dotaoss_core/src/lib.rs"
LUA = "crates/dotaoss_lua/src/lib.rs"
SIM = "crates/dotaoss_sim/src/game/world.rs"
WORLD = "crates/dotaoss_world/src/lib.rs"
BY_UNIT = ("test", "clippy", "pending-contracts")  # the steps that remember each crate or group on its own


def steps(tier, *paths, wasm=False, arch="native"):
    """The steps of `tier` by name, for a change of `paths`."""
    reach = gate_steps.REACH.get(tier)
    changed = list(paths) if reach else None
    rows = test_groups.plan_report(ROUTER, "a" * 40 if reach else None, changed, direct=reach == "direct")
    plan = gate_flow.plan_of(rows, reach, "origin/main", tuple(changed or ()))
    return {step.name: step for step in gate_steps.steps(plan, tier, arch, again=False, wasm=wasm)}


def needed(chosen):
    """The steps that would run and are not the static checks, which always do."""
    return {name for name, step in chosen.items() if step.needed and step.lane != gate_steps.STATIC}


def called(step):
    return step.command(tuple(step.parts()))


def packages(command):
    """The packages a cargo command names."""
    return {name for option, name in zip(command, command[1:]) if option == "-p"}


@functools.cache
def tree(*arguments):
    """What cargo itself resolves for the packages and features of `arguments`: a line `NAME FEATURE,...` for each crate."""
    listed = subprocess.run(["cargo", "tree", "--offline", "--locked", "--prefix", "none", "--format", "{p}|{f}", *arguments],
                            cwd=gate_flow.ROOT, check=True, capture_output=True, text=True, timeout=600).stdout
    crates = {}
    for line in filter(None, listed.splitlines()):
        package, features = line.split("|")
        crates.setdefault(package.split()[0], set()).update(filter(None, features.removesuffix(" (*)").split(",")))
    return crates


def linted(command):
    """The features each package of a clippy command is linted with."""
    assert command[:2] == ["cargo", "clippy"], command
    return tree("--edges", "normal,build,dev", "--depth", "0", *command[2:command.index("--all-targets")])


def compiled_for_the_browser(command):
    """The crates of this repository that a wasm step compiles."""
    options = [word for word in command[2:] if word != "--release"]
    return set(tree("--edges", "normal,build", *options)) & ROUTER.workspace()


def source_of(crate):
    return f"{CRATES[crate].directory}/src/lib.rs"


class Standard(unittest.TestCase):
    """The changed crates alone."""

    def test_a_change_of_one_crate_checks_that_crate_and_no_other(self):
        for path, crate, group, more in (
            (CORE, "dotaoss_core", "core", {"clippy", "kani-gate"}),
            (LUA, "dotaoss_lua", "lua", {"clippy-lua"}),
            ("crates/dotaoss_gym/src/lib.rs", "dotaoss_gym", "gym", {"clippy"}),
            ("crates/dotaoss_replay/src/lib.rs", "dotaoss_replay", "replay", {"clippy"}),
        ):
            with self.subTest(crate=crate):
                chosen = steps("standard", path)
                self.assertEqual(needed(chosen), {"test-groups-built", "test", "pending-contracts"} | more)
                self.assertEqual(called(chosen["test"]), ["python3", "tools/test_groups.py", "run", group])
                self.assertEqual(called(chosen["pending-contracts"]), ["python3", "tools/test_groups.py", "pending", group])
                self.assertEqual(called(chosen["test-groups-built"]), ["python3", "tools/test_groups.py", "check", "--direct", "--base", "origin/main"])
                for name in more & {"clippy", "clippy-lua"}:
                    self.assertEqual(packages(called(chosen[name])), {crate})

    def test_a_crate_alone_is_linted_with_every_feature_that_it_has_beside_the_others(self):
        """A pass of a crate stands for it in every tier, so none of its features may come from the crates linted beside it."""
        together = linted(called(steps("full")["clippy"]))
        self.assertEqual(set(together), ROUTER.linted() - set(gate_steps.SERVER_CLIENTS))
        for crate, features in together.items():
            with self.subTest(crate=crate):
                alone = [linted(called(step)).get(crate, set()) for name, step in steps("standard", source_of(crate)).items() if name.startswith("clippy") and step.needed]
                self.assertTrue(any(features <= each for each in alone), f"together {sorted(features)}, alone {list(map(sorted, alone))}")

    def test_the_crates_with_features_of_their_own_are_linted_as_their_tests_are_built(self):
        self.assertEqual(set(gate_steps.CLIPPY_FEATURES), {"dotaoss_wire", "dotaoss_replay", "dotaoss_client_sdk", "dotaoss_server", "dotaoss_testkit"})
        for crate, features in gate_steps.CLIPPY_FEATURES.items():
            with self.subTest(crate=crate):
                self.assertEqual(set(features), set(CRATES[crate].features))
                self.assertEqual(called(steps("standard", source_of(crate))["clippy"]), [
                    "cargo", "clippy", "-p", crate, "--features", ",".join(f"{crate}/{feature}" for feature in features), "--all-targets", "--keep-going", "--", "-D", "warnings"])

    def test_the_browser_builds_of_a_changed_crate_are_checked_when_asked_for(self):
        """Every crate that some build for the browser compiles is checked by one that does."""
        builds = {name: compiled_for_the_browser(called(step)) for name, step in steps("full").items() if name.startswith("wasm")}
        browser = set().union(*builds.values())
        self.assertLessEqual({"dotaoss_proto", "dotaoss_wire", "dotaoss_core", "dotaoss_replay", "dotaoss_derive", "dotaoss_client_sdk", "dotaoss_sim", "dotaoss_world",
                              "dotaoss_bot_sdk", "dotaoss_bot", "dotaoss_lua", "dotaoss_radovid"}, browser)
        for crate in sorted(browser):
            for options, kinds in (({"wasm": True}, {"wasm"}), ({"arch": "all"}, {"wasm", "wasm-release"})):
                with self.subTest(crate=crate, options=options):
                    checked = {name for name in needed(steps("standard", source_of(crate), **options)) if name.startswith("wasm")}
                    self.assertEqual({"wasm-release" if name.startswith("wasm-release") else "wasm" for name in checked}, kinds)
                    self.assertTrue(all(crate in builds[name] for name in checked), checked)

    def test_the_socket_of_the_browser_is_compiled_when_its_crate_changes(self):
        chosen = steps("standard", "crates/dotaoss_wire/src/web.rs", wasm=True)
        self.assertIn("web", tree("--edges", "normal,build", *called(chosen["wasm-web"])[2:])["dotaoss_wire"])
        self.assertIn("wasm-web", needed(chosen))

    def test_the_bench_of_the_lua_host_runs_when_it_changes(self):
        bench = steps("standard", "crates/dotaoss_lua/benches/lua_host/main.rs")
        self.assertEqual(bench["test"].units, ("lua", "game_determinism"))
        commands = next(group.commands for group in GROUPS if group.name == "game_determinism")
        self.assertTrue(any("lua_host" in command for command in commands))

    def test_the_browser_is_left_to_the_other_tiers(self):
        for path in (CORE, LUA, "crates/dotaoss_client_sdk/src/lib.rs", "Cargo.toml"):
            with self.subTest(path=path):
                self.assertFalse([name for name in steps("standard", path) if name.startswith("wasm")])

    def test_only_a_changed_fuzz_target_is_fuzzed(self):
        for path in (CORE, LUA, "Cargo.toml"):
            with self.subTest(path=path):
                self.assertNotIn("fuzz-smoke", needed(steps("standard", path)))
        for path in ("fuzz/fuzz_targets/server_orders.rs", "fuzz/Cargo.toml", "crates/dotaoss_lua/fuzz/fuzz_targets/lua_binding.rs"):
            with self.subTest(path=path):
                self.assertEqual(needed(steps("standard", path)), {"fuzz-smoke", "test-groups-built"})

    def test_the_proofs_are_those_of_the_changed_crates_or_all_for_their_runner(self):
        def proved(*paths):
            step = steps("standard", *paths)["kani-gate"]
            return called(step)[3:] if step.needed else None

        self.assertEqual(proved(CORE), ["--crate", "dotaoss_core"])
        self.assertEqual(proved("crates/dotaoss_proto/src/lib.rs", CORE), ["--crate", "dotaoss_proto", "--crate", "dotaoss_core"])
        for runner in (["tools/kani.py"], ["tools/kani_budgets.tsv", CORE]):  # which every proof depends on
            self.assertEqual(proved(*runner), ["--affected", "--base", "origin/main"])
        self.assertEqual(proved("Cargo.toml"), ["--affected", "--base", "origin/main"])
        self.assertEqual(proved(SIM), ["--crate", "dotaoss_sim"])
        self.assertIsNone(proved(WORLD))
        self.assertIsNone(proved(LUA))

    def test_the_panic_audit_runs_for_a_crate_with_entrypoints_and_for_itself(self):
        for path in ("crates/dotaoss_wire/src/frame.rs", "crates/dotaoss_proto/src/lib.rs", "tools/panic_audit.py", "tools/panic_audit/src/main.rs"):
            with self.subTest(path=path):
                self.assertLessEqual({"panic-audit", "panic-audit-clippy"}, needed(steps("standard", path)))
        for path in (CORE, LUA, WORLD):
            with self.subTest(path=path):
                self.assertFalse({"panic-audit", "panic-audit-clippy"} & needed(steps("standard", path)))

    def test_the_audited_crates_are_those_the_audited_program_builds_on(self):
        manifest = tomllib.loads((gate_flow.ROOT / "tools/panic_audit/Cargo.toml").read_text())
        self.assertEqual({name for name, spec in manifest["dependencies"].items() if "path" in spec}, set(gate_steps.AUDITED))

    def test_a_step_that_is_left_out_does_not_claim_that_what_it_builds_on_is_unchanged(self):
        self.assertEqual(steps("standard", CORE)["clippy-lua"].reason, "dotaoss_lua itself is unchanged")
        self.assertEqual(steps("extended", LUA)["clippy-client-default"].reason, "dotaoss_client_sdk and what it builds on are unchanged")
        self.assertEqual(steps("standard", LUA, wasm=True)["wasm-web"].reason, "dotaoss_client_sdk, dotaoss_wire themselves are unchanged")
        self.assertEqual(steps("extended", LUA, wasm=True)["wasm-web"].reason, "dotaoss_client_sdk and what it builds on are unchanged")


class Extended(unittest.TestCase):
    """The changed crates and every crate that builds on them."""

    def test_a_change_of_one_crate_checks_every_crate_above_it(self):
        for path, crate in ((CORE, "dotaoss_core"), (LUA, "dotaoss_lua"), (SIM, "dotaoss_sim"), (WORLD, "dotaoss_world")):
            with self.subTest(crate=crate):
                chosen = steps("extended", path)
                above = ROUTER.above(crate, launched=False) & ROUTER.workspace()
                self.assertEqual(set().union(*(packages(called(step)) for name, step in chosen.items() if name.startswith("clippy") and step.needed)), above)
                self.assertLessEqual(ROUTER.crate_wide(crate), set(chosen["test"].units))
                self.assertEqual(called(chosen["test-groups-built"]), ["python3", "tools/test_groups.py", "check", "--consumers", "--base", "origin/main"])
                self.assertLessEqual({"fuzz-smoke", "fuzz-apart", "fuzz-asan", "network-stress", "bench-digests", "workshop-pin-prefix"}, needed(chosen))

    def test_a_change_below_the_proved_crates_proves_what_it_reaches(self):
        self.assertEqual(called(steps("extended", CORE)["kani-ext"]), ["tools/kani.sh", "--lane", "ext", "--affected", "--base", "origin/main"])
        self.assertIn("panic-audit", needed(steps("extended", "crates/dotaoss_proto/src/lib.rs")))

    def test_the_browser_is_checked_when_asked_for(self):
        def wasm(**options):
            return {name for name in needed(steps("extended", CORE, **options)) if name.startswith("wasm")}

        development = {f"wasm{name}" for name in ("", "-world", "-bot-sdk", "-bot", "-lua", "-radovid", "-web")}
        self.assertEqual(wasm(), set())
        self.assertEqual(wasm(wasm=True), development)
        self.assertEqual(wasm(arch="all"), development | {name.replace("wasm", "wasm-release", 1) for name in development})
        self.assertEqual({name for name in needed(steps("extended", LUA, wasm=True)) if name.startswith("wasm")}, {"wasm-lua"})


class Everything(unittest.TestCase):
    def test_a_file_of_the_whole_workspace_checks_every_crate_and_group_in_both_tiers(self):
        for path in ("Cargo.toml", "Cargo.lock", ".cargo/config.toml", "tools/gate_steps.py", "tools/test_groups.py", "new.txt"):
            for tier, proofs in (("standard", "kani-gate"), ("extended", "kani-ext")):
                with self.subTest(path=path, tier=tier):
                    chosen = steps(tier, path)
                    self.assertEqual(set(chosen["test"].units), set(ROUTER.names))
                    self.assertEqual(set(chosen["clippy"].units), ROUTER.linted() - set(gate_steps.SERVER_CLIENTS))
                    self.assertEqual(chosen["test-groups-built"].units, ("full",))
                    self.assertLessEqual({"clippy-lua", "clippy-radovid", "doc-proto", "panic-audit", proofs}, needed(chosen))

    def test_a_release_leaves_nothing_out(self):
        chosen = steps("full")
        self.assertEqual([name for name, step in chosen.items() if not step.needed], [])
        self.assertEqual(set(chosen["test"].units), set(ROUTER.names))
        self.assertEqual(called(chosen["kani-all"]), ["tools/kani.sh", "--lane", "all", "--again"])
        self.assertEqual(called(chosen["workshop-pin"]), ["python3", "tools/pins.py", "verify", "workshop"])
        self.assertEqual(sum(name.startswith("wasm") for name in chosen), 14)
        self.assertLessEqual(set(steps("extended", "Cargo.toml", arch="all")) - {"kani-ext", "workshop-pin-prefix"}, set(chosen))


class Remembered(unittest.TestCase):
    """What a pass of one tier stands for in the next."""

    def left(self, earlier, later):
        """The units of each step of `later` that remain after every step of `earlier` passed, and nothing else did."""
        with tempfile.TemporaryDirectory() as directory:
            passed = gate_flow.Passed(Path(directory) / "passed", "tree")
            passed.add([name for step in earlier.values() if step.needed for name in step.parts().values()])
            with contextlib.closing(gate_flow.Runner(passed, "tree", Path(directory), again=False)) as runner:
                return {name: set(runner.left(step)) for name, step in later.items() if step.needed and runner.left(step)}

    def test_a_pass_of_the_changed_crate_leaves_every_crate_above_it_to_check(self):
        for path, crate in ((CORE, "dotaoss_core"), (LUA, "dotaoss_lua"), (SIM, "dotaoss_sim"), (WORLD, "dotaoss_world")):
            with self.subTest(crate=crate):
                standard, extended = steps("standard", path), steps("extended", path)
                left = self.left(standard, extended)
                for name in BY_UNIT:
                    checked = set(standard[name].units) if standard[name].needed else set()
                    self.assertEqual(left.get(name, set()), set(extended[name].units) - checked, name)
                self.assertTrue(left["test"], "the consumers' groups are still to run")
                self.assertIn("test-groups-built", left, "the tests of the consumers were not listed")
                self.assertIn("fuzz-smoke", left)
                self.assertEqual("kani-ext" in left, crate in {"dotaoss_core", "dotaoss_sim"})
                self.assertNotIn("fmt", left)

    def test_a_pass_of_the_changed_crate_is_reused(self):
        left = self.left(steps("standard", CORE), steps("extended", CORE))
        self.assertNotIn("core", left["test"])
        self.assertNotIn("dotaoss_core", left["clippy"])
        self.assertIn("dotaoss_world", left["clippy"])
        self.assertNotIn("clippy-lua", self.left(steps("standard", LUA), steps("extended", LUA)))

    def test_a_pass_of_extended_leaves_standard_only_what_is_asked_of_the_selection(self):
        left = self.left(steps("extended", CORE), steps("standard", CORE))
        self.assertEqual(set(left), {"test-groups-built"})

    def test_a_browser_build_checked_for_a_changed_crate_is_not_checked_again(self):
        for path in (CORE, "crates/dotaoss_wire/src/web.rs"):
            with self.subTest(path=path):
                standard, extended = steps("standard", path, wasm=True), steps("extended", path, wasm=True)
                checked = {name for name in needed(standard) if name.startswith("wasm")}
                self.assertTrue(checked)
                self.assertFalse(checked & set(self.left(standard, extended)))
                self.assertFalse(checked & set(self.left(standard, steps("full"))))
                self.assertFalse(checked & set(self.left(extended, standard)))

    def test_the_proofs_name_each_pass_that_stands_for_them_once_and_not_their_own(self):
        for tier in ("standard", "extended"):
            for paths in ((CORE,), ("Cargo.toml",)):
                with self.subTest(tier=tier, paths=paths):
                    step = next(step for name, step in steps(tier, *paths).items() if name.startswith("kani"))
                    self.assertEqual(len(step.also_checked_by), len(set(step.also_checked_by)))
                    self.assertFalse(set(step.also_checked_by) & set(step.parts().values()))

    def test_a_change_that_selects_everything_does_not_stand_for_the_repeated_tests_and_proofs_of_a_release(self):
        """Both look at the changed files alone, also when one of those selects every crate and group."""
        for tier in ("standard", "extended"):
            with self.subTest(tier=tier):
                left = self.left(steps(tier, "Cargo.toml", CORE), steps("full"))
                self.assertEqual(called(steps("full")["network-stress"]), ["python3", "tools/stress_tests.py", "--all"])
                self.assertLessEqual({"network-stress", "kani-all"}, set(left))

    def test_a_pass_of_everything_is_reused_by_every_tier(self):
        for tier in ("standard", "extended"):
            with self.subTest(tier=tier):
                self.assertEqual(self.left(steps("full"), steps(tier, "Cargo.toml", arch="all")), {})
                self.assertEqual(self.left(steps("full"), steps(tier, CORE, wasm=True)), {})


if __name__ == "__main__":
    unittest.main()
