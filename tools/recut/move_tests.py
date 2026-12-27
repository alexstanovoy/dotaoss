#!/usr/bin/env python3
"""Move `crates/dotaoss_sim/src/game/tests` into the `crates/dotaoss_world` facade,
exposing `dotaoss_sim`'s test-only helpers behind `feature = "testing"` and re-exporting
all kit traits from `crates/kits/dotaoss_kit01..10` for whole-world unit tests.
"""

from __future__ import annotations

import argparse
from pathlib import Path
import re
import shutil
import sys

SCRIPT_DIR = Path(__file__).resolve().parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

from recut import (
    _insert_use_line,
    assert_test_names_preserved,
    close_delim,
    collect_rust_test_names,
    replace_once,
    strip_comments_and_strings,
    sub_once,
)

# Inline `#[cfg(test)] mod <name>` modules that provide test-helper trait impls (like `Specimen`)
# rather than `#[test]` functions, so they must be compiled under `feature = "testing"`.
TESTING_HELPER_MODS: frozenset[str] = frozenset({"specimens"})


def _is_test_only_module(text: str, match_end: int, item_line: str) -> bool:
    """Return True if `#[cfg(test)]` gates a test/proof module that must NOT open under `testing`."""
    mod_m = re.match(r"\s*(?:pub(?:\([a-z ]+\))? )?mod\s+(\w+)\b", item_line)
    if mod_m is None:
        return False
    mod_name = mod_m.group(1)
    if mod_name in TESTING_HELPER_MODS:
        return False
    if mod_name.endswith("tests") or mod_name in ("proofs", "fingerprint"):
        return True
    brace_pos = text.find("{", match_end - len(item_line), match_end + 1)
    if brace_pos != -1:
        end = close_delim(text, brace_pos, "{", "}")
        body = text[brace_pos:end]
        if "#[test]" in body or "#[kani::proof]" in body:
            return True
    return False


def _collect_kit_traits_and_methods(
    kits_dir: Path,
    sim_dir: Path,
    num_kits: int,
) -> tuple[list[tuple[str, str, str]], dict[str, set[str]]]:
    """Return `(sorted_traits, trait_to_non_kitcall_methods)` across all nested kit crates."""
    # Gather methods already exposed as inherent forwarders on `World` via `kit_calls/`.
    kit_call_methods: set[str] = set()
    kc_dir = sim_dir / "src/game/systems/kit_calls"
    for p in kc_dir.glob("*.rs"):
        if p.name == "mod.rs":
            continue
        kit_call_methods.update(re.findall(r"\bpub fn (\w+)\s*\(", p.read_text(encoding="utf-8")))

    traits: list[tuple[str, str, str]] = []
    trait_methods: dict[str, set[str]] = {}
    fn_re = re.compile(r"\b(?:pub(?:\([^)]*\))?\s+)?(?:const\s+)?fn\s+(\w+)\s*\(")
    for i in range(1, num_kits + 1):
        pkg = f"dotaoss_kit{i:02d}"
        for path in sorted((kits_dir / pkg / "src").glob("*.rs")):
            if path.name == "lib.rs":
                continue
            src = path.read_text(encoding="utf-8")
            for m in re.finditer(r"#\[(?:dotaoss_derive::)?kit\((\w+)\)\]\s*impl World \{", src):
                tr = m.group(1)
                traits.append((pkg, path.stem, tr))
                brace = m.end() - 1
                end = close_delim(src, brace, "{", "}")
                body = strip_comments_and_strings(src[brace + 1 : end - 1])
                methods = {fn for fn in fn_re.findall(body) if fn not in kit_call_methods}
                if methods:
                    trait_methods.setdefault(tr, set()).update(methods)
    return sorted(set(traits)), trait_methods


