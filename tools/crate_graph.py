#!/usr/bin/env python3
"""Check declared workspace edges, then Cargo's normal graph for every shipped feature set."""

from itertools import combinations
import json
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
WEB = "wasm32-unknown-unknown"
BROWSER = {"proto", "core", "world", "client", "client_core", "wire", "replay", "bot", "lua"}
NORMAL = {
    "proto": set(),
    "wire": {"proto"},
    "core": {"proto"},
    "derive": set(),
    "world": {"core", "proto", "derive"},
    "replay": {"proto", "core"},
    "server": {"proto", "core", "wire", "world", "replay"},
    "client": {"core", "proto", "wire"},
    "bot": {"client", "core", "proto"},
    "lua": {"bot", "client", "core", "proto"},
    "gym": {"bot", "client", "world", "proto"},
    "testkit": {"world", "core", "proto"},
    "scenario": set(),
    "dev_features": set(),
}
DEV = {"scenario": {"testkit"}, "gym": {"lua"}, "server": {"wire"}}
# Remove each exception with the corresponding source migration. None applies to a renamed crate.
LEGACY = {
    "bot": {"client_core"},
    "client_core": {"core", "proto", "replay", "wire"},
    "e2e": set(),
    "gym": {"client_core", "core", "replay", "server"},
    "lua": {"client_core"},
    "server": {"derive"},
    "testkit": {"client_core", "replay", "server"},
    "dem_convert": {"core", "proto", "replay"},
    "radovid": {"client_core", "core", "proto"},
}
LEGACY_DEV = {
    "e2e": {"client_core", "core", "proto", "replay", "testkit"},
    "gym": {"client_core", "server"},
    "lua": {"client_core", "server", "testkit"},
    "server": {"client_core", "replay"},
    "dem_convert": {"client_core", "replay"},
    "radovid": {"client_core", "core", "replay"},
}
CLIENT_DRIVERS = {"getrandom", "rustls", "tungstenite", "webpki-roots", "js-sys", "wasm-bindgen", "web-sys"}
FORBIDDEN = {
    "wire": {"core", "world", "client", "replay", "server"},
    "replay": {"world", "wire", "client", "server"},
    "core": {"world", "wire", "server", "client", "bot", "gym", "lua", "replay", "testkit"},
    "world": {"wire", "server", "client", "bot", "replay", "testkit"},
    "client": {"world", "server"},
    "client_core": {"world", "server"},
    "gym": {"wire", "lua"},
    "testkit": {"wire", "client", "bot", "gym"},
}


def declarations(package: dict) -> list[str]:
    name = package["name"]
    root = name.removeprefix("dotaoss_")
    if root not in NORMAL and root not in LEGACY:
        return [f"{name}: unknown workspace member"]
    allowed = {
        "normal": NORMAL.get(root, set()) | LEGACY.get(root, set()),
        "dev": DEV.get(root, set()) | LEGACY_DEV.get(root, set()) | {"dev_features"},
        "build": set(),
    }
    problems = []
    for edge in package["dependencies"]:
        kind = edge["kind"] or "normal"
        dep = edge["name"]
        if dep.startswith("dotaoss_"):
            if not re.fullmatch(r"=\d+\.\d+\.\d+(-[\w.-]+)?", edge["req"]):
                problems.append(f"{name} -> {dep} requires an exact version")
            if edge["uses_default_features"]:
                problems.append(f"{name} -> {dep} enables default features")
            if dep[5:] not in allowed[kind]:
                problems.append(f"{name} {kind} -> {dep}")
        elif kind == "normal":
            if (root == "proto" and dep not in {"serde", "postcard"}
                    or root == "client" and dep in CLIENT_DRIVERS):
                problems.append(f"{name} normal -> {dep}")
        if dep == "dotaoss_proto" and root not in {"core", "world"}:
            alias = edge.get("rename") or dep
            forwarded = {f"{alias}/mint", f"{alias}?/mint"}
            if "mint" in edge["features"] or any(forwarded.intersection(f) for f in package["features"].values()):
                problems.append(f"{name} requests proto/mint")
    return problems


