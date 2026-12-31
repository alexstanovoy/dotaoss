#!/usr/bin/env python3
"""The test groups of this repository (tools/test_groups.toml): which tests a change runs, and the proof that none is left out.

    tools/test_groups.py check [--direct | --consumers | --all] [--base REV] [--no-build]
                                                      every test in exactly one group, every file routed, at most 48 groups
    tools/test_groups.py list                         every group with its description and whether it is heavy
    tools/test_groups.py plan [--direct | --consumers | --all] [--base REV]
                                                      the groups and crates the change since the merge-base with REV selects:
                                                      --direct the changed crates and the groups that test them, --consumers
                                                      (the default) every crate that builds on them and its groups as well
    tools/test_groups.py run [--record FILE] [--cpus N] [--affected [--base REV]] [--fast-only] [GROUP...]
                                                      the groups' tests and commands side by side, their threads within
                                                      N CPUs (TEST_GROUPS_CPUS; default: the CPUs the run may use),
                                                      stopping at the first failure
    tools/test_groups.py pending [the options of run] [GROUP...]
                                                      the groups' pending parity contracts (see below) with --ignored, and
                                                      fails for each that passes

REV defaults to origin/main (main where there is no origin). `check` lists the tests of the crates the change selects
(every crate with --all, or when a file of the change selects everything) by building their test targets in each build the groups use and with all their features; a crate
outside the change keeps the tests and the groups it had at the merge-base, which passed, and so does a build beyond a
crate's plain one that no running group uses, no changed file names a feature of and no changed Rust file needs (see
check_tests, builds_to_list, beyond_plain and check_feature_files). `run` runs the test binaries
the listing built directly, side by side and the longest of the last run first (target/test-groups-history.json), and
checks that each ran exactly as many tests as its groups select, so this selection and libtest's own cannot drift apart.
A test ignored with a reason that starts `pv3 RED:` is a pending parity contract: a review's canonical test that is red until
its fix wave lands, and that wave un-ignores it. `run` does not execute it, counts it per test binary as `pending: N` and fails
unless exactly the tests the source marks so (and no other test) were ignored; `pending` runs them with `--ignored` and fails
when one passes, because its wave has to un-ignore it. Any other ignored test fails `run` (see MANUAL_RECORDERS and
LOCAL_CONFORMANCE for the exceptions).
`plan` prints five lines:
    reach direct|consumers|everything [FILE]    how far it looks past the changed crates. A change of FILE, which every build
                                                comes from (Cargo.toml, this script) or which nothing names, selects everything
    groups NAME...                              the groups to run
    crates NAME...                              the crates to lint
    fuzz 0|1                                    whether to run the fuzz targets: one of them or a fuzz manifest changed, or, but
                                                for --direct, their runner or a crate they build on
    scope full|direct-HASH|consumers-HASH       what a stamp of the check names besides the tree: a pass of the one reach is
                                                none of the other

`check --no-build` builds nothing: it reads the `#[test]` functions of every test target of every crate from the source (the
module tree from the target's root file, the tests the repository's own `macro_rules!` macros write expanded, each test
placed in the builds whose features, required features and cfgs compile it in) and checks all of the above that needs no
binary. Doc tests, tests behind a cfg it cannot evaluate (counted in its summary) and the files rustc actually built are the
full check's: it is the quick check while working, and the full one stays the merge check.
"""

import argparse
import functools
import hashlib
import json
import math
import os
import posixpath
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time
import tomllib
from collections import deque
from collections.abc import Iterator
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass, field, replace
from pathlib import Path

ROOT = Path(subprocess.run(["git", "rev-parse", "--show-toplevel"], capture_output=True, text=True, check=True).stdout.strip())
CONFIG = ROOT / "tools/test_groups.toml"
# Every fuzz crate: the repository's own and the ones crates keep beside their sources (each a workspace of its own).
FUZZ_PATTERNS = ("fuzz/Cargo.toml", "crates/*/fuzz/Cargo.toml")
FUZZ_FILE = re.compile(r"(crates/[^/]+/)?fuzz/")
# How far a plan looks past the changed crates: not at all, or to every crate that builds on them.
DIRECT, CONSUMERS = "direct", "consumers"
PROFILE = "test-release"
# A unittest suite is a build of its own: its directory stands where a crate's name does.
UNITTEST = "unittest"
# At most this many groups: few enough to know each by name, enough to follow the code's crates and subsystems.
MAX_GROUPS = 48
# These write reference data by hand; they are not regression contracts and never run in a gate.
MANUAL_RECORDERS = {
    ("dotaoss_world", "lib"): frozenset({
        "game::tests::determinism::print_pins",
        "game::tests::determinism::print_blind_pins",
        "game::tests::stats::creep_bounty_fixture::capture_creep_bounty_fixture",
    }),
}


# The ignore reason of a pending parity contract (see the module header); the audit of ignored tests, tools/ignored_audit.sh, knows it too.
PENDING_REASON = "pv3 RED:"

# Local sources are explicitly optional and never fetched by the public gate. Only
# these exact contracts may be omitted; ordinary ignored tests still fail the run.
LOCAL_CONFORMANCE = {
    ("dotaoss_lua", "test:runtime_sandbox", "local_scripts::local_pack_reads_observed_movement_stability_and_issues_a_body_order"):
        ("DOTAOSS_LUA_LOCAL_PACK", "tools/test_lua_local.sh"),
    ("dotaoss_lua", "test:runtime_sandbox", "local_scripts::local_pack_reads_its_controller_and_issues_orders_without_a_controller_api_failure"): ("DOTAOSS_LUA_LOCAL_PACK", "tools/test_lua_local.sh"),
    ("dotaoss_lua", "test:runtime_sandbox", "local_scripts::local_pack_issues_a_body_order_through_the_host_before_the_first_minute"):
        ("DOTAOSS_LUA_LOCAL_PACK", "tools/test_lua_local.sh"),
    ("dotaoss_lua", "test:runtime_sandbox", "local_scripts::local_scripts_play_a_complete_match_without_script_failures"):
        ("DOTAOSS_LUA_LOCAL_PACK", "tools/test_lua_local.sh"),
    ("dotaoss_lua", "test:workshop_determinism", "workshop_top2_5v5_determinism_pin"):
        ("DOTAOSS_WORKSHOP_PACK_RADIANT", "tools/pins.py verify workshop"),
    ("dotaoss_dem_convert", "test:parity_v3_s03", "dem_conversion_caps_buffered_pregame_snapshots_in_playback"):
        ("DOTAOSS_TEST_DEM_DIR", "tools/test_groups.py run dem_convert"),
}


def local_conformance(crate: str, target: str, selected: list[str]) -> tuple[list[str], list[str]]:
    omitted, arguments = [], []
    for name in selected:
        requirement = LOCAL_CONFORMANCE.get((crate, target, name))
        if requirement is None:
            continue
        variable, command = requirement
        if os.environ.get(variable):
            arguments = ["--include-ignored"]
        else:
            omitted.append(name)
            print(f"test-groups: optional local conformance not run: {crate} {name}; "
                  f"set {variable} and run {command} (public contracts only)")
    return omitted, arguments


class Failure(Exception):
    """A problem to report to the user, one per line."""


@dataclass(frozen=True)
class Build:
    """How a crate's tests are built: the cargo flags that change the artifacts."""

    crate: str
    profile: str
    features: tuple[str, ...]


@dataclass(frozen=True)
class Selector:
    build: Build
    target: str | None  # None: every test target of the crate
    filters: tuple[str, ...]
    args: tuple[str, ...]
    env: tuple[tuple[str, str], ...]
    before: tuple[tuple[str, ...], ...]


@dataclass
class Group:
    name: str
    paths: list[str]
    also_paths: list[str]
    selectors: list[Selector]
    commands: list[list[str]]
    about: str = ""


@dataclass
class Crate:
    name: str
    directory: str  # relative to ROOT
    manifest: str | None  # outside the workspace: its own manifest
    routed: bool
    features: list[str]
    profile: str
    all_features: tuple[str, ...]  # every feature but the wasm-only ones
    has_default: bool
    dependents: set[str] = field(default_factory=set)  # direct, by Cargo (development dependencies too)
    launchers: set[str] = field(default_factory=set)  # direct, declared: crates whose tests run this one's binary
    harnessless: set[str] = field(default_factory=set)  # test targets with `harness = false`
    benches: set[str] = field(default_factory=set)
    targets: list[dict] = field(default_factory=list)  # as cargo metadata gives them
    profiles: dict = field(default_factory=dict)  # the [profile] table its builds use (its workspace's)


@dataclass
class Listed:
    """The tests a build of a crate holds: per target, its names and the file the target starts at."""

    tests: dict[str, list[str]]
    roots: dict[str, Path]
    executables: dict[str, Path] = field(default_factory=dict)
    sources: set[str] = field(default_factory=set)  # the crate's files its test binaries are built from (rustc's dep-info)
    unread_doc: bool = False  # read from the source: the doc tests it may hold are not among `tests`
    pending: dict[str, frozenset[str]] = field(default_factory=dict)  # per target: the tests its source ignores as pending parity contracts
    module_paths: dict[tuple[str, tuple[str, ...]], Path] = field(default_factory=dict)  # (target, module segments) -> resolved file (follows #[path])
    has_doc: bool = False  # True when Cargo reports a lib target with `doctest = true`


def git(*args: str) -> str:
    return subprocess.run(["git", *args], cwd=ROOT, capture_output=True, text=True, check=True).stdout


def glob_regex(pattern: str) -> re.Pattern[str]:
    """`**` crosses directories, `*` and `?` do not."""
    out = ""
    for part in re.split(r"(\*\*|\*|\?)", pattern):
        out += {"**": ".*", "*": "[^/]*", "?": "[^/]"}.get(part, re.escape(part))
    return re.compile(out + r"\Z")


def metadata(manifest: str | None) -> dict:
    command = ["cargo", "metadata", "--format-version", "1", "--no-deps", "--offline"]
    if manifest:
        command += ["--manifest-path", str(ROOT / manifest)]
    return json.loads(subprocess.run(command, cwd=ROOT, capture_output=True, text=True, check=True).stdout)


@functools.cache
def cargo_features(name: str, manifest: str | None, requested: tuple[str, ...]) -> tuple[str, ...]:
    """Ask the same resolver as cargo test, isolating the package from unrelated workspace roots."""
    command = ["cargo", "tree", "--offline", "--locked", "--edges", "normal", "--depth", "0",
               "--prefix", "none", "--format", "{f}", "-p", name]
    if manifest:
        command += ["--manifest-path", manifest]
    if requested:
        command += ["--features", ",".join(requested)]
    result = subprocess.run(command, cwd=ROOT, capture_output=True, text=True, timeout=600)
    if result.returncode:
        raise Failure(f"cannot resolve features of {name}: {result.stderr.strip()}")
    return tuple(sorted(set(result.stdout.strip().split(",")) - {"default", ""}))


def build_features(crate: Crate, extra=(), resolve=cargo_features) -> tuple[str, ...]:
    wanted = tuple(sorted(set(crate.features).union(extra)))
    return resolve(crate.name, crate.manifest, wanted) if wanted or crate.has_default else ()


def load_crates(config: dict, metadata=metadata) -> dict[str, Crate]:
    crates: dict[str, Crate] = {}
    outside: dict[str, dict] = {}  # the packages of the crates with a manifest of their own, which also depend on workspace crates
    workspace = metadata(None)
    for name, settings in config["crate"].items():
        manifest = settings.get("manifest")
        meta = metadata(manifest) if manifest else workspace
        package = next((p for p in meta["packages"] if p["name"] == name), None)
        if package is None:
            raise Failure(f"test_groups.toml: crate {name} is no package of the repository")
        table = package["features"]
        wasm_only = set(settings.get("wasm_only_features", []))
        manifest_toml = tomllib.loads(Path(package["manifest_path"]).read_text())
        if manifest:
            outside[name] = package
        crates[name] = Crate(
            name=name,
            directory=str(Path(package["manifest_path"]).parent.relative_to(ROOT)),
            manifest=manifest,
            routed=settings.get("routed", False),
            features=settings.get("features", []),
            profile=settings.get("profile", PROFILE),
            all_features=tuple(sorted(set(table) - wasm_only - {"default"})),
            has_default="default" in table,
            launchers=set(settings.get("dependents", [])),
            harnessless={t["name"] for t in manifest_toml.get("test", []) if t.get("harness") is False},
            benches={t["name"] for t in package["targets"] if "bench" in t["kind"]},
            targets=package["targets"],
            profiles=tomllib.loads((Path(meta["workspace_root"]) / "Cargo.toml").read_text()).get("profile", {}),
        )
    members = {p["name"]: p for p in workspace["packages"]}
    for name, package in members.items():
        if name not in crates:
            raise Failure(f"test_groups.toml: workspace crate {name} has no [crate.{name}] table")
    for name, package in {**members, **outside}.items():
        for dependency in package["dependencies"]:
            if dependency.get("path") and dependency["name"] in crates:
                crates[dependency["name"]].dependents.add(name)
    return crates


def load(metadata=metadata, resolve=cargo_features) -> tuple[dict[str, Crate], list[Group], list[tuple[list[str], list[str]]]]:
    """The crates, groups and routes. Cargo tells of the crates, unless the caller names what else does (tools/gate_manifests.py)."""
    config = tomllib.loads(CONFIG.read_text())
    crates = load_crates(config, metadata)
    groups = [load_group(entry, crates, resolve) for entry in config.get("group", [])]
    routes = [(route["paths"], route["groups"]) for route in config.get("route", [])]
    return crates, groups, routes


def load_group(entry: dict, crates: dict[str, Crate], resolve=cargo_features) -> Group:
    selectors = []
    for test in entry.get("tests", []):
        if "unittest" in test:  # Python tests: every test_*.py under the directory
            build = Build(test["unittest"], UNITTEST, ())
            selectors.append(Selector(build, UNITTEST, (), (), (), ()))
            continue
        if test.get("filters") and not test.get("target"):
            raise Failure(f"test_groups.toml: group {entry['name']} filters {test['crate']} without a target: name the target the filters are for")
        crate = crates.get(test["crate"])
        if crate is None:
            raise Failure(f"test_groups.toml: group {entry['name']} names crate {test['crate']}, which has no [crate] table")
        build = Build(crate.name, test.get("profile", crate.profile), build_features(crate, test.get("features", ()), resolve))
        selectors.append(
            Selector(
                build=build,
                target=test.get("target"),
                filters=tuple(test.get("filters", [])),
                args=tuple(test.get("args", [])),
                env=tuple(sorted(test.get("env", {}).items())),
                before=tuple(tuple(command) for command in test.get("before", [])),
            )
        )
    return Group(
        entry["name"],
        entry.get("paths", []),
        entry.get("also_paths", []),
        selectors,
        entry.get("commands", []),
        entry.get("about", ""),
    )


