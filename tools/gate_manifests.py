"""What cargo says of the crates of this repository, read from their manifests: `tools/gate pregate` plans in less time than cargo
takes to answer once. tools/test_gate_manifests.py holds both against each other. The other tiers ask cargo itself.
"""

import functools
from pathlib import Path
import tomllib

ROOT = Path(__file__).resolve().parents[1]
DEPENDENCIES = ("dependencies", "dev-dependencies", "build-dependencies")
FOLDERS = {"bin": "src/bin", "test": "tests", "example": "examples", "bench": "benches"}


@functools.cache
def read(manifest: Path) -> dict:
    return tomllib.loads(manifest.read_text())


@functools.cache
def metadata(manifest: str | None) -> dict:
    """The part of `cargo metadata --no-deps` that tools/test_groups.py reads, for the workspace or for a manifest outside it."""
    top = ROOT / (manifest or "Cargo.toml")
    workspace = read(top).get("workspace", {})
    named = workspace.get("members", ["."] if manifest else [])
    found = {folder for each in named for folder in ([top.parent] if each == "." else top.parent.glob(each)) if (folder / "Cargo.toml").is_file()}
    # A member that is named and not only matched is one all the same.
    left_out = {folder for folder in found if any(folder.is_relative_to(top.parent / each) for each in workspace.get("exclude", ()))
                and not any(folder.is_relative_to(top.parent / each) for each in named if each != ".")}
    members = sorted(folder / "Cargo.toml" for folder in found - left_out)
    return {"workspace_root": str(top.parent), "packages": [package(member, top) for member in members]}


def package(manifest: Path, top: Path) -> dict:
    table = read(manifest)
    dependencies = [each for part in (table, *table.get("target", {}).values()) for kind in DEPENDENCIES for each in part.get(kind, {}).items()]
    optional = {name for name, spec in dependencies if isinstance(spec, dict) and spec.get("optional")}
    features = dict(table.get("features", {}))
    hidden = {word.removeprefix("dep:") for words in features.values() for word in words if word.startswith("dep:")}
    features |= {name: [f"dep:{name}"] for name in optional - hidden}
    return {
        "name": table["package"]["name"],
        "manifest_path": str(manifest),
        "features": features,
        "dependencies": [dependency(name, spec, top) for name, spec in dependencies],
        "targets": targets(manifest.parent, table),
    }


def dependency(name: str, spec: dict | str, top: Path) -> dict:
    """The crate that a dependency is, which may have another name here, and where its source lies, if it names a place: itself or
    through the workspace."""
    if isinstance(spec, dict) and spec.get("workspace"):
        spec = read(top)["workspace"]["dependencies"][name]
    table = spec if isinstance(spec, dict) else {}
    return {"name": table.get("package", name), "path": table.get("path")}


def targets(directory: Path, table: dict) -> list[dict]:
    """The targets a manifest names, and those that cargo finds by where their files lie."""
    name = table["package"]["name"]
    found = []
    library = table.get("lib", {})
    if library or (directory / "src/lib.rs").is_file():
        found.append(target("lib", library.get("name", name.replace("-", "_")), directory / library.get("path", "src/lib.rs"), library))
    for kind, folder in FOLDERS.items():
        files = {}
        if table["package"].get(f"auto{kind}{'es' if kind == 'bench' else 's'}", True):
            files = {file.stem: file for file in (directory / folder).glob("*.rs")} | {file.parent.name: file for file in (directory / folder).glob("*/main.rs")}
            if kind == "bin" and (directory / "src/main.rs").is_file():
                files[name] = directory / "src/main.rs"
        named = {each["name"]: each for each in table.get(kind, [])}
        placed = {(directory / each["path"]).resolve() for each in named.values() if "path" in each}
        for each in sorted(set(files) | set(named)):
            if each not in named and files[each].resolve() in placed:
                continue  # the manifest gives this file another name
            own = named.get(each, {})
            found.append(target(kind, each, directory / own["path"] if "path" in own else files[each], own))
    return found


def target(kind: str, name: str, source: Path, table: dict) -> dict:
    tested = table.get("test", kind in ("lib", "bin", "test"))
    return {"kind": [kind], "name": name, "src_path": str(source), "test": tested, "doctest": kind == "lib" and table.get("doctest", True),
            "required-features": table.get("required-features", [])}


def features(name: str, manifest: str | None, wanted: tuple[str, ...]) -> tuple[str, ...]:
    """The features of a crate that `wanted` and its default ones turn on."""
    table = next(each["features"] for each in metadata(manifest)["packages"] if each["name"] == name)
    on, todo = set(), ["default", *wanted]
    while todo:
        feature = todo.pop()
        if feature in table and feature not in on:
            on.add(feature)
            todo += table[feature]
    return tuple(sorted(on - {"default"}))
