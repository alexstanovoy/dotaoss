#!/usr/bin/env python3
"""Enforce the domain-organized layout invariants of `crates/dotaoss_scenarios/tests/`.

Invariants checked:
1. Only the 13 approved domain folders + `_targets/` exist directly under `tests/` (zero loose files).
2. No grab-bag filenames anywhere under `tests/`.
3. Exact 1-to-1 hero slug bijection between `tests/heroes/` (`<slug>.rs` or `<slug>/mod.rs`)
   and `crates/dotaoss_core/src/heroes/<slug>/`.
4. Exact shard partition in `tests/_targets/heroes_kXX.rs` (each shard matching the exact
   hero set of `crates/kits/dotaoss_kitXX`) and zero orphan `.rs` files across all domain
   folders and hero subdirs.
5. No empty test modules and no `expect_dota_bug`-only quarantine files.
"""

from __future__ import annotations

from pathlib import Path
import re
import sys

TOOLS = Path(__file__).resolve().parent
if str(TOOLS) not in sys.path:
    sys.path.insert(0, str(TOOLS))

import red_ledger  # noqa: E402
import test_groups  # noqa: E402

ROOT = TOOLS.parent
APPROVED_DOMAINS = frozenset({
    "heroes",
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
})
ALLOWED_TOP_LEVEL = APPROVED_DOMAINS | {"_targets"}
BANNED_NAME = re.compile(
    r"(?i)(known_red|new_red|_bugs\b|^bugs_|lead_refut|ruleparity|parity_wave|wave_|_part\d+|\bmisc\b|\bscratch\b|\btemp\b|\btodo\b|\bdump\b)"
)
SHARD_FILE = re.compile(r"^heroes_k(\d{2})\.rs$")
KIT_DIR_RE = re.compile(r"^dotaoss_kit(\d{2})$")
KIT_STEM_TO_HERO = red_ledger.HERO_COMPANION_FILES
EXPECT_DOTA_BUG = re.compile(r"\bexpect_dota_bug\s*\(")


def scan_kit_heroes(root: Path, core_hero_set: set[str]) -> dict[str, set[str]]:
    """Scans `crates/kits/dotaoss_kitXX/src/*.rs` and returns `{kit_num: {hero_slugs}}`."""
    kits_root = (root / "crates/kits").resolve()
    kit_heroes: dict[str, set[str]] = {}
    if kits_root.is_dir():
        for kit_dir in sorted(kits_root.iterdir(), key=lambda p: p.name):
            if not kit_dir.is_dir():
                continue
            km = KIT_DIR_RE.match(kit_dir.name)
            if not km:
                continue
            kit_num = km.group(1)
            src_dir = kit_dir / "src"
            heroes_in_kit = {
                KIT_STEM_TO_HERO.get(p.stem, p.stem)
                for p in src_dir.glob("*.rs")
                if KIT_STEM_TO_HERO.get(p.stem, p.stem) in core_hero_set
            } if src_dir.is_dir() else set()
            kit_heroes[kit_num] = heroes_in_kit
    return kit_heroes


def parse_file(path: Path, cache: dict[Path, tuple[str, list[str], test_groups.SourceItems]] | None = None) -> test_groups.SourceItems:
    resolved = path.resolve()
    if cache is not None and resolved in cache:
        return cache[resolved][2]
    text = path.read_text(encoding="utf-8")
    tokens = test_groups.tokens_of(text)
    items = test_groups.items_of(tokens)
    if cache is not None:
        cache[resolved] = (text, tokens, items)
    return items


