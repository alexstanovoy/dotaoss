#!/usr/bin/env python3
"""Check that every test build of the workspace resolves each dependency with the same features.

Cargo resolves features per invocation, so two test commands that enable a dependency's features differently compile it, and
everything above it, twice. The invocations compared are the test groups' builds (tools/test_groups.toml: crate, profile and
features) and the whole-workspace test run with the script host's native build. A package whose host and target variants differ
is compared as the whole set of its variants. A workspace crate may differ only in features a group turns on for that crate
itself (that group exists to test them); any other difference fails and names the package and the invocations.
Run with --write to update the development unifier after a dependency or test-plan change.
"""

from collections import defaultdict
from concurrent.futures import ThreadPoolExecutor
import json
import os
from pathlib import Path
import shutil
import tempfile
import subprocess
import sys
import tomllib

ROOT = Path(__file__).resolve().parents[1]
CARGO_SECONDS = 600  # a hang guard: cargo waits for the locks of every build on the machine
TEST_EDGES = ("--edges", "normal,build,dev")


def invocations() -> tuple[dict[tuple[str, ...], str], dict[str, set[str]]]:
    config = tomllib.loads(ROOT.joinpath("tools/test_groups.toml").read_text())
    crates = config.get("crate", {})
    found = {(*TEST_EDGES, "--workspace", "--features", "dotaoss_lua/native"): "workspace tests"}
    own = {}   # crate -> the invocations of its own groups (their features of that crate are its own)
    for group in config.get("group", []):
        for test in group.get("tests", []):
            crate = test.get("crate")
            if not crate or crates.get(crate, {}).get("manifest"):
                continue   # Python suites; crates outside the workspace build in a graph of their own
            features = sorted(set(test.get("features", ())).union(crates.get(crate, {}).get("features", ())))
            arguments = (*TEST_EDGES, "-p", crate, *(("--features", ",".join(features)) if features else ()))
            found.setdefault(arguments, f"{crate} tests" + (f" ({', '.join(features)})" if features else ""))
            own.setdefault(crate, set()).add(arguments)
    return found, own


def features_for(label: str, arguments: tuple[str, ...]) -> dict[str, set[frozenset[str]]]:
    command = ["cargo", "tree", "-q", "--locked", "--offline", "--color", "never", "--prefix", "none", "--format", "{p}\t{f}", *arguments]
    try:
        result = subprocess.run(command, cwd=ROOT, capture_output=True, text=True, timeout=CARGO_SECONDS)
    except subprocess.TimeoutExpired:
        raise ValueError(f"{label}: cargo tree took longer than {CARGO_SECONDS} s") from None
    if result.returncode:
        raise ValueError(f"{label}: cargo tree failed\n{result.stderr.strip()}")
    features = {}
    for line in result.stdout.splitlines():
        if not line:
            continue
        package, separator, names = line.partition("\t")
        if not separator:
            raise ValueError(f"{label}: unrecognized cargo tree row: {line!r}")
        features.setdefault(package, set()).add(frozenset(filter(None, names.removesuffix(" (*)").split(","))))
    if not features:
        raise ValueError(f"{label}: cargo tree listed no packages")
    return features


def describe(feature_sets: frozenset[frozenset[str]]) -> str:
    return " or ".join("[" + ", ".join(names) + "]" for names in sorted(map(sorted, feature_sets)))


def forwarding_features(tree: Path):
    """Find one-to-one feature forwards on ordinary, unconditional Cargo edges."""
    host = next(row.removeprefix("host: ") for row in subprocess.check_output(
        ["rustc", "-vV"], text=True, timeout=CARGO_SECONDS).splitlines() if row.startswith("host: "))
    meta = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--offline", "--format-version", "1", "--filter-platform", host],
        cwd=tree, text=True, timeout=CARGO_SECONDS))
    packages = {p["id"]: p for p in meta["packages"]}
    for node in meta["resolve"]["nodes"]:
        parent = packages[node["id"]]
        deps = {edge["name"]: packages[edge["pkg"]] for edge in node["deps"]
                if {"kind": None, "target": None} in edge["dep_kinds"]}
        for flag, values in parent["features"].items():
            if len(values) != 1 or "/" not in values[0]:
                continue
            name, feature = values[0].split("/", 1)
            if child := deps.get(name.replace("-", "_")):
                yield (parent["name"], parent["version"]), flag, (child["name"], child["version"]), feature


