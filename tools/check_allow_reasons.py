#!/usr/bin/env python3
"""Enforce workspace lint hygiene ratchets across `crates/`:

1. Forbid new `#[allow(...)]` / `#![allow(...)]` / `#[expect(...)]` / `#![expect(...)]`
   (including arbitrarily nested `cfg_attr(..., allow(...))` and multi-attribute `cfg_attr`)
   that omit a non-empty `reason = "..."`, pinning pre-existing sites under a strict
   monotonic-shrink ratchet.
2. Forbid pointer-identity comparisons (`ptr::eq`, `ptr::addr_eq`, imported `eq`/`addr_eq`,
   `ptr::from_ref`, raw `*const`/`*mut` `==`/`!=`, including via `let` bindings) against
   `const` item addresses (a `const` has no guaranteed single address across compilation
   units / crates; compare values or templates instead).
3. Track every `clippy::iter_over_hash_type` suppression under a strict shrink-only
   ratchet limited to existing pre-migration sites.
4. Enforce that `rand_chacha` is pinned once in `[workspace.dependencies]` with an exact
   version and `default-features = false`, and inherited via `workspace = true` everywhere.
"""

from __future__ import annotations

from dataclasses import dataclass, field
from pathlib import Path
import re
import sys
import tomllib

TOOLS = Path(__file__).resolve().parent
ROOT = TOOLS.parent

