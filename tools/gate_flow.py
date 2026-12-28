"""How tools/gate runs its steps (tools/gate_steps.py): once for each content of the tree, in three phases, each only if all of
the one before it passed. The static checks and then clippy tell all that they find; of what builds and tests, the first failure
stops the rest.

What passed is remembered for each step and each content of the tree and of the repositories beside it that it builds on, in
the repository's common git directory. So a run after a failure goes on where it stopped, `extended` runs only what `standard`
did not, and `full` what neither did. Only one gate runs in a worktree at a time.
"""

import argparse
import contextlib
from dataclasses import dataclass, field
import fcntl
import functools
import hashlib
import json
import os
from pathlib import Path
import re
import select
import shlex
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time
import tomllib

import gate_steps
from gate_steps import LANES, LINT, STATIC, Plan, Step

ROOT = Path(__file__).resolve().parents[1]
TREES_KEPT = 200
STATIC_AT_ONCE = 8
LANES_AT_ONCE = 4
SHOWN_FILES = 12
TOLD_TOGETHER = (STATIC, LINT)  # the lanes in which one failure does not stop the others
SHOWN_LINES = 40
STOP_SECONDS = 10
STEP_SECONDS = 3 * 3600  # a hang guard
# By which a git hook tells the git commands in it where their repository is.
GIT_PLACES = {"GIT_DIR", "GIT_WORK_TREE", "GIT_COMMON_DIR", "GIT_INDEX_FILE", "GIT_OBJECT_DIRECTORY", "GIT_ALTERNATE_OBJECT_DIRECTORIES", "GIT_PREFIX"}
# What a caller's environment may carry over from recording or tracing a pin, from a shorter run of the fuzzers or proofs, or
# from a build with other compiler flags: what passes with it does not pass for anybody else, so none of it reaches a step.
SCRUBBED = re.compile(
    r"DOTAOSS_(?:COVERAGE|WORKSHOP)_(?!CACHE_DIR$|GIT_CACHE$)|GATE_"
    r"|(?:FUZZ_SMOKE_RUNS|FUZZ_SMOKE_PROFILE|KANI_MEM_LIMIT_KB|KANI_HARNESS_TIMEOUT)$"
    r"|(?:CARGO_(?:ENCODED|BUILD|TARGET_\w+)_|HEAVY_EXTRA_)?RUST(?:DOC)?FLAGS$"
)


class Refusal(Exception):
    """A gate that cannot start or go on: the exit status and what is wrong."""

    def __init__(self, status: int, message: str):
        super().__init__(message)
        self.status = status


def git(*arguments: str, cwd: Path = ROOT, environment: dict[str, str] | None = None) -> str:
    """What git says about the repository `cwd` is in, whichever one a hook that runs the gate names."""
    around = {name: value for name, value in os.environ.items() if name not in GIT_PLACES}
    done = subprocess.run(["git", *arguments], cwd=cwd, env=around | (environment or {}), capture_output=True, text=True)
    if done.returncode != 0:
        raise Refusal(2, f"GATE-FAIL git {' '.join(arguments[:2])}: {done.stderr.strip()}")
    return done.stdout.strip()


def git_path(name: str, cwd: Path = ROOT) -> Path:
    return (cwd / git("rev-parse", "--git-path", name, cwd=cwd)).resolve()


# --- what is checked ---------------------------------------------------------------------------------------------------------


def repository_of(directory: Path) -> Path | None:
    """The top of the repository that has the files of `directory`: none if it is in no repository, or in one that ignores it."""
    try:
        top = Path(git("rev-parse", "--show-toplevel", cwd=directory)).resolve()
    except Refusal:
        return None
    with contextlib.suppress(Refusal):
        git("check-ignore", "-q", ".", cwd=directory)
        return None
    return top


