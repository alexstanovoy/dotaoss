# Developing DotaOSS

## Crates

```
dotaoss_proto        wire vocabulary and codec                    deps: serde, postcard
dotaoss_data         imported Dota 7.42a typed data tables        deps: dotaoss_proto
dotaoss_core         rules a player may know                      deps: dotaoss_data, dotaoss_proto
dotaoss_derive       world derives & #[kit] wiring (proc-macro)   deps: proc-macro2, quote, syn
dotaoss_sim          deterministic 30 Hz ECS core & Match         deps: dotaoss_proto, dotaoss_core, dotaoss_derive
dotaoss_kit01..10    10 isolated hero kit crates (crates/kits/*)  deps: dotaoss_proto, dotaoss_data, dotaoss_core, dotaoss_derive, dotaoss_sim
dotaoss_world        thin facade assembling sim + KITS + SIM_ID   deps: dotaoss_proto, dotaoss_core, dotaoss_sim, dotaoss_kit01..10
dotaoss_wire         framing, sockets, WebSocket/TLS, redial      deps: dotaoss_proto
dotaoss_server       server loop, network, lobby, CLI             deps: dotaoss_proto, dotaoss_core, dotaoss_world, dotaoss_wire, dotaoss_replay
dotaoss_client_sdk   logic every client shares                    deps: dotaoss_proto, dotaoss_core (+ optional dotaoss_wire, dotaoss_replay)
dotaoss_bot_sdk      bot SDK and tracking session                 deps: dotaoss_client_sdk, dotaoss_core, dotaoss_proto (+ optional dotaoss_replay)
dotaoss_bot          built-in default bot (`StockBot`) and CLI    deps: dotaoss_bot_sdk, dotaoss_client_sdk, dotaoss_core, dotaoss_proto
dotaoss_replay       replay I/O, metadata and team sight          deps: dotaoss_proto, dotaoss_core
dotaoss_radovid      optional matchmaking helper                  deps: optional dotaoss_client_sdk, dotaoss_core, dotaoss_proto, radovid_client
dotaoss_gym          in-process training and evaluation           deps: dotaoss_proto (+ optional dotaoss_world, dotaoss_bot_sdk, dotaoss_client_sdk, dotaoss_core, dotaoss_replay)
dotaoss_lua          bot-script host                              deps: dotaoss_bot, dotaoss_bot_sdk, dotaoss_client_sdk, dotaoss_core, dotaoss_proto, luagee
dotaoss_dem_convert  Source 2 .dem to .drp replay converter       deps: dotaoss_core, dotaoss_proto, dotaoss_replay, dotadem
dotaoss_testkit      black-box causal E2E test framework          deps: dotaoss_sim, dotaoss_core, dotaoss_proto (+ optional client, replay, server, wire; dev: dotaoss_world)
dotaoss_scenarios    black-box E2E gameplay/view/replay suites    deps: dotaoss_testkit, dotaoss_world, dotaoss_core, dotaoss_proto (+ dev-deps: dotaoss_bot_sdk, dotaoss_client_sdk, dotaoss_replay)
dotaoss_dev_features dev-only unified third-party feature set     dev-dep of every workspace crate
```

Both the server and client library build on `dotaoss_proto`, `dotaoss_core`, and `dotaoss_replay`. Server tests and examples
also use the client library.

- `dotaoss_proto`: ids, `Fixed` (Q16.16), `Vec2`, `Order`, `EventKind`, `WorldView`, `ClientMsg`, `ServerMsg`,
  `ReplayRecord`, length-prefixed postcard frames. A type is here only if it crosses the wire or is needed to read it.
  The rustdoc of `dotaoss_proto::contract` is the server's promise to clients.
- `dotaoss_core`: hero, ability, item and unit tables, maps, and pure integer functions over them (mitigation,
  regeneration, prices, camps, waves). Hidden quantities enter only as parameters. No world, no randomness, no clock,
  no I/O.
- `dotaoss_derive`: proc-macro crate providing `#[derive(StateHash)]` and `#[derive(Specimen)]` for `dotaoss_sim`'s
  world fingerprint and coverage tests, `#[derive(IdleState)]` for states a tick may skip, and `#[kit]` dispatch-table
  wiring for the hero kit crates (`publish = false`).
- `dotaoss_sim`: the deterministic 30 Hz ECS `World`, shared combat/item/neutral/projection systems (`game/project/`),
  random streams, draft/pause/lobby state, `Match`, and `LocalMatch`, taking `&'static KitCalls` explicitly (`publish = false`).
- `dotaoss_kit01..10` (`crates/kits/dotaoss_kit01..10`): 10 isolated alphabetical hero kit crates covering all 128 heroes.
  Each depends only on `dotaoss_sim` and lower crates (never on sibling kits or `dotaoss_world`), keeping warm single-hero
  edits isolated from the rest of the workspace.