class Router:
    """Which groups a change to a file runs."""

    def __init__(self, crates: dict[str, Crate], groups: list[Group], routes: list[tuple[list[str], list[str]]]):
        self.crates = crates
        self.groups = groups
        self.names = [group.name for group in groups]
        self.route_paths = routes
        self.routes = [([glob_regex(p) for p in paths], targets) for paths, targets in routes]
        self.owned = [([glob_regex(p) for p in group.paths], group.name) for group in groups]
        self.also = [
            ([glob_regex(p) for p in group.also_paths if not p.startswith("!")],
             [glob_regex(p[1:]) for p in group.also_paths if p.startswith("!")], group.name)
            for group in groups
        ]

    def above(self, crate: str, launched: bool = True) -> set[str]:
        """The crate and every crate depending on it: by Cargo, and with `launched` by a declared `dependents` too."""
        seen, todo = {crate}, [crate]
        while todo:
            current = self.crates[todo.pop()]
            for dependent in current.dependents | (current.launchers if launched else set()):
                if dependent not in seen:
                    seen.add(dependent)
                    todo.append(dependent)
        return seen

    def testing(self, crates: set[str]) -> set[str]:
        """The groups that hold tests of any of `crates`."""
        return {g.name for g in self.groups if any(s.build.crate in crates for s in g.selectors)}

    def crate_wide(self, crate: str) -> set[str]:
        return self.testing(self.above(crate))

    def expand(self, token: str) -> set[str]:
        if token == "*":
            return set(self.names)
        if token.startswith("@"):
            return self.crate_wide(token[1:])
        if token.endswith("*"):
            return {name for name in self.names if name.startswith(token[:-1])}
        return {token} if token in self.names else set()

    def workspace(self) -> set[str]:
        return {name for name, crate in self.crates.items() if crate.manifest is None}

    def linted(self) -> set[str]:
        """The crates a plan lints: the workspace's."""
        return self.workspace()

    def crate_of(self, path: str) -> Crate | None:
        inside = [c for c in self.crates.values() if path.startswith(c.directory + "/")]
        return max(inside, key=lambda c: len(c.directory), default=None)

    def owners(self, path: str) -> set[str]:
        """The groups whose `paths` name the file."""
        return {name for patterns, name in self.owned if any(p.match(path) for p in patterns)}

    def route(self, path: str) -> tuple[set[str], bool] | None:
        """The groups a change to `path` runs and whether it runs everything; None when nothing names the file."""
        groups = self.owners(path)
        named = bool(groups)
        everything = False
        for patterns, targets in self.routes:
            if any(p.match(path) for p in patterns):
                named = True
                everything |= "*" in targets
                for token in targets:
                    groups |= self.expand(token)
        if named and not groups and not everything:
            return set(), False  # a route that runs nothing (documents), in a crate too
        crate = self.crate_of(path)
        if crate is not None and not crate.routed:
            groups |= self.crate_wide(crate.name)
            named = True
        if not named:
            return None
        groups |= {name for take, leave, name in self.also if any(p.match(path) for p in take) and not any(p.match(path) for p in leave)}
        return groups, everything

    def direct(self, path: str, routed: set[str]) -> set[str]:
        """Those of the groups `routed` for a change to `path` that test the crate it is in or name the file, and where none
        does, all of them: no change of a crate goes untested."""
        crate = self.crate_of(path)
        if crate is None:
            return routed
        return routed & (self.testing({crate.name}) | self.owners(path)) or routed


def files() -> list[str]:
    return sorted(set(git("ls-files").splitlines()) | set(git("ls-files", "--others", "--exclude-standard").splitlines()))


def changed(base: str) -> tuple[str, list[str]]:
    """The merge-base with `base` and the paths changed since, committed or not; a moved file counts at both its paths."""
    found = subprocess.run(["git", "merge-base", "HEAD", base], cwd=ROOT, capture_output=True, text=True)
    if found.returncode != 0:
        raise Failure(f"no merge-base of HEAD and {base}: {found.stderr.strip()}")
    merge_base = found.stdout.strip()
    diff = git("diff", "--name-only", "--no-renames", merge_base).splitlines()
    return merge_base, sorted(set(diff) | set(git("ls-files", "--others", "--exclude-standard").splitlines()))


def default_base() -> str:
    found = subprocess.run(["git", "rev-parse", "-q", "--verify", "origin/main"], cwd=ROOT, capture_output=True)
    return "origin/main" if found.returncode == 0 else "main"


def fuzz_dependencies() -> set[str]:
    """The crates the fuzz targets of every fuzz crate build on directly (the fuzz crates are outside the workspace, so
    Cargo's graph of them is not the router's)."""
    found: set[str] = set()
    for pattern in FUZZ_PATTERNS:
        for path in sorted(ROOT.glob(pattern)):
            manifest = tomllib.loads(path.read_text())
            found |= {name for name, spec in manifest["dependencies"].items() if isinstance(spec, dict) and "path" in spec}
    return found


def forces_everything(router: Router, paths: list[str]) -> str | None:
    """The first of `paths` whose change selects everything: what every build comes from, or a file nothing names."""
    for path in paths:
        routed = router.route(path)
        if routed is None or routed[1]:
            return path
    return None


def plan(router: Router, paths: list[str] | None, direct: bool = False) -> tuple[set[str], set[str], bool]:
    """Groups to run, workspace crates to lint and whether the fuzz targets are to be run; `paths` None: everything. With
    `direct` only the changed crates and what tests them, else every crate that builds on them and its groups as well."""
    workspace = router.linted()
    if paths is None:
        return set(router.names), workspace, True
    fuzz_changed = any(FUZZ_FILE.match(path) for path in paths)
    if forces_everything(router, paths) is not None:
        return set(router.names), workspace, fuzz_changed or not direct
    groups: set[str] = set()
    touched: set[str] = set()
    for path in paths:
        routed, _ = router.route(path)
        groups |= router.direct(path, routed) if direct else routed
        crate = router.crate_of(path)
        if routed and crate is not None and crate.name in workspace:
            touched.add(crate.name)
    if direct:
        return groups, touched, fuzz_changed
    crates: set[str] = set()
    for crate in touched:
        crates |= router.above(crate, launched=False) & workspace
    # `crates` holds every crate above a changed one, so it meets the fuzz targets' crates exactly when one of them is affected
    return groups, crates, fuzz_changed or "tools/fuzz_smoke.py" in paths or bool(crates & fuzz_dependencies())


def plan_report(router: Router, merge_base: str | None, paths: list[str] | None, direct: bool = False) -> list[str]:
    """`plan`'s lines (the header of this file says what each tells)."""
    chosen, lint, fuzz = plan(router, paths, direct)
    ordered = [n for n in router.names if n in chosen]
    forced_by = None if paths is None else forces_everything(router, paths)
    everything = paths is None or forced_by is not None
    reach = DIRECT if direct else CONSUMERS
    scope = scope_of(None if everything else merge_base, ordered, sorted(lint), fuzz, reach)
    looked = " ".join(["everything", *([forced_by] if forced_by else [])]) if everything else reach
    return [f"reach {looked}", " ".join(["groups", *ordered]), " ".join(["crates", *sorted(lint)]), f"fuzz {int(fuzz)}", f"scope {scope}"]


def scope_of(merge_base: str | None, groups: list[str], crates: list[str], fuzz: bool, reach: str = CONSUMERS) -> str:
    """What a stamp of a check covers besides the tree: `full` (everything, also when a file of the change selects it all), or
    how far it reached, what was compared with and what that selected."""
    if merge_base is None:
        return "full"
    selection = json.dumps([merge_base, groups, crates, fuzz])
    return f"{reach}-{hashlib.sha256(selection.encode()).hexdigest()[:16]}"


def cargo_test(crates: dict[str, Crate], build: Build) -> list[str]:
    command = ["cargo", "test"]
    manifest = crates[build.crate].manifest
    if manifest:
        command += ["--manifest-path", manifest]
    command += ["-p", build.crate, "--profile", build.profile]
    if build.features:
        command += ["--features", ",".join(build.features)]
    return command


def target_name(target: dict) -> str:
    kind = target["kind"][0]
    if kind in ("lib", "rlib", "dylib", "cdylib", "staticlib", "proc-macro"):
        return "lib"
    return f"{kind}:{target['name']}"


@functools.lru_cache(maxsize=1)
def rust_lib_dirs() -> tuple[str, ...]:
    """Shared-library directories cargo puts on LD_LIBRARY_PATH so proc-macro unit test binaries find libstd."""
    dirs: list[str] = []
    for flag in ("target-libdir", "sysroot"):
        got = subprocess.run(["rustc", "--print", flag], capture_output=True, text=True, check=True).stdout.strip()
        path = Path(got) / "lib" if flag == "sysroot" else Path(got)
        if str(path) not in dirs:
            dirs.append(str(path))
    return tuple(dirs)


def test_binary_ld_path(executable: Path, current: str | None = None) -> str:
    """LD_LIBRARY_PATH value matching cargo test: target deps dir, rustc target-libdir, sysroot/lib, then existing."""
    entries: list[str] = []
    for part in (str(executable.parent), *rust_lib_dirs(), *(current.split(os.pathsep) if current else ())):
        if part and part not in entries:
            entries.append(part)
    return os.pathsep.join(entries)


def batch_command(crates: dict[str, Crate], batch: list[Build]) -> list[str]:
    """One `cargo test` command covering every `Build` in `batch` (all share manifest and profile)."""
    if len(batch) == 1:
        return cargo_test(crates, batch[0])
    ordered = sorted(batch, key=lambda b: (0 if b.crate == "dotaoss_world" else 1, b.crate, b.features))
    manifest = crates[ordered[0].crate].manifest
    profile = ordered[0].profile
    command = ["cargo", "test"]
    if manifest:
        command += ["--manifest-path", manifest]
    command += ["--profile", profile]
    features: list[str] = []
    for build in ordered:
        command += ["-p", build.crate]
        for feature in build.features:
            features.append(f"{build.crate}/{feature}")
    if features:
        command += ["--features", ",".join(features)]
    return command


def batch_feature_conflicts(crates: dict[str, Crate], batch: list[Build]) -> set[str]:
    """Return crate names in `batch` whose own root Cargo features (`--depth 0`) would change if
    built together. Transitive dependency feature drift is checked separately via
    `drifted_batch_builds` and standalone `cargo check --all-targets` during `check`."""
    if len(batch) <= 1:
        return set()
    manifest = crates[batch[0].crate].manifest
    command = ["cargo", "tree", "--offline", "--locked", "--edges", "normal,build,dev", "--depth", "0",
               "--prefix", "none", "--format", "{p}\t{f}"]
    if manifest:
        command += ["--manifest-path", manifest]
    features: list[str] = []
    for build in batch:
        command += ["-p", build.crate]
        for feature in build.features:
            features.append(f"{build.crate}/{feature}")
    if features:
        command += ["--features", ",".join(features)]
    result = subprocess.run(command, cwd=ROOT, capture_output=True, text=True, timeout=600)
    if result.returncode != 0:
        return {b.crate for b in batch[1:]}
    resolved: dict[str, tuple[str, ...]] = {}
    for line in result.stdout.splitlines():
        if "\t" not in line:
            continue
        pkg, feat_text = line.split("\t", 1)
        name = pkg.split()[0]
        resolved[name] = tuple(sorted(set(feat_text.strip().split(",")) - {"default", ""}))
    return {b.crate for b in batch if resolved.get(b.crate) != b.features}


@functools.cache
def _cargo_tree_graph(
    root: Path,
    manifest: str | None,
    pkg_features: tuple[tuple[str, tuple[str, ...]], ...],
) -> dict[str, frozenset[tuple[str, ...]]]:
    """Resolve the full transitive normal+build+dev feature graph for one or more packages."""
    command = [
        "cargo", "tree", "--offline", "--locked",
        "--edges", "normal,build,dev", "--prefix", "none", "--format", "{p}\t{f}",
    ]
    if manifest:
        command += ["--manifest-path", manifest]
    multi = len(pkg_features) > 1
    features: list[str] = []
    for crate_name, feats in pkg_features:
        command += ["-p", crate_name]
        for feature in feats:
            features.append(f"{crate_name}/{feature}" if multi else feature)
    if features:
        command += ["--features", ",".join(features)]
    result = subprocess.run(command, cwd=root, capture_output=True, text=True, timeout=600)
    if result.returncode != 0:
        raise Failure(f"cannot resolve dependency graph for {pkg_features}: {result.stderr.strip()}")
    graph: dict[str, set[tuple[str, ...]]] = {}
    for line in result.stdout.splitlines():
        if "\t" not in line:
            continue
        pkg, feat_text = line.split("\t", 1)
        feat_text = feat_text.removesuffix(" (*)").strip()
        fset = tuple(sorted(set(feat_text.split(",")) - {"default", ""}))
        graph.setdefault(pkg.strip(), set()).add(fset)
    return {pkg: frozenset(sets) for pkg, sets in graph.items()}


def drifted_batch_builds(crates: dict[str, Crate], batch: list[Build]) -> list[Build]:
    """Return builds in `batch` whose transitive dependency feature graph differs from standalone."""
    if len(batch) <= 1:
        return []
    manifest = crates[batch[0].crate].manifest
    batch_key = tuple(sorted((b.crate, b.features) for b in batch))
    batch_graph = _cargo_tree_graph(ROOT, manifest, batch_key)
    drifted: list[Build] = []
    for build in batch:
        standalone_graph = _cargo_tree_graph(ROOT, manifest, ((build.crate, build.features),))
        if any(batch_graph.get(pkg) != feats for pkg, feats in standalone_graph.items()):
            drifted.append(build)
    return drifted


def standalone_check_command(crates: dict[str, Crate], build: Build) -> tuple[str, list[str]]:
    """Fast check-only standalone command matching `build`'s exact features and debug_assertions cfg."""
    crate = crates[build.crate]
    check_profile = "dev" if profile_debug_assertions(crate.profiles, build.profile) else build.profile
    command = ["cargo", "check"]
    if crate.manifest:
        command += ["--manifest-path", crate.manifest]
    command += ["-p", build.crate, "--profile", check_profile, "--all-targets"]
    if build.features:
        command += ["--features", ",".join(build.features)]
    return check_profile, command


def batch_builds(crates: dict[str, Crate], builds: list[Build]) -> list[list[Build]]:
    """Partition Cargo `builds` into minimal feature-isolated batches sharing `(manifest, profile)`."""
    buckets: dict[tuple[str | None, str], list[Build]] = {}
    for build in builds:
        manifest = crates[build.crate].manifest
        buckets.setdefault((manifest, build.profile), []).append(build)
    batches: list[list[Build]] = []
    for (manifest, _profile), group in sorted(buckets.items(), key=lambda kv: (kv[0][0] or "", kv[0][1])):
        if manifest is not None or len(group) == 1:
            batches.extend([b] for b in group)
            continue
        # Prefer grouping plain builds together in layer 0, then remaining builds by descending
        # feature count so probe-only all_features builds batch together while narrower executed
        # feature builds (e.g. `server_profile`) stay identical across `check` and `run`.
        remaining = sorted(group, key=lambda b: (0 if b == plain_build(crates[b.crate]) else 1, -len(b.features), b.crate, b.features))
        while remaining:
            candidate: list[Build] = []
            seen: set[str] = set()
            next_remaining: list[Build] = []
            for build in remaining:
                if build.crate in seen:
                    next_remaining.append(build)
                else:
                    candidate.append(build)
                    seen.add(build.crate)
            while len(candidate) > 1:
                conflicts = batch_feature_conflicts(crates, candidate)
                if not conflicts:
                    break
                kept, split_out = [], []
                for build in candidate:
                    if build.crate in conflicts and (kept or len(split_out) < len(candidate) - 1):
                        split_out.append(build)
                    else:
                        kept.append(build)
                if not split_out:
                    split_out.append(candidate.pop())
                    kept = candidate
                candidate = kept
                next_remaining = split_out + next_remaining
            batches.append(candidate)
            remaining = next_remaining
    return batches


def inspect_test_binary(crate: Crate, target: dict, executable: Path) -> tuple[str, list[str], Path, Path, set[str], frozenset[str], dict[tuple[str, ...], Path]]:
    """Run `--list --format terse` on one compiled test binary and read its dep-info, pending contracts, and #[path] map."""
    name = target_name(target)
    if name.startswith("test:") and target["name"] in crate.harnessless:
        raise Failure(f"{crate.name}: test target {target['name']} has `harness = false`; it cannot be listed, so no group can hold it")
    list_env = os.environ | {"LD_LIBRARY_PATH": test_binary_ld_path(executable, os.environ.get("LD_LIBRARY_PATH"))}
    listing = subprocess.run([str(executable), "--list", "--format", "terse"], cwd=ROOT / crate.directory, env=list_env, capture_output=True, text=True, check=True)
    tests = tests_of(listing.stdout)
    root_path = Path(target["src_path"])
    built_from = dep_info(executable.with_suffix(".d"), crate)
    root_rel = str(root_path.relative_to(ROOT))
    pending = pending_contracts(root_rel, built_from)
    mod_paths = {mod_path: ROOT / rel_file for mod_path, rel_file in target_module_paths(root_rel, built_from).items()}
    return name, tests, root_path, executable, built_from, pending, mod_paths