def unifier(trees, choices=None, locked=(), forwards=()) -> str:
    """A crate can appear on the host, target, or both. Align variants wherever it occurs."""
    if choices is None:
        choices = defaultdict(set)
    for tree in trees:
        host = set()
        for row in tree.splitlines():
            if not row:
                continue
            # Cargo's ASCII connectors occupy four columns per level. Section headings
            # precede a sibling group, proc macros move only their own subtree to host.
            body = row.lstrip("| `-")
            depth = (len(row) - len(body)) // 4
            host = {d for d in host if d <= depth}
            if body in ("[build-dependencies]", "[dev-dependencies]"):
                if body == "[build-dependencies]":
                    host.add(depth + 1)
                continue
            package, features = body.rsplit("|", 1)
            if "(proc-macro)" in package:
                host.add(depth + 1)
                continue
            if " (" in package:
                continue  # path packages are outside the registry unifier
            name, version = package.split(" v")
            choices[bool(host), name, version].add(frozenset(filter(None, features.split(","))))

    variants = defaultdict(set)
    for (_, name, version), sets in choices.items():
        variants[name, version].update(sets)
    # Keep the dependency set stable while an entry is still used by the actual plans.
    # Lock references disambiguate major versions. Feature flags always come from Cargo.
    pinned = {key for key in choices if key[1] in locked or f"{key[1]} {key[2]}" in locked}
    selected = {key: set().union(*variants[key[1:]]) for key in choices
                if len(variants[key[1:]]) > 1 or key in pinned}
    # A single missing feature can often be enabled on a dependency we already have.
    for parent, flag, child, feature in sorted(forwards):
        for host in (False, True):
            key = (host, *child)
            provider = (host, *parent)
            if provider not in pinned or key in pinned or key not in selected:
                continue
            if selected[key] - frozenset.intersection(*variants[child]) == {feature}:
                selected[provider].add(flag)
                del selected[key]
    sections = {"dependencies": [], "build-dependencies": []}
    ignored = set()
    for host, name, version in sorted(selected):
        features = sorted(selected[host, name, version])
        alias = name
        if any(n == name and v != version for _, n, v in selected):
            alias += "_" + version.replace(".", "_")
        ignored.add(alias)
        package = f'package = "{name}", ' if alias != name else ""
        section = sections["build-dependencies" if host else "dependencies"]
        section.append(f'{alias} = {{ {package}version = "={version}", default-features = false, features = {json.dumps(features)} }}')
    lines = ["# Generated by python3 tools/feature_forks.py --write. Keep these dev-only.",
             "[package.metadata.cargo-machete]", f"ignored = {json.dumps(sorted(ignored))}"]
    for section, rows in sections.items():
        lines.extend(["", f"[{section}]", *rows])
    return "\n".join(lines) + "\n"


