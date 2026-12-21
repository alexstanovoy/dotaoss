#!/usr/bin/env python3
"""Fetch pinned Workshop bot packs, diff per-tick world/orders tapes, and bisect determinism regressions.

Subcommands:
    fetch      Clone/checkout pinned public Git Workshop bot packs into immutable <name>@<commit> dirs.
    diff-tape  Compare two DWTAPE01 tapes and report exact first divergent world & orders ticks.
    bisect     Binary-search first-parent commits in good..bad in a detached temporary git worktree,
               skip unbuildable commits, find exact first divergent tick T, and dump ticks T-1 and T.
"""

from __future__ import annotations

import argparse
import errno
import hashlib
import json
import os
import re
import shlex
import shutil
import struct
import subprocess
import sys
import tempfile
from collections.abc import Callable
from dataclasses import dataclass
from pathlib import Path

PIN_SCHEMA_VERSION = 1
PACK_DIGEST_DOMAIN = b"dotaoss-workshop-pack-sha256/v1\n"
CACHE_MARKER_FILE = ".dotaoss-workshop-cache-v1"

TAPE_MAGIC = b"DWTAPE01"
TAPE_VERSION = 1
TAPE_HEADER_STRUCT = struct.Struct("<8sIIQQQ")
TAPE_ENTRY_STRUCT = struct.Struct("<QQ")

FNV_OFFSET = 0xCBF29CE484222325
FNV_PRIME = 0x00000100000001B3
MASK64 = (1 << 64) - 1

MAX_ENTRIES = 16384
MAX_DEPTH = 16
DEFAULT_GIT_TIMEOUT_SECS = 300
DEFAULT_TEST_TIMEOUT_SECS = 900

COMMIT_RE = re.compile(r"[0-9a-f]{40}")
PACK_NAME_RE = re.compile(r"[A-Za-z0-9][A-Za-z0-9._-]{0,63}")
HTTPS_REPO_RE = re.compile(r"https://[A-Za-z0-9._~:/?#\[\]@!$&'()*+,;=%-]+")
FILE_REPO_RE = re.compile(r"file:///[A-Za-z0-9._~/+-]+")

GIT_HARDENING_ARGS = (
    "-c",
    "core.hooksPath=/dev/null",
    "-c",
    "core.fsmonitor=false",
    "-c",
    "core.autocrlf=false",
    "-c",
    "core.eol=lf",
)

GIT_SAFE_PROTOCOL_ARGS = (
    "-c",
    "protocol.allow=never",
    "-c",
    "protocol.https.allow=always",
    "-c",
    "protocol.file.allow=always",
)


class WorkshopError(RuntimeError):
    """Specific, actionable failure from workshop determinism tooling."""


@dataclass(frozen=True)
class PackSpec:
    side: str
    name: str
    repo: str
    commit: str
    subdir: str
    lua_file_count: int
    content_digest: str


@dataclass(frozen=True)
class Tape:
    version: int
    final_world_hash: int
    final_orders_hash: int
    entries: list[tuple[int, int]]  # (world_hash, orders_hash) per tick


@dataclass(frozen=True)
class TapeDiff:
    first_tick: int | None
    first_orders_tick: int | None
    ref_len: int
    cur_len: int
    prev_hash: int | None
    ref_hash: int | None
    cur_hash: int | None
    ref_final: int | None
    cur_final: int | None


def repo_root(start: Path | None = None) -> Path:
    cwd = (start or Path.cwd()).resolve()
    res = run_git(["rev-parse", "--show-toplevel"], cwd=cwd, check=False)
    if res.returncode != 0:
        raise WorkshopError(f"not inside a git repository ({cwd}): {res.stderr.strip()}")
    return Path(res.stdout.strip()).resolve()


def default_pin_path(root: Path | None = None) -> Path:
    override = os.environ.get("DOTAOSS_WORKSHOP_PIN_FILE")
    if override:
        return Path(override).resolve()
    base = root.resolve() if root is not None else repo_root()
    return (base / "tools" / "workshop_determinism_pin.json").resolve()


def default_cache_dir() -> Path:
    override = os.environ.get("DOTAOSS_WORKSHOP_CACHE_DIR")
    if override:
        return Path(override).resolve()
    xdg = os.environ.get("XDG_CACHE_HOME")
    base = Path(xdg) if xdg else Path.home() / ".cache"
    return (base / "dotaoss" / "workshop-bots").resolve()


def _reject_duplicate_json_keys(pairs: list[tuple[str, object]]) -> dict[str, object]:
    out: dict[str, object] = {}
    for key, value in pairs:
        if key in out:
            raise WorkshopError(f"duplicate JSON key {key!r}")
        out[key] = value
    return out


def load_pin(pin_path: Path) -> dict:
    resolved = pin_path.resolve()
    try:
        raw = resolved.read_text(encoding="utf-8")
    except OSError as exc:
        raise WorkshopError(f"failed reading pin file {resolved}: {exc}") from exc
    try:
        doc = json.loads(raw, object_pairs_hook=_reject_duplicate_json_keys)
    except (json.JSONDecodeError, WorkshopError) as exc:
        raise WorkshopError(f"invalid JSON in pin file {resolved}: {exc}") from exc
    if not isinstance(doc, dict):
        raise WorkshopError(f"pin file {resolved} must contain a JSON object")
    version = doc.get("schema_version")
    if version != PIN_SCHEMA_VERSION:
        raise WorkshopError(
            f"unsupported pin schema_version {version!r} in {resolved}: expected {PIN_SCHEMA_VERSION}"
        )
    return doc


