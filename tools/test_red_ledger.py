"""Unit tests for tools/red_ledger.py."""
from __future__ import annotations

import contextlib
import io
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import red_ledger as ledger
import scenarios_layout


def _touch_engine_file(root: Path, rel: str) -> None:
    path = root / rel
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text("// stub\n", encoding="utf-8")


class RedLedgerTests(unittest.TestCase):
    def _write_fixture(self, root: Path) -> tuple[Path, Path, Path]:
        test_file = root / "crates" / "dotaoss_scenarios" / "tests" / "heroes" / "demo.rs"
        test_file.parent.mkdir(parents=True)
        test_file.write_text(
            '#[test]\n'
            '#[ignore = "pv3 RED: broken on engine"]\n'
            'fn red_case_one() {}\n'
            '\n'
            '#[test]\n'
            'fn closed_case_plain() {}\n'
            '\n'
            '/// Doc comment ending with semicolon;\n'
            '#[test]\n'
            'fn quirk_case_two() {\n'
            '    s.observe(x).hp.expect_dota_bug("dota-742a-demo-bug", "reason").assert_eq(10);\n'
            '}\n',
            encoding="utf-8",
        )
        _touch_engine_file(root, "crates/dotaoss_sim/src/game/systems/cast.rs")
        ledger_path = root / "tools" / "red_ledger.tsv"
        ledger_path.parent.mkdir(parents=True)
        rows = [
            {
                "id": "S1-001",
                "unit": "hero:demo",
                "file:line": "crates/dotaoss_scenarios/tests/heroes/demo.rs:2",
                "test_fn": "red_case_one",
                "initial_verdict": "REAL_LOCAL",
                "synthesis_verdict": "REAL_LOCAL",
                "final_verdict": "REAL_LOCAL",
                "arch_or_dec_id": "LOCAL",
                "wave_id": "ORDER",
                "engine_site": "crates/dotaoss_sim/src/game/systems/cast.rs:1",
                "evidence_kind": "pv3",
                "status": "OPEN",
                "closed_by": "-",
                "diagnosis": "demo open red",
            },
            {
                "id": "S1-002",
                "unit": "hero:demo",
                "file:line": "crates/dotaoss_scenarios/tests/heroes/demo.rs:6",
                "test_fn": "closed_case_plain",
                "initial_verdict": "TEST_ARTIFACT_OR_FP",
                "synthesis_verdict": "TEST_ARTIFACT_OR_FP",
                "final_verdict": "TEST_ARTIFACT_OR_FP",
                "arch_or_dec_id": "T0-KIT",
                "wave_id": "T0-KIT",
                "engine_site": "crates/dotaoss_scenarios/tests/heroes/demo.rs:6",
                "evidence_kind": "probe",
                "status": "CLOSED",
                "closed_by": "T0-KIT",
                "diagnosis": "demo closed plain",
            },
            {
                "id": "S2-001",
                "unit": "hero:demo",
                "file:line": "crates/dotaoss_scenarios/tests/heroes/demo.rs:10",
                "test_fn": "quirk_case_two",
                "initial_verdict": "DOTA_BUG_OR_QUIRK",
                "synthesis_verdict": "DOTA_BUG_OR_QUIRK",
                "final_verdict": "DOTA_BUG_OR_QUIRK",
                "arch_or_dec_id": "DEC-05",
                "wave_id": "T0-KIT",
                "engine_site": "crates/dotaoss_scenarios/tests/heroes/demo.rs:10",
                "evidence_kind": "probe",
                "status": "CLOSED",
                "closed_by": "T0-KIT",
                "diagnosis": "demo quirk closed",
            },
        ]
        ledger.save_ledger(ledger_path, rows)
        quirks_path = root / "tools" / "valve_quirks.tsv"
        quirks_path.write_text(
            "bug_id\tred_id\tdota_build\tscenario_file\ttest_fn\tdotaoss_rule\tlive_dota_bug\n"
            "dota-742a-demo-bug\tS2-001\tbuild 7029\tcrates/dotaoss_scenarios/tests/heroes/demo.rs\tquirk_case_two\tclean\tbug\n",
            encoding="utf-8",
        )
        return test_file, ledger_path, quirks_path

    def test_live_repo_passes_red_ledger_check(self) -> None:
        self.assertEqual(
            ledger.cmd_check(ledger.ROOT, ledger.DEFAULT_LEDGER, ledger.DEFAULT_QUIRKS),
            0,
        )

    def test_check_and_unignore_lifecycle_including_run_pending(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            test_file, ledger_path, quirks_path = self._write_fixture(root)
            # Add a second OPEN row owned by another wave that will pass under --run-pending.
            test_file.write_text(
                test_file.read_text(encoding="utf-8")
                + '\n#[test]\n#[ignore = "pv3 RED: bonus passing"]\nfn bonus_red() {}\n'
                + '\n#[test]\n#[ignore = "pv3 RED: still failing"]\nfn still_failing_red() {}\n',
                encoding="utf-8",
            )
            _touch_engine_file(root, "crates/dotaoss_sim/src/game/systems/item_runtime.rs")
            rows = ledger.load_ledger(ledger_path)
            for rid, fn_name in (("S3-001", "bonus_red"), ("S3-002", "still_failing_red")):
                rows.append({
                    "id": rid,
                    "unit": "hero:demo",
                    "file:line": "crates/dotaoss_scenarios/tests/heroes/demo.rs:15",
                    "test_fn": fn_name,
                    "initial_verdict": "REAL_LOCAL",
                    "synthesis_verdict": "REAL_LOCAL",
                    "final_verdict": "REAL_LOCAL",
                    "arch_or_dec_id": "LOCAL",
                    "wave_id": "ITEMS",
                    "engine_site": "crates/dotaoss_sim/src/game/systems/item_runtime.rs:2",
                    "evidence_kind": "pv3",
                    "status": "OPEN",
                    "closed_by": "-",
                    "diagnosis": "bonus test",
                })
            ledger.save_ledger(ledger_path, rows)
            self.assertEqual(ledger.cmd_check(root, ledger_path, quirks_path), 0)

            # Dry run leaves file and ledger untouched.
            self.assertEqual(
                ledger.cmd_unignore(root, ledger_path, "ORDER", include_ids=[], dry_run=True), 0
            )
            self.assertIn('#[ignore = "pv3 RED: broken on engine"]', test_file.read_text(encoding="utf-8"))

            # Real run with --run-pending closes ORDER's own row AND bonus_red, leaving still_failing_red OPEN.
            def fake_pending(_root: Path, remaining: list[dict[str, str]]) -> set[tuple[str, str]]:
                rem_fns = {r["test_fn"] for r in remaining}
                self.assertIn("bonus_red", rem_fns)
                self.assertIn("still_failing_red", rem_fns)
                return {("crates/dotaoss_scenarios/tests/heroes/demo.rs", "bonus_red")}

            self.assertEqual(
                ledger.cmd_unignore(
                    root,
                    ledger_path,
                    "ORDER",
                    include_ids=[],
                    dry_run=False,
                    run_pending=True,
                    pending_finder=fake_pending,
                ),
                0,
            )
            updated = {r["id"]: r for r in ledger.load_ledger(ledger_path)}
            self.assertEqual(updated["S1-001"]["status"], "CLOSED")
            self.assertEqual(updated["S1-001"]["closed_by"], "ORDER")
            self.assertEqual(updated["S3-001"]["status"], "CLOSED")
            self.assertEqual(updated["S3-001"]["closed_by"], "ORDER")
            self.assertEqual(updated["S3-002"]["status"], "OPEN")
            self.assertEqual(ledger.cmd_check(root, ledger_path, quirks_path), 0)

    def test_check_catches_all_ten_mutants_m1_through_m10(self) -> None:
        # M1: stray pv3 RED ignore in dotaoss_scenarios not in ledger
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            tf, lp, qp = self._write_fixture(root)
            tf.write_text(
                tf.read_text(encoding="utf-8") + '\n#[test]\n#[ignore = "pv3 RED: stray"]\nfn stray() {}\n',
                encoding="utf-8",
            )
            self.assertEqual(ledger.cmd_check(root, lp, qp), 1)

        # M2: OPEN ledger row whose ignore was removed
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            tf, lp, qp = self._write_fixture(root)
            tf.write_text(tf.read_text(encoding="utf-8").replace('#[ignore = "pv3 RED: broken on engine"]\n', ""), encoding="utf-8")
            self.assertEqual(ledger.cmd_check(root, lp, qp), 1)

        # M3: quirk test still #[ignore]d
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            tf, lp, qp = self._write_fixture(root)
            tf.write_text(tf.read_text(encoding="utf-8").replace("#[test]\nfn quirk_case_two()", "#[test]\n#[ignore]\nfn quirk_case_two()"), encoding="utf-8")
            self.assertEqual(ledger.cmd_check(root, lp, qp), 1)

        # M4: #[should_panic] above a doc comment ending in ';'
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            tf, lp, qp = self._write_fixture(root)
            tf.write_text(
                tf.read_text(encoding="utf-8").replace(
                    "/// Doc comment ending with semicolon;\n#[test]\nfn quirk_case_two()",
                    "#[should_panic]\n/// Doc comment ending with semicolon;\n#[test]\nfn quirk_case_two()",
                ),
                encoding="utf-8",
            )
            self.assertEqual(ledger.cmd_check(root, lp, qp), 1)

        # M5: #[should_panic] on a CLOSED non-quirk test
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            tf, lp, qp = self._write_fixture(root)
            tf.write_text(
                tf.read_text(encoding="utf-8").replace("#[test]\nfn closed_case_plain()", "#[test]\n#[should_panic]\nfn closed_case_plain()"),
                encoding="utf-8",
            )
            self.assertEqual(ledger.cmd_check(root, lp, qp), 1)

        # M6: CLOSED row's test fn renamed or deleted
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            tf, lp, qp = self._write_fixture(root)
            tf.write_text(tf.read_text(encoding="utf-8").replace("fn closed_case_plain()", "fn renamed_case()"), encoding="utf-8")
            self.assertEqual(ledger.cmd_check(root, lp, qp), 1)

        # M7: quirk loses expect_dota_bug(...) call while bug_id survives only in a comment
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            tf, lp, qp = self._write_fixture(root)
            tf.write_text(
                tf.read_text(encoding="utf-8").replace(
                    '    s.observe(x).hp.expect_dota_bug("dota-742a-demo-bug", "reason").assert_eq(10);',
                    '    // bug id dota-742a-demo-bug only in comment\n    s.observe(x).hp.assert_eq(10);',
                ),
                encoding="utf-8",
            )
            self.assertEqual(ledger.cmd_check(root, lp, qp), 1)

        # M8: #[should_panic] directly above quirk fn
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            tf, lp, qp = self._write_fixture(root)
            tf.write_text(
                tf.read_text(encoding="utf-8").replace("#[test]\nfn quirk_case_two()", "#[test]\n#[should_panic]\nfn quirk_case_two()"),
                encoding="utf-8",
            )
            self.assertEqual(ledger.cmd_check(root, lp, qp), 1)

        # M9: #[cfg_attr(all(), should_panic)] on CLOSED/quirk test
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            tf, lp, qp = self._write_fixture(root)
            tf.write_text(
                tf.read_text(encoding="utf-8").replace(
                    "#[test]\nfn closed_case_plain()",
                    "#[test]\n#[cfg_attr(all(), should_panic)]\nfn closed_case_plain()",
                ),
                encoding="utf-8",
            )
            self.assertEqual(ledger.cmd_check(root, lp, qp), 1)

        # M10: stray pv3 RED ignore outside crates/dotaoss_scenarios/
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            _tf, lp, qp = self._write_fixture(root)
            other = root / "crates" / "dotaoss_world" / "src" / "extra.rs"
            other.parent.mkdir(parents=True)
            other.write_text('#[test]\n#[ignore = "pv3 RED: hidden outside scenarios"]\nfn sneaky() {}\n', encoding="utf-8")
            self.assertEqual(ledger.cmd_check(root, lp, qp), 1)

    def test_claim_prevents_collisions_normalizes_paths_and_supports_worktree_env(self) -> None:
        self.assertEqual(ledger.normalize_rel_path("./crates/foo.rs"), "crates/foo.rs")
        self.assertEqual(ledger.normalize_rel_path(".github/workflows/ci.yml"), ".github/workflows/ci.yml")
        with self.assertRaises(ValueError):
            ledger.normalize_rel_path("../escape.rs")

        with tempfile.TemporaryDirectory() as td:
            claims = Path(td) / "claims.tsv"
            self.assertEqual(ledger.cmd_claim(claims, "W1-ORD", "./.github/ci.yml", release=False, list_only=False), 0)
            self.assertEqual(ledger.cmd_claim(claims, "W1-ORD", ".github/ci.yml", release=False, list_only=False), 0)
            self.assertEqual(ledger.cmd_claim(claims, "W1-DMG", ".github/ci.yml", release=False, list_only=False), 1)
            # Releasing with unnormalized ./ prefix must still match and release cleanly.
            self.assertEqual(ledger.cmd_claim(claims, "W1-ORD", "./.github/ci.yml", release=True, list_only=False), 0)
            self.assertEqual(ledger.cmd_claim(claims, "W1-DMG", ".github/ci.yml", release=False, list_only=False), 0)

            # Env override takes precedence for cross-clone coordination.
            with patch.dict(os.environ, {"DOTAOSS_RED_CLAIMS_FILE": str(claims)}):
                self.assertEqual(ledger.default_claims_path(Path(td)), claims.resolve())

            # Git worktree where `.git` is a file resolves via `--git-common-dir` without crashing.
            wt_root = Path(td) / "wt"
            common_dir = Path(td) / "main_repo" / ".git"
            wt_root.mkdir()
            common_dir.mkdir(parents=True)
            (wt_root / ".git").write_text(f"gitdir: {common_dir}\n", encoding="utf-8")
            fake_proc = subprocess.CompletedProcess(args=[], returncode=0, stdout=str(common_dir) + "\n", stderr="")
            with patch.dict(os.environ, {}, clear=False):
                os.environ.pop("DOTAOSS_RED_CLAIMS_FILE", None)
                with patch.object(subprocess, "run", return_value=fake_proc):
                    resolved = ledger.default_claims_path(wt_root)
            self.assertEqual(resolved, common_dir / "red_ledger_claims.tsv")

    def test_registries_diff_enforces_append_only_namespaced_ids_and_strict_claims(self) -> None:
        # Strict claims parser ignores comments/prose, supports namespaced & wildcard claims, and respects lane filter.
        claims_text = (
            "# Updated 2026-12-21\n"
            "W1-ORD\thero 128\n"
            "W1-ORD\t43\n"
            "W1-DMG\tability\t128\n"
            "field AbilityView 14\n"
            "45\n"
            "prose with 999 ignored\n"
        )
        self.assertEqual(
            ledger.parse_id_claims(claims_text),
            {("hero", "128"), ("", "43"), ("ability", "128"), ("field:AbilityView", "14"), ("", "45")},
        )
        self.assertEqual(
            ledger.parse_id_claims(claims_text, lane="W1-ORD"),
            {("hero", "128"), ("", "43"), ("field:AbilityView", "14"), ("", "45")},
        )

        # Appending `hero 128` PASSES even when `ability 128` and `effect 128` already exist in base ids.txt.
        hero_append_diff = (
            "diff --git a/crates/dotaoss_proto/registry/ids.txt b/crates/dotaoss_proto/registry/ids.txt\n"
            "--- a/crates/dotaoss_proto/registry/ids.txt\n"
            "+++ b/crates/dotaoss_proto/registry/ids.txt\n"
            "@@ -100,0 +101,1 @@\n"
            "+hero 128 live npc_dota_hero_x\n"
        )
        base_ids = {
            "crates/dotaoss_proto/registry/ids.txt": {
                ("hero", "127"),
                ("ability", "128"),
                ("effect", "128"),
            }
        }
        self.assertEqual(
            ledger.check_append_only_diff(
                hero_append_diff,
                existing_ids_by_file=base_ids,
                claimed_ids={("hero", "128")},
            ),
            [],
        )
        # Duplicating an existing `(kind, id)` in base ids.txt FAILS.
        hero_dup_base = hero_append_diff.replace("hero 128", "hero 127")
        self.assertEqual(
            len(ledger.check_append_only_diff(hero_dup_base, existing_ids_by_file=base_ids)),
            1,
        )
        # Claim for `ability 128` must NOT satisfy `hero 128`.
        self.assertEqual(
            len(ledger.check_append_only_diff(hero_append_diff, claimed_ids={("ability", "128")})),
            1,
        )
        # Duplicate `(kind, id)` within the same diff FAILS even without claims.
        dup_diff = hero_append_diff + "+hero 128 live npc_dota_hero_dup\n"
        self.assertEqual(len(ledger.check_append_only_diff(dup_diff)), 1)

        # Post-freeze `wire.txt`: trailing enum variants and brand-new types PASS; adding a field
        # to an existing frozen struct or adding a non-trailing enum variant FAILS.
        wire_ok_diff = (
            "diff --git a/crates/dotaoss_proto/registry/wire.txt b/crates/dotaoss_proto/registry/wire.txt\n"
            "--- a/crates/dotaoss_proto/registry/wire.txt\n"
            "+++ b/crates/dotaoss_proto/registry/wire.txt\n"
            "@@ -10,0 +11,3 @@\n"
            "+variant Cheat 5 Extra\n"
            "+variant LaterFact 0 Note {}\n"
            "+field LaterFact::Note 0 code: u32\n"
        )
        base_wire = {
            "crates/dotaoss_proto/registry/wire.txt": {
                ("field:AbilityView", "13"),
                ("field:OtherView", "14"),
                ("variant:Cheat", "4"),
                ("variant:OtherEnum", "5"),
            }
        }
        self.assertEqual(
            ledger.check_append_only_diff(
                wire_ok_diff,
                existing_ids_by_file=base_wire,
                claimed_ids={
                    ("variant:Cheat", "5"),
                    ("variant:LaterFact", "0"),
                    ("field:LaterFact::Note", "0"),
                },
            ),
            [],
        )
        # Adding a new field to an already-frozen struct FAILS.
        wire_frozen_field = (
            "diff --git a/crates/dotaoss_proto/registry/wire.txt b/crates/dotaoss_proto/registry/wire.txt\n"
            "--- a/crates/dotaoss_proto/registry/wire.txt\n"
            "+++ b/crates/dotaoss_proto/registry/wire.txt\n"
            "@@ -10,0 +11,1 @@\n"
            "+field AbilityView 14 extra: bool\n"
        )
        self.assertEqual(
            len(ledger.check_append_only_diff(wire_frozen_field, existing_ids_by_file=base_wire)),
            1,
        )
        # Non-trailing (gapped or earlier) enum variant FAILS.
        wire_gapped_variant = (
            "diff --git a/crates/dotaoss_proto/registry/wire.txt b/crates/dotaoss_proto/registry/wire.txt\n"
            "--- a/crates/dotaoss_proto/registry/wire.txt\n"
            "+++ b/crates/dotaoss_proto/registry/wire.txt\n"
            "@@ -10,0 +11,1 @@\n"
            "+variant Cheat 6 SkippedFive\n"
        )
        self.assertEqual(
            len(ledger.check_append_only_diff(wire_gapped_variant, existing_ids_by_file=base_wire)),
            1,
        )

        # Lawful live -> retired transition in ids.txt + matching rust-names.txt cleanup PASSES.
        retire_diff = (
            "diff --git a/crates/dotaoss_proto/registry/ids.txt b/crates/dotaoss_proto/registry/ids.txt\n"
            "--- a/crates/dotaoss_proto/registry/ids.txt\n"
            "+++ b/crates/dotaoss_proto/registry/ids.txt\n"
            "@@ -10,1 +10,1 @@\n"
            "-effect 128 live modifier_wrong_name\n"
            "+effect 128 retired modifier_wrong_name\n"
            "@@ -100,0 +100,1 @@\n"
            "+effect 129 live modifier_right_name\n"
            "diff --git a/crates/dotaoss_proto/registry/rust-names.txt b/crates/dotaoss_proto/registry/rust-names.txt\n"
            "--- a/crates/dotaoss_proto/registry/rust-names.txt\n"
            "+++ b/crates/dotaoss_proto/registry/rust-names.txt\n"
            "@@ -50,1 +50,0 @@\n"
            "-effect modifier_wrong_name OLD_CONST\n"
            "@@ -90,0 +90,1 @@\n"
            "+effect modifier_right_name OLD_CONST\n"
        )
        self.assertEqual(
            ledger.check_append_only_diff(retire_diff, existing_ids_by_file=base_ids),
            [],
        )
        # Renaming a key in place or un-retiring (retired -> live) FAILS.
        in_place_rename = (
            "diff --git a/crates/dotaoss_proto/registry/ids.txt b/crates/dotaoss_proto/registry/ids.txt\n"
            "--- a/crates/dotaoss_proto/registry/ids.txt\n"
            "+++ b/crates/dotaoss_proto/registry/ids.txt\n"
            "@@ -10,1 +10,1 @@\n"
            "-effect 128 live modifier_wrong_name\n"
            "+effect 128 live modifier_right_name\n"
        )
        self.assertGreater(
            len(ledger.check_append_only_diff(in_place_rename, existing_ids_by_file=base_ids)),
            0,
        )
        unretire_diff = (
            "diff --git a/crates/dotaoss_proto/registry/ids.txt b/crates/dotaoss_proto/registry/ids.txt\n"
            "--- a/crates/dotaoss_proto/registry/ids.txt\n"
            "+++ b/crates/dotaoss_proto/registry/ids.txt\n"
            "@@ -10,1 +10,1 @@\n"
            "-effect 128 retired modifier_wrong_name\n"
            "+effect 128 live modifier_wrong_name\n"
        )
        self.assertGreater(
            len(ledger.check_append_only_diff(unretire_diff, existing_ids_by_file=base_ids)),
            0,
        )
        # Retiring an ID and re-adding the same key live under a new number (renumbering) FAILS.
        renumber_diff = (
            "diff --git a/crates/dotaoss_proto/registry/ids.txt b/crates/dotaoss_proto/registry/ids.txt\n"
            "--- a/crates/dotaoss_proto/registry/ids.txt\n"
            "+++ b/crates/dotaoss_proto/registry/ids.txt\n"
            "@@ -10,1 +10,1 @@\n"
            "-ability 19 live kobold_disarm\n"
            "+ability 19 retired kobold_disarm\n"
            "@@ -200,0 +200,1 @@\n"
            "+ability 943 live kobold_disarm\n"
        )
        renumber_probs = ledger.check_append_only_diff(
            renumber_diff, existing_ids_by_file=base_ids
        )
        self.assertTrue(
            any("renumbered key ability kobold_disarm" in p for p in renumber_probs),
            f"expected renumbered-key error, got {renumber_probs!r}",
        )
        # Adding a key that already exists in base ids.txt under a new number also FAILS.
        dup_base_key_diff = (
            "diff --git a/crates/dotaoss_proto/registry/ids.txt b/crates/dotaoss_proto/registry/ids.txt\n"
            "--- a/crates/dotaoss_proto/registry/ids.txt\n"
            "+++ b/crates/dotaoss_proto/registry/ids.txt\n"
            "@@ -200,0 +200,1 @@\n"
            "+ability 943 live kobold_disarm\n"
        )
        self.assertTrue(
            ledger.check_append_only_diff(
                dup_base_key_diff,
                existing_ids_by_file=base_ids,
                existing_keys_by_file={
                    "crates/dotaoss_proto/registry/ids.txt": {("ability", "kobold_disarm")}
                },
            )
        )
        # Swapping Rust names of two live effects/abilities/items FAILS (with or without retirements).
        for space, k1, k2 in [
            ("effect", "modifier_a", "modifier_b"),
            ("ability", "ability_a", "ability_b"),
            ("item", "item_a", "item_b"),
        ]:
            swap_diff = (
                "diff --git a/crates/dotaoss_proto/registry/rust-names.txt "
                "b/crates/dotaoss_proto/registry/rust-names.txt\n"
                "--- a/crates/dotaoss_proto/registry/rust-names.txt\n"
                "+++ b/crates/dotaoss_proto/registry/rust-names.txt\n"
                "@@ -10,2 +10,2 @@\n"
                f"-{space} {k1} FOO\n"
                f"-{space} {k2} BAR\n"
                f"+{space} {k1} BAR\n"
                f"+{space} {k2} FOO\n"
            )
            self.assertGreaterEqual(
                len(ledger.check_append_only_diff(swap_diff, existing_ids_by_file=base_ids)),
                2,
                f"expected swap failure for {space}",
            )
            swap_with_unrelated_retire = (
                "diff --git a/crates/dotaoss_proto/registry/ids.txt "
                "b/crates/dotaoss_proto/registry/ids.txt\n"
                "--- a/crates/dotaoss_proto/registry/ids.txt\n"
                "+++ b/crates/dotaoss_proto/registry/ids.txt\n"
                "@@ -5,1 +5,1 @@\n"
                f"-{space} 999 live unrelated_old\n"
                f"+{space} 999 retired unrelated_old\n"
                + swap_diff
            )
            self.assertGreaterEqual(
                len(
                    ledger.check_append_only_diff(
                        swap_with_unrelated_retire, existing_ids_by_file=base_ids
                    )
                ),
                2,
                f"expected swap failure with unrelated retirement for {space}",
            )
        # Rebinding a live key to a symbol freed by a retired key in the same diff PASSES.
        lawful_rebind_diff = (
            "diff --git a/crates/dotaoss_proto/registry/ids.txt b/crates/dotaoss_proto/registry/ids.txt\n"
            "--- a/crates/dotaoss_proto/registry/ids.txt\n"
            "+++ b/crates/dotaoss_proto/registry/ids.txt\n"
            "@@ -10,1 +10,1 @@\n"
            "-effect 447 live modifier_drow_ranger_trueshot_aura\n"
            "+effect 447 retired modifier_drow_ranger_trueshot_aura\n"
            "@@ -200,0 +200,1 @@\n"
            "+effect 1135 live modifier_drow_ranger_marksmanship\n"
            "diff --git a/crates/dotaoss_proto/registry/rust-names.txt b/crates/dotaoss_proto/registry/rust-names.txt\n"
            "--- a/crates/dotaoss_proto/registry/rust-names.txt\n"
            "+++ b/crates/dotaoss_proto/registry/rust-names.txt\n"
            "@@ -50,2 +50,1 @@\n"
            "-effect modifier_drow_ranger_trueshot_aura PRECISION_AURA_BUFF\n"
            "-effect modifier_drow_ranger_marksmanship_aura_bonus MARKSMANSHIP_ACTIVE\n"
            "+effect modifier_drow_ranger_marksmanship_aura_bonus PRECISION_AURA_BUFF\n"
            "@@ -90,0 +90,1 @@\n"
            "+effect modifier_drow_ranger_marksmanship MARKSMANSHIP_ACTIVE\n"
        )
        self.assertEqual(
            ledger.check_append_only_diff(lawful_rebind_diff, existing_ids_by_file=base_ids),
            [],
        )
        wire_dup = wire_ok_diff + "+field AbilityView 13 clash: bool\n"
        self.assertEqual(
            len(ledger.check_append_only_diff(wire_dup, existing_ids_by_file=base_wire)),
            1,
        )

        bad_diff = (
            "--- a/crates/dotaoss_proto/registry/ids.txt\n"
            "+++ b/crates/dotaoss_proto/registry/ids.txt\n"
            "@@ -10,1 +10,1 @@\n"
            "-hero 10 live npc_dota_hero_old\n"
            "+hero 10 live npc_dota_hero_renamed\n"
        )
        self.assertGreaterEqual(len(ledger.check_append_only_diff(bad_diff)), 1)

    def test_registries_rejects_live_rust_name_rename_with_unrelated_retirement(self) -> None:
        base_ids = {"crates/dotaoss_proto/registry/ids.txt": {("effect", "128")}}
        for space, key in [("effect", "modifier_a"), ("ability", "ability_a"), ("item", "item_a")]:
            ids_hdr = (
                "diff --git a/crates/dotaoss_proto/registry/ids.txt "
                "b/crates/dotaoss_proto/registry/ids.txt\n"
                "--- a/crates/dotaoss_proto/registry/ids.txt\n"
                "+++ b/crates/dotaoss_proto/registry/ids.txt\n"
                f"@@ -5,1 +5,1 @@\n-{space} 999 live unrelated_old\n"
                f"+{space} 999 retired unrelated_old\n"
                "diff --git a/crates/dotaoss_proto/registry/rust-names.txt "
                "b/crates/dotaoss_proto/registry/rust-names.txt\n"
                "--- a/crates/dotaoss_proto/registry/rust-names.txt\n"
                "+++ b/crates/dotaoss_proto/registry/rust-names.txt\n"
            )
            rename_diff = ids_hdr + f"@@ -10,1 +10,1 @@\n-{space} {key} FOO\n+{space} {key} NEW\n"
            self.assertEqual(
                len(ledger.check_append_only_diff(rename_diff, existing_ids_by_file=base_ids)),
                1,
                f"expected live rename failure with unrelated retirement for {space}",
            )
            hijack_diff = (
                ids_hdr
                + f"@@ -10,2 +10,1 @@\n-{space} unrelated_old UNRELATED_SYM\n"
                + f"-{space} {key} FOO\n+{space} {key} UNRELATED_SYM\n"
            )
            self.assertEqual(
                len(ledger.check_append_only_diff(hijack_diff, existing_ids_by_file=base_ids)),
                1,
                f"expected live rename failure when dropping old symbol for {space}",
            )
        # Lawful promotion of a previously table-only (`-`) live key to a retired key's symbol PASSES.
        promote_diff = (
            "diff --git a/crates/dotaoss_proto/registry/ids.txt b/crates/dotaoss_proto/registry/ids.txt\n"
            "--- a/crates/dotaoss_proto/registry/ids.txt\n+++ b/crates/dotaoss_proto/registry/ids.txt\n"
            "@@ -5,1 +5,1 @@\n-effect 675 live modifier_silencer_brain_drain_loss\n"
            "+effect 675 retired modifier_silencer_brain_drain_loss\n"
            "diff --git a/crates/dotaoss_proto/registry/rust-names.txt b/crates/dotaoss_proto/registry/rust-names.txt\n"
            "--- a/crates/dotaoss_proto/registry/rust-names.txt\n+++ b/crates/dotaoss_proto/registry/rust-names.txt\n"
            "@@ -10,1 +10,1 @@\n-effect modifier_silencer_brain_drain_permanent_debuff -\n"
            "+effect modifier_silencer_brain_drain_permanent_debuff BRAIN_DRAIN_LOSS\n"
        )
        self.assertEqual(ledger.check_append_only_diff(promote_diff, existing_ids_by_file=base_ids), [])

    def test_run_pending_derives_all_targets_from_test_groups_toml_and_matches_full_path(self) -> None:
        # Verify real repo test_groups.toml maps multi-target groups completely (combat, economy, oracle).
        group_targets = ledger.load_scenario_targets_by_group(ledger.ROOT)
        self.assertEqual(
            [t for t, _ in group_targets["game_abilities"]],
            ["combat", "interactions"],
        )
        self.assertEqual(
            [t for t, _ in group_targets["game_match"]],
            ["economy", "modes"],
        )
        self.assertEqual(
            [t for t, _ in group_targets["scenario_contracts"]],
            ["contracts", "oracle"],
        )

        # Simulate an OPEN row in `combat/casting.rs` (like S1-001) plus a same-named fn in `combat/attacks.rs`.
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            (root / "tools").mkdir(parents=True)
            (root / "tools" / "test_groups.toml").write_text(
                (ledger.ROOT / "tools" / "test_groups.toml").read_text(encoding="utf-8"),
                encoding="utf-8",
            )
            casting_rs = root / "crates" / "dotaoss_scenarios" / "tests" / "combat" / "casting.rs"
            attacks_rs = root / "crates" / "dotaoss_scenarios" / "tests" / "combat" / "attacks.rs"
            casting_rs.parent.mkdir(parents=True)
            casting_rs.write_text(
                '#[test]\n#[ignore = "pv3 RED: S1-001"]\nfn shared_name_case() {}\n',
                encoding="utf-8",
            )
            attacks_rs.write_text(
                '#[test]\n#[ignore = "pv3 RED: other file"]\nfn shared_name_case() {}\n',
                encoding="utf-8",
            )
            ledger_path = root / "tools" / "red_ledger.tsv"
            rows = [
                {
                    "id": "S1-001",
                    "unit": "combat:casting",
                    "file:line": "crates/dotaoss_scenarios/tests/combat/casting.rs:2",
                    "test_fn": "shared_name_case",
                    "initial_verdict": "REAL_LOCAL",
                    "synthesis_verdict": "REAL_LOCAL",
                    "final_verdict": "REAL_LOCAL",
                    "arch_or_dec_id": "LOCAL",
                    "wave_id": "ORDER",
                    "engine_site": "crates/dotaoss_world/src/game/systems/cast.rs:1",
                    "evidence_kind": "pv3",
                    "status": "OPEN",
                    "closed_by": "-",
                    "diagnosis": "casting case",
                },
                {
                    "id": "S1-999",
                    "unit": "combat:attacks",
                    "file:line": "crates/dotaoss_scenarios/tests/combat/attacks.rs:2",
                    "test_fn": "shared_name_case",
                    "initial_verdict": "REAL_LOCAL",
                    "synthesis_verdict": "REAL_LOCAL",
                    "final_verdict": "REAL_LOCAL",
                    "arch_or_dec_id": "LOCAL",
                    "wave_id": "HIT",
                    "engine_site": "crates/dotaoss_world/src/game/systems/hitting.rs:1",
                    "evidence_kind": "pv3",
                    "status": "OPEN",
                    "closed_by": "-",
                    "diagnosis": "attacks case",
                },
            ]
            ledger.save_ledger(ledger_path, rows)

            calls: list[list[str]] = []

            def fake_run(cmd: list[str], **_kwargs: object) -> subprocess.CompletedProcess[str]:
                calls.append(cmd)
                if "test_groups.py" in " ".join(cmd):
                    return subprocess.CompletedProcess(cmd, 0, "groups game_abilities\n", "")
                if "--test" in cmd and cmd[cmd.index("--test") + 1] == "combat":
                    return subprocess.CompletedProcess(
                        cmd, 0, "test casting::shared_name_case ... ok\n", ""
                    )
                return subprocess.CompletedProcess(cmd, 0, "", "")

            with patch.object(subprocess, "run", side_effect=fake_run):
                rc = ledger.cmd_unignore(
                    root,
                    ledger_path,
                    "VIEW",
                    include_ids=[],
                    dry_run=False,
                    run_pending=True,
                )
            self.assertEqual(rc, 0)
            # Confirm cargo test was invoked against `--test combat` with casting:: filter
            # and `--no-fail-fast` BEFORE `--` (cargo flag, never passed to libtest).
            combat_cmds = [c for c in calls if "--test" in c and c[c.index("--test") + 1] == "combat"]
            self.assertEqual(len(combat_cmds), 1)
            cmd = combat_cmds[0]
            sep = cmd.index("--")
            cargo_args = cmd[:sep]
            libtest_args = cmd[sep + 1 :]
            self.assertIn("--no-fail-fast", cargo_args)
            self.assertNotIn("--no-fail-fast", libtest_args)
            self.assertIn("--ignored", libtest_args)
            self.assertIn("casting::", libtest_args)

            updated = {r["id"]: r for r in ledger.load_ledger(ledger_path)}
            self.assertEqual(updated["S1-001"]["status"], "CLOSED")
            self.assertEqual(updated["S1-001"]["closed_by"], "VIEW")
            # Same-named fn in `combat/attacks.rs` must NOT be falsely closed!
            self.assertEqual(updated["S1-999"]["status"], "OPEN")
            self.assertNotIn("pv3 RED", casting_rs.read_text(encoding="utf-8"))
            self.assertIn("pv3 RED", attacks_rs.read_text(encoding="utf-8"))

    def test_check_enforces_valid_wave_id_and_lane_file_ownership(self) -> None:
        base_row = {
            "id": "T-001",
            "unit": "hero:invoker",
            "file:line": "crates/dotaoss_scenarios/tests/heroes/invoker/orbs.rs:1",
            "test_fn": "case_a",
            "initial_verdict": "REAL_LOCAL",
            "synthesis_verdict": "REAL_LOCAL",
            "final_verdict": "REAL_LOCAL",
            "arch_or_dec_id": "LOCAL",
            "wave_id": "K04",
            "engine_site": "crates/dotaoss_world/src/game/systems/invoker_spells.rs:10",
            "evidence_kind": "pv3",
            "status": "OPEN",
            "closed_by": "-",
            "diagnosis": "demo",
        }
        # Valid companion file in K04 (invoker_spells -> invoker -> K04)
        self.assertIsNone(ledger.check_row_lane_ownership(base_row))
        # Post-cut kit crate path in K04 (and wrong-kit / non-hero rejection)
        self.assertIsNone(
            ledger.check_row_lane_ownership(
                {**base_row, "engine_site": "crates/kits/dotaoss_kit04/src/invoker.rs:10"}
            )
        )
        self.assertIsNotNone(
            ledger.check_row_lane_ownership(
                {**base_row, "engine_site": "crates/kits/dotaoss_kit05/src/invoker.rs:10"}
            )
        )
        self.assertIsNotNone(
            ledger.check_row_lane_ownership(
                {**base_row, "engine_site": "crates/kits/dotaoss_kit04/src/axe.rs:10"}
            )
        )
        # WIRE and POINTS rows may point at kit files via _normalize_site_path
        self.assertIsNone(
            ledger.check_row_lane_ownership(
                {
                    **base_row,
                    "wave_id": "WIRE",
                    "engine_site": "crates/kits/dotaoss_kit04/src/invoker.rs:10",
                }
            )
        )
        self.assertIsNone(
            ledger.check_row_lane_ownership(
                {
                    **base_row,
                    "wave_id": "POINTS",
                    "engine_site": "crates/kits/dotaoss_kit04/src/invoker.rs:10",
                }
            )
        )
        # Wrong kit for hero
        self.assertIsNotNone(ledger.check_row_lane_ownership({**base_row, "wave_id": "K05"}))
        # Shared non-hero file whose name falls alphabetically inside a kit range MUST fail kit ownership!
        # ("strike" is alphabetically between "storm_spirit" and "ursa" in K09, "aura" in K01, "mod" in K06.)
        self.assertIsNotNone(
            ledger.check_row_lane_ownership(
                {
                    **base_row,
                    "wave_id": "K09",
                    "engine_site": "crates/dotaoss_world/src/game/systems/strike.rs:10",
                }
            )
        )
        self.assertIsNotNone(
            ledger.check_row_lane_ownership(
                {
                    **base_row,
                    "wave_id": "K01",
                    "engine_site": "crates/dotaoss_world/src/game/systems/aura.rs:10",
                }
            )
        )
        self.assertIsNotNone(
            ledger.check_row_lane_ownership(
                {
                    **base_row,
                    "wave_id": "K06",
                    "engine_site": "crates/dotaoss_world/src/game/systems/mod.rs:10",
                }
            )
        )
        # Empty / invalid wave_id
        self.assertIsNotNone(ledger.check_row_lane_ownership({**base_row, "wave_id": ""}))
        self.assertIsNotNone(ledger.check_row_lane_ownership({**base_row, "wave_id": "T2-VIEW"}))
        # Shared lane exact ownership + post-cut sim/data normalization
        eff_row = {
            **base_row,
            "wave_id": "EFFECT",
            "engine_site": "crates/dotaoss_sim/src/game/systems/aura.rs:42",
        }
        self.assertIsNone(ledger.check_row_lane_ownership(eff_row))
        self.assertIsNotNone(ledger.check_row_lane_ownership({**eff_row, "wave_id": "MOTION"}))
        # Converter lane ownership + test crate check
        conv_row = {
            **base_row,
            "file:line": "crates/dotaoss_dem_convert/tests/suite.rs:1",
            "wave_id": "CONV1",
            "engine_site": "crates/dotaoss_dem_convert/src/derived_stats/mod.rs:10",
        }
        self.assertIsNone(ledger.check_row_lane_ownership(conv_row))
        self.assertIsNotNone(ledger.check_row_lane_ownership({**conv_row, "wave_id": "CONV2"}))
        self.assertIsNotNone(
            ledger.check_row_lane_ownership(
                {**conv_row, "file:line": "crates/dotaoss_scenarios/tests/foo.rs:1"}
            )
        )

    def test_check_enforces_1_to_1_expect_dota_bug_registry_gate(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            tf, lp, qp = self._write_fixture(root)
            # Clean 1:1 passes with enforce_unregistered_quirks=True
            self.assertEqual(ledger.cmd_check(root, lp, qp, enforce_unregistered_quirks=True), 0)

            # Comments and string literals mentioning expect_dota_bug do NOT trigger false positives.
            tf.write_text(
                tf.read_text(encoding="utf-8")
                + '\n// s.observe(x).hp.expect_dota_bug("comment-only", "ignored");\n'
                + '/* nested /* expect_dota_bug("block-only", "ignored") */ */\n'
                + 'fn helper() -> &\'static str { "expect_dota_bug(\\"str-only\\", \\"x\\")" }\n',
                encoding="utf-8",
            )
            self.assertEqual(ledger.cmd_check(root, lp, qp, enforce_unregistered_quirks=True), 0)

            # Real unregistered expect_dota_bug call FAILS the 1:1 gate.
            tf.write_text(
                tf.read_text(encoding="utf-8")
                + '\n#[test]\nfn rogue_quirk() {\n'
                + '    s.observe(x).hp.expect_dota_bug("dota-742a-unregistered", "reason").assert_eq(1);\n'
                + '}\n',
                encoding="utf-8",
            )
            self.assertEqual(ledger.cmd_check(root, lp, qp, enforce_unregistered_quirks=True), 1)

    def test_check_rejects_k09_row_pointing_at_shared_strike_rs(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            _tf, lp, qp = self._write_fixture(root)
            _touch_engine_file(root, "crates/dotaoss_sim/src/game/systems/strike.rs")
            rows = ledger.load_ledger(lp)
            rows[0]["wave_id"] = "K09"
            rows[0]["engine_site"] = "crates/dotaoss_sim/src/game/systems/strike.rs:42"
            ledger.save_ledger(lp, rows)
            self.assertEqual(ledger.cmd_check(root, lp, qp), 1)

    def test_check_rejects_non_literal_and_unregistered_duplicate_expect_dota_bug(self) -> None:
        # 1. Non-string-literal argument (constant / variable) MUST fail.
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            tf, lp, qp = self._write_fixture(root)
            tf.write_text(
                tf.read_text(encoding="utf-8")
                + '\nconst SOME_BUG: &str = "dota-742a-demo-bug";\n'
                + '#[test]\nfn const_quirk() {\n'
                + '    s.observe(x).hp.expect_dota_bug(SOME_BUG, "reason").assert_eq(1);\n'
                + '}\n',
                encoding="utf-8",
            )
            self.assertEqual(ledger.cmd_check(root, lp, qp), 1)

        # 2. A second test reusing a registered bug_id without explicit registration MUST fail.
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            tf, lp, qp = self._write_fixture(root)
            tf.write_text(
                tf.read_text(encoding="utf-8")
                + '\n#[test]\nfn second_quirk_reusing_id() {\n'
                + '    s.observe(x).hp.expect_dota_bug("dota-742a-demo-bug", "reason").assert_eq(1);\n'
                + '}\n',
                encoding="utf-8",
            )
            self.assertEqual(ledger.cmd_check(root, lp, qp), 1)
            # Explicitly registering the second test allows the shared bug_id...
            qp.write_text(
                qp.read_text(encoding="utf-8")
                + "dota-742a-demo-bug\tS2-001\tbuild 7029\tcrates/dotaoss_scenarios/tests/heroes/demo.rs\tsecond_quirk_reusing_id\tclean\tbug\n",
                encoding="utf-8",
            )
            self.assertEqual(ledger.cmd_check(root, lp, qp), 0)
            # ...while duplicating the exact same (bug_id, scenario_file, test_fn) row MUST fail.
            qp.write_text(
                qp.read_text(encoding="utf-8")
                + "dota-742a-demo-bug\tS2-001\tbuild 7029\tcrates/dotaoss_scenarios/tests/heroes/demo.rs\tsecond_quirk_reusing_id\tclean\tbug\n",
                encoding="utf-8",
            )
            self.assertEqual(ledger.cmd_check(root, lp, qp), 1)

    def test_unignore_wave_handles_shared_multi_lane_file_and_rejects_unknown_wave(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            shared = root / "crates" / "dotaoss_scenarios" / "tests" / "interactions" / "shared.rs"
            shared.parent.mkdir(parents=True)
            shared.write_text(
                '#[test]\n'
                '#[ignore = "pv3 RED: effect bug"]\n'
                'fn red_effect() {}\n'
                '\n'
                '#[test]\n'
                '#[ignore = "pv3 RED: k04 bug"]\n'
                'fn red_k04() {}\n'
                '\n'
                '#[test]\n'
                '#[ignore = "pv3 RED: motion bug"]\n'
                'fn red_motion() {}\n',
                encoding="utf-8",
            )
            lp = root / "tools" / "red_ledger.tsv"
            lp.parent.mkdir(parents=True)
            qp = root / "tools" / "valve_quirks.tsv"
            qp.write_text("bug_id\tred_id\tdota_build\tscenario_file\ttest_fn\tdotaoss_rule\tlive_dota_bug\n", encoding="utf-8")
            _touch_engine_file(root, "crates/dotaoss_sim/src/game/systems/aura.rs")
            _touch_engine_file(root, "crates/kits/dotaoss_kit04/src/invoker.rs")
            _touch_engine_file(root, "crates/dotaoss_sim/src/game/systems/forced.rs")
            rows = [
                {
                    "id": "R-001",
                    "unit": "interactions:shared",
                    "file:line": "crates/dotaoss_scenarios/tests/interactions/shared.rs:2",
                    "test_fn": "red_effect",
                    "initial_verdict": "REAL_ARCH",
                    "synthesis_verdict": "REAL_ARCH",
                    "final_verdict": "REAL_ARCH",
                    "arch_or_dec_id": "ARCH2-03",
                    "wave_id": "EFFECT",
                    "engine_site": "crates/dotaoss_sim/src/game/systems/aura.rs:10",
                    "evidence_kind": "pv3",
                    "status": "OPEN",
                    "closed_by": "-",
                    "diagnosis": "effect red",
                },
                {
                    "id": "R-002",
                    "unit": "interactions:shared",
                    "file:line": "crates/dotaoss_scenarios/tests/interactions/shared.rs:6",
                    "test_fn": "red_k04",
                    "initial_verdict": "REAL_LOCAL",
                    "synthesis_verdict": "REAL_LOCAL",
                    "final_verdict": "REAL_LOCAL",
                    "arch_or_dec_id": "LOCAL",
                    "wave_id": "K04",
                    "engine_site": "crates/kits/dotaoss_kit04/src/invoker.rs:10",
                    "evidence_kind": "pv3",
                    "status": "OPEN",
                    "closed_by": "-",
                    "diagnosis": "k04 red",
                },
                {
                    "id": "R-003",
                    "unit": "interactions:shared",
                    "file:line": "crates/dotaoss_scenarios/tests/interactions/shared.rs:10",
                    "test_fn": "red_motion",
                    "initial_verdict": "REAL_ARCH",
                    "synthesis_verdict": "REAL_ARCH",
                    "final_verdict": "REAL_ARCH",
                    "arch_or_dec_id": "ARCH2-07",
                    "wave_id": "MOTION",
                    "engine_site": "crates/dotaoss_sim/src/game/systems/forced.rs:10",
                    "evidence_kind": "pv3",
                    "status": "OPEN",
                    "closed_by": "-",
                    "diagnosis": "motion red",
                },
            ]
            ledger.save_ledger(lp, rows)
            self.assertEqual(ledger.cmd_check(root, lp, qp, enforce_unregistered_quirks=True), 0)
            # Unknown wave fails cleanly with exit 2.
            self.assertEqual(ledger.cmd_unignore(root, lp, "NOT-A-LANE", include_ids=[], dry_run=False), 2)
            # Unignoring K04 touches ONLY red_k04, preserving EFFECT and MOTION ignores in the same file.
            self.assertEqual(ledger.cmd_unignore(root, lp, "K04", include_ids=[], dry_run=False), 0)
            content = shared.read_text(encoding="utf-8")
            self.assertIn("effect bug", content)
            self.assertNotIn("k04 bug", content)
            self.assertIn("motion bug", content)
            self.assertEqual(ledger.cmd_check(root, lp, qp, enforce_unregistered_quirks=True), 0)

    def _write_reds_of_three_lanes(self, root: Path) -> tuple[Path, Path, Path]:
        """Adds to the fixture a second ORDER red and an ITEMS red in its file, and a K04 red in another."""
        demo_file, ledger_path, _quirks_path = self._write_fixture(root)
        kit_file = demo_file.with_name("invoker.rs")
        kit_file.write_text("", encoding="utf-8")
        rows = ledger.load_ledger(ledger_path)
        for red_id, test_file, test_fn, lane, site in (
            ("S3-001", demo_file, "second_order_red", "ORDER", "crates/dotaoss_sim/src/game/systems/cast.rs"),
            ("S3-X02", demo_file, "items_red", "ITEMS", "crates/dotaoss_sim/src/game/systems/item_runtime.rs"),
            ("G04-001", kit_file, "kit_red", "K04", "crates/kits/dotaoss_kit04/src/invoker.rs"),
        ):
            with test_file.open("a", encoding="utf-8") as fh:
                fh.write(f'\n#[test]\n#[ignore = "pv3 RED: {test_fn}"]\nfn {test_fn}() {{}}\n')
            _touch_engine_file(root, site)
            rows.append({
                **rows[0],
                "id": red_id,
                "file:line": f"{test_file.relative_to(root).as_posix()}:1",
                "test_fn": test_fn,
                "wave_id": lane,
                "engine_site": f"{site}:1",
            })
        ledger.save_ledger(ledger_path, rows)
        return demo_file, kit_file, ledger_path

    def _run_cli(self, root: Path, *args: str) -> tuple[int, str]:
        """Runs the command line on the fixture under `root`; returns its exit code and stderr."""
        paths = ("--root", root, "--ledger", root / "tools/red_ledger.tsv", "--quirks", root / "tools/valve_quirks.tsv")
        stderr = io.StringIO()
        with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(stderr):
            try:
                code = ledger.main([*map(str, paths), *args])
            except SystemExit as stop:
                code = stop.code
        return code, stderr.getvalue()

    def test_unignore_ids_file_closes_exactly_the_listed_rows_each_in_its_own_lane(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            demo_file, kit_file, ledger_path = self._write_reds_of_three_lanes(root)
            files = (demo_file, kit_file, ledger_path)
            before = [path.read_bytes() for path in files]
            ids_file = root / "ids.txt"
            ids_file.write_text("G04-001\nS1-001\n", encoding="utf-8")

            self.assertEqual(self._run_cli(root, "unignore", "--ids-file", str(ids_file), "--dry-run"), (0, ""))
            self.assertEqual([path.read_bytes() for path in files], before)

            self.assertEqual(self._run_cli(root, "unignore", "--ids-file", str(ids_file)), (0, ""))
            self.assertEqual(
                {row["id"]: (row["status"], row["closed_by"]) for row in ledger.load_ledger(ledger_path)},
                {
                    "S1-001": ("CLOSED", "ORDER"),
                    "S1-002": ("CLOSED", "T0-KIT"),
                    "S2-001": ("CLOSED", "T0-KIT"),
                    "S3-001": ("OPEN", "-"),
                    "S3-X02": ("OPEN", "-"),
                    "G04-001": ("CLOSED", "K04"),
                },
            )
            self.assertEqual(
                {test_fn for _file, test_fn in ledger.scan_ignored_pv3_tests(root)},
                {"second_order_red", "items_red"},
            )
            self.assertEqual(self._run_cli(root, "check"), (0, ""))

    def test_unignore_ids_file_refuses_a_bad_list_and_writes_nothing(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            files = self._write_reds_of_three_lanes(root)
            before = [path.read_bytes() for path in files]
            ids_file = root / "ids.txt"
            for text, complaint in (
                (b"S1-001\nS9-999\n", "line 2: unknown id 'S9-999'"),
                (b"S1-001\nS1-002\n", "line 2: S1-002 is CLOSED, not OPEN"),
                (b"S1-001\nG04-001\nS1-001\n", "line 3: S1-001 is listed twice"),
                (b"S1-001\n\nG04-001\n", "line 2: empty line"),
                (b"S1-001\n  \n", "line 2: empty line"),
                (b"S1-001 G04-001\n", "line 1: unknown id 'S1-001 G04-001'"),
                (b"S1-001,G04-001\n", "line 1: unknown id 'S1-001,G04-001'"),
                (b"S1-001 \n", "line 1: unknown id 'S1-001 '"),
                (b"# reds\nS1-001\n", "line 1: unknown id '# reds'"),
                (b"s1-001\n", "line 1: unknown id 's1-001'"),
                (b"", "lists no ids"),
                (b"S1-001\n\xff\n", "can't decode byte 0xff"),
            ):
                with self.subTest(text=text):
                    ids_file.write_bytes(text)
                    code, stderr = self._run_cli(root, "unignore", "--ids-file", str(ids_file))
                    self.assertEqual(code, 2)
                    self.assertIn(complaint, stderr)
                    self.assertEqual([path.read_bytes() for path in files], before)

            code, stderr = self._run_cli(root, "unignore", "--ids-file", str(root / "absent.txt"))
            self.assertEqual(code, 2)
            self.assertIn("No such file", stderr)

    def test_unignore_ids_file_reports_every_bad_line_at_once(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            self._write_reds_of_three_lanes(root)
            ids_file = root / "ids.txt"
            ids_file.write_text("S9-999\nS1-002\n\n", encoding="utf-8")
            _code, stderr = self._run_cli(root, "unignore", "--ids-file", str(ids_file))
            self.assertEqual(len(stderr.splitlines()), 3)

    def test_unignore_ids_file_writes_nothing_when_one_listed_test_cannot_be_unignored(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            demo_file, kit_file, ledger_path = self._write_reds_of_three_lanes(root)
            ids_file = root / "ids.txt"
            ids_file.write_text("S1-001\nG04-001\n", encoding="utf-8")
            kit_file.write_text("#[test]\nfn kit_red() {}\n", encoding="utf-8")
            before = demo_file.read_bytes(), ledger_path.read_bytes()

            code, stderr = self._run_cli(root, "unignore", "--ids-file", str(ids_file))
            self.assertEqual(code, 1)
            self.assertIn("no pv3 RED ignore mark on the tests of G04-001", stderr)
            self.assertEqual((demo_file.read_bytes(), ledger_path.read_bytes()), before)

            kit_file.unlink()
            code, stderr = self._run_cli(root, "unignore", "--ids-file", str(ids_file))
            self.assertEqual(code, 1)
            self.assertIn("missing file crates/dotaoss_scenarios/tests/heroes/invoker.rs", stderr)
            self.assertEqual((demo_file.read_bytes(), ledger_path.read_bytes()), before)

    def test_unignore_takes_either_a_lane_or_an_ids_file_and_no_rows_beside_the_file(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            files = self._write_reds_of_three_lanes(root)
            before = [path.read_bytes() for path in files]
            ids_file = root / "ids.txt"
            ids_file.write_text("S1-001\n", encoding="utf-8")
            listed = ("--ids-file", str(ids_file))
            for args, complaint in (
                ((), "one of the arguments --wave --ids-file is required"),
                ((*listed, "--wave", "ORDER"), "not allowed with argument"),
                ((*listed, "--include-ids", "S3-001"), "--ids-file closes exactly the listed rows"),
                ((*listed, "--run-pending"), "--ids-file closes exactly the listed rows"),
            ):
                with self.subTest(args=args):
                    code, stderr = self._run_cli(root, "unignore", *args)
                    self.assertEqual(code, 2)
                    self.assertIn(complaint, stderr)
                    self.assertEqual([path.read_bytes() for path in files], before)

    def test_check_requires_mark_and_quirk_row_of_every_closed_clean_rule(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            test_file, ledger_path, quirks_path = self._write_fixture(root)
            rows = ledger.load_ledger(ledger_path)
            marked = next(row for row in rows if row["test_fn"] == "quirk_case_two")
            marked["evidence_kind"] = "clean_rule"
            ledger.save_ledger(ledger_path, rows)
            self.assertEqual(self._run_cli(root, "check"), (0, ""))

            source = test_file.read_text(encoding="utf-8")
            quirks = quirks_path.read_text(encoding="utf-8")
            header = quirks.splitlines(keepends=True)[0]
            call = '.expect_dota_bug("dota-742a-demo-bug", "reason")'
            test = "test 'quirk_case_two' in crates/dotaoss_scenarios/tests/heroes/demo.rs"
            no_mark = f"ledger S2-001: clean_rule {test} never calls expect_dota_bug(...)"
            no_row = f"ledger S2-001: clean_rule {test} has no row in valve_quirks.tsv"
            for name, new_source, new_quirks, complaints in (
                ("neither", source.replace(call, ""), header, {no_mark, no_row}),
                ("mark only", source, header, {no_row}),
                ("row only", source.replace(call, ""), quirks, {no_mark}),
                ("mark in a comment", source.replace(call, f"/* {call} */"), header, {no_mark, no_row}),
                ("row of another test", source, quirks.replace("quirk_case_two", "closed_case_plain"), {no_row}),
            ):
                with self.subTest(name):
                    test_file.write_text(new_source, encoding="utf-8")
                    quirks_path.write_text(new_quirks, encoding="utf-8")
                    code, stderr = self._run_cli(root, "check")
                    self.assertEqual(code, 1)
                    self.assertEqual({line for line in (no_mark, no_row) if line in stderr}, complaints)

    def test_check_asks_marks_of_a_clean_rule_only_once_it_is_closed(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            _demo_file, _kit_file, ledger_path = self._write_reds_of_three_lanes(root)
            rows = ledger.load_ledger(ledger_path)
            rows[0]["evidence_kind"] = "clean_rule"
            ledger.save_ledger(ledger_path, rows)
            self.assertEqual(self._run_cli(root, "check"), (0, ""))

            ids_file = root / "ids.txt"
            ids_file.write_text("S1-001\n", encoding="utf-8")
            self.assertEqual(self._run_cli(root, "unignore", "--ids-file", str(ids_file)), (0, ""))
            code, stderr = self._run_cli(root, "check")
            self.assertEqual(code, 1)
            self.assertIn("ledger S1-001: clean_rule test 'red_case_one'", stderr)

    def test_check_rejects_missing_engine_site_file_on_open_row(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            _tf, lp, qp = self._write_fixture(root)
            self.assertEqual(ledger.cmd_check(root, lp, qp), 0)
            # Point OPEN row at a valid-lane but non-existent (stale pre-cut) engine_site path.
            rows = ledger.load_ledger(lp)
            rows[0]["engine_site"] = "crates/dotaoss_world/src/game/systems/cast.rs:1"
            ledger.save_ledger(lp, rows)
            self.assertEqual(ledger.cmd_check(root, lp, qp), 1)

    def test_check_enforces_r4_evidence_kind_and_live_server_requirement(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            tf, lp, qp = self._write_fixture(root)
            tf.write_text(
                'fn local_arena_helper() -> (TestServer, [SeatHandle; 2]) {\n'
                '    TestServer::arena([]).build()\n'
                '}\n'
                '\n'
                '#[test]\n'
                '#[ignore = "pv3 RED: pure unit check"]\n'
                'fn pure_unit_red() {\n'
                '    assert!(dotaoss_core::is_mendable_unit(UnitKind::CreepHero));\n'
                '}\n'
                '\n'
                '#[test]\n'
                '#[ignore = "pv3 RED: server check"]\n'
                'fn direct_server_red() {\n'
                '    let (mut s, [_a]) = TestServer::arena([]).build();\n'
                '    s.advance(100.ms());\n'
                '}\n'
                '\n'
                '#[test]\n'
                '#[ignore = "pv3 RED: helper server check"]\n'
                'fn helper_server_red() {\n'
                '    let (mut s, [_a, _b]) = local_arena_helper();\n'
                '    s.advance(100.ms());\n'
                '}\n',
                encoding="utf-8",
            )
            qp.write_text(
                "bug_id\tred_id\tdota_build\tscenario_file\ttest_fn\tdotaoss_rule\tlive_dota_bug\n",
                encoding="utf-8",
            )

            def mk_row(rid: str, fn_name: str, ev_kind: str) -> dict[str, str]:
                return {
                    "id": rid,
                    "unit": "hero:demo",
                    "file:line": "crates/dotaoss_scenarios/tests/heroes/demo.rs:6",
                    "test_fn": fn_name,
                    "initial_verdict": "REAL_LOCAL",
                    "synthesis_verdict": "REAL_LOCAL",
                    "final_verdict": "REAL_LOCAL",
                    "arch_or_dec_id": "LOCAL",
                    "wave_id": "ORDER",
                    "engine_site": "crates/dotaoss_sim/src/game/systems/cast.rs:1",
                    "evidence_kind": ev_kind,
                    "status": "OPEN",
                    "closed_by": "-",
                    "diagnosis": "demo r4 check",
                }

            # 1. Valid evidence kinds on R4-* and R5-* pass (direct TestServer & helper builder).
            base_rows = [
                mk_row("R4-001", "pure_unit_red", "unit_contract"),
                mk_row("R4-002", "direct_server_red", "live_7029"),
                mk_row("R5-001", "helper_server_red", "live_7029"),
            ]
            ledger.save_ledger(lp, base_rows)
            self.assertEqual(ledger.cmd_check(root, lp, qp), 0)

            # All 5 allowlisted kinds are accepted on a TestServer test.
            for kind in sorted(ledger.VALID_R4_EVIDENCE_KINDS):
                trial = [dict(r) for r in base_rows]
                trial[1]["evidence_kind"] = kind
                ledger.save_ledger(lp, trial)
                self.assertEqual(ledger.cmd_check(root, lp, qp), 0, f"valid kind {kind!r} rejected")

            # 2. Invalid or empty evidence_kind on R4-* / R5-* MUST fail.
            for bad_kind in ("banana", "", "pv3", "regression"):
                trial = [dict(r) for r in base_rows]
                trial[0]["evidence_kind"] = bad_kind
                ledger.save_ledger(lp, trial)
                self.assertEqual(ledger.cmd_check(root, lp, qp), 1, f"bad kind {bad_kind!r} passed")

            # 3. `live_7029` on a pure unit test that starts no TestServer MUST fail.
            trial = [dict(r) for r in base_rows]
            trial[0]["evidence_kind"] = "live_7029"
            ledger.save_ledger(lp, trial)
            self.assertEqual(ledger.cmd_check(root, lp, qp), 1)

    def test_kit_heroes_matches_disk_and_scenario_targets(self) -> None:
        core_heroes = {
            p.name
            for p in (ledger.ROOT / "crates/dotaoss_core/src/heroes").iterdir()
            if p.is_dir()
        }
        disk_kits = {
            f"K{num}": frozenset(heroes)
            for num, heroes in scenarios_layout.scan_kit_heroes(ledger.ROOT, core_heroes).items()
        }
        self.assertEqual(disk_kits, ledger.KIT_HEROES)
        for kit, heroes in ledger.KIT_HEROES.items():
            expected_target = f"heroes_{kit.lower()}"
            for hero in heroes:
                self.assertEqual(
                    ledger._scenario_target_for_file(
                        f"crates/dotaoss_scenarios/tests/heroes/{hero}/mod.rs"
                    ),
                    expected_target,
                )

    def test_wire_freeze_rejects_unbumped_later_fact_and_missing_fixture(self) -> None:
        import hashlib

        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            reg_dir = root / "crates/dotaoss_proto/registry"
            fix_dir = reg_dir / "fixtures"
            src_dir = root / "crates/dotaoss_proto/src"
            fix_dir.mkdir(parents=True)
            src_dir.mkdir(parents=True)
            wire_txt = "variant LaterFact 0 Reserved\n"
            wire_hash = hashlib.sha256(wire_txt.encode("utf-8")).hexdigest()
            fix0_bytes = b"DOTAOSSR" + b"\x00" * 48
            fix0_hash = hashlib.sha256(fix0_bytes).hexdigest()
            (src_dir / "preamble.rs").write_text(
                "pub const CURRENT: Self = Self { epoch: 2, minor: 0 };\n", encoding="utf-8"
            )
            (reg_dir / "wire.txt").write_text(wire_txt, encoding="utf-8")
            (reg_dir / "wire-revisions.txt").write_text(
                f"2.0 {wire_hash} {fix0_hash}\n", encoding="utf-8"
            )
            (fix_dir / "rev_2_0.bin").write_bytes(fix0_bytes)

            # 1. Frozen 2.0 passes cleanly.
            self.assertEqual(ledger.check_wire_freeze(root), [])

            # 2. Modifying rev_2_0.bin without matching pinned hash MUST fail!
            (fix_dir / "rev_2_0.bin").write_bytes(b"DOTAOSSR" + b"\x01" * 48)
            probs = ledger.check_wire_freeze(root)
            self.assertTrue(probs, "modified rev_2_0.bin must fail wire freeze check")
            self.assertIn("rev_2_0.bin", probs[0])
            (fix_dir / "rev_2_0.bin").write_bytes(fix0_bytes)
            self.assertEqual(ledger.check_wire_freeze(root), [])

            # 3. Appending a LaterFact variant without bumping minor MUST fail!
            grown_wire = wire_txt + "variant LaterFact 1 Note {}\nfield LaterFact::Note 0 code: u32\n"
            (reg_dir / "wire.txt").write_text(grown_wire, encoding="utf-8")
            probs = ledger.check_wire_freeze(root)
            self.assertTrue(probs, "appending LaterFact without bumping minor must fail")
            self.assertIn("bump WireRevision::CURRENT.minor", probs[0])

            # 4. Bumping minor to 2.1 + appending new hashes without rev_2_1.bin MUST fail!
            grown_hash = hashlib.sha256(grown_wire.encode("utf-8")).hexdigest()
            fix1_bytes = b"DOTAOSSR" + b"\x02" * 48
            fix1_hash = hashlib.sha256(fix1_bytes).hexdigest()
            (src_dir / "preamble.rs").write_text(
                "pub const CURRENT: Self = Self { epoch: 2, minor: 1 };\n", encoding="utf-8"
            )
            (reg_dir / "wire-revisions.txt").write_text(
                f"2.0 {wire_hash} {fix0_hash}\n2.1 {grown_hash} {fix1_hash}\n", encoding="utf-8"
            )
            probs = ledger.check_wire_freeze(root)
            self.assertTrue(probs, "missing rev_2_1.bin must fail")
            self.assertIn("rev_2_1.bin", probs[0])

            # 5. Adding matching rev_2_1.bin makes 2.1 pass cleanly.
            (fix_dir / "rev_2_1.bin").write_bytes(fix1_bytes)
            self.assertEqual(ledger.check_wire_freeze(root), [])


if __name__ == "__main__":
    unittest.main()