# Pre-existing `#[allow(...)]` / `#![allow(...)]` sites without `reason = "..."` under a
# strict monotonic-shrink ratchet (NEVER add new entries or increase any cap).
LEGACY_ALLOW_WITHOUT_REASON_CAPS: dict[str, int] = {
    "crates/dotaoss_bot_sdk/src/test_support.rs": 1,
    "crates/dotaoss_core/hero_codegen.rs": 1,
    "crates/dotaoss_core/src/ability.rs": 1,
    "crates/dotaoss_core/src/ability_neutral.rs": 1,
    "crates/dotaoss_core/src/modifier.rs": 4,
    "crates/dotaoss_core/src/neutral_crafting.rs": 1,
    "crates/dotaoss_core/tests/admission_alloc.rs": 1,
    "crates/dotaoss_dem_convert/src/convert.rs": 2,
    "crates/dotaoss_dem_convert/src/convert/combat_state.rs": 1,
    "crates/dotaoss_dem_convert/src/convert/projection.rs": 1,
    "crates/dotaoss_dem_convert/src/convert/tick_passes.rs": 2,
    "crates/dotaoss_dem_convert/src/derived_stats/tests.rs": 1,
    "crates/dotaoss_dem_convert/src/events.rs": 1,
    "crates/dotaoss_dem_convert/src/highlights.rs": 1,
    "crates/dotaoss_dem_convert/src/kit.rs": 7,
    "crates/dotaoss_dem_convert/src/modifiers.rs": 2,
    "crates/dotaoss_dem_convert/tests/converter_hunt/main.rs": 1,
    "crates/dotaoss_dem_convert/tests/converter_hunt/suite_27_status_kit_barriers_zones.rs": 1,
    "crates/dotaoss_dem_convert/tests/converter_hunt/support.rs": 5,
    "crates/dotaoss_lua/tests/parity_v4_s06.rs": 1,
    "crates/dotaoss_proto/src/proofs.rs": 3,
    "crates/dotaoss_radovid/tests/common/mod.rs": 1,
    "crates/dotaoss_scenarios/tests/combat/main.rs": 1,
    "crates/dotaoss_scenarios/tests/contracts/main.rs": 1,
    "crates/dotaoss_scenarios/tests/economy/main.rs": 1,
    "crates/dotaoss_scenarios/tests/heroes/magnataur/mod.rs": 1,
    "crates/dotaoss_scenarios/tests/heroes/morphling/legacy_non_vscript.rs": 1,
    "crates/dotaoss_scenarios/tests/heroes/tiny/legacy_non_vscript.rs": 1,
    "crates/dotaoss_scenarios/tests/items/attack_and_spell_procs.rs": 1,
    "crates/dotaoss_scenarios/tests/items/defense_and_disables.rs": 1,
    "crates/dotaoss_scenarios/tests/movement/main.rs": 1,
    "crates/dotaoss_scenarios/tests/neutrals/artifacts_t1_t2.rs": 1,
    "crates/dotaoss_scenarios/tests/neutrals/artifacts_t3_t4.rs": 1,
    "crates/dotaoss_server/tests/common/mod.rs": 1,
    "crates/dotaoss_server/tests/wire/mod.rs": 1,
    "crates/dotaoss_testkit/src/vscript/runner.rs": 1,
    "crates/dotaoss_world/src/game/components/death_prophet.rs": 2,
    "crates/dotaoss_world/src/game/components/earthshaker.rs": 1,
    "crates/dotaoss_world/src/game/components/gyrocopter.rs": 1,
    "crates/dotaoss_world/src/game/components/sniper.rs": 2,
    "crates/dotaoss_world/src/game/hash.rs": 2,
    "crates/dotaoss_world/src/game/project/player.rs": 1,
    "crates/dotaoss_world/src/game/systems/abaddon.rs": 1,
    "crates/dotaoss_world/src/game/systems/bex.rs": 1,
    "crates/dotaoss_world/src/game/systems/cast_helpers.rs": 1,
    "crates/dotaoss_world/src/game/systems/dark_seer.rs": 1,
    "crates/dotaoss_world/src/game/systems/dark_willow.rs": 1,
    "crates/dotaoss_world/src/game/systems/earth_spirit.rs": 2,
    "crates/dotaoss_world/src/game/systems/gear.rs": 2,
    "crates/dotaoss_world/src/game/systems/hitting.rs": 3,
    "crates/dotaoss_world/src/game/systems/item_runtime/movement.rs": 1,
    "crates/dotaoss_world/src/game/systems/item_runtime/spell_shields.rs": 1,
    "crates/dotaoss_world/src/game/systems/item_runtime/vision.rs": 1,
    "crates/dotaoss_world/src/game/systems/modifiers/mod.rs": 4,
    "crates/dotaoss_world/src/game/systems/muerta.rs": 1,
    "crates/dotaoss_world/src/game/systems/sand_king.rs": 1,
    "crates/dotaoss_world/src/game/systems/skywrath_mage.rs": 1,
    "crates/dotaoss_world/src/game/systems/spawn.rs": 3,
    "crates/dotaoss_world/src/game/systems/spectre.rs": 1,
    "crates/dotaoss_world/src/game/systems/spell_tick.rs": 1,
    "crates/dotaoss_world/src/game/systems/stats/fold.rs": 2,
    "crates/dotaoss_world/src/game/systems/stats/mod.rs": 1,
    "crates/dotaoss_world/src/game/systems/strike.rs": 1,
    "crates/dotaoss_world/src/game/systems/techies.rs": 1,
    "crates/dotaoss_world/src/game/systems/templar_assassin.rs": 1,
    "crates/dotaoss_world/src/game/systems/tiny.rs": 1,
    "crates/dotaoss_world/src/game/systems/tracking.rs": 1,
    "crates/dotaoss_world/src/game/systems/wave.rs": 1,
    "crates/dotaoss_world/src/game/tests/candidate_table.rs": 1,
    "crates/dotaoss_world/src/game/tests/client.rs": 1,
    "crates/dotaoss_world/src/game/tests/effect_stat_tables.rs": 1,
    "crates/dotaoss_world/src/game/world_tables.rs": 1,
}

# Pre-existing `clippy::iter_over_hash_type` suppressions (strict shrink-only ratchet).
LEGACY_ITER_OVER_HASH_CAPS: dict[str, int] = {
    "crates/dotaoss_dem_convert/src/convert.rs": 2,
    "crates/dotaoss_dem_convert/src/convert/aggro.rs": 1,
    "crates/dotaoss_dem_convert/src/convert/combat_state.rs": 4,
    "crates/dotaoss_dem_convert/src/convert/tick_passes.rs": 3,
    "crates/dotaoss_wire/src/server/pending.rs": 1,
}

