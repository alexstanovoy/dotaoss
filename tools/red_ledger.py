#!/usr/bin/env python3
"""Parity RED ledger checker, wave un-ignorer, file-claim lock, and append-only registry gate.

Subcommands:
  check      Verify 1-to-1 bijection between `status=OPEN` rows in `tools/red_ledger.tsv` and
             `#[ignore = "pv3 RED: ..."]` tests across all of `crates/`, verify every `CLOSED`
             row resolves to a real non-ignored non-`should_panic` test, and validate
             `tools/valve_quirks.tsv` entries (`expect_dota_bug("<bug_id>", ...)` in test body),
             which the test of every `CLOSED` `clean_rule` row must have.
  unignore   Remove `#[ignore = "pv3 RED: ..."]` lines for a lane's open rows (plus optional
             `--include-ids` and `--run-pending` passing contracts) and mark them `CLOSED`, or do so
             for exactly the rows of `--ids-file`, each in the name of its own lane.
  claim      Acquire, list, or release per-file claims under `fcntl.flock` so parallel lanes never
             collide on unowned files.
  registries Verify that git diffs on append-only protocol registries only append new lines (never
             delete, renumber, duplicate, or modify existing entries) and match claimed IDs.
"""
from __future__ import annotations

import argparse
import csv
import fcntl
import hashlib
import os
import re
import subprocess
import sys
import tomllib
from dataclasses import dataclass
from pathlib import Path
from typing import Any, Callable

ROOT = Path(__file__).resolve().parent.parent
DEFAULT_LEDGER = ROOT / "tools" / "red_ledger.tsv"
DEFAULT_QUIRKS = ROOT / "tools" / "valve_quirks.tsv"

LEDGER_COLUMNS = [
    "id",
    "unit",
    "file:line",
    "test_fn",
    "initial_verdict",
    "synthesis_verdict",
    "final_verdict",
    "arch_or_dec_id",
    "wave_id",
    "engine_site",
    "evidence_kind",
    "status",
    "closed_by",
    "diagnosis",
]

VALID_STATUSES = {"OPEN", "CLOSED"}
VALID_VERDICTS = {
    "REAL_ARCH",
    "REAL_LOCAL",
    "DESIGN_DECISION",
    "DOTA_BUG_OR_QUIRK",
    "TEST_ARTIFACT_OR_FP",
}
VALID_R4_EVIDENCE_KINDS = frozenset({
    "live_7029",
    "clean_rule",
    "code_audit",
    "unit_contract",
    "dotaoss_view",
})
_R4_OR_LATER_RE = re.compile(r"^R([4-9]|[1-9]\d+)-")
_LIVE_SERVER_IDENT_RE = re.compile(r"\b(?:TestServer|ScenarioBuilder)\b")

SHARED_LANES = frozenset({"EFFECT", "MOTION", "HIT", "ORDER", "VIEW", "ITEMS", "MAP", "FOLD"})
CONV_LANES = frozenset({"CONV1", "CONV2", "CONV3", "CONV4"})
KIT_LANES = frozenset({f"K{i:02d}" for i in range(1, 11)})
OTHER_LANES = frozenset({"WIRE", "POINTS", "DRAFT", "BOT"})
VALID_OPEN_LANES = SHARED_LANES | CONV_LANES | KIT_LANES | OTHER_LANES

KIT_HEROES: dict[str, frozenset[str]] = {
    "K01": frozenset({
        "abaddon",
        "abyssal_underlord",
        "alchemist",
        "ancient_apparition",
        "antimage",
        "arc_warden",
        "axe",
        "bane",
        "batrider",
        "beastmaster",
        "bex",
        "bloodseeker",
        "bounty_hunter",
    }),
    "K02": frozenset({
        "brewmaster",
        "bristleback",
        "broodmother",
        "centaur",
        "chaos_knight",
        "chen",
        "clinkz",
        "crystal_maiden",
        "dark_seer",
        "dark_willow",
        "dawnbreaker",
        "dazzle",
    }),
    "K03": frozenset({
        "death_prophet",
        "disruptor",
        "doom_bringer",
        "dragon_knight",
        "drow_ranger",
        "earth_spirit",
        "earthshaker",
        "elder_titan",
        "ember_spirit",
        "enchantress",
        "enigma",
        "faceless_void",
        "furion",
    }),
    "K04": frozenset({
        "grimstroke",
        "gyrocopter",
        "hoodwink",
        "huskar",
        "invoker",
        "jakiro",
        "juggernaut",
        "keeper_of_the_light",
        "kez",
        "kunkka",
    }),
    "K05": frozenset({
        "largo",
        "legion_commander",
        "leshrac",
        "lich",
        "life_stealer",
        "lina",
        "lion",
        "lone_druid",
        "luna",
        "lycan",
        "magnataur",
        "marci",
        "mars",
    }),
    "K06": frozenset({
        "medusa",
        "meepo",
        "mirana",
        "monkey_king",
        "morphling",
        "muerta",
        "naga_siren",
        "necrophos",
        "night_stalker",
        "nyx_assassin",
        "obsidian_destroyer",
        "ogre_magi",
        "omniknight",
        "oracle",
    }),
    "K07": frozenset({
        "pangolier",
        "phantom_assassin",
        "phantom_lancer",
        "phoenix",
        "primal_beast",
        "puck",
        "pudge",
        "pugna",
        "queen_of_pain",
        "rattletrap",
        "razor",
        "riki",
        "ringmaster",
    }),
    "K08": frozenset({
        "rubick",
        "sand_king",
        "shadow_demon",
        "shadow_fiend",
        "shadow_shaman",
        "shredder",
        "silencer",
        "skywrath_mage",
        "slardar",
        "slark",
        "snapfire",
        "sniper",
        "spectre",
        "spirit_breaker",
    }),
    "K09": frozenset({
        "storm_spirit",
        "sven",
        "techies",
        "templar_assassin",
        "terrorblade",
        "tidehunter",
        "tinker",
        "tiny",
        "treant",
        "troll_warlord",
        "tusk",
        "undying",
        "ursa",
    }),
    "K10": frozenset({
        "vengefulspirit",
        "venomancer",
        "viper",
        "visage",
        "void_spirit",
        "warlock",
        "weaver",
        "windrunner",
        "winter_wyvern",
        "wisp",
        "witch_doctor",
        "wraith_king",
        "zeus",
    }),
}

HERO_COMPANION_FILES: dict[str, str] = {
    "brewlings": "brewmaster",
    "feast": "life_stealer",
    "fiend": "shadow_fiend",
    "hook": "pudge",
    "invoker_spells": "invoker",
    "invoker_ticks": "invoker",
    "kez_ticks": "kez",
    "morphling_ticks": "morphling",
    "rubick_curiosity": "rubick",
    "rubick_steal": "rubick",
}

_HERO_TO_KIT: dict[str, str] = {
    hero: kit for kit, heroes in KIT_HEROES.items() for hero in heroes
}
for _companion, _hero in HERO_COMPANION_FILES.items():
    _HERO_TO_KIT[_companion] = _HERO_TO_KIT[_hero]

CONV_LANE_RULES: tuple[tuple[str, re.Pattern[str]], ...] = (
    ("CONV1", re.compile(r"(?:derived_stats|mana_costs|attack_damage)")),
    (
        "CONV2",
        re.compile(
            r"/(?:kit|modifiers|barriers|effect_terms|catalogue|upgrade_choice|ground_effects|combat_units)\.rs$"
        ),
    ),
    ("CONV4", re.compile(r"/(?:orders|events|projectiles|draft|highlights)\.rs$")),
    ("CONV3", re.compile(r"^crates/dotaoss_dem_convert/src/")),
)

