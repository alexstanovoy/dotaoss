#!/usr/bin/env python3
"""Deterministic, idempotent codemod migrating Hit and InstantAttackSpec constructors
to require an explicit non-default dotaoss_core::Credit argument.

Usage:
    python3 tools/codemods/hit_credit.py [--check]
"""

from __future__ import annotations

import argparse
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[2]

HIT_ARG_INDEX = {
    "spell_damage": 1,
    "attack_bonus": 1,
    "health_cost": 1,
    "returned": 4,
    "reflection": 4,
}

HIT_FALLBACK = {
    "spell_damage": "dotaoss_core::Credit::World",
    "attack_bonus": "dotaoss_core::Credit::Attack",
    "health_cost": "dotaoss_core::Credit::Body",
    "returned": "dotaoss_core::Credit::Body",
    "reflection": "dotaoss_core::Credit::Body",
}

# Semantic Credit for InstantAttackSpec::with_procs / plain call sites by enclosing function name.
INSTANT_ATTACK_CREDIT_BY_FN: dict[str, str] = {
    "proc_defiant_shell": "dotaoss_core::Credit::Item(DEFIANT_SHELL)",
    "apply_grapple_arrival": "dotaoss_core::Credit::Ability(dotaoss_proto::AbilityId::GRAPPLING_CLAW)",
    "spell_hit_impact": "dotaoss_core::Credit::Ability(ability)",
    "apply_mist_coil_target": "dotaoss_core::Credit::Ability(dotaoss_proto::AbilityId::MIST_COIL)",
    "tick_armageddon_charge": "dotaoss_core::Credit::Ability(dotaoss_proto::AbilityId::ARMAGEDDON)",
    "tick_barrage_wave": "dotaoss_core::Credit::Ability(dotaoss_proto::AbilityId::BURNING_BARRAGE)",
    "searing_multishot": "dotaoss_core::Credit::Attack",
    "starbreaker_swipe": "dotaoss_core::Credit::Ability(dotaoss_proto::AbilityId::STARBREAKER)",
    "starbreaker_smash": "dotaoss_core::Credit::Ability(dotaoss_proto::AbilityId::STARBREAKER)",
    "apply_shadow_wave": "dotaoss_core::Credit::Ability(dotaoss_proto::AbilityId::SHADOW_WAVE)",
    "step_sleight_for": "dotaoss_core::Credit::Ability(dotaoss_proto::AbilityId::SLEIGHT_OF_FIST)",
    "tick_delayed_time_locks": "dotaoss_core::Credit::Ability(dotaoss_proto::AbilityId::TIME_LOCK)",
    "trigger_flak_cannon": "dotaoss_core::Credit::Ability(dotaoss_proto::AbilityId::FLAK_CANNON)",
    "tick_side_gunners": "dotaoss_core::Credit::Ability(dotaoss_proto::AbilityId::FLAK_CANNON)",
    "apply_acorn_hit": "dotaoss_core::Credit::Ability(dotaoss_proto::AbilityId::HOODWINK_ACORN_SHOT)",
    "tick_double_troubles": "dotaoss_core::Credit::Attack",
    "enter_omnislash": "dotaoss_core::Credit::Ability(dotaoss_proto::AbilityId::OMNISLASH)",
    "perform_omnislash_step": "dotaoss_core::Credit::Ability(dotaoss_proto::AbilityId::OMNISLASH)",
    "strike_echo_line": "dotaoss_core::Credit::Ability(dotaoss_proto::AbilityId::ECHO_SLASH)",
    "pull_katana_out": "dotaoss_core::Credit::Ability(dotaoss_proto::AbilityId::KAZURAI_KATANA)",
    "strike_raptor_dance": "dotaoss_core::Credit::Ability(dotaoss_proto::AbilityId::RAPTOR_DANCE)",
    "kez_attack_landed": "dotaoss_core::Credit::from_option(falcon, dotaoss_core::Credit::Attack)",
    "on_attack_landed_legion_commander": "dotaoss_core::Credit::Ability(dotaoss_proto::AbilityId::MOMENT_OF_COURAGE)",
    "tick_infest_attacks": "dotaoss_core::Credit::Ability(dotaoss_proto::AbilityId::INFEST)",
    "leap_moon_glaive": "dotaoss_core::Credit::from_inflictor(MOON_GLAIVE)",
    "strike_gods_rebuke": "dotaoss_core::Credit::Ability(dotaoss_proto::AbilityId::GODS_REBUKE)",
    "trigger_medusa_split_shot": "dotaoss_core::Credit::Ability(dotaoss_proto::AbilityId::SPLIT_SHOT)",
    "strike_with_staff": "dotaoss_core::Credit::Ability(dotaoss_proto::AbilityId::BOUNDLESS_STRIKE)",
    "soldier_attack_nearest": "dotaoss_core::Credit::Ability(dotaoss_proto::AbilityId::WUKONGS_COMMAND)",
    "tick_waveforms": "dotaoss_core::Credit::Ability(dotaoss_proto::AbilityId::WAVEFORM)",
    "maybe_trigger_gunslinger": "dotaoss_core::Credit::Ability(dotaoss_proto::AbilityId::GUNSLINGER)",
    "slash": "dotaoss_core::Credit::Ability(dotaoss_proto::AbilityId::SWASHBUCKLE)",
    "stifling_dagger_impact": "dotaoss_core::Credit::Ability(dotaoss_proto::AbilityId::STIFLING_DAGGER)",
    "phase_shift_attacks": "dotaoss_core::Credit::Ability(dotaoss_proto::AbilityId::PHASE_SHIFT)",
    "fire_dream_coil": "dotaoss_core::Credit::Ability(dotaoss_proto::AbilityId::DREAM_COIL)",
    "instant_riki_attack": "dotaoss_core::Credit::Ability(dotaoss_proto::AbilityId::TRICKS_OF_THE_TRADE)",
    "stinger_attack": "dotaoss_core::Credit::Ability(dotaoss_proto::AbilityId::SCORPION_STRIKE)",
    "bounce_glaive": "dotaoss_core::Credit::Ability(dotaoss_proto::AbilityId::GLAIVES_OF_WISDOM)",
    "assassinate_attack": "dotaoss_core::Credit::Ability(dotaoss_proto::AbilityId::ASSASSINATE)",
    "anchor_smash_attack": "dotaoss_core::Credit::Ability(dotaoss_proto::AbilityId::ANCHOR_SMASH)",
    "impact_tree_throw": "dotaoss_core::Credit::Ability(dotaoss_proto::AbilityId::TINY_TREE_GRAB)",
    "fire_fervor_shard": "dotaoss_core::Credit::Ability(dotaoss_proto::AbilityId::FERVOR)",
    "cast_walrus_punch": "dotaoss_core::Credit::Ability(dotaoss_proto::AbilityId::WALRUS_PUNCH)",
    "resolve_undying_bite": "dotaoss_core::Credit::Ability(dotaoss_proto::AbilityId::UNDYING_BITE)",
    "apply_astral_step_hit": "dotaoss_core::Credit::Ability(dotaoss_proto::AbilityId::ASTRAL_STEP)",
    "launch_geminate_strike": "dotaoss_core::Credit::Ability(dotaoss_proto::AbilityId::GEMINATE_ATTACK)",
    "tick_focus_fires": "dotaoss_core::Credit::Ability(dotaoss_proto::AbilityId::FOCUSFIRE)",
    "on_attack_landed_wisp": "dotaoss_core::Credit::Ability(dotaoss_proto::AbilityId::WISP_TETHER)",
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


def split_top_level_spans(text: str, base: int) -> list[tuple[int, int]]:
    spans: list[tuple[int, int]] = []
    dp = db = dk = 0
    in_str = False
    seg_start = 0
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
                dp += 1
            elif ch == ")":
                dp -= 1
            elif ch == "{":
                db += 1
            elif ch == "}":
                db -= 1
            elif ch == "[":
                dk += 1
            elif ch == "]":
                dk -= 1
            elif ch == "," and dp == db == dk == 0:
                spans.append((base + seg_start, base + i))
                seg_start = i + 1
        i += 1
    if text[seg_start:].strip():
        spans.append((base + seg_start, base + n))
    return spans


def convert_inflictor_expr(expr: str, fallback: str) -> str:
    s = expr.strip()
    if "Credit::" in s:
        return s
    if s == "None":
        return fallback
    # Some(Inflictor::Ability(...)) or Some(dotaoss_proto::Inflictor::Ability(...))
    m = re.fullmatch(
        r"Some\(\s*(?:dotaoss_proto::)?Inflictor::(Ability|Item)\(([\s\S]+)\)\s*\)", s
    )
    if m:
        variant, inner = m.group(1), m.group(2).strip()
        return f"dotaoss_core::Credit::{variant}({inner})"
    m_some = re.fullmatch(r"Some\(([\s\S]+)\)", s)
    if m_some:
        inner = m_some.group(1).strip()
        return f"dotaoss_core::Credit::from_inflictor({inner})"
    return f"dotaoss_core::Credit::from_option({s}, {fallback})"


def enclosing_fn_name(text: str, pos: int) -> str | None:
    prefix = text[:pos]
    matches = list(re.finditer(r"\bfn\s+([a-zA-Z0-9_]+)\b", prefix))
    return matches[-1].group(1) if matches else None


def transform_file(text: str) -> str:
    # Skip hit.rs and strike.rs internal constructor definitions
    edits: list[tuple[int, int, str]] = []

    hit_pat = re.compile(
        r"\bHit::(spell_damage|attack_bonus|returned|reflection|health_cost)\s*\("
    )
    for m in hit_pat.finditer(text):
        fn = m.group(1)
        open_paren = m.end() - 1
        close_paren = find_matching(text, open_paren, "(", ")")
        spans = split_top_level_spans(text[open_paren + 1 : close_paren], open_paren + 1)
        idx = HIT_ARG_INDEX[fn]
        if idx >= len(spans):
            continue
        s, e = spans[idx]
        raw = text[s:e]
        lead = raw[: len(raw) - len(raw.lstrip())]
        trail = raw[len(raw.rstrip()) :]
        converted = convert_inflictor_expr(raw, HIT_FALLBACK[fn])
        if converted != raw.strip():
            edits.append((s, e, f"{lead}{converted}{trail}"))

    ias_pat = re.compile(r"\bInstantAttackSpec::(with_procs|plain)\s*\(")
    for m in ias_pat.finditer(text):
        open_paren = m.end() - 1
        close_paren = find_matching(text, open_paren, "(", ")")
        spans = split_top_level_spans(text[open_paren + 1 : close_paren], open_paren + 1)
        if len(spans) != 2:
            # Already has 3 arguments (credit supplied)
            continue
        fn_name = enclosing_fn_name(text, m.start())
        credit = INSTANT_ATTACK_CREDIT_BY_FN.get(fn_name or "", "dotaoss_core::Credit::Attack")
        # Insert `, <credit>` right before the closing paren (accounting for trailing comma)
        inner = text[open_paren + 1 : close_paren]
        stripped_r = inner.rstrip()
        if stripped_r.endswith(","):
            insert_at = open_paren + 1 + len(stripped_r)
            edits.append((insert_at, insert_at, f" {credit},"))
        else:
            insert_at = open_paren + 1 + len(stripped_r)
            edits.append((insert_at, insert_at, f", {credit}"))

    if not edits:
        return text
    edits.sort(key=lambda item: item[0], reverse=True)
    out = text
    for s, e, rep in edits:
        out = out[:s] + rep + out[e:]
    return out


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args(argv)

    roots = [
        ROOT / "crates/dotaoss_sim/src",
        ROOT / "crates/kits",
        ROOT / "crates/dotaoss_world/src",
    ]
    skip = {
        ROOT / "crates/dotaoss_sim/src/game/components/hit.rs",
    }
    targets = [
        p
        for r in roots
        for p in sorted(r.rglob("*.rs"))
        if p not in skip and "/project/" not in str(p)
    ]
    changed = 0
    for path in targets:
        original = path.read_text(encoding="utf-8")
        updated = transform_file(original)
        if updated != original:
            changed += 1
            if not args.check:
                path.write_text(updated, encoding="utf-8")
    if args.check:
        if changed:
            print(f"hit_credit: {changed} files out of date", file=sys.stderr)
            return 1
        print(f"hit_credit: OK ({len(targets)} files checked)")
        return 0
    print(f"hit_credit: updated {changed}/{len(targets)} files")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
