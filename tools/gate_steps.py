"""The steps of tools/gate: what each checks, when a change needs it, and what runs beside it.

A step belongs to a lane. The steps of a lane run in the order given here, because they share a cargo profile and so its
lock, or build on each other. The steps of the `static` lane build nothing and all run at once. Once they passed, those of `lint`
run, and once these passed as well, the other lanes run side by side.
"""

import hashlib
import os
from collections.abc import Callable
from dataclasses import dataclass, field, replace
from pathlib import Path
import re

TIERS = ("pregate", "standard", "extended", "full")
# How far a tier looks past the crates a change touches (tools/test_groups.py plan); `full` checks everything, and `pregate` asks
# tools/gate_targets.py.
REACH = {"standard": "direct", "extended": "consumers"}
STATIC, LINT = "static", "lint"
# The lanes that build and test, the longest first: tools/gate_flow.py starts them in this order.
LANES = ("test", "release", "proofs", "fuzz", "wasm", "macos", "panic")
PROVED = ("dotaoss_proto", "dotaoss_wire", "dotaoss_core", "dotaoss_sim", "dotaoss_delta_stream")
KIT_CRATES = tuple(f"dotaoss_kit{i:02d}" for i in range(1, 11))
AUDITED = ("dotaoss_proto", "dotaoss_wire", "dotaoss_delta_stream")  # the crates with the entrypoints that tools/panic_audit follows
SERVER_CLIENTS = ("dotaoss_lua",)  # linted with their own features below
# The features clippy names for a crate, those its tests are built with (tools/test_groups.toml). Cargo turns some of them on
# by itself, but only for a crate that is linted beside the ones that use them: a crate that passed alone would stand for code
# that nothing linted.
CLIPPY_FEATURES = {
    "dotaoss_client_sdk": ("replay", "tokio", "websocket", "test-support"),
    "dotaoss_replay": ("reader", "writer"),
    "dotaoss_server": ("test-support",),
    "dotaoss_testkit": ("parity", "host"),
    "dotaoss_wire": ("server", "websocket", "test-support", "panic-audit"),
}
# The crates of the fuzz targets. The first is the workspace of them all.
FUZZ_CRATES = {"fuzz/Cargo.toml": "dotaoss_fuzz", "crates/dotaoss_lua/fuzz/Cargo.toml": "dotaoss_lua_fuzz"}
FUZZ_MANIFESTS = tuple(FUZZ_CRATES)
# Sources of a crate that a bench of another builds too, which lints them by its own clippy.toml.
LENT_SOURCES = {"crates/dotaoss_world/benches/support/": "dotaoss_lua"}
WORKSHOP_PREFIX_TICKS = 9_000
SOHAI_PREFIX_TICKS = 6_000


@dataclass(frozen=True)
class Plan:
    """What a change selects (tools/test_groups.py plan, or tools/gate_targets.py plan for `pregate`)."""

    reach: tuple[str, ...]  # --direct or --consumers; empty with --all
    selection: tuple[str, ...]  # how it was asked for: --all, or --base REVISION
    groups: tuple[str, ...]
    crates: tuple[str, ...]  # the changed ones, and with --consumers every crate that builds on them
    fuzz: bool
    scope: str  # `full`, or a name for the reach, the merge-base and what they selected
    changed: tuple[str, ...]  # the files; empty with --all
    forced_by: str = ""  # the changed file that selects everything, if one does
    chosen: dict[str, str] = field(default_factory=dict)  # the steps of `pregate`, `STEP` or `STEP:CRATE`, and why it runs each
    skipped: dict[str, str] = field(default_factory=dict)  # the others, as far as a rule tells why not
    tests: tuple[str, ...] = ()  # those of `pregate`, and why each is one of them
    later: tuple[str, ...] = ()  # the changed files that `pregate` runs no test for, and why

    @property
    def direct(self) -> bool:
        return self.reach == ("--direct",)

    def unchanged(self, crate: str, *below: str) -> str:
        """Why a step of `crate`, and of the crates `below` that it builds on, is not needed when the plan leaves them out."""
        if not self.direct:
            return f"{crate} and what it builds on are unchanged"
        return f"{', '.join((crate, *below))} themselves are unchanged" if below else f"{crate} itself is unchanged"

    def units(self, step: str) -> tuple[str, ...]:
        """The crates that `pregate` runs a step for."""
        return tuple(name.partition(":")[2] for name in self.chosen if name.startswith(f"{step}:"))

    def touches(self, prefix: str) -> bool:
        return any(name.startswith(prefix) for name in self.changed)

    @property
    def files(self) -> str:
        """The name for what a step checked that looks at the changed files itself. A file that selects every crate and group
        does not make it look at more, so only --all is `full`."""
        return "changed-" + hashlib.sha256("\0".join(self.changed).encode()).hexdigest()[:16] if self.reach else "full"


