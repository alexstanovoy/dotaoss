# dotaoss_lua

Workshop bindings for `dotaoss_bot_sdk`. Each `LuaTeam` implements `Bot` over filtered `ClientSession` observations. Language execution,
collection, module-name validation and interpreter limits are provided by `luagee`.
The binding issues ordinary `IssuedOrder`s; it changes no simulation rules.

One `LuaTeam` owns a team's state. Each override has its own environment, while
`require` shares the team's module cache. Takeovers run every tick; otherwise modes
arbitrate every nine ticks with transition hooks, the team's seats on ticks spread over the
nine so that their arbitrations do not share one tick's fuel. Team, ability/item, purchase and
courier hooks use the same scheduler. Errors end only their callback: previously issued
orders and chat stay committed, and later callbacks run within the remaining fuel budget.
Repeated fuel diagnostics are eligible once per thirty ticks.

Team push/defend hooks return a table containing exactly numeric keys 1, 2 and 3
in engine TOP, MID, BOT order, with finite values in [0, 1]. Sparse trailing keys
and other extra fields are rejected by a bounded raw traversal. The decoder normalizes negative zero.
The pair is published as soon as both lane hooks succeed, independently of errors
in TeamThink, farm, roam or Roshan hooks. If either lane hook fails or returns a
malformed value, the previously published pair is kept for that frame; an absent
or nil lane hook resets its own value to native policy when the pair succeeds.
Every team hook is attempted independently, including farm, roam and Roshan after
an earlier error. The first error is reported; later errors increment
`HookActivity::suppressed_team_errors`, included in warnings and match totals.
A team-hook error is attributed to the first configured Lua seat (which need not be
wire slot zero), without cancelling its orders or its Think. All seats share the tick fuel budget.
These are script decisions, so late output does not rewind published desires with
command continuations. Typed lane access translates core MID=0/TOP=1/BOT=2 into
the engine order rather than indexing the stored values with a core id.

For a preselected two-player Shadow Fiend Solo Mid match, missing mode desires (or a nil desire)
use the native fallback; missing mode Think hooks use its actions. Explicit empty Think functions
remain overrides. The current native slice covers laning, visible attacks, retreat, nearby farming,
legal skill/talent learning, raze/Requiem use, carried regeneration items, a baseline equipment
build and courier delivery. A full takeover receives no competing native fallback actions.
A hero file that only supplies MinionThink keeps hero modes and auxiliary defaults;
an explicit minion hook replaces native courier management, including an empty hook.
Mode sources are loaded only when needed and retain the active turn's fuel budget.
Policy thresholds and the equipment build are documented reconstruction assumptions;
this does not claim the closed engine's exact policy. The native fallback never buys
back (scripts may, through the buyback calls); queued-action completion is a separate
capability. Native work enters through hidden pinned
callbacks under the same tick fuel.

The first source-backed Laning slice replaces pregame attack-movement with a
controller-owned move 300 units behind the observed own mid T1, for the no-creep
single-bot case. Its 100-unit arrival rule, reference build,
transport adaptation and unimplemented branches are documented in [native_laning.md](native_laning.md).

Defaults are 500,000 fuel per call, 2,000,000 per team tick and 256 MiB memory.
Host storage reserves 16 MiB against that cap, including bounded snapshot replacement
and handle maps. Snapshots hold at most 4 MiB of copied facts; unit and ability caches
hold at most 8,192 entries each; each bot returns at most 64 orders per turn.
Module banks validate names, module count and source sizes before copying, and
reserve storage for module-loading copies. Roots and userdata retention stay charged
through collection. All numeric arguments crossing into protocol coordinates are
finite; coordinate conversion uses nearest-even Q16.16 rounding and a 9,216 offset.

