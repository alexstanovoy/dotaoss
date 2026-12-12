#!/usr/bin/env python3
"""Replay checked-in regressions and run deterministic, bounded libFuzzer smoke jobs."""

import json
from pathlib import Path
import subprocess
import sys
import tomllib


def exercise(target: Path, root: Path) -> None:
    artifacts = root / "artifacts" / target.name
    artifacts.mkdir(parents=True, exist_ok=True)
    command = [str(target), "-seed=1", "-timeout=30", "-rss_limit_mb=2048", f"-artifact_prefix={artifacts}/"]
    seeds = sorted(p for p in (root / "seeds" / target.name).glob("*") if p.is_file())
    if seeds:
        subprocess.run([*command, *seeds], cwd=root, timeout=120, check=True)
    # No corpus directory means libFuzzer never rewrites a developer's corpus.
    subprocess.run([*command, "-runs=32"], cwd=root, timeout=120, check=True)


def smoke(manifest: Path) -> None:
    root = manifest.parent
    targets = {entry["name"] for entry in tomllib.loads(manifest.read_text())["bin"]}
    files = {path.stem for path in (root / "fuzz_targets").glob("*.rs")}
    if not targets or targets != files:
        sys.exit(f"{manifest}: fuzz target declarations differ from sources: {sorted(files ^ targets)}")
    result = subprocess.run(["cargo", "build", "--manifest-path", str(manifest), "--locked",
                             "--release", "--bins", "--message-format=json-render-diagnostics"],
                            check=True, text=True, stdout=subprocess.PIPE)
    for row in result.stdout.splitlines():
        message = json.loads(row)
        if message["reason"] == "compiler-artifact" and message["executable"]:
            name = message["target"]["name"]
            if name in targets:
                exercise(Path(message["executable"]), root)
                targets.remove(name)
    if targets:
        sys.exit(f"{manifest}: missing fuzz executables: {sorted(targets)}")


if __name__ == "__main__":
    smoke(Path(sys.argv[1]).resolve())
