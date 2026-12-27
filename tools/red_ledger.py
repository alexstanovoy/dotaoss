#!/usr/bin/env python3
"""Parity RED ledger checker, wave un-ignorer, file-claim lock, and append-only registry gate.

Subcommands:
  check      Verify 1-to-1 bijection between `status=OPEN` rows in `tools/red_ledger.tsv` and
             `#[ignore = "pv3 RED: ..."]` tests across all of `crates/`, verify every `CLOSED`
             row resolves to a real non-ignored non-`should_panic` test, and validate
             `tools/valve_quirks.tsv` entries (`expect_dota_bug("<bug_id>", ...)` in test body).
  unignore   Remove `#[ignore = "pv3 RED: ..."]` lines for a lane's open rows (plus optional
             `--include-ids` and `--run-pending` passing contracts) and mark them `CLOSED`.
  claim      Acquire, list, or release per-file claims under `fcntl.flock` so parallel lanes never
             collide on unowned files.
  registries Verify that git diffs on append-only protocol registries only append new lines (never
             delete, renumber, duplicate, or modify existing entries) and match claimed IDs.
"""
from __future__ import annotations

import argparse
import csv
import fcntl
import os
import re
import subprocess
import sys
import tomllib
from dataclasses import dataclass
from pathlib import Path
from typing import Any, Callable

ROOT = Path(__file__).resolve().parent.parent
DEFAULT_LEDGER = ROOT / "tools" / "red_ledger.tsv"
DEFAULT_QUIRKS = ROOT / "tools" / "valve_quirks.tsv"

LEDGER_COLUMNS = [
    "id",
    "unit",
    "file:line",
    "test_fn",
    "initial_verdict",
    "synthesis_verdict",
    "final_verdict",
    "arch_or_dec_id",
    "wave_id",
    "engine_site",
    "evidence_kind",
    "status",
    "closed_by",
    "diagnosis",
]

VALID_STATUSES = {"OPEN", "CLOSED"}
VALID_VERDICTS = {
    "REAL_ARCH",
    "REAL_LOCAL",
    "DESIGN_DECISION",
    "DOTA_BUG_OR_QUIRK",
    "TEST_ARTIFACT_OR_FP",
}

APPEND_ONLY_REGISTRIES = (
    "crates/dotaoss_proto/registry/ids.txt",
    "crates/dotaoss_proto/registry/rust-names.txt",
    "crates/dotaoss_proto/registry/wire.txt",
)

_IGNORE_PV3_RE = re.compile(r'^\s*#\[[^\]]*\bignore\s*=\s*"pv3 RED:')
_FN_RE = re.compile(r"^\s*(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?fn\s+([A-Za-z_][A-Za-z0-9_]*)\s*\(")
_ATTR_OR_BLANK_RE = re.compile(r"^\s*(?:#\[|//|$)")
_SHOULD_PANIC_RE = re.compile(r"#\[(?:[^\]]*[\[(,\s:])?should_panic\b", re.S)
_ANY_IGNORE_RE = re.compile(r"#\[(?:[^\]]*[\[(,\s:])?ignore(?:\s*=|\s*[\]),])", re.S)
_IDS_ENTRY_RE = re.compile(r"^([a-z_]+)\s+(\d+)\b")
_WIRE_ENTRY_RE = re.compile(r"^(field|variant)\s+([A-Za-z0-9_:]+)\s+(\d+)\b")
_WIRE_NEWTYPE_RE = re.compile(r"^newtype\s+([A-Za-z0-9_:]+)\b")
_IDS_KINDS = frozenset({"hero", "ability", "item", "effect", "neutral", "unit", "reject"})
_TEST_OK_RE = re.compile(r"^test\s+([A-Za-z0-9_:]+)\s+\.\.\.\s+ok\s*$")


@dataclass(frozen=True)
class TestFnInfo:
    name: str
    fn_line: int
    attrs: str
    body: str
    has_ignore: bool
    has_should_panic: bool


def load_ledger(path: Path) -> list[dict[str, str]]:
    with path.open("r", encoding="utf-8", newline="") as fh:
        reader = csv.DictReader(fh, delimiter="\t")
        if reader.fieldnames != LEDGER_COLUMNS:
            raise ValueError(
                f"{path}: unexpected header {reader.fieldnames!r}, expected {LEDGER_COLUMNS!r}"
            )
        return [dict(row) for row in reader]


def save_ledger(path: Path, rows: list[dict[str, str]]) -> None:
    tmp = path.with_name(f".{path.name}.tmp")
    with tmp.open("w", encoding="utf-8", newline="") as fh:
        writer = csv.DictWriter(fh, fieldnames=LEDGER_COLUMNS, delimiter="\t", lineterminator="\n")
        writer.writeheader()
        for row in rows:
            writer.writerow({k: row[k] for k in LEDGER_COLUMNS})
    tmp.replace(path)


