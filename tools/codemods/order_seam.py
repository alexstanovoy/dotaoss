#!/usr/bin/env python3
"""Deterministic, idempotent codemod for the ORDER seam:
1. Replaces `.max(1) - 1` rank indexing sites across dotaoss_sim (non-projection) and kits
   with explicit `dotaoss_core::Rank::learned(...)` lookups.
2. Replaces ad-hoc `self.item_wave_c.reflecting` reads across dotaoss_sim (non-projection,
   outside spell_shields/state) and kits with `self.is_reflecting_cast()`.

Usage:
    python3 tools/codemods/order_seam.py [--check]
"""

from __future__ import annotations

import argparse
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[2]


def find_matching_backward(text: str, close_paren: int) -> int:
    depth = 0
    i = close_paren
    while i >= 0:
        ch = text[i]
        if ch == ")":
            depth += 1
        elif ch == "(":
            depth -= 1
            if depth == 0:
                return i
        i -= 1
    raise ValueError(f"Unmatched ) at {close_paren}")


def replace_max_one_minus_one(text: str) -> str:
    # 1. `usize::from(<expr>.max(1) - 1)`
    pat_usize = re.compile(r"usize::from\(")
    out = text
    idx = 0
    while True:
        m = pat_usize.search(out, idx)
        if not m:
            break
        open_p = m.end() - 1
        # match forward
        depth = 0
        close_p = -1
        for i in range(open_p, len(out)):
            if out[i] == "(":
                depth += 1
            elif out[i] == ")":
                depth -= 1
                if depth == 0:
                    close_p = i
                    break
        if close_p == -1:
            break
        inner = out[open_p + 1 : close_p]
        mm = re.fullmatch(r"([\s\S]+?)\.max\(1\)\s*-\s*1", inner.strip())
        if mm:
            expr = mm.group(1).strip()
            rep = f"dotaoss_core::Rank::learned({expr}).map_or(0, dotaoss_core::Rank::index)"
            out = out[: m.start()] + rep + out[close_p + 1 :]
            idx = m.start() + len(rep)
        else:
            idx = m.end()

    # 2. `i32::from(<expr>.max(1) - 1)`
    out = re.sub(
        r"i32::from\(([^()]+)\.max\(1\)\s*-\s*1\)",
        r"dotaoss_core::Rank::learned(\1).map_or(0, |rank| rank.index() as i32)",
        out,
    )

    # 3. `let <var> = <expr>.max(1) - 1;` (u8 zero-based level)
    out = re.sub(
        r"(=\s*)([A-Za-z0-9_.:]+\([^;\n]+\)|[A-Za-z0-9_.]+)\.max\(1\)\s*-\s*1;",
        r"\1dotaoss_core::Rank::learned(\2).map_or(0, |rank| rank.level() - 1);",
        out,
    )
    return out


def replace_reflecting_reads(text: str, allow_reflect: bool) -> str:
    if not allow_reflect:
        return text
    # Replace read-only `self.item_wave_c.reflecting` / `self.cast_tracking.reflecting` (not assignments)
    return re.sub(
        r"\bself\.(?:item_wave_c|cast_tracking)\.reflecting\b(?!\s*=)",
        "self.is_reflecting_cast()",
        text,
    )


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args(argv)

    roots = [
        ROOT / "crates/dotaoss_sim/src",
        ROOT / "crates/kits",
    ]
    no_reflect_files = {
        ROOT / "crates/dotaoss_sim/src/game/systems/item_runtime/spell_shields.rs",
        ROOT / "crates/dotaoss_sim/src/game/systems/item_runtime/state.rs",
    }

    targets = [
        p
        for r in roots
        for p in sorted(r.rglob("*.rs"))
        if "/project/" not in str(p)
    ]
    changed = 0
    for path in targets:
        original = path.read_text(encoding="utf-8")
        updated = replace_max_one_minus_one(original)
        updated = replace_reflecting_reads(updated, path not in no_reflect_files)
        if updated != original:
            changed += 1
            if not args.check:
                path.write_text(updated, encoding="utf-8")

    if args.check:
        if changed:
            print(f"order_seam: {changed} files out of date", file=sys.stderr)
            return 1
        print(f"order_seam: OK ({len(targets)} files checked)")
        return 0
    print(f"order_seam: updated {changed}/{len(targets)} files")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
