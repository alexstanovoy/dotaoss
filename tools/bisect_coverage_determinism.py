#!/usr/bin/env python3
"""Exact-tick DWTAPE01 diff, checkpoint windowing, and commit bisect for full-coverage determinism pins.

Reuses DWTAPE01 binary tape parsing and sibling-worktree commit bisection from
tools/bisect_workshop_determinism.py.

Usage:
    tools/bisect_coverage_determinism.py diff-tape --ref-tape REF.bin --cur-tape CUR.bin [--json]
    tools/bisect_coverage_determinism.py diff-tape-dir --ref-dir REF_DIR --cur-dir CUR_DIR [--pin NAME] [--json]
    tools/bisect_coverage_determinism.py checkpoint-window --pin NAME --cur-tape CUR.bin [--pin-file FILE] [--ref-tape REF.bin] [--json]
    tools/bisect_coverage_determinism.py tick-bisect --pin NAME [--pin-file FILE] [--ref-tape FILE | --ref-dir DIR] [--runner CMD] [--profile test-release]
    tools/bisect_coverage_determinism.py bisect --good-rev REV --bad-rev REV --pin NAME [--pin-file FILE] [--runner CMD] [--profile test-release] [--keep-tapes DIR]
"""

from __future__ import annotations

import argparse
import dataclasses
import json
import os
import shutil
import subprocess
import sys
import tempfile
from dataclasses import dataclass
from pathlib import Path

_TOOLS_DIR = str(Path(__file__).resolve().parent)
if _TOOLS_DIR not in sys.path:
    sys.path.insert(0, _TOOLS_DIR)

import bisect_workshop_determinism as bwd

DEFAULT_TEST_TIMEOUT_SECS = 600
PIN_SCHEMA_VERSION = 1


class CoverageBisectError(bwd.WorkshopError):
    """Actionable failure in coverage determinism tape inspection or bisection."""


@dataclass(frozen=True)
class TickHashRow:
    tick: int
    ref_world_hash: str
    cur_world_hash: str
    ref_orders_hash: str
    cur_orders_hash: str


@dataclass(frozen=True)
class DetailedDiffSummary:
    identical: bool
    first_divergent_tick: int | None
    first_orders_divergent_tick: int | None
    ref_len: int
    cur_len: int
    t_minus_1: TickHashRow | None
    t: TickHashRow | None
    ref_final_world_hash: str
    cur_final_world_hash: str
    ref_final_orders_hash: str
    cur_final_orders_hash: str
    pin: str | None = None


@dataclass(frozen=True)
class CheckpointWindow:
    pin: str
    identical_to_manifest: bool
    prev_good_checkpoint_tick: int | None
    first_bad_checkpoint_tick: int | None
    window_start_tick: int | None
    window_end_tick: int | None
    world_diverged_at_checkpoint: bool
    orders_diverged_at_checkpoint: bool
    expected_world_hash: str | None
    actual_world_hash: str | None
    expected_orders_hash: str | None
    actual_orders_hash: str | None
    final_tick_expected: int
    final_tick_actual: int


def default_pin_path(root: Path | None = None) -> Path:
    base = root if root is not None else bwd.repo_root()
    return base / "tools" / "coverage_determinism_pins.json"


def parse_hex_u64(raw: str) -> int:
    if not isinstance(raw, str) or not raw.startswith("0x") or len(raw) != 18:
        raise CoverageBisectError(f"invalid hex u64 {raw!r} (expected 0x + 16 hex digits)")
    try:
        return int(raw[2:], 16)
    except ValueError as exc:
        raise CoverageBisectError(f"invalid hex u64 {raw!r}") from exc


def _reject_duplicate_json_keys(pairs: list[tuple[str, object]]) -> dict[str, object]:
    obj: dict[str, object] = {}
    for key, val in pairs:
        if key in obj:
            raise CoverageBisectError(f"duplicate JSON key {key!r} in coverage pin manifest")
        obj[key] = val
    return obj


