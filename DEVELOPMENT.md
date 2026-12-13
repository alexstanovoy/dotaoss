# Developing DotaOSS

## Crates

```
dotaoss_proto        wire vocabulary and codec                    deps: serde, postcard, miniz_oxide
dotaoss_core         rules a player may know                      deps: dotaoss_proto
dotaoss_derive       world fingerprint derives (proc-macro)       deps: proc-macro2, quote, syn
dotaoss_server       simulation, network, lobby, CLI              deps: dotaoss_proto, dotaoss_core, dotaoss_derive, dotaoss_replay
dotaoss_client  logic every client shares                    deps: dotaoss_proto, dotaoss_core, dotaoss_replay
dotaoss_replay       replay I/O, metadata and team sight          deps: dotaoss_proto, dotaoss_core
dotaoss_radovid      optional matchmaking helper                  deps: dotaoss_client, dotaoss_proto, radovid
dotaoss_gym          in-process training and evaluation           deps: dotaoss_server, dotaoss_client, dotaoss_replay, dotaoss_core, dotaoss_proto
dotaoss_lua          bot-script host                              deps: dotaoss_client, dotaoss_core, dotaoss_proto, luagee
dotaoss_dem_convert Source 2 .dem to .drp replay converter       deps: dotaoss_core, dotaoss_proto, dotaoss_replay, dotadem
dotaoss_testkit      black-box causal E2E test framework          deps: dotaoss_server, dotaoss_client, dotaoss_replay, dotaoss_core, dotaoss_proto
dotaoss_scenarios          black-box E2E gameplay/view/replay suites    dev-deps: dotaoss_testkit, dotaoss_client, dotaoss_replay, dotaoss_core, dotaoss_proto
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
- `dotaoss_derive`: proc-macro crate providing `#[derive(StateHash)]` and `#[derive(Specimen)]` for `dotaoss_server`'s
  world fingerprint and coverage tests (`publish = false`).
- `dotaoss_server`: the `World` and its systems, the random streams, the lobby, the network loop, replay recording, and
  `LocalMatch`. The binary is `dotaoss_server`.
- `dotaoss_client`: the match reducer (`ClientSession`, `Seat`) and the native bot loop and TCP API
  (`Link`, `Net`, `join`, `play`). `transport` adds polling through `MatchSource`, `websocket` adds native WS/WSS,
  and `web` adds the browser's `WebSocketLink`. `replay` adds file and in-memory playback. `ui` adds the
  drawing-side parts and enables both `transport` and `replay`.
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
  with `.meta` trailers. Isolates the `dotadem` dependency outside the default members.
- `dotaoss_testkit`: shared black-box causal test framework (`publish = false`). Drives `dotaoss_server::local::LocalMatch`
  strictly through the public wire/session interface (`dotaoss_proto::Order` and `dotaoss_proto::Cheat`), validates updates
  through real `ClientSession` and `TeamProjector` instances, and synchronizes via causal events and `Duration` rather
  than raw server ticks or internal `World` access.
- `dotaoss_scenarios`: black-box end-to-end gameplay, replay-parity, and view-contract test suites built on `dotaoss_testkit`
  (`publish = false`). Kept separate from `dotaoss_server` so behavioral tests cannot reach into server internals.
- `dotaoss_dev_features`: development-only empty crate (`publish = false`) added as a `[dev-dependencies]` edge on every
  workspace crate. Cargo resolves dependency features per invocation, so without it `cargo test -p A` and
  `cargo test -p B` would compile shared third-party dependencies with different feature sets (twice). `dotaoss_dev_features`
  unifies those features across all test builds, and `python3 tools/feature_forks.py` enforces zero feature forks in
  `precheck.sh` and `gate.sh`.

## Running a server

`dotaoss_server --help` is the reference for every option. Select a map with `--map dota|demo` and a rule preset with
`--rules default|solo_mid|hero_demo|captains_mode`. It serves one lobby and one match, then exits. The defaults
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
- Neither stdout nor stderr ever carries a key.

## The client library

