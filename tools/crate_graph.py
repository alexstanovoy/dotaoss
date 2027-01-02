#!/usr/bin/env python3
"""Check declared workspace edges, then Cargo's normal graph for every shipped feature set."""

from concurrent.futures import ThreadPoolExecutor
from itertools import combinations
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tomllib

ROOT = Path(__file__).resolve().parents[1]
PREFIX = "dotaoss_"
WEB = "wasm32-unknown-unknown"
KITS = tuple(f"kit{i:02d}" for i in range(1, 11))
KIT_SET = frozenset(KITS)
BROWSER = {"proto", "data", "bridge", "core", "sim", *KITS, "world", "client_sdk", "wire", "replay", "bot_sdk", "bot", "lua", "delta_stream"}
EMPTY_DEFAULT = {"proto", "data", "bridge", "core", "sim", *KITS, "world", "wire", "replay", "client_sdk", "bot_sdk", "bot", "lua", "testkit", "delta_stream"}
NORMAL = {
    "proto": set(),
    "data": {"proto"},
    "bridge": {"data", "proto"},
    "wire": {"proto"},
    "core": {"data", "proto"},
    "derive": set(),
    "sim": {"core", "proto", "derive"},
    **{kit: {"core", "data", "derive", "proto", "sim"} for kit in KITS},
    "world": {"core", "proto", "sim", *KITS},
    "replay": {"proto", "core"},
    "server": {"proto", "core", "wire", "world", "replay"},
    "client_sdk": {"core", "proto", "wire", "replay"},
    "bot_sdk": {"client_sdk", "core", "proto", "replay"},
    "bot": {"bot_sdk", "client_sdk", "core", "proto"},
    "lua": {"bot", "bot_sdk", "client_sdk", "core", "proto"},
    # `gym` depends optionally on `replay` solely for in-memory `replay::meta` recording
    # (no file/stream I/O; `zstd` and `ruzstd` remain unconditionally banned below).
    "gym": {"bot_sdk", "client_sdk", "core", "world", "proto", "replay"},
    "arena": {"bot_sdk", "client_sdk", "core", "gym", "lua", "proto", "world"},
    "dem_convert": {"bridge", "core", "proto", "replay"},
    "testkit": {"bridge", "sim", "core", "proto", "client_sdk", "replay", "server", "wire"},
    "scenarios": {"core", "proto", "testkit", "world"},
    "dev_features": set(),
    # It knows nothing of the game, so that anything that sends states can use it.
    "delta_stream": set(),
}
OPTIONAL_NORMAL = {
    "bot_sdk": {"replay"},
    "client_sdk": {"replay", "wire"},
    "gym": {"bot_sdk", "client_sdk", "core", "replay", "world"},
    "server": {"replay", "wire"},
    "testkit": {"client_sdk", "replay", "server", "wire"},
}
DEV = {
    "bot_sdk": {"client_sdk", "replay", "world"},
    "bot": {"bot_sdk", "client_sdk", "replay", "server", "world"},
    "dem_convert": {"client_sdk", "replay"},
    "gym": {"bot", "client_sdk"},
    "lua": {"client_sdk", "gym", "server", "testkit", "world"},
    "scenarios": {"bot_sdk", "client_sdk", "replay"},
    "server": {"bot_sdk", "client_sdk", "replay", "wire"},
    "testkit": {"world"},
    "world": {"bot_sdk", "client_sdk"},
}
CLIENT_DRIVERS = {"socket2", "mio", "getrandom", "rustls", "tungstenite", "quinn", "webpki-roots", "js-sys", "wasm-bindgen", "web-sys"}
FORBIDDEN = {
    "data": {"bridge", "core", "sim", *KITS, "world", "wire", "server", "client_sdk", "bot", "bot_sdk", "gym", "lua", "arena", "replay", "testkit", "dem_convert"},
    "bridge": {"core", "sim", *KITS, "world", "wire", "server", "client_sdk", "bot", "bot_sdk", "gym", "lua", "arena", "replay", "testkit", "dem_convert"},
    "wire": {"data", "bridge", "core", "sim", *KITS, "world", "client_sdk", "replay", "server"},
    "replay": {"bridge", "sim", *KITS, "world", "wire", "client_sdk", "server"},
    "core": {"bridge", "sim", *KITS, "world", "wire", "server", "client_sdk", "bot", "bot_sdk", "gym", "lua", "arena", "replay", "testkit"},
    "sim": {"bridge", "world", *KITS, "wire", "server", "client_sdk", "bot", "bot_sdk", "replay", "testkit"},
    **{kit: {"bridge", "world", *(KIT_SET - {kit}), "wire", "server", "client_sdk", "bot", "bot_sdk", "replay", "testkit"} for kit in KITS},
    "world": {"bridge", "wire", "server", "client_sdk", "bot", "bot_sdk", "replay", "testkit"},
    "client_sdk": {"sim", *KITS, "world", "server"},
    "bot_sdk": {"bot", "lua", "gym", "arena", "sim", *KITS, "world", "server"},
    "bot": {"lua", "gym", "arena", "sim", *KITS, "world", "server"},
    "gym": {"wire", "server", "lua", "arena", "bot"},
    "arena": {"server"},
    "testkit": {"bot", "bot_sdk", "gym", "arena"},
    "delta_stream": NORMAL.keys() - {"delta_stream"},
}