def assign_doc_tests(crates: dict[str, Crate], doc_builds: list[Build], stdout: str) -> dict[Build, list[str]]:
    """Assign batched `cargo test --doc -- --list --format terse` lines back to their owning builds."""
    result = {build: [] for build in doc_builds}
    by_name = {build.crate: build for build in doc_builds}
    # Match longest crate directory prefix first.
    by_dir = sorted(((crates[b.crate].directory + "/", b) for b in doc_builds), key=lambda kv: -len(kv[0]))
    current: Build | None = doc_builds[0] if len(doc_builds) == 1 else None
    for line in stdout.splitlines():
        stripped = line.strip()
        if stripped.startswith("Doc-tests "):
            crate_name = stripped.removeprefix("Doc-tests ").strip()
            current = by_name.get(crate_name)
            continue
        if not line.endswith(": test"):
            continue
        name = line[: -len(": test")]
        file_rel = name.split(" - ", 1)[0]
        owner = next((b for prefix, b in by_dir if file_rel.startswith(prefix)), current)
        if owner is None:
            raise Failure(f"cannot assign doc test `{name}` to any crate in {[b.crate for b in doc_builds]}")
        result[owner].append(name)
    return result


def list_batch(
    crates: dict[str, Crate],
    batch: list[Build],
    include_doc_builds: set[Build],
    inspect_builds: set[Build] | None = None,
) -> dict[Build, Listed]:
    """Build all test targets of `batch` in one Cargo invocation, then list binaries and doc tests."""
    command = batch_command(crates, batch) + ["--no-run", "--message-format=json-render-diagnostics"]
    built = subprocess.run(command, cwd=ROOT, stdout=subprocess.PIPE, text=True)
    if built.returncode != 0:
        raise Failure(f"building the tests of {batch} failed: {' '.join(command)}")
    by_manifest = {(ROOT / crates[b.crate].directory / "Cargo.toml").resolve(): b for b in batch}
    listings = {b: Listed({}, {}) for b in batch}
    has_lib = {b: False for b in batch}
    has_doc = {b: False for b in batch}
    to_inspect: list[tuple[Build, Crate, dict, Path]] = []
    for line in built.stdout.splitlines():
        if not line.startswith("{"):
            continue
        message = json.loads(line)
        if message.get("reason") != "compiler-artifact":
            continue
        manifest_path = message.get("manifest_path")
        if not manifest_path:
            continue
        build = by_manifest.get(Path(manifest_path).resolve())
        if build is None:
            continue
        crate = crates[build.crate]
        target = message["target"]
        if not Path(target["src_path"]).is_relative_to(ROOT / crate.directory):
            continue
        compiled_features = tuple(sorted(set(message.get("features", ())) - {"default"}))
        if compiled_features != build.features:
            raise Failure(
                f"batched build feature mismatch for {build.crate}: expected {build.features}, "
                f"Cargo compiled with {compiled_features}"
            )
        if target_name(target) == "lib":
            has_lib[build] = True
            if target.get("doctest", False):
                has_doc[build] = True
                listings[build].has_doc = True
        if not message["profile"]["test"] or not message.get("executable"):
            continue
        if inspect_builds is not None and build not in inspect_builds:
            continue
        to_inspect.append((build, crate, target, Path(message["executable"])))
    if to_inspect:
        workers = min(len(to_inspect), max(1, min(16, os.cpu_count() or 4)))
        with ThreadPoolExecutor(max_workers=workers) as pool:
            futures = [(b, pool.submit(inspect_test_binary, crate, target, exe)) for b, crate, target, exe in to_inspect]
            for build, future in futures:
                name, tests, root_path, exe, built_from, pending, mod_paths = future.result()
                listed = listings[build]
                listed.tests[name] = tests
                listed.roots[name] = root_path
                listed.executables[name] = exe
                listed.sources |= built_from
                listed.pending[name] = pending
                for mod_path, full_path in mod_paths.items():
                    listed.module_paths[(name, mod_path)] = full_path
    doc_builds = [b for b in batch if b in include_doc_builds and has_doc[b]]
    if doc_builds:
        # Keep the full batch package/feature set whenever every crate in `batch` has a `[lib]` target,
        # so Cargo reuses the exact feature-unified rlibs built above (e.g., crates with `doctest = false`
        # still keep their feature flags and avoid triggering a recompile).
        doc_scope = batch if all(has_lib[b] for b in batch) else doc_builds
        doc_cmd = batch_command(crates, doc_scope) + ["--doc", "--", "--list", "--format", "terse"]
        doc = subprocess.run(doc_cmd, cwd=ROOT, capture_output=True, text=True)
        if doc.returncode != 0:
            raise Failure(f"listing the doc tests of {doc_builds} failed:\n{doc.stderr[-2000:]}")
        doc_build_set = set(doc_builds)
        for build, names in assign_doc_tests(crates, doc_scope, doc.stdout).items():
            if build in doc_build_set:
                listings[build].tests["doc"] = names
    return listings


def list_build(crates: dict[str, Crate], build: Build, include_doc: bool = True) -> Listed:
    """Builds the test targets of `build` and asks each for its tests (libtest's `--list`), the doc tests too."""
    if build.profile == UNITTEST:
        return list_unittest(build.crate)
    return list_batch(crates, [build], {build} if include_doc else set())[build]


_DEFAULT_LIST_BUILD = list_build


def list_builds(
    crates: dict[str, Crate],
    builds: list[Build],
    include_doc_builds: set[Build] | None = None,
    inspect_builds: set[Build] | None = None,
    verify_standalone: bool = False,
) -> dict[Build, Listed]:
    """List every build in `builds`, batching compatible Cargo builds into shared invocations.
    When `verify_standalone` is True, every batched build whose transitive dependency feature graph
    differs from its standalone graph is also type-checked in isolation (`cargo check --all-targets`)
    so batching can never mask missing dependency feature declarations."""
    doc_set = set(builds) if include_doc_builds is None else include_doc_builds
    if list_build is not _DEFAULT_LIST_BUILD:
        selected = builds if inspect_builds is None else [b for b in builds if b in inspect_builds]
        if include_doc_builds is None:
            return {build: list_build(crates, build) for build in selected}
        return {build: list_build(crates, build, include_doc=build in doc_set) for build in selected}
    listings: dict[Build, Listed] = {}
    cargo_builds: list[Build] = []
    for build in builds:
        if build.profile == UNITTEST:
            if inspect_builds is None or build in inspect_builds:
                listings[build] = list_unittest(build.crate)
        else:
            cargo_builds.append(build)
    checked_standalone: set[tuple[str | None, str, str, tuple[str, ...]]] = set()
    for batch in batch_builds(crates, cargo_builds):
        if inspect_builds is not None and not any(b in inspect_builds for b in batch):
            continue
        listings.update(list_batch(crates, batch, doc_set, inspect_builds=inspect_builds))
        if verify_standalone and len(batch) > 1:
            for build in drifted_batch_builds(crates, batch):
                if inspect_builds is not None and build not in inspect_builds:
                    continue
                check_profile, cmd = standalone_check_command(crates, build)
                key = (crates[build.crate].manifest, build.crate, check_profile, build.features)
                if key in checked_standalone:
                    continue
                checked_standalone.add(key)
                checked = subprocess.run(cmd, cwd=ROOT, capture_output=True, text=True)
                if checked.returncode != 0:
                    raise Failure(f"standalone check of {build} failed: {' '.join(cmd)}\n{checked.stderr[-4000:]}")
    return listings


def dep_info(path: Path, crate: Crate) -> set[str]:
    """The files of `crate` a binary was built from, as rustc's dep-info (the `.d` beside it) names them; the proof that
    rests on them fails rather than pass on nothing when the `.d` cannot be read."""
    try:
        first = path.read_text().splitlines()[0]
    except (OSError, IndexError) as error:
        raise Failure(f"{path}: rustc's dep-info cannot be read ({error!r}), so which files the build holds is unknown") from error
    if ": " not in first:
        raise Failure(f"{path}: not rustc's dep-info (no `target: sources` line)")
    names = first.split(": ", 1)[1].replace("\\ ", "\0").split()
    found = {(ROOT / name.replace("\0", " ")).resolve() for name in names}
    return {str(p.relative_to(ROOT)) for p in found if p.is_relative_to(ROOT / crate.directory)}


def unittest_command(directory: str, pattern: str = "test_*.py") -> list[str]:
    return [sys.executable, "-B", "-m", "unittest", "discover", "-s", directory, "-t", directory, "-p", pattern]


def list_unittest(directory: str) -> Listed:
    """The ids of the unittest tests under `directory`, as `python3 -m unittest discover` finds them."""
    walk = (
        "import sys, unittest\n"
        "def walk(suite):\n"
        "    for test in suite:\n"
        "        yield from walk(test) if isinstance(test, unittest.TestSuite) else [test]\n"
        "for test in walk(unittest.defaultTestLoader.discover(sys.argv[1], 'test_*.py', sys.argv[1])):\n"
        "    print(test.id())\n"
    )
    found = subprocess.run([sys.executable, "-B", "-c", walk, directory], cwd=ROOT, capture_output=True, text=True)
    names = found.stdout.split()
    broken = [n for n in names if n.startswith("unittest.loader.")]
    if found.returncode != 0 or broken:
        raise Failure(f"discovering the Python tests under {directory} failed: {broken or found.stderr[-2000:]}")
    return Listed({UNITTEST: names}, {UNITTEST: ROOT / directory})


def tests_of(listing: str) -> list[str]:
    return [line[: -len(": test")] for line in listing.splitlines() if line.endswith(": test")]


# ---------------------------------------------------------------------------------------------------------------- source

TOKEN = re.compile(r"""
      \s+ | //[^\n]*
    | (?P<block>/\*)
    | (?P<raw>[bc]?r(?P<hashes>\#*)")
    | (?P<string>[bc]?"(?:\\.|[^"\\])*")
    | (?P<char>b?'(?:\\u\{[^}]*\}|\\.|[^'\\])')
    | (?P<lifetime>'[A-Za-z_]\w*)
    | (?P<token>[A-Za-z_]\w*|\d\w*|.)
""", re.VERBOSE | re.DOTALL)
IDENTIFIER = re.compile(r"[A-Za-z_]\w*")
COMMENT_MARK = re.compile(r"/\*|\*/")
BRACKETS = {"(": ")", "[": "]", "{": "}"}
# cfg keys that rustc's print of the host does not settle: debug assertions and overflow checks are the profile's, CPU features
# the flags'
FLAG_KEYS = ("debug_assertions", "overflow_checks", "target_feature")
FALSE_KEYS = ("doc", "doctest", "miri")  # never set in a test build
# How deep a macro's expansion may invoke test-writing macros again: one that invokes itself would never end.
MACRO_DEPTH = 8


def tokens_of(text: str) -> list[str]:
    """The tokens of a Rust source: comments dropped, string and character literals kept whole (so neither a `#[test]` in a
    string nor a quote in a character literal is read as code)."""
    found = []
    position = 0
    while position < len(text):
        match = TOKEN.match(text, position)
        if match.group("block"):
            position = comment_end(text, match.end())
        elif match.group("raw"):
            close = text.find('"' + match.group("hashes"), match.end())
            position = len(text) if close < 0 else close + 1 + len(match.group("hashes"))
            found.append(text[match.start():position])
        else:
            position = match.end()
            if match.lastgroup:
                found.append(match.group())
    return found


def comment_end(text: str, position: int) -> int:
    """Where a block comment opened before `position` ends: Rust's block comments nest."""
    depth = 1
    while depth:
        found = COMMENT_MARK.search(text, position)
        if found is None:
            return len(text)
        depth += 1 if found.group() == "/*" else -1
        position = found.end()
    return position


def closing(tokens: list[str], start: int) -> int:
    """The index of the bracket that closes the one at `start` (the end of the tokens when none does)."""
    depth = 0
    for index in range(start, len(tokens)):
        depth += {"[": 1, "(": 1, "{": 1, "]": -1, ")": -1, "}": -1}.get(tokens[index], 0)
        if depth == 0:
            return index
    return len(tokens)


@dataclass
class SourceItems:
    """What one file (or one macro expansion) holds for the test listing: its `#![cfg]`, its `#[test]` functions, its
    out-of-line modules, the macros it defines and the macros it invokes where items go; each with the inline modules around
    it and the cfgs written on it and on them (a cfg is the tokens inside `cfg(...)`)."""

    cfgs: list[tuple[str, ...]] = field(default_factory=list)
    tests: list[tuple[tuple[str, ...], str, tuple]] = field(default_factory=list)
    ignored: list[tuple[tuple[str, ...], str, str]] = field(default_factory=list)  # the tests with #[ignore]: inline modules, name, reason ("" without one)
    modules: list[tuple[tuple[str, ...], str, str | None, tuple]] = field(default_factory=list)  # inline, name, #[path], cfgs
    macros: dict[str, list[tuple[str, ...]]] = field(default_factory=dict)  # name -> the bodies of its `macro_rules!`
    invocations: list[tuple[tuple[str, ...], tuple, str, tuple[str, ...]]] = field(default_factory=list)  # inline, cfgs, name, input


def placed(scopes: list[tuple[str, list]], attributes: list[list[str]]) -> tuple[tuple[str, ...], tuple]:
    """The inline modules an item is in, and every cfg on them and on it."""
    own = (tuple(a[2:-1]) for a in attributes if a[:2] == ["cfg", "("])
    return tuple(name for name, _ in scopes), (*(c for _, cfgs in scopes for c in cfgs), *own)


def ignore_reason(attributes: list[list[str]]) -> str | None:
    """Why a test is ignored, as `#[ignore = "reason"]` writes it ("" for a bare `#[ignore]` or a reason that is no plain string,
    so that nothing but a plain string can name a pending contract); None for a test that is not ignored."""
    for attribute in attributes:
        if attribute[:1] == ["ignore"]:
            plain = len(attribute) == 3 and attribute[1] == "=" and attribute[2][:1] == '"'
            return attribute[2][1:-1] if plain else ""
    return None


def macro_at(tokens: list[str], index: int) -> tuple[str, int, int] | None:
    """A `NAME!(...)` or `macro_rules! NAME {...}` at `index`: the macro's name and where its brackets open and close."""
    token = tokens[index]
    name, start = (tokens[index + 2] if index + 2 < len(tokens) else "", index + 3) if token == "macro_rules" else (token, index + 2)
    if not IDENTIFIER.fullmatch(token) or not IDENTIFIER.fullmatch(name) or start >= len(tokens) or tokens[start] not in BRACKETS:
        return None
    return name, start, closing(tokens, start)