`Link::play` hands your closure the `ClientSession` every tick: the current and previous view, tracks of units seen,
projectiles, recent events, and the orders standing after the server's answers. It returns an `Option` or a `Vec` of
orders; an order that repeats the standing one is not sent again. While the hero is dead, orders that need its body
are held back and counted (shopping still goes out, into the stash); `IssuedOrder::courier` drives the courier. The
outcome reports the seat, the winner (`Team::Neutral` for a draw), the last tick and the refused and held-back orders.

Start bots in lockstep (`--mode lockstep`): in realtime the server skips ticks a slow client misses. The socket
transports answer pings and redial on a broken connection (`Redial`); the server gives the seat back to the same key
once the old connection is gone, and standing move or attack orders are sent again. A player who leaves is absent,
not beaten.

For more control, the parts compose: `join(transport, name, hero, key)` takes a seat over any `Transport`;
`play(transport, seated, observer, decide)` drives it with an `Observer` on every snapshot and event batch; `Seat`
turns the lobby and `MatchStart` into a session for a loop of your own.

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

## Protocol: append-only

Ids and wire positions are append-only, like protobuf field numbers, because postcard encodes variants and fields by
position. This covers hero, ability, item and effect ids, the variant index of every wire enum and the field order of
every wire struct.

- A new id takes the next number; a new variant or field goes last.
- A removed id is retired for good, never reused; tables indexed by id keep a placeholder.
- `crates/dotaoss_proto/registry/ids.txt` (every id, its Dota key, live or retired) and `wire.txt` (every variant index
  and field position) only grow. Tests fail on a position that changed, disappeared or isn't registered yet, and on a
  table that disagrees with `ids.txt`.
  The protocol build generates the Rust ID constants from `ids.txt`. Record Rust spellings that differ from the
  defaults and the item keys that need named constants in `registry/rust-names.txt`.

There is no version negotiation. A client sends `dotaoss_core::WIRE_FINGERPRINT` in its `Hello`: a hash of both
registries and of `dotaoss_core::RULES_IDENTITY`, a content-derived `u64` computed by `dotaoss_core/build.rs`. A server of another fingerprint answers
`WireMismatch` and closes, so two builds that disagree, a balance change included, fail at the door instead of in
mid-match.

`RULES_IDENTITY` is an identity, never an ordered counter. No author bumps it, checks in generated values, or
renumbers it after merging another rule change. The build follows production module declarations from
`dotaoss_core/src/lib.rs`, `dotaoss_server/src/game/mod.rs`, `dotaoss_server/src/engine/mod.rs`, and the simulation helpers
exported by `dotaoss_proto/src/lib.rs`. It excludes the core's item-data, compatibility and text-only modules;
server transport, lobby, chat, CLI, profiling and spectator plumbing; and the protocol's message, framing,
credential and codec modules. New protocol root modules must be classified explicitly as simulation helpers or
wire plumbing. Decision helpers in the server belong under `game` or `engine`.

The graph includes order validation, per-side visibility/event mapping, map/configuration decisions, and literal
`include!`, `include_str!` and `include_bytes!` inputs, including qualified standard-library macros. Module bindings
bring newly declared files into the graph; unreferenced files and `cfg(test)` modules are ignored. Production
`#[path]` modules are refused explicitly, including conditional path attributes that could be active in production.
Rust includes may contain inline declarations, but external modules belong in the normal module tree.
The Roshan data module's visibility is normalized so exporting its tables leaves the identity unchanged. Its
declaration and table contents still enter the hash.
Protocol IDs and generated core hero and neutral declarations enter the hash at their include sites. The rules
build uses the same generators as the compiler inputs, so changes to an imported value or a manual override
flow into the relevant identity.

Canonicalization uses exact `syn`, `proc-macro2` and `prettyplease` versions. It removes comments, documentation,
test-only declarations and layout; normalizes optional trailing commas and single-expression match-arm braces;
and sorts imports. Tuple commas, literal contents, macro punctuation and matchers remain significant. Opaque
macro fragments are retained conservatively instead of guessing where an item ends. Other production refactors
can change the identity: this is a source contract, not a proof of semantic equivalence. If parsing fails, the build
warns and hashes CRLF-normalized raw source under a separate tag, leaving rustc to report the actual source error.
The real-tree source test requires zero fallback inputs, so new syntax must be supported by the pinned parser
before it can pass the gate.