def collect_reachable(
    root_file: Path,
    base: Path,
    problems: list[str],
    cache: dict[Path, tuple[str, list[str], test_groups.SourceItems]] | None = None,
) -> set[Path]:
    """Walk `mod <name>;` declarations starting from `root_file` and return all reachable `.rs` files."""
    reachable: set[Path] = {root_file}
    todo: list[tuple[Path, bool]] = [(root_file, True)]
    while todo:
        current, as_mod_rs = todo.pop()
        items = parse_file(current, cache)
        directory = current.parent
        mod_base = directory if as_mod_rs else directory / current.stem
        for inline, name, path_attr, _cfgs in items.modules:
            search_dir = mod_base.joinpath(*inline)
            if path_attr is not None:
                anchor = search_dir if inline else directory
                target = (anchor / path_attr).resolve()
                if not target.is_file():
                    problems.append(f"{current.relative_to(base)}: mod {name} points to missing #[path = {path_attr!r}]")
                    continue
                child, child_as_mod_rs = target, True
            else:
                flat = search_dir / f"{name}.rs"
                nested = search_dir / name / "mod.rs"
                if flat.is_file() and nested.is_file():
                    problems.append(f"{current.relative_to(base)}: ambiguous module `{name}` (both {flat.name} and {name}/mod.rs exist)")
                    continue
                if flat.is_file():
                    child, child_as_mod_rs = flat, False
                elif nested.is_file():
                    child, child_as_mod_rs = nested, True
                else:
                    problems.append(f"{current.relative_to(base)}: mod {name}; has no matching .rs or mod.rs file")
                    continue
            if child not in reachable:
                reachable.add(child)
                todo.append((child, child_as_mod_rs))
    return reachable


def count_tests_and_dota_bug_tests(
    path: Path,
    cache: dict[Path, tuple[str, list[str], test_groups.SourceItems]] | None = None,
    count_cache: dict[Path, tuple[int, int]] | None = None,
) -> tuple[int, int]:
    """Return `(total_tests, tests_calling_expect_dota_bug)` for `path`."""
    resolved = path.resolve()
    if count_cache is not None and resolved in count_cache:
        return count_cache[resolved]
    if cache is not None and resolved in cache:
        text, tokens, items = cache[resolved]
    else:
        text = path.read_text(encoding="utf-8")
        tokens = test_groups.tokens_of(text)
        items = test_groups.items_of(tokens)
        if cache is not None:
            cache[resolved] = (text, tokens, items)
    total = len(items.tests)
    if total == 0 or "expect_dota_bug" not in text:
        result = (total, 0)
        if count_cache is not None:
            count_cache[resolved] = result
        return result
    # Split source per #[test] occurrence in non-comment code by walking tokens for `fn <name>` bodies.
    bug_tests = 0
    i = 0
    n = len(tokens)
    attrs: list[list[str]] = []
    scopes: list[str | None] = []
    while i < n:
        tok = tokens[i]
        ahead = tokens[i + 1 : i + 3]
        in_mod = None not in scopes
        if tok == "#" and ahead[:1] == ["["]:
            end = test_groups.closing(tokens, i + 1)
            attrs.append(tokens[i + 2 : end])
            i = end + 1
            continue
        if tok == "fn" and in_mod and ["test"] in attrs:
            # Find opening brace of fn body
            j = i + 1
            while j < n and tokens[j] != "{":
                j += 1
            if j < n:
                end = test_groups.closing(tokens, j)
                body_tokens = tokens[j : end + 1]
                if "expect_dota_bug" in body_tokens:
                    bug_tests += 1
                i = end + 1
                attrs = []
                continue
        if tok == "mod" and in_mod and len(ahead) == 2 and ahead[1] == "{":
            scopes.append(ahead[0])
            attrs = []
            i += 3
            continue
        if tok == "{":
            scopes.append(None)
        elif tok == "}" and scopes:
            scopes.pop()
        if tok in ("{", "}", ";"):
            attrs = []
        i += 1
    result = (total, bug_tests)
    if count_cache is not None:
        count_cache[resolved] = result
    return result


