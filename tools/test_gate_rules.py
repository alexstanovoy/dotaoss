"""What tools/gate_rules.py selects for a change of this repository: all that `pregate` or `standard` once let pass, and how little
a local edit calls for. Nothing is built."""

import csv
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time
import unittest
from unittest import mock

sys.dont_write_bytecode = True
import gate_flow  # noqa: E402
import gate_manifests  # noqa: E402
import gate_rules  # noqa: E402
import gate_steps  # noqa: E402
import gate_targets  # noqa: E402
import red_ledger  # noqa: E402
import test_groups  # noqa: E402
from gate_rules import Changed  # noqa: E402

CRATES, GROUPS, ROUTES = test_groups.load(gate_manifests.metadata, gate_manifests.features)
ROUTER = test_groups.Router(CRATES, GROUPS, ROUTES)
SOURCES = gate_targets.Sources(CRATES, GROUPS)  # read once for all tests
CORE, PROTO, SIM = "crates/dotaoss_core/src", "crates/dotaoss_proto/src", "crates/dotaoss_sim/src/game"
KIT, SCENARIOS = "crates/kits/dotaoss_kit05/src/luna.rs", "crates/dotaoss_scenarios/tests"


def touched(path, more=None):
    """A file with one line more: in a source a function that nothing uses."""
    file = test_groups.ROOT / path
    text = file.read_text(errors="replace") if file.is_file() else None
    last = len((text or "").splitlines())
    return Changed(path, text, (text or "") + (more or ("\nfn touched_by_a_test() {}\n" if path.endswith(".rs") else "\n\n")), ((last, last + 1),))


def edited(path, old, new):
    """A file with one place changed."""
    text = (test_groups.ROOT / path).read_text()
    assert old in text, f"{path} has no `{old}` any more: name another place for this test"
    line = text[:text.index(old)].count("\n") + 1
    return Changed(path, text, text.replace(old, new, 1), ((line, line + 1),))


def without(path):
    """A file that is gone."""
    return Changed(path, (test_groups.ROOT / path).read_text(errors="replace"), None)


def choose(*changes):
    return gate_targets.Chooser(ROUTER, sorted(changes, key=lambda change: change.path), SOURCES).choose()


def tests(choice, pending=False):
    """The tests of a choice: CRATE TARGET NAME, and the Python tests by their file."""
    places = choice.pending if pending else choice.tests
    return {f"{place.build.crate} {place.target} {name}" for place, names in places.items() for name in names} | {f"tools/{name}.py" for name in choice.modules}


def steps(choice):
    return set(choice.steps) | {f"clippy:{crate}" for crate in choice.crates}


