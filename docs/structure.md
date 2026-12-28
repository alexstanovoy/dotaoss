# DotaOSS Structure

This document gives a high-level map of the DotaOSS workspace. For goals, contributor guidelines, and CI workflows, see [Development Guide](development.md).

## Architecture Overview

DotaOSS is split into crates with transparent functionality and ownership. Protocol, data, simulation and SDKs sit at the bottom with no I/O, no wall clock, and full `wasm32` support; network transports, server, and Dota 2 compatibility bridges build upward.

```text
                            +-------------+
                            |   dotaoss   |   feature-gated re-exports
                            +------+------+
                                   |
     +-------------------+---------+---------+-------------------+
     |                   |                   |                   |
  Server & Net      Client & Bots         Training          Dota 2 Bridges
  ------------      -------------         --------          --------------
  dotaoss_server    dotaoss_client_sdk    dotaoss_gym       dotaoss_lua
  dotaoss_wire      dotaoss_bot_sdk                         dotaoss_dem_convert
  dotaoss_replay    dotaoss_bot                                     |
     |                   |                   |              dotaoss_bridge
     +---------+---------+-------------------+
               |
        dotaoss_world      (match lifecycle, draft, pause, LocalMatch)
               |
     dotaoss_kit01..10     (10 independent hero-kit shards: all 128 heroes)
               |
         dotaoss_sim       (deterministic simulation engine)
               |     \
        dotaoss_core  dotaoss_derive
               |
        dotaoss_data       (static hero/ability/item/unit/map tables)
               |
        dotaoss_proto      (Protocol v2 types, IDs, postcard codec)
```

## Workspace Crates

`dotaoss`: Top-level crate re-exporting the public subcrates under opt-in Cargo features (`default = []`: `proto`, `data`, `core`, `bridge`, `world`, `wire`, `replay`, `client-sdk`, `bot-sdk`, `bot`, `server`, `gym`, `lua`, `dem-convert`).

### Foundation

- `dotaoss_proto`: Protocol crate with wire vocabulary and codec to isolate protocol from the implementation. A type belongs here only if it crosses the wire or is needed to decode it. The rustdoc of `dotaoss_proto::contract` is the specification of server guarantees.
- `dotaoss_data`: Isolates pure static game data and constants - hero, ability, item, neutral, creep, and structure definitions, talent and economy tables, and static map terrain editions.
- `dotaoss_core`: Pure rules shared by server, clients, bots, and replay playback to eliminate drifts between the client and server - mitigation, regeneration, prices, neutral camp and wave rules, order legality, cast progress, activity derivation, Fog-of-War visibility geometry, and team projection. Hidden values enter only as explicit parameters.
- `dotaoss_bridge`: Dota 2 <-> DotaOSS mapping layer. Shared by `dotaoss_lua` and `dotaoss_dem_convert` so both stay synchronized with `dotaoss_data` under strict coverage checks.

### Simulation engine

- `dotaoss_derive`: Proc-macros `#[derive(StateHash)]`, `#[derive(Specimen)]`, and `#[derive(IdleState)]` powering whole-world hashing, coverage tests, and idle-tick skipping.
- `dotaoss_sim`: The deterministic simulator itself.
- `crates/kits/dotaoss_kit01..dotaoss_kitXX`: Independent hero-kit crates implementing all heroes on top of `dotaoss_sim` primitives to speed up full parallel compilation on isolated changes. Kit crates cannot depend on each other.
- `dotaoss_world`: High-level match facade combining `dotaoss_sim` and all hero kits with draft, lobby, pause, reconnect, side-view projection. Fuzzing and model checking is used to prove only valid orders are accepted.

### Transport, persistence, and server

This category deals with external input. All crates in this category are designed to prevent most errors in compile time, are model checked, and aggresively fuzzed.

- `dotaoss_wire`: Transport layer with the actual I/O.
- `dotaoss_replay`: `.drp` replay reader/writer, metainformation match summary timeline, timed playback, and team-perspective Fog-of-War projection.
- `dotaoss_server`: Server loop with an actual I/O, replay recording, spectating, and standalone binary. Cryptography is not solved on the level of this crate.

### Client, bot, and training libraries

