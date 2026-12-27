#!/usr/bin/env python3
"""Deterministic, idempotent codemod migrating every EffectDef row in dotaoss_core
to explicit EffectPolicy declarations (zero StackPolicy::Legacy, zero implicit defaults).

Usage:
    python3 tools/codemods/effect_policies.py [--check]
"""

from __future__ import annotations

import argparse
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[2]
CORE_SRC = ROOT / "crates/dotaoss_core/src"

# Audited runtime stacking policies derived from full scenario + engine unit-test traces.
# Battle Hunger base row is PerSource (Shard upgrade applies Multiple at runtime).
PER_SOURCE_KEYS: frozenset[str] = frozenset(
    {
        "modifier_abyssal_underlord_atrophy_aura_effect",
        "modifier_abyssal_underlord_firestorm_burn",
        "modifier_axe_battle_hunger",
        "modifier_axe_counter_helix_damage_reduction",
        "modifier_bane_fiends_grip",
        "modifier_bane_ichor_of_nyctasha_debuff",
        "modifier_batrider_flaming_lasso",
        "modifier_beastmaster_axe_stack_counter",
        "modifier_black_dragon_dragonhide_aura_bonus",
        "modifier_broodmother_spawn_spiderite_debuff",
        "modifier_broodmother_spawn_spiderlings",
        "modifier_clinkz_infernal_shred_armor_piercing",
        "modifier_dark_willow_cursed_crown",
        "modifier_doom_bringer_lvl_pain_debuff",
        "modifier_earth_spirit_magnetize",
        "modifier_elder_titan_natural_order_armor",
        "modifier_elder_titan_natural_order_magic_resistance",
        "modifier_fountain_glyph",
        "modifier_furion_curse_of_the_forest",
        "modifier_ghost_frost_attack_slow",
        "modifier_gnoll_assassin_envenomed_weapon_poison",
        "modifier_grimstroke_ink_trail_debuff",
        "modifier_hill_troll_rally",
        "modifier_item_ancient_janggo_active",
        "modifier_item_boots_of_bearing_active",
        "modifier_keeper_of_the_light_will_o_wisp",
        "modifier_kobold_disarm",
        "modifier_lion_finger_of_death",
        "modifier_lion_finger_of_death_delay",
        "modifier_lion_mana_drain",
        "modifier_lycan_pack_hunter_marked",
        "modifier_marci_bodyguard_barrier",
        "modifier_monkey_king_quadruple_tap_counter",
        "modifier_naga_siren_ensnare",
        "modifier_naga_siren_song_of_the_siren",
        "modifier_naga_siren_song_of_the_siren_healing",
        "modifier_pangolier_gyroshell_stunned",
        "modifier_pugna_life_drain",
        "modifier_roshan_moving_knockback_timeout",
        "modifier_shadow_demon_shadow_poison",
        "modifier_shukuchi_geminate_attack_mark",
        "modifier_shukuchi_slow",
        "modifier_sniper_assassinate",
        "modifier_spawnlord_master_freeze_root",
        "modifier_techies_reactive_tazer",
        "modifier_terrorblade_reflection_slow",
        "modifier_troll_warlord_battle_trance_ally",
        "modifier_weaver_threads_of_fate_established",
    }
)

MULTIPLE_KEYS: frozenset[str] = frozenset(
    {
        "modifier_broodmother_spiders_milk_heal",
        "modifier_crystal_maiden_crystal_nova_barrier",
        "modifier_doom_bringer_devour",
        "modifier_invoker_chaos_meteor_burn",
        "modifier_leshrac_diabolic_edict",
        "modifier_mars_arena_of_blood_scepter_buff",
        "modifier_ringmaster_wheel_mesmerize_facing",
        "modifier_shredder_whirling_death_debuff",
        "modifier_spirit_breaker_bull_rush",
        "modifier_undying_decay_buff_counter",
        "modifier_undying_decay_debuff_counter",
        "modifier_warlock_fatal_bonds",
    }
)