UNIT_VIEW = edited(f"{PROTO}/view.rs", "pub struct UnitView {", "pub struct UnitView {\n    pub added_by_a_test: u8,")
# What a gate or a review found after a pass: why, the change that did it, and the steps and tests that tell.
MISSES = (
    ("a view told an enemy how much a target in fog resists", touched(f"{SIM}/project/mod.rs"),
     "dotaoss_lua test:actions action_phase_privacy::probe_dismember_phase_must_not_depend_on_hidden_target_resistance"),
    ("a bar swap hid an ability", touched(f"{SIM}/project/ability.rs"), "dotaoss_world lib game::tests::moved_inline::project_ability::", "dotaoss_lua test:api ability_state_queries::",
     "dotaoss_scenarios test:contracts view_privacy::legality_parity_lifestealer_infest_allows_only_consume"),
    ("the table of the bar swaps left out a draft and a view", touched(f"{CORE}/contextual_swap.rs"),
     "dotaoss_scenarios test:contracts view_privacy::legality_parity_lifestealer_infest_allows_only_consume",
     "dotaoss_core test:boundaries linked_abilities_match_the_existing_draft_exclusions"),
    ("the missile of an orb was no attack to a Lua bot", touched(f"{SIM}/project/missile.rs"),
     "dotaoss_lua test:combat_items incoming_projectiles::incoming_attacks_follow_real_missiles_without_revealing_an_unseen_caster"),
    ("the passenger of a cart flailed", touched(f"{SIM}/project/motion.rs"),
     "dotaoss_bot_sdk lib session::activity::cycle_bounds::non_looping_cycles_exclude_one_at_and_after_the_endpoint"),
    ("the importer reads a file by its path, and the file was gone", without("crates/dotaoss_data/src/map/demo_map.rs"),
     "import-clippy", "import_items bin:import_items wiring::every_dynamic_reader_stands_as_audited"),
    ("a projection named more effects than its ceiling allows", touched(f"{SIM}/project/effect.rs"),
     "dotaoss_world lib game::tests::kit_leak_ratchet::generic_files_stay_within_their_kit_id_ceilings"),
    ("the ratchet of the barriers was in no group of the file that it reads", touched(f"{SIM}/project/unit.rs"),
     "dotaoss_world lib game::tests::kit_leak_ratchet::barriers_have_one_store",
     "dotaoss_world lib game::tests::moved_inline::project_unit::", "dotaoss_world lib game::tests::position_write_ratchet::"),
    ("an enemy's talents were shown", touched(f"{SIM}/project/player.rs"),
     "dotaoss_scenarios test:contracts view_privacy::enemy_learned_talents_visible_while_private_details_and_fog_hidden"),
    ("ground zones were told to those who may not see them", touched(f"{SIM}/project/zone.rs"),
     "dotaoss_world lib game::tests::hero_spells_foundation::ground_zone_views_bound_only_the_authorized_zones"),
    ("a drafted ability lost its slot", touched(f"{SIM}/ability_draft.rs"), "dotaoss_world lib game::tests::ability_draft::", "dotaoss_scenarios test:modes ability_draft::ad_slot_stability_freezing_field_and_enchantress_shard_scepter"),
    ("the table of the effect policies kept the old values", touched(f"{CORE}/heroes/silencer/definition.rs"), "tools/test_seam_codemods.py"),
    ("the server refused an order that the client held legal", touched(f"{SIM}/admission/checks.rs"),
     "dotaoss_world lib game::tests::candidate_legality::differential_admission_from_projected_seat_candidates"),
    ("a tick of a match allocated", touched(f"{SIM}/world.rs"), "dotaoss_world test:steady_state_alloc steady_state_step_allocates_nothing"),
    ("a kit moved the pinned matches", touched("crates/kits/dotaoss_kit01/src/axe.rs"),
     "dotaoss_world test:coverage_determinism full_coverage_determinism_pins", "dotaoss_world test:coverage_determinism per_kit_coverage_determinism_pins",
     "dotaoss_world lib game::tests::owned_effects::migrated_effects_replay_to_pinned_gameplay_streams", "dotaoss_bot test:contract stock_bot_solo_mid_and_5v5_digests_are_pinned"),
    ("the pins were recorded anew, and those of the benches and of the long matches were not", touched("tools/coverage_determinism_pins.json"),
     "bench-pins", "bench-pins-lua", "workshop-pin-prefix", "dotaoss_world lib game::tests::determinism::map0_matches_replay_their_pinned_fingerprints"),
    ("a new field broke the crates and the proofs that build the type", UNIT_VIEW,
     *(f"clippy:dotaoss_{crate}" for crate in ("proto", "core", "sim", "client_sdk", "replay", "dem_convert", "lua", "scenarios", "testkit", "world")),
     "kani-gate:dotaoss_core", "panic-audit", "test-client-default", "test-dem-convert-minimal"),
    ("an order that changed broke the fuzz targets, which no gate had compiled", edited(f"{PROTO}/order.rs", "pub enum Order {", "pub enum Order {\n    AddedByATest,"), "fuzz-check:fuzz/Cargo.toml",
     "fuzz-check:crates/dotaoss_lua/fuzz/Cargo.toml"),
    ("what the fuzz target of the Lua host uses changed", edited("crates/dotaoss_lua/src/team.rs", "pub struct LuaTeam {", "pub struct LuaTeam {\n    pub added_by_a_test: u8,"),
     "fuzz-check:crates/dotaoss_lua/fuzz/Cargo.toml"),
    ("a message changed that the browser's socket reads", edited(f"{PROTO}/msg.rs", "pub enum ClientMsg {", "pub enum ClientMsg {\n    AddedByATest,"), "wasm-web"),
    ("nothing had compiled what the browser alone does", touched("crates/dotaoss_wire/src/web.rs"), "wasm-web"),
    ("a helper of what is proved changed", edited(f"{CORE}/admission.rs", "fn scan_legality(", "fn scan_legality(added_by_a_test: u8, "), "kani-gate:dotaoss_core"),
    ("the importer pins the functions that read values by computed names", touched(f"{SIM}/systems/applied.rs"),
     "import_items bin:import_items wiring::every_dynamic_reader_stands_as_audited"),
    ("a link in a comment led nowhere", touched(f"{PROTO}/contract.rs", "\n// [`Nothing::here`]\n"), "doc-proto"),
    ("the proofs knew the wire by its old tags", touched("crates/dotaoss_proto/registry/wire.txt"), "tools/test_kani_gate.py", "registries", "panic-audit"),
    ("a lint of the tests of the world was never run", touched("crates/dotaoss_world/src/game/tests/item_internals.rs"), "clippy:dotaoss_world"),
    ("a new test was in no group", Changed(f"{SCENARIOS}/combat/new.rs", None, "#[test]\nfn new() {}\n"), "test-groups", "scenarios-layout", "intervals", "red-ledger"),
    ("the profile of the audited program was not that of the product", touched("Cargo.toml"), "tools/test_panic_audit.py", "deny", "crate-graph", "feature-forks"),
    ("a replay lost the name of its player", touched("crates/dotaoss_replay/src/meta/recorder.rs"),
     "dotaoss_server test:match_lifecycle solo::metadata_keeps_the_seated_player_name_for_a_standalone_replay",
     "dotaoss_server test:match_lifecycle team_leave::a_match_runs_on_for_a_teammate_after_a_seat_leaves_for_good",
     "dotaoss_server test:match_lifecycle nxm::", "dotaoss_server test:match_lifecycle permanent_leave::"),
    ("a refactored table read dropped a credited item key from the shrink-only baseline",
     edited(f"{SIM}/systems/hitting.rs", "let (def, amount) = ready(&neutral.artifact, remaining)?;",
            "let (def, amount) = ready(&neutral.artifact, remaining)?; let _ = amount;"),
     "import_items bin:import_items wiring_all_tables::unwired_tables_stay_within_shrink_only_baseline"),
    ("a combat pipeline edit broke a black-box combat scenario", touched(f"{SIM}/systems/hitting.rs"),
     "dotaoss_scenarios test:combat attacks::spirit_bear_receives_hero_defense_class_against_piercing_ranged_creep"),
    ("an attack-form dispatch edit broke a hero melee item strike scenario", touched(f"{SIM}/systems/strike.rs"),
     "dotaoss_scenarios test:heroes_k05 lion::finger_punch_turns_lion_melee_for_battle_fury_cleave",
     "dotaoss_scenarios test:items catalog::basher::basher_vengeful_spirit_uses_melee_25pct_bash_rate",
     "dotaoss_scenarios test:items catalog::stout_shield::stout_shield_blocks_ranged_carrier_physical_attacks_by_8_at_50pct_and_ignores_spells"),
    ("a spawned body's ability book broke a view-privacy contract", touched(f"{CORE}/unit.rs"),
     "dotaoss_scenarios test:contracts view_privacy::infest_enemy_creep_privacy_and_replay_parity"),
    ("a removed modifier-name alias broke a converter redteam fixture", touched("crates/dotaoss_bridge/src/names.rs"),
     "dotaoss_dem_convert test:audit_redteam red_bug21_radigull_eggstremism_projects_to_silenced_effect",
     "dotaoss_dem_convert test:converter_hunt suite_38_status_controls_orders_stats::"),
    ("an illusion spawn-behavior change broke a Lua runtime_sandbox TestServer fixture", touched(f"{SIM}/systems/illusion.rs"),
     "dotaoss_lua test:runtime_sandbox workshop_host::workshop_callbacks_name_summon_and_illusion_attackers_for_hero_damage"),
    ("a new hero ability value read broke import_items wiring retired-value checks",
     edited(f"{SIM}/systems/marci.rs", "let bat_ms = self.stats.get(unit).map_or(0, |s| s.attack_time);",
            "let bat_ms = self.stats.get(unit).map_or(1, |s| s.attack_time);"),
     "import_items bin:import_items wiring::no_value_is_unwired_beyond_the_baseline_and_the_baseline_only_shrinks"),
    ("a new measured constant broke test_check_measured.py", touched("crates/dotaoss_data/src/measured.rs"),
     "tools/test_check_measured.py", "check-measured"),
    ("a neutral ability catalog edit broke a Lua bot damage estimate", touched(f"{CORE}/ability_neutral.rs"),
     "dotaoss_lua test:actions order_legality::available_damage_includes_passive_continuous_projections_even_when_the_caster_is_disabled",
     "dotaoss_lua test:api catalogue::petrify_projects_physical_damage_without_a_magical_contribution"),
    ("closing every ledger row of a file broke a gate-rules test reading the live ledger", touched("tools/red_ledger.tsv"),
     "tools/test_gate_rules.py", "tools/test_red_ledger.py"),
    ("a tracking projectile landing visibility edit leaked an invisible target in fog", touched(f"{SIM}/systems/tracking.rs"),
     "dotaoss_scenarios test:heroes_k07 queen_of_pain::legacy_non_vscript::qop_legacy_shadow_strike_deny_scream_fog_redaction_and_timeless_relic",
     "dotaoss_scenarios test:heroes_k06 necrophos::legacy_non_vscript::necrophos_legacy_fog_invisible_edda_neutrals_meepo_clone_tp_and_moving_ally",
     "dotaoss_scenarios test:contracts view_privacy::",
     "dotaoss_scenarios test:vision enemy_sight_of_spells::"),
)