def _strip_rust_comments_keep_strings(text: str) -> str:
    """Strips `//` and nested `/* ... */` comments while preserving string literals and newlines."""
    out: list[str] = []
    i = 0
    n = len(text)
    while i < n:
        ch = text[i]
        if ch == "/" and i + 1 < n and text[i + 1] == "/":
            while i < n and text[i] != "\n":
                out.append(" ")
                i += 1
            continue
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
        if ch in ("r", "b") and (i == 0 or not (text[i - 1].isalnum() or text[i - 1] == "_")):
            j = i + 1 if ch == "r" else (i + 2 if i + 1 < n and text[i + 1] == "r" else -1)
            if j > 0:
                hashes = 0
                while j < n and text[j] == "#":
                    hashes += 1
                    j += 1
                if j < n and text[j] == '"':
                    end_delim = '"' + ("#" * hashes)
                    end = text.find(end_delim, j + 1)
                    if end == -1:
                        out.append(text[i:])
                        break
                    out.append(text[i : end + len(end_delim)])
                    i = end + len(end_delim)
                    continue
        if ch == '"':
            start = i
            i += 1
            while i < n:
                if text[i] == "\\" and i + 1 < n:
                    i += 2
                elif text[i] == '"':
                    i += 1
                    break
                else:
                    i += 1
            out.append(text[start:i])
            continue
        out.append(ch)
        i += 1
    return "".join(out)


def _extract_brace_body(text: str, open_brace_idx: int) -> str:
    """Extracts balanced `{ ... }` body starting at `open_brace_idx`, ignoring comments/strings."""
    i = open_brace_idx
    n = len(text)
    depth = 0
    while i < n:
        ch = text[i]
        if ch == "/" and i + 1 < n and text[i + 1] == "/":
            nl = text.find("\n", i)
            i = n if nl < 0 else nl + 1
            continue
        if ch == "/" and i + 1 < n and text[i + 1] == "*":
            cd = 1
            i += 2
            while i < n and cd > 0:
                if text[i] == "/" and i + 1 < n and text[i + 1] == "*":
                    cd += 1
                    i += 2
                elif text[i] == "*" and i + 1 < n and text[i + 1] == "/":
                    cd -= 1
                    i += 2
                else:
                    i += 1
            continue
        if ch in ("r", "b") and (i == 0 or not (text[i - 1].isalnum() or text[i - 1] == "_")):
            j = i + 1 if ch == "r" else (i + 2 if i + 1 < n and text[i + 1] == "r" else -1)
            if j > 0:
                hashes = 0
                while j < n and text[j] == "#":
                    hashes += 1
                    j += 1
                if j < n and text[j] == '"':
                    end_delim = '"' + ("#" * hashes)
                    end = text.find(end_delim, j + 1)
                    i = n if end < 0 else end + len(end_delim)
                    continue
        if ch == '"':
            i += 1
            while i < n:
                if text[i] == "\\" and i + 1 < n:
                    i += 2
                elif text[i] == '"':
                    i += 1
                    break
                else:
                    i += 1
            continue
        if ch == "'" and i + 1 < n:
            if text[i + 1] == "\\":
                end = text.find("'", i + 2)
                if end != -1 and end - i <= 12:
                    i = end + 1
                    continue
            elif i + 2 < n and text[i + 2] == "'":
                i += 3
                continue
        if ch == "{":
            depth += 1
        elif ch == "}":
            depth -= 1
            if depth == 0:
                return text[open_brace_idx : i + 1]
        i += 1
    return text[open_brace_idx:]


def extract_test_fn_info(text: str, fn_name: str) -> TestFnInfo | None:
    """Locates `fn <fn_name>(` and extracts its preceding outer attributes and balanced body."""
    lines = text.splitlines(keepends=True)
    fn_pat = re.compile(rf"^\s*(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?fn\s+{re.escape(fn_name)}\s*\(")
    offset = 0
    for lineno, line in enumerate(lines):
        if fn_pat.match(line):
            # Walk backwards across blank lines, comments (including `/// ...;`), and outer
            # attributes (single-line or multi-line `#[...]`). Stop at any preceding code line.
            attr_lines: list[str] = []
            k = lineno - 1
            in_multiline_attr = False
            in_block_comment = False
            while k >= 0:
                raw = lines[k]
                stripped = raw.strip()
                if in_block_comment:
                    if "/*" in stripped:
                        in_block_comment = False
                    k -= 1
                    continue
                if in_multiline_attr:
                    attr_lines.append(raw)
                    if "#[" in stripped:
                        in_multiline_attr = False
                    k -= 1
                    continue
                if not stripped or stripped.startswith("//"):
                    k -= 1
                    continue
                if stripped.endswith("*/"):
                    if "/*" not in stripped:
                        in_block_comment = True
                    k -= 1
                    continue
                if stripped.startswith("#["):
                    attr_lines.append(raw)
                    k -= 1
                    continue
                if stripped.endswith("]") and not stripped.startswith(("}", ";", "fn ", "let ", "return ")):
                    attr_lines.append(raw)
                    if "#[" not in stripped:
                        in_multiline_attr = True
                    k -= 1
                    continue
                break
            attrs = "".join(reversed(attr_lines))
            attrs_clean = _strip_rust_comments_keep_strings(attrs)
            brace_idx = text.find("{", offset)
            body = _extract_brace_body(text, brace_idx) if brace_idx != -1 else ""
            return TestFnInfo(
                name=fn_name,
                fn_line=lineno + 1,
                attrs=attrs_clean,
                body=body,
                has_ignore=bool(_ANY_IGNORE_RE.search(attrs_clean)),
                has_should_panic=bool(_SHOULD_PANIC_RE.search(attrs_clean)),
            )
        offset += len(line)
    return None


