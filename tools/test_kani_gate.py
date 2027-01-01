"""Unit tests for the Kani runner (tools/kani.sh, tools/kani.py) and for what the proofs must hold."""

from __future__ import annotations

import fcntl
import json
import os
import re
import select
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import kani
import kani_cbmc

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


def rust_code(source: str) -> str:
    """Return Rust source without its comments, strings and characters."""
    quoted = r'''//[^\n]*|/\*.*?\*/|\bb?r(#*)".*?"\1|'(?:\\.[^']*|[^'\\])'|"(?:\\.|[^"\\])*"'''
    return re.sub(quoted, " ", source, flags=re.DOTALL)


def only_in_test_builds(condition: str) -> bool:
    """Whether what `#[cfg(condition)]` gates is in no build but one of the tests or the proofs."""
    condition = "".join(condition.split())
    if condition in ("test", "kani"):
        return True
    kind, _, inner = condition.removesuffix(")").partition("(")
    if kind not in ("all", "any"):
        return False
    parts, depth = [""], 0
    for char in inner:
        depth += {"(": 1, ")": -1}.get(char, 0)
        if char == "," and depth == 0:
            parts.append("")
        else:
            parts[-1] += char
    return (any if kind == "all" else all)(only_in_test_builds(part) for part in parts if part)


GATED_ITEM = re.compile(
    r"#\[cfg\(((?:[^()]|\((?:[^()]|\([^()]*\))*\))*)\)\]\s*(?:#\[[^\]]*\]\s*)*(?:pub(?:\([^)]*\))?\s+)?"
    r"(?:(?:const|async|unsafe)\s+(?=fn\b))?(extern\s+crate|use|mod|fn|const|static|struct|enum|type|trait|macro_rules!)\s+(?:mut\s+)?(\w+)"
)


def test_only_items(sources: dict[str, str]) -> list[tuple[set[str], str]]:
    """For every item of a crate that only its tests or proofs are built with: the names it goes by and its code. `sources`
    holds the code of each file by its path without the suffix, `server/ws` for src/server/ws.rs."""
    items = []
    for path, code in sources.items():
        home = path.rpartition("/")[0] if path.rpartition("/")[2] in ("lib", "mod") else path
        for gated in GATED_ITEM.finditer(code):
            condition, kind, name = gated.groups()
            if not only_in_test_builds(condition):
                continue
            end = gated.end()
            while code[end] not in ";{" or (kind == "use" and code[end] == "{"):
                end += 1
            depth = int(code[end] == "{")
            while depth:
                end += 1
                depth += {"{": 1, "}": -1}.get(code[end], 0)
            body, names = code[gated.start(2):end + 1], {name}
            if kind == "mod" and code[end] == ";":
                inside = f"{home}/{name}".lstrip("/")
                body = " ".join(other for at, other in sources.items() if at == inside or at.startswith(f"{inside}/"))
            elif kind == "use" or kind.startswith("extern"):
                names = set(re.findall(r"(\w+)\s*(?=[,;}])", body)) - {"self"}
            items.append((names, body))
    return items


def beyond_the_stamp(proofs: str, crates: set[str], items: list[tuple[set[str], str]]) -> list[str]:
    """What the code of `proofs` names that leads to one of `crates`, whose sources no stamp of a proof covers: the crate itself,
    under whatever name, or an item that only the tests are built with and that leads there. `tests` is named by no proof."""
    beyond, named = crates | {"tests"}, lambda code: set(re.findall(r"\w+", code))
    while more := {name for names, body in items if named(body) & beyond for name in names} - beyond:
        beyond |= more
    return sorted(named(proofs) & beyond)


def test_only_crates(packages: dict[str, dict], crate: str) -> set[str]:
    """The names in Rust of every workspace crate that only the tests of `crate` build on, at first or at second hand."""
    needs = packages[crate]["dependencies"]
    tested = kani.dependency_closure(packages, {need["name"] for need in needs if need["kind"] == "dev" and need["name"] in packages})
    only = tested - kani.dependency_closure(packages, {crate})
    renamed = {need["rename"] for package in packages.values() for need in package["dependencies"] if need["name"] in only and need.get("rename")}
    return {name.replace("-", "_") for name in only | renamed}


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


class BeyondTheStampTest(unittest.TestCase):
    """What a proof must not name, for its stamp would outlive a change of it: `beyond_the_stamp` on proofs that do."""

    CRATE = {
        "lib": """
            #[cfg(test)] mod tests;
            #[cfg(test)] mod helpers;
            #[cfg(all(test, feature = "server"))] pub(crate) mod rig { pub fn dial() { client::dial() } }
            #[cfg(any(test, feature = "test-support"))] mod parts { pub fn size() -> usize { 4 } }
            #[cfg(test)] #[expect(dead_code)] pub(crate) fn dial() { dotaoss_client_sdk::dial() }
            #[cfg(test)] use dotaoss_client_sdk::{Session, play as begin};
            #[cfg(test)] pub(crate) fn len() -> usize { 1 }
            #[cfg(all(test, kani))] fn kani_dial() { self::dial() }
            pub mod server;
        """,
        "tests/mod": "pub mod support;",
        "tests/support": "pub fn play() { dotaoss_client_sdk::play() }",
        "helpers": "pub fn play() { crate::tests::support::play() }",
        "server/mod": "#[cfg(test)] mod sockets;",
        "server/sockets": "pub fn open() { dotaoss_client_sdk::open() }",
    }

    def named(self, proof: str) -> list[str]:
        items = test_only_items({path: rust_code(code) for path, code in self.CRATE.items()})
        return beyond_the_stamp(rust_code(proof), {"dotaoss_client_sdk", "client"}, items)

    def test_a_crate_is_found_however_a_proof_brings_it_in(self) -> None:
        for proof in (
            "let frame = dotaoss_client_sdk::frame();",
            "use dotaoss_client_sdk;",
            "use dotaoss_client_sdk as c;",
            "use {core::fmt, dotaoss_client_sdk as c};",
            "extern crate dotaoss_client_sdk;",
            "extern crate dotaoss_client_sdk as c;",
        ):
            with self.subTest(proof=proof):
                self.assertEqual(self.named(proof), ["dotaoss_client_sdk"])

    def test_a_renamed_crate_and_one_at_second_hand_are_found(self) -> None:
        def need(name: str, kind: str | None, rename: str | None = None) -> dict:
            return {"name": name, "kind": kind, "rename": rename, "path": f"/{name}"}

        packages = {name: {"dependencies": needs} for name, needs in {
            "dotaoss_core": [need("dotaoss_proto", None), need("dotaoss-client-sdk", "dev", "client"), need("serde", "dev")],
            "dotaoss-client-sdk": [need("dotaoss_proto", None), need("dotaoss_wire", None, "line-up")],
            "dotaoss_wire": [need("dotaoss_proto", None), need("dotaoss_testkit", "dev")],
            "dotaoss_proto": [], "dotaoss_testkit": [],
        }.items()}
        self.assertEqual(test_only_crates(packages, "dotaoss_core"), {"dotaoss_client_sdk", "client", "dotaoss_wire", "line_up"})
        self.assertEqual(self.named("client::frame();"), ["client"])

    def test_a_crate_behind_a_helper_that_only_the_tests_have_is_found(self) -> None:
        for proof, helper in (
            ("crate::tests::support::play();", "tests"),
            ("use crate::tests::{support as s};", "tests"),
            ("crate::helpers::play();", "helpers"),
            ("use crate::rig;", "rig"),
            ("use crate::server::sockets::open;", "sockets"),
            ("super::dial();", "dial"),
            ("super::begin();", "begin"),
            ("fn kani_only() { super::kani_dial() }", "kani_dial"),
        ):
            with self.subTest(proof=proof):
                self.assertIn(helper, self.named(proof))

    def test_what_leads_to_no_such_crate_may_be_named(self) -> None:
        for proof in (
            "// as dotaoss_client_sdk::play does\nlet a = 1;",
            "/* dotaoss_client_sdk */ let a = 1;",
            'let name = "dotaoss_client_sdk"; let raw = r#"use "dotaoss_client_sdk""#;',
            "let (quote, a) = ('\"', dotaoss_clients::play::<'a'>);",
            "assert_eq!(super::len(), crate::parts::size());",
        ):
            with self.subTest(proof=proof):
                self.assertEqual(self.named(proof), [])