def items_of(tokens: list[str]) -> SourceItems:
    """The tests, modules and macros of a source, read from its tokens. Only items of modules count: a `#[test]` in a function
    body, an impl or a macro's definition is no test libtest lists (an invocation of the macro may write one)."""
    items = SourceItems()
    scopes: list[tuple[str, list] | None] = []  # each open brace: an inline module (its name and cfgs), or None
    attributes: list[list[str]] = []
    index = 0
    while index < len(tokens):
        token, ahead = tokens[index], tokens[index + 1 : index + 3]
        in_module = None not in scopes
        if token == "#" and (ahead[:1] == ["["] or ahead == ["!", "["]):
            inner = ahead[0] == "!"
            end = closing(tokens, index + 1 + inner)
            body = tokens[index + 2 + inner : end]
            if inner and body[:2] == ["cfg", "("] and in_module:
                (scopes[-1][1] if scopes else items.cfgs).append(tuple(body[2:-1]))
            elif not inner:
                attributes.append(body)
            index = end + 1
            continue
        macro = macro_at(tokens, index) if in_module and ahead[:1] == ["!"] else None
        if macro is not None:
            name, start, end = macro
            if token == "macro_rules":
                items.macros.setdefault(name, []).append(tuple(tokens[start + 1 : end]))
            else:
                items.invocations.append((*placed(scopes, attributes), name, tuple(tokens[start + 1 : end])))
            attributes = []
            index = end + 1
            continue
        if token in ("mod", "fn") and in_module and ahead and IDENTIFIER.fullmatch(ahead[0]):
            inline, cfgs = placed(scopes, attributes)
            if token == "fn" and ["test"] in attributes:
                items.tests.append((inline, ahead[0], cfgs))
                reason = ignore_reason(attributes)
                if reason is not None:
                    items.ignored.append((inline, ahead[0], reason))
            elif token == "mod" and ahead[1:] == [";"]:
                path = next((a[2][1:-1] for a in attributes if len(a) == 3 and a[:2] == ["path", "="]), None)
                items.modules.append((inline, ahead[0], path, cfgs))
            elif token == "mod" and ahead[1:] == ["{"]:
                scopes.append((ahead[0], [tuple(a[2:-1]) for a in attributes if a[:2] == ["cfg", "("]]))
                index += 1
            attributes = []
            index += 2
            continue
        if token == "{":
            scopes.append(None)
        elif token == "}" and scopes:
            scopes.pop()
        if token in ("{", "}", ";"):
            attributes = []
        index += 1
    return items


class Unexpandable(Exception):
    """A macro invocation the source listing cannot expand (no rule of the macro matches, as this reader matches them)."""


@dataclass
class Bracketed:
    """A bracketed token tree: its opening bracket and what it holds."""

    open: str
    items: list


def trees_of(tokens: tuple[str, ...]) -> list:
    """The token trees of balanced tokens: brackets become `Bracketed`s."""
    root: list = []
    stack = [root]
    for token in tokens:
        if token in BRACKETS:
            group = Bracketed(token, [])
            stack[-1].append(group)
            stack.append(group.items)
        elif token in (")", "]", "}") and len(stack) > 1:
            stack.pop()
        else:
            stack[-1].append(token)
    return root


def flatten(trees: list) -> list[str]:
    """The tokens of token trees, brackets restored."""
    found: list[str] = []
    stack = [iter(trees)]
    closes: list[str] = []
    while stack:
        tree = next(stack[-1], None)
        if tree is None:
            stack.pop()
            if closes:
                found.append(closes.pop())
        elif isinstance(tree, Bracketed):
            found.append(tree.open)
            closes.append(BRACKETS[tree.open])
            stack.append(iter(tree.items))
        else:
            found.append(tree)
    return found


def pattern_of(trees: list, matcher: bool) -> list[tuple]:
    """A macro rule's matcher (`$name:kind` fragments) or transcriber (`$name` variables) as elements: ("lit", token),
    ("group", bracket, elements), ("frag", name, kind), ("var", name), ("rep", elements, separator, operator). Its depth is
    the rule's own bracket depth."""
    elements: list[tuple] = []
    index = 0
    while index < len(trees):
        tree, after = trees[index], trees[index + 1 : index + 4]
        if tree == "$" and after and isinstance(after[0], Bracketed) and after[0].open == "(":
            separator = after[1] if len(after) > 1 and isinstance(after[1], str) and after[1] not in ("*", "+", "?") else None
            operator = after[1 + (separator is not None)] if len(after) > 1 + (separator is not None) else None
            if operator not in ("*", "+", "?"):
                raise Unexpandable("a repetition without *, + or ?")
            elements.append(("rep", pattern_of(after[0].items, matcher), separator, operator))
            index += 3 + (separator is not None)
        elif tree == "$" and after and isinstance(after[0], str) and IDENTIFIER.fullmatch(after[0]) and after[0] != "crate":
            if matcher and after[1:2] == [":"] and len(after) > 2 and isinstance(after[2], str):
                elements.append(("frag", after[0], after[2]))
                index += 4
            else:
                elements.append(("var", after[0]))
                index += 2
        elif isinstance(tree, Bracketed):
            elements.append(("group", tree.open, pattern_of(tree.items, matcher)))
            index += 1
        else:
            elements.append(("lit", tree))
            index += 1
    return elements


def rules_of(body: tuple[str, ...]) -> list[tuple[list[tuple], list[tuple]]]:
    """The rules of a `macro_rules!` body: (matcher, transcriber) pairs."""
    trees = trees_of(body)
    rules = []
    index = 0
    while index < len(trees):
        shape = trees[index : index + 4]
        if len(shape) < 4 or not isinstance(shape[0], Bracketed) or shape[1:3] != ["=", ">"] or not isinstance(shape[3], Bracketed):
            raise Unexpandable("a rule that is not (matcher) => {transcriber}")
        rules.append((pattern_of(trees[index].items, True), pattern_of(trees[index + 3].items, False)))
        index += 4 + (trees[index + 4 : index + 5] == [";"])
    return rules


def firsts(elements: list[tuple], start: int, follow: frozenset) -> frozenset:
    """The tokens that can begin what comes from `elements[start]` on (`follow` when that may be nothing); "" for anything."""
    found: set[str] = set()
    for element in elements[start:]:
        if element[0] in ("lit", "group"):
            return frozenset(found | {element[1]})
        if element[0] == "frag" and element[2] == "vis":  # it may be nothing
            found.add("pub")
        elif element[0] in ("frag", "var"):
            return frozenset(found | {""})
        else:
            found |= firsts(element[1], 0, frozenset())
            if element[3] == "+":
                return frozenset(found)
    return frozenset(found | follow)


def take_fragment(kind: str, trees: list, position: int, stop: frozenset) -> int | None:
    """Where the fragment `kind` at `position` ends; None when it cannot start there. Expressions, types and the like run
    to the next token that may follow them (outside `<...>` for types and paths), as Rust's follow sets allow."""
    tree = trees[position] if position < len(trees) else None
    if kind == "vis":
        if tree != "pub":
            return position
        after = trees[position + 1] if position + 1 < len(trees) else None
        scoped = isinstance(after, Bracketed) and after.open == "(" and after.items[:1] in (["crate"], ["self"], ["super"], ["in"])
        return position + 1 + scoped
    if tree is None:
        return None
    if kind == "tt":
        return position + 1
    if kind == "ident":
        return position + 1 if isinstance(tree, str) and IDENTIFIER.fullmatch(tree) and tree != "_" else None
    if kind == "lifetime":
        return position + 1 if isinstance(tree, str) and tree.startswith("'") else None
    if kind == "literal":
        signed = tree == "-" and position + 1 < len(trees)
        value = trees[position + signed] if signed else tree
        literal = isinstance(value, str) and (value[0] in "\"'0123456789" or value in ("true", "false") or value[:2] in ('b"', "b'", 'r"', "r#", 'c"'))
        return position + 1 + signed if literal else None
    if kind == "block":
        return position + 1 if isinstance(tree, Bracketed) and tree.open == "{" else None
    angles = 0
    end = position
    while end < len(trees):
        tree = trees[end]
        if isinstance(tree, str) and angles == 0 and tree in stop and end > position:
            break
        if kind in ("ty", "path") or (kind == "expr" and end and trees[end - 1] == ":"):
            angles += tree == "<"
        if tree == ">" and angles and trees[end - 1] != "-":
            angles -= 1
        end += 1
        if "" in stop:
            break
    return end if end > position else None


def match_rule(elements: list[tuple], trees: list, position: int, follow: frozenset) -> tuple[dict, int] | None:
    """Matches `elements` against `trees` from `position`: the bindings (a fragment's trees, or a list per repetition) and
    where the match ends; None when it does not match. Greedy, as a macro without ambiguity is matched."""
    bindings: dict = {}
    for index, element in enumerate(elements):
        kind = element[0]
        if kind == "lit":
            if position >= len(trees) or trees[position] != element[1]:
                return None
            position += 1
        elif kind == "group":
            tree = trees[position] if position < len(trees) else None
            if not isinstance(tree, Bracketed) or tree.open != element[1]:
                return None
            inner = match_rule(element[2], tree.items, 0, frozenset())
            if inner is None or inner[1] != len(tree.items):
                return None
            bindings |= inner[0]
            position += 1
        elif kind == "frag":
            end = take_fragment(element[2], trees, position, firsts(elements, index + 1, follow))
            if end is None:
                return None
            bindings[element[1]] = trees[position:end]
            position = end
        else:
            found = match_repetition(element, trees, position, firsts(elements, index + 1, follow))
            if found is None:
                return None
            bindings |= found[0]
            position = found[1]
    return bindings, position


def match_repetition(element: tuple, trees: list, position: int, follow: frozenset) -> tuple[dict, int] | None:
    """`$( ... ) sep op` from `position`: each variable inside bound to the list of its bindings, one per round."""
    _, body, separator, operator = element
    inner_follow = follow | ({separator} if separator else firsts(body, 0, frozenset()))
    rounds: list[dict] = []
    while position < len(trees) and not (operator == "?" and rounds):
        start = position
        if rounds and separator is not None:
            if trees[position] != separator:
                break
            position += 1
        found = match_rule(body, trees, position, inner_follow)
        if found is None or found[1] == position:
            position = start
            break
        rounds.append(found[0])
        position = found[1]
    if operator == "+" and not rounds:
        return None
    return {name: Rounds(r[name] for r in rounds if name in r) for name in variables(body)}, position


class Rounds(list):
    """The bindings of a variable inside a repetition, one per round (a fragment's binding is a plain list of trees)."""


def variables(elements: list[tuple]) -> set[str]:
    found = set()
    for element in elements:
        if element[0] in ("frag", "var"):
            found.add(element[1])
        elif element[0] == "group":
            found |= variables(element[2])
        elif element[0] == "rep":
            found |= variables(element[1])
    return found


def transcribe(elements: list[tuple], bindings: dict) -> list:
    """The token trees a transcriber writes with `bindings`."""
    out: list = []
    for element in elements:
        if element[0] == "lit":
            out.append(element[1])
        elif element[0] == "group":
            out.append(Bracketed(element[1], transcribe(element[2], bindings)))
        elif element[0] == "var":
            bound = bindings.get(element[1])
            if bound is None or isinstance(bound, Rounds):
                raise Unexpandable(f"${element[1]} is not bound outside a repetition")
            out += bound
        else:
            _, body, separator, _ = element
            repeated = [n for n in variables(body) if isinstance(bindings.get(n), Rounds)]
            counts = {len(bindings[n]) for n in repeated}
            if len(counts) != 1:
                raise Unexpandable("a repetition whose variables repeat a different number of times, or not at all")
            for round_ in range(counts.pop()):
                if round_ and separator:
                    out.append(separator)
                out += transcribe(body, bindings | {n: bindings[n][round_] for n in repeated})
    return out


def expand(bodies: list[tuple[str, ...]], tokens: tuple[str, ...]) -> list[str]:
    """The tokens a `macro_rules!` macro writes for its input: its first rule that matches."""
    if len(set(bodies)) != 1:
        raise Unexpandable("the macro is defined more than once")
    trees = trees_of(tokens)
    for matcher, transcriber in rules_of(bodies[0]):
        found = match_rule(matcher, trees, 0, frozenset())
        if found is not None and found[1] == len(trees):
            return flatten(transcribe(transcriber, found[0]))
    raise Unexpandable("no rule matches")


def writes_tests(bodies: list[tuple[str, ...]]) -> bool:
    """Whether a macro's definition holds a `#[test]` (only such a macro is expanded)."""
    return any(body[i : i + 4] == ("#", "[", "test", "]") for body in bodies for i in range(len(body)))


def cfg_value(tokens: tuple[str, ...], start: int, fact) -> tuple[bool | None, int]:
    """The value of the cfg predicate at `start` and the index after it; None: it cannot be told. `all`, `any` and `not` are
    three-valued, so `all(unix, something_unknown)` is still known false off unix."""
    name, after = tokens[start], tokens[start + 1 : start + 2]
    if after == ("=",):
        return fact(name, tokens[start + 2].strip('"')), start + 3
    if after != ("(",):
        return fact(name, None), start + 1
    values, index = [], start + 2
    while tokens[index] != ")":
        value, index = cfg_value(tokens, index, fact)
        values.append(value)
        if tokens[index] == ",":
            index += 1
    if name == "not" and len(values) == 1:
        return (None if values[0] is None else not values[0]), index + 1
    if name == "all":
        return (False if False in values else None if None in values else True), index + 1
    if name == "any":
        return (True if True in values else None if None in values else False), index + 1
    return None, index + 1


def cfg_holds(cfgs: tuple, fact) -> bool | None:
    """Whether every cfg holds; None when one cannot be told and none is false."""
    values = []
    for cfg in cfgs:
        try:
            value, end = cfg_value(cfg, 0, fact)
        except IndexError:  # a cfg this reader does not understand
            value, end = None, len(cfg)
        values.append(value if end == len(cfg) else None)
    return False if False in values else None if None in values else True


@functools.cache
def host_cfg() -> set[tuple[str, str | None]]:
    """The cfgs of a native build for this machine, as rustc prints them (nothing is compiled), less the ones flags change."""
    done = subprocess.run([os.environ.get("RUSTC", "rustc"), "--print", "cfg"], cwd=ROOT, capture_output=True, text=True)
    if done.returncode != 0:
        raise Failure(f"rustc --print cfg failed, so which cfgs a native build has is unknown: {done.stderr[-500:]}")
    found = set()
    for line in done.stdout.splitlines():
        key, _, value = line.partition("=")
        if key not in FLAG_KEYS:
            found.add((key, value.strip('"') if value else None))
    return found


def profile_debug_assertions(profiles: dict, profile: str) -> bool | None:
    """Whether a profile has debug assertions in this repository's crates (its `inherits` chain followed)."""
    for _ in range(len(profiles) + 1):
        entry = profiles.get(profile, {})
        if "debug-assertions" in entry:
            return bool(entry["debug-assertions"])
        if "inherits" not in entry:
            return {"dev": True, "test": True, "release": False, "bench": False}.get(profile)
        profile = entry["inherits"]
    return None


def module_file(file: str, as_mod_rs: bool, inline: tuple[str, ...], name: str, path: str | None, available: set[str]) -> tuple[str, bool] | None:
    """The file of `mod name;` declared in `file` (inside the inline modules `inline`), and whether its own modules sit beside
    it (a mod.rs or a `#[path]` file); None when no such file exists."""
    directory = posixpath.dirname(file)
    base = posixpath.join(directory if as_mod_rs else posixpath.join(directory, Path(file).stem), *inline)
    if path:
        candidates = [(posixpath.normpath(posixpath.join(base if inline else directory, path)), True)]
    else:
        candidates = [(posixpath.join(base, name + ".rs"), False), (posixpath.join(base, name, "mod.rs"), True)]
    return next(((c, mod_rs) for c, mod_rs in candidates if c in available), None)


@dataclass
class SourceTarget:
    """What a test target's source declares: its tests (libtest name, every cfg above it), the files of its module tree
    (each with the cfgs that compile it in), and the invocations of test-writing macros that could not be expanded."""

    tests: list[tuple[str, tuple]]
    files: list[tuple[str, tuple]]
    unexpanded: list[str]
    ignored: list[tuple[str, str]] = field(default_factory=list)  # the tests with #[ignore] (libtest name, reason)
    module_paths: dict[tuple[str, ...], str] = field(default_factory=dict)  # module segments -> relative file path (follows #[path])


