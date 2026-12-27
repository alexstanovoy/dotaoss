#!/usr/bin/env python3
"""Side-by-side per-assertion diff between DotaOSS traces and live Dota 7.42a oracle JSON.

Accepts:
  --oracle <oracle.json>          Output JSON from `tools/vscript_oracle.py --out-json`.
  --dotaoss <file-or-dir>         Either a directory containing `<stem>.dotaoss.json` traces
                                  emitted by `DOTAOSS_EXPORT_VSCRIPT` or a JSON file produced by
                                  `dotaoss_vscript_fuzz run-dotaoss`.

Matches every assertion per scenario by assertion id (with `(checkpoint, actor, property)` fallback)
and classifies each pair into `agree_pass`, `agree_fail`, `dotaoss_only_fail`, `dota_only_fail`,
`xfail`, `xpass`, `value_drift`, `missing_in_dota`, or `missing_in_dotaoss`.
"""
from __future__ import annotations

import argparse
import json
import math
import re
import sys
from pathlib import Path
from typing import Any

MAX_JSON_BYTES = 64 << 20
_COORD_RE = re.compile(r"^\(\s*([-+]?\d+(?:\.\d+)?)\s*,\s*([-+]?\d+(?:\.\d+)?)\s*\)$")


def load_json_limited(path: Path) -> Any:
    with path.open("rb") as fh:
        raw = fh.read(MAX_JSON_BYTES + 1)
    if len(raw) > MAX_JSON_BYTES:
        raise ValueError(f"{path} exceeds {MAX_JSON_BYTES} bytes")
    return json.loads(raw)


def load_dotaoss_traces(path: Path) -> dict[str, dict[str, Any]]:
    """Loads DotaOSS assertion traces from a file or directory of `*.dotaoss.json` files."""
    traces: dict[str, dict[str, Any]] = {}
    if path.is_dir():
        for file in sorted(path.glob("*.dotaoss.json")):
            obj = load_json_limited(file)
            if isinstance(obj, dict) and "scenario" in obj:
                traces[str(obj["scenario"])] = obj
        return traces

    raw = load_json_limited(path)
    if isinstance(raw, list):
        for item in raw:
            if isinstance(item, dict) and "scenario" in item:
                traces[str(item["scenario"])] = item
    elif isinstance(raw, dict) and "results" in raw:
        for item in raw["results"]:
            if isinstance(item, dict) and "scenario" in item:
                traces[str(item["scenario"])] = item
    elif isinstance(raw, dict) and "scenario" in raw:
        traces[str(raw["scenario"])] = raw
    return traces


def _norm_num(val: str) -> float | None:
    try:
        n = float(val)
    except (ValueError, TypeError):
        return None
    return n if math.isfinite(n) else None


def _parse_coord(val: str) -> tuple[float, float] | None:
    m = _COORD_RE.match(val.strip())
    if not m:
        return None
    return (float(m.group(1)), float(m.group(2)))


def _value_kind(val: str) -> str:
    s = val.strip()
    if s.lower() in {"true", "false"}:
        return "bool"
    if _norm_num(s) is not None:
        return "number"
    if _parse_coord(s) is not None:
        return "coord"
    return "other"


def _values_comparable_and_equal(a: str, b: str) -> bool:
    """Returns True only when both values share the same type/kind and agree within tolerance."""
    ka, kb = _value_kind(a), _value_kind(b)
    if ka != kb:
        return False
    if ka == "number":
        na, nb = _norm_num(a), _norm_num(b)
        assert na is not None and nb is not None
        return abs(na - nb) <= 1e-4
    if ka == "coord":
        ca, cb = _parse_coord(a), _parse_coord(b)
        assert ca is not None and cb is not None
        return abs(ca[0] - cb[0]) <= 1e-4 and abs(ca[1] - cb[1]) <= 1e-4
    return a.strip().lower() == b.strip().lower()


def classify_assertion_pair(
    dotaoss_a: dict[str, Any] | None,
    dota_a: dict[str, Any] | None,
) -> str:
    if dotaoss_a is None and dota_a is not None:
        return "missing_in_dotaoss"
    if dotaoss_a is not None and dota_a is None:
        return "missing_in_dota"
    assert dotaoss_a is not None and dota_a is not None

    b_pass = bool(dotaoss_a.get("passed", False))
    dota_outcome = str(dota_a.get("outcome", "pass" if dota_a.get("passed") else "fail"))
    if dota_outcome == "xfail":
        # A failing DotaOSS assertion must never be masked by a live Dota xfail.
        return "xfail" if b_pass else "agree_fail"
    if dota_outcome == "xpass":
        return "xpass" if b_pass else "dotaoss_only_fail"

    d_pass = bool(dota_a.get("passed", False))
    if b_pass and d_pass:
        if not _values_comparable_and_equal(str(dotaoss_a.get("actual", "")), str(dota_a.get("actual", ""))):
            return "value_drift"
        return "agree_pass"
    if not b_pass and d_pass:
        return "dotaoss_only_fail"
    if b_pass and not d_pass:
        return "dota_only_fail"
    return "agree_fail"


