"""Unit tests for tools/kani.sh and its gate/extended_gate integration."""

from __future__ import annotations

import os
import re
import subprocess
import tempfile
import unittest
from pathlib import Path

TOOLS = Path(__file__).resolve().parent
REPO = TOOLS.parent
WIRE_LAYOUT = REPO / "crates/dotaoss_proto/registry/wire.txt"
PROTO_PROOFS = REPO / "crates/dotaoss_proto/src/proofs.rs"
CORE_PROOFS = REPO / "crates/dotaoss_core/src/proofs.rs"
# What a client sends: the enums whose decoding is proved one tag at a time.
CLIENT_ENUMS = ("ClientMsg", "Order", "SeatOrder", "Cheat")


def proof_modules() -> list[tuple[str, str, str]]:
    """Return (crate, module, source) for every file under crates/ with a #[kani::proof]; the module is as Kani names it,
    'server::transport_proofs' for src/server/transport_proofs.rs."""
    found = []
    for path in sorted((REPO / "crates").rglob("*.rs")):
        source = path.read_text(encoding="utf-8", errors="replace")
        if "#[kani::proof]" in source:
            crate, _, *module = path.relative_to(REPO / "crates").with_suffix("").parts
            found.append((crate, "::".join(module), source))
    return found


def parse_proof_sources() -> dict[tuple[str, str], bool]:
    """Return {(crate, '<module>::<fn>'): uses_stubbing} for every #[kani::proof] under crates/."""
    found: dict[tuple[str, str], bool] = {}
    for crate, module, source in proof_modules():
        lines = source.splitlines()
        for i, line in enumerate(lines):
            if line.strip() != "#[kani::proof]":
                continue
            uses_stub = False
            j = i + 1
            while j < len(lines) and not lines[j].lstrip().startswith("fn "):
                if "kani::stub" in lines[j]:
                    uses_stub = True
                j += 1
            match = re.match(r"fn\s+([A-Za-z0-9_]+)", lines[j].strip())
            if not match:
                raise AssertionError(f"missing fn after #[kani::proof] in {crate} {module}, line {i + 1}")
            key = (crate, f"{module}::{match.group(1)}")
            if key in found:
                raise AssertionError(f"duplicate harness {key}")
            found[key] = uses_stub
    return found


def wire_variants(layout: str, enum: str) -> set[tuple[int, str]]:
    """Return the (tag, variant) rows of one enum in the committed wire layout."""
    rows = re.findall(rf"^variant {enum} (\d+) (\w+)", layout, flags=re.MULTILINE)
    return {(int(tag), variant) for tag, variant in rows}


def proof_bodies(source: str) -> str:
    """Return the text of every #[kani::proof] function, without its comments."""
    bodies = re.findall(r"^#\[kani::proof\]\n.*?^}$", source, flags=re.MULTILINE | re.DOTALL)
    return re.sub(r"//.*", "", "\n".join(bodies))


def decoded_variants(proofs: str, enum: str) -> set[tuple[int, str]]:
    """Return the (tag, variant) pairs of one enum that the proofs decode."""
    bodies = proof_bodies(proofs)
    arms = re.findall(rf"decode_tag!\(\s*{enum},\s*(\d+) (\w+),", bodies)
    for table in re.findall(rf"decode_tags!\(\s*{enum},\s*\w+:(.*?)\)", bodies, flags=re.DOTALL):
        arms += re.findall(r"(\d+) (\w+)\[\d+\]", table)
    return {(int(tag), variant) for tag, variant in arms}


def decode_drift(layout: str, proofs: str, enum: str) -> list[str]:
    """Say where the tags the proofs decode for one enum differ from the committed wire layout."""
    wire = wire_variants(layout, enum)
    decoded = decoded_variants(proofs, enum)
    drift = [f"{enum} {tag} {variant}: no proof decodes it" for tag, variant in sorted(wire - decoded)]
    drift += [f"{enum} {tag} {variant}: not in the wire layout" for tag, variant in sorted(decoded - wire)]
    refused = re.findall(rf"check_unknown_tags_refused::<{enum}>\((\d+)\)", proof_bodies(proofs))
    if refused != [str(len(wire))]:
        drift.append(f"{enum}: first unknown tag is {len(wire)}, the proofs refuse {refused}")
    return drift