SHARED_LANE_FILES: dict[str, frozenset[str]] = {
    "VIEW": frozenset({
        "crates/dotaoss_core/src/disclosure.rs",
        "crates/dotaoss_core/src/hero_activity.rs",
        "crates/dotaoss_core/src/place.rs",
        "crates/dotaoss_core/src/projection/engine.rs",
        "crates/dotaoss_core/src/projection/handles.rs",
        "crates/dotaoss_core/src/projection/mod.rs",
        "crates/dotaoss_core/src/projection/tests.rs",
        "crates/dotaoss_core/src/sight.rs",
        "crates/dotaoss_core/src/state.rs",
        "crates/dotaoss_core/src/unit_template.rs",
        "crates/dotaoss_core/src/upgrades.rs",
        "crates/dotaoss_core/src/visibility.rs",
        "crates/dotaoss_core/src/vision.rs",
        "crates/dotaoss_world/src/game/components/vision.rs",
        "crates/dotaoss_world/src/game/death_recap.rs",
        "crates/dotaoss_world/src/game/handles.rs",
        "crates/dotaoss_world/src/game/hero_bodies.rs",
        "crates/dotaoss_world/src/game/perspective.rs",
        "crates/dotaoss_world/src/game/project.rs",
        "crates/dotaoss_world/src/game/seat.rs",
        "crates/dotaoss_world/src/game/sighting.rs",
        "crates/dotaoss_world/src/game/spots.rs",
        "crates/dotaoss_world/src/game/systems/visibility.rs",
        "crates/dotaoss_world/src/game/systems/visibility/audit.rs",
        "crates/dotaoss_world/src/game/systems/visibility/sources.rs",
        "crates/dotaoss_world/src/game/vision.rs",
        "crates/dotaoss_world/src/game/project/unit.rs",
        "crates/dotaoss_world/src/game/project/ability.rs",
        "crates/dotaoss_world/src/game/project/player.rs",
        "crates/dotaoss_world/src/game/project/event.rs",
    }),
    "EFFECT": frozenset({
        "crates/dotaoss_core/src/aoe.rs",
        "crates/dotaoss_core/src/aura.rs",
        "crates/dotaoss_core/src/contextual_swap.rs",
        "crates/dotaoss_core/src/control.rs",
        "crates/dotaoss_core/src/effect.rs",
        "crates/dotaoss_core/src/effect/resist.rs",
        "crates/dotaoss_core/src/effect_stat.rs",
        "crates/dotaoss_core/src/modifier.rs",
        "crates/dotaoss_core/src/passive_policy.rs",
        "crates/dotaoss_core/src/talent.rs",
        "crates/dotaoss_core/src/typed_value.rs",
        "crates/dotaoss_world/src/game/area.rs",
        "crates/dotaoss_world/src/game/area_scratch.rs",
        "crates/dotaoss_world/src/game/carriers.rs",
        "crates/dotaoss_world/src/game/components/applied.rs",
        "crates/dotaoss_world/src/game/components/modifiers.rs",
        "crates/dotaoss_world/src/game/owned_effect.rs",
        "crates/dotaoss_world/src/game/owned_effect_records.rs",
        "crates/dotaoss_world/src/game/systems/applied.rs",
        "crates/dotaoss_world/src/game/systems/aura.rs",
        "crates/dotaoss_world/src/game/systems/bubble.rs",
        "crates/dotaoss_world/src/game/systems/guard.rs",
        "crates/dotaoss_world/src/game/systems/modifiers/duration.rs",
        "crates/dotaoss_world/src/game/systems/modifiers/flags.rs",
        "crates/dotaoss_world/src/game/systems/modifiers/mod.rs",
        "crates/dotaoss_world/src/game/systems/modifiers/targeting.rs",
        "crates/dotaoss_world/src/game/systems/reach.rs",
        "crates/dotaoss_world/src/game/systems/support.rs",
        "crates/dotaoss_world/src/game/project/effect.rs",
        "crates/dotaoss_proto/registry/ids.txt",
        "crates/dotaoss_proto/registry/rust-names.txt",
    }),
    "ITEMS": frozenset({
        "crates/dotaoss_core/src/banner.rs",
        "crates/dotaoss_core/src/chance.rs",
        "crates/dotaoss_core/src/data/item_mechanics.rs",
        "crates/dotaoss_core/src/data/items.rs",
        "crates/dotaoss_core/src/disassembly.rs",
        "crates/dotaoss_core/src/economy.rs",
        "crates/dotaoss_core/src/item.rs",
        "crates/dotaoss_core/src/item_data.rs",
        "crates/dotaoss_core/src/item_stats.rs",
        "crates/dotaoss_core/src/item_support.rs",
        "crates/dotaoss_core/src/item_table.rs",
        "crates/dotaoss_core/src/neutral_crafting.rs",
        "crates/dotaoss_core/src/neutral_item_data.rs",
        "crates/dotaoss_core/src/purchase.rs",
        "crates/dotaoss_core/src/shop.rs",
        "crates/dotaoss_core/src/storage.rs",
        "crates/dotaoss_core/src/ward.rs",
        "crates/dotaoss_world/src/game/components/courier.rs",
        "crates/dotaoss_world/src/game/components/grenade.rs",
        "crates/dotaoss_world/src/game/components/handling.rs",
        "crates/dotaoss_world/src/game/components/item_wave_e.rs",
        "crates/dotaoss_world/src/game/components/items.rs",
        "crates/dotaoss_world/src/game/components/loot.rs",
        "crates/dotaoss_world/src/game/components/neutral_crafting.rs",
        "crates/dotaoss_world/src/game/config/item.rs",
        "crates/dotaoss_world/src/game/systems/courier.rs",
        "crates/dotaoss_world/src/game/systems/disassemble.rs",
        "crates/dotaoss_world/src/game/systems/econ.rs",
        "crates/dotaoss_world/src/game/systems/gear.rs",
        "crates/dotaoss_world/src/game/systems/gear_clock.rs",
        "crates/dotaoss_world/src/game/systems/grenade.rs",
        "crates/dotaoss_world/src/game/systems/handling.rs",
        "crates/dotaoss_world/src/game/systems/item_runtime.rs",
        "crates/dotaoss_world/src/game/systems/item_runtime/active.rs",
        "crates/dotaoss_world/src/game/systems/item_runtime/attacks.rs",
        "crates/dotaoss_world/src/game/systems/item_runtime/charges.rs",
        "crates/dotaoss_world/src/game/systems/item_runtime/movement.rs",
        "crates/dotaoss_world/src/game/systems/item_runtime/neutral.rs",
        "crates/dotaoss_world/src/game/systems/item_runtime/special.rs",
        "crates/dotaoss_world/src/game/systems/item_runtime/spell_shields.rs",
        "crates/dotaoss_world/src/game/systems/item_runtime/state.rs",
        "crates/dotaoss_world/src/game/systems/item_runtime/vision.rs",
        "crates/dotaoss_world/src/game/systems/ward.rs",
        "crates/dotaoss_world/src/game/project/item.rs",
        "tools/import_items/src/neutral.rs",
    }),
    "HIT": frozenset({
        "crates/dotaoss_core/src/aggro.rs",
        "crates/dotaoss_core/src/attack_class.rs",
        "crates/dotaoss_core/src/attack_wait.rs",
        "crates/dotaoss_core/src/damage.rs",
        "crates/dotaoss_core/src/hero.rs",
        "crates/dotaoss_core/src/hit_count.rs",
        "crates/dotaoss_core/src/protect.rs",
        "crates/dotaoss_core/src/rates.rs",
        "crates/dotaoss_core/src/regen.rs",
        "crates/dotaoss_core/src/shield.rs",
        "crates/dotaoss_core/src/unit.rs",
        "crates/dotaoss_core/src/unit_kind.rs",
        "crates/dotaoss_world/src/game/components/chain.rs",
        "crates/dotaoss_world/src/game/components/growth.rs",
        "crates/dotaoss_world/src/game/components/hit.rs",
        "crates/dotaoss_world/src/game/components/illusion.rs",
        "crates/dotaoss_world/src/game/components/mark.rs",
        "crates/dotaoss_world/src/game/components/vitals.rs",
        "crates/dotaoss_world/src/game/systems/fight.rs",
        "crates/dotaoss_world/src/game/systems/hitting.rs",
        "crates/dotaoss_world/src/game/systems/regen.rs",
        "crates/dotaoss_world/src/game/systems/reincarnation.rs",
        "crates/dotaoss_world/src/game/systems/restoration.rs",
        "crates/dotaoss_world/src/game/systems/rouse.rs",
        "crates/dotaoss_world/src/game/systems/spell_strike.rs",
        "crates/dotaoss_world/src/game/systems/strike.rs",
    }),
    "FOLD": frozenset({
        "crates/dotaoss_core/src/creep_stats.rs",
        "crates/dotaoss_world/src/game/components/stats.rs",
        "crates/dotaoss_world/src/game/dirty_stats.rs",
        "crates/dotaoss_world/src/game/stat_overlays.rs",
        "crates/dotaoss_world/src/game/systems/stats/flags.rs",
        "crates/dotaoss_world/src/game/systems/stats/fold.rs",
        "crates/dotaoss_world/src/game/systems/stats/mod.rs",
        "crates/dotaoss_world/src/game/systems/stats/speed.rs",
        "crates/dotaoss_world/src/game/systems/stats/tests.rs",
    }),
    "ORDER": frozenset({
        "crates/dotaoss_core/src/ability.rs",
        "crates/dotaoss_core/src/ability_charges.rs",
        "crates/dotaoss_core/src/ability_draft.rs",
        "crates/dotaoss_core/src/ability_draft_data.rs",
        "crates/dotaoss_core/src/ability_queries.rs",
        "crates/dotaoss_core/src/admission.rs",
        "crates/dotaoss_core/src/admission/batch.rs",
        "crates/dotaoss_core/src/admission/inventory.rs",
        "crates/dotaoss_core/src/admission/objective.rs",
        "crates/dotaoss_core/src/admission/pending.rs",
        "crates/dotaoss_core/src/admission/purchase.rs",
        "crates/dotaoss_core/src/admission/readiness.rs",
        "crates/dotaoss_core/src/admission/rules.rs",
        "crates/dotaoss_core/src/admission/targeting.rs",
        "crates/dotaoss_core/src/admission/tests.rs",
        "crates/dotaoss_core/src/buyback.rs",
        "crates/dotaoss_core/src/captains_mode.rs",
        "crates/dotaoss_core/src/cast_plan.rs",
        "crates/dotaoss_core/src/cast_rule.rs",
        "crates/dotaoss_core/src/charges.rs",
        "crates/dotaoss_core/src/descriptors.rs",
        "crates/dotaoss_core/src/descriptors/tests.rs",
        "crates/dotaoss_core/src/facing_policy.rs",
        "crates/dotaoss_core/src/facing_policy_data.rs",
        "crates/dotaoss_core/src/order_controls.rs",
        "crates/dotaoss_core/src/order_rules.rs",
        "crates/dotaoss_core/src/rank.rs",
        "crates/dotaoss_core/src/standing.rs",
        "crates/dotaoss_world/src/game/ability_draft.rs",
        "crates/dotaoss_world/src/game/admission/apply.rs",
        "crates/dotaoss_world/src/game/admission/checks.rs",
        "crates/dotaoss_world/src/game/admission/mod.rs",
        "crates/dotaoss_world/src/game/admission/proofs.rs",
        "crates/dotaoss_world/src/game/admission/resolve.rs",
        "crates/dotaoss_world/src/game/admission/token.rs",
        "crates/dotaoss_world/src/game/admission/trusted.rs",
        "crates/dotaoss_world/src/game/book_order.rs",
        "crates/dotaoss_world/src/game/components/abilities.rs",
        "crates/dotaoss_world/src/game/components/action.rs",
        "crates/dotaoss_world/src/game/components/buyback.rs",
        "crates/dotaoss_world/src/game/components/casting.rs",
        "crates/dotaoss_world/src/game/components/def.rs",
        "crates/dotaoss_world/src/game/components/orders.rs",
        "crates/dotaoss_world/src/game/components/target.rs",
        "crates/dotaoss_world/src/game/config/ability.rs",
        "crates/dotaoss_world/src/game/delay.rs",
        "crates/dotaoss_world/src/game/match_world.rs",
        "crates/dotaoss_world/src/game/specialist.rs",
        "crates/dotaoss_world/src/game/systems/ability_charges.rs",
        "crates/dotaoss_world/src/game/systems/actions.rs",
        "crates/dotaoss_world/src/game/systems/buyback.rs",
        "crates/dotaoss_world/src/game/systems/cast.rs",
        "crates/dotaoss_world/src/game/systems/cast_admission.rs",
        "crates/dotaoss_world/src/game/systems/cast_helpers.rs",
        "crates/dotaoss_world/src/game/systems/cast_resolve.rs",
        "crates/dotaoss_world/src/game/systems/cast_rule.rs",
        "crates/dotaoss_world/src/game/systems/cast_settle.rs",
        "crates/dotaoss_world/src/game/systems/control.rs",
        "crates/dotaoss_world/src/game/systems/illusion.rs",
        "crates/dotaoss_world/src/game/systems/queue.rs",
        "crates/dotaoss_world/src/game/systems/spell.rs",
        "crates/dotaoss_world/src/game/systems/spell_block.rs",
        "crates/dotaoss_world/src/game/systems/spell_call.rs",
        "crates/dotaoss_world/src/game/systems/spell_ricochet.rs",
        "crates/dotaoss_world/src/game/systems/spell_tick.rs",
        "crates/dotaoss_world/src/game/systems/spell_zone.rs",
        "crates/dotaoss_world/src/game/systems/target.rs",
    }),
    "MOTION": frozenset({
        "crates/dotaoss_core/src/base_blocker.rs",
        "crates/dotaoss_core/src/clear_space.rs",
        "crates/dotaoss_core/src/forced_movement.rs",
        "crates/dotaoss_core/src/hero_hulls.rs",
        "crates/dotaoss_core/src/motion.rs",
        "crates/dotaoss_core/src/move_speed.rs",
        "crates/dotaoss_core/src/movement.rs",
        "crates/dotaoss_core/src/progress.rs",
        "crates/dotaoss_core/src/tactics.rs",
        "crates/dotaoss_core/src/terrain.rs",
        "crates/dotaoss_core/src/tree_index.rs",
        "crates/dotaoss_world/src/game/bodies.rs",
        "crates/dotaoss_world/src/game/clearance.rs",
        "crates/dotaoss_world/src/game/components/area_wave.rs",
        "crates/dotaoss_world/src/game/components/bouncer.rs",
        "crates/dotaoss_world/src/game/components/contacts.rs",
        "crates/dotaoss_world/src/game/components/ground_wave.rs",
        "crates/dotaoss_world/src/game/components/movement.rs",
        "crates/dotaoss_world/src/game/components/projectile.rs",
        "crates/dotaoss_world/src/game/components/pulser.rs",
        "crates/dotaoss_world/src/game/components/push.rs",
        "crates/dotaoss_world/src/game/components/requiem_line.rs",
        "crates/dotaoss_world/src/game/components/searing_swoop.rs",
        "crates/dotaoss_world/src/game/components/spell_zone.rs",
        "crates/dotaoss_world/src/game/components/tracking.rs",
        "crates/dotaoss_world/src/game/components/transform.rs",
        "crates/dotaoss_world/src/game/drift.rs",
        "crates/dotaoss_world/src/game/forest.rs",
        "crates/dotaoss_world/src/game/ground.rs",
        "crates/dotaoss_world/src/game/path.rs",
        "crates/dotaoss_world/src/game/stretch.rs",
        "crates/dotaoss_world/src/game/systems/area_wave.rs",
        "crates/dotaoss_world/src/game/systems/cadence.rs",
        "crates/dotaoss_world/src/game/systems/forced.rs",
        "crates/dotaoss_world/src/game/systems/ground.rs",
        "crates/dotaoss_world/src/game/systems/ground_wave.rs",
        "crates/dotaoss_world/src/game/systems/jumps.rs",
        "crates/dotaoss_world/src/game/systems/missile.rs",
        "crates/dotaoss_world/src/game/systems/searing_swoop.rs",
        "crates/dotaoss_world/src/game/systems/teleport.rs",
        "crates/dotaoss_world/src/game/systems/throe.rs",
        "crates/dotaoss_world/src/game/systems/tracking.rs",
        "crates/dotaoss_world/src/game/systems/trees.rs",
        "crates/dotaoss_world/src/game/systems/twin_gate.rs",
        "crates/dotaoss_world/src/game/systems/walk.rs",
        "crates/dotaoss_world/src/game/project/zone.rs",
        "crates/dotaoss_world/src/game/project/missile.rs",
        "crates/dotaoss_world/src/game/project/motion.rs",
    }),
    "MAP": frozenset({
        "crates/dotaoss_core/src/ability_neutral.rs",
        "crates/dotaoss_core/src/camp.rs",
        "crates/dotaoss_core/src/camp_roster_data.rs",
        "crates/dotaoss_core/src/catalogue.rs",
        "crates/dotaoss_core/src/creep_data.rs",
        "crates/dotaoss_core/src/growth_clock.rs",
        "crates/dotaoss_core/src/lair.rs",
        "crates/dotaoss_core/src/lotus.rs",
        "crates/dotaoss_core/src/map.rs",
        "crates/dotaoss_core/src/map/demo_map.rs",
        "crates/dotaoss_core/src/map/dota_map.rs",
        "crates/dotaoss_core/src/map/terrain.rs",
        "crates/dotaoss_core/src/map_data.rs",
        "crates/dotaoss_core/src/match_info.rs",
        "crates/dotaoss_core/src/neutral_data.rs",
        "crates/dotaoss_core/src/neutral_stats.rs",
        "crates/dotaoss_core/src/objective.rs",
        "crates/dotaoss_core/src/raised_units.rs",
        "crates/dotaoss_core/src/roshan.rs",
        "crates/dotaoss_core/src/roshan_data.rs",
        "crates/dotaoss_core/src/roster.rs",
        "crates/dotaoss_core/src/rules.rs",
        "crates/dotaoss_core/src/rune.rs",
        "crates/dotaoss_core/src/scan.rs",
        "crates/dotaoss_core/src/text.rs",
        "crates/dotaoss_core/src/time_of_day.rs",
        "crates/dotaoss_core/src/unit_data.rs",
        "crates/dotaoss_core/src/unit_definition.rs",
        "crates/dotaoss_core/src/unit_neutral.rs",
        "crates/dotaoss_core/src/wave.rs",
        "crates/dotaoss_world/src/chat.rs",
        "crates/dotaoss_world/src/draft.rs",
        "crates/dotaoss_world/src/game/components/ai.rs",
        "crates/dotaoss_world/src/game/components/expiry.rs",
        "crates/dotaoss_world/src/game/components/glyph.rs",
        "crates/dotaoss_world/src/game/components/lair.rs",
        "crates/dotaoss_world/src/game/components/objective.rs",
        "crates/dotaoss_world/src/game/components/rune.rs",
        "crates/dotaoss_world/src/game/components/scan.rs",
        "crates/dotaoss_world/src/game/components/wave5a.rs",
        "crates/dotaoss_world/src/game/config/economy_event.rs",
        "crates/dotaoss_world/src/game/config/match_config.rs",
        "crates/dotaoss_world/src/game/config/mod.rs",
        "crates/dotaoss_world/src/game/config/place.rs",
        "crates/dotaoss_world/src/game/config/secrets.rs",
        "crates/dotaoss_world/src/game/config/spawn_modifier.rs",
        "crates/dotaoss_world/src/game/systems/backdoor.rs",
        "crates/dotaoss_world/src/game/systems/cheats.rs",
        "crates/dotaoss_world/src/game/systems/demo.rs",
        "crates/dotaoss_world/src/game/systems/glyph.rs",
        "crates/dotaoss_world/src/game/systems/jungle.rs",
        "crates/dotaoss_world/src/game/systems/lair.rs",
        "crates/dotaoss_world/src/game/systems/lane_ai.rs",
        "crates/dotaoss_world/src/game/systems/lotus.rs",
        "crates/dotaoss_world/src/game/systems/migration.rs",
        "crates/dotaoss_world/src/game/systems/neutral_cast.rs",
        "crates/dotaoss_world/src/game/systems/neutral_crafting.rs",
        "crates/dotaoss_world/src/game/systems/objective.rs",
        "crates/dotaoss_world/src/game/systems/rune.rs",
        "crates/dotaoss_world/src/game/systems/scan.rs",
        "crates/dotaoss_world/src/game/systems/shrine.rs",
        "crates/dotaoss_world/src/game/systems/spawn.rs",
        "crates/dotaoss_world/src/game/systems/tormentor.rs",
        "crates/dotaoss_world/src/game/systems/wave.rs",
        "crates/dotaoss_world/src/game/world.rs",
        "crates/dotaoss_world/src/lobby.rs",
        "crates/dotaoss_world/src/local.rs",
        "crates/dotaoss_world/src/local/lobby.rs",
        "crates/dotaoss_world/src/pause.rs",
        "crates/dotaoss_world/src/session.rs",
    }),
}