The whole private `dotaoss_core/src/data/` directory belongs to `Catalogue` prefix agreement. Its Rust sources are
parsed and watched as validation inputs, without entering the rules hash. Its `mod.rs` must re-export only
`ITEM_ROWS`. Impl blocks, extern code, macro declarations/exports and non-builtin macros are refused, including
nested declarations; use ordinary private constant/function factories. Adding a data helper and an item row
preserves the identity and older catalogue prefixes. Each row also binds its associated `ItemId` names and literal numeric values,
found at every AST depth: changing an existing binding cannot bypass agreement, and a constant for an appended id
leaves older prefixes unchanged. Keep these declarations as literal `ItemId(u16)` values. Match metadata keeps the
frozen `rules_version: u32` header field, zero for content identities, and appends `MetaRecord::RulesIdentity { identity }`.

Hash inputs have sorted repository-relative UTF-8 paths, framed lengths, explicit little-endian encoding and a
versioned SHA-256 domain. Machine paths, Git history, timestamps, compiler debug output and target settings do not
enter it. The first eight digest bytes form the identity; the existing 64-bit wire has the same finite
hash-collision limitation and neither is authentication. Compiler/dependency behavior is checked by determinism tests.

The build script reads bounded, regular, repository-contained inputs, follows no symlinks, performs no network
requests and launches no processes. Dynamic includes are refused. It writes only in Cargo's output directory and
only if output changes. Cargo watches each traced file individually, the private data validation files, and the build
helper itself. Editing a test file under `dotaoss_server/src/**/tests` does not rerun the identity builder. Changes to
an inline test in a traced production file can rerun it while preserving the identity. There are no directory
watches: adding a production module changes its watched parent declaration; deleting a traced file invalidates its
watch. A gate-only fence also keeps new manual view impls (such as `ClockShift` behavior) out of the wire view
module; its existing client read helpers stay wire-only, with no extra build watches. A complete repository
checkout is required, including the server rule sources even for client builds.
Packaging individual crates for crates.io is not supported by this build arrangement; publication policy is separate.

### Admitted wires

A change that only adds items (their rows and the mechanics only they reach) leaves every older build's games as they
were, and may let the older build's clients, servers and replays in: `dotaoss_core::ADMITTED_WIRES` lists such wires, each
with the catalogue prefix its build holds. An entry is a claim that the older build's rules are unchanged, and its
evidence is the wire's corpus, `crates/dotaoss_server/tests/admitted/WIRE/`: replays of the scripted matches of
`crates/dotaoss_server/tests/admitted/scenarios.rs`, recorded by a build of that wire, and `corpus.txt`, that build's
count of their records, snapshots and world fingerprints. The matches hold every item of the catalogue, carry each
into blows on lane creeps, and use every one that has a use to effect (the match tells of the use; a channel runs to
its end), between heroes that cast, attack, regenerate and slow each other under status resistance. The `admitted`
test of `dotaoss_server` plays the matches again and fails on the first record that departs, on a wire without a corpus,
on a corpus of a wire no longer admitted, and on matches that leave an item unused. A finite corpus is evidence, not
proof: what it does not play, it does not check.

A client speaking to a server of an admitted wire says that wire and that catalogue in its hello: the wire a
matchmaker's handoff names, or, on a direct connection, the one the server's `WireMismatch` names, the connection
dialing again speaking it. That fallback happens once in the life of a link; a server naming yet another wire after
it is a hard failure. A server can thus move a client only to a wire the client's build explicitly admits, backed by
a corpus, and onto that build's shorter catalogue; it was the authority on the match anyway.

To admit the wire of commit `C` (the commit the change was branched from):

