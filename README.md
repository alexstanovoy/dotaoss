# DotaOSS

Dota 2 (`7.42a` / build `7029`) rebuilt as a deterministic 30 Hz game server and simulator in Rust for players, bot authors, and match-analysis tools. Identical seeds and orders produce bit-identical matches on any platform (`Fixed` Q16.16 fixed-point math, `u16` brad angles, deterministic `ChaCha8Rng`, zero simulation floats), and the server enforces Fog of War, invisibility, True Sight, trees, and highground so bots and human clients receive the exact same `WorldView`.

Ecosystem projects: `gemdota` is the native/browser game client, `radovid` is the matchmaking and server-launching service, `heatel` reads local Source 2 files for the offline data importers, and `dotadem` parses Valve `.dem` replays. `dotaoss_lua` uses `luagee` (from crates.io) for its deterministic Lua sandbox.

## What works today

- **All 128 heroes (`7.42a`):** abilities, innates, talents, Aghanim's Scepter and Shard upgrades, summons, illusions, clones, Spell Steal, Morph, and Ability Draft.
- **Shop & neutral crafting:** consumables, basic and upgraded items, stock timers, backpacks, couriers, Town Portal Scrolls, neutral tiers, and neutral crafting.
- **Maps, rules & objectives:** two maps, `dota` (the full 5v5 map) and `demo` (the compact Hero Demo map), each played under a rule preset (`--rules default`, `solo_mid`, `hero_demo`, `captains_mode`, plus `--ability-draft` for Ability Draft), with lane waves, neutral and ancient camps, Roshan, Tormentors, Watchers, Outposts, Shrines of Wisdom, Lotus Pools, Twin Gates, runes, wards, Smoke of Deceit, Glyph, Scan, and Buyback.
- **Servers, replays & scripting:** real-time and lockstep servers over TCP and WebSocket/TLS (`dotaoss_server`), in-process `LocalMatch` and parallel multi-match stepping (`dotaoss_gym`), compact Zstandard `.drp` replays with embedded metadata trailers and optional `.meta` sidecars (`dotaoss_replay`), live spectators, matchmaking integration (`dotaoss_radovid`), bot SDK (`dotaoss_bot_sdk`), built-in default bot & CLI (`dotaoss_bot`), and sandboxed Lua bot hosting (`dotaoss_lua`).

## What is missing

- No built-in graphics or GUI (use `gemdota`) and no accounts/matchmaking service (use `radovid`).
- `dotaoss_bot` (shared by `dotaoss_lua`'s built-in native fallback) covers Shadow Fiend Solo Mid and delegated Workshop full-map modes (`laning`, `retreat`, `attack`, `push`/`defend`), not a full-featured competitive 5v5 AI.
- Replay provenance tags supplied by external matchmakers (`DOTAOSS_MATCHMAKER`, `DOTAOSS_PROFILE_ACCOUNTS`) are stored as untrusted display metadata only.

## Quick start

Requires Rust (edition 2024, MSRV 1.100) and sibling checkouts `../heatel`, `../radovid`, and `../dotadem` beside this repository.

1. Run a self-contained in-process lockstep duel (add `-- --replay match.drp` to record a replay for `gemdota`):

   ```sh
   cargo run --release -p dotaoss_server --example local_match
   ```

2. Or start a Solo Mid server with an idle opponent and connect the standalone default bot (`dotaoss_bot`) or the minimal SDK example:

   ```sh
   # Terminal 1
   cargo run --release -p dotaoss_server -- --map dota --rules solo_mid --mode lockstep --dummy-seat

   # Terminal 2 (built-in StockBot CLI)
   cargo run --release -p dotaoss_bot --features cli -- --address 127.0.0.1:4455

   # Or the minimal SDK example
   cargo run --release -p dotaoss_bot_sdk --features play --example attack_move
   ```

3. Or step parallel in-process matches with `dotaoss_gym`:

   ```sh
   cargo run --release -p dotaoss_gym --example random_duel -- --slots 8 --workers 2 --decisions 300
   ```

See `cargo run --release -p dotaoss_server -- --help` for server flags and `cargo doc -p dotaoss_proto --open` (`dotaoss_proto::contract`) for the wire and visibility contract.

## Valve assets

`DotaOSS` ships no Valve game assets and needs no Dota 2 installation to build or run matches. Only the offline verification and table-regeneration tools (`tools/import_map`, `tools/import_items`) read a user's own local Dota 2 installation via `heatel`.

## Development

- Build: `cargo build --release --workspace`
- Test: `cargo test --profile test-release -p <crate> -- <filter>` (for `dotaoss_world`'s internal unit tests pass `--features testing`: `cargo test --profile test-release -p dotaoss_world --features testing --lib -- <filter>`; affected groups: `python3 tools/test_groups.py run --affected --fast-only`; the changed crates: `tools/gate`; before a merge: `tools/gate extended`)
- Lint & audit: `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`, `cargo deny check`

See [DEVELOPMENT.md](DEVELOPMENT.md) for the crate graph, launcher contract, `BUILD_ID`, and determinism invariants.

## License

BSD-3-Clause, see [LICENSE](LICENSE).