_FILE_TO_SHARED_LANE: dict[str, str] = {
    path: lane for lane, files in SHARED_LANE_FILES.items() for path in files
}
_ENGINE_SITE_PATH_RE = re.compile(r"(?:crates|tools)/[A-Za-z0-9_./-]+\.[A-Za-z0-9_]+")
_HERO_PATH_RE = re.compile(
    r"(?:^|/)heroes/([a-z_]+)/|(?:^|/)(?:systems|components|kit_calls)/([a-z_]+)\.rs$"
)
_KIT_CRATE_RE = re.compile(r"^crates/kits/dotaoss_kit(\d{2})/")
_KIT_CRATE_SRC_RE = re.compile(r"^crates/kits/dotaoss_kit(\d{2})/src/(.+)$")

APPEND_ONLY_REGISTRIES = (
    "crates/dotaoss_proto/registry/ids.txt",
    "crates/dotaoss_proto/registry/rust-names.txt",
    "crates/dotaoss_proto/registry/wire.txt",
    "crates/dotaoss_proto/registry/wire-revisions.txt",
)

_WIRE_REV_LINE_RE = re.compile(r"^(\d+)\.(\d+)\s+([0-9a-f]{64})\s+([0-9a-f]{64})$")
_WIRE_REV_CURRENT_RE = re.compile(
    r"pub\s+const\s+CURRENT\s*:\s*Self\s*=\s*Self\s*\{\s*epoch\s*:\s*(\d+)\s*,\s*minor\s*:\s*(\d+)\s*,?\s*\}\s*;"
)

_IGNORE_PV3_RE = re.compile(r'^\s*#\[[^\]]*\bignore\s*=\s*"pv3 RED:')
_FN_RE = re.compile(r"^\s*(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?fn\s+([A-Za-z_][A-Za-z0-9_]*)\s*\(")
_ATTR_OR_BLANK_RE = re.compile(r"^\s*(?:#\[|//|$)")
_SHOULD_PANIC_RE = re.compile(r"#\[(?:[^\]]*[\[(,\s:])?should_panic\b", re.S)
_ANY_IGNORE_RE = re.compile(r"#\[(?:[^\]]*[\[(,\s:])?ignore(?:\s*=|\s*[\]),])", re.S)
_IDS_ENTRY_RE = re.compile(r"^([a-z_]+)\s+(\d+)\b")
_WIRE_ENTRY_RE = re.compile(r"^(field|variant|element)\s+([A-Za-z0-9_:]+)\s+(\d+)\b")
_WIRE_NEWTYPE_RE = re.compile(r"^newtype\s+([A-Za-z0-9_:]+)\b")
_IDS_KINDS = frozenset({"hero", "ability", "item", "effect", "neutral", "unit", "reject"})
_TEST_OK_RE = re.compile(r"^test\s+([A-Za-z0-9_:]+)\s+\.\.\.\s+ok\s*$")


@dataclass(frozen=True)
class TestFnInfo:
    name: str
    fn_line: int
    attrs: str
    body: str
    has_ignore: bool
    has_should_panic: bool


def load_ledger(path: Path) -> list[dict[str, str]]:
    with path.open("r", encoding="utf-8", newline="") as fh:
        reader = csv.DictReader(fh, delimiter="\t")
        if reader.fieldnames != LEDGER_COLUMNS:
            raise ValueError(
                f"{path}: unexpected header {reader.fieldnames!r}, expected {LEDGER_COLUMNS!r}"
            )
        return [dict(row) for row in reader]


def save_ledger(path: Path, rows: list[dict[str, str]]) -> None:
    tmp = path.with_name(f".{path.name}.tmp")
    with tmp.open("w", encoding="utf-8", newline="") as fh:
        writer = csv.DictWriter(fh, fieldnames=LEDGER_COLUMNS, delimiter="\t", lineterminator="\n")
        writer.writeheader()
        for row in rows:
            writer.writerow({k: row[k] for k in LEDGER_COLUMNS})
    tmp.replace(path)


def _strip_rust_comments_keep_strings(text: str) -> str:
    """Strips `//` and nested `/* ... */` comments while preserving string literals and newlines."""
    out: list[str] = []
    i = 0
    n = len(text)
    while i < n:
        ch = text[i]
        if ch == "/" and i + 1 < n and text[i + 1] == "/":
            while i < n and text[i] != "\n":
                out.append(" ")
                i += 1
            continue
        if ch == "/" and i + 1 < n and text[i + 1] == "*":
            depth = 1
            out.append("  ")
            i += 2
            while i < n and depth > 0:
                if text[i] == "/" and i + 1 < n and text[i + 1] == "*":
                    depth += 1
                    out.append("  ")
                    i += 2
                elif text[i] == "*" and i + 1 < n and text[i + 1] == "/":
                    depth -= 1
                    out.append("  ")
                    i += 2
                else:
                    out.append("\n" if text[i] == "\n" else " ")
                    i += 1
            continue
        if ch in ("r", "b") and (i == 0 or not (text[i - 1].isalnum() or text[i - 1] == "_")):
            j = i + 1 if ch == "r" else (i + 2 if i + 1 < n and text[i + 1] == "r" else -1)
            if j > 0:
                hashes = 0
                while j < n and text[j] == "#":
                    hashes += 1
                    j += 1
                if j < n and text[j] == '"':
                    end_delim = '"' + ("#" * hashes)
                    end = text.find(end_delim, j + 1)
                    if end == -1:
                        out.append(text[i:])
                        break
                    out.append(text[i : end + len(end_delim)])
                    i = end + len(end_delim)
                    continue
        if ch == '"':
            start = i
            i += 1
            while i < n:
                if text[i] == "\\" and i + 1 < n:
                    i += 2
                elif text[i] == '"':
                    i += 1
                    break
                else:
                    i += 1
            out.append(text[start:i])
            continue
        out.append(ch)
        i += 1
    return "".join(out)


def _extract_brace_body(text: str, open_brace_idx: int) -> str:
    """Extracts balanced `{ ... }` body starting at `open_brace_idx`, ignoring comments/strings."""
    i = open_brace_idx
    n = len(text)
    depth = 0
    while i < n:
        ch = text[i]
        if ch == "/" and i + 1 < n and text[i + 1] == "/":
            nl = text.find("\n", i)
            i = n if nl < 0 else nl + 1
            continue
        if ch == "/" and i + 1 < n and text[i + 1] == "*":
            cd = 1
            i += 2
            while i < n and cd > 0:
                if text[i] == "/" and i + 1 < n and text[i + 1] == "*":
                    cd += 1
                    i += 2
                elif text[i] == "*" and i + 1 < n and text[i + 1] == "/":
                    cd -= 1
                    i += 2
                else:
                    i += 1
            continue
        if ch in ("r", "b") and (i == 0 or not (text[i - 1].isalnum() or text[i - 1] == "_")):
            j = i + 1 if ch == "r" else (i + 2 if i + 1 < n and text[i + 1] == "r" else -1)
            if j > 0:
                hashes = 0
                while j < n and text[j] == "#":
                    hashes += 1
                    j += 1
                if j < n and text[j] == '"':
                    end_delim = '"' + ("#" * hashes)
                    end = text.find(end_delim, j + 1)
                    i = n if end < 0 else end + len(end_delim)
                    continue
        if ch == '"':
            i += 1
            while i < n:
                if text[i] == "\\" and i + 1 < n:
                    i += 2
                elif text[i] == '"':
                    i += 1
                    break
                else:
                    i += 1
            continue
        if ch == "'" and i + 1 < n:
            if text[i + 1] == "\\":
                end = text.find("'", i + 2)
                if end != -1 and end - i <= 12:
                    i = end + 1
                    continue
            elif i + 2 < n and text[i + 2] == "'":
                i += 3
                continue
        if ch == "{":
            depth += 1
        elif ch == "}":
            depth -= 1
            if depth == 0:
                return text[open_brace_idx : i + 1]
        i += 1
    return text[open_brace_idx:]


def extract_test_fn_info(text: str, fn_name: str) -> TestFnInfo | None:
    """Locates `fn <fn_name>(` and extracts its preceding outer attributes and balanced body."""
    lines = text.splitlines(keepends=True)
    fn_pat = re.compile(rf"^\s*(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?fn\s+{re.escape(fn_name)}\s*\(")
    offset = 0
    for lineno, line in enumerate(lines):
        if fn_pat.match(line):
            # Walk backwards across blank lines, comments (including `/// ...;`), and outer
            # attributes (single-line or multi-line `#[...]`). Stop at any preceding code line.
            attr_lines: list[str] = []
            k = lineno - 1
            in_multiline_attr = False
            in_block_comment = False
            while k >= 0:
                raw = lines[k]
                stripped = raw.strip()
                if in_block_comment:
                    if "/*" in stripped:
                        in_block_comment = False
                    k -= 1
                    continue
                if in_multiline_attr:
                    attr_lines.append(raw)
                    if "#[" in stripped:
                        in_multiline_attr = False
                    k -= 1
                    continue
                if not stripped or stripped.startswith("//"):
                    k -= 1
                    continue
                if stripped.endswith("*/"):
                    if "/*" not in stripped:
                        in_block_comment = True
                    k -= 1
                    continue
                if stripped.startswith("#["):
                    attr_lines.append(raw)
                    k -= 1
                    continue
                if stripped.endswith("]") and not stripped.startswith(("}", ";", "fn ", "let ", "return ")):
                    attr_lines.append(raw)
                    if "#[" not in stripped:
                        in_multiline_attr = True
                    k -= 1
                    continue
                break
            attrs = "".join(reversed(attr_lines))
            attrs_clean = _strip_rust_comments_keep_strings(attrs)
            brace_idx = text.find("{", offset)
            body = _extract_brace_body(text, brace_idx) if brace_idx != -1 else ""
            return TestFnInfo(
                name=fn_name,
                fn_line=lineno + 1,
                attrs=attrs_clean,
                body=body,
                has_ignore=bool(_ANY_IGNORE_RE.search(attrs_clean)),
                has_should_panic=bool(_SHOULD_PANIC_RE.search(attrs_clean)),
            )
        offset += len(line)
    return None


def scan_ignored_pv3_tests(root: Path) -> dict[tuple[str, str], int]:
    """Scans all of `crates/**/*.rs` for `#[ignore = "pv3 RED:` tests.

    Returns mapping `{(rel_file_path, fn_name): ignore_line_1based}`.
    """
    crates_dir = root / "crates"
    found: dict[tuple[str, str], int] = {}
    if not crates_dir.is_dir():
        return found

    for rs_path in sorted(crates_dir.rglob("*.rs")):
        rel = rs_path.relative_to(root).as_posix()
        lines = rs_path.read_text(encoding="utf-8").splitlines()
        i = 0
        n = len(lines)
        while i < n:
            if _IGNORE_PV3_RE.match(lines[i]):
                ignore_line = i + 1
                j = i + 1
                while j < n and not _FN_RE.match(lines[j]):
                    j += 1
                    if j - i > 20:
                        break
                if j < n:
                    m = _FN_RE.match(lines[j])
                    if m:
                        found[(rel, m.group(1))] = ignore_line
                        i = j + 1
                        continue
            i += 1
    return found


def hero_kit_lane(hero_or_stem: str) -> str | None:
    """Maps an exact hero slug or hero companion file stem to its owning kit lane `K01`..`K10`."""
    return _HERO_TO_KIT.get(hero_or_stem)


def _normalize_site_path(raw: str) -> str:
    mk = _KIT_CRATE_SRC_RE.match(raw)
    if mk:
        return "crates/dotaoss_world/src/game/systems/" + mk.group(2)
    if raw.startswith("crates/dotaoss_sim/src/"):
        return "crates/dotaoss_world/src/" + raw[len("crates/dotaoss_sim/src/") :]
    if raw.startswith("crates/dotaoss_data/src/"):
        return "crates/dotaoss_core/src/" + raw[len("crates/dotaoss_data/src/") :]
    return raw