class Source:
    """A directory whose files decide what the steps find: this repository, or one beside it that a manifest names by its
    path. What is read of it changes no file there."""

    def __init__(self, directory: Path):
        top = repository_of(directory) if directory.is_dir() else None
        self.root = top or directory
        self.name = "." if self.root == ROOT else self.root.name
        self.index = top and git_path("index", top)
        self.objects = top and git_path("objects", top)

    @contextlib.contextmanager
    def scratch_index(self):
        """The environment of a git that keeps its index and new objects to itself."""
        with tempfile.TemporaryDirectory() as scratch:
            index, objects = Path(scratch) / "index", Path(scratch) / "objects"
            objects.mkdir()
            own = {"GIT_INDEX_FILE": str(index), "GIT_OBJECT_DIRECTORY": str(objects)}
            if self.index is None:  # in no repository: git lists it as a worktree of this one
                yield own | {"GIT_DIR": git("rev-parse", "--absolute-git-dir"), "GIT_WORK_TREE": str(self.root)}
                return
            with contextlib.suppress(FileNotFoundError):
                shutil.copy2(self.index, index)  # with its date: git reads a file again that is not older than the index
            yield own | {"GIT_ALTERNATE_OBJECT_DIRECTORIES": str(self.objects)}

    def tree(self) -> str:
        """git's own hash of the tracked and the not ignored new files. A file kept different from the commit on purpose
        (skip-worktree) counts as the commit has it."""
        if not self.root.is_dir():
            return "absent"
        with self.scratch_index() as environment:
            git("add", "--all", "--", ".", cwd=self.root, environment=environment)
            return git("write-tree", cwd=self.root, environment=environment)

    def named_outside(self) -> set[Path]:
        """The directories outside this one that its manifests name by their paths."""
        if not self.root.is_dir():
            return set()
        with self.scratch_index() as environment:
            listed = git("ls-files", "-z", "--cached", "--others", "--exclude-standard", "--", "Cargo.toml", "*/Cargo.toml", cwd=self.root, environment=environment)
        found = set()
        for manifest in (self.root / name for name in listed.split("\0") if name and (self.root / name).is_file()):
            try:
                named = [(manifest.parent / path).resolve() for path in paths_in(tomllib.loads(manifest.read_text()))]
            except (OSError, ValueError) as error:
                raise Refusal(2, f"GATE-FAIL {os.path.relpath(manifest, ROOT)}: {error}") from None
            found |= {path.parent if path.is_file() else path for path in named if not path.is_relative_to(self.root)}
        return found


def paths_in(table: object) -> list[str]:
    """Every `path` in a manifest: of a dependency of any kind, of a patch, of a target's source."""
    if isinstance(table, dict):
        return [path for key, value in table.items() for path in ([value] if key == "path" and isinstance(value, str) else paths_in(value))]
    return [path for each in table for path in paths_in(each)] if isinstance(table, list) else []


@functools.cache
def sources() -> tuple[Source, ...]:
    """This repository, then by name every one that it builds on by path, or that those build on. A gate asks once: for
    another answer a manifest in one of them has to change, and that is a change of what is checked."""
    own = Source(ROOT)
    found, pending = {own.root: own}, [own]
    while pending:
        for directory in pending.pop().named_outside():
            source = Source(directory)
            if source.root not in found:
                found[source.root] = source
                pending.append(source)
    return own, *sorted((source for source in found.values() if source is not own), key=lambda source: (source.name, source.root))


def tree_key() -> str:
    """The name of all that is checked: of the content of this repository and of those that it builds on by path."""
    return hashlib.sha256("".join(f"{source.name}\t{source.tree()}\n" for source in sources()).encode()).hexdigest()


def default_base() -> str:
    found = subprocess.run(["git", "rev-parse", "-q", "--verify", "origin/main"], cwd=ROOT, capture_output=True)
    return "origin/main" if found.returncode == 0 else "main"


def changed_files(base: str) -> tuple[str, ...]:
    merge_base = git("merge-base", "HEAD", base)
    listed = git("diff", "--name-only", "--no-renames", merge_base) + "\n" + git("ls-files", "--others", "--exclude-standard")
    return tuple(sorted({name for name in listed.splitlines() if name}))


def read_plan(reach: str | None, base: str) -> Plan:
    """What the change selects within `reach`, or everything without one. A plan that is not whole cannot stand for a pass."""
    asked = (f"--{reach}", "--base", base) if reach else ("--all",)
    planned = subprocess.run([sys.executable, "-B", "tools/test_groups.py", "plan", *asked], cwd=ROOT, capture_output=True, text=True)
    plan = plan_of(planned.stdout.splitlines(), reach, base, changed_files(base) if reach else ()) if planned.returncode == 0 else None
    if plan is None:
        raise Refusal(2, f"GATE-FAIL plan (tools/test_groups.py plan {' '.join(asked)}): {(planned.stderr or planned.stdout).strip()[-2000:]}")
    return plan


