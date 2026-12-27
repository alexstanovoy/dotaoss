"""Unit tests for tools/check_allow_reasons.py."""

from __future__ import annotations

from pathlib import Path
import sys
import tempfile
import unittest

TOOLS = Path(__file__).resolve().parent
if str(TOOLS) not in sys.path:
    sys.path.insert(0, str(TOOLS))

import check_allow_reasons as car


class CheckAllowReasonsTests(unittest.TestCase):
    def _make_root(self, tmp: str) -> Path:
        root = Path(tmp)
        (root / "Cargo.toml").write_text(
            '[workspace.dependencies]\nrand_chacha = { version = "=0.10.0", default-features = false }\n',
            encoding="utf-8",
        )
        return root

    def test_repo_passes_current_ratchet(self) -> None:
        self.assertEqual(car.check(), [])

    def test_new_allow_and_expect_without_nonempty_reason_are_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = self._make_root(tmp)
            src = root / "crates/sample/src/lib.rs"
            src.parent.mkdir(parents=True)
            src.write_text(
                '#[allow(dead_code, reason = "kept for API parity")]\n'
                '#[expect(dead_code, reason = "verified unused")]\n'
                '#[cfg_attr(all(unix, feature = "x"), allow(dead_code, reason = "unix only"))]\n'
                "fn ok_with_reason() {}\n"
                '// #[allow(dead_code)] inside comment is ignored\n'
                'const EXAMPLE: &str = "#[allow(dead_code)] #[expect(dead_code)]";\n',
                encoding="utf-8",
            )
            self.assertEqual(car.check(root, allow_caps={}, iter_hash_caps={}), [])

            bad_cases = [
                "#[allow(dead_code)]\nfn f() {}\n",
                "#[expect(dead_code)]\nfn f() {}\n",
                '#[allow(dead_code, reason = "")]\nfn f() {}\n',
                '#[allow(dead_code, reason = "   ")]\nfn f() {}\n',
                '#[expect(dead_code, reason = r#""#)]\nfn f() {}\n',
                "#[cfg_attr(all(unix, test), allow(dead_code))]\nfn f() {}\n",
                "#[cfg_attr(unix, derive(Debug), allow(dead_code))]\nstruct S;\n",
                "#[cfg_attr(unix, cfg_attr(test, expect(dead_code)))]\nfn f() {}\n",
            ]
            for code in bad_cases:
                with self.subTest(code=code.strip()):
                    src.write_text(code, encoding="utf-8")
                    issues = car.check(root, allow_caps={}, iter_hash_caps={})
                    self.assertEqual(len(issues), 1, f"expected failure for {code!r}, got {issues}")
                    self.assertIn("without non-empty `reason =", issues[0])

    def test_shrink_ratchet_requires_lowering_cap(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = self._make_root(tmp)
            src = root / "crates/sample/src/lib.rs"
            src.parent.mkdir(parents=True)
            src.write_text("fn clean() {}\n", encoding="utf-8")
            issues = car.check(root, allow_caps={"crates/sample/src/lib.rs": 1}, iter_hash_caps={})
            self.assertEqual(len(issues), 1)
            self.assertIn("shrink LEGACY_ALLOW_WITHOUT_REASON_CAPS", issues[0])

    def test_ptr_identity_on_const_variants_rejected_while_static_allowed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = self._make_root(tmp)
            other = root / "crates/other/src/lib.rs"
            other.parent.mkdir(parents=True)
            # Declare a `static SHARED_NAME` in another crate to verify shadowing does not hide local consts.
            other.write_text("pub static SHARED_NAME: u32 = 9;\n", encoding="utf-8")

            src = root / "crates/sample/src/lib.rs"
            src.parent.mkdir(parents=True)
            src.write_text(
                "pub const MY_CONST: u32 = 1;\n"
                "pub static MY_STATIC: u32 = 2;\n"
                "pub fn ok(x: &u32) -> bool { core::ptr::eq(x, &MY_STATIC) }\n",
                encoding="utf-8",
            )
            self.assertEqual(car.check(root, allow_caps={}, iter_hash_caps={}), [])

            bad_cases = [
                (
                    "direct_ptr_eq",
                    "pub const MY_CONST: u32 = 1;\n"
                    "pub fn bad(x: &u32) -> bool { core::ptr::eq(x, &MY_CONST) }\n",
                ),
                (
                    "ptr_addr_eq",
                    "pub const MY_CONST: u32 = 1;\n"
                    "pub fn bad(x: &u32) -> bool { core::ptr::addr_eq(x, &MY_CONST) }\n",
                ),
                (
                    "use_ptr_eq",
                    "use core::ptr::eq;\n"
                    "pub const MY_CONST: u32 = 1;\n"
                    "pub fn bad(x: &u32) -> bool { eq(x, &MY_CONST) }\n",
                ),
                (
                    "use_ptr_eq_alias",
                    "use std::ptr::{self, addr_eq as peq};\n"
                    "pub const MY_CONST: u32 = 1;\n"
                    "pub fn bad(x: &u32) -> bool { peq(x, &MY_CONST) }\n",
                ),
                (
                    "raw_const_cast_eq",
                    "pub const MY_CONST: u32 = 1;\n"
                    "pub fn bad(x: &u32) -> bool { (x as *const u32) == (&MY_CONST as *const _) }\n",
                ),
                (
                    "let_bound_const_ref",
                    "pub const MY_CONST: u32 = 1;\n"
                    "pub fn bad(x: &u32) -> bool { let c = &MY_CONST; core::ptr::eq(x, c) }\n",
                ),
                (
                    "let_bound_from_ref_eq",
                    "pub const MY_CONST: u32 = 1;\n"
                    "pub fn bad(x: &u32) -> bool { let c = core::ptr::from_ref(&MY_CONST); (x as *const u32) == c }\n",
                ),
                (
                    "const_shadowing_other_crate_static",
                    "pub const SHARED_NAME: u32 = 1;\n"
                    "pub fn bad(x: &u32) -> bool { core::ptr::eq(x, &SHARED_NAME) }\n",
                ),
            ]
            for label, code in bad_cases:
                with self.subTest(label=label):
                    src.write_text(code, encoding="utf-8")
                    issues = car.check(root, allow_caps={}, iter_hash_caps={})
                    self.assertEqual(len(issues), 1, f"{label}: expected 1 issue, got {issues}")
                    self.assertIn("pointer identity comparison against `const", issues[0])

    def test_unpinned_rand_chacha_is_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = self._make_root(tmp)
            crate_toml = root / "crates/sample/Cargo.toml"
            crate_toml.parent.mkdir(parents=True)
            crate_toml.write_text('[dependencies]\nrand_chacha = "0.10"\n', encoding="utf-8")
            issues = car.check(root, allow_caps={}, iter_hash_caps={})
            self.assertEqual(len(issues), 1)
            self.assertIn("workspace = true", issues[0])


if __name__ == "__main__":
    unittest.main()
