#!/usr/bin/env python3
"""Verify registered EffectId names against Dota 7.42a libserver.so modifier names.

Public-repo hygiene: we NEVER commit raw Valve binaries or wholesale dumps of unused
libserver.so strings. Instead:
  - tools/verified_effect_modifiers.tsv lists ONLY our own registered live EffectId names
    verified to exist in libserver.so (with the client build they were verified against).
  - tools/non_libserver_effects.tsv holds the strict shrink-only baseline of legacy live
    EffectId names that do NOT exist in libserver.so (to be burned down to 0).
  - Engine-owned effects prefixed with `bota_` are permitted without a libserver.so match.

Offline mode (default, used in CI and tools/gate):
  Verifies every live `effect` in crates/dotaoss_proto/registry/ids.txt is either `bota_*`,
  in tools/verified_effect_modifiers.tsv, or in tools/non_libserver_effects.tsv (disjoint,
  sorted, zero stale entries). Any newly invented `modifier_*` fails closed immediately.

Online mode (`--dota-dir PATH` or `DOTA_DIR` environment variable):
  Additionally reads `<dota-dir>/bin/linuxsteamrt64/libserver.so` and cross-checks that
  every entry in verified_effect_modifiers.tsv truly exists in libserver.so and every
  entry in non_libserver_effects.tsv truly does NOT exist in libserver.so.
"""

from __future__ import annotations

import argparse
import os
import re
import sys
from pathlib import Path

TOOLS = Path(__file__).resolve().parent
if str(TOOLS) not in sys.path:
    sys.path.insert(0, str(TOOLS))

import baseline_guard  # noqa: E402

ROOT = TOOLS.parent
IDS_PATH = ROOT / "crates" / "dotaoss_proto" / "registry" / "ids.txt"
VERIFIED_REL = "tools/verified_effect_modifiers.tsv"
NON_LIBSERVER_REL = "tools/non_libserver_effects.tsv"
VERIFIED_PATH = ROOT / VERIFIED_REL
NON_LIBSERVER_PATH = ROOT / NON_LIBSERVER_REL

# Reviewed bootstrap pins while these files do not yet exist on `origin/main`.
BOOTSTRAP_VERIFIED_COUNT = 997
BOOTSTRAP_VERIFIED_SHA256 = "842d040c7f4b583aa6a044afa7adf6efc0956ec3c8fd9ecaeffa8eba9533326b"
BOOTSTRAP_NON_LIBSERVER_COUNT = 101
BOOTSTRAP_NON_LIBSERVER_SHA256 = "38ae5bbe314106d9ac4faab613f0a5056e904220499ce36a1d70e197d8a207b6"

MODIFIER_BYTES_RE = re.compile(rb"modifier_[a-z0-9_]+")
MODIFIER_NAME_RE = re.compile(r"^modifier_[a-z0-9_]+$")
BOTA_NAME_RE = re.compile(r"^bota_[a-z0-9_]+$")
BUILD_RE = re.compile(r"^[0-9]+$")


def parse_live_effects(ids_path: Path) -> list[tuple[int, str]]:
    """Return all live `(id, key)` effect rows from ids.txt in file order."""
    effects: list[tuple[int, str]] = []
    for lineno, raw in enumerate(ids_path.read_text(encoding="utf-8").splitlines(), 1):
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        parts = line.split()
        if len(parts) != 4:
            raise ValueError(f"{ids_path}:{lineno}: malformed registry row {raw!r}")
        kind, id_text, status, key = parts
        if kind == "effect" and status == "live":
            effects.append((int(id_text), key))
    return effects


