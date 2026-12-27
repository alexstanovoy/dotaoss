#!/usr/bin/env python3
"""Shrink-only architectural ratchets retiring legacy snapshotted/ad-hoc patterns.

Tracks four counts across production Rust sources (excluding `#[cfg(test)]` modules, `/tests/`,
and comments) and fails if any metric rises above its committed ceiling:

1. `stored_amp_bp`            — stored `*amp_bp: i32` fields (`ARCH-05` live spell-amp resolution).
2. `raw_broken`               — raw `.broken(` checks outside `systems/modifiers/flags.rs` (`ARCH-07`).
3. `hand_beat_is_multiple_of` — hand-written `.is_multiple_of(` cadence beat checks (`ARCH-06`).
4. `raw_widened_of`           — raw `widened_of(` / `widened_units_of(` calls (`ARCH-11`).

A line that matches a pattern and is not what the ratchet retires is listed in `ALLOWED` with the
reason; it is left out of the counts. An entry whose line is gone fails the check, so the list only
shrinks with the code.

Pass `--shrink` to rewrite `CEILINGS` in place to the current (lower) counts in the tree.
"""
from __future__ import annotations

import argparse
import json
import re
import sys
from pathlib import Path
from typing import NamedTuple

ROOT = Path(__file__).resolve().parent.parent

# BEGIN CEILINGS (managed by `tools/no_amp_snapshot.py --shrink`)
CEILINGS: dict[str, int] = {
    "stored_amp_bp": 0,
    "raw_broken": 0,
    "hand_beat_is_multiple_of": 0,
    "raw_widened_of": 0,
}
# END CEILINGS

_PATTERNS: dict[str, re.Pattern[str]] = {
    "stored_amp_bp": re.compile(r"\b\w*amp_bp\s*:\s*i32\b"),
    "raw_broken": re.compile(r"(?:\.|::)broken\s*\("),
    "hand_beat_is_multiple_of": re.compile(r"(?:\.|::)is_multiple_of\s*\("),
    "raw_widened_of": re.compile(r"(?<!fn )\bwidened_(?:units_)?of\s*\("),
}


class Allowed(NamedTuple):
    """One line of production code that a pattern matches and the ratchet leaves alone."""

    metric: str
    path: str
    line: str
    reason: str


_SIM = "crates/dotaoss_sim/src/game"
_KIT01 = "crates/kits/dotaoss_kit01/src"
_STATS = f"{_SIM}/components/stats.rs"
_FOLD = f"{_SIM}/systems/stats/mod.rs"
_LIVE_STAT = "a unit's own stat, folded anew from what it holds: what AmpRule::Live reads"
_HEAL = "healing, not spell damage, and summed anew at every fold of the stats"
_ITEM = "what an item's script gives its carrier: a constant of the item table"
_SETTLED = "worked out for one blow as it settles, and gone with the tick"