class Misses(unittest.TestCase):
    def test_what_once_passed_is_selected_now(self):
        for why, change, *expected in MISSES:
            with self.subTest(why):
                choice = choose(change)
                found = tests(choice) | steps(choice)
                self.assertEqual({name for name in expected if not any(each == name or name.endswith("::") and each.startswith(name) for each in found)}, set())

    def test_a_pending_contract_is_run_when_the_place_changes_that_keeps_it_red(self):
        """Ninety-five contracts had begun to pass with one change, and it did not say so."""
        raw = gate_targets.LEDGER.read_text()
        rows = [(row, re.fullmatch(rf"({SIM}/project/ability\.rs):(\d+)", row["engine_site"])) for row in csv.DictReader(raw.splitlines(), delimiter="\t", quoting=csv.QUOTE_NONE)]
        row, (path, line) = next((row, site.groups()) for row, site in rows if site)
        opened = raw if row["status"] == "OPEN" else re.sub(
            rf"(?m)^({re.escape(row['id'])}\t.*\t)CLOSED\t\S*\t", r"\1OPEN\t\t", raw, count=1,
        )
        near, change = int(line) + gate_targets.DRIFT, touched(path)
        with tempfile.TemporaryDirectory() as directory:
            ledger = Path(directory, "red_ledger.tsv")
            ledger.write_text(opened)
            with mock.patch.object(gate_targets, "LEDGER", ledger):
                for first, selected in ((near, True), (near + len(change.old.splitlines()), False)):
                    found = tests(choose(Changed(path, change.old, change.new, ((first, first),))), pending=True)
                    self.assertEqual(any(name.endswith(f"::{row['test_fn']}") for name in found), selected)

    def test_a_contract_of_a_hero_is_run_for_every_file_of_the_hero(self):
        change = touched(f"{CORE}/heroes/luna/definition.rs")
        self.assertTrue(gate_targets.is_place(change, KIT))
        self.assertFalse(gate_targets.is_place(change, "crates/kits/dotaoss_kit05/src/lycan.rs:9"))

    def test_a_contract_is_run_when_its_hero_or_its_own_file_changes(self):
        """Morph took on what its target wears from birth, and a contract of Morphling began to pass whose place is in the kit of Axe."""
        met, system, file = "morph_copies_axes_one_man_army", f"{SIM}/systems/morphling.rs", f"{SCENARIOS}/heroes/morphling/shift_and_morph.rs"
        opened, count = re.subn(rf"(?m)^(\S+\thero:morphling\t{file}:\d+\t{met}\t.*\t)CLOSED\t\w+\t", r"\1OPEN\t\t", gate_targets.LEDGER.read_text())
        self.assertEqual(count, 1)
        rows = [row for row in csv.DictReader(opened.splitlines(), delimiter="\t", quoting=csv.QUOTE_NONE) if row["status"] == "OPEN"]
        with tempfile.TemporaryDirectory() as directory:
            ledger = Path(directory, "red_ledger.tsv")
            ledger.write_text(opened)
            with mock.patch.object(gate_targets, "LEDGER", ledger):
                kit, ticks, scenarios, other, luna = ({name.rpartition("::")[2] for names in choose(touched(path)).pending.values() for name in names} for path in (
                    "crates/kits/dotaoss_kit06/src/morphling.rs", "crates/kits/dotaoss_kit06/src/morphling_ticks.rs", file, f"{SCENARIOS}/heroes/morphling/dotaoss_only.rs", KIT))
                of_system = {name.rpartition("::")[2] for names in choose(touched(system)).pending.values() for name in names}
        self.assertEqual(of_system, {row["test_fn"] for row in rows if row["unit"] == "hero:morphling"})
        self.assertEqual(scenarios, {row["test_fn"] for row in rows if row["file:line"].startswith(f"{file}:")})
        self.assertIn(met, of_system & scenarios & kit & ticks)
        self.assertNotIn(met, other | luna)

    def test_every_kit_says_whose_contracts_it_may_meet(self):
        heroes = set().union(*red_ledger.KIT_HEROES.values())
        kits = {path.stem for path in (test_groups.ROOT / "crates/kits").glob("*/src/*.rs")} - {"lib"}
        self.assertEqual({red_ledger.HERO_COMPANION_FILES.get(kit, kit) for kit in kits}, heroes)

    def test_a_place_in_the_ledger_may_be_in_another_file_than_a_source(self):
        raw = gate_targets.LEDGER.read_text()
        path = "crates/dotaoss_proto/registry/ids.txt"
        rows = [row for row in csv.DictReader(raw.splitlines(), delimiter="\t", quoting=csv.QUOTE_NONE) if re.fullmatch(rf"{path}:\d+", row["engine_site"])]
        row = next((r for r in rows if r["status"] == "OPEN"), rows[0])
        opened = raw if row["status"] == "OPEN" else re.sub(
            rf"(?m)^({re.escape(row['id'])}\t.*\t)CLOSED\t\S*\t", r"\1OPEN\t\t", raw, count=1,
        )
        line, change = int(row["engine_site"].rpartition(":")[2]), touched(path)
        with tempfile.TemporaryDirectory() as directory:
            ledger = Path(directory, "red_ledger.tsv")
            ledger.write_text(opened)
            with mock.patch.object(gate_targets, "LEDGER", ledger):
                found = tests(choose(Changed(path, change.old, change.new, ((line, line),))), pending=True)
        self.assertTrue(any(name.endswith(f"::{row['test_fn']}") for name in found))
        self.assertFalse(gate_targets.is_place(change, "crates/dotaoss_proto/registry/ids.txt:1"))

    def test_table_wiring_combat_and_attack_form_rules_generalize_to_unseen_changes(self):
        # Seam 1: unseen production table reads across other crates and inventory files select wiring_all_tables::.
        wiring_test = "import_items bin:import_items wiring_all_tables::unwired_tables_stay_within_shrink_only_baseline"
        for change in (
            edited(f"{CORE}/item_stats.rs", "let level = laying.item_level();", "let level = laying.item_level(); let _ = level;"),
            edited(f"{SIM}/systems/item_runtime/neutral.rs", "let Some(def) = item_def(item) else {", "let Some(def) = item_def(item) else { let _ = item;"),
            touched("crates/dotaoss_data/src/items.rs"),
            touched("tools/import_items/unwired_tables.txt"),
        ):
            with self.subTest(wiring=change.path):
                self.assertIn(wiring_test, tests(choose(change)))
        self.assertNotIn(wiring_test, tests(choose(touched(f"{SIM}/systems/walk.rs"))))
        self.assertNotIn(wiring_test, tests(choose(touched(KIT))))

        # Seam 2: unseen combat-pipeline files select black-box combat scenarios.
        for path in (f"{SIM}/components/hit.rs", f"{SIM}/systems/missile.rs", f"{SIM}/systems/fight.rs", f"{SIM}/systems/spell_strike.rs"):
            with self.subTest(combat=path):
                found = tests(choose(touched(path)))
                self.assertTrue(any(name.startswith("dotaoss_scenarios test:combat attack_flight::") for name in found))
                self.assertTrue(any(name.startswith("dotaoss_scenarios test:combat attack_procs::") for name in found))

        # Seam 3: unseen attack-form / carried-strike changes select form-split hero scenarios across other targets while staying targeted.
        for change in (
            touched(f"{CORE}/unit_kind.rs"),
            touched(f"{SIM}/systems/stats/mod.rs"),
            edited(f"{CORE}/item.rs", "def.carried_by(ranged).strikes", "def.carried_by(!ranged).strikes"),
        ):
            with self.subTest(form=change.path):
                choice = choose(change)
                found = tests(choice)
                self.assertIn("dotaoss_scenarios test:heroes_k10 vengefulspirit::stats_retribution::vengeful_spirit_crimson_guard_active_takes_ranged_penalty", found)
                self.assertTrue(any(name.startswith("dotaoss_scenarios test:heroes_k03 faceless_void::time_lock::") for name in found))
                self.assertTrue(any(name.startswith("dotaoss_scenarios test:heroes_k08 spirit_breaker::bash_pocket_nether::") for name in found))
                self.assertTrue(any(name.startswith("dotaoss_scenarios test:heroes_k09 sven::cleave_warcry::") for name in found))
                hero_count = sum(len(names) for place, names in choice.tests.items() if place.target.startswith("test:heroes_k"))
                self.assertLess(hero_count, 600)
        # Unrelated math in item.rs does not pull in the hero form-split targets.
        unrelated_item = edited(f"{CORE}/item.rs", "let combined = nominal - through;", "let combined = nominal - through; let _ = combined;")
        self.assertFalse([name for name in tests(choose(unrelated_item)) if "test:heroes_k" in name])

        # Seam 4: spawn-time body initialization also selects view-privacy contracts.
        self.assertIn(
            "dotaoss_scenarios test:contracts view_privacy::infest_enemy_creep_privacy_and_replay_parity",
            tests(choose(touched(f"{SIM}/systems/spawn.rs"))),
        )

        # Seam 5: effect-id registry changes also select converter modifier-name fixtures.
        ids_found = tests(choose(touched("crates/dotaoss_proto/registry/ids.txt")))
        self.assertIn("dotaoss_dem_convert test:audit_redteam red_bug21_radigull_eggstremism_projects_to_silenced_effect", ids_found)
        self.assertTrue(any(name.startswith("dotaoss_dem_convert test:converter_hunt ") for name in ids_found))

        # Seam 6: unseen combat-pipeline sources also select Lua runtime_sandbox TestServer fixtures.
        self.assertIn(
            "dotaoss_lua test:runtime_sandbox workshop_host::workshop_callbacks_name_summon_and_illusion_attackers_for_hero_damage",
            tests(choose(touched(f"{SIM}/systems/actions.rs"))),
        )

        # Seam 7: unseen hero-value reads select wiring:: as well as wiring_all_tables::.
        wiring_hero = "import_items bin:import_items wiring::no_value_is_unwired_beyond_the_baseline_and_the_baseline_only_shrinks"
        self.assertIn(
            wiring_hero,
            tests(choose(edited("crates/kits/dotaoss_kit07/src/phoenix.rs", "let beam_len = PHOENIX_SUN_RAY.cast_range.first().copied().unwrap_or(1200);",
                                "let beam_len = PHOENIX_SUN_RAY.cast_range.first().copied().unwrap_or(1201);"))),
        )
        self.assertNotIn(wiring_hero, tests(choose(touched(f"{SIM}/systems/walk.rs"))))

        # Seam 8: other files holding `measured!` and measured baselines also select test_check_measured.py.
        for path in (
            "crates/dotaoss_data/src/rules_data.rs",
            "crates/dotaoss_data/src/engine_constants.rs",
            "tools/measured_file_only.tsv",
        ):
            with self.subTest(measured=path):
                self.assertIn("tools/test_check_measured.py", tests(choose(touched(path))))
        self.assertNotIn("tools/test_check_measured.py", tests(choose(touched("crates/dotaoss_data/src/items.rs"))))
        self.assertNotIn("tools/test_check_measured.py", tests(choose(touched(f"{SIM}/systems/walk.rs"))))

        # Seam 9: neutral ability catalog edits select NeutralAbility-referencing Lua tests, and
        # comment-only or unrelated edits do not.
        neutral_choice = choose(
            edited(f"{CORE}/ability_neutral.rs", "Petrify,", "Petrify, /* changed */")
        )
        self.assertFalse([n for n in tests(neutral_choice) if n.startswith("dotaoss_lua test:")])
        neutral_code = choose(
            edited(f"{CORE}/ability_neutral.rs", "max_level: 4,", "max_level: 3,")
        )
        neutral_tests = tests(neutral_code)
        self.assertIn(
            "dotaoss_lua test:actions order_legality::available_damage_includes_passive_continuous_projections_even_when_the_caster_is_disabled",
            neutral_tests,
        )
        self.assertIn(
            "dotaoss_lua test:api catalogue::petrify_projects_physical_damage_without_a_magical_contribution",
            neutral_tests,
        )
        self.assertIn(
            "dotaoss_lua test:combat_items upgrade_estimates::",
            {n.rsplit("::", 1)[0] + "::" for n in neutral_tests if n.startswith("dotaoss_lua test:combat_items ")},
        )

        # Seam 10: edits to ledger tables select the tool unit tests that read them directly.
        quirks = tests(choose(touched("tools/valve_quirks.tsv")))
        self.assertIn("tools/test_red_ledger.py", quirks)
        self.assertNotIn("tools/test_gate_rules.py", quirks)
        self.assertNotIn("tools/test_red_ledger.py", tests(choose(touched("tools/kani_budgets.tsv"))))

        # Seam 11: unseen tracking-projectile visibility sources select Landed-event scenarios,
        # while comment-only or unrelated sim edits do not.
        qop_fog = "dotaoss_scenarios test:heroes_k07 queen_of_pain::legacy_non_vscript::qop_legacy_shadow_strike_deny_scream_fog_redaction_and_timeless_relic"
        necro_fog = "dotaoss_scenarios test:heroes_k06 necrophos::legacy_non_vscript::necrophos_legacy_fog_invisible_edda_neutrals_meepo_clone_tp_and_moving_ally"
        for path in (f"{SIM}/components/tracking.rs", f"{SIM}/project/missile.rs"):
            with self.subTest(tracking_landed=path):
                found = tests(choose(touched(path)))
                self.assertIn(qop_fog, found)
                self.assertIn(necro_fog, found)
                self.assertTrue(any(name.startswith("dotaoss_scenarios test:vision enemy_sight_of_spells::") for name in found))
        self.assertNotIn(qop_fog, tests(choose(touched(f"{SIM}/systems/tracking.rs", "\n// comment only\n"))))
        self.assertNotIn(qop_fog, tests(choose(touched(f"{SIM}/systems/walk.rs"))))


