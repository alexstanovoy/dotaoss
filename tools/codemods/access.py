#!/usr/bin/env python3
"""Compiler-backed codemod and verifier for protocol view field accessors.

All 47 fields scheduled to move into own-side/action subviews or derived
helpers are kept behind accessor methods in `crates/dotaoss_proto/src/own.rs`
while keeping `crates/dotaoss_proto/src/view.rs` and `registry/wire.txt`
byte-for-byte unchanged.

Usage:
    python3 tools/codemods/access.py --check
    python3 tools/codemods/access.py --apply
    python3 tools/codemods/access.py --list-fields

How it works:
    Copies the repository working tree into an isolated temporary directory
    (never mutating tracked files on disk), marks the 47 fields in the
    temporary copy of `crates/dotaoss_proto/src/view.rs` with
    `#[deprecated(note = "dotaoss-access-probe")]`, and runs compiler probes
    across:
      1. The main workspace (`cargo check --offline --workspace --all-targets`)
      2. Standalone fuzz workspaces (`fuzz/Cargo.toml`, covering `fuzz/` and
         `crates/dotaoss_lua/fuzz/`)
      3. `cfg(kani)` crates (`cargo kani --no-codegen --lib --tests`)

    A positive control verifies that all 47 fields produce deprecation hits in
    `crates/dotaoss_proto/src/own.rs`. Struct construction literals are allowed;
    struct destructuring patterns (`let PlayerView { gold, .. } = ...`) and
    direct `.field` accesses outside `own.rs` are rejected.
"""

from __future__ import annotations

import argparse
import collections
import json
import os
import re
import shlex
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
VIEW_PATH = ROOT / "crates/dotaoss_proto/src/view.rs"
OWN_REL = "crates/dotaoss_proto/src/own.rs"
VIEW_REL = "crates/dotaoss_proto/src/view.rs"
PROBE_NOTE = "dotaoss-access-probe"

# (StructName, field_name, getter_kind, mut_accessor)
# getter_kind:
#   "copy"      -> returns T by value
#   "slice"     -> returns &[Elem]
#   "opt_ref"   -> returns Option<&Inner>
#   "opt_slice" -> returns Option<&[Elem]>
# mut_accessor:
#   Method name returning a direct `&mut Vec<_>` (for `--apply` rewrites of
#   mutating method calls / `&mut` borrows), or None when only non-opening
#   `Option<&mut _>` / narrow helpers exist.
FIELDS: tuple[tuple[str, str, str, str | None], ...] = (
    # AbilityView (8)
    ("AbilityView", "cooldown_left", "copy", None),
    ("AbilityView", "mana_cost", "copy", None),
    ("AbilityView", "range", "copy", None),
    ("AbilityView", "learnable", "copy", None),
    ("AbilityView", "charges", "copy", None),
    ("AbilityView", "charge_restore_left", "copy", None),
    ("AbilityView", "visible", "copy", None),
    ("AbilityView", "enabled", "copy", None),
    # ItemView (8)
    ("ItemView", "cooldown_left", "copy", None),
    ("ItemView", "mute_left", "copy", None),
    ("ItemView", "mana_cost", "copy", None),
    ("ItemView", "range", "copy", None),
    ("ItemView", "selling", "copy", None),
    ("ItemView", "locked", "copy", None),
    ("ItemView", "disassembly", "copy", None),
    ("ItemView", "sell_price", "copy", None),
    # NeutralEquipmentView (3)
    ("NeutralEquipmentView", "cooldown_left", "copy", None),
    ("NeutralEquipmentView", "mana_cost", "copy", None),
    ("NeutralEquipmentView", "active", "copy", None),
    # UnitView (13)
    ("UnitView", "vision_radius", "copy", None),
    ("UnitView", "true_sight_radius", "copy", None),
    ("UnitView", "cast", "copy", None),
    ("UnitView", "queue", "slice", "open_queue_mut"),
    ("UnitView", "cast_rates", "copy", None),
    ("UnitView", "channel", "copy", None),
    ("UnitView", "action_phase", "copy", None),
    ("UnitView", "ability_layout_epoch", "copy", None),
    ("UnitView", "active_item", "copy", None),
    ("UnitView", "controllable_by", "copy", None),
    ("UnitView", "control_host", "copy", None),
    ("UnitView", "deny", "opt_ref", None),
    ("UnitView", "hidden_abilities", "slice", "open_hidden_abilities_mut"),
    # PlayerView (15)
    ("PlayerView", "xp", "copy", None),
    ("PlayerView", "gold", "copy", None),
    ("PlayerView", "stash", "opt_slice", None),
    ("PlayerView", "kit", "opt_ref", None),
    ("PlayerView", "creep_score", "copy", None),
    ("PlayerView", "backpack", "copy", None),
    ("PlayerView", "buyback", "copy", None),
    ("PlayerView", "upgrades", "copy", None),
    ("PlayerView", "scepter_active", "copy", None),
    ("PlayerView", "current_net_worth", "copy", None),
    ("PlayerView", "courier_bag", "opt_slice", None),
    ("PlayerView", "courier_respawn_left", "copy", None),
    ("PlayerView", "reliable_gold", "copy", None),
    ("PlayerView", "death_time", "copy", None),
    ("PlayerView", "neutral_offer", "opt_ref", None),
)

FIELD_META: dict[tuple[str, str], tuple[str, str | None]] = {
    (st, f): (kind, mut_accessor) for st, f, kind, mut_accessor in FIELDS
}

# Native workspace features covering all conditionally-compiled non-wasm modules.
CHECK_FEATURES = (
    "dotaoss_bot/cli",
    "dotaoss_bot_sdk/cli",
    "dotaoss_bot_sdk/test-support",
    "dotaoss_client_sdk/replay",
    "dotaoss_client_sdk/tokio",
    "dotaoss_client_sdk/websocket",
    "dotaoss_client_sdk/test-support",
    "dotaoss_lua/native",
    "dotaoss_radovid/e2e",
    "dotaoss_replay/reader",
    "dotaoss_replay/writer",
    "dotaoss_server/test-support",
    "dotaoss_testkit/parity",
    "dotaoss_testkit/host",
    "dotaoss_wire/server",
    "dotaoss_wire/websocket",
    "dotaoss_wire/test-support",
    "dotaoss_wire/panic-audit",
    "dotaoss_world/bench",
    "dotaoss_world/phase-profile",
    "dotaoss_world/testing",
    "dotaoss_world/unstable",
)

# Per-crate features required when typechecking `cfg(kani)` proofs.
KANI_CRATE_FEATURES: dict[str, tuple[str, ...]] = {
    "dotaoss_wire": ("server",),
}

CALLERS_RUSTFLAGS = re.compile(
    r"(?:CARGO_(?:ENCODED|BUILD|TARGET_\w+)_|HEAVY_EXTRA_)?RUSTFLAGS"
)

MUTATING_METHODS = (
    "push",
    "clear",
    "extend",
    "insert",
    "retain",
    "retain_mut",
    "truncate",
    "pop",
    "as_mut",
    "take",
    "get_or_insert",
    "get_or_insert_with",
    "get_or_insert_default",
    "replace",
    "iter_mut",
    "drain",
    "sort",
    "sort_by",
    "sort_by_key",
    "sort_unstable",
    "sort_unstable_by",
    "sort_unstable_by_key",
    "resize",
    "resize_with",
    "swap",
    "fill",
    "append",
    "clone_from",
)

MUTATING_METHOD_RE = re.compile(
    r"^\s*\.(?:" + "|".join(MUTATING_METHODS) + r")\s*\("
)

COMPOUND_ASSIGN_RE = re.compile(r"^\s*(?:<<=|>>=|[+\-*/%&|^]=)")

DEPRECATED_FIELD_RE = re.compile(
    r"use of deprecated field `[^`]*::(?P<struct>\w+)::(?P<field>\w+)`"
)

TEXT_WARNING_RE = re.compile(
    r"^warning: use of deprecated field `[^`]*::(?P<struct>\w+)::(?P<field>\w+)`"
)
TEXT_LOC_RE = re.compile(r"^\s*-->\s+(?P<file>.+?):(?P<line>\d+):(?P<col>\d+)\s*$")
TEXT_CODE_LINE_RE = re.compile(r"^(?P<num>\d+)\s*\|(?P<rest>.*)$")
TEXT_CARET_LINE_RE = re.compile(r"^\s*\|(?P<rest>.*)$")