- `dotaoss_world`: thin `#![forbid(unsafe_code)]` facade assembling `dotaoss_sim` and `dotaoss_kit01..10` into `KITS`,
  computing `SIM_ID` / `SIM_FINGERPRINT`, re-exporting the sealed public `Match` / `LocalMatch` / `LocalLobby` API (keeping
  internal `game`/`engine` modules and `Match.world` hidden unless `unstable` is enabled), and hosting whole-world internal
  unit tests behind `--features testing`.
- `dotaoss_server`: the network server loop, transport listeners, replay recording, spectators, and CLI binary
  `dotaoss_server` (re-exporting `dotaoss_world::local` and lobby/config types).
- `dotaoss_client_sdk`: the core match reducer (`ClientSession`, `Seat`, order admission, shop, frame interpolation) and
  optional TCP/WebSocket connections (`Link`, `Net`, `join`). Default build is pure and I/O-free (`dotaoss_core`,
  `dotaoss_proto` only); `transport` adds polling through `MatchSource`, `websocket` adds native WS/WSS, `web` adds
  the browser's `WebSocketLink`, and `replay` adds file and in-memory playback.
- `dotaoss_bot_sdk`: the generic deterministic bot SDK (`Bot`, `Turn`, `Commands`, `BotRng`, `BotSession`), entity/missile
  tracking, tactical/lane/lasthit/shop/draft queries, and under feature `play` the joined-seat driver (`play`,
  `play_recorded`, `play_seat`, `play_link`, `play_at`, `TurnStream`) and `.drp` recording via
  `dotaoss_replay::writer::ReplayWriter`.
- `dotaoss_bot`: the built-in default deterministic bot (`StockBot`, mode/auxiliary/courier/economy/laning fallback
  policies shared with `dotaoss_lua`) and under feature `cli` the standalone `dotaoss_bot` binary.
- `dotaoss_replay`: reads and writes replay streams and metadata and provides timed playback and team sight.
- `dotaoss_radovid`: finds games through a radovid service (matchmaking, lobbies, tickets). Nothing else depends on it;
  it is outside the default members and behind its `radovid` feature. Its end-to-end tests
  (`cargo test -p dotaoss_radovid --features e2e`) need a radovid checkout beside this one.
- `dotaoss_gym`: many in-process matches on a worker pool for training and evaluating bots: `Game` (a lockstep match,
  the hidden state only behind `Game<Privileged>`), the caller's per-game `Episode` run on `Workers`, `VecEnv` and
  `Tournament` drivers, seeding, opponent scheduling, statistics. Outside the default members; its crate docs are
  the guide (`cargo doc -p dotaoss_gym --open`).
- `dotaoss_lua`: the host for Lua bots (binary `dotaoss_botscript`). It builds on `luagee`, an independent Lua interpreter
  from crates.io. Nothing else in the workspace depends on it, and it is outside the default members (a plain `cargo build`
  of the server does not compile the interpreter): build and test it with `-p dotaoss_lua`; its commands are in
  [its README](crates/dotaoss_lua/README.md).
- `dotaoss_dem_convert`: deterministic converter from Valve Source 2 `.dem` / `.dem.zst` replays to `DotaOSS` `.drp` replays
  with embedded `.meta` trailers. Isolates the `dotadem` dependency outside the default members.
- `dotaoss_testkit`: shared black-box causal test framework (`publish = false`). Normal dependencies target `dotaoss_sim`
  rather than `dotaoss_world` or `dotaoss_kit01..10`; constructors take `&'static dotaoss_sim::KitCalls` explicitly (for
  example `.build_with(&dotaoss_world::KITS)`). Drives `dotaoss_sim::local::LocalMatch` strictly through the public
  wire/session interface (`dotaoss_proto::Order` and `dotaoss_proto::Cheat`), validates updates through real `ClientSession`
  and `TeamProjector` instances, and synchronizes via causal events and `Duration` rather than raw server ticks or internal
  `World` access.
- `dotaoss_scenarios`: black-box end-to-end gameplay, replay-parity, and view-contract test suites built on `dotaoss_testkit`
  and `dotaoss_world` (`publish = false`). Provides `dotaoss_scenarios::Build` / `ServerKits` bound to `dotaoss_world::KITS`,
  shards hero suites into `heroes_k01..heroes_k10` matching `dotaoss_kit01..10`, hosts the `dotaoss_vscript_fuzz` binary, and
  remains separate from `dotaoss_server` so behavioral tests cannot reach into server internals.
- `dotaoss_dev_features`: development-only crate (`publish = false`) added as a `[dev-dependencies]` edge on every
  workspace crate. Cargo resolves dependency features per invocation, so without it `cargo test -p A` and
  `cargo test -p B` would compile shared third-party dependencies with different feature sets (twice). `dotaoss_dev_features`
  unifies those features across all test builds, and `python3 tools/feature_forks.py` enforces zero feature forks in
  `tools/gate`. Its only code is `hang_guard()`, the one wall-clock time a test may name.

## Running a server

`dotaoss_server --help` is the reference for every option. Select a map with `--map dota|demo` and a rule preset with
`--rules default|solo_mid|hero_demo|captains_mode` (or add `--ability-draft` for Ability Draft mode). It serves one lobby and one match, then exits. The defaults
are the safe ones: loopback only, no cheats, no keyless spectators, every connection bounded. A `--bind` that other
machines reach needs a certificate (`--tls-cert`, `--tls-key`; the WebSocket port then speaks TLS 1.3 and plain TCP
stays on loopback) or an explicit `--insecure-plaintext`.