def source_target(root: str, read, available: set[str], parsed: dict[str, SourceItems]) -> SourceTarget:
    """Walks the modules of the crate at `root` from its root file, then expands the test-writing macros its files define
    where its files invoke them."""
    reached = {root}
    files: list[tuple[str, tuple, tuple[str, ...]]] = []  # file, its cfgs, its module path
    todo = [(root, True, (), ())]
    while todo:
        file, as_mod_rs, path, cfgs = todo.pop()
        if file not in parsed:
            parsed[file] = items_of(tokens_of(read(file)))
        items = parsed[file]
        cfgs = (*cfgs, *items.cfgs)
        files.append((file, cfgs, path))
        for inline, name, attribute, own in items.modules:
            child = module_file(file, as_mod_rs, inline, name, attribute, available)
            if child is not None and child[0] not in reached:  # a file is one module, as rustc's dep-info names it once
                reached.add(child[0])
                todo.append((*child, (*path, *inline, name), (*cfgs, *own)))
    macros: dict[str, list[tuple[str, ...]]] = {}
    for file, _, _ in files:
        for name, bodies in parsed[file].macros.items():
            macros.setdefault(name, []).extend(bodies)
    found = SourceTarget(
        [],
        [(file, cfgs) for file, cfgs, _ in files],
        [],
        module_paths={path: file for file, _, path in files if path},
    )
    for file, cfgs, path in files:
        work = [(parsed[file], path, cfgs, 0)]  # what a file or an expansion holds, its module path, its cfgs, its depth
        while work:
            items, module, above, depth = work.pop()
            found.tests += [("::".join((*module, *inline, name)), (*above, *own)) for inline, name, own in items.tests]
            found.ignored += [("::".join((*module, *inline, name)), reason) for inline, name, reason in items.ignored]
            for inline, own, name, tokens in items.invocations:
                if name not in macros or not writes_tests(macros[name]):
                    continue
                try:
                    if depth >= MACRO_DEPTH:
                        raise Unexpandable(f"expansions nest deeper than {MACRO_DEPTH}")
                    expanded = items_of(expand(macros[name], tokens))
                except (Unexpandable, RecursionError) as error:
                    found.unexpanded.append(f"{file}: {name}!: {error}")
                    continue
                work.append((expanded, (*module, *inline), (*above, *own), depth + 1))
    return found


def list_source(crates: dict[str, Crate], builds: list[Build], read, available: set[str],
                parsed: dict[str, SourceItems] | None = None) -> tuple[dict[Build, Listed], set, list[str]]:
    """What `list_build` lists, read from the source: per build, the tests of every test target it compiles (required
    features met) that their cfgs compile in, and the files their module trees compile. Also the tests behind a cfg that
    cannot be told without building (crate, target, name), and the test-writing macro invocations that could not be expanded.
    `parsed` holds the files that need not be read again, and gets those that were read."""
    host = host_cfg()
    host_keys = {key for key, _ in host}
    parsed = {} if parsed is None else parsed
    sources: dict[tuple[str, str], SourceTarget] = {}
    listings: dict[Build, Listed] = {}
    unknown: set[tuple[str, str, str]] = set()
    for build in builds:
        if build.profile == UNITTEST:
            listings[build] = list_unittest(build.crate)
            continue
        crate = crates[build.crate]
        enabled = set(build.features)
        if crate.has_default:
            enabled.add("default")
        debug = profile_debug_assertions(crate.profiles, build.profile)

        def fact(key: str, value: str | None, enabled: set[str] = enabled, debug: bool | None = debug) -> bool | None:
            if key in ("test", "feature", "debug_assertions"):
                return {"test": value is None, "feature": value in enabled, "debug_assertions": debug}[key]
            if key in host_keys or key in ("unix", "windows"):
                return (key, value) in host
            return False if key in FALSE_KEYS else None

        listed = Listed({}, {}, unread_doc=any(target_name(t) == "lib" and t.get("doctest") for t in crate.targets))
        for target in crate.targets:
            root = Path(target["src_path"])
            if not target.get("test", True) or not set(target.get("required-features") or []) <= enabled or not root.is_relative_to(ROOT):
                continue
            name = target_name(target)
            if name.startswith("test:") and target["name"] in crate.harnessless:
                raise Failure(f"{build.crate}: test target {target['name']} has `harness = false`; it cannot be listed, so no group can hold it")
            source = sources.get((crate.name, name))
            if source is None:
                source = sources[(crate.name, name)] = source_target(str(root.relative_to(ROOT)), read, available, parsed)
            tests = listed.tests[name] = []
            for test, cfgs in source.tests:
                holds = cfg_holds(cfgs, fact)
                if holds is None:
                    unknown.add((crate.name, name, test))
                elif holds and test not in tests:
                    tests.append(test)
            listed.roots[name] = root
            listed.sources |= {file for file, cfgs in source.files if cfg_holds(cfgs, fact) is not False}
            for mod_path, rel_file in source.module_paths.items():
                listed.module_paths[(name, mod_path)] = ROOT / rel_file
        listings[build] = listed
    return listings, unknown, sorted({u for s in sources.values() for u in s.unexpanded})


def read_source(path: str) -> str:
    """A file of the tree as the source listing reads it (a file git knows but the tree lacks holds nothing)."""
    file = ROOT / path
    return file.read_text(errors="replace") if file.is_file() else ""


PATH_ATTR = re.compile(r"#\s*\[\s*path\s*=")


def target_module_paths(root: str, files: set[str], read=read_source) -> dict[tuple[str, ...], str]:
    """Module path -> relative file path for a target whenever any of its files declares `#[path = ...]`."""
    if not any(PATH_ATTR.search(read(file)) for file in files):
        return {}
    return source_target(root, read, files, {}).module_paths


def pending_contracts(root: str, files: set[str], read=read_source) -> frozenset[str]:
    """The tests of the target whose root file is `root` that its source ignores as pending parity contracts (libtest names).
    `files` are the files the target was built from (rustc's dep-info): none is parsed unless one of them names the pending reason."""
    if not any(PENDING_REASON in read(file) for file in files):
        return frozenset()
    found = source_target(root, read, files, {})
    return frozenset(name for name, reason in found.ignored if reason.startswith(PENDING_REASON))


def check_source(crates: dict[str, Crate], groups: list[Group], router: Router) -> tuple[list[str], int, int, list[str]]:
    """`check --no-build`: the checks of `check` on the tests the source declares, in every build the groups use. Reading
    costs no build, so every crate is read whatever changed. Its problems, the tests it read, how many tests sit behind a cfg
    it cannot tell, and the macro invocations it could not expand."""
    every_file = files()
    problems = check_routing(crates, groups, router, every_file)
    builds = sorted(builds_to_list(crates, groups, router, set(crates), None), key=str)
    listings, unknown, unexpanded = list_source(crates, builds, read_source, set(every_file))
    problems += assess(groups, router, listings) + check_feature_files(crates, groups, router, listings)
    read = {(build.crate, target, name) for build, listed in listings.items() for target, names in listed.tests.items() for name in names}
    return problems, len(read), len(unknown), unexpanded


def selects(selector: Selector, target: str, name: str) -> bool:
    """libtest's own rule: a test runs when its name contains any of the filters."""
    if selector.target is not None and selector.target != target:
        return False
    return not selector.filters or any(f in name for f in selector.filters)


def test_file(listed: Listed, target: str, name: str) -> Path:
    """The file a test is written in: its module path walked down from the target's root, following `#[path]` when known."""
    if target == "doc":
        return ROOT / name.split(" - ", 1)[0]
    if target == UNITTEST:
        return listed.roots[target] / (name.split(".", 1)[0] + ".py")
    segments = tuple(name.split("::")[:-1])
    for length in range(len(segments), 0, -1):
        resolved = listed.module_paths.get((target, segments[:length]))
        if resolved is not None:
            return resolved
    file = listed.roots[target]
    directory = file.parent
    for segment in segments:
        found = next((c for c in (directory / f"{segment}.rs", directory / segment / "mod.rs") if c.is_file()), None)
        if found is not None:
            file, directory = found, directory / segment
        elif (directory / segment).is_dir():
            directory = directory / segment
        else:
            break
    return file


def check(crates: dict[str, Crate], groups: list[Group], router: Router, paths: list[str] | None, direct: bool = False) -> list[str]:
    """The checks of the module header; `paths` None: everything, else the change's paths. With `direct` the tests of the
    changed crates alone are listed, else those of every crate that builds on them as well."""
    problems = check_routing(crates, groups, router, files())
    if paths is None or forces_everything(router, paths) is not None:
        scope, paths = set(crates), None  # stamped as a check of everything, so it is one
    else:
        # A file that runs no group (a document, a fuzz target) holds no test: check_markers.
        changed_crates = {crate.name for path in paths if router.route(path)[0] and (crate := router.crate_of(path)) is not None}
        scope = changed_crates if direct else {above for crate in changed_crates for above in router.above(crate)}
    return problems + check_tests(crates, groups, router, scope, paths, direct)


def check_routing(crates: dict[str, Crate], groups: list[Group], router: Router, every_file: list[str]) -> list[str]:
    """The checks that need no test listing: names, patterns, every file routed, harnesses, test markers, negated features."""
    problems = check_names(groups, router)
    problems += check_patterns(groups, router, every_file)
    problems += [f"{path}: no group and no route names it (tools/test_groups.toml)" for path in every_file if router.route(path) is None]
    problems += check_harnesses(crates, groups, every_file)
    problems += check_markers(router, every_file)
    return problems + check_negated_features(crates, groups, every_file)


# What a test is written with, in Rust and in Python: a file holding one must run some group.
TEST_MARKERS = {".rs": ("#[test]", "#[cfg(test)]"), ".py": ("def test_", "unittest.TestCase")}


def check_markers(router: Router, every_file: list[str]) -> list[str]:
    """A file a route sends to no group (fuzz/) may hold no test: no group would run it."""
    problems = []
    for path in every_file:
        markers = TEST_MARKERS.get(Path(path).suffix)
        routed = router.route(path)
        if not markers or routed is None or routed[0] or not (ROOT / path).is_file():
            continue
        found = [m for m in markers if m in (ROOT / path).read_text(errors="replace")]
        if found:
            problems.append(f"{path}: holds tests ({', '.join(found)}) but a change to it runs no group, so none runs them")
    return problems


NEGATED_FEATURE = re.compile(r'#\[cfg\(.*not\(\s*feature\s*=\s*"([^"]+)"\s*\)')


def check_negated_features(crates: dict[str, Crate], groups: list[Group], every_file: list[str]) -> list[str]:
    """A test gated on a feature being off, where every build the groups use turns it on, is built by none of them: such a
    gate (on the test itself, or on a test module) is refused."""
    problems = []
    for crate in crates.values():
        builds = [s.build for g in groups for s in g.selectors if s.build.crate == crate.name]
        always = set.intersection(*(set(b.features) for b in builds)) if builds else set()
        for path in (f for f in every_file if f.startswith(crate.directory + "/") and f.endswith(".rs")):
            lines = (ROOT / path).read_text(errors="replace").splitlines() if (ROOT / path).is_file() else []
            for number, line in enumerate(lines):
                found = NEGATED_FEATURE.search(line)
                if not found or found.group(1) not in always:
                    continue
                gated = "test" in line.split("not(", 1)[0] or any("#[test]" in after for after in lines[number + 1 : number + 4])
                if gated:
                    problems.append(f"{path}:{number + 1}: a test gated on feature {found.group(1)} being off, which every "
                                    f"build of {crate.name} the groups use turns on: none runs it")
    return problems


def check_harnesses(crates: dict[str, Crate], groups: list[Group], every_file: list[str]) -> list[str]:
    """libtest lists what the groups hold; a target with a harness of its own cannot be listed. A bench (always its own
    harness) must be run by a group's command, any other such target is refused."""
    problems = []
    for path in (f for f in every_file if f.endswith("Cargo.toml") and (ROOT / f).is_file()):
        manifest = tomllib.loads((ROOT / path).read_text())
        for kind in ("lib", "bin", "test", "example"):
            entries = manifest.get(kind, [])
            for target in [entries] if isinstance(entries, dict) else entries:
                if target.get("harness") is False and target.get("test", kind == "test") is not False:
                    problems.append(f"{path}: {kind} {target.get('name', '')} has a harness of its own, which no group can list")
    benched = set()
    for group in groups:
        for command in group.commands:
            if "--bench" in command and "-p" in command:
                benched.add((command[command.index("-p") + 1], command[command.index("--bench") + 1]))
    for crate in (c for c in crates.values() if c.manifest is None):
        for bench in sorted(crate.benches - {b for c, b in benched if c == crate.name}):
            problems.append(f"{crate.name}: bench {bench} is run by no group's command (tools/test_groups.toml)")
    return problems


def check_names(groups: list[Group], router: Router) -> list[str]:
    problems = []
    if len(groups) > MAX_GROUPS:
        problems.append(f"{len(groups)} groups, more than {MAX_GROUPS}")
    names = [group.name for group in groups]
    problems += [f"group {name} is defined twice" for name in sorted({n for n in names if names.count(n) > 1})]
    problems += [f"group {group.name} selects no tests" for group in groups if not group.selectors]
    for _, targets in router.routes:
        problems += [f"a route names {token}, which is no group" for token in targets if not router.expand(token)]
    return problems


def check_patterns(groups: list[Group], router: Router, every_file: list[str]) -> list[str]:
    owners = [(group.paths + [p.removeprefix("!") for p in group.also_paths], f"group {group.name}") for group in groups]
    owners += [(paths, "a route") for paths, _ in router.route_paths]
    problems = []
    for paths, owner in owners:
        for pattern in paths:
            regex = glob_regex(pattern)
            if not any(regex.match(path) for path in every_file):
                problems.append(f"{owner}: the pattern {pattern} names no file")
    return problems


def plain_build(crate: Crate, resolve=cargo_features) -> Build:
    """The build a crate's groups use unless they ask for more: its profile, its group features and its defaults."""
    return Build(crate.name, crate.profile, build_features(crate, resolve=resolve))


def check_tests(crates: dict[str, Crate], groups: list[Group], router: Router, scope: set[str], paths: list[str] | None, direct: bool = False) -> list[str]:
    """Every test of the crates in `scope`, in every build a group uses and with all features, is in exactly one group, and a
    change to the file it is written in runs that group.

    A change (`paths`) lists a crate's other builds (more features, another profile) only when they can hold new tests: a
    group that uses one runs, a changed file names one of its extra features, or a changed Rust file is not in the plain
    build (builds_to_list, beyond_plain). That is enough because of what check_feature_files proves on every listed build:
    every file only such a build compiles routes to a group that uses it, and a test only that build holds is either in
    such a file or gated in its own file, which then names the feature."""
    candidates = builds_to_list(crates, groups, router, scope, None)
    ordered = sorted(builds_to_list(crates, groups, router, scope, paths, direct), key=str)
    listings = list_builds(crates, ordered, verify_standalone=True)
    if paths is not None:
        outside = beyond_plain(crates, listings, paths)
        extra = [b for b in sorted(candidates - set(listings), key=str) if b.crate in outside]
        if extra:
            listings |= list_builds(crates, extra, verify_standalone=True)
    problems = assess(groups, router, listings) + check_feature_files(crates, groups, router, listings)
    builds = [build for build in listings if build.profile != UNITTEST]
    sources, unknown, unexpanded = list_source(crates, builds, read_source, set(files()))
    problems.extend(f"cannot verify discovery for unexpanded macro {name}" for name in unexpanded)
    for build in builds:
        problems.extend(compare_discovery(build, sources[build], listings[build], unknown))
    return problems


def compare_discovery(build: Build, source: Listed, compiled: Listed, unknown: set) -> list[str]:
    """Check the fast source listing against libtest. Rustdoc alone owns doc tests."""
    problems = []
    for target in sorted((source.tests.keys() | compiled.tests.keys()) - {"doc"}):
        predicted = set(source.tests.get(target, ()))
        actual = set(compiled.tests.get(target, ()))
        for name in sorted(predicted ^ actual):
            if (build.crate, target, name) in unknown:
                continue
            side = "source only" if name in predicted else "compiled only"
            problems.append(f"{build} {target} {name}: {side} in test discovery")
    return problems