def scan_ignored_pv3_tests(root: Path) -> dict[tuple[str, str], int]:
    """Scans all of `crates/**/*.rs` for `#[ignore = "pv3 RED:` tests.

    Returns mapping `{(rel_file_path, fn_name): ignore_line_1based}`.
    """
    crates_dir = root / "crates"
    found: dict[tuple[str, str], int] = {}
    if not crates_dir.is_dir():
        return found

    for rs_path in sorted(crates_dir.rglob("*.rs")):
        rel = rs_path.relative_to(root).as_posix()
        lines = rs_path.read_text(encoding="utf-8").splitlines()
        i = 0
        n = len(lines)
        while i < n:
            if _IGNORE_PV3_RE.match(lines[i]):
                ignore_line = i + 1
                j = i + 1
                while j < n and not _FN_RE.match(lines[j]):
                    j += 1
                    if j - i > 20:
                        break
                if j < n:
                    m = _FN_RE.match(lines[j])
                    if m:
                        found[(rel, m.group(1))] = ignore_line
                        i = j + 1
                        continue
            i += 1
    return found


def check_quirks_registry(root: Path, quirks_path: Path) -> list[str]:
    problems: list[str] = []
    if not quirks_path.exists():
        return problems
    with quirks_path.open("r", encoding="utf-8", newline="") as fh:
        reader = csv.DictReader(fh, delimiter="\t")
        seen_ids: set[str] = set()
        for idx, row in enumerate(reader, start=2):
            bug_id = (row.get("bug_id") or "").strip()
            rel = (row.get("scenario_file") or "").strip()
            fn_name = (row.get("test_fn") or "").strip()
            if not bug_id or not rel or not fn_name:
                problems.append(f"{quirks_path.name}:{idx}: missing bug_id/scenario_file/test_fn")
                continue
            if bug_id in seen_ids:
                problems.append(f"{quirks_path.name}:{idx}: duplicate bug_id {bug_id!r}")
            seen_ids.add(bug_id)
            target = root / rel
            if not target.is_file():
                problems.append(f"{quirks_path.name}:{idx}: missing scenario file {rel}")
                continue
            text = target.read_text(encoding="utf-8")
            info = extract_test_fn_info(text, fn_name)
            if info is None:
                problems.append(f"{quirks_path.name}:{idx}: test fn {fn_name!r} not found in {rel}")
                continue
            if info.has_ignore:
                problems.append(f"{quirks_path.name}:{idx}: quirk test {fn_name} in {rel} is still #[ignore]d")
            if info.has_should_panic:
                problems.append(
                    f"{quirks_path.name}:{idx}: quirk test {fn_name} in {rel} must not use #[should_panic]"
                )
            body_code = _strip_rust_comments_keep_strings(info.body)
            bug_call_re = re.compile(rf'\bexpect_dota_bug\s*\(\s*"{re.escape(bug_id)}"', re.S)
            if not bug_call_re.search(body_code):
                problems.append(
                    f"{quirks_path.name}:{idx}: quirk test {fn_name} in {rel} must call "
                    f'expect_dota_bug("{bug_id}", ...) inside its body'
                )
    return problems


def cmd_check(root: Path, ledger_path: Path, quirks_path: Path) -> int:
    rows = load_ledger(ledger_path)
    problems: list[str] = []
    seen_ids: set[str] = set()
    open_keys: dict[tuple[str, str], dict[str, str]] = {}
    file_cache: dict[str, str] = {}
    closed_count = 0

    for idx, row in enumerate(rows, start=2):
        rid = row["id"].strip()
        if not rid:
            problems.append(f"ledger line {idx}: empty id")
            continue
        if rid in seen_ids:
            problems.append(f"ledger line {idx}: duplicate id {rid}")
        seen_ids.add(rid)

        status = row["status"].strip()
        if status not in VALID_STATUSES:
            problems.append(f"ledger {rid}: invalid status {status!r}")
        verdict = row["final_verdict"].strip()
        if verdict not in VALID_VERDICTS:
            problems.append(f"ledger {rid}: invalid final_verdict {verdict!r}")

        file_part = row["file:line"].split(":", 1)[0].strip()
        fn_name = row["test_fn"].strip()
        target_path = root / file_part
        if not target_path.is_file():
            problems.append(f"ledger {rid}: scenario file does not exist: {file_part}")
            continue

        if status == "OPEN":
            key = (file_part, fn_name)
            if key in open_keys:
                problems.append(f"ledger {rid}: duplicate OPEN entry for {file_part}::{fn_name}")
            open_keys[key] = row
        elif status == "CLOSED":
            closed_count += 1
            if not row["closed_by"].strip() or row["closed_by"].strip() == "-":
                problems.append(f"ledger {rid}: CLOSED row must record non-empty closed_by")
            text = file_cache.get(file_part)
            if text is None:
                text = target_path.read_text(encoding="utf-8")
                file_cache[file_part] = text
            info = extract_test_fn_info(text, fn_name)
            if info is None:
                problems.append(f"ledger {rid}: CLOSED test fn {fn_name!r} not found in {file_part}")
            else:
                if info.has_ignore:
                    problems.append(f"ledger {rid}: CLOSED test fn {fn_name!r} in {file_part} is still #[ignore]d")
                if info.has_should_panic:
                    problems.append(
                        f"ledger {rid}: CLOSED test fn {fn_name!r} in {file_part} must not use #[should_panic]"
                    )

    tree_ignored = scan_ignored_pv3_tests(root)
    tree_keys = set(tree_ignored)
    ledger_keys = set(open_keys)

    for file_part, fn_name in sorted(tree_keys - ledger_keys):
        line_no = tree_ignored[(file_part, fn_name)]
        problems.append(f"tree has #[ignore = \"pv3 RED:\"] not OPEN in ledger: {file_part}:{line_no}::{fn_name}")
    for file_part, fn_name in sorted(ledger_keys - tree_keys):
        rid = open_keys[(file_part, fn_name)]["id"]
        problems.append(f"ledger {rid} is OPEN but not #[ignore = \"pv3 RED:\"] in tree: {file_part}::{fn_name}")

    problems.extend(check_quirks_registry(root, quirks_path))

    if problems:
        for p in problems[:50]:
            print(f"red_ledger check: FAIL {p}", file=sys.stderr)
        if len(problems) > 50:
            print(f"red_ledger check: ... and {len(problems) - 50} more", file=sys.stderr)
        return 1

    print(
        f"red_ledger check: OK total={len(rows)} open={len(open_keys)} "
        f"closed={closed_count} tree_ignored={len(tree_keys)}"
    )
    return 0