def load_pin_manifest(pin_path: Path) -> dict:
    resolved = pin_path.resolve()
    try:
        doc = json.loads(
            resolved.read_text(encoding="utf-8"),
            object_pairs_hook=_reject_duplicate_json_keys,
        )
    except (OSError, json.JSONDecodeError) as exc:
        raise CoverageBisectError(f"failed loading coverage pin manifest {resolved}: {exc}") from exc
    if not isinstance(doc, dict) or doc.get("schema_version") != PIN_SCHEMA_VERSION:
        raise CoverageBisectError(
            f"unsupported coverage pin manifest schema_version in {resolved}: {doc.get('schema_version')!r}"
        )
    pins = doc.get("pins")
    if not isinstance(pins, list) or not pins:
        raise CoverageBisectError(f"coverage pin manifest {resolved} has no pins")
    return doc


def find_manifest_pin(doc: dict, pin_name: str) -> dict:
    for entry in doc["pins"]:
        if isinstance(entry, dict) and entry.get("name") == pin_name:
            return entry
    available = ", ".join(str(p.get("name", "?")) for p in doc["pins"] if isinstance(p, dict))
    raise CoverageBisectError(f"pin {pin_name!r} not found in manifest (available: {available})")


def _entry_at(entries: list[tuple[int, int]], tick: int) -> tuple[int | None, int | None]:
    return entries[tick] if 0 <= tick < len(entries) else (None, None)


def _row_at(ref_entries: list[tuple[int, int]], cur_entries: list[tuple[int, int]], tick: int) -> TickHashRow:
    rw, ro = _entry_at(ref_entries, tick)
    cw, co = _entry_at(cur_entries, tick)
    return TickHashRow(
        tick=tick,
        ref_world_hash=bwd.fmt_hex(rw),
        cur_world_hash=bwd.fmt_hex(cw),
        ref_orders_hash=bwd.fmt_hex(ro),
        cur_orders_hash=bwd.fmt_hex(co),
    )


def summarize_tape_diff(
    ref_entries: list[tuple[int, int]],
    cur_entries: list[tuple[int, int]],
    diff: bwd.TapeDiff,
    *,
    pin: str | None = None,
) -> DetailedDiffSummary:
    target = diff.first_tick if diff.first_tick is not None else diff.first_orders_tick
    return DetailedDiffSummary(
        identical=(diff.first_tick is None and diff.first_orders_tick is None),
        first_divergent_tick=diff.first_tick,
        first_orders_divergent_tick=diff.first_orders_tick,
        ref_len=diff.ref_len,
        cur_len=diff.cur_len,
        t_minus_1=_row_at(ref_entries, cur_entries, target - 1) if (target is not None and target > 0) else None,
        t=_row_at(ref_entries, cur_entries, target) if target is not None else None,
        ref_final_world_hash=bwd.fmt_hex(diff.ref_final),
        cur_final_world_hash=bwd.fmt_hex(diff.cur_final),
        ref_final_orders_hash=bwd.fmt_hex(ref_entries[-1][1] if ref_entries else None),
        cur_final_orders_hash=bwd.fmt_hex(cur_entries[-1][1] if cur_entries else None),
        pin=pin,
    )


def _format_row(label: str, row: TickHashRow) -> str:
    w_tag = "MATCHED" if row.ref_world_hash == row.cur_world_hash else "DIVERGED"
    o_tag = "MATCHED" if row.ref_orders_hash == row.cur_orders_hash else "DIVERGED"
    return (
        f"  {label} ({row.tick}): "
        f"world_hash ref={row.ref_world_hash} cur={row.cur_world_hash} ({w_tag}) | "
        f"orders_hash ref={row.ref_orders_hash} cur={row.cur_orders_hash} ({o_tag})"
    )