def validate_repo_url(repo: str, side: str) -> None:
    if not isinstance(repo, str) or not repo:
        raise WorkshopError(f"{side}.repo must be a non-empty string")
    if repo.startswith("-"):
        raise WorkshopError(f"{side}.repo must not start with '-': {repo!r}")
    if any(ch.isspace() or ord(ch) < 0x20 or ord(ch) == 0x7F for ch in repo):
        raise WorkshopError(f"{side}.repo must not contain whitespace or control characters: {repo!r}")
    if HTTPS_REPO_RE.fullmatch(repo):
        return
    if FILE_REPO_RE.fullmatch(repo):
        return
    if repo.startswith("/") and ".." not in Path(repo).parts:
        return
    raise WorkshopError(
        f"{side}.repo uses a disallowed scheme or path (expected https://..., file:///..., or absolute local path): {repo!r}"
    )


def parse_pack_spec(doc: dict, side: str) -> PackSpec:
    raw = doc.get(side)
    if not isinstance(raw, dict):
        raise WorkshopError(f"pin JSON missing object for {side!r}")
    name = raw.get("name")
    repo = raw.get("repo")
    commit = raw.get("commit")
    subdir = raw.get("subdir", "")
    lua_file_count = raw.get("lua_file_count", 0)
    content_digest = raw.get("content_digest", "")
    if not isinstance(name, str) or not PACK_NAME_RE.fullmatch(name):
        raise WorkshopError(f"{side}.name must match {PACK_NAME_RE.pattern}, got {name!r}")
    validate_repo_url(repo, side)
    if not isinstance(commit, str) or not COMMIT_RE.fullmatch(commit):
        raise WorkshopError(f"{side}.commit must be a 40-char lowercase hex SHA, got {commit!r}")
    if not isinstance(subdir, str):
        raise WorkshopError(f"{side}.subdir must be a string")
    if subdir:
        if any(ch in ("\x00", "\n", "\r") for ch in subdir):
            raise WorkshopError(f"{side}.subdir contains invalid control characters")
        rel = Path(subdir)
        if rel.is_absolute() or ".." in rel.parts:
            raise WorkshopError(f"{side}.subdir must be a safe relative path, got {subdir!r}")
    if not isinstance(lua_file_count, int) or isinstance(lua_file_count, bool) or lua_file_count < 0:
        raise WorkshopError(f"{side}.lua_file_count must be a non-negative int")
    if not isinstance(content_digest, str):
        raise WorkshopError(f"{side}.content_digest must be a string")
    return PackSpec(
        side=side,
        name=name,
        repo=repo,
        commit=commit,
        subdir=subdir,
        lua_file_count=lua_file_count,
        content_digest=content_digest,
    )


def compute_pack_digest(root: Path) -> tuple[int, str]:
    """Compute canonical SHA-256 content digest matching workshop_determinism.rs and native/files.rs."""
    if not root.is_dir() or root.is_symlink():
        raise WorkshopError(f"pack directory is missing or invalid: {root}")
    lua_files: list[tuple[str, bytes]] = []
    entries_seen = 0

    def walk(directory_bytes: bytes, prefix: str, depth: int) -> None:
        nonlocal entries_seen
        if depth > MAX_DEPTH:
            raise WorkshopError(f"pack directory depth limit ({MAX_DEPTH}) exceeded at {prefix!r}")
        with os.scandir(directory_bytes) as it:
            for entry in it:
                entries_seen += 1
                if entries_seen > MAX_ENTRIES:
                    raise WorkshopError(f"pack directory entry limit ({MAX_ENTRIES}) exceeded")
                try:
                    name = entry.name.decode("utf-8")
                except UnicodeDecodeError:
                    continue
                if name.startswith("."):
                    continue
                rel = f"{prefix}/{name}" if prefix else name
                if entry.is_symlink():
                    raise WorkshopError(f"symbolic link forbidden in bot pack: {rel}")
                if entry.is_dir(follow_symlinks=False):
                    walk(entry.path, rel, depth + 1)
                elif entry.is_file(follow_symlinks=False) and name.endswith(".lua"):
                    lua_files.append((rel, entry.path))

    walk(os.fsencode(root), "", 0)
    lua_files.sort(key=lambda item: item[0])

    hasher = hashlib.sha256()
    hasher.update(PACK_DIGEST_DOMAIN)
    for rel, full_bytes in lua_files:
        rel_bytes = rel.encode("utf-8")
        with open(full_bytes, "rb") as fh:
            data = fh.read()
        hasher.update(struct.pack("<Q", len(rel_bytes)))
        hasher.update(rel_bytes)
        hasher.update(struct.pack("<Q", len(data)))
        hasher.update(data)
    hasher.update(struct.pack("<Q", len(lua_files)))
    return len(lua_files), f"sha256:{hasher.hexdigest()}"


def run_git(
    args: list[str],
    cwd: Path | None = None,
    *,
    check: bool = True,
    timeout: int = DEFAULT_GIT_TIMEOUT_SECS,
    restrict_protocols: bool = False,
) -> subprocess.CompletedProcess[str]:
    env = os.environ.copy()
    env["GIT_TERMINAL_PROMPT"] = "0"
    cmd = ["git", *GIT_HARDENING_ARGS]
    if restrict_protocols:
        cmd.extend(GIT_SAFE_PROTOCOL_ARGS)
    cmd.extend(args)
    try:
        proc = subprocess.run(
            cmd,
            cwd=cwd,
            env=env,
            capture_output=True,
            text=True,
            check=False,
            timeout=timeout,
        )
    except subprocess.TimeoutExpired as exc:
        raise WorkshopError(f"git {' '.join(args)} timed out after {timeout}s") from exc
    if check and proc.returncode != 0:
        detail = proc.stderr.strip() or proc.stdout.strip()
        if restrict_protocols and "transport 'ssh' not allowed" in detail:
            detail += (
                " (hint: a global git url.*.insteadOf rule likely rewrote https:// to ssh://; "
                "use --git-cache / DOTAOSS_WORKSHOP_GIT_CACHE or disable insteadOf)"
            )
        raise WorkshopError(f"git {' '.join(args)} failed (rc={proc.returncode}): {detail}")
    return proc


