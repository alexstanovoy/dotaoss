#!/usr/bin/env python3
"""The few tests that `tools/gate pregate` runs for a change: the ones that say soonest whether it works.

    tools/gate_targets.py plan [--base REV]    the changed crates, the tests and why each is one of them, as JSON
    tools/gate_targets.py run [--base REV]     builds and runs those tests, and tells every one that fails

What a changed file calls for by where it lies (tools/test_groups.toml says which crate and which groups it belongs to):
  - a file with tests in it: those tests; a module without any: the tests of the modules below it;
  - a helper or the root of an integration test, or of an example with tests: that test target, unless another changed file is a module of it, or the helper
    is one of more than MOST_TARGETS;
  - any file of a crate whose unit tests are one group: all unit tests of the crate; those that only a build with more features
    has run in that build, and only for a change of their own file;
  - a source of a crate that one group tests: also its integration tests, where they are few;
  - a source file: also the tests of the groups it is routed to, in a module or a target of the same name (`luna.rs`: `luna::`);
  - a Python tool: tools/test_NAME.py, or where there is none the tests that import it.
By what changed in it (tools/gate_rules.py reads that):
  - an item: the tests, in any crate that builds on it, whose files use its name, unless more than MOST_FILES do;
  - an item that other crates see: clippy of every crate that uses its name as well, and the build for the browser or with fewer
    features where that is what uses it;
  - a part of the projection: the tests, across the wire, that read a view which it writes;
  - an item that a proof builds on, by way of others in its file too: the proofs of that crate;
  - a file that is gone: the tests in the files that name its path;
  - what the ledger has a pending parity contract open under, which is its test file, the kit or the system of its hero, or the lines
    around its place in the sources: that contract, which has to fail still;
  - a file of a rule in gate_rules.TESTS: the tests that the rule names;
  - no more than comments: no test.
Only the test targets that hold one of them are built. What takes minutes (MARATHONS, and the Python tests that build Rust) runs
only if its own file changed or a rule names it. A changed file that calls for no test is named, with the reason. All of it is a
part of the test groups that `tools/gate standard` runs whole: a pass of this stands for none of them. Planning asks no cargo.
"""

import argparse
from collections.abc import Iterable, Iterator
import csv
from dataclasses import dataclass, field
import json
from pathlib import Path
import pickle
import re
import signal
import subprocess
import sys
import tempfile

sys.dont_write_bytecode = True
import gate_manifests  # noqa: E402
import gate_rules  # noqa: E402
import red_ledger  # noqa: E402
import test_groups  # noqa: E402
from gate_rules import Changed  # noqa: E402
from test_groups import ROOT, UNITTEST, Build, Crate, Failure, Group, Invocation, Listed, Router, Selector  # noqa: E402

TOOLS = "tools"
# Whole matches, or a server built for release before the first test.
MARATHONS = frozenset({
    ("dotaoss_world", "test:coverage_determinism"),
    ("dotaoss_lua", "test:deep_match_audit"),
    ("dotaoss_lua", "test:end_to_end"),
    ("dotaoss_lua", "test:workshop_determinism"),
    ("dotaoss_gym", "test:e2e"),
    ("dotaoss_server", "test:match_lifecycle"),
})
BESIDE = ("test:", "example:")  # the test targets beside the library and the binaries: in tests/ and examples/
MOST_TARGETS = 3
MOST_FILES = 3  # a name that more files of tests use says nothing about any of them
# More tests than this are not what a file is about, only because they share its name.
MOST_OF_A_NAME = 400
MOST_BESIDE = 100  # integration tests of a crate, which are many programs to build
UNNAMED = frozenset({"lib", "main", "mod", "build", "tests"})  # what says nothing about what is in a file
PYTHON_TESTS_A_PROCESS = 8
PYTHON_PROCESSES_A_MODULE = 6
LEDGER = ROOT / "tools/red_ledger.tsv"
DRIFT = 30  # lines by which the places in the ledger may be off
# What was read of each source, by its size and date. Whoever can write here can write the tools as well.
CACHE = ROOT / "temp/gate/sources.pickle"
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

    crates: dict[str, str] = field(default_factory=dict)  # those to lint, and why: the changed ones and those that use what changed
    steps: dict[str, str] = field(default_factory=dict)  # the other steps to run, `STEP` or `STEP:CRATE`, and why
    skipped: dict[str, str] = field(default_factory=dict)  # those that no rule selects, and why not
    tests: dict[Place, set[str]] = field(default_factory=dict)
    pending: dict[Place, set[str]] = field(default_factory=dict)  # the contracts that have to fail still
    modules: dict[str, str] = field(default_factory=dict)  # of the Python tests, each with the class to run, or all of it
    reasons: dict[str, list[str]] = field(default_factory=dict)  # by the target or module, as it is told
    later: dict[str, str] = field(default_factory=dict)  # the changed files that call for none, and why

    def because(self, what: str, reason: str) -> None:
        told = self.reasons.setdefault(what, [])
        if reason not in told:
            told.append(reason)


