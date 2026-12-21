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
MACRO_RE = re.compile(r"\b(debug_assert(?:_eq|_ne)?)\s*!\s*([(\[{])")
MATCHING = {"(": ")", "[": "]", "{": "}"}
_NON_CODE_RE = re.compile(
    r"//[^\n]*"
    r"|/\*"
    r'|(?<![A-Za-z0-9_])[bc]?r(#*)"'
    r'|(?:(?<![A-Za-z0-9_])[bc])?"(?:\\[\s\S]|[^"\\])*"'
    r"|(?:(?<![A-Za-z0-9_])b)?'(?:\\(?:x[0-9a-fA-F]{2}|u\{[0-9a-fA-F_]+\}|.)|[^'\\\n])'"
)
_BLOCK_COMMENT_MARK = re.compile(r"/\*|\*/")
_NON_NEWLINE_RE = re.compile(r"[^\n]+")


def _blank_preserving_newlines(segment: str) -> str:
    if "\n" not in segment:
        return " " * len(segment)
    return _NON_NEWLINE_RE.sub(lambda m: " " * len(m.group(0)), segment)


def strip_non_code(text: str) -> str:
    """Replace comments, string literals, and char literals with spaces while preserving line numbers."""
    out: list[str] = []
    n = len(text)
    pos = 0
    while pos < n:
        match = _NON_CODE_RE.search(text, pos)
        if match is None:
            out.append(text[pos:])
            break
        start, end = match.span()
        if start > pos:
            out.append(text[pos:start])
        token = match.group(0)
        if token == "/*":
            depth = 1
            cur = end
            while cur < n and depth > 0:
                mark = _BLOCK_COMMENT_MARK.search(text, cur)
                if mark is None:
                    cur = n
                    break
                cur = mark.end()
                depth += 1 if mark.group(0) == "/*" else -1
            out.append(_blank_preserving_newlines(text[start:cur]))
            pos = cur
        elif match.group(1) is not None:
            closer = '"' + match.group(1)
            close_idx = text.find(closer, end)
            cur = n if close_idx == -1 else close_idx + len(closer)
            out.append(_blank_preserving_newlines(text[start:cur]))
            pos = cur
        else:
            out.append(_blank_preserving_newlines(token))
            pos = end
    return "".join(out)


def audit_source(text: str, label: str) -> list[str]:
    if "debug_assert" not in text:
        return []
    cleaned = strip_non_code(text)
    problems: list[str] = []
    for match in MACRO_RE.finditer(cleaned):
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
