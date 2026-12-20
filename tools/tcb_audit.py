#!/usr/bin/env python3
"""Audit `unsafe` usage across `dotaoss_server`'s normal dependency closure.

Resolves the normal (runtime) dependency graph of `dotaoss_server` via
`cargo metadata --locked --offline`, counts `unsafe` tokens outside comments
and string/char literals in each crate's `src/**/*.rs`, and checks:
  1. Workspace crates in the closure contain zero `unsafe` tokens.
  2. Every external crate with `unsafe` tokens is listed in `tools/tcb.toml`
     at its exact `<name>@<version>` and does not exceed its reviewed count.

If no external registry sources are unpacked on disk (for example in a bare
checkout before `cargo fetch`), the audit skips cleanly with a clear message.
Otherwise any unlisted unsafe-bearing crate, unreviewed version bump with
`unsafe`, or growth past the reviewed baseline fails loudly.
"""

from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tomllib

ROOT = Path(__file__).resolve().parents[1]
DEFAULT_BASELINE = Path(__file__).resolve().parent / "tcb.toml"
TOKEN_RE = re.compile(
    r"//[^\n]*"
    r"|/\*"
    r'|(?<![A-Za-z0-9_])(?:b|c)?r(#*)"[\s\S]*?"\1'
    r'|"(?:\\[\s\S]|[^"\\])*"'
    r"|'(?:\\(?:x[0-9a-fA-F]{2}|u\{[0-9a-fA-F_]+\}|.)|[^'\\])'"
    r"|\bunsafe\b"
)
BLOCK_COMMENT_RE = re.compile(r"/\*|\*/")


def count_unsafe_tokens(source: str) -> int:
    """Count `unsafe` keyword tokens outside Rust comments and string/char literals."""
    if "unsafe" not in source:
        return 0
    count = 0
    pos = 0
    length = len(source)
    while pos < length:
        match = TOKEN_RE.search(source, pos)
        if match is None:
            break
        token = match.group(0)
        pos = match.end()
        if token == "unsafe":
            count += 1
        elif token == "/*":
            depth = 1
            while depth > 0 and pos < length:
                nested = BLOCK_COMMENT_RE.search(source, pos)
                if nested is None:
                    pos = length
                    break
                pos = nested.end()
                depth += 1 if nested.group(0) == "/*" else -1
    return count


def count_unsafe_in_crate(crate_dir: Path, target_src_paths: list[Path] | None = None) -> int:
    """Count `unsafe` tokens across a crate's `src/**/*.rs` (or target source files)."""
    src_dir = crate_dir / "src"
    files: list[Path] = []
    if src_dir.is_dir():
        files = sorted(src_dir.rglob("*.rs"))
    elif target_src_paths:
        files = sorted({p for p in target_src_paths if p.is_file()})
    total = 0
    for path in files:
        text = path.read_text(encoding="utf-8", errors="replace")
        total += count_unsafe_tokens(text)
    return total


def candidate_registry_roots(env: dict[str, str] | None = None) -> list[Path]:
    """Return existing Cargo registry `src/*` roots from `CARGO_HOME` and `~/.cargo`."""
    env_map = os.environ if env is None else env
    cargo_homes: list[Path] = []
    if env_map.get("CARGO_HOME"):
        cargo_homes.append(Path(env_map["CARGO_HOME"]))
    home_cargo = Path.home() / ".cargo"
    if home_cargo not in cargo_homes:
        cargo_homes.append(home_cargo)
    roots: list[Path] = []
    for home in cargo_homes:
        reg_src = home / "registry" / "src"
        if reg_src.is_dir():
            for child in sorted(reg_src.iterdir()):
                if child.is_dir() and child not in roots:
                    roots.append(child)
    return roots