def resolve_clone_source(spec: PackSpec, git_cache: Path | None) -> str:
    if git_cache is not None:
        resolved_cache = git_cache.resolve()
        for candidate in (resolved_cache / spec.name, resolved_cache / f"{spec.name}.git"):
            if candidate.exists():
                return str(candidate.resolve())
        raise WorkshopError(
            f"DOTAOSS_WORKSHOP_GIT_CACHE ({resolved_cache}) does not contain mirror for {spec.name!r}"
        )
    validate_repo_url(spec.repo, spec.side)
    return spec.repo


def has_commit(repo_dir: Path, commit: str) -> bool:
    proc = run_git(["cat-file", "-e", f"{commit}^{{commit}}"], cwd=repo_dir, check=False)
    return proc.returncode == 0


def resolve_safe_pack_subdir(dest: Path, spec: PackSpec) -> Path:
    dest_real = dest.resolve()
    current = dest
    if spec.subdir:
        for part in Path(spec.subdir).parts:
            current = current / part
            if current.is_symlink():
                raise WorkshopError(
                    f"symbolic link component forbidden in {spec.side}.subdir ({spec.subdir!r}): {current}"
                )
    if not current.is_dir():
        raise WorkshopError(
            f"pinned subdir {spec.subdir!r} missing in {dest} at commit {spec.commit}"
        )
    resolved = current.resolve()
    if not resolved.is_relative_to(dest_real):
        raise WorkshopError(
            f"pinned subdir {spec.subdir!r} resolves outside checkout root {dest_real}: {resolved}"
        )
    return resolved


def verify_managed_checkout(dest: Path, spec: PackSpec, verify_digest: bool) -> Path:
    marker = dest / CACHE_MARKER_FILE
    if not marker.is_file():
        raise WorkshopError(
            f"refusing to use unmanaged directory {dest} (missing ownership marker {CACHE_MARKER_FILE})"
        )
    if not (dest / ".git").exists():
        raise WorkshopError(f"managed cache directory {dest} is missing .git metadata")
    actual_head = run_git(["rev-parse", "HEAD"], cwd=dest).stdout.strip()
    if actual_head != spec.commit:
        raise WorkshopError(
            f"immutable cache checkout {dest} has wrong HEAD {actual_head} (expected {spec.commit}); "
            "remove it manually to re-fetch"
        )
    status_lines = [
        line
        for line in run_git(
            ["--no-optional-locks", "status", "--porcelain", "--ignored"], cwd=dest
        ).stdout.splitlines()
        if line != f"!! {CACHE_MARKER_FILE}"
    ]
    if status_lines:
        dirty = "\n".join(status_lines)
        raise WorkshopError(
            f"immutable cache checkout {dest} has unexpected local modifications or ignored files; "
            f"refusing to mutate in place (remove {dest} manually to re-fetch):\n{dirty[:400]}"
        )
    pack_dir = resolve_safe_pack_subdir(dest, spec)
    if verify_digest and spec.content_digest:
        count, digest = compute_pack_digest(pack_dir)
        if count != spec.lua_file_count or digest != spec.content_digest:
            raise WorkshopError(
                f"{spec.side} pack {spec.name!r} digest mismatch at commit {spec.commit}: "
                f"expected {spec.lua_file_count} files / {spec.content_digest}, "
                f"got {count} files / {digest} "
                "(hint: check git line-ending/filter config such as core.autocrlf or clean/smudge filters, "
                f"or remove {dest} to re-fetch)"
            )
    return pack_dir


def ensure_pack_checked_out(
    spec: PackSpec,
    cache_dir: Path,
    git_cache: Path | None = None,
    verify_digest: bool = True,
) -> Path:
    """Ensure `spec` exists in immutable `<cache_dir>/<name>@<commit>` without mutating existing dirs."""
    resolved_cache_dir = cache_dir.resolve()
    resolved_cache_dir.mkdir(parents=True, exist_ok=True)
    dest = resolved_cache_dir / f"{spec.name}@{spec.commit}"

    if dest.exists() or dest.is_symlink():
        if dest.is_symlink():
            raise WorkshopError(f"refusing to use symlink cache entry {dest}")
        return verify_managed_checkout(dest, spec, verify_digest)

    source = resolve_clone_source(spec, git_cache)
    staging = Path(tempfile.mkdtemp(prefix=f".{spec.name}-stage-", dir=resolved_cache_dir))
    try:
        clone_target = staging / "repo"
        run_git(
            ["clone", "--no-tags", "--", source, str(clone_target)],
            restrict_protocols=True,
        )
        if not has_commit(clone_target, spec.commit):
            run_git(
                ["fetch", "--no-tags", "--depth", "1", "--", source, spec.commit],
                cwd=clone_target,
                restrict_protocols=True,
            )
        if not has_commit(clone_target, spec.commit):
            raise WorkshopError(
                f"pinned commit {spec.commit} for {spec.name!r} not found in {source}"
            )
        run_git(["checkout", "--detach", "--force", spec.commit], cwd=clone_target)
        run_git(["clean", "-ffdx"], cwd=clone_target)
        (clone_target / CACHE_MARKER_FILE).write_text(f"{spec.name}@{spec.commit}\n", encoding="utf-8")
        exclude_file = clone_target / ".git" / "info" / "exclude"
        exclude_file.parent.mkdir(parents=True, exist_ok=True)
        with exclude_file.open("a", encoding="utf-8") as fh:
            fh.write(f"\n/{CACHE_MARKER_FILE}\n")
        # Verify staging checkout completely before publishing atomically.
        verify_managed_checkout(clone_target, spec, verify_digest)
        try:
            os.rename(clone_target, dest)
        except OSError as exc:
            if exc.errno not in (errno.EEXIST, errno.ENOTEMPTY):
                raise WorkshopError(f"failed publishing cache checkout {dest}: {exc}") from exc
    finally:
        if staging.exists():
            shutil.rmtree(staging, ignore_errors=True)

    return verify_managed_checkout(dest, spec, verify_digest)


