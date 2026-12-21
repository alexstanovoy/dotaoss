"""Compile-fail probe tests verifying `clippy.toml` `disallowed-methods` bans actually fire."""

from __future__ import annotations

import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

REPO_ROOT = Path(__file__).resolve().parents[1]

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
    def test_proto_wire_and_core_clippy_bans_catch_div_and_panicking_fixed_ratios(self):
        probe_target = (
            Path(os.environ["CARGO_TARGET_DIR"]) / "clippy-bans-probe"
            if os.environ.get("CARGO_TARGET_DIR")
            else None
        )
        proto_path = (REPO_ROOT / "crates/dotaoss_proto").as_posix()

        for crate_name in ("dotaoss_proto", "dotaoss_wire", "dotaoss_core"):
            clippy_cfg = REPO_ROOT / "crates" / crate_name / "clippy.toml"
            with self.subTest(crate=crate_name):
                with tempfile.TemporaryDirectory(prefix=f"clippy-probe-{crate_name}-") as tmp:
                    work = Path(tmp)
                    (work / "src").mkdir()
                    (work / "Cargo.toml").write_text(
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

                    target_dir = probe_target if probe_target is not None else work / "target"
                    result = subprocess.run(
                        [
                            "cargo",
                            "clippy",
                            "--offline",
                            "--manifest-path",
                            str(work / "Cargo.toml"),
                            "--target-dir",
                            str(target_dir),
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


if __name__ == "__main__":
    unittest.main()
