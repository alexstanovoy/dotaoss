#!/usr/bin/env python3
"""Reject tests whose result depends on how fast the machine runs them.

A busy machine stalls any thread for seconds, so a test may not sleep, compare elapsed time, or give something a short
while to happen. It waits for the event itself, or moves a clock of its own: a paused `tokio` runtime, `HeldTime` for a
server over real sockets, `VirtualClock` for a match. A wait that could hang is bounded by `hang_guard()`
(`dotaoss_dev_features`), which only ends a deadlock.

Rust test code is a `tests/` directory, a `tests.rs` or `*_tests.rs` file, and what `#[cfg(test)]` or `#[test]` marks.
Python test code is `test_*.py`. The rules:

  sleep           `thread::sleep`, `time.sleep`, or a `tokio` sleep on a clock that runs
  tokio-timer     a `tokio` timeout or interval on a clock that runs, unless it is the hang guard
  bounded-wait    `recv_timeout` and its like with a limit that is not the hang guard
  clock-read      `Instant::now()`, but for a deadline of one hang guard, and Python's clocks alike
  elapsed         `.elapsed()` compared with something
  live-deadlines  `AdmissionDeadlines::start()`: the runtime of a server whose deadlines run
  live-deadline   a short real deadline for a Lua worker that counts from before its request was sent
  short-window    a server's idle, lobby, pick or empty-match window of under a minute on a clock that runs
  shared-count    a `GlobalAlloc` that counts in an atomic: the threads of the test harness allocate whenever the machine
                  lets them, so the count belongs in a `thread_local`
  short-timeout   a Python `timeout=` between 0 and 600 seconds: what it bounds may be a compiler on a busy machine

A test that must break a rule is listed in `wall_clock_escapes.json` with the reason its result holds on any machine. The
file's `cap` is the number of its entries and never rises above the cap of the main branch.
"""

import argparse
import ast
from bisect import bisect_right
from dataclasses import dataclass
import json
from pathlib import Path
import re
import subprocess
import sys

from debug_assert_audit import strip_non_code

ROOT = Path(__file__).resolve().parents[1]
ESCAPES = Path("tools/wall_clock_escapes.json")
RUST_ROOTS = ("crates", "fuzz", "tools")
PYTHON_ROOTS = ("tools", "fuzz")
SHORTEST_GUARD_SECONDS = 60
SHORTEST_PYTHON_GUARD_SECONDS = 600
MIN_REASON_LENGTH = 40

TEST_ATTRIBUTE = re.compile(r"#\[\s*(?:cfg\s*\((?P<cfg>[^\]]*)\)|(?:tokio::)?test\b[^\]]*)\s*\]")
ATTRIBUTE = re.compile(r"(?:\s*#\[(?:[^\[\]]|\[[^\]]*\])*\])*\s*")
ITEM = re.compile(r"(?:pub|fn|mod|impl|struct|enum|union|trait|use|const|static|type|unsafe|async|extern|macro_rules)\b")
MARKS = re.compile(r"[;{(\[)}\]]")
MARKS_OF_A_PART = re.compile(r"[;,{(\[)}\]]")
TIMING = re.compile(r"sleep|timeout|interval|Instant|SystemTime|elapsed|AdmissionDeadlines|empty_after|start_after|hello_deadline|GlobalAlloc"
                    r"|pick_time|native_team|with_live_deadline")
