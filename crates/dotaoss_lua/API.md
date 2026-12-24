# API family extension contract

`api/context.rs` pins the internal interface for adding API families. The scheduler
and worker own the context; callbacks implement engine API behavior only.

```rust,ignore
fn get_something(context: &ApiContext, vm: &mut Vm, args: Args)
    -> Result<usize, LuaError>;
```

Register globals with `register_global`, unit methods with `register_unit`, and
ability/item methods with `register_method` and their installed method `TableId`.
Callbacks return the result count from `vm.results(&[Value, ...])`, or `Ok(0)`.
Arguments are zero-based. A method's argument 0 is its receiver, argument 1 its
first explicit argument. Values, strings, tables and userdata belong to luagee;
never construct interpreter handles or inspect interpreter internals.

Resolve unit arguments through `context.receiver` / `context.unit_id`. Units are
stable, pinned Lua tables, with identity held in the host map. Script fields and
metatables do not establish identity. Ability/item identities are resolved through
`api/abilities.rs`; validate against the current slot before issuing a cast/use.
New identity kinds or host facts must be coordinated with the host owner.

`context.state` is `api::Shared` (`Arc<Mutex<State>>`), local to one interpreter. `State.snapshot`
is a bounded copy of fog-filtered `ClientSession` facts, never a `World` or a full
server view. `State.current_slot` selects the active bot; `snapshot.players` is the
stable unit-to-seat authority even when a unit track expires. `State.unit` reads
remembered unit data; `KnownUnit.visible` distinguishes current sight. Nearby
queries must filter visible records. Do not infer an enemy's hidden fields.