def parse_verified_text(text: str, label: str = "verified_effect_modifiers.tsv") -> tuple[dict[str, str], list[str]]:
    """Parse verified_effect_modifiers.tsv text -> ({name: build}, format_errors)."""
    errors: list[str] = []
    entries: dict[str, str] = {}
    prev: str | None = None
    for lineno, raw in enumerate(text.splitlines(), 1):
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        parts = raw.split("\t")
        if len(parts) != 2:
            errors.append(f"{label}:{lineno}: expected 2 tab-separated columns, got {raw!r}")
            continue
        name, build = parts[0].strip(), parts[1].strip()
        if not MODIFIER_NAME_RE.match(name):
            errors.append(f"{label}:{lineno}: invalid modifier name {name!r}")
            continue
        if not BUILD_RE.match(build):
            errors.append(f"{label}:{lineno}: invalid client build {build!r}")
            continue
        if name in entries:
            errors.append(f"{label}:{lineno}: duplicate entry {name!r}")
            continue
        if prev is not None and name < prev:
            errors.append(f"{label}:{lineno}: entries must be sorted ({name!r} < {prev!r})")
        prev = name
        entries[name] = build
    return entries, errors


def parse_verified(path: Path) -> tuple[dict[str, str], list[str]]:
    """Parse verified_effect_modifiers.tsv -> ({name: build}, format_errors)."""
    return parse_verified_text(path.read_text(encoding="utf-8"), path.name)


def parse_non_libserver_text(text: str, label: str = "non_libserver_effects.tsv") -> tuple[dict[int, str], list[str]]:
    """Parse non_libserver_effects.tsv text -> ({id: name}, format_errors)."""
    errors: list[str] = []
    entries: dict[int, str] = {}
    seen_names: set[str] = set()
    prev_id: int | None = None
    for lineno, raw in enumerate(text.splitlines(), 1):
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        parts = raw.split("\t")
        if len(parts) != 2:
            errors.append(f"{label}:{lineno}: expected 2 tab-separated columns, got {raw!r}")
            continue
        id_text, name = parts[0].strip(), parts[1].strip()
        if not id_text.isdigit():
            errors.append(f"{label}:{lineno}: invalid effect id {id_text!r}")
            continue
        eid = int(id_text)
        if eid in entries:
            errors.append(f"{label}:{lineno}: duplicate id {eid}")
            continue
        if name in seen_names:
            errors.append(f"{label}:{lineno}: duplicate effect name {name!r}")
            continue
        if prev_id is not None and eid < prev_id:
            errors.append(f"{label}:{lineno}: entries must be sorted by id ({eid} < {prev_id})")
        prev_id = eid
        entries[eid] = name
        seen_names.add(name)
    return entries, errors


def parse_non_libserver(path: Path) -> tuple[dict[int, str], list[str]]:
    """Parse non_libserver_effects.tsv -> ({id: name}, format_errors)."""
    return parse_non_libserver_text(path.read_text(encoding="utf-8"), path.name)


def locate_libserver(dota_dir: Path) -> Path:
    """Resolve libserver.so from either `<dota 2 beta>/game/dota` or `<dota 2 beta>`."""
    candidates = [
        dota_dir / "bin" / "linuxsteamrt64" / "libserver.so",
        dota_dir / "game" / "dota" / "bin" / "linuxsteamrt64" / "libserver.so",
        dota_dir / "libserver.so",
    ]
    for cand in candidates:
        if cand.is_file():
            return cand
    raise FileNotFoundError(
        f"libserver.so not found under {dota_dir} "
        "(expected bin/linuxsteamrt64/libserver.so or game/dota/bin/linuxsteamrt64/libserver.so)"
    )


def detect_build(dota_dir: Path) -> str:
    """Read ClientVersion from steam.inf beside libserver.so, or fall back to '0'."""
    for cand in (dota_dir / "steam.inf", dota_dir / "game" / "dota" / "steam.inf"):
        if cand.is_file():
            for line in cand.read_text(encoding="utf-8", errors="ignore").splitlines():
                if line.startswith("ClientVersion="):
                    ver = line.split("=", 1)[1].strip()
                    if BUILD_RE.match(ver):
                        return ver
    return "0"


def extract_libserver_modifiers(libserver_path: Path) -> set[str]:
    """Scan binary for ASCII `modifier_[a-z0-9_]+` identifiers."""
    data = libserver_path.read_bytes()
    return {m.decode("ascii") for m in MODIFIER_BYTES_RE.findall(data)}


