#!/usr/bin/env python3
"""Repeat the network tests a change touched on a crowded machine: a test that needs luck to pass fails here, not in a gate.

    tools/stress_tests.py [--base REVISION | --all] [--runs 50] [--contention 4]

A network test is one of the groups below. It is touched when its file changed, or a file its test target shares that holds
no tests of its own. Every run starts the touched tests of one binary together, and enough runs go at once to give each CPU of
the share `--contention` test threads. All runs are made and every failing test is counted, so the output says how often each
one fails.
"""

import argparse
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time

import test_groups

NETWORK_GROUPS = ("client", "wire", "server_net", "server_launch", "server_transport", "server_matches", "server_practice")
HANG_SECONDS = 1800
FAILED_TEST = re.compile(r"^test (\S+)(?: - should panic)? \.\.\. FAILED$", re.MULTILINE)
PASSED_COUNT = re.compile(r"^test result: ok\. (\d+) passed;", re.MULTILINE)


def touched(tests: dict[str, Path], changed: set[Path] | None, shared: Path) -> list[str]:
    """The tests, given with their files, that `changed` touches (all of them for None). `shared` is the directory whose
    files without tests every test here may use."""
    if changed is None:
        return sorted(tests)
    homes = set(tests.values())
    if any(path.is_relative_to(shared) and path.suffix == ".rs" and path not in homes for path in changed):
        return sorted(tests)
    return sorted(name for name, home in tests.items() if home in changed)


def selected_tests(crates, groups, changed: set[Path] | None):
    """Each test binary with touched network tests: its label, its command and environment, and the tests."""
    selectors = [selector for group in groups if group.name in NETWORK_GROUPS for selector in group.selectors]
    selectors = [selector for selector in selectors if test_groups.UNITTEST not in (selector.build.profile, selector.target)]
    if changed is not None:
        near = {crate.name for crate in crates.values() if any(path.is_relative_to(test_groups.ROOT / crate.directory) for path in changed)}
        selectors = [selector for selector in selectors if selector.build.crate in near]
    builds = sorted({selector.build for selector in selectors}, key=lambda build: (build.crate, build.profile, build.features))
    if not builds:
        return
    listings = test_groups.list_builds(crates, builds)
    for build in builds:
        listed = listings[build]
        for target in sorted(listed.executables):
            chosen = [selector for selector in selectors if selector.build == build]
            left_out = listed.pending.get(target, frozenset()) | test_groups.MANUAL_RECORDERS.get((build.crate, target), frozenset())
            homes = {
                name: test_groups.test_file(listed, target, name)
                for name in listed.tests.get(target, [])
                if name not in left_out and any(test_groups.selects(selector, target, name) for selector in chosen)
            }
            root = test_groups.ROOT / crates[build.crate].directory
            # Unit tests share the whole source, most of which is the product: only their own files count.
            shared = root / "tests" if target.startswith("test:") else root / "no such directory"
            tests = touched(homes, changed, shared)
            if tests:
                whole = test_groups.Target(build, target, (), (), ())
                run = test_groups.invocation(crates, listed, whole, set(), {})
                yield f"{build.crate} {target} ({build.profile})", [run.command[0], "--exact", *tests], run.env, run.cwd, tests


def repeat(command: list[str], env: dict[str, str], cwd: Path, tests: int, runs: int, threads: int, logs: Path) -> tuple[int, Counter, Path | None]:
    """Runs `command` `runs` times with `threads` test threads in flight: the runs that passed, how often each test failed,
    and the log of a run that did not pass."""
    each = min(threads, tests)

    def once(number: int) -> tuple[bool, str, Path]:
        log = logs / f"{number}.log"
        with open(log, "w") as out:
            try:
                status = subprocess.run(
                    [*command, "--test-threads", str(each)], cwd=cwd, env=os.environ | env, stdout=out, stderr=subprocess.STDOUT,
                    stdin=subprocess.DEVNULL, timeout=HANG_SECONDS,
                ).returncode
            except subprocess.TimeoutExpired:
                status = -1
        text = log.read_text(errors="replace")
        passed = PASSED_COUNT.search(text)
        return status == 0 and passed is not None and int(passed[1]) > 0, text, log

    with ThreadPoolExecutor(max(1, threads // each)) as pool:
        results = list(pool.map(once, range(runs)))
    failures = Counter(name for _, text, _ in results for name in FAILED_TEST.findall(text))
    first_bad = next((log for passed, _, log in results if not passed), None)
    return sum(passed for passed, _, _ in results), failures, first_bad


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--base", default=None, help="compare with the merge-base with this revision (default origin/main)")
    parser.add_argument("--all", action="store_true", help="every network test, whatever changed")
    parser.add_argument("--runs", type=int, default=50)
    parser.add_argument("--contention", type=int, default=4, help="test threads for each CPU of the share")
    options = parser.parse_args(argv)
    if options.runs < 1 or options.contention < 1:
        parser.error("--runs and --contention are at least one")
    changed = None
    if not options.all:
        _, paths = test_groups.changed(options.base or test_groups.default_base())
        changed = {test_groups.ROOT / path for path in paths}
    crates, groups, _ = test_groups.load()
    threads = test_groups.cpu_share() * options.contention
    unlucky = False
    count = 0
    for label, command, env, cwd, tests in selected_tests(crates, groups, changed):
        began = time.monotonic()
        with tempfile.TemporaryDirectory(prefix="stress-tests-") as logs:
            passed, failures, bad = repeat(command, env, cwd, len(tests), options.runs, threads, Path(logs))
            print(f"stress-tests: {label}: {passed}/{options.runs} runs of {len(tests)} tests passed, {threads} threads, "
                  f"{time.monotonic() - began:.0f} s", flush=True)
            count += len(tests)
            if bad is not None:
                unlucky = True
                for name, times in failures.most_common():
                    print(f"stress-tests:   {name} failed {times} times")
                print(bad.read_text(errors="replace")[-6000:])
    if not count:
        print("stress-tests: no network test changed")
    print(f"stress-tests: {'FAILED' if unlucky else 'ok'}: {count} tests, {options.runs} runs each")
    return 1 if unlucky else 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except test_groups.Failure as failure:
        sys.exit(f"stress-tests: {failure}")
