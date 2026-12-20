"""Offline unit tests for `tools/tcb_audit.py`."""

from pathlib import Path
import tempfile
import tomllib
import unittest

import tcb_audit


def make_pkg(pkg_id: str, name: str, version: str, manifest_path: Path, external: bool) -> dict:
    return {
        "id": pkg_id,
        "name": name,
        "version": version,
        "source": "registry+https://github.com/rust-lang/crates.io-index" if external else None,
        "manifest_path": str(manifest_path),
        "targets": [{"kind": ["lib"], "src_path": str(manifest_path.parent / "src/lib.rs")}],
    }


def make_metadata(packages: list[dict], edges: dict[str, list[tuple[str, str | None]]]) -> dict:
    return {
        "packages": packages,
        "resolve": {
            "nodes": [
                {
                    "id": pkg["id"],
                    "deps": [
                        {"pkg": dep_id, "dep_kinds": [{"kind": kind}]}
                        for dep_id, kind in edges.get(pkg["id"], [])
                    ],
                }
                for pkg in packages
            ]
        },
    }


class TcbAuditTests(unittest.TestCase):
    def test_count_unsafe_ignores_comments_strings_and_forbid_attributes(self):
        source = '''
        #![forbid(unsafe_code)]
        // unsafe in line comment
        /* unsafe /* nested unsafe */ still unsafe */
        const A: &str = "unsafe";
        const B: &str = r#"unsafe raw string"#;
        const C: &[u8] = br##"unsafe byte raw"##;
        const D: char = 'u';
        pub fn safe_fn() {
            let unsafe_ident = 1;
            let _ = unsafe_ident;
        }
        pub unsafe fn real_one() {
            unsafe { core::hint::unreachable_unchecked() }
        }
        '''
        self.assertEqual(tcb_audit.count_unsafe_tokens(source), 2)

    def test_rejects_new_unsafe_crate_and_growth_past_baseline(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            server_dir = root / "ws/dotaoss_server"
            dep_a = root / "reg/dep_a-1.0.0"
            dep_b = root / "reg/dep_b-2.0.0"
            dev_only = root / "reg/dev_only-0.1.0"
            for d, body in [
                (server_dir, "#![forbid(unsafe_code)]\npub fn run() {}\n"),
                (dep_a, "pub unsafe fn a() {}\n"),
                (dep_b, "pub unsafe fn b1() {}\npub unsafe fn b2() {}\n"),
                (dev_only, "pub unsafe fn dev_ignored() {}\n"),
            ]:
                (d / "src").mkdir(parents=True)
                (d / "src/lib.rs").write_text(body)

            pkgs = [
                make_pkg("ws#server", "dotaoss_server", "0.1.0", server_dir / "Cargo.toml", False),
                make_pkg("ext#a", "dep_a", "1.0.0", dep_a / "Cargo.toml", True),
                make_pkg("ext#b", "dep_b", "2.0.0", dep_b / "Cargo.toml", True),
                make_pkg("ext#dev", "dev_only", "0.1.0", dev_only / "Cargo.toml", True),
            ]
            meta = make_metadata(
                pkgs,
                {
                    "ws#server": [
                        ("ext#a", None),
                        ("ext#b", None),
                        ("ext#dev", "dev"),
                    ]
                },
            )

            # Matching baseline passes (and dev-only dep is excluded from normal closure).
            ok_baseline = {"root": "dotaoss_server", "crates": {"dep_a@1.0.0": 1, "dep_b@2.0.0": 2}}
            code, msg = tcb_audit.audit_closure(meta, ok_baseline, registry_roots=[])
            self.assertEqual(code, 0, msg)
            self.assertIn("2/2 external crates audited", msg)

            # Growth past baseline fails loudly.
            tight_baseline = {"root": "dotaoss_server", "crates": {"dep_a@1.0.0": 1, "dep_b@2.0.0": 1}}
            code, msg = tcb_audit.audit_closure(meta, tight_baseline, registry_roots=[])
            self.assertEqual(code, 1)
            self.assertIn("unsafe token growth in dep_b@2.0.0: 2 > baseline 1", msg)

            # New unlisted unsafe-bearing crate fails loudly.
            missing_baseline = {"root": "dotaoss_server", "crates": {"dep_a@1.0.0": 1}}
            code, msg = tcb_audit.audit_closure(meta, missing_baseline, registry_roots=[])
            self.assertEqual(code, 1)
            self.assertIn("unreviewed unsafe-bearing crate dep_b@2.0.0: 2", msg)

            # Any unsafe token in a workspace crate fails loudly.
            (server_dir / "src/lib.rs").write_text("pub unsafe fn nope() {}\n")
            code, msg = tcb_audit.audit_closure(meta, ok_baseline, registry_roots=[])
            self.assertEqual(code, 1)
            self.assertIn("workspace crate dotaoss_server has 1 unsafe tokens", msg)

    def test_skips_cleanly_when_no_registry_sources_unpacked_and_uses_fallback_roots(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            server_dir = root / "ws/dotaoss_server"
            (server_dir / "src").mkdir(parents=True)
            (server_dir / "src/lib.rs").write_text("#![forbid(unsafe_code)]\n")

            missing_manifest = root / "nonexistent-cargo-home/registry/src/idx/foo-1.2.3/Cargo.toml"
            pkgs = [
                make_pkg("ws#server", "dotaoss_server", "0.1.0", server_dir / "Cargo.toml", False),
                make_pkg("ext#foo", "foo", "1.2.3", missing_manifest, True),
            ]
            meta = make_metadata(pkgs, {"ws#server": [("ext#foo", None)]})
            baseline = {"root": "dotaoss_server", "crates": {}}

            # With zero unpacked external sources, audit skips cleanly with a clear message.
            code, msg = tcb_audit.audit_closure(meta, baseline, registry_roots=[])
            self.assertEqual(code, 0, msg)
            self.assertIn("skipped (0/1 external registry crate sources unpacked", msg)

            # When a fallback registry root contains foo-1.2.3 with unsafe, audit catches it.
            fallback_root = root / "fallback/registry/src/idx"
            (fallback_root / "foo-1.2.3/src").mkdir(parents=True)
            (fallback_root / "foo-1.2.3/src/lib.rs").write_text("pub unsafe fn sneak() {}\n")
            code, msg = tcb_audit.audit_closure(meta, baseline, registry_roots=[fallback_root])
            self.assertEqual(code, 1)
            self.assertIn("unreviewed unsafe-bearing crate foo@1.2.3: 1", msg)

    def test_repository_baseline_matches_live_closure(self):
        baseline = tomllib.loads(tcb_audit.DEFAULT_BASELINE.read_text(encoding="utf-8"))
        self.assertEqual(baseline.get("root"), "dotaoss_server")
        meta = tcb_audit.load_metadata(tcb_audit.ROOT / "Cargo.toml")
        code, msg = tcb_audit.audit_closure(meta, baseline)
        self.assertEqual(code, 0, msg)


if __name__ == "__main__":
    unittest.main()
