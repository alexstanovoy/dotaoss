#!/usr/bin/env python3
"""Audit `unsafe` and unsafe-equivalent constructs across `dotaoss_server`'s runtime TCB.

Resolves the normal (runtime) dependency graph of `dotaoss_server` via
`cargo metadata --locked --offline`, scans every crate's `src/**/*.rs` AND all
library/proc-macro target `src_path` roots, and enforces:
  1. Workspace crates in the closure contain zero unsafe-equivalent tokens.
  2. Every external crate with unsafe-equivalent tokens is listed in
     `tools/tcb.toml` `[crates]` at its exact `<name>@<version>` and does not
     exceed its reviewed upper bound.
  3. Every crate (workspace or external) using `include!` of `OUT_DIR` /
     dynamic paths, or `#[path]` / `include!` pointing outside scanned `.rs`
     sources, is explicitly listed in `tools/tcb.toml` `[reviewed_includes]`.
  4. Missing/unpacked external registry sources fail closed (never silently OK),
     and stale `tools/tcb.toml` entries fail loudly so the baseline stays exact.

Counted unsafe-equivalent tokens (outside comments and string/char literals):
  - `unsafe` keyword (including Rust 2024 `#[unsafe(...)]` attributes and
    `unsafe extern "..." {` blocks)
  - Foreign FFI blocks: `extern "..." {` and bare `extern {`
  - Edition <= 2021 symbol/section attributes: `#[no_mangle]`,
    `#[export_name = ...]`, `#[link_section = ...]` (and `cfg_attr` wrappers)
  - `global_asm!` invocations

Inherent limits (not visible to a Rust source-token scanner):
  - `unsafe` synthesized programmatically by proc-macros (e.g. `Ident::new("unsafe", ...)`)
  - Macro-mediated attributes or aliased `global_asm` imports (e.g. `macro_rules!`
    expanding `#[$a]` from a meta argument or `use core::arch::global_asm as ga`)
  - Non-Rust C and assembly code linked by native crates (currently `ring` and
    `zstd-sys`, confined via `deny.toml` and covered by the nightly ASan/UBSan lane)
"""

from __future__ import annotations

import argparse
from concurrent.futures import ProcessPoolExecutor
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tomllib

ROOT = Path(__file__).resolve().parents[1]
DEFAULT_BASELINE = Path(__file__).resolve().parent / "tcb.toml"

LIB_TARGET_KINDS = frozenset({"lib", "proc-macro", "rlib", "cdylib", "staticlib", "dylib"})
NON_LIB_SUBDIRS = frozenset({"tests", "benches", "examples", "target", ".git"})

LEX_RE = re.compile(
    r"//[^\n]*"
    r"|/\*"
    r'|(?<![A-Za-z0-9_])(?:b|c)?r(#*)"[\s\S]*?"\1'
    r'|(?:(?<![A-Za-z0-9_])[bc])?"(?:\\[\s\S]|[^"\\])*"'
    r"|(?:(?<![A-Za-z0-9_])b)?'(?:\\(?:x[0-9a-fA-F]{2}|u\{[0-9a-fA-F_]+\}|.)|[^'\\])'"
)
BLOCK_COMMENT_RE = re.compile(r"/\*|\*/")
LITERAL_RE = re.compile(
    r'(?<![A-Za-z0-9_])(?:b|c)?r(#*)"[\s\S]*?"\1'
    r'|(?:(?<![A-Za-z0-9_])[bc])?"(?:\\[\s\S]|[^"\\])*"'
    r"|(?:(?<![A-Za-z0-9_])b)?'(?:\\(?:x[0-9a-fA-F]{2}|u\{[0-9a-fA-F_]+\}|.)|[^'\\])'"
)

# Operates on `code_no_strings` (comments -> single space, strings -> `""`, chars -> `''`).
UNSAFE_EQUIV_RE = re.compile(
    r'(?<!r#)\bunsafe\b(?:\s+extern(?:\s+"")?\s*\{)?'
    r'|(?<!r#)\bextern(?:\s+"")?\s*\{'
    r"|#\s*\[\s*(?:cfg_attr\s*\([^]]*,\s*)?(?:no_mangle|export_name|link_section)\b"
    r"|(?<!r#)\bglobal_asm\s*!"
)