def shared_statics(proofs: str) -> list[str]:
    """Name the statics of a proof module that may start with the bytes of a constant or of another static."""
    code = re.sub(r"\s*//.*", "", proofs)
    statics = re.findall(
        r"^\s*(?:pub(?:\([^)]*\))?\s+)?static\s+(?:mut\s+)?(\w+):(.*?);$", code, flags=re.MULTILINE | re.DOTALL
    )
    shared, taken = [], []
    for name, rest in statics:
        starts = re.findall(r"::new\((.*?)\)", rest) or [rest.partition("=")[2].strip()]
        if starts in taken or not all(re.fullmatch(r"UNSHARED(?: \+ [1-9]\d*)?", start) for start in starts):
            shared.append(name)
        taken.append(starts)
    return shared


def list_kani(*args: str) -> list[tuple[str, str, str, str, str]]:
    proc = subprocess.run(
        ["bash", str(TOOLS / "kani.sh"), *args],
        cwd=REPO,
        capture_output=True,
        text=True,
        check=True,
    )
    rows = []
    for line in proc.stdout.splitlines():
        parts = line.split("\t")
        if len(parts) != 5:
            raise AssertionError(f"unexpected --list row: {line!r}")
        rows.append((parts[0], parts[1], parts[2], parts[3], parts[4]))
    return rows