- `dotaoss_client_sdk`: Client state machine (order admission, shop state, reconnect/resync handling, frame interpolation), so you don't have to rebuild common parts. Optional features enable I/O and replay playback. Used by [`gemdota`](https://github.com/alexstanovoy/gemdota) and bot drivers.
- `dotaoss_bot_sdk`: Bot SDK, so you don't have to rebuild common parts.
- `dotaoss_bot`: Built-in deterministic bot based on Valve's C++ implementation. Has its own standalone binary.
- `dotaoss_gym`: High-throughput parallel in-process simulation on a worker pool for reinforcement learning, self-play, and tournaments.

### Dota 2 compatibility hosts

- `dotaoss_lua`: Steam Workshop Lua bot host, including standalone binary. Executes third-party Lua bot scripts inside [`luagee`](https://github.com/alexstanovoy/luagee). Can be both interpreted and AOT-compiled for performance.
- `dotaoss_dem_convert`: Deterministic converter from Valve's `.dem`/`.dem.zst` replays into DotaOSS `.drp` recordings.

### Verification and tooling (`publish = false`)

- `dotaoss_testkit`: The core of what makes DotaOSS reliable and well tested: scenarios test harness. Makes it possible to set up using cheats and observe deterministically whether every number and delay is correct. Supports cross-checking with Dota 2 VScript. Can be used to fuzz it as a turn based game, finding dozens of bugs in Dota 2.
- `dotaoss_scenarios`: Actual test scenarios. Not published.
- `dotaoss_dev_features`: Dev-dependency attached to every workspace crate to unify third-party dependency features across test builds. An alternative to workspace hacking technique without dependencies.

## Protocol v2 and Identity

### Append-only registries

Postcard serializes enum variants and struct fields by position, so wire compatibility is enforced by append-only registries under `crates/dotaoss_proto/registry/`:

- `ids.txt`: Maps every ID across the six ID spaces (heroes, abilities, items, effects, neutrals, units) to its Dota internal key. IDs are strictly append-only; retired IDs are never reused. `rust-names.txt` records non-default Rust constant names.
- `wire.txt`: Records every wire enum variant index and struct field order.
- `wire-revisions.txt` and `fixtures/rev_<epoch>_<minor>.bin`: Immutable SHA-256 log pinning both `wire.txt` and a forever-read binary replay fixture for every released minor revision (`2.0`, `2.1`, ...). CI rejects any change to `wire.txt` that does not bump `WireRevision::CURRENT.minor`, append its hashes, and commit a round-trip fixture.

### Wire preamble vs. replay header

- **Live connections (40-byte preamble):** Both peers exchange `8B b"DOTAOSS1" || 32B BUILD_ID` before decoding any postcard frame. A mismatch closes immediately and prints both 12-hex build prefixes, preventing silent mid-match desyncs.
- **Replays (56-byte `ReplayHeader`):** Every `.drp` file starts with `8B b"DOTAOSSR" || 2B epoch || 2B minor || 12B ReplayIdCounts || 32B build_id` before its Zstandard stream. Replay compatibility is checked solely against `WireRevision` (`reader.epoch == file.epoch && reader.minor >= file.minor`) and `ReplayIdCounts`, so older `.drp` recordings stay readable across gameplay/rule updates while `build_id` preserves exact provenance.

### Content-derived `BUILD_ID`

`dotaoss_core::BUILD_ID` is a deterministic SHA-256 (`"dotaoss-build/v1"`) computed at compile time by `dotaoss_core/build.rs` over `wire.txt`, generated ID/table sources, and AST-canonicalized (`syn`/`prettyplease`) production rule modules (`dotaoss_proto`, `dotaoss_data`, `dotaoss_core`, `dotaoss_sim`, `dotaoss_kit01..10`, and rule modules of `dotaoss_world`). Comments, documentation, pure lint attributes, tests, timestamps, machine paths, and server transport/CLI plumbing do not affect `BUILD_ID`. `dotaoss_core::BUILD_FINGERPRINT` (`u64`, printed by `dotaoss_server --wire-fingerprint`) exposes its 64-bit prefix for external launchers.

## Server Architecture

`dotaoss_server` hosts one lobby and one match per process, then exits (`dotaoss_server --help` lists every flag).

### Dual-port networking and authentication

- **Browser + native transports concurrently:** A single `dotaoss_server` instance serves browser clients over **WebSocket / TLS 1.3 (`wss://`)** and native clients/bots over an **encrypted UDP port** simultaneously (with plain loopback TCP/WS available for local development; non-loopback binds require TLS/encryption unless explicitly overridden with `--insecure-plaintext`).
- **Pre-provisioned slot keys:** Slot authorization keys are passed at server startup solely through environment variables - never CLI arguments or logs - via `DOTAOSS_SEATS` (`key_hex:team:name[:kind],...`) and `DOTAOSS_REFEREE_KEY`. Clients authenticate into their assigned slot during handshake, and every gameplay packet is encrypted and authenticated on the wire to prevent packet spoofing, replay attacks, and Fog-of-War eavesdropping.
- **Optional signed match results:** The server can optionally sign the final `MatchReport` (and `.drp` replay metadata) with an Ed25519 key so external matchmakers or tournament platforms can verify outcomes offline.
- **Reconnect and resync:** Seat ownership persists by key across broken links. On reconnect, the server sends `ServerMsg::Resumed` containing the seat's committed order sequence number, recent order fates, and a fresh team baseline snapshot so clients resume without duplicating or losing orders.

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

- **`.drp` stream:** One Zstandard-compressed sequence of `ReplayRecord` frames (~4.5 MB for a 20-minute match) containing fogless spectator snapshots, accepted orders, and chat. Plays offline without a server; `TeamProjector` reconstructs exact team Fog-of-War views using the replay's terrain edition and visibility rules.
- **`.meta` summary:** Append-only match timeline (`crates/dotaoss_replay/registry/meta.txt`) capturing per-minute economy, kills, purchases, levels, structures, and final inventories. Written both standalone (`--meta FILE`) and as a trailing Zstandard skippable frame at the end of every `.drp` file so clients can display match summaries without decompressing the full replay. Readers skip unknown record tags for forward compatibility.
- **Source 2 conversion:** `dotaoss_dem_convert` translates Valve `.dem` / `.dem.zst` recordings into `.drp` + `.meta` via `dotadem` and `dotaoss_bridge`.

## Client, Bot, and Training Flow

- **Native & Web clients:** Build on `dotaoss_client_sdk` (`ClientSession` + `Seat`), choosing `web` (`WebSocketLink`) on `wasm32`, `websocket`/`udp` on desktop, or `replay` for offline playback.
- **Rust bots:** Use `dotaoss_bot_sdk::play_link` / `play_seat` / `play` (prefer `--mode lockstep` so the server waits for slow ticks), or compose `BotSession` directly over `LocalMatch` with zero sockets.
- **RL and evaluation:** Use `dotaoss_gym` to step thousands of deterministic matches per second across worker threads, with privileged full-state inspection explicitly separated behind `Game<Privileged>`.
- **Steam Workshop Lua bots:** Run unmodified Dota 2 Lua bot scripts via `dotaoss_lua` (`dotaoss_botscript`), backed by `dotaoss_bridge` and `luagee`.

## Verification Infrastructure

All quality and security checks are orchestrated through `tools/gate` (see [Development Guide](development.md#development-workflow) for tiers and commands):

- **Unit & scenario groups (`tools/test_groups.toml`):** Every file and test maps to one group; `dotaoss_scenarios` exercises black-box gameplay, Fog-of-War privacy, and live-vs-replay parity.
- **Determinism pins (`tools/pins.py`):** Whole-match world hashes and output digests across coverage matches (`coverage_determinism_pins.json`) and two-sided Workshop Lua bot matches (`workshop_determinism_pin.json`), backed by tape-based binary-search bisection tools (`tools/bisect_*_determinism.py`).
- **Formal proofs (`tools/kani.sh`):** Four Kani lanes (`gate`, `ext`, `night`, `all`) with cached proof stamps, mandatory `kani::cover!` reachability, wire-variant completeness checks (`tools/test_kani_gate.py`), and CBMC complexity budgets (`tools/kani_budgets.tsv`).
- **Binary panic audit (`tools/panic_audit.py`):** Verifies on linked `x86_64` code that no peer-supplied bytes can trigger a panic.
- **Fuzzing & stress (`fuzz/`, `tools/fuzz_smoke.py`, `tools/fuzz_asan.py`, `tools/stress_tests.py`):** libFuzzer + ASan smoke budgets and high-concurrency network stress runs.
- **Architectural hygiene (`tools/crate_graph.py`, `tools/feature_forks.py`, `tools/no_systems_gameplay_consts.py`, `tools/no_hand_unitdefs.py`, `tools/no_wall_clock_tests.py`, `tools/tcb_audit.py`):** Enforces crate layering, single-feature compilation, data/logic separation, and zero wall-clock dependencies in tests.
