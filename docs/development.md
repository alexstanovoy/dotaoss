# Development Guide

Thank you for your interest in contributing to DotaOSS! This document covers the project's goals, non-goals, engineering principles, development workflow, and verification gates. For the crate layout, wire protocol, and server architecture, see [DotaOSS structure](structure.md).

## Goals

- **Faithful Dota 2 (`7.42a`) simulation**. Clean-room, deterministic 30 Hz reimplementation targeting full mechanical parity across all 128 heroes, items, neutral creeps, map geometry, and game modes (`default`, `solo_mid`, `hero_demo`, `captains_mode`, `ability_draft`).
- **Fair server**. The server enforces Fog of War strictly before anything touches the wire and validates every order against live rules, preventing maphacks and illegal state manipulation.
- **Security first**. Untrusted inputs — client orders, network frames, replay files, and bot scripts — are treated as hostile by default and protected with compile-time invariants, panic-free binary audits, bounded model checking, and continuous fuzzing.
- **First-class bot and research ecosystem**. Clean Rust SDKs for scripted and deep-learning bots, high-throughput vectorized in-process simulation (`dotaoss_gym`), and Steam Workshop Lua bot support via [`luagee`](https://github.com/alexstanovoy/luagee).
- **Performance and energy efficiency**. Execution orders of magnitudes faster than real time with zero steady-state heap allocation on hot simulation paths.
- **Portable core**. Protocol, rules, replay playback, and client session logic compile cleanly to both native targets and `wasm32` (powering browser play via [`gemdota`](https://github.com/alexstanovoy/gemdota)).

## Non-Goals

- **Custom games and arbitrary mod scripting**. DotaOSS is specialized for Dota 2; general-purpose custom game runtimes are not planned.
- **Shipping Valve assets**. DotaOSS ships zero Valve assets and requires no Dota 2 installation to build, test, or run matches.
- **Matchmaking, accounts, or ranking services**. The server runs one match per process using pre-provisioned slot keys and exposes a minimal launcher contract; matchmaking lives outside this repository.
- **Rendering and UI**. Human-facing graphics, audio, and HUD live in [`gemdota`](https://github.com/alexstanovoy/gemdota).

## Engineering Principles

### Security by construction

A single crash or memory-safety bug in a network handler or parser can kill an active match server or a browser client. Every boundary accepting untrusted bytes follows four layers of defense:

1. **Prevent by construction**. Strict crate boundaries (`tools/crate_graph.py`), `default-features = false` everywhere, bounded collection limits in `dotaoss_proto::limits`, and `clippy` lints catching panicking arithmetic, unchecked slicing, and forbidden primitives at compile time.
2. **Prove panic-freedom on linked code**. `tools/panic_audit.py` inspects the linked `x86_64` binary to verify that no peer-supplied bytes can reach a panic anywhere in DotaOSS, its dependencies, or `std`.
3. **Verify invariants with a model checker**. Critical protocol, framing, visibility, and admission paths are proved with Kani (`tools/kani.sh`), requiring satisfied `kani::cover!` reachability checks and bounded CBMC complexity (`tools/kani_budgets.tsv`).
4. **Fuzz aggressively**. Continuous libFuzzer + AddressSanitizer targets exercise wire decoding, replay parsing, order admission, and Lua sandboxing as a final line of defense.

### Determinism ("Dota-as-chess")

Given the same seed and sequence of orders, every match produces the exact same state bit-for-bit across operating systems and architectures (`x86_64`, `aarch64`, `wasm32`):

- **No floating-point math** in simulation or protocol crates (`clippy::float_arithmetic = "deny"`). Coordinates and stats use fixed-point `Fixed` (Q16.16 `i32` with `i64` intermediates), angles use `u16` binary radians, and distances compare squared magnitudes.
- **No wall clock** in simulation or tests. Simulation time advances exclusively in `30 Hz` ticks.
- **No nondeterministic containers or hashers**. `HashMap` and `HashSet` are denied in deterministic crates; entities iterate by slot, hashing uses FNV-1a, and randomness uses purpose-split `ChaCha8Rng` streams (plus Dota's pseudo-random distribution per source).
- **Order-independent fairness**. Spawn order never grants a priority advantage: systems alternate traversal direction via a per-tick coin flip, simultaneous impacts resolve in a freshly drawn order, and ties break via seeded hashes.
- **Whole-match regression pins**. `tools/pins.py` verifies exact `World::hash()` and output digests on full multi-hero coverage and Workshop bot matches.

### Test-first and oracle-verified parity

- **Reproduce first, fix second**. Every bug fix or mechanic change begins with a deterministic test that reproduces the defect before the fix is implemented. Gameplay scenarios take priority when possible as a means of testing.
- **Black-box causal E2E suites**. Behavioral suites in `dotaoss_scenarios` drive matches exclusively through the public wire/session boundary (`dotaoss_testkit`) — issuing `Order`/`Cheat` messages and inspecting filtered `WorldView` snapshots and `EventKind` streams through real `ClientSession` and `TeamProjector` instances rather than poking into internal ECS tables.
- **Empirical Dota 2 verification**. Gameplay formulas, timings, and edge cases are verified against a local Dota 2 installation using deterministic VScript harnesses in `dotaoss_testkit`, never guessed from memory or third-party wikis.
- **Zero wall-clock flakiness**. Tests never sleep or compare real elapsed time. Async and network tests advance virtual clocks (`VirtualClock`, `HeldTime`, paused `tokio` runtime) bounded only by `dotaoss_dev_features::hang_guard()`. `tools/no_wall_clock_tests.py` enforces this on every Rust and Python test.

### Performance and data hygiene

- **Data lives in `dotaoss_data`, never in systems**. Static hero, ability, item, unit, and map constants are separated from simulation logic; `tools/no_systems_gameplay_consts.py` and `tools/no_hand_unitdefs.py` reject hardcoded gameplay numbers in systems.
- **Zero steady-state allocation**. Hot simulation tick loops and snapshot projections reuse pre-allocated buffers and are guarded by `alloc_budgets` tests.
- **Sandboxed Lua bots via `luagee`**. Steam Workshop Dota 2 Lua scripts execute through `dotaoss_bridge` on [`luagee`](https://github.com/alexstanovoy/luagee), which supports both interpreted and ahead-of-time (AOT) compiled execution with identical deterministic fuel accounting and results.

## Protocol v2 and Identity

### Append-only registries

Postcard serializes enum variants and struct fields by position, so wire compatibility is enforced by append-only registries under `crates/dotaoss_proto/registry/`:

- `ids.txt`: Maps every ID across the six ID spaces (heroes, abilities, items, effects, neutrals, units) to its Dota internal key. IDs are strictly append-only; retired IDs are never reused. `rust-names.txt` records non-default Rust constant names.
- `wire.txt`: Records every wire enum variant index and struct field order.
- `wire-revisions.txt` and `fixtures/rev_<epoch>_<minor>.bin`: Immutable SHA-256 log pinning both `wire.txt` and a forever-read binary replay fixture for every released minor revision (`2.0`, `2.1`, ...). CI rejects any change to `wire.txt` that does not bump `WireRevision::CURRENT.minor`, append its hashes, and commit a round-trip fixture.

### Wire preamble vs. replay header

- **Live connections (40-byte preamble)**: Both peers exchange `8B b"DOTAOSS1" || 32B BUILD_ID` before decoding any postcard frame. A mismatch closes immediately and prints both 12-hex build prefixes, preventing silent mid-match desyncs.
- **Replays (56-byte `ReplayHeader`)**: Every `.drp` file starts with `8B b"DOTAOSSR" || 2B epoch || 2B minor || 12B ReplayIdCounts || 32B build_id` before its Zstandard stream. Replay compatibility is checked solely against `WireRevision` (`reader.epoch == file.epoch && reader.minor >= file.minor`) and `ReplayIdCounts`, so older `.drp` recordings stay readable across gameplay/rule updates while `build_id` preserves exact provenance.

### Content-derived `BUILD_ID`

`dotaoss_core::BUILD_ID` is a deterministic SHA-256 (`"dotaoss-build/v1"`) computed at compile time by `dotaoss_core/build.rs` over `wire.txt`, generated ID/table sources, and AST-canonicalized (`syn`/`prettyplease`) production rule modules (`dotaoss_proto`, `dotaoss_data`, `dotaoss_core`, `dotaoss_sim`, `dotaoss_kit01..10`, and rule modules of `dotaoss_world`). Comments, documentation, pure lint attributes, tests, timestamps, machine paths, and server transport/CLI plumbing do not affect `BUILD_ID`. `dotaoss_core::BUILD_FINGERPRINT` (`u64`, printed by `dotaoss_server --wire-fingerprint`) exposes its 64-bit prefix for external launchers.

## Server Architecture

`dotaoss_server` hosts one lobby and one match per process, then exits (`dotaoss_server --help` lists every flag).

### Dual-port networking and authentication

- **Browser + native transports concurrently**: A single `dotaoss_server` instance serves browser clients over **WebSocket / TLS 1.3 (`wss://`)** and native clients/bots over an **encrypted UDP port** simultaneously (with plain loopback TCP/WS available for local development; non-loopback binds require TLS/encryption unless explicitly overridden with `--insecure-plaintext`).
- **Pre-provisioned slot keys**: Slot authorization keys are passed at server startup solely through environment variables - never CLI arguments or logs - via `DOTAOSS_SEATS` (`key_hex:team:name[:kind],...`) and `DOTAOSS_REFEREE_KEY`. Clients authenticate into their assigned slot during handshake, and every gameplay packet is encrypted and authenticated on the wire to prevent packet spoofing, replay attacks, and Fog-of-War eavesdropping.
- **Optional signed match results**: The server can optionally sign the final `MatchReport` (and `.drp` replay metadata) with an Ed25519 key so external matchmakers or tournament platforms can verify outcomes offline.
- **Reconnect and resync**: Seat ownership persists by key across broken links. On reconnect, the server sends `ServerMsg::Resumed` containing the seat's committed order sequence number, recent order fates, and a fresh team baseline snapshot so clients resume without duplicating or losing orders.

### Connection admission and DoS bounds

Pre-authentication traffic is tightly bounded per source so one peer cannot crowd out admitted players:

- Handshakes share a global pool of 64 concurrent slots (capped per IPv4 address, IPv6 `/64`, and IPv6 `/48`); excess peers are dropped immediately.
- Unauthenticated connections are bounded per source and capped at a quarter of `--max-connections`, evicting lingering strangers from heavy sources before refusing legitimate newcomers.
- Keyless spectators are bounded per source and globally (`NotAdmitted` past limit).
- Admitted players have no per-source cap and are never evicted for room, so multiple players behind the same NAT play normally. `X-Forwarded-For` is never trusted.

### Launcher contract

External matchmakers or tournament runners launch `dotaoss_server` as one process per match and read structured stdout lines:

- `dotaoss_server listening on ...`, followed by `READY` once seats may connect.
- On completion (exit code `0`): `RESULT winner=0|1|draw duration_ms=N report=HEX [left=SLOT] [replay=truncated]` where `HEX` is a postcard-encoded `dotaoss_proto::MatchReport` and trailing `key=value` fields are forward-compatible.
- Exit code `3` (without `RESULT`): match ended unplayed (`--abandon-unjoined`, `--empty-after-secs`, or all seats absent), preceded by `ABANDONED absent=SLOT[,SLOT]...` when applicable.
- Exit code `6`: fatal listener socket failure during lobby or match.
- Keys are never written to stdout or stderr.

## Replays, `.meta`, and Source 2 Conversion

- **`.drp` stream**: One Zstandard-compressed sequence of `ReplayRecord` frames (~4.5 MB for a 20-minute match) containing fogless spectator snapshots, accepted orders, and chat. Plays offline without a server; `TeamProjector` reconstructs exact team Fog-of-War views using the replay's terrain edition and visibility rules.
- **`.meta` summary**: Append-only match timeline (`crates/dotaoss_replay/registry/meta.txt`) capturing per-minute economy, kills, purchases, levels, structures, and final inventories. Written both standalone (`--meta FILE`) and as a trailing Zstandard skippable frame at the end of every `.drp` file so clients can display match summaries without decompressing the full replay. Readers skip unknown record tags for forward compatibility.
- **Source 2 conversion**: `dotaoss_dem_convert` translates Valve `.dem` / `.dem.zst` recordings into `.drp` + `.meta` via `dotadem` and `dotaoss_bridge`.

## Client, Bot, and Training Flow

- **Native & Web clients**: Build on `dotaoss_client_sdk` (`ClientSession` + `Seat`), choosing `web` (`WebSocketLink`) on `wasm32`, `websocket`/`udp` on desktop, or `replay` for offline playback.
- **Rust bots**: Use `dotaoss_bot_sdk::play_link` / `play_seat` / `play` (prefer `--mode lockstep` so the server waits for slow ticks), or compose `BotSession` directly over `LocalMatch` with zero sockets.
- **RL and evaluation**: Use `dotaoss_gym` to step thousands of deterministic matches per second across worker threads, with privileged full-state inspection explicitly separated behind `Game<Privileged>`.
- **Steam Workshop Lua bots**: Run unmodified Dota 2 Lua bot scripts via `dotaoss_lua` (`dotaoss_botscript`), backed by `dotaoss_bridge` and `luagee`.

## Verification Infrastructure

All quality and security checks are orchestrated through `tools/gate` (see [Development Guide](development.md#development-workflow) for tiers and commands):

- **Unit & scenario groups** (`tools/test_groups.toml`): Every file and test maps to one group; `dotaoss_scenarios` exercises black-box gameplay, Fog-of-War privacy, and live-vs-replay parity.
- **Determinism pins** (`tools/pins.py`): Whole-match world hashes and output digests across coverage matches (`coverage_determinism_pins.json`) and two-sided Workshop Lua bot matches (`workshop_determinism_pin.json`), backed by tape-based binary-search bisection tools (`tools/bisect_*_determinism.py`).
- **Formal proofs** (`tools/kani.sh`): Four Kani lanes (`gate`, `ext`, `night`, `all`) with cached proof stamps, mandatory `kani::cover!` reachability, wire-variant completeness checks (`tools/test_kani_gate.py`), and CBMC complexity budgets (`tools/kani_budgets.tsv`).
- **Binary panic audit** (`tools/panic_audit.py`): Verifies on linked `x86_64` code that no peer-supplied bytes can trigger a panic.
- **Fuzzing & stress** (`fuzz/`, `tools/fuzz_smoke.py`, `tools/fuzz_asan.py`, `tools/stress_tests.py`): libFuzzer + ASan smoke budgets and high-concurrency network stress runs.
- **Architectural hygiene** (`tools/crate_graph.py`, `tools/feature_forks.py`, `tools/no_systems_gameplay_consts.py`, `tools/no_hand_unitdefs.py`, `tools/no_wall_clock_tests.py`, `tools/tcb_audit.py`): Enforces crate layering, single-feature compilation, data/logic separation, and zero wall-clock dependencies in tests.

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