@dataclass(frozen=True)
class Step:
    name: str
    lane: str
    command: Callable[[tuple[str, ...]], list[str]]  # given the units it still has to check
    needed: bool = True
    reason: str = ""  # why it is not needed, or in `pregate` why it is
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


WORKSHOP = Step("workshop-pin", "release", python("pins.py", "verify", "workshop"))
WORKSHOP_PREFIX = Step("workshop-pin-prefix", "release", python("pins.py", "verify", "workshop", "--ticks", str(WORKSHOP_PREFIX_TICKS)), also_checked_by=(WORKSHOP.name,))
# The whole matches of SOHAI against itself take most of an hour; a change of the rules shows in the first minutes of one.
SOHAI_PREFIX = Step("sohai-pin-prefix", "release", python("pins.py", "verify", "sohai", "--ticks", str(SOHAI_PREFIX_TICKS)))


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
        Step("intervals", STATIC, python("test_intervals.py")),
        Step("debug-assert-audit", STATIC, python("debug_assert_audit.py")),
        Step("check-allow-reasons", STATIC, python("check_allow_reasons.py")),
        Step("no-hand-unitdefs", STATIC, python("no_hand_unitdefs.py")),
        Step("check-measured", STATIC, python("check_measured.py")),
        Step("check-effect-modifiers", STATIC, python("check_effect_modifiers.py")),
        Step("no-systems-gameplay-consts", STATIC, python("no_systems_gameplay_consts.py")),
        Step("no-amp-snapshot", STATIC, python("no_amp_snapshot.py")),
        Step("no-wall-clock-tests", STATIC, python("no_wall_clock_tests.py")),
        Step("red-ledger", STATIC, python("red_ledger.py", "check")),
        Step("registries", STATIC, python("red_ledger.py", "registries")),
        Step("crate-graph", STATIC, python("crate_graph.py")),
        Step("feature-forks", STATIC, python("feature_forks.py")),
        Step("tcb-audit", STATIC, python("tcb_audit.py")),
        Step("test-groups", STATIC, python("test_groups.py", "check", "--no-build", "--all")),
        Step("deny", STATIC, fixed("cargo", "deny", "check")),
    ]