class Precision(unittest.TestCase):
    """What a local edit leaves out."""

    HEAVY = {"fuzz-check", "fuzz-smoke", "panic-audit", "bench-pins", "bench-pins-lua", "workshop-pin-prefix", "wasm", "wasm-world"}

    def assert_local(self, choice, crates, most_tests, most_targets):
        self.assertEqual(set(choice.crates), crates)
        self.assertEqual({name for name in choice.steps if name in self.HEAVY or name.startswith("kani-gate")}, set())
        self.assertLessEqual(sum(map(len, choice.tests.values())), most_tests)
        self.assertLessEqual(len({(place.build, place.target) for place in (*choice.tests, *choice.pending)}), most_targets)

    def test_a_python_tool_builds_nothing(self):
        choice = choose(touched("tools/pins.py"))
        self.assert_local(choice, set(), 0, 0)
        self.assertEqual((set(choice.steps), set(choice.modules)), ({"no-wall-clock-tests"}, {"test_pins"}))

    def test_a_private_function_of_the_converter_stays_in_its_crate(self):
        choice = choose(touched("crates/dotaoss_dem_convert/src/orders.rs"))
        self.assert_local(choice, {"dotaoss_dem_convert"}, 700, 1)
        self.assertNotIn("test-dem-convert-minimal", choice.steps)

    def test_a_hero_calls_for_its_own_scenarios_and_the_pins(self):
        choice = choose(touched(KIT))
        self.assert_local(choice, {"dotaoss_kit05"}, 120, 5)
        self.assertEqual({place.target for place in choice.tests if place.build.crate == "dotaoss_scenarios"}, {"test:heroes_k05"})

    def test_a_private_body_in_the_simulation_reaches_no_other_crate(self):
        for file in ("walk.rs", "gear.rs"):
            with self.subTest(file=file):
                self.assert_local(choose(touched(f"{SIM}/systems/{file}")), {"dotaoss_sim"}, 250, 7)

    def test_a_comment_calls_for_no_test_and_a_document_for_nothing(self):
        choice = choose(touched(f"{SIM}/systems/walk.rs", "\n// a word\n"))
        self.assertEqual((tests(choice), tests(choice, pending=True), set(choice.crates)), (set(), set(), {"dotaoss_sim"}))
        self.assertNotIn("panic-audit", choose(touched(f"{PROTO}/view.rs", "\n// a word\n")).steps)
        self.assertEqual(steps(choose(touched("README.md"))), set())

    def test_a_part_of_the_projection_calls_for_what_reads_the_views_that_it_writes_and_no_other(self):
        for file, lua in (("missile.rs", {"combat_items"}), ("motion.rs", {"runtime_sandbox"}), ("zone.rs", set())):
            with self.subTest(file=file):
                found = tests(choose(touched(f"{SIM}/project/{file}")))
                self.assertEqual({name.split()[1] for name in found if name.startswith("dotaoss_lua test:")}, {f"test:{target}" for target in lua})
                self.assertFalse([name for name in found if re.search(r" (?:\w+::)*(?:ability_slots|r6_abilities|map2|action_phase_privacy)::", name)])

    def test_the_browser_builds_wait_for_what_the_browser_compiles_otherwise(self):
        for change in (UNIT_VIEW, touched(KIT), *(touched(f"{SIM}/{file}") for file in ("path.rs", "stretch.rs", "systems/walk.rs")), touched(f"{CORE}/modifier.rs"),
                       edited(f"{CORE}/vision.rs", "pub struct SightMap {", "pub struct SightMap {\n    pub added_by_a_test: u8,")):
            with self.subTest(path=change.path):
                self.assertEqual({name for name in choose(change).steps if name.startswith("wasm")}, set())

    def test_a_test_that_changed_calls_for_itself_and_not_for_the_suites_of_its_module(self):
        for path, crate in ((f"{CORE}/projection/tests.rs", "dotaoss_core"), ("crates/dotaoss_replay/src/meta/recorder/tests.rs", "dotaoss_replay")):
            with self.subTest(path=path):
                self.assertEqual({name.split()[0] for name in tests(choose(touched(path)))}, {crate})

    def test_what_a_hero_is_made_of_calls_for_no_proof(self):
        """The proofs draw the rows of the tables."""
        for change in (touched(f"{CORE}/heroes/zeus/definition.rs"), edited(f"{SIM}/components/movement.rs", "pub fn none() -> Route {", "pub fn none(_: u8) -> Route {")):
            with self.subTest(path=change.path):
                self.assertEqual({name for name in choose(change).steps if name.startswith("kani-gate")}, set())

    def test_what_cannot_move_a_match_leaves_the_pins_alone(self):
        for path in ("crates/dotaoss_wire/src/frame.rs", "crates/dotaoss_dem_convert/src/orders.rs", "crates/dotaoss_client_sdk/src/catalog.rs", "crates/dotaoss_lua/src/lib.rs", "tools/pins.py"):
            with self.subTest(path=path):
                self.assertFalse([name for name in tests(choose(touched(path))) if "determinism" in name or "digests" in name])

    def test_planning_a_local_edit_takes_less_than_a_second(self):
        change, times = touched(f"{SIM}/systems/walk.rs"), []
        for _ in range(4):  # the first may read what is not known yet
            began = time.process_time()
            gate_targets.Chooser(ROUTER, [change]).choose()
            times.append(time.process_time() - began)
        self.assertLess(min(times), 1)


