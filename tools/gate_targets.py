#!/usr/bin/env python3
"""The few tests that `tools/gate pregate` runs for a change: the ones that say soonest whether it works.

    tools/gate_targets.py plan [--base REV]    the changed crates, the tests and why each is one of them, as JSON
    tools/gate_targets.py run [--base REV]     builds and runs those tests, and tells every one that fails

What a changed file calls for (tools/test_groups.toml says which crate and which groups it belongs to):
  - a file with tests in it: those tests; a module without any: the tests of the modules below it;
  - a helper or the root of an integration test: that test target, unless another changed file is a module of it, or the helper
    is one of more than MOST_TARGETS;
  - any file of a crate whose unit tests are one group: all unit tests of the crate;
  - a source file: also the tests of its groups in a module or a target of the same name (`luna.rs`: `luna::`);
  - a Python tool: tools/test_NAME.py, or where there is none the tests that import it.
Only the test targets that hold one of them are built. What takes minutes (MARATHONS, and the Python tests that build Rust) runs
only if its own file changed. A changed file that calls for no test is named, with the reason. All of it is a part of the test
groups that `tools/gate standard` runs whole: a pass of this stands for none of them.
"""

import argparse
from collections.abc import Iterable, Iterator
from dataclasses import dataclass, field
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile

sys.dont_write_bytecode = True
import test_groups  # noqa: E402
from test_groups import ROOT, UNITTEST, Build, Crate, Failure, Group, Invocation, Listed, Router, Selector  # noqa: E402

TOOLS = "tools"
# Whole matches, or a server built for release before the first test.
MARATHONS = frozenset({
    ("dotaoss_world", "test:coverage_determinism"),
    ("dotaoss_lua", "test:deep_match_audit"),
    ("dotaoss_lua", "test:end_to_end"),
    ("dotaoss_lua", "test:workshop_determinism"),
    ("dotaoss_gym", "test:e2e"),
    ("dotaoss_radovid", "test:matchmaking"),
    ("dotaoss_server", "test:match_lifecycle"),
})
MOST_TARGETS = 3
# More tests than this are not what a file is about, only because they share its name.
MOST_OF_A_NAME = 400
UNNAMED = frozenset({"lib", "main", "mod", "build", "tests"})  # what says nothing about what is in a file
PYTHON_TESTS_A_PROCESS = 8
PYTHON_PROCESSES_A_MODULE = 6
IMPORT = re.compile(r"^\s*(?:from|import)\s+(.+)", re.MULTILINE)


@dataclass(frozen=True)
class Place:
    """Tests that one process runs: a target of a build, with what its group gives it."""

    build: Build
    target: str
    args: tuple[str, ...]
    env: tuple[tuple[str, str], ...]
    before: tuple[tuple[str, ...], ...]


@dataclass
class Choice:
    """The tests that a change calls for."""

    crates: set[str] = field(default_factory=set)  # the workspace crates that changed
    tests: dict[Place, set[str]] = field(default_factory=dict)
    modules: set[str] = field(default_factory=set)  # of the Python tests
    reasons: dict[str, list[str]] = field(default_factory=dict)  # by the target or module, as it is told
    later: dict[str, str] = field(default_factory=dict)  # the changed files that call for none, and why

    def because(self, what: str, reason: str) -> None:
        told = self.reasons.setdefault(what, [])
        if reason not in told:
            told.append(reason)


def segments(name: str) -> tuple[str, ...]:
    """The modules that a test is in."""
    return tuple(name.split("::")[:-1])


class Sources:
    """The tests of the crates, read from their source: nothing is built."""

    def __init__(self, crates: dict[str, Crate], groups: list[Group]):
        self.crates = crates
        self.groups = groups
        self.available = set(test_groups.files())
        self.listed: dict[str, dict[str, Listed]] = {}

    def of(self, crate: str) -> dict[str, tuple[Build, Listed]]:
        """Each test target of the crate, with the build that the groups run it in."""
        if crate not in self.listed:
            plain = test_groups.plain_build(self.crates[crate])
            builds = {selector.build for group in self.groups for selector in group.selectors if selector.build.crate == crate}
            ordered = sorted(builds, key=lambda build: (build != plain, str(build)))
            listings, _, _ = test_groups.list_source(self.crates, ordered, test_groups.read_source, self.available)
            found: dict[str, tuple[Build, Listed]] = {}
            for build in ordered:
                for target in listings[build].tests:
                    found.setdefault(target, (build, listings[build]))
            self.listed[crate] = found
        return self.listed[crate]

    def selector(self, build: Build, target: str, name: str) -> tuple[Group, Selector] | None:
        """The group that runs a test, and what it gives it."""
        return next(((group, selector) for group in self.groups for selector in group.selectors
                     if selector.build == build and test_groups.selects(selector, target, name)), None)

    def modules(self, listed: Listed, target: str) -> dict[str, tuple[str, ...]]:
        """The files of a test target, each with the module it is."""
        found = {str(listed.roots[target].relative_to(ROOT)): ()}
        for (of, path), file in listed.module_paths.items():
            if of == target:
                found.setdefault(str(file.relative_to(ROOT)), path)
        return found