Keys never come from arguments, which every process listing shows, only from the environment: `DOTAOSS_SEATS` reserves
the seats (`key_hex:team:name[:kind],...`) and `DOTAOSS_REFEREE_KEY` admits a referee. The key is what admits a client;
the WebSocket path and `Origin` are not checked.

Connections that have not said Hello yet are bounded per source, so that one host cannot keep the players out:

- TLS and WebSocket handshakes under way share one pool of 64 for every peer; a peer that finds it full is let go at
  once, so the kernel's backlog never fills. A source holds 16 of them at most per IPv4 address, 16 per IPv6 /64 and
  64 per IPv6 /48.
- Connections without a Hello have the same bounds per source, and take a quarter of `--max-connections` at most. A
  newcomer past that (or past `--max-connections`) takes the place of another source's stranger: a lingering one
  first, then the oldest of the source holding the most; one that could only take its own source's is refused. A peer
  let go while a stranger (refused at its Hello, say) is read on for a while and counts meanwhile as a stranger of its
  source.
- Watchers without a seat's key are never let go for room, so they are bounded too: 4 per IPv4 address, IPv6 /64 and
  IPv6 /48, and a quarter of `--max-connections` in all; one past either is refused as `NotAdmitted`.
- Players that said Hello have no bound per source and are never let go for room: players behind one address all play.

Behind a reverse proxy every peer counts as the proxy's address: `X-Forwarded-For`, which any peer could forge, is not
read.

### Launcher contract

For a service that starts one server per match:

- stdout carries the `dotaoss_server listening on ...` lines, then `READY` once players may connect, and at the end of a
  played match one line `RESULT winner=0|1|draw duration_ms=N report=HEX [left=SLOT] [replay=truncated]` with exit
  code 0. `HEX` is a postcard `dotaoss_proto::MatchReport`; `left=SLOT` names a seat whose player left for good (the
  other team won); `replay=truncated` says the replay was closed early by its size cap. Fields after `report` are
  `key=value`, and readers skip keys they don't know. Version-2 fields are printed only to a launcher that asks
  (`--result-version 2` or `RADOVID_RESULT_VERSION`), so the two can be updated in any order.
- Exit code 3 without `RESULT`: nobody played (`--abandon-unjoined`, `--empty-after-secs`, or every seat empty with
  none to come back). With `--abandon-unjoined` a reserved seat nobody held when the lobby ran out of time
  (`--start-after-secs`, else 60 s) also ends the match this way, never played against a hero drawn for the player who
  did not come; the line `ABANDONED absent=SLOT[,SLOT]...` before the exit names those seats (and `leaves=SLOT@TICK` the
  seats that left during the picks), so that the service can send the players who did come back to its queue. Any
  other exit is a failure; a refused command line exits before `READY`.
- Exit code 6 is the failure of a listener whose socket broke for good, in the lobby or during the match: nobody could
  join or come back any more, so the server ends for another to take its place. One that breaks after `RESULT` changes
  nothing.
- Neither stdout nor stderr ever carries a key.

## The client & bot libraries

`dotaoss_bot_sdk::play_link` (feature `play`) hands your closure the `BotSession` every tick: the current and previous
view, tracks of units seen, missiles, recent events, and the orders standing after the server's answers. It returns an
`Option` or a `Vec` of orders; an order that repeats the standing one is not sent again. While the hero is dead, orders
that need its body are held back and counted (shopping still goes out, into the stash); `IssuedOrder::courier` drives
the courier. The outcome reports the seat, the winner (`Team::Neutral` for a draw), the last tick and the refused and
held-back orders.

Start bots in lockstep (`--mode lockstep`): in realtime the server skips ticks a slow client misses. The socket
transports answer pings and redial on a broken connection (`Redial`); the server gives the seat back to the same key
once the old connection is gone, and standing move or attack orders are sent again. A player who leaves is absent,
not beaten.

For more control, the parts compose: `dotaoss_client_sdk::join(transport, name, hero, key)` takes a seat over any
`Transport`; `dotaoss_bot_sdk::play_seat(transport, seated, observer, decide)` drives it with an `Observer` on every
snapshot and event batch (or `dotaoss_bot_sdk::play` drives a `Bot` across one team); `dotaoss_client_sdk::Seat` turns the
lobby and `MatchStart` into a session for a loop of your own.

`dotaoss_server::local::LocalMatch` runs a lockstep match inside your process with no sockets: `step` takes each seat's
orders, advances one tick and returns what each seat would have been sent, through the same fog and event filters as
the network. `crates/dotaoss_server/examples/local_match.rs` plays two scripted heroes to the end
(`-- --replay match.drp` records it).

On `wasm32` the socket transports are absent; `WebSocketLink` (feature `web`) is the browser's WebSocket. On desktop
`Link` and `Net` dial `host:port`, or `ws://` and `wss://` with the `websocket` feature.