def remove_ignore_for_tests(rs_path: Path, target_fns: set[str], *, dry_run: bool = False) -> set[str]:
    """Removes `#[ignore = "pv3 RED: ..."]` lines directly preceding `target_fns`."""
    lines = rs_path.read_text(encoding="utf-8").splitlines(keepends=True)
    remove_indices: set[int] = set()
    removed_fns: set[str] = set()

    i = 0
    n = len(lines)
    while i < n:
        if _IGNORE_PV3_RE.match(lines[i]):
            attr_end = i
            while attr_end < n and "]" not in lines[attr_end]:
                attr_end += 1
            j = attr_end + 1
            while j < n and _ATTR_OR_BLANK_RE.match(lines[j]):
                j += 1
            if j < n:
                m = _FN_RE.match(lines[j])
                if m and m.group(1) in target_fns:
                    for k in range(i, attr_end + 1):
                        remove_indices.add(k)
                    removed_fns.add(m.group(1))
                    i = j + 1
                    continue
        i += 1

    if remove_indices and not dry_run:
        new_text = "".join(line for idx, line in enumerate(lines) if idx not in remove_indices)
        rs_path.write_text(new_text, encoding="utf-8")
    return removed_fns


_HERO_KIT_RANGES: tuple[tuple[str, str, str], ...] = (
    ("heroes_k01", "abaddon", "bounty_hunter"),
    ("heroes_k02", "brewmaster", "dazzle"),
    ("heroes_k03", "death_prophet", "furion"),
    ("heroes_k04", "grimstroke", "kunkka"),
    ("heroes_k05", "largo", "mars"),
    ("heroes_k06", "medusa", "oracle"),
    ("heroes_k07", "pangolier", "ringmaster"),
    ("heroes_k08", "rubick", "spirit_breaker"),
    ("heroes_k09", "storm_spirit", "ursa"),
    ("heroes_k10", "vengefulspirit", "zeus"),
)


def _scenario_target_for_file(rel_file: str) -> str | None:
    """Maps a `dotaoss_scenarios/tests/...` file path to its Cargo integration test binary name."""
    prefix = "crates/dotaoss_scenarios/tests/"
    if not rel_file.startswith(prefix):
        return None
    sub = rel_file[len(prefix) :]
    if sub.startswith("heroes/"):
        hero_name = sub.split("/", 2)[1].removesuffix(".rs").lower()
        for target, first, last in _HERO_KIT_RANGES:
            if first <= hero_name <= last:
                return target
        return "heroes_k10"
    top = sub.split("/", 1)[0]
    if top in {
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
    }:
        return top
    return None


def load_scenario_targets_by_group(root: Path) -> dict[str, list[tuple[str, list[str]]]]:
    """Loads `dotaoss_scenarios` integration test targets and filters per group from `test_groups.toml`."""
    toml_path = root / "tools" / "test_groups.toml"
    if not toml_path.is_file():
        return {}
    data = tomllib.loads(toml_path.read_text(encoding="utf-8"))
    out: dict[str, list[tuple[str, list[str]]]] = {}
    for group in data.get("group", []):
        name = group.get("name")
        if not isinstance(name, str):
            continue
        entries: list[tuple[str, list[str]]] = []
        for spec in group.get("tests", []):
            if not isinstance(spec, dict):
                continue
            if spec.get("crate") != "dotaoss_scenarios":
                continue
            target = spec.get("target", "")
            if isinstance(target, str) and target.startswith("test:"):
                filters = [str(f) for f in spec.get("filters", [])]
                entries.append((target[len("test:") :], filters))
        if entries:
            out[name] = entries
    return out


def _expected_scenario_test_path(rel_file: str, fn_name: str) -> tuple[str, str] | None:
    """Computes `(full_path, mod_prefix)` for a test function inside `crates/dotaoss_scenarios/tests/`."""
    prefix = "crates/dotaoss_scenarios/tests/"
    if not rel_file.startswith(prefix):
        return None
    sub = rel_file[len(prefix) :]
    if "/" not in sub:
        return (fn_name, "")
    # Drop the top-level target folder (`heroes/`, `combat/`, `items/`, ...); hero shards mount
    # each hero directly at crate root via `#[path = "../heroes/<hero>..."]`.
    rest = sub.split("/", 1)[1]
    if rest.endswith(".rs"):
        rest = rest[:-3]
    if rest == "mod" or rest == "main":
        mod_path = ""
    elif rest.endswith("/mod"):
        mod_path = rest[: -len("/mod")].replace("/", "::")
    else:
        mod_path = rest.replace("/", "::")
    if not mod_path:
        return (fn_name, "")
    return (f"{mod_path}::{fn_name}", f"{mod_path}::")