class KaniManifestTest(unittest.TestCase):
    def test_every_harness_has_a_cover_of_its_own(self) -> None:
        # Assertions behind an assumption that nothing meets all hold. A cover shows that something was proved.
        bare = [
            f"{crate} {module}::{re.search(r'fn (\w+)', body)[1]}"
            for crate, module, source in proof_modules()
            for body in re.findall(r"^#\[kani::proof\]\n.*?^}$", source, flags=re.MULTILINE | re.DOTALL)
            if "kani::cover!(" not in re.sub(r"//.*", "", body)
        ]
        self.assertEqual(bare, [])
        whole = sum(len(re.findall(r"^#\[kani::proof\]$", source, flags=re.MULTILINE)) for _, _, source in proof_modules())
        self.assertEqual(whole, len(list_kani("--list")), "every proof stands at the margin, where this test reads it")

    def test_no_proof_reads_the_build_identity(self) -> None:
        # dotaoss_core's BUILD_ID and dotaoss_world's SIM_ID hash cross-crate sources that no proof stamp covers.
        for crate, module, source in proof_modules():
            with self.subTest(crate=crate, module=module):
                self.assertEqual(re.findall(r"(?<!_)\b(?:BUILD_ID|SIM_ID)\b", re.sub(r"//.*", "", source)), [])

    def test_no_proof_calls_what_only_the_tests_build_on(self) -> None:
        # A stamp covers the manifests of those crates and not their sources.
        listed = subprocess.run(["cargo", "metadata", "--format-version", "1", "--no-deps", "--offline"], cwd=REPO, check=True, capture_output=True, text=True)
        packages = {package["name"]: package for package in json.loads(listed.stdout)["packages"]}
        self.assertEqual({crate for crate, _, _ in proof_modules()}, set(kani.CRATE_FLAGS))
        for crate in kani.CRATE_FLAGS:
            root = REPO / "crates" / crate / "src"
            sources = {path.relative_to(root).with_suffix("").as_posix(): rust_code(path.read_text()) for path in root.rglob("*.rs")}
            crates, items = test_only_crates(packages, crate), test_only_items(sources)
            self.assertIn("dotaoss_dev_features", crates)
            for owner, module, source in proof_modules():
                if owner == crate:
                    with self.subTest(crate=crate, module=module):
                        self.assertEqual(beyond_the_stamp(rust_code(source), crates, items), [])

    def test_budgets_are_counted_for_every_harness(self) -> None:
        for each in kani.load_harnesses():
            with self.subTest(harness=each.path):
                for budget in (each.steps, each.checks, each.conditions, each.memory_mb):
                    self.assertGreater(budget, 1, "record it with tools/kani.sh --record-budgets")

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
        for crate in kani.CRATE_FLAGS:
            with self.subTest(crate=crate):
                # Every proof module of the crate at once: two of them must not have statics that start alike either.
                proofs = "\n".join(source for owner, _, source in proof_modules() if owner == crate)
                self.assertTrue(proofs)
                unshared = re.search(r"^const UNSHARED: \w+ = (\w+);$", proofs, flags=re.MULTILINE)
                if crate in ("dotaoss_sim", "dotaoss_delta_stream"):
                    self.assertNotRegex(proofs, r"(?m)^\s*(?:pub(?:\([^)]*\))?\s+)?static\s")
                else:
                    self.assertIsNotNone(unshared)
                    self.assertNotEqual(int(unshared[1], 0), 0)
                self.assertEqual(shared_statics(proofs), [])

    def test_lane_selection_and_filters(self) -> None:
        gate_rows = list_kani("--lane", "gate", "--list")
        ext_rows = list_kani("--lane", "ext", "--list")
        night_rows = list_kani("--lane", "night", "--list")
        all_rows = list_kani("--lane", "all", "--list")

        self.assertTrue(all(row[1] == "gate" for row in gate_rows))
        self.assertEqual({row[2] for row in gate_rows}, {"dotaoss_proto", "dotaoss_wire", "dotaoss_core", "dotaoss_sim", "dotaoss_delta_stream"})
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
            "C1", "C2", "C3", "C4", "C5", "C6", "C7", "C8", "C9", "C10",
        ):
            self.assertTrue(
                any(hid == prefix or (hid.startswith(prefix) and hid[len(prefix):].isalpha()) for hid in ext_ids),
                f"ext lane missing proof family {prefix}",
            )

        self.assertTrue(any(hid.startswith("C11") for hid in (row[0] for row in night_rows)))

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
        with tempfile.TemporaryDirectory() as td:
            isolated = os.environ | {
                "CARGO_TARGET_DIR": str(Path(td) / "target"),
                "KANI_LOGS": str(Path(td) / "logs"),
            }
            bad_lane = subprocess.run(
                ["bash", str(TOOLS / "kani.sh"), "--lane", "bogus"],
                cwd=REPO,
                env=isolated,
                capture_output=True,
                text=True,
            )
            self.assertEqual(bad_lane.returncode, 2)

            bad_mem = subprocess.run(
                ["bash", str(TOOLS / "kani.sh"), "--lane", "gate", "--harness", "P11"],
                cwd=REPO,
                env=isolated | {"KANI_MEM_LIMIT_KB": "0"},
                capture_output=True,
                text=True,
            )
            self.assertEqual(bad_mem.returncode, 2)

            bad_timeout = subprocess.run(
                ["bash", str(TOOLS / "kani.sh"), "--lane", "gate", "--harness", "P11"],
                cwd=REPO,
                env=isolated | {"KANI_HARNESS_TIMEOUT": "abc"},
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


FAKE_CARGO = r"""#!/usr/bin/env python3
import os, pathlib, signal, subprocess, sys
arguments = sys.argv[1:]
if arguments[0] == "metadata":
    os.environ["PATH"] = os.environ["FAKE_OUTER_PATH"]
    os.execv(os.environ["FAKE_REAL_CARGO"], ["cargo", *arguments])
if arguments == ["kani", "--version"]:
    print(f"Kani Rust Verifier {os.environ.get('FAKE_VERSION', '0.68.0')} (cargo plugin)")
    sys.exit(0)
capped = subprocess.run(["bash", "-c", "ulimit -v"], capture_output=True, text=True).stdout.strip()
with open(os.environ["FAKE_TRACE"], "a") as trace:
    trace.write(capped + "\t" + " ".join(arguments) + "\n")
flagged = sorted(name for name in os.environ if name.endswith("RUSTFLAGS"))
if flagged:
    sys.exit(f"compiled with the caller's {flagged}")
mode = os.environ.get("FAKE_MODE", "ok")
if mode == "waits":
    pathlib.Path(os.environ["FAKE_TELL"]).write_text(str(os.getpid()))
    signal.pause()
if os.environ.get("FAKE_CHANGES") and arguments[arguments.index("-p") + 1] in os.environ["FAKE_CHANGES"]:
    with open(os.environ["FAKE_CHANGES"], "a") as source:
        source.write("// by hand, meanwhile\n")
steps = int(os.environ.get("FAKE_STEPS", "100"))
results = pathlib.Path(arguments[arguments.index("--target-dir") + 1]) / "result_output_dir"
results.mkdir(parents=True, exist_ok=True)
passed = " ** 0 of 12 failed\n ** 3 of 3 cover properties satisfied\n\nVERIFICATION:- SUCCESSFUL\nVerification Time: 0.42s\n"
output = {
    "no-sentinel": "nothing verified\n",
    "cover-fail": passed.replace("3 of 3", "1 of 3"),
    "cover-missing": passed.replace(" ** 3 of 3 cover properties satisfied\n", ""),
    "timeout": "VERIFICATION:- FAILED\nCBMC timed out. You may want to rerun your proof with a larger timeout\n",
    "spins": "VERIFICATION:- FAILED\nCBMC failed\n",
    "fail": " ** 1 of 12 failed\n\nVERIFICATION:- FAILED\n",
}.get(mode, passed)
for number, harness in enumerate(arguments[at + 1] for at, each in enumerate(arguments) if each == "--harness"):
    build = number if mode == "compiles-twice" else 0
    program = "".join(f"{len(part)}{part}" for part in harness.split("::"))
    if mode != "no-statistics":
        cbmc = pathlib.Path(os.environ["KANI_HOME"]) / "kani-0.68.0/bin/cbmc"
        subprocess.run([str(cbmc), "--flag", f"/scratch/lib-{build}_RNvNtCs1_5crate{program}.out"], check=mode != "spins", stdout=subprocess.DEVNULL, env=os.environ | {"FAKE_STEPS": str(steps)})
    if mode != "no-output":
        (results / harness).write_text(" ** 1 of 12 failed\n\nVERIFICATION:- FAILED\n" if harness == os.environ.get("FAKE_FAILS") else output)
sys.exit(1 if os.environ.get("FAKE_FAILS") or mode in ("fail", "timeout", "rc", "spins") else 0)
"""
FAKE_CBMC = """#!/bin/sh
echo "CBMC version 6.11.0"
[ "$1" = --version ] && exit 0
echo "size of program expression: ${FAKE_STEPS:-100} steps"
echo "Generated 40 VCC(s), 9 remaining after simplification"
while [ "${FAKE_MODE:-}" = spins ]; do :; done
"""
CRATES = {
    "dotaoss_dev_features": [],
    "dotaoss_proto": [],
    "dotaoss_wire": ["dotaoss_proto"],
    "dotaoss_core": ["dotaoss_proto"],
    "dotaoss_client_sdk": ["dotaoss_wire"],
    "dotaoss_sim": ["dotaoss_core"],
    "dotaoss_server": ["dotaoss_sim", "dotaoss_wire"],
    "dotaoss_delta_stream": [],
}
TESTS_BUILD_ON = {"dotaoss_sim": ["dotaoss_dev_features", "dotaoss_client_sdk"], "dotaoss_dev_features": []}
FIXTURE_HARNESSES = (
    ("P1", "gate", "dotaoss_proto", "proofs::one"),
    ("P2", "ext", "dotaoss_proto", "proofs::two"),
    ("P3", "night", "dotaoss_proto", "proofs::three"),
    ("W1", "gate", "dotaoss_wire", "server::proofs::one"),
    ("W2", "ext", "dotaoss_wire", "proofs::two"),
    ("C1", "gate", "dotaoss_core", "proofs::one"),
    ("C2", "gate", "dotaoss_core", "proofs::two"),
    ("C6", "gate", "dotaoss_sim", "game::proofs::one"),
    ("C7", "ext", "dotaoss_sim", "game::proofs::two"),
)


class RunnerFixture(unittest.TestCase):
    """The runner in a small repository with crates that build on each other as the real ones do, and a Kani that proves
    nothing but writes what the real one writes."""

    def setUp(self) -> None:
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name)
        self.repo = self.root / "repo"
        self.stamps = self.root / "stamps"
        self.trace = self.root / "trace"
        self.trace.touch()
        for name, text in {
            "Cargo.toml": '[workspace]\nresolver = "3"\nmembers = ["crates/*"]\n',
            "Cargo.lock": "version = 4\n",
            "tools/kani_budgets.tsv": "\t".join(kani.BUDGET_COLUMNS) + "\n"
            + "".join("\t".join((*each, "100", "12", "40", "500")) + "\n" for each in FIXTURE_HARNESSES),
        }.items():
            self.write(name, text)
        for tool in ("kani.sh", "kani.py", "kani_cbmc.py", "test_groups.py"):
            shutil.copy(TOOLS / tool, self.repo / "tools" / tool)
        for crate, builds_on in CRATES.items():
            needs = "".join(f'{name} = {{ path = "../{name}" }}\n' for name in builds_on)
            tests_need = "[dev-dependencies]\n" + "".join(f'{name} = {{ path = "../{name}" }}\n' for name in TESTS_BUILD_ON.get(crate, ["dotaoss_dev_features"]))
            self.write(f"crates/{crate}/Cargo.toml", f'[package]\nname = "{crate}"\nversion = "0.1.0"\nedition = "2024"\n[dependencies]\n{needs}{tests_need}')
            self.write(f"crates/{crate}/src/lib.rs", f"// {crate}\n")
        self.git("init", "-q", "-b", "main")
        self.commit()
        binaries = self.root / "bin"
        for name, text in {"bin/cargo": FAKE_CARGO, "bin/cargo-kani": "#!/bin/sh\n", "kani/kani-0.68.0/bin/cbmc": FAKE_CBMC}.items():
            (self.root / name).parent.mkdir(parents=True, exist_ok=True)
            (self.root / name).write_text(text)
            (self.root / name).chmod(0o755)
        (self.root / "runtime").mkdir()
        self.env = {name: value for name, value in os.environ.items() if not name.startswith(("KANI_", "FAKE_", "DOTAOSS_", "HEAVY_"))} | {
            "PATH": f"{binaries}{os.pathsep}/usr/bin{os.pathsep}/bin",
            "FAKE_OUTER_PATH": os.environ["PATH"],
            "FAKE_REAL_CARGO": shutil.which("cargo") or "",
            "FAKE_TRACE": str(self.trace),
            "KANI_HOME": str(self.root / "kani"),
            "KANI_LOGS": str(self.root / "logs"),
            "CARGO_TARGET_DIR": str(self.root / "target"),
            "DOTAOSS_KANI_STAMP_DIR": str(self.stamps),
            "XDG_RUNTIME_DIR": str(self.root / "runtime"),
        }

    def write(self, name: str, text: str) -> None:
        path = self.repo / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)

    def git(self, *arguments: str) -> None:
        subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@example.com", *arguments], cwd=self.repo, check=True, capture_output=True)

    def commit(self) -> None:
        self.git("add", "-A")
        self.git("commit", "-q", "-m", "fixture")

    def command(self, *arguments: str) -> list[str]:
        return ["bash", str(self.repo / "tools/kani.sh"), *arguments]

    def run_kani(self, *arguments: str, **environment: str | None) -> subprocess.CompletedProcess[str]:
        merged = dict(self.env)
        for key, value in environment.items():
            if value is None:
                merged.pop(key, None)
            else:
                merged[key] = value
        return subprocess.run(self.command(*arguments), cwd=self.repo, env=merged, capture_output=True, text=True)

    def proved(self) -> list[tuple[str, list[str]]]:
        """The crate and harnesses of every `cargo kani` so far, forgotten once told."""
        calls = []
        for line in self.trace.read_text().splitlines():
            words = line.split("\t", 1)[1].split()
            calls.append((words[words.index("-p") + 1], [words[at + 1] for at, word in enumerate(words) if word == "--harness"]))
        self.trace.write_text("")
        return calls