def beyond_plain(crates: dict[str, Crate], listings: dict[Build, Listed], paths: list[str]) -> set[str]:
    """The crates with a changed Rust file their plain build does not compile: only another build can say what it holds."""
    found = set()
    for build, listed in listings.items():
        crate = crates.get(build.crate)
        if crate is None or build != plain_build(crate):
            continue
        inside = (p for p in paths if p.startswith(crate.directory + "/") and p.endswith(".rs") and (ROOT / p).is_file())
        if any(path not in listed.sources for path in inside):
            found.add(crate.name)
    return found


def builds_to_list(crates: dict[str, Crate], groups: list[Group], router: Router, scope: set[str], paths: list[str] | None, direct: bool = False) -> set[Build]:
    builds = {s.build for g in groups for s in g.selectors if s.build.crate in scope or s.build.profile == UNITTEST}
    # Probe-only all_features builds (not executed by any group) only run `--list` and read
    # `.d` dep-info: building them in `dev` (same debug_assertions=true cfg as `test-release`)
    # avoids optimizing unexecuted code while proving the exact same test inventory.
    covered_features = {(b.crate, b.features) for b in builds}
    for c in scope:
        if (c, crates[c].all_features) not in covered_features:
            is_extra_probe = crates[c].all_features != plain_build(crates[c]).features
            probe_profile = "dev" if (is_extra_probe and crates[c].profile == PROFILE) else crates[c].profile
            builds.add(Build(c, probe_profile, crates[c].all_features))
    if paths is None:
        return builds
    chosen = plan(router, paths, direct)[0]
    used = {s.build for g in groups if g.name in chosen for s in g.selectors}
    return {b for b in builds if b.profile == UNITTEST or b == plain_build(crates[b.crate]) or b in used
            or names_a_feature(crates[b.crate], b, paths)}


def names_a_feature(crate: Crate, build: Build, paths: list[str]) -> bool:
    """Whether a changed file of the crate names a feature `build` has beyond the crate's plain build."""
    extra = set(build.features) - set(plain_build(crate).features)
    for path in paths:
        if not extra or not path.startswith(crate.directory + "/") or not (ROOT / path).is_file():
            continue
        text = (ROOT / path).read_text(errors="replace")
        if any(f'"{feature}"' in text for feature in extra):
            return True
    return False


def check_feature_files(crates: dict[str, Crate], groups: list[Group], router: Router, listings: dict[Build, Listed]) -> list[str]:
    """What lets a change skip a crate's other builds: every file only such a build compiles routes to a group using it."""
    problems = []
    for build, listed in listings.items():
        if build.profile == UNITTEST or build.crate not in crates:
            continue
        plain = plain_build(crates[build.crate])
        if plain not in listings:
            raise Failure(f"{build.crate}: its plain build ({','.join(plain.features)}, {plain.profile}) was not listed, so "
                          f"what only {','.join(build.features)} ({build.profile}) compiles is unknown")
        only = listed.sources - listings[plain].sources
        users = {g.name for g in groups if any(s.build == build for s in g.selectors)}
        covered = set()
        for other, other_listed in listings.items():
            if (other != build and other.crate == build.crate
                    and profile_debug_assertions(crates[build.crate].profiles, other.profile) == profile_debug_assertions(crates[build.crate].profiles, build.profile)
                    and set(other.features) < set(build.features)):
                other_users = {g.name for g in groups if any(s.build == other for s in g.selectors)}
                if other_users:
                    for path in other_listed.sources:
                        routed = router.route(path)
                        if routed is not None and not other_users.isdisjoint(routed[0]):
                            covered.add(path)
        for path in sorted(only - covered):
            routed = router.route(path)
            if routed is None or users.isdisjoint(routed[0]):
                problems.append(f"{path}: only the {build.crate} build with {','.join(build.features)} ({build.profile}) compiles it, "
                                f"but a change to it runs no group of that build ({', '.join(sorted(users)) or 'none uses it'})")
    return problems


def assess(groups: list[Group], router: Router, listings: dict[Build, Listed]) -> list[str]:
    """check_tests on the tests each build holds: each in exactly one group, its file routed to that group, every filter used."""
    owners: dict[tuple[str, str, str], set[str]] = {}
    files_of: dict[tuple[str, str, str], Path] = {}
    problems = []
    for build, listed in listings.items():
        for target, names in listed.tests.items():
            for name in names:
                key = (build.crate, target, name)
                owners.setdefault(key, set())
                files_of[key] = test_file(listed, target, name)
        for group in groups:
            for selector in (s for s in group.selectors if s.build == build):
                hits = [(t, n) for t, names in listed.tests.items() for n in names if selects(selector, t, n)]
                if not hits and listed.unread_doc and selector.target in (None, "doc"):
                    continue  # it may select doc tests, which only rustdoc lists
                problems += unused_filters(group, selector, hits)
                for target, name in hits:
                    owners[(build.crate, target, name)].add(group.name)
    for key, names in sorted(owners.items()):
        crate, target, name = key
        if len(names) > 1:
            problems.append(f"{crate} {target} {name}: in {len(names)} groups {sorted(names)}, must be in exactly one")
            continue
        path = str(files_of[key].relative_to(ROOT))
        if not names:
            problems.append(f"{crate} {target} {name}: in no group ({placement(router, owners, key, path)})")
            continue
        routed = router.route(path)
        if routed is None or names.isdisjoint(routed[0]):
            problems.append(f"{path}: holds {name} of group {next(iter(names))}, but a change to it does not run that group")
    return problems


def placement(router: Router, owners: dict[tuple[str, str, str], set[str]], key: tuple[str, str, str], path: str) -> str:
    """Where a test in no group goes: the group whose `paths` name its file, and the filter that takes it (its module, when
    no test of another group's would come along; else its full name). Said with the error, so the fix is one edit."""
    crate, target, name = key
    groups = sorted(router.owners(path))
    if len(groups) != 1:
        where = f"the groups {', '.join(groups)} all name" if groups else "no group's `paths` name"
        return f"{where} its file {path}: put the file in one group's `paths` and the test in that group's filters"
    module = name.rsplit("::", 1)[0] + "::" if "::" in name else name
    taken = any(module in other and who and groups[0] not in who for (c, t, other), who in owners.items() if (c, t) == (crate, target))
    filter_ = name if taken else module
    return f"its file {path} is in the `paths` of group {groups[0]}: add {filter_!r} to that group's filters for {crate} {target}"


def unused_filters(group: Group, selector: Selector, hits: list[tuple[str, str]]) -> list[str]:
    if not hits:
        return [f"group {group.name}: {selector.build.crate} {selector.target or 'all targets'} selects no test"]
    return [f"group {group.name}: the filter {f} selects no test" for f in selector.filters if not any(f in n for _, n in hits)]


# A run keeps the CPUs its binaries use within its CPU share (its CPUs, under the cgroup's quota and heavy.py's
# HEAVY_CPUS; TEST_GROUPS_CPUS or --cpus sets it). A binary gets as many test threads as it has tests, up to an inherited
# RUST_TEST_THREADS (heavy.py caps it: a test thread may play a game, and games take memory), and starts when the share
# has room for the CPUs it used last time (its CPU time over its wall time, in the run's history; its threads before it
# has one). So the one large binary (dotaoss_server's unit tests) takes most of the share, and the many small ones that
# mostly wait on sockets and clocks run beside it. The share is what the run may use, not what the machine has free: other
# jobs beside it are not counted (under heavy.py without HEAVY_CPUS there is no quota), and a binary may use more than it
# used last time, up to its threads, until the next run's history says so. Under heavy.py a binary takes the threads that the job
# may use when it starts, more or fewer than planned, unless the caller asked for a share or for test threads.
# A hang guard: a test binary or command still running after this long is stopped and fails its groups.
TIMEOUT_SECONDS = 1800


