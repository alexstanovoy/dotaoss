# Changelog

All notable changes to `DotaOSS` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [Unreleased]

### Added

- **Deterministic 30 Hz Dota 2 (`7.42a` / build `7029`) simulation (`dotaoss_proto`, `dotaoss_core`, `dotaoss_world`, `dotaoss_server`, `dotaoss_derive`):**
  - Bit-identical cross-platform simulation using Q16.16 `Fixed` math, `u16` brad angles, and `ChaCha8Rng` streams with zero simulation floats.
  - All 128 heroes with abilities, innates, talents, Aghanim's Scepter and Shard upgrades, summons, illusions, clones, Spell Steal, and Morph.
  - Full item shop, couriers, backpacks, Town Portal Scrolls, neutral tiers, and neutral crafting.
  - `dota` (5v5) and `demo` (Hero Demo) maps with `default`, `solo_mid`, `hero_demo`, and `captains_mode` rule presets, `--ability-draft` (Ability Draft), lane waves, neutral/ancient camps, Roshan, Tormentors, Watchers, Outposts, Shrines of Wisdom, Lotus Pools, Twin Gates, runes, wards, Smoke of Deceit, Glyph, Scan, and Buyback.
- **Network server and client core (`dotaoss_server`, `dotaoss_client`):**
  - Authoritative TCP and WebSocket/TLS 1.3 match server with lockstep and realtime modes, Fog of War, invisibility, True Sight, live spectators, and `LocalMatch` in-process stepping.
  - Shared client reducer (`ClientSession`, `Seat`), native/browser (`wasm32`) transports, and optional `ui` state model.
- **Replays and `.dem` conversion (`dotaoss_replay`, `dotaoss_dem_convert`):**
  - Compact Zstandard `.drp` replay recording and pure-Rust streaming playback, embedded `.meta` match metadata trailers and optional `.meta` sidecars, and `TeamProjector` team-sight projection.
  - Deterministic Valve Source 2 `.dem` to `.drp` converter (`dotaoss_dem_convert`).
- **Bot hosting, evaluation, and matchmaking (`dotaoss_lua`, `dotaoss_gym`, `dotaoss_radovid`):**
  - Sandboxed Lua bot host (`dotaoss_lua`, `dotaoss_botscript`) built on `luagee` with deterministic math, fuel/memory bounds, and native fallback policies.
  - In-process parallel match runner, vectorized environments, tournaments, and statistics (`dotaoss_gym`).
  - Matchmaking client integration (`dotaoss_radovid`).
- **Testing and verification (`dotaoss_testkit`, `dotaoss_scenarios`, `fuzz/`):**
  - Shared black-box causal test framework (`dotaoss_testkit`) and end-to-end test suites (`dotaoss_scenarios`).
  - Coverage-guided fuzz targets for protocol, client, server, replay, and Lua bindings (`fuzz/`, `crates/dotaoss_lua/fuzz/`).
  - Offline Source 2 table importers (`tools/import_items`, `tools/import_map`).

### Changed

- **Build identity (`BUILD_ID` / `BUILD_FINGERPRINT`):** Updated content-derived `BUILD_FINGERPRINT` from `15e5a5cf113d057a` to `57de1ad4ec3a8821` due to rule-source changes in `dotaoss_world` (recording HUD/view ability slots in `ReplayRecord::Orders`, including across order delays on moving ability bars, and removing production `.unwrap()` / `eprintln!` calls). Postcard wire layouts and registries (`crates/dotaoss_proto/registry/`) are unchanged; existing `.drp` replays from prior builds are refused by the `BUILD_ID` preamble check and downstream clients/matchmakers must resync to `57de1ad4ec3a8821`.
- **Spectator delivery:** Removed in-server delayed-spectator buffering (`Spectators::Delayed`); spectator delay buffering belongs in the service layer above `dotaoss_server`. `Spectators::Off` and live `Spectators::Open` (including `ViewAs` and keyed seat spectators) remain supported.
- **Diagnostics and lint policy:** Replaced production library `eprintln!` calls with `tracing::warn!`, installed stderr `tracing-subscriber` initialization in `dotaoss_botscript` and `dotaoss_dem_convert`, eliminated non-test `.unwrap()` calls, and enabled `unwrap_used = "deny"` workspace-wide.