_LEX_RE = re.compile(
    r"//[^\n]*"
    r"|/\*"
    r'|(?<![A-Za-z0-9_])(?:b|c)?r(#*)"[\s\S]*?"\1'
    r'|(?:(?<![A-Za-z0-9_])[bc])?"(?:\\[\s\S]|[^"\\])*"'
    r"|(?:(?<![A-Za-z0-9_])b)?'(?:\\(?:x[0-9a-fA-F]{2}|u\{[0-9a-fA-F_]+\}|.)|[^'\\\n])'"
)
_LITERAL_RE = re.compile(
    r'(?<![A-Za-z0-9_])(?:b|c)?r(#*)"[\s\S]*?"\1'
    r'|(?:(?<![A-Za-z0-9_])[bc])?"(?:\\[\s\S]|[^"\\])*"'
    r"|(?:(?<![A-Za-z0-9_])b)?'(?:\\(?:x[0-9a-fA-F]{2}|u\{[0-9a-fA-F_]+\}|.)|[^'\\\n])'"
)
_BLOCK_COMMENT_RE = re.compile(r"/\*|\*/")
_NON_NEWLINE_RE = re.compile(r"[^\n]+")
_ATTR_START_RE = re.compile(
    r'(?<![A-Za-z0-9_])(?:b|c)?r(#*)"[\s\S]*?"\1'
    r'|(?:(?<![A-Za-z0-9_])[bc])?"(?:\\[\s\S]|[^"\\])*"'
    r"|(?:(?<![A-Za-z0-9_])b)?'(?:\\(?:x[0-9a-fA-F]{2}|u\{[0-9a-fA-F_]+\}|.)|[^'\\\n])'"
    r"|(?P<attr>#\s*!?\s*\[)"
)
_PLAIN_STRING_RE = re.compile(
    r'^\s*(?:"((?:\\[\s\S]|[^"\\])*)"|r(#*)"([\s\S]*?)"\2)\s*$'
)
_REASON_ASSIGN_RE = re.compile(r"^\s*reason\s*=\s*(.+)$", re.S)
_CFG_ATTR_HEAD_RE = re.compile(r"^\s*cfg_attr\s*\(")
_LINT_ATTR_HEAD_RE = re.compile(r"^\s*(allow|expect)\s*\(")

CONST_DECL_RE = re.compile(r"\b(?:pub(?:\([^)]*\))?\s+)?const\s+([A-Z][A-Z0-9_]*)\s*:")
STATIC_DECL_RE = re.compile(
    r"\b(?:pub(?:\([^)]*\))?\s+)?static\s+(?:mut\s+)?([A-Z][A-Z0-9_]*)\s*:"
)
PTR_CALL_RE = re.compile(r"\b(?:(?:core|std)::)?ptr::(?:eq|addr_eq)\s*\(")
CONST_REF_RE = re.compile(
    r"&\s*(?:mut\s+)?((?:[A-Za-z_][A-Za-z0-9_]*::)*)([A-Z][A-Z0-9_]*)\b"
)
LET_BINDING_RE = re.compile(
    r"\blet\s+(?:mut\s+)?([a-z_][a-zA-Z0-9_]*)\s*(?::[^=;]+)?=\s*([^;]+);"
)
RAW_PTR_CAST_RE = re.compile(r"\bas\s*\*\s*(?:const|mut)\b")
PTR_FROM_REF_RE = re.compile(r"\b(?:(?:core|std)::)?ptr::from_ref\s*\(")
PTR_USE_RE = re.compile(r"\buse\s+(?:(?:core|std)::)?ptr::([^;]+);")
USE_CONST_IMPORT_RE = re.compile(
    r"\buse\s+((?:[A-Za-z_][A-Za-z0-9_]*::)+)(?:\{([^}]+)\}|([A-Z][A-Z0-9_]*(?:\s+as\s+[A-Z][A-Z0-9_]*)?))\s*;"
)


def _blank_preserving_newlines(segment: str) -> str:
    if "\n" not in segment:
        return " " * len(segment)
    return _NON_NEWLINE_RE.sub(lambda m: " " * len(m.group(0)), segment)


def lex_rust_preserving_lines(text: str) -> tuple[str, str]:
    """Strip comments while preserving line numbers; return `(code_no_strings, code_with_strings)`."""
    no_strings: list[str] = []
    with_strings: list[str] = []
    pos = 0
    n = len(text)
    while pos < n:
        m = _LEX_RE.search(text, pos)
        if m is None:
            tail = text[pos:]
            no_strings.append(tail)
            with_strings.append(tail)
            break
        start, end = m.span()
        if start > pos:
            chunk = text[pos:start]
            no_strings.append(chunk)
            with_strings.append(chunk)
        tok = m.group(0)
        if tok.startswith("//"):
            blank = _blank_preserving_newlines(tok)
            no_strings.append(blank)
            with_strings.append(blank)
            pos = end
        elif tok == "/*":
            cur = end
            depth = 1
            while cur < n and depth > 0:
                mark = _BLOCK_COMMENT_RE.search(text, cur)
                if mark is None:
                    cur = n
                    break
                cur = mark.end()
                depth += 1 if mark.group(0) == "/*" else -1
            blank = _blank_preserving_newlines(text[start:cur])
            no_strings.append(blank)
            with_strings.append(blank)
            pos = cur
        else:
            no_strings.append(_blank_preserving_newlines(tok))
            with_strings.append(tok)
            pos = end
    return "".join(no_strings), "".join(with_strings)