def segments(name: str) -> tuple[str, ...]:
    """The modules that a test is in."""
    return tuple(name.split("::")[:-1])


@dataclass
class Target:
    """A test target of a crate, as its source declares it."""

    root: str
    usual: Build  # the first that has it: the plain one, unless only one with more features does
    modules: dict[str, tuple[str, ...]] = field(default_factory=dict)  # its files, each with the module it is
    tests: dict[str, Build] = field(default_factory=dict)  # each with the first build that a group runs it in
    files: dict[str, str] = field(default_factory=dict)  # its tests, each with the file it is in

    def usually(self) -> list[str]:
        """The tests that need no build of more features. One of those compiles the crate and all below it again, so it takes a
        change of its own tests."""
        return [name for name, build in self.tests.items() if build == self.usual]


class Parsed(dict):
    """What each source file holds, kept from one run to the next as long as the file is the same."""

    def __init__(self, files: Iterable[str]):
        super().__init__()
        self.reader = stamp(Path(test_groups.__file__))
        self.stamps = {file: stamp(ROOT / file) for file in files if file.endswith(".rs")}
        try:
            reader, kept = pickle.loads(CACHE.read_bytes())
        except Exception:  # one that is not there, or that something damaged in whatever way, is none
            reader, kept = None, {}
        if reader == self.reader:
            self.update({file: items for file, (at, items) in kept.items() if self.stamps.get(file) == at})
        self.known = len(self)

    def keep(self) -> None:
        if len(self) == self.known:
            return
        CACHE.parent.mkdir(parents=True, exist_ok=True)
        with tempfile.NamedTemporaryFile(dir=CACHE.parent, delete=False) as file:
            file.write(pickle.dumps((self.reader, {name: (self.stamps[name], items) for name, items in self.items() if name in self.stamps})))
        Path(file.name).replace(CACHE)


def stamp(file: Path) -> tuple[int, int]:
    try:
        found = file.stat()
    except FileNotFoundError:
        return 0, 0
    return found.st_size, found.st_mtime_ns


class Sources:
    """The tests of the crates, read from their source: nothing is built."""

    def __init__(self, crates: dict[str, Crate], groups: list[Group]):
        self.crates = crates
        self.selectors = [selector for group in groups for selector in group.selectors]
        self.available = set(test_groups.files())
        self.parsed = Parsed(self.available)
        self.targets: dict[str, dict[str, Target]] = {}

    def of(self, crate: str) -> dict[str, Target]:
        """The test targets of the crate, in all the builds that the groups run them in."""
        if crate not in self.targets:
            plain = test_groups.plain_build(self.crates[crate], gate_manifests.features)
            builds = sorted({selector.build for selector in self.selectors if selector.build.crate == crate}, key=lambda build: (build != plain, str(build)))
            listings, _, _ = test_groups.list_source(self.crates, builds, test_groups.read_source, self.available, self.parsed)
            found: dict[str, Target] = {}
            for build in builds:
                for name in listings[build].tests:
                    self.add(found.setdefault(name, Target(relative(listings[build].roots[name]), build)), build, listings[build], name)
            self.targets[crate] = found
        return self.targets[crate]

    def add(self, target: Target, build: Build, listed: Listed, name: str) -> None:
        """Adds what a build has of a target, of which others may be known."""
        target.modules.setdefault(target.root, ())
        for (of, module), file in listed.module_paths.items():
            if of == name:
                target.modules.setdefault(relative(file), module)
        for test in listed.tests[name]:
            if test not in target.tests and self.selector(build, name, test) is not None:  # one in no group: `test_groups.py check` tells
                target.tests[test] = build
                target.files[test] = relative(test_groups.test_file(listed, name, test))

    def selector(self, build: Build, target: str, test: str) -> Selector | None:
        """How a group runs a test."""
        return next((selector for selector in self.selectors if selector.build == build and test_groups.selects(selector, target, test)), None)