SCAN_INCLUDE_ATTR_RE = re.compile(
    r'(?<![A-Za-z0-9_])(?:b|c)?r(#*)"[\s\S]*?"\1'
    r'|(?:(?<![A-Za-z0-9_])[bc])?"(?:\\[\s\S]|[^"\\])*"'
    r"|(?:(?<![A-Za-z0-9_])b)?'(?:\\(?:x[0-9a-fA-F]{2}|u\{[0-9a-fA-F_]+\}|.)|[^'\\])'"
    r"|(?P<include>(?<!r#)\binclude\s*!\s*[(\[{])"
    r"|(?P<attr>#\s*!?\s*\[)"
)
PATH_ASSIGN_RE = re.compile(r"^\s*path\s*=")
CFG_ATTR_HEAD_RE = re.compile(r"^\s*cfg_attr\s*\(")
PLAIN_STRING_RE = re.compile(
    r'^\s*(?:"((?:\\[\s\S]|[^"\\])*)"|r(#*)"([\s\S]*?)"\2)\s*$'
)


def lex_rust(source: str) -> tuple[str, str]:
    """Strip Rust comments once, returning `(code_no_strings, code_with_strings)`.

    Comments (including nested `/* ... */`) become a single space in both views.
    String and char literals are kept in `code_with_strings` and collapsed to
    `""` / `''` in `code_no_strings`.
    """
    no_strings: list[str] = []
    with_strings: list[str] = []
    pos = 0
    length = len(source)
    while pos < length:
        match = LEX_RE.search(source, pos)
        if match is None:
            tail = source[pos:]
            no_strings.append(tail)
            with_strings.append(tail)
            break
        start, end = match.span()
        if start > pos:
            chunk = source[pos:start]
            no_strings.append(chunk)
            with_strings.append(chunk)
        token = match.group(0)
        if token.startswith("//"):
            no_strings.append(" ")
            with_strings.append(" ")
            pos = end
        elif token == "/*":
            pos = end
            depth = 1
            while depth > 0 and pos < length:
                nested = BLOCK_COMMENT_RE.search(source, pos)
                if nested is None:
                    pos = length
                    break
                pos = nested.end()
                depth += 1 if nested.group(0) == "/*" else -1
            no_strings.append(" ")
            with_strings.append(" ")
        elif token.endswith("'"):
            no_strings.append("''")
            with_strings.append(token)
            pos = end
        else:
            no_strings.append('""')
            with_strings.append(token)
            pos = end
    return "".join(no_strings), "".join(with_strings)


def count_unsafe_tokens(source: str) -> int:
    """Count `unsafe` and unsafe-equivalent tokens outside comments and literals."""
    code_no_strings, _ = lex_rust(source)
    return sum(1 for _ in UNSAFE_EQUIV_RE.finditer(code_no_strings))


def _extract_balanced(text: str, open_pos: int) -> tuple[str, int] | None:
    """Extract balanced `(...)`, `[...]`, or `{...}` body from comment-stripped Rust."""
    pairs = {"(": ")", "[": "]", "{": "}"}
    opener = text[open_pos]
    closer = pairs.get(opener)
    if closer is None:
        return None
    depth = 1
    pos = open_pos + 1
    length = len(text)
    while pos < length and depth > 0:
        lit = LITERAL_RE.match(text, pos)
        if lit is not None:
            pos = lit.end()
            continue
        ch = text[pos]
        if ch == opener:
            depth += 1
        elif ch == closer:
            depth -= 1
            if depth == 0:
                return text[open_pos + 1 : pos], pos + 1
        pos += 1
    return None