def check(root: Path = ROOT) -> list[str]:
    problems: list[str] = []
    tests_dir = (root / "crates/dotaoss_scenarios/tests").resolve()
    core_heroes_dir = (root / "crates/dotaoss_core/src/heroes").resolve()

    if not tests_dir.is_dir():
        return [f"missing scenarios tests directory: {tests_dir}"]
    if not core_heroes_dir.is_dir():
        return [f"missing core heroes directory: {core_heroes_dir}"]

    # 1. Top-level directory allowlist (zero loose files, zero unapproved dirs).
    top_entries = sorted(tests_dir.iterdir(), key=lambda p: p.name)
    present_dirs: set[str] = set()
    for entry in top_entries:
        if entry.is_file():
            problems.append(f"tests/{entry.name}: loose file at tests root is forbidden (place inside one of the 13 domain folders)")
        elif entry.is_dir():
            present_dirs.add(entry.name)
            if entry.name not in ALLOWED_TOP_LEVEL:
                problems.append(f"tests/{entry.name}/: unapproved top-level directory (allowed: {sorted(ALLOWED_TOP_LEVEL)})")
    for missing in sorted(ALLOWED_TOP_LEVEL - present_dirs):
        problems.append(f"tests/{missing}/: required top-level directory is missing")

    # 2. Permanent grab-bag filename ban across all files and directories under tests/.
    for path in sorted(tests_dir.rglob("*")):
        rel = path.relative_to(tests_dir).as_posix()
        stem = path.stem if path.is_file() else path.name
        if BANNED_NAME.search(stem):
            problems.append(f"tests/{rel}: grab-bag name {path.name!r} is banned (put tests directly in their domain module)")

    # 3. Exact canonical hero slug bijection against crates/dotaoss_core/src/heroes/.
    core_heroes = sorted(p.name for p in core_heroes_dir.iterdir() if p.is_dir())
    core_hero_set = set(core_heroes)
    hero_entries: dict[str, Path] = {}  # slug -> entry file (<slug>.rs or <slug>/mod.rs)
    heroes_dir = tests_dir / "heroes"
    if heroes_dir.is_dir():
        for entry in sorted(heroes_dir.iterdir(), key=lambda p: p.name):
            if entry.is_file():
                if entry.suffix != ".rs":
                    problems.append(f"tests/heroes/{entry.name}: non-Rust file in heroes/")
                    continue
                slug = entry.stem
                if slug in hero_entries:
                    problems.append(f"tests/heroes/{slug}: duplicate hero entry (both .rs and directory)")
                    continue
                hero_entries[slug] = entry
            elif entry.is_dir():
                slug = entry.name
                mod_rs = entry / "mod.rs"
                if not mod_rs.is_file():
                    problems.append(f"tests/heroes/{slug}/: hero directory missing mod.rs")
                    continue
                if slug in hero_entries:
                    problems.append(f"tests/heroes/{slug}: duplicate hero entry (both .rs and directory)")
                    continue
                hero_entries[slug] = mod_rs
        for missing in sorted(core_hero_set - set(hero_entries)):
            problems.append(f"tests/heroes/{missing}: missing scenario suite for core hero `{missing}`")
        for extra in sorted(set(hero_entries) - core_hero_set):
            problems.append(f"tests/heroes/{extra}: stray hero suite does not match any crates/dotaoss_core/src/heroes/<slug>/")

    # 4. Exact kit-shard partition invariant in _targets/heroes_kXX.rs + zero orphan .rs files.
    kit_heroes = scan_kit_heroes(root, core_hero_set)

    targets_dir = tests_dir / "_targets"
    declared_heroes: dict[str, list[str]] = {}
    seen_kit_shards: set[str] = set()
    if targets_dir.is_dir():
        for entry in sorted(targets_dir.iterdir(), key=lambda p: p.name):
            if not entry.is_file():
                problems.append(f"tests/_targets/{entry.name}: unexpected directory in _targets/")
                continue
            m = SHARD_FILE.match(entry.name)
            if not m:
                problems.append(f"tests/_targets/{entry.name}: shard filename must match heroes_kXX.rs")
                continue
            kit_num = m.group(1)
            seen_kit_shards.add(kit_num)
            expected_kit_heroes = kit_heroes.get(kit_num)
            if expected_kit_heroes is None:
                problems.append(
                    f"tests/_targets/{entry.name}: no matching crates/kits/dotaoss_kit{kit_num}/ crate"
                )
            items = parse_file(entry)
            if items.tests:
                problems.append(f"tests/_targets/{entry.name}: shard entrypoint must not define #[test] functions directly")
            shard_declared: set[str] = set()
            for inline, name, path_attr, _cfgs in items.modules:
                if inline:
                    problems.append(f"tests/_targets/{entry.name}: inline module around `mod {name}` is forbidden")
                    continue
                expected_entry = hero_entries.get(name)
                if expected_entry is None:
                    problems.append(f"tests/_targets/{entry.name}: `mod {name}` does not match any hero in tests/heroes/")
                    continue
                expected_rel = f"../heroes/{name}/mod.rs" if expected_entry.name == "mod.rs" else f"../heroes/{name}.rs"
                if path_attr != expected_rel:
                    problems.append(
                        f"tests/_targets/{entry.name}: `mod {name}` must use #[path = {expected_rel!r}], got {path_attr!r}"
                    )
                if expected_kit_heroes is not None and name not in expected_kit_heroes:
                    problems.append(
                        f"tests/_targets/{entry.name}: hero `{name}` does not belong in kit{kit_num} (crates/kits/dotaoss_kit{kit_num})"
                    )
                shard_declared.add(name)
                declared_heroes.setdefault(name, []).append(entry.name)
            if expected_kit_heroes is not None:
                for missing_in_shard in sorted(expected_kit_heroes - shard_declared):
                    problems.append(
                        f"tests/_targets/{entry.name}: missing hero `{missing_in_shard}` from crates/kits/dotaoss_kit{kit_num}"
                    )

        for missing_kit in sorted(set(kit_heroes) - seen_kit_shards):
            problems.append(
                f"tests/_targets/heroes_k{missing_kit}.rs: missing scenario shard for crates/kits/dotaoss_kit{missing_kit}"
            )

        for slug in sorted(hero_entries):
            owners = declared_heroes.get(slug, [])
            if len(owners) == 0:
                problems.append(f"tests/heroes/{slug}: hero is not wired into any tests/_targets/heroes_k*.rs shard")
            elif len(owners) > 1:
                problems.append(f"tests/heroes/{slug}: hero is wired into multiple shards: {owners}")

    parse_cache: dict[Path, tuple[str, list[str], test_groups.SourceItems]] = {}
    count_cache: dict[Path, tuple[int, int]] = {}
    # Check zero orphan .rs files inside multi-file hero directories
    for slug, entry_file in sorted(hero_entries.items()):
        if entry_file.name == "mod.rs":
            hero_dir = entry_file.parent
            reachable = collect_reachable(entry_file, tests_dir, problems, parse_cache)
            all_rs = {p.resolve() for p in hero_dir.rglob("*.rs")}
            for orphan in sorted(all_rs - reachable):
                problems.append(f"tests/{orphan.relative_to(tests_dir).as_posix()}: orphan file not declared by heroes/{slug}/mod.rs")

    # Check every non-hero domain has main.rs and zero orphan .rs files
    for domain in sorted(APPROVED_DOMAINS - {"heroes"}):
        dom_dir = tests_dir / domain
        if not dom_dir.is_dir():
            continue
        main_rs = dom_dir / "main.rs"
        if not main_rs.is_file():
            problems.append(f"tests/{domain}/: missing main.rs")
            continue
        reachable = collect_reachable(main_rs.resolve(), tests_dir, problems, parse_cache)
        all_rs = {p.resolve() for p in dom_dir.rglob("*.rs")}
        for orphan in sorted(all_rs - reachable):
            problems.append(f"tests/{orphan.relative_to(tests_dir).as_posix()}: orphan file not declared by {domain}/main.rs")

    # 5. No empty test modules and no `expect_dota_bug`-only quarantine files.
    all_test_files = sorted(tests_dir.rglob("*.rs"))
    by_dir: dict[Path, list[Path]] = {}
    for p in all_test_files:
        for parent in p.parents:
            by_dir.setdefault(parent, []).append(p)
            if parent == tests_dir:
                break
    for path in all_test_files:
        rel = path.relative_to(tests_dir)
        if rel.parts[0] == "_targets" or path.name == "main.rs":
            continue
        total, bug_tests = count_tests_and_dota_bug_tests(path, parse_cache, count_cache)
        if path.name == "mod.rs":
            # A directory module must have tests in mod.rs or in at least one child .rs file.
            child_total = total + sum(
                count_tests_and_dota_bug_tests(child, parse_cache, count_cache)[0]
                for child in by_dir.get(path.parent, ())
                if child != path
            )
            if child_total == 0:
                problems.append(f"tests/{rel.as_posix()}: empty hero/module directory (0 #[test] functions)")
        else:
            if total == 0:
                problems.append(f"tests/{rel.as_posix()}: empty test module (0 #[test] functions)")
        if total >= 2 and bug_tests == total:
            problems.append(
                f"tests/{rel.as_posix()}: quarantine file holding only expect_dota_bug tests ({bug_tests}/{total}); "
                "place Valve bug contracts alongside normal tests in their domain module"
            )

    return problems


if __name__ == "__main__":
    issues = check()
    if issues:
        sys.exit("scenarios-layout:\n" + "\n".join(issues))
    print("scenarios-layout: ok")
