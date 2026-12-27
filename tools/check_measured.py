#!/usr/bin/env python3
"""Verify every `measured!` constant and guard hand-written `crates/dotaoss_data/` files.

Enforces:
1. `measured!` (with any Rust macro delimiter: `{...}`, `(...)`, `[...]`) is only invoked inside
   `crates/dotaoss_data/src/` (never in core/world/sim/kits/client/server/bots).
2. Every `measured!` block supplies a clean repository-relative `live = "<path>::<fn_name>"`
   strictly under `crates/dotaoss_scenarios/tests/` or `crates/dotaoss_core/tests/` (`.rs` files
   only — never READMEs, production sources, symlinks, or `..` escapes).
3. Every NEW `measured!` constant must cite an explicit `::<fn_name>` that exists in the target
   test file. Pre-existing file-only entries are held in the strict shrink-only baseline
   `tools/measured_file_only.tsv` (enforced subset against `origin/main` or the reviewed bootstrap
   digest).
4. Hand-written `dotaoss_data` rule/constant files (`rules_data.rs`, `engine_constants.rs`,
   `measured.rs`) must NOT introduce bare numeric `const`/`static` declarations outside `measured!`
   (allowing only VPK table derivations and `.0`/`.1` tuple accesses such as `HULL_*.1`).
"""

from __future__ import annotations

import argparse
from pathlib import Path
import re
import sys

TOOLS = Path(__file__).resolve().parent
if str(TOOLS) not in sys.path:
    sys.path.insert(0, str(TOOLS))

import baseline_guard  # noqa: E402
from no_hand_unitdefs import strip_cfg_test  # noqa: E402

ROOT = TOOLS.parent
DATA_SRC = "crates/dotaoss_data/src/"
FILE_ONLY_BASELINE_REL = "tools/measured_file_only.tsv"
FILE_ONLY_BASELINE_PATH = ROOT / FILE_ONLY_BASELINE_REL

HAND_WRITTEN_DATA_FILES = (
    "crates/dotaoss_data/src/rules_data.rs",
    "crates/dotaoss_data/src/engine_constants.rs",
    "crates/dotaoss_data/src/measured.rs",
)

ALLOWED_LIVE_PREFIXES = (
    "crates/dotaoss_scenarios/tests/",
    "crates/dotaoss_core/tests/",
)

# Reviewed bootstrap pin for `tools/measured_file_only.tsv` while absent on `origin/main`.
BOOTSTRAP_FILE_ONLY_COUNT = 354
BOOTSTRAP_FILE_ONLY_SHA256 = "0d6a6c2a44900808e557204391d0f0e3137177d96f094f3547a332d1ec9c60a2"

MEASURED_CALL_RE = re.compile(r"\b(?:[A-Za-z0-9_]+::)*measured\s*!\s*([\{\(\[])")
LIVE_ATTR_RE = re.compile(r'\blive\s*=\s*"([^"]+)"')
CONST_NAME_RE = re.compile(r"\b(?:pub(?:\([^)]*\))?\s+)?([A-Z][A-Z0-9_]*)\s*:")
RUST_IDENT_RE = re.compile(r"^[A-Za-z_][A-Za-z0-9_]*$")
CONST_DECL_HEAD_RE = re.compile(
    r"(?:^|\n)[ \t]*(?:pub(?:\([^)]*\))?\s+)?(?:const|static)(?:\s+mut)?\s+([A-Za-z_][A-Za-z0-9_]*)\s*:"
)
NUM_LITERAL_RE = re.compile(
    r"\b(?:0x[0-9a-fA-F_]+|\d[\d_]*)(?:[iu](?:8|16|32|64|128|size)|f(?:32|64))?\b"
)
TUPLE_INDEX_RE = re.compile(r"\.[01]\b")

CLOSING_DELIM = {"{": "}", "(": ")", "[": "]"}


def _match_raw_string(text: str, pos: int) -> int | None:
    """If `text[pos:]` starts a raw string literal (`r"..."`, `r#"..."#`, `br#"..."#`), return end pos."""
    n = len(text)
    i = pos
    if i < n and text[i] == "b":
        i += 1
    if i >= n or text[i] != "r":
        return None
    i += 1
    hashes = 0
    while i < n and text[i] == "#":
        hashes += 1
        i += 1
    if i >= n or text[i] != '"':
        return None
    i += 1
    end_delim = '"' + ("#" * hashes)
    end = text.find(end_delim, i)
    if end == -1:
        return n
    return end + len(end_delim)