class Chooser:
    """Finds what each changed file calls for."""

    def __init__(self, router: Router, paths: list[str]):
        self.router = router
        self.sources = Sources(router.crates, router.groups)
        self.paths = paths
        self.choice = Choice()

    def choose(self) -> Choice:
        for path in self.paths:
            if test_groups.FUZZ_FILE.match(path):
                self.choice.later[path] = "the fuzzers take minutes"
                continue
            if self.router.route(path) == (set(), False):
                continue  # a document
            crate = self.router.crate_of(path)
            if crate is not None and crate.name in self.router.linted():
                self.choice.crates.add(crate.name)
            if not (self.rust(path, crate) if crate is not None else self.python(path)):
                self.choice.later.setdefault(path, "it has no test of its own")
        return self.choice

    # --- Rust

    def rust(self, path: str, crate: Crate) -> bool:
        """Whether a file of a crate calls for a test."""
        targets = self.sources.of(crate.name)
        holding = {target: modules[path] for target, (_, listed) in targets.items() if path in (modules := self.sources.modules(listed, target))}
        integration = {target: module for target, module in holding.items() if target.startswith("test:")}
        if len(integration) > MOST_TARGETS:
            self.choice.later[path] = f"{len(integration)} test targets of {crate.name} build on it"
            return False
        tested = any([self.module(path, crate.name, target, module) for target, module in integration.items()])
        if not integration:
            tested = self.fixture(path, crate.name)
        if path.startswith((f"{crate.directory}/tests/", f"{crate.directory}/benches/", f"{crate.directory}/examples/")):
            return tested
        units = [self.units(path, crate.name, target, holding.get(target)) for target in targets if not target.startswith("test:")]
        return any([tested, *units, self.namesakes(path, crate)])

    def units(self, path: str, crate: str, target: str, module: tuple[str, ...] | None) -> bool:
        """The unit tests of a crate: all of them, or those of the file where they are split among many groups."""
        build, listed = self.sources.of(crate)[target]
        whole = any(selector.build == build and selector.target in (None, target) and not selector.filters
                    for group in self.router.groups for selector in group.selectors)
        if whole and (target == "lib" or module is not None):
            return self.take(crate, target, listed.tests[target], f"the unit tests of {crate}, which changed")
        return module is not None and self.module(path, crate, target, module)

    def module(self, path: str, crate: str, target: str, module: tuple[str, ...]) -> bool:
        """The tests in a file of a test target, or else those that the file is there for."""
        _, listed = self.sources.of(crate)[target]
        own = [name for name in listed.tests[target] if test_groups.test_file(listed, target, name) == ROOT / path]
        if own:
            return self.take(crate, target, own, f"in {path}")
        if (crate, target) in MARATHONS:
            self.choice.later[path] = f"{crate} {target} takes minutes"
            return False
        below = [name for name in listed.tests[target] if module and segments(name)[:len(module)] == module]
        if below:
            return self.take(crate, target, below, f"below {path}")
        if not target.startswith("test:"):
            return False
        others = self.sources.modules(listed, target).keys() & set(self.paths) - {path}
        if any(test_groups.test_file(listed, target, name) == ROOT / other for other in others for name in listed.tests[target]):
            return True  # a new module changes the file above it
        return self.take(crate, target, listed.tests[target], f"all of them build on {path}")

    def fixture(self, path: str, crate: str) -> bool:
        """The test target beside whose sources a file lies that is none of them."""
        for target, (_, listed) in self.sources.of(crate).items():
            root = listed.roots[target]
            if target.startswith("test:") and root.name == "main.rs" and (ROOT / path).is_relative_to(root.parent) and (crate, target) not in MARATHONS:
                return self.take(crate, target, listed.tests[target], f"{path} is beside them")
        return False

    def namesakes(self, path: str, crate: Crate) -> bool:
        """The tests of the file's groups in a module or a target that has its name."""
        file = Path(path)
        name = file.parent.name if file.stem in UNNAMED else file.stem
        if file.suffix != ".rs" or name in UNNAMED | {"src"} or "tests" in file.parts:
            return False
        owners = self.router.owners(path) if crate.routed else self.router.testing({crate.name})
        found = False
        for group in (group for group in self.router.groups if group.name in owners):
            for tested in dict.fromkeys(selector.build.crate for selector in group.selectors if selector.build.profile != UNITTEST):
                found |= self.named(name, path, tested, group)
        return found

    def named(self, name: str, path: str, crate: str, group: Group) -> bool:
        found = False
        for target, (build, listed) in self.sources.of(crate).items():
            if (crate, target) in MARATHONS:
                continue
            tests = [test for test in listed.tests[target] if (name in segments(test) or target == f"test:{name}")
                     and any(selector.build == build and test_groups.selects(selector, target, test) for selector in group.selectors)]
            if len(tests) > MOST_OF_A_NAME:
                self.choice.later[path] = f"the {len(tests)} tests of {crate} {target} that are named after it are more than {MOST_OF_A_NAME}"
            elif tests:
                found |= self.take(crate, target, tests, f"named after {path}")
        return found

    def take(self, crate: str, target: str, names: Iterable[str], reason: str) -> bool:
        """Adds tests of a target, each as its group runs it."""
        build, _ = self.sources.of(crate)[target]
        taken = False
        for name in names:
            if (run_by := self.sources.selector(build, target, name)) is None:
                continue  # `test_groups.py check` tells
            _, selector = run_by
            before = selector.before if target.startswith("test:") else ()  # no unit test starts what those build
            self.choice.tests.setdefault(Place(build, target, selector.args, selector.env, before), set()).add(name)
            taken = True
        if taken:
            self.choice.because(f"{crate} {target}", reason)
        return taken

    # --- Python

    def python(self, path: str) -> bool:
        """Whether a file outside the crates calls for a test: a Python tool, or a test of one."""
        file = ROOT / path
        if not path.startswith(f"{TOOLS}/") or file.suffix not in (".py", ""):
            return False
        tests = {test.stem: test for test in sorted((ROOT / TOOLS).glob("test_*.py")) if test.stem != test_groups.__name__}
        if file.parent == ROOT / TOOLS and file.stem in tests:
            return self.take_module(file.stem, "it changed")
        if file.suffix == "":  # a command: what it imports does its work
            named = [name for name in tests if name.removeprefix("test_") in imported_by(file)]
        else:
            own = f"test_{file.stem}"
            named = [own] if own in tests else [name for name, test in tests.items() if file.stem in imported_by(test)]
        slow = [name for name in named if name in test_groups.CARGO_UNITTEST_MODULES]
        if slow:
            self.choice.later[path] = f"{', '.join(slow)} builds Rust"
        return any([self.take_module(name, f"tests {path}") for name in named if name not in slow])

    def take_module(self, name: str, reason: str) -> bool:
        self.choice.modules.add(name)
        self.choice.because(f"{TOOLS}/{name}.py", reason)
        return True