def unifier_manifest() -> str:
    """Resolve with the unifier empty so stale features cannot keep themselves alive."""
    # Place the scratch workspace outside ROOT so sibling workspaces linked via `..`
    # (e.g. `../heatel`, `../dotadem`) are not intercepted by ROOT's outer `Cargo.toml`.
    with tempfile.TemporaryDirectory(prefix="dotaoss-feature-forks-") as directory:
        tree = Path(directory) / "workspace"
        tree.mkdir()
        for file in ("Cargo.toml", "Cargo.lock"):
            shutil.copyfile(ROOT / file, tree / file)
        workspace = tomllib.loads((tree / "Cargo.toml").read_text())["workspace"]
        packages = tomllib.loads((tree / "Cargo.lock").read_text())["package"]
        locked = {dep for package in packages if package["name"] == "dotaoss_dev_features"
                  for dep in package.get("dependencies", [])}
        for dep in workspace["dependencies"].values():
            if isinstance(dep, dict) and dep.get("path", "").startswith("../"):
                sibling = Path(dep["path"]).parts[1]
                link = tree.parent / sibling
                if not link.is_symlink():
                    link.symlink_to(ROOT.parent / sibling, target_is_directory=True)
        expanded_members: list[str] = []
        for member in workspace["members"]:
            if any(ch in member for ch in "*?["):
                for match in sorted(ROOT.glob(member)):
                    if match.is_dir() and (match / "Cargo.toml").is_file():
                        expanded_members.append(match.relative_to(ROOT).as_posix())
            else:
                expanded_members.append(member)
        for member in expanded_members:
            dest = tree / member
            dest.mkdir(parents=True)
            for item in (ROOT / member).iterdir():
                if item.name != "Cargo.toml":
                    (dest / item.name).symlink_to(item, target_is_directory=item.is_dir())
            shutil.copyfile(ROOT / member / "Cargo.toml", dest / "Cargo.toml")
        manifest = tree / "crates/dotaoss_dev_features/Cargo.toml"
        base, marker, _ = manifest.read_text().partition("# Generated by")
        if not marker:
            raise ValueError("dotaoss_dev_features manifest is missing the generation marker")
        arguments, _ = invocations()
        # Unifying a crate can add a new transitive feature fork. Resolve up to a fixed point.
        current = base
        manifest.write_text(base)
        forwards = list(forwarding_features(tree))
        choices = defaultdict(set)
        arg_list = list(arguments)
        workers = min(len(arg_list), max(1, min(8, os.cpu_count() or 4)))

        def run_tree(args: tuple[str, ...]) -> str:
            return subprocess.check_output(
                ["cargo", "tree", "-q", "--offline", "--charset", "ascii", "--no-dedupe", "--format", "{p}|{f}", *args],
                cwd=tree, text=True, timeout=CARGO_SECONDS,
            )

        with ThreadPoolExecutor(max_workers=workers) as pool:
            for _ in range(8):
                manifest.write_text(current)
                graphs = list(pool.map(run_tree, arg_list))
                generated = base + unifier(graphs, choices, locked, forwards)
                if generated == current:
                    return current
                current = generated
        raise ValueError("development feature union did not converge")


def main(write: bool = False) -> int:
    try:
        manifest = ROOT / "crates/dotaoss_dev_features/Cargo.toml"
        if manifest.is_file():
            generated = unifier_manifest()
            if write:
                manifest.write_text(generated)
                return 0
            if generated != manifest.read_text():
                raise ValueError("unifier is out of date, run python3 tools/feature_forks.py --write")
        found, own = invocations()
        by_package, own_features = {}, {}
        items = list(found.items())
        workers = min(len(items), max(1, min(8, os.cpu_count() or 4)))
        with ThreadPoolExecutor(max_workers=workers) as pool:
            resolved = list(pool.map(lambda kv: features_for(kv[1], kv[0]), items))
        for (arguments, label), pkg_features in zip(items, resolved):
            for package, features in pkg_features.items():
                by_package.setdefault(package, {}).setdefault(frozenset(features), []).append(label)
                name = package.split()[0]
                if arguments in own.get(name, ()):   # what a crate's own groups turn on for it, implied features included
                    own_features.setdefault(name, set()).update(*features)
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        print(f"feature forks: {error}", file=sys.stderr)
        return 1
    forks = {}
    for package, variants in by_package.items():
        if len(variants) < 2:
            continue
        name = package.split()[0]
        differing = set().union(*(set().union(*v) for v in variants)) - set.intersection(*(set().union(*v) for v in variants))
        if " (" in package and differing <= own_features.get(name, set()):
            continue   # a workspace crate built with the features its own group tests
        forks[package] = variants
    for package, variants in sorted(forks.items()):
        print(package.split(" (", 1)[0], file=sys.stderr)
        for features, labels in variants.items():
            print(f"  {', '.join(labels)}: {describe(features)}", file=sys.stderr)
    print(f"feature forks: {len(forks)} packages")
    return int(bool(forks))


if __name__ == "__main__":
    sys.exit(main(write=sys.argv[1:] == ["--write"]))