def lint_steps(plan: Plan) -> list[Step]:
    """Clippy: the workspace crates as their tests are built, then the features which that leaves out."""

    def packages(units: tuple[str, ...]) -> list[str]:
        named = [argument for unit in units for argument in ("-p", unit)]
        features = ",".join(f"{unit}/{feature}" for unit in units for feature in CLIPPY_FEATURES.get(unit, ()))
        # A crate that fails keeps none from being linted but those that build on it.
        return ["cargo", "clippy", *named, *(["--features", features] if features else []), "--all-targets", "--keep-going", "--", "-D", "warnings"]

    def variant(name: str, crate: str, *features: str) -> Step:
        lent = next((f"its benches build {path}" for path, user in LENT_SOURCES.items() if user == crate and plan.touches(path)), None)
        return Step(name, LINT, fixed("cargo", "clippy", "-p", crate, *features, "--all-targets", "--", "-D", "warnings"),
                    crate in plan.crates or lent is not None, plan.chosen.get(f"clippy:{crate}") or lent or plan.unchanged(crate))

    def importer(name: str, group: str) -> Step:
        return Step(name, LINT, fixed("cargo", "clippy", "--manifest-path", f"tools/{group}/Cargo.toml", "--all-targets", "--", "-D", "warnings"),
                    group in plan.groups, f"group {group} does not run")

    plain = tuple(crate for crate in plan.crates if crate not in SERVER_CLIENTS)
    return [
        Step("clippy", LINT, packages, bool(plain), "no crate changed", units=plain),
        variant("clippy-client-default", "dotaoss_client_sdk", "--no-default-features"),
        variant("clippy-client-tokio", "dotaoss_client_sdk", "--features", "tokio"),
        variant("clippy-bot-sdk-default", "dotaoss_bot_sdk", "--no-default-features"),
        variant("clippy-bot-sdk-cli", "dotaoss_bot_sdk", "--all-features"),
        variant("clippy-bot-default", "dotaoss_bot", "--no-default-features"),
        variant("clippy-bot-cli", "dotaoss_bot", "--all-features"),
        variant("clippy-dem-convert-minimal", "dotaoss_dem_convert", "--no-default-features"),
        variant("clippy-world-testing", "dotaoss_world", "--features", "bench,testing"),
        variant("clippy-lua-native", "dotaoss_lua", "--features", "native"),
        variant("clippy-lua", "dotaoss_lua", "--all-features"),
        variant("clippy-stream-log", "dotaoss_delta_stream", "--features", "log"),
        variant("clippy-stream-quic-client", "dotaoss_delta_stream", "--features", "quic-client"),
        variant("clippy-stream-quic-server", "dotaoss_delta_stream", "--features", "quic-server"),
        variant("clippy-stream-log-write", "dotaoss_delta_stream", "--all-features"),
        # Apart from the other builds: rustdoc takes RUSTDOCFLAGS, and the audit of the builds expects the flags of the compiler.
        Step("doc-proto", LINT, fixed("cargo", "doc", "--no-deps", "--locked", "-p", "dotaoss_proto", "--target-dir", str(target_directory() / "docs")),
             "dotaoss_proto" in plan.crates, plan.unchanged("dotaoss_proto"), environment={"RUSTDOCFLAGS": "-D rustdoc::broken_intra_doc_links"}),
        importer("import-clippy", "import_items"),
        importer("import-map-clippy", "import_map"),
    ]


def test_steps(plan: Plan) -> list[Step]:
    def groups(action: str) -> Callable[[tuple[str, ...]], list[str]]:
        return lambda units: ["python3", "tools/test_groups.py", action, *units]

    def minimal(name: str, crate: str, *targets: str) -> Step:
        return Step(name, "test", fixed("cargo", "test", "--profile", "test-release", "-p", crate, "--no-default-features", *targets, "--quiet"),
                    crate in plan.crates, plan.unchanged(crate))

    any_group = bool(plan.groups)
    return [
        Step("test-groups-built", "test", python("test_groups.py", "check", *plan.reach, *plan.selection), units=(plan.scope,), also_checked_by=("test-groups-built:full",)),
        Step("test", "test", groups("run"), any_group, "no test group", units=plan.groups),
        minimal("test-client-default", "dotaoss_client_sdk", "--lib"),
        minimal("test-dem-convert-minimal", "dotaoss_dem_convert"),
        minimal("test-stream-minimal", "dotaoss_delta_stream"),
        Step("pending-contracts", "test", groups("pending"), any_group, "no test group", units=plan.groups),
    ]


def audit_steps(plan: Plan) -> list[Step]:
    audited = bool(set(AUDITED) & set(plan.crates)) or plan.touches("tools/panic_audit")
    unchanged = f"{', '.join(AUDITED)} and the audit are unchanged"
    fuzzed = "no fuzz target changed; extended fuzzes the crates they build on" if plan.direct else "no fuzz target or dependency changed"
    return [
        Step("fuzz-smoke", "fuzz", python("fuzz_smoke.py", *FUZZ_MANIFESTS), plan.fuzz, fuzzed),
        Step("panic-audit", "panic", python("panic_audit.py"), audited, unchanged),
        Step("panic-audit-clippy", LINT, fixed("cargo", "clippy", "--manifest-path", "tools/panic_audit/Cargo.toml", "--locked", "--", "-D", "warnings"),
             audited, unchanged),
    ]