def _compare_capture_damage_fields(
    dotaoss_caps: list[dict[str, Any]],
    dota_caps: list[dict[str, Any]],
) -> list[dict[str, Any]]:
    """Compares `hp_loss_taken` and `damage_taken_by_kind` fields when present in both captures."""
    diffs: list[dict[str, Any]] = []
    if not dotaoss_caps or not dota_caps:
        return diffs
    dota_by_cp = {str(c.get("checkpoint", c.get("label", ""))): c for c in dota_caps}
    for bcp in dotaoss_caps:
        label = str(bcp.get("label", bcp.get("checkpoint", "")))
        dcp = dota_by_cp.get(label)
        if not dcp:
            continue
        dota_actors = {str(a.get("actor", "")): a for a in dcp.get("actors", [])}
        for ba in bcp.get("actors", []):
            name = str(ba.get("actor", ""))
            da = dota_actors.get(name)
            if not da:
                continue
            if "hp_loss_taken" in ba and "hp_loss_taken" in da:
                bv, dv = int(ba["hp_loss_taken"]), int(da["hp_loss_taken"])
                if abs(bv - dv) > 1:
                    diffs.append({
                        "checkpoint": label,
                        "actor": name,
                        "property": "hp_loss_taken",
                        "dotaoss_actual": str(bv),
                        "dota_actual": str(dv),
                        "diff_kind": "capture_diff",
                    })
            if isinstance(ba.get("damage_taken_by_kind"), dict) and isinstance(da.get("damage_taken_by_kind"), dict):
                for dk in ("physical", "magical", "pure"):
                    if dk in ba["damage_taken_by_kind"] and dk in da["damage_taken_by_kind"]:
                        bv = int(ba["damage_taken_by_kind"][dk])
                        dv = int(da["damage_taken_by_kind"][dk])
                        if abs(bv - dv) > 1:
                            diffs.append({
                                "checkpoint": label,
                                "actor": name,
                                "property": f"damage_taken_by_kind.{dk}",
                                "dotaoss_actual": str(bv),
                                "dota_actual": str(dv),
                                "diff_kind": "capture_diff",
                            })
    return diffs


def diff_scenario(
    scenario: str,
    dotaoss_case: dict[str, Any] | None,
    oracle_case: dict[str, Any] | None,
) -> dict[str, Any]:
    dotaoss_asserts = list((dotaoss_case or {}).get("assertions", []))
    if oracle_case is None:
        dota_asserts: list[dict[str, Any]] = []
    elif "assertions" in oracle_case and oracle_case["assertions"]:
        dota_asserts = list(oracle_case["assertions"])
    else:
        dota_asserts = (
            list(oracle_case.get("failed_assertions", []))
            + list(oracle_case.get("xfail_assertions", []))
            + list(oracle_case.get("xpass_assertions", []))
        )

    dota_by_id: dict[str, int] = {}
    dota_by_key: dict[tuple[str, str, str], list[int]] = {}
    for idx, a in enumerate(dota_asserts):
        aid = str(a.get("id", ""))
        if aid and aid not in dota_by_id:
            dota_by_id[aid] = idx
        key = (str(a.get("checkpoint", "")), str(a.get("actor", "")), str(a.get("property", "")))
        dota_by_key.setdefault(key, []).append(idx)

    rows: list[dict[str, Any]] = []
    matched_dota_indices: set[int] = set()

    for ba in dotaoss_asserts:
        aid = str(ba.get("id", ""))
        d_idx: int | None = None
        if aid and aid in dota_by_id and dota_by_id[aid] not in matched_dota_indices:
            d_idx = dota_by_id[aid]
        else:
            key = (str(ba.get("checkpoint", "")), str(ba.get("actor", "")), str(ba.get("property", "")))
            for cand in dota_by_key.get(key, ()):
                if cand not in matched_dota_indices:
                    d_idx = cand
                    break
        da = dota_asserts[d_idx] if d_idx is not None else None
        if d_idx is not None:
            matched_dota_indices.add(d_idx)
        kind = classify_assertion_pair(ba, da)
        rows.append({
            "checkpoint": str(ba.get("checkpoint", (da or {}).get("checkpoint", ""))),
            "id": aid or str((da or {}).get("id", "")),
            "actor": str(ba.get("actor", (da or {}).get("actor", ""))),
            "property": str((da or {}).get("property") or ba.get("property", "")),
            "expected": str((da or {}).get("expected") or ba.get("expected", "")),
            "dotaoss_actual": str(ba.get("actual", "")),
            "dotaoss_passed": bool(ba.get("passed", False)),
            "dota_actual": None if da is None else str(da.get("actual", "")),
            "dota_outcome": None if da is None else str(da.get("outcome", "pass" if da.get("passed") else "fail")),
            "diff_kind": kind,
        })

    for idx, da in enumerate(dota_asserts):
        if idx in matched_dota_indices:
            continue
        aid = str(da.get("id", ""))
        kind = classify_assertion_pair(None, da)
        rows.append({
            "checkpoint": str(da.get("checkpoint", "")),
            "id": aid,
            "actor": str(da.get("actor", "")),
            "property": str(da.get("property", "")),
            "expected": str(da.get("expected", "")),
            "dotaoss_actual": None,
            "dotaoss_passed": None,
            "dota_actual": str(da.get("actual", "")),
            "dota_outcome": str(da.get("outcome", "pass" if da.get("passed") else "fail")),
            "diff_kind": kind,
        })

    capture_diffs = _compare_capture_damage_fields(
        list((dotaoss_case or {}).get("captures", [])),
        list((oracle_case or {}).get("captures", [])),
    )

    counts: dict[str, int] = {}
    for row in rows:
        k = row["diff_kind"]
        counts[k] = counts.get(k, 0) + 1
    if capture_diffs:
        counts["capture_diff"] = len(capture_diffs)

    return {
        "scenario": scenario,
        "oracle_status": None if oracle_case is None else oracle_case.get("status"),
        "oracle_error": None if oracle_case is None else oracle_case.get("error"),
        "dotaoss_passed": None if dotaoss_case is None else bool(dotaoss_case.get("passed", False)),
        "counts": counts,
        "assertions": rows,
        "capture_diffs": capture_diffs,
    }


