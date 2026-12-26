"""Unit tests for tools/codemods/access.py."""

from __future__ import annotations

import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent / "codemods"))
import access


class AccessCodemodTests(unittest.TestCase):
    def test_field_inventory_has_all_47_fields_and_injects_into_live_view(self) -> None:
        self.assertEqual(len(access.FIELDS), 47)
        self.assertEqual(len({(st, f) for st, f, _, _ in access.FIELDS}), 47)
        view_src = access.VIEW_PATH.read_text(encoding="utf-8")
        probed = access.inject_probe_attributes(view_src)
        self.assertEqual(
            probed.count(f'#[deprecated(note = "{access.PROBE_NOTE}")]'),
            47,
        )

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

            lit_start = src.index(b"mana_cost: def.mana_cost")
            lit_end = lit_start + len(b"mana_cost: def.mana_cost")
            mem_start = src.index(b"item.mana_cost")
            mem_end = mem_start + len(b"item.mana_cost")

            hits = [
                {
                    "file": rel,
                    "struct": "ItemView",
                    "field": "mana_cost",
                    "byte_start": lit_start,
                    "byte_end": lit_end,
                    "line": 3,
                    "col": 9,
                },
                {
                    "file": rel,
                    "struct": "ItemView",
                    "field": "mana_cost",
                    "byte_start": mem_start,
                    "byte_end": mem_end,
                    "line": 5,
                    "col": 13,
                },
            ]
            direct, structural = access.classify_hits(root, hits)
            self.assertEqual(len(structural), 1)
            self.assertEqual(len(direct), 1)
            self.assertEqual(direct[0]["line"], 5)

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

        def mk(st: str, field: str, expr: bytes) -> dict:
            pos = src.index(expr)
            return {
                "file": "crates/x/src/lib.rs",
                "struct": st,
                "field": field,
                "recv_start": pos,
                "field_start": pos + len(expr) - len(field),
                "field_end": pos + len(expr),
                "dot_idx": pos + len(expr) - len(field) - 1,
                "line": 1,
                "col": 1,
                "macro_span": False,
            }

        hits = [
            mk("UnitView", "vision_radius", b"u.vision_radius"),
            # Second occurrence of u.vision_radius on line 3:
            {
                **mk("UnitView", "vision_radius", b"u.vision_radius"),
                "recv_start": src.index(b"u.vision_radius ="),
                "field_start": src.index(b"u.vision_radius =") + 2,
                "field_end": src.index(b"u.vision_radius =") + 2 + len(b"vision_radius"),
                "dot_idx": src.index(b"u.vision_radius =") + 1,
            },
            mk("UnitView", "queue", b"u.queue"),
            {
                **mk("UnitView", "queue", b"u.queue"),
                "recv_start": src.index(b"&mut u.queue") + 5,
                "field_start": src.index(b"&mut u.queue") + 7,
                "field_end": src.index(b"&mut u.queue") + 7 + len(b"queue"),
                "dot_idx": src.index(b"&mut u.queue") + 6,
            },
            mk("PlayerView", "kit", b"p.kit"),
            mk("PlayerView", "stash", b"p.stash"),
            mk("UnitView", "deny", b"u.deny"),
            {
                **mk("PlayerView", "kit", b"p.kit"),
                "recv_start": src.index(b"&p.kit") + 1,
                "field_start": src.index(b"&p.kit") + 3,
                "field_end": src.index(b"&p.kit") + 3 + len(b"kit"),
                "dot_idx": src.index(b"&p.kit") + 2,
            },
        ]
        out, counts, notes = access.rewrite_file(src, hits)
        self.assertEqual(notes, [])
        self.assertEqual(
            out.decode("utf-8"),
            "fn f(u: &mut UnitView, p: &mut PlayerView) {\n"
            "    let _ = u.vision_radius();\n"
            "    u.set_vision_radius(Some(Fixed::ZERO));\n"
            "    u.queue_mut().push(order);\n"
            "    for o in u.queue_mut() { drop(o); }\n"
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


if __name__ == "__main__":
    unittest.main()
