"""Compile-fail probe tests verifying `clippy.toml` `disallowed-methods` bans actually fire."""

from __future__ import annotations

import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest
from unittest import mock

REPO_ROOT = Path(__file__).resolve().parents[1]


def resolve_probe_target() -> Path:
    base = (
        Path(os.environ["CARGO_TARGET_DIR"])
        if os.environ.get("CARGO_TARGET_DIR")
        else REPO_ROOT / "target"
    )
    return base.resolve() / "clippy-bans-probe"


PROBE_SOURCE = """
#![deny(clippy::disallowed_methods)]

use core::ops::Div;
use dotaoss_proto::Fixed;

pub fn probe_ufcs_div(a: Fixed, b: Fixed) -> Fixed {
    core::ops::Div::div(a, b)
}

pub fn probe_method_div(a: Fixed, b: Fixed) -> Fixed {
    a.div(b)
}

pub fn probe_from_ratio() -> Fixed {
    Fixed::from_ratio(1, 2)
}

pub fn probe_mul_ratio(a: Fixed) -> Fixed {
    a.mul_ratio(1, 2)
}

pub fn probe_scale_pct(a: Fixed) -> Fixed {
    a.scale_pct(50)
}
"""


class ClippyDisallowedMethodsTests(unittest.TestCase):
    def test_probe_target_defaults_to_repo_target_not_system_tmp(self):
        env = dict(os.environ)
        env.pop("CARGO_TARGET_DIR", None)
        with mock.patch.dict(os.environ, env, clear=True):
            target = resolve_probe_target()
            self.assertEqual(target, (REPO_ROOT / "target").resolve() / "clippy-bans-probe")
            self.assertNotEqual(target.parent, Path(tempfile.gettempdir()).resolve())

        custom = REPO_ROOT / "custom-target"
        with mock.patch.dict(os.environ, {"CARGO_TARGET_DIR": str(custom)}):
            self.assertEqual(resolve_probe_target(), custom.resolve() / "clippy-bans-probe")

    def test_proto_wire_and_core_clippy_bans_catch_div_and_panicking_fixed_ratios(self):
        probe_target = resolve_probe_target()
        probe_target.parent.mkdir(parents=True, exist_ok=True)
        proto_path = (REPO_ROOT / "crates/dotaoss_proto").as_posix()
        sys_tmp = Path(tempfile.gettempdir()).resolve()
        before_tmp = {entry.name for entry in sys_tmp.glob("clippy-probe-*")}

        for crate_name in ("dotaoss_proto", "dotaoss_wire", "dotaoss_core"):
            clippy_cfg = REPO_ROOT / "crates" / crate_name / "clippy.toml"
            with self.subTest(crate=crate_name):
                with tempfile.TemporaryDirectory(
                    prefix=f"clippy-probe-{crate_name}-",
                    dir=probe_target.parent,
                ) as tmp:
                    work = Path(tmp)
                    (work / "src").mkdir()
                    (work / "Cargo.toml").write_text(
                        "[workspace]\n"
                        "\n"
                        "[package]\n"
                        'name = "clippy_bans_probe"\n'
                        'version = "0.1.0"\n'
                        'edition = "2024"\n'
                        "\n"
                        "[dependencies]\n"
                        f'dotaoss_proto = {{ path = "{proto_path}" }}\n',
                        encoding="utf-8",
                    )
                    shutil.copy2(REPO_ROOT / "Cargo.lock", work / "Cargo.lock")
                    shutil.copy2(clippy_cfg, work / "clippy.toml")
                    (work / "src/lib.rs").write_text(PROBE_SOURCE, encoding="utf-8")

                    result = subprocess.run(
                        [
                            "cargo",
                            "clippy",
                            "--offline",
                            "--manifest-path",
                            str(work / "Cargo.toml"),
                            "--target-dir",
                            str(probe_target),
                            "--",
                            "-D",
                            "clippy::disallowed_methods",
                        ],
                        capture_output=True,
                        text=True,
                    )
                    self.assertNotEqual(
                        result.returncode,
                        0,
                        f"{clippy_cfg} failed to reject disallowed methods:\n{result.stdout}\n{result.stderr}",
                    )
                    stderr = result.stderr
                    for expected_fn in (
                        "core::ops::Div::div(a, b)",
                        "a.div(b)",
                        "Fixed::from_ratio(1, 2)",
                        "a.mul_ratio(1, 2)",
                        "a.scale_pct(50)",
                    ):
                        self.assertIn(
                            expected_fn,
                            stderr,
                            f"{clippy_cfg} did not flag `{expected_fn}` via clippy::disallowed_methods:\n{stderr}",
                        )
                    self.assertGreaterEqual(
                        stderr.count("disallowed method"),
                        5,
                        f"{clippy_cfg} expected at least 5 disallowed_methods diagnostics:\n{stderr}",
                    )

        if probe_target.parent != sys_tmp:
            after_tmp = {entry.name for entry in sys_tmp.glob("clippy-probe-*")}
            self.assertEqual(after_tmp - before_tmp, set())


if __name__ == "__main__":
    unittest.main()