def format_detailed_tape_diff(summary: DetailedDiffSummary) -> str:
    prefix = f"[{summary.pin}] " if summary.pin else ""
    if summary.identical:
        return (
            f"{prefix}IDENTICAL ({summary.ref_len} entries, final_tick={max(summary.ref_len - 1, 0)}, "
            f"final_world_hash={summary.ref_final_world_hash}, final_orders_hash={summary.ref_final_orders_hash})"
        )

    lines: list[str] = []
    if summary.first_divergent_tick is None:
        lines.append(
            f"{prefix}WORLD HASHES IDENTICAL ({summary.ref_len} entries), "
            f"BUT orders_hash DIVERGED AT T = {summary.first_orders_divergent_tick}"
        )
    else:
        lines.append(f"{prefix}EXACT FIRST DIVERGENT TICK: T = {summary.first_divergent_tick}")
    if summary.t_minus_1 is not None:
        lines.append(_format_row("tick T-1", summary.t_minus_1))
    if summary.t is not None:
        lines.append(_format_row("tick T  ", summary.t))

    if summary.first_orders_divergent_tick is None:
        lines.append("  classification: SIMULATION DRIFT (orders_hash identical across all ticks)")
    elif summary.first_divergent_tick is None:
        lines.append(
            f"  classification: ORDERS HASH DRIFT ONLY (first orders_hash mismatch at tick {summary.first_orders_divergent_tick})"
        )
    elif summary.first_orders_divergent_tick <= summary.first_divergent_tick:
        lines.append(
            f"  classification: ORDERS DIVERGED AT OR BEFORE T "
            f"(first orders_hash mismatch at tick {summary.first_orders_divergent_tick})"
        )
    else:
        lines.append(
            f"  classification: SIMULATION DRIFT FIRST "
            f"(orders_hash matched through T; first orders_hash mismatch later at tick {summary.first_orders_divergent_tick})"
        )
    lines.append(
        f"  tape lengths: ref={summary.ref_len} cur={summary.cur_len} | "
        f"final_world_hash: {summary.ref_final_world_hash} -> {summary.cur_final_world_hash} | "
        f"final_orders_hash: {summary.ref_final_orders_hash} -> {summary.cur_final_orders_hash}"
    )
    return "\n".join(lines)


def tape_diff_dict(summary: DetailedDiffSummary) -> dict:
    payload = dataclasses.asdict(summary)
    if summary.pin is None:
        payload.pop("pin", None)
    return payload