NON_STRUCT_BRACE_KEYWORDS = frozenset(
    {
        "if",
        "else",
        "loop",
        "while",
        "for",
        "match",
        "unsafe",
        "async",
        "try",
        "const",
        "move",
        "in",
        "return",
        "break",
    }
)

MULTI_PUNCT = (
    "..=",
    "<<=",
    ">>=",
    "..",
    "=>",
    "->",
    "::",
    "==",
    "!=",
    "<=",
    ">=",
    "&&",
    "||",
    "<<",
    ">>",
    "+=",
    "-=",
    "*=",
    "/=",
    "%=",
    "&=",
    "|=",
    "^=",
)


OWN_SUBVIEWS: tuple[tuple[str, str], ...] = (
    ("AbilityView", "OwnAbilityView"),
    ("ItemView", "OwnItemView"),
    ("NeutralEquipmentView", "OwnNeutralView"),
    ("UnitView", "OwnUnitView"),
    ("PlayerView", "OwnPlayerView"),
)


def is_grouped_layout(source: str) -> bool:
    """Returns True once all five view structs declare `pub own: Option<Own*View>`."""
    for struct_name, own_type in OWN_SUBVIEWS:
        m = re.search(rf"pub struct {struct_name} \{{(.*?)\n\}}\n", source, re.DOTALL)
        if not m or not re.search(
            rf"(?m)^    pub own: Option<{own_type}>,$", m.group(1)
        ):
            return False
    return True


def verify_grouped(source: str) -> list[str]:
    """Verifies Protocol v2 `own` grouping: all 5 structs carry `own`, 0 legacy fields remain."""
    problems: list[str] = []
    blocks: dict[str, str] = {}
    for struct_name, own_type in OWN_SUBVIEWS:
        m = re.search(rf"pub struct {struct_name} \{{(.*?)\n\}}\n", source, re.DOTALL)
        if not m:
            problems.append(f"struct {struct_name} not found in {VIEW_REL}")
            continue
        blocks[struct_name] = m.group(1)
        if not re.search(rf"(?m)^    pub own: Option<{own_type}>,$", m.group(1)):
            problems.append(f"struct {struct_name} missing `pub own: Option<{own_type}>`")
    for struct_name, field_name, _, _ in FIELDS:
        block = blocks.get(struct_name)
        if block is None:
            continue
        if re.search(rf"(?m)^    pub {field_name}: [^\n]+,$", block):
            problems.append(
                f"retired top-level field {struct_name}.{field_name} still present in {VIEW_REL}"
            )
    return problems


def inject_probe_attributes(source: str) -> str:
    """Adds `#[deprecated(note = PROBE_NOTE)]` to all 47 fields in `view.rs`."""
    out = source
    for struct_name, field_name, _, _ in FIELDS:
        struct_re = re.compile(
            rf"(pub struct {struct_name} \{{.*?\n\}}\n)", re.DOTALL
        )
        m = struct_re.search(out)
        if not m:
            raise RuntimeError(f"struct {struct_name} not found in {VIEW_REL}")
        block = m.group(1)
        field_re = re.compile(rf"(?m)^(    pub {field_name}: [^\n]+,)$")
        new_block, count = field_re.subn(
            rf'    #[deprecated(note = "{PROBE_NOTE}")]\n\1',
            block,
            count=1,
        )
        if count != 1:
            raise RuntimeError(
                f"field {struct_name}.{field_name} not matched uniquely (count={count})"
            )
        out = out[: m.start(1)] + new_block + out[m.end(1) :]
    return out


# --- Rust lexer and structural pattern vs. literal classification ------------


def lex_rust(data: bytes) -> list[tuple[str, int, int]]:
    """Tokenizes Rust source bytes into `(kind, start, end)` tuples, skipping trivia."""
    tokens: list[tuple[str, int, int]] = []
    i = 0
    n = len(data)
    while i < n:
        c = data[i]
        # Whitespace.
        if c in b" \t\r\n":
            i += 1
            continue
        # Line comment.
        if c == ord("/") and i + 1 < n and data[i + 1] == ord("/"):
            nl = data.find(b"\n", i + 2)
            i = n if nl < 0 else nl + 1
            continue
        # Nested block comment.
        if c == ord("/") and i + 1 < n and data[i + 1] == ord("*"):
            depth = 1
            i += 2
            while i < n and depth > 0:
                if data[i] == ord("/") and i + 1 < n and data[i + 1] == ord("*"):
                    depth += 1
                    i += 2
                elif data[i] == ord("*") and i + 1 < n and data[i + 1] == ord("/"):
                    depth -= 1
                    i += 2
                else:
                    i += 1
            continue
        # Raw string / raw byte string / raw c-string (`r#"..."#`, `br#"..."#`, `cr#"..."#`).
        raw_prefix = 0
        if c == ord("r") and i + 1 < n and data[i + 1] in b'"#':
            raw_prefix = 1
        elif (
            c in b"bc"
            and i + 2 < n
            and data[i + 1] == ord("r")
            and data[i + 2] in b'"#'
        ):
            raw_prefix = 2
        if raw_prefix:
            j = i + raw_prefix
            hashes = 0
            while j < n and data[j] == ord("#"):
                hashes += 1
                j += 1
            if j < n and data[j] == ord('"'):
                start = i
                j += 1
                close = b'"' + b"#" * hashes
                end = data.find(close, j)
                i = n if end < 0 else end + len(close)
                tokens.append(("str", start, i))
                continue
        # Byte / c-string or byte char literal (`b"..."`, `c"..."`, `b'a'`).
        if c in b"bc" and i + 1 < n and data[i + 1] == ord('"'):
            start = i
            i += 2
            while i < n:
                if data[i] == ord("\\"):
                    i += 2
                    continue
                if data[i] == ord('"'):
                    i += 1
                    break
                i += 1
            tokens.append(("str", start, i))
            continue
        if c == ord("b") and i + 1 < n and data[i + 1] == ord("'"):
            start = i
            i += 2
            while i < n:
                if data[i] == ord("\\"):
                    i += 2
                    continue
                if data[i] == ord("'"):
                    i += 1
                    break
                i += 1
            tokens.append(("char", start, i))
            continue
        # Normal string literal.
        if c == ord('"'):
            start = i
            i += 1
            while i < n:
                if data[i] == ord("\\"):
                    i += 2
                    continue
                if data[i] == ord('"'):
                    i += 1
                    break
                i += 1
            tokens.append(("str", start, i))
            continue
        # Char literal vs lifetime.
        if c == ord("'"):
            start = i
            if i + 2 < n and data[i + 1] == ord("\\"):
                i += 2
                while i < n and data[i] != ord("'"):
                    i += 1
                if i < n:
                    i += 1
                tokens.append(("char", start, i))
                continue
            if i + 1 < n and data[i + 1] != ord("'"):
                # Decode a single UTF-8 char to check for closing `'`.
                step = 1
                b1 = data[i + 1]
                if b1 >= 0xF0:
                    step = 4
                elif b1 >= 0xE0:
                    step = 3
                elif b1 >= 0xC0:
                    step = 2
                if i + 1 + step < n and data[i + 1 + step] == ord("'"):
                    i = i + 2 + step
                    tokens.append(("char", start, i))
                    continue
            # Lifetime (`'a`, `'static`, `'_`).
            i += 1
            while i < n and (
                data[i] == ord("_")
                or ord("a") <= data[i] <= ord("z")
                or ord("A") <= data[i] <= ord("Z")
                or ord("0") <= data[i] <= ord("9")
            ):
                i += 1
            tokens.append(("lifetime", start, i))
            continue
        # Raw identifier `r#ident`.
        if (
            c == ord("r")
            and i + 2 < n
            and data[i + 1] == ord("#")
            and (
                data[i + 2] == ord("_")
                or ord("a") <= data[i + 2] <= ord("z")
                or ord("A") <= data[i + 2] <= ord("Z")
            )
        ):
            start = i
            i += 2
            while i < n and (
                data[i] == ord("_")
                or ord("a") <= data[i] <= ord("z")
                or ord("A") <= data[i] <= ord("Z")
                or ord("0") <= data[i] <= ord("9")
            ):
                i += 1
            tokens.append(("ident", start, i))
            continue
        # Identifier or keyword.
        if (
            c == ord("_")
            or ord("a") <= c <= ord("z")
            or ord("A") <= c <= ord("Z")
        ):
            start = i
            i += 1
            while i < n and (
                data[i] == ord("_")
                or ord("a") <= data[i] <= ord("z")
                or ord("A") <= data[i] <= ord("Z")
                or ord("0") <= data[i] <= ord("9")
            ):
                i += 1
            tokens.append(("ident", start, i))
            continue
        # Numeric literal.
        if ord("0") <= c <= ord("9"):
            start = i
            i += 1
            while i < n and (
                data[i] == ord("_")
                or ord("a") <= data[i] <= ord("z")
                or ord("A") <= data[i] <= ord("Z")
                or ord("0") <= data[i] <= ord("9")
            ):
                i += 1
            tokens.append(("num", start, i))
            continue
        # Multi-char punctuation.
        matched = False
        for op in MULTI_PUNCT:
            op_b = op.encode("ascii")
            if data[i : i + len(op_b)] == op_b:
                tokens.append(("punct", i, i + len(op_b)))
                i += len(op_b)
                matched = True
                break
        if matched:
            continue
        tokens.append(("punct", i, i + 1))
        i += 1
    return tokens