def format_verified(entries: dict[str, str]) -> str:
    lines = [
        "# Live EffectId names from crates/dotaoss_proto/registry/ids.txt verified present",
        "# in Dota 7.42a libserver.so (modifier_name<TAB>client_build).",
        "# Only registered DotaOSS effect names are stored here; raw binary dumps are forbidden.",
        "# Refresh on a machine with Dota installed via:",
        "#   python3 tools/check_effect_modifiers.py --dota-dir <game/dota> --update",
    ]
    for name in sorted(entries):
        lines.append(f"{name}\t{entries[name]}")
    return "\n".join(lines) + "\n"


def format_non_libserver(entries: dict[int, str]) -> str:
    lines = [
        "# Shrink-only baseline of legacy live EffectId names in ids.txt NOT present in",
        "# Dota 7.42a libserver.so (id<TAB>effect_name). New invented modifier_* names are",
        "# forbidden; shrink after retiring/renaming entries via:",
        "#   python3 tools/check_effect_modifiers.py --shrink",
    ]
    for eid in sorted(entries):
        lines.append(f"{eid}\t{entries[eid]}")
    return "\n".join(lines) + "\n"


def check(
    ids_path: Path = IDS_PATH,
    verified_path: Path = VERIFIED_PATH,
    non_libserver_path: Path = NON_LIBSERVER_PATH,
    dota_dir: Path | None = None,
    *,
    repo_root: Path = ROOT,
    base_verified_path: Path | None = None,
    base_non_libserver_path: Path | None = None,
    enforce_base: bool | None = None,
    bootstrap_verified_pin: tuple[int, str] | None = None,
    bootstrap_non_libserver_pin: tuple[int, str] | None = None,
    git_ref: str | None = None,
) -> tuple[list[str], dict[str, int]]:
    errors: list[str] = []
    live_effects = parse_live_effects(ids_path)
    live_by_id = dict(live_effects)
    live_names = {name for _, name in live_effects}

    verified, v_errs = parse_verified(verified_path)
    non_lib, n_errs = parse_non_libserver(non_libserver_path)
    errors.extend(v_errs)
    errors.extend(n_errs)

    should_check_base = (
        enforce_base
        if enforce_base is not None
        else (
            (
                verified_path.resolve() == VERIFIED_PATH.resolve()
                and non_libserver_path.resolve() == NON_LIBSERVER_PATH.resolve()
            )
            or base_verified_path is not None
            or base_non_libserver_path is not None
            or bootstrap_verified_pin is not None
            or bootstrap_non_libserver_pin is not None
            or git_ref is not None
            or (repo_root / ".git").exists()
        )
    )

    if should_check_base:
        # 1. non_libserver_effects.tsv MUST strictly be a subset of reviewed base (even in live mode!).
        base_non_text, _ = baseline_guard.load_reviewed_base(
            repo_root,
            NON_LIBSERVER_REL,
            base_file=base_non_libserver_path,
            base_file_env="DOTAOSS_NON_LIBSERVER_BASE_FILE",
            git_ref=git_ref,
        )
        if base_non_text is not None:
            base_non, bn_errs = parse_non_libserver_text(base_non_text, "reviewed base")
            errors.extend(bn_errs)
            for eid, name in sorted(non_lib.items()):
                if base_non.get(eid) != name:
                    errors.append(
                        f"{non_libserver_path.name}: entry ({eid}, {name!r}) is not in the reviewed base; "
                        "adding or swapping non-libserver effects is forbidden"
                    )
        else:
            pin_count, pin_sha = (
                bootstrap_non_libserver_pin
                if bootstrap_non_libserver_pin is not None
                else (BOOTSTRAP_NON_LIBSERVER_COUNT, BOOTSTRAP_NON_LIBSERVER_SHA256)
            )
            err = baseline_guard.verify_bootstrap_pin(
                [f"{eid}\t{name}" for eid, name in non_lib.items()],
                expected_count=pin_count,
                expected_sha256=pin_sha,
                label=non_libserver_path.name,
                approve_env="DOTAOSS_EFFECTS_APPROVE_BOOTSTRAP",
                base_file_env="DOTAOSS_NON_LIBSERVER_BASE_FILE",
            )
            if err:
                errors.append(err)

        # 2. verified_effect_modifiers.tsv: in offline mode (no live libserver.so), reject any
        #    entry not present in the reviewed base (or bootstrap pin).
        if dota_dir is None:
            base_ver_text, _ = baseline_guard.load_reviewed_base(
                repo_root,
                VERIFIED_REL,
                base_file=base_verified_path,
                base_file_env="DOTAOSS_VERIFIED_EFFECTS_BASE_FILE",
                git_ref=git_ref,
            )
            if base_ver_text is not None:
                base_ver, bv_errs = parse_verified_text(base_ver_text, "reviewed base")
                errors.extend(bv_errs)
                for name in sorted(set(verified) - set(base_ver)):
                    errors.append(
                        f"{verified_path.name}: entry {name!r} is not in the reviewed base and cannot "
                        "be trusted offline; verify live against libserver.so with --dota-dir <game/dota>"
                    )
            else:
                pin_count, pin_sha = (
                    bootstrap_verified_pin
                    if bootstrap_verified_pin is not None
                    else (BOOTSTRAP_VERIFIED_COUNT, BOOTSTRAP_VERIFIED_SHA256)
                )
                err = baseline_guard.verify_bootstrap_pin(
                    verified.keys(),
                    expected_count=pin_count,
                    expected_sha256=pin_sha,
                    label=verified_path.name,
                    approve_env="DOTAOSS_EFFECTS_APPROVE_BOOTSTRAP",
                    base_file_env="DOTAOSS_VERIFIED_EFFECTS_BASE_FILE",
                )
                if err:
                    errors.append(err)

    non_lib_names = set(non_lib.values())
    overlap = sorted(set(verified) & non_lib_names)
    for name in overlap:
        errors.append(
            f"effect {name!r} appears in both {verified_path.name} and {non_libserver_path.name}"
        )

    # Shrink-only ratchet on non_libserver_effects.tsv: every entry must still match a live row.
    for eid, name in sorted(non_lib.items()):
        live_name = live_by_id.get(eid)
        if live_name != name:
            errors.append(
                f"stale {non_libserver_path.name} entry ({eid}, {name!r}): "
                f"ids.txt now has {live_name!r}; shrink with --shrink"
            )

    # Every verified entry must correspond to a live registered effect (no unused string dump).
    for name in sorted(verified):
        if name not in live_names:
            errors.append(
                f"unused {verified_path.name} entry {name!r} is not a live effect in ids.txt; "
                "remove unused entries so only registered DotaOSS names are kept"
            )

    bota_count = 0
    for eid, name in live_effects:
        if BOTA_NAME_RE.match(name):
            bota_count += 1
            if name in verified or name in non_lib_names:
                errors.append(f"engine-own {name!r} should not appear in modifier manifests")
            continue
        if name in verified:
            continue
        if non_lib.get(eid) == name:
            continue
        errors.append(
            f"unverified live effect ({eid}, {name!r}): not in {verified_path.name}, "
            f"not in {non_libserver_path.name}, and not an engine-own `bota_*` effect; "
            "verify against libserver.so with --dota-dir <game/dota> --update"
        )

    # Online cross-check against real libserver.so when supplied.
    if dota_dir is not None:
        libserver = locate_libserver(dota_dir)
        lib_mods = extract_libserver_modifiers(libserver)
        for name in sorted(verified):
            if name not in lib_mods:
                errors.append(
                    f"{verified_path.name} claims {name!r} exists in libserver.so, "
                    "but it was NOT found in libserver.so"
                )
        for eid, name in sorted(non_lib.items()):
            if name in lib_mods:
                errors.append(
                    f"{non_libserver_path.name} lists ({eid}, {name!r}), "
                    "but it DOES exist in libserver.so; promote it to verified_effect_modifiers.tsv"
                )

    stats = {
        "live": len(live_effects),
        "verified": len(verified),
        "non_libserver": len(non_lib),
        "bota": bota_count,
    }
    return errors, stats


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--dota-dir",
        type=Path,
        default=None,
        help="Path to Dota game/dota (or dota 2 beta) directory containing libserver.so (or set DOTA_DIR).",
    )
    parser.add_argument(
        "--update",
        action="store_true",
        help="Refresh tools/verified_effect_modifiers.tsv from live libserver.so (requires --dota-dir or DOTA_DIR).",
    )
    parser.add_argument(
        "--shrink",
        action="store_true",
        help="Drop retired/renamed entries from tools/non_libserver_effects.tsv (shrink-only).",
    )
    parser.add_argument(
        "--bootstrap-baseline",
        action="store_true",
        help="Initial bootstrap of both manifests from live libserver.so (only when baseline does not exist).",
    )
    args = parser.parse_args(argv)

    env_dir = os.environ.get("DOTA_DIR") or os.environ.get("DOTAOSS_DOTA_PATH")
    dota_dir = args.dota_dir
    if dota_dir is None and env_dir:
        cand = Path(env_dir)
        try:
            locate_libserver(cand)
            dota_dir = cand
        except FileNotFoundError:
            dota_dir = None

    if args.bootstrap_baseline:
        if dota_dir is None:
            print("check_effect_modifiers: --bootstrap-baseline requires --dota-dir or DOTA_DIR", file=sys.stderr)
            return 2
        if NON_LIBSERVER_PATH.exists():
            print("check_effect_modifiers: baseline already exists; refusing to overwrite", file=sys.stderr)
            return 2
        libserver = locate_libserver(dota_dir)
        build = detect_build(dota_dir)
        lib_mods = extract_libserver_modifiers(libserver)
        live = parse_live_effects(IDS_PATH)
        verified: dict[str, str] = {}
        non_lib: dict[int, str] = {}
        for eid, name in live:
            if BOTA_NAME_RE.match(name):
                continue
            if name in lib_mods:
                verified[name] = build
            else:
                non_lib[eid] = name
        VERIFIED_PATH.write_text(format_verified(verified), encoding="utf-8")
        NON_LIBSERVER_PATH.write_text(format_non_libserver(non_lib), encoding="utf-8")
        print(
            f"check_effect_modifiers: bootstrapped {len(verified)} verified (build {build}), "
            f"{len(non_lib)} non-libserver baseline"
        )
        return 0

    if args.update:
        if dota_dir is None:
            print("check_effect_modifiers: --update requires --dota-dir or DOTA_DIR", file=sys.stderr)
            return 2
        libserver = locate_libserver(dota_dir)
        build = detect_build(dota_dir)
        lib_mods = extract_libserver_modifiers(libserver)
        live = parse_live_effects(IDS_PATH)
        existing_verified, v_errs = parse_verified(VERIFIED_PATH)
        if v_errs:
            for e in v_errs:
                print(f"check_effect_modifiers: {e}", file=sys.stderr)
            return 1
        updated: dict[str, str] = {}
        for _, name in live:
            if BOTA_NAME_RE.match(name):
                continue
            if name in lib_mods:
                updated[name] = existing_verified.get(name, build)
        VERIFIED_PATH.write_text(format_verified(updated), encoding="utf-8")
        print(f"check_effect_modifiers: updated {VERIFIED_PATH.name} ({len(updated)} entries)")

    if args.shrink:
        live_by_id = dict(parse_live_effects(IDS_PATH))
        non_lib, n_errs = parse_non_libserver(NON_LIBSERVER_PATH)
        if n_errs:
            for e in n_errs:
                print(f"check_effect_modifiers: {e}", file=sys.stderr)
            return 1
        kept = {eid: name for eid, name in non_lib.items() if live_by_id.get(eid) == name}
        NON_LIBSERVER_PATH.write_text(format_non_libserver(kept), encoding="utf-8")
        print(
            f"check_effect_modifiers: shrunk {NON_LIBSERVER_PATH.name} "
            f"({len(non_lib)} -> {len(kept)})"
        )

    errors, stats = check(dota_dir=dota_dir, enforce_base=True)
    if errors:
        for err in errors:
            print(f"check_effect_modifiers: {err}", file=sys.stderr)
        return 1

    mode = f"live libserver.so verified" if dota_dir is not None else "manifest verified"
    print(
        f"check_effect_modifiers: ok ({mode}; {stats['verified']} verified, "
        f"{stats['non_libserver']} non-libserver baseline, {stats['bota']} bota_*)"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