def locate_checkpoint_window(pin_entry: dict, cur_tape: bwd.Tape) -> CheckpointWindow:
    """Linear-scan manifest checkpoints against cur_tape (exact even under transient hash reconvergence)."""
    name = str(pin_entry["name"])
    expected_final_tick = int(pin_entry["final_tick"])
    actual_final_tick = max(len(cur_tape.entries) - 1, 0)
    checkpoints = list(pin_entry.get("checkpoints", []))
    if not checkpoints or int(checkpoints[-1]["tick"]) != expected_final_tick:
        checkpoints.append(
            {
                "tick": expected_final_tick,
                "world_hash": pin_entry["final_world_hash"],
                "orders_hash": pin_entry["final_orders_hash"],
            }
        )

    prev_good_tick = 0
    for idx, cp in enumerate(checkpoints):
        bad_tick = int(cp["tick"])
        exp_w = parse_hex_u64(cp["world_hash"])
        exp_o = parse_hex_u64(cp["orders_hash"])
        act_w, act_o = _entry_at(cur_tape.entries, bad_tick)
        if act_w != exp_w or act_o != exp_o:
            return CheckpointWindow(
                pin=name,
                identical_to_manifest=False,
                prev_good_checkpoint_tick=prev_good_tick,
                first_bad_checkpoint_tick=bad_tick,
                window_start_tick=prev_good_tick + 1 if idx > 0 else 0,
                window_end_tick=bad_tick,
                world_diverged_at_checkpoint=(act_w != exp_w),
                orders_diverged_at_checkpoint=(act_o != exp_o),
                expected_world_hash=bwd.fmt_hex(exp_w),
                actual_world_hash=bwd.fmt_hex(act_w),
                expected_orders_hash=bwd.fmt_hex(exp_o),
                actual_orders_hash=bwd.fmt_hex(act_o),
                final_tick_expected=expected_final_tick,
                final_tick_actual=actual_final_tick,
            )
        prev_good_tick = bad_tick

    if actual_final_tick != expected_final_tick:
        return CheckpointWindow(
            pin=name,
            identical_to_manifest=False,
            prev_good_checkpoint_tick=expected_final_tick,
            first_bad_checkpoint_tick=expected_final_tick + 1,
            window_start_tick=expected_final_tick + 1,
            window_end_tick=actual_final_tick,
            world_diverged_at_checkpoint=True,
            orders_diverged_at_checkpoint=True,
            expected_world_hash="<eof>",
            actual_world_hash=bwd.fmt_hex(cur_tape.final_world_hash),
            expected_orders_hash="<eof>",
            actual_orders_hash=bwd.fmt_hex(cur_tape.final_orders_hash),
            final_tick_expected=expected_final_tick,
            final_tick_actual=actual_final_tick,
        )

    return CheckpointWindow(
        pin=name,
        identical_to_manifest=True,
        prev_good_checkpoint_tick=expected_final_tick,
        first_bad_checkpoint_tick=None,
        window_start_tick=None,
        window_end_tick=None,
        world_diverged_at_checkpoint=False,
        orders_diverged_at_checkpoint=False,
        expected_world_hash=pin_entry["final_world_hash"],
        actual_world_hash=bwd.fmt_hex(cur_tape.final_world_hash),
        expected_orders_hash=pin_entry["final_orders_hash"],
        actual_orders_hash=bwd.fmt_hex(cur_tape.final_orders_hash),
        final_tick_expected=expected_final_tick,
        final_tick_actual=actual_final_tick,
    )


def format_checkpoint_window(win: CheckpointWindow) -> str:
    if win.identical_to_manifest:
        return (
            f"[{win.pin}] CHECKPOINTS MATCH MANIFEST "
            f"(final_tick={win.final_tick_actual}, world_hash={win.actual_world_hash}, "
            f"orders_hash={win.actual_orders_hash})"
        )
    return "\n".join(
        [
            f"[{win.pin}] FIRST DIVERGENT CHECKPOINT WINDOW: "
            f"ticks [{win.window_start_tick}..={win.window_end_tick}] "
            f"(last matching checkpoint={win.prev_good_checkpoint_tick}, first bad={win.first_bad_checkpoint_tick})",
            f"  at tick {win.first_bad_checkpoint_tick}: "
            f"world_hash expected={win.expected_world_hash} actual={win.actual_world_hash} "
            f"({'DIVERGED' if win.world_diverged_at_checkpoint else 'MATCHED'}) | "
            f"orders_hash expected={win.expected_orders_hash} actual={win.actual_orders_hash} "
            f"({'DIVERGED' if win.orders_diverged_at_checkpoint else 'MATCHED'})",
            f"  final_tick: expected={win.final_tick_expected} actual={win.final_tick_actual}",
        ]
    )


