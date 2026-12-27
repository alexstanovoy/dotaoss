#!/usr/bin/env python3
"""Split `crates/dotaoss_world` into `crates/dotaoss_sim`, nested `crates/kits/dotaoss_kit01..10`,
and the thin `#![forbid(unsafe_code)]` facade `crates/dotaoss_world`.

Design guarantees:
- Nested hero kit crates: `crates/kits/dotaoss_kit01/` .. `crates/kits/dotaoss_kit10/`
  (package names `dotaoss_kit01` .. `dotaoss_kit10`, workspace member `"crates/kits/*"`).
- Committed fixed 10-kit hero partition (`KIT_RANGES`), cross-checked against `KIT_BUCKETS`
  in `coverage_determinism.rs` and all 128 heroes (never drifts with line counts).
- Explicit argument table: `World::new(&KITS)` / `Match::new_with(&KITS, ...)` /
  `SeatedBuilder::build_with(&KITS)` (zero global lock singletons, zero `unsafe` init hooks).
- Engine named `dotaoss_sim`, thin facade named `dotaoss_world`.
- Zero blanket warning suppressions anywhere in generated or modified crates.
- Preserves EVERY `#[test]` function (including inline `#[cfg(test)]` modules in hero files)
  and EVERY hero scenario module (including single-file hero scenarios), failing closed if
  even one test name or scenario module differs.
"""

from __future__ import annotations

import argparse
import collections
from pathlib import Path
import re
import shutil
import subprocess

SCRIPT_DIR = Path(__file__).resolve().parent

# Committed fixed alphabetical hero ranges matching `KIT_BUCKETS` in `coverage_determinism.rs`.
# Never rebalance dynamically by line count so kit pins and boundaries stay frozen across edits.
KIT_RANGES: tuple[tuple[str, str, str], ...] = (
    ("kit01", "abaddon", "bounty_hunter"),
    ("kit02", "brewmaster", "dazzle"),
    ("kit03", "death_prophet", "furion"),
    ("kit04", "grimstroke", "kunkka"),
    ("kit05", "largo", "mars"),
    ("kit06", "medusa", "oracle"),
    ("kit07", "pangolier", "ringmaster"),
    ("kit08", "rubick", "spirit_breaker"),
    ("kit09", "storm_spirit", "ursa"),
    ("kit10", "vengefulspirit", "zeus"),
)