def check_row_lane_ownership(row: dict[str, str]) -> str | None:
    """Verifies an OPEN ledger row's `wave_id` is valid and matches its fix-site/test ownership."""
    rid = row["id"].strip()
    wave = row["wave_id"].strip()
    if not wave:
        return f"ledger {rid}: OPEN row has empty wave_id"
    if wave not in VALID_OPEN_LANES:
        return f"ledger {rid}: OPEN row has invalid wave_id {wave!r}"

    file_part = row["file:line"].split(":", 1)[0].strip()

    m_site = _ENGINE_SITE_PATH_RE.search(row["engine_site"])
    if m_site is None:
        return f"ledger {rid}: OPEN row for {wave} has no parseable engine_site path: {row['engine_site']!r}"
    raw_site = m_site.group(0)
    norm_site = _normalize_site_path(raw_site)

    if wave in CONV_LANES:
        if not file_part.startswith("crates/dotaoss_dem_convert/"):
            return f"ledger {rid}: {wave} test file must live under crates/dotaoss_dem_convert/, got {file_part}"
        matched_conv = next((lane for lane, pat in CONV_LANE_RULES if pat.search(raw_site)), None)
        if matched_conv != wave:
            return f"ledger {rid}: engine_site {raw_site} belongs to {matched_conv or 'other'}, not {wave}"
        return None

    if wave in KIT_LANES:
        allowed_test_prefixes = (
            "crates/dotaoss_scenarios/tests/",
            "crates/dotaoss_world/",
            "crates/dotaoss_sim/",
            "crates/dotaoss_core/",
        )
        if not file_part.startswith(allowed_test_prefixes):
            return f"ledger {rid}: {wave} test file outside allowed test trees: {file_part}"
        mk = _KIT_CRATE_RE.match(raw_site)
        if mk:
            actual_kit = f"K{mk.group(1)}"
            if actual_kit != wave:
                return f"ledger {rid}: engine_site {raw_site} belongs to {actual_kit}, not {wave}"
            ms = _KIT_CRATE_SRC_RE.match(raw_site)
            if ms:
                stem = Path(ms.group(2)).stem
                stem_kit = hero_kit_lane(stem)
                if stem_kit != wave:
                    return (
                        f"ledger {rid}: engine_site {raw_site} belongs to "
                        f"{stem_kit or 'non-hero'}, not {wave}"
                    )
            return None
        mh = _HERO_PATH_RE.search(norm_site)
        if not mh:
            return f"ledger {rid}: {wave} engine_site {raw_site} is not a hero file"
        stem = mh.group(1) or mh.group(2)
        actual_kit = hero_kit_lane(stem)
        if actual_kit != wave:
            return f"ledger {rid}: engine_site {raw_site} belongs to {actual_kit or 'non-hero'}, not {wave}"
        return None

    if wave in SHARED_LANES:
        if wave == "MAP" and norm_site.startswith("crates/dotaoss_client_sdk/src/"):
            return None
        if norm_site == "crates/dotaoss_world/src/game/project.rs" and wave in (
            "VIEW",
            "EFFECT",
            "MOTION",
            "ITEMS",
        ):
            return None
        actual_owner = _FILE_TO_SHARED_LANE.get(norm_site)
        if actual_owner != wave:
            return f"ledger {rid}: engine_site {raw_site} belongs to {actual_owner or 'other'}, not {wave}"
        return None

    if wave == "WIRE":
        if not norm_site.startswith(
            (
                "crates/dotaoss_proto/",
                "crates/dotaoss_replay/",
                "crates/dotaoss_wire/",
                "crates/dotaoss_client_sdk/",
                "crates/dotaoss_world/",
                "crates/dotaoss_core/",
            )
        ):
            return f"ledger {rid}: WIRE engine_site {raw_site} outside wire-adjacent crates"
        return None

    if wave == "DRAFT":
        if not norm_site.startswith(
            ("crates/dotaoss_server/", "crates/dotaoss_replay/", "crates/dotaoss_world/", "crates/dotaoss_core/")
        ):
            return f"ledger {rid}: DRAFT engine_site {raw_site} outside server/replay/world crates"
        if not file_part.startswith(
            ("crates/dotaoss_testkit/", "crates/dotaoss_server/", "crates/dotaoss_scenarios/")
        ):
            return f"ledger {rid}: DRAFT test file {file_part} outside draft test trees"
        return None

    if wave == "POINTS":
        if not norm_site.startswith(("crates/dotaoss_world/", "crates/dotaoss_core/")):
            return f"ledger {rid}: POINTS engine_site {raw_site} outside world/core crates"
        if not file_part.startswith("crates/dotaoss_scenarios/tests/"):
            return f"ledger {rid}: POINTS test file {file_part} must live under crates/dotaoss_scenarios/tests/"
        return None

    if wave == "BOT":
        if not norm_site.startswith(("crates/dotaoss_bot/", "crates/dotaoss_bot_sdk/")):
            return f"ledger {rid}: BOT engine_site {raw_site} outside bot/bot_sdk crates"
        if not file_part.startswith(("crates/dotaoss_bot/", "crates/dotaoss_bot_sdk/")):
            return f"ledger {rid}: BOT test file {file_part} outside bot/bot_sdk crates"
        return None

    return None


def _fn_line_spans(text: str) -> list[tuple[int, int, str]]:
    """Returns `[(start_line, end_line, fn_name)]` for every function body in Rust source."""
    spans: list[tuple[int, int, str]] = []
    raw_lines = text.splitlines(keepends=True)
    offset = 0
    fn_sig_re = re.compile(
        r"^\s*(?:pub(?:\([^)]*\))?\s+)?(?:const\s+)?(?:unsafe\s+)?(?:async\s+)?fn\s+([A-Za-z_][A-Za-z0-9_]*)\s*(?:<[^>]*>)?\s*\("
    )
    for lineno, line in enumerate(raw_lines):
        m = fn_sig_re.match(line)
        if m:
            # Find the opening `{` of this function body (abort if a `;` terminates a decl first).
            k = offset + m.end()
            n = len(text)
            paren_depth = 1
            while k < n and paren_depth > 0:
                if text[k] == "(":
                    paren_depth += 1
                elif text[k] == ")":
                    paren_depth -= 1
                k += 1
            brace_idx = -1
            sig_paren = 0
            sig_bracket = 0
            while k < n:
                ch = text[k]
                if ch == "(":
                    sig_paren += 1
                elif ch == ")" and sig_paren > 0:
                    sig_paren -= 1
                elif ch == "[":
                    sig_bracket += 1
                elif ch == "]" and sig_bracket > 0:
                    sig_bracket -= 1
                elif ch == "{" and sig_paren == 0 and sig_bracket == 0:
                    brace_idx = k
                    break
                elif ch == ";" and sig_paren == 0 and sig_bracket == 0:
                    break
                k += 1
            if brace_idx != -1:
                body = _extract_brace_body(text, brace_idx)
                start_line = lineno + 1
                end_line = start_line + text[offset : brace_idx + len(body)].count("\n")
                spans.append((start_line, end_line, m.group(1)))
        offset += len(line)
    return spans


def _enclosing_fn_for_line(spans: list[tuple[int, int, str]], line_no: int) -> str | None:
    """Returns the outermost function name containing `line_no`, or `None` if at module scope."""
    for start_line, end_line, name in spans:
        if start_line <= line_no <= end_line:
            return name
    return None


def _scan_expect_dota_bug_in_text(text: str) -> list[tuple[str | None, int, str | None]]:
    """Extracts `(bug_id_or_none, line_no, enclosing_fn)` for every real `expect_dota_bug(...)` call.

    Skips `//` and nested `/* ... */` comments, raw strings, normal string literals, and `fn expect_dota_bug`
    method definitions. Records `bug_id = None` whenever the first argument is NOT a double-quoted string
    literal (e.g., `expect_dota_bug(SOME_CONST, ...)`) so the quirk gate rejects non-literal calls.
    """
    calls: list[tuple[str | None, int, str | None]] = []
    spans = _fn_line_spans(text)
    i = 0
    n = len(text)
    line_no = 1
    prev_ident = ""

    while i < n:
        ch = text[i]
        if ch == "\n":
            line_no += 1
            i += 1
            continue
        if ch == "/" and i + 1 < n and text[i + 1] == "/":
            nl = text.find("\n", i)
            if nl < 0:
                break
            line_no += 1
            i = nl + 1
            continue
        if ch == "/" and i + 1 < n and text[i + 1] == "*":
            depth = 1
            i += 2
            while i < n and depth > 0:
                if text[i] == "\n":
                    line_no += 1
                    i += 1
                elif text[i] == "/" and i + 1 < n and text[i + 1] == "*":
                    depth += 1
                    i += 2
                elif text[i] == "*" and i + 1 < n and text[i + 1] == "/":
                    depth -= 1
                    i += 2
                else:
                    i += 1
            continue
        if ch in ("r", "b") and (i == 0 or not (text[i - 1].isalnum() or text[i - 1] == "_")):
            j = i + 1 if ch == "r" else (i + 2 if i + 1 < n and text[i + 1] == "r" else -1)
            if j > 0:
                hashes = 0
                while j < n and text[j] == "#":
                    hashes += 1
                    j += 1
                if j < n and text[j] == '"':
                    end_delim = '"' + ("#" * hashes)
                    end = text.find(end_delim, j + 1)
                    if end < 0:
                        break
                    line_no += text[i : end + len(end_delim)].count("\n")
                    i = end + len(end_delim)
                    prev_ident = ""
                    continue
        if ch == '"':
            i += 1
            while i < n:
                if text[i] == "\\" and i + 1 < n:
                    if text[i + 1] == "\n":
                        line_no += 1
                    i += 2
                elif text[i] == '"':
                    i += 1
                    break
                else:
                    if text[i] == "\n":
                        line_no += 1
                    i += 1
            prev_ident = ""
            continue
        if ch.isalpha() or ch == "_":
            start = i
            while i < n and (text[i].isalnum() or text[i] == "_"):
                i += 1
            ident = text[start:i]
            if ident == "expect_dota_bug" and prev_ident != "fn":
                call_line = line_no
                enclosing = _enclosing_fn_for_line(spans, call_line)
                k = i
                while k < n and text[k].isspace():
                    k += 1
                if k < n and text[k] == "(":
                    k += 1
                    while k < n:
                        if text[k].isspace():
                            k += 1
                        elif text[k] == "/" and k + 1 < n and text[k + 1] == "/":
                            nl = text.find("\n", k)
                            k = n if nl < 0 else nl + 1
                        else:
                            break
                    if k < n and text[k] == '"':
                        k += 1
                        buf: list[str] = []
                        while k < n and text[k] != '"':
                            if text[k] == "\\" and k + 1 < n:
                                buf.append(text[k + 1])
                                k += 2
                            else:
                                buf.append(text[k])
                                k += 1
                        if k < n and text[k] == '"':
                            calls.append(("".join(buf), call_line, enclosing))
                        else:
                            calls.append((None, call_line, enclosing))
                    else:
                        calls.append((None, call_line, enclosing))
            prev_ident = ident
            continue
        if not ch.isspace():
            prev_ident = ""
        i += 1
    return calls


def scan_expect_dota_bug_calls(root: Path) -> list[tuple[str | None, str, int, str | None]]:
    """Scans all of `crates/**/*.rs` (excluding testkit's own implementation) for `expect_dota_bug(...)` calls."""
    crates_dir = root / "crates"
    if not crates_dir.is_dir():
        return []
    found: list[tuple[str | None, str, int, str | None]] = []
    for rs_path in sorted(crates_dir.rglob("*.rs")):
        rel = rs_path.relative_to(root).as_posix()
        if rel.startswith("crates/dotaoss_testkit/src/"):
            continue
        text = rs_path.read_text(encoding="utf-8")
        if "expect_dota_bug" not in text:
            continue
        for bug_id, call_line, enclosing in _scan_expect_dota_bug_in_text(text):
            found.append((bug_id, rel, call_line, enclosing))
    return found


def _quirk_tests(quirks_path: Path) -> set[tuple[str, str]]:
    """Returns the `(scenario_file, test_fn)` of every row of the quirk registry."""
    if not quirks_path.exists():
        return set()
    with quirks_path.open("r", encoding="utf-8", newline="") as fh:
        return {
            ((row.get("scenario_file") or "").strip(), (row.get("test_fn") or "").strip())
            for row in csv.DictReader(fh, delimiter="\t")
        }


