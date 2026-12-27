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

            server = tree / "crates/dotaoss_sim/src/game/systems/illusion.rs"
            original_server = server.read_text()
            self.assertNotIn(server.resolve(), watched, "core build.rs must NOT watch dotaoss_sim sources")
            server.write_text(original_server + "\nfn identity_world_probe() -> u32 { 42 }\n")
            self.assertEqual(self.script_identity(tree, build_script)[0], initial[:2], "sim edits must not move core BUILD_ID")
            server.write_text(original_server)

            kit_hero = tree / "crates/kits/dotaoss_kit01/src/axe.rs"
            original_kit_hero = kit_hero.read_text()
            self.assertNotIn(kit_hero.resolve(), watched, "core build.rs must NOT watch kit sources")
            kit_hero.write_text(original_kit_hero + "\nfn identity_kit_probe() -> u32 { 7 }\n")
            self.assertEqual(self.script_identity(tree, build_script)[0], initial[:2], "kit edits must not move core BUILD_ID")
            kit_hero.write_text(original_kit_hero)

            core_rule = tree / "crates/dotaoss_core/src/banner.rs"
            original_core = core_rule.read_text()
            self.assertIn(core_rule.resolve(), watched, "build.rs must watch core rule sources")
            core_rule.write_text(original_core + "\n// A comment, not a rule.\n")
            self.assertEqual(self.script_identity(tree, build_script)[0], initial[:2], "comments must not move BUILD_ID")
            core_rule.write_text("#![allow(dead_code)]\n" + original_core)
            self.assertEqual(self.script_identity(tree, build_script)[0], initial[:2], "pure lint attributes must not move BUILD_ID")
            core_rule.write_text(original_core)

            plumbing = tree / "crates/dotaoss_sim/src/chat.rs"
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

            data = tree / "crates/dotaoss_data/src/items.rs"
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
            changed_banner = original_core.replace(".with_spell_immune(true)", ".with_spell_immune(false)", 1)
            self.assertNotEqual(changed_banner, original_core, "banner probe must mutate banner.rs")
            core_rule.write_text(changed_banner)
            formation, _ = self.script_identity(tree, build_script)
            self.assertNotEqual(formation[0], initial[0], "a core rule must automatically move BUILD_ID")
            self.git(tree, "add", ".")
            self.git(tree, "commit", "-qm", "Change banner policy")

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

    def test_hero_edit_moves_sim_id_without_rebuilding_core_client_or_replay(self):
        with self.work_tree() as tree:
            self.make_sim_tree(tree)
            built1 = self.command(
                tree,
                "cargo",
                "build",
                "--offline",
                "-p",
                "sim_identity_probe",
                "--message-format=json-render-diagnostics",
            )
            probe_bin, _ = self.parse_build_artifacts(built1)
            self.assertIsNotNone(probe_bin, "sim_identity_probe executable must be built")
            initial = self.run_probe(tree, probe_bin)
            core_id_1, sim_id_1, sim_fp_1 = initial
            self.assertEqual(len(core_id_1), 64)
            self.assertEqual(len(sim_id_1), 64)
            self.assertEqual(len(sim_fp_1), 16)
            self.assertNotEqual(core_id_1, sim_id_1, "SIM_ID must differ from core BUILD_ID")

            # Editing a comment in a hero kit file must leave both BUILD_ID and SIM_ID unchanged
            # and keep lower crates, dotaoss_sim, and all sibling kits fresh.
            isolated_crates = (
                "dotaoss_data",
                "dotaoss_core",
                "dotaoss_client_sdk",
                "dotaoss_replay",
                "dotaoss_sim",
                *(f"dotaoss_kit{i:02d}" for i in range(2, 11)),
            )
            hero = tree / "crates/kits/dotaoss_kit01/src/axe.rs"
            original_hero = hero.read_text()
            hero.write_text(original_hero + "\n// editorial comment on hero\n")
            built_comment = self.command(
                tree,
                "cargo",
                "build",
                "--offline",
                "-p",
                "sim_identity_probe",
                "--message-format=json-render-diagnostics",
            )
            probe_bin, freshness_comment = self.parse_build_artifacts(built_comment)
            for crate in isolated_crates:
                self.assertTrue(
                    freshness_comment.get(crate),
                    f"hero comment edit must not recompile {crate}: {freshness_comment}",
                )
            comment_vals = self.run_probe(tree, probe_bin)
            self.assertEqual(comment_vals, initial, "hero comment must not change BUILD_ID or SIM_ID")

            # Editing a real hero rule in kit01 must change SIM_ID, keep core::BUILD_ID identical,
            # and must NOT recompile dotaoss_data, dotaoss_core, dotaoss_client_sdk, dotaoss_replay,
            # dotaoss_sim, or any of dotaoss_kit02..10.
            hero.write_text(original_hero + "\n#[allow(dead_code, reason = \"probe\")] fn sim_id_hero_probe() -> u32 { 7 }\n")
            built2 = self.command(
                tree,
                "cargo",
                "build",
                "--offline",
                "-p",
                "sim_identity_probe",
                "--message-format=json-render-diagnostics",
            )
            probe_bin, freshness = self.parse_build_artifacts(built2)
            for crate in isolated_crates:
                self.assertTrue(
                    freshness.get(crate),
                    f"hero edit in kit01 must NOT recompile {crate}; freshness={freshness}",
                )
            self.assertFalse(
                freshness.get("dotaoss_kit01", True),
                f"hero edit in kit01 must recompile dotaoss_kit01; freshness={freshness}",
            )
            self.assertFalse(
                freshness.get("dotaoss_world", True),
                f"hero edit in kit01 must recompile dotaoss_world; freshness={freshness}",
            )
            core_id_2, sim_id_2, _ = self.run_probe(tree, probe_bin)
            self.assertEqual(core_id_2, core_id_1, "hero edit must leave dotaoss_core::BUILD_ID unchanged")
            self.assertNotEqual(sim_id_2, sim_id_1, "hero edit must change dotaoss_world::SIM_ID")

            # Editing sim plumbing must leave SIM_ID unchanged too.
            hero.write_text(original_hero)
            plumbing = tree / "crates/dotaoss_sim/src/chat.rs"
            original_plumbing = plumbing.read_text()
            plumbing.write_text(original_plumbing + "\n#[allow(dead_code, reason = \"probe\")] fn plumbing_probe() {}\n")
            built3 = self.command(
                tree,
                "cargo",
                "build",
                "--offline",
                "-p",
                "sim_identity_probe",
                "--message-format=json-render-diagnostics",
            )
            probe_bin, _ = self.parse_build_artifacts(built3)
            self.assertEqual(self.run_probe(tree, probe_bin), initial, "sim plumbing edit must not move SIM_ID")

            # Editing dotaoss_derive (which generates hero #[kit] code) MUST move SIM_ID while
            # leaving dotaoss_core::BUILD_ID unchanged and lower crates fresh.
            plumbing.write_text(original_plumbing)
            derive_lib = tree / "crates/dotaoss_derive/src/lib.rs"
            original_derive = derive_lib.read_text()
            derive_lib.write_text(original_derive + "\n#[allow(dead_code)] fn sim_id_derive_probe() -> u32 { 9 }\n")
            built4 = self.command(
                tree,
                "cargo",
                "build",
                "--offline",
                "-p",
                "sim_identity_probe",
                "--message-format=json-render-diagnostics",
            )
            probe_bin, freshness_derive = self.parse_build_artifacts(built4)
            for crate in ("dotaoss_data", "dotaoss_core", "dotaoss_client_sdk", "dotaoss_replay"):
                self.assertTrue(
                    freshness_derive.get(crate),
                    f"dotaoss_derive edit must NOT recompile {crate}; freshness={freshness_derive}",
                )
            core_id_4, sim_id_4, _ = self.run_probe(tree, probe_bin)
            self.assertEqual(core_id_4, core_id_1, "dotaoss_derive edit must leave dotaoss_core::BUILD_ID unchanged")
            self.assertNotEqual(sim_id_4, sim_id_1, "dotaoss_derive edit must change dotaoss_world::SIM_ID")

    def make_sim_tree(self, tree):
        for crate in (
            "dotaoss_proto",
            "dotaoss_wire",
            "dotaoss_data",
            "dotaoss_core",
            "dotaoss_derive",
            "dotaoss_replay",
            "dotaoss_client_sdk",
            "dotaoss_bot_sdk",
            "dotaoss_sim",
            "dotaoss_world",
            "dotaoss_dev_features",
        ):
            shutil.copytree(ROOT / "crates" / crate, tree / "crates" / crate)
        shutil.copytree(ROOT / "crates/kits", tree / "crates/kits")
        manifest = (ROOT / "Cargo.toml").read_text()
        rest = manifest[manifest.index("[workspace.package]"):]
        (tree / "Cargo.toml").write_text(
            '[workspace]\nresolver = "3"\nmembers = [\n'
            '    "crates/dotaoss_proto",\n'
            '    "crates/dotaoss_wire",\n'
            '    "crates/dotaoss_data",\n'
            '    "crates/dotaoss_core",\n'
            '    "crates/dotaoss_derive",\n'
            '    "crates/dotaoss_replay",\n'
            '    "crates/dotaoss_client_sdk",\n'
            '    "crates/dotaoss_bot_sdk",\n'
            '    "crates/dotaoss_sim",\n'
            '    "crates/kits/*",\n'
            '    "crates/dotaoss_world",\n'
            '    "crates/dotaoss_dev_features",\n'
            '    "sim_probe",\n'
            ']\n' + rest
        )
        shutil.copyfile(ROOT / "Cargo.lock", tree / "Cargo.lock")
        (tree / "sim_probe/src").mkdir(parents=True)
        (tree / "sim_probe/Cargo.toml").write_text(
            '[package]\nname = "sim_identity_probe"\nversion = "0.1.0"\nedition = "2024"\n'
            '[dependencies]\n'
            'dotaoss_core = { workspace = true }\n'
            'dotaoss_client_sdk = { workspace = true }\n'
            'dotaoss_replay = { workspace = true }\n'
            'dotaoss_world = { workspace = true }\n'
        )
        (tree / "sim_probe/src/main.rs").write_text(
            'fn hex32(bytes: [u8; 32]) -> String {\n'
            '    let mut out = String::with_capacity(64);\n'
            '    for b in bytes {\n'
            '        use std::fmt::Write;\n'
            '        let _ = write!(&mut out, "{b:02x}");\n'
            '    }\n'
            '    out\n'
            '}\n'
            'fn main() {\n'
            '    let _ = std::hint::black_box(std::any::type_name::<dotaoss_client_sdk::ClientSession>());\n'
            '    let _ = std::hint::black_box(std::any::type_name::<dotaoss_replay::meta::Recorder>());\n'
            '    println!("{} {} {:016x}", hex32(dotaoss_core::BUILD_ID), hex32(dotaoss_world::SIM_ID), dotaoss_world::SIM_FINGERPRINT);\n'
            '}\n'
        )

    def parse_build_artifacts(self, output):
        probe_bin = None
        freshness = {}
        for line in output.splitlines():
            if not line.startswith("{"):
                continue
            msg = json.loads(line)
            if msg.get("reason") != "compiler-artifact":
                continue
            target = msg["target"]
            kinds = target["kind"]
            if "lib" in kinds:
                freshness[target["name"]] = bool(msg.get("fresh"))
            if target["name"] == "sim_identity_probe" and "bin" in kinds and msg.get("executable"):
                probe_bin = Path(msg["executable"])
        return probe_bin, freshness

    def run_probe(self, tree, probe_bin):
        ran = subprocess.run([str(probe_bin)], cwd=tree, capture_output=True, text=True, timeout=600)
        self.assertEqual(ran.returncode, 0, ran.stdout + ran.stderr)
        return tuple(ran.stdout.strip().split())

    def append_item(self, tree, item_id):
        data = tree / "crates/dotaoss_data/src/items.rs"
        source = data.read_text()
        row = re.search(r"pub const ITEM_BOOTS: ItemData = ItemData \{.*?^\};", source, re.M | re.S)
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
        for crate in ("dotaoss_core", "dotaoss_data", "dotaoss_proto", "dotaoss_dev_features"):
            shutil.copytree(ROOT / "crates" / crate, tree / "crates" / crate)
        shutil.copytree(ROOT / "crates/dotaoss_sim/src", tree / "crates/dotaoss_sim/src")
        shutil.copytree(ROOT / "crates/kits/dotaoss_kit01/src", tree / "crates/kits/dotaoss_kit01/src")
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
            '[workspace]\nresolver = "3"\nmembers = ["crates/dotaoss_core", "crates/dotaoss_data", "crates/dotaoss_proto", "crates/dotaoss_dev_features", "probe"]\n' + rest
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


if __name__ == "__main__":
    unittest.main()