FUNCTION = re.compile(r"\bfn\s+(?P<name>\w+)")
GUARD_CALL = re.compile(r"(?:\w+::)*hang_guard\(\)")
CONSTANT = re.compile(r"\bconst\s+(?P<name>\w+)\s*:\s*(?:\w+::)*Duration\s*=\s*(?P<value>[^;]+);")
PAUSED = re.compile(r"start_paused\s*(?:=\s*true|\(\s*true\s*\))|\btime::pause\s*\(|\bstart_held\s*\(")
# A clock that the test moves, or a time that the caller of a helper tells it.
OWN_CLOCK = re.compile(r"\b(?:HeldTime|VirtualClock|MemoryHost)\b|\bfn\s+\w+\s*\([^)]*:\s*(?:\w+\s*::\s*)*MonoTime\b")
SLEEP_IMPORT = re.compile(r"\buse\s+(?:std|tokio)::[^;]*\bsleep\b[^;]*;")
CALL = re.compile(r"(?P<path>(?:\b\w+\s*::\s*)*|\.\s*)\b(?P<name>\w+)\s*\(")
BOUNDED_WAITS = {
    "recv_timeout", "wait_timeout", "wait_timeout_while", "wait_timeout_ms", "park_timeout", "connect_timeout",
    "set_read_timeout", "set_write_timeout",
}
ALLOCATOR = re.compile(r"\bimpl\s+(?:\w+::)*GlobalAlloc\s+for\b")
ATOMIC_CHANGE = re.compile(r"\.\s*(?P<name>fetch_\w+|store|swap|compare_exchange\w*)\s*\(")
WORKER_DEADLINES = {"native_team", "with_live_deadline"}
TOKIO_TIMERS = {"timeout", "timeout_at", "interval", "interval_at"}
WINDOW = re.compile(
    r"\b(?P<name>idle_timeout|empty_after|start_after|hello_deadline|pick_time)\s*[:=]\s*(?:Some\s*\(\s*)?"
    r"(?:\w+::)*Duration::from_(?P<unit>nanos|micros|millis|secs)\s*\(\s*(?P<count>[\d_]+)"
)
UNIT_SECONDS = {"nanos": 1e-9, "micros": 1e-6, "millis": 1e-3, "secs": 1.0}
PYTHON_CLOCKS = {"monotonic", "monotonic_ns", "perf_counter", "perf_counter_ns", "time", "time_ns"}


@dataclass(frozen=True, order=True)
class Finding:
    file: str
    line: int
    symbol: str
    rule: str
    text: str

    def __str__(self) -> str:
        return f"{self.file}:{self.line}: [{self.rule}] in `{self.symbol}`: {self.text}"


def closing(text: str, start: int) -> int:
    """The offset just past the bracket that closes the one at `start`."""
    pairs = {"(": ")", "{": "}", "[": "]"}
    opener, closer, depth = text[start], pairs[text[start]], 0
    for mark in re.compile(re.escape(opener) + "|" + re.escape(closer)).finditer(text, start):
        depth += 1 if mark.group() == opener else -1
        if depth == 0:
            return mark.end()
    return len(text)


def item_end(text: str, start: int) -> int:
    """The end of what an attribute that ends at `start` marks: a body's, a semicolon, or a field's comma."""
    head = ATTRIBUTE.match(text, start)
    position = head.end() if head else start
    marks = MARKS if ITEM.match(text, position) else MARKS_OF_A_PART
    while mark := marks.search(text, position):
        if mark.group() not in "({[":
            return mark.start() if mark.group() in ")}]" else mark.end()
        position = closing(text, mark.start())
        if mark.group() == "{":
            return position
    return len(text)


def body_end(text: str, start: int) -> int:
    """The end of the function whose name ends at `start`: its body's, or its semicolon's."""
    position = start
    while mark := MARKS.search(text, position):
        if mark.group() not in "({[":
            return mark.end()
        position = closing(text, mark.start())
        if mark.group() == "{":
            return position
    return len(text)


def is_test_file(relative: Path) -> bool:
    return "tests" in relative.parts[:-1] or relative.stem == "tests" or relative.stem.endswith("_tests")


class RustSource:
    """One Rust file: its code without comments and strings, its functions and which of it is test code."""

    def __init__(self, relative: Path, text: str):
        self.file = relative.as_posix()
        self.lines = text.splitlines()
        self.timed = bool(TIMING.search(text))
        self.code = strip_non_code(text) if self.timed or "Duration" in text else ""
        self.constants = {found["name"]: found["value"].strip() for found in CONSTANT.finditer(self.code)}
        if not self.timed:
            self.spans = []
            return
        self.newlines = [at for at, char in enumerate(self.code) if char == "\n"]
        self.functions = [
            (found.start(), body_end(self.code, found.end()), found["name"]) for found in FUNCTION.finditer(self.code)
        ]
        self.imports_sleep = bool(SLEEP_IMPORT.search(self.code))
        self.spans = [(0, len(self.code))] if is_test_file(relative) else list(self.marked_spans())
        self.pausing = {name for start, end, name in self.functions if PAUSED.search(self.code, start, end)}
        self.timing = {name for start, end, name in self.functions if OWN_CLOCK.search(self.code, start, end)}

    def marked_spans(self):
        for found in TEST_ATTRIBUTE.finditer(self.code):
            condition = found["cfg"]
            if condition is not None and (not re.search(r"\btest\b", condition) or re.search(r"\bnot\s*\(\s*test\b", condition)):
                continue
            yield found.start(), item_end(self.code, found.end())

    def line(self, offset: int) -> int:
        return bisect_right(self.newlines, offset - 1) + 1

    def enclosing(self, offset: int) -> list[tuple[int, int, str]]:
        return [function for function in self.functions if function[0] <= offset < function[1]]

    def symbol(self, offset: int) -> str:
        around = self.enclosing(offset)
        return max(around)[2] if around else "(file)"

    def paused(self, offset: int) -> bool:
        """Whether the function around `offset` runs on a paused clock: it, its attributes or a helper it calls stops it."""
        for start, end, name in self.enclosing(offset):
            head = max(self.code.rfind("}", 0, start), self.code.rfind(";", 0, start)) + 1
            if name in self.pausing or PAUSED.search(self.code, head, end):
                return True
            if any(re.search(rf"\b{helper}\s*\(", self.code[start:end]) for helper in self.pausing):
                return True
        return False

    def keeps_its_own_time(self, offset: int) -> bool:
        """Whether the function around `offset`, or a helper of this file that it calls, has a clock of its own."""
        return any(
            OWN_CLOCK.search(self.code, start, end)
            or any(re.search(rf"(?:(?<![\w:.])|\bself\s*\.\s*|\bSelf\s*::\s*){helper}\s*\(", self.code[start:end]) for helper in self.timing)
            for start, end, _ in self.enclosing(offset)
        )