class KaniManifestTest(unittest.TestCase):
    def test_manifest_is_bijection_with_proof_sources(self) -> None:
        source_harnesses = parse_proof_sources()
        listed = list_kani("--list")
        self.assertEqual(listed, list_kani("--lane", "list"))

        ids = [row[0] for row in listed]
        self.assertEqual(len(ids), len(set(ids)), "duplicate harness IDs in tools/kani.sh")

        listed_map: dict[tuple[str, str], tuple[str, str, str]] = {}
        for hid, lane, crate, harness, flags in listed:
            self.assertIn(lane, {"gate", "ext", "night"})
            key = (crate, harness)
            self.assertNotIn(key, listed_map, f"duplicate harness entry {key}")
            listed_map[key] = (hid, lane, flags)

        self.assertEqual(set(listed_map.keys()), set(source_harnesses.keys()))

        for (crate, harness), uses_stub in source_harnesses.items():
            _, _, flags = listed_map[(crate, harness)]
            if uses_stub:
                self.assertIn("-Z stubbing", flags, f"{crate} {harness} requires -Z stubbing")
            if crate == "dotaoss_wire":
                self.assertIn("--features server", flags, f"{crate} {harness} requires --features server")

    def test_statics_of_the_proofs_start_at_values_nothing_else_has(self) -> None:
        # Kani 0.68 may keep a static and a constant of the same bytes as one. A write to a static that starts at zero
        # then changes, say, the capacity of every new vector, and the proof is about another program.
        self.assertEqual(
            shared_statics(
                "static CALLS: AtomicUsize = AtomicUsize::new(0);\n"
                "static SEEN: AtomicBool =\n    AtomicBool::new(false);\n"
                "static COSTS: [AtomicUsize; 2] = [\n    AtomicUsize::new(UNSHARED),\n    AtomicUsize::new(7),\n];\n"
                "pub static OPEN: AtomicUsize = AtomicUsize::new(1); // a note\n"
                "pub(crate) static CRATE: AtomicUsize = AtomicUsize::new(2);\n"
                "pub(in crate::server) static mut INNER: usize = 3;\n"
                "fn stub() {\n    static LOCAL: AtomicUsize = AtomicUsize::new(4);\n}\n"
                "static TOTAL: AtomicUsize = AtomicUsize::new(UNSHARED);\n"
                "static NEXT: AtomicUsize = AtomicUsize::new(UNSHARED + 1);\n"
                "static mut LAST: usize = UNSHARED + 2;\n"
                "static PAIR: [AtomicUsize; 2] = [AtomicUsize::new(UNSHARED), AtomicUsize::new(UNSHARED)];\n"
                "static TWIN: AtomicUsize = AtomicUsize::new(UNSHARED + 1);\n"
                "static SAME: AtomicUsize = AtomicUsize::new(UNSHARED + 0);\n"
            ),
            ["CALLS", "SEEN", "COSTS", "OPEN", "CRATE", "INNER", "LOCAL", "TWIN", "SAME"],
        )
        for crate in ("dotaoss_proto", "dotaoss_wire", "dotaoss_core"):
            with self.subTest(crate=crate):
                # Every proof module of the crate at once: two of them must not have statics that start alike either.
                proofs = "\n".join(source for owner, _, source in proof_modules() if owner == crate)
                unshared = re.search(r"^const UNSHARED: \w+ = (\w+);$", proofs, flags=re.MULTILINE)
                self.assertIsNotNone(unshared)
                self.assertNotEqual(int(unshared[1], 0), 0)
                self.assertEqual(shared_statics(proofs), [])

    def test_lane_selection_and_filters(self) -> None:
        gate_rows = list_kani("--lane", "gate", "--list")
        ext_rows = list_kani("--lane", "ext", "--list")
        night_rows = list_kani("--lane", "night", "--list")
        all_rows = list_kani("--lane", "all", "--list")

        self.assertTrue(all(row[1] == "gate" for row in gate_rows))
        self.assertEqual({row[2] for row in gate_rows}, {"dotaoss_proto", "dotaoss_wire", "dotaoss_core"})
        self.assertTrue(all(row[1] in {"gate", "ext"} for row in ext_rows))
        self.assertTrue(all(row[1] == "night" for row in night_rows))
        self.assertGreater(len(gate_rows), 0)
        self.assertGreater(len(ext_rows), len(gate_rows))
        self.assertEqual(len(ext_rows) + len(night_rows), len(all_rows))

        # Every expected ID family appears in the ext lane.
        ext_ids = {row[0] for row in ext_rows}
        for prefix in (
            "P1", "P2", "P3", "P4", "P5", "P6", "P7", "P8", "P9", "P10",
            "P11", "P12", "P13", "P14", "P15", "P16", "P17",
            "W1", "W2", "W3", "W4", "W5", "W6", "W7", "W8", "W9", "W10", "W11", "W12", "W13",
            "C1", "C2", "C3", "C4", "C5", "C10",
        ):
            self.assertTrue(
                any(hid == prefix or (hid.startswith(prefix) and hid[len(prefix):].isalpha()) for hid in ext_ids),
                f"ext lane missing proof family {prefix}",
            )

        core_rows = list_kani("--lane", "gate", "--crate", "dotaoss_core", "--list")
        self.assertTrue(core_rows and all(row[2] == "dotaoss_core" for row in core_rows))

        single = list_kani("--lane", "all", "--harness", "P11", "--list")
        self.assertEqual(len(single), 1)
        self.assertEqual(single[0][3], "proofs::slot_domains")

        # A proof answers to its bare name in whatever module it is.
        for name, harness in (
            ("slot_domains", "proofs::slot_domains"),
            ("outbox_byte_budget", "server::transport_proofs::outbox_byte_budget"),
        ):
            with self.subTest(name=name):
                named = list_kani("--lane", "all", "--harness", name, "--list")
                self.assertEqual([row[3] for row in named], [harness])

    def test_unknown_lane_and_invalid_limits_fail_closed(self) -> None:
        bad_lane = subprocess.run(
            ["bash", str(TOOLS / "kani.sh"), "--lane", "bogus"],
            cwd=REPO,
            capture_output=True,
            text=True,
        )
        self.assertEqual(bad_lane.returncode, 2)

        bad_mem = subprocess.run(
            ["bash", str(TOOLS / "kani.sh"), "--lane", "gate", "--harness", "P11"],
            cwd=REPO,
            env=os.environ | {"KANI_MEM_LIMIT_KB": "0"},
            capture_output=True,
            text=True,
        )
        self.assertEqual(bad_mem.returncode, 2)

        bad_timeout = subprocess.run(
            ["bash", str(TOOLS / "kani.sh"), "--lane", "gate", "--harness", "P11"],
            cwd=REPO,
            env=os.environ | {"KANI_HARNESS_TIMEOUT": "abc"},
            capture_output=True,
            text=True,
        )
        self.assertEqual(bad_timeout.returncode, 2)