COMPANION_FILES: dict[str, str] = {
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

SERVER_KIT_METHODS: tuple[str, ...] = (
    "arena_duel",
    "fountain_duel",
    "arena_duel_at",
    "arena_duel_facing",
    "arena_duel_held",
    "arena_duel_fog",
    "arena_trio",
    "arena_vs_two",
)


def replace_once(text: str, old: str, new: str, label: str) -> str:
    """Replace `old` with `new`, failing loudly unless `old` occurs exactly once."""
    count = text.count(old)
    if count != 1:
        raise SystemExit(
            f"recut: replace_once({label!r}) expected 1 occurrence, found {count}"
        )
    return text.replace(old, new, 1)


def replace_all_required(text: str, old: str, new: str, label: str, min_count: int = 1) -> str:
    """Replace all occurrences of `old` with `new`, failing unless at least `min_count` occur."""
    count = text.count(old)
    if count < min_count:
        raise SystemExit(
            f"recut: replace_all_required({label!r}) expected >= {min_count} occurrences, found {count}"
        )
    return text.replace(old, new)


def sub_once(pattern: str, repl: str, text: str, label: str, flags: int = 0) -> str:
    """Regex substitute failing loudly unless `pattern` matches exactly once."""
    updated, count = re.subn(pattern, repl, text, flags=flags)
    if count != 1:
        raise SystemExit(
            f"recut: sub_once({label!r}) expected 1 match, found {count}"
        )
    return updated


def close_delim(text: str, idx: int, opener: str = "{", closer: str = "}") -> int:
    """Return index immediately past the matching closing delimiter, skipping strings/comments."""
    depth = 0
    n = len(text)
    while idx < n:
        ch = text[idx]
        if text.startswith("//", idx):
            nl = text.find("\n", idx)
            idx = n if nl == -1 else nl + 1
            continue
        if text.startswith("/*", idx):
            end = text.find("*/", idx + 2)
            idx = n if end == -1 else end + 2
            continue
        if ch == '"':
            idx += 1
            while idx < n and text[idx] != '"':
                idx += 2 if text[idx] == "\\" else 1
            idx += 1
            continue
        if ch == "'":
            m = re.match(r"'(\\.[^']*|[^\\'])'", text[idx : idx + 12])
            if m:
                idx += m.end()
                continue
        if ch == opener:
            depth += 1
        elif ch == closer:
            depth -= 1
            if depth == 0:
                return idx + 1
        idx += 1
    raise SystemExit("recut: unbalanced delimiter while scanning Rust source")


def strip_comments_and_strings(text: str) -> str:
    """Replace comments and string literals (including raw strings) with spaces."""
    out: list[str] = []
    i = 0
    n = len(text)
    while i < n:
        ch = text[i]
        if text.startswith("//", i):
            nl = text.find("\n", i)
            i = n if nl == -1 else nl
            out.append(" ")
        elif text.startswith("/*", i):
            depth = 1
            i += 2
            while i < n and depth > 0:
                if text.startswith("/*", i):
                    depth += 1
                    i += 2
                elif text.startswith("*/", i):
                    depth -= 1
                    i += 2
                else:
                    i += 1
            out.append(" ")
        elif ch in ("r", "b", "c") and (i == 0 or not (text[i - 1].isalnum() or text[i - 1] == "_")):
            j = i + 1 if ch == "r" else (i + 2 if i + 1 < n and text[i + 1] == "r" else -1)
            if j > 0:
                hashes = 0
                while j < n and text[j] == "#":
                    hashes += 1
                    j += 1
                if j < n and text[j] == '"':
                    end_delim = '"' + ("#" * hashes)
                    end = text.find(end_delim, j + 1)
                    i = n if end == -1 else end + len(end_delim)
                    out.append(" ")
                    continue
            out.append(ch)
            i += 1
        elif ch == '"':
            i += 1
            while i < n and text[i] != '"':
                i += 2 if text[i] == "\\" else 1
            i += 1
            out.append(" ")
        else:
            out.append(ch)
            i += 1
    return "".join(out)


_TEST_FN_RE = re.compile(
    r"#\[\s*(?:(?:core|std)::prelude::v\d+::)?test\s*\]"
    r"(?:\s*#\[[^\]]*\])*"
    r"\s*(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?(?:unsafe\s+)?fn\s+([A-Za-z_][A-Za-z0-9_]*)\b"
)


def collect_rust_test_names(roots: list[Path]) -> collections.Counter[str]:
    """Collect the multiset of all `#[test]` function names across every `.rs` file under `roots`."""
    counts: collections.Counter[str] = collections.Counter()
    for root in roots:
        if not root.exists():
            continue
        files = [root] if root.is_file() else sorted(root.rglob("*.rs"))
        for path in files:
            if path.suffix != ".rs":
                continue
            cleaned = strip_comments_and_strings(path.read_text(encoding="utf-8"))
            for match in _TEST_FN_RE.finditer(cleaned):
                counts[match.group(1)] += 1
    return counts


def assert_test_names_preserved(
    before: collections.Counter[str],
    after: collections.Counter[str],
    stage: str,
) -> None:
    """Fail closed if any `#[test]` function disappeared or changed multiplicity."""
    if before != after:
        missing = sorted((before - after).elements())
        extra = sorted((after - before).elements())
        raise SystemExit(
            f"recut: #[test] preservation invariant violated at `{stage}`: "
            f"missing={missing[:20]} (total {len(missing)}), extra={extra[:20]} (total {len(extra)})"
        )


def discover_heroes(crates_dir: Path) -> set[str]:
    return {
        p.parent.name for p in crates_dir.glob("dotaoss_data/src/heroes/*/data.rs")
    }


def partition_heroes(
    crates_dir: Path,
    systems_dir: Path,
    num_kits: int = 10,
    cov_test_src: str | None = None,
) -> tuple[list[list[str]], dict[str, str], tuple[str, ...]]:
    """Assign every discovered hero to its committed fixed alphabetical range in `KIT_RANGES`."""
    if num_kits != len(KIT_RANGES):
        raise SystemExit(
            f"recut: --kits must match committed KIT_RANGES ({len(KIT_RANGES)}), got {num_kits}"
        )

    heroes = discover_heroes(crates_dir)
    if not heroes:
        raise SystemExit(f"recut: no heroes discovered under {crates_dir}/dotaoss_data/src/heroes")

    system_owners: set[str] = set()
    for path in sorted(systems_dir.glob("*.rs")):
        stem = path.stem
        if stem in heroes or stem in COMPANION_FILES:
            system_owners.add(COMPANION_FILES.get(stem, stem))
    if system_owners != heroes:
        missing = sorted(heroes - system_owners)
        extra = sorted(system_owners - heroes)
        raise SystemExit(f"recut: hero mismatch (missing={missing}, extra={extra})")

    if cov_test_src is not None:
        cov_buckets = tuple(
            re.findall(r'\("(kit\d{2})",\s*"(\w+)",\s*"(\w+)"\)', cov_test_src)
        )
        if cov_buckets != KIT_RANGES:
            raise SystemExit(
                f"recut: KIT_RANGES disagrees with KIT_BUCKETS in coverage_determinism.rs: "
                f"{KIT_RANGES} != {cov_buckets}"
            )

    groups: list[list[str]] = [[] for _ in KIT_RANGES]
    hero_to_kit: dict[str, str] = {}
    for hero in sorted(heroes):
        matches = [
            idx
            for idx, (_, first, last) in enumerate(KIT_RANGES)
            if first <= hero <= last
        ]
        if len(matches) != 1:
            raise SystemExit(
                f"recut: hero `{hero}` matched {len(matches)} committed KIT_RANGES entries"
            )
        idx = matches[0]
        groups[idx].append(hero)
        hero_to_kit[hero] = KIT_RANGES[idx][0]

    for (kit, first, last), grp in zip(KIT_RANGES, groups):
        if not grp or grp[0] != first or grp[-1] != last:
            actual = (grp[0], grp[-1]) if grp else ("<empty>", "<empty>")
            raise SystemExit(
                f"recut: committed range for {kit} expected ({first!r}..={last!r}), got {actual!r}"
            )

    if len(hero_to_kit) != len(heroes):
        raise SystemExit(
            f"recut: partitioned {len(hero_to_kit)} heroes, expected {len(heroes)}"
        )

    kit_names = tuple(kit for kit, _, _ in KIT_RANGES)
    return groups, hero_to_kit, kit_names


def collect_scenario_hero_modules(scenarios_dir: Path) -> dict[str, str]:
    """Return `{module_name: relative_path_under_tests_heroes}` for both folder and single-file hero scenarios."""
    mapping: dict[str, str] = {}
    heroes_root = scenarios_dir / "tests/heroes"
    for p in sorted(heroes_root.glob("*/mod.rs")):
        mapping[p.parent.name] = f"{p.parent.name}/mod.rs"
    for p in sorted(heroes_root.glob("*.rs")):
        mapping[p.stem] = p.name
    return mapping


def _split_top_level(text: str, sep: str = ",") -> list[str]:
    parts: list[str] = []
    depth = 0
    cur: list[str] = []
    for ch in text:
        if ch in "([{<":
            depth += 1
        elif ch in ")]}>":
            depth = max(0, depth - 1)
        if ch == sep and depth == 0:
            parts.append("".join(cur))
            cur = []
        else:
            cur.append(ch)
    parts.append("".join(cur))
    return parts


TRAIT_METHOD_HINTS: dict[str, tuple[str, ...]] = {
    "AbilityModifier": (".input(",),
}


def _filter_use_tree(
    tree: str,
    used_idents: set[str],
    used_path_heads: set[str],
    body_code: str,
    parent_seg: str = "",
) -> str | None:
    """Prune unused leaves from a Rust `use` tree without altering semantics."""
    s = tree.strip()
    if not s:
        return None
    if s == "*" or s.endswith("::*"):
        return s
    if "{" in s:
        brace = s.index("{")
        end = close_delim(s, brace, "{", "}")
        prefix = s[:brace].strip()
        tail = s[end:].strip()
        if tail:
            return s
        prefix_clean = prefix.rstrip(":").strip()
        last_seg = prefix_clean.split("::")[-1] if prefix_clean else parent_seg
        inner = s[brace + 1 : end - 1]
        kept: list[str] = []
        for item in _split_top_level(inner, ","):
            sub = _filter_use_tree(item, used_idents, used_path_heads, body_code, last_seg)
            if sub:
                kept.append(sub)
        if not kept:
            return None
        if len(kept) == 1 and kept[0] == "self":
            return prefix_clean
        if len(kept) == 1 and not kept[0].startswith("self "):
            return f"{prefix}{kept[0]}"
        return f"{prefix}{{{', '.join(kept)}}}"
    if " as " in s:
        lhs, rhs = s.rsplit(" as ", 1)
        alias = rhs.strip()
        if alias == "_":
            return s
        lhs_leaf = lhs.strip().split("::")[-1]
        if lhs_leaf in TRAIT_METHOD_HINTS and any(h in body_code for h in TRAIT_METHOD_HINTS[lhs_leaf]):
            return s
        if lhs_leaf in ("rules", "stats") or (alias.islower() and len(alias) <= 2):
            return s if alias in used_path_heads else None
        return s if alias in used_idents else None
    if s == "self":
        return s if parent_seg in used_idents else None
    leaf = s.split("::")[-1].strip()
    if leaf in TRAIT_METHOD_HINTS and any(h in body_code for h in TRAIT_METHOD_HINTS[leaf]):
        return s
    if leaf in ("rules", "stats"):
        return s if leaf in used_path_heads else None
    return s if leaf in used_idents else None


def prune_unused_imports(
    source: str,
    keep_pub_use: bool = True,
    used_code_override: str | None = None,
) -> str:
    """Remove unused private `use ...;` items from a generated/split Rust file."""
    use_re = re.compile(
        r"(?m)^(?P<attrs>(?:[ \t]*#\[[^\n]*\]\n)*)(?P<vis>pub(?:\([^)]*\))?[ \t]+)?use[ \t]+(?P<tree>[^;]+);[ \t]*\n?"
    )
    spans: list[tuple[int, int, str, str, str]] = []
    for m in use_re.finditer(source):
        attrs = m.group("attrs") or ""
        vis = m.group("vis") or ""
        if "#[cfg(" in attrs:
            continue
        if vis and keep_pub_use:
            continue
        spans.append((m.start(), m.end(), attrs, vis, m.group("tree")))

    if not spans:
        return source

    if used_code_override is not None:
        body_code = strip_comments_and_strings(used_code_override)
    else:
        body_parts: list[str] = []
        pos = 0
        for start, end, _, _, _ in spans:
            body_parts.append(source[pos:start])
            pos = end
        body_parts.append(source[pos:])
        body_code = strip_comments_and_strings("".join(body_parts))

    used_idents = set(re.findall(r"(?<![:\.\w])([A-Za-z_][A-Za-z0-9_]*)\b", body_code))
    used_path_heads = set(re.findall(r"(?<![:\.\w])([A-Za-z_][A-Za-z0-9_]*)::", body_code))

    out: list[str] = []
    pos = 0
    for start, end, attrs, vis, tree in spans:
        out.append(source[pos:start])
        filtered = _filter_use_tree(tree, used_idents, used_path_heads, body_code)
        if filtered:
            out.append(f"{attrs}{vis}use {filtered};\n")
        pos = end
    out.append(source[pos:])
    return "".join(out)


def split_params(param_str: str) -> tuple[str | None, list[tuple[str, str]]]:
    """Split a Rust function parameter list into `(self_param, [(arg_name, type)])`."""
    cleaned = re.sub(r"//.*", "", param_str)
    parts = [p.strip() for p in _split_top_level(cleaned, ",") if p.strip()]
    self_param = None
    if parts and re.match(r"&?\s*(mut\s+)?self$", parts[0]):
        self_param = re.sub(r"\s+", " ", parts.pop(0))
    args: list[tuple[str, str]] = []
    for idx, part in enumerate(parts):
        depth = 0
        colon = -1
        for j, ch in enumerate(part):
            if ch in "([{<":
                depth += 1
            elif ch in ")]}>":
                depth -= 1
            elif ch == ":" and depth == 0 and part[j + 1 : j + 2] != ":" and part[j - 1 : j] != ":":
                colon = j
                break
        if colon < 0:
            raise SystemExit(f"recut: could not parse parameter `{part}`")
        args.append((f"a{idx}", part[colon + 1 :].strip()))
    return self_param, args


def make_items_pub(text: str) -> str:
    """Expose module-level items, struct fields, and inherent methods in a lower sim module."""
    text = re.sub(
        r"^(struct|enum|const(?! _\b)|static|fn|type|trait|const fn) ",
        r"pub \1 ",
        text,
        flags=re.M,
    )
    out: list[str] = []
    i = 0
    for m in re.finditer(r"^(?:pub )?struct \w+(?:<[^>]*>)?\s*(\{|\()", text, re.M):
        if m.start() < i:
            continue
        opener_idx = m.end() - 1
        br = text[opener_idx]
        end = close_delim(text, opener_idx, br, "}" if br == "{" else ")")
        body = text[opener_idx:end]
        if br == "{":
            body = re.sub(r"(\n    )(?!pub |//|#|\})([a-z_]\w*\s*:)", r"\1pub \2", body)
        else:
            parts = _split_top_level(body[1:-1], ",")

            def vis_tuple(seg: str) -> str:
                tm = re.match(r"(\s*(?:(?://[^\n]*\n|#\[[^\]]*\])\s*)*)(.*)", seg, re.S)
                assert tm is not None
                if not tm.group(2).strip() or tm.group(2).startswith("pub"):
                    return seg
                return tm.group(1) + "pub " + tm.group(2)

            body = "(" + ",".join(vis_tuple(p) for p in parts) + ")"
        out.append(text[i:opener_idx] + body)
        i = end
    out.append(text[i:])
    text = "".join(out)

    result: list[str] = []
    i = 0
    for m in re.finditer(r"^impl(?:<[^>]*>)? \w+(?:<[^>]*>)? \{", text, re.M):
        opener_idx = m.end() - 1
        end = close_delim(text, opener_idx)
        result.append(text[i:opener_idx] + re.sub(r"(\n    )(fn|const) ", r"\1pub \2 ", text[opener_idx:end]))
        i = end
    result.append(text[i:])
    return "".join(result)


def install_kit_macro(crates_dir: Path) -> None:
    derive_lib = crates_dir / "dotaoss_derive/src/lib.rs"
    text = derive_lib.read_text(encoding="utf-8")
    if "pub fn kit(" in text:
        return
    macro_src = (SCRIPT_DIR / "kit_macro.rs").read_text(encoding="utf-8")
    derive_lib.write_text(text.rstrip() + "\n\n" + macro_src, encoding="utf-8")


def wire_kits_argument_in_sim(sim_dir: Path, hero_order: list[str]) -> None:
    """Thread `kits: &'static KitCalls` explicitly through World, Match, LocalMatch, LocalLobby, and bench_support."""
    # 1. world_tables.rs: add `pub kits` field on World + `World::new(kits)`
    wt_path = sim_dir / "src/game/world_tables.rs"
    wt = wt_path.read_text(encoding="utf-8")
    wt = replace_once(
        wt,
        "        pub struct World {\n",
        "        pub struct World {\n            /// Explicit hero kit function table passed at match creation (excluded from StateHash).\n            pub kits: &'static $crate::game::systems::kit_calls::KitCalls,\n",
        "world_tables: World struct field",
    )
    wt = replace_once(
        wt,
        "            pub fn new() -> World {\n",
        "            pub fn new(kits: &'static $crate::game::systems::kit_calls::KitCalls) -> World {\n",
        "world_tables: World::new signature",
    )
    wt = replace_once(
        wt,
        "                World {\n                    $($sname,)*",
        "                World {\n                    kits,\n                    $($sname,)*",
        "world_tables: World::new literal",
    )
    wt = replace_all_required(
        wt,
        "                    let mut world = World::new();",
        "                    let mut world = World::new(&$crate::game::systems::kit_calls::STUB_KITS);",
        "world_tables: fingerprint test World::new",
        min_count=3,
    )
    wt_path.write_text(wt, encoding="utf-8")

    # 1b. owned_effect_records.rs: `assert_pool_fingerprints` macro helper uses `STUB_KITS`
    oer_path = sim_dir / "src/game/owned_effect_records.rs"
    oer = oer_path.read_text(encoding="utf-8")
    oer = replace_once(
        oer,
        "                let mut world = World::new();",
        "                let mut world = World::new(&$crate::game::systems::kit_calls::STUB_KITS);",
        "owned_effect_records: assert_pool_fingerprints World::new",
    )
    oer_path.write_text(oer, encoding="utf-8")

    # 2. world.rs: thread `kits` through on_map* helpers (World::default is cfg(test)-only)
    w_path = sim_dir / "src/game/world.rs"
    w = w_path.read_text(encoding="utf-8")
    w = replace_once(
        w,
        "impl Default for World {\n    fn default() -> Self {\n        World::new()\n    }\n}\n",
        "#[cfg(test)]\nimpl Default for World {\n    fn default() -> Self {\n        World::new(&crate::game::systems::kit_calls::STUB_KITS)\n    }\n}\n",
        "world: Default impl",
    )
    w = replace_once(
        w,
        "    pub fn on_map(map: &'static dotaoss_core::MapDef) -> World {\n        World::on_map_with_rules(map, dotaoss_core::default_rules(map))\n    }",
        "    pub fn on_map(\n        kits: &'static crate::game::systems::kit_calls::KitCalls,\n        map: &'static dotaoss_core::MapDef,\n    ) -> World {\n        World::on_map_with_rules(kits, map, dotaoss_core::default_rules(map))\n    }",
        "world: on_map",
    )
    w = replace_once(
        w,
        "    pub fn on_map_with_rules(\n        map: &'static dotaoss_core::MapDef,\n        rules: dotaoss_proto::MatchRules,\n    ) -> World {\n        World::on_terrain_with_rules(map, crate::game::terrain_of(map), rules)\n    }",
        "    pub fn on_map_with_rules(\n        kits: &'static crate::game::systems::kit_calls::KitCalls,\n        map: &'static dotaoss_core::MapDef,\n        rules: dotaoss_proto::MatchRules,\n    ) -> World {\n        World::on_terrain_with_rules(kits, map, crate::game::terrain_of(map), rules)\n    }",
        "world: on_map_with_rules",
    )
    w = replace_once(
        w,
        "    pub fn on_terrain(\n        map: &'static dotaoss_core::MapDef,\n        terrain: &'static crate::game::MapTerrain,\n    ) -> World {\n        World::on_terrain_with_rules(map, terrain, dotaoss_core::default_rules(map))\n    }",
        "    pub fn on_terrain(\n        kits: &'static crate::game::systems::kit_calls::KitCalls,\n        map: &'static dotaoss_core::MapDef,\n        terrain: &'static crate::game::MapTerrain,\n    ) -> World {\n        World::on_terrain_with_rules(kits, map, terrain, dotaoss_core::default_rules(map))\n    }",
        "world: on_terrain",
    )
    w = replace_once(
        w,
        "    pub fn on_terrain_with_rules(\n        map: &'static dotaoss_core::MapDef,\n        terrain: &'static crate::game::MapTerrain,\n        rules: dotaoss_proto::MatchRules,\n    ) -> World {\n        let mut world = World::new();",
        "    pub fn on_terrain_with_rules(\n        kits: &'static crate::game::systems::kit_calls::KitCalls,\n        map: &'static dotaoss_core::MapDef,\n        terrain: &'static crate::game::MapTerrain,\n        rules: dotaoss_proto::MatchRules,\n    ) -> World {\n        let mut world = World::new(kits);",
        "world: on_terrain_with_rules",
    )
    w_path.write_text(w, encoding="utf-8")

    # 3. match_world.rs: try_for_match / for_match / build_validated_match take `kits`
    mw_path = sim_dir / "src/game/match_world.rs"
    mw = mw_path.read_text(encoding="utf-8")
    mw = replace_once(
        mw,
        "    pub fn try_for_match(\n        cfg: &MatchConfig,\n        rng: MatchRng,\n    ) -> Result<World, crate::game::MatchConfigError> {\n        cfg.validate()?;\n        Ok(Self::build_validated_match(cfg, rng))\n    }",
        "    pub fn try_for_match(\n        kits: &'static crate::game::systems::kit_calls::KitCalls,\n        cfg: &MatchConfig,\n        rng: MatchRng,\n    ) -> Result<World, crate::game::MatchConfigError> {\n        cfg.validate()?;\n        Ok(Self::build_validated_match(kits, cfg, rng))\n    }",
        "match_world: try_for_match",
    )
    mw = replace_once(
        mw,
        "    pub fn for_match(cfg: &MatchConfig, rng: MatchRng) -> World {\n        match Self::try_for_match(cfg, rng) {",
        "    pub fn for_match(\n        kits: &'static crate::game::systems::kit_calls::KitCalls,\n        cfg: &MatchConfig,\n        rng: MatchRng,\n    ) -> World {\n        match Self::try_for_match(kits, cfg, rng) {",
        "match_world: for_match",
    )
    mw = replace_once(
        mw,
        "    fn build_validated_match(cfg: &MatchConfig, rng: MatchRng) -> World {\n        let map = map_of(cfg.map);\n        let mut world = World::on_map_with_rules(map, cfg.rules);",
        "    fn build_validated_match(\n        kits: &'static crate::game::systems::kit_calls::KitCalls,\n        cfg: &MatchConfig,\n        rng: MatchRng,\n    ) -> World {\n        let map = map_of(cfg.map);\n        let mut world = World::on_map_with_rules(kits, map, cfg.rules);",
        "match_world: build_validated_match",
    )
    mw_path.write_text(mw, encoding="utf-8")

    # 4. ability_draft.rs: World::new_ability_draft takes `kits`
    ad_path = sim_dir / "src/game/ability_draft.rs"
    ad = ad_path.read_text(encoding="utf-8")
    ad = replace_once(
        ad,
        "    pub fn new_ability_draft(\n        cfg: &MatchConfig,\n        kits: &[DraftedKit],\n    ) -> Result<World, MatchConfigError> {\n        cfg.validate()?;\n        validate_drafted_kits(&cfg.picks, kits)\n            .map_err(|error| MatchConfigError::DraftedKit { error })?;\n\n        let mut sorted_kits = kits.to_vec();",
        "    pub fn new_ability_draft(\n        kits: &'static crate::game::systems::kit_calls::KitCalls,\n        cfg: &MatchConfig,\n        drafted: &[DraftedKit],\n    ) -> Result<World, MatchConfigError> {\n        cfg.validate()?;\n        validate_drafted_kits(&cfg.picks, drafted)\n            .map_err(|error| MatchConfigError::DraftedKit { error })?;\n\n        let mut sorted_kits = drafted.to_vec();",
        "ability_draft: new_ability_draft sig",
    )
    ad = replace_once(
        ad,
        "        let mut world = World::on_map_with_rules(map, cfg.rules);",
        "        let mut world = World::on_map_with_rules(kits, map, cfg.rules);",
        "ability_draft: on_map_with_rules call",
    )
    ad_path.write_text(ad, encoding="utf-8")

    # 5. session.rs: Match stores `kits: &'static KitCalls` and takes `kits` in constructors
    sess_path = sim_dir / "src/session.rs"
    sess = sess_path.read_text(encoding="utf-8")
    sess = replace_once(
        sess,
        "pub struct Match {\n    pub world: Option<Box<World>>,",
        "pub struct Match {\n    kits: &'static crate::game::systems::kit_calls::KitCalls,\n    pub world: Option<Box<World>>,",
        "session: Match struct",
    )
    sess = replace_once(
        sess,
        "        let mut cloned = Self::assemble(MatchParts {\n            world: self.world.clone(),",
        "        let mut cloned = Self::assemble(MatchParts {\n            kits: self.kits,\n            world: self.world.clone(),",
        "session: clone MatchParts",
    )
    sess = replace_once(
        sess,
        "struct MatchParts {\n    world: Option<Box<World>>,",
        "struct MatchParts {\n    kits: &'static crate::game::systems::kit_calls::KitCalls,\n    world: Option<Box<World>>,",
        "session: MatchParts struct",
    )
    sess = replace_once(
        sess,
        "        Self {\n            world: parts.world,",
        "        Self {\n            kits: parts.kits,\n            world: parts.world,",
        "session: assemble Self",
    )
    sess = replace_once(
        sess,
        "    pub fn new(setup: &MatchSetup, secrets: &MatchSecrets) -> Result<Self, SetupError> {\n        Self::new_with_waiting(setup, secrets, false)\n    }",
        "    pub fn new_with(\n        kits: &'static crate::game::systems::kit_calls::KitCalls,\n        setup: &MatchSetup,\n        secrets: &MatchSecrets,\n    ) -> Result<Self, SetupError> {\n        Self::new_with_waiting(kits, setup, secrets, false)\n    }",
        "session: Match::new_with",
    )
    sess = replace_once(
        sess,
        "    pub fn new_waiting(setup: &MatchSetup, secrets: &MatchSecrets) -> Result<Self, SetupError> {\n        Self::new_with_waiting(setup, secrets, true)\n    }",
        "    pub fn new_waiting_with(\n        kits: &'static crate::game::systems::kit_calls::KitCalls,\n        setup: &MatchSetup,\n        secrets: &MatchSecrets,\n    ) -> Result<Self, SetupError> {\n        Self::new_with_waiting(kits, setup, secrets, true)\n    }",
        "session: Match::new_waiting_with",
    )
    sess = replace_once(
        sess,
        "    fn new_with_waiting(\n        setup: &MatchSetup,\n        secrets: &MatchSecrets,\n        waiting: bool,\n    ) -> Result<Self, SetupError> {",
        "    fn new_with_waiting(\n        kits: &'static crate::game::systems::kit_calls::KitCalls,\n        setup: &MatchSetup,\n        secrets: &MatchSecrets,\n        waiting: bool,\n    ) -> Result<Self, SetupError> {",
        "session: new_with_waiting",
    )
    sess = replace_once(
        sess,
        "            DraftSetup::Fixed(picks) => {\n                let cfg = setup.to_config_with_picks(secrets, picks.clone());\n                let world = World::try_for_match(&cfg, cfg.rng()).map_err(SetupError::Config)?;\n                Self::from_parts(",
        "            DraftSetup::Fixed(picks) => {\n                let cfg = setup.to_config_with_picks(secrets, picks.clone());\n                let world = World::try_for_match(kits, &cfg, cfg.rng()).map_err(SetupError::Config)?;\n                Self::from_parts(\n                    kits,",
        "session: DraftSetup::Fixed",
    )
    sess = replace_once(
        sess,
        "            DraftSetup::FixedAbilityDraft { picks, kits } => {\n                let cfg = setup.to_config_with_picks(secrets, picks.clone());\n                let world = World::new_ability_draft(&cfg, kits).map_err(SetupError::Config)?;\n                Self::from_parts(",
        "            DraftSetup::FixedAbilityDraft { picks, kits: drafted } => {\n                let cfg = setup.to_config_with_picks(secrets, picks.clone());\n                let world = World::new_ability_draft(kits, &cfg, drafted).map_err(SetupError::Config)?;\n                Self::from_parts(\n                    kits,",
        "session: DraftSetup::FixedAbilityDraft",
    )
    sess = replace_all_required(
        sess,
        "Self::from_draft(setup, secrets, draft)",
        "Self::from_draft(kits, setup, secrets, draft)",
        "session: Self::from_draft calls",
        min_count=2,
    )
    sess = replace_once(
        sess,
        "    fn from_draft(\n        setup: &MatchSetup,\n        secrets: &MatchSecrets,\n        draft: ActiveDraft,\n    ) -> Result<Self, SetupError> {",
        "    fn from_draft(\n        kits: &'static crate::game::systems::kit_calls::KitCalls,\n        setup: &MatchSetup,\n        secrets: &MatchSecrets,\n        draft: ActiveDraft,\n    ) -> Result<Self, SetupError> {",
        "session: from_draft sig",
    )
    sess = replace_once(
        sess,
        "        Ok(Self::assemble(MatchParts {\n            world: None,",
        "        Ok(Self::assemble(MatchParts {\n            kits,\n            world: None,",
        "session: from_draft assemble",
    )
    sess = replace_once(
        sess,
        "    pub fn from_config(\n        cfg: &MatchConfig,\n        delays: &[OrderDelay],\n        chat: SeatChat,\n    ) -> Result<Self, SetupError> {\n        let world = World::try_for_match(cfg, cfg.rng()).map_err(SetupError::Config)?;\n        Self::from_parts(cfg, world, delays, chat, None)\n    }",
        "    pub fn from_config_with(\n        kits: &'static crate::game::systems::kit_calls::KitCalls,\n        cfg: &MatchConfig,\n        delays: &[OrderDelay],\n        chat: SeatChat,\n    ) -> Result<Self, SetupError> {\n        let world = World::try_for_match(kits, cfg, cfg.rng()).map_err(SetupError::Config)?;\n        Self::from_parts(kits, cfg, world, delays, chat, None)\n    }",
        "session: from_config_with",
    )
    sess = replace_once(
        sess,
        "    pub fn from_ability_draft(\n        cfg: &mut MatchConfig,\n        delays: &[OrderDelay],\n        chat: SeatChat,\n    ) -> Result<Self, SetupError> {\n        cfg.validate().map_err(SetupError::Config)?;\n        let kits = crate::game::apply_auto_ability_draft(cfg)\n            .map_err(|msg| SetupError::AbilityDraft(msg.to_owned()))?;\n        Self::from_ability_draft_kits(cfg, &kits, delays, chat)\n    }",
        "    pub fn from_ability_draft_with(\n        kits: &'static crate::game::systems::kit_calls::KitCalls,\n        cfg: &mut MatchConfig,\n        delays: &[OrderDelay],\n        chat: SeatChat,\n    ) -> Result<Self, SetupError> {\n        cfg.validate().map_err(SetupError::Config)?;\n        let drafted = crate::game::apply_auto_ability_draft(cfg)\n            .map_err(|msg| SetupError::AbilityDraft(msg.to_owned()))?;\n        Self::from_ability_draft_kits_with(kits, cfg, &drafted, delays, chat)\n    }",
        "session: from_ability_draft_with",
    )
    sess = replace_once(
        sess,
        "    pub fn from_ability_draft_kits(\n        cfg: &MatchConfig,\n        kits: &[DraftedKit],\n        delays: &[OrderDelay],\n        chat: SeatChat,\n    ) -> Result<Self, SetupError> {\n        cfg.validate().map_err(SetupError::Config)?;\n        let world = World::new_ability_draft(cfg, kits).map_err(SetupError::Config)?;\n        Self::from_parts(cfg, world, delays, chat, None)\n    }",
        "    pub fn from_ability_draft_kits_with(\n        kits: &'static crate::game::systems::kit_calls::KitCalls,\n        cfg: &MatchConfig,\n        drafted: &[DraftedKit],\n        delays: &[OrderDelay],\n        chat: SeatChat,\n    ) -> Result<Self, SetupError> {\n        cfg.validate().map_err(SetupError::Config)?;\n        let world = World::new_ability_draft(kits, cfg, drafted).map_err(SetupError::Config)?;\n        Self::from_parts(kits, cfg, world, delays, chat, None)\n    }",
        "session: from_ability_draft_kits_with",
    )
    sess = replace_once(
        sess,
        "    fn from_parts(\n        cfg: &MatchConfig,\n        world: World,",
        "    fn from_parts(\n        kits: &'static crate::game::systems::kit_calls::KitCalls,\n        cfg: &MatchConfig,\n        world: World,",
        "session: from_parts sig",
    )
    sess = replace_once(
        sess,
        "        Ok(Self::assemble(MatchParts {\n            world: Some(Box::new(world)),",
        "        Ok(Self::assemble(MatchParts {\n            kits,\n            world: Some(Box::new(world)),",
        "session: from_parts assemble",
    )
    sess = replace_once(
        sess,
        "        let world = match done.kits {\n            Some(kits) => World::new_ability_draft(&cfg, &kits),\n            None => World::try_for_match(&cfg, cfg.rng()),\n        };",
        "        let world = match done.kits {\n            Some(drafted) => World::new_ability_draft(self.kits, &cfg, &drafted),\n            None => World::try_for_match(self.kits, &cfg, cfg.rng()),\n        };",
        "session: finish_draft world creation",
    )
    sess_path.write_text(sess, encoding="utf-8")

    # 6. local.rs and local/lobby.rs: LocalMatch and LocalLobby take `kits`
    loc_path = sim_dir / "src/local.rs"
    loc = loc_path.read_text(encoding="utf-8")
    loc = replace_once(
        loc,
        "    pub fn new(\n        cfg: &MatchConfig,\n        delays: &[OrderDelay],\n    ) -> Result<(Self, Vec<Vec<ServerMsg>>), LocalError> {\n        Self::start(cfg, None, delays, false).map(|(local, opening)| (local, wire_streams(opening)))\n    }",
        "    pub fn new_with(\n        kits: &'static crate::game::systems::kit_calls::KitCalls,\n        cfg: &MatchConfig,\n        delays: &[OrderDelay],\n    ) -> Result<(Self, Vec<Vec<ServerMsg>>), LocalError> {\n        Self::start(kits, cfg, None, delays, false).map(|(local, opening)| (local, wire_streams(opening)))\n    }",
        "local: new_with",
    )
    loc = replace_once(
        loc,
        "    pub fn new_recorded(\n        cfg: &MatchConfig,\n        delays: &[OrderDelay],\n    ) -> Result<(Self, Vec<Vec<ServerMsg>>), LocalError> {\n        Self::start(cfg, None, delays, true).map(|(local, opening)| (local, wire_streams(opening)))\n    }",
        "    pub fn new_recorded_with(\n        kits: &'static crate::game::systems::kit_calls::KitCalls,\n        cfg: &MatchConfig,\n        delays: &[OrderDelay],\n    ) -> Result<(Self, Vec<Vec<ServerMsg>>), LocalError> {\n        Self::start(kits, cfg, None, delays, true).map(|(local, opening)| (local, wire_streams(opening)))\n    }",
        "local: new_recorded_with",
    )
    loc = replace_once(
        loc,
        "    pub fn new_ability_draft(\n        cfg: &MatchConfig,\n        kits: &[dotaoss_proto::DraftedKit],\n        delays: &[OrderDelay],\n    ) -> Result<(Self, Vec<Vec<ServerMsg>>), LocalError> {\n        Self::start(cfg, Some(kits), delays, false)",
        "    pub fn new_ability_draft_with(\n        kits: &'static crate::game::systems::kit_calls::KitCalls,\n        cfg: &MatchConfig,\n        drafted: &[dotaoss_proto::DraftedKit],\n        delays: &[OrderDelay],\n    ) -> Result<(Self, Vec<Vec<ServerMsg>>), LocalError> {\n        Self::start(kits, cfg, Some(drafted), delays, false)",
        "local: new_ability_draft_with",
    )
    loc = replace_once(
        loc,
        "    pub fn new_ability_draft_recorded(\n        cfg: &MatchConfig,\n        kits: &[dotaoss_proto::DraftedKit],\n        delays: &[OrderDelay],\n    ) -> Result<(Self, Vec<Vec<ServerMsg>>), LocalError> {\n        Self::start(cfg, Some(kits), delays, true)",
        "    pub fn new_ability_draft_recorded_with(\n        kits: &'static crate::game::systems::kit_calls::KitCalls,\n        cfg: &MatchConfig,\n        drafted: &[dotaoss_proto::DraftedKit],\n        delays: &[OrderDelay],\n    ) -> Result<(Self, Vec<Vec<ServerMsg>>), LocalError> {\n        Self::start(kits, cfg, Some(drafted), delays, true)",
        "local: new_ability_draft_recorded_with",
    )
    loc = replace_once(
        loc,
        "    pub fn new_shared(\n        cfg: &MatchConfig,\n        delays: &[OrderDelay],\n        recorded: bool,\n    ) -> Result<(Self, Vec<Vec<LocalMessage>>), LocalError> {\n        Self::start(cfg, None, delays, recorded)\n    }",
        "    pub fn new_shared_with(\n        kits: &'static crate::game::systems::kit_calls::KitCalls,\n        cfg: &MatchConfig,\n        delays: &[OrderDelay],\n        recorded: bool,\n    ) -> Result<(Self, Vec<Vec<LocalMessage>>), LocalError> {\n        Self::start(kits, cfg, None, delays, recorded)\n    }",
        "local: new_shared_with",
    )
    loc = replace_once(
        loc,
        "    fn start(\n        cfg: &MatchConfig,\n        kits: Option<&[dotaoss_proto::DraftedKit]>,\n        delays: &[OrderDelay],\n        recorded: bool,\n    ) -> Result<(Self, Vec<Vec<LocalMessage>>), LocalError> {\n        let machine = match kits {\n            Some(kits) => Match::from_ability_draft_kits(cfg, kits, delays, SeatChat::Pings),\n            None => Match::from_config(cfg, delays, SeatChat::Pings),\n        }",
        "    fn start(\n        kit_calls: &'static crate::game::systems::kit_calls::KitCalls,\n        cfg: &MatchConfig,\n        drafted: Option<&[dotaoss_proto::DraftedKit]>,\n        delays: &[OrderDelay],\n        recorded: bool,\n    ) -> Result<(Self, Vec<Vec<LocalMessage>>), LocalError> {\n        let machine = match drafted {\n            Some(drafted) => Match::from_ability_draft_kits_with(kit_calls, cfg, drafted, delays, SeatChat::Pings),\n            None => Match::from_config_with(kit_calls, cfg, delays, SeatChat::Pings),\n        }",
        "local: start",
    )
    loc_path.write_text(loc, encoding="utf-8")

    lobby_path = sim_dir / "src/local/lobby.rs"
    lob = lobby_path.read_text(encoding="utf-8")
    lob = replace_once(
        lob,
        "    pub fn new(\n        map: MapId,\n        rules: RulePreset,\n        seed: u64,\n        same_heroes: bool,\n    ) -> Result<Self, LocalError> {\n        Self::new_inner(map, rules, seed, same_heroes, None)\n    }",
        "    pub fn new_with(\n        kits: &'static crate::game::systems::kit_calls::KitCalls,\n        map: MapId,\n        rules: RulePreset,\n        seed: u64,\n        same_heroes: bool,\n    ) -> Result<Self, LocalError> {\n        Self::new_inner(kits, map, rules, seed, same_heroes, None)\n    }",
        "lobby: new_with",
    )
    lob = replace_once(
        lob,
        "    pub fn with_cm_config(\n        map: MapId,\n        seed: u64,\n        cm_config: CaptainsModeConfig,\n    ) -> Result<Self, LocalError> {\n        Self::new_inner(map, RulePreset::CaptainsMode, seed, false, Some(cm_config))\n    }",
        "    pub fn with_cm_config_with(\n        kits: &'static crate::game::systems::kit_calls::KitCalls,\n        map: MapId,\n        seed: u64,\n        cm_config: CaptainsModeConfig,\n    ) -> Result<Self, LocalError> {\n        Self::new_inner(kits, map, RulePreset::CaptainsMode, seed, false, Some(cm_config))\n    }",
        "lobby: with_cm_config_with",
    )
    lob = replace_once(
        lob,
        "    fn new_inner(\n        map: MapId,\n        rules: RulePreset,\n        seed: u64,\n        same_heroes: bool,\n        cm_config: Option<CaptainsModeConfig>,\n    ) -> Result<Self, LocalError> {",
        "    fn new_inner(\n        kits: &'static crate::game::systems::kit_calls::KitCalls,\n        map: MapId,\n        rules: RulePreset,\n        seed: u64,\n        same_heroes: bool,\n        cm_config: Option<CaptainsModeConfig>,\n    ) -> Result<Self, LocalError> {",
        "lobby: new_inner",
    )
    lob = replace_once(
        lob,
        "let game = Match::new(&setup, &secrets)",
        "let game = Match::new_with(kits, &setup, &secrets)",
        "lobby: Match::new_with call",
    )
    lobby_path.write_text(lob, encoding="utf-8")

    # 7. bench_support.rs: DummyBench / SkirmishBench / PlanBench / TargetingBench take `kits`
    bs_path = sim_dir / "src/bench_support.rs"
    bs = bs_path.read_text(encoding="utf-8")
    bs = replace_once(
        bs,
        "    pub fn build(project: bool) -> Self {\n        let cfg = two_fiends(MATCH_ID, MASTER_KEY, DUMMY_MAP, RulePreset::Default);\n        let mut world = World::for_match(&cfg, cfg.rng());",
        "    pub fn build_with(kits: &'static crate::game::systems::kit_calls::KitCalls, project: bool) -> Self {\n        let cfg = two_fiends(MATCH_ID, MASTER_KEY, DUMMY_MAP, RulePreset::Default);\n        let mut world = World::for_match(kits, &cfg, cfg.rng());",
        "bench_support: DummyBench::build_with",
    )
    bs = replace_once(
        bs,
        "    pub fn build() -> Self {\n        let cfg = two_fiends(SKIRMISH_MATCH_ID, [0x11; 32], DOTA_ID, RulePreset::SoloMid);\n        let world = World::for_match(&cfg, cfg.rng());",
        "    pub fn build_with(kits: &'static crate::game::systems::kit_calls::KitCalls) -> Self {\n        let cfg = two_fiends(SKIRMISH_MATCH_ID, [0x11; 32], DOTA_ID, RulePreset::SoloMid);\n        let world = World::for_match(kits, &cfg, cfg.rng());",
        "bench_support: SkirmishBench::build_with",
    )
    bs = replace_once(
        bs,
        "impl Default for PlanBench {\n    fn default() -> Self {\n        Self::new()\n    }\n}\n\nimpl PlanBench {\n    pub fn new() -> Self {\n        let dummy = DummyBench::build(false);",
        "impl PlanBench {\n    pub fn new_with(kits: &'static crate::game::systems::kit_calls::KitCalls) -> Self {\n        let dummy = DummyBench::build_with(kits, false);",
        "bench_support: PlanBench::new_with",
    )
    bs = replace_once(
        bs,
        "impl Default for TargetingBench {\n    fn default() -> Self {\n        Self::new()\n    }\n}\n\nimpl TargetingBench {\n    pub fn new() -> Self {\n        let mut dummy = DummyBench::build(false);",
        "impl TargetingBench {\n    pub fn new_with(kits: &'static crate::game::systems::kit_calls::KitCalls) -> Self {\n        let mut dummy = DummyBench::build_with(kits, false);",
        "bench_support: TargetingBench::new_with",
    )
    bs_path.write_text(bs, encoding="utf-8")

    # 8. Add `impl Default` for newly-`pub` structs whose `pub fn new()` triggers `clippy::new_without_default`
    as_path = sim_dir / "src/game/area_scratch.rs"
    as_txt = as_path.read_text(encoding="utf-8")
    as_txt = replace_once(
        as_txt,
        "    pub fn try_take(&self) -> Option<AreaTargets> {\n        AREA_POOL.with_borrow_mut(|pool| {\n            if pool.capacity < self.capacity {\n                return None;\n            }\n            pool.available.pop().map(AreaTargets::new)\n        })\n    }\n}",
        "    pub fn try_take(&self) -> Option<AreaTargets> {\n        AREA_POOL.with_borrow_mut(|pool| {\n            if pool.capacity < self.capacity {\n                return None;\n            }\n            pool.available.pop().map(AreaTargets::new)\n        })\n    }\n}\n\nimpl Default for AreaScratch {\n    fn default() -> Self {\n        Self::new()\n    }\n}",
        "area_scratch: impl Default for AreaScratch",
    )
    as_path.write_text(as_txt, encoding="utf-8")

    car_path = sim_dir / "src/game/carriers.rs"
    car_txt = car_path.read_text(encoding="utf-8")
    car_txt = replace_once(
        car_txt,
        "        current.clear();\n    }\n}\n\nimpl World {",
        "        current.clear();\n    }\n}\n\nimpl Default for CarrierIndex {\n    fn default() -> Self {\n        Self::new()\n    }\n}\n\nimpl World {",
        "carriers: impl Default for CarrierIndex",
    )
    car_txt = replace_once(
        car_txt,
        "    pub fn recycle(&mut self, mut entities: Vec<Entity>) {\n        entities.clear();\n        entities.reserve(self.capacity);\n        self.available.push(entities);\n    }\n}",
        "    pub fn recycle(&mut self, mut entities: Vec<Entity>) {\n        entities.clear();\n        entities.reserve(self.capacity);\n        self.available.push(entities);\n    }\n}\n\nimpl Default for EntityScratch {\n    fn default() -> Self {\n        Self::new()\n    }\n}",
        "carriers: impl Default for EntityScratch",
    )
    car_path.write_text(car_txt, encoding="utf-8")

    del_path = sim_dir / "src/game/delay.rs"
    del_txt = del_path.read_text(encoding="utf-8")
    del_txt = replace_once(
        del_txt,
        "    pub fn clear(&mut self) {\n        self.held.clear();\n        self.burst = None;\n    }\n}",
        "    pub fn clear(&mut self) {\n        self.held.clear();\n        self.burst = None;\n    }\n}\n\nimpl<T, const PER_TICK: usize, const LATEST: u32> Default for OrderLine<T, PER_TICK, LATEST> {\n    fn default() -> Self {\n        Self::new()\n    }\n}",
        "delay: impl Default for OrderLine",
    )
    del_path.write_text(del_txt, encoding="utf-8")

    axe_path = sim_dir / "src/game/systems/axe.rs"
    axe_txt = axe_path.read_text(encoding="utf-8")
    axe_txt = replace_once(
        axe_txt,
        "                other != entity && other_side == side && p.within(at, radius)\n            })\n    }\n}",
        "                other != entity && other_side == side && p.within(at, radius)\n            })\n    }\n}\n\nimpl Default for HeroPositions {\n    fn default() -> Self {\n        Self::new()\n    }\n}",
        "axe: impl Default for HeroPositions",
    )
    axe_path.write_text(axe_txt, encoding="utf-8")

    _ = hero_order


def wire_testkit_and_scenarios(
    crates_dir: Path,
    kit_names: tuple[str, ...],
    hero_to_kit: dict[str, str],
) -> None:
    """Point `dotaoss_testkit` at `dotaoss_sim` (taking `&'static KitCalls`) and wire `dotaoss_scenarios`."""
    tk_dir = crates_dir / "dotaoss_testkit"
    sc_dir = crates_dir / "dotaoss_scenarios"

    # Move `dotaoss_vscript_fuzz` bin from testkit -> scenarios so testkit never depends on facade.
    fuzz_bin_src = tk_dir / "src/bin/dotaoss_vscript_fuzz.rs"
    if not fuzz_bin_src.is_file():
        raise SystemExit(f"recut: expected {fuzz_bin_src} to exist")
    dst = sc_dir / "src/bin/dotaoss_vscript_fuzz.rs"
    dst.parent.mkdir(parents=True, exist_ok=True)
    txt = fuzz_bin_src.read_text(encoding="utf-8")
    txt = replace_once(txt, "run_in_dotaoss,", "run_in_dotaoss_with,", "vscript_fuzz: import run_in_dotaoss")
    txt = replace_all_required(txt, "run_in_dotaoss(", "run_in_dotaoss_with(&dotaoss_world::KITS, ", "vscript_fuzz: run_in_dotaoss call")
    for gen_fn in (
        "generate_calibrated_scenario",
        "generate_hero_ability_scenario",
        "generate_item_passive_scenario",
        "generate_neutral_passive_scenario",
    ):
        if f"{gen_fn}(" in txt:
            txt = replace_all_required(
                txt, f"{gen_fn}(", f"{gen_fn}(&dotaoss_world::KITS, ", f"vscript_fuzz: {gen_fn}"
            )
    dst.write_text(txt, encoding="utf-8")
    fuzz_bin_src.unlink()
    if not any(fuzz_bin_src.parent.iterdir()):
        fuzz_bin_src.parent.rmdir()

    # Update dotaoss_testkit/Cargo.toml: depend on dotaoss_sim instead of dotaoss_world, drop moved bin.
    tk_toml = (tk_dir / "Cargo.toml").read_text(encoding="utf-8")
    tk_toml = replace_once(
        tk_toml,
        "dotaoss_world.workspace = true",
        "dotaoss_sim.workspace = true",
        "testkit Cargo.toml: dotaoss_sim dep",
    )
    tk_toml = sub_once(
        r'\[\[bin\]\]\nname = "dotaoss_vscript_fuzz"\npath = "src/bin/dotaoss_vscript_fuzz\.rs"\ndoctest = false\n\n',
        "",
        tk_toml,
        "testkit Cargo.toml: remove dotaoss_vscript_fuzz bin",
    )
    (tk_dir / "Cargo.toml").write_text(tk_toml, encoding="utf-8")

    # Replace `dotaoss_world` -> `dotaoss_sim` across dotaoss_testkit/src/
    for p in sorted(tk_dir.rglob("*.rs")):
        txt = p.read_text(encoding="utf-8")
        updated = re.sub(r"\bdotaoss_world\b", "dotaoss_sim", txt)
        if updated != txt:
            p.write_text(updated, encoding="utf-8")

    # Thread `kits: &'static dotaoss_sim::KitCalls` through testkit server, builder, combat, neutral, vscript.
    srv_path = tk_dir / "src/server.rs"
    srv = srv_path.read_text(encoding="utf-8")
    srv = replace_once(
        srv,
        "    pub(crate) fn start_internal(\n        cfg: &MatchConfig,",
        "    pub(crate) fn start_internal(\n        kit_calls: &'static dotaoss_sim::KitCalls,\n        cfg: &MatchConfig,",
        "testkit server: start_internal",
    )
    srv = replace_once(
        srv,
        "(Some(kits), true) => LocalMatch::new_ability_draft_recorded(cfg, kits, delays),",
        "(Some(kits), true) => LocalMatch::new_ability_draft_recorded_with(kit_calls, cfg, kits, delays),",
        "testkit server: new_ability_draft_recorded_with",
    )
    srv = replace_once(
        srv,
        "(Some(kits), false) => LocalMatch::new_ability_draft(cfg, kits, delays),",
        "(Some(kits), false) => LocalMatch::new_ability_draft_with(kit_calls, cfg, kits, delays),",
        "testkit server: new_ability_draft_with",
    )
    srv = replace_once(
        srv,
        "(None, true) => LocalMatch::new_recorded(cfg, delays),",
        "(None, true) => LocalMatch::new_recorded_with(kit_calls, cfg, delays),",
        "testkit server: new_recorded_with",
    )
    srv = replace_once(
        srv,
        "(None, false) => LocalMatch::new(cfg, delays),",
        "(None, false) => LocalMatch::new_with(kit_calls, cfg, delays),",
        "testkit server: new_with",
    )
    srv_path.write_text(srv, encoding="utf-8")

    bld_path = tk_dir / "src/builder.rs"
    bld = bld_path.read_text(encoding="utf-8")
    bld = replace_once(
        bld,
        "    fn build_seats(self, seats: &[SeatSpec]) -> (TestServer, Vec<SeatHandle>) {",
        "    fn build_seats(\n        self,\n        kits: &'static dotaoss_sim::KitCalls,\n        seats: &[SeatSpec],\n    ) -> (TestServer, Vec<SeatHandle>) {",
        "testkit builder: build_seats",
    )
    bld = replace_once(
        bld,
        "        let (mut server, handles) = TestServer::start_internal(\n            &cfg,",
        "        let (mut server, handles) = TestServer::start_internal(\n            kits,\n            &cfg,",
        "testkit builder: start_internal call",
    )
    bld = replace_once(
        bld,
        "    pub fn build(self) -> (TestServer, [SeatHandle; N]) {\n        let (server, handles) = self.builder.build_seats(&self.seats);",
        "    pub fn build_with(self, kits: &'static dotaoss_sim::KitCalls) -> (TestServer, [SeatHandle; N]) {\n        let (server, handles) = self.builder.build_seats(kits, &self.seats);",
        "testkit builder: SeatedBuilder::build_with",
    )
    bld = replace_once(
        bld,
        "    pub fn build(self) -> (TestServer, Vec<SeatHandle>) {\n        self.builder.build_seats(&self.seats)\n    }",
        "    pub fn build_with(self, kits: &'static dotaoss_sim::KitCalls) -> (TestServer, Vec<SeatHandle>) {\n        self.builder.build_seats(kits, &self.seats)\n    }",
        "testkit builder: DynSeatedBuilder::build_with",
    )
    bld = replace_once(
        bld,
        "    pub fn arena_duel(radiant: HeroId, dire: HeroId) -> (Self, [SeatHandle; 2]) {\n        Self::arena([Seat::rad(radiant), Seat::dire(dire).at(ARENA_EAST)]).build()\n    }",
        "    pub fn arena_duel_with(kits: &'static dotaoss_sim::KitCalls, radiant: HeroId, dire: HeroId) -> (Self, [SeatHandle; 2]) {\n        Self::arena([Seat::rad(radiant), Seat::dire(dire).at(ARENA_EAST)]).build_with(kits)\n    }",
        "testkit builder: arena_duel_with",
    )
    bld = replace_once(
        bld,
        "    pub fn fountain_duel(radiant: HeroId, dire: HeroId) -> (Self, [SeatHandle; 2]) {\n        Self::builder()\n            .arena_defaults()\n            .keep_fountain_linger()\n            .seats([Seat::rad(radiant), Seat::dire(dire)])\n            .build()\n    }",
        "    pub fn fountain_duel_with(kits: &'static dotaoss_sim::KitCalls, radiant: HeroId, dire: HeroId) -> (Self, [SeatHandle; 2]) {\n        Self::builder()\n            .arena_defaults()\n            .keep_fountain_linger()\n            .seats([Seat::rad(radiant), Seat::dire(dire)])\n            .build_with(kits)\n    }",
        "testkit builder: fountain_duel_with",
    )
    bld_path.write_text(bld, encoding="utf-8")

    cmb_path = tk_dir / "src/combat.rs"
    cmb = cmb_path.read_text(encoding="utf-8")
    for fn_name in (
        "arena_duel_at",
        "arena_duel_facing",
        "arena_duel_held",
        "arena_duel_fog",
        "arena_trio",
        "arena_vs_two",
    ):
        cmb = replace_once(
            cmb,
            f"pub fn {fn_name}(",
            f"pub fn {fn_name}_with(kits: &'static dotaoss_sim::KitCalls, ",
            f"testkit combat: {fn_name}_with",
        )
    cmb = replace_all_required(cmb, ".build()", ".build_with(kits)", "testkit combat: .build_with", min_count=6)
    cmb_path.write_text(cmb, encoding="utf-8")

    neu_path = tk_dir / "src/neutral.rs"
    neu = neu_path.read_text(encoding="utf-8")
    neu = replace_once(
        neu,
        "pub fn neutral_duel(\n",
        "pub fn neutral_duel_with(\n    kits: &'static dotaoss_sim::KitCalls,\n",
        "testkit neutral: neutral_duel_with",
    )
    neu = replace_all_required(neu, ".build()", ".build_with(kits)", "testkit neutral: .build_with")
    neu_path.write_text(neu, encoding="utf-8")

    tk_lib = (tk_dir / "src/lib.rs").read_text(encoding="utf-8")
    tk_lib = replace_once(tk_lib, "neutral_duel,", "neutral_duel_with,", "testkit lib: neutral_duel_with")
    (tk_dir / "src/lib.rs").write_text(tk_lib, encoding="utf-8")

    # vscript runner + fuzzer + mod
    run_path = tk_dir / "src/vscript/runner.rs"
    run = run_path.read_text(encoding="utf-8")
    run = replace_once(
        run,
        "pub fn run_in_dotaoss(scenario: &ScenarioIr)",
        "pub fn run_in_dotaoss_with(kits: &'static dotaoss_sim::KitCalls, scenario: &ScenarioIr)",
        "testkit runner: run_in_dotaoss_with",
    )
    run = replace_once(
        run,
        "builder.seats_vec(seats).build()",
        "builder.seats_vec(seats).build_with(kits)",
        "testkit runner: build_with",
    )
    run_path.write_text(run, encoding="utf-8")

    vmod_path = tk_dir / "src/vscript/mod.rs"
    vmod = vmod_path.read_text(encoding="utf-8")
    vmod = replace_once(
        vmod,
        "pub use runner::run_in_dotaoss;",
        "pub use runner::run_in_dotaoss_with;",
        "testkit vscript/mod: run_in_dotaoss_with",
    )
    vmod_path.write_text(vmod, encoding="utf-8")

    fuz_path = tk_dir / "src/vscript/fuzzer.rs"
    fuz = fuz_path.read_text(encoding="utf-8")
    fuz = replace_once(
        fuz,
        "use super::runner::run_in_dotaoss;",
        "use super::runner::run_in_dotaoss_with;",
        "testkit fuzzer: import",
    )
    fuz = replace_once(
        fuz,
        "fn run_in_dotaoss_safe(scenario: &ScenarioIr)",
        "fn run_in_dotaoss_safe(kits: &'static dotaoss_sim::KitCalls, scenario: &ScenarioIr)",
        "testkit fuzzer: run_in_dotaoss_safe sig",
    )
    fuz = replace_all_required(fuz, "run_in_dotaoss(scenario)", "run_in_dotaoss_with(kits, scenario)", "testkit fuzzer: run_in_dotaoss call")
    fuz = replace_all_required(fuz, "run_in_dotaoss_safe(&", "run_in_dotaoss_safe(kits, &", "testkit fuzzer: run_in_dotaoss_safe call")
    fuz = replace_once(
        fuz,
        "fn calibrate_catalogue_scenario(\n",
        "fn calibrate_catalogue_scenario(\n    kits: &'static dotaoss_sim::KitCalls,\n",
        "testkit fuzzer: calibrate_catalogue_scenario sig",
    )
    fuz = replace_all_required(
        fuz,
        "calibrate_catalogue_scenario(scenario)",
        "calibrate_catalogue_scenario(kits, scenario)",
        "testkit fuzzer: calibrate_catalogue_scenario call",
    )
    for fn_name in (
        "generate_calibrated_scenario",
        "generate_hero_ability_scenario",
        "generate_item_passive_scenario",
        "generate_neutral_passive_scenario",
    ):
        fuz = sub_once(
            rf"\b(pub fn {fn_name})\(",
            r"\1(kits: &'static dotaoss_sim::KitCalls, ",
            fuz,
            f"testkit fuzzer: {fn_name} sig",
        )
    for fn_name in (
        "generate_hero_ability_scenario",
        "generate_item_passive_scenario",
        "generate_neutral_passive_scenario",
    ):
        fuz = re.sub(
            rf"(?<!fn )\b{fn_name}\((?!kits)",
            f"{fn_name}(kits, ",
            fuz,
        )
    fuz_path.write_text(fuz, encoding="utf-8")

    # Update `dotaoss_scenarios/Cargo.toml`
    sc_toml = (sc_dir / "Cargo.toml").read_text(encoding="utf-8")
    sc_toml = replace_once(
        sc_toml,
        "[dependencies]\n",
        "[dependencies]\ndotaoss_world = { workspace = true }\nserde = { workspace = true }\nserde_json = { workspace = true }\n",
        "scenarios Cargo.toml: dependencies",
    )
    for old in ("a_d", "e_l", "m_r", "s_z"):
        sc_toml = replace_once(
            sc_toml,
            f'[[test]]\nname = "heroes_{old}"\npath = "tests/_targets/heroes_{old}.rs"\n\n',
            "",
            f"scenarios Cargo.toml: remove heroes_{old}",
        )
    kit_targets = "".join(
        f'[[test]]\nname = "heroes_k{k.removeprefix("kit")}"\npath = "tests/_targets/heroes_k{k.removeprefix("kit")}.rs"\n\n'
        for k in kit_names
    )
    # Insert kit targets right before the first remaining `[[test]]` block.
    first_test_idx = sc_toml.find("[[test]]\n")
    if first_test_idx < 0:
        raise SystemExit("recut: could not locate [[test]] section in dotaoss_scenarios/Cargo.toml")
    sc_toml = sc_toml[:first_test_idx] + kit_targets + sc_toml[first_test_idx:]
    sc_toml += (
        '\n[[bin]]\nname = "dotaoss_vscript_fuzz"\n'
        'path = "src/bin/dotaoss_vscript_fuzz.rs"\ndoctest = false\n'
    )
    (sc_dir / "Cargo.toml").write_text(sc_toml, encoding="utf-8")

    # Update `dotaoss_scenarios/src/lib.rs`: Build, ServerKits, neutral_duel, run_in_dotaoss
    sc_lib_path = sc_dir / "src/lib.rs"
    sc_lib = sc_lib_path.read_text(encoding="utf-8")
    if "pub trait Build" not in sc_lib:
        sc_lib += """
/// Ends every scenario builder with the complete hero kit table from `dotaoss_world`.
pub trait Build {
    type Match;
    #[track_caller]
    fn build(self) -> Self::Match;
}

impl<const N: usize> Build for dotaoss_testkit::SeatedBuilder<N> {
    type Match = (dotaoss_testkit::TestServer, [dotaoss_testkit::SeatHandle; N]);
    #[track_caller]
    fn build(self) -> Self::Match {
        self.build_with(&dotaoss_world::KITS)
    }
}

impl Build for dotaoss_testkit::DynSeatedBuilder {
    type Match = (dotaoss_testkit::TestServer, Vec<dotaoss_testkit::SeatHandle>);
    #[track_caller]
    fn build(self) -> Self::Match {
        self.build_with(&dotaoss_world::KITS)
    }
}

/// Convenience `TestServer` duel constructors bound to `dotaoss_world::KITS`.
pub trait ServerKits: Sized {
    #[track_caller]
    fn arena_duel(
        radiant: dotaoss_proto::HeroId,
        dire: dotaoss_proto::HeroId,
    ) -> (Self, [dotaoss_testkit::SeatHandle; 2]);
    #[track_caller]
    fn fountain_duel(
        radiant: dotaoss_proto::HeroId,
        dire: dotaoss_proto::HeroId,
    ) -> (Self, [dotaoss_testkit::SeatHandle; 2]);
    #[track_caller]
    fn arena_duel_at(
        radiant: dotaoss_proto::HeroId,
        dire: dotaoss_proto::HeroId,
        dx: i32,
    ) -> (Self, [dotaoss_testkit::SeatHandle; 2]);
    #[track_caller]
    fn arena_duel_facing(
        radiant: dotaoss_proto::HeroId,
        dire: dotaoss_proto::HeroId,
        dx: i32,
    ) -> (Self, [dotaoss_testkit::SeatHandle; 2]);
    #[track_caller]
    fn arena_duel_held(
        radiant: dotaoss_proto::HeroId,
        dire: dotaoss_proto::HeroId,
        dx: i32,
    ) -> (Self, [dotaoss_testkit::SeatHandle; 2]);
    #[track_caller]
    fn arena_duel_fog(
        radiant: dotaoss_proto::HeroId,
        dire: dotaoss_proto::HeroId,
        dx: i32,
    ) -> (Self, [dotaoss_testkit::SeatHandle; 2]);
    #[track_caller]
    fn arena_trio(
        r0: dotaoss_proto::HeroId,
        r1: dotaoss_proto::HeroId,
        d0: dotaoss_proto::HeroId,
    ) -> (Self, [dotaoss_testkit::SeatHandle; 3]);
    #[track_caller]
    fn arena_vs_two(
        r0: dotaoss_proto::HeroId,
        d0: dotaoss_proto::HeroId,
        d1: dotaoss_proto::HeroId,
    ) -> (Self, [dotaoss_testkit::SeatHandle; 3]);
}

impl ServerKits for dotaoss_testkit::TestServer {
    #[track_caller]
    fn arena_duel(
        radiant: dotaoss_proto::HeroId,
        dire: dotaoss_proto::HeroId,
    ) -> (Self, [dotaoss_testkit::SeatHandle; 2]) {
        Self::arena_duel_with(&dotaoss_world::KITS, radiant, dire)
    }
    #[track_caller]
    fn fountain_duel(
        radiant: dotaoss_proto::HeroId,
        dire: dotaoss_proto::HeroId,
    ) -> (Self, [dotaoss_testkit::SeatHandle; 2]) {
        Self::fountain_duel_with(&dotaoss_world::KITS, radiant, dire)
    }
    #[track_caller]
    fn arena_duel_at(
        radiant: dotaoss_proto::HeroId,
        dire: dotaoss_proto::HeroId,
        dx: i32,
    ) -> (Self, [dotaoss_testkit::SeatHandle; 2]) {
        Self::arena_duel_at_with(&dotaoss_world::KITS, radiant, dire, dx)
    }
    #[track_caller]
    fn arena_duel_facing(
        radiant: dotaoss_proto::HeroId,
        dire: dotaoss_proto::HeroId,
        dx: i32,
    ) -> (Self, [dotaoss_testkit::SeatHandle; 2]) {
        Self::arena_duel_facing_with(&dotaoss_world::KITS, radiant, dire, dx)
    }
    #[track_caller]
    fn arena_duel_held(
        radiant: dotaoss_proto::HeroId,
        dire: dotaoss_proto::HeroId,
        dx: i32,
    ) -> (Self, [dotaoss_testkit::SeatHandle; 2]) {
        Self::arena_duel_held_with(&dotaoss_world::KITS, radiant, dire, dx)
    }
    #[track_caller]
    fn arena_duel_fog(
        radiant: dotaoss_proto::HeroId,
        dire: dotaoss_proto::HeroId,
        dx: i32,
    ) -> (Self, [dotaoss_testkit::SeatHandle; 2]) {
        Self::arena_duel_fog_with(&dotaoss_world::KITS, radiant, dire, dx)
    }
    #[track_caller]
    fn arena_trio(
        r0: dotaoss_proto::HeroId,
        r1: dotaoss_proto::HeroId,
        d0: dotaoss_proto::HeroId,
    ) -> (Self, [dotaoss_testkit::SeatHandle; 3]) {
        Self::arena_trio_with(&dotaoss_world::KITS, r0, r1, d0)
    }
    #[track_caller]
    fn arena_vs_two(
        r0: dotaoss_proto::HeroId,
        d0: dotaoss_proto::HeroId,
        d1: dotaoss_proto::HeroId,
    ) -> (Self, [dotaoss_testkit::SeatHandle; 3]) {
        Self::arena_vs_two_with(&dotaoss_world::KITS, r0, d0, d1)
    }
}

#[track_caller]
#[must_use]
pub fn neutral_duel(
    radiant_hero: dotaoss_proto::HeroId,
    dire_hero: dotaoss_proto::HeroId,
    tier: u8,
    artifact: impl dotaoss_testkit::IntoItem,
    enchantment: Option<dotaoss_proto::ItemId>,
    with_dormant_curio: bool,
) -> (dotaoss_testkit::TestServer, [dotaoss_testkit::SeatHandle; 2]) {
    dotaoss_testkit::neutral_duel_with(
        &dotaoss_world::KITS,
        radiant_hero,
        dire_hero,
        tier,
        artifact,
        enchantment,
        with_dormant_curio,
    )
}

pub fn run_in_dotaoss(
    scenario: &dotaoss_testkit::vscript::ScenarioIr,
) -> Result<dotaoss_testkit::vscript::DotaOSSRunResult, String> {
    dotaoss_testkit::vscript::run_in_dotaoss_with(&dotaoss_world::KITS, scenario)
}
"""
        sc_lib_path.write_text(sc_lib, encoding="utf-8")

    # Verify and rewrite scenario hero targets (`heroes_k01` .. `heroes_k10`) with zero dropped modules!
    hero_mods = collect_scenario_hero_modules(sc_dir)
    was_mods: set[str] = set()
    for old in ("a_d", "e_l", "m_r", "s_z"):
        old_target = sc_dir / f"tests/_targets/heroes_{old}.rs"
        was_mods.update(re.findall(r"^mod (\w+);", old_target.read_text(encoding="utf-8"), re.M))
        old_target.unlink()

    if was_mods != set(hero_mods):
        raise SystemExit(
            f"recut: scenario hero module mismatch: diff={sorted(was_mods ^ set(hero_mods))}"
        )
    unmapped = [m for m in sorted(hero_mods) if m not in hero_to_kit]
    if unmapped:
        raise SystemExit(f"recut: unmapped scenario hero modules: {unmapped}")

    for k in kit_names:
        members = [m for m in sorted(hero_mods) if hero_to_kit[m] == k]
        short = "k" + k.removeprefix("kit")
        body = (
            f"//! Hero scenarios for `{k}`.\n"
            + "".join(f'#[path = "../heroes/{hero_mods[m]}"]\nmod {m};\n' for m in members)
        )
        (sc_dir / f"tests/_targets/heroes_{short}.rs").write_text(body, encoding="utf-8")

    # Wire `Build as _` / `ServerKits as _` / `neutral_duel` / `run_in_dotaoss` into scenario files.
    server_kit_re = re.compile(
        r"\bTestServer::(?:" + "|".join(SERVER_KIT_METHODS) + r")\s*\("
    )
    _inject_scenario_imports(sc_dir / "src", "crate", server_kit_re, skip_lib=True)
    _inject_scenario_imports(sc_dir / "tests", "dotaoss_scenarios", server_kit_re, skip_lib=False)


def _insert_use_line(text: str, use_line: str) -> str:
    if use_line in text:
        return text
    m = re.search(r"^(?:pub(?:\([^)]*\))? )?use ", text, re.M)
    if not m:
        m = re.search(r"^(?:fn|#\[|mod|const|pub|static|type|struct|macro_rules)", text, re.M)
    if not m:
        return use_line + "\n" + text
    return text[: m.start()] + use_line + "\n" + text[m.start() :]


def _inject_into_nested_mods(
    text: str,
    prefix: str,
    server_kit_re: re.Pattern[str],
    parent_has_build: bool,
    parent_has_server_kits: bool,
) -> str:
    out: list[str] = []
    pos = 0
    for m in re.finditer(r"^( *)(?:pub(?:\([^)]*\))? )?mod \w+ \{\n", text, re.M):
        if m.start() < pos:
            continue
        brace = m.end() - 2
        end = close_delim(text, brace, "{", "}")
        body = text[m.end() : end - 1]
        indent = m.group(1) + "    "
        has_super_glob = "use super::*;" in body
        injects: list[str] = []
        if (
            ".build()" in body
            and f"{prefix}::Build as _" not in body
            and not (has_super_glob and parent_has_build)
        ):
            injects.append(f"{indent}use {prefix}::Build as _;\n")
        if (
            server_kit_re.search(body)
            and f"{prefix}::ServerKits as _" not in body
            and not (has_super_glob and parent_has_server_kits)
        ):
            injects.append(f"{indent}use {prefix}::ServerKits as _;\n")
        out.append(text[pos : m.end()])
        out.extend(injects)
        pos = m.end()
    out.append(text[pos:])
    return "".join(out)


def _inject_scenario_imports(
    root: Path,
    prefix: str,
    server_kit_re: re.Pattern[str],
    skip_lib: bool,
) -> None:
    for p in sorted(root.rglob("*.rs")):
        if skip_lib and p.name == "lib.rs":
            continue
        if p.parent.name == "bin":
            continue
        orig = p.read_text(encoding="utf-8")
        text = orig

        if "neutral_duel" in text:
            text = re.sub(
                r"\buse dotaoss_testkit::neutral_duel;",
                f"use {prefix}::neutral_duel;",
                text,
            )
            if "neutral_duel," in text and "dotaoss_testkit::" in text:
                text = text.replace("neutral_duel, ", "")
                text = _insert_use_line(text, f"use {prefix}::neutral_duel;")
        if "run_in_dotaoss" in text and "vscript" in text:
            text = text.replace("run_in_dotaoss, ", "")
            text = _insert_use_line(text, f"use {prefix}::run_in_dotaoss;")
            text = text.replace(
                "generate_calibrated_scenario(",
                "generate_calibrated_scenario(&dotaoss_world::KITS, ",
            )

        for ctor in (
            "Match::new",
            "Match::new_waiting",
            "Match::from_config",
            "Match::from_ability_draft",
            "Match::from_ability_draft_kits",
            "LocalMatch::new",
            "LocalMatch::new_recorded",
            "LocalMatch::new_ability_draft",
            "LocalMatch::new_ability_draft_recorded",
            "LocalMatch::new_shared",
        ):
            text = re.sub(
                rf"\b{re.escape(ctor)}\(",
                f"{ctor}_with(&dotaoss_world::KITS, ",
                text,
            )

        top_level = re.sub(
            r"(?ms)^[ \t]*(?:pub(?:\([^)]*\))? )?mod \w+ \{.*?^[ \t]*\}",
            "",
            text,
        )
        parent_has_build = ".build()" in top_level
        parent_has_server_kits = bool(server_kit_re.search(top_level))
        if parent_has_build:
            text = _insert_use_line(text, f"use {prefix}::Build as _;")
        if parent_has_server_kits:
            text = _insert_use_line(text, f"use {prefix}::ServerKits as _;")
        if ".build()" in text or server_kit_re.search(text):
            text = _inject_into_nested_mods(
                text,
                prefix,
                server_kit_re,
                parent_has_build,
                parent_has_server_kits,
            )

        if text != orig:
            p.write_text(text, encoding="utf-8")


def _inject_uses_into_inline_test_mod(test_tail: str, orig_uses: str, prod_code: str) -> str:
    """Preserve inline `#[cfg(test)] mod ...` in a split hero file with any imports pruned from prod."""
    if not test_tail.strip():
        return ""
    m = re.search(r"(#\[cfg\(test\)\]\s*\n(?:pub(?:\([^)]*\))?\s+)?mod\s+\w+\s*\{\n)", test_tail)
    if not m:
        return "\n" + test_tail
    # Prune `orig_uses` specifically against the test module body, excluding items already imported in prod.
    prod_uses_set = set(re.findall(r"(?m)^use [^;]+;", prod_code))
    extra_candidates = "\n".join(
        line
        for line in orig_uses.splitlines()
        if line.strip() and line.strip() not in prod_uses_set
    )
    pruned = prune_unused_imports(
        extra_candidates + "\n",
        keep_pub_use=False,
        used_code_override=test_tail,
    ).strip()
    if not pruned:
        return "\n" + test_tail
    indented = "\n".join("    " + line for line in pruned.splitlines()) + "\n"
    return "\n" + test_tail[: m.end()] + indented + test_tail[m.end() :]


def _format_generated_files(paths: list[Path]) -> None:
    """Format generated Rust files with `rustfmt` when available so split output passes `cargo fmt --check`."""
    rustfmt = shutil.which("rustfmt")
    if not rustfmt or not paths:
        return
    batch = 64
    for i in range(0, len(paths), batch):
        chunk = [str(p) for p in paths[i : i + batch]]
        subprocess.run(
            [rustfmt, "--edition", "2024", *chunk],
            check=True,
        )


def recut(
    repo_root: Path,
    num_kits: int = 10,
    query_lines: int = 30,
    run_fmt: bool = True,
) -> dict[str, object]:
    """Execute the full nested kit split on `repo_root`."""
    crates_dir = repo_root / "crates"
    old_world = crates_dir / "dotaoss_world"
    sim_dir = crates_dir / "dotaoss_sim"
    kits_dir = crates_dir / "kits"

    if sim_dir.exists() or kits_dir.exists():
        raise SystemExit(
            f"recut: {sim_dir} or {kits_dir} already exists; run against an unsplit checkout"
        )
    if not old_world.is_dir():
        raise SystemExit(f"recut: missing {old_world}")

    # Capture complete `#[test]` multiset BEFORE any split so zero tests can ever vanish silently.
    before_tests = collect_rust_test_names([old_world / "src", old_world / "tests"])

    install_kit_macro(crates_dir)

    # Preserve facade-only artifacts before moving `dotaoss_world` -> `dotaoss_sim`.
    saved_build_rs = (old_world / "build.rs").read_text(encoding="utf-8")
    saved_sim_source_rs = (old_world / "sim_source.rs").read_text(encoding="utf-8")
    saved_clippy_toml = (old_world / "clippy.toml").read_text(encoding="utf-8")
    saved_bench_main = (old_world / "benches/dummy/main.rs").read_text(encoding="utf-8")
    saved_cov_test = (old_world / "tests/coverage_determinism.rs").read_text(encoding="utf-8")
    saved_laning_alloc_test = (old_world / "tests/laning_alloc_budget.rs").read_text(encoding="utf-8")
    saved_steady_alloc_test = (old_world / "tests/steady_state_alloc.rs").read_text(encoding="utf-8")
    saved_world_lib = (old_world / "src/lib.rs").read_text(encoding="utf-8")

    # Move engine into `crates/dotaoss_sim`
    shutil.move(str(old_world), str(sim_dir))
    for remove_rel in (
        "build.rs",
        "sim_source.rs",
        "tests/coverage_determinism.rs",
        "tests/laning_alloc_budget.rs",
        "tests/steady_state_alloc.rs",
    ):
        p = sim_dir / remove_rel
        if not p.is_file():
            raise SystemExit(f"recut: expected {p} to exist")
        p.unlink()
    if (sim_dir / "tests").is_dir() and not any((sim_dir / "tests").iterdir()):
        (sim_dir / "tests").rmdir()
    if (sim_dir / "benches").is_dir():
        shutil.rmtree(sim_dir / "benches")

    # Update `crates/dotaoss_sim/Cargo.toml`
    sim_toml = (sim_dir / "Cargo.toml").read_text(encoding="utf-8")
    sim_toml = replace_once(
        sim_toml,
        'name = "dotaoss_world"',
        'name = "dotaoss_sim"',
        "sim Cargo.toml: crate name",
    )
    sim_toml = sub_once(
        r"\[build-dependencies\][\s\S]*?(?=\n\[)",
        "",
        sim_toml,
        "sim Cargo.toml: drop build-dependencies",
    )
    sim_toml = sub_once(
        r'\[\[bench\]\]\nname = "dummy"\npath = "benches/dummy/main\.rs"\nharness = false\nrequired-features = \["bench"\]\n\n?',
        "",
        sim_toml,
        "sim Cargo.toml: drop dummy bench",
    )
    (sim_dir / "Cargo.toml").write_text(sim_toml, encoding="utf-8")

    # Strip `sim_identity` / `SIM_ID` from `dotaoss_sim/src/lib.rs` (they live on facade `dotaoss_world`)
    sim_lib_path = sim_dir / "src/lib.rs"
    sim_lib = sim_lib_path.read_text(encoding="utf-8")
    sim_lib = sub_once(
        r"\nmod sim_identity \{[\s\S]*?(?=\n/// Unstable raw ECS access)",
        "\n",
        sim_lib,
        "sim lib.rs: strip sim_identity block",
    )
    sim_lib_path.write_text(sim_lib, encoding="utf-8")

    # Validate committed 10-kit partition against discovered heroes and `KIT_BUCKETS`
    game_dir = sim_dir / "src/game"
    systems_dir = game_dir / "systems"
    groups, hero_to_kit, kit_names = partition_heroes(
        crates_dir, systems_dir, num_kits, cov_test_src=saved_cov_test
    )
    heroes = discover_heroes(crates_dir)

    def kit_of(stem: str) -> str:
        return hero_to_kit[COMPANION_FILES.get(stem, stem)]

    for i, grp in enumerate(groups):
        print(f"recut: {kit_names[i]} ({len(grp)} heroes): {grp[0]} .. {grp[-1]}")

    # Extract hero `impl World` blocks while preserving inline `#[cfg(test)]` modules!
    fn_re = re.compile(r"(?:^|\n)[ \t]*(?:pub(?:\([^)]*\))?\s+)?(?:const\s+)?fn\s+(\w+)")
    bodies: dict[str, list[str]] = {}
    left: dict[str, str] = {}
    hero_test_tails: dict[str, str] = {}
    for p in sorted(systems_dir.glob("*.rs")):
        stem = p.stem
        if stem not in heroes and stem not in COMPANION_FILES:
            continue
        text = p.read_text(encoding="utf-8")
        test_tail = ""
        cut = re.search(r"#\[cfg\(test\)\]\s*\n(?:pub(?:\([^)]*\))?\s+)?mod\s+\w+\s*\{", text)
        if cut:
            test_tail = text[cut.start() :]
            text = text[: cut.start()]
        blocks: list[str] = []
        out_parts: list[str] = []
        pos = 0
        for m in re.finditer(r"^impl World \{", text, re.M):
            if m.start() < pos:
                continue
            end = close_delim(text, text.index("{", m.start()))
            out_parts.append(text[pos : m.start()])
            blocks.append(text[m.start() : end])
            pos = end
        out_parts.append(text[pos:])
        if blocks:
            bodies[stem] = blocks
            left[stem] = "".join(out_parts)
            if test_tail:
                hero_test_tails[stem] = test_tail

    # Keep small `&self` queries (<= query_lines), generics, `impl Trait`, and no-`self` helpers below in `dotaoss_sim`.
    low_tokens: set[str] = set()
    if query_lines > 0:
        tok_re = re.compile(r"(?:\.\s*|World::|Self::)(\w+)")
        for p in (sim_dir / "src").rglob("*.rs"):
            if "/tests" in p.as_posix():
                continue
            stem = p.stem
            content = (
                left[stem]
                if stem in left and p.parent == systems_dir
                else p.read_text(encoding="utf-8")
            )
            low_tokens.update(tok_re.findall(re.sub(r"//.*", "", content)))

    kept_below: set[str] = set()
    fn_with_attrs_re = re.compile(
        r"(?:(?<=\n)|^)(?:[ \t]*(?:///[^\n]*|#\[[^\n]*)\n)*[ \t]*(?:pub(?:\([^)]*\))?\s+)?(?:const\s+)?fn\s+(\w+)"
    )
    for stem, blocks in bodies.items():
        keep_code = ""
        for idx, blk in enumerate(blocks):
            o0 = blk.index("{") + 1
            inner = blk[o0:-1]
            res_parts: list[str] = []
            j = 0
            for m in fn_with_attrs_re.finditer(inner):
                if m.start() < j:
                    continue
                k = inner.index("(", m.end())
                a = close_delim(inner, k, "(", ")")
                o = inner.index("{", a)
                e = close_delim(inner, o)
                fn_name = m.group(1)
                generics = inner[m.end() : k].strip()
                params = inner[k + 1 : a - 1].strip()
                has_self = bool(re.match(r"&?\s*(mut\s+)?self\b", params))
                is_type_generic = generics.startswith("<") and "'" not in generics
                has_impl_trait = "impl " in inner[k:o]
                is_small_query = (
                    query_lines > 0
                    and fn_name in low_tokens
                    and params.startswith("&self")
                    and inner[o:e].count("\n") <= query_lines
                )
                if not has_self or is_type_generic or has_impl_trait or is_small_query:
                    fn_src = inner[m.start() : e]
                    fn_src = re.sub(
                        r"(\n|^)([ \t]*)(?:pub(?:\([^)]*\))?\s+)?(const\s+)?fn ",
                        r"\1\2pub \3fn ",
                        fn_src,
                        count=1,
                    )
                    keep_code += fn_src + "\n"
                    kept_below.add(fn_name)
                    res_parts.append(inner[j : m.start()])
                else:
                    res_parts.append(inner[j:e])
                j = e
            blocks[idx] = blk[:o0] + "".join(res_parts) + inner[j:] + "}"
        if keep_code:
            left[stem] += "\nimpl World {\n" + keep_code + "}\n"

    # Discover cross-boundary method calls (`KitCalls` rows)
    src_map: dict[Path, str] = {
        p: p.read_text(encoding="utf-8") for p in sorted((sim_dir / "src").rglob("*.rs"))
    }
    home: dict[str, str] = {}
    sigs: dict[str, tuple[str, str, str]] = {}
    for stem, blocks in bodies.items():
        for blk in blocks:
            inner = blk[blk.index("{") + 1 : -1]
            j = 0
            for m in fn_re.finditer(inner):
                if m.start() < j:
                    continue
                name = m.group(1)
                k = inner.index("(", m.end())
                gen = inner[m.end() : k].strip()
                a = close_delim(inner, k, "(", ")")
                o = inner.index("{", a)
                home[name] = stem
                sigs[name] = (gen, inner[k + 1 : a - 1], inner[a:o].strip())
                j = close_delim(inner, o)

    def location_of(path: Path) -> str:
        if path.parent == systems_dir and path.stem in bodies:
            return kit_of(path.stem)
        return "sim"

    named: dict[str, set[str]] = collections.defaultdict(set)
    call_re = re.compile(r"(?:\.\s*|World::|Self::|=>\s*(?=\w+\())(\w+)")
    for p, text in src_map.items():
        if "/tests" in p.as_posix():
            continue
        loc = location_of(p)
        clean = re.sub(r"//.*", "", text)
        if loc != "sim":
            for n in call_re.findall(re.sub(r"//.*", "", left[p.stem])):
                if n in home:
                    named[n].add("sim")
        for n in call_re.findall(clean):
            if n in home and kit_of(home[n]) != loc:
                named[n].add(loc)
        if loc == "sim":
            for m in re.finditer(r"\btick!\s*\(([^;]*?)\)", clean):
                for n in re.findall(r"\w+", m.group(1)):
                    if n in home:
                        named[n].add(loc)
            if p.name in ("kit_ticks.rs", "ability.rs") and p.parent.name in ("game", "config"):
                for n in re.findall(r"\b(\w+)\b", clean):
                    if n in home:
                        named[n].add(loc)

    rows = sorted(named)
    bad = [n for n in rows if sigs[n][0] or "impl " in sigs[n][1] + sigs[n][2]]
    if bad:
        raise SystemExit(f"recut: unexpected generic/impl-trait cross-kit rows: {bad}")

    # Preserve each hero file's original `use` statements before stripping moved methods from `dotaoss_sim`.
    orig_hero_uses: dict[str, str] = {}
    for stem in bodies:
        hero_src = src_map[systems_dir / f"{stem}.rs"]
        uses = "\n".join(re.findall(r"^use [^;]+;", hero_src, re.M))
        uses = uses.replace("super::super::", "crate::game::").replace("super::", "crate::game::systems::")
        orig_hero_uses[stem] = uses

    # Open visibility in `dotaoss_sim` (zero blanket warning suppressions).
    for p in list(src_map):
        text = src_map[p]
        if p.parent == systems_dir and p.stem in left:
            text = left[p.stem]
        text = re.sub(r"\bpub\((?:super|crate|in [\w:]+)\)", "pub", text)
        src_map[p] = text

    for p in list(src_map):
        if "/tests" not in p.as_posix() and (
            "/game/components/" in p.as_posix()
            or (p.parent == systems_dir and p.stem in left)
        ):
            src_map[p] = make_items_pub(src_map[p])

    for p in list(src_map):
        if p.parent == systems_dir and p.stem in left:
            pruned_prod = prune_unused_imports(src_map[p], keep_pub_use=True)
            if p.stem in hero_test_tails:
                pruned_prod += _inject_uses_into_inline_test_mod(
                    hero_test_tails[p.stem], orig_hero_uses[p.stem], pruned_prod
                )
            src_map[p] = pruned_prod

    sys_mod_path = systems_dir / "mod.rs"
    src_map[sys_mod_path] = "pub mod kit_calls;\n" + re.sub(
        r"^mod (\w+);", r"pub mod \1;", src_map[sys_mod_path], flags=re.M
    )
    game_mod_path = game_dir / "mod.rs"
    src_map[game_mod_path] = re.sub(
        r"^mod (\w+);", r"pub mod \1;", src_map[game_mod_path], flags=re.M
    )
    for p in list(src_map):
        if (
            p.name == "mod.rs"
            and "/game/" in p.as_posix()
            and "tests" not in p.as_posix()
            and p
            not in (
                game_dir / "components/mod.rs",
                game_dir / "project/mod.rs",
                systems_dir / "stats/mod.rs",
            )
        ):
            src_map[p] = re.sub(r"^mod (\w+);", r"pub mod \1;", src_map[p], flags=re.M)

    lib_txt = src_map[sim_lib_path]
    lib_txt = replace_once(lib_txt, "mod session;", "pub mod session;", "sim lib.rs: pub mod session")
    src_map[sim_lib_path] = lib_txt + "\npub use crate::game::systems::kit_calls::KitCalls;\n"

    for p in list(src_map):
        if "/tests" in p.as_posix():
            continue
        q = src_map[p]
        parts: list[str] = []
        pos = 0
        for m in re.finditer(r"^macro_rules! (\w+) \{", q, re.M):
            o = m.end() - 1
            e = close_delim(q, o)
            parts.append(
                q[pos : m.start()]
                + "#[macro_export]\n"
                + re.sub(r"(?<![$\w])crate::", r"$crate::", q[m.start() : e])
            )
            pos = e
        parts.append(q[pos:])
        src_map[p] = "".join(parts)

    for p, text in src_map.items():
        p.write_text(text, encoding="utf-8")

    # Generate per-hero `crates/dotaoss_sim/src/game/systems/kit_calls/<hero>.rs` + `mod.rs`
    generated_rs_files: list[Path] = []
    by_hero: dict[str, list[tuple[str, str, list[str], str]]] = collections.defaultdict(list)
    by_kit_heroes: dict[str, list[str]] = collections.defaultdict(list)

    def qualify_sig_path(s: str) -> str:
        return (
            s.replace("Self", "World")
            .replace("super::super::", "crate::game::")
            .replace("super::", "crate::game::systems::")
        )

    for n in rows:
        self_param, params = split_params(sigs[n][1])
        if self_param not in ("&self", "&mut self"):
            raise SystemExit(f"recut: cross-kit row `{n}` lacks &self/&mut self receiver")
        ret = qualify_sig_path(sigs[n][2])
        fn_types = [{"&self": "&World", "&mut self": "&mut World"}[self_param]] + [
            qualify_sig_path(ty) for _, ty in params
        ]
        by_hero[home[n]].append((n, self_param, fn_types, ret))

    kit_calls_dir = systems_dir / "kit_calls"
    kit_calls_dir.mkdir(exist_ok=True)
    hero_order = sorted(by_hero)

    for stem in hero_order:
        rs = by_hero[stem]
        by_kit_heroes[kit_of(stem)].append(stem)
        orig_uses = "\n".join(
            u
            for u in re.findall(r"^use [^;]+;", orig_hero_uses[stem], re.M)
            if "::*;" not in u
        )
        sig_type_text = "\n".join(
            f"{', '.join(fn_types)} {ret}" for _, _, fn_types, ret in rs
        )
        sig_idents = set(
            re.findall(r"(?<![:\.\w])([A-Za-z_][A-Za-z0-9_]*)\b", sig_type_text)
        )
        own_types = set(
            re.findall(
                r"^pub (?:struct|enum|type) (\w+)",
                src_map[systems_dir / f"{stem}.rs"],
                re.M,
            )
        )
        needed_own = sorted(own_types & sig_idents)
        extra_uses: list[str] = []
        if needed_own:
            extra_uses.append(
                f"use crate::game::systems::{stem}::{{{', '.join(needed_own)}}};"
            )
        if not re.search(r"\bWorld\b", orig_uses):
            extra_uses.append("use crate::game::World;")
        lines = [
            f"//! Generated `KitCalls` table and forwarders for `{stem}`.",
            "",
            orig_uses,
            *extra_uses,
            "",
            "#[derive(Clone, Copy)]",
            '#[allow(clippy::type_complexity, reason = "generated KitCalls dispatch table mirrors hero method signatures")]',
            "pub struct Calls {",
        ]
        for n, _, fn_types, ret in rs:
            ret_part = f" {ret}" if ret else ""
            lines.append(f"    pub {n}: fn({', '.join(fn_types)}){ret_part},")
        lines.append("}")
        lines.append("")
        lines.append("impl World {")
        for n, self_param, _, ret in rs:
            _, params = split_params(sigs[n][1])
            param_decls = [self_param] + [f"{an}: {qualify_sig_path(ty)}" for an, ty in params]
            call_args = ["self"] + [an for an, _ in params]
            ret_part = f" {ret}" if ret else ""
            if len(param_decls) > 7:
                lines.append(
                    '    #[allow(clippy::too_many_arguments, reason = "generated forwarder mirrors hero method signature")]'
                )
            lines.append(
                f"    #[inline]\n    pub fn {n}({', '.join(param_decls)}){ret_part} {{\n"
                f"        (self.kits.{stem}.{n})({', '.join(call_args)})\n"
                "    }"
            )
        lines.append("}")

        lines.append("")
        lines.append("#[cfg(test)]")
        lines.append("pub const STUB: Calls = Calls {")
        for n, _, fn_types, ret in rs:
            ret_part = f" {ret}" if ret else ""
            stub_args = ", ".join(f"_: {ty}" for ty in fn_types)
            lines.append(
                f'    {n}: |{stub_args}|{ret_part} {{ panic!("kit call `{stem}::{n}` invoked with stub KitCalls") }},'
            )
        lines.append("};")

        file_text = prune_unused_imports(
            "\n".join(lines) + "\n",
            keep_pub_use=False,
            used_code_override=sig_type_text,
        )
        out_path = kit_calls_dir / f"{stem}.rs"
        out_path.write_text(file_text, encoding="utf-8")
        generated_rs_files.append(out_path)

    mod_lines = [
        "//! Generated per-hero dispatch tables for `dotaoss_sim`.",
        "",
    ] + [f"pub mod {stem};" for stem in hero_order] + [
        "",
        "#[derive(Clone, Copy)]",
        "pub struct KitCalls {",
    ] + [f"    pub {stem}: {stem}::Calls," for stem in hero_order] + [
        "}",
        "",
        "#[cfg(test)]",
        "pub static STUB_KITS: KitCalls = KitCalls {",
    ] + [f"    {stem}: {stem}::STUB," for stem in hero_order] + ["};", ""]
    kc_mod = kit_calls_dir / "mod.rs"
    kc_mod.write_text("\n".join(mod_lines), encoding="utf-8")
    generated_rs_files.append(kc_mod)

    # Wire explicit `kits: &'static KitCalls` constructors in `dotaoss_sim`.
    wire_kits_argument_in_sim(sim_dir, hero_order)

    # Generate the 10 nested hero kit crates under `crates/kits/dotaoss_kit01..10`!
    rows_set = set(rows)
    kits_dir.mkdir(parents=True, exist_ok=True)
    for k in kit_names:
        pkg = f"dotaoss_{k}"
        kdir = kits_dir / pkg
        (kdir / "src").mkdir(parents=True, exist_ok=True)
        (kdir / "clippy.toml").write_text(saved_clippy_toml, encoding="utf-8")
        (kdir / "Cargo.toml").write_text(
            f"""[package]
name = "{pkg}"
version.workspace = true
edition.workspace = true
rust-version.workspace = true
license.workspace = true
publish = false

[features]
default = []

[dependencies]
dotaoss_core = {{ workspace = true }}
dotaoss_data = {{ workspace = true }}
dotaoss_derive = {{ workspace = true }}
dotaoss_proto = {{ workspace = true }}
dotaoss_sim = {{ workspace = true }}
rand_chacha = {{ workspace = true }}
tracing = {{ workspace = true }}

[dev-dependencies]
dotaoss_dev_features.workspace = true

[lints]
workspace = true
""",
            encoding="utf-8",
        )
        mine = [b for b in sorted(bodies) if kit_of(b) == k]
        traits_by_stem: dict[str, list[str]] = {}
        local_only_fns: dict[str, list[set[str]]] = {}
        for stem in mine:
            trs: list[str] = []
            fns_per_blk: list[set[str]] = []
            for i, blk in enumerate(bodies[stem]):
                trs.append(
                    "".join(w.capitalize() for w in stem.split("_")) + "Kit" + (str(i + 1) if i else "")
                )
                fns_per_blk.append({fn_m for fn_m in fn_re.findall(blk) if fn_m not in rows_set})
            traits_by_stem[stem] = trs
            local_only_fns[stem] = fns_per_blk

        for stem in mine:
            orig_sim = (systems_dir / f"{stem}.rs").read_text(encoding="utf-8")
            uses = orig_hero_uses[stem]
            own = sorted(
                set(
                    re.findall(
                        r"^pub (?:const fn|struct|enum|const|static|fn|type|trait) (\w+)",
                        re.sub(r"^#\[cfg\(test\)\]\n.*$", "", orig_sim, flags=re.M),
                        re.M,
                    )
                )
                - {"_"}
            )
            blocks_code = ""
            for tr_name, blk in zip(traits_by_stem[stem], bodies[stem]):
                blocks_code += (
                    f"\n#[dotaoss_derive::kit({tr_name})]\n"
                    + re.sub(r"\bpub\((?:super|crate|in [\w:]+)\)", "pub", blk)
                    + "\n"
                )
            blocks_code = re.sub(
                r"\bcrate::(engine|game|session|draft|profile|pause|lobby|local|chat)\b",
                r"dotaoss_sim::\1",
                blocks_code,
            )
            blocks_code = re.sub(r"\bsuper::super::", "dotaoss_sim::game::", blocks_code)
            blocks_code = re.sub(r"\bsuper::", "dotaoss_sim::game::systems::", blocks_code)
            blocks_code = blocks_code.replace("dotaoss_sim::game::systems::kits", "crate::kits")

            blocks_clean = strip_comments_and_strings(blocks_code)
            body_idents = set(
                re.findall(r"(?<![:\.\w])([A-Za-z_][A-Za-z0-9_]*)\b", blocks_clean)
            )
            body_methods = set(re.findall(r"\.\s*([A-Za-z_][A-Za-z0-9_]*)\s*\(", blocks_clean))
            used_own = [item for item in own if item in body_idents]
            header_lines: list[str] = []
            if used_own:
                header_lines.append(
                    f"use dotaoss_sim::game::systems::{stem}::{{{', '.join(used_own)}}};"
                )
            uses_clean = re.sub(r"\bpub use ", "use ", uses)
            uses_clean = re.sub(
                r"\bcrate::(engine|game|session|draft|profile|pause|lobby|local|chat)\b",
                r"dotaoss_sim::\1",
                uses_clean,
            )
            uses_clean = re.sub(r"\bsuper::super::", "dotaoss_sim::game::", uses_clean)
            uses_clean = re.sub(r"\bsuper::", "dotaoss_sim::game::systems::", uses_clean)
            if uses_clean.strip():
                header_lines.append(uses_clean)
            if not re.search(r"\bWorld\b", uses_clean):
                header_lines.append("use dotaoss_sim::game::World;")

            needed_sibling_traits: list[str] = []
            for b2 in mine:
                if b2 == stem:
                    continue
                for tr2, fns2 in zip(traits_by_stem[b2], local_only_fns[b2]):
                    if fns2 & body_methods:
                        needed_sibling_traits.append(tr2)

            raw_file = "\n".join(header_lines) + "\n" + blocks_code
            pruned = prune_unused_imports(raw_file, keep_pub_use=False)
            if needed_sibling_traits:
                trait_use = (
                    f"use crate::kits::{{{', '.join(sorted(set(needed_sibling_traits)))}}};\n"
                )
                pruned = trait_use + pruned
            kit_hero_path = kdir / f"src/{stem}.rs"
            kit_hero_path.write_text(pruned, encoding="utf-8")
            generated_rs_files.append(kit_hero_path)

        lib_lines = [
            f"//! Hero kit implementations for `{pkg}`.",
            "",
            "#![forbid(unsafe_code)]",
            '#![recursion_limit = "256"]',
            "",
        ]
        for stem in mine:
            lib_lines.append(f"pub mod {stem};")
        lib_lines.append("")
        lib_lines.append("pub mod kits {")
        for stem, trs in traits_by_stem.items():
            lib_lines.append(f"    pub use crate::{stem}::{{{', '.join(trs)}}};")
        lib_lines.append("}")
        lib_lines.append("")
        lib_lines.append("use dotaoss_sim::game::World;")
        lib_lines.append("use dotaoss_sim::game::systems::kit_calls;")
        lib_lines.append("")
        for stem in sorted(by_kit_heroes[k]):
            lib_lines.append(
                f"pub const {stem.upper()}: kit_calls::{stem}::Calls = kit_calls::{stem}::Calls {{"
            )
            for n, _, _, _ in by_hero[stem]:
                owner_tr = next(
                    tr_name
                    for tr_name, blk in zip(traits_by_stem[stem], bodies[stem])
                    if re.search(rf"\bfn {re.escape(n)}\b", blk)
                )
                lib_lines.append(f"    {n}: <World as crate::{stem}::{owner_tr}>::{n},")
            lib_lines.append("};")
        kit_lib_path = kdir / "src/lib.rs"
        kit_lib_path.write_text("\n".join(lib_lines) + "\n", encoding="utf-8")
        generated_rs_files.append(kit_lib_path)

    # Build the thin facade `crates/dotaoss_world/`
    facade_dir = crates_dir / "dotaoss_world"
    (facade_dir / "src").mkdir(parents=True, exist_ok=True)
    (facade_dir / "benches/dummy").mkdir(parents=True, exist_ok=True)
    (facade_dir / "tests").mkdir(parents=True, exist_ok=True)
    (facade_dir / "build.rs").write_text(saved_build_rs, encoding="utf-8")
    (facade_dir / "sim_source.rs").write_text(saved_sim_source_rs, encoding="utf-8")
    (facade_dir / "clippy.toml").write_text(saved_clippy_toml, encoding="utf-8")

    kit_dep_lines = "".join(f'dotaoss_{k} = {{ workspace = true }}\n' for k in kit_names)
    (facade_dir / "Cargo.toml").write_text(
        f"""[package]
name = "dotaoss_world"
version.workspace = true
edition.workspace = true
rust-version.workspace = true
license.workspace = true
publish = false
description = "Thin facade assembling dotaoss_sim and all hero kit crates with SIM_ID."
readme.workspace = true
keywords.workspace = true
categories.workspace = true

[features]
default = []
bench = ["dotaoss_sim/bench"]
phase-profile = ["dotaoss_sim/phase-profile"]
unstable = ["dotaoss_sim/unstable"]

[dependencies]
dotaoss_core = {{ workspace = true }}
dotaoss_proto = {{ workspace = true }}
dotaoss_sim = {{ workspace = true }}
{kit_dep_lines}
[build-dependencies]
prettyplease.workspace = true
proc-macro2.workspace = true
quote.workspace = true
sha2.workspace = true
syn.workspace = true
toml.workspace = true

[dev-dependencies]
criterion = {{ workspace = true }}
dotaoss_bot_sdk = {{ workspace = true }}
dotaoss_client = {{ workspace = true }}
dotaoss_dev_features.workspace = true
prettyplease.workspace = true
proc-macro2 = {{ workspace = true, features = ["span-locations"] }}
quote.workspace = true
serde = {{ workspace = true }}
serde_json = {{ workspace = true }}
sha2.workspace = true
syn.workspace = true
toml.workspace = true

[[bench]]
name = "dummy"
path = "benches/dummy/main.rs"
harness = false
required-features = ["bench"]

[lints]
workspace = true
""",
        encoding="utf-8",
    )

    sim_id_match = re.search(
        r"(mod sim_identity \{[\s\S]*?)(?=\n/// Unstable raw ECS access)",
        saved_world_lib,
    )
    if not sim_id_match:
        raise SystemExit("recut: could not extract `mod sim_identity` from crates/dotaoss_world/src/lib.rs")
    sim_id_block = sim_id_match.group(1)

    kits_entries = "\n".join(
        f"    {stem}: dotaoss_{kit_of(stem)}::{stem.upper()}," for stem in hero_order
    )
    facade_lib = f"""//! Thin facade assembling `dotaoss_sim` with all 10 hero kit crates (`crates/kits/dotaoss_kit01..10`).

#![forbid(unsafe_code)]

pub use dotaoss_sim::*;

/// Complete hero kit function table assembled from `crates/kits/dotaoss_kit01..10`.
pub static KITS: dotaoss_sim::KitCalls = dotaoss_sim::KitCalls {{
{kits_entries}
}};

/// Convenience [`Match`] constructors bound to [`KITS`].
pub trait MatchKits: Sized {{
    fn new(setup: &MatchSetup, secrets: &MatchSecrets) -> Result<Self, SetupError>;
    fn new_waiting(setup: &MatchSetup, secrets: &MatchSecrets) -> Result<Self, SetupError>;
    fn from_config(
        cfg: &MatchConfig,
        delays: &[OrderDelay],
        chat: chat::SeatChat,
    ) -> Result<Self, SetupError>;
    fn from_ability_draft(
        cfg: &mut MatchConfig,
        delays: &[OrderDelay],
        chat: chat::SeatChat,
    ) -> Result<Self, SetupError>;
    fn from_ability_draft_kits(
        cfg: &MatchConfig,
        drafted: &[dotaoss_proto::DraftedKit],
        delays: &[OrderDelay],
        chat: chat::SeatChat,
    ) -> Result<Self, SetupError>;
}}

impl MatchKits for Match {{
    fn new(setup: &MatchSetup, secrets: &MatchSecrets) -> Result<Self, SetupError> {{
        Self::new_with(&KITS, setup, secrets)
    }}
    fn new_waiting(setup: &MatchSetup, secrets: &MatchSecrets) -> Result<Self, SetupError> {{
        Self::new_waiting_with(&KITS, setup, secrets)
    }}
    fn from_config(
        cfg: &MatchConfig,
        delays: &[OrderDelay],
        chat: chat::SeatChat,
    ) -> Result<Self, SetupError> {{
        Self::from_config_with(&KITS, cfg, delays, chat)
    }}
    fn from_ability_draft(
        cfg: &mut MatchConfig,
        delays: &[OrderDelay],
        chat: chat::SeatChat,
    ) -> Result<Self, SetupError> {{
        Self::from_ability_draft_with(&KITS, cfg, delays, chat)
    }}
    fn from_ability_draft_kits(
        cfg: &MatchConfig,
        drafted: &[dotaoss_proto::DraftedKit],
        delays: &[OrderDelay],
        chat: chat::SeatChat,
    ) -> Result<Self, SetupError> {{
        Self::from_ability_draft_kits_with(&KITS, cfg, drafted, delays, chat)
    }}
}}

/// Convenience [`local::LocalMatch`] constructors bound to [`KITS`].
pub trait LocalMatchKits: Sized {{
    fn new(
        cfg: &MatchConfig,
        delays: &[OrderDelay],
    ) -> Result<(Self, Vec<Vec<dotaoss_proto::ServerMsg>>), local::LocalError>;
    fn new_recorded(
        cfg: &MatchConfig,
        delays: &[OrderDelay],
    ) -> Result<(Self, Vec<Vec<dotaoss_proto::ServerMsg>>), local::LocalError>;
    fn new_ability_draft(
        cfg: &MatchConfig,
        drafted: &[dotaoss_proto::DraftedKit],
        delays: &[OrderDelay],
    ) -> Result<(Self, Vec<Vec<dotaoss_proto::ServerMsg>>), local::LocalError>;
    fn new_ability_draft_recorded(
        cfg: &MatchConfig,
        drafted: &[dotaoss_proto::DraftedKit],
        delays: &[OrderDelay],
    ) -> Result<(Self, Vec<Vec<dotaoss_proto::ServerMsg>>), local::LocalError>;
    fn new_shared(
        cfg: &MatchConfig,
        delays: &[OrderDelay],
        recorded: bool,
    ) -> Result<(Self, Vec<Vec<local::LocalMessage>>), local::LocalError>;
}}

impl LocalMatchKits for local::LocalMatch {{
    fn new(
        cfg: &MatchConfig,
        delays: &[OrderDelay],
    ) -> Result<(Self, Vec<Vec<dotaoss_proto::ServerMsg>>), local::LocalError> {{
        Self::new_with(&KITS, cfg, delays)
    }}
    fn new_recorded(
        cfg: &MatchConfig,
        delays: &[OrderDelay],
    ) -> Result<(Self, Vec<Vec<dotaoss_proto::ServerMsg>>), local::LocalError> {{
        Self::new_recorded_with(&KITS, cfg, delays)
    }}
    fn new_ability_draft(
        cfg: &MatchConfig,
        drafted: &[dotaoss_proto::DraftedKit],
        delays: &[OrderDelay],
    ) -> Result<(Self, Vec<Vec<dotaoss_proto::ServerMsg>>), local::LocalError> {{
        Self::new_ability_draft_with(&KITS, cfg, drafted, delays)
    }}
    fn new_ability_draft_recorded(
        cfg: &MatchConfig,
        drafted: &[dotaoss_proto::DraftedKit],
        delays: &[OrderDelay],
    ) -> Result<(Self, Vec<Vec<dotaoss_proto::ServerMsg>>), local::LocalError> {{
        Self::new_ability_draft_recorded_with(&KITS, cfg, drafted, delays)
    }}
    fn new_shared(
        cfg: &MatchConfig,
        delays: &[OrderDelay],
        recorded: bool,
    ) -> Result<(Self, Vec<Vec<local::LocalMessage>>), local::LocalError> {{
        Self::new_shared_with(&KITS, cfg, delays, recorded)
    }}
}}

/// Convenience [`local::LocalLobby`] constructors bound to [`KITS`].
pub trait LocalLobbyKits: Sized {{
    fn new(
        map: dotaoss_proto::MapId,
        rules: dotaoss_proto::RulePreset,
        seed: u64,
        same_heroes: bool,
    ) -> Result<Self, local::LocalError>;
    fn with_cm_config(
        map: dotaoss_proto::MapId,
        seed: u64,
        cm_config: dotaoss_core::CaptainsModeConfig,
    ) -> Result<Self, local::LocalError>;
}}

impl LocalLobbyKits for local::LocalLobby {{
    fn new(
        map: dotaoss_proto::MapId,
        rules: dotaoss_proto::RulePreset,
        seed: u64,
        same_heroes: bool,
    ) -> Result<Self, local::LocalError> {{
        Self::new_with(&KITS, map, rules, seed, same_heroes)
    }}
    fn with_cm_config(
        map: dotaoss_proto::MapId,
        seed: u64,
        cm_config: dotaoss_core::CaptainsModeConfig,
    ) -> Result<Self, local::LocalError> {{
        Self::with_cm_config_with(&KITS, map, seed, cm_config)
    }}
}}

{sim_id_block}
"""
    facade_lib_path = facade_dir / "src/lib.rs"
    facade_lib_path.write_text(facade_lib, encoding="utf-8")
    generated_rs_files.append(facade_lib_path)

    cov_updated = replace_once(
        saved_cov_test,
        "Match::new(&setup, &secrets)",
        "Match::new_with(&dotaoss_world::KITS, &setup, &secrets)",
        "coverage_determinism: Match::new_with",
    )
    (facade_dir / "tests/coverage_determinism.rs").write_text(cov_updated, encoding="utf-8")
    laning_updated = replace_all_required(
        saved_laning_alloc_test,
        "Match::new(",
        "Match::new_with(&dotaoss_world::KITS, ",
        "laning_alloc_budget: Match::new_with",
    )
    (facade_dir / "tests/laning_alloc_budget.rs").write_text(laning_updated, encoding="utf-8")
    steady_updated = replace_all_required(
        saved_steady_alloc_test,
        "Match::new(",
        "Match::new_with(&dotaoss_world::KITS, ",
        "steady_state_alloc: Match::new_with",
    )
    (facade_dir / "tests/steady_state_alloc.rs").write_text(steady_updated, encoding="utf-8")

    bench_updated = replace_all_required(
        saved_bench_main,
        "DummyBench::build(",
        "DummyBench::build_with(&dotaoss_world::KITS, ",
        "bench dummy: DummyBench::build_with",
    )
    bench_updated = replace_all_required(
        bench_updated,
        "SkirmishBench::build()",
        "SkirmishBench::build_with(&dotaoss_world::KITS)",
        "bench dummy: SkirmishBench::build_with()",
    )
    bench_updated = replace_all_required(
        bench_updated,
        "SkirmishBench::build,",
        "|| SkirmishBench::build_with(&dotaoss_world::KITS),",
        "bench dummy: SkirmishBench::build closure",
    )
    bench_updated = replace_all_required(
        bench_updated,
        "PlanBench::new()",
        "PlanBench::new_with(&dotaoss_world::KITS)",
        "bench dummy: PlanBench::new_with",
    )
    bench_updated = replace_all_required(
        bench_updated,
        "TargetingBench::new()",
        "TargetingBench::new_with(&dotaoss_world::KITS)",
        "bench dummy: TargetingBench::new_with",
    )
    (facade_dir / "benches/dummy/main.rs").write_text(bench_updated, encoding="utf-8")

    # Update root `Cargo.toml` with `crates/dotaoss_sim` and nested `crates/kits/*`
    root_toml_path = repo_root / "Cargo.toml"
    root_toml = root_toml_path.read_text(encoding="utf-8")
    root_toml = replace_once(
        root_toml,
        '    "crates/dotaoss_wire",\n    "crates/dotaoss_world",\n]\n# dotaoss_dem_convert',
        '    "crates/dotaoss_wire",\n    "crates/dotaoss_sim",\n    "crates/kits/*",\n    "crates/dotaoss_world",\n]\n# dotaoss_dem_convert',
        "root Cargo.toml: members",
    )
    default_kit_lines = "".join(f'    "crates/kits/dotaoss_{k}",\n' for k in kit_names)
    root_toml = replace_once(
        root_toml,
        '    "crates/dotaoss_wire",\n    "crates/dotaoss_world",\n]\n\n[workspace.package]',
        f'    "crates/dotaoss_wire",\n    "crates/dotaoss_sim",\n{default_kit_lines}    "crates/dotaoss_world",\n]\n\n[workspace.package]',
        "root Cargo.toml: default-members",
    )
    kit_ws_deps = (
        'dotaoss_sim = { path = "crates/dotaoss_sim", version = "=0.1.0", default-features = false }\n'
        + "".join(
            f'dotaoss_{k} = {{ path = "crates/kits/dotaoss_{k}", version = "=0.1.0", default-features = false }}\n'
            for k in kit_names
        )
    )
    root_toml = replace_once(
        root_toml,
        'dotaoss_world = { path = "crates/dotaoss_world"',
        kit_ws_deps + 'dotaoss_world = { path = "crates/dotaoss_world"',
        "root Cargo.toml: workspace.dependencies",
    )
    root_toml_path.write_text(root_toml, encoding="utf-8")

    # Wire `dotaoss_testkit` and `dotaoss_scenarios`
    wire_testkit_and_scenarios(crates_dir, kit_names, hero_to_kit)

    if run_fmt:
        _format_generated_files(generated_rs_files)

    # Fail-closed invariant: ZERO `#[test]` functions lost anywhere during the split!
    after_tests = collect_rust_test_names(
        [sim_dir / "src", sim_dir / "tests", facade_dir / "src", facade_dir / "tests", kits_dir]
    )
    assert_test_names_preserved(before_tests, after_tests, "recut")

    summary = {
        "kits": len(kit_names),
        "heroes": len(heroes),
        "methods_moved": len(home),
        "methods_kept_below": len(kept_below),
        "kit_call_rows": len(rows),
        "tests_preserved": sum(after_tests.values()),
        "kit_crates": [f"crates/kits/dotaoss_{k}" for k in kit_names],
    }
    print(
        f"recut: complete — {summary['heroes']} heroes in {summary['kits']} nested crates "
        f"(crates/kits/dotaoss_kit01..{num_kits:02d}), "
        f"{summary['methods_moved']} kit methods, {summary['kit_call_rows']} KitCalls rows, "
        f"{summary['methods_kept_below']} kept in dotaoss_sim, "
        f"{summary['tests_preserved']} #[test] functions preserved"
    )
    return summary


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("repo", type=Path, help="Path to a clean dotaoss checkout to split")
    parser.add_argument("--kits", type=int, default=10, help="Number of nested hero kit crates (default: 10)")
    parser.add_argument(
        "--query",
        type=int,
        default=30,
        help="Max lines of `&self` query methods kept in `dotaoss_sim` (default: 30)",
    )
    parser.add_argument(
        "--no-fmt",
        action="store_true",
        help="Skip running rustfmt on generated files",
    )
    args = parser.parse_args(argv)
    recut(args.repo.resolve(), num_kits=args.kits, query_lines=args.query, run_fmt=not args.no_fmt)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