def check_quirks_registry(
    root: Path, quirks_path: Path, *, enforce_unregistered: bool = True
) -> list[str]:
    problems: list[str] = []
    seen_entries: set[tuple[str, str, str]] = set()
    registered_by_id: dict[str, set[tuple[str, str]]] = {}
    if quirks_path.exists():
        with quirks_path.open("r", encoding="utf-8", newline="") as fh:
            reader = csv.DictReader(fh, delimiter="\t")
            for idx, row in enumerate(reader, start=2):
                bug_id = (row.get("bug_id") or "").strip()
                rel = (row.get("scenario_file") or "").strip()
                fn_name = (row.get("test_fn") or "").strip()
                if not bug_id or not rel or not fn_name:
                    problems.append(f"{quirks_path.name}:{idx}: missing bug_id/scenario_file/test_fn")
                    continue
                entry_key = (bug_id, rel, fn_name)
                if entry_key in seen_entries:
                    problems.append(
                        f"{quirks_path.name}:{idx}: duplicate quirk registration "
                        f"({bug_id!r}, {rel}, {fn_name})"
                    )
                seen_entries.add(entry_key)
                registered_by_id.setdefault(bug_id, set()).add((rel, fn_name))
                target = root / rel
                if not target.is_file():
                    problems.append(f"{quirks_path.name}:{idx}: missing scenario file {rel}")
                    continue
                text = target.read_text(encoding="utf-8")
                info = extract_test_fn_info(text, fn_name)
                if info is None:
                    problems.append(f"{quirks_path.name}:{idx}: test fn {fn_name!r} not found in {rel}")
                    continue
                if info.has_ignore:
                    problems.append(f"{quirks_path.name}:{idx}: quirk test {fn_name} in {rel} is still #[ignore]d")
                if info.has_should_panic:
                    problems.append(
                        f"{quirks_path.name}:{idx}: quirk test {fn_name} in {rel} must not use #[should_panic]"
                    )
                body_code = _strip_rust_comments_keep_strings(info.body)
                bug_call_re = re.compile(rf'\bexpect_dota_bug\s*\(\s*"{re.escape(bug_id)}"', re.S)
                if not bug_call_re.search(body_code):
                    problems.append(
                        f"{quirks_path.name}:{idx}: quirk test {fn_name} in {rel} must call "
                        f'expect_dota_bug("{bug_id}", ...) inside its body'
                    )

    if enforce_unregistered:
        for bug_id, rel, call_line, enclosing in scan_expect_dota_bug_calls(root):
            if bug_id is None:
                problems.append(
                    f"non-string-literal expect_dota_bug(...) argument at {rel}:{call_line} "
                    f"(first argument must be a registered string literal)"
                )
            elif bug_id not in registered_by_id:
                problems.append(
                    f"unregistered expect_dota_bug({bug_id!r}) at {rel}:{call_line} "
                    f"not present in {quirks_path.name}"
                )
            elif enclosing is None or (rel, enclosing) not in registered_by_id[bug_id]:
                problems.append(
                    f"expect_dota_bug({bug_id!r}) at {rel}:{call_line} "
                    f"(fn {enclosing or '<module>'}) is not registered for that test in {quirks_path.name}"
                )
    return problems


def _collect_server_builder_helpers(
    root: Path, rel_file: str, cache: dict[str, set[str]]
) -> set[str]:
    """Finds helper function names in scope of `rel_file` that construct or wrap a `TestServer`."""
    if rel_file in cache:
        return cache[rel_file]

    src_key = "__scenarios_src__"
    if src_key not in cache:
        src_files: list[Path] = []
        src_dir = root / "crates" / "dotaoss_scenarios" / "src"
        if src_dir.is_dir():
            src_files = sorted(src_dir.rglob("*.rs"))
        cache[src_key] = _extract_server_helpers_from_files(src_files)

    local_files: list[Path] = []
    cur = (root / rel_file).resolve()
    if cur.is_file():
        local_files.append(cur)
    tests_root = (root / "crates" / "dotaoss_scenarios" / "tests").resolve()
    parent = cur.parent
    while parent != parent.parent:
        for mod_name in ("mod.rs", "main.rs"):
            cand = parent / mod_name
            if cand.is_file() and cand not in local_files:
                local_files.append(cand)
        if parent == tests_root:
            break
        parent = parent.parent

    helpers = _extract_server_helpers_from_files(local_files, seed=cache[src_key])
    cache[rel_file] = helpers
    return helpers


def _extract_server_helpers_from_files(
    files: list[Path], *, seed: set[str] | None = None
) -> set[str]:
    fn_bodies: list[tuple[str, str, str]] = []
    for path in files:
        text = path.read_text(encoding="utf-8")
        lines = text.splitlines(keepends=True)
        spans = _fn_line_spans(text)
        for start, end, name in spans:
            snippet = "".join(lines[start - 1 : end])
            brace_idx = snippet.find("{")
            sig = snippet[:brace_idx] if brace_idx != -1 else snippet
            body = snippet[brace_idx:] if brace_idx != -1 else ""
            fn_bodies.append((name, sig, _strip_rust_comments_keep_strings(body)))

    helpers: set[str] = set(seed or ())
    changed = True
    while changed:
        changed = False
        pat = (
            re.compile(r"\b(?:" + "|".join(re.escape(h) for h in sorted(helpers)) + r")\s*\(")
            if helpers
            else None
        )
        for name, sig, code in fn_bodies:
            if name in helpers:
                continue
            if _LIVE_SERVER_IDENT_RE.search(sig) or _LIVE_SERVER_IDENT_RE.search(code):
                helpers.add(name)
                changed = True
            elif pat is not None and pat.search(code):
                helpers.add(name)
                changed = True
    return helpers


def _test_starts_live_server(
    root: Path, rel_file: str, body: str, server_helper_cache: dict[str, set[str]]
) -> bool:
    """Returns True iff the test lives under `dotaoss_scenarios/tests/` and starts a `TestServer`."""
    if not rel_file.startswith("crates/dotaoss_scenarios/tests/"):
        return False
    code = _strip_rust_comments_keep_strings(body)
    if _LIVE_SERVER_IDENT_RE.search(code):
        return True
    helpers = _collect_server_builder_helpers(root, rel_file, server_helper_cache)
    if not helpers:
        return False
    pat = re.compile(r"\b(?:" + "|".join(re.escape(h) for h in sorted(helpers)) + r")\s*\(")
    return bool(pat.search(code))


def cmd_check(
    root: Path,
    ledger_path: Path,
    quirks_path: Path,
    *,
    enforce_unregistered_quirks: bool = True,
) -> int:
    rows = load_ledger(ledger_path)
    problems: list[str] = []
    seen_ids: set[str] = set()
    open_keys: dict[tuple[str, str], dict[str, str]] = {}
    file_cache: dict[str, str] = {}
    server_helper_cache: dict[str, set[str]] = {}
    quirk_tests = _quirk_tests(quirks_path)
    closed_count = 0

    for idx, row in enumerate(rows, start=2):
        rid = row["id"].strip()
        if not rid:
            problems.append(f"ledger line {idx}: empty id")
            continue
        if rid in seen_ids:
            problems.append(f"ledger line {idx}: duplicate id {rid}")
        seen_ids.add(rid)

        status = row["status"].strip()
        if status not in VALID_STATUSES:
            problems.append(f"ledger {rid}: invalid status {status!r}")
        verdict = row["final_verdict"].strip()
        if verdict not in VALID_VERDICTS:
            problems.append(f"ledger {rid}: invalid final_verdict {verdict!r}")

        file_part = row["file:line"].split(":", 1)[0].strip()
        fn_name = row["test_fn"].strip()
        target_path = root / file_part
        if not target_path.is_file():
            problems.append(f"ledger {rid}: scenario file does not exist: {file_part}")
            continue

        info: TestFnInfo | None = None
        if status == "OPEN":
            owner_err = check_row_lane_ownership(row)
            if owner_err is not None:
                problems.append(owner_err)
            for site_path in _ENGINE_SITE_PATH_RE.findall(row["engine_site"]):
                if not (root / site_path).is_file():
                    problems.append(
                        f"ledger {rid}: OPEN engine_site file does not exist: {site_path}"
                    )
            key = (file_part, fn_name)
            if key in open_keys:
                problems.append(f"ledger {rid}: duplicate OPEN entry for {file_part}::{fn_name}")
            open_keys[key] = row
        elif status == "CLOSED":
            closed_count += 1
            if not row["closed_by"].strip() or row["closed_by"].strip() == "-":
                problems.append(f"ledger {rid}: CLOSED row must record non-empty closed_by")
            text = file_cache.get(file_part)
            if text is None:
                text = target_path.read_text(encoding="utf-8")
                file_cache[file_part] = text
            info = extract_test_fn_info(text, fn_name)
            if info is None:
                problems.append(f"ledger {rid}: CLOSED test fn {fn_name!r} not found in {file_part}")
            else:
                if info.has_ignore:
                    problems.append(f"ledger {rid}: CLOSED test fn {fn_name!r} in {file_part} is still #[ignore]d")
                if info.has_should_panic:
                    problems.append(
                        f"ledger {rid}: CLOSED test fn {fn_name!r} in {file_part} must not use #[should_panic]"
                    )
                if row["evidence_kind"].strip() == "clean_rule":
                    clean_rule = f"ledger {rid}: clean_rule test {fn_name!r} in {file_part}"
                    if not _scan_expect_dota_bug_in_text(info.body):
                        problems.append(f"{clean_rule} never calls expect_dota_bug(...)")
                    if (file_part, fn_name) not in quirk_tests:
                        problems.append(f"{clean_rule} has no row in {quirks_path.name}")

        if _R4_OR_LATER_RE.match(rid):
            ev_kind = row["evidence_kind"].strip()
            if ev_kind not in VALID_R4_EVIDENCE_KINDS:
                problems.append(
                    f"ledger {rid}: invalid evidence_kind {ev_kind!r} "
                    f"(expected one of {sorted(VALID_R4_EVIDENCE_KINDS)})"
                )
            elif ev_kind == "live_7029":
                if info is None:
                    text = file_cache.get(file_part)
                    if text is None:
                        text = target_path.read_text(encoding="utf-8")
                        file_cache[file_part] = text
                    info = extract_test_fn_info(text, fn_name)
                if info is None:
                    problems.append(
                        f"ledger {rid}: live_7029 test fn {fn_name!r} not found in {file_part}"
                    )
                elif not _test_starts_live_server(root, file_part, info.body, server_helper_cache):
                    problems.append(
                        f"ledger {rid}: evidence_kind='live_7029' requires a TestServer scenario "
                        f"test, but {file_part}::{fn_name} starts no TestServer"
                    )

    tree_ignored = scan_ignored_pv3_tests(root)
    tree_keys = set(tree_ignored)
    ledger_keys = set(open_keys)

    for file_part, fn_name in sorted(tree_keys - ledger_keys):
        line_no = tree_ignored[(file_part, fn_name)]
        problems.append(f"tree has #[ignore = \"pv3 RED:\"] not OPEN in ledger: {file_part}:{line_no}::{fn_name}")
    for file_part, fn_name in sorted(ledger_keys - tree_keys):
        rid = open_keys[(file_part, fn_name)]["id"]
        problems.append(f"ledger {rid} is OPEN but not #[ignore = \"pv3 RED:\"] in tree: {file_part}::{fn_name}")

    problems.extend(
        check_quirks_registry(root, quirks_path, enforce_unregistered=enforce_unregistered_quirks)
    )

    if problems:
        for p in problems[:50]:
            print(f"red_ledger check: FAIL {p}", file=sys.stderr)
        if len(problems) > 50:
            print(f"red_ledger check: ... and {len(problems) - 50} more", file=sys.stderr)
        return 1

    print(
        f"red_ledger check: OK total={len(rows)} open={len(open_keys)} "
        f"closed={closed_count} tree_ignored={len(tree_keys)}"
    )
    return 0


def remove_ignore_for_tests(rs_path: Path, target_fns: set[str], *, dry_run: bool = False) -> set[str]:
    """Removes `#[ignore = "pv3 RED: ..."]` lines directly preceding `target_fns`."""
    lines = rs_path.read_text(encoding="utf-8").splitlines(keepends=True)
    remove_indices: set[int] = set()
    removed_fns: set[str] = set()

    i = 0
    n = len(lines)
    while i < n:
        if _IGNORE_PV3_RE.match(lines[i]):
            attr_end = i
            while attr_end < n and "]" not in lines[attr_end]:
                attr_end += 1
            j = attr_end + 1
            while j < n and _ATTR_OR_BLANK_RE.match(lines[j]):
                j += 1
            if j < n:
                m = _FN_RE.match(lines[j])
                if m and m.group(1) in target_fns:
                    for k in range(i, attr_end + 1):
                        remove_indices.add(k)
                    removed_fns.add(m.group(1))
                    i = j + 1
                    continue
        i += 1

    if remove_indices and not dry_run:
        new_text = "".join(line for idx, line in enumerate(lines) if idx not in remove_indices)
        rs_path.write_text(new_text, encoding="utf-8")
    return removed_fns


def _scenario_target_for_file(rel_file: str) -> str | None:
    """Maps a `dotaoss_scenarios/tests/...` file path to its Cargo integration test binary name."""
    prefix = "crates/dotaoss_scenarios/tests/"
    if not rel_file.startswith(prefix):
        return None
    sub = rel_file[len(prefix) :]
    if sub.startswith("heroes/"):
        hero_name = sub.split("/", 2)[1].removesuffix(".rs").lower()
        kit = hero_kit_lane(hero_name)
        return f"heroes_{kit.lower()}" if kit is not None else None
    top = sub.split("/", 1)[0]
    if top in {
        "items",
        "neutrals",
        "objectives",
        "movement",
        "combat",
        "interactions",
        "vision",
        "lanes",
        "economy",
        "modes",
        "contracts",
        "oracle",
    }:
        return top
    return None


def load_scenario_targets_by_group(root: Path) -> dict[str, list[tuple[str, list[str]]]]:
    """Loads `dotaoss_scenarios` integration test targets and filters per group from `test_groups.toml`."""
    toml_path = root / "tools" / "test_groups.toml"
    if not toml_path.is_file():
        return {}
    data = tomllib.loads(toml_path.read_text(encoding="utf-8"))
    out: dict[str, list[tuple[str, list[str]]]] = {}
    for group in data.get("group", []):
        name = group.get("name")
        if not isinstance(name, str):
            continue
        entries: list[tuple[str, list[str]]] = []
        for spec in group.get("tests", []):
            if not isinstance(spec, dict):
                continue
            if spec.get("crate") != "dotaoss_scenarios":
                continue
            target = spec.get("target", "")
            if isinstance(target, str) and target.startswith("test:"):
                filters = [str(f) for f in spec.get("filters", [])]
                entries.append((target[len("test:") :], filters))
        if entries:
            out[name] = entries
    return out