def _libtest_path_matches(full_path: str, expected_full: str, mod_prefix: str, fn_name: str) -> bool:
    if full_path == expected_full:
        return True
    if mod_prefix and full_path.startswith(mod_prefix) and full_path.rsplit("::", 1)[-1] == fn_name:
        return True
    return False


def find_passing_pending_tests(
    root: Path,
    remaining_open: list[dict[str, str]],
    *,
    base: str = "origin/main",
    profile: str = "test-release",
) -> set[tuple[str, str]]:
    """Runs still-ignored contracts for affected test binaries and returns `(rel_file, fn_name)` that pass."""
    if not remaining_open:
        return set()
    # Select targets dynamically from `tools/test_groups.toml` + `test_groups.py plan --base <base>`.
    plan_proc = subprocess.run(
        [sys.executable, str(root / "tools" / "test_groups.py"), "plan", "--base", base],
        cwd=str(root),
        capture_output=True,
        text=True,
        check=False,
    )
    planned_groups: set[str] = set()
    if plan_proc.returncode == 0:
        for line in plan_proc.stdout.splitlines():
            if line.startswith("groups "):
                planned_groups.update(line[len("groups ") :].split())

    group_targets = load_scenario_targets_by_group(root)
    # `None` filter list means run the whole target binary; non-empty list runs only those filters.
    target_filters: dict[str, list[str] | None] = {}
    for g in planned_groups:
        for tgt, flts in group_targets.get(g, ()):
            if not flts:
                target_filters[tgt] = None
            elif tgt not in target_filters:
                target_filters[tgt] = list(flts)
            elif target_filters[tgt] is not None:
                existing = target_filters[tgt]
                assert existing is not None
                for f in flts:
                    if f not in existing:
                        existing.append(f)

    # Map each target binary to candidate rows with their expected full libtest path.
    by_target: dict[str, list[tuple[str, str, str, str]]] = {}
    for row in remaining_open:
        rel = row["file:line"].split(":", 1)[0].strip()
        fn = row["test_fn"].strip()
        tgt = _scenario_target_for_file(rel)
        if tgt is None:
            continue
        if target_filters and tgt not in target_filters:
            continue
        expected = _expected_scenario_test_path(rel, fn)
        if expected is None:
            continue
        exp_full, mod_prefix = expected
        flts = target_filters.get(tgt)
        if flts and not any(f in exp_full for f in flts):
            continue
        by_target.setdefault(tgt, []).append((rel, fn, exp_full, mod_prefix))

    passing: set[tuple[str, str]] = set()
    for tgt, candidates in sorted(by_target.items()):
        cmd = [
            "cargo",
            "test",
            "--no-fail-fast",
            "--profile",
            profile,
            "-p",
            "dotaoss_scenarios",
            "--test",
            tgt,
            "--",
            "--ignored",
        ]
        flts = target_filters.get(tgt)
        if flts:
            cmd.extend(flts)
        proc = subprocess.run(
            cmd,
            cwd=str(root),
            capture_output=True,
            text=True,
            check=False,
        )
        for line in (proc.stdout + "\n" + proc.stderr).splitlines():
            m = _TEST_OK_RE.match(line.strip())
            if not m:
                continue
            full_path = m.group(1)
            for rel, fn, exp_full, mod_prefix in candidates:
                if _libtest_path_matches(full_path, exp_full, mod_prefix, fn):
                    passing.add((rel, fn))
    return passing


def cmd_unignore(
    root: Path,
    ledger_path: Path,
    wave: str,
    *,
    include_ids: list[str],
    dry_run: bool,
    run_pending: bool = False,
    base: str = "origin/main",
    profile: str = "test-release",
    pending_finder: Callable[[Path, list[dict[str, str]]], set[tuple[str, str]]] | None = None,
) -> int:
    rows = load_ledger(ledger_path)
    extra_ids = {s.strip() for s in include_ids if s.strip()}

    def _apply_unignore(target_rows: list[dict[str, str]]) -> list[str]:
        by_file: dict[str, list[dict[str, str]]] = {}
        for r in target_rows:
            rel = r["file:line"].split(":", 1)[0].strip()
            by_file.setdefault(rel, []).append(r)
        closed_here: list[str] = []
        for rel_file, file_rows in sorted(by_file.items()):
            target_fns = {r["test_fn"].strip() for r in file_rows}
            rs_path = root / rel_file
            if not rs_path.is_file():
                raise FileNotFoundError(f"missing file {rel_file}")
            removed = remove_ignore_for_tests(rs_path, target_fns, dry_run=dry_run)
            for r in file_rows:
                fn = r["test_fn"].strip()
                if fn in removed:
                    r["status"] = "CLOSED"
                    r["closed_by"] = wave
                    closed_here.append(r["id"].strip())
        return closed_here

    direct_rows = [
        r
        for r in rows
        if r["status"].strip() == "OPEN"
        and (r["wave_id"].strip() == wave or r["id"].strip() in extra_ids)
    ]

    try:
        closed_ids = _apply_unignore(direct_rows)
        if run_pending:
            remaining_open = [r for r in rows if r["status"].strip() == "OPEN"]
            if pending_finder is not None:
                passing_keys = pending_finder(root, remaining_open)
            else:
                passing_keys = find_passing_pending_tests(
                    root, remaining_open, base=base, profile=profile
                )
            bonus_rows = [
                r
                for r in remaining_open
                if (r["file:line"].split(":", 1)[0].strip(), r["test_fn"].strip()) in passing_keys
            ]
            closed_ids.extend(_apply_unignore(bonus_rows))
    except FileNotFoundError as err:
        print(f"red_ledger unignore: {err}", file=sys.stderr)
        return 1

    if not closed_ids:
        print(f"red_ledger unignore: no OPEN rows matched wave={wave!r}")
        return 0

    if not dry_run:
        save_ledger(ledger_path, rows)

    verb = "would unignore" if dry_run else "unignored"
    print(f"red_ledger unignore: {verb} {len(closed_ids)} rows for wave={wave}: {', '.join(closed_ids[:20])}")
    return 0