def cpu_share() -> int:
    """The CPUs a run may use: its affinity, under the cgroup's cpu.max quota and HEAVY_CPUS."""
    share = len(os.sched_getaffinity(0))
    try:
        cgroup = Path("/proc/self/cgroup").read_text().splitlines()[0].split(":", 2)[2]
        quota, period = (Path("/sys/fs/cgroup") / cgroup.lstrip("/") / "cpu.max").read_text().split()
        if quota != "max":
            share = min(share, max(1, -(-int(quota) // int(period))))
    except (OSError, ValueError, IndexError):
        pass  # no cgroup v2 here: the affinity stands
    heavy = os.environ.get("HEAVY_CPUS", "")
    if heavy.isdigit() and int(heavy) > 0:
        share = min(share, int(heavy))
    return share


def heavy_share() -> int | None:
    """The threads heavy.py lets the job around this run use now, which change as other jobs come and go. None when no such
    job is around it, or its governor does not answer: then the share the run began with stands."""
    home = os.environ.get("HEAVY_HOME", "")
    if os.environ.get("HEAVY_ACTIVE") != "1" or not (Path(home) / "heavy.py").is_file():
        return None
    try:
        told = subprocess.run([sys.executable, "-B", str(Path(home) / "heavy.py"), "threads"], capture_output=True, text=True, timeout=10).stdout.strip()
    except (OSError, subprocess.TimeoutExpired):
        return None
    return int(told) if told.isdigit() and int(told) > 0 else None


def callers_threads() -> int | None:
    """The test threads a caller allows a binary: an inherited RUST_TEST_THREADS, but for the one that heavy.py handed out when
    its job began. HEAVY_THREADS names that one, and what the job may use has changed since."""
    told = os.environ.get("RUST_TEST_THREADS", "")
    handed_out = os.environ.get("HEAVY_ACTIVE") == "1" and told == os.environ.get("HEAVY_THREADS")
    return int(told) if told.isdigit() and int(told) > 0 and not handed_out else None


@dataclass
class Invocation:
    """One process of a run: a prebuilt test binary with its filters, or a cargo or unittest command."""

    key: str  # what the run's timing history knows it by
    command: list[str]
    cwd: Path
    env: dict[str, str]
    expected: int | None  # the tests it must run (None: a command that runs no libtest tests)
    groups: set[str]
    cost: int = 1  # the CPUs of the share it holds while it runs
    most_threads: int | None = None  # the test threads that heavy_share() may give it (None: it keeps to those planned)
    target: str = ""  # the crate and test target of a test binary, for what is told about it
    pending: tuple[str, ...] = ()  # the pending parity contracts among its selected tests, which it must not execute
    ignored: int = 0  # the tests libtest must report ignored: the pending ones, unless the run takes ignored tests along
    still_red: bool = False  # the run of `pending` instead: runs the pending contracts with --ignored, and each must fail
    requires: tuple[str, ...] = ()  # keys of prerequisite invocations that must succeed before this one starts


@dataclass(frozen=True)
class Target:
    """A target of one build, run with the union of its groups' filters, and what it is given."""

    build: Build
    name: str
    filters: tuple[str, ...]
    args: tuple[str, ...]
    env: tuple[tuple[str, str], ...]


@functools.cache
def _dir_has_pending_marker(base: Path) -> bool:
    if not base.is_dir():
        return False
    for dirpath, dirs, filenames in os.walk(base):
        if Path(dirpath) == base and "target" in dirs:
            dirs.remove("target")
        for filename in filenames:
            if not filename.endswith(".rs"):
                continue
            try:
                if PENDING_REASON in (Path(dirpath) / filename).read_text(errors="replace"):
                    return True
            except OSError:
                continue
    return False


def crate_has_pending_marker(crate: Crate) -> bool:
    """Whether any Rust source inside `crate.directory` names PENDING_REASON (`pv3 RED:`).
    Since `dep_info` scopes `pending_contracts` strictly to `crate.directory`, a crate without
    this marker cannot have pending parity contracts."""
    return _dir_has_pending_marker(ROOT / crate.directory)


def batched_doc_command(crates: dict[str, Crate], batch: list[Build], doc_scope: list[Build]) -> list[str]:
    """One `cargo test --doc` command over `doc_scope` that preserves `batch`'s exact feature graph."""
    ordered = sorted(doc_scope, key=lambda b: (0 if b.crate == "dotaoss_world" else 1, b.crate, b.features))
    manifest = crates[ordered[0].crate].manifest
    profile = ordered[0].profile
    command = ["cargo", "test"]
    if manifest:
        command += ["--manifest-path", manifest]
    command += ["--profile", profile]
    features: list[str] = []
    doc_crates = {b.crate for b in ordered}
    for build in ordered:
        command += ["-p", build.crate]
        for feature in build.features:
            features.append(f"{build.crate}/{feature}")
    for other in batch:
        if other.crate in doc_crates:
            continue
        # Only workspace dependencies of crates in `doc_scope` can carry `--features <dep>/<f>`.
        if crates[other.crate].dependents & doc_crates:
            if crates[other.crate].has_default:
                features.append(f"{other.crate}/default")
            for feature in other.features:
                features.append(f"{other.crate}/{feature}")
    if features:
        command += ["--features", ",".join(sorted(set(features)))]
    return command + ["--doc", "--"]


def invocations(
    crates: dict[str, Crate],
    chosen: list[Group],
    places: dict[str, str],
    only_pending: bool = False,
    build_scope: list[Group] | None = None,
) -> list[Invocation]:
    """The processes of the chosen groups: per build, environment and extra arguments, each test binary once with the union of
    its groups' filters (none when a group takes it whole), the doc tests through cargo, the unittest suites through Python."""
    keyed: dict[tuple, dict[str, tuple[set[str] | None, set[str], set[tuple[str, ...]]]]] = {}
    for group in chosen:
        for selector in group.selectors:
            if only_pending:
                if selector.build.profile == UNITTEST:
                    continue
                crate = crates.get(selector.build.crate)
                if crate is not None and not crate_has_pending_marker(crate):
                    continue
            targets = keyed.setdefault((selector.build, selector.args, selector.env), {})
            for target in [selector.target] if selector.target else ["*"]:
                filters, owners, reqs = targets.get(target, (set(), set(), set()))
                merged = None if filters is None or not selector.filters else filters | set(selector.filters)
                targets[target] = (merged, owners | {group.name}, reqs | set(selector.before))
    needs_doc: set[Build] = set()
    if not only_pending:
        for (build, _, _), targets in keyed.items():
            if "*" in targets or "doc" in targets:
                needs_doc.add(build)
    unique_builds = list(dict.fromkeys(build for build, _, _ in keyed))
    scope_groups = build_scope if build_scope is not None else chosen
    if only_pending or build_scope is not None:
        # Preserve the exact workspace batching of `scope_groups` (e.g. full `chosen` across
        # `fast`/`heavy` --record splits or `run` -> `pending`) so Cargo reuses compiled binaries
        # instead of recompiling under a narrower feature graph, while only inspecting binaries
        # needed by `chosen`.
        batch_scope = list(dict.fromkeys(
            s.build for g in scope_groups for s in g.selectors if s.build.profile != UNITTEST
        ))
        unit_builds = [b for b in unique_builds if b.profile == UNITTEST]
        listed_by_build = list_builds(
            crates,
            batch_scope + unit_builds,
            include_doc_builds=set() if only_pending else needs_doc,
            inspect_builds=set(unique_builds),
        )
    else:
        listed_by_build = list_builds(crates, unique_builds, include_doc_builds=needs_doc)
    batch_by_build: dict[Build, list[Build]] = {}
    if not only_pending and list_build is _DEFAULT_LIST_BUILD:
        cargo_scope = list(dict.fromkeys(
            s.build for g in scope_groups for s in g.selectors if s.build.profile != UNITTEST
        ))
        for batch in batch_builds(crates, cargo_scope):
            if len(batch) > 1:
                for b in batch:
                    batch_by_build[b] = batch
    runs = []
    batch_docs: dict[tuple[tuple[Build, ...], tuple[str, ...]], list[tuple[Build, Invocation]]] = {}
    for (build, args, env), targets in keyed.items():
        listed = listed_by_build[build]
        if build.profile == UNITTEST:
            owners = {o for _, owned, _ in targets.values() for o in owned}
            reqs = tuple(sorted({" ".join(cmd) for _, _, rs in targets.values() for cmd in rs}))
            by_module: dict[str, list[str]] = {}
            fallback: list[str] = []
            for test_id in listed.tests[UNITTEST]:
                mod = test_id.split(".", 1)[0]
                if (ROOT / build.crate / f"{mod}.py").is_file():
                    by_module.setdefault(mod, []).append(test_id)
                else:
                    fallback.append(test_id)
            if by_module and not fallback:
                for mod, mod_tests in sorted(by_module.items()):
                    runs.append(Invocation(f"unittest {build.crate} {mod}", unittest_command(build.crate, f"{mod}.py"), ROOT, {}, len(mod_tests), owners, requires=reqs))
            else:
                runs.append(Invocation(f"unittest {build.crate}", unittest_command(build.crate), ROOT, {}, len(listed.tests[UNITTEST]), owners, requires=reqs))
            continue
        if "*" in targets:  # the whole crate
            filters, owners, reqs = targets.pop("*")
            if filters is not None:
                raise Failure("filters without a target reached the runner (load_group refuses them)")
            targets = {
                t: (None, owners | targets.get(t, (None, set(), set()))[1], reqs | targets.get(t, (None, set(), set()))[2])
                for t in listed.tests
            }
        for name, (filters, owners, reqs) in sorted(targets.items()):
            target = Target(build, name, tuple(sorted(filters or ())), args, env)
            inv = invocation(crates, listed, target, owners, places)
            if name == "doc" and inv.expected == 0 and not inv.pending:
                continue  # list_builds already asked rustdoc --list and confirmed 0 doc tests
            if reqs:
                inv = replace(inv, requires=tuple(sorted(" ".join(c) for c in reqs)))
            # Merge unfiltered multi-crate batch doc runs sharing the same extra args into one
            # cargo --doc invocation carrying the batch's unified feature set so rustdoc reuses
            # the compiled rlibs (0.05s) instead of recompiling single-crate dependency graphs.
            batch = batch_by_build.get(build)
            if (
                name == "doc"
                and batch is not None
                and not filters
                and not env
                and not reqs
                and not inv.pending
                and not inv.ignored
            ):
                batch_docs.setdefault((tuple(batch), args), []).append((build, inv))
                continue
            runs.append(inv)
    for (batch_key, doc_args), build_and_invs in batch_docs.items():
        batch = list(batch_key)
        merged_builds = {b for b, _ in build_and_invs}
        doc_invs = [inv for _, inv in build_and_invs]
        doc_scope = [
            b for b in batch
            if listed_by_build[b].has_doc
            and (b in merged_builds or listed_by_build[b].tests.get("doc") == [])
        ]
        if not doc_scope:
            runs.extend(doc_invs)
            continue
        doc_cmd = batched_doc_command(crates, batch, doc_scope) + list(doc_args)
        doc_groups = set().union(*(inv.groups for inv in doc_invs))
        doc_expected = sum(inv.expected or 0 for inv in doc_invs)
        doc_key = f"doc-batch {batch[0].profile} {' '.join(sorted(doc_groups))}"
        runs.append(Invocation(doc_key, doc_cmd, ROOT, {}, doc_expected, doc_groups))
    return runs


def invocation(crates: dict[str, Crate], listed: Listed, target: Target, owners: set[str], places: dict[str, str]) -> Invocation:
    selector = Selector(target.build, None, target.filters, (), (), ())
    build = target.build
    selected = [n for n in listed.tests.get(target.name, []) if selects(selector, target.name, n)]
    recorders = sorted(set(selected) & MANUAL_RECORDERS.get((build.crate, target.name), frozenset()))
    omitted, local_args = local_conformance(build.crate, target.name, selected)
    pending = tuple(name for name in selected if name in listed.pending.get(target.name, ()))
    expected = len(selected) - len(recorders) - len(omitted) - len(pending)
    # a run that takes ignored tests along would execute the pending ones: they are left out by name, and no test may be ignored
    takes_ignored = any(a in ("--ignored", "--include-ignored") for a in (*target.args, *local_args))
    skips = [argument for name in recorders + omitted + (list(pending) if takes_ignored else []) for argument in ("--skip", name)]
    key = " ".join([build.crate, build.profile, ",".join(build.features), target.name, *target.filters, *target.args])
    env = {k: v.format(**places) for k, v in target.env}
    if target.name == "doc":  # rustdoc builds and runs them: only cargo can
        command = cargo_test(crates, build) + ["--doc", "--", *target.filters, *target.args]
        return Invocation(key, command, ROOT, env, expected, owners)
    crate = crates[build.crate]
    # as `cargo test` runs a test binary: from its crate's directory, told where that is, with rustc's shared libs
    env |= {
        "CARGO_MANIFEST_DIR": str(ROOT / crate.directory),
        "CARGO_PKG_NAME": crate.name,
        "LD_LIBRARY_PATH": test_binary_ld_path(
            listed.executables[target.name],
            env.get("LD_LIBRARY_PATH") or os.environ.get("LD_LIBRARY_PATH"),
        ),
    }
    # Libtest applies --exact to both filters and --skip. Expand the already selected
    # names so substring group filters retain their meaning without suppressing name prefixes.
    command = [str(listed.executables[target.name]), "--exact", *selected, *target.args, *local_args, *skips]
    return Invocation(key, command, ROOT / crate.directory, env, expected, owners, target=f"{build.crate} {target.name}",
                      pending=pending, ignored=0 if takes_ignored else len(pending))


def target_directory() -> str:
    return metadata(None)["target_directory"]


def run(crates: dict[str, Crate], chosen: list[Group], record: Path | None, share: int | None, still_red: bool = False) -> bool:
    """Runs the chosen groups: their `before` commands one after another, then their test binaries, doc tests and commands
    side by side within the CPU share (`share`, else cpu_share()), the longest of the last run first, stopping at the first
    failure; `record` gets the groups of the first failure. With `still_red` it runs only the pending parity contracts of the
    groups, with --ignored, and every one that passes is a failure (all are told). Its output files are its own and go with it."""
    places = {"target_dir": target_directory()}
    (Path(places["target_dir"]) / "test-groups-logs").mkdir(parents=True, exist_ok=True)
    logs = Path(tempfile.mkdtemp(prefix=f"{os.getpid()}-", dir=Path(places["target_dir"]) / "test-groups-logs"))
    try:
        return run_logged(crates, chosen, record, share, places, logs, still_red)
    finally:
        shutil.rmtree(logs, ignore_errors=True)


def is_heavy_group(crates: dict[str, Crate], group: Group) -> bool:
    """Groups with expensive setup commands, bench commands, compiler-heavy unittest suites, separate manifests, or extra feature builds run after fast unit groups under `--record` and are skipped by `--fast-only`."""
    if group.commands or any(s.before for s in group.selectors):
        return True
    for s in group.selectors:
        if s.build.profile == UNITTEST:
            return True
        if s.build.crate not in crates:
            continue
        crate = crates[s.build.crate]
        if crate.manifest is not None:
            return True
        if s.build.features != plain_build(crate).features:
            return True
    return False


def still_red_run(each: Invocation) -> Invocation:
    """What the pending contracts of a test binary's invocation are run as: alone, taken along with --ignored."""
    command = [each.command[0], "--exact", *each.pending, "--ignored"]
    return replace(each, key=f"pending {each.key}", command=command, expected=len(each.pending), ignored=0, still_red=True)


# Python unittest modules that spawn Cargo builds and therefore consume multiple CPUs.
CARGO_UNITTEST_MODULES = frozenset({"test_rules_identity", "test_fuzz_smoke", "test_clippy_bans"})


def run_batch(crates: dict[str, Crate], chosen: list[Group], record: Path | None, share: int, cap: int,
              places: dict[str, str], logs: Path, history_file: Path, history: dict[str, dict[str, float]],
              still_red: bool = False, build_scope: list[Group] | None = None, most: int | None = None) -> tuple[bool, dict[str, dict[str, float]]]:
    """`cap` is what a binary is planned with, and `most` what it may get when heavy.py grants more or less by the time it
    starts; without `most` it keeps to the plan."""
    if still_red:  # only the groups that hold pending contracts need their `before` commands
        runs = [still_red_run(each) for each in invocations(crates, chosen, places, only_pending=True, build_scope=build_scope) if each.pending]
        owners = {name for each in runs for name in each.groups}
        chosen = [group for group in chosen if group.name in owners]
    else:
        runs = invocations(crates, chosen, places, build_scope=build_scope)
    befores: dict[tuple[str, ...], str] = {}  # each command once, for the first group that asks for it
    for group in chosen:
        for selector in group.selectors:
            for command in selector.before:
                befores.setdefault(command, group.name)
    default_before_cost = max(1, min(cap, max(2, share // 4)))
    before_runs = [
        Invocation(
            " ".join(command),
            list(command),
            ROOT,
            {},
            None,
            {name},
            cost_of(entry, cap) if (entry := history.get(" ".join(command))) else default_before_cost,
        )
        for command, name in befores.items()
    ]
    cargo_before_keys = tuple(sorted(b.key for b in before_runs if b.command and b.command[0] == "cargo"))
    # Cap unmeasured initial costs to the share left beside `before` prerequisites so cold runs
    # overlap independent test binaries alongside `cargo build --release -p dotaoss_server`
    # instead of starving every full-width binary behind a prerequisite, without oversubscribing
    # two full-width binaries on top of each other.
    before_cost = sum(b.cost for b in before_runs)
    default_cost_cap = max(1, share - before_cost) if 0 < before_cost < share else share
    for each in runs:
        is_unittest = each.key.startswith(f"{UNITTEST} ")
        threads = 1 if is_unittest else max(1, min(cap, each.expected or 1))
        each.env["RUST_TEST_THREADS"] = str(threads)
        each.most_threads = None if is_unittest or most is None else max(1, min(most, each.expected or 1))
        entry = history.get(each.key)
        if is_unittest:
            parts = each.key.split()
            mod = parts[2] if len(parts) >= 3 else None
            if mod is None or mod in CARGO_UNITTEST_MODULES:
                each.cost = cost_of(entry, cap) if entry else min(cap, 4, default_cost_cap)
            else:
                each.cost = cost_of(entry, 1) if entry else 1
        else:
            each.cost = cost_of(entry, threads) if entry else min(threads, default_cost_cap)
        if cargo_before_keys and each.command and each.command[0] == "cargo":
            each.requires = tuple(sorted(set(each.requires) | set(cargo_before_keys)))
    if not still_red:
        for group in chosen:
            for c in group.commands:
                key = " ".join(c)
                entry = history.get(key)
                cost = cost_of(entry, cap) if entry else min(cap, default_cost_cap)
                reqs = cargo_before_keys if (c and c[0] == "cargo") else ()
                runs.append(Invocation(key, c, ROOT, {}, None, {group.name}, cost, requires=reqs))
    required_keys = {req for each in runs for req in each.requires}
    all_runs = before_runs + runs
    all_runs.sort(key=lambda each: (0 if each.key in required_keys else 1, -history.get(each.key, {}).get("seconds", float("inf"))))
    pool = Pool(share, record, logs, keep_going=still_red)
    passed = pool.run(all_runs)
    updated = history | pool.history
    write_history(history_file, updated)
    if passed:
        report_pending(runs, still_red)
    return passed, updated


def report_pending(runs: list[Invocation], still_red: bool) -> None:
    """What a passed batch says of the pending parity contracts: how many it left unexecuted, or how many still fail."""
    pending = sum(len(each.pending) for each in runs)
    if still_red:
        print(f"test-groups: pending parity contracts: {pending} in {len(runs)} test binaries, every one still fails")
    elif pending:
        print(f"test-groups: pending parity contracts not executed: {pending} (tools/test_groups.py pending runs them and checks that they fail)")


def run_logged(crates: dict[str, Crate], chosen: list[Group], record: Path | None, share: int | None,
               places: dict[str, str], logs: Path, still_red: bool = False) -> bool:
    began = time.monotonic()
    most = None if share else callers_threads() or sys.maxsize  # a share that was asked for is not heavy.py's to change
    share = share or cpu_share()
    inherited = os.environ.get("RUST_TEST_THREADS", "")
    cap = min(share, int(inherited)) if inherited.isdigit() and int(inherited) > 0 else share
    history_file = Path(places["target_dir"]) / "test-groups-history.json"
    history = read_history(history_file)
    batches = [chosen]
    if record is not None:
        fast = [g for g in chosen if not is_heavy_group(crates, g)]
        heavy = [g for g in chosen if is_heavy_group(crates, g)]
        if fast and heavy:
            batches = [fast, heavy]
    for batch in batches:
        passed, history = run_batch(
            crates, batch, record, share, cap, places, logs, history_file, history, still_red,
            build_scope=chosen if len(batches) > 1 else None, most=most,
        )
        if not passed:
            return False
    names = " ".join(g.name for g in chosen)
    took = f"in {time.monotonic() - began:.0f} s ({share} CPUs, at most {cap} test threads a binary): {names}"
    print(f"test-groups: the pending contracts of {len(chosen)} groups still fail {took}" if still_red
          else f"test-groups: {len(chosen)} groups passed {took}")
    return True


def read_history(path: Path) -> dict[str, dict[str, float]]:
    """What the last runs of each invocation took: its wall `seconds` and the `cores` it used. A file that cannot be read,
    and an entry that is not two finite, non-negative numbers, are as no history (a first run)."""
    def refuse(constant: str) -> float:
        raise ValueError(f"{constant} in the history")

    try:
        entries = json.loads(path.read_text(), parse_constant=refuse)
    except (OSError, ValueError):
        return {}
    if not isinstance(entries, dict):
        return {}

    def sound(entry: object) -> bool:
        fields = ("seconds", "cores")
        return isinstance(entry, dict) and all(
            isinstance(entry.get(f), (int, float)) and not isinstance(entry.get(f), bool) and math.isfinite(entry[f]) and entry[f] >= 0
            for f in fields
        )

    return {key: entry for key, entry in entries.items() if isinstance(key, str) and sound(entry)}


def write_history(path: Path, history: dict[str, dict[str, float]]) -> None:
    """The history, replaced whole: a run that stops or another run beside it never leaves half a file."""
    fresh = path.with_name(f"{path.name}.{os.getpid()}")
    fresh.write_text(json.dumps(history, indent=1, sort_keys=True))
    os.replace(fresh, path)


def cost_of(entry: dict[str, float] | None, threads: int) -> int:
    """The CPUs an invocation holds of the share: what it used last time, at least one, at most its threads."""
    if not entry or "cores" not in entry:
        return threads
    return max(1, min(threads, math.ceil(entry["cores"])))


class Pool:
    """Runs invocations side by side while their threads fit the share (one at a time when one alone does not), each in a
    process group of its own with its output in a file. The first failure (a test, a wrong count, a timeout, the runner
    itself) stops the rest and is reported last; with `keep_going` (the run of the pending contracts) the rest runs on and every
    failure is told. SIGINT or SIGTERM stops everything either way."""

    def __init__(self, share: int, record: Path | None, logs: Path, keep_going: bool = False):
        self.share = share
        self.keep_going = keep_going
        self.used = 0  # threads of the invocations in flight
        self.most = 0  # the most threads in flight at once
        self.active = 0  # invocations currently in flight
        self.done: set[str] = set()  # keys of invocations that completed cleanly
        self.room = threading.Condition()
        self.record = record
        self.logs = logs
        self.lock = threading.Lock()
        self.running: dict[int, subprocess.Popen] = {}
        self.failure: str | None = None  # the first failure's summary
        self.interrupted: int | None = None  # the first signal
        self.history: dict[str, dict[str, float]] = {}  # of the invocations that passed

    def interrupt(self, number: int, _frame: object = None) -> None:
        """Handles a signal. It comes in the middle of whatever the main thread does, which may hold a lock or be printing, so it
        takes no lock and prints nothing: `wait_for` does what it asks for."""
        self.interrupted = self.interrupted or number

    def is_over(self) -> bool:
        """Whether nothing starts any more, and what still runs is stopped."""
        return self.interrupted is not None or (self.failure is not None and not self.keep_going)

    def run(self, runs: list[Invocation]) -> bool:
        self.logs.mkdir(parents=True, exist_ok=True)
        known = {each.key for each in runs}
        missing = [(each.key, req) for each in runs for req in each.requires if req not in known]
        if missing:
            raise Failure(f"test-groups: unknown invocation prerequisite(s): {missing}")
        handlers = {number: signal.signal(number, self.interrupt) for number in (signal.SIGINT, signal.SIGTERM)}
        pending = list(enumerate(runs))
        threads = []
        try:
            while pending:
                picked: tuple[int, Invocation] | None = None
                with self.room:
                    while True:
                        if self.is_over():
                            break
                        ready_idx = next(
                            (
                                pos
                                for pos, (_, candidate) in enumerate(pending)
                                if all(req in self.done for req in candidate.requires)
                                and (self.used == 0 or self.used + candidate.cost <= self.share)
                            ),
                            None,
                        )
                        if ready_idx is not None:
                            picked = pending.pop(ready_idx)
                            self.used += picked[1].cost
                            self.most = max(self.most, self.used)
                            self.active += 1
                            break
                        if self.active == 0:
                            break
                        self.room.wait(timeout=0.2)
                if picked is None:
                    break
                index, each = picked
                thread = threading.Thread(target=self.execute, args=(each, self.logs / f"{index}.log"))
                thread.start()
                threads.append(thread)
        finally:
            self.wait_for(threads)
            for number, handler in handlers.items():
                signal.signal(number, handler)
        if pending and self.failure is None and self.interrupted is None:
            stuck = ", ".join(each.key for _, each in pending)
            with self.lock:
                self.fail(f"test-groups: cyclic or unsatisfied prerequisites: {stuck}", set())
        if self.failure is not None:
            print(self.failure, flush=True)  # last, where a tail of the output finds it
        if self.interrupted is not None:
            raise KeyboardInterrupt if self.interrupted == signal.SIGINT else SystemExit(128 + self.interrupted)
        return self.failure is None

    def wait_for(self, threads: list[threading.Thread]) -> None:
        """Waits for what has started to end, and ends it when a signal comes. It looks for one again and again: a signal that
        comes just before the main thread goes to sleep does not wake it."""
        stopped = False
        while True:
            if self.interrupted is not None and not stopped:
                stopped = True
                with self.lock:
                    self.fail(f"test-groups: interrupted by {signal.Signals(self.interrupted).name}", set())
                    self.stop_others()
            alive = next((thread for thread in threads if thread.is_alive()), None)
            if alive is None:
                return
            alive.join(timeout=0.2)

    def execute(self, each: Invocation, log: Path) -> None:
        began = time.monotonic()
        passed = False
        try:
            if each.most_threads is not None and (granted := heavy_share()) is not None:
                each.env["RUST_TEST_THREADS"] = str(min(each.most_threads, granted))
            shown = " ".join(f"{k}={v}" for k, v in each.env.items() if not k.startswith("CARGO_")) + " " + " ".join(each.command)
            print(f"test-groups: [{' '.join(sorted(each.groups))}] {shown.strip()}", flush=True)
            status, cpu_seconds = self.spawn(each, log)
            seconds = time.monotonic() - began
            with self.lock:
                if self.is_over() and status != 0:
                    return  # stopped by a signal, or because another one failed
                if self.report(each, log, status, seconds):
                    passed = True
                    self.history[each.key] = {"seconds": round(seconds, 1), "cores": round(cpu_seconds / max(seconds, 0.1), 2)}
        except BaseException as error:  # the runner itself failed: never a pass
            groups = " ".join(sorted(each.groups))
            with self.lock:
                self.fail(f"test-groups: FAILED after {time.monotonic() - began:.0f} s (the runner: {error!r}): groups {groups}", each.groups)
        finally:
            with self.room:
                self.used -= each.cost
                self.active = max(0, self.active - 1)
                if passed:
                    self.done.add(each.key)
                self.room.notify_all()

    def spawn(self, each: Invocation, log: Path) -> tuple[int, float]:
        """Runs one invocation to its end or the timeout, its output into `log`, and leaves nothing of its process group
        behind; its exit status and the CPU seconds it and the children it waited for used."""
        with open(log, "wb") as out:
            with self.lock:
                if self.is_over():
                    return -signal.SIGKILL, 0.0  # stopped before it started
                process = subprocess.Popen(each.command, cwd=each.cwd, env=os.environ | each.env, stdout=out,
                                           stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL, start_new_session=True)
                self.running[process.pid] = process
            timed_out = not wait_unreaped(process.pid, TIMEOUT_SECONDS)
            # The binary is a zombie now, so its process group's id cannot be anyone else's yet: what it left running
            # (servers it started) goes with it.
            kill_group(process.pid)
            _, waited, usage = os.wait4(process.pid, 0)
            process.returncode = os.waitstatus_to_exitcode(waited)
            with self.lock:
                del self.running[process.pid]
            if timed_out:
                with open(log, "ab") as tail:
                    tail.write(f"\ntest-groups: stopped after {TIMEOUT_SECONDS} s\n".encode())
                return -signal.SIGKILL, 0.0
            return process.returncode, usage.ru_utime + usage.ru_stime

    def report(self, each: Invocation, log: Path, status: int, seconds: float) -> bool:
        """Under the lock: the invocation's output, its verdict (True: it passed), and on a failure the others stopped."""
        problem = still_red_problem(log, each.pending) if each.still_red else problem_of(log, status, each.expected, each.ignored)
        if self.failure is None:  # after the first failure only that one is told
            for line in shown_lines(log, each.still_red, problem is not None):
                sys.stdout.write(line.decode(errors="replace"))
        groups = " ".join(sorted(each.groups))
        if problem is None:
            if self.failure is None:
                note = f" {'still failing' if each.still_red else 'pending'}: {len(each.pending)} ({each.target})" if each.pending else ""
                print(f"test-groups: {seconds:.0f} s [{groups}]{note}", flush=True)
            return True
        self.fail(f"test-groups: FAILED after {seconds:.0f} s ({problem}): groups {groups}", each.groups)
        return False

    def fail(self, summary: str, groups: set[str]) -> None:
        """Under the lock: the first failure is kept, recorded and told (with `keep_going` each failure is told); every failure
        stops what still runs, unless the run keeps going."""
        if self.failure is None:
            self.failure = summary
            print(summary, flush=True)
            if self.record is not None and groups:
                self.record.write_text("\n".join(sorted(groups)) + "\n")
        elif self.keep_going:
            print(summary, flush=True)
        if not self.keep_going:
            self.stop_others()

    def stop_others(self) -> None:
        """Under the lock: every process group still running is killed."""
        for pid in self.running:
            kill_group(pid)


def shown_lines(log: Path, still_red: bool, failed: bool) -> Iterator[bytes]:
    """The output of an invocation that is told: all of it, except for the pending contracts, which fail by design (only the
    end of a run that went wrong)."""
    with open(log, "rb") as output:
        if not still_red:
            yield from output
        elif failed:
            yield from deque(output, maxlen=20)


def wait_unreaped(pid: int, seconds: float) -> bool:
    """Waits for a child to end without reaping it; False when it still runs after `seconds`."""
    deadline = time.monotonic() + seconds
    while os.waitid(os.P_PID, pid, os.WEXITED | os.WNOWAIT | os.WNOHANG) is None:
        if time.monotonic() > deadline:
            return False
        time.sleep(0.1)
    return True


def kill_group(pid: int) -> None:
    try:
        os.killpg(pid, signal.SIGKILL)
    except (ProcessLookupError, PermissionError):
        pass


IGNORED_TEST = re.compile(r"test (\S+) \.\.\. ignored(?:, (.*))?$")
TEST_RESULT = re.compile(r"test (\S+) \.\.\. (ok|FAILED|ignored)\b")


def problem_of(log: Path, status: int, expected: int | None, pending: int = 0) -> str | None:
    """Why a finished invocation failed, None when it passed: its exit code, or a count of tests other than its groups'. Of the
    ignored tests only the `pending` parity contracts (ignored with PENDING_REASON) may be reported, and exactly those."""
    if status != 0:
        return f"exit code {status}"
    ran = ignored_in_all = 0
    foreign: list[str] = []  # ignored for another reason than a pending contract's
    with open(log, "rb") as output:
        for line in (raw.decode(errors="replace") for raw in output):
            found = IGNORED_TEST.match(line)
            if found and not (found.group(2) or "").startswith(PENDING_REASON):
                foreign.append(found.group(1))
            found = re.match(r"test result: \w+\. (\d+) passed; (\d+) failed; (\d+) ignored; (\d+) measured", line)
            if found:
                passed, failed, ignored, measured = (int(n) for n in found.groups())
                ignored_in_all += ignored
                if failed or measured or ignored_in_all > pending or foreign:
                    return (f"{failed} failed, {ignored} ignored, {measured} measured tests; every selected contract must execute"
                            + ignored_detail(pending, foreign))
                ran += passed
            found = re.match(r"Ran (\d+) tests? in ", line)  # unittest
            if found:
                ran += int(found.group(1))
            if line.startswith("OK ("):
                skipped = re.search(r"\bskipped=(\d+)", line)
                if skipped and int(skipped.group(1)):
                    return f"{skipped.group(1)} skipped unittest contracts"
    if ignored_in_all != pending:
        return f"{ignored_in_all} tests ignored where its source writes {pending} pending parity contracts (the selection and libtest's disagree)"
    if expected is not None and ran != expected:
        return f"it ran {ran} tests where its groups select {expected} (the selection and libtest's disagree)"
    return None


def ignored_detail(pending: int, foreign: list[str]) -> str:
    """What a failure for ignored tests adds: the one reason a test may be ignored, and the tests that have another."""
    detail = f"; only pending parity contracts (ignored with a reason that starts {PENDING_REASON!r}, here {pending}) may be ignored"
    return detail + (f"; ignored for another reason: {' '.join(foreign[:10])}" if foreign else "")


def still_red_problem(log: Path, pending: tuple[str, ...]) -> str | None:
    """Why a run of pending contracts with --ignored failed, None when every one failed as it should: one that passed has its
    wave's fix in, and the wave has to un-ignore it; one that reported nothing (the binary died) cannot be told."""
    results: dict[str, str] = {}
    with open(log, "rb") as output:
        for raw in output:
            found = TEST_RESULT.match(raw.decode(errors="replace"))
            if found:
                results[found.group(1)] = found.group(2)
    passing = [name for name in pending if results.get(name) == "ok"]
    silent = [name for name in pending if results.get(name) not in ("ok", "FAILED")]
    problems = []
    if passing:
        problems.append(f"pending parity contracts that pass, so their fix wave has to un-ignore them: {' '.join(passing)}")
    if silent:
        problems.append(f"pending parity contracts that reported no result: {' '.join(silent)}")
    return "; ".join(problems) or None


def report_source(problems: list[str], tests: int, unknown: int, unexpanded: list[str], groups: int) -> int:
    """`check --no-build`'s verdict, saying what it could not see."""
    for problem in problems:
        print(f"test-groups: {problem}")
    for invocation in unexpanded:
        print(f"test-groups: not expanded, so its tests were not checked: {invocation}")
    if problems:
        print(f"test-groups: FAILED (source level, nothing built): {groups} groups (at most {MAX_GROUPS})")
        return 1
    print(f"test-groups: ok (source level, nothing built): {tests} tests in {groups} groups, every file routed; {unknown} tests "
          "behind a cfg this cannot evaluate were not checked; the listing of the built binaries is the merge check's")
    return 0


def format_group_list(crates: dict[str, Crate], groups: list[Group]) -> list[str]:
    width = max((len(g.name) for g in groups), default=0)
    lines = []
    for g in groups:
        tag = "[heavy] " if is_heavy_group(crates, g) else ""
        lines.append(f"{g.name:<{width}}  {tag}{g.about}".rstrip())
    return lines


def select_run_groups(crates: dict[str, Crate], groups: list[Group], names: list[str], fast_only: bool) -> list[Group]:
    wanted = set(names)
    chosen = [g for g in groups if g.name in wanted]
    if fast_only:
        chosen = [g for g in chosen if not is_heavy_group(crates, g)]
    return chosen


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = parser.add_subparsers(dest="action", required=True)
    sub.add_parser("list", help="list every test group and its purpose")
    for action in ("check", "plan"):
        each = sub.add_parser(action)
        each.add_argument("--base", default=None, help="compare with the merge-base with this revision (default origin/main)")
        reach = each.add_mutually_exclusive_group()
        reach.add_argument("--direct", action="store_true", help="the changed crates and the groups that test them, not what builds on them")
        reach.add_argument("--consumers", action="store_true", help="every crate that builds on a changed one and its groups as well (the default)")
        reach.add_argument("--all", action="store_true", help="everything, whatever changed")
        if action == "check":
            each.add_argument("--no-build", action="store_true", help="read the tests from the source instead of the built test binaries: builds nothing")
    for action in ("run", "pending"):
        running = sub.add_parser(action, help="the groups' pending parity contracts with --ignored, each of which must fail" if action == "pending" else None)
        running.add_argument("--record", type=Path, help="write the names of the groups that failed here")
        running.add_argument("--cpus", default=os.environ.get("TEST_GROUPS_CPUS"),
                             help="the CPU share the run's test threads keep within (default TEST_GROUPS_CPUS, else the CPUs it may use)")
        running.add_argument("--affected", action="store_true", help="select the groups affected since --base (default origin/main)")
        running.add_argument("--base", default=None, help="merge-base revision used with --affected (default origin/main)")
        running.add_argument("--fast-only", action="store_true",
                             help="skip heavy setup/bench/importer/tooling groups")
        running.add_argument("groups", nargs="*")
    options = parser.parse_args()
    try:
        crates, groups, routes = load()
        router = Router(crates, groups, routes)
        if options.action == "list":
            print("\n".join(format_group_list(crates, groups)))
            return 0
        if options.action in ("run", "pending"):
            requested = list(options.groups)
            if options.affected:
                _, paths = changed(options.base or default_base())
                affected, _, _ = plan(router, paths)
                requested.extend(affected)
            if not requested and not options.affected:
                raise Failure("specify group names or --affected (run `tools/test_groups.py list` to see groups)")
            unknown = [n for n in requested if n not in router.names]
            if unknown:
                raise Failure(f"no such group: {' '.join(unknown)} (groups: {' '.join(router.names)})")
            cpus = None if options.cpus is None else options.cpus.strip()
            if cpus is not None and (not cpus.isdigit() or int(cpus) < 1):
                raise Failure(f"--cpus or TEST_GROUPS_CPUS {options.cpus!r}: a whole number of at least one")
            chosen = select_run_groups(crates, groups, requested, options.fast_only)
            if not chosen:
                print("test-groups: 0 groups selected")
                return 0
            return 0 if run(crates, chosen, options.record, int(cpus) if cpus else None, options.action == "pending") else 1
        merge_base, paths = (None, None) if options.all else changed(options.base or default_base())
        if options.action == "plan":
            print("\n".join(plan_report(router, merge_base, paths, options.direct)))
            return 0
        if options.no_build:
            return report_source(*check_source(crates, groups, router), len(groups))
        problems = check(crates, groups, router, paths, options.direct)
        for problem in problems:
            print(f"test-groups: {problem}")
        print(f"test-groups: {'FAILED' if problems else 'ok'}: {len(groups)} groups (at most {MAX_GROUPS})")
        return 1 if problems else 0
    except Failure as failure:
        print(f"test-groups: {failure}", file=sys.stderr)
        return 2
    except KeyboardInterrupt:
        return 128 + signal.SIGINT


if __name__ == "__main__":
    sys.exit(main())