STACKS_KEYS: frozenset[str] = frozenset(
    {
        "modifier_alchemist_corrosive_weaponry_debuff",
        "modifier_alchemist_goblins_greed",
        "modifier_alchemist_scepter_synth",
        "modifier_axe_counter_helix",
        "modifier_axe_culling_blade_permanent",
        "modifier_bane_ichor_of_nyctasha_debuff",
        "modifier_batrider_sticky_napalm",
        "modifier_beastmaster_axe_stack_counter",
        "modifier_beastmaster_thunderhide_drum_aura",
        "modifier_bex_madness_tracker",
        "modifier_bristleback_viscous_nasal_goo",
        "modifier_bristleback_warpath",
        "modifier_centaur_doubleedge_buff",
        "modifier_clinkz_infernal_shred_armor_piercing",
        "modifier_dawnbreaker_luminosity_attack_buff",
        "modifier_dazzle_innate_weave_armor_counter",
        "modifier_drow_ranger_frost_arrows_hypothermia",
        "modifier_forged_spirit_melting_strike_debuff",
        "modifier_fountain_fury_swipes_damage_increase",
        "modifier_gyrocopter_flak_cannon",
        "modifier_huskar_burning_spear_debuff",
        "modifier_item_grisgris_counter",
        "modifier_item_vile_phial_counter",
        "modifier_juggernaut_bladeform",
        "modifier_juggernaut_bladeform_linger",
        "modifier_largo_groovin",
        "modifier_legion_commander_duel_damage_boost",
        "modifier_legion_commander_moment_of_courage",
        "modifier_life_stealer_feast",
        "modifier_lina_fiery_soul",
        "modifier_lion_finger_of_death_kill_counter",
        "modifier_lion_finger_punch",
        "modifier_monkey_king_quadruple_tap_counter",
        "modifier_muerta_supernatural",
        "modifier_necrolyte_reapers_scythe_kill_counter",
        "modifier_nevermore_necromastery",
        "modifier_nevermore_shadowraze_debuff",
        "modifier_ogre_magi_smash_buff",
        "modifier_phoenix_fire_spirit_count",
        "modifier_primal_beast_colossal",
        "modifier_primal_beast_uproar",
        "modifier_pudge_innate_graft_flesh",
        "modifier_rattletrap_armor_power_chainmail",
        "modifier_razor_eye_of_the_storm_armor",
        "modifier_ringmaster_souvenir_charges",
        "modifier_rubick_curiosity",
        "modifier_shadow_demon_menace_crushed",
        "modifier_shadow_demon_shadow_poison",
        "modifier_shredder_reactive_armor_stack",
        "modifier_silencer_brain_drain",
        "modifier_silencer_brain_drain_loss",
        "modifier_skeleton_king_bone_guard",
        "modifier_slardar_bash_active",
        "modifier_slark_essence_shift_permanent_buff",
        "modifier_snapfire_lil_shredder_debuff",
        "modifier_storm_spirit_electric_rave",
        "modifier_sven_warcry",
        "modifier_templar_assassin_refraction_damage",
        "modifier_tidehunter_leviathans_catch",
        "modifier_tinker_shrink_ray",
        "modifier_tiny_tree_grab",
        "modifier_troll_warlord_fervor_stacks",
        "modifier_undying_tombstone_zombie_modifier",
        "modifier_ursa_fury_swipes_damage_increase",
        "modifier_ursa_overpower",
        "modifier_visage_armor_reduction",
        "modifier_weaver_swarm_debuff",
    }
)

BARRIER_KEYS: frozenset[str] = frozenset(
    {
        "modifier_abaddon_aphotic_shield",
        "modifier_crystal_maiden_crystal_nova_barrier",
        "modifier_ember_spirit_flame_guard",
        "modifier_legion_commander_overwhelming_odds_shield",
        "modifier_miniboss_unyielding_shield",
        "modifier_oracle_diviners_deck_the_tower",
        "modifier_pangolier_shield_crash_buff",
        "modifier_royale_with_cheese",
        "modifier_rune_shield",
        "modifier_shredder_reactive_armor_bomb",
        "modifier_spirit_breaker_bulldoze_barrier",
        "modifier_sven_warcry_barrier",
        "modifier_underlord_portal_barrier",
        "modifier_vengefulspirit_nether_swap_damage_reduction",
        "modifier_void_spirit_resonant_pulse_physical_buff",
    }
)

CTORS = (
    "buff",
    "fleeting",
    "debuff",
    "dispellable_debuff",
    "strong_debuff",
    "shared_control",
    "gathered",
    "hidden",
    "orb_effect",
)

POLICY_METHODS = {
    "with_stack_policy",
    "with_immunity",
    "with_tick_schedule",
    "with_break_policy",
    "with_fixed_duration",
}

POLICY_STRUCT_FIELDS = {
    "per_source",
    "inherited_by_illusions",
    "stack",
    "resist",
    "break_policy",
    "immunity",
    "tick_schedule",
}