class KaniRunnerBehaviorTest(RunnerFixture):
    def test_a_crate_is_compiled_once_with_all_its_harnesses_under_the_memory_cap(self) -> None:
        proc = self.run_kani("--lane", "ext", KANI_MEM_LIMIT_KB="4194304", KANI_JOBS="2", KANI_HARNESS_TIMEOUT="77")
        self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
        self.assertIn("KANI-OK lane=ext passed=8 stamped=0 total=8", proc.stdout)
        lines = self.trace.read_text().splitlines()
        self.assertEqual({line.split("\t")[0] for line in lines}, {"4194304"})
        for line in lines:
            for wanted in ("--exact", "-j 2", "--output-format terse", "--output-into-files", "--no-assertion-reach-checks",
                           "-Z unstable-options", "-Z stubbing", "--harness-timeout 154s"):
                self.assertIn(wanted, line)
        self.assertEqual([line.split("\t")[1].count("--features server") for line in lines], [0, 1, 0, 0])
        self.assertEqual(self.proved(), [
            ("dotaoss_proto", ["proofs::one", "proofs::two"]),
            ("dotaoss_wire", ["server::proofs::one", "proofs::two"]),
            ("dotaoss_core", ["proofs::one", "proofs::two"]),
            ("dotaoss_sim", ["game::proofs::one", "game::proofs::two"]),
        ])

    def test_a_crate_that_is_compiled_twice_fails(self) -> None:
        proc = self.run_kani("--crate", "dotaoss_core", FAKE_MODE="compiles-twice")
        self.assertEqual(proc.returncode, 1, proc.stdout)
        self.assertIn("status=COMPILED-TWICE", proc.stderr)

    def test_a_crate_that_is_compiled_twice_leaves_no_stamp_for_any_lane_whatever_else_fails(self) -> None:
        proc = self.run_kani("--lane", "ext", "--crate", "dotaoss_proto", FAKE_MODE="compiles-twice", FAKE_FAILS="proofs::two")
        self.assertEqual(proc.returncode, 1, proc.stdout)
        self.assertIn("id=P1 harness=proofs::one status=COMPILED-TWICE", proc.stderr)
        self.assertIn("id=P2 harness=proofs::two status=COMPILED-TWICE", proc.stderr)
        self.assertFalse(self.stamps.exists())

    def test_a_memory_cap_that_cannot_be_set_is_told_as_such(self) -> None:
        under_a_lower_one = ["bash", "-c", 'ulimit -v 8388608 && exec "$@"', "lower", *self.command("--crate", "dotaoss_core")]
        proc = subprocess.run(under_a_lower_one, cwd=self.repo, env=self.env, capture_output=True, text=True)
        self.assertEqual(proc.returncode, 1, proc.stdout)
        self.assertIn("id=C1 harness=proofs::one status=ULIMIT-FAIL", proc.stderr)
        self.assertEqual(self.proved(), [])

    def test_a_harness_that_failed_keeps_its_own_verdict_when_kani_fails_for_it(self) -> None:
        proc = self.run_kani("--lane", "ext", "--crate", "dotaoss_proto", FAKE_FAILS="proofs::two")
        self.assertEqual(proc.returncode, 1, proc.stdout)
        self.assertIn("[OK] P1", proc.stdout)
        self.assertIn("id=P2 harness=proofs::two status=FAILED", proc.stderr)

    def test_the_memory_cap_is_ten_gibibytes_unless_told_otherwise(self) -> None:
        self.assertEqual(self.run_kani("--crate", "dotaoss_core").returncode, 0)
        self.assertTrue(self.trace.read_text().startswith("10485760\t"))

    def test_missing_cargo_kani_fails_closed(self) -> None:
        (self.root / "bin/cargo-kani").unlink()
        proc = self.run_kani("--lane", "gate")
        self.assertEqual(proc.returncode, 1)
        self.assertIn("reason=cargo-kani-missing", proc.stderr)

    def test_any_version_but_the_pinned_one_fails_closed_before_a_harness_runs(self) -> None:
        for version, installed in (("0.67.0", "0.67.0"), ("0.68.0-dev", "0.68.0-dev"), ("0.68.01", "0.68.01"), ("", "unknown")):
            with self.subTest(version=version):
                proc = self.run_kani("--lane", "gate", FAKE_VERSION=version)
                self.assertEqual(proc.returncode, 1, proc.stdout + proc.stderr)
                self.assertIn(f"reason=kani-version-mismatch installed={installed} pinned=0.68.0", proc.stderr)
                self.assertNotIn("KANI-OK", proc.stdout)
        self.assertEqual(self.proved(), [])

    def test_zero_matched_harnesses_fails_closed(self) -> None:
        proc = self.run_kani("--lane", "gate", "--harness", "does_not_exist")
        self.assertEqual(proc.returncode, 1)
        self.assertIn("reason=no-harnesses-matched", proc.stderr)

    def test_a_crate_without_proofs_is_refused(self) -> None:
        proc = self.run_kani("--crate", "dotaoss_server")
        self.assertEqual(proc.returncode, 2)
        self.assertIn("no proofs in dotaoss_server", proc.stderr)

    def test_whatever_falls_short_of_a_proof_fails_and_leaves_no_stamp(self) -> None:
        for mode, status in (
            ("no-output", "NO-SENTINEL"), ("no-sentinel", "NO-SENTINEL"), ("cover-fail", "COVER-FAIL"), ("cover-missing", "COVER-MISSING"),
            ("fail", "FAILED"), ("timeout", "TIMEOUT"), ("rc", "RC"), ("no-statistics", "NO-STATISTICS"),
        ):
            with self.subTest(mode=mode):
                proc = self.run_kani("--crate", "dotaoss_core", FAKE_MODE=mode)
                self.assertEqual(proc.returncode, 1, proc.stdout + proc.stderr)
                self.assertIn(f"id=C1 harness=proofs::one status={status}", proc.stderr)
                self.assertNotIn("KANI-OK", proc.stdout)
                self.assertFalse(self.stamps.exists())

    def test_a_proof_may_grow_by_a_fifth_and_no_more(self) -> None:
        proc = self.run_kani("--crate", "dotaoss_core", FAKE_STEPS="120")
        self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
        proc = self.run_kani("--crate", "dotaoss_core", "--again", FAKE_STEPS="121")
        self.assertEqual(proc.returncode, 1)
        self.assertIn("status=OVER-BUDGET (steps 121 of 100;", proc.stderr)

    def test_recorded_budgets_are_what_was_counted_and_leave_no_stamp(self) -> None:
        proc = self.run_kani("--crate", "dotaoss_core", "--record-budgets", FAKE_STEPS="900")
        self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
        rows = (self.repo / "tools/kani_budgets.tsv").read_text().splitlines()
        self.assertIn("C1\tgate\tdotaoss_core\tproofs::one\t900\t12\t40\t", "\n".join(rows))
        self.assertIn("P1\tgate\tdotaoss_proto\tproofs::one\t100\t12\t40\t500", rows)
        self.assertFalse(self.stamps.exists())

    def test_budgets_are_recorded_anew_although_the_proofs_have_a_stamp(self) -> None:
        self.assertEqual(self.run_kani("--crate", "dotaoss_core").returncode, 0)
        self.assertEqual(self.proved(), [("dotaoss_core", ["proofs::one", "proofs::two"])])
        proc = self.run_kani("--crate", "dotaoss_core", "--record-budgets", FAKE_STEPS="110")
        self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
        self.assertEqual(self.proved(), [("dotaoss_core", ["proofs::one", "proofs::two"])])
        self.assertIn("C1\tgate\tdotaoss_core\tproofs::one\t110\t12\t40\t", (self.repo / "tools/kani_budgets.tsv").read_text())

    def test_the_night_lane_has_a_longer_hang_guard(self) -> None:
        self.assertIn("timeout_s=1800", self.run_kani("--lane", "night").stdout)

    def test_a_run_waits_for_the_one_that_holds_the_machine_and_uses_what_it_proved(self) -> None:
        lock = self.root / "runtime/dotaoss-kani.lock"
        with open(lock, "w+") as held:
            fcntl.flock(held, fcntl.LOCK_EX)
            held.write("PID 77 in elsewhere\n")
            held.flush()
            waiting = subprocess.Popen(self.command("--crate", "dotaoss_core"), cwd=self.repo, env=self.env, stdout=subprocess.PIPE, text=True)
            self.addCleanup(waiting.stdout.close)
            self.assertIn("waiting for the Kani run of this machine to end (PID 77 in elsewhere", waiting.stdout.readline())
            self.assertEqual(self.proved(), [])
            other = self.run_kani("--crate", "dotaoss_core", XDG_RUNTIME_DIR=str(self.root))
            self.assertEqual(other.returncode, 0, other.stdout + other.stderr)
            self.assertEqual(len(self.proved()), 1)
        out, _ = waiting.communicate(timeout=600)
        self.assertEqual(waiting.returncode, 0, out)
        self.assertIn("dotaoss_core (gate) unchanged", out)
        self.assertEqual(self.proved(), [])

    def test_a_runner_that_is_killed_takes_kani_with_it_and_only_then_frees_the_machine(self) -> None:
        told = self.root / "told"
        os.mkfifo(told)
        running = subprocess.Popen(self.command("--crate", "dotaoss_core"), cwd=self.repo, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                                   env=self.env | {"FAKE_MODE": "waits", "FAKE_TELL": str(told)})
        kani_process = os.pidfd_open(int(told.read_text()))
        self.addCleanup(os.close, kani_process)
        with open(self.root / "runtime/dotaoss-kani.lock") as lock:
            with self.assertRaises(BlockingIOError):
                fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
            running.kill()
            running.wait()
            self.assertEqual(select.select([kani_process], [], [], 600)[0], [kani_process], "Kani outlived its runner")
            fcntl.flock(lock, fcntl.LOCK_EX)

    def test_a_proof_starts_when_its_memory_fits_and_the_largest_first(self) -> None:
        def each(pid: int, memory_mb: int, running: bool = False, taken_mb: int = 0) -> dict:
            return {"pid": pid, "memory_mb": memory_mb, "running": running, "taken_mb": taken_mb}

        may_start = kani_cbmc.may_start
        self.assertTrue(may_start(each(1, 9000), [], 100), "one always runs, under its cap")
        self.assertTrue(may_start(each(1, 300), [each(2, 600, running=True)], 1000))
        self.assertFalse(may_start(each(1, 301), [each(2, 600, running=True)], 1000), "a tenth stays free")
        self.assertTrue(may_start(each(1, 900), [each(2, 600, running=True, taken_mb=600)], 1000), "what runs holds its memory already")
        self.assertFalse(may_start(each(1, 100), [each(2, 300)], 1000), "a larger one that fits goes first")
        self.assertTrue(may_start(each(1, 100), [each(2, 600, running=True), each(3, 500)], 1000), "one that does not fit is passed")
        self.assertNotEqual(may_start(each(1, 100), [each(2, 100)], 1000), may_start(each(2, 100), [each(1, 100)], 1000))
        self.assertGreater(kani_cbmc.available_memory_mb(), 0)

    def test_a_proof_that_takes_too_much_cpu_time_is_a_timeout(self) -> None:
        proc = self.run_kani("--crate", "dotaoss_core", FAKE_MODE="spins", KANI_HARNESS_TIMEOUT="1")
        self.assertEqual(proc.returncode, 1, proc.stdout + proc.stderr)
        self.assertIn("id=C1 harness=proofs::one status=TIMEOUT", proc.stderr)

    def test_scratch_and_default_logs_stay_under_target_tmp_and_never_touch_system_tmp(self) -> None:
        sys_tmp = self.root / "sys-tmp"
        sys_tmp.mkdir()
        system_temp_root = Path(tempfile.gettempdir())
        before_system = {entry.name for entry in system_temp_root.glob("dotaoss-kani*")}
        target_tmp = (self.root / "target/kani-proofs/tmp").resolve()

        ok = self.run_kani("--crate", "dotaoss_core", KANI_LOGS=None, TMPDIR=str(sys_tmp))
        self.assertEqual(ok.returncode, 0, ok.stdout + ok.stderr)
        self.assertEqual(list(sys_tmp.iterdir()), [])
        self.assertEqual(list(target_tmp.glob("dotaoss-kani*")), [])

        failed = self.run_kani("--crate", "dotaoss_core", "--again", FAKE_MODE="fail", KANI_LOGS=None, TMPDIR=str(sys_tmp))
        self.assertEqual(failed.returncode, 1, failed.stdout + failed.stderr)
        self.assertEqual(list(sys_tmp.iterdir()), [])
        match = re.search(r"logs=(\S+)", failed.stderr)
        self.assertIsNotNone(match, failed.stderr)
        assert match is not None
        log_dir = Path(match.group(1)).resolve()
        self.assertEqual(log_dir.parent, target_tmp)
        self.assertTrue(log_dir.name.startswith("dotaoss-kani-logs-"))
        self.assertTrue(log_dir.is_dir())

        default_target = self.run_kani("--crate", "dotaoss_core", "--again", FAKE_MODE="fail", CARGO_TARGET_DIR=None, KANI_LOGS=None, TMPDIR=str(sys_tmp))
        self.assertEqual(default_target.returncode, 1, default_target.stdout + default_target.stderr)
        self.assertEqual(list(sys_tmp.iterdir()), [])
        default_match = re.search(r"logs=(\S+)", default_target.stderr)
        self.assertIsNotNone(default_match, default_target.stderr)
        assert default_match is not None
        self.assertEqual(Path(default_match.group(1)).resolve().parent, (self.repo / "target/kani-proofs/tmp").resolve())

        after_system = {entry.name for entry in system_temp_root.glob("dotaoss-kani*")}
        self.assertEqual(after_system - before_system, set())

    def test_stale_scratch_and_failed_logs_under_target_tmp_are_bounded(self) -> None:
        target_tmp = (self.root / "target/kani-proofs/tmp").resolve()
        target_tmp.mkdir(parents=True)
        orphan_scratch = target_tmp / "dotaoss-kani-orphaned"
        orphan_scratch.mkdir()
        (orphan_scratch / "stale").write_text("x")
        ancient_log = target_tmp / "dotaoss-kani-logs-ancient"
        ancient_log.mkdir()
        os.utime(ancient_log, (1, 1))

        latest_log: Path | None = None
        for _ in range(kani.FAILED_LOGS_KEPT + 2):
            proc = self.run_kani("--crate", "dotaoss_core", "--again", FAKE_MODE="fail", KANI_LOGS=None)
            self.assertEqual(proc.returncode, 1, proc.stdout + proc.stderr)
            match = re.search(r"logs=(\S+)", proc.stderr)
            self.assertIsNotNone(match, proc.stderr)
            assert match is not None
            latest_log = Path(match.group(1)).resolve()
            self.assertTrue(latest_log.is_dir())

        self.assertFalse(orphan_scratch.exists())
        self.assertFalse(ancient_log.exists())
        remaining_logs = sorted(target_tmp.glob("dotaoss-kani-logs-*"))
        self.assertEqual(len(remaining_logs), kani.FAILED_LOGS_KEPT)
        self.assertIn(latest_log, [path.resolve() for path in remaining_logs])
        remaining_scratch = [path for path in target_tmp.glob("dotaoss-kani-*") if not path.name.startswith("dotaoss-kani-logs-")]
        self.assertEqual(remaining_scratch, [])