def read_targets(base: str) -> Plan:
    """What the change itself calls for: its own crates and a few tests. A file that selects everything elsewhere does not here."""
    asked = ("plan", "--base", base)
    planned = subprocess.run([sys.executable, "-B", "tools/gate_targets.py", *asked], cwd=ROOT, capture_output=True, text=True)
    plan = targets_of(planned.stdout, base, changed_files(base)) if planned.returncode == 0 else None
    if plan is None:
        raise Refusal(2, f"GATE-FAIL plan (tools/gate_targets.py {' '.join(asked)}): {(planned.stderr or planned.stdout).strip()[-2000:]}")
    return plan


def targets_of(told: str, base: str, changed: tuple[str, ...]) -> Plan | None:
    """The plan of `pregate`, or none when it is not whole."""
    try:
        chosen, skipped, tests, later = (json.loads(told)[name] for name in ("steps", "skipped", "tests", "later"))
        words = (*chosen, *chosen.values(), *skipped, *skipped.values(), *tests, *later)
    except (ValueError, KeyError, TypeError, AttributeError):
        return None
    if not all(isinstance(each, str) for each in words):
        return None
    crates = tuple(name.removeprefix("clippy:") for name in chosen if name.startswith("clippy:"))
    return Plan(("--direct",), ("--base", base), (), crates, False, "pregate", changed, chosen=chosen, skipped=skipped, tests=tuple(tests), later=tuple(later))


def plan_of(rows: list[str], reach: str | None, base: str, changed: tuple[str, ...]) -> Plan | None:
    """The plan that `rows` tell, or none when they are not what was asked for: a stamp of one reach must not stand for another."""
    whole = not rows or rows[0] != f"reach {reach}"
    everything = "reach everything .+" if reach else "reach everything"  # a change selects it by a file, --all by none
    looked, scope = (everything, "full") if whole else (f"reach {reach}", rf"{reach}-[0-9a-f]{{16}}")
    shapes = (looked, r"groups( [a-zA-Z0-9_-]+)* ?", r"crates( [a-zA-Z0-9_-]+)* ?", r"fuzz [01]", f"scope {scope}")
    if len(rows) != len(shapes) or not all(re.fullmatch(shape, row) for shape, row in zip(shapes, rows)):
        return None
    groups, crates, fuzz, scopes = (tuple(row.split()[1:]) for row in rows[1:])
    options, selection = ((f"--{reach}",), ("--base", base)) if reach else ((), ("--all",))
    forced_by = rows[0].removeprefix("reach everything").strip() if whole else ""
    return Plan(options, selection, groups, crates, fuzz == ("1",), scopes[0], changed, forced_by)


# --- one gate at a time ------------------------------------------------------------------------------------------------------