def _extract_balanced(text: str, open_pos: int) -> tuple[str, int] | None:
    pairs = {"(": ")", "[": "]", "{": "}"}
    opener = text[open_pos]
    closer = pairs.get(opener)
    if closer is None:
        return None
    depth = 1
    pos = open_pos + 1
    n = len(text)
    while pos < n and depth > 0:
        lit = _LITERAL_RE.match(text, pos)
        if lit is not None:
            pos = lit.end()
            continue
        ch = text[pos]
        if ch == opener:
            depth += 1
        elif ch == closer:
            depth -= 1
            if depth == 0:
                return text[open_pos + 1 : pos], pos + 1
        pos += 1
    return None


def _split_top_level_commas(text: str) -> list[str]:
    parts: list[str] = []
    start = 0
    depth = 0
    pos = 0
    n = len(text)
    while pos < n:
        lit = _LITERAL_RE.match(text, pos)
        if lit is not None:
            pos = lit.end()
            continue
        ch = text[pos]
        if ch in "([{":
            depth += 1
        elif ch in ")]}":
            depth = max(0, depth - 1)
        elif ch == "," and depth == 0:
            parts.append(text[start:pos])
            start = pos + 1
        pos += 1
    parts.append(text[start:])
    return parts


def _decode_string_literal(expr: str) -> str | None:
    m = _PLAIN_STRING_RE.match(expr)
    if m is None:
        return None
    if m.group(1) is not None:
        return m.group(1)
    return m.group(3)


def _has_non_empty_reason(args: list[str]) -> bool:
    for arg in args:
        m = _REASON_ASSIGN_RE.match(arg)
        if m is None:
            continue
        decoded = _decode_string_literal(m.group(1))
        if decoded is not None and decoded.strip():
            return True
    return False


def _inspect_attr_meta(
    meta: str,
    line: int,
    full_attr: str,
    missing_reason: list[tuple[int, str]],
    iter_hash_lines: list[int],
) -> None:
    body = meta.strip()
    if not body:
        return
    cfg = _CFG_ATTR_HEAD_RE.match(body)
    if cfg is not None:
        extracted = _extract_balanced(body, cfg.end() - 1)
        if extracted is None:
            return
        inner, _ = extracted
        parts = _split_top_level_commas(inner)
        for nested in parts[1:]:
            _inspect_attr_meta(nested, line, full_attr, missing_reason, iter_hash_lines)
        return

    lint = _LINT_ATTR_HEAD_RE.match(body)
    if lint is None:
        return
    extracted = _extract_balanced(body, lint.end() - 1)
    if extracted is None:
        return
    inner, _ = extracted
    args = [p.strip() for p in _split_top_level_commas(inner) if p.strip()]
    if any("clippy::iter_over_hash_type" in re.sub(r"\s+", "", a) for a in args):
        iter_hash_lines.append(line)
    if not _has_non_empty_reason(args):
        missing_reason.append((line, " ".join(full_attr.split())))


def scan_lint_attributes(text: str) -> tuple[list[tuple[int, str]], list[int]]:
    """Return `(unreasoned_allow_or_expect, iter_over_hash_lines)` using balanced attribute parsing."""
    _, code_with_strings = lex_rust_preserving_lines(text)
    missing_reason: list[tuple[int, str]] = []
    iter_hash_lines: list[int] = []
    pos = 0
    n = len(code_with_strings)
    while pos < n:
        m = _ATTR_START_RE.search(code_with_strings, pos)
        if m is None:
            break
        if m.group("attr") is None:
            pos = m.end()
            continue
        open_bracket = m.end() - 1
        extracted = _extract_balanced(code_with_strings, open_bracket)
        if extracted is None:
            pos = m.end()
            continue
        body, after_close = extracted
        line = code_with_strings.count("\n", 0, m.start()) + 1
        full_attr = code_with_strings[m.start() : after_close]
        _inspect_attr_meta(body, line, full_attr, missing_reason, iter_hash_lines)
        pos = after_close
    return missing_reason, iter_hash_lines


def find_allows_without_reason(text: str) -> list[tuple[int, str]]:
    """Return `(line, snippet)` for every `allow`/`expect` (incl. `cfg_attr`) lacking a non-empty `reason`."""
    missing, _ = scan_lint_attributes(text)
    return missing