ALLOWED: tuple[Allowed, ...] = (
    Allowed(
        "stored_amp_bp",
        f"{_SIM}/systems/sand_king.rs",
        "pub damage_amp_bp: i32,",
        "Sand Storm keeps the amplification of its cast (SNAPSHOT_AMP), shown by "
        "sand_storm_kaya_drop_snapshots_spell_amp",
    ),
    Allowed("stored_amp_bp", _STATS, "pub physical_amp_bp: i32,", _LIVE_STAT),
    Allowed("stored_amp_bp", _STATS, "pub magic_amp_bp: i32,", _LIVE_STAT),
    Allowed("stored_amp_bp", _STATS, "pub pure_amp_bp: i32,", _LIVE_STAT),
    Allowed("stored_amp_bp", _STATS, "pub outgoing_ally_heal_amp_bp: i32,", _HEAL),
    Allowed("stored_amp_bp", _FOLD, "equilibrium_heal_amp_bp: i32,", _HEAL),
    Allowed("stored_amp_bp", _FOLD, "restoration_amp_bp: i32,", _HEAL),
    Allowed("stored_amp_bp", _FOLD, "incoming_heal_amp_bp: i32,", _HEAL),
    Allowed("stored_amp_bp", "crates/dotaoss_core/src/item.rs", "pub restoration_amp_bp: i32,", _ITEM),
    Allowed("stored_amp_bp", "crates/dotaoss_core/src/item.rs", "pub outgoing_heal_amp_bp: i32,", _ITEM),
    Allowed("stored_amp_bp", f"{_SIM}/systems/hitting.rs", "amp_bp: i32,", _SETTLED),
    Allowed("stored_amp_bp", f"{_SIM}/systems/enchantress.rs", "pub amp_bp: i32,", _SETTLED),
    Allowed(
        "raw_broken",
        f"{_KIT01}/beastmaster.rs",
        "if !self.broken(by) {",
        "the boar's poison has neither a script nor a row of its own here; Break stops it, shown by "
        "summon_razorback_ranks_1_to_4_stats_poison_slow_mana_cd_and_dispel",
    ),
    Allowed(
        "raw_broken",
        f"{_KIT01}/bounty_hunter.rs",
        "if self.carried_level(hero, Ab::BIG_GAME_HUNTER) == 0 || self.broken(hero) {",
        "its script says nothing of Break, and Dota 7.42a (build 7029) pays Big Game Hunter's gold to "
        "no scripted kill, broken or not, so that no row of PASSIVE_OVERRIDES can be shown",
    ),
    Allowed(
        "raw_broken",
        f"{_SIM}/systems/strike.rs",
        "if !is_warrior || self.broken(by) || !self.alive(on) || self.is_debuff_immune(on) {",
        "the Demonic Warrior's mana burn has neither an id nor a script here; Break stops it, shown "
        "by demonicon_warriors_mana_break_stops_under_break",
    ),
    Allowed(
        "raw_broken",
        f"{_SIM}/world.rs",
        "if self.broken(entity) {",
        "whether a body leaving the world is broken at all: every aura a Break silenced goes with it",
    ),
    Allowed(
        "raw_broken",
        f"{_SIM}/systems/fight.rs",
        "let was_broken = self.broken(body);",
        "read before the death takes the Break off, for the last acts of every passive the body had",
    ),
)

_CFG_TEST_RE = re.compile(
    r"#\s*\[\s*cfg\s*\(\s*(?:test|any\s*\(\s*test\s*,\s*feature\s*=\s*(?:\"testing\"|\s+)\s*\))\s*\)\s*\]"
)
_CFG_TEST_EXACT_RE = re.compile(
    r'#\s*\[\s*cfg\s*\(\s*(?:test|any\s*\(\s*test\s*,\s*feature\s*=\s*"testing"\s*\))\s*\)\s*\]'
)
_CEILING_BLOCK = re.compile(
    r"(# BEGIN CEILINGS \(managed by `tools/no_amp_snapshot\.py --shrink`\)\n)"
    r"CEILINGS: dict\[str, int\] = \{.*?\}\n"
    r"(# END CEILINGS)",
    re.S,
)


def strip_comments_and_strings(text: str) -> str:
    """Replaces Rust comments and string/char literals with spaces while preserving newlines."""
    out: list[str] = []
    i = 0
    n = len(text)
    while i < n:
        ch = text[i]
        # Line comment //
        if ch == "/" and i + 1 < n and text[i + 1] == "/":
            while i < n and text[i] != "\n":
                out.append(" ")
                i += 1
            continue
        # Nested block comment /* ... */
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
        # Raw string r#"..."# or br#"..."#
        if ch in ("r", "b") and (i == 0 or not (text[i - 1].isalnum() or text[i - 1] == "_")):
            j = i + 1 if ch == "r" else (i + 2 if i + 1 < n and text[i + 1] == "r" else -1)
            if j > 0:
                hashes = 0
                while j < n and text[j] == "#":
                    hashes += 1
                    j += 1
                if j < n and text[j] == '"':
                    end_delim = '"' + ("#" * hashes)
                    out.extend(" " for _ in range(j + 1 - i))
                    i = j + 1
                    while i < n:
                        if text.startswith(end_delim, i):
                            out.extend(" " for _ in range(len(end_delim)))
                            i += len(end_delim)
                            break
                        out.append("\n" if text[i] == "\n" else " ")
                        i += 1
                    continue
        # Normal / byte string "..."
        if ch == '"':
            out.append(" ")
            i += 1
            while i < n:
                if text[i] == "\\" and i + 1 < n:
                    out.append(" ")
                    out.append("\n" if text[i + 1] == "\n" else " ")
                    i += 2
                elif text[i] == '"':
                    out.append(" ")
                    i += 1
                    break
                else:
                    out.append("\n" if text[i] == "\n" else " ")
                    i += 1
            continue
        # Character literal 'x' / '\n' (distinguish from lifetime 'a / 'static)
        if ch == "'" and i + 1 < n:
            if text[i + 1] == "\\":
                end = text.find("'", i + 2)
                if end != -1 and end - i <= 12:
                    out.extend(" " for _ in range(end + 1 - i))
                    i = end + 1
                    continue
            elif i + 2 < n and text[i + 2] == "'":
                out.append("   ")
                i += 3
                continue
        out.append(ch)
        i += 1
    return "".join(out)


