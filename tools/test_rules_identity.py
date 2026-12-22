"""Build real BUILD_ID consumers across independent branches and editorial changes."""

import contextlib
import fcntl
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[1]


class RulesIdentityBuildTests(unittest.TestCase):
    @contextlib.contextmanager
    def work_tree(self):
        scratch = ROOT / "temp"
        scratch.mkdir(exist_ok=True)
        lock_path = scratch / "rules_identity_work.lock"
        lock_file = lock_path.open("w")
        try:
            fcntl.flock(lock_file.fileno(), fcntl.LOCK_EX | fcntl.LOCK_NB)
            stable = scratch / "rules_identity_work"
            shutil.rmtree(stable, ignore_errors=True)
            stable.mkdir()
            try:
                yield stable
            finally:
                shutil.rmtree(stable, ignore_errors=True)
        except BlockingIOError:
            with tempfile.TemporaryDirectory(prefix="rules_identity_", dir=scratch) as name:
                yield Path(name)
        finally:
            lock_file.close()

    def test_independent_rules_merge_and_editorial_changes_keep_the_identity(self):
        with self.work_tree() as tree:
            self.make_tree(tree)
            initial, build_script = self.identity_with_script(tree)
            self.assertEqual(len(initial[0]), 64, "BUILD_ID must be 32 bytes (64 hex chars)")
            self.assertEqual(len(initial[1]), 16, "BUILD_FINGERPRINT must be 8 bytes (16 hex chars)")
            script_initial, watched = self.script_identity(tree, build_script)
            self.assertEqual(script_initial, initial[:2], "build.rs output must match compiled dotaoss_core::BUILD_ID")

            self.command(tree, "cargo", "fmt", "--all")
            fmt_id, _ = self.script_identity(tree, build_script)
            self.assertEqual(fmt_id, initial[:2], "cargo fmt must preserve BUILD_ID")
            self.git(tree, "init", "-q", "-b", "base")
            self.git(tree, "add", ".")
            self.git(tree, "commit", "-qm", "Base rules")

            server = tree / "crates/dotaoss_world/src/game/systems/illusion.rs"
            original = server.read_text()
            self.assertIn(server.resolve(), watched, "build.rs must watch server rule sources")
            server.write_text(original + "\n// A comment, not a rule.\n")
            self.assertEqual(self.script_identity(tree, build_script)[0], initial[:2], "comments must not move BUILD_ID")
            server.write_text("#![allow(dead_code)]\n" + original)
            self.assertEqual(self.script_identity(tree, build_script)[0], initial[:2], "pure lint attributes must not move BUILD_ID")
            server.write_text(original)

            plumbing = tree / "crates/dotaoss_world/src/chat.rs"
            plumbing_source = plumbing.read_text()
            self.assertNotIn(plumbing.resolve(), watched, "service plumbing must stay outside build.rs watched inputs")
            plumbing.write_text(plumbing_source + "\nfn identity_transport_probe() {}\n")
            self.assertEqual(self.script_identity(tree, build_script)[0], initial[:2], "service plumbing is outside BUILD_ID")
            plumbing.write_text(plumbing_source)

            wire_limits = tree / "crates/dotaoss_proto/src/limits.rs"
            wire_source = wire_limits.read_text()
            self.assertIn(wire_limits.resolve(), watched, "build.rs must watch wire limits")
            wire_limits.write_text(wire_source.replace("MAX_CHAT_BYTES: usize = 512;", "MAX_CHAT_BYTES: usize = 513;"))
            self.assertNotEqual(self.script_identity(tree, build_script)[0][0], initial[0], "wire limits must move BUILD_ID")
            wire_limits.write_text(wire_source)

            proto_msg = tree / "crates/dotaoss_proto/src/msg.rs"
            proto_msg_source = proto_msg.read_text()
            self.assertIn(proto_msg.resolve(), watched, "build.rs must watch proto messages")
            changed_msg = proto_msg_source.replace(
                "crate::bounded::string::<_, { crate::MAX_ANNOUNCED_NAME_BYTES }>",
                "crate::bounded::string::<_, { crate::MAX_VERSION_LEN }>",
                1,
            )
            self.assertNotEqual(changed_msg, proto_msg_source, "Hello.name deserialize_with bound exists")
            proto_msg.write_text(changed_msg)
            self.assertNotEqual(self.script_identity(tree, build_script)[0][0], initial[0], "proto deserialize_with bounds must move BUILD_ID")
            proto_msg.write_text(proto_msg_source)

            wire_codec = tree / "crates/dotaoss_wire/src/unpack.rs"
            wire_codec_source = wire_codec.read_text()
            self.assertIn(wire_codec.resolve(), watched, "build.rs must watch transport codec sources")
            changed_codec = wire_codec_source.replace("const STEP: usize = 16 * 1024;", "const STEP: usize = 8 * 1024;", 1)
            self.assertNotEqual(changed_codec, wire_codec_source, "unpack STEP constant exists")
            wire_codec.write_text(changed_codec)
            self.assertNotEqual(self.script_identity(tree, build_script)[0][0], initial[0], "transport codec changes must move BUILD_ID")
            wire_codec.write_text(wire_codec_source)

            wire_txt = tree / "crates/dotaoss_proto/registry/wire.txt"
            wire_txt_source = wire_txt.read_text()
            self.assertIn(wire_txt.resolve(), watched, "build.rs must watch wire.txt")
            wire_txt.write_text(wire_txt_source + "\nprobe_field: u8\n")
            self.assertNotEqual(self.script_identity(tree, build_script)[0][0], initial[0], "wire.txt changes must move BUILD_ID")
            wire_txt.write_text(wire_txt_source)

            data = tree / "crates/dotaoss_core/src/data/items.rs"
            original_data = data.read_text()
            self.assertIn(data.resolve(), watched, "build.rs must watch imported item data")
            price = re.compile(r"(const ITEM_BOTTLE:.*?cost: )(\d+)", re.S)
            changed, count = price.subn(lambda match: match[1] + str(int(match[2]) + 1), original_data, count=1)
            self.assertEqual(count, 1, "a Bottle price exists in imported data")
            data.write_text(changed)
            item_change, _ = self.script_identity(tree, build_script)
            self.assertNotEqual(item_change[0], initial[0], "an imported item rule must move BUILD_ID")
            data.write_text(original_data)

            original_identifiers = (tree / "crates/dotaoss_proto/registry/rust-names.txt").read_text()
            original_registry = (tree / "crates/dotaoss_proto/registry/ids.txt").read_text()
            original_mechanics = (tree / "crates/dotaoss_core/src/data/item_mechanics.rs").read_text()
            self.append_item(tree, int(initial[2]))
            appended = self.identity(tree)
            self.assertNotEqual(appended[0], initial[0], "appending an item must move BUILD_ID")
            self.assertEqual(int(appended[2]), int(initial[2]) + 1, "the appended row is in the compiled catalogue")
            self.assertEqual(self.script_identity(tree, build_script)[0], appended[:2], "appended item compiled BUILD_ID must match build.rs")
            data.write_text(original_data)
            (tree / "crates/dotaoss_proto/registry/rust-names.txt").write_text(original_identifiers)
            (tree / "crates/dotaoss_core/src/data/item_mechanics.rs").write_text(original_mechanics)
            (tree / "crates/dotaoss_proto/registry/ids.txt").write_text(original_registry)

            self.git(tree, "switch", "-qc", "formation")
            spacing = re.compile(r"(let rings = [^;]*count\.saturating_add\()(\d+)(\))")
            changed_server, count = spacing.subn(
                lambda match: match[1] + str(int(match[2]) + 1) + match[3], original, count=1,
            )
            self.assertEqual(count, 1, "illusion ring spacing probe must mutate illusion.rs")
            server.write_text(changed_server)
            formation, _ = self.script_identity(tree, build_script)
            self.assertNotEqual(formation[0], initial[0], "a server rule must automatically move BUILD_ID")
            self.git(tree, "add", ".")
            self.git(tree, "commit", "-qm", "Change illusion formation")

            self.git(tree, "switch", "-qc", "duration", "base")
            map_source = tree / "crates/dotaoss_core/src/map.rs"
            self.assertIn(map_source.resolve(), watched, "build.rs must watch core map rules")
            map_source.write_text(map_source.read_text().replace("20 * 60 * rules::TICKS_PER_SECOND", "21 * 60 * rules::TICKS_PER_SECOND"))
            duration, _ = self.script_identity(tree, build_script)
            self.assertNotEqual(duration[0], initial[0], "a core rule must automatically move BUILD_ID")
            self.assertNotEqual(duration[0], formation[0], "independent rules must have different BUILD_IDs")
            self.git(tree, "add", ".")
            self.git(tree, "commit", "-qm", "Change match duration")
            self.git(tree, "merge", "-q", "--no-edit", "formation")
            merged = self.identity(tree)
            self.assertEqual(self.script_identity(tree, build_script)[0], merged[:2], "merged compiled BUILD_ID must match build.rs")
            self.assertNotIn(merged[0], (initial[0], formation[0], duration[0]), "the merge must derive its own BUILD_ID")
            self.assertEqual(self.git(tree, "status", "--porcelain"), "", "no version or pin edits after the merge")

            with map_source.open("a") as output:
                output.write("\npub const BROKEN_SOURCE: u8 = ;\n")
            result = subprocess.run(
                ["cargo", "check", "--offline", "-p", "identity_probe"],
                cwd=tree, capture_output=True, text=True,
                env=self.cargo_env(tree), timeout=1800,
            )
            self.assertNotEqual(result.returncode, 0, "rustc must reject invalid production source")
            self.assertIn("expected expression", result.stderr)
            self.assertIn("map.rs", result.stderr)
            self.assertNotIn("failed to run custom build command", result.stderr)

    def append_item(self, tree, item_id):
        data = tree / "crates/dotaoss_core/src/data/items.rs"
        source = data.read_text()
        row = re.search(r"pub\(crate\) const ITEM_BOOTS: ItemData = ItemData \{.*?^\};", source, re.M | re.S)
        self.assertIsNotNone(row, "a simple imported row exists")
        appended = row[0].replace("ITEM_BOOTS", "ITEM_RULES_TEST").replace("ItemId(0)", f"ItemId({item_id})").replace('"item_boots"', '"item_rules_test"')
        data.write_text(source + "\n" + appended + "\n")
        mechanics = tree / "crates/dotaoss_core/src/data/item_mechanics.rs"
        source = mechanics.read_text()
        declaration = re.search(r"pub\(crate\)\s+(?:const|static)\s+ITEM_ROWS\s*:", source)
        self.assertIsNotNone(declaration, "catalogue row storage exists")
        end = source.index("\n];", declaration.start())
        source = source[:end] + "\n    rules_test_row(&ITEM_RULES_TEST)," + source[end:]
        source += "\nconst fn rules_test_row(data: &ItemData) -> ItemDef { from(data) }\n"
        mechanics.write_text(source)
        identifiers = tree / "crates/dotaoss_proto/registry/rust-names.txt"
        identifiers.write_text(identifiers.read_text() + "\nitem item_rules_test\n")
        registry = tree / "crates/dotaoss_proto/registry/ids.txt"
        registry.write_text(registry.read_text().rstrip() + f"\nitem {item_id} live item_rules_test\n")

    def make_tree(self, tree):
        for crate in ("dotaoss_core", "dotaoss_proto", "dotaoss_dev_features"):
            shutil.copytree(ROOT / "crates" / crate, tree / "crates" / crate)
        shutil.copytree(ROOT / "crates/dotaoss_world/src", tree / "crates/dotaoss_world/src")
        for codec_rel in (
            "crates/dotaoss_wire/src/unpack.rs",
            "crates/dotaoss_wire/src/unpack/inflate.rs",
            "crates/dotaoss_wire/src/frame.rs",
            "crates/dotaoss_wire/src/server/deflate.rs",
            "crates/dotaoss_wire/src/server/deflate/pack.rs",
        ):
            dst = tree / codec_rel
            dst.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(ROOT / codec_rel, dst)
        map_source = tree / "crates/dotaoss_core/src/map.rs"
        with map_source.open("a") as output:
            output.write(
                '\n#[allow(dead_code)] fn identity_format_probe ( x:i32 )->(i32,){'
                'match x {0=>{(1,)},_ => (x,),}}\n'
            )
        manifest = (ROOT / "Cargo.toml").read_text()
        rest = manifest[manifest.index("[workspace.package]"):]
        (tree / "Cargo.toml").write_text(
            '[workspace]\nresolver = "3"\nmembers = ["crates/dotaoss_core", "crates/dotaoss_proto", "crates/dotaoss_dev_features", "probe"]\n' + rest
        )
        shutil.copyfile(ROOT / "Cargo.lock", tree / "Cargo.lock")
        (tree / ".gitignore").write_text("/target/\n")
        (tree / "probe/src").mkdir(parents=True)
        (tree / "probe/Cargo.toml").write_text(
            '[package]\nname = "identity_probe"\nversion = "0.1.0"\nedition = "2024"\n'
            '[dependencies]\ndotaoss_core = { path = "../crates/dotaoss_core" }\n'
        )
        (tree / "probe/src/main.rs").write_text(
            'fn main() {\n'
            '    let mut hex = String::with_capacity(64);\n'
            '    for byte in dotaoss_core::BUILD_ID {\n'
            '        use std::fmt::Write;\n'
            '        let _ = write!(&mut hex, "{byte:02x}");\n'
            '    }\n'
            '    println!("{hex} {:016x} {}", dotaoss_core::BUILD_FINGERPRINT, dotaoss_core::Catalogue::FULL.items());\n'
            '}\n'
        )

    def identity_with_script(self, tree):
        built = self.command(
            tree,
            "cargo",
            "build",
            "--offline",
            "-p",
            "identity_probe",
            "--message-format=json-render-diagnostics",
        )
        core_manifest = (tree / "crates/dotaoss_core/Cargo.toml").resolve()
        build_script = None
        probe_bin = None
        for line in built.splitlines():
            if not line.startswith("{"):
                continue
            message = json.loads(line)
            if message.get("reason") != "compiler-artifact":
                continue
            target = message["target"]
            if "custom-build" in target["kind"] and Path(message["manifest_path"]).resolve() == core_manifest:
                candidate = message.get("executable") or next(
                    (f for f in message.get("filenames", ()) if not f.endswith((".d", ".rmeta", ".rlib"))),
                    None,
                )
                if candidate:
                    build_script = Path(candidate)
            elif target["name"] == "identity_probe" and "bin" in target["kind"] and message.get("executable"):
                probe_bin = Path(message["executable"])
        self.assertIsNotNone(build_script, "dotaoss_core build script executable must be built")
        self.assertIsNotNone(probe_bin, "identity_probe executable must be built")
        ran = subprocess.run([str(probe_bin)], cwd=tree, capture_output=True, text=True, timeout=600)
        self.assertEqual(ran.returncode, 0, ran.stdout + ran.stderr)
        return tuple(ran.stdout.strip().split()), build_script

    def script_identity(self, tree, build_script):
        with tempfile.TemporaryDirectory(prefix="rules_out_", dir=tree.parent) as out_dir:
            env = {
                **os.environ,
                "CARGO_MANIFEST_DIR": str((tree / "crates/dotaoss_core").resolve()),
                "OUT_DIR": out_dir,
            }
            ran = subprocess.run([str(build_script)], cwd=tree, capture_output=True, text=True, env=env, timeout=600)
            self.assertEqual(ran.returncode, 0, ran.stdout + ran.stderr)
            self.assertNotIn("raw-source fallbacks", ran.stdout, ran.stdout)
            watched = set()
            for line in ran.stdout.splitlines():
                if line.startswith("cargo:rerun-if-changed="):
                    watched.add(Path(line.removeprefix("cargo:rerun-if-changed=")).resolve())
            raw = (Path(out_dir) / "build_id.rs").read_text()
            raw_bytes = bytes(int(tok, 16) for tok in re.findall(r"0x[0-9a-fA-F]{2}", raw))
            self.assertEqual(len(raw_bytes), 32, f"unexpected build_id.rs content: {raw!r}")
            hex_id = raw_bytes.hex()
            fingerprint = f"{int.from_bytes(raw_bytes[:8], 'little'):016x}"
            return (hex_id, fingerprint), watched

    def identity(self, tree):
        return tuple(self.command(tree, "cargo", "run", "--offline", "--quiet", "-p", "identity_probe").split())

    def git(self, tree, *arguments):
        return self.command(tree, "git", "-c", "user.name=Test", "-c", "user.email=test@example.invalid", "-c", "core.hooksPath=/dev/null", *arguments)

    def cargo_env(self, tree):
        base = Path(os.environ.get("CARGO_TARGET_DIR") or (ROOT / "target"))
        target = base / "rules_identity_probe"
        target.mkdir(parents=True, exist_ok=True)
        return {**os.environ, "CARGO_TARGET_DIR": str(target)}

    def command(self, tree, *arguments):
        result = subprocess.run(
            arguments, cwd=tree, capture_output=True, text=True,
            env=self.cargo_env(tree), timeout=1800,
        )
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        return result.stdout.strip()