def relative(file: Path) -> str:
    return str(file).removeprefix(f"{ROOT}/")


class Chooser:
    """Finds what each changed file calls for."""

    def __init__(self, router: Router, changes: list[Changed], sources: Sources | None = None):
        self.router = router
        self.sources = sources or Sources(router.crates, router.groups)
        self.changes = changes
        self.paths = [change.path for change in changes]
        self.choice = Choice()

    def choose(self) -> Choice:
        for change in self.changes:
            path = change.path
            if test_groups.FUZZ_FILE.match(path) or self.router.route(path) == (set(), False):
                continue  # a fuzz target, which a step runs, or a document
            crate = self.router.crate_of(path)
            if crate is not None and crate.name in self.router.linted():
                self.choice.crates.setdefault(crate.name, f"{path} changed")
                if change.is_rust:
                    self.choice.steps.setdefault(f"fmt:{crate.name}", f"{path} changed")
            if not change.code:
                self.choice.later[path] = "only its comments changed"
            elif not (self.rust(path, crate) if crate is not None else self.python(path)):
                self.choice.later.setdefault(path, "it has no test of its own")
        self.by_name()
        self.by_path()
        self.by_view()
        self.by_proof()
        self.by_rule()
        self.still_pending()
        for step in gate_rules.STEPS:
            selected, reason = gate_rules.decide(step, self.changes)
            if selected:
                self.choice.steps[step] = reason
            elif step not in self.choice.steps:
                self.choice.skipped[step] = reason
        self.sources.parsed.keep()
        return self.choice

    # --- by what changed

    def by_name(self) -> None:
        """The crates and the tests that use the name of an item that changed, in the crates that build on its own."""
        named = [(change, *change.used, crate) for change in self.changes if gate_rules.source(change) and (crate := self.router.crate_of(change.path)) is not None]
        uses = gate_rules.uses({name for _, _, items, words, _ in named for name in items | words})
        browser = gate_rules.browser_words() if uses else {}
        for change, shown, items, words, crate in named:
            above = self.router.above(crate.name, launched=False)
            for name in sorted(items | words):
                files = {file: user.name for file in uses[name] - set(self.paths) if (user := self.router.crate_of(file)) is not None and user.name in above}
                reason = f"uses `{name}` of {change.path}"
                if name in shown:
                    self.consumers(set(files.values()) - {crate.name}, reason)
                    for manifest in sorted({f"{fuzz[0]}Cargo.toml" for file in uses[name] if (fuzz := test_groups.FUZZ_FILE.match(file))}):
                        self.choice.steps.setdefault(f"fuzz-check:{manifest}", f"a target {reason}")
                for user in sorted(above if name in shown else items & {name} and {crate.name}):
                    if name in browser.get(user, ()):
                        self.choice.steps.setdefault(gate_rules.BROWSER_BUILDS[user], f"what {user} has for the browser alone {reason}")
                tests = [file for file in sorted(files) if self.holds_tests(file, files[file])]
                if len(tests) <= MOST_FILES:
                    for file in tests:
                        self.tests_in(file, files[file], f"{file} {reason}")

    def by_path(self) -> None:
        """The crates and the tests that name a file by its path which is gone."""
        for path, files in gate_rules.reading(change.path for change in self.changes if change.new is None).items():
            for file in sorted(files - set(self.paths)):
                if (user := self.router.crate_of(file)) is not None:
                    self.consumers({user.name}, f"{file} names {path}, which is gone")
                    if self.holds_tests(file, user.name):
                        self.tests_in(file, user.name, f"{file} names {path}, which is gone")

    def consumers(self, crates: set[str], reason: str) -> None:
        for crate in crates:
            if crate in self.router.linted():
                self.choice.crates.setdefault(crate, reason)
            else:
                self.choice.steps.setdefault("import-clippy" if crate == "import_items" else "import-map-clippy", reason)
            if crate in gate_rules.MINIMAL:
                self.choice.steps.setdefault(gate_rules.MINIMAL[crate], f"{crate} {reason}")

    def by_view(self) -> None:
        """The tests that read what a changed part of the projection writes: by the name of the type, or by a field that holds one, if few do."""
        parts = [change for change in self.changes if re.fullmatch(gate_rules.PROJECTION, change.path) and gate_rules.source(change)]
        if not parts:
            return
        views = gate_rules.views()
        written = {view: change.path for change in parts for view in sorted(views.keys() & set().union(*change.tokens) - gate_rules.WHOLE_VIEWS)}
        uses = gate_rules.uses(set(written).union(*(views[view] for view in written)))
        for view, path in written.items():
            for crate in gate_rules.VIEW_READERS:
                named, held = ({file for name in names for file in uses[name] if file.startswith(f"{self.router.crates[crate].directory}/") and self.holds_tests(file, crate)}
                               for names in ((view,), views[view]))
                for file in sorted(named | (held if len(held) <= MOST_FILES else set())):
                    self.tests_in(file, crate, f"{file} reads `{view}`, which {path} writes")

    def by_proof(self) -> None:
        """The crates whose proofs changed or build on what changed."""
        proofs = {file: crate.name for file in self.sources.available if file.endswith("proofs.rs") and (crate := self.router.crate_of(file)) is not None}
        changes = [(change, crate) for change in self.changes if gate_rules.source(change) and (crate := self.router.crate_of(change.path)) is not None
                   and self.router.above(crate.name, launched=False) & set(proofs.values())]
        uses = gate_rules.uses({name for change, _ in changes for name in change.reached}, "*proofs.rs")
        for change, crate in changes:
            if change.path.endswith("proofs.rs"):
                self.choice.steps.setdefault(f"kani-gate:{crate.name}", f"{change.path} changed")
            above = self.router.above(crate.name, launched=False)
            for name, file in sorted((name, file) for name in change.reached for file in uses[name] if proofs.get(file) in above):
                self.choice.steps.setdefault(f"kani-gate:{proofs[file]}", f"a proof uses `{name}` of {change.path}")

    def holds_tests(self, file: str, crate: str) -> bool:
        items = self.sources.parsed.get(file)
        if items is not None and not items.tests and not items.invocations:
            return False
        return any(file in target.files.values() for target in self.sources.of(crate).values())

    def tests_in(self, file: str, crate: str, reason: str) -> None:
        for name, target in self.sources.of(crate).items():
            if (crate, name) not in MARATHONS:
                self.take(crate, name, [test for test in target.usually() if target.files[test] == file], reason)

    def by_rule(self) -> None:
        """The tests that a rule names. One that names none any more would select nothing, and nobody would hear of it."""
        for rule in gate_rules.TESTS:
            fitting = [change.path for change in self.changes if rule.fits(change)]
            if not fitting:
                continue
            crate, *rest = rule.runs.split()
            reason = f"by a rule for {gate_rules.told(fitting)}"
            if crate.startswith(f"{TOOLS}/"):
                file = ROOT / crate
                found = file.is_file() and all(f"class {name}(" in file.read_text() for name in rest) and self.take_module(file.stem, reason, *rest)
            else:
                target, beginning = self.sources.of(crate).get(rest[0]), "".join(rest[1:])
                tests = [test for test in target.usually() if test.startswith(beginning)] if target is not None else []
                files = {file for file in {target.files[test] for test in tests} if re.search(rule.reading, (ROOT / file).read_text())} if rule.reading else set()
                found = target is not None and self.take(crate, rest[0], [test for test in tests if not rule.reading or target.files[test] in files], reason)
            if not found:
                raise Failure(f"tools/gate_rules.py has a rule for the tests `{rule.runs}`, and there are none: name them as they are called now")

    def still_pending(self) -> None:
        """The pending contracts that the change may have met: whose test file changed, or the hero or the place in the sources that the
        ledger has them under. One that passes now has to be un-ignored."""
        changed = [change for change in self.changes if change.code]
        sources = list(filter(gate_rules.source, changed))
        if not changed:
            return
        with open(LEDGER, newline="") as ledger:
            rows = [row for row in csv.DictReader(ledger, delimiter="\t", quoting=csv.QUOTE_NONE) if row["status"] == "OPEN"]
        for row in rows:
            file, _, _ = row["file:line"].rpartition(":")
            source = next((change.path for change in changed if change.path == file), None) or next(
                (change.path for change in sources if is_place(change, row["engine_site"]) or is_hero(change, row["unit"])), None)
            crate = self.router.crate_of(file)
            if source is None or crate is None:
                continue
            for name, target in self.sources.of(crate.name).items():
                tests = [test for test, at in target.files.items() if at == file and test.rpartition("::")[2] == row["test_fn"]]
                self.take(crate.name, name, tests, f"pending at {source}", self.choice.pending)

    # --- Rust

    def rust(self, path: str, crate: Crate) -> bool:
        """Whether a file of a crate calls for a test."""
        targets = self.sources.of(crate.name)
        holding = {name: target.modules[path] for name, target in targets.items() if path in target.modules}
        integration = {name: module for name, module in holding.items() if name.startswith(BESIDE)}
        if len(integration) > MOST_TARGETS:
            self.choice.later[path] = f"{len(integration)} test targets of {crate.name} build on it"
            return False
        tested = any([self.module(path, crate.name, target, module) for target, module in integration.items()])
        if not integration:
            tested = self.fixture(path, crate.name)
        if path.startswith((f"{crate.directory}/tests/", f"{crate.directory}/benches/", f"{crate.directory}/examples/")):
            return tested
        units = [self.units(path, crate.name, target, holding.get(target)) for target in targets if not target.startswith(BESIDE)]
        return any([tested, *units, self.beside(crate), self.namesakes(path, crate)])

    def beside(self, crate: Crate) -> bool:
        """The integration tests of a crate that one group tests, but for those that something is built for first. Where they are many or
        most of its tests, they are what `standard` is for."""
        targets = self.sources.of(crate.name)
        built_for = {selector.target for selector in self.sources.selectors if selector.build.crate == crate.name and selector.before}
        small = {name: target.usually() for name, target in targets.items()
                 if name.startswith(BESIDE) and (crate.name, name) not in MARATHONS and not built_for & {None, name}}
        if crate.routed or "lib" not in targets or sum(map(len, small.values())) >= min(MOST_BESIDE, len(targets["lib"].usually())):
            return False
        return any([self.take(crate.name, name, tests, f"the integration tests of {crate.name}, which changed") for name, tests in small.items()])

    def units(self, path: str, crate: str, target: str, module: tuple[str, ...] | None) -> bool:
        """The unit tests of a crate: all of them, or those of the file where they are split among many groups."""
        found = self.sources.of(crate)[target]
        whole = any(selector.build == found.usual and selector.target in (None, target) and not selector.filters for selector in self.sources.selectors)
        if whole and (target == "lib" or module is not None):
            others = [test for test, file in found.files.items() if file == path and found.tests[test] != found.usual]
            return any([self.take(crate, target, found.usually(), f"the unit tests of {crate}, which changed"), self.take(crate, target, others, f"in {path}")])
        return module is not None and self.module(path, crate, target, module)

    def module(self, path: str, crate: str, target: str, module: tuple[str, ...]) -> bool:
        """The tests in a file of a test target, or else those that the file is there for."""
        found = self.sources.of(crate)[target]
        own = [test for test, file in found.files.items() if file == path]
        if own:
            return self.take(crate, target, own, f"in {path}")
        if (crate, target) in MARATHONS:
            self.choice.later[path] = f"{crate} {target} takes minutes"
            return False
        below = [test for test in found.usually() if module and segments(test)[:len(module)] == module]
        if below:
            return self.take(crate, target, below, f"below {path}")
        if not target.startswith(BESIDE):
            return False
        if (set(self.paths) - {path}) & set(found.files.values()):
            return True  # a new module changes the file above it
        return self.take(crate, target, found.usually(), f"all of them build on {path}")

    def fixture(self, path: str, crate: str) -> bool:
        """The test target beside whose sources a file lies that is none of them."""
        for target, found in self.sources.of(crate).items():
            root = Path(found.root)
            if target.startswith(BESIDE) and root.name == "main.rs" and Path(path).is_relative_to(root.parent) and (crate, target) not in MARATHONS:
                return self.take(crate, target, found.usually(), f"{path} is beside them")
        return False

    def namesakes(self, path: str, crate: Crate) -> bool:
        """The tests in a module or a target that has the file's name, in the groups that the file is routed to: of its own crate, and for
        what a match is made of those of the crates that split their tests by the parts of a match."""
        file = Path(path)
        name = file.parent.name if file.stem in UNNAMED else file.stem
        if file.suffix != ".rs" or name in UNNAMED | {"src"} or "tests" in file.parts:
            return False
        routed, _ = self.router.route(path) or (set(), False)
        looked = {crate.name} | {each.name for each in self.router.crates.values() if each.routed and re.fullmatch(gate_rules.SOURCES, path)}
        selectors = [selector for group in self.router.groups if group.name in routed for selector in group.selectors if selector.build.crate in looked]
        return any([self.named(name, path, tested, selectors) for tested in dict.fromkeys(selector.build.crate for selector in selectors)])

    def named(self, name: str, path: str, crate: str, selectors: list[Selector]) -> bool:
        found = False
        for target, of_target in self.sources.of(crate).items():
            if (crate, target) in MARATHONS:
                continue
            tests = [test for test, build in of_target.tests.items() if (name in segments(test) or target == f"test:{name}")
                     and any(selector.build == build and test_groups.selects(selector, target, test) for selector in selectors)]
            if len(tests) > MOST_OF_A_NAME:
                self.choice.later[path] = f"the {len(tests)} tests of {crate} {target} that are named after it are more than {MOST_OF_A_NAME}"
            elif tests:
                found |= self.take(crate, target, tests, f"named after {path}")
        return found

    def take(self, crate: str, target: str, names: Iterable[str], reason: str, to: dict[Place, set[str]] | None = None) -> bool:
        """Adds tests of a target, each as its group runs it."""
        builds, names = self.sources.of(crate)[target].tests, list(names)
        for name in names:
            selector = self.sources.selector(builds[name], target, name)
            assert selector is not None, "a target has only tests that a group runs"
            before = selector.before if target.startswith(BESIDE) else ()  # no unit test starts what those build
            (self.choice.tests if to is None else to).setdefault(Place(builds[name], target, selector.args, selector.env, before), set()).add(name)
        if names:
            self.choice.because(f"{crate} {target}{'' if to is None else ' pending'}", reason)
        return bool(names)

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

    def take_module(self, name: str, reason: str, only: str = "") -> bool:
        if not only or name not in self.choice.modules:
            self.choice.modules[name] = only
        self.choice.because(f"{TOOLS}/{name}.py", reason)
        return True