def wasm_steps(plan: Plan, release: bool) -> list[Step]:
    """The crates the browser runs type-check for it: in the development profile, or in the release one. A step is needed for
    its crate and for each crate below that it is the one to check when only that changed: a change of `dotaoss_wire` alone
    needs the build with the browser's socket, and not every build that compiles it."""
    kind, profile = ("wasm-release", ("--release",)) if release else ("wasm", ())

    def checked(name: str, crates: tuple[str, ...], *arguments: str, target: str = "wasm32-unknown-unknown") -> Step:
        command = ("cargo", "check", *profile, "--target", target, *arguments)
        return Step(f"{kind}{name}", "wasm", fixed(*command), not set(crates).isdisjoint(plan.crates), plan.unchanged(*crates))

    return [
        checked("", ("dotaoss_bridge", "dotaoss_client_sdk", "dotaoss_core", "dotaoss_data", "dotaoss_proto"), "-p", "dotaoss_bridge", "-p", "dotaoss_client_sdk", "-p", "dotaoss_proto"),
        checked("-world", ("dotaoss_world", "dotaoss_sim", *KIT_CRATES, "dotaoss_derive"), "-p", "dotaoss_world", "--no-default-features"),
        checked("-bot-sdk", ("dotaoss_bot_sdk",), "-p", "dotaoss_bot_sdk", "--no-default-features"),
        checked("-bot", ("dotaoss_bot",), "-p", "dotaoss_bot", "--no-default-features"),
        checked("-lua", ("dotaoss_lua", "dotaoss_replay"), "-p", "dotaoss_lua", "--no-default-features"),
        checked("-web", ("dotaoss_client_sdk", "dotaoss_wire"), "-p", "dotaoss_client_sdk", "--features", "dotaoss_client_sdk/web"),
        checked("-stream", ("dotaoss_delta_stream",), "-p", "dotaoss_delta_stream", "--features", "log,web"),
        # A program that the browser's tools run outside of it reads logs too.
        checked("-stream-wasi", ("dotaoss_delta_stream",), "-p", "dotaoss_delta_stream", "--features", "log", target="wasm32-wasip1"),
    ]


def macos_steps(plan: Plan) -> list[Step]:
    """The Unix/platform-sensitive crates type-check and lint cleanly for macOS (`aarch64-apple-darwin`)."""
    runner = plan.touches("tools/check_macos.py")

    def checked(name: str, crates: tuple[str, ...], *arguments: str) -> Step:
        needed = runner or not set(crates).isdisjoint(plan.crates)
        reason = "tools/check_macos.py changed" if runner else plan.unchanged(*crates)
        return Step(name, "macos", python("check_macos.py", *arguments), needed, reason)

    return [
        checked("macos-lua", ("dotaoss_lua",), "-p", "dotaoss_lua", "--all-features"),
        checked(
            "macos-unix",
            ("dotaoss_wire", "dotaoss_gym", "dotaoss_server", "dotaoss_bot_sdk", "dotaoss_testkit"),
            "-p",
            "dotaoss_wire",
            "-p",
            "dotaoss_gym",
            "-p",
            "dotaoss_server",
            "-p",
            "dotaoss_bot_sdk",
            "-p",
            "dotaoss_testkit",
            "--features",
            "dotaoss_wire/server,dotaoss_wire/websocket,dotaoss_wire/test-support,dotaoss_wire/panic-audit,dotaoss_server/test-support",
        ),
    ]