def _inject_kit_trait_imports(text: str, trait_methods: dict[str, set[str]]) -> str:
    """Import ONLY the `crate::kits::<Trait> as _` traits whose non-KitCalls methods are called."""
    if not trait_methods:
        return text

    method_call_re = re.compile(r"\.\s*([A-Za-z_][A-Za-z0-9_]*)\s*(?:::<[^>]*>)?\s*\(")

    def needed_for(code: str) -> list[str]:
        clean = strip_comments_and_strings(code)
        called = set(method_call_re.findall(clean))
        return sorted(tr for tr, fns in trait_methods.items() if fns & called)

    # First inject into nested inline `mod <name> { ... }` blocks that do not inherit via `use super::*;`.
    out: list[str] = []
    pos = 0
    nested_spans: list[tuple[int, int]] = []
    for m in re.finditer(r"^( *)(?:pub(?:\([^)]*\))? )?mod \w+ \{\n", text, re.M):
        if m.start() < pos:
            continue
        brace = m.end() - 2
        end = close_delim(text, brace, "{", "}")
        nested_spans.append((m.start(), end))
        body = text[m.end() : end - 1]
        indent = m.group(1) + "    "
        nested_needed = needed_for(body)
        injects: list[str] = []
        if nested_needed and "use super::*;" not in body:
            for tr in nested_needed:
                line = f"{indent}use crate::kits::{tr} as _;\n"
                if f"crate::kits::{tr}" not in body:
                    injects.append(line)
        out.append(text[pos : m.end()])
        out.extend(injects)
        pos = m.end()
    out.append(text[pos:])
    updated = "".join(out)

    # Check top-level code (plus inline mods that do `use super::*;`) for top-level imports.
    top_parts: list[str] = []
    tpos = 0
    for s, e in nested_spans:
        top_parts.append(text[tpos:s])
        if "use super::*;" in text[s:e]:
            top_parts.append(text[s:e])
        tpos = e
    top_parts.append(text[tpos:])
    top_needed = needed_for("".join(top_parts))
    for tr in top_needed:
        updated = _insert_use_line(updated, f"use crate::kits::{tr} as _;")
    return updated