def match_delimiters(
    tokens: list[tuple[str, int, int]], data: bytes
) -> dict[int, int]:
    """Maps every opening delimiter token index to its closing index (and vice versa)."""
    pairs = {b"(": b")", b"[": b"]", b"{": b"}"}
    closing = {b")", b"]", b"}"}
    stack: list[tuple[bytes, int]] = []
    matching: dict[int, int] = {}
    for idx, (kind, s, e) in enumerate(tokens):
        if kind != "punct":
            continue
        tok = data[s:e]
        if tok in pairs:
            stack.append((pairs[tok], idx))
        elif tok in closing and stack and stack[-1][0] == tok:
            _, open_idx = stack.pop()
            matching[open_idx] = idx
            matching[idx] = open_idx
    return matching


def _tok_text(
    tokens: list[tuple[str, int, int]], data: bytes, idx: int
) -> bytes:
    if idx < 0 or idx >= len(tokens):
        return b""
    _, s, e = tokens[idx]
    return data[s:e]


def _walk_path_left(
    tokens: list[tuple[str, int, int]], data: bytes, idx: int
) -> int:
    """Walks left from the last segment of a Rust type/variant path (handling `::` and `<...>`)."""
    i = idx
    while i >= 0:
        kind, s, e = tokens[i]
        tok = data[s:e]
        if tok == b">":
            depth = 1
            i -= 1
            while i >= 0 and depth > 0:
                t = _tok_text(tokens, data, i)
                if t == b">":
                    depth += 1
                elif t == b">>":
                    depth += 2
                elif t == b"<":
                    depth -= 1
                elif t == b"<<":
                    depth -= 2
                i -= 1
            continue
        if kind == "ident":
            if i >= 1 and _tok_text(tokens, data, i - 1) == b"::":
                i -= 2
                continue
            return i
        if tok == b"::":
            i -= 1
            continue
        return i + 1
    return 0


def _struct_body_dotdot_kind(
    tokens: list[tuple[str, int, int]],
    matching: dict[int, int],
    data: bytes,
    open_i: int,
    close_i: int,
) -> str | None:
    """Inspects top-level `..` inside `{ ... }`: returns `'pattern'`, `'literal'`, or `None`."""
    i = open_i + 1
    while i < close_i:
        if i in matching and matching[i] > i:
            i = matching[i] + 1
            continue
        if _tok_text(tokens, data, i) == b"..":
            return "pattern" if i + 1 == close_i else "literal"
        i += 1
    return None


def _find_enclosing_delimiter(
    tokens: list[tuple[str, int, int]],
    matching: dict[int, int],
    data: bytes,
    start_i: int,
    end_i: int,
) -> tuple[int, int] | None:
    """Finds the innermost balanced delimiter pair strictly enclosing `[start_i, end_i]`."""
    best: tuple[int, int] | None = None
    for open_i, close_i in matching.items():
        if open_i < close_i and open_i < start_i and close_i > end_i:
            if best is None or open_i > best[0]:
                best = (open_i, close_i)
    return best


def is_struct_pattern_in_tokens(
    tokens: list[tuple[str, int, int]],
    matching: dict[int, int],
    data: bytes,
    span_start: int,
    span_end: int,
) -> bool:
    """Returns True if a structural field hit lies inside a struct destructuring pattern."""
    # Locate the token containing `span_start`.
    t_idx = -1
    for idx, (_, s, e) in enumerate(tokens):
        if s <= span_start < e:
            t_idx = idx
            break
    if t_idx < 0:
        return True  # fail-safe

    encl = _find_enclosing_delimiter(tokens, matching, data, t_idx, t_idx)
    while encl is not None and _tok_text(tokens, data, encl[0]) != b"{":
        encl = _find_enclosing_delimiter(tokens, matching, data, encl[0], encl[1])
    if encl is None:
        return True  # fail-safe
    open_i, close_i = encl

    # Decisive check inside `{ ... }`: bare `..` is always a pattern; `..expr` is always a literal.
    dotdot = _struct_body_dotdot_kind(tokens, matching, data, open_i, close_i)
    if dotdot == "pattern":
        return True
    if dotdot == "literal":
        return False

    node_start = _walk_path_left(tokens, data, open_i - 1) if open_i > 0 else open_i
    node_end = close_i

    while True:
        # Peel unary pattern/ref prefixes (`ref`, `ident @`, `&`, `mut`, `box`).
        while node_start > 0:
            prev_kind, ps, pe = tokens[node_start - 1]
            prev = data[ps:pe]
            if prev == b"ref" or prev == b"@":
                return True
            if prev in (b"&", b"mut", b"box"):
                node_start -= 1
                continue
            break

        prev_tok = _tok_text(tokens, data, node_start - 1)
        next_tok = _tok_text(tokens, data, node_end + 1)

        if prev_tok in (b"let", b"for"):
            return True
        if next_tok in (b"=>", b"in", b"if", b"=", b":"):
            return True
        if prev_tok == b"|" and next_tok == b"|":
            return True

        # Or-patterns (`A | B =>`, `let A | B = ...`) or multi-parameter closures (`|a, P|`).
        if prev_tok == b"|" or next_tok == b"|":
            # Scan right at current nesting level to see if `=>`, `if`, `=`, `:`, `in`, or closing `|` follows.
            j = node_end + 1
            while j < len(tokens):
                if j in matching and matching[j] > j:
                    j = matching[j] + 1
                    continue
                tj = _tok_text(tokens, data, j)
                if tj in (b"=>", b"if", b"=", b":", b"in"):
                    return True
                if tj == b"|" and prev_tok == b"|":
                    return True
                if tj in (b";", b"}", b")", b"]"):
                    break
                j += 1
            if next_tok == b"|":
                # Check whether scanning left at current nesting level hits an opening `|`.
                j = node_start - 1
                while j >= 0:
                    if j in matching and matching[j] < j:
                        j = matching[j] - 1
                        continue
                    tj = _tok_text(tokens, data, j)
                    if tj == b"|":
                        return True
                    if tj in (b";", b"{", b"(", b"["):
                        break
                    j -= 1

        if prev_tok in (b"return", b"=>", b"=", b"..", b"..="):
            return False

        parent = _find_enclosing_delimiter(tokens, matching, data, node_start, node_end)
        if parent is None:
            return False
        p_open, p_close = parent
        p_ch = _tok_text(tokens, data, p_open)

        if p_ch == b"(":
            # Macro invocation `name!(...)`.
            if p_open >= 2 and _tok_text(tokens, data, p_open - 1) == b"!":
                if _tok_text(tokens, data, p_open - 2) == b"matches":
                    # Inside `matches!(scrutinee, pattern)`: pattern starts after first top-level `,`.
                    j = p_open + 1
                    while j < node_start:
                        if j in matching and matching[j] > j:
                            j = matching[j] + 1
                            continue
                        if _tok_text(tokens, data, j) == b",":
                            return True
                        j += 1
                    return False
                return False

            # Function parameter list `fn name<...>(...)`.
            fn_scan = p_open - 1
            if fn_scan >= 0 and _tok_text(tokens, data, fn_scan) == b">":
                depth = 1
                fn_scan -= 1
                while fn_scan >= 0 and depth > 0:
                    t = _tok_text(tokens, data, fn_scan)
                    if t == b">":
                        depth += 1
                    elif t == b">>":
                        depth += 2
                    elif t == b"<":
                        depth -= 1
                    elif t == b"<<":
                        depth -= 2
                    fn_scan -= 1
            if (
                fn_scan >= 1
                and tokens[fn_scan][0] == "ident"
                and _tok_text(tokens, data, fn_scan - 1) == b"fn"
            ):
                return True

            # Bare tuple / parenthesized expression or enum-variant / tuple-struct wrapper.
            if p_open == 0 or tokens[p_open - 1][0] != "ident":
                node_start, node_end = p_open, p_close
                continue
            callee = _tok_text(tokens, data, p_open - 1)
            if callee and ord("A") <= callee[0] <= ord("Z"):
                node_start = _walk_path_left(tokens, data, p_open - 1)
                node_end = p_close
                continue
            return False

        if p_ch == b"[":
            if p_open >= 2 and _tok_text(tokens, data, p_open - 1) == b"!":
                return False
            node_start, node_end = p_open, p_close
            continue

        if p_ch == b"{":
            # Outer struct literal or outer struct pattern (`Outer { f: PlayerView { ... } }`).
            if p_open > 0 and tokens[p_open - 1][0] == "ident":
                before_brace = _tok_text(tokens, data, p_open - 1).decode(
                    "ascii", errors="ignore"
                )
                if before_brace not in NON_STRUCT_BRACE_KEYWORDS:
                    outer_dotdot = _struct_body_dotdot_kind(
                        tokens, matching, data, p_open, p_close
                    )
                    if outer_dotdot == "pattern":
                        return True
                    if outer_dotdot == "literal":
                        return False
                    node_start = _walk_path_left(tokens, data, p_open - 1)
                    node_end = p_close
                    continue
            # Regular block or match body; any match arm pattern already returned True above.
            return False

        return False