class Steps(unittest.TestCase):
    """When a step runs that another file than a crate's own source decides."""

    def test_each_step_is_selected_by_what_it_reads(self):
        for path, more, expected in (
            ("crates/dotaoss_data/src/measured.rs", None, {"check-measured"}), ("crates/dotaoss_data/src/rules_data.rs", None, {"check-measured"}),
            ("crates/dotaoss_core/tests/boundaries.rs", None, {"check-measured"}), (f"{CORE}/unit_data.rs", None, {"no-hand-unitdefs"}), (KIT, "\nconst A: UnitDef = B;\n", {"no-hand-unitdefs"}),
            (KIT, "\nconst A_DEF: Def = B.with_hull(1);\n", {"no-hand-unitdefs"}), ("crates/dotaoss_bot/src/lib.rs", "\nconst A: Dec = Dec(1);\n", {"no-systems-gameplay-consts"}),
            (KIT, '\n#[export_name = "odd"]\nfn odd() {}\n', {"tcb-audit"}), (KIT, '\n#[link_section = "odd"]\nstatic ODD: u8 = 0;\n', {"tcb-audit"}),
            ("crates/dotaoss_data/data/unit_facing.tsv", None, {"tools/test_unit_facing.py"}), ("crates/dotaoss_data/src/facing_policy_data.rs", None, {"tools/test_unit_facing.py"}),
            *((path, None, {"tools/test_seam_codemods.py"}) for path in (f"{SIM}/systems/walk.rs", "crates/dotaoss_world/src/game/mod.rs", KIT, f"{CORE}/effect.rs")),
            (f"{PROTO}/preamble.rs", None, {"registries"}),
            ("crates/dotaoss_proto/registry/ids.txt", None, {"check-effect-modifiers", "registries", "panic-audit"}),
            ("tools/non_libserver_effects.tsv", None, {"check-effect-modifiers"}), ("tools/legacy_gameplay_consts.tsv", None, {"no-systems-gameplay-consts"}),
            (KIT, None, {"fmt:dotaoss_kit05", "no-systems-gameplay-consts", "no-amp-snapshot"}), ("tools/red_ledger.tsv", None, {"red-ledger"}),
            (KIT, "\nfn odd() { debug_assert!(true); }\n", {"debug-assert-audit"}), (KIT, "\n#[allow(dead_code)]\nfn odd() {}\n", {"check-allow-reasons"}), (KIT, "\n#[ignore]\n", {"ignored-audit", "red-ledger"}), (KIT, "\nunsafe fn odd() {}\n", {"tcb-audit"}),
            ("tools/wall_clock_escapes.json", None, {"no-wall-clock-tests"}), (f"{SCENARIOS}/combat/main.rs", None, {"scenarios-layout", "intervals", "fmt:dotaoss_scenarios"}),
            ("tools/tcb.toml", None, {"tcb-audit"}), ("deny.toml", None, {"deny"}), ("tools/crate_graph.py", None, {"crate-graph"}), ("tools/feature_forks.py", None, {"feature-forks"}),
            ("tools/test_groups.toml", None, {"test-groups", "crate-graph", "feature-forks"}), ("tools/import_items/src/main.rs", None, {"import-fmt", "import-clippy"}),
            ("tools/import_map/src/main.rs", None, {"import-map-fmt", "import-map-clippy"}), ("tools/panic_audit/src/main.rs", None, {"panic-audit-fmt", "panic-audit-clippy", "panic-audit"}),
            ("fuzz/fuzz_targets/server_orders.rs", None, {"fuzz-smoke"}), ("tools/kani_budgets.tsv", None, {"kani-gate"}), (f"{CORE}/proofs.rs", None, {"kani-gate:dotaoss_core"}),
            ("crates/dotaoss_world/benches/dummy/main.rs", None, {"bench-pins"}), ("crates/dotaoss_world/benches/creeps_only/main.rs", None, {"bench-pins"}),
            ("crates/dotaoss_world/benches/support/speedup.rs", None, {"bench-pins", "bench-pins-lua"}),
            ("crates/dotaoss_lua/benches/lua_host/main.rs", None, {"bench-pins-lua"}), ("crates/dotaoss_lua/benches/sohai_vs_sohai/duel.rs", None, {"bench-pins-lua"}),
            ("crates/dotaoss_lua/tests/support/workshop.rs", None, {"bench-pins-lua"}), ("crates/dotaoss_lua/tests/support/mod.rs", None, {"bench-pins-lua"}),
            # What a feature turns on need not name it: the module above does.
            *((f"crates/dotaoss_dem_convert/{path}.rs", None, {"test-dem-convert-minimal"}) for path in ("src/camera", "tests/converter_hunt/suite_13_aggro_orders_events")),
            ("crates/dotaoss_client_sdk/src/source.rs", None, {"test-client-default"}),
            ("crates/dotaoss_dem_convert/src/orders.rs", '\n#[cfg(feature = "viewer")]\nfn odd() {}\n', {"test-dem-convert-minimal"}),
            ("crates/dotaoss_client_sdk/src/catalog.rs", '\n#[cfg(feature = "tokio")]\nfn odd() {}\n', {"test-client-default"}),
            ("crates/dotaoss_core/src/map.rs", '\n#[cfg(target_arch = "wasm32")]\nfn odd() {}\n', {"wasm"}), (KIT, "\nconst _: usize = size_of::<usize>();\n", {"wasm-world"}),
            ("crates/dotaoss_bot_sdk/src/shop.rs", '\n#[cfg(target_arch = "wasm32")]\nfn odd() {}\n', {"wasm-bot-sdk"}),
            ("crates/dotaoss_bot/src/lib.rs", '\n#[cfg(target_arch = "wasm32")]\nfn odd() {}\n', {"wasm-bot"}), ("crates/dotaoss_lua/src/lib.rs", '\n#[cfg(target_arch = "wasm32")]\nfn odd() {}\n', {"wasm-lua"}),
            ("crates/dotaoss_client_sdk/src/connection.rs", None, {"wasm-web"}), ("crates/dotaoss_wire/src/lib.rs", None, {"wasm-web", "panic-audit"}),
        ):
            with self.subTest(path=path, more=more):
                choice = choose(touched(path, more))
                self.assertEqual(expected - steps(choice) - tests(choice), set())

    def test_a_check_leaves_out_what_it_does_not_read(self):
        for path, more, left_out in (
            (KIT, None, {"check-measured", "no-hand-unitdefs"}), (f"{SCENARIOS}/combat/main.rs", "\nconst A: UnitDef = B;\n", {"no-hand-unitdefs"}),
            (f"{PROTO}/contract.rs", None, {"registries"}), ("crates/dotaoss_bot/src/lib.rs", None, {"no-systems-gameplay-consts"}),
            (f"{CORE}/modifier.rs", None, {"tools/test_seam_codemods.py"}), (f"{SIM}/project/zone.rs", None, {"tools/test_seam_codemods.py"}),
        ):
            with self.subTest(path=path, more=more):
                choice = choose(touched(path, more))
                self.assertEqual(left_out & (steps(choice) | tests(choice)), set())

    def test_every_crate_with_a_part_for_the_browser_alone_has_the_build_that_compiles_it(self):
        self.assertEqual(set(gate_rules.browser_words()), set(gate_rules.BROWSER_BUILDS))
        self.assertLessEqual({*gate_rules.BROWSER_BUILDS.values(), *gate_rules.MINIMAL.values()}, set(gate_rules.STEPS))

    def test_every_step_of_pregate_has_a_rule_or_goes_by_crate_and_every_rule_a_step(self):
        told = '{"steps": {}, "skipped": {}, "tests": [], "later": []}'
        by_crate = {"fmt", "kani-gate", "pregate-tests", "fuzz-check"}
        names = {step.name for step in gate_steps.pregate_steps(gate_flow.targets_of(told, "main", ()), wasm=False)}
        borrowed = set(gate_steps.RULED_AS)
        self.assertEqual({name for name in names - by_crate - borrowed - set(gate_rules.STEPS) if not name.startswith("clippy")}, set())
        self.assertLessEqual(set(gate_rules.STEPS) | borrowed, names)
        self.assertLessEqual(set(gate_steps.RULED_AS.values()), set(gate_rules.STEPS))
        self.assertFalse(borrowed & set(gate_rules.STEPS), "a rule of its own would never be asked")

    def test_every_rule_for_tests_names_some_and_one_that_names_none_is_a_failure(self):
        change = touched(KIT)
        for rule in gate_rules.TESTS:
            with self.subTest(rule=rule.runs), mock.patch.object(gate_rules, "TESTS", (gate_rules.On(".*", runs=rule.runs),)):
                self.assertTrue(tests(choose(change)))
        for gone in ("dotaoss_lua test:gone", "dotaoss_lua test:actions gone::", "tools/test_gone.py", "tools/test_kani_gate.py GoneTest"):
            with self.subTest(gone=gone), mock.patch.object(gate_rules, "TESTS", (gate_rules.On(".*", runs=gone),)):
                with self.assertRaisesRegex(test_groups.Failure, f"has a rule for the tests `{gone}`, and there are none"):
                    choose(change)


