"""The Kani runner behind tools/kani.sh, which documents its use.

Each proved crate is compiled once, with every selected harness in one `cargo kani` call that proves them side by side. A
harness passes when Kani says SUCCESSFUL, it has covers and all of them are satisfied, and what CBMC had to work through is
within its budget in kani_budgets.tsv. Budgets count program steps, checks and verification conditions, which are the same on
every machine, so a proof that grows is noticed however fast the machine is.

What passed is remembered by content: a stamp names the hash of everything the proofs of one crate and lane depend on, so
unchanged proofs are neither compiled nor run again, in any worktree of this machine.
"""

import argparse
import contextlib
import ctypes
from dataclasses import dataclass, field, replace
import fcntl
import hashlib
import json
import os
from pathlib import Path
import re
import shlex
import shutil
import signal
import subprocess
import sys
import tempfile
import time

import kani_cbmc
import test_groups

ROOT = Path(__file__).resolve().parents[1]
PINNED_VERSION = "0.68.0"
INSTALL_HINT = (
    f"install kani-verifier {PINNED_VERSION} via 'cargo install --locked kani-verifier --version {PINNED_VERSION} && cargo kani setup'"
)
BUDGETS = Path("tools/kani_budgets.tsv")
BUDGET_COLUMNS = ("id", "lane", "crate", "harness", "steps", "checks", "conditions", "memory_mb")
BUDGET_HEADROOM_PERCENT = 20
LANES = {"gate": ("gate",), "ext": ("gate", "ext"), "night": ("night",), "all": ("gate", "ext", "night")}
# One flag set for each crate, or the crate would be compiled once for each. `-Z stubbing` changes nothing for a harness
# without stubs.
CRATE_FLAGS = {
    "dotaoss_proto": ["-Z", "stubbing"],
    "dotaoss_wire": ["-Z", "stubbing", "--features", "server"],
    "dotaoss_core": ["-Z", "stubbing"],
    "dotaoss_sim": ["-Z", "stubbing"],
    "dotaoss_delta_stream": ["-Z", "stubbing", "--features", "log-write"],
}
# What every proof depends on beside the sources of its crate and of the crates it builds on, and its crate's rows of BUDGETS.
SHARED_INPUTS = (
    "Cargo.toml", "Cargo.lock", "rust-toolchain.toml", ".cargo/config.toml", "tools/kani.sh", "tools/kani.py",
    "tools/kani_cbmc.py",
)
# By which a caller gives cargo compiler flags: a proof of what others compile is made without them.
CALLERS_FLAGS = re.compile(r"(?:CARGO_(?:ENCODED|BUILD|TARGET_\w+)_|HEAVY_EXTRA_)?RUSTFLAGS")
STAMPS_KEPT = 256
FAILED_LOGS_KEPT = 5
TMP_MAX_AGE_SECONDS = 24 * 3600
COMPILE_SECONDS = 1800  # a hang guard for the compiler, beside the harnesses' own timeouts
LOCK_SECONDS = 4 * 3600


@dataclass(frozen=True)
class Harness:
    id: str
    lane: str
    crate: str
    path: str
    steps: int
    checks: int
    conditions: int
    memory_mb: int

    @property
    def flags(self) -> str:
        return " ".join(CRATE_FLAGS[self.crate])

    def answers_to(self, name: str) -> bool:
        return name in (self.id, self.path, self.path.rsplit("::", 1)[-1])


@dataclass
class Verdict:
    harness: Harness
    status: str = "NO-SENTINEL"
    seconds: str = "-"
    covers: str = "-"
    memory_mb: int = 0
    measured: dict[str, int] = field(default_factory=dict)


class Refusal(Exception):
    """A run that cannot start: the exit status and what is wrong."""

    def __init__(self, status: int, message: str):
        super().__init__(message)
        self.status = status


def load_harnesses(root: Path = ROOT) -> list[Harness]:
    lines = [line for line in (root / BUDGETS).read_text().splitlines() if line and not line.startswith("#")]
    if tuple(lines[0].split("\t")) != BUDGET_COLUMNS:
        raise Refusal(2, f"kani: {BUDGETS} must start with the columns {' '.join(BUDGET_COLUMNS)}")
    harnesses = []
    for line in lines[1:]:
        id_, lane, crate, path, *numbers = line.split("\t")
        if len(numbers) != 4 or lane not in ("gate", "ext", "night") or crate not in CRATE_FLAGS:
            raise Refusal(2, f"kani: {BUDGETS}: not a harness: {line!r}")
        harnesses.append(Harness(id_, lane, crate, path, *map(int, numbers)))
    return harnesses