def prev_significant_token(data: bytes, pos: int) -> tuple[bytes, int]:
    """Walks backwards past whitespace and `//` line comments before `pos`.

    Returns `(char_byte, index)` of the preceding non-trivia byte, or `(b"", -1)`.
    """
    i = pos - 1
    while i >= 0:
        while i >= 0 and data[i] in b" \t\r\n":
            i -= 1
        if i < 0:
            return b"", -1
        line_start = data.rfind(b"\n", 0, i + 1) + 1
        line_prefix = data[line_start : i + 1]
        comment_at = find_line_comment_start(line_prefix)
        if comment_at is not None:
            i = line_start + comment_at - 1
            continue
        return data[i : i + 1], i
    return b"", -1


def find_line_comment_start(line: bytes) -> int | None:
    """Returns the index of `//` outside string/char literals in `line`, if any."""
    in_str = False
    i = 0
    n = len(line)
    while i < n:
        c = line[i]
        if in_str:
            if c == ord("\\"):
                i += 2
                continue
            if c == ord('"'):
                in_str = False
            i += 1
            continue
        if c == ord('"'):
            in_str = True
            i += 1
            continue
        if c == ord("/") and i + 1 < n and line[i + 1] == ord("/"):
            return i
        i += 1
    return None


def is_direct_member_access(data: bytes, start: int) -> tuple[bool, int]:
    """Returns `(True, dot_index)` if `data[start:]` is preceded by member `.` (not `..`)."""
    ch, idx = prev_significant_token(data, start)
    if ch == b"." and (idx == 0 or data[idx - 1 : idx] != b"."):
        return True, idx
    return False, -1


def receiver_start_before_dot(data: bytes, dot_idx: int) -> int:
    """Finds the start byte index of the receiver expression immediately left of `dot_idx`."""
    i = dot_idx - 1
    while True:
        while i >= 0 and data[i] in b" \t\r\n":
            i -= 1
        if i < 0:
            return 0
        ch = data[i : i + 1]
        if ch in (b")", b"]"):
            open_ch = b"(" if ch == b")" else b"["
            depth = 1
            i -= 1
            while i >= 0 and depth > 0:
                c = data[i : i + 1]
                if c == ch:
                    depth += 1
                elif c == open_ch:
                    depth -= 1
                elif c == b'"':
                    i -= 1
                    while i >= 0:
                        if data[i : i + 1] == b'"' and (
                            i == 0 or data[i - 1 : i] != b"\\"
                        ):
                            break
                        i -= 1
                i -= 1
            continue
        if ch == b"?":
            i -= 1
            continue
        if re.match(rb"[A-Za-z0-9_]", ch):
            while i >= 0 and re.match(rb"[A-Za-z0-9_]", data[i : i + 1]):
                i -= 1
            prev_ch, prev_idx = prev_significant_token(data, i + 1)
            if prev_ch == b"." and (
                prev_idx == 0 or data[prev_idx - 1 : prev_idx] != b"."
            ):
                i = prev_idx - 1
                continue
            if (
                prev_ch == b":"
                and prev_idx > 0
                and data[prev_idx - 1 : prev_idx] == b":"
            ):
                i = prev_idx - 2
                continue
            return i + 1
        return i + 1


def find_assignment_rhs_end(data: bytes, eq_end: int) -> int | None:
    """Scans from right after `=` to the end of the RHS expression.

    Tracks balanced `()`, `[]`, `{}`, and generic argument lists (`::<...>` and
    nested `<...>`) so commas inside generic arguments do not prematurely split
    the RHS.
    """
    depth = 0
    angle_depth = 0
    i = eq_end
    n = len(data)
    while i < n:
        c = data[i]
        # Line comment.
        if c == ord("/") and i + 1 < n and data[i + 1] == ord("/"):
            nl = data.find(b"\n", i)
            i = n if nl < 0 else nl + 1
            continue
        # Block comment (nested).
        if c == ord("/") and i + 1 < n and data[i + 1] == ord("*"):
            bdepth = 1
            i += 2
            while i < n and bdepth > 0:
                if data[i] == ord("/") and i + 1 < n and data[i + 1] == ord("*"):
                    bdepth += 1
                    i += 2
                elif data[i] == ord("*") and i + 1 < n and data[i + 1] == ord("/"):
                    bdepth -= 1
                    i += 2
                else:
                    i += 1
            if bdepth != 0:
                return None
            continue
        # String literal.
        if c == ord('"'):
            i += 1
            while i < n:
                if data[i] == ord("\\"):
                    i += 2
                    continue
                if data[i] == ord('"'):
                    i += 1
                    break
                i += 1
            continue
        # Char literal (avoid lifetimes like `'a`).
        if c == ord("'") and i + 2 < n:
            if data[i + 1] == ord("\\") and i + 3 < n:
                end_q = data.find(b"'", i + 2)
                if end_q != -1 and end_q - i <= 6:
                    i = end_q + 1
                    continue
            elif data[i + 2] == ord("'"):
                i += 3
                continue
        # Skip `->` and `=>` so their `>` does not affect `angle_depth`.
        if c in b"-=" and i + 1 < n and data[i + 1] == ord(">"):
            i += 2
            continue
        # Skip `<=` and `>=` and `<<`.
        if c in b"<>" and i + 1 < n and data[i + 1] == ord("="):
            i += 2
            continue
        if c == ord("<") and i + 1 < n and data[i + 1] == ord("<") and angle_depth == 0:
            i += 2
            continue
        # Track generic angle brackets opened by turbofish `::<` or nested inside `<...>`.
        if c == ord("<"):
            if angle_depth > 0:
                angle_depth += 1
            else:
                prev_ch, prev_idx = prev_significant_token(data, i)
                if (
                    prev_ch == b":"
                    and prev_idx > 0
                    and data[prev_idx - 1 : prev_idx] == b":"
                ):
                    angle_depth = 1
            i += 1
            continue
        if c == ord(">") and angle_depth > 0:
            angle_depth -= 1
            i += 1
            continue
        if c in b"([{":
            depth += 1
        elif c in b")]}":
            if depth == 0 and angle_depth == 0:
                return i
            if depth > 0:
                depth -= 1
        elif depth == 0 and c == ord(";"):
            return i
        elif depth == 0 and angle_depth == 0 and c == ord(","):
            return i
        i += 1
    return None


# --- Isolated probe workspace & compiler runners -----------------------------


def _list_repo_files(repo: Path) -> list[str]:
    """Lists tracked and non-ignored files in `repo`, without touching `target/` or `.git/`."""
    if (repo / ".git").exists():
        proc = subprocess.run(
            ["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard"],
            cwd=repo,
            capture_output=True,
            text=True,
            check=True,
        )
        return [
            name
            for name in proc.stdout.split("\0")
            if name and ((repo / name).is_file() or (repo / name).is_symlink())
        ]
    files: list[str] = []
    skip_dirs = {".git", "target", "temp", "__pycache__"}
    for root, dirs, filenames in os.walk(repo):
        dirs[:] = [d for d in dirs if d not in skip_dirs]
        rel_root = Path(root).relative_to(repo)
        for fname in filenames:
            rel = (rel_root / fname).as_posix()
            files.append(rel)
    return files