class Reading(unittest.TestCase):
    """What the planner reads of the repository, in one of its own."""

    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        for module in (gate_rules, gate_targets):
            patched = mock.patch.object(module, "ROOT", self.root)
            patched.start()
            self.addCleanup(patched.stop)
        self.git("init", "-q")
        self.write("kept.rs", "fn one() {}\nfn two() {}\nfn three() {}\n")
        self.write("gone.rs", "fn gone() {}\n")
        self.git("add", ".")
        self.git("commit", "-qm", "base")

    def git(self, *arguments):
        subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@example.invalid", *arguments], cwd=self.root, check=True, capture_output=True)

    def write(self, name, text):
        (self.root / name).parent.mkdir(parents=True, exist_ok=True)
        (self.root / name).write_text(text)

    def test_a_change_is_read_with_its_text_and_lines_before_and_after(self):
        self.write("kept.rs", "fn one() {}\nfn another() {}\nfn three() {}\n")
        self.write("new.rs", "fn new() {}\n")
        (self.root / "gone.rs").unlink()
        gone, kept, new = gate_rules.read_changes("HEAD", ["gone.rs", "kept.rs", "new.rs"])
        self.assertEqual((gone.old, gone.new, new.old, new.new), ("fn gone() {}\n", None, None, "fn new() {}\n"))
        self.assertEqual((kept.lines, set(kept.names[1])), (((2, 3),), {"another"}), "a name of three letters tells nothing")
        self.assertEqual(set(kept.used[1]), set(), "nothing uses yet what is new")

    def test_the_files_that_use_a_name_are_found_and_a_search_that_fails_is_no_answer(self):
        self.write("new.rs", "fn new() { three(); three_more(); }\n")
        self.assertEqual(gate_rules.uses(["three", "nowhere"]), {"nowhere": set(), "three": {"new.rs"}}, "kept.rs has it and does not use it")
        with self.assertRaisesRegex(test_groups.Failure, "cannot look up what uses the changed names: "):
            gate_rules.uses(["("])

    def test_a_word_in_a_comment_a_string_or_a_variable_uses_no_item(self):
        lines = {"// none, and {none}": False, 'expect("none")': False, "let none = 1;": False, "24 + none * 2": False, "for none in all {": False, "fn none() {}": False,
                 "'\"' + none * 2 + '\"'": False, "none();": True, "a.none": True, "a::none": True, "none: 1,": True, "use a::{none, b};": True, "    none,": True, "Self { none }": True,
                 'say("none", none())': True, "none!(a)": True, "none! {": True}
        for number, line in enumerate(lines):
            self.write(f"line{number}.rs", line + "\n")
        self.assertEqual(gate_rules.uses(["none"])["none"], {f"line{number}.rs" for number, used in enumerate(lines.values()) if used})
        self.write("type.rs", "let a = Thing;\n// Other\n")
        self.assertEqual(gate_rules.uses(["Thing", "Other"]), {"Thing": {"type.rs"}, "Other": set()})

    def test_who_names_a_file_by_its_path_reads_it(self):
        self.write("reader.rs", 'const READ: &str = "gone.rs";\n')
        self.assertEqual(gate_rules.reading(["gone.rs", "kept.rs"]), {"gone.rs": {"reader.rs"}, "kept.rs": set()})

    def test_the_part_for_the_browser_alone_is_found_in_a_module_of_its_own_and_in_one_with_other_code(self):
        self.write("crates/one/src/lib.rs", '#[cfg(all(target_arch = "wasm32", feature = "web"))]\npub mod web;\n#[cfg(any(feature = "web", feature = "socket"))]\nmod both;\n')
        self.write("crates/one/src/web.rs", "use other::Message;\n")
        self.write("crates/one/src/both.rs", "use other::Common;\n")
        self.write("crates/two/src/lib.rs", '#[cfg(not(target_arch = "wasm32"))]\nfn here() {}\n#[cfg(target_arch = "wasm32")]\nfn there(a: Map<A, B>) -> u8 { Browser }\nfn all() {}\n')
        self.write("crates/three/src/lib.rs", '#[cfg(not(target_arch = "wasm32"))]\nfn here() {}\n')
        words = gate_rules.browser_words()
        self.assertEqual(set(words), {"one", "two"})
        self.assertEqual({"Message", "Common", "Browser", "here", "all"} & (words["one"] | words["two"]), {"Message", "Browser"})
        for path, expected in (("one/src/web.rs", True), ("one/src/both.rs", False), ("one/src/lib.rs", True), ("two/src/lib.rs", True), ("three/src/lib.rs", False)):
            with self.subTest(path=path):
                text = (self.root / f"crates/{path}").read_text()
                self.assertEqual(gate_rules.browser(Changed(f"crates/{path}", text, text + "fn more() {}\n")), expected)

    def test_a_feature_may_stand_on_any_module_above_a_file(self):
        self.write("crates/one/src/lib.rs", '#[cfg(feature = "viewer")]\nmod outer;\nmod plain;\n')
        self.write("crates/one/src/outer/mod.rs", "mod inner;\n")
        for path, expected in (("outer/inner.rs", True), ("outer/mod.rs", True), ("plain.rs", False), ("plain/below.rs", False)):
            with self.subTest(path=path):
                self.write(f"crates/one/src/{path}", (self.root / f"crates/one/src/{path}").read_text() if path == "outer/mod.rs" else "")
                self.assertEqual(gate_rules.featured(Changed(f"crates/one/src/{path}", "", "fn new() {}")), expected)

    def test_a_source_is_read_again_only_when_it_changed_and_a_damaged_memory_is_none(self):
        with mock.patch.object(gate_targets, "CACHE", self.root / "temp/sources.pickle"):
            first = gate_targets.Parsed(["kept.rs"])
            first["kept.rs"] = "what it holds"
            first.keep()
            self.assertEqual(gate_targets.Parsed(["kept.rs"]), {"kept.rs": "what it holds"})
            self.write("kept.rs", "fn other() {}\n")
            self.assertEqual(gate_targets.Parsed(["kept.rs"]), {})
            gate_targets.CACHE.write_bytes(b"damaged")
            self.assertEqual(gate_targets.Parsed(["kept.rs"]), {})