def fetch_packs(
    pin_path: Path,
    cache_dir: Path,
    git_cache: Path | None = None,
    verify_digest: bool = True,
) -> tuple[Path, Path]:
    doc = load_pin(pin_path)
    rad_spec = parse_pack_spec(doc, "radiant")
    dire_spec = parse_pack_spec(doc, "dire")
    rad_dir = ensure_pack_checked_out(rad_spec, cache_dir, git_cache, verify_digest=verify_digest)
    dire_dir = ensure_pack_checked_out(dire_spec, cache_dir, git_cache, verify_digest=verify_digest)
    return rad_dir.resolve(), dire_dir.resolve()


# ---------------------------------------------------------------------------
# DWTAPE01 binary tape (header + checksum + interleaved (world, orders) hashes)
# ---------------------------------------------------------------------------

def fnv1a_64(data: bytes) -> int:
    h = FNV_OFFSET
    for b in data:
        h ^= b
        h = (h * FNV_PRIME) & MASK64
    return h


def write_tape(path: Path, entries: list[tuple[int, int]]) -> None:
    resolved = path.resolve()
    resolved.parent.mkdir(parents=True, exist_ok=True)
    body = bytearray(len(entries) * TAPE_ENTRY_STRUCT.size)
    for idx, (world_h, orders_h) in enumerate(entries):
        TAPE_ENTRY_STRUCT.pack_into(body, idx * TAPE_ENTRY_STRUCT.size, world_h, orders_h)
    final_world = entries[-1][0] if entries else 0
    final_orders = entries[-1][1] if entries else 0
    checksum = fnv1a_64(bytes(body))
    header = TAPE_HEADER_STRUCT.pack(
        TAPE_MAGIC,
        TAPE_VERSION,
        len(entries),
        final_world,
        final_orders,
        checksum,
    )
    fd, tmp_name = tempfile.mkstemp(prefix=f".{resolved.name}.tmp.", dir=resolved.parent)
    try:
        with os.fdopen(fd, "wb") as fh:
            fh.write(header)
            fh.write(body)
        os.replace(tmp_name, resolved)
    except Exception:
        if os.path.exists(tmp_name):
            os.unlink(tmp_name)
        raise


def read_tape(path: Path) -> Tape:
    resolved = path.resolve()
    try:
        raw = resolved.read_bytes()
    except OSError as exc:
        raise WorkshopError(f"failed reading tape {resolved}: {exc}") from exc
    if len(raw) < TAPE_HEADER_STRUCT.size:
        raise WorkshopError(
            f"corrupt tape {resolved}: size {len(raw)} bytes is smaller than {TAPE_HEADER_STRUCT.size}-byte header"
        )
    magic, version, count, final_world, final_orders, checksum = TAPE_HEADER_STRUCT.unpack_from(raw, 0)
    if magic != TAPE_MAGIC:
        raise WorkshopError(f"corrupt tape {resolved}: invalid magic {magic!r} (expected {TAPE_MAGIC!r})")
    if version != TAPE_VERSION:
        raise WorkshopError(
            f"unsupported tape version {version} in {resolved} (expected {TAPE_VERSION})"
        )
    body = raw[TAPE_HEADER_STRUCT.size :]
    expected_body_len = count * TAPE_ENTRY_STRUCT.size
    if len(body) != expected_body_len:
        raise WorkshopError(
            f"corrupt tape {resolved}: body length {len(body)} != expected {expected_body_len} for {count} entries"
        )
    actual_checksum = fnv1a_64(body)
    if actual_checksum != checksum:
        raise WorkshopError(
            f"corrupt tape {resolved}: body checksum mismatch (header=0x{checksum:016x}, actual=0x{actual_checksum:016x})"
        )
    entries = list(TAPE_ENTRY_STRUCT.iter_unpack(body))
    if entries and (entries[-1][0] != final_world or entries[-1][1] != final_orders):
        raise WorkshopError(f"corrupt tape {resolved}: header final hashes disagree with final entry")
    return Tape(
        version=version,
        final_world_hash=final_world,
        final_orders_hash=final_orders,
        entries=entries,
    )


def diff_tapes(ref_entries: list[tuple[int, int]], cur_entries: list[tuple[int, int]]) -> TapeDiff:
    common = min(len(ref_entries), len(cur_entries))
    first_world: int | None = None
    first_orders: int | None = None
    for tick in range(common):
        if first_world is None and ref_entries[tick][0] != cur_entries[tick][0]:
            first_world = tick
        if first_orders is None and ref_entries[tick][1] != cur_entries[tick][1]:
            first_orders = tick
        if first_world is not None and first_orders is not None:
            break
    if len(ref_entries) != len(cur_entries):
        if first_world is None:
            first_world = common
        if first_orders is None:
            first_orders = common

    prev_hash = ref_entries[first_world - 1][0] if (first_world is not None and first_world > 0) else None
    ref_h = ref_entries[first_world][0] if (first_world is not None and first_world < len(ref_entries)) else None
    cur_h = cur_entries[first_world][0] if (first_world is not None and first_world < len(cur_entries)) else None
    return TapeDiff(
        first_tick=first_world,
        first_orders_tick=first_orders,
        ref_len=len(ref_entries),
        cur_len=len(cur_entries),
        prev_hash=prev_hash,
        ref_hash=ref_h,
        cur_hash=cur_h,
        ref_final=ref_entries[-1][0] if ref_entries else None,
        cur_final=cur_entries[-1][0] if cur_entries else None,
    )


def fmt_hex(value: int | None) -> str:
    return "<eof>" if value is None else f"0x{value:016x}"