def run_coverage_in_worktree(
    worktree: Path,
    *,
    runner: list[str],
    profile: str,
    pin_name: str,
    pin_path: Path,
    dump_tape_dir: Path | None = None,
    dump_tick: int | None = None,
    stop_after_dump: bool = False,
    target_dir: Path | None = None,
    timeout: int = DEFAULT_TEST_TIMEOUT_SECS,
) -> subprocess.CompletedProcess[str]:
    env = os.environ.copy()
    env["DOTAOSS_COVERAGE_PIN"] = pin_name
    env["DOTAOSS_COVERAGE_PIN_FILE"] = str(pin_path.resolve())
    for key in (
        "DOTAOSS_COVERAGE_VERIFY",
        "DOTAOSS_COVERAGE_RECORD_PIN",
        "DOTAOSS_COVERAGE_RECORD_TOKEN",
        "DOTAOSS_COVERAGE_TAPE_DIR",
        "DOTAOSS_COVERAGE_DUMP_TAPE_DIR",
        "DOTAOSS_COVERAGE_DUMP_TICK",
        "DOTAOSS_COVERAGE_STOP_AFTER_DUMP",
    ):
        env.pop(key, None)
    if dump_tape_dir is not None:
        env["DOTAOSS_COVERAGE_DUMP_TAPE_DIR"] = str(dump_tape_dir.resolve())
    if dump_tick is not None:
        env["DOTAOSS_COVERAGE_DUMP_TICK"] = str(dump_tick)
    if stop_after_dump:
        env["DOTAOSS_COVERAGE_STOP_AFTER_DUMP"] = "1"
    if target_dir is not None:
        env["CARGO_TARGET_DIR"] = str(target_dir.resolve())

    cmd = [
        *runner,
        "cargo",
        "test",
        "--profile",
        profile,
        "-p",
        "dotaoss_world",
        "--test",
        "coverage_determinism",
        "full_coverage_determinism_pins",
        "--",
        "--ignored",
        "--exact",
        "--nocapture",
    ]
    try:
        return subprocess.run(
            cmd,
            cwd=worktree,
            env=env,
            capture_output=True,
            text=True,
            check=False,
            timeout=timeout,
        )
    except subprocess.TimeoutExpired as exc:
        raise CoverageBisectError(f"coverage bisect test run timed out after {timeout}s in {worktree}") from exc


def extract_tick_dump_lines(stdout: str) -> list[str]:
    return [
        line
        for line in stdout.splitlines()
        if line.startswith(("COVERAGE_TICK_DUMP", "  world ", "  order ", "  event ", "coverage_pin "))
    ]


# ---------------------------------------------------------------------------
# Subcommand handlers
# ---------------------------------------------------------------------------


def cmd_diff_tape(args: argparse.Namespace) -> int:
    ref_tape = bwd.read_tape(Path(args.ref_tape))
    cur_tape = bwd.read_tape(Path(args.cur_tape))
    diff = bwd.diff_tapes(ref_tape.entries, cur_tape.entries)
    summary = summarize_tape_diff(ref_tape.entries, cur_tape.entries, diff)
    if args.json:
        print(json.dumps(tape_diff_dict(summary), indent=2))
    else:
        print(format_detailed_tape_diff(summary))
    return 0 if summary.identical else 1


def cmd_diff_tape_dir(args: argparse.Namespace) -> int:
    ref_dir = Path(args.ref_dir).resolve()
    cur_dir = Path(args.cur_dir).resolve()
    if not ref_dir.is_dir():
        raise CoverageBisectError(f"reference tape directory does not exist: {ref_dir}")
    if not cur_dir.is_dir():
        raise CoverageBisectError(f"current tape directory does not exist: {cur_dir}")

    names = [args.pin] if args.pin else sorted({p.stem for p in ref_dir.glob("*.bin")} | {p.stem for p in cur_dir.glob("*.bin")})
    if not names:
        raise CoverageBisectError(f"no .bin tapes found in {ref_dir} or {cur_dir}")

    results: list[dict] = []
    any_diverged = False
    for name in names:
        ref_path = ref_dir / f"{name}.bin"
        cur_path = cur_dir / f"{name}.bin"
        if not ref_path.is_file():
            raise CoverageBisectError(f"missing reference tape for pin {name}: {ref_path}")
        if not cur_path.is_file():
            raise CoverageBisectError(f"missing current tape for pin {name}: {cur_path}")
        ref_tape = bwd.read_tape(ref_path)
        cur_tape = bwd.read_tape(cur_path)
        summary = summarize_tape_diff(ref_tape.entries, cur_tape.entries, bwd.diff_tapes(ref_tape.entries, cur_tape.entries), pin=name)
        if not summary.identical:
            any_diverged = True
        if args.json:
            results.append(tape_diff_dict(summary))
        else:
            print(format_detailed_tape_diff(summary))

    if args.json:
        print(json.dumps({"identical": not any_diverged, "pins": results}, indent=2))
    return 1 if any_diverged else 0


