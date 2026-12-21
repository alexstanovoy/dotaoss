# Contributing to DotaOSS

Thank you for your interest in contributing to `DotaOSS`. See [DEVELOPMENT.md](DEVELOPMENT.md) for the crate architecture, protocol contract, `BUILD_ID`, and determinism invariants.

## Prerequisites

- Rust `stable` (MSRV `1.100`, edition `2024`; `rust-toolchain.toml` specifies `rustfmt`, `clippy`, and the `wasm32-unknown-unknown` target).
- Kani `0.68.0` (`cargo install --locked kani-verifier --version 0.68.0 && cargo kani setup`) when running `tools/kani.sh`, `tools/extended_gate.sh` (unless `SKIP_KANI=1`), or `tools/gate.sh` on changes affecting `dotaoss_proto`, `dotaoss_wire`, `dotaoss_core`, or `tools/kani.sh`.
- Sibling checkouts `../heatel`, `../radovid`, and `../dotadem` beside this repository.
- No Dota 2 installation is needed to build or run matches; only the offline data importers (`tools/import_items`, `tools/import_map`) read a local install via `heatel`. Never commit Valve game assets.

## Development Workflow

Use the smallest feedback loop that covers your change:

1. **Focused test or module:**
   ```sh
   tools/test-fast.sh -p <crate> -- <filter>
   ```
   `tools/test-fast.sh` runs `cargo test --profile test-fast` with `RUSTC_WRAPPER=""` so incremental compilation stays active while keeping `opt-level = 3`, `debug-assertions`, and `overflow-checks`.

2. **Affected subsystem groups:**
   ```sh
   python3 tools/test_groups.py plan
   python3 tools/test_groups.py run --affected --fast-only
   ```

3. **Before hand-off (`tools/precheck.sh`):**
   Runs clippy, feature-fork checks, source-level test-group checks, fuzz-target compilation checks, affected test groups, pending parity contracts, and wasm32 checks.

4. **Merge gate (`tools/gate.sh`):**
   Runs the full verification matrix (`test-release`, `release` server checks, the panic audit of what peers send, `kani-fast` via `tools/kani.sh --lane gate` when `dotaoss_proto`/`dotaoss_wire`/`dotaoss_core` or the runner changes or `GATE_FULL=1`, `cargo deny check`, importers, and formatting). Use `GATE_FULL=1 tools/gate.sh` to force every group regardless of diff. Use `tools/extended_gate.sh` for allocation budgets, `kani-ext` (`tools/kani.sh --lane ext`; skip with `SKIP_KANI=1`), and Workshop 5v5 determinism verification.

## Key Invariants

- **Test group routing (`tools/test_groups.toml`):** Every test must belong to exactly one group and every tracked file must be routed. After adding, moving, or removing files or tests, verify with:
  ```sh
  python3 tools/test_groups.py check --all
  ```
- **Unified test features (`crates/dotaoss_dev_features`):** All workspace test builds must resolve shared third-party dependencies with one consistent feature set so dependencies are compiled once. Verify with:
  ```sh
  python3 tools/feature_forks.py
  ```
- **Determinism:** Simulation and protocol crates deny floating-point arithmetic (`clippy::float_arithmetic = "deny"`), avoid wall-clock time, and use fixed-point `Fixed` (Q16.16), `u16` brad angles, and `ChaCha8Rng` streams.
- **Append-only wire & IDs:** Never renumber or reuse IDs in `crates/dotaoss_proto/registry/ids.txt` or enum/struct field positions in `wire.txt`. `dotaoss_core::BUILD_ID` (and its 64-bit `BUILD_FINGERPRINT` prefix) are derived automatically by `dotaoss_core/build.rs`.
- **Reproduce-first bug fixes:** Include a deterministic test (no wall-clock sleeps) that reproduces the bug before fixing it.

## Code Checks

Before opening a pull request, ensure the following pass cleanly:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy -p dotaoss_lua --all-targets --all-features -- -D warnings
cargo clippy -p dotaoss_client --no-default-features --all-targets -- -D warnings
python3 tools/test_groups.py check --all
python3 tools/feature_forks.py
tools/ignored_audit.sh
python3 tools/panic_audit.py
fuzz/fuzz.sh check
crates/dotaoss_lua/fuzz/fuzz.sh check
tools/kani.sh --lane gate
cargo deny check
```
