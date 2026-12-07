# Changelog

All notable changes to `bota` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [Unreleased]

### Added

- **Deterministic 30 Hz Dota 2 (`7.42a` / build `6997`) simulation (`bota_proto`, `bota_core`, `bota_server`, `bota_derive`):**
  - Bit-identical cross-platform simulation using Q16.16 `Fixed` math, `u16` brad angles, and `ChaCha8Rng` streams with zero simulation floats.
  - All 127 heroes with abilities, innates, facets, talents, Aghanim's Scepter and Shard upgrades, summons, illusions, clones, Spell Steal, and Morph.
  - Full item shop, couriers, backpacks, Town Portal Scrolls, neutral tiers, and neutral crafting.
  - `dota` (5v5) and `demo` (Hero Demo) maps with `default`, `solo_mid`, `hero_demo`, and `captains_mode` rule presets, Ability Draft, lane waves, neutral/ancient camps, Roshan, Tormentors, Watchers, Outposts, Shrines of Wisdom, Lotus Pools, Twin Gates, runes, wards, Smoke of Deceit, Glyph, Scan, and Buyback.
- **Network server and client core (`bota_server`, `bota_client_core`):**
  - Authoritative TCP and WebSocket/TLS 1.3 match server with lockstep and realtime modes, Fog of War, invisibility, True Sight, spectators, and `LocalMatch` in-process stepping.
  - Shared client reducer (`ClientSession`, `Seat`), native/browser (`wasm32`) transports, and optional `ui` state model.
- **Replays and `.dem` conversion (`bota_replay`, `bota_brp_from_dem`):**
  - Compact Zstandard `.brp` replay recording and pure-Rust streaming playback, `.meta` match metadata sidecars/trailers, and `TeamProjector` team-sight projection.
  - Deterministic Valve Source 2 `.dem` to `.brp` converter (`bota_brp_from_dem`).
- **Bot hosting, evaluation, and matchmaking (`bota_lua`, `bota_gym`, `bota_radovid`):**
  - Sandboxed Lua bot host (`bota_lua`, `bota_botscript`) built on `luagee` with deterministic math, fuel/memory bounds, and native fallback policies.
  - In-process parallel match runner, vectorized environments, tournaments, and statistics (`bota_gym`).
  - Matchmaking client integration (`bota_radovid`).
- **Testing and verification (`bota_testkit`, `bota_e2e`, `fuzz/`):**
  - Shared black-box causal test framework (`bota_testkit`) and end-to-end test suites (`bota_e2e`).
  - Coverage-guided fuzz targets for protocol, client, server, replay, and Lua bindings (`fuzz/`, `crates/bota_lua/fuzz/`).
  - Offline Source 2 table importers (`tools/import_items`, `tools/import_map`).