def cmd_checkpoint_window(args: argparse.Namespace) -> int:
    pin_path = Path(args.pin_file).resolve() if args.pin_file else default_pin_path()
    pin_entry = find_manifest_pin(load_pin_manifest(pin_path), args.pin)
    cur_tape = bwd.read_tape(Path(args.cur_tape))
    win = locate_checkpoint_window(pin_entry, cur_tape)

    exact_summary: DetailedDiffSummary | None = None
    if args.ref_tape:
        ref_tape = bwd.read_tape(Path(args.ref_tape))
        exact_summary = summarize_tape_diff(
            ref_tape.entries, cur_tape.entries, bwd.diff_tapes(ref_tape.entries, cur_tape.entries), pin=args.pin
        )

    if args.json:
        payload = dataclasses.asdict(win)
        payload["exact_tape_diff"] = tape_diff_dict(exact_summary) if exact_summary is not None else None
        print(json.dumps(payload, indent=2))
    else:
        print(format_checkpoint_window(win))
        if exact_summary is not None:
            print(format_detailed_tape_diff(exact_summary))

    if not win.identical_to_manifest or (exact_summary is not None and not exact_summary.identical):
        return 1
    return 0


def cmd_tick_bisect(args: argparse.Namespace) -> int:
    root = Path(args.repo).resolve() if args.repo else bwd.repo_root()
    pin_path = Path(args.pin_file).resolve() if args.pin_file else default_pin_path(root)
    pin_entry = find_manifest_pin(load_pin_manifest(pin_path), args.pin)
    runner = bwd.detect_runner(args.runner, root)
    target_dir = Path(args.target_dir).resolve() if args.target_dir else None
    ref_tape_path = (
        Path(args.ref_tape).resolve()
        if args.ref_tape
        else (Path(args.ref_dir).resolve() / f"{args.pin}.bin" if args.ref_dir else None)
    )

    scratch = Path(tempfile.mkdtemp(prefix="dotaoss-cov-tick-bisect-"))
    try:
        dump_dir = scratch / "cur_tapes"
        dump_dir.mkdir(parents=True, exist_ok=True)
        proc = run_coverage_in_worktree(
            root,
            runner=runner,
            profile=args.profile,
            pin_name=args.pin,
            pin_path=pin_path,
            dump_tape_dir=dump_dir,
            target_dir=target_dir,
        )
        cur_tape_path = dump_dir / f"{args.pin}.bin"
        if not cur_tape_path.is_file():
            raise CoverageBisectError(
                f"failed producing tape for pin {args.pin} (rc={proc.returncode}):\n"
                f"{proc.stdout[-1500:]}\n{proc.stderr[-1500:]}"
            )
        cur_tape = bwd.read_tape(cur_tape_path)
        win = locate_checkpoint_window(pin_entry, cur_tape)
        print(format_checkpoint_window(win))

        dump_tick: int | None = None
        diverged = not win.identical_to_manifest
        if ref_tape_path is not None:
            ref_tape = bwd.read_tape(ref_tape_path)
            summary = summarize_tape_diff(
                ref_tape.entries, cur_tape.entries, bwd.diff_tapes(ref_tape.entries, cur_tape.entries), pin=args.pin
            )
            print(format_detailed_tape_diff(summary))
            if not summary.identical:
                diverged = True
                dump_tick = (
                    summary.first_divergent_tick
                    if summary.first_divergent_tick is not None
                    else summary.first_orders_divergent_tick
                )
        elif not win.identical_to_manifest:
            dump_tick = win.first_bad_checkpoint_tick

        if dump_tick is not None:
            dump_proc = run_coverage_in_worktree(
                root,
                runner=runner,
                profile=args.profile,
                pin_name=args.pin,
                pin_path=pin_path,
                dump_tick=dump_tick,
                stop_after_dump=True,
                target_dir=target_dir,
            )
            print(f"\n--- CURRENT TREE [{args.pin}] World diagnostics around T={dump_tick} ---")
            dump_lines = extract_tick_dump_lines(dump_proc.stdout)
            if dump_lines:
                print("\n".join(dump_lines))
            else:
                print(dump_proc.stdout[-2000:])
                if dump_proc.stderr:
                    print(dump_proc.stderr[-1000:])

        return 1 if diverged else 0
    finally:
        shutil.rmtree(scratch, ignore_errors=True)


