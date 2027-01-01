#!/usr/bin/env python3
"""Verify or record the determinism pins: whole matches whose state is hashed tick by tick.

    tools/pins.py verify coverage                 every hero, item and objective (tools/coverage_determinism_pins.json),
                                                  behavioral view/events hashes, and all 20 per-kit slices
    tools/pins.py verify workshop [--ticks N]     two public Workshop bot packs, five against five (tools/workshop_determinism_pin.json);
                                                  --ticks checks a prefix, up to one of the pin's checkpoints
    tools/pins.py verify sohai [--ticks N]        the matches of the sohai_vs_sohai bench (crates/dotaoss_lua/benches/sohai_vs_sohai/duel.rs):
                                                  all of them to their ends, which takes most of an hour, or with --ticks the
                                                  first ticks of one, as far as that file pins them
    tools/pins.py record coverage                 records tools/coverage_determinism_pins.json plus the behavioral and
                                                  per-kit pin tables in crates/dotaoss_world/tests/coverage_determinism.rs
    tools/pins.py record workshop [--max-ticks N]

tools/gate verifies the committed pins. Recording is for a change of the rules that was meant and agreed on.
The pins of sohai are constants of its bench: a verification that fails tells how each match was played, to be written there.
A run passes only when the test itself says that it verified or recorded the pin, so that one that ran nothing does not.

Environment (paths may be relative to where the caller is):
    DOTAOSS_COVERAGE_PIN_FILE, DOTAOSS_WORKSHOP_PIN_FILE   another pin than the committed one
    DOTAOSS_COVERAGE_TAPE_DIR, DOTAOSS_WORKSHOP_TAPE_FILE  DWTAPE01 tapes, to name the exact tick of a divergence
    DOTAOSS_COVERAGE_DUMP_TAPE_DIR                         where `record coverage` leaves its tapes
    DOTAOSS_WORKSHOP_CACHE_DIR                             checkouts of the packs (default ${XDG_CACHE_HOME:-~/.cache}/dotaoss/workshop-bots)
    DOTAOSS_WORKSHOP_GIT_CACHE                             a local mirror of their repositories, to clone without a network
    DOTAOSS_SOHAI_DIR                                      the scripts of sohai; the bench refuses any but those it pins
Every other DOTAOSS_COVERAGE_*, DOTAOSS_WORKSHOP_*, DOTAOSS_SOHAI_*, DOTAOSS_KIT_*, and DOTAOSS_PRINT_* variable is dropped:
none may filter, cut short, weaken, or record a verification.
"""

import argparse
import hashlib
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
COMMITTED = {
    "coverage": ROOT / "tools/coverage_determinism_pins.json",
    "workshop": ROOT / "tools/workshop_determinism_pin.json",
    "sohai": ROOT / "crates/dotaoss_lua/benches/sohai_vs_sohai/duel.rs",
}
SOHAI_PACKS = ROOT / "crates/dotaoss_lua/benches/sohai_vs_sohai/packs.json"
SOHAI_PREFIX_SEED = 1
COVERAGE_TEST_SOURCE = ROOT / "crates/dotaoss_world/tests/coverage_determinism.rs"
TESTS = {
    "coverage": [
        "-p",
        "dotaoss_world",
        "--features",
        "bench",
        "--test",
        "coverage_determinism",
        "--",
        "--exact",
        "--nocapture",
        "full_coverage_determinism_pins",
        "per_kit_coverage_determinism_pins",
    ],
    "workshop": [
        "-p",
        "dotaoss_lua",
        "--features",
        "native",
        "--test",
        "workshop_determinism",
        "workshop_top2_5v5_determinism_pin",
        "--",
        "--ignored",
        "--exact",
        "--nocapture",
    ],
    "sohai": [
        "-p",
        "dotaoss_lua",
        "--features",
        "native",
        "--bench",
        "sohai_vs_sohai",
        "--",
    ],
}
SENTINELS = {
    ("verify", "coverage"): (
        r"COVERAGE-PINS-VERIFIED 0x[0-9a-f]{16}",
        r"KIT-PINS-VERIFIED 0x[0-9a-f]{16}",
    ),
    ("record", "coverage"): (
        r"COVERAGE-PINS-RECORDED 0x[0-9a-f]{16}",
        r"KIT-PINS-RECORDED 0x[0-9a-f]{16}",
    ),
    ("verify", "workshop"): (r"WORKSHOP-PIN-VERIFIED 0x[0-9a-f]{16}",),
    ("record", "workshop"): (r"WORKSHOP-PIN-RECORDED 0x[0-9a-f]{16}",),
    ("verify", "sohai"): (r"verified 3 pinned matches",),
}
KEPT = {
    ("verify", "coverage"): ("DOTAOSS_COVERAGE_TAPE_DIR",),
    ("record", "coverage"): ("DOTAOSS_COVERAGE_DUMP_TAPE_DIR",),
    ("verify", "workshop"): ("DOTAOSS_WORKSHOP_TAPE_FILE",),
    ("record", "workshop"): ("DOTAOSS_WORKSHOP_TAPE_FILE",),
    ("verify", "sohai"): (),
}
SCRUBBED_PREFIXES = (
    "DOTAOSS_COVERAGE_",
    "DOTAOSS_WORKSHOP_",
    "DOTAOSS_SOHAI_",
    "DOTAOSS_KIT_",
    "DOTAOSS_PRINT_",
)