The default crate uses no filesystem or threads. `LuaTeam` bounds script execution with fuel and runs scripts on the
caller's thread, which needs at least 512 KiB of stack in a release build (a recursion
bomb aborts the process at 256 KiB); run it on a 16 MiB thread, as every host here does.
Unoptimized builds need more than the 2 MiB libtest gives a test thread, so run this
crate's tests with `--profile test-release` or with `RUST_MIN_STACK=16777216`. Feature `native` supplies
`NativeTeam` with a 16 MiB worker stack and one outstanding request. Native defaults
are 100,000,000 fuel per call, 600,000,000 per team tick and a one-time
4,000,000 initialization fuel ceiling per script chunk (`DEFAULT_INITIALIZATION_FUEL`,
capped at `MAX_INITIALIZATION_FUEL` = 10,000,000), which lets large Workshop module
trees initialize once. Its fuel allowance bounds initialization in the first gameplay ticks.
Each script chunk consumes its initialization allowance at most once; any later callback
or retry runs under the ordinary per-call and per-tick budgets. A chunk whose load failed is
loaded again after 1, 2, 4, … ticks, at most 900 apart, so a pack missing a module costs a few
attempts rather than one per tick. Native interpreter limits may
only reduce the Workshop host's `SCRIPT_LIMITS`. The reference game's script runtime accepts 120 upvalues per function
and scripts written for it rely on that limit.
`NativeConfig` and so `dotaoss_botscript` start from it. `LuaTeam::new` takes the limits its caller passes, so an embedder that
passes the interpreter's `Limits::DEFAULT` keeps 60 upvalues per function. Active and retiring workers share a process-wide
limit of 32.

The optional `--think-ms N` live deadline uses 250,000 fuel per call and 800,000 per team tick. Three consecutive
misses retire the worker. Late replies are discarded before submitting another snapshot. A timely reply resets the miss
counter, and ticks spent on one-time initialization do not extend it. The next request acknowledges whether the previous
turn was accepted. The worker restores discarded host continuations such as attack-once completion before computing that
request, while keeping Lua script globals. Cleanup leaves timed-out work to finish on its bounded fuel.

Native directory preloading rejects symlinks, submounts, nonregular files and sources with several hard links, and reads
a source only through the descriptor that it checked. Tree depth, entry count and source bytes are bounded.
Linux requires `openat2` and procfs: every entry is pinned before it is classified, and resolved again beneath the pinned
root. Other Unix platforms, such as macOS, open each entry by name in its already open directory and refuse one that was
replaced after it was checked, so a directory swapped for a symlink does not lead out of the pack. They are weaker in three
ways: a replacement may be opened, though not read, before it is refused; a submount is recognized by its device number
alone; and a symlink swapped into the path above a root, while that root is being opened, is followed.
Setup I/O has no latency guarantee. Thinks load exclusively from the completed bank.
`bots/` and bare module names address pack sources; `game/` addresses the optional
runtime-source root. Diagnostics use logical module names.

## Determinism

By default two runs of the same match can differ. `dotaoss_botscript` draws the interpreter's hash key and the random
seed of `math.random` from the operating system's entropy at startup and prints them (`script_keys ...`) before it
connects. Fuel bounds bot turns by default. Selecting `--think-ms N` can make `deadline_ticks` depend on machine load.

Reproducible mode needs both `--hash-keys A,B` and `--rng-seed N`. Supplying only one draws the other from entropy.
With both supplied, bot turns are fuel-bounded and `deadline_ticks` stays at zero even if `--think-ms` is set.
Two runs give the same
orders when all of these are equal: the pack and runtime sources, the `dotaoss_botscript` binary (with the `luagee`
version it was built against), the keys and seed, the selection policy (`--selection`, `--hero`, `--team`) and the
game the bot is shown (the match seed and what the other seats order). Pinned by
`explicit_keys_reproduce_live_orders_and_two_offline_refeeds` and `measured_native_turn_reports_exhaustion_on_its_exact_tick`
in `tests/embedding_statistics.rs`, which play a local match and compare the orders of a live run with two re-feeds.
The host is not among those inputs: script `math` and `^` use the interpreter's portable algorithms
(`MathMode::Deterministic`, forced for every `LuaTeam`), never the platform's libm, so a re-feed on another machine,
libc or Wasm gives the same bits (`tests/runtime_sandbox/deterministic_math.rs`).

