"""Which tests tools/gate_targets.py finds for a change of this repository, and how it builds and runs them. No Rust is built."""

import contextlib
import dataclasses
import io
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
import gate_manifests  # noqa: E402
import gate_rules  # noqa: E402
import gate_targets  # noqa: E402
import test_groups  # noqa: E402
from test_gate_rules import CRATES, GROUPS, ROUTER, SOURCES, touched  # noqa: E402

SCENARIOS = "crates/dotaoss_scenarios/tests"
SIM = "crates/dotaoss_sim/src/game"


def choose(*paths):
    """What a change of these files calls for by where they lie: the rules, which tools/test_gate_rules.py looks at, are left out."""
    with mock.patch.object(gate_rules, "TESTS", ()):
        return gate_targets.Chooser(ROUTER, [touched(path) for path in sorted(paths)], SOURCES).choose()


def choose_with_before(crate, before, *paths):
    """Like `choose`, with a `before` prerequisite attached to `crate`'s selectors."""
    patched = [
        dataclasses.replace(
            group,
            selectors=[
                dataclasses.replace(selector, before=before) if selector.build.crate == crate else selector
                for selector in group.selectors
            ],
        )
        for group in GROUPS
    ]
    sources = gate_targets.Sources(CRATES, patched)
    sources.parsed = SOURCES.parsed
    with mock.patch.object(gate_rules, "TESTS", ()):
        return gate_targets.Chooser(test_groups.Router(CRATES, patched, test_groups.load(gate_manifests.metadata, gate_manifests.features)[2]),
                                    [touched(path) for path in sorted(paths)], sources).choose()


def tests(choice):
    """The tests of a choice, by their crate and target."""
    found = {}
    for place, names in choice.tests.items():
        found.setdefault(f"{place.build.crate} {place.target}", set()).update(names)
    return found


def listed(crate, target):
    """All tests of a target in the build that most of its groups run."""
    plain = test_groups.plain_build(CRATES[crate], gate_manifests.features)
    return {name for name, build in SOURCES.of(crate)[target].tests.items() if build == plain}