## Adding a hero, an ability or an item

Every hero lives in `crates/dotaoss_core/src/heroes/<hero>/`: numbers, body, abilities, talents and the pure functions
clients read. The checklists are rustdoc, next to the code they describe: `dotaoss_core::heroes` for a hero or ability
(registry lines, the module, the `HEROES` and `ABILITIES` rows, the server's hook and system, tests), `dotaoss_core::ITEMS`
for an item (registry line, table row, catalogue agreement, new stats, actives or buffs, and end-to-end tests). A unit kind is a
`UnitKind` variant plus its `UNIT_KINDS` row. Registry lines name ids by Dota's internal names (`item_blink`,
`npc_dota_hero_nevermore`), which each table row carries as its `key`.

## Protocol v2: frozen layout & additive evolution

Protocol v2 (`WireRevision::CURRENT = 2.0`) freezes every wire struct layout so recorded `.drp` streams remain readable
across later builds within the same epoch. Postcard encodes enum variants and struct fields by position without field tags:

- **Frozen wire structs:** never add, remove, rename, reorder, or change the type of a field on any registered wire
  struct within epoch 2. Adding a struct field shifts subsequent bytes and breaks decoding of existing recordings.
- **Append-only wire enums and IDs:** a new ID takes the next dense number in `crates/dotaoss_proto/registry/ids.txt`
  (retired IDs are never reused; tables keep placeholders), and a new variant on an open wire enum goes strictly last.
  Record custom Rust constant spellings in `registry/rust-names.txt`.
- **Post-freeze extension (`LaterFact`):** additive per-tick facts introduced after v2.0 are carried in `WorldView.later`
  as trailing variants of `LaterFact`, each declaring its disclosure scope through `LaterFact::audience()` (shared by
  both live projection and replay projection).
- **Mandatory `WireRevision` minor bump & CI freeze gate:** any change to `crates/dotaoss_proto/registry/wire.txt`
  (including appending a new `LaterFact` or enum variant) **must** bump `WireRevision::CURRENT.minor`, append the new
  `epoch.minor <wire_sha256> <fixture_sha256>` row to `crates/dotaoss_proto/registry/wire-revisions.txt`, and commit a matching byte-exact
  forever-read fixture `crates/dotaoss_proto/registry/fixtures/rev_2_<minor>.bin`. Because postcard fails decoding a
  frame containing an unknown variant rather than skipping it, bumping `minor` ensures older readers refuse newer `.drp`
  files cleanly at the header (`IncompatibleRevision`) instead of failing mid-stream. Both `dotaoss_proto` tests and
  `python3 tools/red_ledger.py registries` (run in the static gate) enforce the append-only registries, SHA-256 pin, and
  revision fixtures.
- **Immutable map editions:** `MapEdition` variants (starting with `MapEdition::From7023`) are permanently bound to the
  terrain/tree edition they name and never move when a future map changes.

Live network peers still exchange a raw 40-byte preamble (`8B b"DOTAOSS1" || 32B dotaoss_core::BUILD_ID`, carried as the
first binary message on WebSockets) before any postcard frame is decoded; a mismatch closes immediately on both sides and
reports both 12-hex build prefixes, so live play requires equal rule builds.

Replays (`.drp`) begin with a 56-byte `ReplayHeader` (`8B b"DOTAOSSR" || u16 epoch || u16 minor || 6×u16 ReplayIdCounts ||
32B BUILD_ID`) before the Zstd stream. A `.drp` reader checks `ReplayHeader` before decoding any payload and accepts any
recording with the same `epoch`, `file.minor <= WireRevision::CURRENT.minor`, and per-space `ReplayIdCounts` within the
reader's registered tables (`BUILD_ID` is preserved in the header for provenance rather than rejecting cross-build
replays within epoch 2).
`dotaoss_core::BUILD_FINGERPRINT` (`u64::from_le_bytes(BUILD_ID[..8])`, printed by `dotaoss_server --wire-fingerprint`)
provides the compact 64-bit fingerprint for matchmaker handoffs.

`BUILD_ID` is a content-derived SHA-256 identity (`"dotaoss-build/v1"`), never an ordered counter. No author bumps it,
checks in generated values, or renumbers it after merging another rule change. `dotaoss_core/build.rs` hashes
`crates/dotaoss_proto/registry/wire.txt`, the transport codec files (`crates/dotaoss_wire/src/{unpack,frame,server/deflate}.rs`),
and canonicalized production module declarations from `dotaoss_core/src/lib.rs` (including `src/data/`) and
`dotaoss_proto/src/lib.rs`. `dotaoss_core::BUILD_ID` is intentionally decoupled from `dotaoss_world`, so editing
simulation or hero mechanics leaves `dotaoss_core`, `dotaoss_client_sdk`, and `dotaoss_replay` cached without rebuilding.