FORBIDDEN_WORLD_FEATURES = ("unstable", "test-support")


def declarations(package: dict) -> list[str]:
    name = package["name"]
    if not name.startswith(PREFIX):
        return [f"{name}: unknown workspace member"]
    root = name.removeprefix(PREFIX)
    if root not in NORMAL:
        return [f"{name}: unknown workspace member"]
    allowed = {
        "normal": NORMAL.get(root, set()),
        "dev": DEV.get(root, set()) | {"dev_features"},
        "build": set(),
    }
    problems = []
    if root in EMPTY_DEFAULT and package["features"].get("default"):
        problems.append(f"{name} must keep default = []")
    normal_aliases = {
        edge.get("rename") or edge["name"]
        for edge in package["dependencies"]
        if (edge["kind"] or "normal") == "normal"
    }
    dev_only = {
        edge.get("rename") or edge["name"]
        for edge in package["dependencies"]
        if edge["kind"] == "dev"
    } - normal_aliases
    own_features = set(package["features"])
    for feature, items in sorted(package["features"].items()):
        for item in items:
            if item.startswith("dep:") or "/" in item:
                target = item.removeprefix("dep:").split("/", 1)[0].removesuffix("?")
            elif item not in own_features:
                target = item
            else:
                continue
            if target in dev_only:
                problems.append(f"{name} feature {feature} enables dev-only dependency {target}")
    for edge in package["dependencies"]:
        kind = edge["kind"] or "normal"
        dep = edge["name"]
        if dep.startswith(PREFIX):
            if not re.fullmatch(r"=\d+\.\d+\.\d+(-[\w.-]+)?", edge["req"]):
                problems.append(f"{name} -> {dep} requires an exact version")
            alias = edge.get("rename") or dep
            forwarded_default = {f"{alias}/default", f"{alias}?/default"}
            if (
                edge["uses_default_features"]
                or "default" in edge["features"]
                or any(forwarded_default.intersection(f) for f in package["features"].values())
            ):
                problems.append(f"{name} -> {dep} enables default features")
            if dep in {PREFIX + "world", PREFIX + "sim"}:
                for forbidden in FORBIDDEN_WORLD_FEATURES:
                    forwarded = {f"{alias}/{forbidden}", f"{alias}?/{forbidden}"}
                    # `dotaoss_world` is the thin facade whose matching raw-ECS feature forwards `dotaoss_sim/{forbidden}`
                    # for external harnesses; no workspace crate may enable it directly or under any other feature.
                    disallowed_forward = any(
                        forwarded.intersection(items)
                        for feat, items in package["features"].items()
                        if not (root == "world" and dep == PREFIX + "sim" and feat == forbidden)
                    )
                    if forbidden in edge["features"] or disallowed_forward:
                        problems.append(f"{name} -> {dep} enables forbidden {forbidden} feature")
            if dep.removeprefix(PREFIX) not in allowed[kind]:
                problems.append(f"{name} {kind} -> {dep}")
            elif (
                kind == "normal"
                and dep.removeprefix(PREFIX) in OPTIONAL_NORMAL.get(root, ())
                and not edge.get("optional")
            ):
                problems.append(f"{name} normal -> {dep} must be optional")
        elif kind == "normal":
            if (root == "proto" and dep not in {"serde", "postcard"}
                    or root == "client_sdk" and dep in CLIENT_DRIVERS):
                problems.append(f"{name} normal -> {dep}")
    return problems