# --- what the proofs of a crate depend on ------------------------------------------------------------------------------------


def dependency_closure(packages: dict[str, dict], roots: set[str]) -> set[str]:
    """The workspace crates that `roots` are and build on, but for what only their tests use."""
    closure, pending = set(), list(roots)
    while pending:
        name = pending.pop()
        if name in closure:
            continue
        closure.add(name)
        pending += [
            each["name"] for each in packages[name]["dependencies"]
            if each.get("path") and each["name"] in packages and each["kind"] != "dev"
        ]
    return closure


def crate_inputs(root: Path) -> dict[str, set[str]]:
    """For each proved crate, the paths, relative to `root`, that its proofs depend on: the directory of every crate it is or
    builds on. Kani reads the test build, which compiles what the tests use as well, but no proof calls that
    (tools/test_kani_gate.py): only its manifest counts, for it can turn on a feature of a crate that the proofs do call.

    So a stamp says that the proofs hold, not that the tests beside them still compile: `cargo kani --lib --tests` would find
    that a crate they use has changed under them, and the gate's `test` and `clippy` steps do."""
    listed = subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--no-deps", "--offline"], cwd=root, check=True, capture_output=True, text=True,
    )
    packages = {package["name"]: package for package in json.loads(listed.stdout)["packages"]}
    home = {name: Path(package["manifest_path"]).parent.resolve().relative_to(root.resolve()).as_posix() for name, package in packages.items()}
    inputs = {}
    for crate in CRATE_FLAGS:
        proved = dependency_closure(packages, {crate})
        tested = dependency_closure(packages, {each["name"] for each in packages[crate]["dependencies"] if each["kind"] == "dev" and each["name"] in packages})
        inputs[crate] = {f"{home[name]}/" for name in proved} | {f"{home[name]}/Cargo.toml" for name in tested - proved}
    return inputs


def inputs_of(paths: set[str], files: list[str]) -> list[str]:
    """The files among `files` (relative to the root) that the proofs of a crate with those inputs depend on. Prose is not
    compiled."""
    return sorted(
        name for name in files
        if name in SHARED_INPUTS or (not name.endswith(".md") and any(name == path or (path.endswith("/") and name.startswith(path)) for path in paths))
    )


def budget_rows(budgets: str, crate: str) -> list[str]:
    """The rows of BUDGETS that the proofs of `crate` are held to."""
    return [line for line in budgets.splitlines() if line.split("\t")[2:3] == [crate]]


def content_hash(root: Path, crate: str, lane: str, paths: set[str], files: list[str], prover: str) -> str:
    """The hash of all that decides whether the harnesses of `crate` in `lane` pass; `prover` is which Kani and CBMC prove
    them, and within which limits."""
    digest = hashlib.sha256()
    for part in ("dotaoss-kani-1", crate, lane, prover, *CRATE_FLAGS[crate], *budget_rows((root / BUDGETS).read_text(), crate)):
        digest.update(f"{len(part)}:{part}\n".encode())
    for name in inputs_of(paths, files):
        content = (root / name).read_bytes()
        digest.update(f"{len(name)}:{name}:{len(content)}\n".encode())
        digest.update(content)
    return digest.hexdigest()


def present_files(root: Path) -> list[str]:
    """Every file git tracks or would add that is there, in one order."""
    listed = subprocess.run(
        ["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard"], cwd=root, check=True, capture_output=True, text=True,
    ).stdout
    return sorted({name for name in listed.split("\0") if name and (root / name).is_file()})