Borrow state briefly, copy needed facts, and release the borrow before any Lua
reentry. Charge work with
`vm.charge_fuel` before scans, sorting, allocation or quadratic/cubic geometry.
Propagate `LuaError::Limit` unchanged. Numeric arguments of geometry, targeting and game queries must be finite;
use `vector::number` and `api/globals::integer/string`, which validate/charge input. Where Dota's own function
takes any float (`Vector`, `Clamp`, `RemapValClamped`, `Min`, `Max`, `RandomVector`, `RollPercentage`,
`GetLocationAlongLane`'s amount), NaN and infinity pass through to the answer as they do there: use `vector::float`
or the engine-number helper of `api/math.rs` (see "Dota 7.42a argument leniency" below).
Positions use `vector::position` and `context.vectors.location`, preserving the
coordinate shift and nearest-even fixed-point conversion. All retained storage
must fit the host reserve or a rooted charged userdata allocation.

`context.issue_hero` checks active-bot ownership and appends an ordinary pending
`IssuedOrder`. `context.issue_move` additionally accepts that seat's currently
visible, living courier and emits an ordinary courier movement order. It checks
current kind, owner and side; a remembered handle alone grants no control.
Up to 64 callback diagnostics are retained per turn (the first 63 and the last); further failures
increment `HookActivity::suppressed_callback_errors` and the end-of-match failure total.
Each validated action is committed when issued. An error or fuel exhaustion aborts only
that callback; preceding actions remain, and later callbacks run within the remaining fuel
budget. The native worker still discards late outputs. Actions must not change simulation state or call a `World`.

Three complete patterns are in `api/patterns.rs`:

- `GetBot`: global → active seat identity → stable unit table.
- `GetHealth`: receiver → filtered snapshot → Lua number, including dead heroes.
- `Action_MoveToLocation`: receiver + typed Vector → ordinary Move order.

They run through the same installation path as other families. Tests `match.rs`,
`api.rs` and `identity.rs` exercise their real `LocalMatch` order/state path;
`hostile.rs` checks forged receivers and malformed numeric/vector arguments.

## Engine values and observations

Signatures and result categories follow the [bot API dump](https://docs.moddota.com/lua_bots/)
and [engine enums](https://docs.moddota.com/lua_bots_enums/). Lua numbers represent
integer results too. Times are seconds; positions are world units. Engine XY
coordinates are protocol XY minus 9,216, with nearest-even Q16.16 conversion on
orders. Engine lane IDs TOP=1, MID=2, BOT=3 are translated explicitly to core lanes.
Vectors expose both `x/y/z` and the one-based numeric components `1/2/3`.

`GetOrigin` is an explicit legacy entity-position compatibility extension, rather
than a canonical bot-dump method. The lower-level engine
[CBaseEntity declaration](https://docs.moddota.com/lua_server/#CBaseEntity) lists
`GetOrigin(): vector`. Map units have no parent transform here, so it shares the
authenticated `GetLocation` callback, coordinate conversion and remembered position.
Owned heroes retain their last received body position after death and track
expiry, using the session's body memory. Forgotten foreign units raise
`unit is no longer known`; their remembered body memory is not a position fallback.
This changes the pre-existing `GetLocation` zero-vector fallback as well as
`GetOrigin`, preventing forgotten targets from being mapped to the world origin.
It introduces no additional facts.

`GetGameMode` reports the host's default pick rule for the map, All Pick (1)
on the full map and Solo Mid (21) on the mid-only map. The match stream carries
no separate draft-mode field. On every full-map gameplay tick, including
fixed-pick and replay runs, the pack's `UpdateLaneAssignments` can return a
table keyed by one-based team roster rank.
The host reads ranks 1–5 raw, accepts integer lanes 0–3, and publishes the
whole assignment only after validation. Callback errors preserve the previous
assignment and appear in the turn's failure count. `GetAssignedLane` reads that assignment
for allied roster heroes, reports MID in Solo Mid and otherwise returns NONE.

`GetBarracks` and `GetAncient` resolve building positions from the public map,
then return an authenticated handle only for a living building in the received
side's current sight. A remembered enemy building does not disclose its current
existence or health through these lookups. Missing or unseen buildings return nil.
The current barracks mapping is UNSOURCED: provisional indices are TOP
melee/ranged (0/1), MID (2/3), BOT (4/5). A primary engine constant declaration or
live engine observation must verify this order before claiming parity. The tests
check identities against the public map catalogue, not this provisional table.
Other nonnegative engine integers return nil. Invalid teams, negative/fractional indices and values
outside the engine integer domain raise ordinary Lua errors.

`Min` and `Max` compare exactly two Lua numbers, as Dota's do: `Min(a, b)` is `a` when `a < b` and `b` otherwise,
`Max(a, b)` is `a` when `a > b` and `b` otherwise, so NaN and infinity compare as the engine's float comparison does
(`Min(nan, 1) == 1`, `Max(1, nan)` is NaN, `Max(inf, 1)` is `inf`). Another count of arguments raises
`Min called with N arguments - expected 2`; text, `nil` and tables raise (Dota: "Parameter type mismatch"), and a
numeric string is not a number here.

Player ids are engine ids: Radiant 0–4 and Dire 5–9. Active-view queries derive
each side's rank from its public roster's wire seat order; wire seat 1 can therefore
be engine player 5. The host continues to use wire seats internally. Team arrays
contain occupied roster entries only. Out-of-range or fractional player/team ids
raise ordinary Lua errors; an unoccupied player id supplies no fabricated row.
With a selection lobby, player queries use its public rows until the first
view. `IsPlayerBot` uses the same trusted declarations throughout. An unused
player ID such as `-1` makes `IsTeamPlayer` return false. Unpicked names are
empty. `SelectHero` proposes a registry key from the advertised pool for an
eligible seat. In a live lobby the host refreshes public picks before each
selection frame and readies a seat after the lobby confirms its pick.
`MatchStart` determines the final hero scripts. Without a selection lobby,
the host can resolve only the configured contiguous wire-slot prefix during
selection. Fixed selection skips the draft `Think` callback.
`GetHeroLastSeenInfo` returns an array with the last received `location` and
`time_since_seen`, or an empty array when no corresponding observation remains. It uses the
session's remembered body even after short-lived entity tracking expires.
When the public roster withholds the real hero's identity, last-seen results list
received hero-body candidates instead of identifying a real hero or an illusion.

`IsPlayerBot` is a host-declared fact. Configured scripted seats always answer
true. The trusted launcher may additionally set `NativeConfig.declared_bot_slots`
or call `LuaTeam::set_bot_declarations` before execution. These declarations use
wire seat ids, contain at most ten distinct entries in 0–9, and default to empty.
Every other seat answers false, conservatively treating an undeclared controller
as human. This does not disclose controller information from the wire.

New bounded integer arguments use `api/globals::bounded_integer`: finite whole
numbers must fall within the specified bounds before conversion. The older
general numeric helper itself is unchanged; migrated calls validate their own bounds.

## Team lane desires

`GetPushLaneDesire(lane)` and `GetDefendLaneDesire(lane)` read this Lua team's
validated cache. Lane ids must be actual finite whole numbers; numeric strings
are rejected. Arguments use engine TOP=1, MID=2, BOT=3; they are translated
through the typed lane interface, not used as core indices (MID=0, TOP=1, BOT=2).
An absent override returns zero in non-Workshop embeddings; in prepared full-map
5v5 Workshop packs without `team_desires.lua`, the host publishes a post-horn
native push/defend lane baseline that any explicit `team_desires.lua` overrides.

`UpdatePushLaneDesires` and `UpdateDefendLaneDesires` are both attempted. Their
pair publishes immediately when both succeed, independently of errors in
`TeamThink`, farm, roam or Roshan hooks. Either lane-hook failure retains the
previous pair; with no previous pair both queries return zero. A missing or nil
return resets its own override when the pair succeeds. Table results require
exactly numeric keys 1–3, with finite values in [0,1]. Sparse trailing entries
and other extra fields are rejected. The decoder reads values raw and checks
cardinality with at most four calls to a captured original `next`, under the
same fuel budget. It does not invoke table metamethods, and normalizes negative
zero to positive zero.

Every team hook is attempted even after another fails; the first error is
reported. Later errors increment `HookActivity::suppressed_team_errors`; native
warnings include that count and match `script_failures` counts all errors of the turns whose orders were sent. The
summary's `script_failures` is that same count; errors of turns discarded past their deadline are
`discarded_script_failures`.
A team-hook error is attributed to the first configured Lua seat, which need not have
wire slot zero. Its Think and the other seats still run, and issued orders remain. The desire cache
is script decision state and is not rewound with rejected or late command
continuations. Queries expose no other team's cache or server-only state.

Unknown ability names and empty or invalid item slots return nil. Ability names
come from core definitions, including the hero's separate innate and talent tree.
Unlearned abilities retain handles at level zero. Innates have their granted level
and no cast or learning slot. Owned kit and talent views preserve handles while a
hero is dead. Item slots are inventory 0–5, backpack 6–8, stash 9–14 and TP 15;
backpack and stash items are not fully castable.

For a visible enemy, `IsFullyCastable` uses the server's boolean observation in
that side's tick stream. The observation keeps cooldowns and mana costs private.
For an owned unit, `IsFullyCastable` uses shared admission readiness before choosing
a target. It checks learned state, cooldown, mana, charges, backpack inactivity and
visible disables.
Owned illusions are never fully castable. Negative costs return false. Abilities whose
data permits casting while stunned retain that exception (currently a neutral ability,
not a hero-kit ability). A stored Bottle rune needs no charge. An item that requires charges
but has no received charge fact is not fully castable. Uncertain rounded mana (including a Mango
at its shown maximum) returns false. Unknown root/hidden-control state returns true
when the other readiness checks pass, so an unexposed hook followthrough does not
make every ability of its caster permanently unavailable. `CanAbilityBeUpgraded`
requires an affirmative own-side learnability fact; an absent fact returns false.
The [engine API dump](https://github.com/ModDota/API/blob/master/dump/script_help2.lua)
only specifies a boolean castability result; it does not specify partial-information
fallbacks. These fallbacks are explicit host approximations: identical filtered
views can correspond to different engine answers. Neither method promises that
an order will execute or have an effect.

Nearby and AoE queries consider only current visible units. AoE delay extrapolates
the observed displacement between visible samples, a negative delay looks back
along it and nothing bounds the prediction (a place far off the map is a place);
it reads no standing enemy order. An AoE search with no unit in reach answers
count `0` and the zero vector, as Dota 7.42a does. Remembered observations stop updating in fog. Private inventory, gold and
talent eligibility are copied only for the receiving side. Stock and catalogue
information come from the received view and announced match catalogue.

`GetUnitList` returns fresh arrays of currently visible living units, using the
`UNIT_LIST_*` categories. Remembered enemy handles do not keep a hidden enemy in
these arrays. Creeps and buildings use the public core kind metadata; enemy-side
categories do not classify neutral units as members of the opposing team.

Unit statistics read the received whole-point mana and damage fields without
narrowing them through fixed-point conversion. Floating-point regeneration,
armor, evasion and bounding radius retain Q16.16 precision. Integer range, speed,
attribute and facing reads return whole units; facing uses engine degrees rather
than protocol brads. Attack intervals are returned in seconds.
`GetAttackPoint` and `GetAttackSpeed` use INFERRED compatibility semantics,
pending live engine verification: the point is base seconds before attack-speed
scaling, and speed is a multiplier with 1.0 at 100 attack speed. The point comes
from the public core unit definition when available. For other units, the host
estimates the point from the received attack interval and raw attack speed.
Millisecond truncation in the wire interval limits that estimate's precision.
Owned scalar statistics remain available from the session's received body memory
while a dead hero's short-lived entity track is absent. They remain last-observed
values until a new body observation arrives; this does not refresh hidden data.

Modifier indices are zero-based positions in the received effect list. Names come
from the public effect catalogue. An absent named modifier returns index -1;
uncounted stacks return zero and a permanent duration returns -1. Condition reads
use received status flags or effect ids. In particular, `IsIllusion` tests only
the reported illusion effect; it does not identify an enemy real hero from
information withheld by the side's view.

Ability and item mana cost, remaining cooldown and current charges come from
the received ability book or inventory, including an owned dead hero's kit.
Cooldowns are seconds; `IsCooldownReady` tests the cooldown alone, independently of mana
or status effects. `GetCurrentCharges` reads the received count. Uncharged
abilities and items return zero. `GetChargeRestoreTimeRemaining` reads the
ability's next refill in seconds, or zero when no refill is observed.
These state reads reject forgotten ability and item handles. An active innate without a
received cooldown slot reports that the cooldown is unobserved; passive innates
and talents have no running cooldown.
Enemy ability and item cooldowns are private even while the carrier is visible.
Workshop queries answer `-1` for `GetCooldownTimeRemaining` and `false` for
`IsCooldownReady`. A visible enemy's `IsFullyCastable` reads the server's readiness
answer for that spell or item. Strict embeddings report that the cooldown is unobserved.
Own-side items and owned dead-hero kits retain their received cooldowns.

Estimated damage is an integer projection of observed attack stats and core spell
data over the requested duration. For allied casters, `available=true` uses the same
shared readiness and uncertainty fallback as `IsFullyCastable`, including known
disables and inventory copies, plus the remaining projected mana budget. An allied caster
that is stunned or feared has its cast abilities and items excluded, subject to an ability's
data-defined casting exception. Ordinary attacks and passive projections, including continuous
passive effects, do not require cast readiness. Enemy
availability is assumed, as specified by the API; withheld cooldown placeholders
are not used as evidence of readiness. Mitigation and spell piercing use core
rules, without positional assumptions. Magical estimates against Avatar use the
received resistance, which already includes its 60% bonus. Projected Debuff
Immunity on other bodies uses the same resistance even when the effect is hidden.
A tracked body without a usable observation yields zero damage.

Purchase results reserve gold, stock and placement for the team's current turn.
They use core recipe and stacking rules. A failed bot turn releases its own
reservations; subsequent snapshots replace projections with received facts. The
legacy `Action_PurchaseItem` and `Action_LevelAbility` names share the immediate
callbacks. Orders remain ordinary scheduler outbox entries.

`ActionImmediate_PurchaseItem(name)` and `Action_PurchaseItem(name)` return the value of one `PURCHASE_ITEM_*`
global and issue a buy order only on success:
`PURCHASE_ITEM_SUCCESS` (-1) when the purchase is reserved;
`PURCHASE_ITEM_INVALID_ITEM_NAME` (33) for a name that is not a registered item;
`PURCHASE_ITEM_DISALLOWED_ITEM` (78) for an item no shop sells, a part of a recipe no shop sells, or a receiver
without an inventory in the received view;
`PURCHASE_ITEM_OUT_OF_STOCK` (82) when the team's received stock of the item is 0, or the inventory, stash and
courier have no room for it;
`PURCHASE_ITEM_NOT_AT_SECRET_SHOP` (62) for an item only a secret shop sells while the buying unit is at none: a
hero's purchase counts the hero's own position and bag, a courier's the courier's, so a hero's buy with only the
courier at the shop answers 62 and sends no order (Dota 7.42a; the same item bought through the courier succeeds);
`PURCHASE_ITEM_INSUFFICIENT_GOLD` (63) when the cost (parts you lack, summed) is above the gold left after the
turn's earlier purchases; it is answered before 62, as Dota 7.42a does, so a short purse reads 63 away from the shop.
`PURCHASE_ITEM_NOT_AT_HOME_SHOP` (67) and `PURCHASE_ITEM_NOT_AT_SIDE_SHOP` (66) are defined but never returned:
ordinary items go to the stash, and the current maps have no side shop.

`GetBuybackCost()`, `GetBuybackCooldown()` and `HasBuyback()` read what the bot's own
side is told of a teammate hero's buyback, as Dota's getters do. The cost is
`200 + net worth / 13`. `GetBuybackCooldown()` is the game time (on `GameTime()`'s
clock) buyback is available from, not the seconds left: 0 before any buyback, a past
time once the cooldown is over. `HasBuyback()` is true at or after that time when
gold after this turn's purchases covers the cost. The query applies to living and dead heroes. For any unit that is no teammate hero
(another side's buyback is never received) the three answer -1, -1 and false; what
Dota returns besides its logged warning for the last two was not established.
`ActionImmediate_Buyback()` is for the active bot alone: it orders a buyback when the
hero lies dead and is not rising by a reincarnation, the cooldown is over and the gold
left covers the cost, once a turn, and otherwise does nothing, as the engine's buyback
checks silently.

Once attacks complete from `AttackLaunched` facts whose envelope tick is later
than the request, retained in the client's bounded entity memory rather than its
recent-event ring. The completion pass queues Stop before the next script hooks.
Only retained launch facts complete a request; projectile and impact observations
are not used to infer completion.

Tracked unit and ability tables are pinned only while their received identity remains
tracked (player identities and owned death kits remain stable). Historical tables
kept by Lua retain authenticated identity and fields, report null/none values while
forgotten, and are reused if that identity is observed again. Opaque witnesses in
protected metatables carry weak host-index entries charged to interpreter memory;
collection removes those entries and shrinks their capacity. Copying script fields
or borrowing a method cannot create an engine identity.

Explicit script attack-once requests have no native policy lease; only native last-hit requests expire after
the bounded, windup-aware lease. A rejected or lost native order can therefore
recover without requiring a launch event or a gap-free stream of snapshots.

## Compatibility and input behavior

Unless a family specifies a stricter type requirement, numeric arguments retain
Lua's C API `checknumber` coercion: numeric strings such
as `GetHeroLevel("0")`, `GetBarracks(2,"0")` and `Min("1",2)` are accepted. Finite,
integer and range checks still apply after conversion; NaN, infinities and
out-of-domain values raise the same errors as their numeric equivalents.

`SelectHero` and `GetSelectedHeroName` now use engine player ids 0..9 and reject
values outside that range. This replaces the older acceptance of arbitrary
integers and wire-seat interpretation. In particular, a Dire wire seat 1 can be
engine player 5; scripts must use the engine id. Configured seats and received
rosters with more than five players on either side are rejected explicitly rather
than dropping unmappable players from roster results.

Constant-work utility and position queries explicitly charge eight fuel units
for their host work. Families that already charge for reads or scans retain their
own cost models; registration adds no implicit surcharge. Allocations and
retained handles continue to pay their additional charges before work.

Ability classification reads validate the current authenticated handle first.
`IsTrained` reports whether its received level is positive; `IsTalent` identifies
an actual talent handle; `IsUltimate` uses the public core ability classification.
Items and talents are not ultimate abilities. These methods do not inspect
cooldown readiness, and forgotten ability/item handles raise an ordinary error.

`FindItemSlot` accepts an item internal-name string and returns the first matching
observed slot in the bag, backpack, stash, scroll slot or neutral slot (16),
or -1 when there is no observed match. It uses the same slot mapping as
`GetItemInSlot` and public core item keys, with case-sensitive matching. It reads
received storage, not pending purchase projections. Enemy stash is not searched,
and a hidden purchase does not update remembered inventory. Owned dead kits and
stash remain searchable; an expired foreign inventory raises an ordinary error.

The unit/location distance globals use planar engine world units, with squared
queries returning squared world units. They share the `GetLocation` observation
policy: own remembered body positions remain usable during respawn, while expired
foreign positions error. Vector inputs use the normal checked coordinate
conversion. Differences are widened before squaring and summing, so opposite
protocol-coordinate boundaries neither overflow nor saturate the distance.

`GetGlyphCooldown` returns seconds from the viewer's received `ready_after` field;
it never uses the retired zero-valued `ready_in` field or the other side's timer.
Missing cooldown knowledge raises an ordinary error. `ActionImmediate_Glyph`
requires the active bot's authenticated hero handle and emits an ordinary Glyph
request. Game-rule validation remains with the simulation; the getter does not
predict or reserve future activations.

`GetCurrentActiveAbility` returns the authenticated ability named by the received
cast or channel record; no active record returns nil. Public roster death returns
nil for any hero, even while its retained body still carries a pre-death cast.
A known foreign unit that is not currently observed returns nil; a remembered
cast is not evidence of current activity. This includes foreign heroes whose
public roster identity remains known after their body track expires. Unknown
unit identities still raise `unit is no longer known`. Own-unit observation
behavior is unchanged.
An item cast or channel returns the item in the received active slot.
A cast whose ability or item cannot be resolved raises `active ability is not observed` in a strict embedding; a
Workshop pack gets `nil`, as Dota does while the cast item has left its slot (a town portal channel). The signature follows
the [generated bot API](https://docs.moddota.com/lua_bots/)'s
`GetCurrentActiveAbility(): handle` declaration.

### Observed animation activity

`GetAnimActivity()` and `GetAnimCycle()` read the shared client activity model.
The former returns the registered `ACTIVITY_*` id, the latter a cycle in `[0,1)`.
An authenticated foreign unit outside current sight returns `-1` / `-1.0`, even
while its frozen last observation remains in memory. A forgotten non-roster unit
errors with `unit is no longer known`; forged handles are rejected.

The model observes movement, received action-phase counters, casts, channels,
forced movement and stun. Attack and cast phases use public catalogue
and received timing; loop durations come from trusted local model metadata
supplied before execution. Missing timing metadata returns -1 for the affected getter and preserves the
bot turn, rather than inventing a duration. Native loading reads that metadata only during
setup from the user's install; no model data is distributed with the binding.
The model is computed from the received observations and the local metadata loaded at setup (rare idle is chosen by
tick number, with no clock or random draw), not a claim of identical
reference-engine sequence selection. Whether two runs of a script agree is a separate matter: see "Determinism" in the README. In particular, rare-idle selection and
attack alternation follow the client model. Attack and cast phases read the
received body's target-independent phase kind and raw elapsed animation beats, including
a visible attacker winding up at a hidden target. No target identity or location
is recovered. The clock freezes when the body leaves sight. Idle bodies omit the record. The server copies existing action progress only:
it does not read target properties, item definitions, durations or deadlines.
Clients derive display time from the public timebase. This observation does not
change simulation timing or orders. Channels use local loop metadata; an unknown
loop duration returns -1 instead of predicting a target-dependent end. Recovery
has no current ability identity and never inherits an earlier spell.

Each query charges eight fuel units plus handle validation and two units per
received body and roster row searched, above `bare_native_call_fuel()`.
The binding alone maps semantic activities to engine constants: idle, rare idle,
run, attack, alternate attack, flail, disabled, six cast and six channel slots,
death and spawn. Death/spawn/teleport transitions require observed signals; no
private controller state is read. Casts and channels without an observed ability
slot use the model's generic first cast/channel activity; this does not create an
ability handle or assert a reference-engine sequence selection.

### Incoming tracking projectiles

`GetIncomingTrackingProjectiles()` returns a fresh array of currently received
homing missiles whose target is this visible unit. Rows contain `location`,
`caster`, `playerid`, `ability`, `is_attack` and `is_dodgeable`. An unseen foreign
receiver returns nil; an unknown non-roster receiver errors. Only current filtered
records participate. A concealed caster stays nil and has playerid -1; it is never
recovered from remembered launch events. Ability/item handles are supplied only
when their current authenticated owner and slot are observed.

Attack classification follows the projectile's received inflictor.
`is_dodgeable` reads the projectile's disjointability directly.

The query charges 16 host fuel plus two per body, roster row and projectile
searched; each result row adds 24 plus body/roster search work (two per row for an attack,
12 for an ability inflictor, 36 for an item inflictor). Tables,
vectors and authenticated handles pay their ordinary allocation charges. Empty
results still allocate and charge their result table.

Illusion attack progress is projected at its worn hero sheet's rate for both
wind-up and backswing; the real hero's current action is never copied. Cast
progress already uses the same unscaled timebase on both bodies. Turning has no
phase/progress field on this wire.


`CDOTA_Bot_Script` and `CDOTABaseAbility_BotScript` expose the shared unit and
ability/item method tables. Existing handles look up missing fields through those same tables:
patching a class method changes subsequent calls, while an instance field takes precedence.
Handles retain their
host-maintained identity checks; a class table or copied method is not a unit/ability identity.
Class access and script overrides spend normal interpreter table/instruction fuel; native calls
retain their existing explicit charges.


| Query | Observations and cost above the interpreter's native-call price |
|---|---|
| `GetShopLocation(team, shop)` | Public configured map geometry. `SHOP_HOME=0`, `SHOP_SIDE=1`, `SHOP_SECRET=2` (east/Dire secret shop), second side/secret ids 4/5 (`SHOP_SECRET2=5`, west/Radiant secret shop); absent shop returns `Vector(0,0,0)`. Secret ids select the two neutral shops, independently of team. Home selects the team's fountain. 8 fuel. |
| `DistanceFromSideShop()` | Current maps have no side shop: the installed integer-distance sentinel is -2147483648. A forgotten identity errors. Checked receiver plus 8 fuel. |
| `GetNumCouriers()` / `GetCourier(index)` / `GetCourierForPlayer(playerId)` | Own side only; `GetCourier` uses zero-based team roster indices `0..GetNumCouriers()-1`, including fallen bodies, returning nil for out-of-range indices (`>= 5`) on both teams. `GetCourierForPlayer` looks up a teammate's courier by engine player ID (`0..4` Radiant, `5..9` Dire). |
| `GetGameState()` | Init=0, selection=2, strategy=3, pregame=4, playing=5, completed=6, aborted=7. Uses received lifecycle facts and clock; the terminal snapshot may be processed once at the final tick. 8 fuel. |
| `IsItemPurchasedFromSideShop(name)` | The current installed item data has no active SideShop flags, so false, including unknown names. 8 plus checked-string work. |

Locations and the current roster use the configured map and the receiving side's observations.


`GetNearbyTrees(radius)` returns a one-based Lua array of opaque tree ids from the client's
known forest, within the integer radius, capped at 1600 as the other nearby queries are (Dota 7.42a answers the same trees for every
radius from 1599 up). Static ids are match-tree indices; observed
planted positions receive stable ids after that prefix. An id retires when its tree disappears from the received forest.
Ids never reveal whether a tree outside sight has secretly been cut or planted. A foreign receiver
outside the current view returns nil; a forgotten owned receiver errors unless its body position
is retained.
Host ids translate the configured match's forest; they are not native entity indexes.
Fuel: checked receiver, 8 plus received bodies scanned, each static tree and its binary-search
work in remembered felled indices, each planted tree scanned, each retained identity examined,
and each result, plus interpreter table/write charges. The scan and retained storage are bounded.


`ActionImmediate_Chat(text, allChat)` sends ordinary checked chat. `Action_Chat` is a host alias. `allChat=true` selects all players, false the team. The transport's UTF-8, control/bidi,
byte and grapheme limits apply before enqueueing, so no malformed text reaches any receiver. A Workshop pack is never
told the text was refused (Dota says whatever it is given and the call has no failure): the text ends at its first NUL
byte, bytes that are not UTF-8 become U+FFFD, characters the policy forbids are dropped, a text past the byte or
grapheme limit, or with a stack of combining marks, is cut where it passes them, padding is trimmed, and nothing is
said when nothing is left. The legacy embedding keeps the error. The host permits one line per bot every 30 simulation ticks and at most one per turn.
Chat issued before a callback error remains committed and consumes its allowance.
Only a discarded native reply restores the allowance without publishing it. Chat does not
replace or interrupt the bot's body order. Cost: receiver, 8, checked string, and 2 per input byte
for bounded UTF-8/text-policy work. No raw text is inserted into protocol diagnostics.


`GetLaneFrontAmount(team, lane, ignoreTowers)` returns progress in the viewer's
orientation. Allied fronts advance from 0 and enemy fronts from 1. On the
full map each observed living creep can advance only its closest wave lane
within 1000 units. Equal distances resolve in core lane order.
`GetLaneFrontLocation(team, lane, delta)` includes the observed living
lane towers and offsets the front in the viewing side's lane orientation
(positive toward the enemy base, negative toward the viewer's base, even when
querying the opposing team). Both queries prepay the observed-unit and segment
work.

`GetAbilityInSlot(index)` returns an authenticated handle for a received
zero-based ability slot. Missing and negative slots return nil. Native Workshop
packs also use the layout described under Workshop modules and draft state.
`GetItemComponents(name)` returns arrays of component names for recipes in the
match catalogue, or an empty table for a whole item or unknown key.
`IsFacingLocation` reads the position and facing of a currently observed
living body; the place may be anywhere, however far off the map (false for an infinite or NaN one), and
`GetUnitToLocationDistance*` is the plain float distance to it. An authenticated handle to a body no longer in sight or dead
returns false.
`WasRecentlyDamagedByAnyHero` and `WasRecentlyDamagedByTower` use the same allied
bot eligibility and received timestamps as the existing damage-history queries.

`bot:ActionImmediate_Courier(courier, action)` accepts the active bot's
visible, living courier. Return moves it toward the fountain, except that a
courier bound for or standing at a secret shop refuses it (`false`) and stays,
as in Dota 7.42a. The host also
maps return-stash, transfer, burst and take-and-transfer to ordinary orders.
Trailing nil arguments are accepted. Burst requires a learned ability with
zero remaining cooldown. It returns false for foreign couriers and unsupported
actions. Acceptance means the host issued the order. The server checks cast legality.
`NumQueuedActions()` counts the active bot's waiting queue, excluding its running action;
foreign/non-active receivers return -1. A publicly dead owned hero has no queued actions.
Cost: checked receiver plus 8 and the bounded actor lookup; no scan over the returned queue length.



Class scope is VM-wide, not script-wide: class globals are shared while the active bot context changes. All bots and scripts of one
team/pack therefore see its class overrides. Another team or pack uses an independent `LuaTeam`
and VM, so no override crosses that boundary. Host fallback dispatch captures and pins original
bindings at installation; it never resolves host calls through a script-writable class table.
A script override changes script lookups only. Fixed host dispatch retains its existing fuel price.


`GetGameState` reports init0, active selection2, completed-selection/strategy3, pregame4,
playing5, post-game6; an explicitly aborted session reports disconnect7. End state comes from the client's received
MatchOver/MatchAborted fact, not a server-side counter. An embedding may query one terminal
transition at the last snapshot's tick; ordinary duplicate thinks still error. The live driver
finishes on its end message and does not submit actions after the match.

Numeric bot API constants include action desires,
mode ids, ability behavior/target flags, courier states, activities, selection states and unit-list
categories. The reference table test checks all 357 numeric constants, `BOT_MODE_NONE`=0 among them.
Mode ids are translated at the scheduler boundary; private scheduling indices are not public ids.
Unit lists include the allied/enemy other and thinker categories (the simulator has no thinker units).
Pack-local constants, misspellings and names absent from that API are not aliases.

Constants are ordinary writable Lua globals.
Overwriting them changes script-visible values, not the host's independently bound facts.
The unit-list corrections replace former host ids: ENEMIES 6→7, enemy subcategories 7..10→8..11,
and NEUTRAL_CREEPS 11→13. ALLIED_OTHER=6, ENEMY_OTHER=12 and THINKERS=14 are now defined;
the previous numbers are not aliases.

Fuel and the catalogue. Installing the API leaves about 16.5 MB live in the interpreter, and the host's install runs no
instruction, so the collector's first threshold (one megabyte) would still be pending when the first `Think` starts
and that `Think` would start a whole collection and pay for tracing the catalogue. `LuaTeam::new` therefore ends its
setup with one collection run by the host, outside any script's fuel (`Lua::collect`), and no script is billed for
the host's setup. Minimum fuel per tick is identical with measurement enabled or disabled:

| Fixed script | First `Think` | Ticks 2–6 |
| --- | ---: | ---: |
| Empty `Think` | 14 | 11 |
| 100 additions | 219 | 207 |
| 100 undefined global reads, then a controller move request | 716 | 668 |
| 100 defined global reads, then a controller move request | 716 | 668 |

The move requests include the bounded controller price. `tests/fixed_script_fuel.rs` pins each minimum and its
one-less failure, with measurement enabled and disabled. A collector schedule or price change requires updating
these pins and this table together. The later column is the minimum fixed per-tick limit that completes every
tick in the 2–6 window of this repeated-script fixture; the first tick may exhaust at that limit. The default budget
is 2,000,000 per tick.

Only when summary measurement is requested, `undefined_api_reads` retains up to 128 distinct
API-looking names (64 ASCII identifier bytes each), sorted by name, with saturating counts and one overflow counter.
The interpreter observes nil results in the selected global/unit/ability namespaces, including
standard `rawget`, initializations and caught or uncaught missing-call errors. It neither installs
metatables nor replaces any script-visible function. A script's own global metatable, its index
and assignment handlers, `getmetatable`, `setmetatable`, `rawget` and `pairs` keep their usual behavior.
Values synthesized by an index handler are not missing; an index-handler error is observed.
There is no additional instruction or fuel charge, even at exhaustion boundaries, and no observer
is installed when measurement is off. Callback work is bounded by 128 retained names and 64-byte
identifier checks; telemetry pays CPU overhead outside the script's fuel. Cumulative snapshots
preserve initialization counts and run aggregation does not double count them.

## Shared observation and movement queries

Their substance is shared with other clients; Lua performs identity checks, argument conversion and fuel accounting.
*Reference* describes API behavior; *seat* describes a fact the receiving seat is told over the wire. Where the reference rejects a call (it logs
an error and answers a sentinel), the host answers the same sentinel and counts the call in `declined_api_calls`
(statistics; keyed `<API>_<reason>`) so that a script's misuse stays visible. A fact the seat was never told is `nil`
or a counted gap, never an invented value.

Receiver rules of the reference: a unit method needs the receiver to be a teammate or a unit the bot's team can see
(this host: a body or player of the seat's own team, or any body in view); the methods marked *bot* additionally need the
receiver to be a bot-controlled hero (a declared bot, the host's own seats included). A receiver that fails a gate gets the
documented answer and a counted decline.

| API | Answer | Basis |
|---|---|---|
| `GetAbilityPoints` | Unspent ordinary points (shared rank groups count once; talents use separate points). Foreign bodies `-1`. A hero out of view is read from its player record, not from its retained last body. | Seat; the simulation's learn groups. |
| `GetAttackProjectileSpeed`, `GetBaseDamageVariance` | Core body definition; variance is **half** the base max-minus-min interval and may be fractional (`0.5` multiplier). `-1` for a body that is neither the seat's own team's nor in view (not counted); a handle that is no longer known raises "unit is no longer known". | Reference (multiplier), seat. |
| `GetActualIncomingDamage` | Damage after the receiver's armor or magic resistance, for physical (1), magical (2), pure (4), none (0 → `0`), all (7 → unmitigated), or hp-removal (8 → unmitigated); any other type raises. A receiver that is neither the seat's team's nor in view answers `-1` and is counted (`GetActualIncomingDamage_target_not_seen`). | Reference (teammate-or-seen gate, `-1`), seat. |
| `GetStashValue` | Sum of catalogue costs of the stash (charges ignored) of a teammate bot. Anyone else answers `-1` and is counted (`GetStashValue_not_a_bot_teammate`). A stash the seat was never told is `nil` (`GetStashValue_stash_not_received`). | Reference (*bot* gate, `-1`), seat. |
| `GetItemStockCount` | Remaining public stock for the receiving team; an item the shops keep no stock of is unlimited: `-1` in a strict embedding, `0` for a Workshop pack (Dota 7.42a answers `0` for those, and `0` is also what an unpriced or unavailable entry reads as). | Seat; Dota 7.42a. |
| `GetLastHits`, `GetDenies` | The last hits and denies on the scoreboard of the teammate hero asked; `0` for a tower, creep or courier of the seat's team (Dota 7.42a); `-1` for an enemy hero, whose creep score the seat is not told (counted: `GetLastHits_not_told`, `GetDenies_not_told`), and for any unit of the other team that is no hero (unobserved in Dota). | Seat (the player records); Dota 7.42a. |
| `GetXPNeededToLevel` | Experience the hero still needs for its next level (250 at the first level, `0` at the last); `-1` for a unit that is no hero, and for an enemy hero, whose experience the seat is not told (counted: `GetXPNeededToLevel_not_told`). | Seat; the rules' experience table. |
| `GetChannelTime` | Catalogue channel time; imported milliseconds keep sub-tick precision. This replaces the buff-duration read behind the existing `AbilityChannelTime` key. | Catalogue. |
| `IsInAbilityPhase` | The identified spell is in its cast point; an item cast cannot identify its item, so `nil`; a body out of view `nil`. | Seat. |
| `GetPowerTreadsStat` | Selected attribute in Dota 2's toggle-cycle order `0/1/2` (Strength/Intelligence/Agility); other items `-1`. An enemy's mode is shown while the carrier is in view; a carrier that is neither the seat's team's nor in view answers `-1`, counted (`GetPowerTreadsStat_item_not_seen`). A mode the seat was not told is `nil`, counted (`GetPowerTreadsStat_mode_not_received`). | Reference (cycle index and seen gate, `-1`); the server sends the bag of every body in view. |
| `GetAttackTarget` | The unit a body in view has begun to swing at, from the aggro the seat is told: `nil` while it only walks up to its target, from its first swing on the target, kept between swings (Dota 7.42a), `nil` once the target is gone; `nil` for a body out of view (it has no current aggro here). An enemy hero in view names the unit it swings at too, the bot included, from its first swing (its windup stays its own side's). A receiver that is neither the seat's team's nor in view is also counted (`GetAttackTarget_target_not_seen`). The host adds no check on the target: a target the seat is not told about is simply not in the aggro it receives (the server tells a seat only a target its view carries), as the reference makes no check on the target either. | Reference (teammate-or-seen gate on the receiver), seat. |
| `GetExtrapolatedLocation` | `location + velocity * delay` from the observed displacement, as Dota 7.42a computes it: a delay of a million seconds is a place 2e8 units away and an infinite one has infinite coordinates (the height stays `0`); `nil` out of view. | Seat; Dota 7.42a. |
| `WasRecentlyDamagedByCreep`, `WasRecentlyDamagedByHero` | See below. | Reference. |
| `GetNearbyLaneCreeps`, `GetNearbyNeutralCreeps` (*bot*) | Visible living units, sorted by distance then identity; radius capped at 1600 (inclusive). A receiver the seat may not ask about answers the reference's empty table, counted `..._not_seen`; a receiver that is not a declared bot hero (an ally's creep, an enemy, a neutral) answers the empty table too, counted `..._not_a_bot`. Both gates and the empty table are as in the reference, established for the lane and for the neutral variant separately. | Reference (both variants), seat. |
| `GetHeightLevel`, `GetTimeOfDay`, `GetItemSlotType`, `DistanceFromSecretShop` | Published terrain tier (one tier, `0`, for every place off the map; Dota's own height field out there is not reproduced); day fraction of the shared clock; storage class (dedicated slot 15 is `-1`); shop geometry (`nil` out of view). | Published map and rules. |
| `IsLocationVisible` | The seat's own vision (bodies in view, grants, base vision) over its received forest; remembered bodies out of view see nothing; a place off the map, however far, is seen by no one. | Seat; the server's sight rule. |
| `GetTreeLocation` | Public static tree or received planted-tree position. An id that names no tree answers the zero vector, as the reference does. | Reference. |
| `IsBot` | The explicit declarations behind `IsPlayerBot`. | Host declarations. |
| `IsMinion` | A unit in view a seat owns other than a hero: a summon, a dominated creep or an illusion. Couriers, wards and structures are not. | Inferred compatibility contract. |
| `HasInvisibility` | A learned invisibility ability (a fixed list: Shadow Walk, Skeleton Walk, Shukuchi, Vendetta, Moonlight Shadow, Meld, Sand Storm, Cloak and Dagger, Nature's Guise, the wolves' invisibility) or an inventory item whose active is an invisibility, of a unit in view. The argument is accepted and does not change the answer. | Inferred compatibility contract; items from the catalogue. |
| `IsRadiusVisible` | `IsLocationVisible` of the centre and eight evenly spaced rim points: a sampling of the circle. | Seat. |
| `Vector` | Components left out or `nil` are zero, as in the reference; given ones must be numbers, NaN and infinity included (`Vector(1, 0, 0) / 0` is `(inf, nan, nan)`, as in Dota). | Reference. |
| `GetMaxHealth` | A dead own hero answers the pool its seat last knew, so health over max health is zero, not `0/0`. | Reference. |
| `ActionImmediate_SwapItems`, `Action_UseAbilityOnTree` | Ordinary inventory and ability orders; tree ids resolve to received map coordinates. | Orders. |
| `ActionQueue_MoveToLocation`, `Action_MovePath` | Ordered movement: a path's first waypoint interrupts and its tail queues. A path takes the vectors at keys `1..n` (at most `MAX_QUEUED_ORDERS`); a hole in the first `MAX_QUEUED_ORDERS + 1` keys is an error and publishes nothing. The reference reads every vector in the table in iteration order and skips the rest; this host reads the sequence only. | Reference (stricter here: no table iteration in the interpreter). |

Integer arguments (damage type, slot, tree id) must be whole numbers; a fraction raises the argument error `integer expected`
(the reference truncates, as the other id arguments of this host used to).

### Declined calls

`declined_api_calls` counts, per key, calls the reference rejects with a logged error (the host answers the same
sentinel) or that the seat could not answer from what it was told. The keys the host can count are exactly these:

| Key | Answer |
|---|---|
| `ActionImmediate_Courier_action_unavailable` | `false` |
| `GetActualIncomingDamage_target_not_seen` | `-1` |
| `GetAttackTarget_target_not_seen` | `nil` |
| `GetDenies_not_told`, `GetLastHits_not_told`, `GetXPNeededToLevel_not_told` | `-1` |
| `GetEstimatedDamageToTarget_unit_not_seen` | `0` |
| `GetNearbyLaneCreeps_not_seen`, `GetNearbyNeutralCreeps_not_seen` | empty table |
| `GetNearbyLaneCreeps_not_a_bot`, `GetNearbyNeutralCreeps_not_a_bot` | empty table |
| `GetPowerTreadsStat_item_not_seen` | `-1` |
| `GetPowerTreadsStat_mode_not_received` | `nil` |
| `GetStashValue_not_a_bot_teammate` | `-1` |
| `GetStashValue_stash_not_received` | `nil` |
| `WasRecentlyDamagedByCreep_not_a_bot_teammate`, `WasRecentlyDamagedByHero_not_a_bot_teammate` | `false` |
| `WasRecentlyDamagedByAnyHero_not_a_bot_teammate`, `WasRecentlyDamagedByTower_not_a_bot_teammate` | `false` |

Each declined branch pays the same up-front charge as the answering branch of its call (the answering branch may pay more afterwards, for example to build result handles).

### Damage history

The reference answers `WasRecentlyDamagedByCreep` and `WasRecentlyDamagedByHero` only for a receiver that is a teammate
**and** a bot-controlled hero. For any other receiver (an enemy, an ally that is not a declared bot, a creep) it logs an
error and answers `false`. The host answers the same `false` and counts it (`..._not_a_bot_teammate`); declared allied
bots are answered from the journal, the host's own seats included. The journal is the seat's: the last positive damage tick
per source class and per attacking player, fed only by damage events the seat is told (damage from an unseen source is not
recorded). The hero history is kept by player, as in the reference: every body of the attacking player (illusions
included) counts, and the player's scoreboard record answers even after the attacker's body was forgotten. The window is
strict as in the reference's comparison `interval > age`: damage exactly `interval` seconds old is outside, and an interval
of zero never matches. For the creep variant the gate is established; its window is assumed to be the same strict one.
Per-player keys are wire seats, a client identity.

No alias is provided for the non-API global `Glyph`; the supported action is `ActionImmediate_Glyph`.
The host does not substitute animation ids for bot-controller action types, approximate movement-direction
stability with a constant, or infer courier controller state absent from the received facts. Control queries read the received rule-predicate bits.

Fuel: every call prices its whole work before it runs, on every branch (including rejected ones): scalar queries charge
the view and roster lookups, nearby queries their scan and sort (handles are charged where they are made), and visibility
reads the tick-precomputed 288x288 team sight bitgrid in O(1). The bounded forest cache rebuild and sight bitgrid pass run
once during received-view preparation outside script execution. Multi-seat teams reserve a fair per-seat fuel share so one
expensive seat cannot starve later seats in the same tick. These prices are independent of summary collection and are pinned
by exact-minimum tests.

The arena and native Workshop hosts default to 100 million fuel per callback and 600 million per team tick. These
counted budgets admit the 30-million-iteration `Think` observed in Dota 7.42a. Exhaustion ends the callback, records its
budget class in the turn diagnostics, and lets the host continue with the remaining fuel.

The local arena loads model timing from the Dota install selected by `DOTAOSS_DOTA_PATH`, or from the local Steam install
when that variable is unset. `GetAnimActivity` reads the observed body activity, such as 1500 for idle and 1502 for run.
`GetAnimCycle` uses the model's corresponding period. An unavailable activity or cycle is reported as -1.


Control queries `IsSilenced`, `IsRooted`, and `IsDisarmed` read their projected status bits
through shared client queries, including disarm caused by ethereal state. A foreign body
outside sight answers false and records a declined call, without fresh hidden facts.
`GetModifierStackCount` returns -1 for an absent integer index, including the -1 result
of `GetModifierByName`, and for a foreign body outside sight. Malformed or non-integer arguments remain errors.
`Action_MoveDirectly` issues ordinary `Move{Pos}` with unit pathfinding;
the controller action type is deferred to the client action-stack unit.
Nearby-tree queries use a shared immutable x index and the seat's observed cuts; they
retain original tree ids and ordering. Fuel covers two index searches, a fixed id bitset,
candidate distance/cut tests, observed planted trees, and output construction.


### Client bot controller

`GetCurrentActionType` reads this host's controller, independently of animation. A fresh
controlled body is IDLE; a body with no controller in this host returns NONE. Waiting
work is FIFO: `NumQueuedActions` excludes the current action, and `GetQueuedActionType`
uses zero-based waiting indices (-1 for absent or foreign entries). Controller state is
private to the running seat and its courier, never another seat's intentions.

A new request is visible to getters immediately and starts after its callback, including
one that errors. `Action_` replaces the controller work, `ActionQueue_` appends;
same-target `Action_AttackUnit` is a complete no-op even when its `once` argument changes.
`Action_ClearActions(false)` clears intentions without sending Stop; true also sends Stop.
The shared client FIFO has a safety bound of 32 waiting entries. Over-capacity requests
and paths fail before partial mutation. Only the active head emits an ordinary server
order; client tails are not Shift orders.

Attack-once ends on **observed damage dealt** by the controlled unit while that action is
current (any victim, including a previously launched projectile or spell/modifier damage).
Queued movement follows the impact. A continuous attack stays current through windup
and backswing. Visible dead/missing targets and dead/replaced controlled bodies release
their controller work. Direct moves finish within 10 units. Attack-move and `Action_MovePath` waypoints finish within
25 units of their destinations.
A move, attack-move, direct move or path step that starts while the hero reads an item channel (a Town Portal
Scroll) does not break the read, as in Dota 7.42a: the order is sent once the read ends, the last one given
meanwhile standing, and `Action_ClearActions` drops it (true also sends Stop, which breaks the read as in Dota).
The action itself reads and finishes as any other. A spell's channel is still broken by such an order, and a
queued move is handed over queued behind the read.
`Action_MoveToLocation` remains current through its issue frame. On the next frame a single move reads IDLE with zero
queued even while the hero walks. Consecutive queued moves hand off one per frame. With two queued moves, callbacks
see MOVE_TO with two and then one queued action before seeing IDLE with zero. Spell actions use observed cast/channel identity
and matching damage-impact events. An item entry succeeds only on its controlled body's
matching observed application, including uses that deal no damage. The shared client retains
the latest received item application separately for the hero and courier; unrelated events
cannot evict it, and observation-only replay embeddings need not number outgoing requests.
Refusals are retained separately and matched to the issued request's sequence before the
controller reads them. A fact older than the current entry cannot finish it.

An item entry fails on its observed refusal, a missing or changed slot, backpack mute,
stun, or a dead/missing target. An unrelated cast ending is not an item outcome. Every item entry
also has a five-second simulation-tick bound from when it starts, covering missing replies
and replaced local request records. Failure advances to the next queued entry; with no tail
it issues Stop to cancel pending body work. Damage from an item does not prove a new use.
An unidentified spell effect has the same five-second safety bound. Bounds are failures,
never invented application facts.
Controller request fuel pays for one roster scan, two bounded queue copies and the number
of submitted entries: `16 + units + 2*32 + entries`, in addition to binding/argument costs.
The shared controller operations prepay their roster lookup before checking control,
including a declined receiver. Binding errors that need no controller lookup do not
incur that controller work.

Some action endings remain unsupported. Full bot waypoint planning, nightmare state,
zero-damage/missed attack notifications, and completion of identified spell casts that
never start or end instantly without a damage impact are deferred. Item identity during
a cast is not exposed separately; terminal item facts and the stated failure bound apply.
A body walking into cast range is not declared inactive because no cast phase is visible.
Controller substance lives in `dotaoss_bot_sdk::bot_actions`; bindings map names, validate
handles/arguments and charge bounded work.

### Movement direction stability

`GetMovementDirectionStability()` reads only this seat's consecutive observed horizontal
positions. At 30 Hz it needs 31 positions (29 adjacent direction pairs): the pair count is
`trunc(1.0f / (1.0f / tick_rate))`, capped at 118. Fixed storage retains at most
`TICKS_PER_SECOND+2` positions; a cadence requiring a larger window is unavailable.
A missing sample, fog interval or incomplete window yields `0` and increments
`GetMovementDirectionStability_unobserved_window`. No missing samples are interpolated
or padded, and the API does not substitute 1. The first observation after return to sight
starts a fresh window. Teleports receive no special reset beyond actual missing observations.

Each segment is normalized in single precision; an exact zero segment stays zero. Two
zero segments cost 0, a zero/nonzero transition costs 1, and other pairs cost `1-dot`.
The result is `1-clamp(10*sum/pairs,0,1)`: straight movement and standing still score 1;
reversals and frequent corners lower the score. Inputs are received fixed-point positions
converted to centered single-precision coordinates, so sub-quantum jitter is not recovered.

History and the query live in `dotaoss_bot_sdk::DirectionHistory`, fed by the shared
entity tracker. Storage is fixed, updates O(1), query O(window). Lua charges the receiver,
8 plus the observation lookup and 32 per window position before either answering or
reporting unavailable. No server state, view field, model input or wire id is added.

## Workshop modules and draft state

Native pack loading compiles each admitted source once during setup, within the
module, aggregate source, syntax and VM memory limits. Regular auxiliary files
with a trailing space or dot in their stem or with a reserved device name are
skipped with a relative diagnostic. Other unsafe paths, links and special files
are rejected. A syntax error in an admitted auxiliary chunk is reported when
the chunk is loaded. Executing any module still uses the active callback and
team tick budgets. `dofile` executes a fresh chunk on each call.

Workshop `require` shares one `package.loaded` table per team, including modules
that call `GetBot()` when they initialize. Those modules see the active bot of the
first caller at initialization. `require("team/name")` also addresses `bots/name`.
`game/` addresses runtime modules.
The built-in `game/botsinit` provides `CreateGeneric`, `CreateGenericMode`,
`InitGenericMode`, and `InitGenericAbilityItemUsage`. The creation functions
install a new caller environment inheriting the caller's old environment.
The initialization functions set one table's lookup fallback to another.

Native Workshop drafts carry their initialized team state into gameplay. A live
recording prefixes its filtered gameplay views with the public lobby input for
each executed draft frame. Refeed uses the same keys and frame order and adopts
the confirmed picks from the match start. Programmatic team refeed also accepts
the original offline selection settings.

Prepared Workshop packs (`ModuleBank::prepare_workshop` / `native::load_modules`)
clamp finite mode desires to `[0, 1]`. Booleans and non-finite numbers contribute
zero desire. Strict embeddings validate numeric desires within `[0, 1]`.

A prepared Workshop pack's Lua library is Dota 7.42a's: the globals `debug` and `utf8` do not exist (a pack that
guards its error handler with `debug.traceback` raises there too), and `string.gfind` and `math.mod` do, as the
Lua 5.0 names of `string.gmatch` and `math.fmod`. Other embeddings keep the interpreter's standard library.

Native Workshop packs read Dota 7.42a's slot layout: `GetAbilityInSlot` follows the hero's own script
(`Ability1` onward). Each key the script lists takes the next slot in order. An empty `generic_hidden` slot
keeps its place and answers nil, the innate sits where the script lists it (3 or 4 for most heroes) and the
eight talents stand where the script lists them, each tier's two in the order of the script (the reverse of the
host's tree order). A talent answers `GetMaxLevel() == 4`; any other ability answers the `MaxLevel` its script
gives it (4 where it gives none). The script's placeholder keys (`rubick_empty1`, `rubick_hidden1` to `5`,
`doom_bringer_empty1`, `invoker_empty1`) are abilities of maximum level 0: found by slot and by name, visible
except the `rubick_hidden` ones, and no order takes them. The Attribute Bonus, `special_bonus_attributes`, takes
the slot after the last one the script lists unless the script lists all 24 (Invoker has none), and the
abilities the host's book holds beyond the script's follow it. For any ability carried on the wire,
`IsHidden()` reads `!AbilityView.visible` directly (so Shard/Scepter grants, stances, and active stop/cancel swaps
stay single-sourced from the server's bar visibility, including `chaos_knight_armageddons_flank_end` and
`crystal_maiden_freezing_field_stop`). An ability kept off the wire answers from the same script and grant rules
(Troll Warlord's melee Whirling Axes and Morphling's Attribute Shift Strength stay visible), except that an
unlearnable companion (Visage's stone form, Kez's parry cancel) and an ability swapped out by an active companion
(Icarus Dive while its stop is visible) are hidden. Innates, Invoker's invoked spells, and abilities granted from
level 1 start at `GetLevel() == 1`; `CanAbilityBeUpgraded()` answers a Lua boolean (`true` only while the bot holds
an unspent skill point for a learnable, non-granted, non-talent ability below its max level and level floor).
`GetAbilityByName('special_bonus_attributes')` and
`ActionImmediate_LevelAbility` of it learn the Attribute Bonus.
Orders still use the ability's actual received slot. `GetAbilityByName` also
resolves a hero's catalogue-linked sub-abilities (such as stop/launch/cancel
companions): inactive sub-abilities report `IsHidden() == true`,
`IsActivated() == false` and `IsFullyCastable() == false`, and activate
automatically when swapped into the received ability book while keeping the
swapped-out primary handle valid.
An unpriced or unavailable stock entry reads as zero in native packs.
An ability class extension on `CDOTABaseAbility_BotScript` receives the
instance when its `__index` function handles an unknown ability field.
Prepared Workshop packs also apply Dota 2 compatibility rules without relaxing
sandbox or cross-seat security checks:
- `GetCourier(index)` preserves stable zero-based team indices `0..4` across
  courier deaths (returning `nil` for `5..9` on both teams); `GetCourierForPlayer(pid)`
  looks up a teammate's courier by engine player ID (`0..4` Radiant, `5..9` Dire);
  legacy `ActionImmediate_Courier(GetCourier(0), action)` routes strictly to the
  active bot's own living courier (teammate non-zero and enemy couriers are still
  refused). A purchase through another teammate's courier returns `68` and issues no order.
- `MinionThink(hMinionUnit)` receives only non-courier controllable minions
  (summons, illusions, dominated creeps, wards, up to 32 active minion controllers
  per seat) and never receives the seat's courier; defining `MinionThink` leaves
  native `CourierUsageThink` active unless overridden.
- A unit handle ends with the unit's place in the script's world, as in Dota 7.42a: an
  enemy that leaves sight, or a unit that is gone, leaves its handle invalid for good.
  `IsNull()` is `true`, `GetUnitToUnitDistance*` and `GetUnitToLocationDistance*` return
  `0`, and every other method raises `Invalid object passed to <Method>.`. The handle
  never comes back: when the unit is seen again `GetUnitList`, `GetNearby*` and the like
  hand out a new handle and the old one stays invalid. Ability handles of such a unit,
  forged non-handle arguments and cross-unit ownership errors are unchanged.
- Partial `team_desires.lua` overrides only the hooks it defines while keeping
  independent native baselines for omitted push/defend/farm hooks (`GetFarmLaneDesire`
  defaults to `0.25` post-horn); `UpdateRoamDesire` feeds `GetRoamDesire()` and
  `GetRoamTarget()`.
- A failing `bot_generic`/`bot_<hero>` initializer does not enable false full
  takeover, so delegated mode scripts continue executing.
- All Pick scripts can select heroes during the 75-second pick phase and the
  30-second late-pick phase, for a total of 105 seconds (3150 ticks).

## Additional Workshop queries and orders

| API | Result |
| --- | --- |
| `InstallChatCallback(f)` | Replaces the current seat's callback. The embedding can enable delivery before execution and enqueue up to eight received seat text lines per turn. Callbacks run in input order against the filtered roster, receive `{player_id, string, team_only}`, and spend the ordinary fuel budget. Disabled delivery validates the function and retains no closure. |
| `GetAmountAlongLane(lane, position)` | `{amount, distance}`, with normalized progress from the viewing side's end and perpendicular distance in world units. A place `100000` or more units from the lane, however far off the map (infinity and NaN included), finds no lane: `{amount = 0, distance = 100000}` for both sides, as Dota 7.42a answers. |
| `GetLaneFrontAmount`, `GetLaneFrontLocation` | Memoize paid observed front computations for the current snapshot, including separate entries for team, lane, and tower policy. |
| `PointToLineDistance(start, finish, point)` | `{within, distance, point}`. Uses the closest point on the finite horizontal segment. |
| `IsLocationPassable(position)`, `GetWorldBounds()` | Passability (never for a place off the map, however far) from static terrain, trees as observed by the team, active enemy base blockers, and the collision footprints of visible living structures that block walking. Map bounds are `{minX, minY, maxX, maxY}`. |
| `GetRoshanDesire()` | Most recent finite team `UpdateRoshanDesire`, clamped to 0–1. Defaults to zero. |
| `GetRuneSpawnLocation`, `GetRuneStatus`, `GetRuneType`, `GetRuneTimeSinceSeen` | Public spawn coordinates, current visible availability and type, and seconds since a rune was last observed on the spot. An unseen type is `RUNE_INVALID`. A never-observed age is −1. A known empty spot is missing and an existing spot outside sight is unknown. Uninstalled spawn IDs return a zero vector and missing status. |
| `Action_PickUpRune(index)` | Issues an ordinary take order for a currently observed rune. |
| `DotaTime()`, `GameTime()`, `RealTime()` | `DotaTime()` is the received match clock less the horn, in seconds. It is negative until the horn and advances with `-startgame`. `GameTime()` and `RealTime()` are the received ticks over 30, which measure buyback cooldowns and `GetLastAttackTime()`. During All Pick hero selection `DotaTime()` counts up to zero at the end of the 105-second pick limit. 8 fuel each. |
| `GetMostRecentPing()` | On a teammate's hero handle, the latest ping that player made among the last 32 team pings and calls this seat heard, as `{location, time, player_id, normal_ping}`: `time` is `GameTime()` of the tick the sender was watching when it spoke, `player_id` its engine player id, `normal_ping` true for a regular ping and false for every other kind, `location` the spot or, for a ping at a unit, where the seat's view last had that unit. Enemy pings are never heard, so no handle of the other side reads one. A player who made none, a unit that is no teammate's hero, and a ping at a unit no longer tracked read the empty ping (`time` and `player_id` -1, `normal_ping` false, `location` the origin). 16 fuel plus one per roster seat and kept ping. |
| `GetDifficulty()`, `GetLastAttackTime()` | Fixed Unfair scripting difficulty and the last observed attack launch in GameTime seconds (−1 when unavailable). |
| `GetNetWorth()`, `GetCourierValue()` | Exact received allied net worth, or `-1` for a visible enemy hero. Courier value totals currently observed cargo for the courier handle or the allied hero's courier. |
| `IsHexed()`, `IsMuted()`, `IsNightmared()`, `IsAncientCreep()` | Current observed effect or neutral kind checks. Mute recognizes exposed hex and Nullifier mute modifiers. |
| `GetCastPoint()`, `GetBehavior()`, `GetToggleState()`, `IsToggle()` | Catalogue cast point in seconds, Workshop behavior bitmask, current observed toggle bit, and toggle-behavior flag. |
| `ActionQueue_UseAbility*`, `ActionQueue_MoveToLocation` | Queue operations through the same checked controller as ordinary casts, item uses and moves, including entity, location and tree targeting. |
| `GetMaxLevel`, `GetSpecialValueFloat`, `IsPassive`, `IsHidden`, `GetAutoCastState`, `IsChanneling`, `GetDamageType` | Catalogue ability metadata and currently observed cast state. |
| `GetAOERadius`, `GetCooldown`, `GetDuration`, `GetHeroLevelRequiredToUpgrade`, `GetTargetTeam`, `GetTargetType`, `GetTargetFlags`, `IsActivated`, `IsItem`, `ToggleAutoCast` | Stage 3 Workshop ability/item catalogue queries (including talent/ultimate upgrade floors and AoE evaluation) and autocast toggling on the active bot. |
| `GetHeroKills`, `GetHeroAssists`, `GetNearbyBarracks`, `GetNearbyFillers`, `IsCourier`, `IsBuilding` | Public score and currently observed unit/structure queries. |
| `ActionImmediate_Courier`, `GetCourierState`, `IsCourierAvailable`, `IsFlyingCourier` | Courier errands `0..=7` (return, allied/enemy secret shop, return/take/transfer stash, speed burst; side-shop actions `8/9` decline with `false`), courier states `0..=7` (`IDLE`, `AT_BASE`, `MOVING`, `DELIVERING_ITEMS`, `RETURNING_TO_BASE`, `DEAD`, `GOING_TO_SECRET_SHOP`, `AT_SECRET_SHOP`; a state follows an errand from the frame after it is ordered, the whole trip to a secret shop reads `GOING_TO_SECRET_SHOP` and touching the shop reads `AT_SECRET_SHOP` until another errand, as in Dota 7.42a; `GetCourierState(nil)` is `-1`), and `IsFlyingCourier`. `IsCourierAvailable()` answers `false` on every frame, as Dota 7.42a does, and raises when given an argument. |
| `GetDroppedItemList`, `GetNeutralSpawners`, `GetRoshanKillTime`, `GetIncomingTeleports` | Observed ground loot `{item, location}`, public map camp spawners `{location, type, team}`, public lair fall timestamp (`-1000` when none), and FoW-filtered incoming teleports `{playerid, location, time_remaining}`. |
| `GetLinearProjectiles` | Observed projectiles that do not home on a unit `{location, velocity, radius, caster, playerid, ability}`; a missile that follows a unit is never listed, even when the view cannot name its unseen target. Visible casters populate `caster`, `playerid`, and `ability`; fogged casters leave `caster`/`ability` nil and `playerid` `-1`. |
| `IsAttackImmune`, `IsBlind`, `IsDominated`, `GetSpellAmp`, `GetOffensivePower`, `GetMagicResist`, `GetCurrentVisionRange`, `GetDayTimeVisionRange`, `GetNightTimeVisionRange`, `GetBaseMovementSpeed`, `WasRecentlyDamagedByPlayer` | Observed combat/stat reads, unit definition vision/speed, and teammate-bot player damage history. Own dead heroes answer spatial/modifier queries safely from remembered own-hero facts while unseen foreign units remain hidden. |
| `ActionImmediate_SellItem`, `ActionImmediate_DisassembleItem`, `ActionImmediate_Ping`, `Action_PickUpItem`, `ActionQueue_PickUpItem`, `Action_DropItem`, `Action_MoveToUnit`, `ActionQueue_AttackMove`, `ActionQueue_Delay`, `ActionPush_UseAbility*` | Checked item, loot, movement, queue and push-cast controller requests. |
| `IsItemPurchasedFromSecretShop`, `GetShrine`, `IsCMBannedHero`, `IsCMPickedHero`, `GetCMCaptain`, `SetCMCaptain`, `GetCMPhaseTimeRemaining`, `IsInCMBanPhase`, `IsInCMPickPhase`, `CMBanHero`, `CMPickHero`, `GetFarmLaneDesire`, `GetRoamDesire`, `GetRoamTarget`, `DebugDrawCircle`, `DebugDrawLine`, `DebugDrawText`, `RollPercentage` | Catalogue shop requirement, absent retired shrine, live Dota 7.42a Captains Mode draft queries & actions (`GAMEMODE_CM` / `HEROPICK_STATE_CM_*`), validated `UpdateFarmLaneDesires` / `UpdateRoamDesire` team desires (with independent native baselines), headless debug-draw no-ops, and a percentage roll on the seeded Lua random stream. |

When a file-backed full-map pack delegates mode or auxiliary hooks, the host
provides 5v5 native Workshop execution across `laning`, `retreat`, `attack`,
`push_tower_*`, and `defend_tower_*` (respecting `team_desires.lua` while
keeping retreat and Ancient defense prioritized, attacking enemy heroes, lane
creeps, towers, barracks, and Ancient), together with native 5v5 ability
level-ups, base-shop item purchases, and personal courier delivery. Any scripted
mode or auxiliary hook retains control.

## Dota 7.42a argument leniency

The round-3 audit ran the same Lua on Dota 7.42a's dedicated server and on this host. Where Dota accepts an argument
and this host refused it, a Workshop pack (`workshop_layout`) now gets Dota's answer. The legacy embedding keeps its
strict checks. Each row is a Dota observation, not a design choice.

| Call | Dota answer | Host answer |
| --- | --- | --- |
| `GetUnitToUnitDistance(nil, u)`, `GetUnitToUnitDistanceSqr`, `GetUnitToLocationDistance(nil, v)`, `GetUnitToUnitDistance(u, nil)` | `0` | `0`. A table, a Vector or a number where a unit belongs still raises, as in Dota (`Parameter type mismatch`). |
| `bot:GetEstimatedDamageToTarget(only, nil, seconds, types)` and the ability form `a:GetEstimatedDamageToTarget(nil, ...)` | a number (the ability form with a nil target crashes Dota's server) | a number, `0` for the null target. The ability form is new: it prices that one ability or item. |
| `ActionImmediate_LevelAbility(nil)`, `Action_AttackUnit(nil, once)`, `Action_UseAbilityOnEntity(a, nil)`, `Action_UseAbilityOnEntity(nil, u)` | ignored | ignored. A plain table where the target belongs is read as the null handle too (Dota does the same for these two calls only); a Vector, text or a number raises. |
| `ActionImmediate_LevelAbility('unknown_name')` | ignored | ignored |
| `Vector(...)`, `Clamp`, `RemapValClamped`, `Min`, `Max`, `RandomVector`, `RollPercentage` with NaN or infinity | the float result of the arithmetic | the same; the host's numbers are `f64`, Dota's `f32`, so a value past the `f32` range stays finite here |
| `Min(a, b)`, `Max(a, b)` | `a < b ? a : b`, `a > b ? a : b`; three arguments raise `Min called with 3 arguments - expected 2`; text raises | the same |
| `RandomInt(low, high)` | `low` when `high <= low`; floats truncate; NaN reads as the lowest `int`; a span of `2^31` or more answers `low` | the same; a bound past the `int` range saturates (unverified: Dota's answers for `2^32` and `2^40` disagree with each other) |
| `RandomFloat`, `RemapVal`, `GetModifierSourceAbility`, `GetAttackCombatProficiency`, `GetDefendCombatProficiency`, `IsAttributeBonus` | not defined in a bot script, though lists of the bot API name them | not defined |
| `GetLaneFrontLocation`, `GetLaneFrontAmount`, `GetLocationAlongLane`, `GetAmountAlongLane` with a lane that is not 1 to 3 | the lane number is truncated (`1.5` is lane 1); `(0, 0, 0)` and `0` for a number that is no lane; `GetAmountAlongLane` answers `{amount = 0, distance = 0}` for lane 0 and `{amount = NaN, distance = 100000}` for another | the same |
| `GetLocationAlongLane(lane, amount)` | an amount above `1` or NaN is the end of the lane, below `0` the start | the same |
| `GetLocationAlongLane`, `GetAmountAlongLane`, `GetLaneFrontAmount`, `GetLaneFrontLocation` with a lane of `2^31` or more in size | undefined in the engine's float-to-`int` cut | raises `lane within the engine's integer range expected`; NaN and infinity raise as before |
| `ActionImmediate_Chat(text, all)` | accepts any text; the call never fails | see the chat paragraph above: the text is cut down to what the transport carries |

Dota raises, and so does this host, for a handle used as a number or the other way round, for `nil` where a number or a
boolean belongs, for a dot-call of a method, and for `GetItemInSlot(nil)`.

Dota's own server stops (a segfault) for `nil` in `ActionImmediate_SetItemCombineLock(nil, ...)`, the ability
`GetEstimatedDamageToTarget(nil, ...)`, `ActionImmediate_Chat(nil, ...)` and `GetLinearProjectileByHandle(0)`. The host
never copies a crash: the first two do nothing and answer `0`, the chat call raises for a missing text.

## Dota 7.42a API surface

What a Workshop pack calls that the host did not define, with the answer Dota gave in the audit. "Host" says where the
host has no knowledge and answers as Dota does for a unit with nothing of the kind.

| Function | Answer |
| --- | --- |
| `GetBaseDamage`, `GetBaseHealthRegen`, `GetBaseManaRegen`, `GetHealthRegenPerStr` (`0.1`), `GetManaRegenPerInt` (`0.05`), `GetAcquisitionRange` | from the unit's definition, its level and, for a hero, its attributes. `GetBaseDamage` is the middle of the base interval. `GetBaseManaRegen` counts the fountain's share of maximum mana, as Dota does at the fountain. |
| `GetBountyGoldMin`, `GetBountyGoldMax`, `GetBountyXP` | a hero pays by its level (`110` gold and `100` experience at level 1: the host is not told a hero's experience); a creep pays its definition's range; a tower, the ancient and a barracks `0` (Dota's unit data holds no bounty for a structure; the barracks were not read). Creep upgrades over time are not modelled. |
| `GetGroundHeight` | `128` units per ground tier of the published map (the fountain `384`). |
| `GetVelocity` | the observed displacement of a visible unit per second; `(0, 0, 0)` for a unit standing still or without two observations. |
| `GetModifierList`, `GetModifierAuxiliaryUnits(n)` | the names of the unit's effects; `{}` for the auxiliary units (Dota: `{}` for every modifier the audit asked about, Fire Remnant's included). Effect names are the host's, not Dota's `modifier_*`. |
| `GetRemainingLifespan` | seconds left of the shortest effect that ends its wearer; `-1` when the unit lives on. |
| `IsFort`, `IsBlockDisabled`, `IsEvadeDisabled`, `IsUnableToMiss`, `IsSpeciallyDeniable`, `IsSpeciallyUndeniable`, `HasMinistunOnAttack`, `UsingItemBreaksInvisibility` | from statuses, items and learned abilities (`Broken` disables block and evasion; a bash item or a bash ability gives the ministun). The two "specially" flags are `false`. |
| `GetStunDuration(onlyCastable)`, `GetSlowDuration(onlyCastable)` | the sum of the `stun_duration` / `slow_duration` values of the learned abilities (ready ones only with `true`); `0` for a hero with none, `-1` for a unit that is not a hero (Dota). |
| `HasBlink(onlyCastable)`, `HasSilence(onlyCastable)` | by ability or item key. |
| `TimeSinceDamagedByAnyHero`, `...ByCreep`, `...ByTower`, `...ByHero(unit)`, `...ByPlayer(id)` | seconds since the last such damage, `GameTime()` when there never was one, `-1` for a unit that is not a hero, `0` for a missing hero or an unknown player; a `nil` player id raises. |
| `GetAbilityTarget` | the unit the receiver uses an ability or item on, from the order to the end of the cast, for the asking bot and its allies; `nil` for an enemy, for a cast at a point or at nothing, and during a channel, as in Dota. The views carry no cast target: for an ally this team's scripts do not play the host answers `nil`. |
| `GetNearbyShrines(radius, onlyHealing)`, `GetShrineCooldown`, `IsShrineHealing` | `{}`, `0`, `false`: matches the host plays have no shrine. |
| `GetTalent(tier, side)` | the talent of the tier (1 to 4) and side (0 or 1) of the hero's tree. Dota's second talent of each tier is the host's; its first talent of a tier is the previous tier's first one (`GetTalent(1, 0)` is `nil`, `(2, 0)` is tier 1's first), which the host does not copy. |
| Ability and item: `CanBeDisassembled`, `IsCombineLocked`, `GetInitialCharges`, `GetSecondaryCharges`, `IsOwnersManaEnough`, `IsStealable`, `ProcsMagicStick`, `GetChannelledManaCostPerSecond` (`0`), `IsStolen` (`false`), `GetCaster` | from the published item rows and the definitions; abilities hold `-1` charges. `IsStealable` is `true` for innates (Dota's answer; Spell Steal in the match does not take them), and `false` for the four abilities the audit saw Dota refuse; `ProcsMagicStick` is `false` for items and for the three abilities Dota refused. |
| `ActionPush_AttackMove`, `ActionPush_AttackUnit`, `ActionPush_MoveToLocation`, `ActionPush_MoveDirectly`, `ActionPush_MoveToUnit`, `ActionPush_MovePath`, `ActionQueue_MoveDirectly`, `ActionQueue_MoveToUnit`, `ActionQueue_MovePath` | the host's action queue, as `ActionPush_UseAbility` and `ActionQueue_MoveToLocation` already use it: a Push runs first and leaves the running action behind it, a Queue runs last. |
| `ActionPush_PickUpItem`, `ActionPush_PickUpRune`, `ActionQueue_PickUpRune`, `ActionPush_DropItem`, `ActionQueue_DropItem` | the same orders as `Action_*`, queued or not. A Push is issued as a replacing order, not in front of the queue. |
| `Action_Delay`, `ActionPush_Delay`, `Action_UseShrine`, `ActionPush_UseShrine`, `ActionQueue_UseShrine` | validated and without effect: the host has no delay order and no shrine. |
| `ActionImmediate_SetItemCombineLock(item, locked)` | locks or unlocks combining and stack merging on recipe parts and stackable items (including Tango, Enchanted Mango, and wards); a `nil` item does nothing (Dota crashes). |
| `GetAllTrees()` | the standing trees as Vectors, in the order of `GetTreeLocation(i)` (index `i + 1`). |
| `GetOutpost(i)` | the outpost unit `i` (`0` the southern); `nil` past the last; `nil` as the index raises. |
| `GetTowerAttackTarget(team, tower)` | the tower's visible attack target; `nil` when it has none. |
| `GetUnitPotentialValue(unit, location, radius)` | `0` (Dota said `0` everywhere in the audit, for heroes in sight and out of it). |
| `GetGameStateTimeRemaining()` | Seconds until the end of hero selection during the draft, then seconds until the horn, and `0` in play. |
| `AddAvoidanceZone(center, radius)`, `AddConditionalAvoidanceZone(center, test)` | the lowest number not in use, from `0`; at most 256 zones. `RemoveAvoidanceZone(n)` frees it; `GetAvoidanceZones()` is `{}`. A zone has no effect on bot movement. |
| `GeneratePath(from, to, zones, callback)` | The lowest available request number from `0`. The callback receives `(0, request_id, {})` on a later bot turn while Workshop navigation is unavailable. |
| `GetUnitList(UNIT_LIST_THINKERS)` | Read-only thinker handles for the allied base blocker bodies. |
| `InstallDamageCallback(player, f)`, `InstallCastCallback(player, f)`, `InstallCourierDeathCallback(f)`, `InstallRoshanDeathCallback(f)` | Register one callback per team and event key. Each receives a table derived from events disclosed to the team. Passing `nil` clears the registration. |
| `GetOffensivePower()`, `GetRawOffensivePower()` | Workshop attack damage over four seconds, smoothed three times per second. Both queries use the same estimate. |
| `DebugPause()` | Pauses the match after the issuing bot's turn. Returns no values. A player can resume with the match's ordinary pause controls. |
| `GetBotByHandle`, `GetBotAbilityByHandle`, `GetLinearProjectileByHandle` | `nil`: the numbers are the engine's own, told only in the world state it sends to programs outside the game. Dota answers `nil` for a number it did not give out. |
| `QAngle(pitch, yaw, roll)` | userdata with `x`, `y`, `z`; `tostring` as Dota's. |
| `Msg(text)`, `Warning(text)` | the text is checked and dropped. |
| `printstack(...)`, `DebuggerBreak()` | nothing happens and nothing is returned, whatever the arguments. Dota writes the call stack and the arguments to its console, and does nothing at a break without a debugger. |

### What is still different

- A hero's exact `GetBountyXP` needs the player's experience, which the state keeps now but the answer does not use yet.
  `GetLastHits`, `GetDenies` and `GetXPNeededToLevel` answer `-1` for an enemy hero, which the seat is not told of;
  Dota's answer for one is unobserved.
- Dota's `Action_Delay` and `Action_UseShrine` do work; the host answers with no order.
- `GeneratePath` completes with an unavailable route.
- `GetGameState` numbers its states differently from Dota (`8` in the audit's game before the horn).
- `IsStealable` and `ProcsMagicStick` answer from the host's definitions plus the exceptions the audit read from Dota's
  ten probed heroes (`dota_surface/ability_facts.rs`); the flags of other heroes are unread and belong in the
  definitions.
- A unit's `GetBaseDamage` is `0` for a body the definitions do not know (a tower off the map's tower positions) and
  for the courier, which the definitions give no attack (Dota: `1`); the courier's bounty is `35` here and `25` in Dota.
- Dota reuses the lowest free avoidance zone number and the host does too; path request numbers are not reused.
- Creeps' gold bounty uses the base range, not the upgraded one.