class Failure(Exception):
    pass


def named_path(variable: str) -> str | None:
    value = os.environ.get(variable)
    return os.path.abspath(value) if value else None


def custom_pin(pin: str) -> str | None:
    """The file named instead of the committed one. The pins of sohai are compiled into its bench."""
    return None if pin == "sohai" else named_path(f"DOTAOSS_{pin.upper()}_PIN_FILE")


def fetch_packs(pin_file: Path, verify_digest: bool) -> tuple[str, str]:
    """The checkouts of the two packs the pin names, at the commits it names."""
    default = Path(os.environ.get("XDG_CACHE_HOME") or Path.home() / ".cache") / "dotaoss/workshop-bots"
    command = [
        sys.executable,
        "-B",
        str(ROOT / "tools/bisect_workshop_determinism.py"),
        "fetch",
        "--pin",
        str(pin_file),
        "--cache-dir",
        named_path("DOTAOSS_WORKSHOP_CACHE_DIR") or str(default),
        "--format",
        "lines",
    ]
    mirror = named_path("DOTAOSS_WORKSHOP_GIT_CACHE")
    command += ["--git-cache", mirror] if mirror else []
    command += [] if verify_digest else ["--no-verify-digest"]
    fetched = subprocess.run(command, stdout=subprocess.PIPE, text=True)
    packs = fetched.stdout.splitlines()
    if fetched.returncode != 0 or len(packs) != 2 or not all(packs):
        raise Failure(f"workshop-fetch (exit status {fetched.returncode}, {len(packs)} packs)")
    print(f"pins: radiant {packs[0]}\npins: dire    {packs[1]}")
    return packs[0], packs[1]


def sohai_arguments(ticks: int | None) -> list[str]:
    """What the bench is asked for. It checks the scripts itself, wherever they come from."""
    scripts = named_path("DOTAOSS_SOHAI_DIR") or fetch_packs(SOHAI_PACKS, verify_digest=True)[0]
    asked = ["--verify"] if ticks is None else ["--seeds", str(SOHAI_PREFIX_SEED), "--verify-prefix", str(ticks)]
    return [*asked, "--bot-dir", scripts]


def environment_of(
    action: str,
    pin: str,
    pin_file: Path,
    options: argparse.Namespace,
    token: Path,
    kit_token: Path | None = None,
) -> dict[str, str]:
    prefix = f"DOTAOSS_{pin.upper()}_"
    environment = {
        name: value for name, value in os.environ.items() if not name.startswith(SCRUBBED_PREFIXES)
    }
    environment |= {name: path for name in KEPT[action, pin] if (path := named_path(name))}
    if pin == "sohai":
        return environment
    environment[f"{prefix}PIN_FILE"] = str(pin_file)
    if action == "record":
        environment |= {f"{prefix}RECORD_PIN": "1", f"{prefix}RECORD_TOKEN": str(token)}
        if pin == "coverage" and kit_token is not None:
            environment["DOTAOSS_KIT_RECORD_TOKEN"] = str(kit_token)
    elif pin == "coverage":
        environment[f"{prefix}VERIFY"] = "1"
    if pin == "workshop":
        environment[f"{prefix}PACK_RADIANT"], environment[f"{prefix}PACK_DIRE"] = fetch_packs(
            pin_file, action == "verify"
        )
        if options.ticks is not None:
            environment[f"{prefix}VERIFY_TICKS"] = str(options.ticks)
        if options.max_ticks is not None:
            print(
                f"pins: WARNING: --max-ticks {options.max_ticks} replaces the horizon of the pin",
                file=sys.stderr,
            )
            environment[f"{prefix}MAX_TICKS"] = str(options.max_ticks)
    return environment


def _extract_block(lines: list[str], start_marker: str, end_marker: str) -> list[str] | None:
    try:
        s = lines.index(start_marker)
        e = lines.index(end_marker, s + 1)
    except ValueError:
        return None
    return lines[s + 1 : e]


def _replace_marked_block(source: str, start_comment: str, end_comment: str, body_lines: list[str]) -> str:
    pattern = re.compile(
        rf"(^[ \t]*{re.escape(start_comment)}\n)[\s\S]*?(^[ \t]*{re.escape(end_comment)}$)",
        re.M,
    )
    replacement = r"\g<1>" + "\n".join(body_lines) + "\n" + r"\g<2>"
    updated, count = pattern.subn(replacement, source, count=1)
    if count != 1:
        raise Failure(f"could not locate single `{start_comment}` .. `{end_comment}` block in {COVERAGE_TEST_SOURCE}")
    return updated


