"""tools/test_groups.py's routing, selection and guards, on this repository's own groups (tools/test_groups.toml)."""

import dataclasses
import io
import shutil
from contextlib import redirect_stderr, redirect_stdout
from unittest.mock import patch
import os
import select
import signal
import subprocess
import sys
import tempfile
import tomllib
import threading
import unittest
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
import test_groups  # noqa: E402

CRATES, GROUPS, ROUTES = test_groups.load()
ROUTER = test_groups.Router(CRATES, GROUPS, ROUTES)
SERVER = "crates/dotaoss_server/src"
SIM = "crates/dotaoss_sim/src"
WORLD = "crates/dotaoss_world/src"


def groups_of(*paths):
    return test_groups.plan(ROUTER, list(paths))[0]


class Routing(unittest.TestCase):
    def test_importer_coverage_runs_for_each_shared_generator_input(self):
        for path in (
            "crates/dotaoss_core/generated_include.rs",
            "crates/dotaoss_core/hero_codegen.rs",
            "crates/dotaoss_proto/id_codegen.rs",
            "crates/dotaoss_proto/registry/rust-names.txt",
        ):
            with self.subTest(path=path):
                self.assertIn("import_items", groups_of(path))

    def test_script_api_census_tool_and_reference_run_the_tooling_contract(self):
        self.assertEqual(groups_of("tools/bot_api_census.py"), {"tooling"})
        self.assertEqual(groups_of("tools/bot_api_reference.tsv"), {"tooling"})

    def test_the_wire_layout_the_proofs_and_the_lint_bans_run_the_tests_that_read_them(self):
        read = ["crates/dotaoss_proto/registry/wire.txt", "crates/dotaoss_wire/src/server/transport_proofs.rs"]
        for crate in ("dotaoss_proto", "dotaoss_wire", "dotaoss_core"):
            read += [f"crates/{crate}/src/proofs.rs", f"crates/{crate}/clippy.toml"]
        for path in read:
            with self.subTest(path=path):
                self.assertIn("tooling", groups_of(path))

    def test_a_game_system_runs_its_group_the_pins_and_the_whole_matches_but_not_the_practice_map(self):
        self.assertEqual(
            groups_of(f"{SIM}/game/systems/walk.rs"),
            {"game_movement", "game_determinism", "game_world", "import_items", "server_matches"},
        )

    def test_a_change_to_a_game_test_runs_no_whole_match(self):
        self.assertEqual(
            groups_of(f"{WORLD}/game/tests/systems_tests/actions.rs"),
            {"game_combat", "game_determinism", "import_items"},
        )

    def test_the_practice_map_runs_for_the_server_around_the_game_and_for_what_everything_shares(self):
        self.assertIn("server_practice", groups_of(f"{SERVER}/net/conn.rs"))
        self.assertIn("server_practice", groups_of(f"{SIM}/game/world.rs"))
        self.assertIn("server_practice", groups_of("crates/dotaoss_core/src/lib.rs"))

    def test_a_game_test_file_runs_its_group_and_the_pins(self):
        self.assertEqual(
            groups_of(f"{WORLD}/game/tests/runes.rs"),
            {"game_objectives", "game_determinism", "import_items"},
        )

    def test_the_world_runs_server_groups_and_consumers_with_real_matches(self):
        expected = {g.name for g in GROUPS if g.name.startswith(("game_", "server_"))} | {
            "import_items",
            "lua",
            "bot",
            "bot_sdk",
            "gym",
            "arena",
            "scenario_contracts",
        }
        self.assertEqual(groups_of(f"{SIM}/game/world.rs"), expected)

    def test_a_proto_change_runs_everything_built_on_it(self):
        # The importers are crates of their own that read the game files and link no DotaOSS crate, and a delta stream knows nothing of the game.
        self.assertEqual(groups_of("crates/dotaoss_proto/src/lib.rs"), set(ROUTER.names) - {"import_items", "import_map", "tooling", "delta_stream"})

    def test_the_item_ids_run_the_importer(self):
        self.assertIn("import_items", groups_of("crates/dotaoss_proto/registry/ids.txt"))

    def test_a_file_nothing_names_runs_everything(self):
        self.assertEqual(groups_of("somewhere/new.txt"), set(ROUTER.names))

    def test_the_gate_machinery_runs_everything(self):
        self.assertEqual(test_groups.plan(ROUTER, ["tools/kani.sh"]), (set(ROUTER.names), ROUTER.linted(), True))

    def test_every_file_of_the_gate_itself_runs_everything(self):
        for path in ("tools/gate", "tools/gate_flow.py", "tools/gate_steps.py", "tools/gate.sh", "tools/test_groups.py", "tools/test_groups.toml"):
            with self.subTest(path=path):
                self.assertEqual(test_groups.forces_everything(ROUTER, ["DEVELOPMENT.md", path]), path)
        self.assertEqual(groups_of("tools/test_gate_flow.py"), {"tooling"})

    def test_documents_run_nothing_and_lint_nothing(self):
        self.assertEqual(test_groups.plan(ROUTER, ["DEVELOPMENT.md", "crates/dotaoss_server/README.md"]), (set(), set(), False))

    def test_a_change_to_a_crate_the_fuzz_targets_build_on_checks_the_fuzz_targets(self):
        for crate in ("dotaoss_proto", "dotaoss_core", "dotaoss_replay", "dotaoss_server", "dotaoss_client_sdk"):
            self.assertTrue(test_groups.plan(ROUTER, [f"crates/{crate}/src/lib.rs"])[2], crate)

    def test_a_change_to_the_fuzz_targets_checks_the_fuzz_targets(self):
        self.assertTrue(test_groups.plan(ROUTER, ["fuzz/fuzz_targets/server_orders.rs"])[2])

    def test_the_fuzz_crates_of_the_crates_are_planned_like_the_repositorys_own(self):
        self.assertIn("dotaoss_lua", test_groups.fuzz_dependencies())
        for path in ("crates/dotaoss_lua/fuzz/fuzz_targets/lua_binding.rs", "crates/dotaoss_lua/src/lib.rs", "fuzz/fuzz_targets/x.rs"):
            self.assertTrue(test_groups.plan(ROUTER, [path])[2], path)

    def test_a_fuzz_crate_beside_a_crate_runs_no_group_like_the_repositorys_own(self):
        for path in ("fuzz/fuzz_targets/server_orders.rs", "crates/dotaoss_lua/fuzz/Cargo.toml", "crates/dotaoss_lua/fuzz/.gitignore",
                     "crates/dotaoss_lua/fuzz/fuzz_targets/lua_binding.rs", "crates/dotaoss_lua/fuzz/seeds/lua_binding/seed"):
            for reach in (False, True):
                with self.subTest(path=path, direct=reach):
                    self.assertEqual(test_groups.plan(ROUTER, [path], direct=reach), (set(), set(), True))

    def test_a_change_the_fuzz_targets_do_not_build_on_leaves_them_alone(self):
        for path in ("DEVELOPMENT.md", "crates/dotaoss_gym/src/lib.rs", "crates/dotaoss_arena/src/main.rs"):
            self.assertFalse(test_groups.plan(ROUTER, [path])[2], path)

    def test_a_server_change_lints_the_server_and_the_crates_that_run_real_matches(self):
        self.assertEqual(
            test_groups.plan(ROUTER, [f"{SERVER}/net/conn.rs"])[1],
            {"dotaoss_server", "dotaoss_bot", "dotaoss_lua", "dotaoss_gym", "dotaoss_arena", "dotaoss_testkit", "dotaoss_scenarios"},
        )

    def test_the_test_certificate_runs_every_group_that_reads_it(self):
        self.assertTrue({"server_net", "server_launch", "server_transport"} <= groups_of("crates/dotaoss_server/tests/tls/cert.pem"))

    def test_waves_and_camps_run_the_practice_map(self):
        self.assertIn("server_practice", groups_of(f"{SIM}/game/systems/wave.rs"))
        self.assertIn("server_practice", groups_of(f"{SIM}/game/systems/jungle.rs"))
        self.assertNotIn("server_practice", groups_of(f"{SIM}/game/systems/walk.rs"))

    def test_globs_match_within_a_directory_with_one_star_and_across_with_two(self):
        self.assertTrue(test_groups.glob_regex("tools/*.sh").match("tools/kani.sh"))
        self.assertFalse(test_groups.glob_regex("tools/*.sh").match("tools/import_items/x.sh"))
        self.assertTrue(test_groups.glob_regex("**.md").match("crates/dotaoss_core/README.md"))


def direct(*paths):
    return test_groups.plan(ROUTER, list(paths), direct=True)


class DirectRouting(unittest.TestCase):
    """`--direct`: the changed crates and the groups that test them, and nothing that builds on them."""

    def test_a_change_selects_its_own_crate_and_the_groups_that_test_it(self):
        for path, groups, crate in (
            ("crates/dotaoss_core/src/lib.rs", {"core"}, "dotaoss_core"),
            ("crates/dotaoss_core/src/data/items.rs", {"core"}, "dotaoss_core"),
            ("crates/dotaoss_proto/src/lib.rs", {"proto"}, "dotaoss_proto"),
            ("crates/dotaoss_wire/src/frame.rs", {"wire"}, "dotaoss_wire"),
            ("crates/dotaoss_lua/src/lib.rs", {"lua"}, "dotaoss_lua"),
            ("crates/dotaoss_client_sdk/src/lib.rs", {"client"}, "dotaoss_client_sdk"),
            (f"{SIM}/game/systems/walk.rs", {"game_movement"}, "dotaoss_sim"),
            (f"{SIM}/chat.rs", {"game_match", "game_sim"}, "dotaoss_sim"),
            (f"{SERVER}/net/conn.rs", {"server_net", "server_launch", "server_transport", "server_matches", "server_practice"}, "dotaoss_server"),
        ):
            with self.subTest(path=path):
                self.assertEqual(direct(path), (groups, {crate}, False))

    def test_a_change_of_the_whole_world_runs_every_group_of_the_world_and_none_of_the_server(self):
        groups, crates, _ = direct(f"{SIM}/game/world.rs")
        self.assertEqual(groups, {"game_sim", "server_profile"})
        self.assertEqual(crates, {"dotaoss_sim"})
        world_groups, world_crates, _ = direct(f"{WORLD}/lib.rs")
        self.assertEqual(world_groups, {g.name for g in GROUPS if any(s.build.crate == "dotaoss_world" for s in g.selectors)})
        self.assertEqual(world_crates, {"dotaoss_world"})

    def test_a_file_that_a_group_of_another_crate_names_runs_that_group(self):
        self.assertEqual(direct("crates/dotaoss_server/examples/local_match.rs"), ({"game_match"}, {"dotaoss_server"}, False))

    def test_a_bench_runs_the_group_whose_command_runs_it(self):
        self.assertEqual(direct("crates/dotaoss_lua/benches/lua_host/main.rs"), ({"lua", "game_determinism"}, {"dotaoss_lua"}, False))
        self.assertIn("game_determinism", direct("crates/dotaoss_world/benches/dummy/main.rs")[0])

    def test_the_pack_that_a_bench_fetches_runs_the_tests_of_the_fetcher(self):
        self.assertEqual(direct("crates/dotaoss_lua/benches/sohai_vs_sohai/packs.json"), ({"lua", "game_determinism", "tooling"}, {"dotaoss_lua"}, False))

    def test_a_file_outside_the_crates_runs_the_groups_its_route_names(self):
        self.assertEqual(direct("tools/workshop_determinism_pin.json"), ({"lua", "tooling"}, set(), False))
        self.assertEqual(direct("tools/import_common/lib.rs"), ({"import_items", "import_map"}, set(), False))

    def test_a_crate_without_tests_of_its_own_runs_the_groups_of_what_builds_on_it(self):
        untested = test_groups.Router(CRATES, [group for group in GROUPS if group.name != "core"], ROUTES)
        groups, crates, _ = test_groups.plan(untested, ["crates/dotaoss_core/src/lib.rs"], direct=True)
        self.assertLessEqual({"game_world", "server_net", "lua"}, groups)
        self.assertEqual(crates, {"dotaoss_core"})

    def test_several_changes_select_each_crate_and_no_other(self):
        self.assertEqual(direct("crates/dotaoss_core/src/lib.rs", "crates/dotaoss_lua/src/lib.rs", "README.md"),
                         ({"core", "lua"}, {"dotaoss_core", "dotaoss_lua"}, False))

    def test_only_a_fuzz_manifest_or_target_selects_the_fuzz_targets(self):
        for path in ("fuzz/Cargo.toml", "fuzz/fuzz_targets/server_orders.rs", "crates/dotaoss_lua/fuzz/fuzz_targets/lua_binding.rs"):
            with self.subTest(path=path):
                self.assertTrue(direct(path)[2])
        for path in ("crates/dotaoss_lua/src/lib.rs", "crates/dotaoss_core/src/lib.rs", "Cargo.toml", "tools/fuzz_smoke.py"):
            with self.subTest(path=path):
                self.assertFalse(direct(path)[2])
                self.assertTrue(test_groups.plan(ROUTER, [path])[2], "what builds on a change is fuzzed with the consumers")

    def test_what_every_build_comes_from_and_a_file_nothing_names_select_everything(self):
        for path in ("Cargo.toml", "Cargo.lock", ".cargo/config.toml", "rust-toolchain.toml", "clippy.toml", "somewhere/new.txt", "tools/gate_steps.py",
                     "tools/test_groups.py", "crates/dotaoss_dev_features/Cargo.toml", f"{SERVER}/a_module_nothing_names.rs"):
            with self.subTest(path=path):
                self.assertEqual(test_groups.forces_everything(ROUTER, ["crates/dotaoss_core/src/lib.rs", path]), path)
                self.assertEqual(direct("crates/dotaoss_core/src/lib.rs", path)[:2], (set(ROUTER.names), ROUTER.linted()))

    def test_every_file_keeps_a_group_and_never_gains_one(self):
        for path in test_groups.files():
            routed = ROUTER.route(path)[0]
            chosen = ROUTER.direct(path, routed)
            self.assertLessEqual(chosen, routed, path)
            self.assertEqual(bool(chosen), bool(routed), path)

    def test_no_crate_but_the_scenarios_shares_a_group_with_what_it_builds_on(self):
        """A group with tests of a crate and of one below it makes a change of the lower one build the upper one. The
        scenarios are the tests of the world, and the derives are tested by what they derive."""
        shared = {}
        for group in GROUPS:
            crates = {selector.build.crate for selector in group.selectors if selector.build.crate in CRATES}
            for lower in crates:
                shared.setdefault(lower, set()).update((ROUTER.above(lower) - {lower}) & crates)
        self.assertEqual({crate: above for crate, above in shared.items() if above}, {
            "dotaoss_sim": {"dotaoss_world"},
            "dotaoss_world": {"dotaoss_scenarios"},
            "dotaoss_testkit": {"dotaoss_scenarios"},
            "dotaoss_derive": {"dotaoss_world"},
        })