def _match_char_literal(text: str, pos: int) -> int | None:
    """If `text[pos:]` starts a char literal (e.g. `'a'`, `'\\''`, `'{'`), return end pos."""
    n = len(text)
    if pos >= n or text[pos] != "'":
        return None
    if pos + 1 >= n:
        return None
    if text[pos + 1] == "\\":
        i = pos + 2
        while i < n and text[i] not in ("'", "\n"):
            i += 1
        if i < n and text[i] == "'":
            return i + 1
        return None
    if pos + 2 < n and text[pos + 1] != "\n" and text[pos + 2] == "'":
        return pos + 3
    return None


def _strip_comments(text: str) -> str:
    """Strip line and nested block comments while preserving line breaks, strings, and char literals."""
    out: list[str] = []
    i = 0
    n = len(text)
    while i < n:
        ch = text[i]
        raw_end = _match_raw_string(text, i)
        if raw_end is not None:
            out.append(text[i:raw_end])
            i = raw_end
            continue
        if ch == '"':
            out.append(ch)
            i += 1
            while i < n:
                c = text[i]
                out.append(c)
                if c == "\\" and i + 1 < n:
                    out.append(text[i + 1])
                    i += 2
                    continue
                i += 1
                if c == '"':
                    break
            continue
        char_end = _match_char_literal(text, i)
        if char_end is not None:
            out.append(text[i:char_end])
            i = char_end
            continue
        if ch == "/" and i + 1 < n and text[i + 1] == "/":
            while i < n and text[i] != "\n":
                i += 1
            continue
        if ch == "/" and i + 1 < n and text[i + 1] == "*":
            depth = 1
            i += 2
            while i < n and depth > 0:
                if text[i] == "/" and i + 1 < n and text[i + 1] == "*":
                    depth += 1
                    i += 2
                elif text[i] == "*" and i + 1 < n and text[i + 1] == "/":
                    depth -= 1
                    i += 2
                else:
                    if text[i] == "\n":
                        out.append("\n")
                    i += 1
            continue
        out.append(ch)
        i += 1
    return "".join(out)


def _strip_string_literals(text: str) -> str:
    """Replace string and char literal contents with spaces while preserving line breaks."""
    out: list[str] = []
    i = 0
    n = len(text)
    while i < n:
        raw_end = _match_raw_string(text, i)
        if raw_end is not None:
            out.append("".join("\n" if c == "\n" else " " for c in text[i:raw_end]))
            i = raw_end
            continue
        if text[i] == '"':
            out.append(" ")
            i += 1
            while i < n:
                c = text[i]
                if c == "\\" and i + 1 < n:
                    out.append("\n" if text[i + 1] == "\n" else " ")
                    i += 2
                    continue
                out.append("\n" if c == "\n" else " ")
                i += 1
                if c == '"':
                    break
            continue
        char_end = _match_char_literal(text, i)
        if char_end is not None:
            out.append(" " * (char_end - i))
            i = char_end
            continue
        out.append(text[i])
        i += 1
    return "".join(out)


def _extract_delimited(text: str, open_pos: int) -> tuple[str, int] | None:
    """Extract body inside `{...}`, `(...)`, or `[...]` starting at `open_pos`."""
    open_ch = text[open_pos]
    close_ch = CLOSING_DELIM[open_ch]
    depth = 1
    i = open_pos + 1
    n = len(text)
    while i < n and depth > 0:
        raw_end = _match_raw_string(text, i)
        if raw_end is not None:
            i = raw_end
            continue
        ch = text[i]
        if ch == '"':
            i += 1
            while i < n:
                if text[i] == "\\" and i + 1 < n:
                    i += 2
                    continue
                if text[i] == '"':
                    i += 1
                    break
                i += 1
            continue
        char_end = _match_char_literal(text, i)
        if char_end is not None:
            i = char_end
            continue
        if ch == open_ch:
            depth += 1
        elif ch == close_ch:
            depth -= 1
            if depth == 0:
                return text[open_pos + 1 : i], i + 1
        i += 1
    return None


def find_measured_invocations(text: str) -> list[tuple[int, str, str | None]]:
    """Return `(line, const_name, live_path_or_None)` for every `measured!` in `text`."""
    return [(ln, name, live) for ln, name, live, _, _ in _scan_measured_spans(text)]


