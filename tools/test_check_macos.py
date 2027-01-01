"""Tests for tools/check_macos.py."""

import contextlib
import io
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest import mock

import check_macos


class CheckMacosTests(unittest.TestCase):
    def test_missing_target_fails_with_install_hint(self):
        err = io.StringIO()
        with (
            mock.patch.object(check_macos.sys, "platform", "linux"),
            mock.patch.object(check_macos, "has_target_stdlib", return_value=False),
            contextlib.redirect_stderr(err),
        ):
            rc = check_macos.main(["-p", "dotaoss_lua"])
        self.assertEqual(rc, 1)
        self.assertIn(f"rustup target add {check_macos.TARGET}", err.getvalue())

    def test_linux_sets_stub_env_and_forwards_cargo_status(self):
        seen: dict[str, object] = {}

        def fake_run(cmd, *, cwd=None, env=None, check=False):
            seen["cmd"] = cmd
            seen["cwd"] = cwd
            seen["env"] = env
            return subprocess.CompletedProcess(cmd, 42)

        with tempfile.TemporaryDirectory() as tmp:
            with (
                mock.patch.object(check_macos.sys, "platform", "linux"),
                mock.patch.object(check_macos, "has_target_stdlib", return_value=True),
                mock.patch.object(check_macos, "stub_directory", return_value=Path(tmp)),
                mock.patch.object(check_macos.subprocess, "run", side_effect=fake_run),
            ):
                rc = check_macos.main(["-p", "dotaoss_lua", "--all-features"])
            self.assertEqual(rc, 42)
            self.assertEqual(seen["cwd"], check_macos.ROOT)
            self.assertEqual(
                seen["cmd"],
                [
                    "cargo",
                    "clippy",
                    "--locked",
                    "--target",
                    check_macos.TARGET,
                    "-p",
                    "dotaoss_lua",
                    "--all-features",
                    "--all-targets",
                    "--",
                    "-D",
                    "warnings",
                ],
            )
            env = seen["env"]
            self.assertEqual(env["CC_KNOWN_WRAPPER_CUSTOM"], "env")
            self.assertEqual(env["CC_aarch64_apple_darwin"], f"env {Path(tmp) / 'clang'}")
            self.assertEqual(env["AR_aarch64_apple_darwin"], str(Path(tmp) / "ar"))
            self.assertTrue((Path(tmp) / "clang").is_file())
            self.assertTrue((Path(tmp) / "ar").is_file())

    def test_darwin_runs_native_clippy_without_stubs(self):
        seen: dict[str, object] = {}

        def fake_run(cmd, *, cwd=None, env=None, check=False):
            seen["cmd"] = cmd
            seen["cwd"] = cwd
            seen["env"] = env
            return subprocess.CompletedProcess(cmd, 0)

        with (
            mock.patch.object(check_macos.sys, "platform", "darwin"),
            mock.patch.object(check_macos.subprocess, "run", side_effect=fake_run),
        ):
            rc = check_macos.main(["-p", "dotaoss_lua"])
        self.assertEqual(rc, 0)
        self.assertEqual(seen["cwd"], check_macos.ROOT)
        self.assertIsNone(seen["env"])
        self.assertEqual(
            seen["cmd"],
            ["cargo", "clippy", "--locked", "-p", "dotaoss_lua", "--all-targets", "--", "-D", "warnings"],
        )


if __name__ == "__main__":
    unittest.main()