class RustTests:
    """The test code of every crate, scanned together: a constant may live in another file of its crate."""

    def __init__(self, sources: dict[Path, str]):
        self.sources = {path: RustSource(path, text) for path, text in sources.items()}

    def is_guard(self, path: Path, expression: str) -> bool:
        seen = set()
        while True:
            expression = re.sub(r"\s+", "", expression)
            wrapped = re.fullmatch(r"Some\((.*)\)", expression)
            expression = wrapped[1] if wrapped else expression
            if expression == "None" or GUARD_CALL.fullmatch(expression):
                return True
            name = expression.rsplit("::", 1)[-1]
            if not re.fullmatch(r"[A-Z][A-Z0-9_]*", name) or name in seen:
                return False
            seen.add(name)
            values = self.definitions(path, name)
            if len(values) != 1:
                return False
            expression = values.pop()

    def definitions(self, path: Path, name: str) -> set[str]:
        own = self.sources[path].constants
        if name in own:
            return {own[name]}
        crate = path.parts[:2]
        return {
            source.constants[name] for other, source in self.sources.items() if other.parts[:2] == crate and name in source.constants
        }

    def findings(self) -> list[Finding]:
        found = set()
        for path, source in self.sources.items():
            for start, end in source.spans:
                found.update(self.calls(path, source, start, end))
                found.update(self.windows(source, start, end))
                found.update(self.allocators(source, start, end))
        return sorted(found)

    def windows(self, source: RustSource, start: int, end: int):
        for window in WINDOW.finditer(source.code, start, end):
            seconds = int(window["count"].replace("_", "")) * UNIT_SECONDS[window["unit"]]
            if 0 < seconds < SHORTEST_GUARD_SECONDS and not source.keeps_its_own_time(window.start()):
                yield self.finding(source, window.start(), "short-window")

    def allocators(self, source: RustSource, start: int, end: int):
        for allocator in ALLOCATOR.finditer(source.code, start, end):
            for change in ATOMIC_CHANGE.finditer(source.code, allocator.end(), body_end(source.code, allocator.end())):
                yield self.finding(source, change.start("name"), "shared-count")

    def calls(self, path: Path, source: RustSource, start: int, end: int):
        for call in CALL.finditer(source.code, start, end):
            if re.search(r"\bfn\s+$", source.code[max(0, call.start() - 8):call.start("name")]):
                continue
            opening = call.end() - 1
            after = closing(source.code, opening)
            arguments = source.code[opening + 1:after - 1]
            rule = self.broken_rule(path, source, call, arguments, after)
            if rule:
                yield self.finding(source, call.start("name"), rule)

    def broken_rule(self, path: Path, source: RustSource, call: re.Match, arguments: str, after: int) -> str | None:
        name, qualifier = call["name"], re.sub(r"\s+", "", call["path"])
        at = call.start("name")
        method = qualifier.endswith(".") or source.code[:at].rstrip().endswith(".")
        limits = [argument.strip() for argument in split_arguments(arguments)]
        if name in ("sleep", "sleep_until") and not method:
            asleep = qualifier.endswith(("thread::", "time::")) or (not qualifier and source.imports_sleep)
            return "sleep" if asleep and not source.paused(at) else None
        if name in TOKIO_TIMERS and not method:
            if not (qualifier.endswith("time::") or (not qualifier and re.search(r"\buse\s+tokio::time\b", source.code))):
                return None
            guarded = name == "timeout" and limits and self.is_guard(path, limits[0])
            return None if guarded or source.paused(at) else "tokio-timer"
        if name in BOUNDED_WAITS:
            return None if any(self.is_guard(path, limit) for limit in limits) else "bounded-wait"
        if name == "now" and qualifier.endswith(("Instant::", "SystemTime::")):
            return None if source.paused(at) or self.is_guard_deadline(path, source, at, after) else "clock-read"
        if name == "elapsed" and method:
            compared = re.match(r"\s*(?:[<>]=?|\.(?:cmp|partial_cmp|lt|le|gt|ge)\b)", source.code[after:after + 40])
            reads_clock = re.search(r"\b(?:Instant|SystemTime)\b", source.code)
            return "elapsed" if compared and reads_clock and not source.paused(at) else None
        if name in WORKER_DEADLINES:
            return "live-deadline" if limits and re.match(r"(?:\w+::)*Duration::from_\w+\s*\(", limits[-1]) else None
        if name == "start" and qualifier.endswith("AdmissionDeadlines::"):
            return "live-deadlines"
        return None

    def is_guard_deadline(self, path: Path, source: RustSource, at: int, after: int) -> bool:
        """`Instant::now() + GUARD`, or a comparison of `Instant::now()` with a deadline that is one."""
        rest = source.code[after:after + 200]
        added = re.match(r"\s*\+\s*([\w:]+(?:\(\))?)", rest)
        if added:
            return self.is_guard(path, added[1])
        compared = re.match(r"\s*[<>]=?\s*(\w+)\b", rest)
        if not compared:
            return False
        start, end, _ = max(source.enclosing(at), default=(0, len(source.code), ""))
        deadline = re.compile(rf"\blet\s+{compared[1]}\s*=\s*(?:\w+::)*Instant::now\(\)\s*\+\s*([\w:]+(?:\(\))?)\s*;")
        set_to = deadline.search(source.code, start, end)
        return bool(set_to) and self.is_guard(path, set_to[1])

    @staticmethod
    def finding(source: RustSource, offset: int, rule: str) -> Finding:
        line = source.line(offset)
        return Finding(source.file, line, source.symbol(offset), rule, source.lines[line - 1].strip())