class WireTagTableTest(unittest.TestCase):
    """The proofs name wire tags by number. No lane notices a tag they miss, and only the night lane one that
    moved, so their tables must follow the layout the types are checked against."""

    @classmethod
    def setUpClass(cls) -> None:
        cls.layout = WIRE_LAYOUT.read_text(encoding="utf-8")
        cls.proto = PROTO_PROOFS.read_text(encoding="utf-8")
        cls.core = CORE_PROOFS.read_text(encoding="utf-8")

    def test_decode_proofs_cover_every_client_tag_and_no_stale_one(self) -> None:
        for enum in CLIENT_ENUMS:
            with self.subTest(enum=enum):
                self.assertEqual(decode_drift(self.layout, self.proto, enum), [])

    def test_missing_moved_commented_out_and_unproved_arms_are_drift(self) -> None:
        layout = "variant Order 0 Move {}\nvariant Order 1 Learn(Slot)\nvariant Order 2 Sell\nvariant Order 3 Buy\n"
        proofs = """
#[kani::proof]
fn order_decode() {
    check_unknown_tags_refused::<Order>(3);
    decode_tag!(Order, 0 Move, &payload);
    // decode_tag!(Order, 1 Learn, &payload);
    decode_tags!(Order, bytes: 2 Buy[3]);
}

fn not_a_proof() {
    decode_tag!(Order, 3 Buy, &payload);
}
"""
        self.assertEqual(
            decode_drift(layout, proofs, "Order"),
            [
                "Order 1 Learn: no proof decodes it",
                "Order 2 Sell: no proof decodes it",
                "Order 3 Buy: no proof decodes it",
                "Order 2 Buy: not in the wire layout",
                "Order: first unknown tag is 4, the proofs refuse ['3']",
            ],
        )

    def test_roundtrip_proofs_leave_out_only_what_the_runner_says(self) -> None:
        bodies = proof_bodies(self.proto)
        for enum, left_out in (("ClientMsg", {"Say", "Cheat"}), ("Order", set()), ("SeatOrder", set())):
            with self.subTest(enum=enum):
                tags = {int(tag) for tag in re.findall(rf"roundtrip!\(\s*{enum}\[\d+\] = \[(\d+)", bodies)}
                wire = wire_variants(self.layout, enum)
                self.assertEqual({variant for tag, variant in wire if tag not in tags}, left_out)

    def test_core_proofs_draw_every_order_and_cheat(self) -> None:
        for enum, generator in (("Order", "any_order"), ("Cheat", "any_cheat")):
            with self.subTest(enum=enum):
                body = re.search(rf"^fn {generator}\(.*?^}}$", self.core, flags=re.MULTILINE | re.DOTALL)
                self.assertIsNotNone(body)
                drawn = set(re.findall(rf"=> {enum}::(\w+)", body.group()))
                self.assertEqual(drawn, {variant for _, variant in wire_variants(self.layout, enum)})