def resolve_crate_dir(pkg: dict, registry_roots: list[Path]) -> Path | None:
    """Locate the unpacked source directory for a Cargo metadata package."""
    manifest_dir = Path(pkg["manifest_path"]).parent
    if manifest_dir.is_dir():
        return manifest_dir
    if pkg.get("source") is None:
        return None
    dirname = f"{pkg['name']}-{pkg['version']}"
    for root in registry_roots:
        candidate = root / dirname
        if candidate.is_dir():
            return candidate
    return None


def normal_closure(metadata: dict, root_crate: str) -> list[dict]:
    """Return all packages in `root_crate`'s normal (runtime) dependency closure."""
    packages = {pkg["id"]: pkg for pkg in metadata["packages"]}
    nodes = {node["id"]: node for node in metadata["resolve"]["nodes"]}
    root_ids = [pkg["id"] for pkg in metadata["packages"] if pkg["name"] == root_crate]
    if not root_ids:
        raise ValueError(f"root crate {root_crate!r} not found in cargo metadata")
    visited: set[str] = set()
    stack = [root_ids[0]]
    while stack:
        current = stack.pop()
        if current in visited:
            continue
        visited.add(current)
        for dep in nodes[current]["deps"]:
            # `kind is None` selects normal (runtime) dependencies only.
            if any(dk.get("kind") is None for dk in dep.get("dep_kinds", [])):
                stack.append(dep["pkg"])
    return sorted(
        (packages[pid] for pid in visited),
        key=lambda pkg: (pkg["name"], pkg["version"]),
    )


def load_metadata(manifest_path: Path) -> dict:
    """Invoke `cargo metadata --locked --offline` for `manifest_path`."""
    output = subprocess.check_output(
        [
            "cargo",
            "metadata",
            "--manifest-path",
            str(manifest_path),
            "--locked",
            "--offline",
            "--format-version",
            "1",
        ],
        text=True,
    )
    return json.loads(output)


def audit_closure(
    metadata: dict,
    baseline: dict,
    registry_roots: list[Path] | None = None,
) -> tuple[int, str]:
    """Audit `metadata` against parsed `baseline` TOML. Returns `(exit_code, report)`."""
    root_crate = baseline.get("root", "dotaoss_server")
    allowed: dict[str, int] = dict(baseline.get("crates", {}))
    roots = candidate_registry_roots() if registry_roots is None else registry_roots

    closure = normal_closure(metadata, root_crate)
    workspace_pkgs = [pkg for pkg in closure if pkg.get("source") is None]
    external_pkgs = [pkg for pkg in closure if pkg.get("source") is not None]

    failures: list[str] = []

    # 1. Workspace crates in the server closure must stay 100% safe Rust.
    for pkg in workspace_pkgs:
        crate_dir = resolve_crate_dir(pkg, roots)
        if crate_dir is None:
            failures.append(f"workspace crate {pkg['name']} source directory missing: {pkg['manifest_path']}")
            continue
        count = count_unsafe_in_crate(crate_dir)
        if count > 0:
            failures.append(
                f"workspace crate {pkg['name']} has {count} unsafe tokens (expected 0)"
            )

    # 2. External registry crates in the server closure.
    unpacked = 0
    missing_external = 0
    unsafe_crates = 0
    for pkg in external_pkgs:
        crate_dir = resolve_crate_dir(pkg, roots)
        if crate_dir is None:
            missing_external += 1
            continue
        unpacked += 1
        target_paths = [
            Path(t["src_path"])
            for t in pkg.get("targets", [])
            if any(
                k in ("lib", "proc-macro", "rlib", "cdylib", "staticlib", "dylib")
                for k in t.get("kind", [])
            )
        ]
        count = count_unsafe_in_crate(crate_dir, target_paths)
        key = f"{pkg['name']}@{pkg['version']}"
        if count > 0:
            unsafe_crates += 1
            if key not in allowed:
                failures.append(
                    f"unreviewed unsafe-bearing crate {key}: {count} unsafe tokens "
                    f"(not listed in tools/tcb.toml)"
                )
            elif count > allowed[key]:
                failures.append(
                    f"unsafe token growth in {key}: {count} > baseline {allowed[key]}"
                )

    if external_pkgs and unpacked == 0:
        if failures:
            return 1, "tcb_audit: FAILED\n" + "\n".join(f"  - {item}" for item in failures)
        return (
            0,
            f"tcb_audit: skipped (0/{len(external_pkgs)} external registry crate sources unpacked; "
            f"run `cargo fetch --locked` to populate registry)",
        )

    if failures:
        lines = [
            f"tcb_audit: FAILED ({len(failures)} violation(s) across {root_crate} closure):",
            *(f"  - {item}" for item in failures),
        ]
        return 1, "\n".join(lines)

    note = f", {missing_external} non-local external not unpacked" if missing_external else ""
    return (
        0,
        f"tcb_audit: ok ({root_crate}: {len(workspace_pkgs)} workspace crates with 0 unsafe, "
        f"{unpacked}/{len(external_pkgs)} external crates audited, "
        f"{unsafe_crates} unsafe-bearing within baseline{note})",
    )