class Rust(unittest.TestCase):
    def test_a_library_calls_for_all_tests_of_its_crate_that_are_quick_and_for_no_other(self):
        beside = {"dotaoss_core": {"admission_alloc", "boundaries", "dota_turns", "rules_source", "shop_geometry", "unit_facing"}, "dotaoss_proto": {"control_wire", "decoding", "id_registry"}}
        for path, crate in (("crates/dotaoss_core/src/lib.rs", "dotaoss_core"), ("crates/dotaoss_proto/src/view.rs", "dotaoss_proto"),
                            (f"{SIM}/world.rs", "dotaoss_sim"), ("crates/dotaoss_core/build.rs", "dotaoss_core"), ("crates/dotaoss_core/Cargo.toml", "dotaoss_core")):
            with self.subTest(path=path):
                choice = choose(path)
                self.assertEqual(set(choice.crates), {crate})
                targets = {"lib", *(f"test:{name}" for name in beside.get(crate, ()))}
                self.assertEqual(tests(choice), {f"{crate} {target}": listed(crate, target) for target in targets})

    def test_the_integration_tests_of_a_crate_wait_where_they_are_most_of_it_or_need_a_build_first(self):
        for crate in ("dotaoss_lua", "dotaoss_dem_convert", "dotaoss_gym", "dotaoss_server", "dotaoss_world"):
            with self.subTest(crate=crate):
                choice = choose(f"crates/{crate}/src/lib.rs")
                self.assertEqual([target for target in tests(choice) if not target.startswith(f"{crate} lib")], [])
        with_before = choose_with_before("dotaoss_core", (("cargo", "build", "--release", "-p", "dotaoss_server"),), "crates/dotaoss_core/src/lib.rs")
        self.assertEqual(set(tests(with_before)), {"dotaoss_core lib"})

    def test_a_file_of_scenarios_calls_for_its_own_tests_alone(self):
        path = f"{SCENARIOS}/heroes/luna/eclipse.rs"
        choice = choose(path)
        self.assertEqual(set(choice.crates), {"dotaoss_scenarios"})
        found = tests(choice)["dotaoss_scenarios test:heroes_k05"]
        self.assertEqual(len(tests(choice)), 1)
        self.assertEqual({name.rsplit("::", 1)[0] for name in found}, {"luna::eclipse"})
        self.assertEqual(choice.reasons, {"dotaoss_scenarios test:heroes_k05": [f"in {path}"]})

    def test_a_module_calls_for_the_tests_below_it(self):
        found = tests(choose(f"{SCENARIOS}/heroes/luna/mod.rs"))["dotaoss_scenarios test:heroes_k05"]
        self.assertEqual(found, {name for name in listed("dotaoss_scenarios", "test:heroes_k05") if name.startswith("luna::")})

    def test_the_root_of_a_target_calls_for_all_of_it_unless_a_module_of_it_changed_as_well(self):
        root, module = f"{SCENARIOS}/vision/main.rs", f"{SCENARIOS}/vision/fog_and_sight.rs"
        self.assertEqual(tests(choose(root)), {"dotaoss_scenarios test:vision": listed("dotaoss_scenarios", "test:vision")})
        self.assertEqual(tests(choose(root, module)), tests(choose(module)))

    def test_a_source_calls_for_the_tests_that_are_named_after_it(self):
        """A kit has no test of its own."""
        kit = tests(choose("crates/kits/dotaoss_kit05/src/luna.rs"))
        self.assertEqual(kit, tests(choose(f"{SCENARIOS}/heroes/luna/mod.rs")))
        system = tests(choose(f"{SIM}/systems/courier.rs"))
        self.assertEqual(set(system), {"dotaoss_sim lib", "dotaoss_world lib", "dotaoss_scenarios test:items"})
        self.assertTrue(all("courier" in name.split("::") for name in system["dotaoss_world lib"] | system["dotaoss_scenarios test:items"]))

    def test_the_same_name_is_looked_for_in_every_group_that_a_file_is_routed_to(self):
        hero = tests(choose("crates/dotaoss_core/src/heroes/luna/mod.rs"))
        self.assertEqual(hero["dotaoss_scenarios test:heroes_k05"], tests(choose("crates/kits/dotaoss_kit05/src/luna.rs"))["dotaoss_scenarios test:heroes_k05"])
        for path in (f"{SIM}/ability_draft.rs", "crates/dotaoss_core/src/ability_draft.rs"):
            with self.subTest(path=path):
                found = tests(choose(path))
                self.assertTrue(found["dotaoss_scenarios test:modes"])
                self.assertTrue(all(name.startswith("ability_draft::") for name in found["dotaoss_scenarios test:modes"]))
        self.assertNotIn("dotaoss_lua test:actions", tests(choose(f"{SIM}/systems/actions.rs")), "that crate names its tests after its own parts")
        self.assertEqual({name.split()[0] for name in tests(choose("crates/dotaoss_client_sdk/src/catalog.rs"))}, {"dotaoss_client_sdk"}, "its catalog is not the one of the scenarios")

    def test_unit_tests_that_are_split_among_groups_run_by_the_file(self):
        found = tests(choose("crates/dotaoss_world/src/game/tests/movement.rs"))
        self.assertEqual(set(found), {"dotaoss_world lib"})
        self.assertTrue(all(name.startswith("game::tests::movement::") for name in found["dotaoss_world lib"]))

    def test_each_test_runs_as_its_group_runs_it(self):
        place, = choose("crates/dotaoss_world/src/game/tests/invoker.rs").tests
        self.assertEqual(dict(place.env), {"DOTAOSS_VERIFY_KIT_GATES": "1"})
        before = (("cargo", "build", "--release", "-p", "dotaoss_server"),)
        self.assertEqual({place.before for place in choose_with_before("dotaoss_core", before, "crates/dotaoss_core/src/lib.rs").tests}, {()}, "no unit test starts the server")
        place, = choose_with_before("dotaoss_core", before, "crates/dotaoss_core/tests/boundaries.rs").tests
        self.assertEqual(place.before, before)

    def test_what_takes_minutes_runs_only_when_its_own_file_changed(self):
        for crate, target in gate_targets.MARATHONS:
            with self.subTest(target=target):
                found = SOURCES.of(crate)[target]
                if found.root in found.files.values():
                    self.assertIn(f"{crate} {target}", tests(choose(found.root)))
                source = CRATES[crate].directory + "/src/lib.rs"
                self.assertNotIn(f"{crate} {target}", tests(choose(source)))

    def test_a_helper_of_many_targets_is_left_to_the_other_tiers(self):
        path = "crates/dotaoss_lua/tests/support/mod.rs"
        choice = choose(path)
        self.assertEqual(choice.tests, {})
        self.assertRegex(choice.later[path], r"^\d+ test targets of dotaoss_lua build on it$")

    def test_a_binary_that_is_tested_calls_for_its_tests(self):
        source = "crates/dotaoss_arena/src"
        own = tests(choose(f"{source}/arena/tests.rs"))
        self.assertEqual(set(own), {"dotaoss_arena bin:dotaoss_arena"})
        self.assertTrue(own["dotaoss_arena bin:dotaoss_arena"])
        self.assertEqual(tests(choose(f"{source}/arena/mod.rs")), own, "the tests below it")
        self.assertEqual(set(tests(choose(f"{source}/main.rs"))), set(own))
        self.assertEqual(choose("crates/dotaoss_gym/examples/random_duel.rs").tests, {}, "nothing tests that one")

    def test_a_test_that_only_a_build_with_more_features_has_runs_in_that_build(self):
        for crate, path, module in (("dotaoss_world", "crates/dotaoss_world/src/game/tests/moved_inline/profile.rs", "game::tests::moved_inline::profile"),
                                    ("dotaoss_sim", "crates/dotaoss_sim/src/profile/record.rs", "profile::record")):
            with self.subTest(path=path):
                featured = {place: names for place, names in choose(path).tests.items() if "phase-profile" in place.build.features}
                (place, names), = featured.items()
                self.assertEqual((place.build.crate, place.build.profile, place.target), (crate, "dev", "lib"))
                self.assertTrue(names)
                self.assertTrue(all(name.startswith(f"{module}::") for name in names), names)

    def test_a_build_with_more_features_is_left_out_unless_a_test_of_it_changed(self):
        """It compiles the crate and all below it a second time."""
        for path in (f"{SIM}/world.rs", "crates/dotaoss_world/src/game/tests/movement.rs", "crates/dotaoss_wire/src/server/ws.rs"):
            with self.subTest(path=path):
                crate = ROUTER.crate_of(path).name
                self.assertEqual({place.build for place in choose(path).tests}, {test_groups.plain_build(CRATES[crate], gate_manifests.features)})

    def test_an_importer_calls_for_its_own_tests_and_no_crate_of_the_workspace(self):
        choice = choose("tools/import_items/src/main.rs")
        self.assertEqual((set(choice.crates), set(tests(choice))), (set(), {"import_items bin:import_items"}))