def _skip_balanced(text: str, pos: int, open_ch: str, close_ch: str) -> int:
    depth = 0
    n = len(text)
    while pos < n:
        c = text[pos]
        if c == open_ch:
            depth += 1
        elif c == close_ch:
            depth -= 1
            if depth == 0:
                return pos + 1
        pos += 1
    return n


def strip_cfg_test(text: str) -> str:
    """Strips only constructs annotated with `#[cfg(test)]` (brace-aware, never truncating the file)."""
    cleaned = strip_comments_and_strings(text)
    out: list[str] = []
    pos = 0
    n = len(cleaned)
    while pos < n:
        m = _CFG_TEST_RE.search(cleaned, pos)
        if not m:
            out.append(cleaned[pos:])
            break
        if "any" in m.group(0) and not _CFG_TEST_EXACT_RE.fullmatch(text[m.start() : m.end()]):
            out.append(cleaned[pos : m.end()])
            pos = m.end()
            continue
        out.append(cleaned[pos : m.start()])
        i = m.end()
        # Skip whitespace and any sibling outer attributes #[...] stacked on the same item.
        while i < n:
            while i < n and cleaned[i].isspace():
                i += 1
            if i + 1 < n and cleaned[i] == "#" and cleaned[i + 1] == "[":
                i = _skip_balanced(cleaned, i + 1, "[", "]")
            else:
                break
        # Advance across the single annotated item: block `{...}`, statement `;`, or struct field `,`.
        paren = 0
        bracket = 0
        while i < n:
            c = cleaned[i]
            if c == "(":
                paren += 1
            elif c == ")":
                paren = max(0, paren - 1)
            elif c == "[":
                bracket += 1
            elif c == "]":
                bracket = max(0, bracket - 1)
            elif paren == 0 and bracket == 0:
                if c == "{":
                    i = _skip_balanced(cleaned, i, "{", "}")
                    break
                if c in (";", ","):
                    i += 1
                    break
                if c == "}":
                    # Last struct field without trailing comma: stop before enclosing `}`.
                    break
            i += 1
        # Preserve line count for diagnostics.
        out.append("\n" * cleaned[m.start() : i].count("\n"))
        pos = i
    return "".join(out)


def strip_comments(text: str) -> str:
    return strip_comments_and_strings(text)


def stale_allowances(root: Path = ROOT, allowed: tuple[Allowed, ...] = ALLOWED) -> list[str]:
    """The entries of `allowed` that name no line, or more than one, of the tree under `root`.

    A file missing from a tree other than the repository's says nothing of its entry."""
    problems = []
    for entry in allowed:
        path = root / entry.path
        if not path.is_file():
            found = 0 if root == ROOT else 1
        else:
            code = strip_cfg_test(path.read_text(encoding="utf-8"))
            found = sum(line.strip() == entry.line for line in code.splitlines())
        if found != 1:
            problems.append(f"{entry.metric}: allowed line found {found} times, not once: {entry.path}: {entry.line}")
    return problems


def _counted(metric: str, path: str, code: str, allowed: tuple[Allowed, ...]) -> int:
    left_alone = {entry.line for entry in allowed if (entry.metric, entry.path) == (metric, path)}
    return sum(
        len(_PATTERNS[metric].findall(line)) for line in code.splitlines() if line.strip() not in left_alone
    )