def _split_top_level_commas(text: str) -> list[str]:
    """Split comment-stripped Rust argument list on top-level commas."""
    parts: list[str] = []
    start = 0
    depth = 0
    pos = 0
    length = len(text)
    while pos < length:
        lit = LITERAL_RE.match(text, pos)
        if lit is not None:
            pos = lit.end()
            continue
        ch = text[pos]
        if ch in "([{":
            depth += 1
        elif ch in ")]}":
            depth = max(0, depth - 1)
        elif ch == "," and depth == 0:
            parts.append(text[start:pos])
            start = pos + 1
        pos += 1
    parts.append(text[start:])
    return parts


def _extract_path_exprs_from_attr(attr_body: str) -> list[str]:
    """Extract all `path = <expr>` targets from a balanced attribute body (incl. `cfg_attr`)."""
    body = attr_body.strip()
    assign = PATH_ASSIGN_RE.match(body)
    if assign is not None:
        return [body[assign.end() :].strip()]
    cfg_head = CFG_ATTR_HEAD_RE.match(body)
    if cfg_head is not None:
        extracted = _extract_balanced(body, cfg_head.end() - 1)
        if extracted is None:
            return []
        inner, _ = extracted
        parts = _split_top_level_commas(inner)
        exprs: list[str] = []
        for nested in parts[1:]:
            exprs.extend(_extract_path_exprs_from_attr(nested))
        return exprs
    return []


def _decode_string_literal(expr: str) -> str | None:
    match = PLAIN_STRING_RE.match(expr)
    if match is None:
        return None
    if match.group(1) is not None:
        return bytes(match.group(1), "utf-8").decode("unicode_escape")
    return match.group(3)


def _resolves_inside_scanned(
    file_path: Path, rel_path: str, scanned: set[Path], scanned_dirs: set[Path]
) -> bool:
    # Rust resolves `include!` and non-inline `#[path]` relative to the current file's directory;
    # never accept a decoy under `file.with_suffix("")/rel`.
    candidate = (file_path.parent / rel_path).resolve()
    return candidate in scanned or candidate in scanned_dirs


def find_external_includes(
    file_path: Path,
    code_with_strings: str,
    scanned: set[Path],
    scanned_dirs: set[Path],
) -> set[str]:
    """Detect `include!` of OUT_DIR/external files and `#[path]` targets outside `scanned`."""
    findings: set[str] = set()
    pos = 0
    length = len(code_with_strings)
    while pos < length:
        match = SCAN_INCLUDE_ATTR_RE.search(code_with_strings, pos)
        if match is None:
            break
        if match.group("include") is not None:
            extracted = _extract_balanced(code_with_strings, match.end() - 1)
            pos = match.end()
            if extracted is None:
                findings.add("include!(unbalanced)")
                continue
            arg, _ = extracted
            literal = _decode_string_literal(arg)
            if literal is not None:
                if not _resolves_inside_scanned(file_path, literal, scanned, scanned_dirs):
                    findings.add("include!(external)")
            elif "OUT_DIR" in arg:
                findings.add("include!(OUT_DIR)")
            else:
                findings.add("include!(dynamic)")
        elif match.group("attr") is not None:
            extracted = _extract_balanced(code_with_strings, match.end() - 1)
            if extracted is None:
                pos = match.end()
                continue
            body, _ = extracted
            pos = match.end()
            for raw_expr in _extract_path_exprs_from_attr(body):
                literal = _decode_string_literal(raw_expr)
                if literal is not None:
                    if not _resolves_inside_scanned(file_path, literal, scanned, scanned_dirs):
                        findings.add("path-attr(external)")
                elif "OUT_DIR" in raw_expr:
                    findings.add("path-attr(OUT_DIR)")
                else:
                    findings.add("path-attr(dynamic)")
        else:
            pos = match.end()

    return findings