def violations(root: str, features: set[str], packages: set[str]) -> set[str]:
    banned = {PREFIX + name for name in FORBIDDEN.get(root, ())}
    banned.update({PREFIX + "dev_features", PREFIX + "scenarios"})
    if root not in {"server", "testkit", "lua", "dem_convert", "bot_sdk", "bot", "arena"}:
        banned.add("tracing-subscriber")
    if root != "testkit":
        banned.add(PREFIX + "testkit")
    if root == "wire":
        if not features.intersection({"server", "tokio"}):
            banned.update({"socket2", "tokio", "mio"})
        if not features.intersection({"server", "websocket"}):
            banned.update({"getrandom", "tungstenite"})
        if "web" not in features:
            banned.add("web-sys")
    if root in {"data", "bridge", "core"}:
        banned.update({"tokio", "mio", "socket2", "getrandom"})
    if root == "replay":
        banned.update({"tokio", "socket2", "getrandom"})
    if root in {"sim", *KITS, "world"}:
        banned.update({"tokio", "socket2", "getrandom"})
    if root == "client_sdk":
        if "transport" not in features and "web" not in features:
            banned.update({PREFIX + "wire", "socket2", "getrandom", "mio", "tokio", "web-sys", "miniz_oxide"})
        elif "transport" not in features:
            banned.update({"socket2", "getrandom", "mio", "tokio"})
        elif "web" not in features:
            banned.add("web-sys")
            if "tokio" not in features:
                banned.update({"socket2", "mio", "tokio"})
            if "websocket" not in features:
                banned.add("getrandom")
        if "replay" not in features:
            banned.update({PREFIX + "replay", "ruzstd"})
    if root == "bot_sdk":
        if not features.intersection({"play", "cli"}):
            banned.update({PREFIX + "sim", *(PREFIX + k for k in KITS), PREFIX + "world", PREFIX + "server", PREFIX + "gym", PREFIX + "wire", PREFIX + "replay", "socket2", "getrandom", "tokio", "ruzstd", "zstd"})
        if "cli" not in features:
            banned.add("tracing-subscriber")
    if root == "bot":
        if "cli" not in features:
            banned.update({PREFIX + "sim", *(PREFIX + k for k in KITS), PREFIX + "world", PREFIX + "server", PREFIX + "gym", PREFIX + "wire", PREFIX + "replay", "socket2", "getrandom", "tokio", "ruzstd", "zstd", "serde_json", "tracing-subscriber"})
    if root == "lua" and "native" not in features:
        banned.update({PREFIX + "sim", *(PREFIX + k for k in KITS), PREFIX + "world", PREFIX + "server", PREFIX + "gym", PREFIX + "wire", "heatel", "heatel_dota", "socket2", "getrandom", "tokio", "zstd", "tracing-subscriber"})
    if root == "gym":
        # `gym` uses `dotaoss_replay::meta` only; never pull replay stream codecs or networking.
        banned.update({"socket2", "getrandom", "tokio", "ruzstd", "zstd"})
        if "world" not in features:
            banned.update({PREFIX + "sim", *(PREFIX + k for k in KITS), PREFIX + "world", PREFIX + "client_sdk", PREFIX + "bot_sdk", PREFIX + "core", PREFIX + "replay"})
    if root == "testkit":
        if "parity" not in features:
            banned.add(PREFIX + "client_sdk")
            if "host" not in features:
                banned.update({PREFIX + "replay", "ruzstd"})
        if "host" not in features:
            banned.update({PREFIX + "world", *(PREFIX + k for k in KITS), PREFIX + "server", PREFIX + "wire", "socket2", "tokio", "mio", "getrandom", "tracing-subscriber"})
    if root == "dem_convert":
        if "cli" not in features:
            banned.update({"clap", "tracing-subscriber"})
        if "viewer" not in features:
            banned.update({"serde_json", "sha2", "clap", "tracing-subscriber"})
    if root == "delta_stream":
        banned.add("serde")
        if not features.intersection({"quic-client", "quic-server"}):
            banned.update({"tokio", "socket2", "mio", "getrandom", "quinn", "rustls", "ring"})
        if "quic-client" not in features:
            banned.add("webpki-roots")
        if "quic-server" not in features:
            banned.update({"rcgen", "time"})
        if "log" not in features:
            banned.add("ruzstd")
        if "log-write" not in features:
            banned.add("zstd")
        if "web" not in features:
            banned.update({"js-sys", "wasm-bindgen"})
    bad = packages & banned
    if root == "client_sdk" and "transport" not in features:
        bad.update(f"{f} requires transport" for f in features & {"tokio", "websocket"})
    return bad


def configurations(package: dict, target: str | None):
    # Default production invocation, then the full supported power set without defaults.
    yield []
    excluded = {"default", "web"} if not target else {"default", "server", "host", "tokio", "websocket", "writer", "log-write", "quic-client", "quic-server", "native", "play", "cli", "e2e"}
    names = sorted(package["features"].keys() - excluded)
    if len(names) > 8:
        raise ValueError(f"{package['name']}: define a bounded feature matrix")
    if not names and "default" not in package["features"]:
        return
    for size in range(len(names) + 1):
        for enabled in combinations(names, size):
            yield ["--no-default-features"] + (["--features", ",".join(enabled)] if enabled else [])


def cargo(*args: str) -> str:
    return subprocess.check_output(["cargo", *args, "--locked", "--offline"], cwd=ROOT, text=True, timeout=600)


