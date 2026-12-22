"""The steps of tools/gate: what each checks, when a change needs it, and what runs beside it.

A step belongs to a lane. The steps of a lane run in the order given here, because they share a cargo profile and so its
lock, or build on each other; lanes run side by side. The steps of the `static` lane build nothing and all run at once.
"""

import os
from collections.abc import Callable
from dataclasses import dataclass, field
from pathlib import Path

TIERS = ("standard", "extended", "full")
STATIC = "static"
# The lanes that build, the longest first: tools/gate_flow.py starts them in this order.
LANES = ("test", "lint", "release", "proofs", "fuzz", "wasm", "panic")
PROVED = ("dotaoss_proto", "dotaoss_wire", "dotaoss_core")
SERVER_CLIENTS = ("dotaoss_radovid", "dotaoss_lua")  # linted with their own features below
FUZZ_MANIFESTS = ("fuzz/Cargo.toml", "crates/dotaoss_lua/fuzz/Cargo.toml")
WORKSHOP_PREFIX_TICKS = 9_000


@dataclass(frozen=True)
class Plan:
    """What a change affects (tools/test_groups.py plan)."""

    selection: tuple[str, ...]  # how it was asked for: --all, or --base REVISION
    groups: tuple[str, ...]
    crates: tuple[str, ...]  # the changed ones and every crate that builds on them
    fuzz: bool
    scope: str  # `full`, or a name for the merge-base and what it selected
    changed: tuple[str, ...]  # the files; empty with --all


@dataclass(frozen=True)
class Step:
    name: str
    lane: str
    command: Callable[[tuple[str, ...]], list[str]]  # given the units it still has to check
    needed: bool = True
    reason: str = ""  # why it is not needed
    units: tuple[str, ...] = ()  # what it checks, each remembered on its own; the step itself when empty
    also_checked_by: tuple[str, ...] = ()  # units, any of which passed stands for this step
    environment: dict[str, str] = field(default_factory=dict)
    remembered: bool = True
    idle: str = ""  # what it says beside exit status 2 when there was nothing for it to check, which is no failure
    summary: str = ""  # a pattern whose first group is the part of its output to show beside its result

    def parts(self) -> dict[str, str]:
        """Each unit with the name it is remembered by."""
        return {unit: f"{self.name}:{unit}" for unit in self.units} or {self.name: self.name}


def fixed(*words: str) -> Callable[[tuple[str, ...]], list[str]]:
    return lambda _: list(words)


def python(script: str, *arguments: str) -> Callable[[tuple[str, ...]], list[str]]:
    return fixed("python3", f"tools/{script}", *arguments)


def target_directory() -> Path:
    """Where cargo builds, seen from the root of the workspace."""
    return Path(os.environ.get("CARGO_TARGET_DIR") or "target")


def static_steps(plan: Plan) -> list[Step]:
    def importer(name: str, manifest: str, *command: str, needs_group: str | None = None) -> Step:
        needed = needs_group is None or needs_group in plan.groups
        return Step(name, STATIC, fixed("cargo", *command[:1], "--manifest-path", manifest, *command[1:]), needed, f"group {needs_group} does not run")

    def formatted(manifest: str, name: str) -> Step:
        return importer(name, manifest, "fmt", "--check")

    return [
        Step("fmt", STATIC, fixed("cargo", "fmt", "--all", "--check")),
        formatted("tools/import_items/Cargo.toml", "import-fmt"),
        formatted("tools/import_map/Cargo.toml", "import-map-fmt"),
        formatted("tools/panic_audit/Cargo.toml", "panic-audit-fmt"),
        Step("ignored-audit", STATIC, fixed("tools/ignored_audit.sh")),
        Step("scenarios-layout", STATIC, python("scenarios_layout.py")),
        Step("intervals", STATIC, lambda _: ["python3", "tools/test_intervals.py", plan.selection[-1]], plan.selection[0] == "--base",
             "it compares a change with its base"),
        Step("debug-assert-audit", STATIC, python("debug_assert_audit.py")),
        Step("no-hand-unitdefs", STATIC, python("no_hand_unitdefs.py")),
        Step("no-systems-gameplay-consts", STATIC, python("no_systems_gameplay_consts.py")),
        Step("no-amp-snapshot", STATIC, python("no_amp_snapshot.py")),
        Step("no-wall-clock-tests", STATIC, python("no_wall_clock_tests.py")),
        Step("red-ledger", STATIC, python("red_ledger.py", "check")),
        Step("crate-graph", STATIC, python("crate_graph.py")),
        Step("feature-forks", STATIC, python("feature_forks.py")),
        Step("tcb-audit", STATIC, python("tcb_audit.py")),
        Step("test-groups", STATIC, python("test_groups.py", "check", "--no-build", "--all")),
        Step("deny", STATIC, fixed("cargo", "deny", "check")),
    ]