def collect_crate_rust_files(
    crate_dir: Path,
    target_src_paths: list[Path] | None = None,
) -> list[Path]:
    """Collect all `.rs` files in `crate_dir/src` plus every lib/proc-macro target root."""
    files: set[Path] = set()
    crate_root = crate_dir.resolve()
    src_dir = crate_root / "src"
    if src_dir.is_dir():
        for path in src_dir.rglob("*.rs"):
            if path.is_file():
                files.add(path.resolve())

    for raw_target in target_src_paths or []:
        target = raw_target.resolve()
        if not target.is_file():
            continue
        files.add(target)
        parent = target.parent
        if parent == src_dir:
            continue
        if parent == crate_root:
            # `[lib] path = "lib.rs"` in crate root: include sibling root `.rs` files
            # (excluding `build.rs`) and non-test subdirectories, without pulling in tests/.
            for child in crate_root.iterdir():
                if child.is_file() and child.suffix == ".rs" and child.name != "build.rs":
                    files.add(child.resolve())
                elif child.is_dir() and child.name not in NON_LIB_SUBDIRS and child != src_dir:
                    for nested in child.rglob("*.rs"):
                        if nested.is_file():
                            files.add(nested.resolve())
        elif parent.is_dir():
            for nested in parent.rglob("*.rs"):
                if nested.is_file():
                    files.add(nested.resolve())

    return sorted(files)


_UNSAFE_KEYWORDS = ("unsafe", "extern", "no_mangle", "export_name", "link_section", "global_asm")
_INCLUDE_KEYWORDS = ("include", "path")


def scan_crate(
    crate_dir: Path,
    target_src_paths: list[Path] | None = None,
) -> tuple[int, set[str]]:
    """Return `(unsafe_equiv_count, external_include_kinds)` for a crate."""
    files = collect_crate_rust_files(crate_dir, target_src_paths)
    scanned = set(files)
    scanned_dirs = {path.parent for path in files}
    total = 0
    include_kinds: set[str] = set()
    for path in files:
        text = path.read_text(encoding="utf-8", errors="replace")
        has_unsafe = any(kw in text for kw in _UNSAFE_KEYWORDS)
        has_include = any(kw in text for kw in _INCLUDE_KEYWORDS)
        if not (has_unsafe or has_include):
            continue
        code_no_strings, code_with_strings = lex_rust(text)
        if has_unsafe:
            total += sum(1 for _ in UNSAFE_EQUIV_RE.finditer(code_no_strings))
        if has_include:
            include_kinds.update(
                find_external_includes(path, code_with_strings, scanned, scanned_dirs)
            )
    return total, include_kinds


def _scan_crate_job(job: tuple[str, bool, Path, list[Path]]) -> tuple[int, set[str]]:
    return scan_crate(job[2], job[3])


def count_unsafe_in_crate(crate_dir: Path, target_src_paths: list[Path] | None = None) -> int:
    """Count unsafe-equivalent tokens across `src/` and all library/proc-macro targets."""
    count, _ = scan_crate(crate_dir, target_src_paths)
    return count


def candidate_registry_roots(env: dict[str, str] | None = None) -> list[Path]:
    """Return existing Cargo registry `src/*` roots from `CARGO_HOME` and `~/.cargo`."""
    env_map = os.environ if env is None else env
    cargo_homes: list[Path] = []
    if env_map.get("CARGO_HOME"):
        cargo_homes.append(Path(env_map["CARGO_HOME"]))
    home_cargo = Path.home() / ".cargo"
    if home_cargo not in cargo_homes:
        cargo_homes.append(home_cargo)
    roots: list[Path] = []
    for home in cargo_homes:
        reg_src = home / "registry" / "src"
        if reg_src.is_dir():
            for child in sorted(reg_src.iterdir()):
                if child.is_dir() and child not in roots:
                    roots.append(child)
    return roots


def resolve_crate_dir(pkg: dict, registry_roots: list[Path]) -> Path | None:
    """Locate the unpacked source directory for a Cargo metadata package."""
    manifest_dir = Path(pkg["manifest_path"]).parent
    if manifest_dir.is_dir():
        return manifest_dir
    if pkg.get("source") is None:
        return None
    dirname = f"{pkg['name']}-{pkg['version']}"
    for root in registry_roots:
        candidate = root / dirname
        if candidate.is_dir():
            return candidate
    return None