def diff_reports(
    oracle_report: dict[str, Any],
    dotaoss_traces: dict[str, dict[str, Any]],
    *,
    scenario_filter: str = "",
) -> dict[str, Any]:
    oracle_by_name = {str(c["scenario"]): c for c in oracle_report.get("cases", [])}
    names = sorted(set(oracle_by_name) | set(dotaoss_traces))
    if scenario_filter:
        names = [n for n in names if scenario_filter in n]

    scenarios = [
        diff_scenario(name, dotaoss_traces.get(name), oracle_by_name.get(name))
        for name in names
    ]
    totals: dict[str, int] = {}
    for sc in scenarios:
        for k, v in sc["counts"].items():
            totals[k] = totals.get(k, 0) + v

    return {
        "dota_build": oracle_report.get("dota_build", "unknown"),
        "scenarios_compared": len(scenarios),
        "totals": totals,
        "scenarios": scenarios,
    }


def format_text_report(report: dict[str, Any], *, only_diffs: bool = False) -> str:
    lines: list[str] = [
        f"oracle_diff [{report['dota_build']}]: scenarios={report['scenarios_compared']} totals={report['totals']}"
    ]
    for sc in report["scenarios"]:
        rows = sc["assertions"]
        if only_diffs:
            rows = [r for r in rows if r["diff_kind"] != "agree_pass"]
            if not rows and sc["oracle_status"] in {"pass", "xfail", None}:
                continue
        lines.append(
            f"\n== {sc['scenario']} (dotaoss_passed={sc['dotaoss_passed']}, oracle_status={sc['oracle_status']}) =="
        )
        if sc["oracle_error"]:
            lines.append(f"  oracle_error: {sc['oracle_error']}")
        for r in rows:
            lines.append(
                f"  [{r['diff_kind']:17s}] {r['checkpoint']}/{r['id']} {r['actor']}.{r['property']}: "
                f"dotaoss={r['dotaoss_actual']} ({r['dotaoss_passed']}) | "
                f"dota={r['dota_actual']} ({r['dota_outcome']}) | expected={r['expected']}"
            )
        for cd in sc.get("capture_diffs", []):
            lines.append(
                f"  [{cd['diff_kind']:17s}] {cd['checkpoint']} {cd['actor']}.{cd['property']}: "
                f"dotaoss={cd['dotaoss_actual']} | dota={cd['dota_actual']}"
            )
    return "\n".join(lines)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Diff DotaOSS per-assertion traces against vscript_oracle JSON.")
    parser.add_argument("--oracle", required=True, help="Path to vscript_oracle.py --out-json report.")
    parser.add_argument("--dotaoss", required=True, help="Path to *.dotaoss.json directory or run-dotaoss JSON.")
    parser.add_argument("--scenario", default="", help="Optional substring filter on scenario name.")
    parser.add_argument("--only-diffs", action="store_true", help="Omit agree_pass assertions from text output.")
    parser.add_argument("--out-json", default="", help="Optional path to write full diff JSON.")
    parser.add_argument(
        "--fail-on-diff", action="store_true",
        help="Exit 1 if any failure, xpass, value_drift, or missing assertion is present.",
    )
    args = parser.parse_args(argv)

    oracle_report = load_json_limited(Path(args.oracle))
    dotaoss_traces = load_dotaoss_traces(Path(args.dotaoss))
    result = diff_reports(oracle_report, dotaoss_traces, scenario_filter=args.scenario)

    if args.out_json:
        out_path = Path(args.out_json)
        out_path.parent.mkdir(parents=True, exist_ok=True)
        out_path.write_text(json.dumps(result, indent=2), encoding="utf-8")

    print(format_text_report(result, only_diffs=args.only_diffs))

    if args.fail_on_diff:
        bad = (
            "dotaoss_only_fail",
            "dota_only_fail",
            "agree_fail",
            "xpass",
            "value_drift",
            "missing_in_dota",
            "missing_in_dotaoss",
            "capture_diff",
        )
        if any(result["totals"].get(k, 0) > 0 for k in bad):
            return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