def default_claims_path(root: Path) -> Path:
    """Resolves shared claims path via env var, git common dir (worktree-safe), or local fallback."""
    env_override = os.environ.get("DOTAOSS_RED_CLAIMS_FILE", "").strip()
    if env_override:
        return Path(env_override).resolve()
    proc = subprocess.run(
        ["git", "-C", str(root), "rev-parse", "--git-common-dir"],
        capture_output=True,
        text=True,
        check=False,
    )
    if proc.returncode == 0 and proc.stdout.strip():
        common = Path(proc.stdout.strip())
        if not common.is_absolute():
            common = (root / common).resolve()
        return common / "red_ledger_claims.tsv"
    dot_git = root / ".git"
    if dot_git.is_dir():
        return dot_git / "red_ledger_claims.tsv"
    return root / ".red_ledger_claims.tsv"


def normalize_rel_path(raw: str) -> str:
    """Normalizes a repository-relative path without mangling dot-prefixed entries like `.github/`."""
    p = raw.strip().replace("\\", "/")
    while p.startswith("./"):
        p = p[2:]
    while "//" in p:
        p = p.replace("//", "/")
    if p.endswith("/") and len(p) > 1:
        p = p.rstrip("/")
    parts = p.split("/")
    if not p or p.startswith("/") or ".." in parts:
        raise ValueError(f"invalid repository-relative path: {raw!r}")
    return p


def _read_claims_locked(fh: Any) -> list[tuple[str, str]]:
    fh.seek(0)
    claims: list[tuple[str, str]] = []
    for line in fh.read().splitlines():
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        parts = line.split("\t", 1)
        if len(parts) == 2:
            claims.append((parts[0], parts[1]))
    return claims


def _write_claims_locked(fh: Any, claims: list[tuple[str, str]]) -> None:
    fh.seek(0)
    fh.truncate()
    for lane, path in claims:
        fh.write(f"{lane}\t{path}\n")
    fh.flush()


def cmd_claim(
    claims_path: Path,
    lane: str | None,
    target_file: str | None,
    *,
    release: bool,
    list_only: bool,
) -> int:
    claims_path.parent.mkdir(parents=True, exist_ok=True)
    with claims_path.open("a+", encoding="utf-8") as fh:
        fcntl.flock(fh.fileno(), fcntl.LOCK_EX)
        try:
            claims = _read_claims_locked(fh)
            if list_only:
                for owner, path in claims:
                    print(f"{owner}\t{path}")
                return 0
            if not lane:
                print("red_ledger claim: lane is required", file=sys.stderr)
                return 2
            if release:
                norm_target: str | None = None
                if target_file is not None:
                    try:
                        norm_target = normalize_rel_path(target_file)
                    except ValueError as err:
                        print(f"red_ledger claim: {err}", file=sys.stderr)
                        return 2
                kept = [
                    (o, p) for o, p in claims
                    if not (o == lane and (norm_target is None or p == norm_target))
                ]
                removed = len(claims) - len(kept)
                _write_claims_locked(fh, kept)
                print(f"red_ledger claim: released {removed} claim(s) for {lane}")
                return 0
            if not target_file:
                print("red_ledger claim: file path is required", file=sys.stderr)
                return 2
            try:
                norm_file = normalize_rel_path(target_file)
            except ValueError as err:
                print(f"red_ledger claim: {err}", file=sys.stderr)
                return 2
            for owner, path in claims:
                if path == norm_file:
                    if owner == lane:
                        print(f"red_ledger claim: {lane} already owns {norm_file}")
                        return 0
                    print(
                        f"red_ledger claim: COLLISION {norm_file} is already claimed by {owner}",
                        file=sys.stderr,
                    )
                    return 1
            claims.append((lane, norm_file))
            _write_claims_locked(fh, claims)
            print(f"red_ledger claim: {lane} claimed {norm_file}")
            return 0
        finally:
            fcntl.flock(fh.fileno(), fcntl.LOCK_UN)