def resolve_target_paths(pkg: dict, crate_dir: Path) -> list[Path]:
    """Resolve lib/proc-macro target `src_path` entries against `crate_dir`."""
    manifest_dir = Path(pkg["manifest_path"]).parent
    result: list[Path] = []
    for target in pkg.get("targets", []):
        if not any(kind in LIB_TARGET_KINDS for kind in target.get("kind", [])):
            continue
        raw = Path(target["src_path"])
        if raw.is_file():
            result.append(raw)
            continue
        try:
            rel = raw.relative_to(manifest_dir)
        except ValueError:
            continue
        remapped = crate_dir / rel
        if remapped.is_file():
            result.append(remapped)
    return result


def normal_closure(metadata: dict, root_crate: str) -> list[dict]:
    """Return all packages in `root_crate`'s normal (runtime) dependency closure."""
    packages = {pkg["id"]: pkg for pkg in metadata["packages"]}
    nodes = {node["id"]: node for node in metadata["resolve"]["nodes"]}
    root_ids = [pkg["id"] for pkg in metadata["packages"] if pkg["name"] == root_crate]
    if not root_ids:
        raise ValueError(f"root crate {root_crate!r} not found in cargo metadata")
    visited: set[str] = set()
    stack = [root_ids[0]]
    while stack:
        current = stack.pop()
        if current in visited:
            continue
        visited.add(current)
        for dep in nodes[current]["deps"]:
            # `kind is None` selects normal (runtime) dependencies only.
            if any(dk.get("kind") is None for dk in dep.get("dep_kinds", [])):
                stack.append(dep["pkg"])
    return sorted(
        (packages[pid] for pid in visited),
        key=lambda pkg: (pkg["name"], pkg["version"]),
    )


def load_metadata(manifest_path: Path) -> dict:
    """Invoke `cargo metadata --locked --offline` for `manifest_path`."""
    result = subprocess.run(
        [
            "cargo",
            "metadata",
            "--manifest-path",
            str(manifest_path),
            "--locked",
            "--offline",
            "--format-version",
            "1",
        ],
        capture_output=True,
        text=True,
    )
    if result.returncode != 0:
        detail = (result.stderr or result.stdout or "").strip()
        raise RuntimeError(
            f"`cargo metadata --locked --offline` failed (exit {result.returncode}): {detail}"
        )
    return json.loads(result.stdout)


