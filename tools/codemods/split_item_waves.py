#!/usr/bin/env python3
"""Deterministic, idempotent codemod for semantic item-runtime table splits.

Rewrites field accesses from the legacy monolithic `item_wave_c`, `item_wave_d`,
and `item_wave_e` world state structs to their semantically split replacements:

- `item_wave_c.attack_proc_waits`      -> `item_proc_waits.attack_proc_waits`
- `item_wave_c.gem_scans`              -> `item_detection.gem_scans`
- `item_wave_c.hidden_entities`        -> `item_detection.hidden_entities`
- `item_wave_c.pathing_caps`           -> `motion_assist.pathing_caps`
- `item_wave_c.grapple_pulls`          -> `motion_assist.grapple_pulls`
- `item_wave_c.cast_last_seen`         -> `cast_tracking.cast_last_seen`
- `item_wave_c.cast_instances`         -> `cast_tracking.cast_instances`
- `item_wave_c.executing`              -> `cast_tracking.executing`
- `item_wave_c.reflecting`             -> `cast_tracking.reflecting`
- `item_wave_c.echo_cast`              -> `cast_tracking.echo_cast` (or `self.is_echo_cast()` in kits)
- `item_wave_c.reflect_debuff_amp_pct` -> `cast_tracking.reflect_debuff_amp_pct` (or `self.reflect_debuff_amp_pct()` in kits)
- `item_wave_c.temp_mana_fractions`    -> `temp_mana.temp_mana_fractions`
- `item_wave_c.dust_zones`             -> `item_zones.dust_zones`
- `item_wave_c.smoke_spreads`          -> `item_zones.smoke_spreads`
- `item_wave_c.echo_cooldowns`         -> `item_proc_counters.echo_cooldowns`
- `item_wave_c.spell_proc_cooldowns`   -> `item_proc_counters.spell_proc_cooldowns`
- `item_wave_d.ground_distillers`      -> `soul_bottles.ground_distillers`
- `item_wave_e.manta_splits`           -> `manta.splits`
- `item_wave_e.manta_illusions`        -> `manta.illusions`
- `item_wave_e.channeling_meteors`     -> `meteor_channels.channeling`
- `item_wave_e.aeon_procs`             -> `item_proc_counters.aeon_procs`
- `item_wave_e.static_charge_draws`    -> `item_proc_counters.static_charge_draws`

Usage:
    python3 tools/codemods/split_item_waves.py          # apply in-place
    python3 tools/codemods/split_item_waves.py --check  # verify zero diffs
"""

from __future__ import annotations

import argparse
import pathlib
import re
import sys

REPO_ROOT = pathlib.Path(__file__).resolve().parents[2]

TARGET_ROOTS = [
    REPO_ROOT / "crates" / "dotaoss_sim" / "src",
    REPO_ROOT / "crates" / "dotaoss_world" / "src",
    REPO_ROOT / "crates" / "kits",
]

EXCLUDED_PREFIXES = [
    REPO_ROOT / "crates" / "dotaoss_sim" / "src" / "game" / "project",
]

FIELD_REWRITES: list[tuple[str, str, str, str]] = [
    ("item_wave_c", "attack_proc_waits", "item_proc_waits", "attack_proc_waits"),
    ("item_wave_c", "gem_scans", "item_detection", "gem_scans"),
    ("item_wave_c", "hidden_entities", "item_detection", "hidden_entities"),
    ("item_wave_c", "pathing_caps", "motion_assist", "pathing_caps"),
    ("item_wave_c", "grapple_pulls", "motion_assist", "grapple_pulls"),
    ("item_wave_c", "cast_last_seen", "cast_tracking", "cast_last_seen"),
    ("item_wave_c", "cast_instances", "cast_tracking", "cast_instances"),
    ("item_wave_c", "executing", "cast_tracking", "executing"),
    ("item_wave_c", "reflecting", "cast_tracking", "reflecting"),
    ("item_wave_c", "echo_cast", "cast_tracking", "echo_cast"),
    ("item_wave_c", "reflect_debuff_amp_pct", "cast_tracking", "reflect_debuff_amp_pct"),
    ("item_wave_c", "temp_mana_fractions", "temp_mana", "temp_mana_fractions"),
    ("item_wave_c", "dust_zones", "item_zones", "dust_zones"),
    ("item_wave_c", "smoke_spreads", "item_zones", "smoke_spreads"),
    ("item_wave_c", "echo_cooldowns", "item_proc_counters", "echo_cooldowns"),
    ("item_wave_c", "spell_proc_cooldowns", "item_proc_counters", "spell_proc_cooldowns"),
    ("item_wave_d", "ground_distillers", "soul_bottles", "ground_distillers"),
    ("item_wave_e", "manta_splits", "manta", "splits"),
    ("item_wave_e", "manta_illusions", "manta", "illusions"),
    ("item_wave_e", "channeling_meteors", "meteor_channels", "channeling"),
    ("item_wave_e", "aeon_procs", "item_proc_counters", "aeon_procs"),
    ("item_wave_e", "static_charge_draws", "item_proc_counters", "static_charge_draws"),
]


def is_excluded(path: pathlib.Path) -> bool:
    for prefix in EXCLUDED_PREFIXES:
        try:
            path.relative_to(prefix)
            return True
        except ValueError:
            pass
    return False


def is_kit_file(path: pathlib.Path) -> bool:
    try:
        path.relative_to(REPO_ROOT / "crates" / "kits")
        return True
    except ValueError:
        return False


def transform_source(path: pathlib.Path, source: str) -> str:
    out = source
    if is_kit_file(path):
        out = re.sub(
            r"\bself\s*\.\s*item_wave_c\s*\.\s*echo_cast\b(?!\s*=)",
            "self.is_echo_cast()",
            out,
        )
        out = re.sub(
            r"\bself\s*\.\s*item_wave_c\s*\.\s*reflect_debuff_amp_pct\b(?!\s*=)",
            "self.reflect_debuff_amp_pct()",
            out,
        )
    for old_owner, old_field, new_owner, new_field in FIELD_REWRITES:
        pattern = re.compile(
            rf"\.{old_owner}(\s*)\.{old_field}\b"
        )
        out = pattern.sub(rf".{new_owner}\1.{new_field}", out)
    return out


def iter_rs_files() -> list[pathlib.Path]:
    files: list[pathlib.Path] = []
    for root in TARGET_ROOTS:
        if not root.exists():
            continue
        for path in sorted(root.rglob("*.rs")):
            if not is_excluded(path):
                files.append(path)
    return files


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--check",
        action="store_true",
        help="Verify no files need changes without modifying them.",
    )
    args = parser.parse_args(argv)

    files = iter_rs_files()
    changed: list[pathlib.Path] = []
    for path in files:
        before = path.read_text(encoding="utf-8")
        after = transform_source(path, before)
        if after != before:
            changed.append(path)
            if not args.check:
                path.write_text(after, encoding="utf-8")

    if args.check:
        if changed:
            for path in changed:
                print(f"split_item_waves: needs update: {path.relative_to(REPO_ROOT)}")
            return 1
        print(f"split_item_waves: OK ({len(files)} files checked)")
        return 0

    print(f"split_item_waves: updated {len(changed)} of {len(files)} files")
    return 0


if __name__ == "__main__":
    sys.exit(main())