def is_place(change: Changed, site: str) -> bool:
    """Whether a change is where the ledger says a contract is open: at the line, in a module of the file, or in another file of the hero."""
    hero = hero_of(change.path)
    for path, line in re.findall(r"((?:crates|tools)/[\w/.-]+\.\w+)(?::(\d+))?", site):
        if path == change.path and (not line or any(first - DRIFT <= int(line) <= last + DRIFT for first, last in change.lines)):
            return True
        if path != change.path and (change.path.startswith(path.removesuffix(".rs") + "/") or (hero and hero == hero_of(path))):
            return True
    return False


def is_hero(change: Changed, unit: str) -> bool:
    """Whether a change is in the kit or the system of the hero that the ledger has a contract under. The place it names may be in the
    kit of another: what a hero copies is written where it is copied from."""
    found = re.fullmatch(r"crates/(?:kits/\w+/src|dotaoss_sim/src/game/systems)/(\w+)\.rs", change.path)
    return found is not None and unit == f"hero:{red_ledger.HERO_COMPANION_FILES.get(found[1], found[1])}"


def hero_of(path: str) -> str | None:
    found = re.search(r"kits/\w+/src/(\w+)\.rs$|/heroes/(\w+)", path)
    return found and (found[1] or found[2])


def imported_by(script: Path) -> set[str]:
    """The words in the imports of a script. Any may be the name of a module."""
    text = script.read_text(errors="replace") if script.is_file() else ""
    return {word for line in IMPORT.findall(text) for word in re.findall(r"\w+", line)}