class DirectCheck(unittest.TestCase):
    """`check --direct` lists the tests of the changed crates alone; `check` those of every crate on top of them, too."""

    def scope(self, *paths, **reach):
        with patch.object(test_groups, "check_routing", return_value=[]), patch.object(test_groups, "check_tests", return_value=[]) as check_tests:
            self.assertEqual(test_groups.check(CRATES, GROUPS, ROUTER, None if paths == (None,) else list(paths), **reach), [])
        return check_tests.call_args.args[3]

    def test_a_change_lists_its_own_crate(self):
        self.assertEqual(self.scope("crates/dotaoss_core/src/lib.rs", direct=True), {"dotaoss_core"})
        self.assertEqual(self.scope("crates/dotaoss_core/src/lib.rs"), ROUTER.above("dotaoss_core"))

    def test_everything_is_listed_whatever_the_reach_when_a_file_forces_it(self):
        for paths in ((None,), ("Cargo.toml",), ("crates/dotaoss_core/src/lib.rs", "somewhere/new.txt")):
            for reach in ({"direct": True}, {}):
                with self.subTest(paths=paths, reach=reach):
                    self.assertEqual(self.scope(*paths, **reach), set(CRATES))

    def test_a_file_that_forces_everything_lists_every_build_that_a_check_of_everything_does(self):
        """Its pass is stamped as one: also the builds that no group runs and that the change does not name."""
        def listed(paths, **reach):
            with patch.object(test_groups, "check_routing", return_value=[]), patch.object(test_groups, "list_builds", return_value={}) as list_builds:
                test_groups.check(CRATES, GROUPS, ROUTER, paths, **reach)
            return {build for call in list_builds.call_args_list for build in call.args[1]}

        everything = listed(None)
        used = {selector.build for group in GROUPS for selector in group.selectors}
        self.assertLessEqual({("dotaoss_server", "phase-profile"), ("dotaoss_world", "unstable")},
                             {(build.crate, feature) for build in everything - used for feature in build.features})
        for paths in (["Cargo.toml"], ["crates/dotaoss_core/src/lib.rs", "tools/gate_steps.py"], ["somewhere/new.txt"]):
            for reach in ({"direct": True}, {}):
                with self.subTest(paths=paths, reach=reach):
                    self.assertEqual(test_groups.plan_report(ROUTER, "a" * 40, paths, **reach)[-1], "scope full")
                    self.assertEqual(listed(paths, **reach), everything)

    def test_a_file_that_runs_no_group_lists_no_crate(self):
        for path in ("crates/dotaoss_lua/fuzz/seeds/lua_binding/seed", "crates/dotaoss_lua/README.md", "fuzz/Cargo.toml"):
            for reach in ({"direct": True}, {}):
                with self.subTest(path=path, reach=reach):
                    self.assertEqual(self.scope(path, **reach), set())

    def test_only_the_builds_of_the_changed_crate_are_made(self):
        builds = test_groups.builds_to_list(CRATES, GROUPS, ROUTER, {"dotaoss_core"}, ["crates/dotaoss_core/src/lib.rs"], direct=True)
        self.assertEqual({build.crate for build in builds if build.profile != test_groups.UNITTEST}, {"dotaoss_core"})


class PlanCommand(unittest.TestCase):
    """What `plan` prints, line by line."""

    def lines(self, *arguments, paths=("crates/dotaoss_lua/src/lib.rs",)):
        out = io.StringIO()
        with (patch.object(sys, "argv", ["test_groups.py", "plan", *arguments]), patch.object(test_groups, "changed", return_value=("a" * 40, list(paths))),
              redirect_stdout(out)):
            self.assertEqual(test_groups.main(), 0)
        return out.getvalue().splitlines()

    def test_direct_names_the_changed_crate_alone(self):
        lines = self.lines("--direct")
        self.assertEqual(lines[:-1], ["reach direct", "groups lua", "crates dotaoss_lua", "fuzz 0"])
        self.assertRegex(lines[-1], r"^scope direct-[0-9a-f]{16}$")

    def test_consumers_is_the_default_and_adds_all_that_builds_on_the_change(self):
        lines = self.lines("--consumers")
        self.assertEqual(lines, self.lines())
        self.assertEqual(lines[:-1], ["reach consumers", "groups lua arena import_items game_determinism", "crates dotaoss_arena dotaoss_lua", "fuzz 1"])
        self.assertRegex(lines[-1], r"^scope consumers-[0-9a-f]{16}$")

    def test_a_file_that_forces_everything_is_named(self):
        for reach in ("--direct", "--consumers"):
            with self.subTest(reach=reach):
                lines = self.lines(reach, paths=("Cargo.toml", "crates/dotaoss_lua/src/lib.rs"))
                self.assertEqual((lines[0], lines[1], lines[-1]), ("reach everything Cargo.toml", " ".join(["groups", *ROUTER.names]), "scope full"))
        self.assertEqual(self.lines("--all")[0], "reach everything")

    def test_one_reach_is_asked_for_at_a_time(self):
        for action in ("plan", "check"):
            for pair in (("--direct", "--consumers"), ("--direct", "--all")):
                with self.subTest(action=action, pair=pair), patch.object(sys, "argv", ["test_groups.py", action, *pair]), redirect_stderr(io.StringIO()) as told:
                    with self.assertRaises(SystemExit):
                        test_groups.main()
                    self.assertIn("not allowed with argument", told.getvalue())


class Selection(unittest.TestCase):
    def test_a_filter_selects_like_libtest_by_substring(self):
        selector = test_groups.Selector(None, "lib", ("game::tests::cast::",), (), (), ())
        self.assertTrue(test_groups.selects(selector, "lib", "game::tests::cast::a_cast_turns_first"))
        self.assertFalse(test_groups.selects(selector, "lib", "game::systems::tests::cast::a_cast_turns_first"))
        self.assertFalse(test_groups.selects(selector, "test:solo", "game::tests::cast::a_cast_turns_first"))

    def test_a_test_is_written_in_the_file_its_module_path_leads_to(self):
        listed = test_groups.Listed({}, {"lib": test_groups.ROOT / WORLD / "lib.rs"})
        written = lambda name: str(test_groups.test_file(listed, "lib", name).relative_to(test_groups.ROOT))  # noqa: E731
        self.assertEqual(written("game::tests::runes::a_rune_spawns"), f"{WORLD}/game/tests/runes.rs")
        self.assertEqual(
            written("game::tests::base_blockers::channels::x"),
            f"{WORLD}/game/tests/base_blockers/channels.rs",
        )
        sim_listed = test_groups.Listed({}, {"lib": test_groups.ROOT / SIM / "lib.rs"})
        sim_written = lambda name: str(test_groups.test_file(sim_listed, "lib", name).relative_to(test_groups.ROOT))  # noqa: E731
        self.assertEqual(sim_written("game::world::fingerprint::every_part_moves_it"), f"{SIM}/game/world.rs")

    def test_test_file_follows_path_attributes_for_flat_and_nested_modules(self):
        files = {
            "t/_targets/heroes_a_d.rs": (
                '#[path = "../heroes/abaddon.rs"]\nmod abaddon;\n'
                '#[path = "../heroes/batrider/mod.rs"]\nmod batrider;\n'
            ),
            "t/heroes/abaddon.rs": "#[test]\nfn shield() {}\n",
            "t/heroes/batrider/mod.rs": "mod firefly;\n#[test]\nfn resin() {}\n",
            "t/heroes/batrider/firefly.rs": "#[test]\nfn trail() {}\nmod inner {\n    #[test]\n    fn nested() {}\n}\n",
        }
        mod_paths = test_groups.target_module_paths("t/_targets/heroes_a_d.rs", set(files), files.__getitem__)
        listed = test_groups.Listed(
            {},
            {"test:heroes_a_d": test_groups.ROOT / "t/_targets/heroes_a_d.rs"},
            module_paths={("test:heroes_a_d", mp): test_groups.ROOT / rel for mp, rel in mod_paths.items()},
        )
        written = lambda name: str(test_groups.test_file(listed, "test:heroes_a_d", name).relative_to(test_groups.ROOT))  # noqa: E731
        self.assertEqual(written("abaddon::shield"), "t/heroes/abaddon.rs")
        self.assertEqual(written("batrider::resin"), "t/heroes/batrider/mod.rs")
        self.assertEqual(written("batrider::firefly::trail"), "t/heroes/batrider/firefly.rs")
        self.assertEqual(written("batrider::firefly::inner::nested"), "t/heroes/batrider/firefly.rs")

    def test_the_scope_of_a_stamp_follows_the_base_and_the_selection(self):
        one = test_groups.scope_of("a" * 40, ["core"], ["dotaoss_core"], True)
        self.assertNotEqual(one, test_groups.scope_of("b" * 40, ["core"], ["dotaoss_core"], True))
        self.assertNotEqual(one, test_groups.scope_of("a" * 40, ["core", "proto"], ["dotaoss_core"], True))
        self.assertEqual(test_groups.scope_of(None, ["core"], [], False), "full")

    def test_a_stamp_of_the_changed_crates_is_none_of_their_consumers(self):
        """Also where both select the same: `check` looks at more crates for the consumers."""
        selection = ("a" * 40, ["core"], ["dotaoss_core"], False)
        self.assertRegex(test_groups.scope_of(*selection, reach="direct"), r"^direct-[0-9a-f]{16}$")
        self.assertRegex(test_groups.scope_of(*selection, reach="consumers"), r"^consumers-[0-9a-f]{16}$")

    def test_a_change_that_selects_everything_is_stamped_as_full(self):
        self.assertEqual(test_groups.plan_report(ROUTER, "a" * 40, ["tools/kani.sh"])[-1], "scope full")
        self.assertTrue(test_groups.plan_report(ROUTER, "a" * 40, [f"{SERVER}/net/conn.rs"])[-1].startswith("scope consumers-"))


class Partition(unittest.TestCase):
    """check's verdicts on the tests a build holds (the listing libtest would give, made up here)."""

    BUILD = next(s.build for g in GROUPS if g.name == "game_movement" for s in g.selectors)

    def assess(self, groups, *names):
        listed = test_groups.Listed({"lib": list(names)}, {"lib": test_groups.ROOT / WORLD / "lib.rs"})
        return test_groups.assess(groups, ROUTER, {self.BUILD: listed})

    def group(self, name, *filters):
        return test_groups.Group(name, [], [], [test_groups.Selector(self.BUILD, "lib", filters, (), (), ())], [])

    def test_this_repositorys_movement_test_is_in_its_group(self):
        self.assertEqual(self.assess([self.group("game_movement", "game::tests::movement::")], "game::tests::movement::a_walk"), [])

    def test_a_test_in_two_groups_fails(self):
        groups = [self.group("game_movement", "game::tests::movement::"), self.group("game_combat", "::movement::")]
        problems = self.assess(groups, "game::tests::movement::a_walk")
        self.assertIn("dotaoss_world lib game::tests::movement::a_walk: in 2 groups ['game_combat', 'game_movement'], must be in exactly one", problems)

    def test_a_test_in_no_group_fails(self):
        groups = [self.group("game_movement", "game::tests::movement::")]
        problems = self.assess(groups, "game::tests::movement::a_walk", "game::tests::new_system::a_rule")
        self.assertEqual(problems, [f"dotaoss_world lib game::tests::new_system::a_rule: in no group (no group's `paths` name its file "
                                    f"{WORLD}/game/tests/mod.rs: put the file in one group's `paths` and the test in that group's filters)"])

    def test_a_test_in_no_group_is_told_where_it_goes(self):
        problems = self.assess([self.group("game_movement", "game::tests::movement::a_walk")], "game::tests::movement::a_walk",
                               "game::tests::movement::a_run")
        self.assertEqual(problems, [f"dotaoss_world lib game::tests::movement::a_run: in no group (its file {WORLD}/game/tests/movement.rs "
                                    "is in the `paths` of group game_movement: add 'game::tests::movement::' to that group's filters "
                                    "for dotaoss_world lib)"])

    def test_a_test_whose_file_does_not_run_its_group_fails(self):
        problems = self.assess([self.group("game_lanes", "game::tests::movement::")], "game::tests::movement::a_walk")
        self.assertEqual(problems, [f"{WORLD}/game/tests/movement.rs: holds game::tests::movement::a_walk of group game_lanes, but a change to it does not run that group"])

    def test_a_filter_that_selects_nothing_fails(self):
        groups = [self.group("game_movement", "game::tests::movement::", "game::tests::gone::")]
        self.assertEqual(self.assess(groups, "game::tests::movement::a_walk"), ["group game_movement: the filter game::tests::gone:: selects no test"])

    def test_filters_without_a_target_are_refused(self):
        entry = {"name": "loose", "tests": [{"crate": "dotaoss_server", "filters": ["net::"]}]}
        with self.assertRaisesRegex(test_groups.Failure, "filters dotaoss_server without a target"):
            test_groups.load_group(entry, CRATES)