def _scan_measured_spans(text: str) -> list[tuple[int, str, str | None, int, int]]:
    cleaned = _strip_comments(text)
    found: list[tuple[int, str, str | None, int, int]] = []
    for match in MEASURED_CALL_RE.finditer(cleaned):
        prefix = cleaned[max(0, match.start() - 32) : match.start()]
        if re.search(r"\bmacro_rules\s*!\s*$", prefix):
            continue
        line = cleaned.count("\n", 0, match.start()) + 1
        open_pos = match.end() - 1
        extracted = _extract_delimited(cleaned, open_pos)
        if extracted is None:
            found.append((line, "<unbalanced>", None, match.start(), len(cleaned)))
            continue
        body, end_pos = extracted
        name_m = CONST_NAME_RE.search(body)
        name = name_m.group(1) if name_m else "<unknown>"
        live_m = LIVE_ATTR_RE.search(body)
        live = live_m.group(1) if live_m else None
        found.append((line, name, live, match.start(), end_pos))
    return found


def find_bare_numeric_consts_in_data_file(text: str) -> list[tuple[int, str, str]]:
    """Return `(line, name, rhs)` for bare numeric `const`/`static` items outside `measured!`."""
    cleaned = _strip_comments(text)
    # Blank out every `measured!` invocation (preserving newlines) so only bare decls remain.
    spans = _scan_measured_spans(text)
    if spans:
        buf = list(cleaned)
        for _, _, _, start, end in spans:
            for idx in range(start, min(end, len(buf))):
                if buf[idx] != "\n":
                    buf[idx] = " "
        cleaned = "".join(buf)
    cleaned = strip_cfg_test(cleaned, text)
    no_str = _strip_string_literals(cleaned)

    found: list[tuple[int, str, str]] = []
    n = len(no_str)
    for match in CONST_DECL_HEAD_RE.finditer(no_str):
        name = match.group(1)
        if name == "_":
            continue
        # Walk from `:` to top-level `=`.
        i = match.end()
        depth = 0
        eq_pos = -1
        while i < n:
            c = no_str[i]
            if c in "([{<":
                depth += 1
            elif c in ")]}>":
                if depth > 0:
                    depth -= 1
            elif c == "=" and depth == 0:
                eq_pos = i
                break
            elif c == ";" and depth == 0:
                break
            i += 1
        if eq_pos == -1:
            continue
        # Walk from `=` to top-level `;`.
        i = eq_pos + 1
        depth = 0
        semi_pos = -1
        while i < n:
            c = no_str[i]
            if c in "([{":
                depth += 1
            elif c in ")]}":
                if depth > 0:
                    depth -= 1
            elif c == ";" and depth == 0:
                semi_pos = i
                break
            i += 1
        if semi_pos == -1:
            continue
        rhs_no_str = no_str[eq_pos + 1 : semi_pos]
        rhs_checked = TUPLE_INDEX_RE.sub("", rhs_no_str)
        if NUM_LITERAL_RE.search(rhs_checked):
            line = cleaned.count("\n", 0, match.start(1)) + 1
            rhs_display = " ".join(cleaned[eq_pos + 1 : semi_pos].split())
            found.append((line, name, rhs_display))
    return found


def parse_file_only_baseline(text: str, label: str = "measured_file_only.tsv") -> tuple[set[tuple[str, str, str]], list[str]]:
    """Parse `tools/measured_file_only.tsv` -> (`{(rel, const_name, live_file)}`, errors)."""
    entries: set[tuple[str, str, str]] = set()
    errors: list[str] = []
    prev: tuple[str, str, str] | None = None
    for lineno, raw in enumerate(text.splitlines(), 1):
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        parts = raw.split("\t")
        if len(parts) != 3:
            errors.append(f"{label}:{lineno}: expected 3 tab-separated columns, got {raw!r}")
            continue
        entry = (parts[0].strip(), parts[1].strip(), parts[2].strip())
        if entry in entries:
            errors.append(f"{label}:{lineno}: duplicate baseline entry {entry!r}")
            continue
        if prev is not None and entry < prev:
            errors.append(f"{label}:{lineno}: entries must be sorted ({entry!r} < {prev!r})")
        prev = entry
        entries.add(entry)
    return entries, errors


def format_file_only_baseline(entries: set[tuple[str, str, str]]) -> str:
    lines = [
        "# Shrink-only baseline of pre-existing `measured!` entries citing a test file without `::fn_name`.",
        "# Every NEW `measured!` constant must cite `live = \"<test_path>::<fn_name>\"`.",
        "# Format: data_file<TAB>CONST_NAME<TAB>live_test_file",
        "# Shrink after adding `::fn_name` via: python3 tools/check_measured.py --shrink",
    ]
    for rel, name, live_file in sorted(entries):
        lines.append(f"{rel}\t{name}\t{live_file}")
    return "\n".join(lines) + "\n"