# --- what is told --------------------------------------------------------------------------------------------------------------


def plan(choice: Choice) -> str:
    """What the gate reads."""
    return json.dumps({"steps": {f"clippy:{crate}": why for crate, why in sorted(choice.crates.items())} | choice.steps, "skipped": choice.skipped,
                       "tests": list(told(choice)), "later": [f"{path}: {why}" for path, why in choice.later.items()]})


def told(choice: Choice) -> Iterator[str]:
    """Each target or module of the choice, how many of its tests, and why."""
    counts: dict[str, int] = {}
    for some, kind in ((choice.tests, ""), (choice.pending, " pending")):
        for place, names in some.items():
            what = f"{place.build.crate} {place.target}{kind}"
            counts[what] = counts.get(what, 0) + len(names)
    for what, reasons in choice.reasons.items():
        shown = "; ".join(reasons[:3]) + (f"; and {len(reasons) - 3} more" if len(reasons) > 3 else "")
        yield f"{what}{f' ({counts[what]} tests)' if what in counts else ''}: {shown}"


# --- running ------------------------------------------------------------------------------------------------------------------


def build(crates: dict[str, Crate], choice: Choice) -> dict[Build, Listed]:
    """Builds the test targets that hold a test of the choice, and asks each for its tests."""
    targets: dict[Build, set[str]] = {}
    for place in (*choice.tests, *choice.pending):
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
    if not choice.tests and not choice.pending:
        return []
    listings, places = build(crates, choice), {"target_dir": test_groups.target_directory()}
    runs = []
    for place, names, pending in (*((*each, False) for each in choice.tests.items()), *((*each, True) for each in choice.pending.items())):
        listed = listings[place.build]
        if missing := names - set(listed.tests.get(place.target, ())):
            raise Failure(f"{place.build.crate} {place.target} has no test {', '.join(sorted(missing)[:5])}, which its source declares (tools/test_groups.py check)")
        target = test_groups.Target(place.build, place.target, tuple(sorted(names)), place.args, place.env)
        run = test_groups.invocation(crates, listed, target, {f"{place.build.crate} {place.target}"}, places)
        run.requires = tuple(" ".join(command) for command in place.before)
        if pending and set(run.pending) != names:
            raise Failure(f"{place.build.crate} {place.target}: the ledger has contracts open that are none: {', '.join(sorted(names - set(run.pending))[:5])}")
        runs.append(test_groups.still_red_run(run) if pending else run)
    return runs


