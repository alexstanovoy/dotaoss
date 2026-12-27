"""Unit tests for tools/codemods/access.py."""

from __future__ import annotations

import io
import sys
import tempfile
import unittest
from contextlib import redirect_stderr
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent / "codemods"))
import access


def _make_hit(
    rel: str,
    src: bytes,
    snippet: bytes,
    st: str,
    field: str,
    *,
    occurrence: int = 0,
) -> dict:
    pos = -1
    for _ in range(occurrence + 1):
        pos = src.index(snippet, pos + 1)
    line = src[:pos].count(b"\n") + 1
    line_start = src.rfind(b"\n", 0, pos) + 1
    return {
        "file": rel,
        "struct": st,
        "field": field,
        "byte_start": pos,
        "byte_end": pos + len(snippet),
        "line": line,
        "col": pos - line_start + 1,
    }


def _make_member_hit(
    src: bytes,
    st: str,
    field: str,
    expr: bytes,
    *,
    occurrence: int = 0,
) -> dict:
    pos = -1
    for _ in range(occurrence + 1):
        pos = src.index(expr, pos + 1)
    line = src[:pos].count(b"\n") + 1
    return {
        "file": "crates/x/src/lib.rs",
        "struct": st,
        "field": field,
        "recv_start": pos,
        "field_start": pos + len(expr) - len(field),
        "field_end": pos + len(expr),
        "dot_idx": pos + len(expr) - len(field) - 1,
        "line": line,
        "col": 1,
        "macro_span": False,
        "kind": "member",
    }


def _synthetic_v1_view_rs() -> str:
    by_struct: dict[str, list[str]] = {}
    for st, field, _, _ in access.FIELDS:
        by_struct.setdefault(st, []).append(field)
    chunks: list[str] = []
    for st, fields in by_struct.items():
        body = "\n".join(f"    pub {f}: u32," for f in fields)
        chunks.append(f"pub struct {st} {{\n{body}\n}}\n")
    return "\n".join(chunks)