def _expected_scenario_test_path(rel_file: str, fn_name: str) -> tuple[str, str] | None:
    """Computes `(full_path, mod_prefix)` for a test function inside `crates/dotaoss_scenarios/tests/`."""
    prefix = "crates/dotaoss_scenarios/tests/"
    if not rel_file.startswith(prefix):
        return None
    sub = rel_file[len(prefix) :]
    if "/" not in sub:
        return (fn_name, "")
    # Drop the top-level target folder (`heroes/`, `combat/`, `items/`, ...); hero shards mount
    # each hero directly at crate root via `#[path = "../heroes/<hero>..."]`.
    rest = sub.split("/", 1)[1]
    if rest.endswith(".rs"):
        rest = rest[:-3]
    if rest == "mod" or rest == "main":
        mod_path = ""
    elif rest.endswith("/mod"):
        mod_path = rest[: -len("/mod")].replace("/", "::")
    else:
        mod_path = rest.replace("/", "::")
    if not mod_path:
        return (fn_name, "")
    return (f"{mod_path}::{fn_name}", f"{mod_path}::")


def _libtest_path_matches(full_path: str, expected_full: str, mod_prefix: str, fn_name: str) -> bool:
    if full_path == expected_full:
        return True
    if mod_prefix and full_path.startswith(mod_prefix) and full_path.rsplit("::", 1)[-1] == fn_name:
        return True
    return False


def find_passing_pending_tests(
    root: Path,
    remaining_open: list[dict[str, str]],
    *,
    base: str = "origin/main",
    profile: str = "test-release",
) -> set[tuple[str, str]]:
    """Runs still-ignored contracts for affected test binaries and returns `(rel_file, fn_name)` that pass."""
    if not remaining_open:
        return set()
    # Select targets dynamically from `tools/test_groups.toml` + `test_groups.py plan --base <base>`.
    plan_proc = subprocess.run(
        [sys.executable, str(root / "tools" / "test_groups.py"), "plan", "--base", base],
        cwd=str(root),
        capture_output=True,
        text=True,
        check=False,
    )
    planned_groups: set[str] = set()
    if plan_proc.returncode == 0:
        for line in plan_proc.stdout.splitlines():
            if line.startswith("groups "):
                planned_groups.update(line[len("groups ") :].split())

    group_targets = load_scenario_targets_by_group(root)
    # `None` filter list means run the whole target binary; non-empty list runs only those filters.
    target_filters: dict[str, list[str] | None] = {}
    for g in planned_groups:
        for tgt, flts in group_targets.get(g, ()):
            if not flts:
                target_filters[tgt] = None
            elif tgt not in target_filters:
                target_filters[tgt] = list(flts)
            elif target_filters[tgt] is not None:
                existing = target_filters[tgt]
                assert existing is not None
                for f in flts:
                    if f not in existing:
                        existing.append(f)

    # Map each target binary to candidate rows with their expected full libtest path.
    by_target: dict[str, list[tuple[str, str, str, str]]] = {}
    for row in remaining_open:
        rel = row["file:line"].split(":", 1)[0].strip()
        fn = row["test_fn"].strip()
        tgt = _scenario_target_for_file(rel)
        if tgt is None:
            continue
        if target_filters and tgt not in target_filters:
            continue
        expected = _expected_scenario_test_path(rel, fn)
        if expected is None:
            continue
        exp_full, mod_prefix = expected
        flts = target_filters.get(tgt)
        if flts and not any(f in exp_full for f in flts):
            continue
        by_target.setdefault(tgt, []).append((rel, fn, exp_full, mod_prefix))

    passing: set[tuple[str, str]] = set()
    for tgt, candidates in sorted(by_target.items()):
        cmd = [
            "cargo",
            "test",
            "--no-fail-fast",
            "--profile",
            profile,
            "-p",
            "dotaoss_scenarios",
            "--test",
            tgt,
            "--",
            "--ignored",
        ]
        flts = target_filters.get(tgt)
        if flts:
            cmd.extend(flts)
        proc = subprocess.run(
            cmd,
            cwd=str(root),
            capture_output=True,
            text=True,
            check=False,
        )
        for line in (proc.stdout + "\n" + proc.stderr).splitlines():
            m = _TEST_OK_RE.match(line.strip())
            if not m:
                continue
            full_path = m.group(1)
            for rel, fn, exp_full, mod_prefix in candidates:
                if _libtest_path_matches(full_path, exp_full, mod_prefix, fn):
                    passing.add((rel, fn))
    return passing


def _close_rows(root: Path, rows: list[dict[str, str]], lane: str | None, *, dry_run: bool) -> list[str]:
    """Takes the ignore marks off the tests of `rows` and closes each row for `lane`, or for its own if `None`.

    Returns the IDs it closed: a row whose test carries no mark stays open.
    """
    by_file: dict[str, list[dict[str, str]]] = {}
    for row in rows:
        by_file.setdefault(row["file:line"].split(":", 1)[0].strip(), []).append(row)
    closed_ids: list[str] = []
    for rel_file, file_rows in sorted(by_file.items()):
        rs_path = root / rel_file
        if not rs_path.is_file():
            raise FileNotFoundError(f"missing file {rel_file}")
        target_fns = {row["test_fn"].strip() for row in file_rows}
        removed = remove_ignore_for_tests(rs_path, target_fns, dry_run=dry_run)
        for row in file_rows:
            if row["test_fn"].strip() in removed:
                row["status"] = "CLOSED"
                row["closed_by"] = lane or row["wave_id"].strip()
                closed_ids.append(row["id"].strip())
    return closed_ids


def cmd_unignore(
    root: Path,
    ledger_path: Path,
    wave: str,
    *,
    include_ids: list[str],
    dry_run: bool,
    run_pending: bool = False,
    base: str = "origin/main",
    profile: str = "test-release",
    pending_finder: Callable[[Path, list[dict[str, str]]], set[tuple[str, str]]] | None = None,
) -> int:
    if wave not in VALID_OPEN_LANES:
        print(
            f"red_ledger unignore: invalid lane/wave {wave!r} "
            f"(expected one of {sorted(VALID_OPEN_LANES)})",
            file=sys.stderr,
        )
        return 2
    rows = load_ledger(ledger_path)
    extra_ids = {s.strip() for s in include_ids if s.strip()}

    direct_rows = [
        r
        for r in rows
        if r["status"].strip() == "OPEN"
        and (r["wave_id"].strip() == wave or r["id"].strip() in extra_ids)
    ]

    try:
        closed_ids = _close_rows(root, direct_rows, wave, dry_run=dry_run)
        if run_pending:
            remaining_open = [r for r in rows if r["status"].strip() == "OPEN"]
            if pending_finder is not None:
                passing_keys = pending_finder(root, remaining_open)
            else:
                passing_keys = find_passing_pending_tests(
                    root, remaining_open, base=base, profile=profile
                )
            bonus_rows = [
                r
                for r in remaining_open
                if (r["file:line"].split(":", 1)[0].strip(), r["test_fn"].strip()) in passing_keys
            ]
            closed_ids.extend(_close_rows(root, bonus_rows, wave, dry_run=dry_run))
    except FileNotFoundError as err:
        print(f"red_ledger unignore: {err}", file=sys.stderr)
        return 1

    if not closed_ids:
        print(f"red_ledger unignore: no OPEN rows matched wave={wave!r}")
        return 0

    if not dry_run:
        save_ledger(ledger_path, rows)

    verb = "would unignore" if dry_run else "unignored"
    print(f"red_ledger unignore: {verb} {len(closed_ids)} rows for wave={wave}: {', '.join(closed_ids[:20])}")
    return 0


def cmd_unignore_ids(root: Path, ledger_path: Path, ids_path: Path, *, dry_run: bool) -> int:
    """Closes exactly the OPEN rows that `ids_path` lists, one ID per line, each for its own lane.

    Writes nothing unless it can close them all.
    """
    try:
        lines = ids_path.read_text(encoding="utf-8").splitlines()
    except (OSError, UnicodeDecodeError) as err:
        print(f"red_ledger unignore: cannot read {ids_path}: {err}", file=sys.stderr)
        return 2
    rows = load_ledger(ledger_path)
    by_id = {row["id"].strip(): row for row in rows}
    listed: dict[str, dict[str, str]] = {}
    problems = [] if lines else ["lists no ids"]
    for number, line in enumerate(lines, start=1):
        row = by_id.get(line)
        if not line.strip():
            problems.append(f"line {number}: empty line")
        elif row is None:
            problems.append(f"line {number}: unknown id {line!r}")
        elif line in listed:
            problems.append(f"line {number}: {line} is listed twice")
        elif row["status"].strip() != "OPEN":
            problems.append(f"line {number}: {line} is {row['status'].strip()}, not OPEN")
        else:
            listed[line] = row
    if problems:
        for problem in problems:
            print(f"red_ledger unignore: {ids_path}: {problem}", file=sys.stderr)
        return 2

    targets = list(listed.values())
    try:
        unmarked = sorted(listed.keys() - _close_rows(root, targets, None, dry_run=True))
    except FileNotFoundError as err:
        print(f"red_ledger unignore: {err}", file=sys.stderr)
        return 1
    if unmarked:
        print(f"red_ledger unignore: no pv3 RED ignore mark on the tests of {', '.join(unmarked)}", file=sys.stderr)
        return 1
    if not dry_run:
        _close_rows(root, targets, None, dry_run=False)
        save_ledger(ledger_path, rows)
    verb = "would unignore" if dry_run else "unignored"
    print(f"red_ledger unignore: {verb} {len(listed)} rows of {ids_path}")
    return 0


def default_claims_path(root: Path) -> Path:
    """Resolves shared claims path via env var, git common dir (worktree-safe), or local fallback."""
    env_override = os.environ.get("DOTAOSS_RED_CLAIMS_FILE", "").strip()
    if env_override:
        return Path(env_override).resolve()
    proc = subprocess.run(
        ["git", "-C", str(root), "rev-parse", "--git-common-dir"],
        capture_output=True,
        text=True,
        check=False,
    )
    if proc.returncode == 0 and proc.stdout.strip():
        common = Path(proc.stdout.strip())
        if not common.is_absolute():
            common = (root / common).resolve()
        return common / "red_ledger_claims.tsv"
    dot_git = root / ".git"
    if dot_git.is_dir():
        return dot_git / "red_ledger_claims.tsv"
    return root / ".red_ledger_claims.tsv"


def normalize_rel_path(raw: str) -> str:
    """Normalizes a repository-relative path without mangling dot-prefixed entries like `.github/`."""
    p = raw.strip().replace("\\", "/")
    while p.startswith("./"):
        p = p[2:]
    while "//" in p:
        p = p.replace("//", "/")
    if p.endswith("/") and len(p) > 1:
        p = p.rstrip("/")
    parts = p.split("/")
    if not p or p.startswith("/") or ".." in parts:
        raise ValueError(f"invalid repository-relative path: {raw!r}")
    return p


def _read_claims_locked(fh: Any) -> list[tuple[str, str]]:
    fh.seek(0)
    claims: list[tuple[str, str]] = []
    for line in fh.read().splitlines():
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        parts = line.split("\t", 1)
        if len(parts) == 2:
            claims.append((parts[0], parts[1]))
    return claims


def _write_claims_locked(fh: Any, claims: list[tuple[str, str]]) -> None:
    fh.seek(0)
    fh.truncate()
    for lane, path in claims:
        fh.write(f"{lane}\t{path}\n")
    fh.flush()


def cmd_claim(
    claims_path: Path,
    lane: str | None,
    target_file: str | None,
    *,
    release: bool,
    list_only: bool,
) -> int:
    claims_path.parent.mkdir(parents=True, exist_ok=True)
    with claims_path.open("a+", encoding="utf-8") as fh:
        fcntl.flock(fh.fileno(), fcntl.LOCK_EX)
        try:
            claims = _read_claims_locked(fh)
            if list_only:
                for owner, path in claims:
                    print(f"{owner}\t{path}")
                return 0
            if not lane:
                print("red_ledger claim: lane is required", file=sys.stderr)
                return 2
            if release:
                norm_target: str | None = None
                if target_file is not None:
                    try:
                        norm_target = normalize_rel_path(target_file)
                    except ValueError as err:
                        print(f"red_ledger claim: {err}", file=sys.stderr)
                        return 2
                kept = [
                    (o, p) for o, p in claims
                    if not (o == lane and (norm_target is None or p == norm_target))
                ]
                removed = len(claims) - len(kept)
                _write_claims_locked(fh, kept)
                print(f"red_ledger claim: released {removed} claim(s) for {lane}")
                return 0
            if not target_file:
                print("red_ledger claim: file path is required", file=sys.stderr)
                return 2
            try:
                norm_file = normalize_rel_path(target_file)
            except ValueError as err:
                print(f"red_ledger claim: {err}", file=sys.stderr)
                return 2
            for owner, path in claims:
                if path == norm_file:
                    if owner == lane:
                        print(f"red_ledger claim: {lane} already owns {norm_file}")
                        return 0
                    print(
                        f"red_ledger claim: COLLISION {norm_file} is already claimed by {owner}",
                        file=sys.stderr,
                    )
                    return 1
            claims.append((lane, norm_file))
            _write_claims_locked(fh, claims)
            print(f"red_ledger claim: {lane} claimed {norm_file}")
            return 0
        finally:
            fcntl.flock(fh.fileno(), fcntl.LOCK_UN)