class Elsewhere(unittest.TestCase):
    def test_a_python_tool_calls_for_the_tests_of_its_name_or_else_for_those_that_import_it(self):
        for path, modules in (
            ("tools/gate_flow.py", {"test_gate_flow"}), ("tools/red_ledger.py", {"test_red_ledger"}), ("tools/test_groups.py", {"test_test_groups"}),
            ("tools/test_pins.py", {"test_pins"}), ("tools/kani.py", {"test_kani_gate"}), ("tools/codemods/access.py", {"test_access_codemod"}),
            ("tools/gate_steps.py", {"test_gate_flow", "test_gate_rules", "test_gate_tiers"}), ("tools/gate", {"test_gate_flow"}),
        ):
            with self.subTest(path=path):
                choice = choose(path)
                self.assertEqual((set(choice.modules), choice.tests, choice.crates), (modules, {}, {}))

    def test_python_tests_that_build_rust_run_only_when_they_changed(self):
        self.assertEqual(set(choose("tools/test_fuzz_smoke.py").modules), {"test_fuzz_smoke"})
        choice = choose("tools/fuzz_smoke.py")
        self.assertEqual((choice.modules, choice.later), ({}, {"tools/fuzz_smoke.py": "test_fuzz_smoke builds Rust"}))

    def test_a_file_that_selects_everything_elsewhere_calls_for_no_more_than_itself(self):
        choice = choose("Cargo.toml", "Cargo.lock", "clippy.toml", "somewhere/new.txt")
        self.assertEqual((choice.crates, choice.tests, choice.modules), ({}, {}, {}))
        self.assertEqual(set(choice.later), {"Cargo.toml", "Cargo.lock", "clippy.toml", "somewhere/new.txt"})
        self.assertEqual(tests(choose("Cargo.toml", "crates/dotaoss_core/src/lib.rs")), tests(choose("crates/dotaoss_core/src/lib.rs")))

    def test_a_document_calls_for_nothing_and_a_fuzz_target_for_a_step_alone(self):
        choice = choose("README.md", "crates/dotaoss_server/README.md")
        self.assertEqual((choice.crates, choice.steps, choice.tests, choice.modules, choice.later), ({}, {}, {}, {}, {}))
        fuzzed = choose("fuzz/fuzz_targets/server_orders.rs")
        self.assertEqual((fuzzed.tests, fuzzed.later, "fuzz-smoke" in fuzzed.steps), ({}, {}, True))

    def test_the_gate_is_told_the_crates_the_tests_with_their_reasons_and_what_is_left(self):
        path = f"{SCENARIOS}/heroes/luna/eclipse.rs"
        told = json.loads(gate_targets.plan(choose(path, "Cargo.toml", "tools/pins.py")))
        count = len(tests(choose(path))["dotaoss_scenarios test:heroes_k05"])
        self.assertEqual({name for name in told["steps"] if ":" in name}, {"clippy:dotaoss_scenarios", "fmt:dotaoss_scenarios"})
        self.assertEqual(set(told["steps"]) & set(told["skipped"]), set())
        self.assertEqual({name.partition(":")[0] for name in (*told["steps"], *told["skipped"])}, set(gate_rules.STEPS) | {"clippy", "fmt"})
        self.assertEqual({"tests": told["tests"], "later": told["later"]}, {
            "tests": [f"dotaoss_scenarios test:heroes_k05 ({count} tests): in {path}", "tools/test_pins.py: tests tools/pins.py"],
            "later": ["Cargo.toml: it has no test of its own"],
        })