def render_baseline(metadata: dict, root_crate: str, registry_roots: list[Path] | None = None) -> str:
    """Generate a deterministic `tools/tcb.toml` baseline from current unpacked sources."""
    roots = candidate_registry_roots() if registry_roots is None else registry_roots
    closure = normal_closure(metadata, root_crate)
    entries: list[tuple[str, int]] = []
    for pkg in closure:
        if pkg.get("source") is None:
            continue
        crate_dir = resolve_crate_dir(pkg, roots)
        if crate_dir is None:
            raise RuntimeError(
                f"cannot generate baseline: registry source not unpacked for "
                f"{pkg['name']}@{pkg['version']}"
            )
        count = count_unsafe_in_crate(crate_dir)
        if count > 0:
            entries.append((f"{pkg['name']}@{pkg['version']}", count))
    entries.sort()
    header = [
        "# Trusted Computing Base (TCB) unsafe-token baseline for `dotaoss_server`.",
        "# Checked by `tools/tcb_audit.py` (wired into `tools/gate.sh`).",
        "#",
        "# Each entry records the reviewed upper bound on `unsafe` keyword tokens",
        "# (outside comments and string/char literals) in `src/**/*.rs` for a crate",
        "# in `dotaoss_server`'s normal dependency closure. Any new unsafe-bearing",
        "# crate, unreviewed version bump with `unsafe`, or count growth fails the",
        "# audit. Workspace crates in the closure must stay at 0 `unsafe` tokens.",
        "",
        f'root = "{root_crate}"',
        "",
        "[crates]",
    ]
    body = [f'"{key}" = {count}' for key, count in entries]
    return "\n".join([*header, *body]) + "\n"


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--manifest-path",
        type=Path,
        default=ROOT / "Cargo.toml",
        help="Workspace Cargo.toml path (default: repo root)",
    )
    parser.add_argument(
        "--baseline",
        type=Path,
        default=DEFAULT_BASELINE,
        help="Path to tcb.toml baseline (default: tools/tcb.toml)",
    )
    parser.add_argument(
        "--write-baseline",
        action="store_true",
        help="Regenerate tools/tcb.toml from current unpacked registry sources",
    )
    args = parser.parse_args(argv)

    metadata = load_metadata(args.manifest_path)
    if args.write_baseline:
        root_crate = "dotaoss_server"
        if args.baseline.is_file():
            root_crate = tomllib.loads(args.baseline.read_text(encoding="utf-8")).get(
                "root", root_crate
            )
        content = render_baseline(metadata, root_crate)
        args.baseline.write_text(content, encoding="utf-8")
        print(f"tcb_audit: wrote baseline to {args.baseline}")
        return 0

    baseline = tomllib.loads(args.baseline.read_text(encoding="utf-8"))
    code, report = audit_closure(metadata, baseline)
    stream = sys.stderr if code != 0 else sys.stdout
    print(report, file=stream)
    return code


if __name__ == "__main__":
    raise SystemExit(main())