1. `tools/admitted.sh corpus C` exports `C` with `git archive`, lays this tree's corpus programs over it, builds it in
   release (the radovid checkout beside this repository is linked in, as `dotaoss_radovid`'s manifest names it) and
   writes the corpus. It refuses a corpus whose matches leave an item unheld or unused.
2. Add the entry: the wire the script printed and `Catalogue::FULL.prefix()` of `C`. A build-time check refuses a
   catalogue this build does not hold alike.
3. Run the `admitted` test. A departure is a rules change: fix it, or drop the entry and its corpus and say so.

When `C` lands under another hash (a restack), update the `commit` line of `corpus.txt` and check that
`tools/admitted.sh build` still builds the corpus' wire from it; if the wire moved, write the corpus again. A change
to the scripted matches changes every corpus: write them all again from their commits.

`tools/admitted.sh build` builds the server and a small client (`examples/admitted_peer.rs`) of every corpus' commit;
`crates/dotaoss_server/tests/network_transport/admitted_builds.rs` plays each against this build both ways. The builds live in
`admitted/` of Cargo's target directory (`ADMITTED_BUILDS`, an absolute path, names another; the test reads the same
variable). Every failure of an export, a build or a wire check fails the script and deletes its work directory.
Retention: only the verified executables of a wire are kept (`WIRE/bin`, with `WIRE/sums`, their SHA-256,
`WIRE/wire` and `WIRE/stamp`, the commit and programs they were built from); the export and the compilation target
are deleted after the build. Nothing cached is served unchecked: an entry is reused only when it is a real directory
whose stamp matches, whose executables are regular files matching their sums, and whose server says the recorded wire;
any other entry is deleted and built again, so nothing of an earlier build runs after a failed rebuild. The cache
path must be physical (its plain spelling, no symbolic link in any component; anything else is refused), and runs on
one cache take turns by a lock on the directory itself, so no lock file is written or followed. In the default cache `build` deletes the entries of wires no corpus names; a cache named
by `ADMITTED_BUILDS` may be another worktree's and is never pruned. The cache must stay under `ADMITTED_MAX_BYTES` (a
whole number of bytes, 1 GiB by default; anything else is refused before any work), or the script fails. A build
takes a minute or two; an unchanged stamp builds nothing.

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
memory. It plays the current wire and admitted wires. `TeamProjector` uses the recording's terrain and visibility
data to produce a team's view. The `dotaoss_client` feature `replay` enables this reader for client playback. The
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

Use the smallest loop that covers your edit, escalating to `tools/precheck.sh` before hand-off and `tools/gate.sh` before merge:

1. **Focused test or module (~8 s incremental rebuild):**
   `tools/test-fast.sh -p dotaoss_server --test <file> -- <filter>` or `tools/test-fast.sh -p dotaoss_server --lib -- <module>`.
   `tools/test-fast.sh` runs `RUSTC_WRAPPER="" cargo test --profile test-fast` — the same `opt-level = 3`, `debug-assertions`, and `overflow-checks` as `test-release`, with `incremental = true` and `codegen-units = 64` (clearing `RUSTC_WRAPPER` so `sccache` does not disable incremental compilation).
2. **Affected subsystem groups:**
   - `python3 tools/test_groups.py list` prints all 30 groups and marks heavy setup/bench/importer/tooling groups.
   - `python3 tools/test_groups.py plan` shows which groups and crates your diff since `origin/main` affects.
   - `python3 tools/test_groups.py run --profile test-fast <group...>` runs specific groups; `python3 tools/test_groups.py run --affected --fast-only` runs only the fast affected Rust groups in `test-fast`.
3. **Precheck (`tools/precheck.sh`):**
   The quick full-scope check before hand-off: clippy, feature-forks, source-level `test_groups.py check --no-build`, fuzz-check, affected test groups (defaulting to `--profile test-fast` with fast unit/match groups running before heavy `before`/importer/tooling groups, plus `radovid` and `dummy --test` on `test-fast`; set `PRECHECK_FAST=0` for `test-release`), the pending parity contracts of those groups (see below), and wasm checks. It stamps a green tree.
4. **Merge gate (`tools/gate.sh`):**
   The merge confirmation; its header lists every step: ignored-audit, feature-forks, compiled `test_groups.py check`, fuzz-check, clippy, wasm checks, all affected tests in `test-release` (and the `release` `codegen-units = 1` `dotaoss_server` for `dotaoss_radovid` e2e and `dummy` bench digests), `pending-contracts`, `cargo deny check`, the item/map importers (`tools/import_items`, `tools/import_map`, which check the committed tables against a Dota 2 install), and `fmt`. `dotaoss_lua` (clippy with all features, wasm check, and the `lua` group) is a workspace member like the others. The gate stops at the first failure, prints `GATE-OK`, and fails when a step can't run. `GATE_PRECHECKED=1` allows running `gate.sh` directly when precheck already ran elsewhere (e.g. an author branch handed off for landing). `GATE_FULL=1` (`PRECHECK_ALL=1`) runs everything, for releases and after a batch of changes.