def measure_tree(
    root: Path = ROOT, allowed: tuple[Allowed, ...] = ALLOWED
) -> tuple[dict[str, int], dict[str, dict[str, int]]]:
    """Returns `(totals, per_file_counts)` for all four ratchet metrics under `root`, without the
    lines of `allowed`."""
    totals: dict[str, int] = {k: 0 for k in CEILINGS}
    per_file: dict[str, dict[str, int]] = {k: {} for k in CEILINGS}

    crates: list[tuple[str, bool]] = [
        ("crates/dotaoss_sim/src", True),
        ("crates/dotaoss_world/src", True),
        ("crates/dotaoss_core/src", False),
    ]
    kits_dir = root / "crates/kits"
    if kits_dir.is_dir():
        for kit in sorted(kits_dir.iterdir()):
            if kit.is_dir() and (kit / "src").is_dir():
                crates.append((f"crates/kits/{kit.name}/src", True))
    for crate_rel, is_world in crates:
        crate_dir = root / crate_rel
        if not crate_dir.is_dir():
            continue
        for path in sorted(crate_dir.rglob("*.rs")):
            rel_in_crate = path.relative_to(crate_dir).as_posix()
            if "/tests/" in f"/{rel_in_crate}" or rel_in_crate.endswith("_tests.rs"):
                continue
            rel_full = path.relative_to(root).as_posix()
            code = strip_cfg_test(path.read_text(encoding="utf-8"))

            amp_n = _counted("stored_amp_bp", rel_full, code, allowed)
            if amp_n:
                totals["stored_amp_bp"] += amp_n
                per_file["stored_amp_bp"][rel_full] = amp_n

            if is_world:
                if rel_in_crate != "game/systems/modifiers/flags.rs":
                    brk_n = _counted("raw_broken", rel_full, code, allowed)
                    if brk_n:
                        totals["raw_broken"] += brk_n
                        per_file["raw_broken"][rel_full] = brk_n

                beat_n = _counted("hand_beat_is_multiple_of", rel_full, code, allowed)
                if beat_n:
                    totals["hand_beat_is_multiple_of"] += beat_n
                    per_file["hand_beat_is_multiple_of"][rel_full] = beat_n

                wide_n = _counted("raw_widened_of", rel_full, code, allowed)
                if wide_n:
                    totals["raw_widened_of"] += wide_n
                    per_file["raw_widened_of"][rel_full] = wide_n

    return totals, per_file


def check_ceilings(
    counts: dict[str, int],
    ceilings: dict[str, int] = CEILINGS,
) -> list[str]:
    problems: list[str] = []
    for key, cap in ceilings.items():
        cur = counts.get(key, 0)
        if cur > cap:
            problems.append(f"{key}: {cur} exceeds ceiling {cap} (+{cur - cap})")
    return problems


def rewrite_ceilings(script_path: Path, new_ceilings: dict[str, int]) -> bool:
    """Rewrites `CEILINGS` in `script_path` in place; returns True if the file changed."""
    original = script_path.read_text(encoding="utf-8")
    body_lines = [f'    "{k}": {new_ceilings[k]},' for k in CEILINGS]
    replacement = (
        r"\1CEILINGS: dict[str, int] = {\n"
        + "\n".join(body_lines)
        + "\n}\n\\2"
    )
    updated, n = _CEILING_BLOCK.subn(replacement, original, count=1)
    if n != 1:
        raise RuntimeError(f"could not locate CEILINGS block in {script_path}")
    if updated == original:
        return False
    script_path.write_text(updated, encoding="utf-8")
    return True


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Enforce shrink-only architectural ratchets.")
    parser.add_argument("--root", default=str(ROOT), help="Repository root to scan.")
    parser.add_argument(
        "--shrink",
        action="store_true",
        help="Lower CEILINGS in place to current measured counts (refuses to raise any ceiling).",
    )
    parser.add_argument(
        "--script-path",
        default=str(Path(__file__).resolve()),
        help="Path to the ratchet script whose CEILINGS block `--shrink` updates.",
    )
    parser.add_argument("--json", action="store_true", help="Emit counts and ceilings as JSON.")
    args = parser.parse_args(argv)

    root = Path(args.root).resolve()
    counts, per_file = measure_tree(root)
    problems = check_ceilings(counts, CEILINGS) + stale_allowances(root)

    if args.json:
        print(json.dumps({"counts": counts, "ceilings": CEILINGS, "problems": problems}, indent=2))
        return 1 if problems else 0

    if problems:
        for p in problems:
            print(f"no_amp_snapshot: FAIL {p}", file=sys.stderr)
        return 1

    if args.shrink:
        shrunk = {k: min(CEILINGS[k], counts[k]) for k in CEILINGS}
        changed = rewrite_ceilings(Path(args.script_path), shrunk)
        if changed:
            print(f"no_amp_snapshot: shrunk ceilings -> {shrunk}")
        else:
            print(f"no_amp_snapshot: ceilings already tight ({shrunk})")
        return 0

    slack = {k: CEILINGS[k] - counts[k] for k in CEILINGS if counts[k] < CEILINGS[k]}
    summary = " ".join(f"{k}={counts[k]}/{CEILINGS[k]}" for k in CEILINGS)
    note = f" (run --shrink to lower: {slack})" if slack else ""
    print(f"no_amp_snapshot: OK {summary} allowed={len(ALLOWED)}{note}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