def proof_step(plan: Plan, tier: str, again: bool) -> Step:
    """One run of the proofs for a tier: the longest lane it asks for holds the shorter ones, and what passed with the same
    content is not proved twice (tools/kani.sh). A release proves everything anew."""
    if tier == "full":
        return Step("kani-all", "proofs", fixed("tools/kani.sh", "--lane", "all", "--again"))
    lane = {"standard": "gate", "extended": "ext"}[tier]
    proved = [crate for crate in PROVED if crate in plan.crates]
    runner = plan.touches("tools/kani")
    if not plan.reach:
        selection = ()
    elif plan.direct and not plan.forced_by and not runner:
        selection = tuple(argument for crate in proved for argument in ("--crate", crate))
    else:
        selection = ("--affected", *plan.selection)
    stand_for_it = {f"kani-{lane}:full", "kani-ext:full", f"kani-ext:{plan.files}", "kani-all"} - {f"kani-{lane}:{plan.files}"}
    return Step(f"kani-{lane}", "proofs", fixed("tools/kani.sh", "--lane", lane, *selection, *(["--again"] if again else [])), bool(proved) or runner,
                f"{', '.join(PROVED)} and the Kani runner are unchanged", units=(plan.files,),
                also_checked_by=tuple(sorted(stand_for_it)))


def extended_steps(plan: Plan) -> list[Step]:
    """What takes longer than a merge should wait. A check that the test groups made already is not made again."""
    return [
        Step("alloc-budgets", "test", fixed("cargo", "test", "--profile", "test-release", "-p", "dotaoss_world", "--features", "bench",
                                            "--test", "steady_state_alloc", "--test", "laning_alloc_budget"), also_checked_by=("test:game_world",)),
        Step("coverage-pins", "test", python("pins.py", "verify", "coverage"), also_checked_by=("test:game_determinism",)),
        Step("network-stress", "test", python("stress_tests.py", *plan.selection), plan.selection == ("--all",) or any(name.endswith(".rs") for name in plan.changed),
             "no Rust changed", units=(plan.files,), also_checked_by=("network-stress:full",)),
        Step("quic-browsers", "test", python("quic_browser.py"),
             plan.selection == ("--all",) or "dotaoss_delta_stream" in plan.crates or plan.touches("tools/quic_browser.py") or plan.touches("tools/quic_web_harness"),
             "dotaoss_delta_stream and tools/quic_browser.py are unchanged"),
        Step("access-check", LINT, python("codemods/access.py", "--check")),
        Step("bench-digests", "release", fixed("cargo", "bench", "-q", "-p", "dotaoss_world", "--features", "bench", "--bench", "dummy", "--bench", "creeps_only",
                                               "--", "--test")),
        Step("fuzz-apart", "fuzz", python("fuzz_smoke.py", "--apart", *FUZZ_MANIFESTS)),
        Step("fuzz-asan", "fuzz", python("fuzz_asan.py")),
    ]