Every test is in exactly one of the groups of `tools/test_groups.toml`, which follow the crates and the game's subsystems, and every file says which groups a change to it runs. `tools/test_groups.py check` proves both from libtest's own test lists (`--all` checks every crate and build; `--no-build` reads the tests from source and builds nothing), and `run` runs test binaries side by side within the CPUs the run may use (`TEST_GROUPS_CPUS` sets that share).

A gate run executes every selected test, so an ignored test is either classified or an error: `run` fails when libtest reports one ignored, and `tools/ignored_audit.sh` (the gate's `ignored-audit` step) rejects a file with an `#[ignore]` no gate step runs. Four kinds are classified:

- manual recorders (`MANUAL_RECORDERS` in `tools/test_groups.py`), which write reference data by hand and never run in a gate;
- optional local conformance (`LOCAL_CONFORMANCE`), which needs sources that are never fetched or committed: `run` leaves the test out and says which environment variable (`DOTAOSS_LUA_LOCAL_PACK`, `DOTAOSS_TEST_DEM_DIR`) and command run it, and with the variable set the test executes;
- tests of groups that run ignored tests on purpose (`--include-ignored` in `tools/test_groups.toml`);
- pending parity contracts: a canonical review test that is red until its fix wave lands is written `#[ignore = "pv3 RED: ..."]`, and the wave that fixes it removes the attribute in the same change. `run` does not execute them but counts them, prints `pending: N` per test binary, and fails when the number of ignored tests differs from the number of `pv3 RED:` tests the source writes (a test ignored for any other reason still fails the run). The `pending-contracts` step (`python3 tools/test_groups.py pending <group...>`, also part of the precheck) runs exactly those tests with `--ignored` and fails for each that passes, naming it: its wave has to un-ignore it. `ignored_audit.sh` accepts a file whose every `#[ignore]` has the `pv3 RED:` reason.

What the main suites cover:

- `dotaoss_server/src/game/tests/determinism.rs` pins whole-match fingerprints (world hash and encoded view and event
  streams every 1500 ticks) on every map, and replays them with all-seeing drivers to prove that what a side is shown
  never changes the simulation. A deliberate rule change re-records them with the ignored `print_pins` and
  `print_blind_pins` tests; `cargo bench -p dotaoss_server --bench dummy -- --test` checks the bench digests.
  Rule identities never enter these state/output digests. Keep the golden expectations: a changed source hash
  must not automatically approve changed output. A merge needs new pins only when its actual output changes;
  hashes of two changed matches cannot predict the output of their combined rules.
- `dotaoss_server/tests/match_lifecycle/client.rs` plays a lockstep match over a real socket; `tests/network_transport/bad_links.rs`
  through a proxy that delays, jitters, stalls and resets the line; `tests/network_transport/malformed.rs` against hostile peers. With
  `--features websocket` they also run over `ws://` and `wss://` (test certificate in `dotaoss_server/tests/tls`).
- `dotaoss_scenarios/tests/` runs black-box causal gameplay, view-contract, and replay-parity suites through `dotaoss_testkit`.

The `phase-profile` feature of `dotaoss_server` times the regions of a tick. For profile-guided release builds of
`dotaoss_server` (and verification that PGO preserves bit-identical determinism pins and benchmark digests), run
`tools/build_pgo.sh build` and `tools/build_pgo.sh verify`.

## Matchmaking integration

The game-specific rulesets and local launch guide live beside `dotaoss_radovid`:
[matchmaking.md](crates/dotaoss_radovid/matchmaking.md) and
[radovid.example.toml](crates/dotaoss_radovid/radovid.example.toml). Control protocol upgrades require rebuilding
matchmaking clients alongside the service (see `matchmaking.md`); this is independent of the game's own wire fingerprint.