def find_matching(text: str, start: int, open_ch: str, close_ch: str) -> int:
    depth = 0
    in_str = False
    i = start
    n = len(text)
    while i < n:
        ch = text[i]
        if in_str:
            if ch == "\\" and i + 1 < n:
                i += 2
                continue
            if ch == '"':
                in_str = False
        else:
            if ch == '"':
                in_str = True
            elif ch == "/" and i + 1 < n and text[i + 1] == "/":
                nl = text.find("\n", i)
                i = n if nl == -1 else nl + 1
                continue
            elif ch == open_ch:
                depth += 1
            elif ch == close_ch:
                depth -= 1
                if depth == 0:
                    return i
        i += 1
    raise ValueError(f"Unmatched {open_ch} at {start}")


def split_top_level(text: str, sep: str = ",") -> list[str]:
    parts: list[str] = []
    depth_p = depth_b = depth_k = 0
    in_str = False
    start = 0
    i = 0
    n = len(text)
    while i < n:
        ch = text[i]
        if in_str:
            if ch == "\\" and i + 1 < n:
                i += 2
                continue
            if ch == '"':
                in_str = False
        else:
            if ch == '"':
                in_str = True
            elif ch == "/" and i + 1 < n and text[i + 1] == "/":
                nl = text.find("\n", i)
                i = n if nl == -1 else nl + 1
                continue
            elif ch == "(":
                depth_p += 1
            elif ch == ")":
                depth_p -= 1
            elif ch == "{":
                depth_b += 1
            elif ch == "}":
                depth_b -= 1
            elif ch == "[":
                depth_k += 1
            elif ch == "]":
                depth_k -= 1
            elif ch == sep and depth_p == 0 and depth_b == 0 and depth_k == 0:
                parts.append(text[start:i])
                start = i + 1
        i += 1
    tail = text[start:]
    if tail.strip():
        parts.append(tail)
    return parts


def parse_method_chain(text: str, pos: int) -> tuple[list[tuple[str, str]], int]:
    methods: list[tuple[str, str]] = []
    cur = pos
    n = len(text)
    while True:
        j = cur
        while j < n and text[j] in " \t\r\n":
            j += 1
        if j < n and text[j] == ".":
            m = re.match(r"\.\s*([A-Za-z_][A-Za-z0-9_]*)\s*\(", text[j:])
            if not m:
                break
            name = m.group(1)
            open_paren = j + m.end() - 1
            close_paren = find_matching(text, open_paren, "(", ")")
            arg_str = text[open_paren + 1 : close_paren].strip()
            methods.append((name, arg_str))
            cur = close_paren + 1
        else:
            break
    return methods, cur


def strip_crate_prefix(expr: str) -> str:
    return re.sub(r"\bcrate::", "", expr.strip())


def format_policy(
    prefix: str,
    stack: str,
    count: str,
    clock: str,
    illusions: str,
    breaks: str,
    resist: str,
    immunity: str,
    beat: str,
) -> str:
    return (
        f"{prefix}EffectPolicy {{\n"
        f"    stack: {prefix}{stack},\n"
        f"    count: {prefix}{count},\n"
        f"    clock: {prefix}{clock},\n"
        f"    illusions: {prefix}{illusions},\n"
        f"    breaks: {prefix}{breaks},\n"
        f"    resist: {prefix}{resist},\n"
        f"    immunity: {prefix}{immunity},\n"
        f"    beat: {prefix}{beat},\n"
        f"}}"
    )


def infer_count(ctor: str, key: str, stack: str) -> str:
    if ctor == "gathered" or key in STACKS_KEYS:
        return "Count::Stacks { most: u16::MAX }"
    if stack == "StackPolicy::Multiple" and key not in BARRIER_KEYS:
        return "Count::Rows"
    return "Count::None"


def infer_clock(ctor: str, key: str, kept_through_death: bool) -> str:
    if (
        ctor in ("gathered", "hidden", "orb_effect")
        or kept_through_death
        or key.endswith(("_passive", "_permanent", "_innate", "_intrinsic"))
    ):
        return "Clock::Endless"
    if (
        "_aura_effect" in key
        or "_aura_bonus" in key
        or "_aura_buff" in key
        or key == "modifier_fountain_aura_buff"
    ):
        return "Clock::Aura { linger: dotaoss_proto::Ticks::new(15) }"
    return "Clock::Timed"