def violations(root: str, features: set[str], packages: set[str]) -> set[str]:
    banned = {"dotaoss_" + name for name in FORBIDDEN.get(root, ())}
    banned.update({"dotaoss_dev_features", "dotaoss_scenarios", "dotaoss_scenario"})
    if root != "testkit":
        banned.add("dotaoss_testkit")
    legacy_root = LEGACY.get(root, ())
    client_core_pulls_wire = "wire" in LEGACY.get("client_core", ())
    if "dotaoss_client" in banned and "client_core" not in legacy_root:
        banned.add("dotaoss_client")
    if "dotaoss_wire" in banned and (
        root == "testkit" and ("server" in legacy_root or client_core_pulls_wire and "client_core" in legacy_root)
        or root == "gym" and "simulation" in features and ("server" in legacy_root or client_core_pulls_wire and "client_core" in legacy_root)
    ):
        banned.discard("dotaoss_wire")
    if root == "core":
        banned.update({"tokio", "mio", "socket2"})
    if root == "world":
        banned.update({"tokio", "getrandom"})
    if root in {"client", "client_core"} and "transport" not in features:
        banned.update({"tokio", "web-sys"})
        if root == "client" or not client_core_pulls_wire:
            banned.add("dotaoss_wire")
        if root == "client":
            banned.add("getrandom")
    if root == "bot" and "play" not in features:
        banned.update({"dotaoss_world", "dotaoss_server", "dotaoss_gym"})
        if not (client_core_pulls_wire and "client_core" in legacy_root):
            banned.add("dotaoss_wire")
    if root == "lua" and not features.intersection({"cli", "local-arena"}):
        banned.update({"dotaoss_world", "dotaoss_server", "dotaoss_gym"})
        if not (client_core_pulls_wire and "client_core" in legacy_root):
            banned.add("dotaoss_wire")
    if root == "gym" and "simulation" not in features:
        banned.update({"dotaoss_replay", "dotaoss_server"})
    bad = packages & banned
    if root in {"client", "client_core"} and "transport" not in features:
        bad.update(f"{f} requires transport" for f in features & {"tokio", "web", "websocket"})
    return bad


def configurations(package: dict, target: str | None):
    # Default production invocation, then the full supported power set without defaults.
    yield []
    excluded = {"default", "web"} if not target else {"default", "tokio", "websocket", "writer", "write", "native", "local-arena", "play", "cli"}
    names = sorted(package["features"].keys() - excluded)
    if len(names) > 8:
        raise ValueError(f"{package['name']}: define a bounded feature matrix")
    if not names and "default" not in package["features"]:
        return
    for size in range(len(names) + 1):
        for enabled in combinations(names, size):
            yield ["--no-default-features"] + (["--features", ",".join(enabled)] if enabled else [])


def cargo(*args: str) -> str:
    return subprocess.check_output(["cargo", *args, "--locked", "--offline"], cwd=ROOT, text=True, timeout=60)


def check() -> list[str]:
    packages = json.loads(cargo("metadata", "--format-version", "1", "--no-deps"))["packages"]
    problems = []
    for package in packages:
        problems.extend(declarations(package))
        name = package["name"]
        root = name.removeprefix("dotaoss_")
        if root in {"dev_features", "e2e", "scenario"}:
            continue
        for target in ([None, WEB] if root in BROWSER else [None]):
            platform = ["--target", target] if target else []
            for args in configurations(package, target):
                tree = cargo("tree", "--edges", "normal", "--prefix", "none", "--format", "{p}\t{f}",
                             "-p", name, *platform, *args).splitlines()
                if not tree or tree[0].split()[0] != name:
                    raise ValueError(f"{name}: no root in Cargo tree")
                features = set(tree[0].split("\t")[1].split(","))
                dependencies = {line.split()[0] for line in tree[1:] if line}
                for bad in sorted(violations(root, features, dependencies)):
                    problems.append(f"{name} {target or 'native'} {' '.join(args) or 'default'}: {bad}")
    return problems


if __name__ == "__main__":
    try:
        errors = check()
    except (ValueError, OSError, subprocess.SubprocessError) as error:
        sys.exit(f"crate graph: {error}")
    if errors:
        sys.exit("crate graph:\n" + "\n".join(errors))
    print("crate graph: ok")