def _canonical_file_only_lines(entries: set[tuple[str, str, str]]) -> list[str]:
    return [f"{rel}\t{name}\t{live_file}" for rel, name, live_file in sorted(entries)]


def check(
    root: Path = ROOT,
    *,
    baseline_path: Path | None = None,
    base_file: Path | None = None,
    enforce_base: bool | None = None,
    bootstrap_pin: tuple[int, str] | None = None,
    git_ref: str | None = None,
) -> tuple[list[str], int]:
    """Audit all `measured!` invocations and hand-written `dotaoss_data` files under `root`."""
    problems: list[str] = []
    crates_dir = root / "crates"
    if not crates_dir.is_dir():
        return problems, 0

    bl_path = baseline_path if baseline_path is not None else (root / FILE_ONLY_BASELINE_REL)
    if bl_path.is_file():
        baseline_entries, bl_errs = parse_file_only_baseline(
            bl_path.read_text(encoding="utf-8"), bl_path.name
        )
        problems.extend(bl_errs)
    else:
        baseline_entries = set()

    should_check_base = (
        enforce_base
        if enforce_base is not None
        else (
            root.resolve() == ROOT.resolve()
            or base_file is not None
            or bootstrap_pin is not None
            or git_ref is not None
            or (root / ".git").exists()
        )
    )
    if should_check_base and bl_path.is_file():
        base_text, _ = baseline_guard.load_reviewed_base(
            root,
            FILE_ONLY_BASELINE_REL,
            base_file=base_file,
            base_file_env="DOTAOSS_MEASURED_BASE_FILE",
            git_ref=git_ref,
        )
        if base_text is not None:
            base_entries, base_errs = parse_file_only_baseline(base_text, "reviewed base")
            problems.extend(base_errs)
            for rel, name, live_file in sorted(baseline_entries - base_entries):
                problems.append(
                    f"{bl_path.name}: entry `{rel} {name} -> {live_file}` is not in the reviewed base; "
                    "adding or swapping file-only `measured!` citations is forbidden"
                )
        else:
            pin_count, pin_sha = (
                bootstrap_pin
                if bootstrap_pin is not None
                else (BOOTSTRAP_FILE_ONLY_COUNT, BOOTSTRAP_FILE_ONLY_SHA256)
            )
            err = baseline_guard.verify_bootstrap_pin(
                _canonical_file_only_lines(baseline_entries),
                expected_count=pin_count,
                expected_sha256=pin_sha,
                label=bl_path.name,
                approve_env="DOTAOSS_MEASURED_APPROVE_BOOTSTRAP",
                base_file_env="DOTAOSS_MEASURED_BASE_FILE",
            )
            if err:
                problems.append(err)

    total = 0
    seen_file_only: set[tuple[str, str, str]] = set()
    file_cache: dict[Path, str] = {}
    for path in sorted(crates_dir.rglob("*.rs")):
        rel = path.relative_to(root).as_posix()
        if "target" in Path(rel).parts:
            continue
        text = path.read_text(encoding="utf-8")

        if rel in HAND_WRITTEN_DATA_FILES:
            for line, name, rhs in find_bare_numeric_consts_in_data_file(text):
                problems.append(
                    f"{rel}:{line}: bare numeric const/static `{name} = {rhs}` is forbidden in "
                    "hand-written `dotaoss_data` files; derive from an imported table or declare "
                    'via `measured!` with `live = "<test_path>::<fn_name>"`'
                )

        if "measured" not in text:
            continue
        invocations = find_measured_invocations(text)
        if not invocations:
            continue
        if not rel.startswith(DATA_SRC):
            for line, name, _ in invocations:
                problems.append(
                    f"{rel}:{line}: `measured!` constant `{name}` is only allowed inside `{DATA_SRC}`"
                )
            continue
        for line, name, live in invocations:
            total += 1
            if not live:
                problems.append(
                    f"{rel}:{line}: `measured!` constant `{name}` is missing `live = \"<scenario_path>::<fn_name>\"`"
                )
                continue
            file_part, sep, fn_name = live.partition("::")
            rel_path = Path(file_part)
            if rel_path.is_absolute() or ".." in rel_path.parts or "\\" in file_part:
                problems.append(
                    f"{rel}:{line}: `{name}` live path `{live}` must be a clean repo-relative path"
                )
                continue
            if not any(file_part.startswith(prefix) for prefix in ALLOWED_LIVE_PREFIXES) or not file_part.endswith(".rs"):
                allowed = " or ".join(f"`{p}`" for p in ALLOWED_LIVE_PREFIXES)
                problems.append(
                    f"{rel}:{line}: `{name}` live path `{file_part}` must be a `.rs` test file under {allowed}"
                )
                continue
            target = root / rel_path
            if target.is_symlink():
                problems.append(
                    f"{rel}:{line}: `{name}` live scenario `{file_part}` must not be a symlink"
                )
                continue
            if not target.is_file():
                problems.append(
                    f"{rel}:{line}: `{name}` references missing live scenario `{file_part}`"
                )
                continue
            if sep:
                if not fn_name or not RUST_IDENT_RE.match(fn_name):
                    problems.append(
                        f"{rel}:{line}: `{name}` has invalid test symbol `{fn_name}` after `::` in `{live}`"
                    )
                    continue
                content = file_cache.setdefault(
                    target, _strip_comments(target.read_text(encoding="utf-8"))
                )
                if not re.search(rf"\bfn\s+{re.escape(fn_name)}\b", content):
                    problems.append(
                        f"{rel}:{line}: `{name}` live test `{fn_name}` not found in `{file_part}`"
                    )
            else:
                entry = (rel, name, file_part)
                seen_file_only.add(entry)
                if entry not in baseline_entries:
                    problems.append(
                        f"{rel}:{line}: `{name}` must cite a specific test function "
                        f'`live = "{file_part}::<fn_name>"` (file-only citations are frozen in {FILE_ONLY_BASELINE_REL})'
                    )

    for rel, name, live_file in sorted(baseline_entries - seen_file_only):
        problems.append(
            f"{FILE_ONLY_BASELINE_REL}: stale file-only entry `{rel} {name} -> {live_file}`; "
            "shrink with `python3 tools/check_measured.py --shrink`"
        )

    if total == 0:
        problems.append(f"no `measured!` constants found under `{DATA_SRC}`")
    return problems, total


