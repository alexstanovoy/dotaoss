"""Offline, hermetic unit tests for tools/bisect_workshop_determinism.py."""

from __future__ import annotations

import dataclasses
import io
import json
import os
import stat
import subprocess
import sys
import tempfile
import unittest
from contextlib import redirect_stdout
from pathlib import Path
from unittest import mock

_TOOLS_DIR = str(Path(__file__).resolve().parent)
if _TOOLS_DIR not in sys.path:
    sys.path.insert(0, _TOOLS_DIR)

import bisect_workshop_determinism as bwd

# Shared Rust <-> Python canonical digest fixture (identical tree asserted in
# crates/dotaoss_lua/tests/workshop_determinism.rs).
SHARED_FIXTURE_FILES: tuple[tuple[str, bytes], ...] = (
    ("a-b.lua", b"return 'dash'\n"),
    ("a/b.lua", b"return 'slash'\n"),
    ("a-b/c.lua", b"return 'nested'\n"),
    ("empty.lua", b""),
    ("README.md", b"ignored non-lua\n"),
    ("Upper.LUA", b"ignored wrong case\n"),
    (".hidden/secret.lua", b"ignored hidden dir\n"),
    ("sub/.dotfile.lua", b"ignored hidden file\n"),
)
# Expected SHA-256 of the 4 admitted .lua files in UTF-8 byte order:
#   a-b.lua, a-b/c.lua, a/b.lua, empty.lua
SHARED_FIXTURE_EXPECTED_COUNT = 4
SHARED_FIXTURE_EXPECTED_DIGEST = (
    "sha256:57256d9a2447145bde0ba6fd62e8c89601335913cea694d7b8086347b1dd88b6"
)


def _hermetic_git_env() -> dict[str, str]:
    env = os.environ.copy()
    env["GIT_CONFIG_GLOBAL"] = os.devnull
    env["GIT_CONFIG_NOSYSTEM"] = "1"
    env["GIT_TERMINAL_PROMPT"] = "0"
    env["GIT_AUTHOR_NAME"] = "Test Bot"
    env["GIT_AUTHOR_EMAIL"] = "test@example.invalid"
    env["GIT_COMMITTER_NAME"] = "Test Bot"
    env["GIT_COMMITTER_EMAIL"] = "test@example.invalid"
    return env


def _git(cwd: Path, *args: str) -> str:
    res = subprocess.run(
        ["git", "-c", "core.hooksPath=/dev/null", "-c", "commit.gpgsign=false", *args],
        cwd=cwd,
        env=_hermetic_git_env(),
        capture_output=True,
        text=True,
        check=True,
    )
    return res.stdout.strip()


def _make_local_bot_repo(root: Path, subdir: str, lua_content: str) -> tuple[Path, str, str]:
    """Create a local bare git repo with two commits and return (bare_path, commit1, commit2)."""
    work = root / "work"
    bare = root / "bare.git"
    work.mkdir(parents=True)
    _git(work, "init")

    target_dir = (work / subdir) if subdir else work
    target_dir.mkdir(parents=True, exist_ok=True)
    (target_dir / "bot_generic.lua").write_text(lua_content, encoding="utf-8")
    (target_dir / "README.md").write_text("docs", encoding="utf-8")
    _git(work, "add", ".")
    _git(work, "commit", "-m", "initial bot pack")
    commit1 = _git(work, "rev-parse", "HEAD")

    (target_dir / "bot_generic.lua").write_text(lua_content + "\n-- v2\n", encoding="utf-8")
    _git(work, "add", ".")
    _git(work, "commit", "-m", "v2 change")
    commit2 = _git(work, "rev-parse", "HEAD")

    subprocess.run(
        ["git", "clone", "--bare", "--", str(work), str(bare)],
        env=_hermetic_git_env(),
        capture_output=True,
        text=True,
        check=True,
    )
    return bare, commit1, commit2