Simulation identity is tracked separately by `dotaoss_world::SIM_ID` (`SHA-256("dotaoss-sim/v1" || dotaoss_core::BUILD_ID || SIM_SOURCES_ID)`)
and its 64-bit little-endian prefix `dotaoss_world::SIM_FINGERPRINT`. `dotaoss_world/build.rs` and `crates/dotaoss_world/sim_source.rs`
walk `dotaoss_world`'s Cargo dependency graph (`dotaoss_sim`, `crates/kits/dotaoss_kit01..10`, and `dotaoss_derive`),
hash canonicalized production sources using the shared canonicalizer in `crates/dotaoss_core/canonical_source.rs`, and fail closed if
any workspace dependency cannot be resolved or any `crates/kits/*` workspace member is unvisited. Server transport, lobby plumbing, chat,
CLI, profiling, local harness, and spectator plumbing remain outside both identities. New simulation engine root modules must be
classified explicitly in `crates/dotaoss_world/sim_source.rs` (`SIM_RULE_MODULES` vs `SIM_PLUMBING_MODULES`). Decision helpers in the
simulation engine belong under `game` or `engine`.

The graphs include order validation, per-side visibility/event mapping, map/configuration decisions, and literal
`include!`, `include_str!` and `include_bytes!` inputs, including qualified standard-library macros. Module bindings
bring newly declared files into the graph; unreferenced files and `cfg(test)` modules are ignored. Production
`#[path]` modules are refused explicitly, including conditional path attributes that could be active in production.
Rust includes may contain inline declarations, but external modules belong in the normal module tree.
The Roshan data module's visibility is normalized so exporting its tables leaves `BUILD_ID` unchanged. Its
declaration and table contents still enter the hash.
Protocol IDs and generated core hero and neutral declarations enter the hash at their include sites. The build uses the
same generators as the compiler inputs, so changes to an imported value or a manual override flow directly into `BUILD_ID`.

Canonicalization (shared by `BUILD_ID` and `SIM_ID` in `crates/dotaoss_core/canonical_source.rs`) uses exact `syn`,
`proc-macro2` and `prettyplease` versions. It removes comments, documentation, pure lint attributes
(`allow`/`expect`/`warn`/`deny`/`forbid`), test-only declarations and layout; normalizes optional
trailing commas and single-expression match-arm braces; and sorts imports. Semantic attributes (`#[repr]`, `#[serde]`,
`#[derive]`, `#[cfg]`, `#[must_use]`), tuple commas, literal contents, macro punctuation and matchers remain significant.
Opaque macro fragments are retained conservatively instead of guessing where an item ends. Other production refactors
can change `BUILD_ID` or `SIM_ID`: this is a source contract, not a proof of semantic equivalence. If parsing fails, the
build warns and hashes CRLF-normalized raw source under a separate tag, leaving rustc to report the actual source error.
The real-tree source tests require zero fallback inputs, so new syntax must be supported by the pinned parser before it
can pass the gate.

Hash inputs have sorted repository-relative UTF-8 paths, framed lengths, explicit little-endian encoding and a
versioned SHA-256 domain. Machine paths, Git history, timestamps, compiler debug output and target settings do not
enter it. Match metadata keeps the frozen `rules_version: u32` header field (zero for content identities), stamps
`MetaHeader.wire_fingerprint = dotaoss_core::BUILD_FINGERPRINT`, and emits `MetaRecord::RulesIdentity { identity }`
using `dotaoss_world::SIM_FINGERPRINT` from live simulation hosts (`dotaoss_server`, `dotaoss_gym`; world-free replay
tools default to `dotaoss_core::BUILD_FINGERPRINT`).

The build scripts read bounded, regular, repository-contained inputs, follow no symlinks, perform no network
requests and launch no processes. Dynamic includes are refused. `dotaoss_core/build.rs` writes only in Cargo's output
directory and only if output changes. Cargo watches each traced file individually and the build helpers themselves.
Editing a test file under `dotaoss_world/src/**/tests` does not rerun either identity builder. Changes to an inline test
in a traced production file can rerun it while preserving `BUILD_ID` and `SIM_ID`. There are no directory watches: adding
a production module changes its watched parent declaration; deleting a traced file invalidates its watch. A gate-only
fence also keeps new manual view impls (such as `ClockShift` behavior) out of the wire view module; its existing client
read helpers stay wire-only, with no extra build watches. A complete repository checkout is required.
Packaging individual crates for crates.io is not supported by this build arrangement; publication policy is separate.

## Determinism

The same seed and orders give the same match, bit for bit, on any platform:

- No floating point in the simulation or the protocol (`clippy::float_arithmetic` is denied). Scalars are `Fixed`
  (Q16.16 in an `i32`, products through `i64`), angles are `u16` brads, distances compare as squares. The one float,
  inside `isqrt64`, is corrected by integer steps to the exact root.
- No wall clock: time is ticks, 30 a second.
- No iteration over hash maps; `HashMap`/`HashSet` are denied in the rule and client crates. Entities are visited by
  slot.
- No side wins a race by spawn order: systems that act in turn go up or down the slots by a coin drawn every tick,
  blows landing in one tick are felt in a freshly drawn order, and ties go by a rank hashed from the seed and slots.