def before_runs(choice: Choice) -> list[Invocation]:
    """What the groups build before their tests, each command once."""
    commands = dict.fromkeys(command for place in choice.tests for command in place.before)
    return [Invocation(" ".join(command), list(command), ROOT, {}, None, {"before"}) for command in commands]


def python_runs(modules: dict[str, str]) -> list[Invocation]:
    """The Python tests, those of a long module in several processes."""
    ids = test_groups.list_unittest(TOOLS).tests[UNITTEST] if modules else []
    start = f"import sys, unittest; sys.path.insert(0, {TOOLS!r}); unittest.main(module=None, argv=['unittest', *sys.argv[1:]])"
    runs = []
    for module in sorted(modules):
        own = [name for name in ids if name.startswith(f"{module}.{modules[module]}")]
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
        crates, groups, routes = test_groups.load(gate_manifests.metadata, gate_manifests.features)
        base, paths = test_groups.changed(options.base or test_groups.default_base())
        choice = Chooser(Router(crates, groups, routes), gate_rules.read_changes(base, paths)).choose()
        if options.action == "plan":
            print(plan(choice))
            return 0
        return 0 if run(crates, choice) else 1
    except Failure as failure:
        print(f"gate-targets: {failure}", file=sys.stderr)
        return 2
    except KeyboardInterrupt:
        return 128 + signal.SIGINT


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