def fuzz_unstable_violations(label: str, manifest: dict) -> list[str]:
    """Ensure standalone fuzz manifests never enable forbidden raw-ECS features on `dotaoss_world` or `dotaoss_sim`."""
    forbidden_pkgs = {PREFIX + "world", PREFIX + "sim"}
    dep_tables = []
    for section in ("dependencies", "dev-dependencies", "build-dependencies"):
        if isinstance(manifest.get(section), dict):
            dep_tables.append(manifest[section])
    for target_cfg in manifest.get("target", {}).values():
        if not isinstance(target_cfg, dict):
            continue
        for section in ("dependencies", "dev-dependencies", "build-dependencies"):
            if isinstance(target_cfg.get(section), dict):
                dep_tables.append(target_cfg[section])

    problems = []
    aliases: dict[str, str] = {}
    for table in dep_tables:
        for alias, spec in sorted(table.items()):
            if not isinstance(spec, dict):
                continue
            pkg = spec.get("package", alias)
            if pkg not in forbidden_pkgs:
                continue
            aliases[alias] = pkg
            for forbidden in FORBIDDEN_WORLD_FEATURES:
                if forbidden in spec.get("features", ()):
                    problems.append(f"{label} -> {pkg} enables forbidden {forbidden} feature")
    for alias, pkg in sorted(aliases.items()):
        for forbidden in FORBIDDEN_WORLD_FEATURES:
            forwarded = {f"{alias}/{forbidden}", f"{alias}?/{forbidden}"}
            for items in manifest.get("features", {}).values():
                if isinstance(items, list) and forwarded.intersection(items):
                    problems.append(f"{label} -> {pkg} enables forbidden {forbidden} feature")
                    break
    return problems


def check_fuzz_manifests(root: Path = ROOT) -> list[str]:
    problems = []
    candidates = [root / "fuzz" / "Cargo.toml", *sorted((root / "crates").glob("*/fuzz/Cargo.toml"))]
    for path in candidates:
        if not path.is_file():
            continue
        label = path.relative_to(root).as_posix()
        manifest = tomllib.loads(path.read_text(encoding="utf-8"))
        problems.extend(fuzz_unstable_violations(label, manifest))
    return problems


def check_shared_clippy_configs(root: Path = ROOT) -> list[str]:
    """Ensure `dotaoss_bot/clippy.toml` stays verbatim identical to `dotaoss_bot_sdk/clippy.toml`."""
    sdk = root / "crates" / "dotaoss_bot_sdk" / "clippy.toml"
    bot = root / "crates" / "dotaoss_bot" / "clippy.toml"
    if not sdk.is_file() or not bot.is_file():
        return ["missing clippy.toml for dotaoss_bot_sdk or dotaoss_bot"]
    if sdk.read_bytes() != bot.read_bytes():
        return ["crates/dotaoss_bot/clippy.toml must stay identical to crates/dotaoss_bot_sdk/clippy.toml"]
    return []


def check() -> list[str]:
    packages = json.loads(cargo("metadata", "--format-version", "1", "--no-deps"))["packages"]
    problems = []
    tree_jobs: list[tuple[str, str, str | None, list[str]]] = []
    for package in packages:
        problems.extend(declarations(package))
        name = package["name"]
        root = name.removeprefix(PREFIX)
        if root in {"dev_features", "scenarios"}:
            continue
        for target in ([None, WEB] if root in BROWSER else [None]):
            for args in configurations(package, target):
                tree_jobs.append((name, root, target, args))

    def eval_tree_job(job: tuple[str, str, str | None, list[str]]) -> list[str]:
        name, root, target, args = job
        platform = ["--target", target] if target else []
        tree = cargo("tree", "-q", "--edges", "normal", "--prefix", "none", "--format", "{p}\t{f}",
                     "-p", name, *platform, *args).splitlines()
        if not tree or tree[0].split()[0] != name:
            raise ValueError(f"{name}: no root in Cargo tree")
        features = set(filter(None, tree[0].split("\t")[1].split(",")))
        dependencies = {line.split()[0] for line in tree[1:] if line}
        return [
            f"{name} {target or 'native'} {' '.join(args) or 'default'}: {bad}"
            for bad in sorted(violations(root, features, dependencies))
        ]

    if tree_jobs:
        workers = min(len(tree_jobs), max(1, min(8, os.cpu_count() or 4)))
        with ThreadPoolExecutor(max_workers=workers) as pool:
            for job_problems in pool.map(eval_tree_job, tree_jobs):
                problems.extend(job_problems)
    problems.extend(check_fuzz_manifests())
    problems.extend(check_shared_clippy_configs())
    return problems


if __name__ == "__main__":
    try:
        errors = check()
    except (ValueError, OSError, subprocess.SubprocessError) as error:
        sys.exit(f"crate graph: {error}")
    if errors:
        sys.exit("crate graph:\n" + "\n".join(errors))
    print("crate graph: ok")