def _update_coverage_rust_pins(output_lines: list[str]) -> None:
    if not COVERAGE_TEST_SOURCE.is_file():
        return
    source = COVERAGE_TEST_SOURCE.read_text(encoding="utf-8")
    beh_block = _extract_block(output_lines, "BEGIN_BEHAVIORAL_PINS", "END_BEHAVIORAL_PINS")
    kit_block = _extract_block(output_lines, "BEGIN_KIT_PINS", "END_KIT_PINS")
    if beh_block is None or kit_block is None:
        raise Failure(
            "coverage record did not emit BEGIN_BEHAVIORAL_PINS and BEGIN_KIT_PINS blocks"
        )
    updated = _replace_marked_block(
        source,
        "// BEGIN_COVERAGE_BEHAVIORAL_PINS",
        "// END_COVERAGE_BEHAVIORAL_PINS",
        beh_block,
    )
    updated = _replace_marked_block(
        updated,
        "// BEGIN_KIT_COVERAGE_PINS",
        "// END_KIT_COVERAGE_PINS",
        kit_block,
    )
    tmp = COVERAGE_TEST_SOURCE.with_suffix(f".rs.tmp.{os.getpid()}")
    tmp.write_text(updated, encoding="utf-8")
    tmp.replace(COVERAGE_TEST_SOURCE)
    print(f"pins: updated behavioral & per-kit pins in {COVERAGE_TEST_SOURCE}")


def run(options: argparse.Namespace) -> None:
    action, pin = options.action, options.pin
    custom = custom_pin(pin)
    pin_file = Path(custom or COMMITTED[pin])
    if not pin_file.is_file():
        raise Failure(f"no pin {pin_file}")
    sentinels = SENTINELS[action, pin]
    if options.ticks is not None:
        sentinels = (rf"{pin.upper()}-PREFIX-VERIFIED {options.ticks} 0x[0-9a-f]{{16}}",)
    print(
        f"pins: {action} {pin}: {pin_file} (sha256:{hashlib.sha256(pin_file.read_bytes()).hexdigest()})",
        flush=True,
    )
    arguments = [*TESTS[pin], *(sohai_arguments(options.ticks) if pin == "sohai" else [])]
    output_lines: list[str] = []
    with (
        tempfile.NamedTemporaryFile(prefix="dotaoss-pin-token-") as token,
        tempfile.NamedTemporaryFile(prefix="dotaoss-kit-pin-token-") as kit_token,
    ):
        environment = environment_of(
            action,
            pin,
            pin_file,
            options,
            Path(token.name),
            Path(kit_token.name) if pin == "coverage" else None,
        )
        process = subprocess.Popen(
            ["cargo", "test", "--profile", "test-release", *arguments],
            cwd=ROOT,
            env=environment,
            stdout=subprocess.PIPE,
            text=True,
        )
        seen = [False] * len(sentinels)
        for line in process.stdout:
            print(line, end="", flush=True)
            stripped = line.rstrip("\n")
            output_lines.append(stripped)
            for idx, pattern in enumerate(sentinels):
                if re.fullmatch(pattern, stripped):
                    seen[idx] = True
        status = process.wait()
        # The tests take the tokens away when they record; NamedTemporaryFile must still find them to remove.
        Path(token.name).touch()
        Path(kit_token.name).touch()
    if status != 0:
        raise Failure(f"the {pin} test failed (exit status {status})")
    for pattern, ok in zip(sentinels, seen):
        if not ok:
            raise Failure(
                f"the {pin} test did not say {pattern.split()[0]}: it ran nothing, or something else"
            )
    if action == "record":
        if pin == "coverage" and not custom:
            _update_coverage_rust_pins(output_lines)
        print(
            f"pins: recorded {pin_file} (sha256:{hashlib.sha256(pin_file.read_bytes()).hexdigest()})"
        )


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(prog="tools/pins.py", description=__doc__.splitlines()[0])
    parser.add_argument("action", choices=("verify", "record"))
    parser.add_argument("pin", choices=tuple(TESTS))
    parser.add_argument(
        "--ticks",
        type=int,
        default=None,
        help="verify workshop or sohai: check the match up to this tick, a checkpoint of the pin",
    )
    parser.add_argument(
        "--max-ticks",
        type=int,
        default=None,
        help="record workshop: play this many ticks instead of the pin's",
    )
    options = parser.parse_args(argv)
    if (options.action, options.pin) == ("record", "sohai"):
        parser.error(f"the pins of sohai are constants of {COMMITTED['sohai'].relative_to(ROOT)}: write there what `verify sohai` says was played")
    if options.ticks is not None and (options.action == "record" or options.pin == "coverage"):
        parser.error("--ticks is for `verify workshop` and `verify sohai`")
    if options.max_ticks is not None and (options.action, options.pin) != ("record", "workshop"):
        parser.error("--max-ticks is for `record workshop`")
    try:
        run(options)
    except Failure as failure:
        print(f"PINS-FAIL {options.action} {options.pin}: {failure}", file=sys.stderr)
        return 1
    qualified = "" if not custom_pin(options.pin) else " (custom pin)"
    print(f"PINS-{'RECORDED' if options.action == 'record' else 'OK'} {options.pin}{qualified}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