def collect_current_file_only(root: Path = ROOT) -> set[tuple[str, str, str]]:
    """Collect all file-only `measured!` entries under `root/crates/dotaoss_data/src/`."""
    out: set[tuple[str, str, str]] = set()
    data_dir = root / DATA_SRC
    if not data_dir.is_dir():
        return out
    for path in sorted(data_dir.rglob("*.rs")):
        rel = path.relative_to(root).as_posix()
        for _, name, live in find_measured_invocations(path.read_text(encoding="utf-8")):
            if live and "::" not in live:
                out.add((rel, name, live))
    return out


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--shrink",
        action="store_true",
        help="Drop retired or ::fn-upgraded entries from tools/measured_file_only.tsv (shrink-only).",
    )
    parser.add_argument(
        "--bootstrap-baseline",
        action="store_true",
        help="Initial bootstrap of tools/measured_file_only.tsv (only when absent).",
    )
    args = parser.parse_args(argv)

    if args.bootstrap_baseline:
        if FILE_ONLY_BASELINE_PATH.exists():
            print("check_measured: baseline already exists; refusing to overwrite", file=sys.stderr)
            return 2
        current = collect_current_file_only(ROOT)
        FILE_ONLY_BASELINE_PATH.write_text(format_file_only_baseline(current), encoding="utf-8")
        count, digest = baseline_guard.canonical_digest(_canonical_file_only_lines(current))
        print(f"check_measured: bootstrapped {count} file-only entries (sha256 {digest})")
        return 0

    if args.shrink:
        existing, errs = parse_file_only_baseline(
            FILE_ONLY_BASELINE_PATH.read_text(encoding="utf-8"), FILE_ONLY_BASELINE_PATH.name
        )
        if errs:
            for e in errs:
                print(f"check_measured: {e}", file=sys.stderr)
            return 1
        current = collect_current_file_only(ROOT)
        kept = existing & current
        FILE_ONLY_BASELINE_PATH.write_text(format_file_only_baseline(kept), encoding="utf-8")
        print(f"check_measured: shrunk {FILE_ONLY_BASELINE_REL} ({len(existing)} -> {len(kept)})")

    issues, count = check(ROOT, enforce_base=True)
    if issues:
        sys.exit("check_measured:\n" + "\n".join(f"  - {item}" for item in issues))
    print(f"check_measured: ok ({count} measured constants verified)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
