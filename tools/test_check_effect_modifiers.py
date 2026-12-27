"""Unit tests for tools/check_effect_modifiers.py."""

from __future__ import annotations

import os
import subprocess
import tempfile
import unittest
from pathlib import Path

import baseline_guard
import check_effect_modifiers as cem


def _init_git_repo(root: Path) -> None:
    subprocess.run(["git", "-C", str(root), "init", "-q"], check=True)
    subprocess.run(["git", "-C", str(root), "config", "user.name", "Test"], check=True)
    subprocess.run(["git", "-C", str(root), "config", "user.email", "test@example.com"], check=True)


def _git_commit_all(root: Path, msg: str) -> None:
    subprocess.run(["git", "-C", str(root), "add", "-A"], check=True)
    subprocess.run(["git", "-C", str(root), "commit", "-q", "-m", msg], check=True)


def _detected_dota_dir() -> Path | None:
    env_dir = os.environ.get("DOTA_DIR") or os.environ.get("DOTAOSS_DOTA_PATH")
    if not env_dir:
        return None
    cand = Path(env_dir)
    try:
        cem.locate_libserver(cand)
        return cand
    except FileNotFoundError:
        return None


class CheckEffectModifiersTest(unittest.TestCase):
    def test_repo_passes_offline_check(self) -> None:
        errors, stats = cem.check(dota_dir=_detected_dota_dir())
        self.assertEqual(errors, [], f"unexpected errors: {errors}")
        self.assertGreater(stats["verified"], 900)
        self.assertLessEqual(stats["non_libserver"], 101)
        self.assertEqual(
            stats["live"],
            stats["verified"] + stats["non_libserver"] + stats["bota"],
        )

    def test_new_invented_modifier_trips_gate(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            ids = root / "ids.txt"
            ver = root / "verified.tsv"
            non = root / "non_libserver.tsv"
            ids.write_text(
                "effect 1 live modifier_stunned\n"
                "effect 2 live modifier_invented_fake_xyz\n",
                encoding="utf-8",
            )
            ver.write_text("modifier_stunned\t7029\n", encoding="utf-8")
            non.write_text("# empty\n", encoding="utf-8")
            errors, _ = cem.check(ids, ver, non, enforce_base=False)
            self.assertTrue(
                any("modifier_invented_fake_xyz" in e for e in errors),
                f"expected unverified modifier failure, got {errors}",
            )

    def test_bota_engine_own_effect_is_allowed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            ids = root / "ids.txt"
            ver = root / "verified.tsv"
            non = root / "non_libserver.tsv"
            ids.write_text(
                "effect 1 live modifier_stunned\n"
                "effect 2 live bota_lamp_off\n",
                encoding="utf-8",
            )
            ver.write_text("modifier_stunned\t7029\n", encoding="utf-8")
            non.write_text("# empty\n", encoding="utf-8")
            errors, stats = cem.check(ids, ver, non, enforce_base=False)
            self.assertEqual(errors, [])
            self.assertEqual(stats["bota"], 1)

    def test_stale_non_libserver_entry_fails_shrink_ratchet(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            ids = root / "ids.txt"
            ver = root / "verified.tsv"
            non = root / "non_libserver.tsv"
            ids.write_text(
                "effect 1 live modifier_stunned\n"
                "effect 67 retired modifier_lamp_on\n",
                encoding="utf-8",
            )
            ver.write_text("modifier_stunned\t7029\n", encoding="utf-8")
            non.write_text("67\tmodifier_lamp_on\n", encoding="utf-8")
            errors, _ = cem.check(ids, ver, non, enforce_base=False)
            self.assertTrue(
                any("stale" in e and "modifier_lamp_on" in e for e in errors),
                f"expected stale baseline error, got {errors}",
            )

    def test_live_libserver_verification_rejects_forged_and_mismatched_entries(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            dota = root / "game" / "dota"
            bin_dir = dota / "bin" / "linuxsteamrt64"
            bin_dir.mkdir(parents=True)
            (bin_dir / "libserver.so").write_bytes(
                b"\x00modifier_real_one\x00modifier_actually_real\x00"
            )
            ids = root / "ids.txt"
            ver = root / "verified.tsv"
            non = root / "non_libserver.tsv"
            ids.write_text(
                "effect 1 live modifier_real_one\n"
                "effect 2 live modifier_forged\n"
                "effect 3 live modifier_actually_real\n",
                encoding="utf-8",
            )
            ver.write_text(
                "modifier_forged\t7029\n"
                "modifier_real_one\t7029\n",
                encoding="utf-8",
            )
            non.write_text("3\tmodifier_actually_real\n", encoding="utf-8")
            errors, _ = cem.check(ids, ver, non, dota_dir=dota, enforce_base=False)
            self.assertTrue(
                any("modifier_forged" in e and "NOT found" in e for e in errors),
                f"expected forged verified error, got {errors}",
            )
            self.assertTrue(
                any("modifier_actually_real" in e and "DOES exist" in e for e in errors),
                f"expected mismatched non-libserver error, got {errors}",
            )

    def test_bootstrap_and_post_merge_subset_reject_growth_and_swaps(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            _init_git_repo(root)
            dota = root / "game" / "dota"
            bin_dir = dota / "bin" / "linuxsteamrt64"
            bin_dir.mkdir(parents=True)
            (bin_dir / "libserver.so").write_bytes(
                b"\x00modifier_real_one\x00modifier_real_two\x00"
            )
            ids = root / "crates/dotaoss_proto/registry/ids.txt"
            ver = root / "tools/verified_effect_modifiers.tsv"
            non = root / "tools/non_libserver_effects.tsv"
            for p in (ids, ver, non):
                p.parent.mkdir(parents=True, exist_ok=True)
            ids.write_text(
                "effect 1 live modifier_real_one\n"
                "effect 10 live modifier_legacy_a\n"
                "effect 11 live modifier_legacy_b\n",
                encoding="utf-8",
            )

            # 1. Initial-commit bootstrap (files absent on `main`).
            _git_commit_all(root, "base without effect manifests")
            subprocess.run(["git", "-C", str(root), "branch", "-M", "main"], check=True)

            ver.write_text("modifier_real_one\t7029\n", encoding="utf-8")
            non.write_text("10\tmodifier_legacy_a\n11\tmodifier_legacy_b\n", encoding="utf-8")
            ver_pin = baseline_guard.canonical_digest(["modifier_real_one"])
            non_pin = baseline_guard.canonical_digest(["10\tmodifier_legacy_a", "11\tmodifier_legacy_b"])

            # Exact bootstrap matches pass offline & live.
            errors, _ = cem.check(
                ids, ver, non,
                repo_root=root,
                bootstrap_verified_pin=ver_pin,
                bootstrap_non_libserver_pin=non_pin,
                git_ref="main",
            )
            self.assertEqual(errors, [])

            # Bootstrap 1-for-1 swap on non_libserver fails even in live mode!
            ids.write_text(
                "effect 1 live modifier_real_one\n"
                "effect 10 live modifier_legacy_a\n"
                "effect 11 retired modifier_legacy_b\n"
                "effect 12 live modifier_totally_fake_test\n",
                encoding="utf-8",
            )
            non.write_text("10\tmodifier_legacy_a\n12\tmodifier_totally_fake_test\n", encoding="utf-8")
            errors, _ = cem.check(
                ids, ver, non,
                dota_dir=dota,
                repo_root=root,
                bootstrap_verified_pin=ver_pin,
                bootstrap_non_libserver_pin=non_pin,
                git_ref="main",
            )
            self.assertTrue(any("bootstrap baseline" in e for e in errors), errors)

            # Bootstrap offline fake entry in verified_effect_modifiers.tsv fails!
            ids.write_text(
                "effect 1 live modifier_real_one\n"
                "effect 2 live modifier_planted_fake\n"
                "effect 10 live modifier_legacy_a\n"
                "effect 11 live modifier_legacy_b\n",
                encoding="utf-8",
            )
            ver.write_text("modifier_planted_fake\t7029\nmodifier_real_one\t7029\n", encoding="utf-8")
            non.write_text("10\tmodifier_legacy_a\n11\tmodifier_legacy_b\n", encoding="utf-8")
            errors, _ = cem.check(
                ids, ver, non,
                repo_root=root,
                bootstrap_verified_pin=ver_pin,
                bootstrap_non_libserver_pin=non_pin,
                git_ref="main",
            )
            self.assertTrue(any("bootstrap baseline" in e for e in errors), errors)

            # 2. Land the manifests on `main` (post-merge simulation).
            ids.write_text(
                "effect 1 live modifier_real_one\n"
                "effect 10 live modifier_legacy_a\n"
                "effect 11 live modifier_legacy_b\n",
                encoding="utf-8",
            )
            ver.write_text("modifier_real_one\t7029\n", encoding="utf-8")
            non.write_text("10\tmodifier_legacy_a\n11\tmodifier_legacy_b\n", encoding="utf-8")
            _git_commit_all(root, "land effect manifests on main")

            # Post-merge shrink of non_libserver (retiring 11) PASSES cleanly!
            ids.write_text(
                "effect 1 live modifier_real_one\n"
                "effect 10 live modifier_legacy_a\n"
                "effect 11 retired modifier_legacy_b\n",
                encoding="utf-8",
            )
            non.write_text("10\tmodifier_legacy_a\n", encoding="utf-8")
            errors, stats = cem.check(ids, ver, non, repo_root=root, git_ref="main")
            self.assertEqual(errors, [])
            self.assertEqual(stats["non_libserver"], 1)

            # Post-merge 1-for-1 swap on non_libserver (retire 11, add 12 fake) FAILS even live!
            ids.write_text(
                "effect 1 live modifier_real_one\n"
                "effect 10 live modifier_legacy_a\n"
                "effect 11 retired modifier_legacy_b\n"
                "effect 12 live modifier_totally_fake_test\n",
                encoding="utf-8",
            )
            non.write_text("10\tmodifier_legacy_a\n12\tmodifier_totally_fake_test\n", encoding="utf-8")
            errors, _ = cem.check(ids, ver, non, dota_dir=dota, repo_root=root, git_ref="main")
            self.assertTrue(
                any("not in the reviewed base" in e and "modifier_totally_fake_test" in e for e in errors),
                errors,
            )

            # Post-merge offline fake entry in verified_effect_modifiers.tsv FAILS!
            ids.write_text(
                "effect 1 live modifier_real_one\n"
                "effect 2 live modifier_planted_fake\n"
                "effect 10 live modifier_legacy_a\n"
                "effect 11 live modifier_legacy_b\n",
                encoding="utf-8",
            )
            ver.write_text("modifier_planted_fake\t7029\nmodifier_real_one\t7029\n", encoding="utf-8")
            non.write_text("10\tmodifier_legacy_a\n11\tmodifier_legacy_b\n", encoding="utf-8")
            errors, _ = cem.check(ids, ver, non, repo_root=root, git_ref="main")
            self.assertTrue(
                any("not in the reviewed base" in e and "modifier_planted_fake" in e for e in errors),
                errors,
            )

            # Post-merge live verification of a REAL libserver.so modifier PASSES with --dota-dir,
            # while offline mode rejects unreviewed additions until merged to base.
            ids.write_text(
                "effect 1 live modifier_real_one\n"
                "effect 2 live modifier_real_two\n"
                "effect 10 live modifier_legacy_a\n"
                "effect 11 live modifier_legacy_b\n",
                encoding="utf-8",
            )
            ver.write_text("modifier_real_one\t7029\nmodifier_real_two\t7029\n", encoding="utf-8")
            errors_live, _ = cem.check(ids, ver, non, dota_dir=dota, repo_root=root, git_ref="main")
            self.assertEqual(errors_live, [])
            errors_offline, _ = cem.check(ids, ver, non, repo_root=root, git_ref="main")
            self.assertTrue(
                any("not in the reviewed base" in e and "modifier_real_two" in e for e in errors_offline),
                errors_offline,
            )


if __name__ == "__main__":
    unittest.main()