def find_iter_over_hash_suppressions(text: str) -> list[int]:
    """Return line numbers of every `allow`/`expect` mentioning `clippy::iter_over_hash_type`."""
    _, iter_lines = scan_lint_attributes(text)
    return iter_lines


@dataclass
class SymbolIndex:
    all_consts: set[str] = field(default_factory=set)
    all_statics: set[str] = field(default_factory=set)
    file_consts: dict[str, set[str]] = field(default_factory=dict)
    file_statics: dict[str, set[str]] = field(default_factory=dict)
    mod_consts: dict[str, set[str]] = field(default_factory=dict)
    mod_statics: dict[str, set[str]] = field(default_factory=dict)
    crate_consts: dict[str, set[str]] = field(default_factory=dict)
    crate_statics: dict[str, set[str]] = field(default_factory=dict)
    hero_consts: set[str] = field(default_factory=set)


def _crate_of_rel(rel: str) -> str:
    parts = Path(rel).parts
    if len(parts) >= 3 and parts[0] == "crates" and parts[1] == "kits":
        return parts[2]
    if len(parts) >= 2 and parts[0] == "crates":
        return parts[1]
    return ""


def _mod_stem_of_rel(rel: str) -> str:
    p = Path(rel)
    if p.name in ("mod.rs", "lib.rs", "definition.rs"):
        return p.parent.name
    return p.stem


def build_symbol_index(root: Path) -> SymbolIndex:
    """Collect `const` and `static` declarations with file, module, and crate provenance."""
    idx = SymbolIndex()
    crates_dir = root / "crates"
    if not crates_dir.is_dir():
        return idx
    for path in sorted(crates_dir.rglob("*.rs")):
        rel = path.relative_to(root).as_posix()
        if "/target/" in f"/{rel}":
            continue
        code_no_strings, _ = lex_rust_preserving_lines(path.read_text(encoding="utf-8"))
        file_c = set(CONST_DECL_RE.findall(code_no_strings))
        file_s = set(STATIC_DECL_RE.findall(code_no_strings))
        crate_name = _crate_of_rel(rel)
        mod_stem = _mod_stem_of_rel(rel)
        if file_c:
            idx.all_consts.update(file_c)
            idx.file_consts[rel] = file_c
            idx.mod_consts.setdefault(mod_stem, set()).update(file_c)
            idx.crate_consts.setdefault(crate_name, set()).update(file_c)
        if file_s:
            idx.all_statics.update(file_s)
            idx.file_statics[rel] = file_s
            idx.mod_statics.setdefault(mod_stem, set()).update(file_s)
            idx.crate_statics.setdefault(crate_name, set()).update(file_s)
    # Generated hero UnitDef constants (`pub const WISP: UnitDef = ...`) synthesized by hero_codegen.
    heroes_dir = root / "crates/dotaoss_core/src/heroes"
    if heroes_dir.is_dir():
        for child in heroes_dir.iterdir():
            if child.is_dir() and (child / "mod.rs").is_file():
                hero_const = child.name.upper()
                idx.hero_consts.add(hero_const)
                idx.all_consts.add(hero_const)
                idx.mod_consts.setdefault(child.name, set()).add(hero_const)
                idx.crate_consts.setdefault("dotaoss_core", set()).add(hero_const)
    return idx


def collect_const_and_static_names(root: Path) -> tuple[set[str], set[str]]:
    """Return global `(consts, statics)` sets declared across `crates/`."""
    idx = build_symbol_index(root)
    return idx.all_consts, idx.all_statics


def _parse_file_const_imports(code_no_strings: str) -> dict[str, tuple[str, str]]:
    """Map imported uppercase local names -> `(qualifier_prefix, orig_name)`."""
    imports: dict[str, tuple[str, str]] = {}
    for m in USE_CONST_IMPORT_RE.finditer(code_no_strings):
        prefix = m.group(1)
        if m.group(2):
            for entry in m.group(2).split(","):
                item = entry.strip()
                if not item:
                    continue
                if " as " in item:
                    orig, alias = (x.strip() for x in item.split(" as ", 1))
                else:
                    orig = alias = item
                if orig and orig[0].isupper():
                    imports[alias] = (prefix, orig)
        elif m.group(3):
            item = m.group(3).strip()
            if " as " in item:
                orig, alias = (x.strip() for x in item.split(" as ", 1))
            else:
                orig = alias = item
            imports[alias] = (prefix, orig)
    return imports