def lint_steps(plan: Plan) -> list[Step]:
    """Clippy: the workspace crates with their default features, then what those leave out."""

    def packages(units: tuple[str, ...]) -> list[str]:
        named = [argument for unit in units for argument in ("-p", unit)]
        return ["cargo", "clippy", *named, "--all-targets", "--", "-D", "warnings"]

    def variant(name: str, crate: str, *features: str) -> Step:
        return Step(name, "lint", fixed("cargo", "clippy", "-p", crate, *features, "--all-targets", "--", "-D", "warnings"),
                    crate in plan.crates, f"{crate} and what it builds on are unchanged")

    def importer(name: str, group: str) -> Step:
        return Step(name, "lint", fixed("cargo", "clippy", "--manifest-path", f"tools/{group}/Cargo.toml", "--all-targets", "--", "-D", "warnings"),
                    group in plan.groups, f"group {group} does not run")

    plain = tuple(crate for crate in plan.crates if crate not in SERVER_CLIENTS)
    return [
        Step("clippy", "lint", packages, bool(plain), "no crate changed", units=plain),
        variant("clippy-client-default", "dotaoss_client", "--no-default-features"),
        variant("clippy-client-tokio", "dotaoss_client", "--features", "tokio"),
        variant("clippy-bot-sdk-default", "dotaoss_bot_sdk", "--no-default-features"),
        variant("clippy-bot-sdk-cli", "dotaoss_bot_sdk", "--all-features"),
        variant("clippy-bot-default", "dotaoss_bot", "--no-default-features"),
        variant("clippy-bot-cli", "dotaoss_bot", "--all-features"),
        variant("clippy-dem-convert-minimal", "dotaoss_dem_convert", "--no-default-features"),
        variant("clippy-radovid", "dotaoss_radovid", "--features", "e2e"),
        variant("clippy-lua", "dotaoss_lua", "--all-features"),
        # Apart from the other builds: rustdoc takes RUSTDOCFLAGS, and the audit of the builds expects the flags of the compiler.
        Step("doc-proto", "lint", fixed("cargo", "doc", "--no-deps", "--locked", "-p", "dotaoss_proto", "--target-dir", str(target_directory() / "docs")),
             "dotaoss_proto" in plan.crates, "dotaoss_proto is unchanged", environment={"RUSTDOCFLAGS": "-D rustdoc::broken_intra_doc_links"}),
        importer("import-clippy", "import_items"),
        importer("import-map-clippy", "import_map"),
    ]


def test_steps(plan: Plan) -> list[Step]:
    def groups(action: str) -> Callable[[tuple[str, ...]], list[str]]:
        return lambda units: ["python3", "tools/test_groups.py", action, *units]

    def minimal(name: str, crate: str, *targets: str) -> Step:
        return Step(name, "test", fixed("cargo", "test", "--profile", "test-release", "-p", crate, "--no-default-features", *targets, "--quiet"),
                    crate in plan.crates, f"{crate} and what it builds on are unchanged")

    any_group = bool(plan.groups)
    return [
        Step("test-groups-built", "test", python("test_groups.py", "check", *plan.selection), units=(plan.scope,), also_checked_by=("test-groups-built:full",)),
        Step("test", "test", groups("run"), any_group, "no test group", units=plan.groups),
        minimal("test-client-default", "dotaoss_client", "--lib"),
        minimal("test-dem-convert-minimal", "dotaoss_dem_convert"),
        Step("pending-contracts", "test", groups("pending"), any_group, "no test group", units=plan.groups),
    ]


def audit_steps(plan: Plan) -> list[Step]:
    audited = "dotaoss_wire" in plan.crates or any(name.startswith("tools/panic_audit") for name in plan.changed)
    unchanged = "dotaoss_wire, what it builds on and the audit are unchanged"
    return [
        Step("fuzz-smoke", "fuzz", python("fuzz_smoke.py", *FUZZ_MANIFESTS), plan.fuzz, "no fuzz target or dependency changed"),
        Step("panic-audit", "panic", python("panic_audit.py"), audited, unchanged),
        Step("panic-audit-clippy", "panic", fixed("cargo", "clippy", "--manifest-path", "tools/panic_audit/Cargo.toml", "--locked", "--", "-D", "warnings"),
             audited, unchanged),
    ]