def imported_by(script: Path) -> set[str]:
    """The words in the imports of a script. Any may be the name of a module."""
    text = script.read_text(errors="replace") if script.is_file() else ""
    return {word for line in IMPORT.findall(text) for word in re.findall(r"\w+", line)}


# --- what is told --------------------------------------------------------------------------------------------------------------


def plan(choice: Choice) -> str:
    """What the gate reads."""
    return json.dumps({"crates": sorted(choice.crates), "tests": list(told(choice)), "later": [f"{path}: {why}" for path, why in choice.later.items()]})


def told(choice: Choice) -> Iterator[str]:
    """Each target or module of the choice, how many of its tests, and why."""
    counts: dict[str, int] = {}
    for place, names in choice.tests.items():
        what = f"{place.build.crate} {place.target}"
        counts[what] = counts.get(what, 0) + len(names)
    for what, reasons in choice.reasons.items():
        shown = "; ".join(reasons[:3]) + (f"; and {len(reasons) - 3} more" if len(reasons) > 3 else "")
        yield f"{what}{f' ({counts[what]} tests)' if what in counts else ''}: {shown}"


# --- running ------------------------------------------------------------------------------------------------------------------


def build(crates: dict[str, Crate], choice: Choice) -> dict[Build, Listed]:
    """Builds the test targets that hold a test of the choice, and asks each for its tests."""
    targets: dict[Build, set[str]] = {}
    for place in choice.tests:
        targets.setdefault(place.build, set()).add(place.target)
    listings: dict[Build, Listed] = {}
    for batch in test_groups.batch_builds(crates, sorted(targets, key=str)):
        chosen = sorted(set().union(*(targets[each] for each in batch)))
        flags = [word for target in chosen for word in (["--lib"] if target == "lib" else [f"--{target.split(':')[0]}", target.split(":")[1]])]
        command = [*test_groups.batch_command(crates, batch), *flags, "--no-run", "--message-format=json-render-diagnostics"]
        print(f"gate-targets: {' '.join(command)}", flush=True)
        done = subprocess.run(command, cwd=ROOT, stdout=subprocess.PIPE, text=True)
        if done.returncode != 0:
            raise Failure(f"building {', '.join(chosen)} of {', '.join(each.crate for each in batch)} failed")
        listings |= read_artifacts(crates, batch, done.stdout)
    return listings