What each flag is for. The seed is the one that changes what a script sees: `math.random` follows it, and other seeds give
other orders (`orders_follow_the_random_seed_and_ignore_the_hash_key`). The hash key does not: the interpreter's output,
iteration order, fuel and memory accounting are identical under every key, and the same test shows equal orders under
another key. The host still asks for both so that a run states every input of its interpreter (both are printed and
written to the summary); a reproduction may use any hash key.
A bot match is reproducible only when the script's orders are: the orders of a script bot are an input to the match,
and the match itself stays deterministic given them.

`--record-views PATH` records the first joined seat's filtered observations. A
lockstep team uses that seat when the observations arrive at the same tick.
`--replay-in PATH --seat N --hash-keys A,B --rng-seed N` re-feeds those views
synchronously without a server. Add `--replay-scope team --selection fixed` to
run every teammate on its recorded hero. Live gameplay and fixed re-feed
create a fresh gameplay VM and run the same lane-assignment callback each
full-map tick. Draft callbacks run in a separate VM. Team re-feed has the
deciding seat's observations and request ledger. The re-feed rejects fogless
recordings and requires the current wire fingerprint.

## Building and testing

`dotaoss_lua` is a member of the DotaOSS workspace, outside the default members like `dotaoss_dem_convert` and `dotaoss_gym` (a plain
`cargo build` does not compile the interpreter), and builds on `luagee`, the Lua interpreter, from crates.io. Run these from
the DotaOSS repository root:

```sh
cargo build --release -p dotaoss_lua --features native      # the dotaoss_botscript binary
cargo test --profile test-release -p dotaoss_lua --features native
cargo clippy -p dotaoss_lua --all-targets --all-features -- -D warnings
```

`tools/gate` covers it as well (clippy and the `lua` test group), and `tools/gate extended --wasm` also the fuzz target and the
wasm check.

Run `dotaoss_botscript` (`target/release/dotaoss_botscript`) with `--scripts DIR --team radiant`.
Options include `--runtime-scripts DIR`, `--address HOST:PORT`, `--hero KEY` and
`--think-ms N`. Use `--map dota|demo --rules default|solo_mid|hero_demo` for selection rules. The host
assumes `dota` with `default` rules for larger lobbies and `solo_mid` for two-seat lobbies.
`--selection fixed` skips draft `Think`. The default `--selection pack`
runs it against the live lobby. Both use `--hero` as a fallback and load
gameplay scripts after the server confirms the final picks.
The `dotaoss_bot_sdk` runner drives the joined seats. `DOTAOSS_SEATS` accepts
server-style `key_hex:team:name[:kind]` reservations; only the selected team's bot
seats are used. Without credentials it joins one unreserved seat. Keys never belong
on the command line.

`dotaoss_botscript --api-catalogue` prints the installed global, unit, ability and library names as TSV without
loading sources or connecting. Save that output, then run `python3 -I tools/bot_api_census.py DIR --catalogue FILE`
to inventory a preselected Shadow Fiend's entry/module closure. `--runtime DIR` includes runtime modules;
`--hero KEY` chooses another short hero name and `--pack-selection` includes selection hooks. The JSON includes
missing names with source locations, presence coverage, dialect features, unresolved imports and native mode
hook dependencies. A function-name reference separates engine API candidates from unclassified script helpers;
`--api-reference FILE` can replace it. Shared branches and ambiguous receivers are conservatively included.
Presence coverage is not execution, signature or behavior coverage; static analysis does not prove complete
dynamic reachability. Unclassified calls and unresolved imports require separate validation. Sources are read locally
through bounded pinned descriptors; they are never copied into the repository or executed by the scanner.

