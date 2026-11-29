# bota

Dota 2 (`7.42a` / build `6997`), rebuilt as a deterministic 30 Hz simulator in Rust so that bots and humans play the exact same game over the same open protocol.

Dota is one of the deepest environments there is for autonomous agents, yet the original game offers no lockstep simulation, no bit-exact match replay from orders, and no strict server-enforced information boundary for bots. `bota` provides all three:

- **Deterministic.** Identical seed and orders produce the exact same match, bit for bit, on any platform (`Fixed` Q16.16 fixed-point math, `u16` brad angles, deterministic `ChaCha8Rng` streams, zero simulation floats or hash-map iteration).
- **Authoritative & fair.** The server projects only what each team can legitimately see through Fog of War, invisibility, True Sight, trees, and highground. Bots and human clients receive the exact same `WorldView`.
- **Built for both play and research.** Run real-time or lockstep servers over TCP / WebSocket / TLS, embed matches directly in-process via `LocalMatch` with zero sockets, or step thousands of parallel matches in `bota_gym`.

## What is simulated (`7.42a`)

- **All 127 Dota 2 heroes:** abilities, innates, facets, talents, Aghanim's Scepter and Aghanim's Shard upgrades, summons, illusions, clones, Spell Steal, Morph, and Ability Draft.
- **Full shop & neutral crafting:** consumables, basic and upgraded items, stock timers, backpacks, couriers, town portal scrolls, neutral tiers, and neutral item crafting.
- **Maps & match rules:** two map geometries — `dota` (`MapId(0)`, full 5v5 Dota map) and `demo` (`MapId(1)`, compact single-lane Hero Demo map) — paired with layered rule presets (`--rules default`, `solo_mid`, `hero_demo`), lane waves, neutral and ancient camps, Roshan, Tormentors, Watchers, Outposts, Shrines of Wisdom, Lotus Pools, Twin Gates, runes, wards, Smoke of Deceit, Glyph, Scan, and Buyback.
- **Replays, spectators & Lua bot scripts:** compact Zstandard `.brp` replays + `.meta` summaries, live spectator delay/fog modes, and deterministic Lua bot hosting via `bota_lua` (`luagee`).

Companion projects:
- **gemdota** — pure-`wgpu` native desktop and WebAssembly (`WebGPU`/`WebGL2`) Source 2 client that renders `bota` using assets from a local Dota 2 installation.
- **radovid** — accounts, ranked/unranked matchmaking queues, custom lobbies, Glicko-2 leaderboards, and automatic `bota_server` match launching.

## Get started

Requires Rust (edition 2024).

1. Start a lockstep Solo Mid server with an idle opponent:

   ```sh
   cargo run --release -p bota_server -- --map dota --rules solo_mid --mode lockstep --dummy-seat
   ```

2. Connect the minimal example bot:

   ```sh
   cargo run --release -p bota_client_core --example attack_move
   ```

   ```rust
   use bota_client_core::{IssuedOrder, Link, PlayError};
   use bota_core::fountain_pos;
   use bota_proto::{HeroId, Order, Target};

   fn main() -> Result<(), PlayError> {
       let outcome = Link::play("127.0.0.1:4455", "attack-move", HeroId::SHADOW_FIEND, |session| {
           let enemy = fountain_pos(session.map(), session.enemy());
           Some(IssuedOrder::hero(Order::Attack { target: Target::Pos(enemy) }))
       })?;
       println!("{outcome:?}");
       Ok(())
   }
   ```

3. Record a match with `--replay match.brp` and open it in `gemdota`, or run vectorized in-process matches with `bota_gym`:

   ```sh
   cargo run --release -p bota_gym --example random_duel
   ```

See `bota_server --help` for CLI flags and `cargo doc -p bota_proto --open` (`bota_proto::contract`) for the wire and visibility contract.

## For developers

[DEVELOPMENT.md](DEVELOPMENT.md) documents the crate graph, server security and launcher contract, client reducer, `RULES_IDENTITY` and admitted-wire compatibility, determinism invariants, and `tools/test_groups.py` / `tools/precheck.sh` / `tools/gate.sh` workflows.

## Replay provenance

Public profile provenance can accompany replay metadata when launched by a matchmaker (`BOTA_MATCHMAKER` and `BOTA_PROFILE_ACCOUNTS`), stored in metadata sidecars or optional skippable trailers without altering replay simulation records or `WIRE_FINGERPRINT`. Private/loopback addresses are never recorded as public matchmaker identities, and readers treat provenance strings strictly as untrusted display claims.

## License

BSD-3-Clause, see [LICENSE](LICENSE).