def wasm_steps(plan: Plan, release: bool) -> list[Step]:
    """The crates the browser runs type-check for it: in the development profile, or in the release one."""
    kind, profile = ("wasm-release", ("--release",)) if release else ("wasm", ())

    def checked(name: str, crate: str, *arguments: str) -> Step:
        command = ("cargo", "check", *profile, "--target", "wasm32-unknown-unknown", *arguments)
        return Step(f"{kind}{name}", "wasm", fixed(*command), crate in plan.crates, f"{crate} and what it builds on are unchanged")

    return [
        checked("", "dotaoss_client", "-p", "dotaoss_client", "-p", "dotaoss_proto"),
        checked("-world", "dotaoss_world", "-p", "dotaoss_world", "--no-default-features"),
        checked("-bot-sdk", "dotaoss_bot_sdk", "-p", "dotaoss_bot_sdk", "--no-default-features"),
        checked("-bot", "dotaoss_bot", "-p", "dotaoss_bot", "--no-default-features"),
        checked("-lua", "dotaoss_lua", "-p", "dotaoss_lua", "--no-default-features"),
        checked("-radovid", "dotaoss_radovid", "-p", "dotaoss_radovid", "--features", "web"),
        checked("-web", "dotaoss_client", "-p", "dotaoss_client", "--features", "dotaoss_client/web"),
    ]


def proof_step(plan: Plan, tier: str, again: bool) -> Step:
    """One run of the proofs for a tier: the longest lane it asks for holds the shorter ones, and what passed with the same
    content is not proved twice (tools/kani.sh). A release proves everything anew."""
    if tier == "full":
        return Step("kani-all", "proofs", fixed("tools/kani.sh", "--lane", "all", "--again"))
    lane = {"standard": "gate", "extended": "ext"}[tier]
    needed = bool(set(PROVED) & set(plan.crates)) or any(name.startswith("tools/kani") for name in plan.changed)
    selection = () if plan.selection == ("--all",) else ("--affected", *plan.selection)
    return Step(f"kani-{lane}", "proofs", fixed("tools/kani.sh", "--lane", lane, *selection, *(["--again"] if again else [])), needed,
                "dotaoss_proto, dotaoss_wire, dotaoss_core and the Kani runner are unchanged", units=(plan.scope,),
                also_checked_by=(f"kani-{lane}:full", "kani-ext:full", f"kani-ext:{plan.scope}", "kani-all"))


def extended_steps(plan: Plan) -> list[Step]:
    """What takes longer than a merge should wait. A check that the test groups made already is not made again."""
    return [
        Step("alloc-budgets", "test", fixed("cargo", "test", "--profile", "test-release", "-p", "dotaoss_world", "--features", "bench",
                                            "--test", "steady_state_alloc", "--test", "laning_alloc_budget"), also_checked_by=("test:game_world",)),
        Step("coverage-pins", "test", python("pins.py", "verify", "coverage"), also_checked_by=("test:game_determinism",)),
        Step("radovid-e2e", "test", python("test_groups.py", "run", "radovid"), also_checked_by=("test:radovid",)),
        Step("network-stress", "test", python("stress_tests.py", *plan.selection), plan.selection == ("--all",) or any(name.endswith(".rs") for name in plan.changed),
             "no Rust changed", units=(plan.scope,), also_checked_by=("network-stress:full",)),
        Step("bench-digests", "release", fixed("cargo", "bench", "-q", "-p", "dotaoss_world", "--features", "bench", "--bench", "dummy", "--", "--test")),
        Step("fuzz-apart", "fuzz", python("fuzz_smoke.py", "--apart", *FUZZ_MANIFESTS)),
        Step("fuzz-asan", "fuzz", python("fuzz_asan.py")),
    ]


def steps(plan: Plan, tier: str, arch: str, again: bool) -> list[Step]:
    """Every step of `tier`; one that the change does not need says so."""
    chosen = static_steps(plan) + lint_steps(plan) + test_steps(plan) + audit_steps(plan) + wasm_steps(plan, release=False)
    chosen.append(proof_step(plan, tier, again))
    if tier != "standard":
        chosen += extended_steps(plan)
        # Beside the network tests, which take long: one match leaves them most of the processors.
        whole = Step("workshop-pin", "release", python("pins.py", "verify", "workshop"))
        prefix = Step("workshop-pin-prefix", "release", python("pins.py", "verify", "workshop", "--ticks", str(WORKSHOP_PREFIX_TICKS)), also_checked_by=(whole.name,))
        chosen.append(whole if tier == "full" else prefix)
    if arch == "all" or tier == "full":
        chosen += wasm_steps(plan, release=True)
    names = [step.name for step in chosen]
    assert len(names) == len(set(names)), "a step is remembered by its name"
    assert all(step.lane in (STATIC, *LANES) for step in chosen)
    return chosen


def fuzz_manifests(root: Path) -> set[str]:
    return {path.relative_to(root).as_posix() for path in (root / "fuzz/Cargo.toml", *root.glob("crates/*/fuzz/Cargo.toml")) if path.is_file()}