def format_tape_diff(diff: TapeDiff) -> str:
    if diff.first_tick is None and diff.first_orders_tick is None:
        return (
            f"IDENTICAL ({diff.ref_len} entries, final_tick={max(diff.ref_len - 1, 0)}, "
            f"final_world_hash={fmt_hex(diff.ref_final)})"
        )
    lines: list[str] = []
    if diff.first_tick is None:
        lines.append(
            f"WORLD HASHES IDENTICAL ({diff.ref_len} entries), "
            f"BUT orders_hash DIVERGED AT T_orders = {diff.first_orders_tick}"
        )
        return "\n".join(lines)
    lines.append(f"EXACT FIRST DIVERGENT TICK: T = {diff.first_tick}")
    if diff.first_tick > 0:
        lines.append(
            f"  tick T-1 ({diff.first_tick - 1}): "
            f"ref={fmt_hex(diff.prev_hash)} cur={fmt_hex(diff.prev_hash)} (MATCHED)"
        )
    lines.append(
        f"  tick T   ({diff.first_tick}): "
        f"ref={fmt_hex(diff.ref_hash)} cur={fmt_hex(diff.cur_hash)} (DIVERGED)"
    )
    if diff.first_orders_tick is None:
        lines.append("  orders_hash: IDENTICAL across all ticks (simulation diverged on identical orders)")
    elif diff.first_orders_tick <= diff.first_tick:
        lines.append(
            f"  orders_hash: DIVERGED AT OR BEFORE T (first orders_hash mismatch at tick {diff.first_orders_tick})"
        )
    else:
        lines.append(
            f"  orders_hash: MATCHED through T (first orders_hash mismatch later at tick {diff.first_orders_tick})"
        )
    lines.append(
        f"  tape lengths: ref={diff.ref_len} cur={diff.cur_len} | "
        f"final_world_hash: {fmt_hex(diff.ref_final)} -> {fmt_hex(diff.cur_final)}"
    )
    return "\n".join(lines)


# ---------------------------------------------------------------------------
# Binary search over first-parent commits (with skip support) & worktree bisect
# ---------------------------------------------------------------------------

def binary_search_first_bad(
    commits: list[str],
    probe: Callable[[str], str],
) -> tuple[str, str, list[str]]:
    """Binary-search commits = [good, ..., bad] where probe(sha) returns 'good', 'bad', or 'skip'.

    Returns (last_good, first_bad, skipped_between) where every commit strictly between
    last_good and first_bad (if any) returned 'skip'.
    """
    if len(commits) < 2:
        raise WorkshopError("need at least 2 commits ([good, ..., bad]) to bisect")
    lo = 0
    hi = len(commits) - 1
    skipped_indices: set[int] = set()

    while lo + 1 < hi:
        mid = (lo + hi) // 2
        candidate: int | None = None
        # Choose mid or the nearest unskipped index strictly inside (lo, hi).
        max_offset = max(mid - lo, hi - mid)
        for offset in range(max_offset):
            for idx in (mid + offset, mid - offset) if offset else (mid,):
                if lo < idx < hi and idx not in skipped_indices:
                    candidate = idx
                    break
            if candidate is not None:
                break
        if candidate is None:
            break
        verdict = probe(commits[candidate])
        if verdict == "good":
            lo = candidate
        elif verdict == "bad":
            hi = candidate
        elif verdict == "skip":
            skipped_indices.add(candidate)
        else:
            raise WorkshopError(f"invalid bisect probe verdict {verdict!r} for {commits[candidate]}")

    skipped_between = [commits[i] for i in range(lo + 1, hi)]
    return commits[lo], commits[hi], skipped_between


def detect_runner(explicit_runner: str | None, _root: Path) -> list[str]:
    """Use explicit --runner, else HEAVY env var (matching tools/build_pgo.sh), else run cargo directly."""
    raw = explicit_runner if explicit_runner is not None else os.environ.get("HEAVY")
    if raw is not None and raw.strip():
        return shlex.split(raw)
    return []