The normal test group runs original small scripts through complete matches.
It reports local-source conformance separately as not run when no pack is configured;
setting `DOTAOSS_LUA_LOCAL_PACK` also enables that contract in the group.
`tools/test_lua_local.sh` is explicitly optional: set `DOTAOSS_LUA_LOCAL_PACK` and,
when required, `DOTAOSS_LUA_RUNTIME_SCRIPTS`. It runs the ignored local-source match
without copying source into the repository. `fuzz/fuzz_targets/lua_binding.rs` (here,
a fuzz workspace of its own run with `fuzz/fuzz.sh`) drives Lua source, hostile arguments,
collection modes and varied game states.

For a local match run the [gym arena example](../dotaoss_gym/README.md).

## Built-in fallback contracts

The fallback shares `dotaoss_bot` with native bots and uses catalogue data and received observations. Its fixed policy and work bounds are:

| Choice | Classification | Evidence or reason |
|---|---|---|
| Two SF heroes, Solo Mid rules | Own design | Scope of the Solo Mid native fallback; Workshop packs on the full `dota` map also have delegated mode fallback (`default_bot/workshop.rs`). |
| Mode arbitration every 9 ticks | Own design | Bounds repeated arbitration work; overrides still Think each tick. |
| Laning/attack/farm/retreat desires 0.3/0.6/0.4/0.95 | Own design | Explicit ordering of the fallback modes. |
| Retreat below 35% HP, held until 90% | Own design | Hysteresis avoids repeatedly switching modes near a threshold. |
| Attack/farm radius 900; item/courier threat radius 1000 | Own design | Local decision radii, not claimed engine policy. |
| Raze distances, radii, damage and mana costs | Sourced: simulation catalogue | `dotaoss_core::rules::RAZE_DISTANCE`, `RAZE_RADIUS`, hero definitions and received ability rows. |
| Raze creep cluster at least 2; mana reserve at least twice the cost | Own design | Resource and target selection. |
| Requiem requires received souls and an enemy within attack range | Own design using sourced facts | The decision is ours; souls, range and ability metadata are received/catalogue facts. |
| Learn available ultimate before ordinary active skills, then passives, by slot; available talents first | Own design using sourced legality | Selection priority is ours; `learnable` and `may_learn` come from the view. |
| Regeneration useful at half its restoration amount; avoid interruptible recovery near threats; Phase during retreat | Own design using sourced effects | Amounts, aim, active effect, mute and cooldown are read from item/effect metadata. |
| Equipment: 2 branches, Wraith Band, Bottle, Boots, Wand, Treads, Dragon Lance | Own design | Baseline equipment goals, not an engine build. Recipes and purchase legality are catalogue/binding data. |
| Recipe projection: 1024 visits, depth 16, bounded pending stack | Own design | Work ceiling. Exhaustion skips the entire optional equipment projection; VM fuel exhaustion still errors the turn. |
| Courier command lease 30 ticks | Own design | Retry lost/rejected requests without resending every tick. Tick rate is sourced from rules. |
| Pregame movement command lease 30 ticks | Host execution contract | Initial command, bounded retry, immediate retarget and one cancellation on arrival. Shares the courier retry interval. |
| Courier delivery/stash/return, burst and shield selection | Own design using sourced legality | Ability ids, cooldown, mana, ownership and handoff/stash ranges come from catalogue/views. |
| Pregame no-creep Laning: move 300 behind own mid T1, 100-unit arrival tolerance | Pregame movement contract | See native_laning.md for behaviour, supported conditions and tests. |
| Other lane targets: 200 behind the observed friendly front, 256-unit cells towards home | Own design | Existing fallback outside the pregame slice. |
| Native attack-once lease: observed windup plus 1 second, clamped to 1–10 seconds | Own design using received timing | Bounds silence after an unlaunched order is rejected or lost. Launch facts take precedence at expiry. Explicit script once requests have no native lease. Discarded host turns restore the previous continuation checkpoint. |
| Missing/nil GetDesire falls back; explicit empty Think overrides; MinionThink-only files retain hero defaults; explicit minion hooks replace courier defaults | Inferred compatibility contract | Implements the host's documented composition of scripts and native policy. Not verified against the closed engine. |
| Engine player ids: Radiant 0–4, Dire 5–9; rank from the received roster, only a proven contiguous prefix before that roster | Inferred compatibility contract | Distinct from wire seat ids. No live-engine mapping verification is claimed. |
| BOT_MODE ids 1–22 in `team::BOT_MODES` order: laning, attack, roam, retreat, secret_shop, side_shop, push_top/mid/bot, defend_top/mid/bot, assemble, team_roam, farm, defend_ally, evasive_maneuvers, roshan, item, ward, rune, outpost | Inferred compatibility contract | Host constants pinned to this order; original engine constants remain to be verified. |
| Engine lane TOP=1/MID=2/BOT=3 mapped to core MID=0/TOP=1/BOT=2 | Inferred engine ids; sourced core ids | Typed conversion pins the distinction; the pin is not engine evidence. |
| GetAttackPoint base seconds; GetAttackSpeed normalized multiplier | Inferred compatibility contract | Documented in API.md; conflicting script usage requires live-engine verification. |