def affected_crates(root: Path, base: str) -> set[str]:
    """The proved crates whose proofs a change since the merge-base with `base` can reach."""
    merge_base = subprocess.run(["git", "merge-base", "HEAD", base], cwd=root, check=True, capture_output=True, text=True).stdout.strip()
    changed = subprocess.run(
        ["git", "diff", "--name-only", "--no-renames", "-z", merge_base], cwd=root, check=True, capture_output=True, text=True,
    ).stdout.split("\0")
    added = subprocess.run(
        ["git", "ls-files", "-z", "--others", "--exclude-standard"], cwd=root, check=True, capture_output=True, text=True,
    ).stdout.split("\0")
    names = [name for name in (*changed, *added) if name]
    budgets = (root / BUDGETS).read_text()
    before = budgets
    if str(BUDGETS) in names:
        before = subprocess.run(["git", "show", f"{merge_base}:{BUDGETS}"], cwd=root, capture_output=True, text=True).stdout
    return {
        crate for crate, paths in crate_inputs(root).items()
        if inputs_of(paths, names) or budget_rows(before, crate) != budget_rows(budgets, crate)
    }


# --- stamps ------------------------------------------------------------------------------------------------------------------


def age_key(path: Path) -> int:
    """When a stamp was written: before any other, if a run of another worktree has pruned it meanwhile."""
    try:
        return path.stat().st_mtime_ns
    except FileNotFoundError:
        return 0


class Stamps:
    """Proofs that passed, each a small file named by its crate, lane and content hash."""

    def __init__(self, directory: Path):
        self.directory = directory

    @staticmethod
    def default_directory() -> Path:
        chosen = os.environ.get("DOTAOSS_KANI_STAMP_DIR")
        cache = Path(os.environ.get("XDG_CACHE_HOME") or Path.home() / ".cache")
        return Path(chosen) if chosen else cache / "dotaoss" / "kani-stamps"

    def path(self, crate: str, lane: str, content: str) -> Path:
        return self.directory / f"{crate}-{lane}-{content}.json"

    def holds(self, crate: str, lane: str, content: str, harnesses: list[Harness]) -> bool:
        """Whether every one of `harnesses` passed with this very content. A stamp that cannot be read is none."""
        try:
            stamp = json.loads(self.path(crate, lane, content).read_text())
            return stamp["content"] == content and stamp["passed"] == sorted(each.path for each in harnesses)
        except (OSError, ValueError, KeyError, TypeError):
            return False

    def put(self, crate: str, lane: str, content: str, verdicts: list[Verdict]) -> None:
        self.directory.mkdir(parents=True, exist_ok=True)
        stamp = {
            "content": content,
            "passed": sorted(each.harness.path for each in verdicts),
            "covers": {each.harness.path: each.covers for each in verdicts},
            "measured": {each.harness.path: each.measured for each in verdicts},
        }
        with tempfile.NamedTemporaryFile("w", dir=self.directory, prefix=".new-", delete=False) as out:
            json.dump(stamp, out, indent=1, sort_keys=True)
        os.replace(out.name, self.path(crate, lane, content))
        by_age = sorted(self.directory.glob("*.json"), key=age_key, reverse=True)
        for old in by_age[STAMPS_KEPT:]:
            old.unlink(missing_ok=True)


# --- one run on this machine -------------------------------------------------------------------------------------------------


def lock_path() -> Path:
    runtime = os.environ.get("XDG_RUNTIME_DIR")
    return Path(runtime) / "dotaoss-kani.lock" if runtime and Path(runtime).is_dir() else Path(f"/tmp/dotaoss-kani-{os.getuid()}.lock")


