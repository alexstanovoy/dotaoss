# Contributing to DotaOSS

Thank you for your interest in contributing to `DotaOSS`. See [DEVELOPMENT.md](DEVELOPMENT.md) for the crate architecture, protocol contract, `BUILD_ID`, and determinism invariants.

## Prerequisites

- Rust `stable` (MSRV `1.100`, edition `2024`; `rust-toolchain.toml` specifies `rustfmt`, `clippy`, and the `wasm32-unknown-unknown` target).
- Kani `0.68.0` (`cargo install --locked kani-verifier --version 0.68.0 && cargo kani setup`) when a change affects `dotaoss_proto`, `dotaoss_wire`, `dotaoss_core`, `dotaoss_sim` or the Kani runner (`tools/kani.sh`), and for `tools/gate full`.
- Sibling checkouts `../heatel`, `../radovid`, and `../dotadem` beside this repository.
- No Dota 2 installation is needed to build or run matches; only the offline data importers (`tools/import_items`, `tools/import_map`) read a local install via `heatel`. Never commit Valve game assets.

## Development Workflow

Use the smallest feedback loop that covers your change:

1. **Focused test or module:**
   ```sh
   cargo test --profile test-release -p <crate> -- <filter>
   ```
   `dotaoss_world`'s internal simulation unit tests require `--features testing` (without it, `cargo test -p dotaoss_world --lib` only runs the facade `sim_identity_tests`):
   ```sh
   cargo test --profile test-release -p dotaoss_world --features testing --lib -- <filter>
   ```

2. **Affected subsystem groups:**
   ```sh
   python3 tools/test_groups.py plan
   python3 tools/test_groups.py run --affected --fast-only
   ```

3. **When the change is done:**
   ```sh
   tools/gate
   ```
   It checks the crates your change touches and remembers what passed with the same tree, so running it again after a failure
   costs only what is left. `tools/gate --dry-run` says what would run.

4. **Before a merge:**
   ```sh
   tools/gate extended
   ```
   It goes on with every crate that builds on yours and with what takes longer. `--wasm` adds the browser's builds, and
   `tools/gate full` is for releases. [DEVELOPMENT.md](DEVELOPMENT.md#tests) describes the steps.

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
- **Reproduce-first bug fixes:** Include a deterministic test that reproduces the bug before fixing it.
- **No wall clock in tests:** No sleeps, elapsed-time checks or short timeouts. Verify with:
  ```sh
  python3 tools/no_wall_clock_tests.py
  ```

## Code Checks

Before opening a pull request, `tools/gate` must print `GATE-OK`, and before it is merged `tools/gate extended` must. To run
one of the steps while working on it:

```sh
tools/gate --only clippy
```
