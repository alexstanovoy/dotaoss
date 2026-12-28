"""That tools/gate_manifests.py reads from the manifests what cargo makes of them."""

import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

sys.dont_write_bytecode = True
import gate_manifests  # noqa: E402
import test_groups  # noqa: E402


def targets(crate):
    """The targets with tests, as far as tools/test_groups.py looks at them."""
    library = {"lib", "rlib", "cdylib", "proc-macro"}
    return sorted(("lib" if library & set(each["kind"]) else each["kind"][0], each["name"], each["src_path"], each["test"], each["doctest"], tuple(each.get("required-features") or ()))
                  for each in crate.targets if each["kind"] != ["custom-build"])


class Manifests(unittest.TestCase):
    def test_the_crates_groups_and_routes_are_those_that_cargo_tells_of(self):
        (crates, *others), (asked, *of_cargo) = test_groups.load(gate_manifests.metadata, gate_manifests.features), test_groups.load()
        self.assertEqual(others, of_cargo)
        self.assertEqual(set(crates), set(asked))
        for name, crate in crates.items():
            with self.subTest(crate=name):
                self.assertEqual(targets(crate), targets(asked[name]))
                for each in ("directory", "manifest", "features", "all_features", "has_default", "dependents", "launchers", "harnessless", "benches", "profiles"):
                    self.assertEqual(getattr(crate, each), getattr(asked[name], each), each)
                self.assertEqual(test_groups.plain_build(crate, gate_manifests.features), test_groups.plain_build(asked[name]))

    def test_a_crate_that_the_workspace_leaves_out_is_none_of_it_and_a_dependency_has_the_name_of_its_crate(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory).resolve()
            self.write(root, "Cargo.toml", '''[workspace]
                resolver = "3"
                members = ["crates/*", "tools/kept"]
                exclude = ["crates/left_out", "tools"]
                [workspace.dependencies]
                shared = { package = "real_shared", path = "crates/shared" }''')
            self.crate(root, "crates/one", "one", '''[dependencies]
                shared = { workspace = true }
                alias = { package = "two", path = "../two" }''')
            for path, name in (("crates/shared", "real_shared"), ("crates/two", "two"), ("crates/left_out", "left_out"), ("crates/left_out_not", "left_out_not"), ("tools/kept", "kept")):
                self.crate(root, path, name)
            asked = json.loads(subprocess.run(["cargo", "metadata", "--no-deps", "--offline", "--format-version", "1", "--manifest-path", str(root / "Cargo.toml")],
                                              check=True, capture_output=True, text=True).stdout)
            read = gate_manifests.metadata(str(root / "Cargo.toml"))
            told, of_cargo = ({each["name"]: {(one["name"], bool(one.get("path"))) for one in each["dependencies"]} for each in found["packages"]} for found in (read, asked))
            self.assertEqual(told, of_cargo)
            self.assertEqual((set(told), told["one"]), ({"one", "two", "real_shared", "left_out_not", "kept"}, {("real_shared", True), ("two", True)}))

    def crate(self, root, path, name, more=""):
        self.write(root, f"{path}/Cargo.toml", f'[package]\nname = "{name}"\nversion = "0.0.0"\nedition = "2024"\n{more}')
        self.write(root, f"{path}/src/lib.rs", "")

    def write(self, root, path, text):
        (root / path).parent.mkdir(parents=True, exist_ok=True)
        (root / path).write_text(text)


if __name__ == "__main__":
    unittest.main()