def rewrite_effect_expr(expr: str, is_core_effect_file: bool) -> str:
    stripped = expr.strip()
    if "EffectPolicy {" in stripped:
        return expr

    prefix = "" if is_core_effect_file else "crate::"
    leading_ws = expr[: len(expr) - len(expr.lstrip())]
    trailing_ws = expr[len(expr.rstrip()) :]

    # Preserve leading comments inside the slice item
    lines = stripped.splitlines(keepends=True)
    comment_prefix = ""
    code_start = 0
    for idx, line in enumerate(lines):
        ls = line.lstrip()
        if ls.startswith("//") or ls == "":
            comment_prefix += line
            code_start = idx + 1
        else:
            break
    code = "".join(lines[code_start:]).strip()
    if not code:
        return expr

    struct_fields: list[tuple[str, str]] = []
    outer_methods: list[tuple[str, str]] = []
    inner_code = code

    struct_prefix = ""
    if code.startswith("EffectDef") or code.startswith("crate::EffectDef"):
        if code.startswith("crate::EffectDef"):
            struct_prefix = "crate::"
        open_brace = code.find("{")
        close_brace = find_matching(code, open_brace, "{", "}")
        body = code[open_brace + 1 : close_brace]
        outer_methods, end_pos = parse_method_chain(code, close_brace + 1)
        if code[end_pos:].strip():
            raise ValueError(f"Unexpected trailing tokens in EffectDef: {code[end_pos:]!r}")

        # Split body into fields and `..base`
        items = split_top_level(body, ",")
        base_expr = None
        for item in items:
            s = item.strip()
            if not s:
                continue
            if s.startswith(".."):
                base_expr = s[2:].strip()
            else:
                colon = s.find(":")
                if colon == -1:
                    raise ValueError(f"Expected field: value in {s!r}")
                fname = s[:colon].strip()
                fval = s[colon + 1 :].strip()
                struct_fields.append((fname, fval))
        if base_expr is None:
            raise ValueError(f"EffectDef literal without ..base: {code[:120]!r}")
        inner_code = base_expr

    # Now inner_code must be `[crate::effect::]<ctor>(<args>)<inner_methods>`
    m = re.match(r"((?:crate::effect::)?)([a-z_]+)\s*\(", inner_code)
    if not m or m.group(2) not in CTORS:
        raise ValueError(f"Unrecognized effect constructor in: {inner_code[:120]!r}")
    ctor_prefix = m.group(1)
    ctor = m.group(2)
    open_paren = m.end() - 1
    close_paren = find_matching(inner_code, open_paren, "(", ")")
    ctor_args_raw = inner_code[open_paren + 1 : close_paren]
    inner_methods, end_pos = parse_method_chain(inner_code, close_paren + 1)
    if inner_code[end_pos:].strip():
        raise ValueError(f"Unexpected trailing tokens in ctor: {inner_code[end_pos:]!r}")

    ctor_args = [a.strip() for a in split_top_level(ctor_args_raw, ",") if a.strip()]
    key_arg = ctor_args[1]
    km = re.fullmatch(r'"([^"]+)"', key_arg)
    if not km:
        raise ValueError(f"Expected string literal key in {ctor_args!r}")
    key = km.group(1)

    # Defaults from current runtime behavior
    stack: str | None = "StackPolicy::PerInflictor" if ctor == "shared_control" else None
    illusions = "Inherit::No"
    breaks = "BreakPolicy::GateTrigger"
    resist = "Resist::Scaled"
    immunity = "ImmunityPolicy::AsInflictor"
    beat = "TickSchedule::AfterInterval"
    kept_through_death = False

    kept_struct_fields: list[tuple[str, str]] = []
    had_per_source = False
    for fname, fval in struct_fields:
        if fname == "kept_through_death" and fval == "true":
            kept_through_death = True
            kept_struct_fields.append((fname, fval))
        elif fname == "per_source":
            if fval == "true":
                had_per_source = True
        elif fname == "inherited_by_illusions":
            illusions = "Inherit::Yes" if fval == "true" else "Inherit::No"
        elif fname == "stack":
            stack = strip_crate_prefix(fval)
        elif fname == "resist":
            resist = strip_crate_prefix(fval)
        elif fname == "break_policy":
            breaks = strip_crate_prefix(fval)
        elif fname == "immunity":
            immunity = strip_crate_prefix(fval)
        elif fname == "tick_schedule":
            beat = strip_crate_prefix(fval)
        else:
            kept_struct_fields.append((fname, fval))

    kept_methods: list[tuple[str, str]] = []
    for mname, marg in inner_methods + outer_methods:
        if mname == "with_stack_policy":
            stack = strip_crate_prefix(marg)
        elif mname == "with_immunity":
            immunity = strip_crate_prefix(marg)
        elif mname == "with_tick_schedule":
            beat = strip_crate_prefix(marg)
        elif mname == "with_break_policy":
            breaks = strip_crate_prefix(marg)
        elif mname == "with_fixed_duration":
            resist = "Resist::Fixed"
        else:
            kept_methods.append((mname, marg))

    # Resolve stacking policy preserving exact runtime behavior
    if stack is None:
        if key == "modifier_item_vile_phial_counter":
            # Runtime stack_policy() always resolved VilePhialCounter to Replace.
            stack = "StackPolicy::Replace"
        elif key in MULTIPLE_KEYS:
            stack = "StackPolicy::Multiple"
        elif key in PER_SOURCE_KEYS or had_per_source:
            stack = "StackPolicy::PerSource"
        else:
            stack = "StackPolicy::Replace"

    count = infer_count(ctor, key, stack)
    clock = infer_clock(ctor, key, kept_through_death)

    policy_str = format_policy(
        prefix=prefix,
        stack=stack,
        count=count,
        clock=clock,
        illusions=illusions,
        breaks=breaks,
        resist=resist,
        immunity=immunity,
        beat=beat,
    )

    new_args = ", ".join(ctor_args + [policy_str])
    base_call = f"{ctor_prefix}{ctor}({new_args})"

    if kept_struct_fields:
        fields_txt = ",\n".join(f"    {k}: {v}" for k, v in kept_struct_fields)
        rebuilt = f"{struct_prefix}EffectDef {{\n{fields_txt},\n    ..{base_call}\n}}"
    else:
        rebuilt = base_call

    for mname, marg in kept_methods:
        rebuilt += f".{mname}({marg})"

    return f"{leading_ws}{comment_prefix}{rebuilt}{trailing_ws}"