def run_workshop_in_worktree(
    worktree: Path,
    *,
    runner: list[str],
    profile: str,
    rad_dir: Path,
    dire_dir: Path,
    pin_path: Path,
    dump_tape: Path | None = None,
    dump_tick: int | None = None,
    stop_after_dump: bool = False,
    target_dir: Path | None = None,
    timeout: int = DEFAULT_TEST_TIMEOUT_SECS,
) -> subprocess.CompletedProcess[str]:
    env = os.environ.copy()
    env["DOTAOSS_WORKSHOP_PACK_RADIANT"] = str(rad_dir.resolve())
    env["DOTAOSS_WORKSHOP_PACK_DIRE"] = str(dire_dir.resolve())
    env["DOTAOSS_WORKSHOP_PIN_FILE"] = str(pin_path.resolve())
    env.pop("DOTAOSS_WORKSHOP_RECORD_PIN", None)
    env.pop("DOTAOSS_WORKSHOP_RECORD_TOKEN", None)
    env.pop("DOTAOSS_WORKSHOP_TAPE_FILE", None)
    env.pop("DOTAOSS_WORKSHOP_MAX_TICKS", None)
    if dump_tape is not None:
        env["DOTAOSS_WORKSHOP_DUMP_TAPE"] = str(dump_tape.resolve())
    else:
        env.pop("DOTAOSS_WORKSHOP_DUMP_TAPE", None)
    if dump_tick is not None:
        env["DOTAOSS_WORKSHOP_DUMP_TICK"] = str(dump_tick)
    else:
        env.pop("DOTAOSS_WORKSHOP_DUMP_TICK", None)
    if stop_after_dump:
        env["DOTAOSS_WORKSHOP_STOP_AFTER_DUMP"] = "1"
    else:
        env.pop("DOTAOSS_WORKSHOP_STOP_AFTER_DUMP", None)
    if target_dir is not None:
        env["CARGO_TARGET_DIR"] = str(target_dir.resolve())

    cmd = [
        *runner,
        "cargo",
        "test",
        "--profile",
        profile,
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
        raise WorkshopError(f"bisect test run timed out after {timeout}s in {worktree}") from exc


def commit_subject(root: Path, rev: str) -> str:
    return run_git(["show", "-s", "--format=%s", rev], cwd=root).stdout.strip()


def commit_range(root: Path, good_rev: str, bad_rev: str) -> list[str]:
    good_sha = run_git(["rev-parse", "--verify", f"{good_rev}^{{commit}}"], cwd=root).stdout.strip()
    bad_sha = run_git(["rev-parse", "--verify", f"{bad_rev}^{{commit}}"], cwd=root).stdout.strip()
    if good_sha == bad_sha:
        raise WorkshopError(f"good-rev and bad-rev resolve to the same commit {good_sha}")
    anc = run_git(["merge-base", "--is-ancestor", good_sha, bad_sha], cwd=root, check=False)
    if anc.returncode != 0:
        raise WorkshopError(
            f"good-rev {good_rev} ({good_sha[:12]}) is not an ancestor of bad-rev {bad_rev} ({bad_sha[:12]})"
        )
    rev_list = run_git(
        ["rev-list", "--reverse", "--first-parent", f"{good_sha}..{bad_sha}"],
        cwd=root,
    ).stdout.splitlines()
    if not rev_list:
        raise WorkshopError(
            f"no first-parent commits found in {good_rev}..{bad_rev} ({good_sha[:10]}..{bad_sha[:10]})"
        )
    if rev_list[-1] != bad_sha:
        raise WorkshopError(
            f"first-parent commit range did not terminate at bad-rev {bad_sha[:12]} (ended at {rev_list[-1][:12]})"
        )
    start_parent = run_git(["rev-parse", "--verify", f"{rev_list[0]}^1"], cwd=root, check=False)
    if start_parent.returncode != 0 or start_parent.stdout.strip() != good_sha:
        raise WorkshopError(
            f"good-rev {good_rev} ({good_sha[:12]}) is not on bad-rev {bad_rev} ({bad_sha[:12]})'s --first-parent chain"
        )
    return [good_sha, *rev_list]


@dataclass(frozen=True)
class CommitBisectOutcome:
    last_good: str
    first_bad: str
    skipped_between: list[str]
    last_good_tape: Tape
    first_bad_tape: Tape
    diff: TapeDiff


def checkout_worktree(wt: Path, sha: str) -> None:
    run_git(["checkout", "--detach", "--force", sha], cwd=wt)
    run_git(["clean", "-ffdx"], cwd=wt)


def _create_sibling_worktree_dir(root: Path, worktree_prefix: str) -> tuple[Path, Path | None]:
    """Create a temporary detached-worktree directory whose parent sees root's sibling path deps.

    Prefers placing the worktree directly in root.parent so relative workspace path dependencies
    (e.g. ../dotadem, ../heatel, ../radovid) resolve identically to root. Falls back to a temp dir
    with symlinks to sibling entries only when root.parent is not writable.
    """
    try:
        wt = Path(tempfile.mkdtemp(prefix=f".{worktree_prefix}-", dir=root.parent))
        return wt, None
    except OSError:
        scratch = Path(tempfile.mkdtemp(prefix=f"{worktree_prefix}-"))
        for entry in root.parent.iterdir():
            if entry.name == root.name:
                continue
            link = scratch / entry.name
            if not link.exists():
                os.symlink(str(entry.resolve()), str(link))
        wt = scratch / root.name
        return wt, scratch


def run_worktree_commit_bisect(
    *,
    root: Path,
    commits: list[str],
    worktree_prefix: str,
    tapes_dir: Path,
    evaluate_commit: Callable[[Path, str, Path], tuple[Path | None, subprocess.CompletedProcess[str]]],
    dump_commit: Callable[[Path, str, int], tuple[str, list[str], subprocess.CompletedProcess[str]]],
    format_diff: Callable[[Tape, Tape, TapeDiff], str],
    header_lines: list[str] | None = None,
    subject_tag: str = "",
) -> CommitBisectOutcome | None:
    """Binary-search first-parent commits in an isolated sibling detached worktree."""
    tapes_dir.mkdir(parents=True, exist_ok=True)
    wt, fallback_scratch = _create_sibling_worktree_dir(root, worktree_prefix)
    tapes_cache: dict[str, Path] = {}
    prefix = f"[{subject_tag}] " if subject_tag else ""

    def eval_sha(sha: str) -> tuple[Tape | None, subprocess.CompletedProcess[str] | None]:
        if sha in tapes_cache:
            return read_tape(tapes_cache[sha]), None
        checkout_worktree(wt, sha)
        print(f"bisect: running {prefix}{sha[:12]} ({commit_subject(root, sha)})", flush=True)
        tape_path, proc = evaluate_commit(wt, sha, tapes_dir)
        if tape_path is None or not tape_path.is_file():
            print(f"  -> SKIP (no tape produced, rc={proc.returncode})", flush=True)
            return None, proc
        tape = read_tape(tape_path)
        tapes_cache[sha] = tape_path
        print(
            f"  -> entries={len(tape.entries)} final_world_hash={fmt_hex(tape.final_world_hash)} "
            f"final_orders_hash={fmt_hex(tape.final_orders_hash)}",
            flush=True,
        )
        return tape, proc

    worktree_added = False
    try:
        run_git(["worktree", "add", "--detach", "--", str(wt), commits[0]], cwd=root)
        worktree_added = True

        good_tape, good_proc = eval_sha(commits[0])
        if good_tape is None:
            stderr_tail = good_proc.stderr[-1500:] if good_proc else ""
            raise WorkshopError(f"good-rev {commits[0][:12]} failed to produce a tape:\n{stderr_tail}")
        bad_tape, bad_proc = eval_sha(commits[-1])
        if bad_tape is None:
            stderr_tail = bad_proc.stderr[-1500:] if bad_proc else ""
            raise WorkshopError(f"bad-rev {commits[-1][:12]} failed to produce a tape:\n{stderr_tail}")

        overall = diff_tapes(good_tape.entries, bad_tape.entries)
        if overall.first_tick is None and overall.first_orders_tick is None:
            print(
                f"bisect: good ({commits[0][:12]}) and bad ({commits[-1][:12]}) produced identical "
                f"world/orders tapes ({len(good_tape.entries)} entries, final={fmt_hex(overall.ref_final)})."
            )
            return None

        def probe(sha: str) -> str:
            tape, _ = eval_sha(sha)
            if tape is None:
                return "skip"
            d = diff_tapes(good_tape.entries, tape.entries)
            return "good" if (d.first_tick is None and d.first_orders_tick is None) else "bad"

        last_good, first_bad, skipped_between = binary_search_first_bad(commits, probe)
        last_good_tape, _ = eval_sha(last_good)
        first_bad_tape, _ = eval_sha(first_bad)
        assert last_good_tape is not None and first_bad_tape is not None
        exact = diff_tapes(last_good_tape.entries, first_bad_tape.entries)

        print("\n==============================================================================")
        for line in header_lines or []:
            print(line)
        print(f"FIRST BAD COMMIT: {first_bad}  {commit_subject(root, first_bad)}")
        print(f"LAST GOOD COMMIT: {last_good}  {commit_subject(root, last_good)}")
        if skipped_between:
            print(f"SKIPPED UNBUILDABLE COMMITS BETWEEN THEM ({len(skipped_between)}):")
            for sha in skipped_between:
                print(f"  - {sha}  {commit_subject(root, sha)}")
        print(format_diff(last_good_tape, first_bad_tape, exact))
        print("==============================================================================")

        dump_target = exact.first_tick if exact.first_tick is not None else exact.first_orders_tick
        if dump_target is not None:
            for label, sha in (("LAST_GOOD", last_good), ("FIRST_BAD", first_bad)):
                checkout_worktree(wt, sha)
                banner, dump_lines, dump_proc = dump_commit(wt, sha, dump_target)
                print(f"\n--- {label} ({sha[:12]}){banner} tick dump around T={dump_target} ---")
                if dump_lines:
                    print("\n".join(dump_lines))
                else:
                    print(dump_proc.stdout[-2000:])
                    if dump_proc.stderr:
                        print(dump_proc.stderr[-1000:])

        return CommitBisectOutcome(
            last_good=last_good,
            first_bad=first_bad,
            skipped_between=skipped_between,
            last_good_tape=last_good_tape,
            first_bad_tape=first_bad_tape,
            diff=exact,
        )
    finally:
        if worktree_added:
            run_git(["worktree", "remove", "--force", "--", str(wt)], cwd=root, check=False)
        shutil.rmtree(wt, ignore_errors=True)
        if fallback_scratch is not None:
            shutil.rmtree(fallback_scratch, ignore_errors=True)


def run_bisect(args: argparse.Namespace) -> int:
    root = Path(args.repo).resolve() if args.repo else repo_root()
    pin_path = Path(args.pin).resolve() if args.pin else default_pin_path(root)
    cache_dir = Path(args.cache_dir).resolve() if args.cache_dir else default_cache_dir()
    git_cache_raw = args.git_cache if args.git_cache is not None else os.environ.get("DOTAOSS_WORKSHOP_GIT_CACHE")
    git_cache = Path(git_cache_raw).resolve() if git_cache_raw else None
    runner = detect_runner(args.runner, root)

    commits = commit_range(root, args.good_rev, args.bad_rev)
    rad_dir, dire_dir = fetch_packs(pin_path, cache_dir, git_cache, verify_digest=True)
    target_dir = (
        Path(args.target_dir).resolve() if args.target_dir else (root / "target" / "bisect-workshop").resolve()
    )
    temp_tapes = Path(tempfile.mkdtemp(prefix="dotaoss-workshop-tapes-")) if not args.keep_tapes else None
    tapes_dir = Path(args.keep_tapes).resolve() if args.keep_tapes else temp_tapes
    assert tapes_dir is not None

    def evaluate_commit(
        wt: Path, sha: str, out_dir: Path
    ) -> tuple[Path | None, subprocess.CompletedProcess[str]]:
        tape_out = out_dir / f"{sha}.bin"
        if tape_out.exists():
            tape_out.unlink()
        proc = run_workshop_in_worktree(
            wt,
            runner=runner,
            profile=args.profile,
            rad_dir=rad_dir,
            dire_dir=dire_dir,
            pin_path=pin_path,
            dump_tape=tape_out,
            target_dir=target_dir,
        )
        return (tape_out if tape_out.is_file() else None), proc

    def dump_commit(wt: Path, _sha: str, dump_target: int) -> tuple[str, list[str], subprocess.CompletedProcess[str]]:
        dump_proc = run_workshop_in_worktree(
            wt,
            runner=runner,
            profile=args.profile,
            rad_dir=rad_dir,
            dire_dir=dire_dir,
            pin_path=pin_path,
            dump_tick=dump_target,
            stop_after_dump=True,
            target_dir=target_dir,
        )
        dump_lines = [
            line
            for line in dump_proc.stdout.splitlines()
            if line.startswith(("WORKSHOP_TICK_DUMP", "  order ", "  event ", "workshop_determinism "))
        ]
        return "", dump_lines, dump_proc

    try:
        found = run_worktree_commit_bisect(
            root=root,
            commits=commits,
            worktree_prefix="dotaoss-workshop-bisect",
            tapes_dir=tapes_dir,
            evaluate_commit=evaluate_commit,
            dump_commit=dump_commit,
            format_diff=lambda _good, _bad, exact: format_tape_diff(exact),
        )
        return 3 if found is None else 0
    finally:
        if temp_tapes is not None:
            shutil.rmtree(temp_tapes, ignore_errors=True)


# ---------------------------------------------------------------------------
# CLI entrypoint
# ---------------------------------------------------------------------------

def cmd_fetch(args: argparse.Namespace) -> int:
    pin_path = Path(args.pin).resolve() if args.pin else default_pin_path()
    cache_dir = Path(args.cache_dir).resolve() if args.cache_dir else default_cache_dir()
    git_cache_raw = args.git_cache if args.git_cache is not None else os.environ.get("DOTAOSS_WORKSHOP_GIT_CACHE")
    git_cache = Path(git_cache_raw).resolve() if git_cache_raw else None
    rad_dir, dire_dir = fetch_packs(
        pin_path,
        cache_dir,
        git_cache,
        verify_digest=not args.no_verify_digest,
    )
    if args.format == "json":
        print(json.dumps({"radiant": str(rad_dir), "dire": str(dire_dir)}))
    elif args.format == "lines":
        print(rad_dir)
        print(dire_dir)
    else:
        print(f"DOTAOSS_WORKSHOP_PACK_RADIANT={shlex.quote(str(rad_dir))}")
        print(f"DOTAOSS_WORKSHOP_PACK_DIRE={shlex.quote(str(dire_dir))}")
    return 0


def cmd_diff_tape(args: argparse.Namespace) -> int:
    ref_tape = read_tape(Path(args.ref_tape))
    cur_tape = read_tape(Path(args.cur_tape))
    diff = diff_tapes(ref_tape.entries, cur_tape.entries)
    identical = diff.first_tick is None and diff.first_orders_tick is None
    if args.json:
        print(
            json.dumps(
                {
                    "identical": identical,
                    "first_divergent_tick": diff.first_tick,
                    "first_orders_divergent_tick": diff.first_orders_tick,
                    "ref_len": diff.ref_len,
                    "cur_len": diff.cur_len,
                    "prev_hash": fmt_hex(diff.prev_hash) if diff.prev_hash is not None else None,
                    "ref_hash": fmt_hex(diff.ref_hash) if diff.ref_hash is not None else None,
                    "cur_hash": fmt_hex(diff.cur_hash) if diff.cur_hash is not None else None,
                    "ref_final": fmt_hex(diff.ref_final) if diff.ref_final is not None else None,
                    "cur_final": fmt_hex(diff.cur_final) if diff.cur_final is not None else None,
                },
                indent=2,
            )
        )
    else:
        print(format_tape_diff(diff))
    return 0 if identical else 1


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = parser.add_subparsers(dest="command", required=True)

    p_fetch = sub.add_parser("fetch", help="clone/checkout pinned workshop bot repos into immutable <name>@<commit> dirs")
    p_fetch.add_argument(
        "--pin",
        default=None,
        help="path to workshop_determinism_pin.json (default: <repo>/tools/workshop_determinism_pin.json)",
    )
    p_fetch.add_argument("--cache-dir", default=None, help="directory for immutable <name>@<commit> git checkouts")
    p_fetch.add_argument(
        "--git-cache",
        default=None,
        help="optional local mirror directory containing <pack-name> git repos for offline clones",
    )
    p_fetch.add_argument(
        "--no-verify-digest",
        action="store_true",
        help="skip content_digest check (for initial pin recording)",
    )
    p_fetch.add_argument(
        "--format",
        choices=("shell", "json", "lines"),
        default="lines",
        help="output format for resolved absolute radiant/dire pack paths",
    )
    p_fetch.set_defaults(func=cmd_fetch)

    p_diff = sub.add_parser("diff-tape", help="report exact first divergent world/orders tick between two DWTAPE01 tapes")
    p_diff.add_argument("--ref-tape", required=True, help="baseline DWTAPE01 tape file")
    p_diff.add_argument("--cur-tape", required=True, help="current DWTAPE01 tape file")
    p_diff.add_argument("--json", action="store_true", help="emit JSON summary")
    p_diff.set_defaults(func=cmd_diff_tape)

    p_bisect = sub.add_parser(
        "bisect",
        help="binary-search first-parent commits in good..bad (must start at or after the harness commit)",
    )
    p_bisect.add_argument("--good-rev", required=True, help="known-good git revision (ancestor of bad-rev)")
    p_bisect.add_argument("--bad-rev", required=True, help="known-bad git revision")
    p_bisect.add_argument(
        "--pin",
        default=None,
        help="path to workshop_determinism_pin.json (default: <repo>/tools/workshop_determinism_pin.json)",
    )
    p_bisect.add_argument("--cache-dir", default=None, help="directory for immutable bot git checkouts")
    p_bisect.add_argument("--git-cache", default=None, help="optional local mirror dir for offline bot clones")
    p_bisect.add_argument(
        "--runner",
        default=None,
        help="optional command prefix wrapping cargo (overrides HEAVY env var)",
    )
    p_bisect.add_argument("--profile", default="test-release", help="Cargo profile (default: test-release)")
    p_bisect.add_argument("--target-dir", default=None, help="CARGO_TARGET_DIR for bisect worktree")
    p_bisect.add_argument("--keep-tapes", default=None, help="preserve evaluated commit tapes inside DIR")
    p_bisect.add_argument("--repo", default=None, help="git repository root (default: cwd top-level)")
    p_bisect.set_defaults(func=run_bisect)

    return parser


def main(argv: list[str] | None = None) -> int:
    parser = build_parser()
    args = parser.parse_args(argv)
    try:
        return args.func(args)
    except WorkshopError as exc:
        print(f"bisect_workshop_determinism: ERROR: {exc}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
