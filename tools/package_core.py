#!/usr/bin/env python3
"""Prepare dotaoss_core sources with the exact generated output of a workspace build."""

import argparse
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import tomllib

ROOT = Path(__file__).resolve().parents[1]


def manifest(tree: Path) -> str:
    """Resolve inherited package fields and pin the matching protocol for distribution."""
    workspace = tomllib.loads((tree / "Cargo.toml").read_text())["workspace"]
    core = tomllib.loads((tree / "crates/dotaoss_core/Cargo.toml").read_text())
    proto = tomllib.loads((tree / "crates/dotaoss_proto/Cargo.toml").read_text())
    lines = ["[package]"]
    for name, value in core["package"].items():
        if name == "readme":
            continue
        if value == {"workspace": True}:
            value = workspace["package"][name]
        lines.append(f"{name} = {json.dumps(value)}")
    lines.append("[dependencies]")
    for name, value in core["dependencies"].items():
        if name == "dotaoss_proto":
            version = proto["package"]["version"]
            if version == {"workspace": True}:
                version = workspace["package"]["version"]
            lines.append(f'{name} = {{ version = "={version}", default-features = false }}')
        elif isinstance(value, str):
            lines.append(f"{name} = {json.dumps(value)}")
        else:
            raise ValueError(f"review new core dependency {name} for publication")
    sha2 = workspace["dependencies"]["sha2"]["version"]
    lines.extend(["[build-dependencies]", f'sha2 = {{ version = "{sha2}", default-features = false }}'])
    return "\n".join(lines) + "\n"


def prepare(tree: Path, output: Path, destination: Path) -> None:
    """Check every input including the world before exporting the generated Rust."""
    core = tree / "crates/dotaoss_core"
    generated = {}
    world = False
    for row in (output / "rules-package.txt").read_text().splitlines():
        expected, name = row.split(" ", 1)
        relative = Path(name)
        if relative.is_absolute() or ".." in relative.parts:
            raise ValueError(f"invalid rules path: {name}")
        if relative.parent == Path("generated") and relative.suffix == ".rs":
            source = output / relative.name
            generated[name] = source
        else:
            source = tree / relative
            world |= name.startswith("crates/dotaoss_server/src/game/")
        with source.open("rb") as stream:
            if hashlib.file_digest(stream, "sha256").hexdigest() != expected:
                raise ValueError(f"stale rules input: {name}")
    if not world or "generated/rules_identity.rs" not in generated:
        raise ValueError("missing world contribution or rules identity")
    destination.mkdir()
    for directory in ("src", "data"):
        shutil.copytree(core / directory, destination / directory)
    (destination / "Cargo.toml").write_text(manifest(tree))
    shutil.copyfile(Path(__file__).with_name("packaged_core.rs"), destination / "build.rs")
    (destination / "generated").mkdir()
    for name, source in generated.items():
        shutil.copyfile(source, destination / name)
    with (destination / "rules-package.txt").open("w") as ledger:
        for path in sorted(destination.rglob("*")):
            if path.is_file() and path != Path(ledger.name) and path.name != "Cargo.toml":
                with path.open("rb") as stream:
                    digest = hashlib.file_digest(stream, "sha256").hexdigest()
                print(digest, path.relative_to(destination).as_posix(), file=ledger)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("destination", type=Path, help="new directory for the prepared crate")
    args = parser.parse_args()
    output = subprocess.check_output(["cargo", "check", "--offline", "--locked", "-p", "dotaoss_core",
                                      "--message-format=json-render-diagnostics"], cwd=ROOT, text=True)
    [directory] = [Path(row["out_dir"]) for row in map(json.loads, output.splitlines())
                   if row["reason"] == "build-script-executed" and "dotaoss_core" in row["package_id"]]
    prepare(ROOT, directory, args.destination)


if __name__ == "__main__":
    main()