def prepare_probe_workspace(repo: Path, tmp_root: Path) -> Path:
    """Creates an isolated copy of `repo` inside `tmp_root` with probed `view.rs`.

    Tracked files in `repo` are never modified. Sibling directories referenced
    by relative path dependencies (`../heatel`, `../radovid`, `../dotadem`, ...)
    are symlinked beside the temporary copy.
    """
    repo = repo.resolve()
    tmp_resolved = tmp_root.resolve()
    probe_repo = tmp_root / repo.name
    probe_repo.mkdir(parents=True, exist_ok=True)

    # Symlink sibling repos / directories in `repo.parent` so relative `../` paths resolve.
    parent = repo.parent
    if parent.is_dir():
        for entry in parent.iterdir():
            if entry.name == repo.name:
                continue
            if not entry.is_dir():
                continue
            try:
                resolved_entry = entry.resolve()
            except OSError:
                continue
            # Avoid creating a cycle if `tmp_root` itself lives under one of the sibling dirs.
            if tmp_resolved == resolved_entry or tmp_resolved.is_relative_to(
                resolved_entry
            ):
                continue
            link_path = tmp_root / entry.name
            if not link_path.exists() and not link_path.is_symlink():
                os.symlink(resolved_entry, link_path)

    view_src = (repo / VIEW_REL).read_text(encoding="utf-8")
    probed_view = inject_probe_attributes(view_src).encode("utf-8")

    for rel in _list_repo_files(repo):
        src = repo / rel
        dst = probe_repo / rel
        dst.parent.mkdir(parents=True, exist_ok=True)
        if rel == VIEW_REL:
            dst.write_bytes(probed_view)
        elif src.is_symlink():
            os.symlink(os.readlink(src), dst)
        else:
            shutil.copy2(src, dst)

    # Also copy `.cargo/` if present and gitignored.
    cargo_dir = repo / ".cargo"
    if cargo_dir.is_dir() and not (probe_repo / ".cargo").exists():
        shutil.copytree(cargo_dir, probe_repo / ".cargo", symlinks=True)

    return probe_repo


def _resolve_repo_rel(
    probe_repo: Path, workspace_root: Path, file_name: str
) -> str | None:
    """Maps a compiler-reported file path back to a repo-relative POSIX path, or None if outside."""
    p = Path(file_name)
    full = p if p.is_absolute() else (workspace_root / p)
    try:
        rel = full.resolve().relative_to(probe_repo.resolve()).as_posix()
    except ValueError:
        return None
    if rel.startswith("../") or rel == "..":
        return None
    return rel


def parse_cargo_json_diagnostics(
    stdout: str, probe_repo: Path, workspace_root: Path
) -> tuple[list[dict], list[dict]]:
    """Parses `cargo check --message-format=json` stdout into `(probe_hits, errors)`."""
    probe_hits: list[dict] = []
    errors: list[dict] = []
    for line in stdout.splitlines():
        if not line.startswith("{"):
            continue
        try:
            rec = json.loads(line)
        except json.JSONDecodeError:
            continue
        if rec.get("reason") != "compiler-message":
            continue
        msg = rec["message"]
        level = msg.get("level")
        code = (msg.get("code") or {}).get("code")
        if level == "error":
            if code or "aborting due to" not in msg.get("message", ""):
                errors.append(msg)
            continue
        if level != "warning" or code != "deprecated":
            continue
        rendered = msg.get("rendered", "")
        if PROBE_NOTE not in rendered:
            continue
        m = DEPRECATED_FIELD_RE.search(msg.get("message", ""))
        if not m:
            continue
        struct_name = m.group("struct")
        field_name = m.group("field")
        if (struct_name, field_name) not in FIELD_META:
            continue
        primary = [s for s in msg.get("spans", []) if s.get("is_primary")]
        if not primary:
            continue
        span = primary[0]
        # Walk macro expansions until we land on user source inside the repository.
        while span.get("expansion") and (
            _resolve_repo_rel(probe_repo, workspace_root, span["file_name"]) is None
        ):
            span = span["expansion"]["span"]
        rel = _resolve_repo_rel(probe_repo, workspace_root, span["file_name"])
        if rel is None:
            continue
        probe_hits.append(
            {
                "file": rel,
                "struct": struct_name,
                "field": field_name,
                "byte_start": span["byte_start"],
                "byte_end": span["byte_end"],
                "line": span["line_start"],
                "col": span["column_start"],
            }
        )
    return probe_hits, errors


def _line_col_to_byte_offset(data: bytes, line_1: int, col_1: int) -> int:
    """Converts 1-based `(line, char_col)` to a UTF-8 byte offset in `data`."""
    lines = data.splitlines(keepends=True)
    if line_1 < 1 or line_1 > len(lines):
        return len(data)
    line_start_byte = sum(len(l) for l in lines[: line_1 - 1])
    line_str = lines[line_1 - 1].decode("utf-8", errors="replace")
    prefix = line_str[: max(0, col_1 - 1)]
    return line_start_byte + len(prefix.encode("utf-8"))


def parse_rustc_text_diagnostics(
    output: str, probe_repo: Path, workspace_root: Path
) -> list[dict]:
    """Parses rustc human-readable deprecation diagnostics (e.g. from `cargo kani --no-codegen`)."""
    probe_hits: list[dict] = []
    file_cache: dict[str, bytes] = {}
    lines = output.splitlines()
    i = 0
    n = len(lines)
    while i < n:
        hm = TEXT_WARNING_RE.match(lines[i])
        if not hm:
            i += 1
            continue
        # Collect the entire diagnostic block until the next top-level blank/header boundary.
        block_lines = [lines[i]]
        j = i + 1
        while j < n:
            ln = lines[j]
            if not ln.strip():
                # Peek ahead: rustc separates blocks by a blank line.
                break
            if (
                ln.startswith("warning:")
                or ln.startswith("error:")
                or ln.startswith("error[")
            ):
                break
            block_lines.append(ln)
            j += 1
        i = j + 1 if j < n and not lines[j].strip() else j

        block_text = "\n".join(block_lines)
        if PROBE_NOTE not in block_text:
            continue
        struct_name = hm.group("struct")
        field_name = hm.group("field")
        if (struct_name, field_name) not in FIELD_META:
            continue

        loc_idx = -1
        loc_m = None
        for idx, bl in enumerate(block_lines):
            lm = TEXT_LOC_RE.match(bl)
            if lm:
                loc_idx = idx
                loc_m = lm
                break
        if loc_m is None:
            continue

        rel = _resolve_repo_rel(probe_repo, workspace_root, loc_m.group("file"))
        if rel is None:
            continue
        file_path = probe_repo / rel
        if not file_path.is_file():
            continue
        data = file_cache.get(rel)
        if data is None:
            data = file_path.read_bytes()
            file_cache[rel] = data

        line_num = int(loc_m.group("line"))
        col_num = int(loc_m.group("col"))
        byte_start = _line_col_to_byte_offset(data, line_num, col_num)
        byte_end = byte_start

        # Determine exact `byte_end` from the single-line `^^^` or multi-line `|___^` underline.
        last_code_num: int | None = None
        for bl in block_lines[loc_idx + 1 :]:
            cm = TEXT_CODE_LINE_RE.match(bl)
            if cm:
                last_code_num = int(cm.group("num"))
                continue
            um = TEXT_CARET_LINE_RE.match(bl)
            if um and "^" in um.group("rest"):
                rest = um.group("rest")
                if rest.startswith(" |") or rest.startswith("|"):
                    # Multi-line span: ` | |____^` (content starts after ` | ` or `| `).
                    bar_pos = rest.find("|")
                    caret_pos = rest.find("^", bar_pos + 1)
                    if last_code_num is not None and caret_pos > bar_pos:
                        # Rustc pads multiline spans with `| ` (2 columns) before source col 1.
                        end_col = max(1, caret_pos - bar_pos)
                        byte_end = _line_col_to_byte_offset(
                            data, last_code_num, end_col + 1
                        )
                        break
                else:
                    # Single-line span: `   ^^^^^^^` aligned under `line_num`.
                    carets = re.search(r"\^+", rest)
                    if carets:
                        span_chars = len(carets.group(0))
                        byte_end = _line_col_to_byte_offset(
                            data, line_num, col_num + span_chars
                        )
                        break

        if byte_end <= byte_start:
            # Conservative fallback: extend to end of field identifier or line.
            field_b = field_name.encode("ascii")
            nl = data.find(b"\n", byte_start)
            line_end = len(data) if nl < 0 else nl
            if data[byte_start : byte_start + len(field_b)] == field_b:
                byte_end = byte_start + len(field_b)
            else:
                byte_end = line_end

        probe_hits.append(
            {
                "file": rel,
                "struct": struct_name,
                "field": field_name,
                "byte_start": byte_start,
                "byte_end": byte_end,
                "line": line_num,
                "col": col_num,
            }
        )
    return probe_hits