def audit_closure(
    metadata: dict,
    baseline: dict,
    registry_roots: list[Path] | None = None,
) -> tuple[int, str]:
    """Audit `metadata` against parsed `baseline` TOML. Returns `(exit_code, report)`."""
    root_crate = baseline.get("root", "dotaoss_server")
    allowed_crates: dict[str, int] = dict(baseline.get("crates", {}))
    allowed_includes: dict[str, list[str]] = {
        key: list(vals) for key, vals in baseline.get("reviewed_includes", {}).items()
    }
    roots = candidate_registry_roots() if registry_roots is None else registry_roots

    closure = normal_closure(metadata, root_crate)
    workspace_pkgs = [pkg for pkg in closure if pkg.get("source") is None]
    external_pkgs = [pkg for pkg in closure if pkg.get("source") is not None]

    failures: list[str] = []
    seen_unsafe_external: set[str] = set()
    seen_includes: dict[str, set[str]] = {}

    scan_jobs: list[tuple[str, bool, Path, list[Path]]] = []
    missing_external: list[str] = []
    for pkg in workspace_pkgs:
        key = f"{pkg['name']}@{pkg['version']}"
        crate_dir = resolve_crate_dir(pkg, roots)
        if crate_dir is None:
            failures.append(
                f"workspace crate {pkg['name']} source directory missing: {pkg['manifest_path']}"
            )
            continue
        scan_jobs.append((key, True, crate_dir, resolve_target_paths(pkg, crate_dir)))
    for pkg in external_pkgs:
        key = f"{pkg['name']}@{pkg['version']}"
        crate_dir = resolve_crate_dir(pkg, roots)
        if crate_dir is None:
            missing_external.append(key)
            continue
        scan_jobs.append((key, False, crate_dir, resolve_target_paths(pkg, crate_dir)))

    if len(scan_jobs) >= 8:
        workers = min(len(scan_jobs), max(1, min(8, os.cpu_count() or 4)))
        with ProcessPoolExecutor(max_workers=workers) as pool:
            scanned_results = list(pool.map(_scan_crate_job, scan_jobs))
    else:
        scanned_results = [_scan_crate_job(job) for job in scan_jobs]

    unpacked = 0
    unsafe_crates = 0
    for (key, is_workspace, _, _), (count, include_kinds) in zip(scan_jobs, scanned_results):
        if include_kinds:
            seen_includes[key] = include_kinds
        if is_workspace:
            if count > 0:
                name = key.split("@", 1)[0]
                failures.append(
                    f"workspace crate {name} has {count} unsafe-equivalent tokens (expected 0)"
                )
        else:
            unpacked += 1
            if count > 0:
                unsafe_crates += 1
                seen_unsafe_external.add(key)
                if key not in allowed_crates:
                    failures.append(
                        f"unreviewed unsafe-bearing crate {key}: {count} unsafe-equivalent tokens "
                        f"(not listed in tools/tcb.toml [crates])"
                    )
                elif count > allowed_crates[key]:
                    failures.append(
                        f"unsafe-equivalent token growth in {key}: {count} > baseline {allowed_crates[key]}"
                    )

    if missing_external:
        preview = ", ".join(missing_external[:8])
        more = f" (+{len(missing_external) - 8} more)" if len(missing_external) > 8 else ""
        failures.append(
            f"missing unpacked external registry sources ({len(missing_external)}/{len(external_pkgs)}): "
            f"{preview}{more} — run `cargo fetch --locked` so every TCB crate is audited"
        )

    # 3. Verify every crate with generated/external `include!` or `#[path]` is reviewed.
    for key, kinds in sorted(seen_includes.items()):
        sorted_kinds = sorted(kinds)
        if key not in allowed_includes:
            failures.append(
                f"unreviewed external/generated include in {key}: {sorted_kinds} "
                f"(add to tools/tcb.toml [reviewed_includes] after audit)"
            )
        else:
            extra = sorted(kinds - set(allowed_includes[key]))
            if extra:
                failures.append(
                    f"unreviewed include kind(s) in {key}: {extra} "
                    f"(baseline allows {sorted(allowed_includes[key])})"
                )

    # 4. Report stale entries when all external sources were present and audited.
    if not missing_external:
        for stale_key in sorted(set(allowed_crates) - seen_unsafe_external):
            failures.append(
                f"stale tools/tcb.toml [crates] entry {stale_key} "
                f"(no longer in closure or has 0 unsafe-equivalent tokens)"
            )
        for stale_key in sorted(set(allowed_includes) - set(seen_includes)):
            failures.append(
                f"stale tools/tcb.toml [reviewed_includes] entry {stale_key} "
                f"(no longer in closure or no longer uses external/generated includes)"
            )

    if failures:
        lines = [
            f"tcb_audit: FAILED ({len(failures)} violation(s) across {root_crate} closure):",
            *(f"  - {item}" for item in failures),
        ]
        return 1, "\n".join(lines)

    return (
        0,
        f"tcb_audit: ok ({root_crate}: {len(workspace_pkgs)} workspace crates with 0 unsafe, "
        f"{unpacked}/{len(external_pkgs)} external crates audited, "
        f"{unsafe_crates} unsafe-bearing within baseline, "
        f"{len(seen_includes)} reviewed external/OUT_DIR include crates)",
    )