def move_tests(repo_root: Path, num_kits: int = 10) -> None:
    sim_dir = repo_root / "crates/dotaoss_sim"
    facade_dir = repo_root / "crates/dotaoss_world"
    kits_dir = repo_root / "crates/kits"

    before_tests = collect_rust_test_names(
        [sim_dir / "src", sim_dir / "tests", facade_dir / "src", facade_dir / "tests", kits_dir]
    )

    # 1. Move src/game/tests from dotaoss_sim -> dotaoss_world
    src_tests = sim_dir / "src/game/tests"
    dst_tests = facade_dir / "src/game/tests"
    if not src_tests.is_dir():
        raise SystemExit(f"move_tests: expected {src_tests} to exist")
    dst_tests.parent.mkdir(parents=True, exist_ok=True)
    shutil.move(str(src_tests), str(dst_tests))

    game_mod = sim_dir / "src/game/mod.rs"
    gm_text = game_mod.read_text(encoding="utf-8")
    gm_text = sub_once(
        r"#\[cfg\(test\)\]\n(?:pub(?:\([a-z]+\))? )?mod tests;\n",
        "",
        gm_text,
        "sim game/mod.rs: remove mod tests",
    )
    game_mod.write_text(gm_text, encoding="utf-8")

    # 2. Gate non-test-module `#[cfg(test)]` helpers in `dotaoss_sim` behind `feature = "testing"`
    opened = 0
    for path in sorted((sim_dir / "src").rglob("*.rs")):
        if "/tests" in path.as_posix() or path.name == "tests.rs":
            continue
        text = path.read_text(encoding="utf-8")

        def replace_cfg(match: re.Match[str], src: str = text) -> str:
            nonlocal opened
            if _is_test_only_module(src, match.end(), match.group(2)):
                return match.group(0)
            opened += 1
            return match.group(1) + '#[cfg(any(test, feature = "testing"))]\n' + match.group(2)

        updated = re.sub(
            r"([ \t]*)#\[cfg\(test\)\]\n((?:[ \t]*#\[[^\n]*\]\n)*[^\n]*)",
            replace_cfg,
            text,
        )
        # Keep `local.rs`'s private `#[cfg(any(test, feature = "unstable"))]` helpers gated as-is
        # so `dotaoss_sim --lib --features testing` compiles with zero dead_code / unused_imports.
        if path.name != "local.rs":
            updated = re.sub(
                r'#\[cfg\(any\(test,(?!\s*feature\s*=\s*"testing")',
                '#[cfg(any(test, feature = "testing",',
                updated,
            )
        updated = re.sub(
            r"cfg_attr\(\s*test,",
            'cfg_attr(any(test, feature = "testing"),',
            updated,
        )
        if updated != text:
            path.write_text(updated, encoding="utf-8")

    # 2b. Exclude test-only struct fields opened behind `testing` from `StateHash` so
    # `dotaoss_sim/testing` preserves bit-identical production world hashes.
    brood_path = sim_dir / "src/game/systems/broodmother.rs"
    brood_txt = brood_path.read_text(encoding="utf-8")
    brood_txt = replace_once(
        brood_txt,
        '    #[idle_state(skip = "only tests name it")]\n    #[cfg(any(test, feature = "testing"))]\n    pub charges: Vec<u8>,',
        '    #[idle_state(skip = "only tests name it")]\n    #[state_hash(skip = "test-only field excluded from production StateHash")]\n    #[cfg(any(test, feature = "testing"))]\n    pub charges: Vec<u8>,',
        "broodmother: state_hash(skip) on test-only charges",
    )
    brood_path.write_text(brood_txt, encoding="utf-8")

    mirana_path = sim_dir / "src/game/systems/mirana.rs"
    mirana_txt = mirana_path.read_text(encoding="utf-8")
    mirana_txt = replace_once(
        mirana_txt,
        '    #[cfg(any(test, feature = "testing"))]\n    pub charges: u8,',
        '    #[state_hash(skip = "test-only field excluded from production StateHash")]\n    #[cfg(any(test, feature = "testing"))]\n    pub charges: u8,',
        "mirana: state_hash(skip) on test-only charges",
    )
    mirana_path.write_text(mirana_txt, encoding="utf-8")

    sim_toml = (sim_dir / "Cargo.toml").read_text(encoding="utf-8")
    if "testing = []" not in sim_toml:
        sim_toml = replace_once(
            sim_toml,
            "[features]\n",
            "[features]\ntesting = []\n",
            "sim Cargo.toml: add testing feature",
        )
        (sim_dir / "Cargo.toml").write_text(sim_toml, encoding="utf-8")

    # 3. Expose `Specimen` derive under `feature = "testing"`
    spec_path = repo_root / "crates/dotaoss_derive/src/specimen.rs"
    spec_text = spec_path.read_text(encoding="utf-8")
    if 'feature = "testing"' not in spec_text:
        spec_text = replace_once(
            spec_text,
            "#[cfg(test)]\n        const _: () = {",
            '#[cfg(any(test, feature = "testing"))]\n        const _: () = {',
            "derive specimen.rs: testing cfg",
        )
        spec_path.write_text(spec_text, encoding="utf-8")

    # 4. Collect all kit traits from `crates/kits/dotaoss_kit01..10` and wire facade `src/lib.rs`
    traits, trait_methods = _collect_kit_traits_and_methods(kits_dir, sim_dir, num_kits)
    if not traits:
        raise SystemExit("move_tests: found 0 #[kit(...)] traits under crates/kits")

    facade_lib_path = facade_dir / "src/lib.rs"
    facade_lib = facade_lib_path.read_text(encoding="utf-8")
    if "pub mod game {" not in facade_lib:
        facade_lib = replace_once(
            facade_lib,
            "pub use dotaoss_sim::*;\n\n/// Complete hero kit function table",
            "pub use dotaoss_sim::*;\npub mod game {\n    pub use dotaoss_sim::game::*;\n    #[cfg(test)]\n    mod tests;\n}\n\n/// Complete hero kit function table",
            "facade lib.rs: add pub mod game",
        )
    if "pub mod kits {" not in facade_lib:
        kit_exports = "".join(f"    pub use {pkg}::{mod}::{tr};\n" for pkg, mod, tr in traits)
        facade_lib += f"\n/// All hero kit extension traits, re-exported for whole-world tests.\npub mod kits {{\n{kit_exports}}}\n"
    facade_lib_path.write_text(facade_lib, encoding="utf-8")

    facade_toml_path = facade_dir / "Cargo.toml"
    facade_toml = facade_toml_path.read_text(encoding="utf-8")
    if 'features = ["testing"' not in facade_toml:
        facade_toml = replace_once(
            facade_toml,
            "[dev-dependencies]\n",
            '[dev-dependencies]\ndotaoss_sim = { workspace = true, features = ["testing", "bench", "unstable"] }\n',
            "facade Cargo.toml: dotaoss_sim testing dev-dep",
        )
        facade_toml_path.write_text(facade_toml, encoding="utf-8")

    # 5. Update relative `include_str!` path in moved `admission.rs` and annotate `support::stats`
    adm = dst_tests / "admission.rs"
    if not adm.is_file():
        raise SystemExit(f"move_tests: expected {adm} to exist")
    t = adm.read_text(encoding="utf-8")
    t = replace_once(
        t,
        'include_str!("../book_order.rs")',
        'include_str!("../../../../dotaoss_sim/src/game/book_order.rs")',
        "moved admission.rs: book_order.rs path",
    )
    adm.write_text(t, encoding="utf-8")

    sup = dst_tests / "support.rs"
    if not sup.is_file():
        raise SystemExit(f"move_tests: expected {sup} to exist")
    sup_txt = sup.read_text(encoding="utf-8")
    sup_txt = replace_once(
        sup_txt,
        "\npub fn stats() -> Stats {",
        '\n#[allow(dead_code, reason = "shared test fixture helper also used by sim tests")]\npub fn stats() -> Stats {',
        "moved support.rs: allow dead_code on stats()",
    )
    sup.write_text(sup_txt, encoding="utf-8")

    # 6. Pass `&crate::KITS` in moved tests and import any needed non-KitCalls kit traits.
    ctor_rewrites = (
        ("World::new()", "World::new(&crate::KITS)"),
        ("World::on_map(", "World::on_map(&crate::KITS, "),
        ("World::on_map_with_rules(", "World::on_map_with_rules(&crate::KITS, "),
        ("World::on_terrain(", "World::on_terrain(&crate::KITS, "),
        ("World::on_terrain_with_rules(", "World::on_terrain_with_rules(&crate::KITS, "),
        ("World::try_for_match(", "World::try_for_match(&crate::KITS, "),
        ("World::for_match(", "World::for_match(&crate::KITS, "),
        ("World::new_ability_draft(", "World::new_ability_draft(&crate::KITS, "),
        ("Match::new(", "Match::new_with(&crate::KITS, "),
        ("Match::new_waiting(", "Match::new_waiting_with(&crate::KITS, "),
        ("Match::from_config(", "Match::from_config_with(&crate::KITS, "),
        ("Match::from_ability_draft(", "Match::from_ability_draft_with(&crate::KITS, "),
        ("Match::from_ability_draft_kits(", "Match::from_ability_draft_kits_with(&crate::KITS, "),
        ("LocalMatch::new(", "LocalMatch::new_with(&crate::KITS, "),
        ("LocalMatch::new_recorded(", "LocalMatch::new_recorded_with(&crate::KITS, "),
        ("LocalMatch::new_ability_draft(", "LocalMatch::new_ability_draft_with(&crate::KITS, "),
        ("LocalMatch::new_ability_draft_recorded(", "LocalMatch::new_ability_draft_recorded_with(&crate::KITS, "),
        ("LocalMatch::new_shared(", "LocalMatch::new_shared_with(&crate::KITS, "),
        ("LocalLobby::new(", "LocalLobby::new_with(&crate::KITS, "),
        ("LocalLobby::with_cm_config(", "LocalLobby::with_cm_config_with(&crate::KITS, "),
    )
    for path in sorted(dst_tests.rglob("*.rs")):
        t = path.read_text(encoding="utf-8")
        u = t
        for old, new in ctor_rewrites:
            u = u.replace(old, new)
        u = _inject_kit_trait_imports(u, trait_methods)
        if u != t:
            path.write_text(u, encoding="utf-8")

    after_tests = collect_rust_test_names(
        [sim_dir / "src", sim_dir / "tests", facade_dir / "src", facade_dir / "tests", kits_dir]
    )
    assert_test_names_preserved(before_tests, after_tests, "move_tests")

    print(
        f"move_tests: moved src/game/tests to dotaoss_world facade; "
        f"opened {opened} test-only items behind `testing`; re-exported {len(traits)} kit traits; "
        f"preserved {sum(after_tests.values())} #[test] functions"
    )


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("repo", type=Path, help="Path to split dotaoss checkout")
    parser.add_argument("--kits", type=int, default=10, help="Number of hero kit crates (default: 10)")
    args = parser.parse_args(argv)
    move_tests(args.repo.resolve(), num_kits=args.kits)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