def discover_fuzz_workspaces(probe_repo: Path) -> list[Path]:
    """Returns standalone fuzz workspace manifests (e.g. `fuzz/Cargo.toml`)."""
    manifests: list[Path] = []
    root_fuzz = probe_repo / "fuzz/Cargo.toml"
    if root_fuzz.is_file():
        manifests.append(root_fuzz)
    for extra in sorted(probe_repo.glob("crates/*/fuzz/Cargo.toml")):
        try:
            doc = tomllib.loads(extra.read_text(encoding="utf-8"))
        except (OSError, ValueError):
            continue
        pkg_ws = (doc.get("package") or {}).get("workspace")
        if pkg_ws:
            resolved_ws = (extra.parent / pkg_ws / "Cargo.toml").resolve()
            if any(resolved_ws == m.resolve() for m in manifests):
                continue
        manifests.append(extra)
    return manifests


def discover_kani_crates(probe_repo: Path) -> list[str]:
    """Returns workspace crate names whose source tree contains `cfg(kani)`."""
    found: list[str] = []
    crates_dir = probe_repo / "crates"
    if not crates_dir.is_dir():
        return found
    for manifest in sorted(crates_dir.glob("*/Cargo.toml")):
        src_dir = manifest.parent / "src"
        if not src_dir.is_dir():
            continue
        has_kani = False
        for rs in src_dir.rglob("*.rs"):
            try:
                if "cfg(kani)" in rs.read_text(encoding="utf-8", errors="ignore"):
                    has_kani = True
                    break
            except OSError:
                continue
        if not has_kani:
            continue
        try:
            doc = tomllib.loads(manifest.read_text(encoding="utf-8"))
            name = (doc.get("package") or {}).get("name")
            if isinstance(name, str):
                found.append(name)
        except (OSError, ValueError):
            continue
    return found


def cargo_command(
    extra_features: bool,
    cargo_prefix: list[str],
    target_dir: Path,
    manifest_path: Path | None = None,
) -> list[str]:
    cmd = [*cargo_prefix, "cargo", "check", "--offline"]
    if manifest_path is not None:
        cmd.extend(["--manifest-path", str(manifest_path)])
    cmd.extend(
        [
            "--workspace",
            "--all-targets",
            "--keep-going",
            "--message-format=json",
            "--target-dir",
            str(target_dir),
        ]
    )
    if extra_features and manifest_path is None:
        cmd.extend(["--features", ",".join(CHECK_FEATURES)])
    return cmd


def kani_check_command(
    crate: str, cargo_prefix: list[str], target_dir: Path
) -> list[str]:
    cmd = [
        *cargo_prefix,
        "cargo",
        "kani",
        "-Z",
        "unstable-options",
        "-Z",
        "stubbing",
        "--no-codegen",
        "--lib",
        "--tests",
        "-p",
        crate,
        "--target-dir",
        str(target_dir),
    ]
    features = KANI_CRATE_FEATURES.get(crate, ())
    if features:
        cmd.extend(["--features", ",".join(features)])
    return cmd


def verify_positive_control(probe_hits: list[dict]) -> list[tuple[str, str]]:
    """Returns any of the 47 tracked `(Struct, field)` pairs that had 0 hits in `own.rs`."""
    seen = {
        (h["struct"], h["field"]) for h in probe_hits if h.get("file") == OWN_REL
    }
    return sorted(set(FIELD_META) - seen)


def run_probe(
    repo: Path,
    extra_features: bool,
    cargo_prefix: list[str],
    *,
    check_fuzz: bool = True,
    check_kani: bool = True,
) -> tuple[int, list[dict], list[dict], dict[str, list[dict]]]:
    """Runs compiler probes in an isolated temporary copy of `repo`.

    Returns `(returncode, all_hits, errors, hits_by_pass)`. Tracked files in
    `repo` are never modified on disk.
    """
    old_handlers: dict[int, object] = {}
    for sig in (signal.SIGINT, signal.SIGTERM, signal.SIGHUP):
        old_handlers[sig] = signal.getsignal(sig)

        def _handle(signum: int, _frame: object) -> None:
            raise SystemExit(128 + signum)

        signal.signal(sig, _handle)

    all_hits: list[dict] = []
    errors: list[dict] = []
    hits_by_pass: dict[str, list[dict]] = {}
    overall_rc = 0

    try:
        with tempfile.TemporaryDirectory(prefix="dotaoss-access-probe-") as td:
            tmp_root = Path(td)
            probe_repo = prepare_probe_workspace(repo, tmp_root)

            # Pass 1: Main workspace.
            ws_cmd = cargo_command(
                extra_features, cargo_prefix, tmp_root / "target-workspace"
            )
            ws_proc = subprocess.run(
                ws_cmd,
                cwd=probe_repo,
                capture_output=True,
                text=True,
                check=False,
            )
            ws_hits, ws_errors = parse_cargo_json_diagnostics(
                ws_proc.stdout, probe_repo, probe_repo
            )
            if ws_proc.returncode != 0 and not ws_errors and ws_proc.stderr.strip():
                ws_errors.append({"message": ws_proc.stderr.strip()})
            if ws_proc.returncode != 0:
                overall_rc = ws_proc.returncode
            hits_by_pass["workspace"] = ws_hits
            all_hits.extend(ws_hits)
            errors.extend(ws_errors)

            # Pass 2: Standalone fuzz workspaces (`fuzz/Cargo.toml`, including `crates/dotaoss_lua/fuzz`).
            if check_fuzz:
                fuzz_hits_total: list[dict] = []
                for idx, manifest in enumerate(discover_fuzz_workspaces(probe_repo)):
                    f_cmd = cargo_command(
                        False,
                        cargo_prefix,
                        tmp_root / f"target-fuzz-{idx}",
                        manifest_path=manifest,
                    )
                    f_proc = subprocess.run(
                        f_cmd,
                        cwd=probe_repo,
                        capture_output=True,
                        text=True,
                        check=False,
                    )
                    f_hits, f_errors = parse_cargo_json_diagnostics(
                        f_proc.stdout, probe_repo, manifest.parent
                    )
                    if (
                        f_proc.returncode != 0
                        and not f_errors
                        and f_proc.stderr.strip()
                    ):
                        f_errors.append(
                            {
                                "message": f"fuzz check ({manifest.relative_to(probe_repo)}): {f_proc.stderr.strip()}"
                            }
                        )
                    if f_proc.returncode != 0:
                        overall_rc = overall_rc or f_proc.returncode
                    fuzz_hits_total.extend(f_hits)
                    errors.extend(f_errors)
                hits_by_pass["fuzz"] = fuzz_hits_total
                all_hits.extend(fuzz_hits_total)

            # Pass 3: `cfg(kani)` proof modules via `cargo kani --no-codegen`.
            if check_kani:
                kani_crates = discover_kani_crates(probe_repo)
                kani_hits_total: list[dict] = []
                if kani_crates:
                    if shutil.which("cargo-kani") is None:
                        overall_rc = overall_rc or 1
                        errors.append(
                            {
                                "message": (
                                    f"cargo-kani not found on PATH; cannot check cfg(kani) "
                                    f"crates ({', '.join(kani_crates)})"
                                )
                            }
                        )
                    else:
                        kani_env = {
                            k: v
                            for k, v in os.environ.items()
                            if not CALLERS_RUSTFLAGS.fullmatch(k)
                        }
                        kani_env["CARGO_TERM_COLOR"] = "never"
                        kani_target = tmp_root / "target-kani"
                        for crate in kani_crates:
                            k_cmd = kani_check_command(crate, cargo_prefix, kani_target)
                            k_proc = subprocess.run(
                                k_cmd,
                                cwd=probe_repo,
                                env=kani_env,
                                capture_output=True,
                                text=True,
                                check=False,
                            )
                            combined = k_proc.stdout + "\n" + k_proc.stderr
                            k_hits = parse_rustc_text_diagnostics(
                                combined, probe_repo, probe_repo
                            )
                            kani_hits_total.extend(k_hits)
                            if k_proc.returncode != 0:
                                overall_rc = overall_rc or k_proc.returncode
                                tail = "\n".join(combined.splitlines()[-25:])
                                errors.append(
                                    {
                                        "message": f"cargo kani --no-codegen failed for {crate} (rc={k_proc.returncode}):\n{tail}"
                                    }
                                )
                hits_by_pass["kani"] = kani_hits_total
                all_hits.extend(kani_hits_total)
    finally:
        for sig, handler in old_handlers.items():
            signal.signal(sig, handler)

    return overall_rc, all_hits, errors, hits_by_pass