class Names(unittest.TestCase):
    """What a change of a source changes by name."""

    OLD = """
        use other::Thing;
        pub struct Shown { pub field: u8 }
        struct Hidden;
        impl Shown { pub fn method(&self) -> u8 { self.field } fn inner(&self) {} }
        pub const LIMIT: u8 = 3;
        pub(crate) fn near() {}
        #[cfg(test)] mod tests { pub fn helper() {} }
    """

    def names(self, old, new):
        assert old in self.OLD
        shown, items, _ = Changed("crates/x/src/lib.rs", self.OLD, self.OLD.replace(old, new)).names
        return set(shown), set(items)

    def test_a_signature_a_type_and_what_comes_or_goes_are_seen_outside(self):
        for old, new, shown in (("method(&self) -> u8", "method(&self) -> u16", {"method"}), ("pub field: u8", "pub field: u16", {"Shown", "field"}), ("LIMIT: u8", "LIMIT: u16", {"LIMIT"}),
                                ("struct Hidden;", "struct Hidden; pub fn added() {}", {"added"}), ("pub const LIMIT: u8 = 3;", "", {"LIMIT"})):
            with self.subTest(new=new):
                self.assertEqual(self.names(old, new), (shown, shown))

    def test_a_member_that_is_gone_is_seen_by_its_own_name(self):
        """A crate that reads a field need not name its type."""
        for new in ("pub other: u8", "pub field: std::num::NonZero<u8>", "field: u8"):
            with self.subTest(new=new):
                self.assertEqual(self.names("pub field: u8", new), ({"Shown", "field"}, {"Shown", "field"}))
        for old, new, gone in (("{ left: Fixed, rest: core::Total }", "{ rest: core::Total }", {"left"}), ("{ left: Map<A, B>, rest: u8 }", "{ left: Map<A, C>, rest: u8 }", {"left"}),
                               ("{ rest: u8 }", "{ rest: u8, more: u8 }", set())):
            with self.subTest(old=old):
                self.assertEqual(Changed("crates/x/src/lib.rs", f"pub struct Pool {old}", f"pub struct Pool {new}").names[0], {"Pool"} | gone)

    def test_the_items_that_a_macro_takes_are_read_as_items_and_a_table_by_its_words(self):
        for old, new, shown in (("row! { pub struct Pool { left: Fixed } fn near() {} }", "row! { pub struct Pool { pool: PoolId } fn near() {} }", {"Pool", "left"}),
                                ("ids! { pub AXE = 1 }", "ids! { pub AXE = 1, LUNA = 2 }", {"LUNA"})):
            with self.subTest(old=old):
                self.assertEqual(Changed("crates/x/src/lib.rs", old, new).names[0], shown)

    def test_what_other_crates_reach_an_item_by_is_seen(self):
        """Each of these once broke who used it, and changed no name."""
        exported = "#[macro_export] macro_rules! fixed { () => { 1 } }"
        for old, new, shown in (
            ("pub mod place;", "", {"place"}), ("", "pub mod place;", {"place"}), ("pub mod place;", "mod place;", {"place"}), ("mod place;", "", set()),
            ("pub use rosters::CAMPS;", "use rosters::CAMPS;", {"CAMPS"}), ("use rosters::CAMPS;", "pub use rosters::CAMPS;", {"CAMPS"}),
            ("use crate::a::Alpha; pub use crate::b::Beta;", "use crate::a::Alpha; use crate::b::Beta;", {"Beta"}), ("pub use a::{Alpha, b::{Beta, Gamma}};", "pub use a::{Alpha, b::Beta};", {"Gamma"}),
            ("pub use a::Alpha as Omega;", "", {"Omega"}), ("pub use place::*;", "", {"place"}), (exported, "", {"fixed"}), (exported, exported.replace("1", "2"), {"fixed"}),
            ("macro_rules! near { () => {} }", "", set()),
        ):
            with self.subTest(old=old, new=new):
                self.assertEqual(Changed("crates/x/src/lib.rs", old, new).names[0], shown)

    def test_an_implementation_is_seen_by_its_trait_and_its_type_whatever_they_are_generic_over(self):
        for head, traits, of in (("impl<T: Copy> Default for BoundedVec<T, 4>", set(), "BoundedVec"), ("impl<T> Clone for Foo<T> where T: Copy", set(), "Foo"),
                                 ("impl<F: Fn(u8) -> u8> a::Drawn<F> for &'a mut b::Shape<F>", {"Drawn"}, "Shape"), ("impl<F: for<'a> Fn(&'a u8)> Drawn for Lv<F>", {"Drawn"}, "Lv")):
            with self.subTest(head=head):
                self.assertEqual(Changed("crates/x/src/lib.rs", f"{head} {{}}", "").names[0], traits | {of})
                self.assertEqual(Changed("crates/x/src/lib.rs", f"{head} {{ pub fn new() {{}} }}", f"{head} {{ pub fn new(_: u8) {{}} }}").names[0], {of}, "a short method is its type's")

    def test_a_short_name_is_seen_by_itself_if_it_is_a_type_or_a_constant_and_by_its_type_if_it_is_a_method(self):
        for old, new, shown in (("pub struct Dec(i32);", "pub struct Dec(i64);", {"Dec"}), ("pub struct Lv(u8);", "", {"Lv"}), ("pub const TPS: u32 = 3;", "pub const TPS: u64 = 3;", {"TPS"}),
                                ("pub mod map;", "", {"map"}), ("impl Vec2 { pub fn new(x: u8) {} }", "impl Vec2 { pub fn new(x: u16) {} }", {"Vec2"}),
                                ("ids! { pub AXE = 1, for = 2 }", "ids! { let = 2 }", {"AXE"}), ("impl Vec2 { fn add(x: u8) {} }", "impl Vec2 { fn add(x: u16) {} }", set())):
            with self.subTest(old=old):
                self.assertEqual(Changed("crates/x/src/lib.rs", old, new).names[0], shown)

    def test_a_change_reaches_what_calls_it_in_its_file(self):
        old = "fn inner() {} fn middle() { inner() } pub fn outer() { middle() } fn other() {} const TABLE: u8 = inner();"
        self.assertEqual(Changed("crates/x/src/lib.rs", old, old.replace("inner() {}", "inner() { 1 }")).reached, {"inner", "middle", "outer"})

    def test_a_variant_that_is_gone_is_seen_by_the_name_of_its_type(self):
        """Variants have short names that every crate uses for something."""
        old, new = "pub enum Audience { Unit, Team }", "pub enum Audience { Team }"
        self.assertEqual(Changed("crates/x/src/lib.rs", old, new).names[0], {"Audience"})

    def test_a_body_a_value_and_what_is_private_are_not(self):
        for old, new, items in (("{ self.field }", "{ self.field + 1 }", {"method"}), ("= 3", "= 4", {"LIMIT"}), ("fn inner(&self) {}", "fn inner(&mut self) {}", {"inner"}),
                                ("fn near() {}", "fn near() -> u8 { 0 }", {"near"}), ("struct Hidden;", "struct Hidden(u8);", {"Hidden"})):
            with self.subTest(new=new):
                self.assertEqual(self.names(old, new), (set(), items))

    def test_a_private_import_a_test_and_a_comment_change_no_item(self):
        for old, new in (("use other::Thing;", "use other::Another;"), ("pub fn helper() {}", "pub fn helper() -> u8 { 0 }"), ("struct Hidden;", "struct Hidden; // a word")):
            with self.subTest(new=new):
                self.assertEqual(self.names(old, new), (set(), set()))


if __name__ == "__main__":
    unittest.main()