@contextlib.contextmanager
def only_gate_of_this_worktree(tier: str):
    """Holds the worktree's gate lock, or says at once which gate does. A step that calls the gate ends here too."""
    path = git_path("gate.lock")
    handle = os.open(path, os.O_RDWR | os.O_CREAT | os.O_NOFOLLOW | os.O_CLOEXEC, 0o600)
    try:
        try:
            fcntl.flock(handle, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            holder = os.pread(handle, 4096, 0).decode(errors="replace").strip() or "PID unknown"
            raise Refusal(75, f"GATE-REFUSED: a gate already runs in this worktree ({holder}); wait for it, or stop it") from None
        os.ftruncate(handle, 0)
        os.pwrite(handle, f"PID {os.getpid()}, tier {tier}\n".encode(), 0)
        yield
    finally:
        os.close(handle)


# --- what passed -------------------------------------------------------------------------------------------------------------


def age_key(path: Path) -> int:
    """When a file was last written: before any other, if a gate of another worktree has pruned it meanwhile."""
    try:
        return path.stat().st_mtime_ns
    except FileNotFoundError:
        return 0


class Passed:
    """The units that passed with one content of the tree. A file for each content, a line for each unit."""

    def __init__(self, directory: Path, tree: str):
        self.directory = directory
        self.path = directory / tree
        self.lock = threading.Lock()
        with contextlib.suppress(FileNotFoundError):
            os.utime(self.path)
        try:
            self.units = {line.split("\t")[0] for line in self.path.read_text().splitlines() if line.endswith("\tok")}
        except FileNotFoundError:
            self.units = set()

    def snapshot(self) -> frozenset[str]:
        """The units that have passed by now: other threads go on adding to them."""
        with self.lock:
            return frozenset(self.units)

    def add(self, units: list[str]) -> None:
        with self.lock:
            self.directory.mkdir(parents=True, exist_ok=True)
            with open(self.path, "a") as file:  # one write of whole lines: another worktree may add to the same content
                file.write("".join(f"{unit}\t{time.strftime('%FT%T')}\tok\n" for unit in units))
            self.units.update(units)
            by_age = sorted(self.directory.iterdir(), key=age_key, reverse=True)
            for old in by_age[TREES_KEPT:]:
                old.unlink(missing_ok=True)


@dataclass
class Tally:
    ran: list[str] = field(default_factory=list)
    reused: list[str] = field(default_factory=list)
    not_needed: list[str] = field(default_factory=list)


# --- running -----------------------------------------------------------------------------------------------------------------


class Runner:
    """Runs the steps of one gate, a phase after the other."""

    def __init__(self, passed: Passed, tree: str, logs: Path, again: bool, dry_run: bool = False):
        self.passed = passed
        self.tree = tree
        self.logs = logs
        self.again = again
        self.dry_run = dry_run
        self.tally = Tally()
        self.lock = threading.Lock()
        self.failures: list[str] = []
        self.ended = False  # by a failure that stops the other steps
        self.signalled: int | None = None
        self.stopped, self.stop = os.pipe()  # a byte that nobody takes out makes `stopped` readable for every step at once
        os.set_blocking(self.stop, False)

    def close(self) -> None:
        os.close(self.stopped)
        os.close(self.stop)

    def stop_steps(self) -> None:
        with contextlib.suppress(BlockingIOError):  # full: readable as well
            os.write(self.stop, b"\0")

    def is_stopping(self) -> bool:
        """Whether a failure or a signal stops the steps. A signal does before `interrupt` hears of it."""
        return bool(select.select([self.stopped], [], [], 0)[0])

    def interrupt(self, number: int, _frame: object = None) -> None:
        """Handles a signal. It comes in the middle of whatever the main thread does, which may hold the lock or be printing,
        so it takes no lock and prints nothing: `outcome` tells."""
        self.signalled = self.signalled or number
        self.stop_steps()

    def outcome(self) -> str | None:
        """What stopped the gate, if anything did: a line for each failure."""
        stopping = self.is_stopping()  # asked first: `interrupt` has run by the time that this is told
        if self.signalled is not None:
            self.fail(f"GATE-FAIL interrupted by {signal.Signals(self.signalled).name}")
        elif stopping and not self.failures:  # by a signal that is another's: the steps were stopped all the same
            self.fail("GATE-FAIL stopped by signal")
        return "\n".join(failure.splitlines()[0] for failure in self.failures) or None

    def left(self, step: Step) -> tuple[str, ...]:
        """The units of `step` that did not pass yet with this tree."""
        if self.again or not step.remembered:
            return tuple(step.parts())
        passed = self.passed.snapshot()
        if not passed.isdisjoint(step.also_checked_by):
            return ()
        return tuple(unit for unit, name in step.parts().items() if name not in passed)

    def say(self, text: str) -> None:
        with self.lock:
            if not self.ended:
                print(text, flush=True)

    def take(self, step: Step) -> None:
        if self.is_stopping():
            return
        if not step.needed:
            self.tally.not_needed.append(step.name)
            self.say(f"  --      {step.name}: not affected ({step.reason})")
            return
        left = self.left(step)
        if not left:
            self.tally.reused.append(step.name)
            self.say(f"  passed  {step.name}: earlier, with this very tree")
            return
        command = step.command(left)
        if self.dry_run:
            self.tally.ran.append(step.name)
            self.say(f"  would   {step.name}: {shlex.join(command)}")
            return
        began = time.monotonic()
        problem = self.execute(step, command)
        changed = self.what_changed() if problem is None else None
        problem = problem or changed
        seconds = time.monotonic() - began
        self.time_step(step, seconds, problem)
        if problem is not None:
            if self.is_stopping():
                return  # by what `outcome` tells
            stops = changed is not None or step.lane not in TOLD_TOGETHER
            self.fail(f"GATE-FAIL {step.name} after {seconds:.0f} s ({problem}; full output: {self.log(step)})", self.log(step), stops)
            return
        self.tally.ran.append(step.name)
        if step.remembered:
            self.passed.add([step.parts()[unit] for unit in left])
        self.say(f"  ok      {step.name} {seconds:.1f} s{self.counted(step)}")

    def execute(self, step: Step, command: list[str]) -> str | None:
        """Runs one step to its end; what is wrong, if anything."""
        environment = {name: value for name, value in os.environ.items() if not SCRUBBED.match(name)} | step.environment
        with open(self.log(step), "wb") as log:
            try:
                process = subprocess.Popen(command, cwd=ROOT, env=environment, stdin=subprocess.DEVNULL, stdout=log, stderr=subprocess.STDOUT,
                                           start_new_session=True)
            except OSError as error:
                return str(error)
            status = self.wait(process)
        if status is None:
            return "stopped" if self.is_stopping() else f"no end after {STEP_SECONDS} s"
        if status != 0 and not (status == 2 and self.was_idle(step)):
            return f"exit status {status}"
        return None

    def what_changed(self) -> str | None:
        """Why nothing is known of a step that passed, if the tree is another one by now."""
        if tree_key() == self.tree:
            return None
        others = ", ".join(source.name for source in sources()[1:])
        return f"the tree changed while it ran, so what it checked is not known (git status --short{f', here and in {others}' if others else ''})"

    def wait(self, process: subprocess.Popen) -> int | None:
        """The exit status of a step, or none when it was stopped: by a failure elsewhere or after STEP_SECONDS. Nothing of
        its process group outlives it. The group is signalled before its leader is reaped: until then its number is its own."""
        ending = os.pidfd_open(process.pid)
        try:
            ready, _, _ = select.select([ending, self.stopped], [], [], STEP_SECONDS)
            ended = ending in ready
            if not ended:
                with contextlib.suppress(ProcessLookupError):
                    os.killpg(process.pid, signal.SIGTERM)
                select.select([ending], [], [], STOP_SECONDS)
            with contextlib.suppress(ProcessLookupError):
                os.killpg(process.pid, signal.SIGKILL)
        finally:
            os.close(ending)
        status = process.wait()
        return status if ended else None

    def log(self, step: Step) -> Path:
        return self.logs / f"{step.name}.log"

    def was_idle(self, step: Step) -> bool:
        return bool(step.idle) and step.idle in self.log(step).read_text(errors="replace")

    def counted(self, step: Step) -> str:
        if self.was_idle(step):
            return f" ({step.idle})"
        output = self.log(step).read_text(errors="replace")
        if step.summary and (said := re.search(step.summary, output)):
            return f" ({said[1]})"
        results = re.findall(r"^test result: \w+\. (\d+) passed; (\d+) failed; (\d+) ignored", output, re.MULTILINE)
        passed, failed, ignored = (sum(int(row[column]) for row in results) for column in range(3))
        return f" ({passed} passed, {failed} failed, {ignored} ignored)" if results else ""

    def time_step(self, step: Step, seconds: float, problem: str | None) -> None:
        with self.lock, open(self.logs / "steps.tsv", "a") as file:
            file.write(f"{time.strftime('%FT%T')}\t{step.name}\t{seconds:.1f}\t{'ok' if problem is None else problem}\n")

    def fail(self, summary: str, log: Path | None = None, stops: bool = True) -> None:
        """Tells a failure. It stops the other steps, unless they shall tell what else is wrong."""
        with self.lock:
            if self.ended:
                return
            self.ended = stops
            self.failures.append(summary)
            if log is not None:
                print("\n".join(log.read_text(errors="replace").splitlines()[-SHOWN_LINES:]))
            print(summary, flush=True)
            if stops:
                self.stop_steps()

    def run(self, steps: list[Step]) -> bool:
        """Runs the steps in three phases, each only if all of the one before it passed: the static ones at once, clippy, and
        the lanes that build side by side. So what a check of seconds finds costs no build. The first two phases run to their
        end and tell all that is wrong in one go; in the last the first failure stops the others."""
        phases = [
            [[step] for step in steps if step.lane == STATIC],
            [[step for step in steps if step.lane == LINT]],
            [[step for step in steps if step.lane == lane] for lane in LANES],
        ]
        for number, works in enumerate(phases):
            self.side_by_side(works, STATIC_AT_ONCE if number == 0 else LANES_AT_ONCE)
            if self.outcome() is not None:
                self.say_what_waits(phases[number + 1:])
                return False
        return True

    def side_by_side(self, works: list[list[Step]], at_once: int) -> None:
        """Runs these works, the steps of each in their order."""
        works = [work for work in works if work]
        queue, shared = iter(works), threading.Lock()
        workers = 1 if self.dry_run else min(at_once, len(works))
        threads = [threading.Thread(target=self.drain, args=(queue, shared)) for _ in range(workers)]
        for thread in threads:
            thread.start()
        for thread in threads:
            thread.join()

    def say_what_waits(self, phases: list[list[list[Step]]]) -> None:
        """What a failure kept from starting."""
        waiting = [step.name for works in phases for work in works for step in work if step.needed and self.left(step)]
        if waiting and not self.is_stopping():
            self.say(f"  --      not started, because that failed: {', '.join(waiting)}")

    def drain(self, queue, shared: threading.Lock) -> None:
        while True:
            with shared:
                work = next(queue, None)
            if work is None:
                return
            for step in work:
                try:
                    self.take(step)
                except BaseException as error:  # the gate itself failed: never a pass
                    self.fail(f"GATE-FAIL {step.name} (the gate: {error!r})")


@contextlib.contextmanager
def stopped_by_signals(runner: Runner):
    """A signal stops the steps by itself: `interrupt` runs in the main thread, which may go to sleep just as the signal comes and
    then waits for the steps with nothing to wake it."""
    earlier = {number: signal.signal(number, runner.interrupt) for number in (signal.SIGINT, signal.SIGTERM)}
    woken = signal.set_wakeup_fd(runner.stop, warn_on_full_buffer=False)
    try:
        yield
    finally:
        signal.set_wakeup_fd(woken)
        for number, handler in earlier.items():
            signal.signal(number, handler)


# --- the audit of the builds -------------------------------------------------------------------------------------------------


class BuildAudit:
    """`heavy`'s check that every build of this gate went through the shared cache with the flags of the configuration, where
    `heavy` is there."""

    def __init__(self, scratch: Path):
        homes = [Path(os.environ["HEAVY_HOME"])] if os.environ.get("HEAVY_HOME") else []
        self.tool = next((home / "build_audit.py" for home in (*homes, ROOT.parent / "heavy") if (home / "build_audit.py").is_file()), None)
        self.baseline = scratch / "builds"

    def command(self, *arguments: str) -> list[str]:
        return [sys.executable, "-B", str(self.tool), *arguments]

    def begin(self) -> str | None:
        if self.tool is None:
            return "no build_audit.py in $HEAVY_HOME or ../heavy"
        done = subprocess.run(self.command("snapshot", "--out", str(self.baseline)), cwd=ROOT, capture_output=True, text=True)
        return None if done.returncode == 0 else f"its snapshot failed: {(done.stderr or done.stdout).strip()[-300:]}"

    def step(self) -> Step:
        flags = [f"--allow-rustflag={flag}" for flag in ("-Cpasses=*", "-Cllvm-args=*", "--cfg=*", "-Cdebug-assertions*", "-Coverflow-checks*", "-Cjump-tables=*", "-Ctarget-cpu=*", "-Zsanitizer=*")]
        target = ROOT / gate_steps.target_directory()
        # A build that went past the cache is a problem. One that found little there is not: what changed has to be compiled.
        command = self.command("check", "--baseline", str(self.baseline), "--workspace", str(ROOT), "--target-dir", str(target), *flags, "--min-hit-rate", "0")
        return Step("build-audit", STATIC, lambda _: command, remembered=False, idle="nothing was built",
                    summary=r"build audit: (\d+ units in .*); no problem")


# --- the command line --------------------------------------------------------------------------------------------------------


def parse(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(prog="tools/gate", description="The checks a change must pass before it is merged or released.")
    parser.add_argument("tier", nargs="?", choices=gate_steps.TIERS, default="standard", help="pregate after an edit: the checks, lints, tests, benches "
                        "and targets that the change calls for by the rules of tools/gate_rules.py; standard (default) while working: the crates the "
                        "change touches, and nothing that builds on them; extended before a merge: every crate that builds on them as well, and what "
                        "takes longer; full before a release: everything, whatever changed")
    parser.add_argument("--wasm", action="store_true", help="also type-check the browser's wasm32 builds of the selected crates (full does)")
    parser.add_argument("--arch", choices=("native", "all"), default="native", help="all: what --wasm does, and again in the release profile (full does)")
    parser.add_argument("--all", action="store_true", help="check every crate and group, whatever changed (full does)")
    parser.add_argument("--base", default=None, help="what the change is measured against (default origin/main, or main without an origin)")
    parser.add_argument("--again", "--no-cache", action="store_true", help="run what passed already with this very tree as well")
    parser.add_argument("--dry-run", action="store_true", help="say what would run and run nothing")
    parser.add_argument("--plan", action="store_true", help="with pregate: say of every step and test why the change calls for it or not, and run nothing")
    parser.add_argument("--only", action="append", default=[], metavar="STEP", help="run this step alone, to iterate on it; may be given again; never a pass")
    options = parser.parse_args(argv)
    if options.all and options.tier == "pregate":
        parser.error("argument --all: not allowed with pregate, which looks at the change alone")
    if options.plan and options.tier != "pregate":
        parser.error("argument --plan: only pregate chooses by rules (--dry-run tells what another tier would run)")
    return options


def announce(options: argparse.Namespace, plan: Plan, tree: str) -> None:
    """What the change selects. The tests of `pregate` are a choice, so it says which and why, and what it leaves to the others."""
    selected = f"crates {' '.join(plan.crates) or 'none'}"
    if options.tier != "pregate":
        selected = f"groups {' '.join(plan.groups) or 'none'}; {selected}"
    print(f"gate: {options.tier} of tree {tree[:12]} ({' '.join((*plan.reach, *plan.selection))}): {selected}", flush=True)
    if plan.forced_by:
        print(f"gate: every crate and group is selected, because {plan.forced_by} changed", flush=True)
    for word, those in (("tests", plan.tests), ("later", plan.later)):
        for each in those[:SHOWN_FILES]:
            print(f"  {word}   {each}", flush=True)
        if len(those) > SHOWN_FILES:
            print(f"  {word}   and {len(those) - SHOWN_FILES} more", flush=True)


def explain(options: argparse.Namespace, plan: Plan) -> int:
    """Tells of every step, part by part, why it runs or does not."""
    steps = chosen_steps(options, plan)
    print(f"gate: the plan of pregate since {plan.selection[1]}: {len(plan.changed)} files changed")
    for stage in ("fmt", "static", "clippy", "tests", "benchmarks", "targets"):
        print(stage)
        for step in sorted((step for step in steps if gate_steps.stage_of(step) == stage), key=lambda step: not step.needed):
            if step.name == "pregate-tests" and step.needed:
                rows = [("run ", each) for each in plan.tests]
            elif step.needed and step.units:
                rows = [("run ", f"{step.name} {unit}: {plan.chosen.get(f'{step.name}:{unit}') or plan.chosen.get(step.name)}") for unit in step.units]
            else:
                rows = [("run " if step.needed else "skip", f"{step.name}: {plan.chosen.get(step.name) or step.reason}")]
            for word, told in rows:
                print(f"  {word}  {told}")
        for each in plan.later if stage == "tests" else ():
            print(f"  skip  {each}")
    return 0


def chosen_steps(options: argparse.Namespace, plan: Plan) -> list[Step]:
    steps = gate_steps.steps(plan, options.tier, options.arch, options.again, options.wasm)
    unknown = sorted(set(options.only) - {step.name for step in steps})
    if unknown:
        raise Refusal(2, f"GATE-FAIL no such step in {options.tier}: {', '.join(unknown)} (steps: {', '.join(step.name for step in steps)}; "
                         "those of the browser need --wasm or --arch all)")
    if set(gate_steps.FUZZ_MANIFESTS) != gate_steps.fuzz_manifests(ROOT):
        raise Refusal(2, f"GATE-FAIL the fuzz crates are {sorted(gate_steps.fuzz_manifests(ROOT))}, and tools/gate_steps.py names others")
    return [step for step in steps if not options.only or step.name in options.only]


def needs_an_install(steps: list[Step], runner: Runner) -> None:
    """The importers check their committed tables against a Dota 2 install: without one their groups cannot run."""
    due = {unit for step in steps if step.name == "test" and step.needed for unit in runner.left(step)} & {"import_items", "import_map"}
    if due and not dota_install():
        raise Refusal(1, f"GATE-FAIL test (group {' and '.join(sorted(due))} runs, and there is no Dota 2 install: its committed tables cannot be "
                         "checked against it; DOTAOSS_DOTA_PATH names one)")


def dota_install() -> Path | None:
    named = os.environ.get("DOTAOSS_DOTA_PATH")
    if named:
        if not Path(named).is_absolute():
            raise Refusal(2, f"GATE-FAIL DOTAOSS_DOTA_PATH must be an absolute path, not {named}")
        whole = all((Path(named) / "game/dota" / file).is_file() for file in ("pak01_dir.vpk", "steam.inf"))
        return Path(named) if whole else None
    libraries = (".var/app/com.valvesoftware.Steam/.local/share/Steam", ".steam/steam", ".local/share/Steam")
    installs = (Path.home() / library / "steamapps/common/dota 2 beta" for library in libraries)
    return next((install for install in installs if (install / "game/dota/pak01_dir.vpk").is_file()), None)


def main(argv: list[str]) -> int:
    options = parse(argv)
    try:
        if options.plan:
            return explain(options, read_targets(options.base or default_base()))
        with only_gate_of_this_worktree(options.tier):
            return gate(options)
    except Refusal as refusal:
        print(refusal, file=sys.stderr)
        return refusal.status


def gate(options: argparse.Namespace) -> int:
    began = time.monotonic()
    base = options.base or default_base()
    plan = read_targets(base) if options.tier == "pregate" else read_plan(None if options.all else gate_steps.REACH.get(options.tier), base)
    tree = tree_key()
    logs = ROOT / "temp/gate" / options.tier
    logs.mkdir(parents=True, exist_ok=True)
    common = (ROOT / git("rev-parse", "--git-common-dir")).resolve()
    with contextlib.closing(Runner(Passed(common / "gate-passed", tree), tree, logs, options.again, options.dry_run)) as runner:
        steps = chosen_steps(options, plan)
        if not options.dry_run:
            needs_an_install(steps, runner)
        announce(options, plan, tree)
        with stopped_by_signals(runner), tempfile.TemporaryDirectory(prefix="gate-") as scratch:
            audit = BuildAudit(Path(scratch))
            missing = "a dry run builds nothing" if options.dry_run else audit.begin()
            passed = runner.run(steps)
            if passed and missing is None and runner.tally.ran:
                runner.take(audit.step())
            elif passed:
                print(f"  --      build-audit: skipped ({missing or 'nothing was built'})")
        return conclude(options, runner, time.monotonic() - began)


def conclude(options: argparse.Namespace, runner: Runner, seconds: float) -> int:
    tally = runner.tally
    told = f"{len(tally.ran)} steps ran, {len(tally.reused)} had passed, {len(tally.not_needed)} not affected; {seconds:.0f} s"
    failure = runner.outcome()  # asked once no signal is left to its handler
    if failure is not None:
        print(f"{failure}\ngate: what passed is remembered: the next run goes on from here ({told})")
        return 1
    if options.dry_run:
        print(f"gate: a dry run of {options.tier}: {len(tally.ran)} steps would run, {len(tally.reused)} had passed, {len(tally.not_needed)} not affected")
        return 0
    if options.only:
        print(f"GATE-PARTIAL {options.tier}: only {', '.join(options.only)} ({told}): that is not a pass")
        return 3
    print(f"GATE-OK {options.tier} ({told})" + ("; tools/gate standard checks the rest, and nothing twice" if options.tier == "pregate" else ""))
    return 0