class TestBisectWorkshopDeterminism(unittest.TestCase):
    def setUp(self) -> None:
        # P2-4: isolate every test from host global/system git config (hooks, gpgsign, autocrlf).
        patcher = mock.patch.dict(
            os.environ,
            {"GIT_CONFIG_GLOBAL": os.devnull, "GIT_CONFIG_NOSYSTEM": "1"},
        )
        patcher.start()
        self.addCleanup(patcher.stop)

    def test_p0_command_injection_repo_url_rejected_before_git(self) -> None:
        """P0-1 regression: --upload-pack / leading-dash / disallowed repo schemes never reach git."""
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            sentinel = base / "PWNED"
            malicious_repos = [
                f"--upload-pack=touch {sentinel};:",
                "-oProxyCommand=true",
                "http://example.invalid/repo.git",
                "ssh://git@example.invalid/repo.git",
                "ext::sh -c touch\\ /tmp/pwn",
                "relative/path/repo.git",
                "https://example.invalid/repo.git\n--upload-pack=bad",
                "https://example.invalid/repo with space.git",
            ]
            for bad_repo in malicious_repos:
                with self.subTest(bad_repo=bad_repo):
                    doc = {
                        "schema_version": 1,
                        "radiant": {
                            "name": "rad-bot",
                            "repo": bad_repo,
                            "commit": "a" * 40,
                            "subdir": "",
                        },
                    }
                    with self.assertRaises(bwd.WorkshopError):
                        bwd.parse_pack_spec(doc, "radiant")
            self.assertFalse(sentinel.exists())

    def test_p1_immutable_per_commit_cache_and_unmanaged_dir_refusal(self) -> None:
        """P1-3 regression: cache uses immutable <name>@<commit> dirs with ownership marker and never mutates in place."""
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            rad_repo, rad_c1, rad_c2 = _make_local_bot_repo(base / "rad_src", "bots", "function Think() end\n")
            dire_repo, dire_c1, _ = _make_local_bot_repo(base / "dire_src", "", "function Think() return 1 end\n")

            probe_cache = base / "probe"
            rad_probe = bwd.ensure_pack_checked_out(
                bwd.PackSpec("radiant", "rad-bot", str(rad_repo), rad_c1, "bots", 0, ""),
                probe_cache,
                verify_digest=False,
            )
            dire_probe = bwd.ensure_pack_checked_out(
                bwd.PackSpec("dire", "dire-bot", str(dire_repo), dire_c1, "", 0, ""),
                probe_cache,
                verify_digest=False,
            )
            rad_count, rad_digest = bwd.compute_pack_digest(rad_probe)
            dire_count, dire_digest = bwd.compute_pack_digest(dire_probe)

            pin_path = base / "pin.json"
            pin_doc = {
                "schema_version": 1,
                "radiant": {
                    "name": "rad-bot",
                    "repo": str(rad_repo),
                    "commit": rad_c1,
                    "subdir": "bots",
                    "lua_file_count": rad_count,
                    "content_digest": rad_digest,
                },
                "dire": {
                    "name": "dire-bot",
                    "repo": str(dire_repo),
                    "commit": dire_c1,
                    "subdir": "",
                    "lua_file_count": dire_count,
                    "content_digest": dire_digest,
                },
            }
            pin_path.write_text(json.dumps(pin_doc), encoding="utf-8")

            cache_dir = base / "cache"
            rad_dir, dire_dir = bwd.fetch_packs(pin_path, cache_dir)
            expected_rad_root = cache_dir / f"rad-bot@{rad_c1}"
            expected_dire_root = cache_dir / f"dire-bot@{dire_c1}"
            self.assertEqual(rad_dir, (expected_rad_root / "bots").resolve())
            self.assertEqual(dire_dir, expected_dire_root.resolve())
            self.assertTrue((expected_rad_root / bwd.CACHE_MARKER_FILE).is_file())
            self.assertEqual(_git(expected_rad_root, "rev-parse", "HEAD"), rad_c1)

            # Checking out a different commit for the SAME pack name uses a distinct immutable directory.
            rad_c2_dir = bwd.ensure_pack_checked_out(
                bwd.PackSpec("radiant", "rad-bot", str(rad_repo), rad_c2, "bots", 0, ""),
                cache_dir,
                verify_digest=False,
            )
            self.assertEqual(rad_c2_dir, (cache_dir / f"rad-bot@{rad_c2}" / "bots").resolve())
            self.assertEqual(_git(expected_rad_root, "rev-parse", "HEAD"), rad_c1)

            # An unmanaged directory (lacking marker) at the target path MUST be refused without deleting user files!
            unmanaged_commit = "b" * 40
            unmanaged = cache_dir / f"rad-bot@{unmanaged_commit}"
            unmanaged.mkdir(parents=True)
            user_file = unmanaged / "precious.txt"
            user_file.write_text("do not delete", encoding="utf-8")
            with self.assertRaises(bwd.WorkshopError) as ctx:
                bwd.ensure_pack_checked_out(
                    bwd.PackSpec("radiant", "rad-bot", str(rad_repo), unmanaged_commit, "bots", 0, ""),
                    cache_dir,
                    verify_digest=False,
                )
            self.assertIn("marker", str(ctx.exception).lower())
            self.assertTrue(user_file.is_file(), "unmanaged directory must never be mutated or deleted")

            # A dirty file inside a managed cache dir MUST fail loudly instead of silently running git clean -fd.
            dirty_file = rad_dir / "tampered.lua"
            dirty_file.write_text("tamper", encoding="utf-8")
            with self.assertRaises(bwd.WorkshopError):
                bwd.fetch_packs(pin_path, cache_dir)
            self.assertTrue(dirty_file.is_file(), "managed cache dir must remain immutable (no destructive clean)")
            dirty_file.unlink()

            # Nonexistent commit SHA fails loudly.
            bad_commit_pin = base / "bad_commit.json"
            bad_doc = json.loads(json.dumps(pin_doc))
            bad_doc["radiant"]["commit"] = "0" * 40
            bad_commit_pin.write_text(json.dumps(bad_doc), encoding="utf-8")
            with self.assertRaises(bwd.WorkshopError) as ctx2:
                bwd.fetch_packs(bad_commit_pin, cache_dir)
            self.assertIn("0" * 40, str(ctx2.exception))

            # Commit2 with commit1's digest fails digest verification.
            bad_digest_pin = base / "bad_digest.json"
            bad_digest_doc = json.loads(json.dumps(pin_doc))
            bad_digest_doc["radiant"]["commit"] = rad_c2
            bad_digest_pin.write_text(json.dumps(bad_digest_doc), encoding="utf-8")
            with self.assertRaises(bwd.WorkshopError) as ctx3:
                bwd.fetch_packs(bad_digest_pin, cache_dir)
            self.assertIn("digest mismatch", str(ctx3.exception))

    def test_p2_subdir_symlink_escape_rejected(self) -> None:
        """P2-12 regression: intermediate symlink in subdir escaping repo root must be rejected."""
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            outside = base / "outside"
            outside.mkdir()
            (outside / "bot_generic.lua").write_text("return 1\n", encoding="utf-8")

            work = base / "work"
            bare = base / "bare.git"
            work.mkdir()
            _git(work, "init")
            os.symlink(str(outside), str(work / "bots"))
            _git(work, "add", "bots")
            _git(work, "commit", "-m", "symlink bots dir")
            commit = _git(work, "rev-parse", "HEAD")
            subprocess.run(
                ["git", "clone", "--bare", "--", str(work), str(bare)],
                env=_hermetic_git_env(),
                capture_output=True,
                check=True,
            )
            with self.assertRaises(bwd.WorkshopError):
                bwd.ensure_pack_checked_out(
                    bwd.PackSpec("radiant", "sym-bot", str(bare), commit, "bots", 0, ""),
                    base / "cache",
                    verify_digest=False,
                )

    def test_fetch_via_offline_git_cache_mirror_and_relative_paths_absolutized(self) -> None:
        """P1-4 regression: fetch resolves relative --cache-dir and --git-cache to absolute paths."""
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            mirror_dir = base / "mirrors"
            mirror_dir.mkdir()
            rad_bare, rad_c1, _ = _make_local_bot_repo(base / "rad_src", "bots", "return 1\n")
            dire_bare, dire_c1, _ = _make_local_bot_repo(base / "dire_src", "", "return 2\n")
            subprocess.run(
                ["git", "clone", "--", str(rad_bare), str(mirror_dir / "pack-a")],
                env=_hermetic_git_env(),
                check=True,
                capture_output=True,
            )
            subprocess.run(
                ["git", "clone", "--", str(dire_bare), str(mirror_dir / "pack-b")],
                env=_hermetic_git_env(),
                check=True,
                capture_output=True,
            )

            pin_path = base / "pin.json"
            pin_doc = {
                "schema_version": 1,
                "radiant": {
                    "name": "pack-a",
                    "repo": "https://unreachable.invalid/pack-a.git",
                    "commit": rad_c1,
                    "subdir": "bots",
                    "lua_file_count": 0,
                    "content_digest": "",
                },
                "dire": {
                    "name": "pack-b",
                    "repo": "https://unreachable.invalid/pack-b.git",
                    "commit": dire_c1,
                    "subdir": "",
                    "lua_file_count": 0,
                    "content_digest": "",
                },
            }
            pin_path.write_text(json.dumps(pin_doc), encoding="utf-8")

            old_cwd = Path.cwd()
            try:
                os.chdir(base)
                out = io.StringIO()
                with redirect_stdout(out):
                    rc = bwd.main([
                        "fetch",
                        "--pin", "pin.json",
                        "--cache-dir", "rel-cache",
                        "--git-cache", "mirrors",
                        "--no-verify-digest",
                        "--format", "json",
                    ])
            finally:
                os.chdir(old_cwd)
            self.assertEqual(rc, 0)
            payload = json.loads(out.getvalue())
            rad_p = Path(payload["radiant"])
            dire_p = Path(payload["dire"])
            self.assertTrue(rad_p.is_absolute(), f"expected absolute path, got {rad_p}")
            self.assertTrue(dire_p.is_absolute(), f"expected absolute path, got {dire_p}")
            self.assertEqual(rad_p, (base / "rel-cache" / f"pack-a@{rad_c1}" / "bots").resolve())
            self.assertEqual(dire_p, (base / "rel-cache" / f"pack-b@{dire_c1}").resolve())

    def test_p2_tape_v1_header_interleaved_orders_and_corruption_detection(self) -> None:
        """P2-16/P2-17 regression: DWTAPE01 header with interleaved (world, orders) hashes + checksum validation."""
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            ref = base / "ref.bin"
            same = base / "same.bin"
            diff_world_only = base / "diff_world_only.bin"
            diff_orders_too = base / "diff_orders_too.bin"
            short = base / "short.bin"
            corrupt = base / "corrupt.bin"

            entries = [(0x10, 0xA0), (0x20, 0xA1), (0x30, 0xA2), (0x40, 0xA3), (0x50, 0xA4)]
            bwd.write_tape(ref, entries)
            bwd.write_tape(same, entries)
            bwd.write_tape(diff_world_only, [(0x10, 0xA0), (0x20, 0xA1), (0x30, 0xA2), (0x99, 0xA3), (0x50, 0xA4)])
            bwd.write_tape(diff_orders_too, [(0x10, 0xA0), (0x20, 0xA1), (0x30, 0xB2), (0x99, 0xB3), (0x50, 0xB4)])
            bwd.write_tape(short, entries[:3])

            loaded = bwd.read_tape(ref)
            self.assertEqual(loaded.entries, entries)
            self.assertEqual(loaded.final_world_hash, 0x50)
            self.assertEqual(loaded.final_orders_hash, 0xA4)

            # Identical -> rc 0
            out = io.StringIO()
            with redirect_stdout(out):
                rc = bwd.main(["diff-tape", "--ref-tape", str(ref), "--cur-tape", str(same)])
            self.assertEqual(rc, 0)
            self.assertIn("IDENTICAL", out.getvalue())

            # World-only divergence at T=3 (orders identical through end!) -> rc 1
            out = io.StringIO()
            with redirect_stdout(out):
                rc = bwd.main(["diff-tape", "--ref-tape", str(ref), "--cur-tape", str(diff_world_only)])
            self.assertEqual(rc, 1)
            text = out.getvalue()
            self.assertIn("T = 3", text)
            self.assertIn("tick T-1 (2): ref=0x0000000000000030 cur=0x0000000000000030 (MATCHED)", text)
            self.assertIn("tick T   (3): ref=0x0000000000000040 cur=0x0000000000000099 (DIVERGED)", text)
            self.assertIn("orders_hash: IDENTICAL", text)

            # Orders diverged at T=2 BEFORE world diverged at T=3
            d_ord = bwd.diff_tapes(loaded.entries, bwd.read_tape(diff_orders_too).entries)
            self.assertEqual(d_ord.first_tick, 3)
            self.assertEqual(d_ord.first_orders_tick, 2)

            # Length mismatch -> min_len
            ds = bwd.diff_tapes(loaded.entries, bwd.read_tape(short).entries)
            self.assertEqual(ds.first_tick, 3)

            # Single-bit flip in payload MUST fail checksum verification!
            raw = bytearray(ref.read_bytes())
            raw[-1] ^= 0x01
            corrupt.write_bytes(raw)
            with self.assertRaises(bwd.WorkshopError) as ctx:
                bwd.read_tape(corrupt)
            self.assertIn("checksum", str(ctx.exception).lower())

            # Bad magic / truncated file rejected loudly
            bad_magic = base / "bad_magic.bin"
            bad_magic.write_bytes(b"NOTATAPE" + b"\x00" * 32)
            with self.assertRaises(bwd.WorkshopError) as ctx2:
                bwd.read_tape(bad_magic)
            self.assertIn("magic", str(ctx2.exception).lower())

    def test_p2_shared_rust_python_digest_fixture_and_non_utf8_skipped(self) -> None:
        """P2-21/P2-27 regression: matches shared Rust fixture and skips non-UTF-8 filenames cleanly."""
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for rel, content in SHARED_FIXTURE_FILES:
                dest = root / rel
                dest.parent.mkdir(parents=True, exist_ok=True)
                dest.write_bytes(content)

            # Also add non-UTF-8 file & directory names (matching Rust loader: must be skipped, never crash!).
            os.write(os.open(os.fsencode(root) + b"/\xff.lua", os.O_CREAT | os.O_WRONLY, 0o644), b"bad")
            non_utf8_dir = os.fsencode(root) + b"/\xfedir"
            os.mkdir(non_utf8_dir)
            os.write(os.open(non_utf8_dir + b"/x.lua", os.O_CREAT | os.O_WRONLY, 0o644), b"bad")

            count, digest = bwd.compute_pack_digest(root)
            self.assertEqual(count, SHARED_FIXTURE_EXPECTED_COUNT)
            self.assertEqual(digest, SHARED_FIXTURE_EXPECTED_DIGEST)

    def test_p2_binary_search_with_skip_and_all_positions(self) -> None:
        commits = [f"c{i}" for i in range(16)]
        for first_bad_idx in range(1, len(commits)):
            with self.subTest(first_bad_idx=first_bad_idx):
                calls = 0

                def oracle(sha: str, idx: int = first_bad_idx) -> str:
                    nonlocal calls
                    calls += 1
                    return "good" if commits.index(sha) < idx else "bad"

                last_good, first_bad, skipped = bwd.binary_search_first_bad(commits, oracle)
                self.assertEqual(last_good, commits[first_bad_idx - 1])
                self.assertEqual(first_bad, commits[first_bad_idx])
                self.assertEqual(skipped, [])
                self.assertLessEqual(calls, 4)

        # Unbuildable intermediate commit at index 3 skipped while regression at index 4 is still isolated!
        def skip_oracle(sha: str) -> str:
            idx = commits.index(sha)
            if idx == 3:
                return "skip"
            return "good" if idx < 4 else "bad"

        last_good, first_bad, skipped = bwd.binary_search_first_bad(commits, skip_oracle)
        self.assertEqual(last_good, "c2")
        self.assertEqual(first_bad, "c4")
        self.assertEqual(skipped, ["c3"])

    def test_p2_e2e_bisect_with_fake_runner_skip_and_worktree_cleanup(self) -> None:
        """P2-1/P2-2/P2-7 regression: end-to-end bisect over a local repo with merge, unbuildable commit, and cleanup."""
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            rad_repo, rad_c1, _ = _make_local_bot_repo(base / "rad_src", "bots", "return 1\n")
            dire_repo, dire_c1, _ = _make_local_bot_repo(base / "dire_src", "", "return 2\n")
            probe_cache = base / "probe"
            rad_p = bwd.ensure_pack_checked_out(
                bwd.PackSpec("radiant", "rad-bot", str(rad_repo), rad_c1, "bots", 0, ""),
                probe_cache,
                verify_digest=False,
            )
            dire_p = bwd.ensure_pack_checked_out(
                bwd.PackSpec("dire", "dire-bot", str(dire_repo), dire_c1, "", 0, ""),
                probe_cache,
                verify_digest=False,
            )
            rc, rd = bwd.compute_pack_digest(rad_p)
            dc, dd = bwd.compute_pack_digest(dire_p)

            # Build a 6-commit target repo: c0(good), c1(good), c2(unbuildable), c3(FIRST BAD), c4(bad), c5(bad).
            repo = base / "dotaoss_fake"
            repo.mkdir()
            _git(repo, "init")
            pin_path = repo / "tools" / "workshop_determinism_pin.json"
            pin_path.parent.mkdir(parents=True)
            pin_path.write_text(
                json.dumps(
                    {
                        "schema_version": 1,
                        "radiant": {
                            "name": "rad-bot",
                            "repo": str(rad_repo),
                            "commit": rad_c1,
                            "subdir": "bots",
                            "lua_file_count": rc,
                            "content_digest": rd,
                        },
                        "dire": {
                            "name": "dire-bot",
                            "repo": str(dire_repo),
                            "commit": dire_c1,
                            "subdir": "",
                            "lua_file_count": dc,
                            "content_digest": dd,
                        },
                    }
                ),
                encoding="utf-8",
            )
            # Also create a side branch merged into commit 4 so commit_range --first-parent skips side commits.
            state_file = repo / "state.txt"
            shas: list[str] = []
            for label in ("good", "good", "unbuildable", "bad"):
                state_file.write_text(f"{len(shas)}:{label}\n", encoding="utf-8")
                _git(repo, "add", ".")
                _git(repo, "commit", "-m", f"commit {len(shas)} ({label})")
                shas.append(_git(repo, "rev-parse", "HEAD"))
            _git(repo, "checkout", "-b", "side", shas[1])
            (repo / "side.txt").write_text("side-branch\n", encoding="utf-8")
            _git(repo, "add", "side.txt")
            _git(repo, "commit", "-m", "side commit")
            side_sha = _git(repo, "rev-parse", "HEAD")
            _git(repo, "checkout", "-")
            _git(repo, "merge", "--no-ff", "side", "-m", "merge side (bad)")
            shas.append(_git(repo, "rev-parse", "HEAD"))
            state_file.write_text(f"{len(shas)}:bad\n", encoding="utf-8")
            _git(repo, "add", ".")
            _git(repo, "commit", "-m", f"commit {len(shas)} (bad)")
            shas.append(_git(repo, "rev-parse", "HEAD"))

            # Verify --first-parent excludes side_sha, non-ancestor is rejected (P2-2),
            # and side-branch good_rev not on bad's first-parent chain is rejected (P2-5).
            fp_range = bwd.commit_range(repo, shas[0], shas[-1])
            self.assertEqual(fp_range, shas)
            self.assertNotIn(side_sha, fp_range)
            with self.assertRaises(bwd.WorkshopError):
                bwd.commit_range(repo, shas[-1], shas[0])
            with self.assertRaises(bwd.WorkshopError) as side_ctx:
                bwd.commit_range(repo, side_sha, shas[-1])
            self.assertIn("first-parent", str(side_ctx.exception))

            # Fake runner reads state.txt from worktree cwd and writes a DWTAPE01 tape or exits 101 if unbuildable.
            fake_runner = base / "fake_runner.py"
            fake_runner.write_text(
                f"""#!/usr/bin/env python3
import os, sys
from pathlib import Path
sys.path.insert(0, {str(Path(__file__).resolve().parent)!r})
import bisect_workshop_determinism as bwd

assert Path(os.environ["DOTAOSS_WORKSHOP_PACK_RADIANT"]).is_absolute()
assert Path(os.environ["DOTAOSS_WORKSHOP_PACK_DIRE"]).is_absolute()
assert Path(os.environ["DOTAOSS_WORKSHOP_PIN_FILE"]).is_absolute()
state = Path("state.txt").read_text(encoding="utf-8").strip().split(":", 1)[1]
if state == "unbuildable":
    sys.stderr.write("simulated compile failure\\n")
    raise SystemExit(101)
dump_tick = os.environ.get("DOTAOSS_WORKSHOP_DUMP_TICK")
if dump_tick is not None:
    print(f"WORKSHOP_TICK_DUMP [T] tick={{dump_tick}} state={{state}}")
    raise SystemExit(0)
entries = [(i + 1, 100 + i) for i in range(10)]
if state == "bad":
    entries[6] = (0xDEAD, 106)
    entries[7:] = [(0xBEEF + i, 100 + i) for i in range(7, 10)]
bwd.write_tape(Path(os.environ["DOTAOSS_WORKSHOP_DUMP_TAPE"]), entries)
raise SystemExit(0)
""",
                encoding="utf-8",
            )
            fake_runner.chmod(fake_runner.stat().st_mode | stat.S_IXUSR)

            keep_tapes = base / "kept_tapes"
            out = io.StringIO()
            with redirect_stdout(out):
                rc_bisect = bwd.main([
                    "bisect",
                    "--repo", str(repo),
                    "--good-rev", shas[0],
                    "--bad-rev", shas[-1],
                    "--pin", str(pin_path),
                    "--cache-dir", str(base / "bisect-cache"),
                    "--runner", f"{sys.executable} {fake_runner}",
                    "--keep-tapes", str(keep_tapes),
                ])
            self.assertEqual(rc_bisect, 0, out.getvalue())
            output = out.getvalue()
            self.assertIn(f"FIRST BAD COMMIT: {shas[3]}", output)
            self.assertIn(f"LAST GOOD COMMIT: {shas[1]}", output)
            self.assertIn(shas[2], output)
            self.assertIn("T = 6", output)
            self.assertIn("WORKSHOP_TICK_DUMP [T] tick=6", output)
            self.assertTrue(any(keep_tapes.glob("*.bin")), "--keep-tapes must preserve tapes")
            # Detached worktree must be completely cleaned up!
            wt_list = _git(repo, "worktree", "list", "--porcelain")
            self.assertEqual(wt_list.count("worktree "), 1, f"leaked worktree:\n{wt_list}")

    def test_p1_bisect_worktree_preserves_sibling_relative_path_deps(self) -> None:
        """P1-3 regression: bisect worktree sits beside repo root so ../sibling path deps resolve cleanly."""
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            sibling_dep = base / "dotadem"
            sibling_dep.mkdir()
            (sibling_dep / "Cargo.toml").write_text('[package]\nname = "dotadem"\n', encoding="utf-8")

            rad_bare, rad_c1, _ = _make_local_bot_repo(base / "rad_src", "", "return 1\n")
            dire_bare, dire_c1, _ = _make_local_bot_repo(base / "dire_src", "", "return 2\n")
            probe_cache = base / "probe"
            rad_probe = bwd.ensure_pack_checked_out(
                bwd.PackSpec("radiant", "r-bot", str(rad_bare), rad_c1, "", 0, ""),
                probe_cache,
                verify_digest=False,
            )
            dire_probe = bwd.ensure_pack_checked_out(
                bwd.PackSpec("dire", "d-bot", str(dire_bare), dire_c1, "", 0, ""),
                probe_cache,
                verify_digest=False,
            )
            rc, rd = bwd.compute_pack_digest(rad_probe)
            dc, dd = bwd.compute_pack_digest(dire_probe)
            pin_path = base / "pin.json"
            pin_path.write_text(
                json.dumps(
                    {
                        "schema_version": 1,
                        "radiant": {
                            "name": "r-bot",
                            "repo": str(rad_bare),
                            "commit": rad_c1,
                            "subdir": "",
                            "lua_file_count": rc,
                            "content_digest": rd,
                        },
                        "dire": {
                            "name": "d-bot",
                            "repo": str(dire_bare),
                            "commit": dire_c1,
                            "subdir": "",
                            "lua_file_count": dc,
                            "content_digest": dd,
                        },
                    }
                ),
                encoding="utf-8",
            )

            repo = base / "dotaoss"
            repo.mkdir()
            _git(repo, "init")
            (repo / "Cargo.toml").write_text('[dependencies]\ndotadem = { path = "../dotadem" }\n', encoding="utf-8")
            (repo / "state.txt").write_text("good\n", encoding="utf-8")
            _git(repo, "add", ".")
            _git(repo, "commit", "-m", "good baseline")
            c0 = _git(repo, "rev-parse", "HEAD")

            (repo / "state.txt").write_text("bad\n", encoding="utf-8")
            _git(repo, "add", "state.txt")
            _git(repo, "commit", "-m", "bad drift")
            c1 = _git(repo, "rev-parse", "HEAD")

            fake_runner = base / "sibling_runner.py"
            fake_runner.write_text(
                f"""#!/usr/bin/env python3
import os, sys
from pathlib import Path
sys.path.insert(0, {str(Path(__file__).resolve().parent)!r})
import bisect_workshop_determinism as bwd

# Emulate Cargo resolving path = "../dotadem" relative to the worktree root.
dep_manifest = (Path.cwd() / "../dotadem/Cargo.toml").resolve()
if not dep_manifest.is_file():
    sys.stderr.write(f"failed to read {{dep_manifest}}\\n")
    raise SystemExit(101)
state = Path("state.txt").read_text(encoding="utf-8").strip()
if os.environ.get("DOTAOSS_WORKSHOP_DUMP_TICK") is not None:
    print(f"WORKSHOP_TICK_DUMP [T] state={{state}}")
    raise SystemExit(0)
entries = [(i + 1, 10 + i) for i in range(5)]
if state == "bad":
    entries[3] = (0xBAD, 13)
    entries[4] = (0xBAD2, 14)
bwd.write_tape(Path(os.environ["DOTAOSS_WORKSHOP_DUMP_TAPE"]), entries)
""",
                encoding="utf-8",
            )
            fake_runner.chmod(0o755)

            out = io.StringIO()
            with redirect_stdout(out):
                rc_bisect = bwd.main(
                    [
                        "bisect",
                        "--repo",
                        str(repo),
                        "--good-rev",
                        c0,
                        "--bad-rev",
                        c1,
                        "--pin",
                        str(pin_path),
                        "--cache-dir",
                        str(base / "cache"),
                        "--runner",
                        f"{sys.executable} {fake_runner}",
                    ]
                )
            self.assertEqual(rc_bisect, 0, out.getvalue())
            self.assertIn(f"FIRST BAD COMMIT: {c1}", out.getvalue())
            self.assertIn("T = 3", out.getvalue())
            # Sibling temporary worktree directory must be removed cleanly.
            leftovers = [p.name for p in base.iterdir() if p.name.startswith(".dotaoss-workshop-bisect-")]
            self.assertEqual(leftovers, [])
            self.assertEqual(_git(repo, "worktree", "list", "--porcelain").count("worktree "), 1)

    def test_p2_detect_runner_uses_heavy_env_never_path_sniffing(self) -> None:
        """P2-6 regression: detect_runner uses explicit --runner or HEAVY env var, never sniffs ../heavy/heavy.py."""
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            fake_heavy = base / "heavy" / "heavy.py"
            fake_heavy.parent.mkdir()
            fake_heavy.write_text("#!/bin/sh\n", encoding="utf-8")
            fake_heavy.chmod(0o755)
            repo = base / "dotaoss"
            repo.mkdir()
            with mock.patch.dict(os.environ, {}, clear=True):
                self.assertEqual(bwd.detect_runner(None, repo), [])
            with mock.patch.dict(os.environ, {"HEAVY": "/usr/bin/env nice"}, clear=True):
                self.assertEqual(bwd.detect_runner(None, repo), ["/usr/bin/env", "nice"])
            with mock.patch.dict(os.environ, {"HEAVY": "/ignored"}, clear=True):
                self.assertEqual(bwd.detect_runner("/explicit/cmd --flag", repo), ["/explicit/cmd", "--flag"])

    def test_p2_pin_schema_validation_rejects_bad_version_newlines_and_traversal(self) -> None:
        """P2-11 regression: reject trailing newlines in name/commit and path traversal."""
        with tempfile.TemporaryDirectory() as tmp:
            pin_path = Path(tmp) / "bad.json"
            pin_path.write_text(json.dumps({"schema_version": 2}), encoding="utf-8")
            with self.assertRaises(bwd.WorkshopError) as ctx:
                bwd.load_pin(pin_path)
            self.assertIn("schema_version", str(ctx.exception))

            for field, bad_val in (
                ("name", "../escape"),
                ("name", "ok-name\n"),
                ("commit", ("a" * 40) + "\n"),
                ("subdir", "../escape"),
                ("subdir", "/abs/path"),
            ):
                with self.subTest(field=field, bad_val=bad_val):
                    entry = {
                        "name": "ok-name",
                        "repo": "https://example.invalid/r.git",
                        "commit": "a" * 40,
                        "subdir": "",
                    }
                    entry[field] = bad_val
                    with self.assertRaises(bwd.WorkshopError):
                        bwd.parse_pack_spec({"radiant": entry}, "radiant")

    def test_committed_pin_json_and_local_conformance_registration(self) -> None:
        """P2-26 regression: validate committed pin structure without hard-coding specific pack names."""
        tools_dir = Path(__file__).resolve().parent
        pin_path = tools_dir / "workshop_determinism_pin.json"
        doc = bwd.load_pin(pin_path)
        rad = bwd.parse_pack_spec(doc, "radiant")
        dire = bwd.parse_pack_spec(doc, "dire")
        self.assertNotEqual(rad.name, "")
        self.assertNotEqual(dire.name, "")
        self.assertGreater(rad.lua_file_count, 0)
        self.assertGreater(dire.lua_file_count, 0)
        self.assertTrue(rad.content_digest.startswith("sha256:"))
        self.assertTrue(dire.content_digest.startswith("sha256:"))
        self.assertGreater(doc["pin"]["final_tick"], 0)
        self.assertGreater(doc["pin"]["total_orders"], 0)
        self.assertGreater(len(doc["pin"]["checkpoints"]), 0)

        import test_groups  # noqa: PLC0415

        key = ("dotaoss_lua", "test:workshop_determinism", "workshop_top2_5v5_determinism_pin")
        self.assertIn(key, test_groups.LOCAL_CONFORMANCE)
        var, cmd = test_groups.LOCAL_CONFORMANCE[key]
        self.assertEqual(var, "DOTAOSS_WORKSHOP_PACK_RADIANT")
        self.assertEqual(cmd, "tools/pins.py verify workshop")

    def test_the_pack_of_the_match_bench_can_be_fetched(self) -> None:
        packs = bwd.load_pin(Path(__file__).resolve().parents[1] / "crates/dotaoss_lua/benches/sohai_vs_sohai/packs.json")
        radiant, dire = (bwd.parse_pack_spec(packs, side) for side in ("radiant", "dire"))
        self.assertEqual(dataclasses.replace(dire, side="radiant"), radiant, "a pack plays against itself")
        self.assertGreater(radiant.lua_file_count, 0)
        self.assertRegex(radiant.content_digest, r"^sha256:[0-9a-f]{64}$")

    def test_p1a_repo_hooks_never_execute_and_autocrlf_ignored_during_fetch(self) -> None:
        """P1-A + P2-2 regression: hostile core.hooksPath=.githooks and core.autocrlf=true never fire or skew digests."""
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            sentinel = base / "HOOK_EXECUTED"
            work = base / "work"
            bare = base / "bare.git"
            work.mkdir()
            _git(work, "init")
            hooks_dir = work / ".githooks"
            hooks_dir.mkdir()
            hook = hooks_dir / "post-checkout"
            hook.write_text(f"#!/bin/sh\ntouch {sentinel}\n", encoding="utf-8")
            hook.chmod(0o755)
            (work / "bot_generic.lua").write_bytes(b"function Think()\n  return 1\nend\n")
            _git(work, "add", ".")
            _git(work, "commit", "-m", "commit hook and lua")
            commit = _git(work, "rev-parse", "HEAD")
            subprocess.run(
                ["git", "clone", "--bare", "--", str(work), str(bare)],
                env=_hermetic_git_env(),
                capture_output=True,
                check=True,
            )

            expected_count, expected_digest = bwd.compute_pack_digest(work)
            pin_path = base / "pin.json"
            pack_entry = {
                "name": "hook-bot",
                "repo": str(bare),
                "commit": commit,
                "subdir": "",
                "lua_file_count": expected_count,
                "content_digest": expected_digest,
            }
            pin_path.write_text(
                json.dumps({"schema_version": 1, "radiant": pack_entry, "dire": pack_entry}),
                encoding="utf-8",
            )

            # 1) P1-A: relative core.hooksPath=.githooks must NEVER execute repo-committed post-checkout.
            hook_cfg = base / "hook.gitconfig"
            hook_cfg.write_text("[core]\n\thooksPath = .githooks\n", encoding="utf-8")
            with mock.patch.dict(
                os.environ,
                {"GIT_CONFIG_GLOBAL": str(hook_cfg), "GIT_CONFIG_NOSYSTEM": "1"},
            ):
                rad_dir, _ = bwd.fetch_packs(pin_path, base / "cache_hook", verify_digest=True)
            self.assertFalse(sentinel.exists(), "third-party .githooks/post-checkout must NEVER execute")
            self.assertEqual((rad_dir / "bot_generic.lua").read_bytes(), b"function Think()\n  return 1\nend\n")

            # 2) P2-2: global core.autocrlf=true must NEVER convert LF -> CRLF and skew pack digests.
            crlf_cfg = base / "crlf.gitconfig"
            crlf_cfg.write_text("[core]\n\tautocrlf = true\n", encoding="utf-8")
            with mock.patch.dict(
                os.environ,
                {"GIT_CONFIG_GLOBAL": str(crlf_cfg), "GIT_CONFIG_NOSYSTEM": "1"},
            ):
                rad_crlf, _ = bwd.fetch_packs(pin_path, base / "cache_crlf", verify_digest=True)
                # P2-12: re-fetch verification uses --no-optional-locks and never rewrites .git/index.
                git_index = rad_crlf / ".git" / "index"
                before_stat = git_index.stat()
                bwd.fetch_packs(pin_path, base / "cache_crlf", verify_digest=True)
                after_stat = git_index.stat()
                self.assertEqual((before_stat.st_ino, before_stat.st_mtime_ns), (after_stat.st_ino, after_stat.st_mtime_ns))
            self.assertEqual((rad_crlf / "bot_generic.lua").read_bytes(), b"function Think()\n  return 1\nend\n")

            # 3) P2-3: global url.ssh...insteadOf=https://... produces an actionable hint while keeping ssh blocked.
            instead_cfg = base / "instead.gitconfig"
            instead_cfg.write_text(
                '[url "ssh://git@example.invalid/"]\n\tinsteadOf = https://example.invalid/\n',
                encoding="utf-8",
            )
            with mock.patch.dict(
                os.environ,
                {"GIT_CONFIG_GLOBAL": str(instead_cfg), "GIT_CONFIG_NOSYSTEM": "1"},
            ):
                with self.assertRaises(bwd.WorkshopError) as ssh_ctx:
                    bwd.run_git(
                        ["clone", "--", "https://example.invalid/repo.git", str(base / "never")],
                        restrict_protocols=True,
                    )
            self.assertIn("transport 'ssh' not allowed", str(ssh_ctx.exception))
            self.assertIn("insteadOf", str(ssh_ctx.exception))

    def test_p2_duplicate_json_keys_rejected(self) -> None:
        """P2-7 regression: duplicate JSON keys in pin file must be rejected (parity with serde)."""
        with tempfile.TemporaryDirectory() as tmp:
            pin_path = Path(tmp) / "dup.json"
            pin_path.write_text(
                '{"schema_version":1,"radiant":{"name":"r","repo":"https://good.invalid/r.git",'
                '"repo":"https://evil.invalid/r.git","commit":"' + "a" * 40 + '"}}',
                encoding="utf-8",
            )
            with self.assertRaises(bwd.WorkshopError) as ctx:
                bwd.load_pin(pin_path)
            self.assertIn("duplicate", str(ctx.exception).lower())

    def test_p2_bisect_default_pin_resolves_against_repo_from_non_git_cwd(self) -> None:
        """P2-6 regression: bisect without --pin resolves pin against --repo inside try (no uncaught traceback)."""
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            non_git = base / "non_git"
            non_git.mkdir()
            repo = base / "target_repo"
            repo.mkdir()
            _git(repo, "init")
            (repo / "a.txt").write_text("1\n", encoding="utf-8")
            _git(repo, "add", ".")
            _git(repo, "commit", "-m", "c1")
            c1 = _git(repo, "rev-parse", "HEAD")
            (repo / "a.txt").write_text("2\n", encoding="utf-8")
            _git(repo, "add", ".")
            _git(repo, "commit", "-m", "c2")
            c2 = _git(repo, "rev-parse", "HEAD")

            old_cwd = Path.cwd()
            try:
                os.chdir(non_git)
                with mock.patch.dict(os.environ, {"DOTAOSS_WORKSHOP_PIN_FILE": ""}):
                    # Without --repo from a non-git cwd: clean rc 2 (not uncaught exception).
                    err1 = io.StringIO()
                    with mock.patch("sys.stderr", err1):
                        rc1 = bwd.main(["bisect", "--good-rev", c1, "--bad-rev", c2])
                    self.assertEqual(rc1, 2)
                    self.assertIn("ERROR:", err1.getvalue())

                    # With --repo from a non-git cwd and no --pin: attempts to read <repo>/tools/workshop_determinism_pin.json.
                    err2 = io.StringIO()
                    with mock.patch("sys.stderr", err2):
                        rc2 = bwd.main(["bisect", "--repo", str(repo), "--good-rev", c1, "--bad-rev", c2])
                    self.assertEqual(rc2, 2)
                    expected_pin = str((repo / "tools" / "workshop_determinism_pin.json").resolve())
                    self.assertIn(expected_pin, err2.getvalue())
            finally:
                os.chdir(old_cwd)


if __name__ == "__main__":
    unittest.main()
