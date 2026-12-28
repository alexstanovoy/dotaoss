# Development Guide

Thank you for your interest in contributing to DotaOSS! This document covers the project's goals, non-goals, engineering principles, development workflow, and verification gates. For the crate layout, wire protocol, and server architecture, see [DotaOSS structure](structure.md).

## Goals

- **Faithful Dota 2 (`7.42a`) simulation.** Clean-room, deterministic 30 Hz reimplementation targeting full mechanical parity across all 128 heroes, items, neutral creeps, map geometry, and game modes (`default`, `solo_mid`, `hero_demo`, `captains_mode`, `ability_draft`).
- **Fair, authoritative server.** The server enforces Fog of War strictly before anything touches the wire and validates every order against live rules, preventing maphacks and illegal state manipulation.
- **Security first.** Untrusted inputs — client orders, network frames, replay files, and bot scripts — are treated as hostile by default and protected with compile-time invariants, panic-free binary audits, bounded model checking, and continuous fuzzing.
- **First-class bot and research ecosystem.** Clean Rust SDKs for scripted and deep-learning bots, high-throughput vectorized in-process simulation (`dotaoss_gym`), and Steam Workshop Lua bot support via [`luagee`](https://github.com/alexstanovoy/luagee).
- **Performance and efficiency.** Execution orders of magnitude faster than real time with zero steady-state heap allocation on hot simulation paths.
- **Portable core.** Protocol, rules, replay playback, and client session logic compile cleanly to both native targets and `wasm32` (powering browser play via [`gemdota`](https://github.com/alexstanovoy/gemdota)).

## Non-Goals

- **Custom games and arbitrary mod scripting.** DotaOSS is specialized for Dota 2; general-purpose custom game runtimes are not planned.
- **Shipping Valve assets.** DotaOSS ships zero Valve assets and requires no Dota 2 installation to build, test, or run matches.
- **Matchmaking, accounts, or ranking services.** The server runs one match per process using pre-provisioned slot keys and exposes a minimal launcher contract; matchmaking lives outside this repository.
- **Rendering and UI.** Human-facing graphics, audio, and HUD live in [`gemdota`](https://github.com/alexstanovoy/gemdota).

## Engineering Principles

### Security by construction

A single crash or memory-safety bug in a network handler or parser can kill an active match server or a browser client. Every boundary accepting untrusted bytes follows four layers of defense:

1. **Prevent by construction.** Strict crate boundaries (`tools/crate_graph.py`), `default-features = false` everywhere, bounded collection limits in `dotaoss_proto::limits`, and `clippy` lints catching panicking arithmetic, unchecked slicing, and forbidden primitives at compile time.
2. **Prove panic-freedom on linked code.** `tools/panic_audit.py` inspects the linked `x86_64` binary to verify that no peer-supplied bytes can reach a panic anywhere in DotaOSS, its dependencies, or `std`.
3. **Verify invariants with a model checker.** Critical protocol, framing, visibility, and admission paths are proved with Kani (`tools/kani.sh`), requiring satisfied `kani::cover!` reachability checks and bounded CBMC complexity (`tools/kani_budgets.tsv`).
4. **Fuzz aggressively.** Continuous libFuzzer + AddressSanitizer targets exercise wire decoding, replay parsing, order admission, and Lua sandboxing as a final line of defense.

### Determinism ("Dota-as-chess")

Given the same seed and sequence of orders, every match produces the exact same state bit-for-bit across operating systems and architectures (`x86_64`, `aarch64`, `wasm32`):

- **No floating-point math** in simulation or protocol crates (`clippy::float_arithmetic = "deny"`). Coordinates and stats use fixed-point `Fixed` (Q16.16 `i32` with `i64` intermediates), angles use `u16` binary radians, and distances compare squared magnitudes.
- **No wall clock** in simulation or tests. Simulation time advances exclusively in `30 Hz` ticks.
- **No nondeterministic containers or hashers.** `HashMap` and `HashSet` are denied in deterministic crates; entities iterate by slot, hashing uses FNV-1a, and randomness uses purpose-split `ChaCha8Rng` streams (plus Dota's pseudo-random distribution per source).
- **Order-independent fairness.** Spawn order never grants a priority advantage: systems alternate traversal direction via a per-tick coin flip, simultaneous impacts resolve in a freshly drawn order, and ties break via seeded hashes.
- **Whole-match regression pins.** `tools/pins.py` verifies exact `World::hash()` and output digests on full multi-hero coverage and Workshop bot matches.

### Test-first and oracle-verified parity

- **Reproduce first, fix second.** Every bug fix or mechanic change begins with a deterministic test that reproduces the defect before the fix is implemented.
- **Black-box causal E2E suites.** Behavioral suites in `dotaoss_scenarios` drive matches exclusively through the public wire/session boundary (`dotaoss_testkit`) — issuing `Order`/`Cheat` messages and inspecting filtered `WorldView` snapshots and `EventKind` streams through real `ClientSession` and `TeamProjector` instances rather than poking into internal ECS tables.
- **Empirical Dota 2 verification.** Gameplay formulas, timings, and edge cases are verified against a local Dota 2 installation using deterministic VScript harnesses in `dotaoss_testkit`, never guessed from memory or third-party wikis.
- **Zero wall-clock flakiness.** Tests never sleep or compare real elapsed time. Async and network tests advance virtual clocks (`VirtualClock`, `HeldTime`, paused `tokio` runtime) bounded only by `dotaoss_dev_features::hang_guard()`. `tools/no_wall_clock_tests.py` enforces this on every Rust and Python test.

### Performance and data hygiene

- **Data lives in `dotaoss_data`, never in systems.** Static hero, ability, item, unit, and map constants are separated from simulation logic; `tools/no_systems_gameplay_consts.py` and `tools/no_hand_unitdefs.py` reject hardcoded gameplay numbers in systems.
- **Zero steady-state allocation.** Hot simulation tick loops and snapshot projections reuse pre-allocated buffers and are guarded by `alloc_budgets` tests.
- **Sandboxed Lua bots via `luagee`.** Steam Workshop Dota 2 Lua scripts execute through `dotaoss_bridge` on [`luagee`](https://github.com/alexstanovoy/luagee), which supports both interpreted and ahead-of-time (AOT) compiled execution with identical deterministic fuel accounting and results.

## Prerequisites

- **Rust stable** (`rust-toolchain.toml`, Rust edition `2024`, with `rustfmt`, `clippy`, and `wasm32-unknown-unknown` installed).
- **Kani** (exact pinned version checked by `tools/kani.sh`) when modifying verified crates (`dotaoss_proto`, `dotaoss_wire`, `dotaoss_core`, `dotaoss_world`) or running `tools/gate full`.
- **Optional sibling checkouts** (only for offline tooling and `.dem` conversion):
  - `../heatel` for regenerating static tables from a local Dota 2 install (`tools/import_map`, `tools/import_items`).
  - `../dotadem` for building and testing `dotaoss_dem_convert`.
- **No Dota 2 installation** is needed to build, test, or run matches. Never commit Valve game assets.

## Quick Start

1. **Run a self-contained in-process lockstep duel:**

   ```sh
   cargo run --release -p dotaoss_server --example local_match
   ```

   Pass `-- --replay match.drp` to write a replay.

2. **Run a Solo Mid server with the built-in bot or SDK example:**

   ```sh
   # Terminal 1: authoritative server with one idle opponent seat
   cargo run --release -p dotaoss_server -- --map dota --rules solo_mid --mode lockstep --dummy-seat

   # Terminal 2: built-in StockBot CLI
   cargo run --release -p dotaoss_bot --features cli -- --address 127.0.0.1:4455

   # Or the minimal Rust SDK example
   cargo run --release -p dotaoss_bot_sdk --features play --example attack_move
   ```

3. **Run parallel in-process matches with `dotaoss_gym`:**

   ```sh
   cargo run --release -p dotaoss_gym --example random_duel -- --slots 8 --workers 2 --decisions 300
   ```

4. **Run Steam Workshop Lua bots (`dotaoss_lua`):**

   See [`crates/dotaoss_lua/README.md`](../crates/dotaoss_lua/README.md) for host flags and bot-pack commands.

5. **Inspect server flags and the wire contract:**

   ```sh
   cargo run --release -p dotaoss_server -- --help
   cargo doc -p dotaoss_proto --open
   ```

## Development Workflow

Always iterate in the tightest loop that validates your change, then widen before opening or merging a pull request:

1. **Focused unit or scenario test:**

   ```sh
   cargo test --profile test-release -p <crate> -- <filter>
   ```

   Using `--profile test-release` shares compiled artifacts with the gate scripts.

2. **Affected subsystem groups:**

   ```sh
   python3 tools/test_groups.py list
   python3 tools/test_groups.py plan
   python3 tools/test_groups.py run --affected --fast-only
   ```

3. **Standard gate (before opening a PR):**

   ```sh
   tools/gate
   ```

   Runs static invariants, `clippy` (with `-D warnings`), affected test groups, Kani `gate` proofs, panic audits, and fuzz smoke budgets for changed crates. Passing steps are cached per tree state, so re-running after a fix executes only what remains. Useful flags:
   - `tools/gate --dry-run` — show which steps will run and why.
   - `tools/gate --only <step>` — iterate on one step (e.g. `tools/gate --only clippy`).
   - `tools/gate --wasm` — include `wasm32-unknown-unknown` checks for browser-compatible crates.
   - `tools/gate --again` / `--all` — bypass cache or check the entire workspace.

4. **Extended gate (before merging):**

   ```sh
   tools/gate extended --wasm
   ```

   Expands coverage to every downstream consumer crate, full coverage pins, Workshop pin prefix, `[profile.bench]` digest checks, AddressSanitizer fuzz targets, steady-state allocation budgets, Kani `ext` lane, and multi-threaded network stress tests (`tools/stress_tests.py`).

5. **Full release gate:**

   ```sh
   tools/gate full
   ```

   Checks the entire workspace regardless of diff, including the full 36,000-tick Workshop match, all Kani lanes (`--again`), and debug + release `wasm32` builds.

## Key Invariants and Static Gates

`tools/gate` enforces the following automatically; keep them in mind while designing changes:

- **Crate dependency DAG (`tools/crate_graph.py`):** Every crate declares `default = []` and may depend only on explicitly permitted workspace layers. Adding a new crate or edge requires updating `tools/crate_graph.py`.
- **Unified test features (`crates/dotaoss_dev_features`):** Every workspace crate includes `dotaoss_dev_features` as a dev-dependency so shared third-party crates compile once with a single feature set. Verify with `python3 tools/feature_forks.py`.
- **Complete test routing (`tools/test_groups.toml`):** Every tracked file and every test belongs to exactly one group. After adding, moving, or deleting tests or files, run `python3 tools/test_groups.py check --all`.
- **No unmanaged `#[ignore]` (`tools/ignored_audit.sh`):** Any ignored test must belong to an explicit allowlisted category (manual recorders, local-only conformance tests gated on environment variables, or explicitly scheduled ignored groups).
- **Protocol v2 freeze (`crates/dotaoss_proto/registry/`):**
  - `ids.txt` and `wire.txt` are strictly append-only; never renumber, reorder, or reuse an ID, struct field, or enum variant.
  - Any additive change to `wire.txt` must bump `WireRevision::CURRENT.minor`, append the new `wire.txt` and fixture SHA-256 hashes to `wire-revisions.txt`, and commit a matching forever-read fixture `registry/fixtures/rev_<epoch>_<minor>.bin`.
  - Adding a `ClientMsg`, `Order`, `SeatOrder`, or `Cheat` variant also requires a matching Kani decoder arm in `crates/dotaoss_proto/src/proofs.rs` (checked by `tools/test_kani_gate.py`).
- **Panic-free peer entrypoints (`tools/panic_audit.py`):** Register any new function decoding untrusted network/file bytes in `tools/panic_audit/src/main.rs` and `entrypoints.toml`. Avoid unchecked indexing, overflowing arithmetic, `format!`, and `Duration` math on message-driven paths.
- **No hardcoded gameplay constants (`tools/no_systems_gameplay_consts.py`, `tools/no_hand_unitdefs.py`):** Define hero, ability, item, and unit parameters in `dotaoss_data` (or via the offline importers), not inline in `dotaoss_sim` or hero kits.
- **No wall-clock tests (`tools/no_wall_clock_tests.py`):** Use simulated clocks and causal waits; `tools/wall_clock_escapes.json` may only shrink.
- **Bridge mapping coverage:** Any new hero, ability, item, modifier, or unit added to `dotaoss_data` must also be mapped cleanly in `dotaoss_bridge` so `dotaoss_lua` and `dotaoss_dem_convert` stay free of blind spots.

## Adding a Hero, Ability, or Item

1. **IDs (`dotaoss_proto`):** Append the Dota internal key (e.g. `npc_dota_hero_nevermore`, `item_blink`) to `crates/dotaoss_proto/registry/ids.txt` (and custom Rust identifier spelling in `rust-names.txt` if needed).
2. **Static data (`dotaoss_data`):** Add or regenerate the hero, ability, item, or unit table rows from Dota 2 data (`tools/import_items`, `tools/import_map`) and follow the rustdoc checklists on `dotaoss_data` and `dotaoss_core`.
3. **Simulation behavior (`crates/kits/dotaoss_kit01..10` / `dotaoss_sim`):** Implement hero-specific hooks in the assigned kit crate using shared `dotaoss_sim` primitives (never store hidden map objects outside shared `Unit`/`Projectile`/`GroundZone` pools, and never depend on another kit crate).
4. **Dota 2 bridge (`dotaoss_bridge`):** Register bidirectional mappings so Lua Workshop bots and `.dem` replay conversion recognize the new entity/ability/item.
5. **Tests:** Add deterministic black-box E2E tests in `dotaoss_scenarios` covering gameplay behavior, Fog-of-War privacy, and replay parity, and route new files in `tools/test_groups.toml`.

## Determinism Pins and Profiling

- **Diagnosing pin diffs:** If a rule fix changes whole-match hashes in `tools/coverage_determinism_pins.json` or `tools/workshop_determinism_pin.json`, inspect the exact first divergent tick using `tools/bisect_coverage_determinism.py` or `tools/bisect_workshop_determinism.py`.
- **Re-pinning:** Never silently re-pin a changed hash. Explain the root cause and first divergent tick in the PR description, then regenerate pins via `tools/pins.py record coverage|workshop` (which requires two bit-identical passes) and verify in a fresh process with `tools/pins.py verify`.
- **Profiling and PGO:** Enable `--features phase-profile` on `dotaoss_server` to time simulation tick phases. For profile-guided release builds verified against determinism pins, run:

  ```sh
  tools/build_pgo.sh build
  tools/build_pgo.sh verify
  ```

## Code Quality Checklist

Before opening a pull request:

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo deny check
tools/gate --wasm
```

All four must pass cleanly (and `tools/gate extended --wasm` must report `GATE-OK` before merge).