def render_baseline(metadata: dict, root_crate: str, registry_roots: list[Path] | None = None) -> str:
    """Generate a deterministic `tools/tcb.toml` baseline from current unpacked sources."""
    roots = candidate_registry_roots() if registry_roots is None else registry_roots
    closure = normal_closure(metadata, root_crate)
    crate_entries: list[tuple[str, int]] = []
    include_entries: list[tuple[str, list[str]]] = []
    for pkg in closure:
        key = f"{pkg['name']}@{pkg['version']}"
        crate_dir = resolve_crate_dir(pkg, roots)
        if crate_dir is None:
            raise RuntimeError(
                f"cannot generate baseline: source directory not unpacked for {key}"
            )
        count, include_kinds = scan_crate(crate_dir, resolve_target_paths(pkg, crate_dir))
        if pkg.get("source") is not None and count > 0:
            crate_entries.append((key, count))
        if include_kinds:
            include_entries.append((key, sorted(include_kinds)))
    crate_entries.sort()
    include_entries.sort()
    header = [
        "# Trusted Computing Base (TCB) unsafe-equivalent token baseline for `dotaoss_server`.",
        "# Checked by `tools/tcb_audit.py` (wired into `tools/gate.sh`).",
        "#",
        "# `[crates]` records the reviewed upper bound on unsafe-equivalent Rust tokens",
        "# (`unsafe`, `extern \"...\" {` / `extern {`, `#[no_mangle]`, `#[export_name]`,",
        "# `#[link_section]`, `global_asm!`) outside comments and string/char literals",
        "# across `src/**/*.rs` and every lib/proc-macro target root in `dotaoss_server`'s",
        "# normal dependency closure. Workspace crates in the closure must stay at 0.",
        "#",
        "# `[reviewed_includes]` lists every crate in the closure whose scanned sources",
        "# use `include!` of `OUT_DIR` / dynamic paths or `#[path]` / `include!` pointing",
        "# outside scanned `.rs` files. Any new crate, growth, missing source, or stale",
        "# entry fails the audit loudly.",
        "#",
        "# Inherent limits: Rust source scanning cannot see `unsafe` tokens synthesized",
        "# dynamically by proc-macros (e.g. `Ident::new(\"unsafe\", ...)`), nor non-Rust",
        "# C/assembly code in `ring` and `zstd-sys` (confined by `deny.toml` and exercised",
        "# by the nightly ASan/UBSan lane).",
        "",
        f'root = "{root_crate}"',
        "",
        "[crates]",
    ]
    crate_lines = [f'"{key}" = {count}' for key, count in crate_entries]
    include_header = ["", "[reviewed_includes]"]
    include_lines = [
        f'"{key}" = [{", ".join(json.dumps(k) for k in kinds)}]'
        for key, kinds in include_entries
    ]
    return "\n".join([*header, *crate_lines, *include_header, *include_lines]) + "\n"


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--manifest-path",
        type=Path,
        default=ROOT / "Cargo.toml",
        help="Workspace Cargo.toml path (default: repo root)",
    )
    parser.add_argument(
        "--baseline",
        type=Path,
        default=DEFAULT_BASELINE,
        help="Path to tcb.toml baseline (default: tools/tcb.toml)",
    )
    parser.add_argument(
        "--write-baseline",
        action="store_true",
        help="Regenerate tools/tcb.toml from current unpacked registry sources",
    )
    args = parser.parse_args(argv)

    try:
        metadata = load_metadata(args.manifest_path)
    except RuntimeError as error:
        print(f"tcb_audit: FAILED: {error}", file=sys.stderr)
        return 1

    if args.write_baseline:
        root_crate = "dotaoss_server"
        if args.baseline.is_file():
            root_crate = tomllib.loads(args.baseline.read_text(encoding="utf-8")).get(
                "root", root_crate
            )
        try:
            content = render_baseline(metadata, root_crate)
        except RuntimeError as error:
            print(f"tcb_audit: FAILED: {error}", file=sys.stderr)
            return 1
        args.baseline.write_text(content, encoding="utf-8")
        print(f"tcb_audit: wrote baseline to {args.baseline}")
        return 0

    baseline = tomllib.loads(args.baseline.read_text(encoding="utf-8"))
    code, report = audit_closure(metadata, baseline)
    stream = sys.stderr if code != 0 else sys.stdout
    print(report, file=stream)
    return code


if __name__ == "__main__":
    raise SystemExit(main())