def split_arguments(text: str) -> list[str]:
    parts, depth, last = [], 0, 0
    for at, char in enumerate(text):
        depth += (char in "([{") - (char in ")]}")
        if char == "," and depth == 0:
            parts.append(text[last:at])
            last = at + 1
    return [part for part in (*parts, text[last:]) if part.strip()]


class PythonTests(ast.NodeVisitor):
    """The timing calls of one Python test file."""

    def __init__(self, relative: Path, text: str):
        self.file = relative.as_posix()
        self.lines = text.splitlines()
        self.scope: list[str] = []
        self.found: set[Finding] = set()
        self.guards: set[int] = set()
        tree = ast.parse(text)
        self.constants = {
            target.id: node.value.value
            for node in tree.body
            if isinstance(node, ast.Assign) and isinstance(node.value, ast.Constant)
            for target in node.targets
            if isinstance(target, ast.Name)
        }
        self.from_time = {
            alias.asname or alias.name
            for node in ast.walk(tree)
            if isinstance(node, ast.ImportFrom) and node.module == "time"
            for alias in node.names
        }
        self.visit(tree)

    def visit_scope(self, node):
        self.scope.append(node.name)
        self.generic_visit(node)
        self.scope.pop()

    visit_FunctionDef = visit_AsyncFunctionDef = visit_ClassDef = visit_scope

    def number(self, node: ast.expr) -> float | None:
        value = self.constants.get(node.id) if isinstance(node, ast.Name) else getattr(node, "value", None)
        return value if isinstance(value, (int, float)) and not isinstance(value, bool) else None

    def visit_BinOp(self, node: ast.BinOp):
        limit = self.number(node.right)
        if isinstance(node.op, ast.Add) and limit is not None and limit >= SHORTEST_PYTHON_GUARD_SECONDS:
            self.guards.add(id(node.left))
        self.generic_visit(node)

    def visit_Compare(self, node: ast.Compare):
        # What a clock is compared with is a deadline, which is judged where it is set.
        if all(isinstance(side, (ast.Name, ast.Call)) for side in (node.left, *node.comparators)):
            self.guards.update(id(side) for side in (node.left, *node.comparators))
        self.generic_visit(node)

    def visit_Call(self, node: ast.Call):
        function = node.func
        name = function.attr if isinstance(function, ast.Attribute) else getattr(function, "id", "")
        timed = isinstance(function, ast.Attribute) and isinstance(function.value, ast.Name) and function.value.id == "time"
        timed = timed or (isinstance(function, ast.Name) and name in self.from_time)
        if timed and name == "sleep":
            self.report(node, "sleep")
        elif timed and name in PYTHON_CLOCKS and id(node) not in self.guards:
            self.report(node, "clock-read")
        for keyword in node.keywords:
            limit = self.number(keyword.value)
            if keyword.arg and re.search(r"(?:^|_)timeout$", keyword.arg) and limit is not None and 0 < limit < SHORTEST_PYTHON_GUARD_SECONDS:
                self.report(keyword.value, "short-timeout")
        self.generic_visit(node)

    def report(self, node: ast.expr, rule: str):
        symbol = self.scope[-1] if self.scope else "(file)"
        self.found.add(Finding(self.file, node.lineno, symbol, rule, self.lines[node.lineno - 1].strip()))