class Placement(unittest.TestCase):
    """A test in no group is told where it goes: the group that owns its file, and the filter that takes it."""

    def setUp(self):
        groups = [test_groups.Group("menu", ["src/menu/**"], [], [], []), test_groups.Group("hud", ["src/hud.rs", "src/menu/shared.rs"], [], [], [])]
        self.router = test_groups.Router({}, groups, [])
        self.owners = {("ui", "lib", "menu::tests::old"): {"menu"}, ("ui", "lib", "hud::tests::bar"): {"hud"}}

    def test_the_owner_of_the_file_and_the_tests_module_are_named(self):
        hint = test_groups.placement(self.router, self.owners, ("ui", "lib", "menu::pages::tests::new"), "src/menu/pages.rs")
        self.assertEqual(hint, "its file src/menu/pages.rs is in the `paths` of group menu: add 'menu::pages::tests::' to that "
                               "group's filters for ui lib")

    def test_a_module_that_would_take_another_groups_test_gives_the_full_name(self):
        owners = {**self.owners, ("ui", "lib", "menu::tests::kept_by_hud"): {"hud"}}
        hint = test_groups.placement(self.router, owners, ("ui", "lib", "menu::tests::new"), "src/menu/mod.rs")
        self.assertIn("add 'menu::tests::new' to that group's filters", hint)

    def test_a_file_no_group_owns_says_so(self):
        hint = test_groups.placement(self.router, self.owners, ("ui", "lib", "glyph::tests::new"), "src/glyph.rs")
        self.assertEqual(hint, "no group's `paths` name its file src/glyph.rs: put the file in one group's `paths` and the test in "
                               "that group's filters")

    def test_a_file_two_groups_own_names_both(self):
        hint = test_groups.placement(self.router, self.owners, ("ui", "lib", "menu::shared::tests::t"), "src/menu/shared.rs")
        self.assertIn("the groups hud, menu all name its file src/menu/shared.rs", hint)

    def test_the_target_is_part_of_the_selector_named(self):
        hint = test_groups.placement(self.router, self.owners, ("ui", "test:port_lease", "leases::t"), "src/menu/x.rs")
        self.assertIn("for ui test:port_lease", hint)