class KaniRunnerBehaviorTest(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        self.bin_dir = self.root / "bin"
        self.bin_dir.mkdir()
        self.trace = self.root / "trace.log"
        self.trace.touch()

        # Fake `cargo` + `cargo-kani` for hermetic runner testing.
        fake_cargo = self.bin_dir / "cargo"
        fake_cargo.write_text(
            """#!/usr/bin/env bash
set -euo pipefail
if [ "$*" = "kani --version" ]; then
  echo "Kani Rust Verifier ${FAKE_VERSION-0.68.0} (cargo plugin)"
  exit 0
fi
ulim=$(ulimit -v)
printf '%s\t%s\n' "$ulim" "$*" >> "$FAKE_TRACE"
case "${FAKE_MODE:-ok}" in
  ok)
    echo " ** 0 of 12 failed"
    echo " ** 3 of 3 cover properties satisfied"
    echo "VERIFICATION:- SUCCESSFUL"
    echo "Verification Time: 0.42s"
    exit 0
    ;;
  no-sentinel)
    echo "nothing verified"
    exit 0
    ;;
  cover-fail)
    echo " ** 0 of 12 failed"
    echo " ** 1 of 3 cover properties satisfied"
    echo "VERIFICATION:- SUCCESSFUL"
    exit 0
    ;;
  cover-missing)
    echo " ** 0 of 12 failed"
    echo "VERIFICATION:- SUCCESSFUL"
    exit 0
    ;;
  timeout)
    sleep 5
    exit 0
    ;;
  fail)
    echo "VERIFICATION:- FAILED"
    exit 1
    ;;
esac
""",
            encoding="utf-8",
        )
        fake_cargo.chmod(0o755)
        fake_kani = self.bin_dir / "cargo-kani"
        fake_kani.write_text("#!/bin/sh\nexit 0\n", encoding="utf-8")
        fake_kani.chmod(0o755)

        self.env = {
            k: v
            for k, v in os.environ.items()
            if not k.startswith(("KANI_", "FAKE_"))
        } | {
            "PATH": f"{self.bin_dir}{os.pathsep}/usr/bin{os.pathsep}/bin",
            "FAKE_TRACE": str(self.trace),
        }

    def run_kani(self, *args: str, **extra_env: str) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            ["bash", str(TOOLS / "kani.sh"), *args],
            cwd=REPO,
            env=self.env | extra_env,
            capture_output=True,
            text=True,
        )

    def test_missing_cargo_kani_fails_closed(self) -> None:
        (self.bin_dir / "cargo-kani").unlink()
        proc = self.run_kani("--lane", "gate", "--harness", "P11")
        self.assertEqual(proc.returncode, 1)
        self.assertIn("reason=cargo-kani-missing", proc.stderr)

    def test_any_version_but_the_pinned_one_fails_closed_before_a_harness_runs(self) -> None:
        for version, installed in (("0.67.0", "0.67.0"), ("0.68.0-dev", "0.68.0-dev"), ("0.68.01", "0.68.01"), ("", "unknown")):
            with self.subTest(version=version):
                proc = self.run_kani("--lane", "gate", "--harness", "P11", FAKE_VERSION=version)
                self.assertEqual(proc.returncode, 1, proc.stdout + proc.stderr)
                self.assertIn(f"reason=kani-version-mismatch installed={installed} pinned=0.68.0", proc.stderr)
                self.assertNotIn("KANI-OK", proc.stdout)
        self.assertEqual(self.trace.read_text(encoding="utf-8"), "")

    def test_zero_matched_harnesses_fails_closed(self) -> None:
        proc = self.run_kani("--lane", "gate", "--harness", "does_not_exist")
        self.assertEqual(proc.returncode, 1)
        self.assertIn("reason=no-harnesses-matched", proc.stderr)

    def test_passes_with_ulimit_and_prints_summary(self) -> None:
        proc = self.run_kani(
            "--lane",
            "gate",
            "--crate",
            "dotaoss_wire",
            KANI_MEM_LIMIT_KB="4194304",
            KANI_HARNESS_TIMEOUT="30",
        )
        self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
        self.assertIn("KANI-OK lane=gate passed=5 total=5", proc.stdout)
        lines = self.trace.read_text(encoding="utf-8").splitlines()
        self.assertEqual(len(lines), 5)
        for line in lines:
            ulim, argv = line.split("\t", 1)
            self.assertEqual(ulim, "4194304")
            self.assertIn("--features server", argv)

    def test_fails_closed_on_missing_sentinel_cover_fail_rc_and_timeout(self) -> None:
        for mode, harness, expected_status in (
            ("no-sentinel", "P11", "status=NO-SENTINEL"),
            ("cover-fail", "P11", "status=COVER-FAIL"),
            ("cover-missing", "P1", "status=COVER-MISSING"),
            ("fail", "P11", "status=RC"),
            ("timeout", "P11", "status=TIMEOUT"),
        ):
            with self.subTest(mode=mode):
                extra = {"FAKE_MODE": mode}
                if mode == "timeout":
                    extra["KANI_HARNESS_TIMEOUT"] = "1"
                proc = self.run_kani("--lane", "gate", "--harness", harness, **extra)
                self.assertEqual(proc.returncode, 1, proc.stdout + proc.stderr)
                self.assertIn(expected_status, proc.stderr)

    def test_night_lane_uses_extended_default_timeout(self) -> None:
        proc = self.run_kani("--lane", "night", "--harness", "P2a1")
        self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
        self.assertIn("timeout_s=1800", proc.stdout)