def parse_registry_entry_id(rel_file: str, line: str) -> tuple[str, str] | None:
    """Extracts a namespaced key `(namespace, id)` from a registry line.

    - `ids.txt`: `<kind> <id> ...` -> `(kind, id)` (e.g. `("hero", "128")`, `("ability", "128")`).
    - `wire.txt`: `field <Type> <n> ...` -> `("field:<Type>", n)`; `variant <Type> <n> ...` ->
      `("variant:<Type>", n)`; `newtype <Type> ...` -> `("newtype", Type)`.
    - Other registries (e.g. `rust-names.txt`): returns `None` (no numeric ID namespace).
    """
    stripped = line.strip()
    if not stripped or stripped.startswith("#"):
        return None
    if rel_file.endswith("wire.txt"):
        mw = _WIRE_ENTRY_RE.match(stripped)
        if mw:
            return (f"{mw.group(1)}:{mw.group(2)}", mw.group(3))
        mn = _WIRE_NEWTYPE_RE.match(stripped)
        if mn:
            return ("newtype", mn.group(1))
        return None
    if rel_file.endswith("ids.txt") or not rel_file:
        mi = _IDS_ENTRY_RE.match(stripped)
        if mi:
            return (mi.group(1), mi.group(2))
    return None


def _parse_claim_spec(spec: str) -> tuple[str, str] | None:
    s = spec.strip()
    if not s:
        return None
    if s.isdigit():
        return ("", s)
    mw = _WIRE_ENTRY_RE.match(s)
    if mw:
        return (f"{mw.group(1)}:{mw.group(2)}", mw.group(3))
    mn = _WIRE_NEWTYPE_RE.match(s)
    if mn:
        return ("newtype", mn.group(1))
    mi = _IDS_ENTRY_RE.match(s)
    if mi:
        return (mi.group(1), mi.group(2))
    return None


def parse_id_claims(text: str, *, lane: str | None = None) -> set[tuple[str, str]]:
    """Parses strict ID claims keyed by `(namespace, id)`; ignores comments and prose.

    Accepted line forms:
      - `<kind> <id>` or `field <Type> <n>` / `variant <Type> <n>` / `newtype <Type>`
      - `<lane>\\t<kind> <id>` or `<lane>\\t<kind>\\t<id>` or `<lane>\\t<id>`
      - `<kind>\\t<id>` (when `<kind>` is a known `ids.txt` kind and no lane filter is active)
      - `<id>` (wildcard namespace `("", id)`)
    """
    claimed: set[tuple[str, str]] = set()
    for raw in text.splitlines():
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        if "\t" in line:
            parts = [p.strip() for p in line.split("\t")]
            if len(parts) >= 3 and parts[1] in _IDS_KINDS and parts[2].isdigit():
                if lane is None or parts[0] == lane:
                    claimed.add((parts[1], parts[2]))
            elif len(parts) == 2:
                col0, col1 = parts
                if col0 in _IDS_KINDS and col1.isdigit() and lane is None:
                    claimed.add((col0, col1))
                else:
                    spec = _parse_claim_spec(col1)
                    if spec is not None and (lane is None or col0 == lane):
                        claimed.add(spec)
        else:
            spec = _parse_claim_spec(line)
            if spec is not None:
                claimed.add(spec)
    return claimed


def _normalize_id_set(raw: set[tuple[str, str]] | set[str]) -> set[tuple[str, str]]:
    norm: set[tuple[str, str]] = set()
    for item in raw:
        if isinstance(item, tuple):
            norm.add(item)
        else:
            parsed = _parse_claim_spec(item)
            if parsed is not None:
                norm.add(parsed)
    return norm


def _format_entry_key(entry: tuple[str, str]) -> str:
    ns, ident = entry
    return f"{ns} {ident}".strip()


def check_append_only_diff(
    diff_text: str,
    *,
    claimed_ids: set[tuple[str, str]] | set[str] | None = None,
    existing_ids_by_file: dict[str, set[tuple[str, str]] | set[str]] | None = None,
) -> list[str]:
    """Validates a unified diff on append-only registry files.

    Rejects any deleted/modified lines (`-` lines outside `---` header), rejects duplicate
    namespaced IDs within the appended lines or colliding with `existing_ids_by_file` (keyed by
    `(kind, id)` in `ids.txt` and `(field|variant:<Type>, n)` in `wire.txt`), and verifies every
    appended entry is present in `claimed_ids` when provided.
    """
    problems: list[str] = []
    cur_file = ""
    seen_added_by_file: dict[str, set[tuple[str, str]]] = {}
    norm_claims = _normalize_id_set(claimed_ids) if claimed_ids is not None else None
    norm_existing = (
        {k: _normalize_id_set(v) for k, v in existing_ids_by_file.items()}
        if existing_ids_by_file
        else {}
    )
    for line in diff_text.splitlines():
        if line.startswith("+++ b/"):
            cur_file = line[len("+++ b/") :].strip()
            continue
        if line.startswith("--- ") or line.startswith("@@ ") or line.startswith("diff --git "):
            continue
        if line.startswith("-"):
            problems.append(f"{cur_file}: non-append deletion or edit: {line[1:]!r}")
        elif line.startswith("+"):
            added = line[1:].strip()
            if not added or added.startswith("#"):
                continue
            entry = parse_registry_entry_id(cur_file, added)
            if entry is not None:
                label = _format_entry_key(entry)
                seen = seen_added_by_file.setdefault(cur_file, set())
                existing_set = norm_existing.get(cur_file, set())
                if entry in seen:
                    problems.append(f"{cur_file}: duplicate appended id {label}")
                elif entry in existing_set or ("", entry[1]) in existing_set:
                    problems.append(f"{cur_file}: appended id {label} already exists in base registry")
                seen.add(entry)
                if norm_claims is not None and entry not in norm_claims and ("", entry[1]) not in norm_claims:
                    problems.append(f"{cur_file}: appended id {label} is not in claims")
    return problems