def classify_hits(
    repo: Path, probe_hits: list[dict]
) -> tuple[list[dict], list[dict]]:
    """Splits compiler hits into `(direct_accesses_or_patterns, construction_literals)`."""
    seen: set[tuple[str, int, int, str, str]] = set()
    cache: dict[str, bytes] = {}
    tok_cache: dict[str, tuple[list[tuple[str, int, int]], dict[int, int]]] = {}
    direct: list[dict] = []
    literals: list[dict] = []

    for hit in probe_hits:
        rel = hit["file"]
        if rel in (OWN_REL, VIEW_REL):
            continue
        if rel.startswith("../") or rel == ".." or os.path.isabs(rel):
            continue
        file_path = repo / rel
        if not file_path.is_file():
            continue
        key = (rel, hit["byte_start"], hit["byte_end"], hit["struct"], hit["field"])
        if key in seen:
            continue
        seen.add(key)
        data = cache.get(rel)
        if data is None:
            data = file_path.read_bytes()
            cache[rel] = data
        x, y = hit["byte_start"], hit["byte_end"]
        field_bytes = hit["field"].encode("ascii")
        span_bytes = data[x:y]

        # Struct literal initializer (`field: expr` / `field`) OR struct pattern (`field` / `field: pat`).
        # Check this BEFORE member access so `mana_cost: def.mana_cost` is recognized as a struct literal.
        if span_bytes.startswith(field_bytes) and (
            len(span_bytes) == len(field_bytes)
            or re.match(rb"^\s*:", span_bytes[len(field_bytes) :])
        ):
            is_member, _ = is_direct_member_access(data, x)
            if not is_member:
                cached_tok = tok_cache.get(rel)
                if cached_tok is None:
                    toks = lex_rust(data)
                    cached_tok = (toks, match_delimiters(toks, data))
                    tok_cache[rel] = cached_tok
                toks, matching = cached_tok
                if is_struct_pattern_in_tokens(toks, matching, data, x, y):
                    direct.append(
                        {
                            **hit,
                            "recv_start": x,
                            "field_start": x,
                            "field_end": y,
                            "dot_idx": -1,
                            "macro_span": True,
                            "kind": "pattern",
                        }
                    )
                else:
                    literals.append(hit)
                continue

        # Member access: rustc's deprecated span covers `<receiver>.<field>` (or `<field>` after `.`).
        if span_bytes.endswith(field_bytes):
            field_start = y - len(field_bytes)
            is_member, dot_idx = is_direct_member_access(data, field_start)
            if is_member and field_start >= x:
                recv_start = (
                    x
                    if field_start > x
                    else receiver_start_before_dot(data, dot_idx)
                )
                direct.append(
                    {
                        **hit,
                        "recv_start": recv_start,
                        "field_start": field_start,
                        "field_end": y,
                        "dot_idx": dot_idx,
                        "macro_span": False,
                        "kind": "member",
                    }
                )
                continue

        # Anything else (e.g. a field accessed inside a macro expansion): report as direct so
        # `--check` never silently overlooks an unmigrated access.
        direct.append(
            {
                **hit,
                "recv_start": x,
                "field_start": x,
                "field_end": y,
                "dot_idx": -1,
                "macro_span": True,
                "kind": "macro",
            }
        )
    return direct, literals


def rewrite_file(
    data: bytes, hits: list[dict]
) -> tuple[bytes, collections.Counter[str], list[str]]:
    """Rewrites direct `.field` accesses in one file from right to left."""
    counts: collections.Counter[str] = collections.Counter()
    notes: list[str] = []
    by_span = {(h["field_start"], h["field_end"]): h for h in hits}
    for (x, y), h in sorted(by_span.items(), reverse=True):
        field = h["field"]
        struct_name = h["struct"]
        kind, mut_accessor = FIELD_META[(struct_name, field)]
        field_bytes = field.encode("ascii")
        if h.get("kind") == "pattern":
            counts["skipped_pattern"] += 1
            notes.append(
                f"{h['file']}:{h['line']}: struct destructuring pattern for {struct_name}.{field} requires manual rewrite"
            )
            continue
        if h.get("macro_span") or data[x:y] != field_bytes:
            counts["skipped_macro"] += 1
            notes.append(
                f"{h['file']}:{h['line']}: macro span for {struct_name}.{field}"
            )
            continue
        recv_start = h["recv_start"]
        before_recv = data[max(0, recv_start - 16) : recv_start]
        tail = data[y : min(len(data), y + 80)].decode("utf-8", errors="replace")

        # 0. Compound assignment (`+=`, `-=`, `*=`, ...): report cleanly instead of emitting broken code.
        compound_m = COMPOUND_ASSIGN_RE.match(tail)
        if compound_m:
            counts["skipped_compound_assign"] += 1
            notes.append(
                f"{h['file']}:{h['line']}: compound assignment ({compound_m.group(0).strip()}) "
                f"on {struct_name}.{field} requires manual rewrite"
            )
            continue

        # 1. Direct assignment: `expr.field = rhs` (reject `==` and `=>`).
        eq_m = re.match(r"^(\s*=(?![=>])\s*)", tail)
        if eq_m:
            eq_end = y + eq_m.end()
            rhs_end = find_assignment_rhs_end(data, eq_end)
            if rhs_end is None:
                counts["skipped_assign"] += 1
                notes.append(
                    f"{h['file']}:{h['line']}: could not find RHS end for {struct_name}.{field}"
                )
                continue
            rhs = data[eq_end:rhs_end].rstrip()
            trailing_ws = data[eq_end + len(rhs) : rhs_end]
            replacement = (
                f"set_{field}(".encode("ascii") + rhs + b")" + trailing_ws
            )
            data = data[:x] + replacement + data[rhs_end:]
            counts["write_set"] += 1
            continue

        # 2. Mutable borrow `&mut expr.field` (or `&mut expr.field[...]`).
        mut_borrow_m = re.search(rb"&mut\s+$", before_recv)
        if mut_borrow_m:
            if not mut_accessor:
                counts["skipped_mut_borrow"] += 1
                notes.append(
                    f"{h['file']}:{h['line']}: &mut borrow on {struct_name}.{field} requires manual rewrite"
                )
                continue
            if re.match(r"^\s*[\.\[]", tail):
                data = data[:x] + f"{mut_accessor}()".encode("ascii") + data[y:]
                counts["write_mut_inner"] += 1
            else:
                amp_pos = recv_start - (len(before_recv) - mut_borrow_m.start())
                data = (
                    data[:amp_pos]
                    + data[recv_start:x]
                    + f"{mut_accessor}()".encode("ascii")
                    + data[y:]
                )
                counts["write_mut_borrow"] += 1
            continue

        # 3. Mutating method call on field: `expr.field.push(...)`, `.take()`, `.as_mut()`, etc.
        if MUTATING_METHOD_RE.match(tail):
            if not mut_accessor:
                counts["skipped_mut_method"] += 1
                notes.append(
                    f"{h['file']}:{h['line']}: mut method on {struct_name}.{field} requires manual rewrite"
                )
                continue
            data = data[:x] + f"{mut_accessor}()".encode("ascii") + data[y:]
            counts["write_mut_method"] += 1
            continue

        # 4. Read access.
        ref_borrow_m = re.search(rb"(?<![&])&\s*$", before_recv)
        if kind in ("slice", "opt_ref", "opt_slice"):
            if kind == "opt_ref":
                as_ref_m = re.match(r"^\s*\.as_ref\(\s*\)", tail)
                clone_m = re.match(r"^\s*\.clone\(\s*\)", tail)
                if as_ref_m:
                    data = (
                        data[:x]
                        + f"{field}()".encode("ascii")
                        + data[y + as_ref_m.end() :]
                    )
                    counts["read_opt_ref_drop_as_ref"] += 1
                    continue
                if clone_m:
                    data = (
                        data[:x]
                        + f"{field}().cloned()".encode("ascii")
                        + data[y + clone_m.end() :]
                    )
                    counts["read_opt_ref_cloned"] += 1
                    continue
            elif kind == "opt_slice":
                as_deref_m = re.match(r"^\s*\.(?:as_deref|as_ref)\(\s*\)", tail)
                iter_flat_m = re.match(r"^\s*\.iter\(\s*\)\.flatten\(\s*\)", tail)
                clone_m = re.match(r"^\s*\.clone\(\s*\)", tail)
                if as_deref_m:
                    data = (
                        data[:x]
                        + f"{field}()".encode("ascii")
                        + data[y + as_deref_m.end() :]
                    )
                    counts["read_opt_slice_drop_as_deref"] += 1
                    continue
                if iter_flat_m:
                    data = (
                        data[:x]
                        + f"{field}().into_iter().flatten()".encode("ascii")
                        + data[y + iter_flat_m.end() :]
                    )
                    counts["read_opt_slice_into_iter"] += 1
                    continue
                if clone_m:
                    data = (
                        data[:x]
                        + f"{field}().map(<[_]>::to_vec)".encode("ascii")
                        + data[y + clone_m.end() :]
                    )
                    counts["read_opt_slice_clone"] += 1
                    continue

            if ref_borrow_m and not re.match(r"^\s*[\.\[]", tail):
                amp_pos = recv_start - (len(before_recv) - ref_borrow_m.start())
                data = (
                    data[:amp_pos]
                    + data[recv_start:x]
                    + f"{field}()".encode("ascii")
                    + data[y:]
                )
                counts["read_drop_amp"] += 1
                continue

        # Standard read: `expr.field` -> `expr.field()`.
        data = data[:y] + b"()" + data[y:]
        counts["read"] += 1

    return data, counts, notes


