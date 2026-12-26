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
    Temporarily marks the 47 fields in `crates/dotaoss_proto/src/view.rs` with
    `#[deprecated(note = "dotaoss-access-probe")]`, runs `cargo check` across
    the workspace in JSON diagnostic mode, restores `view.rs` unconditionally,
    and inspects every compiler-reported reference to those fields.

    Struct literal initializers and struct patterns (view construction and
    destructuring) are distinguished from direct `.field` reads/writes/mut
    borrows. `--check` exits 0 iff zero direct `.field` accesses remain outside
    `crates/dotaoss_proto/src/own.rs`.
"""

from __future__ import annotations

import argparse
import collections
import json
import os
import re
import shlex
import signal
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
VIEW_PATH = ROOT / "crates/dotaoss_proto/src/view.rs"
OWN_REL = "crates/dotaoss_proto/src/own.rs"
VIEW_REL = "crates/dotaoss_proto/src/view.rs"
PROBE_NOTE = "dotaoss-access-probe"

# (StructName, field_name, getter_kind, has_mut)
# getter_kind:
#   "copy"      -> returns T by value
#   "slice"     -> returns &[Elem]
#   "opt_ref"   -> returns Option<&Inner>
#   "opt_slice" -> returns Option<&[Elem]>
FIELDS: tuple[tuple[str, str, str, bool], ...] = (
    # AbilityView (8)
    ("AbilityView", "cooldown_left", "copy", False),
    ("AbilityView", "mana_cost", "copy", False),
    ("AbilityView", "range", "copy", False),
    ("AbilityView", "learnable", "copy", False),
    ("AbilityView", "charges", "copy", False),
    ("AbilityView", "charge_restore_left", "copy", False),
    ("AbilityView", "visible", "copy", False),
    ("AbilityView", "enabled", "copy", False),
    # ItemView (8)
    ("ItemView", "cooldown_left", "copy", False),
    ("ItemView", "mute_left", "copy", False),
    ("ItemView", "mana_cost", "copy", False),
    ("ItemView", "range", "copy", False),
    ("ItemView", "selling", "copy", False),
    ("ItemView", "locked", "copy", False),
    ("ItemView", "disassembly", "copy", False),
    ("ItemView", "sell_price", "copy", False),
    # NeutralEquipmentView (3)
    ("NeutralEquipmentView", "cooldown_left", "copy", False),
    ("NeutralEquipmentView", "mana_cost", "copy", False),
    ("NeutralEquipmentView", "active", "copy", False),
    # UnitView (13)
    ("UnitView", "vision_radius", "copy", False),
    ("UnitView", "true_sight_radius", "copy", False),
    ("UnitView", "cast", "copy", False),
    ("UnitView", "queue", "slice", True),
    ("UnitView", "cast_rates", "copy", False),
    ("UnitView", "channel", "copy", False),
    ("UnitView", "action_phase", "copy", False),
    ("UnitView", "ability_layout_epoch", "copy", False),
    ("UnitView", "active_item", "copy", False),
    ("UnitView", "controllable_by", "copy", False),
    ("UnitView", "control_host", "copy", True),
    ("UnitView", "deny", "opt_ref", True),
    ("UnitView", "hidden_abilities", "slice", True),
    # PlayerView (15)
    ("PlayerView", "xp", "copy", False),
    ("PlayerView", "gold", "copy", False),
    ("PlayerView", "stash", "opt_slice", True),
    ("PlayerView", "kit", "opt_ref", True),
    ("PlayerView", "creep_score", "copy", False),
    ("PlayerView", "backpack", "copy", False),
    ("PlayerView", "buyback", "copy", False),
    ("PlayerView", "upgrades", "copy", False),
    ("PlayerView", "scepter_active", "copy", False),
    ("PlayerView", "current_net_worth", "copy", False),
    ("PlayerView", "courier_bag", "opt_slice", True),
    ("PlayerView", "courier_respawn_left", "copy", False),
    ("PlayerView", "reliable_gold", "copy", False),
    ("PlayerView", "death_time", "copy", False),
    ("PlayerView", "neutral_offer", "opt_ref", True),
)

FIELD_META: dict[tuple[str, str], tuple[str, bool]] = {
    (st, f): (kind, has_mut) for st, f, kind, has_mut in FIELDS
}

# Native workspace features covering all conditionally-compiled non-wasm modules.
CHECK_FEATURES = (
    "dotaoss_bot/cli",
    "dotaoss_bot_sdk/cli",
    "dotaoss_bot_sdk/test-support",
    "dotaoss_client/replay",
    "dotaoss_client/tokio",
    "dotaoss_client/websocket",
    "dotaoss_client/test-support",
    "dotaoss_lua/native",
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

DEPRECATED_FIELD_RE = re.compile(
    r"use of deprecated field `[^`]*::(?P<struct>\w+)::(?P<field>\w+)`"
)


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


def prev_significant_token(data: bytes, pos: int) -> tuple[bytes, int]:
    """Walks backwards past whitespace and `//` line comments before `pos`.

    Returns `(char_byte, index)` of the preceding non-trivia byte, or `(b"", -1)`.
    """
    i = pos - 1
    while i >= 0:
        # Skip whitespace.
        while i >= 0 and data[i] in b" \t\r\n":
            i -= 1
        if i < 0:
            return b"", -1
        # Check whether `i` sits inside a `//` line comment on its line.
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
        # Identifier / path segment.
        if re.match(rb"[A-Za-z0-9_]", ch):
            while i >= 0 and re.match(rb"[A-Za-z0-9_]", data[i : i + 1]):
                i -= 1
            # Continue left across `.` or `::`.
            prev_ch, prev_idx = prev_significant_token(data, i + 1)
            if prev_ch == b"." and (prev_idx == 0 or data[prev_idx - 1 : prev_idx] != b"."):
                i = prev_idx - 1
                continue
            if prev_ch == b":" and prev_idx > 0 and data[prev_idx - 1 : prev_idx] == b":":
                i = prev_idx - 2
                continue
            return i + 1
        return i + 1


def find_assignment_rhs_end(data: bytes, eq_end: int) -> int | None:
    """Scans from right after `=` to the end of the RHS expression."""
    depth = 0
    i = eq_end
    n = len(data)
    while i < n:
        c = data[i]
        # Line comment.
        if c == ord("/") and i + 1 < n and data[i + 1] == ord("/"):
            nl = data.find(b"\n", i)
            i = n if nl < 0 else nl + 1
            continue
        # Block comment.
        if c == ord("/") and i + 1 < n and data[i + 1] == ord("*"):
            end = data.find(b"*/", i + 2)
            if end < 0:
                return None
            i = end + 2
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
        if c in b"([{":
            depth += 1
        elif c in b")]}":
            if depth == 0:
                return i
            depth -= 1
        elif depth == 0 and c in b";,":
            return i
        i += 1
    return None


def cargo_command(extra_features: bool, cargo_prefix: list[str]) -> list[str]:
    cmd = [
        *cargo_prefix,
        "cargo",
        "check",
        "--offline",
        "--workspace",
        "--all-targets",
        "--keep-going",
        "--message-format=json",
    ]
    if extra_features:
        cmd.extend(["--features", ",".join(CHECK_FEATURES)])
    return cmd


def run_probe(
    repo: Path, extra_features: bool, cargo_prefix: list[str]
) -> tuple[int, list[dict], list[dict]]:
    """Temporarily adds `#[deprecated]` probe attributes to `view.rs` and runs `cargo check`."""
    view_file = repo / VIEW_REL
    original = view_file.read_bytes()
    probed = inject_probe_attributes(original.decode("utf-8")).encode("utf-8")

    restored = False

    def restore() -> None:
        nonlocal restored
        if not restored:
            view_file.write_bytes(original)
            restored = True

    old_sigint = signal.getsignal(signal.SIGINT)
    old_sigterm = signal.getsignal(signal.SIGTERM)

    def handle_signal(signum: int, _frame: object) -> None:
        restore()
        sys.exit(128 + signum)

    signal.signal(signal.SIGINT, handle_signal)
    signal.signal(signal.SIGTERM, handle_signal)
    try:
        view_file.write_bytes(probed)
        cmd = cargo_command(extra_features, cargo_prefix)
        proc = subprocess.run(
            cmd,
            cwd=repo,
            capture_output=True,
            text=True,
            check=False,
        )
    finally:
        restore()
        signal.signal(signal.SIGINT, old_sigint)
        signal.signal(signal.SIGTERM, old_sigterm)

    probe_hits: list[dict] = []
    errors: list[dict] = []
    for line in proc.stdout.splitlines():
        if not line.startswith("{"):
            continue
        rec = json.loads(line)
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
        # Prefer the user-source span inside the repository.
        while span.get("expansion") and not (
            span["file_name"].startswith("crates/")
            or span["file_name"].startswith(str(repo))
        ):
            span = span["expansion"]["span"]
        rel = os.path.relpath(
            repo / span["file_name"]
            if not os.path.isabs(span["file_name"])
            else Path(span["file_name"]),
            repo,
        ).replace(os.sep, "/")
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
    if proc.returncode != 0 and not errors and proc.stderr.strip():
        errors.append({"message": proc.stderr.strip()})
    return proc.returncode, probe_hits, errors


def classify_hits(
    repo: Path, probe_hits: list[dict]
) -> tuple[list[dict], list[dict]]:
    """Splits compiler hits into `(direct_accesses, literals_or_patterns)`."""
    seen: set[tuple[str, int, int, str, str]] = set()
    cache: dict[str, bytes] = {}
    direct: list[dict] = []
    structural: list[dict] = []

    for hit in probe_hits:
        rel = hit["file"]
        if rel in (OWN_REL, VIEW_REL):
            continue
        if not rel.startswith("crates/"):
            continue
        key = (rel, hit["byte_start"], hit["byte_end"], hit["struct"], hit["field"])
        if key in seen:
            continue
        seen.add(key)
        data = cache.get(rel)
        if data is None:
            data = (repo / rel).read_bytes()
            cache[rel] = data
        x, y = hit["byte_start"], hit["byte_end"]
        field_bytes = hit["field"].encode("ascii")
        span_bytes = data[x:y]

        # Struct literal initializer (`field: expr` / `field`) or struct pattern (`field` / `field: pat`).
        # Check this BEFORE member access so `mana_cost: def.mana_cost` is recognized as a struct literal.
        if span_bytes.startswith(field_bytes) and (
            len(span_bytes) == len(field_bytes)
            or re.match(rb"^\s*:", span_bytes[len(field_bytes) :])
        ):
            is_member, _ = is_direct_member_access(data, x)
            if not is_member:
                structural.append(hit)
                continue

        # Member access: rustc's deprecated span covers `<receiver>.<field>` (or `<field>` after `.`).
        if span_bytes.endswith(field_bytes):
            field_start = y - len(field_bytes)
            is_member, dot_idx = is_direct_member_access(data, field_start)
            if is_member and (field_start > x or field_start == x):
                recv_start = x if field_start > x else receiver_start_before_dot(data, dot_idx)
                direct.append(
                    {
                        **hit,
                        "recv_start": recv_start,
                        "field_start": field_start,
                        "field_end": y,
                        "dot_idx": dot_idx,
                        "macro_span": False,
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
            }
        )
    return direct, structural


def rewrite_file(
    data: bytes, hits: list[dict]
) -> tuple[bytes, collections.Counter[str], list[str]]:
    """Rewrites direct `.field` accesses in one file from right to left."""
    counts: collections.Counter[str] = collections.Counter()
    notes: list[str] = []
    # Deduplicate by field token span and process right-to-left.
    by_span = {(h["field_start"], h["field_end"]): h for h in hits}
    for (x, y), h in sorted(by_span.items(), reverse=True):
        field = h["field"]
        struct_name = h["struct"]
        kind, has_mut = FIELD_META[(struct_name, field)]
        field_bytes = field.encode("ascii")
        if h.get("macro_span") or data[x:y] != field_bytes:
            counts["skipped_macro"] += 1
            notes.append(f"{h['file']}:{h['line']}: macro span for {struct_name}.{field}")
            continue
        recv_start = h["recv_start"]
        before_recv = data[max(0, recv_start - 16) : recv_start]
        tail = data[y : min(len(data), y + 80)].decode("utf-8", errors="replace")

        # 1. Direct assignment: `expr.field = rhs`
        eq_m = re.match(r"^(\s*=\s*)(?!=)", tail)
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
            replacement = f"set_{field}(".encode("ascii") + rhs + b")" + trailing_ws
            data = data[:x] + replacement + data[rhs_end:]
            counts["write_set"] += 1
            continue

        # 2. Mutable borrow `&mut expr.field` (or `&mut expr.field[...]`).
        mut_borrow_m = re.search(rb"&mut\s+$", before_recv)
        if mut_borrow_m:
            if not has_mut:
                counts["skipped_mut_borrow"] += 1
                notes.append(
                    f"{h['file']}:{h['line']}: &mut borrow on {struct_name}.{field} without _mut()"
                )
                continue
            if re.match(r"^\s*[\.\[]", tail):
                # `&mut` applies to an inner projection/index, so keep `&mut`.
                data = data[:x] + f"{field}_mut()".encode("ascii") + data[y:]
                counts["write_mut_inner"] += 1
            else:
                # Remove `&mut ` before receiver and replace `field` with `field_mut()`.
                amp_pos = recv_start - (len(before_recv) - mut_borrow_m.start())
                data = (
                    data[:amp_pos]
                    + data[recv_start:x]
                    + f"{field}_mut()".encode("ascii")
                    + data[y:]
                )
                counts["write_mut_borrow"] += 1
            continue

        # 3. Mutating method call on field: `expr.field.push(...)`, `.take()`, `.as_mut()`, etc.
        if MUTATING_METHOD_RE.match(tail):
            if not has_mut:
                counts["skipped_mut_method"] += 1
                notes.append(
                    f"{h['file']}:{h['line']}: mut method on {struct_name}.{field} without _mut()"
                )
                continue
            data = data[:x] + f"{field}_mut()".encode("ascii") + data[y:]
            counts["write_mut_method"] += 1
            continue

        # 4. Read access.
        # Check for `&expr.field` where getter already returns a reference or Option<&T>.
        ref_borrow_m = re.search(rb"(?<![&])&\s*$", before_recv)
        if kind in ("slice", "opt_ref", "opt_slice"):
            # Handle `.as_ref()` / `.as_deref()` simplification for Option<&T> / Option<&[T]>.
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

            # If preceded by `&` and not chained/indexed, drop `&` (`if let Some(x) = &player.kit`).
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


def cmd_check(repo: Path, extra_features: bool, cargo_prefix: list[str]) -> int:
    started = time.time()
    rc, hits, errors = run_probe(repo, extra_features, cargo_prefix)
    direct, structural = classify_hits(repo, hits)
    elapsed = time.time() - started

    if rc != 0 or errors:
        print(
            f"access-check: cargo check failed (rc={rc}, errors={len(errors)}) in {elapsed:.1f}s",
            file=sys.stderr,
        )
        for err in errors[:20]:
            print(f"  error: {err.get('message', '')}", file=sys.stderr)
        return 1

    if direct:
        print(
            f"access-check: FAILED — {len(direct)} direct field access(es) remain "
            f"(outside view construction/patterns; {len(structural)} construction/pattern sites) "
            f"in {elapsed:.1f}s",
            file=sys.stderr,
        )
        for h in sorted(direct, key=lambda x: (x["file"], x["line"], x["col"])):
            print(
                f"  {h['file']}:{h['line']}:{h['col']}: {h['struct']}.{h['field']}",
                file=sys.stderr,
            )
        return 1

    print(
        f"ACCESS-CHECK-OK: 0 direct accesses remain across {len(FIELDS)} fields "
        f"({len(structural)} view construction/pattern sites) in {elapsed:.1f}s"
    )
    return 0


def cmd_apply(repo: Path, extra_features: bool, cargo_prefix: list[str]) -> int:
    started = time.time()
    rc, hits, errors = run_probe(repo, extra_features, cargo_prefix)
    if rc != 0 or errors:
        print(
            f"access-apply: baseline cargo check failed (rc={rc}, errors={len(errors)})",
            file=sys.stderr,
        )
        for err in errors[:20]:
            print(f"  error: {err.get('message', '')}", file=sys.stderr)
        return 1

    direct, structural = classify_hits(repo, hits)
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
        f"({len(structural)} construction/pattern sites untouched) in {elapsed:.1f}s"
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
        help="Verify zero direct accesses remain outside view construction/patterns.",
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
        default=os.environ.get("HEAVY", ""),
        help="Optional command prefix before `cargo` (defaults to $HEAVY).",
    )
    args = parser.parse_args(argv)

    if args.list_fields:
        for st, f, kind, has_mut in FIELDS:
            print(f"{st}.{f}\t{kind}\t{'mut' if has_mut else 'set'}")
        return 0

    prefix = shlex.split(args.cargo_prefix) if args.cargo_prefix.strip() else []
    repo = args.repo.resolve()
    if args.check:
        return cmd_check(repo, not args.no_extra_features, prefix)
    return cmd_apply(repo, not args.no_extra_features, prefix)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