def cmd_registries(root: Path, base: str, claims_file: Path | None, *, lane: str | None = None) -> int:
    existing = [p for p in APPEND_ONLY_REGISTRIES if (root / p).exists()]
    if not existing:
        print("red_ledger registries: no registry files found")
        return 0
    proc = subprocess.run(
        ["git", "-C", str(root), "diff", "--unified=0", base, "--", *existing],
        capture_output=True,
        text=True,
        check=False,
    )
    if proc.returncode != 0:
        print(f"red_ledger registries: git diff failed: {proc.stderr.strip()}", file=sys.stderr)
        return 2

    existing_ids_by_file: dict[str, set[tuple[str, str]]] = {}
    for rel in existing:
        base_show = subprocess.run(
            ["git", "-C", str(root), "show", f"{base}:{rel}"],
            capture_output=True,
            text=True,
            check=False,
        )
        if base_show.returncode == 0:
            ids: set[tuple[str, str]] = set()
            for raw in base_show.stdout.splitlines():
                entry = parse_registry_entry_id(rel, raw)
                if entry is not None:
                    ids.add(entry)
            existing_ids_by_file[rel] = ids

    claimed_ids: set[tuple[str, str]] | None = None
    if claims_file is not None and claims_file.exists():
        claimed_ids = parse_id_claims(claims_file.read_text(encoding="utf-8"), lane=lane)

    problems = check_append_only_diff(
        proc.stdout,
        claimed_ids=claimed_ids,
        existing_ids_by_file=existing_ids_by_file,
    )
    if problems:
        for p in problems:
            print(f"red_ledger registries: FAIL {p}", file=sys.stderr)
        return 1
    print(f"red_ledger registries: OK ({len(existing)} append-only registries checked against {base})")
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Parity RED ledger and lane coordination CLI.")
    parser.add_argument("--root", default=str(ROOT), help="Repository root.")
    parser.add_argument("--ledger", default=str(DEFAULT_LEDGER), help="Path to red_ledger.tsv.")
    parser.add_argument("--quirks", default=str(DEFAULT_QUIRKS), help="Path to valve_quirks.tsv.")

    sub = parser.add_subparsers(dest="cmd", required=True)

    sub.add_parser("check", help="Check 1-to-1 bijection between OPEN ledger rows and #[ignore]d tests.")

    p_un = sub.add_parser("unignore", help="Un-ignore OPEN rows for a wave and mark them CLOSED.")
    p_un.add_argument("--wave", required=True, help="Lane / wave id (e.g. W1-ORD, T0-KIT).")
    p_un.add_argument("--include-ids", default="", help="Comma-separated extra ledger IDs to un-ignore.")
    p_un.add_argument(
        "--run-pending",
        action="store_true",
        help="Run still-ignored contracts for affected groups and also close any that now pass.",
    )
    p_un.add_argument("--base", default="origin/main", help="Git base ref for --run-pending group selection.")
    p_un.add_argument("--profile", default="test-release", help="Cargo profile for --run-pending.")
    p_un.add_argument("--dry-run", action="store_true", help="Report what would change without writing.")

    p_cl = sub.add_parser("claim", help="Acquire, list, or release flock-protected file claims.")
    p_cl.add_argument("lane", nargs="?", default=None, help="Owning lane id.")
    p_cl.add_argument("file", nargs="?", default=None, help="Repository-relative file path to claim.")
    p_cl.add_argument("--claims-file", default="", help="Claims lock file path (default: env or git-common-dir).")
    p_cl.add_argument("--release", action="store_true", help="Release claims held by lane (or lane+file).")
    p_cl.add_argument("--list", action="store_true", help="List active claims.")

    p_reg = sub.add_parser("registries", help="Verify append-only diffs on protocol registries.")
    p_reg.add_argument("--base", default="HEAD", help="Git revision to diff against (default: HEAD).")
    p_reg.add_argument("--claims-file", default="", help="Optional ID claims file to validate appended IDs.")
    p_reg.add_argument("--lane", default="", help="Optional lane filter when validating --claims-file.")

    args = parser.parse_args(argv)
    root = Path(args.root).resolve()
    ledger = Path(args.ledger).resolve()
    quirks = Path(args.quirks).resolve()

    if args.cmd == "check":
        return cmd_check(root, ledger, quirks)
    if args.cmd == "unignore":
        extra = [s for s in args.include_ids.split(",") if s.strip()]
        return cmd_unignore(
            root,
            ledger,
            args.wave,
            include_ids=extra,
            dry_run=args.dry_run,
            run_pending=args.run_pending,
            base=args.base,
            profile=args.profile,
        )
    if args.cmd == "claim":
        claims_path = Path(args.claims_file).resolve() if args.claims_file else default_claims_path(root)
        return cmd_claim(
            claims_path,
            args.lane,
            args.file,
            release=args.release,
            list_only=args.list,
        )
    if args.cmd == "registries":
        cf = Path(args.claims_file).resolve() if args.claims_file else None
        return cmd_registries(root, args.base, cf, lane=(args.lane or None))
    return 2


if __name__ == "__main__":
    sys.exit(main())