def rewrite_slice_in_file(text: str, marker_re: str, is_core_effect_file: bool) -> str:
    m = re.search(marker_re, text)
    if not m:
        raise ValueError(f"Could not find slice matching {marker_re}")
    open_bracket = m.end() - 1
    close_bracket = find_matching(text, open_bracket, "[", "]")
    inner = text[open_bracket + 1 : close_bracket]
    items = split_top_level(inner, ",")
    rebuilt_items: list[str] = []
    for item in items:
        if not item.strip():
            continue
        # Handle pure trailing comment after last comma
        non_comment = [
            ln for ln in item.splitlines() if ln.strip() and not ln.lstrip().startswith("//")
        ]
        if not non_comment:
            rebuilt_items.append(item)
            continue
        rebuilt_items.append(rewrite_effect_expr(item, is_core_effect_file))
    new_inner = ",".join(rebuilt_items)
    if rebuilt_items and not new_inner.rstrip().endswith(","):
        new_inner += ",\n"
    return text[: open_bracket + 1] + new_inner + text[close_bracket:]


def process_file(path: Path) -> tuple[bool, str]:
    original = path.read_text(encoding="utf-8")
    if path.name == "effect.rs":
        updated = rewrite_slice_in_file(
            original, r"const COMMON_EFFECT_ROWS:\s*&\[EffectDef\]\s*=\s*&\[", True
        )
    else:
        # Either `const EFFECTS: &[EffectDef] = &[` or `effects: &[`
        if re.search(r"const EFFECTS:\s*&\[EffectDef\]\s*=\s*&\[", original):
            updated = rewrite_slice_in_file(
                original, r"const EFFECTS:\s*&\[EffectDef\]\s*=\s*&\[", False
            )
        elif re.search(r"effects:\s*&\[", original):
            updated = rewrite_slice_in_file(original, r"effects:\s*&\[", False)
        else:
            raise ValueError(f"No effects array found in {path}")
    return (updated != original), updated


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--check", action="store_true", help="Exit non-zero if any file would change"
    )
    args = parser.parse_args(argv)

    targets = [CORE_SRC / "effect.rs"] + sorted(CORE_SRC.glob("heroes/*/definition.rs"))
    changed = 0
    for path in targets:
        did_change, updated = process_file(path)
        if did_change:
            changed += 1
            if not args.check:
                path.write_text(updated, encoding="utf-8")
    if args.check:
        if changed:
            print(f"effect_policies: {changed} files out of date", file=sys.stderr)
            return 1
        print(f"effect_policies: OK ({len(targets)} files checked)")
        return 0
    print(f"effect_policies: updated {changed}/{len(targets)} files")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