def _is_const_ref(
    qualifier: str,
    name: str,
    rel: str,
    idx: SymbolIndex,
    file_imports: dict[str, tuple[str, str]],
) -> bool:
    if not qualifier and name in file_imports:
        imp_prefix, orig = file_imports[name]
        qualifier, name = imp_prefix, orig

    segs = [s for s in qualifier.split("::") if s and s not in ("crate", "super", "self")]
    if segs:
        last_mod = segs[-1]
        if name in idx.hero_consts and last_mod.upper() == name:
            return True
        in_mod_c = name in idx.mod_consts.get(last_mod, ())
        in_mod_s = name in idx.mod_statics.get(last_mod, ())
        if in_mod_c and not in_mod_s:
            return True
        if in_mod_s and not in_mod_c:
            return False
        first_seg = segs[0]
        if first_seg.startswith("dotaoss_"):
            in_cr_c = name in idx.crate_consts.get(first_seg, ())
            in_cr_s = name in idx.crate_statics.get(first_seg, ())
            if in_cr_c and not in_cr_s:
                return True
            if in_cr_s and not in_cr_c:
                return False

    file_c = idx.file_consts.get(rel, ())
    file_s = idx.file_statics.get(rel, ())
    if name in file_c and name not in file_s:
        return True
    if name in file_s and name not in file_c:
        return False

    crate_name = _crate_of_rel(rel)
    if crate_name:
        cr_c = idx.crate_consts.get(crate_name, ())
        cr_s = idx.crate_statics.get(crate_name, ())
        if name in cr_c and name not in cr_s:
            return True
        if name in cr_s and name not in cr_c:
            return False

    return name in idx.all_consts and name not in idx.all_statics


def _imported_ptr_fns(code_no_strings: str) -> tuple[set[str], set[str]]:
    """Return `(eq_aliases, from_ref_aliases)` imported from `core::ptr` / `std::ptr`."""
    eq_aliases: set[str] = set()
    from_ref_aliases: set[str] = set()
    for m in PTR_USE_RE.finditer(code_no_strings):
        tail = m.group(1).strip()
        items = (
            [x.strip() for x in tail[1:-1].split(",")]
            if tail.startswith("{") and tail.endswith("}")
            else [tail]
        )
        for item in items:
            if not item:
                continue
            if " as " in item:
                orig, alias = (x.strip() for x in item.split(" as ", 1))
            else:
                orig = alias = item
            if orig in ("eq", "addr_eq"):
                eq_aliases.add(alias)
            elif orig == "from_ref":
                from_ref_aliases.add(alias)
    return eq_aliases, from_ref_aliases


def _extract_const_from_simple_rhs(
    rhs: str,
    rel: str,
    idx: SymbolIndex,
    file_imports: dict[str, tuple[str, str]],
    from_ref_aliases: set[str],
) -> str | None:
    expr = rhs.strip()
    while expr.startswith("(") and expr.endswith(")"):
        inner = _extract_balanced(expr, 0)
        if inner and inner[1] == len(expr):
            expr = inner[0].strip()
        else:
            break
    # Strip trailing `as *const ...` / `as *mut ...` / `as usize`.
    expr = re.sub(r"\s+as\s+(?:\*\s*(?:const|mut)\s+\S+|usize)\s*$", "", expr).strip()
    # Unwrap `ptr::from_ref(...)` or imported `from_ref(...)`.
    m_from = PTR_FROM_REF_RE.match(expr)
    if m_from is None and from_ref_aliases:
        alias_pat = "|".join(re.escape(a) for a in sorted(from_ref_aliases))
        m_from = re.match(rf"\b(?:{alias_pat})\s*\(", expr)
    if m_from is not None:
        inner = _extract_balanced(expr, m_from.end() - 1)
        if inner and inner[1] == len(expr):
            expr = inner[0].strip()
    m_ref = re.fullmatch(
        r"&\s*(?:mut\s+)?((?:[A-Za-z_][A-Za-z0-9_]*::)*)([A-Z][A-Z0-9_]*)",
        expr,
    )
    if m_ref is None:
        return None
    qualifier, name = m_ref.group(1), m_ref.group(2)
    if _is_const_ref(qualifier, name, rel, idx, file_imports):
        return name
    return None