def tracked(root: Path) -> list[Path]:
    """The files git knows or would add: never a build directory's."""
    listed = subprocess.run(
        ["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard", "--", "*.rs", "*.py"],
        cwd=root, check=True, capture_output=True, text=True,
    ).stdout
    return sorted({Path(name) for name in listed.split("\0") if name and (root / name).is_file()})


def scan(root: Path, files: list[Path]) -> list[Finding]:
    rust = {path: (root / path).read_text() for path in files if path.suffix == ".rs" and path.parts[0] in RUST_ROOTS}
    python = [path for path in files if path.name.startswith("test_") and path.suffix == ".py" and path.parts[0] in PYTHON_ROOTS]
    python = [path for path in python if path.name != "test_groups.py"]  # the runner of the test groups, not a test
    found = RustTests(rust).findings()
    for path in python:
        found.extend(PythonTests(path, (root / path).read_text()).found)
    return sorted(found)


def main_branch_cap(root: Path) -> int | None:
    """The cap where this branch left the main one, or none before the file came."""
    for branch in ("origin/main", "main"):
        base = subprocess.run(["git", "merge-base", "HEAD", branch], cwd=root, capture_output=True, text=True)
        if base.returncode == 0:
            shown = subprocess.run(["git", "show", f"{base.stdout.strip()}:{ESCAPES}"], cwd=root, capture_output=True, text=True)
            return json.loads(shown.stdout)["cap"] if shown.returncode == 0 else None
    return None


def judge(findings: list[Finding], ledger: dict, earlier_cap: int | None) -> list[str]:
    """What is wrong: findings no escape covers, escapes that are vague, stale or doubled, and a cap that is not theirs."""
    problems, covered = [], {}
    for escape in ledger["escapes"]:
        key = (escape["file"], escape["symbol"], escape["rule"])
        if key in covered:
            problems.append(f"{ESCAPES}: {key} is listed twice")
        if len(escape["reason"].strip()) < MIN_REASON_LENGTH:
            problems.append(f"{ESCAPES}: {key} does not say why its result holds on any machine")
        covered[key] = False
    for finding in findings:
        key = (finding.file, finding.symbol, finding.rule)
        if key in covered:
            covered[key] = True
        else:
            problems.append(str(finding))
    problems += [f"{ESCAPES}: {key} matches nothing: remove it and lower the cap" for key, used in covered.items() if not used]
    if ledger["cap"] != len(ledger["escapes"]):
        problems.append(f"{ESCAPES}: the cap is {ledger['cap']} for {len(ledger['escapes'])} escapes: they must be equal")
    if earlier_cap is not None and ledger["cap"] > earlier_cap:
        problems.append(f"{ESCAPES}: the cap rose from {earlier_cap} to {ledger['cap']}: it may only fall")
    return problems


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Reject tests whose result depends on the wall clock.")
    parser.add_argument("--root", type=Path, default=ROOT)
    root = parser.parse_args(argv).root
    findings = scan(root, tracked(root))
    problems = judge(findings, json.loads((root / ESCAPES).read_text()), main_branch_cap(root))
    if problems:
        print("\n".join(problems), file=sys.stderr)
        print(
            f"no_wall_clock_tests: {len(problems)} problems. Wait for the event, move a paused or held clock, or bound a wait "
            "with hang_guard() (see tools/no_wall_clock_tests.py)", file=sys.stderr,
        )
        return 1
    print(f"no_wall_clock_tests: ok ({len(findings)} escaped)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