def pregate_steps(plan: Plan, wasm: bool) -> list[Step]:
    """What a change calls for, soonest first: any step of `standard`, and the pins, each for the crates or the files that need it.
    tools/gate_rules.py has the rules; a step that has none always runs. A step is the one of the other tiers and passes for them, but
    for those that check a part of theirs, which pass under a name of their own."""

    def by_rule(step: Step) -> Step:
        why = plan.chosen.get(step.name)
        return replace(step, needed=why is not None or step.name not in plan.skipped, reason=why or plan.skipped.get(step.name, "it has no rule"))

    def by_crate(name: str, lane: str, crates: tuple[str, ...], command: Callable[[tuple[str, ...]], list[str]], unneeded: str, *whole: str) -> Step:
        return Step(name, lane, command, bool(crates), unneeded, units=crates, also_checked_by=whole)

    def named(option: str, *words: str) -> Callable[[tuple[str, ...]], list[str]]:
        return lambda crates: [*words, *(argument for crate in crates for argument in (option, crate))]

    def pinned(name: str, crate: str, features: str, *benches: str) -> Step:
        """The matches of a crate's benches, built as its tests are."""
        named = (argument for bench in benches for argument in ("--bench", bench))
        return Step(name, "test", fixed("cargo", "test", "--profile", "test-release", "-q", "-p", crate, "--features", features, *named, "--", "--test"))

    proved = PROVED if "kani-gate" in plan.chosen else plan.units("kani-gate")
    whole = proof_step(plan, "standard", again=False)
    of_crates = {step.name for step in lint_steps(plan) if step.name.startswith("clippy")}  # those that the crates to lint decide
    checks = [step for step in static_steps(plan) + lint_steps(plan) + audit_steps(plan) + macos_steps(plan) if step.name != "fmt"]
    variants = [step for step in test_steps(plan) if step.name in ("test-client-default", "test-dem-convert-minimal", "test-stream-minimal")]
    browser = [replace(step, reason="--wasm asks for it") if wasm and step.needed else by_rule(step) for step in wasm_steps(plan, release=False)]
    return [
        by_crate("fmt", STATIC, plan.units("fmt"), lambda crates: [*named("-p", "cargo", "fmt")(crates), "--check"], "no Rust of a crate changed", "fmt"),
        *(step if step.name in of_crates else by_rule(step) for step in checks),
        by_crate("fuzz-check", LINT, plan.units("fuzz-check"),
                 lambda manifests: named("-p", "cargo", "check", "--manifest-path", FUZZ_MANIFESTS[0], "--locked", "--all-targets")(tuple(FUZZ_CRATES[each] for each in manifests)),
                 "no fuzz target uses what changed"),
        Step("pregate-tests", "test", python("gate_targets.py", "run", *plan.selection), bool(plan.tests), "the change calls for no test", units=(plan.files,)),
        *map(by_rule, (*variants, pinned("bench-pins", "dotaoss_world", "bench,testing", "dummy", "creeps_only"), pinned("bench-pins-lua", "dotaoss_lua", "native", "lua_host", "sohai_vs_sohai"))),
        by_rule(WORKSHOP_PREFIX),
        by_rule(SOHAI_PREFIX),
        by_crate("kani-gate", "proofs", proved, named("--crate", "tools/kani.sh", "--lane", "gate"), "no proof uses what changed",
                 *whole.also_checked_by, *whole.parts().values()),
        *browser,
    ]


def merge_steps(plan: Plan, tier: str, again: bool) -> list[Step]:
    """What a change must pass before it is merged or released."""
    chosen = static_steps(plan) + lint_steps(plan) + test_steps(plan) + audit_steps(plan) + macos_steps(plan)
    chosen.append(proof_step(plan, tier, again))
    if tier != "standard":
        chosen += extended_steps(plan)
        # Beside the network tests, which take long: one match leaves them most of the processors.
        chosen += [WORKSHOP if tier == "full" else WORKSHOP_PREFIX, SOHAI_PREFIX]
    return chosen


def steps(plan: Plan, tier: str, arch: str, again: bool, wasm: bool) -> list[Step]:
    """Every step of `tier`; one that the change does not need says so. The browser's builds are checked when `wasm` or `arch`
    asks for them and before a release."""
    release = arch == "all" or tier == "full"
    chosen = pregate_steps(plan, wasm or release) if tier == "pregate" else merge_steps(plan, tier, again)
    if (wasm or release) and tier != "pregate":
        chosen += wasm_steps(plan, release=False)
    if release:
        chosen += wasm_steps(plan, release=True)
    names = [step.name for step in chosen]
    assert len(names) == len(set(names)), "a step is remembered by its name"
    assert all(step.lane in (STATIC, LINT, *LANES) for step in chosen)
    return chosen


def stage_of(step: Step) -> str:
    """The part of the gate that a step belongs to, as `pregate --plan` tells it."""
    if step.name.endswith("fmt"):
        return "fmt"
    if step.lane in ("proofs", "fuzz", "wasm", "macos", "panic") or step.name.startswith(("fuzz-", "panic-")):
        return "targets"
    if step.name.startswith("bench-"):
        return "benchmarks"
    return {STATIC: "static", LINT: "clippy"}.get(step.lane, "tests")


def fuzz_manifests(root: Path) -> set[str]:
    return {path.relative_to(root).as_posix() for path in (root / "fuzz/Cargo.toml", *root.glob("crates/*/fuzz/Cargo.toml")) if path.is_file()}
