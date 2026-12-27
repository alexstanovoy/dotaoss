"""Shared git-base and bootstrap-pin enforcement for shrink-only baselines.

Enforces two modes so baselines cannot grow or accept 1-for-1 swaps either before or after
first landing on `origin/main`:
1. Post-merge (or when an explicit base file is supplied): reads the reviewed baseline from
   `origin/main:<rel_path>` (falling back to `main:<rel_path>` when `origin/main` is absent)
   and requires the current baseline to be a strict subset (or `<=` caps) of that base.
2. Initial-commit bootstrap (when the baseline file does not yet exist on `origin/main`):
   pins the exact canonical entry count and SHA-256 digest of the reviewed bootstrap baseline
   so hand edits adding or swapping entries fail closed immediately.
"""

from __future__ import annotations

import hashlib
import os
import subprocess
from collections.abc import Iterable
from pathlib import Path


def canonical_digest(entries: Iterable[str]) -> tuple[int, str]:
    """Return `(count, sha256_hex)` over sorted canonical lines (one per entry)."""
    ordered = sorted(entries)
    payload = "".join(f"{line}\n" for line in ordered).encode("utf-8")
    return len(ordered), hashlib.sha256(payload).hexdigest()


def _git_ref_exists(root: Path, ref: str) -> bool:
    proc = subprocess.run(
        ["git", "-C", str(root), "rev-parse", "--verify", "--quiet", f"{ref}^{{commit}}"],
        capture_output=True,
        text=True,
        check=False,
    )
    return proc.returncode == 0


def _git_show(root: Path, ref: str, rel_path: str) -> str | None:
    proc = subprocess.run(
        ["git", "-C", str(root), "show", f"{ref}:{rel_path}"],
        capture_output=True,
        text=True,
        check=False,
    )
    if proc.returncode == 0:
        return proc.stdout
    return None


def load_reviewed_base(
    root: Path,
    rel_path: str,
    *,
    base_file: Path | None = None,
    base_file_env: str | None = None,
    git_ref: str | None = None,
) -> tuple[str | None, str]:
    """Load the reviewed base text for `rel_path`.

    Returns `(text, source)` where `text` is `None` only when no explicit base file is given
    and `rel_path` does not yet exist on the reviewed git base ref (initial-commit bootstrap).
    """
    if base_file is not None:
        return base_file.read_text(encoding="utf-8"), str(base_file)

    if base_file_env:
        env_val = os.environ.get(base_file_env)
        if env_val:
            p = Path(env_val)
            return p.read_text(encoding="utf-8"), str(p)

    if git_ref is not None:
        text = _git_show(root, git_ref, rel_path)
        if text is not None:
            return text, f"{git_ref}:{rel_path}"
        return None, f"absent-on-{git_ref}"

    if not (root / ".git").exists():
        return None, "no-git"

    for ref in ("origin/main", "main"):
        if _git_ref_exists(root, ref):
            text = _git_show(root, ref, rel_path)
            if text is not None:
                return text, f"{ref}:{rel_path}"
            return None, f"absent-on-{ref}"

    return None, "no-base-ref"


def verify_bootstrap_pin(
    entries: Iterable[str],
    *,
    expected_count: int,
    expected_sha256: str,
    label: str,
    approve_env: str | None = None,
    base_file_env: str | None = None,
) -> str | None:
    """Verify `entries` match the reviewed bootstrap pin when no git base file exists yet."""
    if approve_env and os.environ.get(approve_env) == "1":
        return None
    count, digest = canonical_digest(entries)
    if count == expected_count and digest == expected_sha256:
        return None
    hint = f" (or point {base_file_env} at a reviewed base)" if base_file_env else ""
    return (
        f"{label} does not match the reviewed bootstrap baseline "
        f"({expected_count} entries, sha256 {expected_sha256[:16]}...); "
        f"found {count} entries, sha256 {digest[:16]}... — adding or swapping baseline entries "
        f"is forbidden{hint}"
    )