def read_artifacts(crates: dict[str, Crate], batch: list[Build], output: str) -> dict[Build, Listed]:
    """The test binaries that cargo tells of."""
    of_manifest = {(ROOT / crates[each.crate].directory / "Cargo.toml").resolve(): each for each in batch}
    listings = {each: Listed({}, {}) for each in batch}
    for line in filter(lambda line: line.startswith("{"), output.splitlines()):
        message = json.loads(line)
        if message.get("reason") != "compiler-artifact" or not message["profile"]["test"] or not message.get("executable"):
            continue
        each = of_manifest.get(Path(message["manifest_path"]).resolve())
        if each is None:
            continue
        name, tests, root, executable, _, pending, _ = test_groups.inspect_test_binary(crates[each.crate], message["target"], Path(message["executable"]))
        listed = listings[each]
        listed.tests[name], listed.roots[name], listed.executables[name], listed.pending[name] = tests, root, executable, pending
    return listings


def rust_runs(crates: dict[str, Crate], choice: Choice) -> list[Invocation]:
    if not choice.tests:
        return []
    listings, places = build(crates, choice), {"target_dir": test_groups.target_directory()}
    runs = []
    for place, names in choice.tests.items():
        listed = listings[place.build]
        if missing := names - set(listed.tests.get(place.target, ())):
            raise Failure(f"{place.build.crate} {place.target} has no test {', '.join(sorted(missing)[:5])}, which its source declares (tools/test_groups.py check)")
        target = test_groups.Target(place.build, place.target, tuple(sorted(names)), place.args, place.env)
        run = test_groups.invocation(crates, listed, target, {f"{place.build.crate} {place.target}"}, places)
        run.requires = tuple(" ".join(command) for command in place.before)
        runs.append(run)
    return runs


def before_runs(choice: Choice) -> list[Invocation]:
    """What the groups build before their tests, each command once."""
    commands = dict.fromkeys(command for place in choice.tests for command in place.before)
    return [Invocation(" ".join(command), list(command), ROOT, {}, None, {"before"}) for command in commands]


def python_runs(modules: set[str]) -> list[Invocation]:
    """The Python tests, those of a long module in several processes."""
    ids = test_groups.list_unittest(TOOLS).tests[UNITTEST] if modules else []
    start = f"import sys, unittest; sys.path.insert(0, {TOOLS!r}); unittest.main(module=None, argv=['unittest', *sys.argv[1:]])"
    runs = []
    for module in sorted(modules):
        own = [name for name in ids if name.split(".", 1)[0] == module]
        parts = max(1, min(PYTHON_PROCESSES_A_MODULE, len(own) // PYTHON_TESTS_A_PROCESS))
        for part in range(parts):
            some = own[part::parts]
            runs.append(Invocation(f"{module} {part}", [sys.executable, "-B", "-c", start, *some], ROOT, {}, len(some), {f"{TOOLS}/{module}.py"}))
    return runs


class Pool(test_groups.Pool):
    """Shows what each process that failed said, and not the first alone."""

    def report(self, each: Invocation, log: Path, status: int, seconds: float) -> bool:
        is_first = self.failure is None
        passed = super().report(each, log, status, seconds)
        if not passed and not is_first:
            sys.stdout.write(log.read_text(errors="replace"))
        return passed


def run(crates: dict[str, Crate], choice: Choice) -> bool:
    runs = [*before_runs(choice), *rust_runs(crates, choice), *python_runs(choice.modules)]
    share = test_groups.cpu_share()
    for each in runs:
        if each.target:  # a test binary
            each.cost = max(1, min(share, each.expected or 1))
            each.env["RUST_TEST_THREADS"] = str(each.cost)
            each.most_threads = each.expected or 1
    target = Path(test_groups.target_directory())
    target.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="gate-targets-", dir=target) as logs:
        passed = Pool(share, None, Path(logs), keep_going=True).run(runs)
    print(f"gate-targets: {'passed' if passed else 'FAILED'}: {len(runs)} processes, {sum(each.expected or 0 for each in runs)} tests")
    return passed


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("action", choices=("plan", "run"))
    parser.add_argument("--base", default=None, help="compare with the merge-base with this revision (default origin/main)")
    options = parser.parse_args(argv)
    try:
        crates, groups, routes = test_groups.load()
        _, paths = test_groups.changed(options.base or test_groups.default_base())
        choice = Chooser(Router(crates, groups, routes), paths).choose()
        if options.action == "plan":
            print(plan(choice))
            return 0
        return 0 if run(crates, choice) else 1
    except Failure as failure:
        print(f"gate-targets: {failure}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