class AccessCodemodTests(unittest.TestCase):
    def test_field_inventory_has_all_47_fields_and_injects_into_live_view(self) -> None:
        self.assertEqual(len(access.FIELDS), 47)
        self.assertEqual(len({(st, f) for st, f, _, _ in access.FIELDS}), 47)
        probed = access.inject_probe_attributes(_synthetic_v1_view_rs())
        self.assertEqual(
            probed.count(f'#[deprecated(note = "{access.PROBE_NOTE}")]'),
            47,
        )
        live_view = access.VIEW_PATH.read_text(encoding="utf-8")
        self.assertTrue(access.is_grouped_layout(live_view))
        self.assertEqual(access.verify_grouped(live_view), [])

    def test_classify_hits_distinguishes_struct_literals_ending_in_same_field_name(
        self,
    ) -> None:
        src = (
            b"fn f(def: &Def, item: &ItemView) {\n"
            b"    let _ = ItemView {\n"
            b"        mana_cost: def.mana_cost,\n"
            b"    };\n"
            b"    let _ = item.mana_cost;\n"
            b"}\n"
        )
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            rel = "crates/dotaoss_test/src/lib.rs"
            p = root / rel
            p.parent.mkdir(parents=True)
            p.write_bytes(src)

            hits = [
                _make_hit(rel, src, b"mana_cost: def.mana_cost", "ItemView", "mana_cost"),
                _make_hit(rel, src, b"item.mana_cost", "ItemView", "mana_cost"),
            ]
            direct, literals = access.classify_hits(root, hits)
            self.assertEqual(len(literals), 1)
            self.assertEqual(len(direct), 1)
            self.assertEqual(direct[0]["line"], 5)

    def test_classify_hits_includes_fuzz_paths_outside_crates(self) -> None:
        src = b"fn fuzz(u: &mut UnitView) { u.queue.clear(); }\n"
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            rel = "fuzz/fuzz_targets/example.rs"
            p = root / rel
            p.parent.mkdir(parents=True)
            p.write_bytes(src)

            hits = [_make_hit(rel, src, b"u.queue", "UnitView", "queue")]
            direct, literals = access.classify_hits(root, hits)
            self.assertEqual(len(literals), 0)
            self.assertEqual(len(direct), 1)
            self.assertEqual(direct[0]["file"], rel)

    def test_classify_hits_rejects_struct_destructuring_patterns_and_allows_literals(
        self,
    ) -> None:
        src = (
            b"fn patterns(p: &PlayerView, opt: Option<PlayerView>, players: Vec<PlayerView>, x: Outer) {\n"
            b"    let PlayerView { gold, .. } = *p;\n"
            b"    let PlayerView { gold: g } = *p;\n"
            b"    if let Some(PlayerView { gold }) = opt { drop(gold); }\n"
            b"    match *p { PlayerView { gold: Some(_) } => 1, _ => 0 };\n"
            b"    match opt { Some(PlayerView { gold }) if gold.is_some() => 1, _ => 0 };\n"
            b"    let _ = matches!(*p, PlayerView { gold: Some(_) });\n"
            b"    for PlayerView { gold } in players { drop(gold); }\n"
            b"    let _ = |PlayerView { gold }| gold;\n"
            b"    let Outer { inner: PlayerView { gold } } = x;\n"
            b"}\n"
            b"fn param(PlayerView { gold }: PlayerView) { drop(gold); }\n"
            b"fn literals(base: PlayerView) -> PlayerView {\n"
            b"    let _ = PlayerView { gold: None, ..base };\n"
            b"    let _ = Some(PlayerView { gold: None });\n"
            b"    let _ = vec![PlayerView { gold: None }];\n"
            b"    let _ = matches!(PlayerView { gold: None }, _);\n"
            b"    match true { true => PlayerView { gold: None }, false => base }\n"
            b"}\n"
        )
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            rel = "crates/dotaoss_core/src/sample.rs"
            p = root / rel
            p.parent.mkdir(parents=True)
            p.write_bytes(src)

            pattern_snippets = [
                (b"gold", 0),        # let PlayerView { gold, .. }
                (b"gold: g", 0),     # let PlayerView { gold: g }
                (b"gold", 2),        # if let Some(PlayerView { gold })
                (b"gold: Some(_)", 0),  # match *p { PlayerView { gold: Some(_) } =>
                (b"gold", 5),        # match opt { Some(PlayerView { gold }) if
                (b"gold: Some(_)", 1),  # matches!(*p, PlayerView { gold: Some(_) })
                (b"gold", 8),        # for PlayerView { gold } in players
                (b"gold", 10),       # |PlayerView { gold }|
                (b"gold", 12),       # let Outer { inner: PlayerView { gold } } = x
                (b"gold", 13),       # fn param(PlayerView { gold }: PlayerView)
            ]
            literal_snippets = [
                (b"gold: None", 0),
                (b"gold: None", 1),
                (b"gold: None", 2),
                (b"gold: None", 3),
                (b"gold: None", 4),
            ]
            hits = [
                _make_hit(rel, src, snip, "PlayerView", "gold", occurrence=occ)
                for snip, occ in pattern_snippets + literal_snippets
            ]
            direct, literals = access.classify_hits(root, hits)
            self.assertEqual(len(direct), len(pattern_snippets))
            self.assertTrue(all(h["kind"] == "pattern" for h in direct))
            self.assertEqual(len(literals), len(literal_snippets))

    def test_rewrite_file_handles_reads_writes_muts_and_opt_simplifications(
        self,
    ) -> None:
        src = (
            b"fn f(u: &mut UnitView, p: &mut PlayerView) {\n"
            b"    let _ = u.vision_radius;\n"
            b"    u.vision_radius = Some(Fixed::ZERO);\n"
            b"    u.queue.push(order);\n"
            b"    for o in &mut u.queue { drop(o); }\n"
            b"    let _ = p.kit.as_ref();\n"
            b"    let _ = p.stash.as_deref();\n"
            b"    let _ = u.deny.clone();\n"
            b"    if let Some(k) = &p.kit { drop(k); }\n"
            b"}\n"
        )
        hits = [
            _make_member_hit(src, "UnitView", "vision_radius", b"u.vision_radius", occurrence=0),
            _make_member_hit(src, "UnitView", "vision_radius", b"u.vision_radius", occurrence=1),
            _make_member_hit(src, "UnitView", "queue", b"u.queue", occurrence=0),
            _make_member_hit(src, "UnitView", "queue", b"u.queue", occurrence=1),
            _make_member_hit(src, "PlayerView", "kit", b"p.kit", occurrence=0),
            _make_member_hit(src, "PlayerView", "stash", b"p.stash", occurrence=0),
            _make_member_hit(src, "UnitView", "deny", b"u.deny", occurrence=0),
            _make_member_hit(src, "PlayerView", "kit", b"p.kit", occurrence=1),
        ]
        out, counts, notes = access.rewrite_file(src, hits)
        self.assertEqual(notes, [])
        self.assertEqual(
            out.decode("utf-8"),
            "fn f(u: &mut UnitView, p: &mut PlayerView) {\n"
            "    let _ = u.vision_radius();\n"
            "    u.set_vision_radius(Some(Fixed::ZERO));\n"
            "    u.open_queue_mut().push(order);\n"
            "    for o in u.open_queue_mut() { drop(o); }\n"
            "    let _ = p.kit();\n"
            "    let _ = p.stash();\n"
            "    let _ = u.deny().cloned();\n"
            "    if let Some(k) = p.kit() { drop(k); }\n"
            "}\n",
        )
        self.assertEqual(counts["read"], 1)
        self.assertEqual(counts["write_set"], 1)
        self.assertEqual(counts["write_mut_method"], 1)
        self.assertEqual(counts["write_mut_borrow"], 1)

    def test_rewrite_file_handles_fat_arrow_eq_generic_commas_and_compound_assign(
        self,
    ) -> None:
        src = (
            b"fn f(a: &mut AbilityView, p: &mut PlayerView) {\n"
            b"    match x { A if a.visible => 1, _ => 0 };\n"
            b"    if a.visible == true {}\n"
            b"    p.stash = x.collect::<Result<Vec<_>, E>>();\n"
            b"    a.visible = lhs < rhs;\n"
            b"    p.stash = foo::<fn(A, B) -> Result<C, D>, E>(bar);\n"
            b"    p.xp += 5;\n"
            b"    p.xp <<= 1;\n"
            b"}\n"
        )
        hits = [
            _make_member_hit(src, "AbilityView", "visible", b"a.visible", occurrence=0),
            _make_member_hit(src, "AbilityView", "visible", b"a.visible", occurrence=1),
            _make_member_hit(src, "PlayerView", "stash", b"p.stash", occurrence=0),
            _make_member_hit(src, "AbilityView", "visible", b"a.visible", occurrence=2),
            _make_member_hit(src, "PlayerView", "stash", b"p.stash", occurrence=1),
            _make_member_hit(src, "PlayerView", "xp", b"p.xp", occurrence=0),
            _make_member_hit(src, "PlayerView", "xp", b"p.xp", occurrence=1),
        ]
        out, counts, notes = access.rewrite_file(src, hits)
        self.assertEqual(
            out.decode("utf-8"),
            "fn f(a: &mut AbilityView, p: &mut PlayerView) {\n"
            "    match x { A if a.visible() => 1, _ => 0 };\n"
            "    if a.visible() == true {}\n"
            "    p.set_stash(x.collect::<Result<Vec<_>, E>>());\n"
            "    a.set_visible(lhs < rhs);\n"
            "    p.set_stash(foo::<fn(A, B) -> Result<C, D>, E>(bar));\n"
            "    p.xp += 5;\n"
            "    p.xp <<= 1;\n"
            "}\n",
        )
        self.assertEqual(counts["read"], 2)
        self.assertEqual(counts["write_set"], 3)
        self.assertEqual(counts["skipped_compound_assign"], 2)
        self.assertEqual(len(notes), 2)
        self.assertTrue(any("+=" in n for n in notes))
        self.assertTrue(any("<<=" in n for n in notes))

    def test_prepare_probe_workspace_never_mutates_tracked_view_rs(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            base = Path(td)
            repo = base / "repo"
            view_file = repo / access.VIEW_REL
            view_file.parent.mkdir(parents=True)
            original = _synthetic_v1_view_rs().encode("utf-8")
            view_file.write_bytes(original)
            mtime_before = view_file.stat().st_mtime_ns

            probe_tmp = base / "probe"
            probe_tmp.mkdir()
            probe_repo = access.prepare_probe_workspace(repo, probe_tmp)

            # Original tracked view.rs is completely untouched.
            self.assertEqual(view_file.read_bytes(), original)
            self.assertEqual(view_file.stat().st_mtime_ns, mtime_before)

            # Temporary probe copy has all 47 deprecation attributes injected.
            probed_text = (probe_repo / access.VIEW_REL).read_text(encoding="utf-8")
            self.assertEqual(
                probed_text.count(f'#[deprecated(note = "{access.PROBE_NOTE}")]'),
                47,
            )

    def test_positive_control_fails_loudly_when_probe_reports_missing_fields(
        self,
    ) -> None:
        all_own_hits = [
            {
                "file": access.OWN_REL,
                "struct": st,
                "field": f,
                "byte_start": 0,
                "byte_end": len(f),
                "line": 1,
                "col": 1,
            }
            for st, f, _, _ in access.FIELDS
        ]
        # Complete set passes positive control.
        self.assertEqual(
            access.check_probe_positive_control(
                {"workspace": all_own_hits, "kani": all_own_hits}
            ),
            [],
        )

        # 0 hits in workspace -> cmd_check MUST exit 1 loudly!
        err = io.StringIO()
        with (
            mock.patch.object(access, "is_grouped_layout", return_value=False),
            mock.patch.object(
                access,
                "run_probe",
                return_value=(0, [], [], {"workspace": [], "fuzz": [], "kani": []}),
            ),
            redirect_stderr(err),
        ):
            rc = access.cmd_check(access.ROOT, True, [])
        self.assertEqual(rc, 1)
        self.assertIn("positive control failed", err.getvalue())
        self.assertIn("47/47", err.getvalue())

        # Missing a single field in workspace -> cmd_check MUST exit 1 loudly!
        partial = all_own_hits[:-1]
        missing_st, missing_f, _, _ = access.FIELDS[-1]
        err2 = io.StringIO()
        with (
            mock.patch.object(access, "is_grouped_layout", return_value=False),
            mock.patch.object(
                access,
                "run_probe",
                return_value=(
                    0,
                    partial,
                    [],
                    {"workspace": partial, "fuzz": [], "kani": all_own_hits},
                ),
            ),
            redirect_stderr(err2),
        ):
            rc2 = access.cmd_check(access.ROOT, True, [])
        self.assertEqual(rc2, 1)
        self.assertIn(f"{missing_st}.{missing_f}", err2.getvalue())

    def test_parse_rustc_text_diagnostics_extracts_single_and_multiline_spans(
        self,
    ) -> None:
        src = (
            b"fn kani_proof(unit: &UnitView, ability: &AbilityView) {\n"
            b"    let _ = unit.controllable_by;\n"
            b"    let _ = ability\n"
            b"        .cooldown_left;\n"
            b"}\n"
        )
        diag = (
            "warning: use of deprecated field `dotaoss_proto::UnitView::controllable_by`: dotaoss-access-probe\n"
            "  --> crates/dotaoss_core/src/proofs.rs:2:13\n"
            "   |\n"
            "2  |     let _ = unit.controllable_by;\n"
            "   |             ^^^^^^^^^^^^^^^^^^^^\n"
            "   |\n"
            "   = note: `#[warn(deprecated)]` on by default\n"
            "\n"
            "warning: use of deprecated field `dotaoss_proto::AbilityView::cooldown_left`: dotaoss-access-probe\n"
            "  --> crates/dotaoss_core/src/proofs.rs:3:13\n"
            "   |\n"
            "3  | /     let _ = ability\n"
            "4  | |         .cooldown_left;\n"
            "   | |______________________^\n"
        )
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            rel = "crates/dotaoss_core/src/proofs.rs"
            p = root / rel
            p.parent.mkdir(parents=True)
            p.write_bytes(src)

            hits = access.parse_rustc_text_diagnostics(diag, root, root)
            self.assertEqual(len(hits), 2)
            self.assertEqual(
                src[hits[0]["byte_start"] : hits[0]["byte_end"]],
                b"unit.controllable_by",
            )
            direct, literals = access.classify_hits(root, hits)
            self.assertEqual(len(literals), 0)
            self.assertEqual(len(direct), 2)
            self.assertEqual(
                {(h["struct"], h["field"]) for h in direct},
                {("UnitView", "controllable_by"), ("AbilityView", "cooldown_left")},
            )


if __name__ == "__main__":
    unittest.main()