class ExtendedGateKaniWiringTest(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        self.repo = self.root / "repo"
        (self.repo / "tools").mkdir(parents=True)
        (self.repo / "tools/extended_gate.sh").write_text(
            (TOOLS / "extended_gate.sh").read_text(encoding="utf-8"),
            encoding="utf-8",
        )
        (self.repo / "tools/extended_gate.sh").chmod(0o755)
        (self.repo / "tools/workshop_determinism_pin.json").write_text("{}", encoding="utf-8")

        self.trace = self.root / "trace.log"
        self.trace.touch()
        kani_stub = self.repo / "tools/kani.sh"
        kani_stub.write_text(
            """#!/bin/sh
echo "kani.sh $*" >> "$EXT_TRACE"
[ -z "${EXT_KANI_FAILS:-}" ]
""",
            encoding="utf-8",
        )
        kani_stub.chmod(0o755)

        bin_dir = self.root / "bin"
        bin_dir.mkdir()
        cargo_stub = bin_dir / "cargo"
        cargo_stub.write_text('#!/bin/sh\necho "cargo $*" >> "$EXT_TRACE"\nexit 0\n', encoding="utf-8")
        cargo_stub.chmod(0o755)

        self.env = {
            k: v
            for k, v in os.environ.items()
            if not k.startswith(("EXTENDED_", "SKIP_", "RECORD", "DOTAOSS_WORKSHOP_", "DOTAOSS_TEST_DEM_", "EXT_"))
        } | {
            "PATH": f"{bin_dir}{os.pathsep}/usr/bin{os.pathsep}/bin",
            "EXT_TRACE": str(self.trace),
            # The steps whose tools this fixture does not stub.
            "SKIP_FUZZ_ASAN": "1",
            "SKIP_COVERAGE": "1",
        }

    def run_ext(self, **extra: str) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            ["bash", "tools/extended_gate.sh"],
            cwd=self.repo,
            env=self.env | extra,
            capture_output=True,
            text=True,
        )

    def test_extended_gate_runs_kani_ext_and_qualifies_skips(self) -> None:
        proc = self.run_ext(EXTENDED_ONLY="1", SKIP_WORKSHOP="1")
        self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
        self.assertIn("kani.sh --lane ext", self.trace.read_text(encoding="utf-8").splitlines())
        self.assertIn("EXTENDED-GATE-OK (skipped: fuzz-asan, coverage, workshop)", proc.stdout)

        self.trace.write_text("", encoding="utf-8")
        proc_skip = self.run_ext(EXTENDED_ONLY="1", SKIP_KANI="1", SKIP_WORKSHOP="1")
        self.assertEqual(proc_skip.returncode, 0, proc_skip.stdout + proc_skip.stderr)
        self.assertNotIn("kani.sh --lane ext", self.trace.read_text(encoding="utf-8"))
        self.assertIn("EXTENDED-GATE-OK (skipped: fuzz-asan, kani, coverage, workshop)", proc_skip.stdout)
        self.assertNotIn("\nEXTENDED-GATE-OK\n", proc_skip.stdout)

        proc_fail = self.run_ext(EXTENDED_ONLY="1", SKIP_WORKSHOP="1", EXT_KANI_FAILS="1")
        self.assertEqual(proc_fail.returncode, 1)
        self.assertIn("EXTENDED-GATE-FAIL kani-ext", proc_fail.stderr)

    def test_extended_gate_preserves_custom_pin_qualifier_with_skip_kani(self) -> None:
        custom_pin = self.root / "custom_pin.json"
        custom_pin.write_text("{}", encoding="utf-8")
        (self.repo / "tools/bisect_workshop_determinism.py").write_text(
            "import sys\nprint('/tmp/rad')\nprint('/tmp/dire')\n",
            encoding="utf-8",
        )
        bin_dir = self.root / "bin_ws"
        bin_dir.mkdir()
        cargo_ws = bin_dir / "cargo"
        cargo_ws.write_text(
            '#!/bin/sh\necho "WORKSHOP-PIN-VERIFIED 0x0123456789abcdef"\nexit 0\n',
            encoding="utf-8",
        )
        cargo_ws.chmod(0o755)

        # The Workshop step ran against the custom pin: the skip is listed beside it, not instead.
        proc = self.run_ext(
            EXTENDED_ONLY="1",
            SKIP_KANI="1",
            DOTAOSS_WORKSHOP_PIN_FILE=str(custom_pin),
            PATH=f"{bin_dir}{os.pathsep}/usr/bin{os.pathsep}/bin",
        )
        self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
        self.assertEqual(
            proc.stdout.strip().splitlines()[-1],
            "EXTENDED-GATE-OK (skipped: fuzz-asan, kani, coverage; custom pin)",
        )

        # The pinned step itself is skipped: the custom pin took no part, and the skip qualifies.
        proc_skip = self.run_ext(
            EXTENDED_ONLY="1",
            SKIP_KANI="1",
            SKIP_WORKSHOP="1",
            DOTAOSS_WORKSHOP_PIN_FILE=str(custom_pin),
        )
        self.assertEqual(proc_skip.returncode, 0, proc_skip.stdout + proc_skip.stderr)
        self.assertEqual(
            proc_skip.stdout.strip().splitlines()[-1],
            "EXTENDED-GATE-OK (skipped: fuzz-asan, kani, coverage, workshop)",
        )


if __name__ == "__main__":
    unittest.main()