def check_probe_positive_control(
    hits_by_pass: dict[str, list[dict]],
) -> list[str]:
    """Validates that the deprecation probe fired for all 47 fields in `own.rs`."""
    failures: list[str] = []
    ws_missing = verify_positive_control(hits_by_pass.get("workspace", []))
    if ws_missing:
        names = ", ".join(f"{st}.{f}" for st, f in ws_missing[:10])
        suffix = f" (+{len(ws_missing) - 10} more)" if len(ws_missing) > 10 else ""
        failures.append(
            f"positive control failed (workspace): {len(ws_missing)}/{len(FIELDS)} "
            f"tracked field(s) produced 0 probe hits in {OWN_REL}: {names}{suffix}"
        )
    if "kani" in hits_by_pass and hits_by_pass["kani"] is not None:
        # When `dotaoss_proto` is checked by Kani, its own.rs must also emit all 47 probe hits.
        kani_missing = verify_positive_control(hits_by_pass["kani"])
        if kani_missing and (hits_by_pass["kani"] or not ws_missing):
            names = ", ".join(f"{st}.{f}" for st, f in kani_missing[:10])
            suffix = (
                f" (+{len(kani_missing) - 10} more)"
                if len(kani_missing) > 10
                else ""
            )
            failures.append(
                f"positive control failed (kani): {len(kani_missing)}/{len(FIELDS)} "
                f"tracked field(s) produced 0 probe hits in {OWN_REL}: {names}{suffix}"
            )
    return failures


def cmd_check(repo: Path, extra_features: bool, cargo_prefix: list[str]) -> int:
    view_src = (repo / VIEW_REL).read_text(encoding="utf-8")
    if is_grouped_layout(view_src):
        problems = verify_grouped(view_src)
        if problems:
            for msg in problems:
                print(f"access-check: FAILED — {msg}", file=sys.stderr)
            return 1
        print(
            f"ACCESS-CHECK-OK: all {len(FIELDS)} legacy fields removed from top-level views "
            f"and encapsulated behind `own: Option<Own*View>` / `action` / derived helpers"
        )
        return 0

    started = time.time()
    rc, hits, errors, hits_by_pass = run_probe(repo, extra_features, cargo_prefix)
    direct, literals = classify_hits(repo, hits)
    elapsed = time.time() - started

    if rc != 0 or errors:
        print(
            f"access-check: compiler probe failed (rc={rc}, errors={len(errors)}) in {elapsed:.1f}s",
            file=sys.stderr,
        )
        for err in errors[:20]:
            print(f"  error: {err.get('message', '')}", file=sys.stderr)
        return 1

    control_failures = check_probe_positive_control(hits_by_pass)
    if control_failures:
        for msg in control_failures:
            print(f"access-check: FAILED — {msg}", file=sys.stderr)
        return 1

    if direct:
        print(
            f"access-check: FAILED — {len(direct)} direct field access/pattern site(s) remain "
            f"(outside view construction literals; {len(literals)} view construction sites) "
            f"in {elapsed:.1f}s",
            file=sys.stderr,
        )
        for h in sorted(direct, key=lambda x: (x["file"], x["line"], x["col"])):
            tag = f" [{h['kind']}]" if h.get("kind") and h["kind"] != "member" else ""
            print(
                f"  {h['file']}:{h['line']}:{h['col']}: {h['struct']}.{h['field']}{tag}",
                file=sys.stderr,
            )
        return 1

    print(
        f"ACCESS-CHECK-OK: 0 direct accesses remain across {len(FIELDS)} fields "
        f"({len(literals)} view construction sites; workspace + fuzz + kani) in {elapsed:.1f}s"
    )
    return 0


def cmd_apply(repo: Path, extra_features: bool, cargo_prefix: list[str]) -> int:
    started = time.time()
    rc, hits, errors, hits_by_pass = run_probe(repo, extra_features, cargo_prefix)
    if rc != 0 or errors:
        print(
            f"access-apply: baseline compiler probe failed (rc={rc}, errors={len(errors)})",
            file=sys.stderr,
        )
        for err in errors[:20]:
            print(f"  error: {err.get('message', '')}", file=sys.stderr)
        return 1

    control_failures = check_probe_positive_control(hits_by_pass)
    if control_failures:
        for msg in control_failures:
            print(f"access-apply: FAILED — {msg}", file=sys.stderr)
        return 1

    direct, literals = classify_hits(repo, hits)
    by_file: dict[str, list[dict]] = collections.defaultdict(list)
    for h in direct:
        by_file[h["file"]].append(h)

    total_counts: collections.Counter[str] = collections.Counter()
    all_notes: list[str] = []
    for rel, file_hits in sorted(by_file.items()):
        path = repo / rel
        original = path.read_bytes()
        updated, counts, notes = rewrite_file(original, file_hits)
        if updated != original:
            path.write_bytes(updated)
        total_counts += counts
        all_notes.extend(notes)

    elapsed = time.time() - started
    print(
        f"access-apply: rewrote {len(by_file)} files, {len(direct)} direct sites "
        f"({len(literals)} view construction sites untouched) in {elapsed:.1f}s"
    )
    print(f"  breakdown: {dict(total_counts)}")
    if all_notes:
        print(f"  notes ({len(all_notes)}):")
        for note in all_notes[:30]:
            print(f"    {note}")
    return 0


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(
        description="Migrate or verify protocol view field accessors."
    )
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument(
        "--check",
        action="store_true",
        help="Verify zero direct accesses or destructuring patterns remain outside view construction.",
    )
    mode.add_argument(
        "--apply",
        action="store_true",
        help="Rewrite direct field reads and writes to accessor/mutator methods.",
    )
    mode.add_argument(
        "--list-fields",
        action="store_true",
        help="Print all 47 tracked Struct.field entries and exit.",
    )
    parser.add_argument(
        "--repo",
        type=Path,
        default=ROOT,
        help="Repository root (defaults to the workspace containing this script).",
    )
    parser.add_argument(
        "--no-extra-features",
        action="store_true",
        help="Run cargo check with default workspace features only.",
    )
    parser.add_argument(
        "--cargo-prefix",
        default="",
        help="Optional command prefix before `cargo`.",
    )
    args = parser.parse_args(argv)

    if args.list_fields:
        for st, f, kind, mut_accessor in FIELDS:
            print(f"{st}.{f}\t{kind}\t{mut_accessor or 'set'}")
        return 0

    prefix = shlex.split(args.cargo_prefix) if args.cargo_prefix.strip() else []
    repo = args.repo.resolve()
    if args.check:
        return cmd_check(repo, not args.no_extra_features, prefix)
    return cmd_apply(repo, not args.no_extra_features, prefix)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