class FeatureBuilds(unittest.TestCase):
    """Which builds a change lists, and the full check's proof that skipping the others is safe."""

    WORLD_CRATES = {"dotaoss_world", "dotaoss_server", "dotaoss_lua"}

    def listed(self, *paths):
        builds = test_groups.builds_to_list(CRATES, GROUPS, ROUTER, self.WORLD_CRATES, list(paths))
        return {b.features for b in builds if b.crate == "dotaoss_world"}

    def test_a_game_change_lists_only_the_plain_world_build(self):
        self.assertEqual(self.listed(f"{SIM}/game/systems/walk.rs"), {("bench", "testing")})

    def test_a_change_to_the_profiler_lists_its_feature_build(self):
        self.assertIn(("bench", "phase-profile", "testing"), self.listed(f"{WORLD}/game/tests/moved_inline/profile.rs"))

    def test_a_changed_file_that_names_the_feature_lists_its_build(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        (Path(scratch.name) / f"{WORLD}/game/tests").mkdir(parents=True)
        (Path(scratch.name) / f"{WORLD}/game/tests/movement.rs").write_text('#[cfg(feature = "phase-profile")]\n#[test]\nfn timed() {}\n')
        root = test_groups.ROOT
        test_groups.ROOT = Path(scratch.name)
        self.addCleanup(setattr, test_groups, "ROOT", root)
        self.assertIn(("bench", "phase-profile", "testing"), self.listed(f"{WORLD}/game/tests/movement.rs"))

    def test_a_file_only_a_feature_build_compiles_must_run_a_group_of_that_build(self):
        plain = test_groups.plain_build(CRATES["dotaoss_world"])
        profiled = next(s.build for g in GROUPS if g.name == "server_profile" for s in g.selectors if s.build.crate == "dotaoss_world")
        listings = {
            plain: test_groups.Listed({}, {}, sources={f"{WORLD}/lib.rs"}),
            profiled: test_groups.Listed({}, {}, sources={f"{WORLD}/lib.rs", f"{WORLD}/game/tests/moved_inline/profile.rs", f"{WORLD}/game/tests/movement.rs"}),
        }
        problems = test_groups.check_feature_files(CRATES, GROUPS, ROUTER, listings)
        self.assertEqual(problems, [f"{WORLD}/game/tests/movement.rs: only the dotaoss_world build with bench,phase-profile,testing (dev) "
                                    "compiles it, but a change to it runs no group of that build (server_profile)"])


class Proofs(unittest.TestCase):
    """The feature-build proof fails closed, and runs on a change as it does in full."""

    def test_compiled_inventory_checks_source_names_in_both_directions(self):
        build = test_groups.plain_build(CRATES["dotaoss_proto"])
        source = test_groups.Listed({"lib": ["known", "missing"]}, {})
        compiled = test_groups.Listed({"lib": ["known", "generated"], "doc": ["example"]}, {})
        problems = test_groups.compare_discovery(build, source, compiled, set())
        self.assertEqual(len(problems), 2)
        self.assertTrue(any("missing" in p and "source only" in p for p in problems))
        self.assertTrue(any("generated" in p and "compiled only" in p for p in problems))

    def test_a_typo_in_a_build_feature_is_not_silently_discarded(self):
        with self.assertRaisesRegex(test_groups.Failure, "no-such-feature"):
            test_groups.load_group({"name": "broken", "tests": [
                {"crate": "dotaoss_proto", "features": ["no-such-feature"]},
            ]}, CRATES)

    def scratch_root(self, files):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        for name, text in files.items():
            (Path(scratch.name) / name).parent.mkdir(parents=True, exist_ok=True)
            (Path(scratch.name) / name).write_text(text)
        root = test_groups.ROOT
        test_groups.ROOT = Path(scratch.name)
        self.addCleanup(setattr, test_groups, "ROOT", root)
        return Path(scratch.name)

    def test_dep_info_names_the_crates_files(self):
        root = self.scratch_root({"t.d": f"{SERVER}/../target/x: {SERVER}/lib.rs {SERVER}/net/mod.rs crates/dotaoss_core/src/lib.rs\n"})
        self.assertEqual(test_groups.dep_info(root / "t.d", CRATES["dotaoss_server"]), {f"{SERVER}/lib.rs", f"{SERVER}/net/mod.rs"})

    def test_a_missing_or_malformed_dep_info_fails_the_proof(self):
        root = self.scratch_root({"bad.d": "no sources here\n", "empty.d": ""})
        for name in ("missing.d", "bad.d", "empty.d"):
            with self.assertRaises(test_groups.Failure, msg=name):
                test_groups.dep_info(root / name, CRATES["dotaoss_server"])

    def test_an_extra_build_without_its_plain_build_fails_the_proof(self):
        profiled = next(s.build for g in GROUPS if g.name == "server_profile" for s in g.selectors)
        with self.assertRaisesRegex(test_groups.Failure, "its plain build"):
            test_groups.check_feature_files(CRATES, GROUPS, ROUTER, {profiled: test_groups.Listed({}, {}, sources=set())})

    def test_a_change_the_plain_build_does_not_compile_is_proved_on_the_other_builds(self):
        plain = test_groups.plain_build(CRATES["dotaoss_world"])
        movement = f"{WORLD}/game/tests/movement.rs"
        listed = []

        def fake_listing(crates, build):
            listed.append(build)
            sources = {f"{WORLD}/lib.rs"} | ({movement} if build != plain else set())
            return test_groups.Listed({}, {}, sources=sources)

        original = test_groups.list_build
        test_groups.list_build = fake_listing
        self.addCleanup(setattr, test_groups, "list_build", original)
        problems = test_groups.check_tests(CRATES, GROUPS, ROUTER, {"dotaoss_world"}, [movement])
        self.assertIn(("bench", "phase-profile", "testing"), {b.features for b in listed})
        self.assertTrue(any(p.startswith(f"{movement}: only the dotaoss_world build with bench,phase-profile,testing") for p in problems), problems)

    def test_a_history_of_values_that_are_no_count_is_as_none(self):
        root = self.scratch_root({"h.json": '{"text": {"seconds": "4", "cores": 1}, "less": {"seconds": -1, "cores": 1}, '
                                            '"flag": {"seconds": true, "cores": 1}, "list": [1], "fine": {"seconds": 2.5, "cores": 0.5}}'})
        self.assertEqual(test_groups.read_history(root / "h.json"), {"fine": {"seconds": 2.5, "cores": 0.5}})
        for text in ('{"a": {"seconds": NaN, "cores": 1}}', '{"a": {"seconds": 1, "cores": Infinity}}', "[1, 2", "[1, 2]"):
            (root / "broken.json").write_text(text)
            self.assertEqual(test_groups.read_history(root / "broken.json"), {}, text)

    def test_the_history_is_replaced_whole(self):
        root = self.scratch_root({})
        test_groups.write_history(root / "h.json", {"a": {"seconds": 1.0, "cores": 2.0}})
        self.assertEqual(test_groups.read_history(root / "h.json"), {"a": {"seconds": 1.0, "cores": 2.0}})
        self.assertEqual(sorted(p.name for p in root.iterdir()), ["h.json"])

    def test_a_test_gated_on_a_feature_every_build_turns_on_is_refused(self):
        self.scratch_root({
            f"{SERVER}/net/a.rs": '#[cfg(all(test, not(feature = "websocket")))]\nmod tests {}\n',
            f"{SERVER}/net/b.rs": '#[cfg(not(feature = "websocket"))]\n#[test]\nfn plain() {}\n',
            f"{SERVER}/net/c.rs": '#[cfg(not(feature = "websocket"))]\nfn production() {}\n',
            f"{SERVER}/net/d.rs": '#[cfg(not(feature = "phase-profile"))]\n#[test]\nfn most_builds_run_it() {}\n',
        })
        problems = test_groups.check_negated_features(CRATES, GROUPS, [f"{SERVER}/net/{n}.rs" for n in "abcd"])
        self.assertEqual([p.split(":")[0] for p in problems], [f"{SERVER}/net/a.rs", f"{SERVER}/net/b.rs"])


class SourceItems(unittest.TestCase):
    """What the source listing reads as a test, and what it does not."""

    def names(self, text):
        return [("::".join((*inline, name)), cfgs) for inline, name, cfgs in test_groups.items_of(test_groups.tokens_of(text)).tests]

    def expanded(self, definition, invocation):
        body = test_groups.items_of(test_groups.tokens_of(definition)).macros
        (name, bodies), = body.items()
        (_, _, _, tokens), = test_groups.items_of(test_groups.tokens_of(invocation)).invocations
        return [("::".join((*inline, test)), cfgs) for inline, test, cfgs in test_groups.items_of(test_groups.expand(bodies, tokens)).tests]

    def test_a_test_in_an_inline_module_carries_the_modules_name_and_cfg(self):
        text = '#[cfg(test)]\nmod tests {\n    #[test]\n    #[ignore = "slow"]\n    fn slow() {}\n}\n'
        self.assertEqual(self.names(text), [("tests::slow", (("test",),))])

    def test_an_ignored_test_carries_its_reason_and_a_bare_ignore_has_none(self):
        text = ('#[test]\n#[ignore = "pv3 RED: waits for its wave"]\nfn red() {}\n#[test]\n#[ignore]\nfn bare() {}\n'
                '#[test]\nfn plain() {}\nmod inner {\n    #[test]\n    #[ignore = r"raw reason"]\n    fn raw() {}\n}\n')
        found = test_groups.items_of(test_groups.tokens_of(text)).ignored
        self.assertEqual(found, [((), "red", "pv3 RED: waits for its wave"), ((), "bare", ""), (("inner",), "raw", "")])

    def test_strings_comments_and_raw_strings_hold_no_tests(self):
        text = ('const A: &str = "#[test] fn in_a_string() {}";\n/* #[test] fn in_a /* nested */ comment() {} */\n'
                'const B: &str = r#"\n#[test] fn in_a_raw_string() {}"#;\nconst C: char = \'"\';\n#[test]\nfn real() {}\n')
        self.assertEqual(self.names(text), [("real", ())])

    def test_a_test_attribute_inside_a_function_an_impl_or_a_macro_definition_is_no_test(self):
        text = ("fn outer() {\n    #[test]\n    fn inner() {}\n}\nimpl X {\n    #[test]\n    fn method() {}\n}\n"
                "macro_rules! m { () => { #[test] fn written() {} }; }\n#[test]\nfn top() {}\n")
        self.assertEqual(self.names(text), [("top", ())])

    def test_cfg_predicates_are_three_valued(self):
        def fact(key, value):
            return {"unix": True, "windows": False, "feature": value == "on"}.get(key)
        tokens = test_groups.tokens_of
        self.assertIs(test_groups.cfg_holds((tuple(tokens('all(windows, mystery)')),), fact), False)
        self.assertIs(test_groups.cfg_holds((tuple(tokens('any(unix, mystery)')),), fact), True)
        self.assertIsNone(test_groups.cfg_holds((tuple(tokens('not(mystery)')),), fact))
        self.assertIs(test_groups.cfg_holds((tuple(tokens('all(unix, not(feature = "off"))')),), fact), True)

    def test_a_macro_writes_a_test_per_name_in_every_module_its_rule_writes(self):
        definition = ("macro_rules! over_every_wire {\n    ($($test:ident),* $(,)?) => {\n        mod over_tcp { $(#[test] fn $test() {})* }\n"
                      '        #[cfg(feature = "websocket")]\n        mod over_ws { $(#[test] fn $test() {})* }\n    };\n}\n')
        found = self.expanded(definition, "over_every_wire!(first, second,);")
        self.assertEqual(found, [("over_tcp::first", ()), ("over_tcp::second", ()), ("over_ws::first", (("feature", "=", '"websocket"'),)),
                                 ("over_ws::second", (("feature", "=", '"websocket"'),))])

    def test_a_macro_matches_attributes_visibilities_types_and_expressions(self):
        definition = ("macro_rules! tables {\n    (state { $($(#[$m:meta])* $v:vis $name:ident : $ty:ty = $init:expr;)* }) => {\n"
                      "        #[cfg(test)] mod fingerprint { $(#[test] fn $name() { let _: $ty = $init; })* }\n    };\n}\n")
        invocation = ("tables! { state { #[doc = \"a\"] pub(crate) pairs: Vec<(u8, u8)> = Vec::new(); "
                      "map: HashMap<u8, Option<u8>> = HashMap::<u8, Option<u8>>::new(); } }")
        self.assertEqual(self.expanded(definition, invocation), [("fingerprint::pairs", (("test",),)), ("fingerprint::map", (("test",),))])

    def test_a_macro_no_rule_of_which_matches_is_not_expanded(self):
        definition = "macro_rules! only_idents { ($($test:ident),*) => { $(#[test] fn $test() {})* }; }\n"
        with self.assertRaisesRegex(test_groups.Unexpandable, "no rule matches"):
            self.expanded(definition, "only_idents!(1, 2);")


class SourceListing(unittest.TestCase):
    """`check --no-build`'s listing of this repository read from its source, with files added or changed in memory."""

    def listing(self, crate, overlay=None, crates=CRATES):
        overlay = overlay or {}
        read = lambda path: overlay[path] if path in overlay else test_groups.read_source(path)  # noqa: E731
        builds = sorted((b for b in test_groups.builds_to_list(crates, GROUPS, ROUTER, {crate}, None) if b.crate == crate), key=str)
        return test_groups.list_source(crates, builds, read, set(test_groups.files()) | set(overlay))

    def with_target(self, crate, name, required=()):
        target = {"kind": ["test"], "name": name, "src_path": str(test_groups.ROOT / CRATES[crate].directory / f"tests/{name}.rs"),
                  "test": True, "doctest": False, "required-features": list(required)}
        return {**CRATES, crate: dataclasses.replace(CRATES[crate], targets=[*CRATES[crate].targets, target])}

    def test_the_tests_a_wire_macro_writes_are_read(self):
        listings, _, unexpanded = self.listing("dotaoss_server")
        tests = listings[test_groups.plain_build(CRATES["dotaoss_server"])].tests
        self.assertEqual(unexpanded, [])
        self.assertIn("bad_links::over_wss::socket_smoke", tests["test:network_transport"])
        self.assertIn("bad_links::over_tcp::socket_smoke", tests["test:network_transport"])
        sim_listings, _, sim_unexpanded = self.listing("dotaoss_sim")
        sim_tests = sim_listings[test_groups.plain_build(CRATES["dotaoss_sim"])].tests
        self.assertEqual(sim_unexpanded, [])
        self.assertIn("game::world::fingerprint::every_part_of_the_world_moves_the_fingerprint", sim_tests["lib"])

    def test_a_new_test_module_is_in_no_group(self):
        lib = f"{SERVER}/lib.rs"
        overlay = {lib: test_groups.read_source(lib) + "\n#[cfg(test)]\nmod fresh_tests;\n", f"{SERVER}/fresh_tests.rs": "#[test]\nfn added() {}\n"}
        problems = test_groups.assess(GROUPS, ROUTER, self.listing("dotaoss_server", overlay)[0])
        self.assertEqual([p.split(" (")[0] for p in problems], ["dotaoss_server lib fresh_tests::added: in no group"])

    def test_a_new_test_target_is_in_no_group(self):
        overlay = {"crates/dotaoss_server/tests/fresh.rs": "#[test]\nfn added() {}\n"}
        problems = test_groups.assess(GROUPS, ROUTER, self.listing("dotaoss_server", overlay, self.with_target("dotaoss_server", "fresh"))[0])
        self.assertEqual([p.split(" (")[0] for p in problems], ["dotaoss_server test:fresh added: in no group"])

    def test_a_target_with_required_features_is_read_only_in_the_builds_that_have_them(self):
        overlay = {"crates/dotaoss_server/tests/fresh.rs": "#[test]\nfn added() {}\n"}
        listings, _, _ = self.listing("dotaoss_server", overlay, self.with_target("dotaoss_server", "fresh", ["phase-profile"]))
        holding = sorted(b.features for b, listed in listings.items() if "test:fresh" in listed.tests)
        self.assertEqual(holding, [("phase-profile", "server", "test-support", "websocket")])

    def test_a_test_gated_on_a_feature_is_read_only_in_the_builds_that_have_it(self):
        lib = "crates/dotaoss_server/src/lib.rs"
        overlay = {lib: test_groups.read_source(lib) + '\n#[cfg(all(test, feature = "phase-profile"))]\n#[test]\nfn timed() {}\n'}
        listings, _, _ = self.listing("dotaoss_server", overlay)
        self.assertEqual(sorted(b.features for b, listed in listings.items() if "timed" in listed.tests["lib"]), [("phase-profile", "server", "test-support", "websocket")])

    def test_the_files_a_feature_compiles_in_are_that_builds_alone(self):
        listings, _, _ = self.listing("dotaoss_sim")
        plain = listings[test_groups.plain_build(CRATES["dotaoss_sim"])].sources
        profiled = next(listed.sources for build, listed in listings.items() if "phase-profile" in build.features)
        self.assertEqual(sorted(profiled - plain), [f"{SIM}/profile/record.rs"])

    def test_a_test_behind_a_cfg_it_cannot_evaluate_is_counted_not_placed(self):
        lib = "crates/dotaoss_core/src/lib.rs"
        listings, unknown, _ = self.listing("dotaoss_core", {lib: test_groups.read_source(lib) + "\n#[cfg(dotaoss_custom)]\n#[test]\nfn custom() {}\n"})
        self.assertEqual(unknown, {("dotaoss_core", "lib", "custom")})
        self.assertNotIn("custom", next(iter(listings.values())).tests["lib"])

    def test_the_source_check_of_this_repository_passes_and_builds_nothing(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        log = Path(scratch.name) / "cargo.log"
        # With the caller's PATH, or a wrapper that runs the next cargo on it would come back here.
        (Path(scratch.name) / "cargo").write_text(
            f'#!/bin/sh\nprintf "%s\\n" "$*" >> "{log}"\n{{ [ "$1" = metadata ] || [ "$1" = tree ]; }} && PATH="{os.environ["PATH"]}" exec "{shutil.which("cargo")}" "$@"\n'
            'echo "cargo $1: this check must build nothing" >&2\nexit 97\n')
        (Path(scratch.name) / "cargo").chmod(0o755)
        done = subprocess.run([sys.executable, "-B", str(test_groups.ROOT / "tools/test_groups.py"), "check", "--no-build", "--all"],
                              env=os.environ | {"PATH": f"{scratch.name}{os.pathsep}{os.environ['PATH']}"}, capture_output=True, text=True)
        self.assertEqual(done.returncode, 0, done.stdout + done.stderr)
        self.assertRegex(done.stdout, r"test-groups: ok \(source level, nothing built\): \d+ tests in \d+ groups, every file routed; 0 tests ")
        self.assertEqual([c for c in log.read_text().splitlines() if not c.startswith(("metadata ", "tree "))], [])


class Running(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.scratch = Path(scratch.name)
        self.record = self.scratch / "failed"

    def pool(self, share=2):
        return test_groups.Pool(share, self.record, self.scratch / "logs")

    def run_pool(self, *runs, share=2):
        with open(self.scratch / "out", "w") as out:
            stdout, sys.stdout = sys.stdout, out
            try:
                passed = self.pool(share).run(list(runs))
            finally:
                sys.stdout = stdout
        return passed, (self.scratch / "out").read_text()

    def python(self, group, code, expected=None):
        return test_groups.Invocation(group, [sys.executable, "-c", code], self.scratch, {}, expected, {group})

    def recorded(self):
        return self.record.read_text() if self.record.exists() else ""

    def test_a_run_of_fewer_tests_than_its_groups_select_fails_and_is_recorded(self):
        result = "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 3 filtered out"
        passed, out = self.run_pool(self.python("core", f"print({result!r})", expected=2))
        self.assertFalse(passed)
        self.assertEqual(self.recorded(), "core\n")
        self.assertIn("it ran 1 tests where its groups select 2", out)

    def test_a_binary_that_cannot_start_fails_its_groups(self):
        missing = test_groups.Invocation("gone", [str(self.scratch / "no-such-binary")], self.scratch, {}, 1, {"core"})
        passed, out = self.run_pool(missing)
        self.assertFalse(passed)
        self.assertEqual(self.recorded(), "core\n")
        self.assertIn("(the runner: FileNotFoundError", out)

    def test_skipped_unittests_fail_and_record_their_group(self):
        for ordinary in (False, True):
            with self.subTest(ordinary=ordinary):
                code = (
                    "import unittest\n"
                    "class Contracts(unittest.TestCase):\n"
                    "    @unittest.skip('required dependency unavailable')\n"
                    "    def test_required(self): self.fail('never executed')\n"
                    + ("    def test_ordinary(self): pass\n" if ordinary else "")
                    + "unittest.main()\n"
                )
                passed, out = self.run_pool(self.python("tooling", code, expected=1 + ordinary))
                self.assertFalse(passed, out)
                self.assertEqual(self.recorded(), "tooling\n")
                self.assertIn("1 skipped", out)

    def test_ignored_or_measured_rust_tests_fail_instead_of_counting_as_executed(self):
        for ignored, measured in ((1, 0), (0, 1)):
            with self.subTest(ignored=ignored, measured=measured):
                summary = f"test result: ok. 0 passed; 0 failed; {ignored} ignored; {measured} measured; 0 filtered out"
                passed, out = self.run_pool(self.python("core", f"print({summary!r})", expected=1))
                self.assertFalse(passed, out)
                self.assertEqual(self.recorded(), "core\n")
                self.assertIn(f"0 failed, {ignored} ignored, {measured} measured tests", out)

    def local_conformance_run(self):
        name = "local_scripts::local_scripts_play_a_complete_match_without_script_failures"
        target_name = "test:runtime_sandbox"
        build = test_groups.Build("dotaoss_lua", test_groups.PROFILE, ("native",))
        listed = test_groups.Listed({target_name: [name, "another_contract"]}, {},
                                    executables={target_name: Path("/test-binary")})
        target = test_groups.Target(build, target_name, (), (), ())
        return test_groups.invocation(CRATES, listed, target, {"lua"}, {})

    def test_optional_local_conformance_is_reported_and_only_its_exact_name_is_excluded(self):
        output = io.StringIO()
        with patch.dict(os.environ, {"DOTAOSS_LUA_LOCAL_PACK": ""}), redirect_stdout(output):
            run = self.local_conformance_run()
        self.assertEqual(run.expected, 1)
        self.assertIn("--skip", run.command)
        self.assertNotIn("another_contract", run.command[run.command.index("--skip") + 1:])
        self.assertIn("optional local conformance not run", output.getvalue())
        self.assertIn("tools/test_lua_local.sh", output.getvalue())

    def test_configured_local_conformance_executes_and_counts_the_ignored_contract(self):
        with patch.dict(os.environ, {"DOTAOSS_LUA_LOCAL_PACK": "/local-sources"}):
            run = self.local_conformance_run()
        self.assertEqual(run.expected, 2)
        self.assertIn("--include-ignored", run.command)
        self.assertNotIn("--skip", run.command)

    def test_manual_recorders_are_exempted_by_name_without_exempting_their_file(self):
        build = Partition.BUILD
        recorders = ["game::tests::determinism::print_pins", "game::tests::determinism::print_blind_pins",
                     "game::tests::stats::creep_bounty_fixture::capture_creep_bounty_fixture"]
        contracts = ["game::tests::determinism::new_contract",
                     "game::tests::stats::upgraded_bounty_matches_the_previous_spawn_bounty_for_every_creep_and_step"]
        listed = test_groups.Listed({"lib": recorders + contracts}, {"lib": test_groups.ROOT / WORLD / "lib.rs"},
                                    executables={"lib": Path("/test-binary")})
        target = test_groups.Target(build, "lib", (), (), ())
        run = test_groups.invocation(CRATES, listed, target, {"game_determinism", "game_abilities"}, {})
        self.assertEqual(run.expected, len(contracts))
        skipped = [run.command[i + 1] for i, word in enumerate(run.command[:-1]) if word == "--skip"]
        self.assertCountEqual(skipped, recorders)

    def test_manual_recorders_skip_only_exact_full_names_in_real_libtest(self):
        source = self.scratch / "contracts.rs"
        binary = self.scratch / "contracts"
        source.write_text('''mod game { mod tests { mod determinism {
            #[test] #[ignore] fn print_pins() { panic!("manual recorder executed"); }
            #[test] #[ignore] fn print_blind_pins() { panic!("manual recorder executed"); }
            #[test] fn print_pins_preserves_the_purchase_contract() {}
            #[test] fn ordinary_contract() {}
        } } }''')
        subprocess.run(["rustc", "--edition", "2024", "--test", "-O", str(source), "-o", str(binary)],
                       capture_output=True, text=True, check=True)
        names = ["game::tests::determinism::" + name for name in (
            "print_pins", "print_blind_pins", "print_pins_preserves_the_purchase_contract", "ordinary_contract")]
        listed = test_groups.Listed({"lib": names}, {"lib": source}, executables={"lib": binary})
        target = test_groups.Target(Partition.BUILD, "lib", ("game::tests::determinism::",), (), ())
        run = test_groups.invocation(CRATES, listed, target, {"game_determinism"}, {})
        passed, out = self.run_pool(run)
        self.assertTrue(passed, out)
        self.assertIn("2 passed; 0 failed; 0 ignored", out)

    def test_output_that_is_not_utf8_is_told_and_counted(self):
        code = "import sys; sys.stdout.buffer.write(b'\\xff\\ntest result: ok. 1 passed; 0 failed; 0 ignored; 0 measured\\n')"
        passed, out = self.run_pool(self.python("core", code, expected=1))
        self.assertTrue(passed, out)

    def test_runs_at_once_meet_at_a_barrier(self):
        # each run marks its arrival and waits for the others: only runs in flight together can all pass
        wait = (
            "import pathlib, sys, time\n"
            "here = pathlib.Path(sys.argv[1]); (here / sys.argv[2]).touch()\n"
            "deadline = time.monotonic() + 600\n"
            "while len(list(here.glob('arrived-*'))) < 3:\n"
            "    if time.monotonic() > deadline: sys.exit('the others never came')\n"
            "    time.sleep(0.05)\n"
        )
        runs = [test_groups.Invocation(f"g{n}", [sys.executable, "-c", wait, str(self.scratch), f"arrived-{n}"], self.scratch, {}, None, {f"g{n}"})
                for n in range(3)]
        passed, out = self.run_pool(*runs, share=3)
        self.assertTrue(passed, out)

    def test_the_first_failure_stops_the_runs_in_flight_and_the_rest(self):
        finished = self.scratch / "finished"
        slow = f"import time; time.sleep(600); open({str(finished)!r}, 'w')"
        passed, _ = self.run_pool(self.python("slow", slow), self.python("broken", "raise SystemExit(3)"), self.python("never", slow))
        self.assertFalse(passed)
        self.assertEqual(self.recorded(), "broken\n")
        self.assertFalse(finished.exists())

    def test_the_first_failure_is_told_last(self):
        passed, out = self.run_pool(self.python("fine", "pass"), self.python("broken", "raise SystemExit(3)"), share=1)
        self.assertFalse(passed)
        self.assertTrue(out.rstrip().splitlines()[-1].startswith("test-groups: FAILED after"), out)
        self.assertIn("groups broken", out.rstrip().splitlines()[-1])

    def test_only_the_first_failure_is_recorded(self):
        pool = self.pool()
        with open(self.scratch / "out", "w") as out:
            stdout, sys.stdout = sys.stdout, out
            try:
                with pool.lock:
                    pool.fail("first", {"core"})
                    pool.fail("second", {"server_net"})
            finally:
                sys.stdout = stdout
        self.assertEqual((pool.failure, self.recorded()), ("first", "core\n"))

    def test_each_binary_takes_the_threads_that_heavy_grants_when_it_starts(self):
        home = self.scratch / "heavy"
        home.mkdir()
        granted = home / "granted"
        (home / "heavy.py").write_text(f"import sys\nassert sys.argv[1:] == ['threads']\nprint(open({str(granted)!r}).read())\n")
        shown = self.scratch / "shown"
        for told, threads in (("3", "3"), ("20", "9"), ("0", "7"), ("the governor is away", "7")):
            with self.subTest(granted=told), patch.dict(os.environ, {"HEAVY_HOME": str(home), "HEAVY_ACTIVE": "1"}):
                granted.write_text(told)
                run = self.python("binary", f"import os; open({str(shown)!r}, 'w').write(os.environ['RUST_TEST_THREADS'])")
                run.env = {"RUST_TEST_THREADS": "7"}
                run.most_threads = 9
                passed, out = self.run_pool(run)
                self.assertTrue(passed, out)
                self.assertEqual(shown.read_text(), threads)

    def test_what_a_caller_asks_for_stands_above_the_threads_that_heavy_grants(self):
        """`heavy.py` hands out RUST_TEST_THREADS itself when a job begins and says so in HEAVY_THREADS: only another value is
        the caller's."""
        home = self.scratch / "heavy"
        home.mkdir()
        (home / "heavy.py").write_text("print(20)\n")
        shown = self.scratch / "shown"
        code = (f"import os; open({str(shown)!r}, 'w').write(os.environ['RUST_TEST_THREADS'])\n"
                "print('test result: ok. 9 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out')")
        chosen = [next(group for group in GROUPS if group.name == "core")]
        governed = {"HEAVY_HOME": str(home), "HEAVY_ACTIVE": "1", "HEAVY_THREADS": "4", "RUST_TEST_THREADS": "4"}
        for share, environment, threads in (
            (None, governed, "9"), (None, governed | {"RUST_TEST_THREADS": "3"}, "3"), (None, governed | {"RUST_TEST_THREADS": "12"}, "9"),
            (2, governed, "2"), (1, governed | {"RUST_TEST_THREADS": "3"}, "1"), (None, {"RUST_TEST_THREADS": "1"}, "1"),
        ):
            with (
                self.subTest(share=share, environment=environment), patch.dict(os.environ, environment),
                patch.object(test_groups, "invocations", return_value=[self.python("core", code, expected=9)]), redirect_stdout(io.StringIO()) as out,
            ):
                for name in governed.keys() - environment.keys():
                    os.environ.pop(name, None)
                passed = test_groups.run_logged(CRATES, chosen, None, share, {"target_dir": str(self.scratch)}, self.scratch / "logs")
                self.assertTrue(passed, out.getvalue())
                self.assertEqual(shown.read_text(), threads)

    def test_without_heavy_the_planned_threads_stand(self):
        for environment in ({"HEAVY_ACTIVE": "1", "HEAVY_HOME": str(self.scratch)}, {"HEAVY_ACTIVE": "0"}, {}):
            with self.subTest(environment=environment), patch.dict(os.environ, environment):
                for name in {"HEAVY_ACTIVE", "HEAVY_HOME"} - environment.keys():
                    os.environ.pop(name, None)
                self.assertIsNone(test_groups.heavy_share())

    def test_a_run_that_would_start_after_a_failure_does_not_start(self):
        started = self.scratch / "started"
        pool = self.pool()
        pool.failure = "an earlier failure"
        pool.used = 1
        pool.active = 1
        with redirect_stdout(io.StringIO()):
            pool.execute(self.python("late", f"open({str(started)!r}, 'w')"), self.scratch / "late.log")
        self.assertFalse(started.exists())
        self.assertEqual((pool.used, pool.active), (0, 0))

    def test_sigterm_stops_every_binary_and_what_it_started(self):
        child = self.scratch / "child"
        os.mkfifo(child)
        code = (
            "import subprocess, sys, time\n"
            "server = subprocess.Popen(['sleep', '600'])\n"
            f"open({str(child)!r}, 'w').write(str(server.pid))\n"
            "time.sleep(600)\n"
        )
        started = []

        def terminate_once_started():
            started.append(os.pidfd_open(int(child.read_text())))
            os.kill(os.getpid(), signal.SIGTERM)

        threading.Thread(target=terminate_once_started, daemon=True).start()
        with self.assertRaises(SystemExit) as stopped:
            self.run_pool(self.python("server", code))
        self.assertEqual(stopped.exception.code, 128 + signal.SIGTERM)
        self.assertEqual(self.recorded(), "")
        self.addCleanup(os.close, started[0])
        exited, _, _ = select.select(started, [], [], 600)  # a hang guard: the kill is sent before run returns
        self.assertEqual(exited, started, "the server a binary started outlived the run")

    def test_a_signal_stops_a_run_that_keeps_going_after_a_failure_as_well(self):
        """It stops what runs and starts nothing that waits, whether a process has failed by then or not."""
        for number in (signal.SIGTERM, signal.SIGINT):
            for fails in (False, True):
                with self.subTest(number=number.name, fails=fails):
                    told, late = self.scratch / f"told-{number}-{fails}", self.scratch / f"late-{number}-{fails}"
                    os.mkfifo(told)
                    waiting = self.python("waiting", f"import os, signal\nopen({str(told)!r}, 'w').write(str(os.getpid()))\nsignal.pause()")
                    queued = [dataclasses.replace(self.python(f"queued-{each}", f"open({str(late)!r}, 'w')"), cost=2) for each in range(3)]
                    first = [self.python("failing", "raise SystemExit(1)")] if fails else []
                    started = []

                    def interrupt_once_started():
                        started.append(os.pidfd_open(int(told.read_text())))
                        os.kill(os.getpid(), number)

                    threading.Thread(target=interrupt_once_started, daemon=True).start()
                    pool = test_groups.Pool(2, None, self.scratch / "logs", keep_going=True)
                    with redirect_stdout(io.StringIO()) as out, self.assertRaises((SystemExit, KeyboardInterrupt)):
                        pool.run([*first, dataclasses.replace(waiting, cost=2), *queued])
                    self.addCleanup(os.close, started[0])
                    self.assertEqual(select.select(started, [], [], 0)[0], started, "a process outlived the run")
                    self.assertFalse(late.exists(), "what waited was started")
                    self.assertIn(f"test-groups: interrupted by {number.name}", out.getvalue())
                    self.assertNotIn("[waiting]", out.getvalue().split("interrupted by")[1], "what was stopped is told as a failure")

    def test_a_signal_waits_for_no_lock(self):
        """It comes in the middle of whatever the main thread does, which may hold one, or print what another waits to print."""
        pool = self.pool()
        with pool.lock, pool.room, redirect_stdout(io.StringIO()) as out:
            pool.interrupt(signal.SIGTERM, None)
        self.assertEqual((pool.is_over(), out.getvalue()), (True, ""))


RED = '#[ignore = "pv3 RED: un-ignored by its fix wave"]'


class PendingContracts(unittest.TestCase):
    """A test ignored with a `pv3 RED:` reason is a pending parity contract: not executed, counted, and run apart with --ignored."""

    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.scratch = Path(scratch.name)
        self.record = self.scratch / "failed"

    def run_pool(self, *runs, keep_going=False):
        with open(self.scratch / "out", "w") as out:
            stdout, sys.stdout = sys.stdout, out
            try:
                passed = test_groups.Pool(2, self.record, self.scratch / "logs", keep_going=keep_going).run(list(runs))
            finally:
                sys.stdout = stdout
        return passed, (self.scratch / "out").read_text()

    def printing(self, text, pending=(), expected=1, ignored=None, still_red=False):
        output = self.scratch / f"output-{len(list(self.scratch.glob('output-*')))}"  # the text is read from a file, so that the command the run tells holds none of it
        output.write_text(text)
        code = f"print(open({str(output)!r}).read())"
        return test_groups.Invocation("k", [sys.executable, "-c", code], self.scratch, {}, expected, {"server_matches"},
                                      target="dotaoss_server test:parity_v3_s01", pending=tuple(pending),
                                      ignored=len(pending) if ignored is None else ignored, still_red=still_red)

    def invocation(self, names, pending, args=()):
        build = test_groups.Build("dotaoss_server", test_groups.PROFILE, ())
        listed = test_groups.Listed({"test:parity_v3_s01": names}, {}, executables={"test:parity_v3_s01": Path("/test-binary")},
                                    pending={"test:parity_v3_s01": frozenset(pending)})
        target = test_groups.Target(build, "test:parity_v3_s01", (), tuple(args), ())
        return test_groups.invocation(CRATES, listed, target, {"server_matches"}, {})

    def test_pending_contracts_are_counted_apart_and_left_for_libtest_to_ignore(self):
        run = self.invocation(["red_a", "red_b", "green"], ["red_a", "red_b"])
        self.assertEqual((run.pending, run.expected, run.ignored), (("red_a", "red_b"), 1, 2))
        self.assertNotIn("--skip", run.command)
        self.assertEqual(run.target, "dotaoss_server test:parity_v3_s01")

    def test_a_run_that_takes_ignored_tests_along_skips_the_pending_contracts_by_name(self):
        for argument in ("--include-ignored", "--ignored"):
            with self.subTest(argument=argument):
                run = self.invocation(["red_a", "green"], ["red_a"], args=[argument])
                self.assertEqual((run.pending, run.expected, run.ignored), (("red_a",), 1, 0))
                self.assertEqual(run.command[run.command.index("--skip") + 1], "red_a")

    def test_a_run_that_ignores_exactly_its_pending_contracts_passes_and_reports_how_many(self):
        log = ("test red_a ... ignored, pv3 RED: un-ignored by its fix wave\ntest green ... ok\n"
               "test result: ok. 1 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out")
        passed, out = self.run_pool(self.printing(log, pending=["red_a"]))
        self.assertTrue(passed, out)
        self.assertIn("pending: 1 (dotaoss_server test:parity_v3_s01)", out)

    def test_a_run_that_has_no_pending_contract_says_nothing_of_them(self):
        passed, out = self.run_pool(self.printing("test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured"))
        self.assertTrue(passed, out)
        self.assertNotIn("pending", out)

    def test_a_test_ignored_for_another_reason_fails_the_run_and_is_named(self):
        log = ("test red_a ... ignored, pv3 RED: un-ignored by its fix wave\ntest slow ... ignored, takes minutes\n"
               "test result: ok. 1 passed; 0 failed; 2 ignored; 0 measured; 0 filtered out")
        passed, out = self.run_pool(self.printing(log, pending=["red_a"]))
        self.assertFalse(passed)
        self.assertIn("0 failed, 2 ignored, 0 measured tests; every selected contract must execute", out)
        self.assertIn("only pending parity contracts (ignored with a reason that starts 'pv3 RED:', here 1) may be ignored", out)
        self.assertIn("ignored for another reason: slow", out)

    def test_a_test_ignored_for_another_reason_fails_the_run_even_when_the_counts_agree(self):
        log = ("test bare ... ignored\ntest red_a ... ok\n"
               "test result: ok. 1 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out")
        passed, out = self.run_pool(self.printing(log, pending=["red_a"]))
        self.assertFalse(passed)
        self.assertIn("ignored for another reason: bare", out)

    def test_a_pending_contract_that_libtest_does_not_ignore_fails_the_run(self):
        log = "test green ... ok\ntest result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out"
        passed, out = self.run_pool(self.printing(log, pending=["red_a"]))
        self.assertFalse(passed)
        self.assertIn("0 tests ignored where its source writes 1 pending parity contracts", out)

    def test_a_pending_contract_that_runs_and_fails_fails_the_run(self):
        summary = "test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured"
        passed, out = self.run_pool(test_groups.Invocation("k", [sys.executable, "-c", f"print({summary!r}); raise SystemExit(101)"],
                                                           self.scratch, {}, 1, {"server_matches"}, pending=("red_a",), ignored=1))
        self.assertFalse(passed)
        self.assertIn("exit code 101", out)

    def test_the_pending_run_passes_when_every_contract_fails_and_tells_nothing_of_their_output(self):
        log = "test red_a ... FAILED\ntest red_b ... FAILED\npanicked: not fixed yet\ntest result: FAILED. 0 passed; 2 failed"
        passed, out = self.run_pool(self.printing(log, pending=["red_a", "red_b"], still_red=True), keep_going=True)
        self.assertTrue(passed, out)
        self.assertIn("still failing: 2 (dotaoss_server test:parity_v3_s01)", out)
        self.assertNotIn("not fixed yet", out)

    def test_the_pending_run_names_a_contract_that_passes_and_says_its_wave_must_un_ignore_it(self):
        log = "test red_a ... FAILED\ntest red_b ... ok\ntest result: FAILED. 1 passed; 1 failed"
        passed, out = self.run_pool(self.printing(log, pending=["red_a", "red_b"], still_red=True), keep_going=True)
        self.assertFalse(passed)
        summary = next(line for line in out.splitlines() if line.startswith("test-groups: FAILED after"))
        self.assertIn("pending parity contracts that pass, so their fix wave has to un-ignore them: red_b)", summary)
        self.assertNotIn("red_a", summary)

    def test_the_pending_run_names_a_contract_that_reported_nothing(self):
        passed, out = self.run_pool(self.printing("test red_a ... FAILED", pending=["red_a", "red_b"], still_red=True), keep_going=True)
        self.assertFalse(passed)
        self.assertIn("pending parity contracts that reported no result: red_b", out)

    def test_the_pending_run_tells_every_binary_that_has_a_passing_contract(self):
        passing = lambda name: self.printing(f"test {name} ... ok", pending=[name], still_red=True)  # noqa: E731
        passed, out = self.run_pool(passing("first"), passing("second"), keep_going=True)
        self.assertFalse(passed)
        self.assertIn("un-ignore them: first)", out)
        self.assertIn("un-ignore them: second)", out)

    def test_the_pending_run_is_the_pending_contracts_alone_with_ignored_taken_along(self):
        run = self.invocation(["red_a", "red_b", "green"], ["red_a", "red_b"])
        red = test_groups.still_red_run(run)
        self.assertEqual(red.command, ["/test-binary", "--exact", "red_a", "red_b", "--ignored"])
        self.assertEqual((red.expected, red.ignored, red.still_red), (2, 0, True))
        self.assertNotEqual(red.key, run.key)

    def test_a_group_without_pending_contracts_has_nothing_to_run_apart(self):
        run = self.invocation(["green"], [])
        self.assertEqual(run.pending, ())

    def test_pending_contracts_are_read_with_their_module_paths_and_only_by_their_reason(self):
        text = (f'#[test]\n{RED}\nfn red() {{}}\n#[test]\n#[ignore = "needs a corpus"]\nfn local() {{}}\n'
                f'#[test]\n#[ignore]\nfn bare() {{}}\nmod deep {{\n    #[test]\n    {RED}\n    fn red() {{}}\n}}\n')
        found = test_groups.pending_contracts("t/a.rs", {"t/a.rs"}, {"t/a.rs": text}.__getitem__)
        self.assertEqual(found, frozenset({"red", "deep::red"}))

    def test_a_reason_that_only_resembles_the_pending_one_names_no_contract(self):
        for reason in ('"pv3 REDX: no"', '"see pv3 RED: wave"', 'r"pv3 RED: raw"', '"pv3 red: lower"'):
            with self.subTest(reason=reason):
                text = f"#[test]\n#[ignore = {reason}]\nfn red() {{}}\n"
                self.assertEqual(test_groups.pending_contracts("t/a.rs", {"t/a.rs"}, {"t/a.rs": text}.__getitem__), frozenset())

    def test_a_target_whose_files_never_name_the_reason_is_not_parsed(self):
        read = {"t/a.rs": "mod missing;\n#[test]\n#[ignore]\nfn a() {}\n"}.__getitem__
        with patch.object(test_groups, "source_target", side_effect=AssertionError("parsed")):
            self.assertEqual(test_groups.pending_contracts("t/a.rs", {"t/a.rs"}, read), frozenset())

    def test_the_pending_contracts_of_every_parity_file_are_as_many_as_the_source_writes(self):
        mark = '#[ignore = "pv3 RED:'
        files = [f for f in test_groups.files() if f.endswith(".rs") and mark in test_groups.read_source(f)]
        # Waves empty parity files one by one, so no fixed floor: the runner must find exactly the
        # files git finds with the mark.
        listed = subprocess.run(["git", "grep", "-l", "-F", mark, "--", "*.rs"], capture_output=True, text=True,
                                cwd=test_groups.ROOT).stdout.split()
        self.assertEqual(sorted(files), sorted(listed))
        for file in files:
            with self.subTest(file=file):
                found = test_groups.pending_contracts(file, {file})
                self.assertEqual(len(found), test_groups.read_source(file).count(mark))

    def test_the_dem_corpus_contract_is_optional_local_conformance_named_by_its_variable(self):
        name = "dem_conversion_caps_buffered_pregame_snapshots_in_playback"
        target = "test:parity_v3_s03"
        requirement = test_groups.LOCAL_CONFORMANCE[("dotaoss_dem_convert", target, name)]
        self.assertEqual(requirement[0], "DOTAOSS_TEST_DEM_DIR")
        self.assertFalse(any("/" == word[:1] for word in requirement), requirement)
        output = io.StringIO()
        with patch.dict(os.environ, {"DOTAOSS_TEST_DEM_DIR": ""}), redirect_stdout(output):
            omitted, arguments = test_groups.local_conformance("dotaoss_dem_convert", target, [name])
        self.assertEqual((omitted, arguments), ([name], []))
        self.assertIn("set DOTAOSS_TEST_DEM_DIR and run tools/test_groups.py run dem_convert", output.getvalue())
        with patch.dict(os.environ, {"DOTAOSS_TEST_DEM_DIR": "/corpus"}):
            self.assertEqual(test_groups.local_conformance("dotaoss_dem_convert", target, [name]), ([], ["--include-ignored"]))

    def libtest_source(self, un_ignored=()):
        """A test binary with two red contracts and one that passes, each ignored as pending except those named `un_ignored`:
        its binary, the test names, and the pending contracts as the runner reads them from the source."""
        mark = lambda name: "" if name in un_ignored else RED  # noqa: E731
        source = self.scratch / "contracts.rs"
        source.write_text(f'''
            #[test] {mark("still_red")} fn still_red() {{ assert_eq!(1, 2, "not fixed yet"); }}
            #[test] {mark("passes_without_being_un_ignored")} fn passes_without_being_un_ignored() {{}}
            #[test] fn ordinary() {{}}
            mod nested {{ #[test] {mark("nested::deep_and_red")} fn deep_and_red() {{ panic!("not fixed yet"); }} }}
        ''')
        binary = self.scratch / "contracts"
        subprocess.run(["rustc", "--edition", "2024", "--test", str(source), "-o", str(binary)], capture_output=True, text=True, check=True)
        names = ["still_red", "passes_without_being_un_ignored", "ordinary", "nested::deep_and_red"]
        pending = test_groups.pending_contracts("contracts.rs", {"contracts.rs"}, lambda _: source.read_text())
        return binary, names, pending

    def libtest_invocation(self, names, pending, binary):
        listed = test_groups.Listed({"lib": names}, {"lib": self.scratch / "contracts.rs"}, executables={"lib": binary},
                                    pending={"lib": pending})
        target = test_groups.Target(Partition.BUILD, "lib", (), (), ())
        return test_groups.invocation(CRATES, listed, target, {"game_determinism"}, {})

    def test_real_libtest_ignores_exactly_the_pending_contracts_and_the_run_reports_them(self):
        binary, names, pending = self.libtest_source()
        self.assertEqual(pending, {"still_red", "passes_without_being_un_ignored", "nested::deep_and_red"})
        passed, out = self.run_pool(self.libtest_invocation(names, pending, binary))
        self.assertTrue(passed, out)
        self.assertIn("1 passed; 0 failed; 3 ignored", out)
        self.assertIn("pending: 3", out)

    def test_real_libtest_fails_a_run_in_which_a_red_contract_was_un_ignored(self):
        binary, names, pending = self.libtest_source(un_ignored=["still_red"])  # its wave un-ignored it, but it is still red
        self.assertEqual(pending, {"passes_without_being_un_ignored", "nested::deep_and_red"})
        passed, out = self.run_pool(self.libtest_invocation(names, pending, binary))
        self.assertFalse(passed)
        self.assertIn("exit code 101", out)
        self.assertIn("test still_red ... FAILED", out)

    def test_real_libtest_pending_run_reports_the_contract_that_passes_and_only_it(self):
        binary, names, pending = self.libtest_source()
        red = test_groups.still_red_run(self.libtest_invocation(names, pending, binary))
        passed, out = self.run_pool(red, keep_going=True)
        self.assertFalse(passed)
        self.assertIn("pending parity contracts that pass, so their fix wave has to un-ignore them: passes_without_being_un_ignored", out)
        self.assertNotIn("reported no result", out)

    def test_real_libtest_pending_run_passes_while_every_contract_is_still_red(self):
        binary, names, pending = self.libtest_source(un_ignored=["passes_without_being_un_ignored"])  # its wave did it right
        red = test_groups.still_red_run(self.libtest_invocation(names, pending, binary))
        passed, out = self.run_pool(red, keep_going=True)
        self.assertTrue(passed, out)
        self.assertIn("still failing: 2", out)


class Share(unittest.TestCase):
    def test_runs_wait_while_the_share_has_no_room_for_their_threads(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        runs = [test_groups.Invocation(f"g{n}", [sys.executable, "-c", "pass"], Path(scratch.name), {}, None, {f"g{n}"}, cost=2)
                for n in range(5)]
        pool = test_groups.Pool(4, None, Path(scratch.name) / "logs")
        stdout, sys.stdout = sys.stdout, io.StringIO()
        try:
            passed = pool.run(runs)
        finally:
            sys.stdout = stdout
        self.assertTrue(passed)
        self.assertLessEqual(pool.most, 4)

    def test_a_run_holds_the_cpus_it_used_last_time_within_its_threads(self):
        self.assertEqual(test_groups.cost_of(None, 12), 12)
        self.assertEqual(test_groups.cost_of({"seconds": 50.0, "cores": 0.2}, 12), 1)
        self.assertEqual(test_groups.cost_of({"seconds": 30.0, "cores": 9.3}, 12), 10)
        self.assertEqual(test_groups.cost_of({"seconds": 30.0, "cores": 31.0}, 12), 12)

    def test_a_run_larger_than_the_share_runs_alone(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        runs = [
            test_groups.Invocation("big", [sys.executable, "-c", "pass"], Path(scratch.name), {}, None, {"g1"}, cost=16),
            test_groups.Invocation("small", [sys.executable, "-c", "pass"], Path(scratch.name), {}, None, {"g2"}, cost=2),
        ]
        pool = test_groups.Pool(4, None, Path(scratch.name) / "logs")
        with redirect_stdout(io.StringIO()):
            passed = pool.run(runs)
        self.assertTrue(passed)
        self.assertEqual(pool.most, 16)

    def test_heavy_cpus_bounds_the_share(self):
        environment = os.environ.get("HEAVY_CPUS")
        self.addCleanup(lambda: os.environ.__setitem__("HEAVY_CPUS", environment) if environment else os.environ.pop("HEAVY_CPUS", None))
        os.environ["HEAVY_CPUS"] = "2"
        self.assertLessEqual(test_groups.cpu_share(), 2)

    def test_a_share_that_is_no_number_is_refused(self):
        result = subprocess.run([sys.executable, "-B", str(test_groups.ROOT / "tools/test_groups.py"), "run", "core"],
                                env=os.environ | {"TEST_GROUPS_CPUS": "four"}, capture_output=True, text=True)
        self.assertEqual(result.returncode, 2, result.stderr)
        self.assertIn("TEST_GROUPS_CPUS 'four': a whole number of at least one", result.stderr)


class Guards(unittest.TestCase):
    def in_scratch(self, files):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        for name, text in files.items():
            (Path(scratch.name) / name).parent.mkdir(parents=True, exist_ok=True)
            (Path(scratch.name) / name).write_text(text)
        root = test_groups.ROOT
        test_groups.ROOT = Path(scratch.name)
        self.addCleanup(setattr, test_groups, "ROOT", root)

    def test_a_test_target_with_its_own_harness_is_refused(self):
        self.in_scratch({"Cargo.toml": '[package]\nname = "x"\n[[test]]\nname = "custom"\nharness = false\n'})
        problems = test_groups.check_harnesses(CRATES, GROUPS, ["Cargo.toml"])
        self.assertEqual(problems, ["Cargo.toml: test custom has a harness of its own, which no group can list"])

    def test_a_bench_no_group_runs_is_refused(self):
        without_commands = [test_groups.Group(g.name, g.paths, g.also_paths, g.selectors, []) for g in GROUPS]
        problems = test_groups.check_harnesses(CRATES, without_commands, [])
        self.assertEqual(problems, ["dotaoss_lua: bench lua_host is run by no group's command (tools/test_groups.toml)",
                                    "dotaoss_lua: bench sohai_vs_sohai is run by no group's command (tools/test_groups.toml)",
                                    "dotaoss_world: bench creeps_only is run by no group's command (tools/test_groups.toml)",
                                    "dotaoss_world: bench dummy is run by no group's command (tools/test_groups.toml)"])

    def test_a_test_where_no_group_runs_is_refused(self):
        self.in_scratch({"fuzz/src/lib.rs": "#[cfg(test)]\nmod tests {}\n", "fuzz/test_seeds.py": "def test_seeds():\n    pass\n"})
        self.assertEqual(test_groups.check_markers(ROUTER, ["fuzz/src/lib.rs", "fuzz/test_seeds.py"]), [
            "fuzz/src/lib.rs: holds tests (#[cfg(test)]) but a change to it runs no group, so none runs them",
            "fuzz/test_seeds.py: holds tests (def test_) but a change to it runs no group, so none runs them",
        ])

    def test_this_repository_has_no_test_where_no_group_runs(self):
        self.assertEqual(test_groups.check_markers(ROUTER, test_groups.files()), [])

    def test_this_repository_has_no_unlistable_target(self):
        self.assertEqual(test_groups.check_harnesses(CRATES, GROUPS, test_groups.files()), [])


class Changes(unittest.TestCase):
    def test_a_moved_file_counts_at_both_its_paths(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        repo = Path(scratch.name)
        git = lambda *arguments: subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@example.invalid", *arguments],  # noqa: E731
                                                cwd=repo, check=True, capture_output=True)
        git("init", "-q", "-b", "work")
        (repo / "old.rs").write_text("fn moved() {}\n" * 20)
        git("add", ".")
        git("commit", "-qm", "base")
        git("mv", "old.rs", "new.rs")
        git("commit", "-qm", "move")
        root = test_groups.ROOT
        test_groups.ROOT = repo
        self.addCleanup(setattr, test_groups, "ROOT", root)
        self.assertEqual(test_groups.changed("HEAD~1")[1], ["new.rs", "old.rs"])


class TestBinaryLdPathTest(unittest.TestCase):
    def test_prepends_deps_and_rustc_lib_dirs_preserving_existing_entries(self):
        with patch.object(test_groups, "rust_lib_dirs", return_value=("/rust/target-lib", "/rust/sysroot/lib")):
            got = test_groups.test_binary_ld_path(
                Path("/build/deps/dotaoss_derive-abc"),
                "/custom/lib:/rust/target-lib:/other/lib",
            )
        self.assertEqual(
            got.split(os.pathsep),
            ["/build/deps", "/rust/target-lib", "/rust/sysroot/lib", "/custom/lib", "/other/lib"],
        )


class FastIterationTest(unittest.TestCase):
    def test_invocations_lists_each_build_once_across_env_and_arg_variants(self):
        chosen = [g for g in GROUPS if g.name in ("game_heroes_k01", "game_world")]
        calls = []

        def fake_list_build(crates, build, include_doc=True):
            calls.append((build, include_doc))
            if build.crate == "dotaoss_scenarios":
                targets = ("test:heroes_k01",)
                return test_groups.Listed(
                    tests={t: ["abaddon::sample"] for t in targets},
                    roots={t: test_groups.ROOT / "crates/dotaoss_scenarios/src/lib.rs" for t in targets},
                    executables={t: Path(f"/fake/target/deps/{t.split(':')[1]}-deadbeef") for t in targets},
                    sources=set(),
                )
            return test_groups.Listed(
                tests={
                    "lib": ["game::tests::kit_gates::sample", "game::tests::world::sample"],
                    "doc": ["crates/dotaoss_world/src/lib.rs - (line 6)"],
                    "test:steady_state_alloc": ["steady_state_step_allocates_nothing"],
                    "test:laning_alloc_budget": ["post_horn_laning_window_stays_within_alloc_budget"],
                },
                roots={
                    "lib": test_groups.ROOT / "crates/dotaoss_world/src/lib.rs",
                    "doc": test_groups.ROOT / "crates/dotaoss_world/src/lib.rs",
                    "test:steady_state_alloc": test_groups.ROOT / "crates/dotaoss_world/tests/steady_state_alloc.rs",
                    "test:laning_alloc_budget": test_groups.ROOT / "crates/dotaoss_world/tests/laning_alloc_budget.rs",
                },
                executables={
                    "lib": Path("/fake/target/deps/dotaoss_world-deadbeef"),
                    "test:steady_state_alloc": Path("/fake/target/deps/steady_state_alloc-deadbeef"),
                    "test:laning_alloc_budget": Path("/fake/target/deps/laning_alloc_budget-deadbeef"),
                },
                sources=set(),
            )

        with patch.object(test_groups, "list_build", side_effect=fake_list_build):
            runs = test_groups.invocations(CRATES, chosen, {"target_dir": "/fake/target"})
        scenarios_calls = [(b, doc) for b, doc in calls if b.crate == "dotaoss_scenarios"]
        world_calls = [(b, doc) for b, doc in calls if b.crate == "dotaoss_world"]
        derive_calls = [(b, doc) for b, doc in calls if b.crate == "dotaoss_derive"]
        self.assertEqual(len(scenarios_calls), 1, calls)
        self.assertFalse(scenarios_calls[0][1], "targeted non-doc invocations should not list doc tests")
        self.assertEqual(len(world_calls), 1, calls)
        self.assertTrue(world_calls[0][1], "explicit doc target invocations should list doc tests")
        self.assertEqual(len(derive_calls), 1, calls)
        self.assertTrue(derive_calls[0][1], "whole-crate invocations should still list doc tests")
        self.assertGreaterEqual(len(runs), 2)

    def test_every_build_of_the_groups_uses_the_shared_profiles(self):
        profiles = {selector.build.profile for group in GROUPS for selector in group.selectors}
        self.assertEqual(profiles, {"test-release", "release", "dev", test_groups.UNITTEST})
        manifest = tomllib.loads((test_groups.ROOT / "Cargo.toml").read_text())
        self.assertEqual({name for name in manifest["profile"] if name.startswith("test")}, {"test", "test-release"} & set(manifest["profile"]))

    def test_heavy_group_classification_splits_fast_unit_groups_from_slow_setup_groups(self):
        by_name = {g.name: g for g in GROUPS}
        self.assertFalse(test_groups.is_heavy_group(CRATES, by_name["core"]))
        self.assertFalse(test_groups.is_heavy_group(CRATES, by_name["game_combat"]))
        self.assertFalse(test_groups.is_heavy_group(CRATES, by_name["server_matches"]))
        self.assertFalse(test_groups.is_heavy_group(CRATES, by_name["server_transport"]))
        self.assertFalse(test_groups.is_heavy_group(CRATES, by_name["wire"]))
        with_before = dataclasses.replace(
            by_name["core"],
            selectors=[dataclasses.replace(by_name["core"].selectors[0], before=(("cargo", "build", "--release", "-p", "dotaoss_server"),))],
        )
        self.assertTrue(test_groups.is_heavy_group(CRATES, with_before))
        self.assertTrue(test_groups.is_heavy_group(CRATES, by_name["server_profile"]))
        self.assertTrue(test_groups.is_heavy_group(CRATES, by_name["game_determinism"]))
        self.assertTrue(test_groups.is_heavy_group(CRATES, by_name["import_items"]))
        self.assertTrue(test_groups.is_heavy_group(CRATES, by_name["tooling"]))
        selected = test_groups.select_run_groups(CRATES, GROUPS, ["core", "game_combat", "game_determinism", "tooling"], fast_only=True)
        self.assertEqual([g.name for g in selected], ["core", "game_combat"])
        listed = "\n".join(test_groups.format_group_list(CRATES, GROUPS))
        self.assertIn("game_combat", listed)
        self.assertIn("[heavy]", listed)

    def test_run_affected_fast_only_selects_the_fast_planned_groups(self):
        args = ["test_groups.py", "run", "--affected", "--base", "baseline", "--fast-only"]
        moved = [f"{SIM}/game/systems/walk.rs"]
        with (
            patch.object(sys, "argv", args),
            patch.dict(os.environ, clear=True),
            patch.object(test_groups, "changed", return_value=("baseline", moved)) as changed,
            patch.object(test_groups, "run", return_value=True) as run,
        ):
            self.assertEqual(test_groups.main(), 0)

        changed.assert_called_once_with("baseline")
        chosen = run.call_args.args[1]
        self.assertEqual({group.name for group in chosen}, {"game_world", "game_movement", "server_matches"})
        profiles = {selector.build.profile for group in chosen for selector in group.selectors}
        self.assertEqual(profiles, {"test-release"})


class BatchingAndDagTest(unittest.TestCase):
    def test_batch_builds_combines_all_plain_workspace_builds_and_splits_feature_variants(self):
        all_builds = sorted(
            (b for b in test_groups.builds_to_list(CRATES, GROUPS, ROUTER, set(CRATES), None) if b.profile != test_groups.UNITTEST),
            key=str,
        )
        batches = test_groups.batch_builds(CRATES, all_builds)
        self.assertEqual(sum(len(b) for b in batches), len(all_builds))
        self.assertLessEqual(len(batches), 7, batches)
        plain_tr = [b for b in all_builds if b.profile == test_groups.PROFILE and CRATES[b.crate].manifest is None and b == test_groups.plain_build(CRATES[b.crate])]
        self.assertIn(sorted(plain_tr, key=lambda b: (b.crate, b.features)), [sorted(x, key=lambda b: (b.crate, b.features)) for x in batches])
        self.assertIn([test_groups.Build("dotaoss_lua", test_groups.PROFILE, ("aot", "native"))], batches)
        dev_batches = [sorted(b.crate for b in batch) for batch in batches if batch[0].profile == "dev"]
        self.assertIn(["dotaoss_server", "dotaoss_sim", "dotaoss_world"], dev_batches)

    def test_batch_builds_splits_conflicting_feature_resolution(self):
        plain_world = test_groups.plain_build(CRATES["dotaoss_world"])
        profiled_server = test_groups.Build("dotaoss_server", test_groups.PROFILE, ("phase-profile", "server", "test-support", "websocket"))
        batches = test_groups.batch_builds(CRATES, [plain_world, profiled_server])
        self.assertEqual(len(batches), 2, f"phase-profile server enables dotaoss_world/phase-profile and must not batch with plain world: {batches}")

    def test_assign_doc_tests_maps_batched_rustdoc_output_to_owning_crates(self):
        proto = test_groups.plain_build(CRATES["dotaoss_proto"])
        client = test_groups.plain_build(CRATES["dotaoss_client_sdk"])
        core = test_groups.plain_build(CRATES["dotaoss_core"])
        stdout = (
            "   Doc-tests dotaoss_client_sdk\n"
            "crates/dotaoss_client_sdk/src/lib.rs - (line 7): test\n"
            "   Doc-tests dotaoss_core\n"
            "   Doc-tests dotaoss_proto\n"
            "crates/dotaoss_proto/src/codec.rs - codec::FrameReader (line 102): test\n"
        )
        assigned = test_groups.assign_doc_tests(CRATES, [proto, client, core], stdout)
        self.assertEqual(assigned[client], ["crates/dotaoss_client_sdk/src/lib.rs - (line 7)"])
        self.assertEqual(assigned[core], [])
        self.assertEqual(assigned[proto], ["crates/dotaoss_proto/src/codec.rs - codec::FrameReader (line 102)"])

    def test_only_pending_skips_crates_without_pending_reason_marker(self):
        chosen = [g for g in GROUPS if g.name in ("proto", "core", "tooling")]
        with patch.object(test_groups, "list_build", side_effect=AssertionError("should not build crates without pv3 RED:")):
            runs = test_groups.invocations(CRATES, chosen, {"target_dir": "/fake"}, only_pending=True)
        self.assertEqual(runs, [])

    def test_only_pending_preserves_run_batching_and_skips_non_pending_batches(self):
        chosen = [g for g in GROUPS if g.name in ("game_heroes_k01", "server_profile", "import_items")]
        seen_batches: list[tuple[list[str], set[str]]] = []

        def fake_list_batch(crates, batch, include_doc_builds, inspect_builds=None):
            seen_batches.append(([b.crate for b in batch], {b.crate for b in (inspect_builds or set())}))
            return {
                b: test_groups.Listed(
                    {"test:heroes_k01": ["a::t"]} if b.crate == "dotaoss_scenarios" else {},
                    {"test:heroes_k01": test_groups.ROOT / "crates/dotaoss_scenarios/tests/_targets/heroes_k01.rs"} if b.crate == "dotaoss_scenarios" else {},
                    executables={"test:heroes_k01": Path("/fake/heroes_k01")} if b.crate == "dotaoss_scenarios" else {},
                    pending={"test:heroes_k01": frozenset({"a::t"})} if b.crate == "dotaoss_scenarios" else {},
                )
                for b in batch
            }

        # The tree itself may hold no pending contract at all: the scenarios are said to hold one here.
        with (
            patch.object(test_groups, "crate_has_pending_marker", side_effect=lambda crate: crate.name == "dotaoss_scenarios"),
            patch.object(test_groups, "list_batch", side_effect=fake_list_batch),
        ):
            runs = test_groups.invocations(CRATES, chosen, {"target_dir": "/fake"}, only_pending=True)
        self.assertEqual(len(seen_batches), 1, "only the test-release batch holding dotaoss_scenarios should build")
        batch_crates, inspected = seen_batches[0]
        self.assertEqual(set(batch_crates), {"dotaoss_world", "dotaoss_scenarios"})
        self.assertEqual(inspected, {"dotaoss_scenarios"})
        self.assertEqual(len(runs), 1)
        self.assertEqual(runs[0].pending, ("a::t",))

    def test_batch_command_orders_dotaoss_world_first(self):
        batch = [
            test_groups.plain_build(CRATES["dotaoss_bot"]),
            test_groups.plain_build(CRATES["dotaoss_scenarios"]),
            test_groups.plain_build(CRATES["dotaoss_world"]),
        ]
        cmd = test_groups.batch_command(CRATES, batch)
        p_idx = cmd.index("-p")
        self.assertEqual(cmd[p_idx + 1], "dotaoss_world")

    def test_dev_probe_batching_keeps_server_profile_isolated(self):
        all_builds = sorted(
            (b for b in test_groups.builds_to_list(CRATES, GROUPS, ROUTER, set(CRATES), None) if b.profile == "dev"),
            key=str,
        )
        batches = test_groups.batch_builds(CRATES, all_builds)
        by_feats = [sorted((b.crate, b.features) for b in batch) for batch in batches]
        self.assertIn(
            [("dotaoss_sim", ("bench", "phase-profile", "testing")), ("dotaoss_world", ("bench", "phase-profile", "testing"))],
            by_feats,
            f"server_profile dev build should stay isolated to match `run`: {by_feats}",
        )

    def test_batched_doc_command_keeps_non_doc_dependency_features(self):
        batch = [
            test_groups.plain_build(CRATES["dotaoss_lua"]),
            test_groups.plain_build(CRATES["dotaoss_testkit"]),
            test_groups.plain_build(CRATES["dotaoss_scenarios"]),
            test_groups.plain_build(CRATES["dotaoss_proto"]),
        ]
        doc_scope = [b for b in batch if b.crate in ("dotaoss_lua", "dotaoss_proto")]
        cmd = test_groups.batched_doc_command(CRATES, batch, doc_scope)
        self.assertIn("-p", cmd)
        self.assertNotIn("dotaoss_testkit", [cmd[i + 1] for i in range(len(cmd) - 1) if cmd[i] == "-p"])
        feats = cmd[cmd.index("--features") + 1].split(",")
        self.assertIn("dotaoss_testkit/default", feats)
        self.assertIn("dotaoss_testkit/host", feats)
        self.assertIn("dotaoss_testkit/parity", feats)
        self.assertIn("dotaoss_lua/native", feats)
        self.assertEqual(cmd[-2:], ["--doc", "--"])

    def test_build_scope_preserves_batch_across_record_fast_and_heavy_splits(self):
        by_name = {g.name: g for g in GROUPS}
        lua_heavy = dataclasses.replace(
            by_name["lua"],
            selectors=[dataclasses.replace(by_name["lua"].selectors[0], before=(("cargo", "build", "--release", "-p", "dotaoss_server"),))],
        )
        all_chosen = [by_name["client"], by_name["bot_sdk"], by_name["game_determinism"], lua_heavy]
        heavy_only = [by_name["game_determinism"], lua_heavy]
        seen_batches: list[tuple[set[str], set[str]]] = []

        def fake_list_batch(crates, batch, include_doc_builds, inspect_builds=None):
            seen_batches.append(({b.crate for b in batch}, {b.crate for b in (inspect_builds or set())}))
            result = {}
            for b in batch:
                if b.crate == "dotaoss_world":
                    result[b] = test_groups.Listed(
                        {"lib": ["game::tests::determinism::a"], "test:coverage_determinism": ["full_coverage_determinism_pins"], "test:bench_speedup": ["a"]},
                        {
                            "lib": test_groups.ROOT / "crates/dotaoss_world/src/lib.rs",
                            "test:coverage_determinism": test_groups.ROOT / "crates/dotaoss_world/tests/coverage_determinism.rs",
                            "test:bench_speedup": test_groups.ROOT / "crates/dotaoss_world/tests/bench_speedup.rs",
                        },
                        executables={"lib": Path("/fake/dotaoss_world"), "test:coverage_determinism": Path("/fake/coverage_determinism"),
                                     "test:bench_speedup": Path("/fake/bench_speedup")},
                    )
                elif b.crate == "dotaoss_lua":
                    result[b] = test_groups.Listed(
                        {"lib": ["l::a"]},
                        {"lib": test_groups.ROOT / "crates/dotaoss_lua/src/lib.rs"},
                        executables={"lib": Path("/fake/dotaoss_lua")},
                    )
                else:
                    result[b] = test_groups.Listed({}, {})
            return result

        with patch.object(test_groups, "list_batch", side_effect=fake_list_batch):
            runs = test_groups.invocations(CRATES, heavy_only, {"target_dir": "/fake"}, build_scope=all_chosen)
        self.assertEqual(len(seen_batches), 1)
        batch_crates, inspected = seen_batches[0]
        self.assertEqual(batch_crates, {"dotaoss_client_sdk", "dotaoss_bot_sdk", "dotaoss_world", "dotaoss_lua"})
        self.assertEqual(inspected, {"dotaoss_world", "dotaoss_lua"})
        self.assertTrue(runs)

    def test_pool_runs_independent_invocations_while_blocking_dependent_until_prerequisite_passes(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        root = Path(scratch.name)
        prereq_done = root / "prereq_done"
        indep_ran = root / "indep_ran"
        dep_saw_prereq = root / "dep_saw_prereq"
        # Prereq waits for independent invocation to start/finish, proving they overlap;
        # dependent checks that prereq_done exists before running.
        prereq = test_groups.Invocation(
            "before_cmd",
            [sys.executable, "-c", f"import pathlib, time; deadline=time.monotonic()+600\nwhile not pathlib.Path({str(indep_ran)!r}).exists() and time.monotonic()<deadline: time.sleep(0.02)\nassert pathlib.Path({str(indep_ran)!r}).exists()\npathlib.Path({str(prereq_done)!r}).write_text('ok')"],
            root, {}, None, {"server_matches"}, cost=1,
        )
        indep = test_groups.Invocation(
            "indep_cmd",
            [sys.executable, "-c", f"import pathlib; pathlib.Path({str(indep_ran)!r}).write_text('ok')"],
            root, {}, None, {"core"}, cost=1,
        )
        dep = test_groups.Invocation(
            "dep_cmd",
            [sys.executable, "-c", f"import pathlib; assert pathlib.Path({str(prereq_done)!r}).exists(); pathlib.Path({str(dep_saw_prereq)!r}).write_text('ok')"],
            root, {}, None, {"server_matches"}, cost=1, requires=("before_cmd",),
        )
        pool = test_groups.Pool(4, None, root / "logs")
        with redirect_stdout(io.StringIO()):
            passed = pool.run([prereq, dep, indep])
        self.assertTrue(passed)
        self.assertTrue(dep_saw_prereq.exists())

    def test_pool_does_not_start_dependent_when_prerequisite_fails(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        root = Path(scratch.name)
        dep_ran = root / "dep_ran"
        prereq = test_groups.Invocation("before_fail", [sys.executable, "-c", "raise SystemExit(2)"], root, {}, None, {"server_matches"}, cost=1)
        dep = test_groups.Invocation("dep_cmd", [sys.executable, "-c", f"import pathlib; pathlib.Path({str(dep_ran)!r}).write_text('bad')"], root, {}, None, {"server_matches"}, cost=1, requires=("before_fail",))
        pool = test_groups.Pool(4, None, root / "logs")
        with redirect_stdout(io.StringIO()):
            passed = pool.run([prereq, dep])
        self.assertFalse(passed)
        self.assertFalse(dep_ran.exists())

    def test_drifted_batch_builds_detects_transitive_dependency_feature_drift_on_real_workspace(self):
        all_builds = sorted(
            (b for b in test_groups.builds_to_list(CRATES, GROUPS, ROUTER, set(CRATES), None)
             if b.profile == test_groups.PROFILE and CRATES[b.crate].manifest is None and b == test_groups.plain_build(CRATES[b.crate])),
            key=str,
        )
        batches = test_groups.batch_builds(CRATES, all_builds)
        self.assertEqual(len(batches), 1)
        drifted = {b.crate for b in test_groups.drifted_batch_builds(CRATES, batches[0])}
        for expected_drifted in ("dotaoss_bot_sdk", "dotaoss_lua", "dotaoss_testkit", "dotaoss_scenarios", "dotaoss_gym"):
            self.assertIn(expected_drifted, drifted)
        for expected_clean in ("dotaoss_proto", "dotaoss_core", "dotaoss_replay", "dotaoss_wire"):
            self.assertNotIn(expected_clean, drifted)

    def test_standalone_check_catches_feature_masking_in_batched_workspace(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        ws = Path(scratch.name)
        (ws / "Cargo.toml").write_text('[workspace]\nmembers = ["a", "b", "c"]\nresolver = "2"\n')
        (ws / "a/src").mkdir(parents=True)
        (ws / "a/Cargo.toml").write_text('[package]\nname = "a"\nversion = "0.1.0"\nedition = "2024"\n[features]\nx = []\n')
        (ws / "a/src/lib.rs").write_text('#[cfg(feature = "x")]\npub fn only_x() -> u32 { 7 }\n')
        (ws / "b/src").mkdir(parents=True)
        (ws / "b/Cargo.toml").write_text('[package]\nname = "b"\nversion = "0.1.0"\nedition = "2024"\n[dependencies]\na = { path = "../a" }\n')
        (ws / "b/src/lib.rs").write_text('#[test]\nfn uses_undeclared_feature() { assert_eq!(a::only_x(), 7); }\n')
        (ws / "c/src").mkdir(parents=True)
        (ws / "c/Cargo.toml").write_text('[package]\nname = "c"\nversion = "0.1.0"\nedition = "2024"\n[dependencies]\na = { path = "../a", features = ["x"] }\n')
        (ws / "c/src/lib.rs").write_text('#[test]\nfn enables_feature() { assert_eq!(a::only_x(), 7); }\n')

        syn_crates = {
            name: test_groups.Crate(
                name=name,
                directory=name,
                manifest=None,
                routed=False,
                features=[],
                profile="dev",
                all_features=("x",) if name == "a" else (),
                has_default=False,
                profiles={},
            )
            for name in ("a", "b", "c")
        }
        builds = [test_groups.Build("b", "dev", ()), test_groups.Build("c", "dev", ())]
        env_patch = {"CARGO_TARGET_DIR": str(ws / "target"), "RUSTC_WRAPPER": ""}
        subprocess.run(["cargo", "generate-lockfile", "--offline"], cwd=ws, check=True, capture_output=True)
        old_root = test_groups.ROOT
        test_groups.ROOT = ws
        self.addCleanup(setattr, test_groups, "ROOT", old_root)
        with patch.dict(os.environ, env_patch, clear=False):
            # Batched compilation alone masks b's missing `a/x` declaration.
            listings = test_groups.list_builds(syn_crates, builds, verify_standalone=False)
            self.assertIn("uses_undeclared_feature", listings[builds[0]].tests["lib"])
            # With standalone verification enabled (as in `check`), b's drifted standalone check fails.
            with self.assertRaises(test_groups.Failure) as raised:
                test_groups.list_builds(syn_crates, builds, verify_standalone=True)
            self.assertIn("standalone check of Build(crate='b'", str(raised.exception))

    def test_crate_has_pending_marker_scans_src_target_subdir_and_skips_crate_target(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        root = Path(scratch.name)
        (root / "crate_src_target/src/target").mkdir(parents=True)
        (root / "crate_src_target/src/target/mod.rs").write_text('#[ignore = "pv3 RED: pending"]\n')
        (root / "crate_build_target/target/debug").mkdir(parents=True)
        (root / "crate_build_target/target/debug/gen.rs").write_text('#[ignore = "pv3 RED: ignored"]\n')
        (root / "crate_build_target/src").mkdir(parents=True)
        (root / "crate_build_target/src/lib.rs").write_text("pub fn ok() {}\n")
        old_root = test_groups.ROOT
        test_groups.ROOT = root
        self.addCleanup(setattr, test_groups, "ROOT", old_root)
        c_src = test_groups.Crate("crate_src_target", "crate_src_target", None, False, [], "dev", (), False)
        c_tgt = test_groups.Crate("crate_build_target", "crate_build_target", None, False, [], "dev", (), False)
        self.assertTrue(test_groups.crate_has_pending_marker(c_src))
        self.assertFalse(test_groups.crate_has_pending_marker(c_tgt))

    def test_batched_doc_scope_excludes_unlisted_builds_from_build_scope(self):
        all_chosen = [g for g in GROUPS if g.name in ("proto", "client")]
        proto_only = [g for g in all_chosen if g.name == "proto"]

        def fake_list_batch(crates, batch, include_doc_builds, inspect_builds=None):
            result = {}
            for b in batch:
                if b.crate == "dotaoss_proto":
                    result[b] = test_groups.Listed(
                        {"doc": ["crates/dotaoss_proto/src/lib.rs - (line 1)"]},
                        {},
                        has_doc=True,
                    )
                else:
                    # In a half-split build_scope, unlisted crates have has_doc=True but no "doc" key.
                    result[b] = test_groups.Listed({}, {}, has_doc=True)
            return result

        with patch.object(test_groups, "list_batch", side_effect=fake_list_batch):
            runs = test_groups.invocations(CRATES, proto_only, {"target_dir": "/fake"}, build_scope=all_chosen)
        doc_runs = [r for r in runs if r.key.startswith("doc-batch ")]
        self.assertEqual(len(doc_runs), 1)
        cmd = doc_runs[0].command
        pkgs = [cmd[i + 1] for i in range(len(cmd) - 1) if cmd[i] == "-p"]
        self.assertEqual(pkgs, ["dotaoss_proto"])

    def test_run_batch_costs_before_and_cargo_unittest_modules_accurately(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        root = Path(scratch.name)
        by_name = {g.name: g for g in GROUPS}
        with_before = dataclasses.replace(
            by_name["client"],
            selectors=[dataclasses.replace(by_name["client"].selectors[0], before=(("cargo", "build", "--release", "-p", "dotaoss_server"),))],
        )
        chosen = [with_before, by_name["tooling"]]
        captured: list[test_groups.Invocation] = []

        def fake_pool_run(pool_self, runs):
            captured.extend(runs)
            return True

        fake_invs = [
            test_groups.Invocation("unittest tools test_rules_identity", ["python3"], root, {}, 2, {"tooling"}),
            test_groups.Invocation("unittest tools test_tcb_audit", ["python3"], root, {}, 2, {"tooling"}),
        ]
        history = {
            "cargo build --release -p dotaoss_server": {"seconds": 100.0, "cores": 11.2},
            "unittest tools test_rules_identity": {"seconds": 30.0, "cores": 6.4},
        }
        with (
            patch.object(test_groups, "invocations", return_value=fake_invs),
            patch.object(test_groups.Pool, "run", fake_pool_run),
        ):
            passed, _ = test_groups.run_batch(
                CRATES, chosen, None, share=30, cap=30, places={"target_dir": str(root)},
                logs=root / "logs", history_file=root / "hist.json", history=history,
            )
        self.assertTrue(passed)
        by_key = {inv.key: inv.cost for inv in captured}
        self.assertEqual(by_key["cargo build --release -p dotaoss_server"], 12)
        self.assertEqual(by_key["unittest tools test_rules_identity"], 7)
        self.assertEqual(by_key["unittest tools test_tcb_audit"], 1)

        # Unmeasured cold costs: cargo unittest module reserves > 1 CPU while pure python stays at 1.
        captured.clear()
        fake_invs_cold = [
            test_groups.Invocation("unittest tools test_fuzz_smoke", ["python3"], root, {}, 2, {"tooling"}),
            test_groups.Invocation("unittest tools test_tcb_audit", ["python3"], root, {}, 2, {"tooling"}),
        ]
        with (
            patch.object(test_groups, "invocations", return_value=fake_invs_cold),
            patch.object(test_groups.Pool, "run", fake_pool_run),
        ):
            passed, _ = test_groups.run_batch(
                CRATES, chosen, None, share=30, cap=30, places={"target_dir": str(root)},
                logs=root / "logs", history_file=root / "hist.json", history={},
            )
        self.assertTrue(passed)
        by_key_cold = {inv.key: inv.cost for inv in captured}
        self.assertEqual(by_key_cold["cargo build --release -p dotaoss_server"], 7)
        self.assertEqual(by_key_cold["unittest tools test_fuzz_smoke"], 4)
        self.assertEqual(by_key_cold["unittest tools test_tcb_audit"], 1)


if __name__ == "__main__":
    unittest.main()