def cmd_bisect(args: argparse.Namespace) -> int:
    root = Path(args.repo).resolve() if args.repo else bwd.repo_root()
    pin_path = Path(args.pin_file).resolve() if args.pin_file else default_pin_path(root)
    find_manifest_pin(load_pin_manifest(pin_path), args.pin)
    runner = bwd.detect_runner(args.runner, root)
    commits = bwd.commit_range(root, args.good_rev, args.bad_rev)
    target_dir = (
        Path(args.target_dir).resolve()
        if args.target_dir
        else (root / "target" / "bisect-coverage").resolve()
    )
    temp_tapes = Path(tempfile.mkdtemp(prefix="dotaoss-coverage-tapes-")) if not args.keep_tapes else None
    tapes_dir = Path(args.keep_tapes).resolve() if args.keep_tapes else temp_tapes
    assert tapes_dir is not None

    def evaluate_commit(
        wt: Path, sha: str, out_dir: Path
    ) -> tuple[Path | None, subprocess.CompletedProcess[str]]:
        commit_dir = out_dir / sha
        commit_dir.mkdir(parents=True, exist_ok=True)
        tape_out = commit_dir / f"{args.pin}.bin"
        if tape_out.exists():
            tape_out.unlink()
        proc = run_coverage_in_worktree(
            wt,
            runner=runner,
            profile=args.profile,
            pin_name=args.pin,
            pin_path=pin_path,
            dump_tape_dir=commit_dir,
            target_dir=target_dir,
        )
        return (tape_out if tape_out.is_file() else None), proc

    def dump_commit(wt: Path, _sha: str, dump_target: int) -> tuple[str, list[str], subprocess.CompletedProcess[str]]:
        dump_proc = run_coverage_in_worktree(
            wt,
            runner=runner,
            profile=args.profile,
            pin_name=args.pin,
            pin_path=pin_path,
            dump_tick=dump_target,
            stop_after_dump=True,
            target_dir=target_dir,
        )
        return f" [{args.pin}]", extract_tick_dump_lines(dump_proc.stdout), dump_proc

    try:
        found = bwd.run_worktree_commit_bisect(
            root=root,
            commits=commits,
            worktree_prefix="dotaoss-coverage-bisect",
            tapes_dir=tapes_dir,
            evaluate_commit=evaluate_commit,
            dump_commit=dump_commit,
            format_diff=lambda good_t, bad_t, exact: format_detailed_tape_diff(
                summarize_tape_diff(good_t.entries, bad_t.entries, exact, pin=args.pin)
            ),
            header_lines=[f"PIN:              {args.pin}"],
            subject_tag=args.pin,
        )
        return 3 if found is None else 0
    finally:
        if temp_tapes is not None:
            shutil.rmtree(temp_tapes, ignore_errors=True)


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = parser.add_subparsers(dest="command", required=True)

    p_diff = sub.add_parser("diff-tape", help="report exact first divergent world/orders tick (T-1 and T) between two DWTAPE01 tapes")
    p_diff.add_argument("--ref-tape", required=True, help="baseline DWTAPE01 tape file")
    p_diff.add_argument("--cur-tape", required=True, help="current DWTAPE01 tape file")
    p_diff.add_argument("--json", action="store_true", help="emit JSON summary")
    p_diff.set_defaults(func=cmd_diff_tape)

    p_diff_dir = sub.add_parser("diff-tape-dir", help="compare all <pin>.bin DWTAPE01 tapes (or one --pin) across two directories")
    p_diff_dir.add_argument("--ref-dir", required=True, help="baseline DWTAPE01 tape directory")
    p_diff_dir.add_argument("--cur-dir", required=True, help="current DWTAPE01 tape directory")
    p_diff_dir.add_argument("--pin", default=None, help="optional single pin name to compare")
    p_diff_dir.add_argument("--json", action="store_true", help="emit JSON summary")
    p_diff_dir.set_defaults(func=cmd_diff_tape_dir)

    p_win = sub.add_parser("checkpoint-window", help="scan manifest checkpoints (and optional reference tape) for a pin")
    p_win.add_argument("--pin", required=True, help="coverage pin name (e.g. heroes_00, objectives_all)")
    p_win.add_argument("--cur-tape", required=True, help="current DWTAPE01 tape file for this pin")
    p_win.add_argument("--pin-file", default=None, help="coverage_determinism_pins.json path")
    p_win.add_argument("--ref-tape", default=None, help="optional baseline DWTAPE01 tape for exact tick T")
    p_win.add_argument("--json", action="store_true", help="emit JSON summary")
    p_win.set_defaults(func=cmd_checkpoint_window)

    p_tb = sub.add_parser("tick-bisect", help="run one pin in the current tree, find first divergent checkpoint/tick T, and dump World diagnostics")
    p_tb.add_argument("--pin", required=True, help="coverage pin name")
    p_tb.add_argument("--pin-file", default=None, help="coverage_determinism_pins.json path")
    p_tb.add_argument("--ref-tape", default=None, help="baseline DWTAPE01 tape file for exact tick T")
    p_tb.add_argument("--ref-dir", default=None, help="baseline DWTAPE01 tape dir containing <pin>.bin")
    p_tb.add_argument("--runner", default=None, help="optional command prefix wrapping cargo (overrides HEAVY)")
    p_tb.add_argument("--profile", default="test-release", help="Cargo profile (default: test-release)")
    p_tb.add_argument("--target-dir", default=None, help="CARGO_TARGET_DIR override")
    p_tb.add_argument("--repo", default=None, help="git repository root (default: cwd top-level)")
    p_tb.set_defaults(func=cmd_tick_bisect)

    p_bisect = sub.add_parser("bisect", help="binary-search first-parent commits in good..bad for one coverage pin and dump T-1/T World diagnostics")
    p_bisect.add_argument("--good-rev", required=True, help="known-good git revision (ancestor of bad-rev)")
    p_bisect.add_argument("--bad-rev", required=True, help="known-bad git revision")
    p_bisect.add_argument("--pin", required=True, help="coverage pin name (e.g. heroes_00, objectives_all)")
    p_bisect.add_argument("--pin-file", default=None, help="coverage_determinism_pins.json path")
    p_bisect.add_argument("--runner", default=None, help="optional command prefix wrapping cargo (overrides HEAVY)")
    p_bisect.add_argument("--profile", default="test-release", help="Cargo profile (default: test-release)")
    p_bisect.add_argument("--target-dir", default=None, help="CARGO_TARGET_DIR for bisect worktree")
    p_bisect.add_argument("--keep-tapes", default=None, help="preserve evaluated commit tapes inside DIR")
    p_bisect.add_argument("--repo", default=None, help="git repository root (default: cwd top-level)")
    p_bisect.set_defaults(func=cmd_bisect)

    return parser


def main(argv: list[str] | None = None) -> int:
    parser = build_parser()
    args = parser.parse_args(argv)
    try:
        return args.func(args)
    except bwd.WorkshopError as exc:
        print(f"bisect_coverage_determinism: ERROR: {exc}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
