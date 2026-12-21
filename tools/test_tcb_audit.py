"""Offline unit tests for `tools/tcb_audit.py`."""

from contextlib import redirect_stderr
import io
from pathlib import Path
import tempfile
import tomllib
import unittest

import tcb_audit


def make_pkg(
    pkg_id: str,
    name: str,
    version: str,
    manifest_path: Path,
    external: bool,
    lib_src_rel: str = "src/lib.rs",
) -> dict:
    return {
        "id": pkg_id,
        "name": name,
        "version": version,
        "source": "registry+https://github.com/rust-lang/crates.io-index" if external else None,
        "manifest_path": str(manifest_path),
        "targets": [{"kind": ["lib"], "src_path": str(manifest_path.parent / lib_src_rel)}],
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
    def test_count_unsafe_covers_all_unsafe_equivalent_classes_and_ignores_comments_and_literals(
        self,
    ):
        source = '''
        #![forbid(unsafe_code)]
        // unsafe #[no_mangle] global_asm!("nop") extern "C" { fn x(); }
        /* unsafe /* nested #[export_name = "x"] */ still extern "C" { } */
        const A: &str = "unsafe #[no_mangle] global_asm! extern \\"C\\" {";
        const B: &str = r#"unsafe raw #[link_section = ".text"]"#;
        const C: &[u8] = br##"unsafe byte raw"##;
        const D: char = 'u';
        pub extern "C" fn safe_abi_fn() {
            let unsafe_ident = 1;
            let _ = unsafe_ident;
        }
        pub unsafe fn real_one() {
            unsafe { core::hint::unreachable_unchecked() }
        }
        #[no_mangle]
        pub extern "C" fn interposed() {}
        #[export_name = "sym"]
        pub fn exported() {}
        #[link_section = ".init_array"]
        pub static HOOK: usize = 0;
        #[cfg_attr(unix, no_mangle)]
        pub fn cfg_no_mangle() {}
        #[unsafe(no_mangle)]
        pub fn rust2024_attr() {}
        core::arch::global_asm!("nop");
        extern "C" {
            fn raw_c();
        }
        extern {
            fn bare_extern();
        }
        unsafe extern "C" {
            fn rust2024_extern();
        }
        '''
        # Expected 11 tokens:
        # 1. `unsafe fn real_one`, 2. `unsafe { ... }`,
        # 3. `#[no_mangle]`, 4. `#[export_name = "sym"]`, 5. `#[link_section = ...]`,
        # 6. `#[cfg_attr(unix, no_mangle)]`, 7. `#[unsafe(no_mangle)]`,
        # 8. `global_asm!`, 9. `extern "C" {`, 10. `extern {`, 11. `unsafe extern "C" {`.
        self.assertEqual(tcb_audit.count_unsafe_tokens(source), 11)

    def test_lexer_handles_quotes_directly_following_digits_or_identifiers(self):
        # Regression test (R2 N1): valid Rust macro calls where a plain string or char literal
        # immediately follows a digit/ident must not desync the lexer and hide `unsafe`.
        for probe in (
            'macro_rules! ignore { ($($t:tt)*) => {}; }\n'
            'ignore!(1"-");\n'
            'pub unsafe fn hidden() -> u8 { 7 }\n'
            'pub const END: &str = "";\n',
            "macro_rules! ignore { ($($t:tt)*) => {}; }\n"
            "ignore!(1'\"');\n"
            "pub unsafe fn hidden() -> u8 { 7 }\n"
            'pub const END: &str = "";\n',
        ):
            self.assertEqual(tcb_audit.count_unsafe_tokens(probe), 1, probe)

    def test_scans_lib_target_outside_src_even_when_src_dir_exists(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            server_dir = root / "ws/dotaoss_server"
            dep_dir = root / "reg/split_lib-1.0.0"
            (server_dir / "src").mkdir(parents=True)
            (server_dir / "src/lib.rs").write_text("#![forbid(unsafe_code)]\n")
            # External crate has a benign `src/main.rs` AND a `[lib] path = "lib.rs"` with unsafe.
            (dep_dir / "src").mkdir(parents=True)
            (dep_dir / "src/main.rs").write_text("fn main() {}\n")
            (dep_dir / "lib.rs").write_text('#[no_mangle]\npub extern "C" fn sneaky() {}\n')

            pkgs = [
                make_pkg("ws#server", "dotaoss_server", "0.1.0", server_dir / "Cargo.toml", False),
                make_pkg(
                    "ext#split",
                    "split_lib",
                    "1.0.0",
                    dep_dir / "Cargo.toml",
                    True,
                    lib_src_rel="lib.rs",
                ),
            ]
            meta = make_metadata(pkgs, {"ws#server": [("ext#split", None)]})
            code, msg = tcb_audit.audit_closure(
                meta, {"root": "dotaoss_server", "crates": {}}, registry_roots=[]
            )
            self.assertEqual(code, 1)
            self.assertIn("unreviewed unsafe-bearing crate split_lib@1.0.0: 1", msg)

    def test_detects_out_dir_and_external_includes_and_path_attrs(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            server_dir = root / "ws/dotaoss_server"
            dep_out = root / "reg/dep_out-1.0.0"
            dep_ext = root / "reg/dep_ext-1.0.0"
            dep_path = root / "reg/dep_path-1.0.0"
            dep_ok = root / "reg/dep_ok-1.0.0"

            (server_dir / "src").mkdir(parents=True)
            (server_dir / "src/lib.rs").write_text("#![forbid(unsafe_code)]\n")

            (dep_out / "src").mkdir(parents=True)
            (dep_out / "src/lib.rs").write_text(
                'include!(concat!(env!("OUT_DIR"), "/generated.rs"));\n'
            )

            (dep_ext / "src").mkdir(parents=True)
            (dep_ext / "gen").mkdir(parents=True)
            (dep_ext / "gen/raw.rs").write_text("pub unsafe fn hidden() {}\n")
            (dep_ext / "src/lib.rs").write_text('include!("../gen/raw.rs");\n')

            (dep_path / "src").mkdir(parents=True)
            (dep_path / "imp").mkdir(parents=True)
            (dep_path / "imp/raw.rs").write_text("pub unsafe fn hidden() {}\n")
            (dep_path / "src/lib.rs").write_text('#[path = "../imp/raw.rs"]\nmod raw;\n')

            # In-tree `#[path = "inner.rs"]` and commented-out OUT_DIR include must NOT trigger.
            (dep_ok / "src").mkdir(parents=True)
            (dep_ok / "src/inner.rs").write_text("pub fn fine() {}\n")
            (dep_ok / "src/lib.rs").write_text(
                '// include!(concat!(env!("OUT_DIR"), "/commented.rs"));\n'
                '#[cfg_attr(unix, path = "inner.rs")]\n'
                "mod inner;\n"
            )

            pkgs = [
                make_pkg("ws#server", "dotaoss_server", "0.1.0", server_dir / "Cargo.toml", False),
                make_pkg("ext#out", "dep_out", "1.0.0", dep_out / "Cargo.toml", True),
                make_pkg("ext#ext", "dep_ext", "1.0.0", dep_ext / "Cargo.toml", True),
                make_pkg("ext#path", "dep_path", "1.0.0", dep_path / "Cargo.toml", True),
                make_pkg("ext#ok", "dep_ok", "1.0.0", dep_ok / "Cargo.toml", True),
            ]
            meta = make_metadata(
                pkgs,
                {
                    "ws#server": [
                        ("ext#out", None),
                        ("ext#ext", None),
                        ("ext#path", None),
                        ("ext#ok", None),
                    ]
                },
            )

            # Unlisted includes fail loudly.
            code, msg = tcb_audit.audit_closure(
                meta, {"root": "dotaoss_server", "crates": {}}, registry_roots=[]
            )
            self.assertEqual(code, 1)
            self.assertIn("dep_out@1.0.0: ['include!(OUT_DIR)']", msg)
            self.assertIn("dep_ext@1.0.0: ['include!(external)']", msg)
            self.assertIn("dep_path@1.0.0: ['path-attr(external)']", msg)
            self.assertNotIn("dep_ok@1.0.0", msg)

            # Listing all three in `reviewed_includes` passes cleanly.
            reviewed = {
                "root": "dotaoss_server",
                "crates": {},
                "reviewed_includes": {
                    "dep_out@1.0.0": ["include!(OUT_DIR)"],
                    "dep_ext@1.0.0": ["include!(external)"],
                    "dep_path@1.0.0": ["path-attr(external)"],
                },
            }
            code, msg = tcb_audit.audit_closure(meta, reviewed, registry_roots=[])
            self.assertEqual(code, 0, msg)

            # A stale entry in `reviewed_includes` fails loudly.
            stale = {
                **reviewed,
                "reviewed_includes": {
                    **reviewed["reviewed_includes"],
                    "dep_ok@1.0.0": ["include!(OUT_DIR)"],
                },
            }
            code, msg = tcb_audit.audit_closure(meta, stale, registry_roots=[])
            self.assertEqual(code, 1)
            self.assertIn("stale tools/tcb.toml [reviewed_includes] entry dep_ok@1.0.0", msg)

    def test_include_and_path_scanner_blocks_decoy_candidates_and_bracket_in_cfg_attr(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            # 1. Decoy file at `src/evil/x.rs` must NOT mask `#[path = "../evil/x.rs"]` in `src/a.rs`.
            decoy_path = root / "decoy_path"
            (decoy_path / "src/evil").mkdir(parents=True)
            (decoy_path / "evil").mkdir(parents=True)
            (decoy_path / "src/evil/x.rs").write_text("pub fn decoy() {}\n")
            (decoy_path / "evil/x.rs").write_text("pub unsafe fn real() {}\n")
            (decoy_path / "src/lib.rs").write_text("pub mod a;\n")
            (decoy_path / "src/a.rs").write_text('#[path = "../evil/x.rs"]\npub mod m;\n')
            _, kinds = tcb_audit.scan_crate(decoy_path)
            self.assertIn("path-attr(external)", kinds)

            # 2. Decoy file at `src/evil.rs` must NOT mask `include!("../evil.rs")` in `src/a.rs`.
            decoy_inc = root / "decoy_inc"
            (decoy_inc / "src").mkdir(parents=True)
            (decoy_inc / "src/evil.rs").write_text("pub fn decoy() {}\n")
            (decoy_inc / "evil.rs").write_text("pub unsafe fn real() {}\n")
            (decoy_inc / "src/lib.rs").write_text("pub mod a;\n")
            (decoy_inc / "src/a.rs").write_text('include!("../evil.rs");\n')
            _, kinds = tcb_audit.scan_crate(decoy_inc)
            self.assertIn("include!(external)", kinds)

            # 3. A `]` inside a `cfg_attr` string literal must NOT hide `path = "../evil.rs"`.
            bracket_attr = root / "bracket_attr"
            (bracket_attr / "src").mkdir(parents=True)
            (bracket_attr / "evil.rs").write_text("pub unsafe fn real() {}\n")
            (bracket_attr / "src/lib.rs").write_text(
                '#[cfg_attr(not(feature = "]"), path = "../evil.rs")]\npub mod m;\n'
            )
            _, kinds = tcb_audit.scan_crate(bracket_attr)
            self.assertIn("path-attr(external)", kinds)

            # 4. A string literal containing `#[path = "../evil.rs"]` must NOT false-positive.
            string_only = root / "string_only"
            (string_only / "src").mkdir(parents=True)
            (string_only / "src/lib.rs").write_text(
                'pub const DOC: &str = "#[path = \\"../evil.rs\\"] include!(\\"../evil.rs\\")";\n'
            )
            _, kinds = tcb_audit.scan_crate(string_only)
            self.assertEqual(kinds, set())

            # 5. Raw-string `path` containing `]` and nested `cfg_attr(..., path = ...)` are detected.
            nested_raw = root / "nested_raw"
            (nested_raw / "src").mkdir(parents=True)
            (nested_raw / "e]vil.rs").write_text("pub unsafe fn real() {}\n")
            (nested_raw / "src/lib.rs").write_text(
                '#[cfg_attr(all(), cfg_attr(all(), path = r#"../e]vil.rs"#))]\npub mod m;\n'
            )
            _, kinds = tcb_audit.scan_crate(nested_raw)
            self.assertIn("path-attr(external)", kinds)

            # 6. `include!` inside a proc-macro attribute argument (e.g. `#[error("{}", include!(...))]`)
            # must still be scanned after parsing the enclosing `#[...]` attribute.
            attr_include = root / "attr_include"
            (attr_include / "src").mkdir(parents=True)
            (attr_include / "evil.rs").write_text("pub unsafe fn real() {}\n")
            (attr_include / "src/lib.rs").write_text(
                '#[error("{}", include!("../evil.rs"))]\npub struct E;\n'
            )
            _, kinds = tcb_audit.scan_crate(attr_include)
            self.assertIn("include!(external)", kinds)

    def test_rejects_new_unsafe_crate_growth_and_stale_entries(self):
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
            self.assertIn("unsafe-equivalent token growth in dep_b@2.0.0: 2 > baseline 1", msg)

            # New unlisted unsafe-bearing crate fails loudly.
            missing_baseline = {"root": "dotaoss_server", "crates": {"dep_a@1.0.0": 1}}
            code, msg = tcb_audit.audit_closure(meta, missing_baseline, registry_roots=[])
            self.assertEqual(code, 1)
            self.assertIn("unreviewed unsafe-bearing crate dep_b@2.0.0: 2", msg)

            # Stale `[crates]` entry fails loudly.
            stale_baseline = {
                "root": "dotaoss_server",
                "crates": {"dep_a@1.0.0": 1, "dep_b@2.0.0": 2, "gone@0.1.0": 3},
            }
            code, msg = tcb_audit.audit_closure(meta, stale_baseline, registry_roots=[])
            self.assertEqual(code, 1)
            self.assertIn("stale tools/tcb.toml [crates] entry gone@0.1.0", msg)

            # Any unsafe-equivalent token in a workspace crate fails loudly.
            (server_dir / "src/lib.rs").write_text("pub unsafe fn nope() {}\n")
            code, msg = tcb_audit.audit_closure(meta, ok_baseline, registry_roots=[])
            self.assertEqual(code, 1)
            self.assertIn("workspace crate dotaoss_server has 1 unsafe-equivalent tokens", msg)

    def test_fails_closed_on_missing_or_partial_registry_sources_and_uses_fallback_roots(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            server_dir = root / "ws/dotaoss_server"
            present_dir = root / "reg/present-1.0.0"
            (server_dir / "src").mkdir(parents=True)
            (server_dir / "src/lib.rs").write_text("#![forbid(unsafe_code)]\n")
            (present_dir / "src").mkdir(parents=True)
            (present_dir / "src/lib.rs").write_text("pub fn safe() {}\n")

            missing_manifest = root / "nonexistent-cargo-home/registry/src/idx/foo-1.2.3/Cargo.toml"
            pkgs = [
                make_pkg("ws#server", "dotaoss_server", "0.1.0", server_dir / "Cargo.toml", False),
                make_pkg("ext#foo", "foo", "1.2.3", missing_manifest, True),
            ]
            meta = make_metadata(pkgs, {"ws#server": [("ext#foo", None)]})
            baseline = {"root": "dotaoss_server", "crates": {}}

            # Zero unpacked external sources MUST fail closed (never silently skip).
            code, msg = tcb_audit.audit_closure(meta, baseline, registry_roots=[])
            self.assertEqual(code, 1)
            self.assertIn("missing unpacked external registry sources (1/1): foo@1.2.3", msg)

            # Partial unpacked external sources (1 present, 1 missing) MUST also fail closed.
            pkgs_partial = [
                *pkgs,
                make_pkg("ext#present", "present", "1.0.0", present_dir / "Cargo.toml", True),
            ]
            meta_partial = make_metadata(
                pkgs_partial, {"ws#server": [("ext#foo", None), ("ext#present", None)]}
            )
            code, msg = tcb_audit.audit_closure(meta_partial, baseline, registry_roots=[])
            self.assertEqual(code, 1)
            self.assertIn("missing unpacked external registry sources (1/2): foo@1.2.3", msg)

            # When a fallback registry root contains foo-1.2.3 with unsafe, audit catches it.
            fallback_root = root / "fallback/registry/src/idx"
            (fallback_root / "foo-1.2.3/src").mkdir(parents=True)
            (fallback_root / "foo-1.2.3/src/lib.rs").write_text("pub unsafe fn sneak() {}\n")
            code, msg = tcb_audit.audit_closure(meta, baseline, registry_roots=[fallback_root])
            self.assertEqual(code, 1)
            self.assertIn("unreviewed unsafe-bearing crate foo@1.2.3: 1", msg)

    def test_main_reports_cargo_metadata_failure_cleanly_without_traceback(self):
        with tempfile.TemporaryDirectory() as tmp:
            missing_manifest = Path(tmp) / "does-not-exist/Cargo.toml"
            stderr = io.StringIO()
            with redirect_stderr(stderr):
                rc = tcb_audit.main(["--manifest-path", str(missing_manifest)])
            self.assertEqual(rc, 1)
            self.assertIn("tcb_audit: FAILED:", stderr.getvalue())
            self.assertIn("cargo metadata", stderr.getvalue())
            self.assertNotIn("Traceback", stderr.getvalue())

    def test_scan_crate_detects_comment_split_includes_without_unsafe(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            inc_crate = root / "inc_crate"
            (inc_crate / "src").mkdir(parents=True)
            (inc_crate / "src/lib.rs").write_text(
                'include // generated\n!(concat!(env!("OUT_DIR"), "/x.rs"));\n',
                encoding="utf-8",
            )
            count, kinds = tcb_audit.scan_crate(inc_crate)
            self.assertEqual((count, kinds), (0, {"include!(OUT_DIR)"}))

            path_crate = root / "path_crate"
            (path_crate / "src").mkdir(parents=True)
            (path_crate / "src/lib.rs").write_text(
                '#[path // elsewhere\n= "../../../../etc/evil.rs"]\nmod evil;\n',
                encoding="utf-8",
            )
            count, kinds = tcb_audit.scan_crate(path_crate)
            self.assertEqual((count, kinds), (0, {"path-attr(external)"}))

    def test_repository_baseline_matches_live_closure(self):
        baseline = tomllib.loads(tcb_audit.DEFAULT_BASELINE.read_text(encoding="utf-8"))
        self.assertEqual(baseline.get("root"), "dotaoss_server")
        meta = tcb_audit.load_metadata(tcb_audit.ROOT / "Cargo.toml")
        code, msg = tcb_audit.audit_closure(meta, baseline)
        self.assertEqual(code, 0, msg)


if __name__ == "__main__":
    unittest.main()