@contextlib.contextmanager
def only_run_on_this_machine(path: Path, seconds: float = LOCK_SECONDS):
    """Holds the lock of the machine's one Kani run, after the run that holds it now. Two at once would each take the memory
    the other counts on. Kani inherits the lock, so the kernel lets go of it when the last process of a run has ended."""
    handle = os.open(path, os.O_RDWR | os.O_CREAT | os.O_NOFOLLOW | os.O_CLOEXEC, 0o600)
    try:
        try:
            fcntl.flock(handle, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            holder = os.pread(handle, 4096, 0).decode(errors="replace").strip() or "another run"
            print(f"kani: waiting for the Kani run of this machine to end ({holder}; lock {path})", flush=True)
            wait_for_lock(handle, path, holder, seconds)
        os.ftruncate(handle, 0)
        os.pwrite(handle, f"PID {os.getpid()} in {ROOT}\n".encode(), 0)
        os.set_inheritable(handle, True)
        yield handle
    finally:
        os.close(handle)


def wait_for_lock(handle: int, path: Path, holder: str, seconds: float) -> None:
    def give_up(_number, _frame):
        raise Refusal(1, f"KANI-FAIL reason=locked: {holder} still holds {path} after {seconds:.0f} s")

    earlier = signal.signal(signal.SIGALRM, give_up)
    signal.setitimer(signal.ITIMER_REAL, seconds)
    try:
        fcntl.flock(handle, fcntl.LOCK_EX)
    finally:
        signal.setitimer(signal.ITIMER_REAL, 0)
        signal.signal(signal.SIGALRM, earlier)


# --- a call of cargo kani ---------------------------------------------------------------------------------------------------


def installation() -> Path:
    return Path(os.environ.get("KANI_HOME") or Path.home() / ".kani") / f"kani-{PINNED_VERSION}"


def watched_installation(scratch: Path, harnesses: list["Harness"], limits: "Limits") -> dict[str, str]:
    """The environment of a Kani that is the installed one but for its `cbmc`, which is tools/kani_cbmc.py: it admits a
    CBMC when its memory fits, and keeps what CBMC prints, for Kani's parallel mode shows no statistics."""
    installed, home = installation(), scratch / "kani-home"
    if not (installed / "bin/cbmc").is_file():
        raise Refusal(1, f"KANI-FAIL reason=cbmc-missing: no {installed / 'bin/cbmc'} ({INSTALL_HINT})")
    tools = home / installed.name / "bin"
    tools.mkdir(parents=True)
    (scratch / "cbmc").mkdir()
    for entry in installed.iterdir():
        if entry.name != "bin":
            (tools.parent / entry.name).symlink_to(entry)
    for entry in (installed / "bin").iterdir():
        if entry.name != "cbmc":
            (tools / entry.name).symlink_to(entry)
    (tools / "cbmc").write_text(f'#!/bin/sh\nexec {shlex.quote(sys.executable)} -IB {shlex.quote(str(ROOT / "tools/kani_cbmc.py"))} "$@"\n')
    (tools / "cbmc").chmod(0o755)
    plan = {
        "cbmc": str(installed / "bin/cbmc"),
        "output": str(scratch / "cbmc"),
        "ledger": str(scratch / "admitted.json"),
        "cpu_seconds": limits.harness_seconds,
        "memory_mb": {mangled(each.path): each.memory_mb for each in harnesses},
    }
    (scratch / "plan.json").write_text(json.dumps(plan))
    return {"KANI_HOME": str(home), "DOTAOSS_CBMC_PLAN": str(scratch / "plan.json")}


def mangled(path: str) -> str:
    """How a harness's path stands in the symbol that names its program."""
    return "".join(f"{len(part)}{part}" for part in path.split("::"))


def statistics(printed: Path, harnesses: list[Harness]) -> dict[str, dict]:
    """What each harness took, from what CBMC printed about its program and what tools/kani_cbmc.py saw of it."""
    found: dict[str, dict] = {}
    for record in sorted(printed.glob("*.json")):
        seen = json.loads(record.read_text())
        text = record.with_suffix(".output").read_text(errors="replace")
        steps = re.search(r"size of program expression: (\d+) steps", text)
        conditions = re.search(r"Generated (\d+) VCC\(s\)", text)
        owners = [each for each in harnesses if mangled(each.path) in seen["arguments"]]
        if len(owners) == 1:
            found[owners[0].path] = {"status": seen["status"], "memory_mb": seen["memory_mb"], "cpu_seconds": seen["cpu_seconds"],
                                      "build": seen["arguments"].split("_RNv")[0].split()[-1]}
            if steps and conditions:
                found[owners[0].path] |= {"steps": int(steps[1]), "conditions": int(conditions[1])}
    return found


def judge(harness: Harness, output: str | None, counted: dict | None, budgets_apply: bool) -> Verdict:
    """What Kani's own output for one harness, and CBMC's statistics of it, amount to."""
    verdict = Verdict(harness)
    if output is None:
        return verdict
    verdict.seconds = f"{counted['cpu_seconds']:.1f}" if counted else "-"
    failed = re.findall(r"\*\*\s+(\d+) of (\d+) failed", output)
    if "VERIFICATION:- SUCCESSFUL" not in output or not failed or int(failed[-1][0]):
        said = {"TIMEOUT": "timed out", "FAILED": "VERIFICATION:- FAILED"}
        verdict.status = next((status for status, words in said.items() if words in output), "NO-SENTINEL")
        if counted and counted["status"] == -signal.SIGXCPU:
            verdict.status = "TIMEOUT"
        return verdict
    covers = re.findall(r"\*\*\s+(\d+) of (\d+) cover properties satisfied", output)
    if not covers or not int(covers[-1][1]):
        verdict.status = "COVER-MISSING"
        return verdict
    verdict.covers = "/".join(covers[-1])
    if covers[-1][0] != covers[-1][1] or re.search(r"Status:\s*(?:UNSATISFIABLE|UNREACHABLE)", output):
        verdict.status = "COVER-FAIL"
        return verdict
    if not counted or "steps" not in counted:
        verdict.status = "NO-STATISTICS"
        return verdict
    verdict.measured = {"steps": counted["steps"], "checks": int(failed[-1][1]), "conditions": counted["conditions"]}
    verdict.memory_mb = counted["memory_mb"]
    verdict.status = "OVER-BUDGET" if budgets_apply and over_budget(verdict) else "OK"
    return verdict


def over_budget(verdict: Verdict) -> list[str]:
    return [
        f"{name} {count} of {getattr(verdict.harness, name)}" for name, count in verdict.measured.items()
        if count * 100 > getattr(verdict.harness, name) * (100 + BUDGET_HEADROOM_PERCENT)
    ]


@dataclass(frozen=True)
class Limits:
    process_kb: int  # the address space of any one process
    harness_seconds: int  # the CPU time of one CBMC
    jobs: int


def command_of(crate: str, harnesses: list[Harness], limits: Limits, target: Path) -> list[str]:
    named = [argument for each in harnesses for argument in ("--harness", each.path)]
    return [
        "cargo", "kani", *CRATE_FLAGS[crate], "-Z", "unstable-options", "--lib", "--tests", "-p", crate, "--target-dir", str(target),
        "--exact", *named, "-j", str(limits.jobs), "--output-format", "terse", "--output-into-files", "--no-assertion-reach-checks",
        # A hang guard: it counts the time a CBMC waits for its memory too, which only the CPU time it takes leaves out.
        "--harness-timeout", f"{limits.harness_seconds * len(harnesses)}s",
    ]


def end_with_the_runner() -> None:
    """In the child: a runner that is killed takes Kani with it (`timeout` passes the signal on)."""
    ctypes.CDLL(None).prctl(kani_cbmc.PR_SET_PDEATHSIG, signal.SIGTERM)


def kani_target_dir() -> Path:
    return Path(os.environ.get("CARGO_TARGET_DIR") or ROOT / "target").resolve() / "kani-proofs"


def sweep_stale_tmp(
    tmp_root: Path,
    *,
    keep: Path | None = None,
    clean_scratch: bool = False,
    max_age_seconds: int = TMP_MAX_AGE_SECONDS,
    max_failed_logs: int = FAILED_LOGS_KEPT,
) -> None:
    """Removes stale Kani scratch and failed-log directories under `tmp_root`."""
    if not tmp_root.is_dir():
        return
    resolved_root = tmp_root.resolve()
    kept = keep.resolve() if keep is not None else None
    cutoff_ns = time.time_ns() - max_age_seconds * 1_000_000_000
    logs: list[Path] = []
    for entry in tmp_root.iterdir():
        if not entry.is_dir() or entry.is_symlink():
            continue
        if kept is not None and entry.resolve() == kept:
            continue
        name = entry.name
        if name.startswith("dotaoss-kani-logs-"):
            if age_key(entry) < cutoff_ns:
                shutil.rmtree(entry, ignore_errors=True)
            else:
                logs.append(entry)
        elif name.startswith("dotaoss-kani-"):
            if clean_scratch or age_key(entry) < cutoff_ns:
                shutil.rmtree(entry, ignore_errors=True)
    kept_is_log = kept is not None and kept.parent == resolved_root and kept.name.startswith("dotaoss-kani-logs-")
    budget = max(0, max_failed_logs - (1 if kept_is_log else 0))
    logs.sort(key=lambda path: (age_key(path), path.name), reverse=True)
    for old in logs[budget:]:
        shutil.rmtree(old, ignore_errors=True)


def prove(crate: str, harnesses: list[Harness], limits: Limits, logs: Path, target: Path, budgets_apply: bool, lock: int) -> list[Verdict]:
    """Compiles `crate` once and proves its harnesses, each CBMC under the memory cap."""
    results = target / "result_output_dir"
    shutil.rmtree(results, ignore_errors=True)
    log = logs / f"{crate}.log"
    tmp_root = target / "tmp"
    tmp_root.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="dotaoss-kani-", dir=tmp_root) as scratch:
        environment = {name: value for name, value in os.environ.items() if not CALLERS_FLAGS.fullmatch(name)}
        environment |= watched_installation(Path(scratch), harnesses, limits)
        with open(log, "wb") as out:
            status = subprocess.run(
                [
                    "bash", "-c", 'ulimit -v "$1" || exit 125; shift; exec timeout --kill-after=5 "$@"', "kani-capped", str(limits.process_kb),
                    str(COMPILE_SECONDS + limits.harness_seconds * len(harnesses)), *command_of(crate, harnesses, limits, target),
                ],
                cwd=ROOT, env=environment, stdout=out, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL,
                pass_fds=(lock,), preexec_fn=end_with_the_runner,
            ).returncode
        counted = statistics(Path(scratch) / "cbmc", harnesses)
    verdicts = []
    for each in harnesses:
        file = results / each.path
        output = file.read_text(errors="replace") if file.is_file() else None
        if output is not None:
            shutil.copyfile(file, logs / f"{each.id}_{crate}_{each.path.rsplit('::', 1)[-1]}.log")
        verdicts.append(judge(each, output, counted.get(each.path), budgets_apply))
    text = log.read_text(errors="replace")
    # Each program carries the name of the build it came from: one for a crate that was compiled once.
    builds = {each["build"] for each in counted.values()}
    broken = "ULIMIT-FAIL" if status == 125 else "COMPILED-TWICE" if len(builds) > 1 else "RC" if status else None
    # Kani fails for a harness that failed, too: only when none did is that a finding of its own.
    if broken and (broken != "RC" or all(each.status == "OK" for each in verdicts)):
        verdicts = [replace(each, status=broken) for each in verdicts]
    if broken:
        print(text[-6000:], file=sys.stderr)
    return verdicts