The inferred contracts and unsourced policy choices require verification or an
explicit decision to retain an own-design policy before claiming engine parity.


Embedding measurements and recorded runs
---------------------------------------
`dotaoss_botscript --hash-keys A,B --rng-seed N` fixes both interpreter streams; the used
keys and seed are always printed before connection or source loading. What supplying them
guarantees is under "Determinism" above.
`--summary-json PATH` opts into bounded per-turn fuel and per-thread CPU histograms and
catalogue API counters. Histograms report exact min/max and base-two bucket upper bounds for
median/p99. No timing measurements or API wrappers are installed for ordinary play.
CPU splitting distinguishes snapshot capture, unit/ability handle construction, API work
(excluding that construction), and other script execution. Fuel includes interpreter and host
charges; it is not a count of bytecodes. A turn's CPU time uses the thread CPU clock on Linux, macOS and
FreeBSD, and is zero elsewhere, as the other times are; API and handle calls are timed on the monotonic
clock, which is read without a system call, and each turn scales them by its CPU share of its wall time.
Handle and unit lookups are indexed and charge one fuel however many handles are pinned or units are tracked.
`--record-views PATH` records the first joined seat's filtered message stream using the existing
replay framing. `--replay-in PATH --seat N --hash-keys A,B --rng-seed N` re-feeds it synchronously
without a server, networking or wall deadlines. Use the same selection policy, source and binary.
Fogless server recordings are refused: they do not retain the original seat observations.
Both modes can write the same summary. Tick lists retain their first 256 entries with a total;
API names are limited to 512 installed names including one other bucket. The first error retains
at most 1024 Unicode characters and JSON encoding escapes control characters. Summary output is
written beside its requested destination then atomically renamed; paths never come from scripts.

Summary measurement costs under a tenth of a microsecond per API call (Ranked Matchmaking AI's 5,000 calls per tick: 0.4 ms).
It can change wall-deadline discard timing: measured live games are not strength-comparable with
unmeasured games. Supplying both keys and seed selects deterministic fuel-only execution in either
case. Recorded views are atomically published only on success, capped at 256 MiB compressed and 16 GiB
unpacked, with no frame cap; a cap or write failure stops the run with an error and removes the temporary recording.
Re-feed requires the exact current wire fingerprint and refuses simultaneous recording.

Internal native policy and decoder callbacks are timed under the fixed `other` bucket, so their
work is not attributed to the interpreter. Discard ticks include script-failed outboxes as well
as late results; a delayed failure and its late event count as one recent discarded turn.
The instruction measure is fuel. `Lua::memory()` already supplies currently accounted heap bytes;
additional allocation and collector statistics belong in the independent interpreter embedding API.