def _const_names_in_expr(
    expr: str,
    rel: str,
    idx: SymbolIndex,
    file_imports: dict[str, tuple[str, str]],
    const_vars: dict[str, str],
) -> list[str]:
    found: list[str] = []
    for ref_match in CONST_REF_RE.finditer(expr):
        qualifier, name = ref_match.group(1), ref_match.group(2)
        if _is_const_ref(qualifier, name, rel, idx, file_imports):
            found.append(name)
    if const_vars:
        for var, const_name in const_vars.items():
            if re.search(rf"(?<![.\w:]){re.escape(var)}\b", expr):
                found.append(const_name)
    return found


def find_ptr_eq_on_consts(
    text: str,
    symbols: SymbolIndex | set[str],
    rel: str = "",
) -> list[tuple[int, str]]:
    """Flag pointer-identity comparisons taking the address of a `const` item."""
    if isinstance(symbols, set):
        idx = SymbolIndex(all_consts=set(symbols))
    else:
        idx = symbols

    code_no_strings, _ = lex_rust_preserving_lines(text)
    file_imports = _parse_file_const_imports(code_no_strings)
    eq_aliases, from_ref_aliases = _imported_ptr_fns(code_no_strings)

    # Track local `let` bindings holding the address of a `const`.
    const_vars: dict[str, str] = {}
    for m in LET_BINDING_RE.finditer(code_no_strings):
        var_name, rhs = m.group(1), m.group(2)
        const_name = _extract_const_from_simple_rhs(rhs, rel, idx, file_imports, from_ref_aliases)
        if const_name is not None:
            const_vars[var_name] = const_name

    hits: list[tuple[int, str]] = []
    seen_hits: set[tuple[int, str]] = set()

    def record(pos: int, name: str) -> None:
        line = code_no_strings.count("\n", 0, pos) + 1
        key = (line, name)
        if key not in seen_hits:
            seen_hits.add(key)
            hits.append(key)

    # 1. `ptr::eq(...)` / `ptr::addr_eq(...)` and imported `eq(...)` / `addr_eq(...)` aliases.
    call_patterns: list[re.Pattern[str]] = [PTR_CALL_RE]
    if eq_aliases:
        alias_pat = "|".join(re.escape(a) for a in sorted(eq_aliases))
        call_patterns.append(re.compile(rf"(?<![.\w:])(?:{alias_pat})\s*\("))

    for pat in call_patterns:
        for m in pat.finditer(code_no_strings):
            extracted = _extract_balanced(code_no_strings, m.end() - 1)
            if extracted is None:
                continue
            args, _ = extracted
            for const_name in _const_names_in_expr(args, rel, idx, file_imports, const_vars):
                record(m.start(), const_name)

    # 2. Raw pointer equality (`as *const ... == ...`, `ptr::from_ref(&C) == ...`).
    from_ref_patterns: list[re.Pattern[str]] = [PTR_FROM_REF_RE]
    if from_ref_aliases:
        alias_pat = "|".join(re.escape(a) for a in sorted(from_ref_aliases))
        from_ref_patterns.append(re.compile(rf"(?<![.\w:])(?:{alias_pat})\s*\("))

    for stmt_match in re.finditer(r"[^;{}]+", code_no_strings):
        stmt = stmt_match.group(0)
        if "==" not in stmt and "!=" not in stmt:
            continue
        has_raw_ptr = bool(RAW_PTR_CAST_RE.search(stmt)) or any(
            p.search(stmt) for p in from_ref_patterns
        )
        if not has_raw_ptr:
            continue
        for const_name in _const_names_in_expr(stmt, rel, idx, file_imports, const_vars):
            record(stmt_match.start(), const_name)

    return hits