class Running(unittest.TestCase):
    def test_only_the_targets_that_hold_a_chosen_test_are_built(self):
        choice, commands = choose(f"{SCENARIOS}/heroes/luna/eclipse.rs"), []

        def cargo(command, **_):
            commands.append(command)
            return subprocess.CompletedProcess(command, 0, stdout="")

        with mock.patch.object(gate_targets.subprocess, "run", cargo), mock.patch("builtins.print"):
            gate_targets.build(CRATES, choice)
        self.assertEqual(commands, [["cargo", "test", "-p", "dotaoss_scenarios", "--profile", "test-release", "--test", "heroes_k05", "--no-run",
                                     "--message-format=json-render-diagnostics"]])

    def test_a_test_that_its_binary_does_not_have_is_a_failure(self):
        """It would be left out, and nothing would tell."""
        choice = choose(f"{SCENARIOS}/heroes/luna/eclipse.rs")
        place, = choice.tests
        binary = test_groups.Listed({place.target: []}, {})
        with mock.patch.object(gate_targets, "build", lambda *_: {place.build: binary}), self.assertRaisesRegex(test_groups.Failure, "has no test luna::eclipse::"):
            gate_targets.rust_runs(CRATES, choice)

    def test_the_python_tests_of_a_module_run_once_each_however_many_processes_share_them(self):
        runs = gate_targets.python_runs({"test_gate_flow": "", "test_pins": ""})
        ids = [name for run in runs for name in run.command[4:]]
        self.assertEqual(sorted(ids), sorted(name for name in test_groups.list_unittest("tools").tests[test_groups.UNITTEST]
                                             if name.split(".")[0] in ("test_gate_flow", "test_pins")))
        self.assertLessEqual(max(sum(run.groups == {f"tools/{module}.py"} for run in runs) for module in ("test_gate_flow", "test_pins")),
                             gate_targets.PYTHON_PROCESSES_A_MODULE)
        self.assertTrue(all(run.expected == len(run.command[4:]) for run in runs))

    def test_a_rule_may_ask_for_one_class_of_a_module(self):
        run, = gate_targets.python_runs({"test_kani_gate": "WireTagTableTest"})
        self.assertTrue(run.command[4:])
        self.assertTrue(all(name.startswith("test_kani_gate.WireTagTableTest.") for name in run.command[4:]))

    def test_a_pending_contract_runs_alone_and_a_ledger_that_names_another_is_a_failure(self):
        choice = choose(f"{SCENARIOS}/heroes/luna/eclipse.rs")
        (place, names), = choice.tests.items()
        choice.tests, choice.pending = {}, {place: names}
        for pending, fails in ((frozenset(names), False), (frozenset(), True)):
            listed = test_groups.Listed({place.target: sorted(names)}, {}, {place.target: Path("/bin/true")}, pending={place.target: pending})
            with self.subTest(fails=fails), mock.patch.object(gate_targets, "build", lambda *_: {place.build: listed}):
                if fails:
                    with self.assertRaisesRegex(test_groups.Failure, "contracts open that are none"):
                        gate_targets.rust_runs(CRATES, choice)
                    continue
                run, = gate_targets.rust_runs(CRATES, choice)
                self.assertEqual((run.still_red, run.command[1:]), (True, ["--exact", *sorted(names), "--ignored"]))

    def ran(self, *statuses):
        """Whether a run of processes that end like this passed, what it told, and what it left in the target directory."""
        runs = [test_groups.Invocation(f"{number}", ["sh", "-c", f"echo said by {number}; exit {status}"], Path("/"), {}, None, {f"number-{number}"})
                for number, status in enumerate(statuses)]
        with tempfile.TemporaryDirectory() as target, mock.patch.object(test_groups, "target_directory", lambda: target), \
                mock.patch.object(gate_targets, "python_runs", lambda _: runs), contextlib.redirect_stdout(io.StringIO()) as told:
            return gate_targets.run(CRATES, gate_targets.Choice()), told.getvalue(), list(Path(target).iterdir())

    def test_every_failure_is_told_with_what_it_said(self):
        passed, told, left = self.ran(1, 0, 1, 1)
        self.assertFalse(passed)
        self.assertEqual(set(re.findall(r"FAILED after .* groups (\S+)", told)), {"number-0", "number-2", "number-3"})
        for number in (0, 2, 3):
            self.assertEqual(told.count(f"\nsaid by {number}\n"), 1)
        self.assertEqual(left, [])

    def test_a_run_without_a_failure_passes_and_leaves_nothing_behind(self):
        passed, told, left = self.ran(0, 0)
        self.assertEqual((passed, left), (True, []))
        self.assertTrue(told.endswith("gate-targets: passed: 2 processes, 0 tests\n"), told)


if __name__ == "__main__":
    unittest.main()