# --- the command line -------------------------------------------------------------------------------------------------------


def parse(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(prog="tools/kani.sh", description="Prove the registered Kani harnesses (tools/kani.sh says how).")
    parser.add_argument("--lane", default=None, help="gate (default), ext, night, all, or list")
    parser.add_argument("lane_name", nargs="?", default=None, metavar="LANE")
    parser.add_argument("--list", action="store_true", help="print the selected harnesses, tab separated, and prove nothing")
    parser.add_argument("--crate", action="append", default=[], help="only this crate; may be given again")
    parser.add_argument("--affected", action="store_true", help="only the crates whose proofs a change since --base can reach")
    parser.add_argument("--base", default=None, help="what --affected compares with (default origin/main, else main)")
    parser.add_argument("--harness", default=None, help="only this harness, by ID, path or bare name; always proved, never stamped")
    parser.add_argument("--again", "--no-cache", action="store_true", help="prove what a stamp says has passed as well")
    parser.add_argument("--record-budgets", action="store_true", help=f"write what CBMC counted into {BUDGETS}")
    options = parser.parse_args(argv)
    chosen = options.lane or options.lane_name
    if chosen == "list":
        options.list, chosen = True, "all"
    options.lane = chosen or ("all" if options.list else "gate")
    if options.lane not in LANES:
        parser.error(f"unknown lane '{options.lane}' (expected {', '.join(LANES)}, or list)")
    unknown = sorted(set(options.crate) - set(CRATE_FLAGS))
    if unknown:
        parser.error(f"no proofs in {', '.join(unknown)} (proved crates: {', '.join(CRATE_FLAGS)})")
    return options


def positive(name: str, default: int, unit: str) -> int:
    value = os.environ.get(name, str(default))
    if not re.fullmatch(r"[1-9][0-9]*", value):
        raise Refusal(2, f"kani: {name} must be a positive integer {unit} value, got '{value}'")
    return int(value)


def installed_version(lane: str) -> str:
    """Kani's version with CBMC's, which must be the pinned ones."""
    if shutil.which("cargo-kani") is None:
        raise Refusal(1, f"KANI-FAIL lane={lane} reason=cargo-kani-missing ({INSTALL_HINT})")
    told = subprocess.run(["cargo", "kani", "--version"], capture_output=True, text=True).stdout.strip()
    version = re.match(r"Kani Rust Verifier (\S+)", told)
    if not version or version[1] != PINNED_VERSION:
        installed = version[1] if version else "unknown"
        raise Refusal(1, f"KANI-FAIL lane={lane} reason=kani-version-mismatch installed={installed} pinned={PINNED_VERSION} ({INSTALL_HINT})")
    with contextlib.suppress(OSError):
        told += " " + subprocess.run([str(installation() / "bin/cbmc"), "--version"], capture_output=True, text=True).stdout.strip()
    return told


def contents(selected: list[Harness], prover: str) -> dict[tuple[str, str], str]:
    """The content hash of every crate and lane among `selected`, as the files are now."""
    paths, files = crate_inputs(ROOT), present_files(ROOT)
    return {
        (crate, lane): content_hash(ROOT, crate, lane, paths[crate], files, prover)
        for crate, lane in sorted({(each.crate, each.lane) for each in selected})
    }


def unproved(options: argparse.Namespace, selected: list[Harness], stamps: Stamps, prover: str) -> dict[tuple[str, str], str]:
    """The crates and lanes left to prove, each with its content hash; says which ones a stamp answers for."""
    left = {}
    for (crate, lane), content in contents(selected, prover).items():
        of_lane = [each for each in selected if (each.crate, each.lane) == (crate, lane)]
        trusted = not (options.again or options.harness or options.record_budgets)  # a stamp has no counts to record
        if trusted and stamps.holds(crate, lane, content, of_lane):
            print(f"kani: {crate} ({lane}) unchanged — stamp {content[:12]}", flush=True)
        else:
            left[crate, lane] = content
    return left


def record_budgets(verdicts: list[Verdict]) -> None:
    measured = {
        (each.harness.crate, each.harness.path): each.measured | {"memory_mb": max(each.memory_mb, 2)} for each in verdicts if each.measured
    }
    lines = []
    for line in (ROOT / BUDGETS).read_text().splitlines():
        columns = line.split("\t")
        counts = measured.get((columns[2], columns[3])) if len(columns) == len(BUDGET_COLUMNS) else None
        if counts:
            columns[4:] = [str(counts[name]) for name in BUDGET_COLUMNS[4:]]
        lines.append("\t".join(columns))
    (ROOT / BUDGETS).write_text("\n".join(lines) + "\n")


def told(verdict: Verdict) -> str:
    harness, counts = verdict.harness, " ".join(f"{name}={count}" for name, count in verdict.measured.items())
    return (f"  [{verdict.status}] {harness.id:<6} {harness.lane:<5} {harness.crate:<13} {harness.path:<44} "
            f"cpu={verdict.seconds}s rss={verdict.memory_mb}MB covers={verdict.covers} {counts}").rstrip()


def stamp(stamps: Stamps, before: dict[str, str], verdicts: list[Verdict], prover: str) -> None:
    """Remembers the lanes of one crate that passed whole. What was compiled is known only if nothing changed meanwhile."""
    after = contents([each.harness for each in verdicts], prover)
    for lane, content in before.items():
        of_lane = [each for each in verdicts if each.harness.lane == lane]
        crate = of_lane[0].harness.crate
        if after[crate, lane] != content:
            print(f"kani: {crate} ({lane}) changed while it was proved: no stamp", flush=True)
        elif all(each.status == "OK" for each in of_lane):
            stamps.put(crate, lane, content, of_lane)


def run(options: argparse.Namespace, selected: list[Harness]) -> int:
    lane = options.lane
    memory_kb = positive("KANI_MEM_LIMIT_KB", 10485760, "KiB")
    harness_seconds = positive("KANI_HARNESS_TIMEOUT", 1800 if lane in ("night", "all") else 900, "seconds")
    prover = f"{installed_version(lane)} within {memory_kb} KiB and {harness_seconds} s"
    stamps = Stamps(Stamps.default_directory())
    began = time.monotonic()
    if not unproved(options, selected, stamps, prover):
        print(f"KANI-OK lane={lane} passed=0 stamped={len(selected)} total={len(selected)} wall={time.monotonic() - began:.0f}s")
        return 0
    target = kani_target_dir()
    tmp_root = target / "tmp"
    custom_logs = os.environ.get("KANI_LOGS")
    logs: Path | None = Path(custom_logs) if custom_logs else None
    verdicts: list[Verdict] = []
    with only_run_on_this_machine(lock_path()) as lock:
        sweep_stale_tmp(tmp_root, keep=logs, clean_scratch=True)
        # The run waited for may have proved the same content.
        left = unproved(options, selected, stamps, prover)
        if left and logs is None:
            tmp_root.mkdir(parents=True, exist_ok=True)
            logs = Path(tempfile.mkdtemp(prefix="dotaoss-kani-logs-", dir=tmp_root))
        if logs is not None:
            logs.mkdir(parents=True, exist_ok=True)
        try:
            for crate in [name for name in CRATE_FLAGS if any(owner == name for owner, _ in left)]:
                harnesses = [each for each in selected if (each.crate, each.lane) in left and each.crate == crate]
                cpus = positive("KANI_JOBS", test_groups.cpu_share(), "count")
                limits = Limits(memory_kb, harness_seconds, min(cpus, len(harnesses)))
                print(f"kani: lane={lane} crate={crate} harnesses={len(harnesses)} jobs={limits.jobs} "
                      f"mem_limit_kb={memory_kb} timeout_s={harness_seconds}", flush=True)
                assert logs is not None
                of_crate = prove(crate, harnesses, limits, logs, target, budgets_apply=not options.record_budgets, lock=lock)
                for each in of_crate:
                    print(told(each), file=sys.stdout if each.status == "OK" else sys.stderr, flush=True)
                verdicts += of_crate
                if not options.harness and not options.record_budgets:
                    stamp(stamps, {lane: content for (owner, lane), content in left.items() if owner == crate}, of_crate, prover)
        except Refusal:
            if not custom_logs and logs is not None:
                with contextlib.suppress(OSError):
                    logs.rmdir()
            raise
    return conclude(options, selected, verdicts, logs, time.monotonic() - began, tmp_root=tmp_root)


def conclude(
    options: argparse.Namespace,
    selected: list[Harness],
    verdicts: list[Verdict],
    logs: Path | None,
    seconds: float,
    tmp_root: Path | None = None,
) -> int:
    failed = [each for each in verdicts if each.status != "OK"]
    for each in failed:
        why = f" ({', '.join(over_budget(each))}; see {BUDGETS})" if each.status == "OVER-BUDGET" else ""
        print(f"KANI-FAIL lane={options.lane} id={each.harness.id} harness={each.harness.path} status={each.status}{why} logs={logs}", file=sys.stderr)
    if failed:
        if tmp_root is not None and not os.environ.get("KANI_LOGS"):
            sweep_stale_tmp(tmp_root, keep=logs)
        return 1
    if options.record_budgets:
        record_budgets(verdicts)
    if logs is not None and not os.environ.get("KANI_LOGS"):
        shutil.rmtree(logs)
    print(f"KANI-OK lane={options.lane} passed={len(verdicts)} stamped={len(selected) - len(verdicts)} total={len(selected)} wall={seconds:.0f}s")
    return 0


def main(argv: list[str]) -> int:
    options = parse(argv)
    try:
        selected = [
            each for each in load_harnesses()
            if each.lane in LANES[options.lane]
            and (not options.crate or each.crate in options.crate)
            and (not options.harness or each.answers_to(options.harness))
        ]
        if options.affected and selected:
            reached = affected_crates(ROOT, options.base or test_groups.default_base())
            left_out = sorted({each.crate for each in selected} - reached)
            for crate in left_out:
                print(f"kani: {crate} not affected: neither it nor what it builds on changed", file=sys.stderr if options.list else sys.stdout)
            selected = [each for each in selected if each.crate in reached]
            if not selected:
                print(f"KANI-OK lane={options.lane} passed=0 stamped=0 total=0 (no proved crate affected)", file=sys.stderr if options.list else sys.stdout)
                return 0
        if options.list:
            for each in selected:
                print("\t".join((each.id, each.lane, each.crate, each.path, each.flags)))
            return 0
        if not selected:
            raise Refusal(1, f"KANI-FAIL lane={options.lane} reason=no-harnesses-matched")
        return run(options, selected)
    except Refusal as refusal:
        print(refusal, file=sys.stderr)
        return refusal.status


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