- Orders apply seat by seat in slot order, each seat's in the order given; a unit takes at most one unqueued order a
  tick, and queued orders follow as Dota's Shift-queue does.
- Only value-stable primitives: `ChaCha8Rng` (never `StdRng`), FNV-1a (never `DefaultHasher`). Randomness is split
  into streams by purpose, so a new draw in one place doesn't shift others. Evasion and pierce use Dota's
  pseudo-random distribution, one stream per source.
- `World::hash()` covers the whole state, hidden state included: `world_tables!` declares every field of the world
  once, and a test changes each hashed part in turn and checks that the hash moves.

A match is reproducible from `(master_key, stream)` in `MatchConfig` or from `--seed`. The public `match_id` comes from
another stream of the key, so it gives neither the seed nor the key away. Hidden state is never put on the wire: the
types in `dotaoss_proto` cannot express it.

## Replays, metadata and chat

A replay (`--replay FILE`) is one Zstandard stream of framed `ReplayRecord`s (some 4.5 MB for 20 minutes): a header
with the wire fingerprint, then the fogless spectator messages, the accepted orders and the chat. It plays without a
server. The `dotaoss_replay` crate's `reader` feature decodes in pure Rust, including in the browser, and caps playback
memory. It plays replays matching this build's `BUILD_ID` (other builds are refused up front). `TeamProjector` uses the recording's terrain and visibility
data to produce a team's view. The `dotaoss_client_sdk` feature `replay` enables this reader for client playback. The
`dotaoss_replay` feature `writer` enables recording on native targets.

The metadata file (`--meta FILE`), like Dota's `.meta`, is a small log of the match (what each seat held and earned
every minute, kills, purchases, levels, buildings, final items) in the `dotaoss_replay` format, outside the wire
fingerprint. Its records are append-only (`crates/dotaoss_replay/registry/meta.txt`), and readers skip what they don't
know, so every later build reads every earlier file. `dotaoss_replay::reader::meta_of_replay` rebuilds the same bytes from a
replay. A replay always carries it as a Zstandard skippable frame after its stream, so a player
knows the match's length, result and kills on opening it.

Chat never enters the simulation or a tick's hash. A client may ask for its connection to be compressed
(`ClientMsg::Compress`, one DEFLATE stream). `dotaoss_proto::contract` has the rules of both.

## Tests

Use the smallest loop that covers your edit, `tools/gate` when it is done, and `tools/gate extended` before a merge:

1. **Focused test or module:** `cargo test --profile test-release -p dotaoss_server --lib -- <filter>`. Every test build uses
   this profile, so the gate finds what you built. For `dotaoss_world`'s internal simulation unit tests pass `--features testing`
   (`cargo test --profile test-release -p dotaoss_world --features testing --lib -- <filter>`); without it only the facade's
   `sim_identity_tests` run. Core engine-only unit tests live in `dotaoss_sim` (`cargo test --profile test-release -p dotaoss_sim --lib`).
2. **Affected subsystem groups:**
   - `python3 tools/test_groups.py list` prints all test groups and marks heavy setup/bench/importer/tooling groups.
   - `python3 tools/test_groups.py plan` shows which groups and crates your diff since `origin/main` affects: with `--direct`
     the changed crates and the groups that test them, else (`--consumers`) every crate that builds on them as well.
   - `python3 tools/test_groups.py run <group...>` runs specific groups; `run --affected --fast-only` runs the affected ones
     that need no setup.
3. **`tools/gate`** (or `tools/gate standard`), while working: the static checks, and for the crates the change touches, not
   for what builds on them, clippy (as their tests are built, then the features which that leaves out), the groups that test
   them in `test-release` with their pending parity contracts, and, when one of those crates has any, its proofs
   (`tools/kani.sh --lane gate`) and the panic audit (below). A changed fuzz target or manifest runs the fuzz smoke budget.
4. **`tools/gate extended`**, before a merge: the same for every crate that builds on a changed one as well, the fuzz smoke
   budget for whatever the fuzz targets build on, the coverage pins, the first 9,000 ticks of the Workshop pin, the bench
   digests under `[profile.bench]`, AddressSanitizer runs, each fuzz package built alone, allocation budgets, `tools/kani.sh
   --lane ext`, `dotaoss_radovid` against the release server, and every network test whose file changed 50 times over, with four
   test threads for each CPU (`tools/stress_tests.py`).
5. **`tools/gate full`**, before a release: everything, whatever changed, with the whole Workshop match (36,000 ticks), every
   proof anew (`tools/kani.sh --lane all --again`) and the wasm32 checks in the development and the release profile.