def parse_registry_entry_id(rel_file: str, line: str) -> tuple[str, str] | None:
    """Extracts a namespaced key `(namespace, id)` from a registry line.

    - `ids.txt`: `<kind> <id> ...` -> `(kind, id)` (e.g. `("hero", "128")`, `("ability", "128")`).
    - `wire.txt`: `field <Type> <n> ...` -> `("field:<Type>", n)`; `variant <Type> <n> ...` ->
      `("variant:<Type>", n)`; `newtype <Type> ...` -> `("newtype", Type)`.
    - Other registries (e.g. `rust-names.txt`): returns `None` (no numeric ID namespace).
    """
    stripped = line.strip()
    if not stripped or stripped.startswith("#"):
        return None
    if rel_file.endswith("wire-revisions.txt"):
        mr = _WIRE_REV_LINE_RE.match(stripped)
        if mr:
            return ("wire_rev", f"{mr.group(1)}.{mr.group(2)}")
        return None
    if rel_file.endswith("wire.txt"):
        mw = _WIRE_ENTRY_RE.match(stripped)
        if mw:
            return (f"{mw.group(1)}:{mw.group(2)}", mw.group(3))
        mn = _WIRE_NEWTYPE_RE.match(stripped)
        if mn:
            return ("newtype", mn.group(1))
        return None
    if rel_file.endswith("ids.txt") or not rel_file:
        mi = _IDS_ENTRY_RE.match(stripped)
        if mi:
            return (mi.group(1), mi.group(2))
    return None


def _parse_claim_spec(spec: str) -> tuple[str, str] | None:
    s = spec.strip()
    if not s:
        return None
    if s.isdigit():
        return ("", s)
    mw = _WIRE_ENTRY_RE.match(s)
    if mw:
        return (f"{mw.group(1)}:{mw.group(2)}", mw.group(3))
    mn = _WIRE_NEWTYPE_RE.match(s)
    if mn:
        return ("newtype", mn.group(1))
    mi = _IDS_ENTRY_RE.match(s)
    if mi:
        return (mi.group(1), mi.group(2))
    return None


def parse_id_claims(text: str, *, lane: str | None = None) -> set[tuple[str, str]]:
    """Parses strict ID claims keyed by `(namespace, id)`; ignores comments and prose.

    Accepted line forms:
      - `<kind> <id>` or `field <Type> <n>` / `variant <Type> <n>` / `newtype <Type>`
      - `<lane>\\t<kind> <id>` or `<lane>\\t<kind>\\t<id>` or `<lane>\\t<id>`
      - `<kind>\\t<id>` (when `<kind>` is a known `ids.txt` kind and no lane filter is active)
      - `<id>` (wildcard namespace `("", id)`)
    """
    claimed: set[tuple[str, str]] = set()
    for raw in text.splitlines():
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        if "\t" in line:
            parts = [p.strip() for p in line.split("\t")]
            if len(parts) >= 3 and parts[1] in _IDS_KINDS and parts[2].isdigit():
                if lane is None or parts[0] == lane:
                    claimed.add((parts[1], parts[2]))
            elif len(parts) == 2:
                col0, col1 = parts
                if col0 in _IDS_KINDS and col1.isdigit() and lane is None:
                    claimed.add((col0, col1))
                else:
                    spec = _parse_claim_spec(col1)
                    if spec is not None and (lane is None or col0 == lane):
                        claimed.add(spec)
        else:
            spec = _parse_claim_spec(line)
            if spec is not None:
                claimed.add(spec)
    return claimed


def _normalize_id_set(raw: set[tuple[str, str]] | set[str]) -> set[tuple[str, str]]:
    norm: set[tuple[str, str]] = set()
    for item in raw:
        if isinstance(item, tuple):
            norm.add(item)
        else:
            parsed = _parse_claim_spec(item)
            if parsed is not None:
                norm.add(parsed)
    return norm


def _format_entry_key(entry: tuple[str, str]) -> str:
    ns, ident = entry
    return f"{ns} {ident}".strip()


_IDS_FULL_RE = re.compile(r"^([a-z_]+)\s+(\d+)\s+(live|retired)\s+(\S+)$")
_RUST_NAME_RE = re.compile(r"^(hero|ability|item|effect)\s+(\S+)(?:\s+(\S+))?$")


def _symbol_freed_by_retirement(
    space: str,
    symbol: str,
    retired_freed_symbols: dict[str, set[str]],
    retired_keys: set[tuple[str, str]],
) -> bool:
    if not symbol or symbol == "-":
        return False
    if symbol in retired_freed_symbols.get(space, set()):
        return True
    suffix = f"_{symbol}"
    return any(
        rsp == space and (rkey.upper() == symbol or rkey.upper().endswith(suffix))
        for rsp, rkey in retired_keys
    )


def _rebound_rust_names(
    rn_del: dict[str, dict[tuple[str, str], str]],
    rn_add: dict[str, dict[tuple[str, str], str]],
    retired_keys: set[tuple[str, str]],
) -> dict[str, set[tuple[str, str]]]:
    rebound_names: dict[str, set[tuple[str, str]]] = {}
    for path, dels in rn_del.items():
        adds = rn_add.get(path, {})
        retired_freed: dict[str, set[str]] = {}
        live_removed: dict[str, set[str]] = {}
        for (sp, key), old_sym in dels.items():
            if not old_sym or old_sym == "-":
                continue
            bucket = retired_freed if (sp, key) in retired_keys else live_removed
            bucket.setdefault(sp, set()).add(old_sym)
        appended_syms: dict[str, set[str]] = {}
        for (sp, key), sym in adds.items():
            if (sp, key) not in dels and sym and sym != "-":
                appended_syms.setdefault(sp, set()).add(sym)
        allowed = {
            pair
            for pair, old_sym in dels.items()
            if pair not in retired_keys
            and (new_sym := adds.get(pair)) is not None
            and new_sym != old_sym
            and _symbol_freed_by_retirement(pair[0], new_sym, retired_freed, retired_keys)
            and new_sym not in live_removed.get(pair[0], set())
            and (old_sym == "-" or old_sym in appended_syms.get(pair[0], set()))
        }
        if allowed:
            rebound_names[path] = allowed
    return rebound_names


def _collect_diff_retirements(
    diff_text: str,
) -> tuple[
    dict[str, set[tuple[str, str, str]]],
    set[tuple[str, str]],
    dict[str, set[tuple[str, str]]],
]:
    """Identifies lawful `live -> retired` transitions in `ids.txt` and matching `rust-names.txt`
    cleanups/rebindings in a unified diff."""
    ids_del: dict[str, set[tuple[str, str, str]]] = {}
    ids_add: dict[str, set[tuple[str, str, str]]] = {}
    rn_del: dict[str, dict[tuple[str, str], str]] = {}
    rn_add: dict[str, dict[tuple[str, str], str]] = {}
    cur_file = ""
    for line in diff_text.splitlines():
        if line.startswith("+++ b/"):
            cur_file = line[len("+++ b/") :].strip()
            continue
        if line.startswith("--- ") or line.startswith("@@ ") or line.startswith("diff --git "):
            continue
        if cur_file.endswith("ids.txt"):
            m = _IDS_FULL_RE.match(line[1:].strip()) if line[:1] in ("-", "+") else None
            if m and line.startswith("-") and m.group(3) == "live":
                ids_del.setdefault(cur_file, set()).add((m.group(1), m.group(2), m.group(4)))
            elif m and line.startswith("+") and m.group(3) == "retired":
                ids_add.setdefault(cur_file, set()).add((m.group(1), m.group(2), m.group(4)))
        elif cur_file.endswith("rust-names.txt") and line[:1] in ("-", "+"):
            mr = _RUST_NAME_RE.match(line[1:].strip())
            if mr and mr.group(2) not in ("strip", "keep", "before"):
                target = rn_del if line.startswith("-") else rn_add
                target.setdefault(cur_file, {})[(mr.group(1), mr.group(2))] = mr.group(3) or ""

    lawful_retirements: dict[str, set[tuple[str, str, str]]] = {}
    retired_keys: set[tuple[str, str]] = set()
    for path, dels in ids_del.items():
        paired = dels & ids_add.get(path, set())
        if paired:
            lawful_retirements[path] = paired
            for sp, _, key in paired:
                retired_keys.add((sp, key))

    return lawful_retirements, retired_keys, _rebound_rust_names(rn_del, rn_add, retired_keys)


def _validate_ids_added_key(
    cur_file: str,
    added: str,
    retired_keys: set[tuple[str, str]],
    existing_keys: set[tuple[str, str]],
    seen_keys: set[tuple[str, str]],
) -> str | None:
    m = _IDS_FULL_RE.match(added)
    if not m:
        return None
    space, key = m.group(1), m.group(4)
    pair = (space, key)
    if pair in retired_keys:
        return f"{cur_file}: renumbered key {space} {key} (retired and re-added under a new id)"
    if pair in existing_keys:
        return f"{cur_file}: appended key {space} {key} already exists in base registry"
    if pair in seen_keys:
        return f"{cur_file}: duplicate appended key {space} {key}"
    seen_keys.add(pair)
    return None


def check_append_only_diff(
    diff_text: str,
    *,
    claimed_ids: set[tuple[str, str]] | set[str] | None = None,
    existing_ids_by_file: dict[str, set[tuple[str, str]] | set[str]] | None = None,
    existing_keys_by_file: dict[str, set[tuple[str, str]]] | None = None,
) -> list[str]:
    """Validates a unified diff on append-only registry files.

    Rejects deleted/modified lines (`-` lines outside `---` header) except lawful `live -> retired`
    transitions on identical `(space, id, key)` rows in `ids.txt` and corresponding retired-key
    removals or non-swapping rebindings in `rust-names.txt`. Rejects duplicate/renumbered keys and
    duplicate namespaced IDs within appended lines or colliding with the base registry, and verifies
    every appended entry is present in `claimed_ids` when provided.
    """
    problems: list[str] = []
    cur_file = ""
    seen_added_by_file: dict[str, set[tuple[str, str]]] = {}
    seen_keys_by_file: dict[str, set[tuple[str, str]]] = {}
    norm_claims = _normalize_id_set(claimed_ids) if claimed_ids is not None else None
    norm_existing = (
        {k: _normalize_id_set(v) for k, v in existing_ids_by_file.items()}
        if existing_ids_by_file
        else {}
    )
    existing_keys = existing_keys_by_file or {}
    lawful_retirements, retired_keys, rebound_names = _collect_diff_retirements(diff_text)
    frozen_wire_owners, wire_variant_max = _wire_base_limits(norm_existing)

    for line in diff_text.splitlines():
        if line.startswith("+++ b/"):
            cur_file = line[len("+++ b/") :].strip()
            continue
        if line.startswith("--- ") or line.startswith("@@ ") or line.startswith("diff --git "):
            continue
        if line.startswith("-"):
            removed = line[1:].strip()
            if cur_file.endswith("ids.txt"):
                m = _IDS_FULL_RE.match(removed)
                if m and m.group(3) == "live" and (m.group(1), m.group(2), m.group(4)) in lawful_retirements.get(cur_file, set()):
                    continue
            elif cur_file.endswith("rust-names.txt"):
                mr = _RUST_NAME_RE.match(removed)
                if mr and mr.group(2) not in ("strip", "keep", "before"):
                    pair = (mr.group(1), mr.group(2))
                    if pair in retired_keys or pair in rebound_names.get(cur_file, set()):
                        continue
            problems.append(f"{cur_file}: non-append deletion or edit: {line[1:]!r}")
        elif line.startswith("+"):
            added = line[1:].strip()
            if not added or added.startswith("#"):
                continue
            if cur_file.endswith("ids.txt"):
                m = _IDS_FULL_RE.match(added)
                if m and m.group(3) == "retired" and (m.group(1), m.group(2), m.group(4)) in lawful_retirements.get(cur_file, set()):
                    continue
                key_err = _validate_ids_added_key(
                    cur_file,
                    added,
                    retired_keys,
                    existing_keys.get(cur_file, set()),
                    seen_keys_by_file.setdefault(cur_file, set()),
                )
                if key_err is not None:
                    problems.append(key_err)
            entry = parse_registry_entry_id(cur_file, added)
            if entry is not None:
                _check_appended_entry(
                    cur_file,
                    entry,
                    seen_added_by_file.setdefault(cur_file, set()),
                    norm_existing.get(cur_file, set()),
                    frozen_wire_owners.get(cur_file, set()),
                    wire_variant_max.setdefault(cur_file, {}),
                    norm_claims,
                    problems,
                )
    return problems


def _wire_base_limits(
    norm_existing: dict[str, set[tuple[str, str]]],
) -> tuple[dict[str, set[str]], dict[str, dict[str, int]]]:
    frozen_wire_owners: dict[str, set[str]] = {}
    wire_variant_max: dict[str, dict[str, int]] = {}
    for path, entries in norm_existing.items():
        if not path.endswith("wire.txt"):
            continue
        owners: set[str] = set()
        vmax: dict[str, int] = {}
        for ns, ident in entries:
            if ns.startswith(("field:", "element:")):
                owners.add(ns.split(":", 1)[1])
            elif ns.startswith("variant:") and ident.isdigit():
                enum_name = ns.split(":", 1)[1]
                idx = int(ident)
                if idx > vmax.get(enum_name, -1):
                    vmax[enum_name] = idx
        frozen_wire_owners[path] = owners
        wire_variant_max[path] = vmax
    return frozen_wire_owners, wire_variant_max