def check_rand_chacha_workspace_lock(root: Path) -> list[str]:
    """Verify `rand_chacha` is pinned once in `[workspace.dependencies]` and inherited everywhere."""
    problems: list[str] = []
    root_manifest = root / "Cargo.toml"
    if not root_manifest.is_file():
        return problems
    ws = tomllib.loads(root_manifest.read_text(encoding="utf-8"))
    ws_deps = ws.get("workspace", {}).get("dependencies", {})
    rc = ws_deps.get("rand_chacha")
    if not isinstance(rc, dict):
        problems.append(
            "Cargo.toml: [workspace.dependencies] must define `rand_chacha` as an exact-pinned table"
        )
    else:
        ver = rc.get("version", "")
        if not isinstance(ver, str) or not re.fullmatch(r"=\d+\.\d+\.\d+", ver):
            problems.append(
                f"Cargo.toml: [workspace.dependencies].rand_chacha must pin an exact version (=X.Y.Z), got {ver!r}"
            )
        if rc.get("default-features", True) is not False:
            problems.append(
                "Cargo.toml: [workspace.dependencies].rand_chacha must set `default-features = false`"
            )

    crates_dir = root / "crates"
    if crates_dir.is_dir():
        for manifest in sorted(crates_dir.rglob("Cargo.toml")):
            rel = manifest.relative_to(root).as_posix()
            if (
                "target/" in rel
                or rel.endswith("/fuzz/Cargo.toml")
                or rel == "crates/dotaoss_dev_features/Cargo.toml"
            ):
                continue
            data = tomllib.loads(manifest.read_text(encoding="utf-8"))
            for section in ("dependencies", "dev-dependencies", "build-dependencies"):
                table = data.get(section, {})
                if not isinstance(table, dict) or "rand_chacha" not in table:
                    continue
                spec = table["rand_chacha"]
                if not isinstance(spec, dict) or spec.get("workspace") is not True:
                    problems.append(
                        f"{rel}: [{section}].rand_chacha must inherit via `workspace = true` (got {spec!r})"
                    )
    return problems


def check(
    root: Path = ROOT,
    allow_caps: dict[str, int] = LEGACY_ALLOW_WITHOUT_REASON_CAPS,
    iter_hash_caps: dict[str, int] = LEGACY_ITER_OVER_HASH_CAPS,
) -> list[str]:
    problems: list[str] = []
    crates_dir = root / "crates"
    if not crates_dir.is_dir():
        return problems

    symbols = build_symbol_index(root)
    seen_allows: dict[str, int] = {}
    seen_iter_hash: dict[str, int] = {}

    for path in sorted(crates_dir.rglob("*.rs")):
        rel = path.relative_to(root).as_posix()
        if "/target/" in f"/{rel}":
            continue
        text = path.read_text(encoding="utf-8")

        allows, iter_hits = scan_lint_attributes(text)
        if allows:
            seen_allows[rel] = len(allows)
            cap = allow_caps.get(rel, 0)
            if len(allows) > cap:
                sample = ", ".join(f"L{ln}:{snip}" for ln, snip in allows[:4])
                problems.append(
                    f"{rel}: found {len(allows)} #[allow/expect(...)] attribute(s) without non-empty `reason = \"...\"` "
                    f"({sample}); allowed ratchet cap is {cap}"
                )

        if iter_hits:
            seen_iter_hash[rel] = len(iter_hits)
            cap = iter_hash_caps.get(rel, 0)
            if len(iter_hits) > cap:
                lines = ", ".join(f"L{ln}" for ln in iter_hits[:6])
                problems.append(
                    f"{rel}: found {len(iter_hits)} `clippy::iter_over_hash_type` suppression(s) "
                    f"({lines}); allowed ratchet cap is {cap}"
                )

        for line, const_name in find_ptr_eq_on_consts(text, symbols, rel=rel):
            problems.append(
                f"{rel}:{line}: pointer identity comparison against `const {const_name}`; "
                "a `const` has no guaranteed single address across crates (compare values/templates instead)"
            )

    for rel, cap in sorted(allow_caps.items()):
        actual = seen_allows.get(rel, 0)
        if actual < cap:
            problems.append(
                f"{rel}: allow-without-reason cap is {cap} but only {actual} remain; "
                "shrink LEGACY_ALLOW_WITHOUT_REASON_CAPS in tools/check_allow_reasons.py"
            )
    for rel, cap in sorted(iter_hash_caps.items()):
        actual = seen_iter_hash.get(rel, 0)
        if actual < cap:
            problems.append(
                f"{rel}: iter_over_hash_type suppression cap is {cap} but only {actual} remain; "
                "shrink LEGACY_ITER_OVER_HASH_CAPS in tools/check_allow_reasons.py"
            )

    problems.extend(check_rand_chacha_workspace_lock(root))
    return problems


if __name__ == "__main__":
    issues = check()
    if issues:
        sys.exit("check_allow_reasons:\n" + "\n".join(issues))
    print(
        f"check_allow_reasons: ok ({sum(LEGACY_ALLOW_WITHOUT_REASON_CAPS.values())} legacy unreasoned allows "
        f"under shrink-only ratchet, {sum(LEGACY_ITER_OVER_HASH_CAPS.values())} tracked iter_over_hash_type sites, "
        "0 ptr identity comparisons on consts, rand_chacha workspace-locked)"
    )