class KaniStampTest(RunnerFixture):
    def test_a_proof_that_passed_with_the_same_content_is_neither_compiled_nor_run_again(self) -> None:
        self.assertEqual(self.run_kani("--lane", "ext").returncode, 0)
        self.assertEqual(len(self.proved()), 4)
        proc = self.run_kani("--lane", "ext")
        self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
        self.assertEqual(self.proved(), [])
        self.assertRegex(proc.stdout, r"kani: dotaoss_proto \(gate\) unchanged — stamp [0-9a-f]{12}\n")
        self.assertIn("KANI-OK lane=ext passed=0 stamped=8 total=8", proc.stdout)

    def test_the_extended_lane_proves_only_what_the_gate_lane_did_not(self) -> None:
        self.assertEqual(self.run_kani("--lane", "gate").returncode, 0)
        self.proved()
        self.assertEqual(self.run_kani("--lane", "ext").returncode, 0)
        self.assertEqual(self.proved(), [("dotaoss_proto", ["proofs::two"]), ("dotaoss_wire", ["proofs::two"]), ("dotaoss_sim", ["game::proofs::two"])])

    def test_again_proves_everything_anew(self) -> None:
        self.assertEqual(self.run_kani("--lane", "gate").returncode, 0)
        self.proved()
        for bypass in ("--again", "--no-cache"):
            with self.subTest(bypass=bypass):
                self.assertEqual(self.run_kani("--lane", "gate", bypass).returncode, 0)
                self.assertEqual([crate for crate, _ in self.proved()], ["dotaoss_proto", "dotaoss_wire", "dotaoss_core", "dotaoss_sim"])

    def test_a_named_harness_neither_trusts_a_stamp_nor_leaves_one(self) -> None:
        self.assertEqual(self.run_kani("--harness", "C1").returncode, 0)
        self.assertFalse(self.stamps.exists())
        self.assertEqual(self.run_kani("--lane", "gate").returncode, 0)
        self.proved()
        self.assertEqual(self.run_kani("--harness", "C1").returncode, 0)
        self.assertEqual(self.proved(), [("dotaoss_core", ["proofs::one"])])

    def test_a_proof_within_other_limits_is_no_proof_within_the_usual_ones(self) -> None:
        core = ["proofs::one", "proofs::two"]
        for limit, value in (("KANI_MEM_LIMIT_KB", "33554432"), ("KANI_HARNESS_TIMEOUT", "7200")):
            with self.subTest(limit=limit):
                shutil.rmtree(self.stamps, ignore_errors=True)
                self.assertEqual(self.run_kani("--crate", "dotaoss_core", **{limit: value}).returncode, 0)
                self.assertEqual(self.proved(), [("dotaoss_core", core)])
                self.assertIn("stamped=0", self.run_kani("--crate", "dotaoss_core").stdout)
                self.assertEqual(self.proved(), [("dotaoss_core", core)])
                self.run_kani("--crate", "dotaoss_core")
                self.run_kani("--crate", "dotaoss_core", **{limit: value})
                self.assertEqual(self.proved(), [], "each is remembered with its own limits")

    def test_proofs_are_compiled_without_the_flags_of_the_caller(self) -> None:
        for name in ("RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "CARGO_BUILD_RUSTFLAGS", "CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUSTFLAGS", "HEAVY_EXTRA_RUSTFLAGS"):
            with self.subTest(name=name):
                proc = self.run_kani("--crate", "dotaoss_core", "--again", **{name: "-Cdebug-assertions=off"})
                self.assertEqual(proc.returncode, 0, proc.stderr)

    def test_a_stamp_that_is_damaged_or_names_other_harnesses_is_none(self) -> None:
        self.assertEqual(self.run_kani("--crate", "dotaoss_core").returncode, 0)
        self.proved()
        stamp, = self.stamps.iterdir()
        whole = json.loads(stamp.read_text())
        for damaged in ("{", "[]", json.dumps(whole | {"passed": ["proofs::one"]}), json.dumps(whole | {"content": "0"})):
            with self.subTest(damaged=damaged[:40]):
                stamp.write_text(damaged)
                self.assertEqual(self.run_kani("--crate", "dotaoss_core").returncode, 0)
                self.assertEqual(len(self.proved()), 1)

    def test_a_stamp_that_another_run_pruned_first_is_no_failure(self) -> None:
        self.stamps.mkdir()
        for number in range(kani.STAMPS_KEPT + 2):
            (self.stamps / f"{number}.json").touch()
            os.utime(self.stamps / f"{number}.json", (number, number))
        listed = Path.glob
        with mock.patch.object(Path, "glob", lambda directory, pattern: iter([directory / "pruned-meanwhile.json", *listed(directory, pattern)])):
            kani.Stamps(self.stamps).put("dotaoss_core", "gate", "content", [])
        kept = {f"{number}.json" for number in range(3, kani.STAMPS_KEPT + 2)}
        self.assertEqual({path.name for path in self.stamps.iterdir()}, kept | {"dotaoss_core-gate-content.json"})

    def test_what_changes_while_it_is_proved_leaves_no_stamp(self) -> None:
        proc = self.run_kani("--lane", "gate", FAKE_CHANGES="crates/dotaoss_wire/src/lib.rs")
        self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
        self.assertIn("dotaoss_wire (gate) changed while it was proved: no stamp", proc.stdout)
        self.proved()
        self.assertEqual(self.run_kani("--lane", "gate").returncode, 0)
        self.assertEqual([crate for crate, _ in self.proved()], ["dotaoss_wire"])

    def test_only_the_crates_a_change_reaches_are_proved_again(self) -> None:
        self.assertEqual(self.run_kani("--lane", "gate").returncode, 0)
        self.proved()
        for changed, again in (
            ("crates/dotaoss_core/src/lib.rs", ["dotaoss_core", "dotaoss_sim"]),
            ("crates/dotaoss_wire/src/new.rs", ["dotaoss_wire"]),
            ("crates/dotaoss_proto/src/lib.rs", ["dotaoss_proto", "dotaoss_wire", "dotaoss_core", "dotaoss_sim"]),
            ("crates/dotaoss_sim/src/lib.rs", ["dotaoss_sim"]),
            ("crates/dotaoss_client_sdk/src/lib.rs", []),
            ("crates/dotaoss_server/src/lib.rs", []),
            ("crates/dotaoss_core/README.md", []),
            ("Cargo.toml", ["dotaoss_proto", "dotaoss_wire", "dotaoss_core", "dotaoss_sim"]),
        ):
            with self.subTest(changed=changed):
                before = (self.repo / changed).read_text() if (self.repo / changed).exists() else ""
                self.write(changed, before + "# changed\n" if changed == "Cargo.toml" else before + "// changed\n")
                affected = self.run_kani("--lane", "gate", "--affected", "--base", "main")
                self.assertEqual(affected.returncode, 0, affected.stdout + affected.stderr)
                self.assertEqual([crate for crate, _ in self.proved()], again)
                self.assertEqual(self.run_kani("--lane", "gate").returncode, 0)
                self.assertEqual(self.proved(), [], "what is not affected still has its stamp")
                self.commit()

    def test_a_change_to_the_simulation_proves_it_alone_even_without_a_stamp(self) -> None:
        self.write("crates/dotaoss_sim/src/lib.rs", "// changed\n")
        for lane, harness in (("gate", "game::proofs::one"), ("ext", "game::proofs::two")):
            with self.subTest(lane=lane):
                proc = self.run_kani("--lane", lane, "--affected", "--base", "main")
                self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
                self.assertIn("dotaoss_core not affected", proc.stdout)
                self.assertEqual(self.proved(), [("dotaoss_sim", [harness])])

    def test_a_change_above_the_simulation_proves_nothing_even_without_a_stamp(self) -> None:
        for crate in ("dotaoss_server", "dotaoss_client_sdk"):
            self.write(f"crates/{crate}/src/lib.rs", "// changed\n")
        for lane in ("gate", "ext"):
            proc = self.run_kani("--lane", lane, "--affected", "--base", "main")
            self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
            self.assertIn("no proved crate affected", proc.stdout)
        self.assertEqual(self.proved(), [])

    def test_a_budget_proves_the_crate_it_is_for_again_and_no_other(self) -> None:
        self.assertEqual(self.run_kani("--lane", "gate").returncode, 0)
        self.proved()
        budgets = (self.repo / "tools/kani_budgets.tsv").read_text()
        row = "C6\tgate\tdotaoss_sim\tgame::proofs::one\t100"
        self.assertIn(row, budgets)
        self.write("tools/kani_budgets.tsv", "# a word on the numbers\n" + budgets.replace(row, row + "0"))
        affected = self.run_kani("--lane", "gate", "--affected", "--base", "main")
        self.assertEqual(affected.returncode, 0, affected.stdout + affected.stderr)
        self.assertIn("dotaoss_core not affected", affected.stdout)
        self.assertEqual(self.proved(), [("dotaoss_sim", ["game::proofs::one"])])
        self.assertEqual(self.run_kani("--lane", "gate").returncode, 0)
        self.assertEqual(self.proved(), [], "the other crates still have their stamps")


class ProofInputsTest(unittest.TestCase):
    """What the stamps of the real crates cover, by the real dependency graph."""

    @classmethod
    def setUpClass(cls) -> None:
        cls.inputs = kani.crate_inputs(REPO)

    def setUp(self) -> None:
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name)
        sources = [f"{path.parent.relative_to(REPO).as_posix()}/src/lib.rs" for path in sorted((REPO / "crates").glob("*/Cargo.toml"))]
        manifests = [name.replace("src/lib.rs", "Cargo.toml") for name in sources]
        self.files = sorted([*sources, *manifests, *kani.SHARED_INPUTS])
        for name in self.files:
            (self.root / name).parent.mkdir(parents=True, exist_ok=True)
            (self.root / name).write_text(name)
        shutil.copy(REPO / kani.BUDGETS, self.root / kani.BUDGETS)

    def hashes(self, version: str = "0.68.0") -> dict[tuple[str, str], str]:
        return {
            (crate, lane): kani.content_hash(self.root, crate, lane, self.inputs[crate], self.files, version)
            for crate in kani.CRATE_FLAGS for lane in ("gate", "ext", "night")
        }

    def changed_by(self, name: str) -> set[str]:
        before = self.hashes()
        (self.root / name).write_text("changed")
        after = self.hashes()
        moved = {crate for crate, lane in before if before[crate, lane] != after[crate, lane]}
        self.assertEqual(sum(before[key] != after[key] for key in before), 3 * len(moved), "every lane of a crate or none")
        return moved

    def test_a_change_reaches_the_crate_and_what_builds_on_it(self) -> None:
        self.assertEqual(self.changed_by("crates/dotaoss_sim/src/lib.rs"), {"dotaoss_sim"})
        self.assertEqual(self.changed_by("crates/dotaoss_core/src/lib.rs"), {"dotaoss_core", "dotaoss_sim"})
        self.assertEqual(self.changed_by("crates/dotaoss_wire/src/lib.rs"), {"dotaoss_wire"})
        self.assertEqual(self.changed_by("crates/dotaoss_proto/src/lib.rs"), {"dotaoss_proto", "dotaoss_wire", "dotaoss_core", "dotaoss_sim"})
        self.assertEqual(self.changed_by("crates/dotaoss_derive/src/lib.rs"), {"dotaoss_sim"})

    def test_what_only_the_tests_build_on_reaches_the_proofs_by_its_features_alone(self) -> None:
        self.assertEqual(self.changed_by("crates/dotaoss_dev_features/Cargo.toml"), set(kani.CRATE_FLAGS))
        self.assertEqual(self.changed_by("crates/dotaoss_client_sdk/src/lib.rs"), set())

    def test_no_change_to_a_crate_above_the_proofs_reaches_them(self) -> None:
        for crate in ("dotaoss_world", "dotaoss_server", "dotaoss_scenarios", "dotaoss_bot", "dotaoss_client_sdk", "dotaoss_lua"):
            with self.subTest(crate=crate):
                self.assertEqual(self.changed_by(f"crates/{crate}/src/lib.rs"), set())

    def test_what_every_proof_shares_reaches_all_of_them(self) -> None:
        for name in kani.SHARED_INPUTS:
            with self.subTest(name=name):
                self.assertEqual(self.changed_by(name), set(kani.CRATE_FLAGS))

    def test_the_hash_tells_versions_lanes_and_crates_apart_and_repeats_itself(self) -> None:
        self.assertEqual(self.hashes(), self.hashes())
        self.assertEqual(len(set(self.hashes().values())), 3 * len(kani.CRATE_FLAGS))
        self.assertFalse(set(self.hashes().values()) & set(self.hashes("0.69.0").values()))


if __name__ == "__main__":
    unittest.main()
