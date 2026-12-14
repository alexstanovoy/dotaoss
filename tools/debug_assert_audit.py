#!/usr/bin/env python3
"""Reject side-effecting calls inside `debug_assert*!` macros.

In `--release` builds (`debug-assertions = false`), the arguments of `debug_assert!`,
`debug_assert_eq!`, and `debug_assert_ne!` are not evaluated at all. Hoist any
side-effecting call (including `&self` channel/lock/I/O operations that
`clippy::debug_assert_with_mut_call` does not catch) into a `let` binding first.
"""

from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[1]
SCAN_DIRS = ("crates", "fuzz")
MACRO_NAMES = frozenset({"debug_assert", "debug_assert_eq", "debug_assert_ne"})
SIDE_EFFECT_METHODS = frozenset({
    "recv",
    "try_recv",
    "blocking_recv",
    "recv_timeout",
    "send",
    "try_send",
    "blocking_send",
    "send_frames",
    "write",
    "write_all",
    "write_fmt",
    "flush",
    "read",
    "read_exact",
    "read_to_end",
    "read_to_string",
    "insert",
    "remove",
    "push",
    "push_back",
    "push_front",
    "pop",
    "pop_back",
    "pop_front",
    "clear",
    "take",
    "replace",
    "swap",
    "swap_remove",
    "drain",
    "retain",
    "truncate",
    "extend",
    "append",
    "next",
    "next_back",
    "store",
    "fetch_add",
    "fetch_sub",
    "fetch_or",
    "fetch_and",
    "fetch_xor",
    "fetch_min",
    "fetch_max",
    "fetch_update",
    "compare_exchange",
    "compare_exchange_weak",
    "lock",
    "try_lock",
    "shutdown",
    "close",
    "hang_up",
    "notify_one",
    "notify_all",
    "wait",
    "wait_timeout",
})
METHOD_CALL_RE = re.compile(r"\.\s*([A-Za-z_][A-Za-z0-9_]*)\s*(?:::<[^>]*>)?\s*\(")
MATCHING = {"(": ")", "[": "]", "{": "}"}


def strip_non_code(text: str) -> str:
    """Replace comments, string literals, and char literals with spaces while preserving line numbers."""
    out: list[str] = []
    n = len(text)
    i = 0
    while i < n:
        ch = text[i]
        # Line comment
        if ch == "/" and i + 1 < n and text[i + 1] == "/":
            while i < n and text[i] != "\n":
                out.append(" ")
                i += 1
            continue
        # Nested block comment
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
        # Raw string literal: r#"..."#, br#"..."#, cr#"..."#
        raw_start = None
        if ch == "r":
            raw_start = i + 1
        elif ch in ("b", "c") and i + 1 < n and text[i + 1] == "r":
            raw_start = i + 2
        if raw_start is not None:
            j = raw_start
            while j < n and text[j] == "#":
                j += 1
            if j < n and text[j] == '"':
                hashes = j - raw_start
                out.append(" " * (j - i + 1))
                i = j + 1
                closer = '"' + "#" * hashes
                end = text.find(closer, i)
                if end == -1:
                    end = n
                else:
                    end += len(closer)
                for k in range(i, end):
                    out.append("\n" if text[k] == "\n" else " ")
                i = end
                continue
        # Byte / C string literal prefix
        if ch in ("b", "c") and i + 1 < n and text[i + 1] == '"':
            out.append("  ")
            i += 2
            while i < n:
                c = text[i]
                if c == "\\" and i + 1 < n:
                    out.append("\n" if text[i + 1] == "\n" else "  ")
                    i += 2
                elif c == '"':
                    out.append(" ")
                    i += 1
                    break
                else:
                    out.append("\n" if c == "\n" else " ")
                    i += 1
            continue
        # Normal string literal
        if ch == '"':
            out.append(" ")
            i += 1
            while i < n:
                c = text[i]
                if c == "\\" and i + 1 < n:
                    out.append("\n" if text[i + 1] == "\n" else "  ")
                    i += 2
                elif c == '"':
                    out.append(" ")
                    i += 1
                    break
                else:
                    out.append("\n" if c == "\n" else " ")
                    i += 1
            continue
        # Char / byte-char literal (distinguished from lifetime `'a`)
        char_quote = None
        if ch == "'" and i + 1 < n:
            char_quote = i
        elif ch == "b" and i + 1 < n and text[i + 1] == "'":
            char_quote = i + 1
        if char_quote is not None:
            j = char_quote + 1
            if j < n and text[j] == "\\":
                j += 1
                while j < n and text[j] not in ("'", "\n"):
                    j += 1
                if j < n and text[j] == "'":
                    out.append(" " * (j - i + 1))
                    i = j + 1
                    continue
            elif j + 1 < n and text[j + 1] == "'" and text[j] != "\n":
                out.append(" " * (j + 2 - i))
                i = j + 2
                continue
        out.append(ch)
        i += 1
    return "".join(out)


def audit_source(text: str, label: str) -> list[str]:
    cleaned = strip_non_code(text)
    problems: list[str] = []
    macro_re = re.compile(r"\b(debug_assert(?:_eq|_ne)?)\s*!\s*([(\[{])")
    for match in macro_re.finditer(cleaned):
        macro = match.group(1)
        if macro not in MACRO_NAMES:
            continue
        opener = match.group(2)
        closer = MATCHING[opener]
        depth = 1
        idx = match.end()
        n = len(cleaned)
        while idx < n and depth > 0:
            c = cleaned[idx]
            if c == opener:
                depth += 1
            elif c == closer:
                depth -= 1
            idx += 1
        body = cleaned[match.end() : idx - 1]
        for call in METHOD_CALL_RE.finditer(body):
            method = call.group(1)
            if method in SIDE_EFFECT_METHODS:
                offset = match.end() + call.start()
                line = cleaned.count("\n", 0, offset) + 1
                problems.append(
                    f"{label}:{line}: side-effecting call `.{method}(...)` inside `{macro}!` "
                    "(hoist into a binding so `--release` still runs it)"
                )
    return problems


def check(root: Path = ROOT) -> list[str]:
    problems: list[str] = []
    for folder in SCAN_DIRS:
        base = root / folder
        if not base.is_dir():
            continue
        for path in sorted(base.rglob("*.rs")):
            if "target" in path.relative_to(root).parts:
                continue
            rel = path.relative_to(root).as_posix()
            problems.extend(audit_source(path.read_text(), rel))
    return problems


if __name__ == "__main__":
    issues = check()
    if issues:
        sys.exit("debug_assert audit:\n" + "\n".join(issues))
    print("debug_assert audit: ok")
