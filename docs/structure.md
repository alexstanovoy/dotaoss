# DotaOSS Structure

This document gives a high-level map of the DotaOSS workspace. For goals, contributor guidelines, and CI workflows, see [Development Guide](development.md).

## Architecture Overview

DotaOSS is split into crates with transparent functionality and ownership. Protocol, data, simulation and SDKs are at the bottom with no I/O and no wall clock. Network transports and Dota 2 compatibility bridges build upward.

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

- `dotaoss_lua`: Steam Workshop Lua bot host, including standalone binary. Executes third-party Lua bot scripts inside [`luagee`](https://github.com/alexstanovoy/luagee). Scripts can be both interpreted and AOT-compiled for performance.
- `dotaoss_dem_convert`: Deterministic converter from Valve's `.dem`/`.dem.zst` replays into DotaOSS `.drp` recordings.

### Verification and tooling (`publish = false`)

- `dotaoss_testkit`: The core of what makes DotaOSS reliable: scenarios test harness. Makes it possible to set up the environment using cheats and observe deterministically whether everything is right. Supports cross-checking with Dota 2 VScript. Can be used to fuzz it as a turn based game, finding dozens of bugs in Dota 2.
- `dotaoss_scenarios`: Test scenarios are here to separate compilation. Not published.
- `dotaoss_dev_features`: Dev-dependency attached to every workspace crate to unify third-party dependency features across test builds. An alternative to workspace hacking technique without dependencies.
