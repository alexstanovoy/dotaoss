#!/usr/bin/env python3
"""Run `cargo clippy` for macOS (`aarch64-apple-darwin`) from Linux or natively on macOS.

On Linux, C dependencies (`ring`, `zstd-sys`) cannot link against a Darwin SDK, so build
scripts receive minimal POSIX `clang`/`ar` stubs that produce placeholder object files while
`cargo clippy` type-checks and lints every Rust target under `cfg(target_os = "macos")`.
`CC_KNOWN_WRAPPER_CUSTOM=env` keeps `cc-rs` from wrapping the stub in `sccache`, while every
Rust invocation still uses the shared `sccache` wrapper untouched. Stubs live at a stable
path under the Cargo target directory so `cc-rs` fingerprints stay cached across runs.
"""

from __future__ import annotations

import os
from pathlib import Path
import stat
import subprocess
import sys

TARGET = "aarch64-apple-darwin"
ROOT = Path(__file__).resolve().parent.parent

CLANG_STUB = """#!/usr/bin/env sh
out=""
prev=""
is_preproc=0
for a in "$@"; do
  case "$a" in
    --version|-v) echo "Apple clang version 16.0.0"; exit 0 ;;
    -E) is_preproc=1 ;;
  esac
  if [ "$prev" = "-o" ]; then out="$a"; prev=""; continue; fi
  if [ "$a" = "-o" ]; then prev="-o"; continue; fi
done
if [ "$is_preproc" = "1" ]; then
  echo "#define __clang__ 1"
  echo "#define __APPLE__ 1"
  echo "#define __aarch64__ 1"
  exit 0
fi
if [ -n "$out" ]; then
  mkdir -p "$(dirname "$out")"
  : > "$out"
fi
exit 0
"""

AR_STUB = """#!/usr/bin/env sh
if [ $# -ge 2 ]; then
  mkdir -p "$(dirname "$2")"
  printf '!<arch>\\n' > "$2"
fi
exit 0
"""


def has_target_stdlib() -> bool:
    done = subprocess.run(
        ["rustc", "--print", "target-libdir", "--target", TARGET],
        capture_output=True,
        text=True,
        check=False,
    )
    if done.returncode != 0:
        return False
    libdir = Path(done.stdout.strip())
    return libdir.is_dir() and any(libdir.glob("libstd-*.rlib"))


def ensure_executable(path: Path, content: str) -> None:
    if path.is_file() and path.read_text(encoding="utf-8") == content and os.access(path, os.X_OK):
        return
    tmp = path.with_name(f".{path.name}.{os.getpid()}.tmp")
    tmp.write_text(content, encoding="utf-8")
    tmp.chmod(tmp.stat().st_mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)
    os.replace(tmp, path)


def stub_directory() -> Path:
    target_dir = Path(os.environ.get("CARGO_TARGET_DIR") or (ROOT / "target"))
    if not target_dir.is_absolute():
        target_dir = ROOT / target_dir
    path = target_dir / "macos-stub"
    path.mkdir(parents=True, exist_ok=True)
    return path


def main(argv: list[str]) -> int:
    if not argv:
        print("usage: tools/check_macos.py <cargo-clippy-package-and-feature-args...>", file=sys.stderr)
        return 2

    if sys.platform == "darwin":
        command = ["cargo", "clippy", "--locked", *argv, "--all-targets", "--", "-D", "warnings"]
        return subprocess.run(command, cwd=ROOT, check=False).returncode

    if not has_target_stdlib():
        print(
            f"missing Rust target {TARGET}; install it with: rustup target add {TARGET}",
            file=sys.stderr,
        )
        return 1

    stub_dir = stub_directory()
    clang = stub_dir / "clang"
    ar = stub_dir / "ar"
    ensure_executable(clang, CLANG_STUB)
    ensure_executable(ar, AR_STUB)

    env = os.environ.copy()
    env["CC_KNOWN_WRAPPER_CUSTOM"] = "env"
    env["CC_aarch64_apple_darwin"] = f"env {clang}"
    env["AR_aarch64_apple_darwin"] = str(ar)
    command = [
        "cargo",
        "clippy",
        "--locked",
        "--target",
        TARGET,
        *argv,
        "--all-targets",
        "--",
        "-D",
        "warnings",
    ]
    return subprocess.run(command, cwd=ROOT, env=env, check=False).returncode


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