def _check_appended_entry(
    cur_file: str,
    entry: tuple[str, str],
    seen: set[tuple[str, str]],
    existing_set: set[tuple[str, str]],
    frozen_owners: set[str],
    vmax: dict[str, int],
    norm_claims: set[tuple[str, str]] | None,
    problems: list[str],
) -> None:
    label = _format_entry_key(entry)
    if entry in seen:
        problems.append(f"{cur_file}: duplicate appended id {label}")
    elif entry in existing_set or ("", entry[1]) in existing_set:
        problems.append(f"{cur_file}: appended id {label} already exists in base registry")
    elif cur_file.endswith("wire.txt"):
        ns, ident = entry
        if ns.startswith(("field:", "element:")):
            owner = ns.split(":", 1)[1]
            if owner in frozen_owners:
                problems.append(
                    f"{cur_file}: frozen struct {owner} cannot add {label} post-freeze"
                )
        elif ns.startswith("variant:") and ident.isdigit():
            enum_name = ns.split(":", 1)[1]
            idx = int(ident)
            expected = vmax.get(enum_name, -1) + 1
            if idx != expected:
                problems.append(
                    f"{cur_file}: non-trailing enum variant {enum_name} {idx} "
                    f"(expected {expected})"
                )
            else:
                vmax[enum_name] = idx
    seen.add(entry)
    if norm_claims is not None and entry not in norm_claims and ("", entry[1]) not in norm_claims:
        problems.append(f"{cur_file}: appended id {label} is not in claims")


def check_wire_freeze(root: Path) -> list[str]:
    """Verifies that `wire.txt` and every `rev_<epoch>_<minor>.bin` fixture match their pinned
    SHA-256 hashes in `wire-revisions.txt` for every minor `0..=WireRevision::CURRENT.minor`."""
    problems: list[str] = []
    preamble_path = root / "crates/dotaoss_proto/src/preamble.rs"
    wire_path = root / "crates/dotaoss_proto/registry/wire.txt"
    revs_path = root / "crates/dotaoss_proto/registry/wire-revisions.txt"
    fixtures_dir = root / "crates/dotaoss_proto/registry/fixtures"
    if not preamble_path.is_file() or not wire_path.is_file():
        return problems
    m = _WIRE_REV_CURRENT_RE.search(preamble_path.read_text(encoding="utf-8"))
    if not m:
        return [f"{preamble_path}: could not locate WireRevision::CURRENT"]
    epoch, minor = int(m.group(1)), int(m.group(2))
    if not revs_path.is_file():
        return [
            f"missing {revs_path.relative_to(root).as_posix()} pinning wire.txt SHA-256 for "
            f"WireRevision {epoch}.{minor}"
        ]
    rows: list[tuple[int, int, str, str]] = []
    seen_revs: set[tuple[int, int]] = set()
    for lineno, raw in enumerate(revs_path.read_text(encoding="utf-8").splitlines(), start=1):
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        mr = _WIRE_REV_LINE_RE.match(line)
        if not mr:
            problems.append(f"wire-revisions.txt:{lineno}: malformed line {line!r}")
            continue
        r_epoch, r_minor, wire_digest, fixture_digest = (
            int(mr.group(1)),
            int(mr.group(2)),
            mr.group(3),
            mr.group(4),
        )
        if (r_epoch, r_minor) in seen_revs:
            problems.append(f"wire-revisions.txt:{lineno}: duplicate revision {r_epoch}.{r_minor}")
            continue
        seen_revs.add((r_epoch, r_minor))
        rows.append((r_epoch, r_minor, wire_digest, fixture_digest))

    expected_revs = [(epoch, m_idx) for m_idx in range(minor + 1)]
    actual_revs = [(r_e, r_m) for r_e, r_m, _, _ in rows]
    if actual_revs != expected_revs:
        problems.append(
            f"wire-revisions.txt: expected contiguous revisions {epoch}.0..={epoch}.{minor}, "
            f"found {[f'{e}.{mi}' for e, mi in actual_revs]}"
        )
    else:
        live_digest = hashlib.sha256(wire_path.read_bytes()).hexdigest()
        pinned_digest = rows[minor][2]
        if live_digest != pinned_digest:
            problems.append(
                f"wire.txt SHA-256 {live_digest} disagrees with pinned {epoch}.{minor} hash "
                f"{pinned_digest}; bump WireRevision::CURRENT.minor, append the new hashes to "
                f"wire-revisions.txt, and add rev_{epoch}_{minor + 1}.bin"
            )

    pinned_fixtures = {r_m: f_hash for r_e, r_m, _, f_hash in rows if r_e == epoch}
    for m_idx in range(minor + 1):
        fixture = fixtures_dir / f"rev_{epoch}_{m_idx}.bin"
        if not fixture.is_file() or fixture.stat().st_size == 0:
            problems.append(
                f"missing required forever-read fixture "
                f"{fixture.relative_to(root).as_posix()} for WireRevision {epoch}.{m_idx}"
            )
            continue
        expected_fixture_digest = pinned_fixtures.get(m_idx)
        if expected_fixture_digest is not None:
            actual_fixture_digest = hashlib.sha256(fixture.read_bytes()).hexdigest()
            if actual_fixture_digest != expected_fixture_digest:
                problems.append(
                    f"fixture {fixture.relative_to(root).as_posix()} SHA-256 "
                    f"{actual_fixture_digest} disagrees with pinned {epoch}.{m_idx} fixture hash "
                    f"{expected_fixture_digest} in wire-revisions.txt"
                )
    return problems


def _resolve_registries_base(root: Path, requested: str) -> str:
    if requested != "auto":
        return requested
    for ref in ("origin/main", "main"):
        mb = subprocess.run(
            ["git", "-C", str(root), "merge-base", "HEAD", ref],
            capture_output=True,
            text=True,
            check=False,
        )
        if mb.returncode == 0 and mb.stdout.strip():
            return mb.stdout.strip()
    return "HEAD"


def _git_has_file(root: Path, rev: str, rel: str) -> bool:
    proc = subprocess.run(
        ["git", "-C", str(root), "cat-file", "-e", f"{rev}:{rel}"],
        capture_output=True,
        text=True,
        check=False,
    )
    return proc.returncode == 0


def _diff_append_only_against(
    root: Path,
    rev: str,
    files: list[str],
    claimed_ids: set[tuple[str, str]] | None,
) -> tuple[int, list[str]]:
    if not files:
        return 0, []
    proc = subprocess.run(
        ["git", "-C", str(root), "diff", "--unified=0", rev, "--", *files],
        capture_output=True,
        text=True,
        check=False,
    )
    if proc.returncode != 0:
        return 2, [f"git diff failed against {rev}: {proc.stderr.strip()}"]

    existing_ids_by_file: dict[str, set[tuple[str, str]]] = {}
    existing_keys_by_file: dict[str, set[tuple[str, str]]] = {}
    for rel in files:
        base_show = subprocess.run(
            ["git", "-C", str(root), "show", f"{rev}:{rel}"],
            capture_output=True,
            text=True,
            check=False,
        )
        if base_show.returncode == 0:
            ids: set[tuple[str, str]] = set()
            keys: set[tuple[str, str]] = set()
            for raw in base_show.stdout.splitlines():
                entry = parse_registry_entry_id(rel, raw)
                if entry is not None:
                    ids.add(entry)
                if rel.endswith("ids.txt"):
                    m = _IDS_FULL_RE.match(raw.strip())
                    if m:
                        keys.add((m.group(1), m.group(4)))
            existing_ids_by_file[rel] = ids
            if keys:
                existing_keys_by_file[rel] = keys

    return 0, check_append_only_diff(
        proc.stdout,
        claimed_ids=claimed_ids,
        existing_ids_by_file=existing_ids_by_file,
        existing_keys_by_file=existing_keys_by_file,
    )


def cmd_registries(root: Path, base: str, claims_file: Path | None, *, lane: str | None = None) -> int:
    existing = [p for p in APPEND_ONLY_REGISTRIES if (root / p).exists()]
    if not existing:
        print("red_ledger registries: no registry files found")
        return 0
    resolved_base = _resolve_registries_base(root, base)

    claimed_ids: set[tuple[str, str]] | None = None
    if claims_file is not None and claims_file.exists():
        claimed_ids = parse_id_claims(claims_file.read_text(encoding="utf-8"), lane=lane)

    wire_revs_rel = "crates/dotaoss_proto/registry/wire-revisions.txt"
    wire_rel = "crates/dotaoss_proto/registry/wire.txt"
    base_is_frozen = _git_has_file(root, resolved_base, wire_revs_rel)
    if base_is_frozen:
        base_files = existing
        head_only_files: list[str] = []
    else:
        # Pre-freeze -> Protocol v2 transition branch: enforce append-only on ID/name registries
        # against the pre-freeze base, and enforce wire freeze against HEAD once frozen locally.
        base_files = [p for p in existing if p not in (wire_rel, wire_revs_rel)]
        head_only_files = (
            [p for p in existing if p in (wire_rel, wire_revs_rel)]
            if _git_has_file(root, "HEAD", wire_revs_rel)
            else []
        )

    rc, problems = _diff_append_only_against(root, resolved_base, base_files, claimed_ids)
    if rc != 0:
        for p in problems:
            print(f"red_ledger registries: FAIL {p}", file=sys.stderr)
        return rc
    if head_only_files:
        rc2, head_problems = _diff_append_only_against(root, "HEAD", head_only_files, claimed_ids)
        if rc2 != 0:
            for p in head_problems:
                print(f"red_ledger registries: FAIL {p}", file=sys.stderr)
            return rc2
        problems.extend(head_problems)

    problems.extend(check_wire_freeze(root))
    if problems:
        for p in problems:
            print(f"red_ledger registries: FAIL {p}", file=sys.stderr)
        return 1
    print(
        f"red_ledger registries: OK ({len(existing)} append-only registries + wire freeze checked "
        f"against {resolved_base})"
    )
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Parity RED ledger and lane coordination CLI.")
    parser.add_argument("--root", default=str(ROOT), help="Repository root.")
    parser.add_argument("--ledger", default=str(DEFAULT_LEDGER), help="Path to red_ledger.tsv.")
    parser.add_argument("--quirks", default=str(DEFAULT_QUIRKS), help="Path to valve_quirks.tsv.")

    sub = parser.add_subparsers(dest="cmd", required=True)

    sub.add_parser("check", help="Check 1-to-1 bijection between OPEN ledger rows and #[ignore]d tests.")

    p_un = sub.add_parser("unignore", help="Un-ignore OPEN rows of a wave or of a list and mark them CLOSED.")
    p_un_rows = p_un.add_mutually_exclusive_group(required=True)
    p_un_rows.add_argument("--wave", help="Lane / wave id (e.g. ORDER, EFFECT, K07, CONV1).")
    p_un_rows.add_argument("--ids-file", help="Close exactly the OPEN IDs this file lists, one per line.")
    p_un.add_argument("--include-ids", default="", help="Comma-separated extra ledger IDs to un-ignore.")
    p_un.add_argument(
        "--run-pending",
        action="store_true",
        help="Run still-ignored contracts for affected groups and also close any that now pass.",
    )
    p_un.add_argument("--base", default="origin/main", help="Git base ref for --run-pending group selection.")
    p_un.add_argument("--profile", default="test-release", help="Cargo profile for --run-pending.")
    p_un.add_argument("--dry-run", action="store_true", help="Report what would change without writing.")

    p_cl = sub.add_parser("claim", help="Acquire, list, or release flock-protected file claims.")
    p_cl.add_argument("lane", nargs="?", default=None, help="Owning lane id.")
    p_cl.add_argument("file", nargs="?", default=None, help="Repository-relative file path to claim.")
    p_cl.add_argument("--claims-file", default="", help="Claims lock file path (default: env or git-common-dir).")
    p_cl.add_argument("--release", action="store_true", help="Release claims held by lane (or lane+file).")
    p_cl.add_argument("--list", action="store_true", help="List active claims.")

    p_reg = sub.add_parser("registries", help="Verify append-only diffs and wire freeze on protocol registries.")
    p_reg.add_argument(
        "--base",
        default="auto",
        help="Git revision to diff against (default: auto merge-base with origin/main or main).",
    )
    p_reg.add_argument("--claims-file", default="", help="Optional ID claims file to validate appended IDs.")
    p_reg.add_argument("--lane", default="", help="Optional lane filter when validating --claims-file.")

    args = parser.parse_args(argv)
    root = Path(args.root).resolve()
    ledger = Path(args.ledger).resolve()
    quirks = Path(args.quirks).resolve()

    if args.cmd == "check":
        return cmd_check(root, ledger, quirks)
    if args.cmd == "unignore" and args.ids_file is not None:
        if args.include_ids or args.run_pending:
            p_un.error("--ids-file closes exactly the listed rows: drop --include-ids and --run-pending")
        return cmd_unignore_ids(root, ledger, Path(args.ids_file).resolve(), dry_run=args.dry_run)
    if args.cmd == "unignore":
        extra = [s for s in args.include_ids.split(",") if s.strip()]
        return cmd_unignore(
            root,
            ledger,
            args.wave,
            include_ids=extra,
            dry_run=args.dry_run,
            run_pending=args.run_pending,
            base=args.base,
            profile=args.profile,
        )
    if args.cmd == "claim":
        claims_path = Path(args.claims_file).resolve() if args.claims_file else default_claims_path(root)
        return cmd_claim(
            claims_path,
            args.lane,
            args.file,
            release=args.release,
            list_only=args.list,
        )
    if args.cmd == "registries":
        cf = Path(args.claims_file).resolve() if args.claims_file else None
        return cmd_registries(root, args.base, cf, lane=(args.lane or None))
    return 2


if __name__ == "__main__":
    sys.exit(main())