`--wasm` adds the development wasm32 type check to `standard` or `extended`: the builds of the selected crates, and for a crate
that has none of its own (`dotaoss_wire`) one that compiles it. Use it when a change may break the browser. A change of what
every build comes from (`Cargo.toml`, `Cargo.lock`, the gate's own scripts) or of a file that nothing names selects every crate
and group in every tier, and the gate says which file did.

`tools/gate_steps.py` lists the steps; `tools/gate --dry-run` says which would run and why the others do not. Independent
steps run side by side, and the first failure stops the gate. What passed is remembered for each step and each content of the
tree, so a run after a failure goes on where it stopped, and `extended` runs only what `standard` did not: a crate or group
that passed counts in every tier, and a pass of `standard` says nothing of the crates it left out. `--again` runs it all
anew, `--all` checks more than the change affects, and `--only STEP` runs one step to iterate on, which is no pass. One gate
runs in a worktree at a time; a second one says which process holds it. Each step's output is in `temp/gate/<tier>/`. Where the
`heavy` governor is installed, the gate also checks that its builds went through the shared cache with the configured flags.

**No test depends on the wall clock.** A busy machine stalls any thread for seconds, so a test that sleeps, compares elapsed
time or gives something a short while to happen fails sooner or later. Wait for the event itself, or move a clock of the
test's own: a paused tokio runtime, `HeldTime` for a server over real sockets, `VirtualClock` for a match. Bound a wait that
could hang with `dotaoss_dev_features::hang_guard()`, which only ends a deadlock. `tools/no_wall_clock_tests.py` (a step of
`tools/gate`) holds every Rust and Python test to this. `tools/wall_clock_escapes.json` lists the few exceptions, each with the
reason its result holds on any machine; their number may only fall.

**Proofs.** `tools/kani.sh` compiles each proved crate once and proves its harnesses side by side, each CBMC under
`KANI_MEM_LIMIT_KB` (10 GiB by default) and admitted when its memory fits. It fails unless the installed Kani is exactly the
pinned version (`cargo install --locked kani-verifier --version 0.68.0 && cargo kani setup`).

- Lanes: `gate` (the fast subset), `ext` (gate and the extended set), `night` (heavy decoding, roundtrips and the
  admission of orders, `C11`), `all`; `--list` prints the harnesses offline, `--harness` proves one.
- `--crate NAME` proves one crate. `--affected` proves the crates a change can reach: the crate or one it builds on changed.
  `dotaoss_wire` and `dotaoss_core` build on `dotaoss_proto`, not on each other, and `dotaoss_sim` (which owns `C6`-`C9`) builds on `dotaoss_core`.
- Proofs that passed are remembered by the hash of all they depend on, in `${XDG_CACHE_HOME:-~/.cache}/dotaoss/kani-stamps` for
  every worktree of the machine, and are neither compiled nor run again. `--again` proves them anew.
- Every harness needs a `kani::cover!`, and every cover must be satisfied: assertions behind an assumption that nothing meets
  prove nothing.
- `tools/kani_budgets.tsv` registers every harness with what CBMC worked through for it. A run fails a harness that takes over
  20 % more steps, checks or conditions; `--record-budgets` writes them anew after a change that was meant.
- `P2` decodes every `ClientMsg`, `Order`, `SeatOrder` and `Cheat` tag: `tools/test_kani_gate.py` compares its tables with
  `registry/wire.txt`, so a new variant needs an arm in `crates/dotaoss_proto/src/proofs.rs`. The header of `tools/kani.sh` says
  what `P2`, `P3`, `W3`, `W9`-`W12`, `C6`-`C9` and `C11` leave out.

**Pins of whole matches.** `tools/pins.py verify coverage|workshop` checks them, and the gate runs it. The Workshop pin
(`tools/workshop_determinism_pin.json`, Linux only) plays two public Git bot packs against each other; their pinned commits are
cloned on demand, or offline from `DOTAOSS_WORKSHOP_GIT_CACHE`, and no third-party Lua is committed.

- `tools/bisect_workshop_determinism.py` provides `fetch` (immutable `<cache>/<name>@<commit>` checkouts with ownership marker, hardened git config, and SHA-256 content-digest verification), `diff-tape` (`DWTAPE01` header + FNV-1a checksum + interleaved per-tick `(world_hash, orders_hash)` comparison), and `bisect` (detached-worktree first-parent binary search with unbuildable/crash-commit skip, respecting `HEAVY` or `--runner`, for commit ranges starting at or after the harness commit).
- `tools/pins.py` honours `DOTAOSS_WORKSHOP_PIN_FILE`, `DOTAOSS_WORKSHOP_CACHE_DIR`, `DOTAOSS_WORKSHOP_GIT_CACHE` and `DOTAOSS_WORKSHOP_TAPE_FILE`, relative to the caller's directory (a tape that is named but missing fails; a corrupt or stale one reports `LOCAL TAPE STALE/CORRUPT`, and a valid one that differs within an interval prints ticks `T-1`/`T`). It drops every other `DOTAOSS_WORKSHOP_*` and `DOTAOSS_COVERAGE_*` variable, so that nothing left in a shell can filter, shorten or record a verification.
- **Re-pinning workflow:** Never silently re-pin a changed hash: report the exact old→new hash, first divergent tick, and root cause to the owner first. After approval, regenerate the pin and a local tape with `DOTAOSS_WORKSHOP_TAPE_FILE=/path/to/tape.bin tools/pins.py record workshop` (two bit-exact passes under a one-shot token; it prints `PINS-RECORDED`), then verify in a fresh process with `DOTAOSS_WORKSHOP_TAPE_FILE=/path/to/tape.bin tools/pins.py verify workshop`.

Every test is in exactly one of the groups of `tools/test_groups.toml`, which follow the crates and the game's subsystems, and every file says which groups a change to it runs. `tools/test_groups.py check` proves both from libtest's own test lists (`--all` checks every crate and build; `--no-build` reads the tests from source and builds nothing), and `run` runs test binaries side by side within the CPUs the run may use (`TEST_GROUPS_CPUS` sets that share).

A gate run executes every selected test, so an ignored test is either classified or an error: `run` fails when libtest reports one ignored, and `tools/ignored_audit.sh` (the gate's `ignored-audit` step) rejects a file with an `#[ignore]` no gate step runs. Four kinds are classified:

- manual recorders (`MANUAL_RECORDERS` in `tools/test_groups.py`), which write reference data by hand and never run in a gate;
- optional local conformance (`LOCAL_CONFORMANCE`), which needs sources that are never fetched or committed: `run` leaves the test out and says which environment variable (`DOTAOSS_LUA_LOCAL_PACK`, `DOTAOSS_WORKSHOP_PACK_RADIANT`, `DOTAOSS_TEST_DEM_DIR`) and command run it, and with the variable set the test executes;
- tests of groups that run ignored tests on purpose (`--include-ignored` in `tools/test_groups.toml`);
- pending parity contracts: a canonical review test that is red until its fix wave lands is written `#[ignore = "pv3 RED: ..."]`, and the wave that fixes it removes the attribute in the same change. `run` does not execute them but counts them, prints `pending: N` per test binary, and fails when the number of ignored tests differs from the number of `pv3 RED:` tests the source writes (a test ignored for any other reason still fails the run). The `pending-contracts` step (`python3 tools/test_groups.py pending <group...>`) runs exactly those tests with `--ignored` and fails for each that passes, naming it: its wave has to un-ignore it. `ignored_audit.sh` accepts a file whose every `#[ignore]` has the `pv3 RED:` reason.

Nothing a peer sends may reach a panic, the dependencies' and std's included: it kills a server's match, and a browser
client, where nothing can catch it. `tools/panic_audit.py` (the gate's `panic-audit`, about a minute after a change of
`dotaoss_proto` or `dotaoss_wire`) proves it on the linked x86_64 code and prints the calls that lead to each panic it finds.
Most are checks the compiler cannot see are needless: take elements with `get`, count with `saturating_add`, and keep
`format!` and the arithmetic of `Duration` out of what a message sets off. Give a new function that takes a peer's bytes an
entrypoint in `tools/panic_audit/src/main.rs`, and its name a line in `entrypoints.toml` beside it.

What the main suites cover:

- `dotaoss_world/src/game/tests/determinism.rs` pins whole-match fingerprints (world hash and encoded view and event
  streams every 1500 ticks) on every map, and replays them with all-seeing drivers to prove that what a side is shown
  never changes the simulation. A deliberate rule change re-records them with the ignored `print_pins` and
  `print_blind_pins` tests; `cargo test --profile test-release -p dotaoss_world --features bench --bench dummy -- --test`
  checks the bench digests in the `game_determinism` group (and `tools/gate extended` also verifies them under `[profile.bench]`
  via `cargo bench -p dotaoss_world --features bench --bench dummy -- --test`). The bench of the Lua host
  (`cargo bench -p dotaoss_lua --bench lua_host`) pins what its scripts see and order in the same way.
  Rule identities never enter these state/output digests. Keep the golden expectations: a changed source hash
  must not automatically approve changed output. A merge needs new pins only when its actual output changes;
  hashes of two changed matches cannot predict the output of their combined rules.
- `dotaoss_testkit/tests/host_faults/` exercises host admission, chat, spectators, picks, pause/leave, and `FaultPipe`
  bad-network modes deterministically in memory; `dotaoss_server/tests/match_lifecycle/client.rs` plays a lockstep match
  over a real socket; `dotaoss_server/tests/network_transport/bad_links.rs` runs tick-5 reconnect, half-open idle, and
  malformed/oversize loopback socket smokes (and with `--features websocket` over `ws://` and `wss://`, test certificate
  in `dotaoss_server/tests/tls`).
- `dotaoss_scenarios/tests/` runs black-box causal gameplay, view-contract, and replay-parity suites through `dotaoss_testkit`.

The `phase-profile` feature of `dotaoss_server` times the regions of a tick. For profile-guided release builds of
`dotaoss_server` (and verification that PGO preserves bit-identical determinism pins and benchmark digests), run
`tools/build_pgo.sh build` and `tools/build_pgo.sh verify`.

## Matchmaking integration

The game-specific rulesets and local launch guide live beside `dotaoss_radovid`:
[matchmaking.md](crates/dotaoss_radovid/matchmaking.md) and
[radovid.example.toml](crates/dotaoss_radovid/radovid.example.toml). Control protocol upgrades require rebuilding
matchmaking clients alongside the service (see `matchmaking.md`); this is independent of the game's own wire fingerprint.
