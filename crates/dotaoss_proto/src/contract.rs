//! The protocol contract: what a client may rely on beyond the types.
//!
//! The types say what crosses the wire; this says what the server does with
//! it and what it never tells.
//!
//! # Hidden state
//!
//! A client is told nothing from which a future outcome can be derived: not
//! the match key or the positions of its random streams, not the hidden order
//! of a chance block (below), not which roster a camp fills with next. The
//! types of this crate cannot carry any of it, and a replay holds none of it
//! either: it is a recording, never simulated again. What a side does not see
//! it is not told, so a client draws its own fog from the terrain and its own
//! units; the server alone decides which units a view holds. Who sees what
//! is worked out once a tick, after its movement; units act on it within
//! the tick. A view shows the tick as it ended through those eyes: a unit
//! that moved after them (blinked, was carried, flew) or came into the world
//! after them (a missile let go) is shown when they reach where it now
//! stands, so a unit that leaves a side's sight on a tick is not shown where
//! it went, and what arrives in sight is. Whatever a side's view shows, an
//! order given on that view may name, and an event about a unit is told to
//! a side whose view would show the unit.
//!
//! Three further channels are closed by rule, since a bot that optimises a
//! score finds any leak a human would shrug off:
//!
//! - **An [`EntityId`](crate::EntityId) a side is told is that side's own
//!   name.** The simulation's handles come from one allocator for the whole
//!   world, so their slots and generations would count what the other side
//!   spawns in the fog. A view through a side's eyes, the events and the
//!   orders it is told name each entity by a handle given the first time the
//!   side is told of it: `idx` counts up from zero, `generation` is zero, and
//!   a handle is never given twice. Of the handles first given on one tick,
//!   those of what the match was set up with (the map's buildings, the picks'
//!   heroes and couriers) come first in the setup's own order, the rest in an
//!   order drawn from a hidden stream; a hero with illusions of it standing
//!   counts among the rest (see [Illusions](#illusions)). The side's orders
//!   name units the same way. The other side knows the same unit by another handle; a
//!   view of everything, and the replay, carry the simulation's own handles,
//!   whose generation is never zero.
//! - **A reject reason does not depend on hidden state.** An order aimed at a
//!   unit the side cannot see is refused with
//!   [`UnknownTarget`](crate::RejectReason::UnknownTarget), exactly as one
//!   aimed at a unit that has died or never was, so probing the fog with a
//!   stale handle reveals nothing.
//! - **A unit never acts on what its side cannot see.** A standing
//!   [`Order::Attack`](crate::Order::Attack) at a
//!   [`Target::Unit`](crate::Target::Unit) whose target slips into the fog
//!   becomes an attack-move to the spot where it was last seen, and a
//!   [`Order::Move`](crate::Order::Move) at a unit becomes a walk to that spot.
//!   The target is dropped: the order does not take it up again when it
//!   reappears, so the unit's own path gives nothing away.
//!
//! # Visible action phases
//!
//! A visible body's own action phase is told independently of its target:
//! idle or moving, attack wind-up or backswing, cast point, channel or cast
//! backswing. Only the existing raw animation progress is copied, with no
//! cast-point/attack duration, remaining time, target identity, target
//! position, item cast-point identity or queued order. Visible channels
//! disclose their ability or item inflictor (such as a Town Portal Scroll),
//! and visible casts report their real animation playback speed
//! ([`ActivityView::rate_bp`](crate::ActivityView::rate_bp)). Idle bodies omit the record.
//! When a visible body is actively channeling, its total channel duration is
//! disclosed via [`LaterFact::ChannelTotal`](crate::LaterFact::ChannelTotal)
//! to every viewer that sees the unit and, when the duration depends on a
//! target's status resistance (`resisted_by`), also sees that target so a
//! hidden target's status resistance never leaks. A teleport's channel
//! duration is reported solely through
//! [`TeleportView::ticks_total`](crate::TeleportView::ticks_total), never
//! [`LaterFact::ChannelTotal`](crate::LaterFact::ChannelTotal). Display time
//! belongs to clients. A unit not seen by the viewer has no action-phase or
//! channel-total observation. Which hidden unit a visible attacker swings at
//! does not change this fact.
//!
//! Effective Area of Effect bonuses ([`LaterFact::AoeBonus`](crate::LaterFact::AoeBonus))
//! are disclosed only to the unit's own team and full views, never to the
//! opposing side.
//!
//! When multiple bodies of one seat simultaneously channel teleports (such as
//! Arc Warden and his Tempest Double), [`WorldView::teleports`](crate::WorldView::teleports)
//! carries at most one row per seat, and fogless spectator/replay views carry
//! the seat's additional active teleport rows via
//! [`LaterFact::ExtraTeleport`](crate::LaterFact::ExtraTeleport) (stripped from
//! team views) so replay projection filters all active teleports by sight
//! before deduplicating to one row per seat.
//!
//! # What a side is told of what happens
//!
//! As in Dota, a side learns of what befalls a unit when it sees that unit,
//! not when it sees the ground the unit stands on: a ward hidden from it is
//! hidden in the events too. An event is told to the side of the unit it
//! befalls ([`Damaged`], [`Missed`] and [`Healed`]: the target; [`Died`]:
//! the unit; [`AbilityCast`]: the caster; [`LevelUp`]: the hero) and to
//! every side that sees that unit as it happens; a [`Died`] also to the side
//! of its killer. Who dealt it, the `source` or the `killer`, is told only
//! to a side that sees the dealer as it happens (and is cleared when the
//! dealer belongs to an opposing exposed disguise group), and is `None` to
//! the others. When a damage, heal, or proc event is told to a side, its
//! `inflictor` is preserved even when the dealer stands in fog, matching
//! missiles launched from fog.
//!
//! Gold payouts are told via [`EventKind::Paid`](crate::EventKind::Paid) with
//! [`Payment::Gold`](crate::Payment::Gold), carrying both what the purse took (`amount`) and what
//! it was worth before the purse's cap (`gross`), as Dota's client shows the earned gold, with the
//! floater, the coins and the sound, to a hero whose purse is full and takes none of it. Payments
//! are told to the recipient's own side and full views alone, never to the opposing side.
//!
//! A missile is told as Dota draws it, to every side whose view holds it: a
//! plain attack's missile carries its look ([`ProjectileView::model`]: the
//! `ProjectileModel` of the kind of unit that let it go, of the missile's
//! side) with `inflictor: None`, while an attack-modifier orb missile instead
//! names its orb ability in [`ProjectileView::inflictor`] with `model: None`
//! (mutually exclusive with `model`, as the orb replaces the default attack
//! particle), even when its thrower stands in the fog, as a missile out of
//! the fog wears its own particle. (Source 2 replay recordings leave
//! `CDOTAUserMsg_TE_Projectile.ability` unset on attack projectiles, carrying
//! only an opaque particle resource hash, so converted Dota replays project
//! attack missiles with `inflictor: None` and `model: Some(...)`.) The look
//! or orb is all it tells of the thrower: who let it go
//! ([`source`](crate::ProjectileView::source)) only to a side that sees the
//! thrower, and never where the thrower stands.
//!
//! Dota's kill feed and announcer make exceptions, told to both sides
//! wherever they happen: the fall of a hero (not of an illusion), a tower, a
//! barracks, an Ancient or a courier; and of a hero, a tower or a barracks
//! the killer too when a hero struck last (the feed names a player, and of
//! any other killer only its side). [`StructureDestroyed`] is told to both
//! sides, and [`ItemBought`] to the buyer's side alone.
//!
//! A warp through a Twin Gate that lands ([`GateWarped`]) is told to every
//! side that sees either gate's spot or the unit as it comes out, as Dota
//! plays its sounds at both gates; the unit itself only to a side that sees
//! it, and `None` to the others.
//!
//! A unit put somewhere in an instant ([`PositionDiscontinuity`]: a blink, a teleport's arrival,
//! a swap, a pull to a spot) is told to its own side and to a side that saw it stand before or
//! sees it stand after, each with the end it saw the unit at: sight of bare ground tells a side
//! nothing. Walking and a motion that carries a unit step by step, however long the step, are never
//! told as jumps; nor is one told by measuring a distance, only by the rule that sets the unit down.
//!
//! [`PositionDiscontinuity`]: crate::EventKind::PositionDiscontinuity
//! What a cast aimed at is the casting side's alone. [`AbilityCast`] tells
//! every side that sees the caster which ability went off and, in `facing`,
//! the way the caster looked when it went. The ground `point`, the aimed unit
//! (`target`) and the ability's `level` go to the caster's side only: another
//! side learns of an aim from what it sees (a missile, a ring, a body) and
//! never from the order.
//!
//! A flight is told when it starts and when it ends, to its own side and to
//! every side that sees the spot as it happens ([`ProjectileLaunched`]: where
//! it left from, its heading and pace; [`ProjectileEnded`]: where it was, and
//! whether it expired, struck or was disjointed). The thrower and the homing
//! target are named only to a side that sees them. A skillshot's flight (a
//! spear, an arrow, a hook, a Powershot) is also a [`ProjectileView`] with the
//! ability as its `inflictor`, from its launch to its end, as every other
//! missile.
//!
//! A body the match or a summon creates is announced ([`UnitSpawned`]) to
//! every side that sees it (an illusion only to its own side): what it is,
//! where and facing which way, and, to a side that sees the summoner, who
//! called it and with which ability or item. The cause also stays on the
//! unit's view of every side that sees it
//! ([`UnitView::summoned_by`](crate::UnitView::summoned_by)). A hero that
//! stands up again is [`UnitRespawned`], and a body that falls leaves its
//! [`DeathPose`] (where and facing which way) on [`Died`], to the sides
//! that saw it fall; the kill announcement itself stays public, as above.
//!
//! [`Damaged`]: crate::EventKind::Damaged
//! [`Missed`]: crate::EventKind::Missed
//! [`Healed`]: crate::EventKind::Healed
//! [`Died`]: crate::EventKind::Died
//! [`DeathPose`]: crate::DeathPose
//! [`AbilityCast`]: crate::EventKind::AbilityCast
//! [`GateWarped`]: crate::EventKind::GateWarped
//! [`LevelUp`]: crate::EventKind::LevelUp
//! [`StructureDestroyed`]: crate::EventKind::StructureDestroyed
//! [`ItemBought`]: crate::EventKind::ItemBought
//! [`ProjectileView::inflictor`]: crate::ProjectileView::inflictor
//! [`ProjectileView::model`]: crate::ProjectileView::model
//! [`ProjectileLaunched`]: crate::EventKind::ProjectileLaunched
//! [`ProjectileEnded`]: crate::EventKind::ProjectileEnded
//! [`ProjectileView`]: crate::ProjectileView
//! [`UnitSpawned`]: crate::EventKind::UnitSpawned
//! [`UnitRespawned`]: crate::EventKind::UnitRespawned
//!
//! # Effects on a unit
//!
//! A unit carries at most [`MAX_EFFECTS_PER_UNIT`](crate::limits::MAX_EFFECTS_PER_UNIT) modifiers,
//! hidden ones included, so [`UnitView::effects`](crate::UnitView) never lists
//! more. A fresh modifier on a full unit displaces the one with the least time
//! left, and is not put on when all that unit carries are untimed. A client
//! may refuse a view whose unit lists more.
//!
//! Each effect declares an explicit visibility audience; hidden modifiers are
//! withheld from opposing sides unless shown in the world (gesture, particle,
//! sound, stance, or motion visual). Each effect tells the controls it holds right now ([`EffectView::effective_controls`]), after
//! immunity: a hostile debuff that a Debuff Immunity keeps dormant tells none, its timer running.
//! A control the other side may not learn (a stun only its wearer is told) has no effect row
//! on the other side. A damage barrier a unit wears ([`UnitView::barriers`]) is told with the
//! effect that shows it, to the sides that are told that effect, and one no effect shows is told
//! to the wearer's side alone.
//!
//! A unit's public activity modifiers and effective animation playback rate
//! ([`UnitView::activity`]) are told to every viewer that sees it, distinguishing visual flight
//! from ground unobstructed movement and expressing movement/attack/cast rates in basis points.
//! On each ability slot, private legality ([`AbilityView::enabled`]) is told to its own side
//! and full views alone, while bar visibility (`dotaoss_core::visible_abilities`) and derived UI
//! actions (ability/item alternate actions and courier slot roles) are computed client-side via
//! pure `dotaoss_core` helpers rather than carried on the wire.
//! Seats explicitly reserved by the host as [`Role::Bot`](crate::Role::Bot) can also receive
//! [`ServerMsg::WorkshopCastability`] immediately before [`ServerMsg::Tick`] on live streams
//! (self-declared bots on open or untyped seats never receive it; replays keep each side's
//! observation for the tick in simulation handles after [`ServerMsg::Spectate`] /
//! [`ServerMsg::Tick`]). It lists ready ability and item slots for visible foreign units in the
//! receiving side's handles. A skipped tick drops its castability observation with it.
//!
//! [`ServerMsg::WorkshopCastability`]: crate::ServerMsg::WorkshopCastability
//! [`EffectView::effective_controls`]: crate::EffectView::effective_controls
//! [`UnitView::barriers`]: crate::UnitView::barriers
//! [`UnitView::activity`]: crate::UnitView::activity
//! [`AbilityView::enabled`]: crate::AbilityView::enabled
//!
//! # What a side is told of the other side's seats
//!
//! What the fog withholds from a side is absent from its view, never a
//! default it could take for a value: an `Option` that is `None` there and
//! `Some` in the side's own view and in a view of everything.
//!
//! A hero is one unit for the whole match, as Dota's: for its own side and
//! full views, [`PlayerView::unit`](crate::PlayerView::unit) names the same
//! id from its first standing to the end, dead or alive, and events, picks
//! and control groups keep naming it. For the opposing side,
//! [`PlayerView::unit`](crate::PlayerView::unit) is present only while that
//! side currently sees the hero alive with no same-side illusion it sees and
//! no Mischief disguise, and absent while the hero is unseen in fog, dead, or
//! disguised/illusion-masked. An illusion that side does not see changes
//! nothing it is told. Dead, while its seat's `respawn_left` is above
//! zero, it stands nowhere: no view carries it among its units, and its own
//! side reads what it carries and has learned in
//! [`PlayerView::kit`](crate::PlayerView::kit). A dead courier is in no
//! view's units either; its own side reads its bag in
//! [`PlayerView::courier_bag`](crate::PlayerView::courier_bag), which a
//! purchase counts as the seat's own, and its ticks until respawn in
//! [`PlayerView::courier_respawn_left`](crate::PlayerView::courier_respawn_left)
//! (both absent for the opposing side and while the courier stands).
//!
//! The kit of a dead hero also tells its maximum health and mana (the dead HUD reads
//! `0 / max_hp`) and, as Dota's kill cam shows it, the [`DeathRecap`](crate::DeathRecap) of the
//! fall: the killer, one row to each kind of unit that dealt damage in the ten seconds up to the
//! fall (a hero and its illusions one row, every creep of a kind one row), five rows at most,
//! the most damaging first, each with its attack damage and up to five abilities and items by
//! damage, and the damage by type and in all. It goes to the fallen hero's own side and to full
//! views; the opposing side, which is told no kit, is told none of it. It ends with the fall:
//! when the hero stands again the kit is gone with the rest of it.
//!
//! As Dota's scoreboard: of a seat of the other side,
//! [`PlayerView`](crate::PlayerView) tells the hero's level and experience
//! as they stood when the viewing side last saw the hero, and
//! [`PlayerView::seen_at`] the tick they are as of (absent when it never saw
//! the hero, its level then one); its kills, deaths, assists and respawn
//! wait as they are; and neither its gold, stash and fallen hero's kit nor
//! its [`PlayerView::creep_score`] (all absent). A hero the side sees shows
//! its level in its [`UnitView`](crate::UnitView) as it is.
//!
//! An enemy body in sight shows its abilities, items, effects and equipped neutral artifact.
//! Ability rank, mana cost, cast range, cooldown and autocast state are private. Public
//! toggles and bottled rune kinds remain visible. Bottle timers, neutral artifact runtime,
//! view radii, control permissions and the flying vision and true-sight immunity flags are
//! private. A visible, unmasked enemy hero shows its learned talents and attribute bonus in
//! [`WorldView::talents`](crate::WorldView::talents) without `may_learn` or
//! `may_learn_attribute_bonus` (fogged, fallen, disguised, and illusion-masked enemies omit
//! talent rows). A side sees only its own open talent learnability, reliable gold, fallen kits, the
//! [`ItemView::sell_price`](crate::ItemView::sell_price) of the items its heroes carry (death
//! time and death gold loss are derived client-side via `dotaoss_core::death_time` and
//! `dotaoss_core::player_death_cost`),
//! and each seat's active [`PlayerView::neutral_offer`](crate::PlayerView::neutral_offer)
//! (withheld from opponents and live open spectators, preserved in `.drp` replay recordings).
//! An enemy hero's [`AggroView::draw_wait`] is private (and `None` for non-hero, non-tower
//! units), and [`AggroView::target`] is withheld until the first swing for every opposing
//! player-controlled unit (heroes, bears, summons, and dominated creeps), as Dota's
//! `GetAttackTarget` names it. How a hero carries itself is not private:
//! [`AggroView::aggressive`] turns on whenever an enemy its own side sees stands within its
//! attack range plus 250 units (edge to edge), matching Dota's idle stance animation (which,
//! as in Dota, reflects whether the enemy hero's side currently detects nearby invisible
//! opponents), and [`AggroView::chasing`] turns on while it walks up to a visible enemy hero at
//! a quarter of its health or less. Both are told for every carried hero, whatever its side, and
//! may hold at once.
//!
//! # What a cheat match tells of the heroes every player drives
//!
//! In a match with cheats on, every hero a cheat created is every player's to order, on either
//! side, as Dota's Hero Demo makes the heroes its panel spawns
//! (`SetControllableByAllPlayers( true )`). A side's view tells such a hero as it tells its own,
//! wherever it stands, in the fog or not: it is among the view's units, with its abilities'
//! ranks, cooldowns and mana costs, its items, its pools and its effects, and
//! [`UnitView::controllable_by`](crate::UnitView::controllable_by) names the viewer's seats beside
//! the hero's own. Its seat's row tells its gold, stash, upgrades and fallen kit, and
//! [`WorldView::talents`](crate::WorldView::talents) its talents, as for an own seat. Nothing it
//! sees around it is shared, and an event is told as always: to the side of the unit it befalls
//! and to every side that sees that unit.
//!
//! # What a side is told of the forest
//!
//! Since 2014 Dota shows no tree falling, growing back or being put up where
//! a side has no sight. Each side keeps the forest as it last saw it:
//! [`WorldView::felled_trees`](crate::WorldView::felled_trees) and
//! [`WorldView::planted_trees`](crate::WorldView::planted_trees) change for
//! a tree only when the side sees the ground it stands on (one of the
//! cells a map tree covers, the cell a planted one stands in), and then
//! show it as it is. A tango eaten in the fog leaves the tree standing in
//! the other side's view until that side looks.
//!
//! # Solo Mid rules (`RulePreset::SoloMid`)
//!
//! Solo Mid is a rule preset layered on the Dota map (`dota`, `MapId(0)`):
//! creep waves spawn on the mid lane only, side-lane tier-one towers are
//! invulnerable so nothing behind them opens, and only mid towers can fall. A
//! side loses on the tick it loses any tower or its seats' heroes have died
//! `SOLO_MID_DEATH_LIMIT` (two) times together. When both sides would lose on
//! one tick, the match is a draw. Live matches have no game-clock limit.
//! A match may start below its seats (a lobby of one): a side with no seat has
//! no hero, never loses by lives, and the match ends by the active rules (first
//! tower under Solo Mid, Ancient fall under default rules on `dota`).
//!
//! # Orders
//!
//! A seat orders any unit it drives ([`UnitView::owner`](crate::UnitView)):
//! its hero, its courier, and later its summons and illusions, each by its
//! handle, or the hero by naming none. Every unit takes orders of its own:
//! an order to the courier and one to the hero on one tick both take effect.
//!
//! Each unit keeps a queue, as Dota's Shift-queue. An order given queued
//! ([`ClientMsg::Order::queue`](crate::ClientMsg::Order)) waits its turn:
//! the unit takes it up once it is done with the order in hand and with
//! every order queued before it, and a unit with nothing in hand and nothing
//! queued takes it up at once. An order given unqueued replaces the order in
//! hand and empties the queue. What `dotaoss_core::order_queues`
//! says is carried out at once (learning, talents, the shop, the bag,
//! cheats, the Glyph) is never queued and leaves the queue be, and so does an
//! unqueued cast or use of what goes off beside whatever the body does
//! (Dota's immediate abilities and items); queued, such a cast or use waits
//! its turn like any other. A unit is done with
//!
//! - a move once it stands at the end of its walk (a move in a direction
//!   has none, see below), an attack-move once it
//!   does with nobody left to fight, a stop at once;
//! - an attack or a follow when its target falls, and then takes up what it
//!   has queued; with nothing queued it carries on to where the target fell;
//! - a cast or a use once it went off and its channel and backswing are
//!   over, or it was dropped; laying an item down or taking one up once that
//!   is done; a courier's errand once it is over.
//!
//! A hold, a move in a direction ([`Order::MoveDirection`](crate::Order):
//! Dota's directional move, a walk along a straight line from where the unit
//! stands through the spot named, with no route round the ground or the
//! trees), and an attack or a follow whose target stands, are never done:
//! what is queued behind them waits for an unqueued order. A stun, a fear or a taunt keeps
//! the queue and holds it back: none of it is taken up until the unit is free, and an order
//! that no longer holds by then is refused once. Death empties it. A queue holds at most
//! [`MAX_QUEUED_ORDERS`](crate::limits::MAX_QUEUED_ORDERS); one more is refused as
//! [`QueueFull`](crate::RejectReason::QueueFull). Each unit's queue is told to
//! its own side in [`UnitView::queue`](crate::UnitView), never to the other.
//!
//! In a cast point (an ability or an item not yet gone off) only a stop or a
//! hold breaks the cast off, with nothing spent, and empties what waits. Any
//! other unqueued order to the body waits instead, as Dota's pseudo-queue
//! has it (the update of 2017-05-31; Liquipedia, *Turn Rate*), and runs on
//! the tick the cast goes off, which cancels a backswing: casts given then go
//! off in turn, up to [`MAX_QUEUED_ORDERS`](crate::limits::MAX_QUEUED_ORDERS) (one more is
//! refused as [`QueueFull`](crate::RejectReason::QueueFull)); a move, an
//! attack and the like replace everything waiting, and a cast replaces a
//! waiting move. A cast an immediate ability or item makes goes off beside
//! it as before. A disable still breaks the cast off, and what waits runs
//! when it ends; a cast still walking into range, a backswing and a channel
//! are broken off by any order. A unit with orders waiting is not done with
//! the order in hand.
//!
//! A spot an order names (the ground a target points at, the line of a directional move, where a
//! cheat stands something up) is kept on the map when the order arrives: each coordinate is
//! clamped into the map (`dotaoss_core::clamp_to_map`), so ground off the map is the nearest
//! ground on it and an order is never refused for it.
//!
//! A seat's orders that take effect on one tick, at most
//! [`MAX_ORDERS_PER_TICK`](crate::limits::MAX_ORDERS_PER_TICK), are applied in turn: seat by
//! seat in slot order, and each seat's in the order it gave them. An unqueued order to a unit
//! replaces, without an answer, the orders to that unit given before it for the same tick,
//! queued or not, so the last one stands, and the queued orders given after it follow it. An
//! order that reads what the seat holds (a cast, a use, laying an item down, taking one up)
//! and follows an order of the same tick that needs no body (a purchase, a sale, a swap,
//! learning) replaces nothing: it waits behind that order and is checked against what it
//! leaves, so a swap, a stop and a use of the swapped item given together all take effect, in
//! that order. The Glyph, which needs no body, is one more order of the seat, a later Glyph
//! replacing an earlier one. A [`Buyback`](crate::SeatOrder::Buyback) needs no
//! body either and replaces nothing: of several given for one tick the first
//! that holds buys back, and the rest are refused as the hero stands.
//!
//! An order is checked when it arrives and again on the tick it takes
//! effect, and a queued one again when its unit takes it up. Failing any is
//! answered with [`ServerMsg::OrderRejected`](crate::ServerMsg::OrderRejected)
//! carrying its `seq`; a queued order refused when it comes up is dropped and
//! the next one taken up. A seat whose hero is dead is refused every order for
//! the hero with [`HeroDead`](crate::RejectReason::HeroDead), as in Dota but
//! for its items: it may buy (into its persistent inventory, then stash;
//! secret goods still need physical shop access), swap inventory and stash
//! slots, and sell what it bought since the hero fell (the dedicated scroll
//! slot still requires shop range). The private kit projects eligible sale
//! slots without disclosing purchase history. Quick-buy is
//! buying. Its courier still takes orders
//! and carries the stash as ever. What a body or a courier carried when it
//! fell sells back at the full price no more.
//!
//! # Order delay and the `seen` tick
//!
//! An order given on the view of tick `T` takes effect on tick `T + 1` at the
//! earliest. A server may hold every order of a seat back a fixed number of
//! ticks and add a jitter drawn from a hidden stream, together at most
//! [`MAX_ORDER_DELAY_TICKS`](crate::limits::MAX_ORDER_DELAY_TICKS) (thirty, a second), in either
//! tick mode. The jitter is drawn once for all the orders a seat gives while
//! the world stands on one tick, so a burst of them (a hero's and a
//! courier's, a queue given at once) takes effect together. Orders never
//! overtake one another: one drawn earlier than the order before it waits
//! for it, as on one TCP stream.
//!
//! A client says which view an order was given on in
//! [`ClientMsg::Order::seen`](crate::ClientMsg::Order). Each side is told, in
//! [`WorldView::order_delays`](crate::WorldView::order_delays), how many ticks
//! past `T + 1` the latest such order of each of its seats took effect: in
//! lockstep the configured delay, in realtime whatever the line and the
//! client's own thinking cost. An order without `seen` measures nothing, and
//! one whose `seen` names a tick the match has not reached is refused as
//! [`NotReady`](crate::RejectReason::NotReady).
//!
//! # What a side is told of the other's Glyph
//!
//! Dota shows a Glyph of Fortification on every building and creep one sees,
//! and its announcer tells both teams when one is used. So a unit in a view
//! wears the [`EffectId::FORTIFIED`](crate::EffectId::FORTIFIED) buff, with
//! the ticks its cover has left, whatever its side, only for units the view
//! holds (what the fog hides is not told), and
//! [`WorldView::glyphs`](crate::WorldView::glyphs) holds both sides'
//! entries. The buff is put on the structures and lane creeps that stand
//! when the Glyph is used, each with its own time; a creep that spawns later
//! never wears it, as in Dota. The other side's entry has no
//! [`ready_after`](crate::GlyphView::ready_after): that its Glyph is active
//! is public, when it may be used again is not.
//!
//! # What a side is told of a buyback
//!
//! Dota tells every player that and when anyone bought back (a line, a
//! stinger, and the time of each player's last buyback), and shows what a
//! buyback costs and when it is ready to the player's own team alone. So
//! [`EventKind::BoughtBack`](crate::EventKind::BoughtBack) goes to everyone
//! and [`PlayerView::bought_back_at`](crate::PlayerView::bought_back_at) is
//! in every view, while [`PlayerView::buyback`](crate::PlayerView::buyback)
//! (the cost now, the tick it is ready from, the respawn time the next death
//! owes) is absent for a seat of the other side. The other side can work the
//! cooldown out from the public tick, as Dota's players do; the cost it
//! cannot, for it does not know the seat's gold. A hero's respawn wait is
//! public, the part a buyback added to it included.
//!
//! # What a side is told of its Scan
//!
//! A side's Scan is one ledger of charges, shared by its seats, and the scans that look for it.
//! Every [`WorldView`](crate::WorldView) carries [`WorldView::scans`](crate::WorldView::scans):
//! one [`ScanView`](crate::ScanView) for the viewing side (or both sides in a full-map view),
//! naming its charges, the wait to the next charge ([`Ticks`](crate::Ticks)), and the active
//! radars looking now ([`RadarView`](crate::RadarView)), each with what its latest look found:
//! whether an enemy hero stands in the area, and nothing else (no count, no hero, no place).
//! The fact is told to the scanning side and to a spectator who sees all, and never to the other
//! side: what the opposing side is sent, its names for entities and the order of its lists
//! included, is byte for byte what it would be had no scan been used, whether a scan found its
//! hero or not, an invisible one included. A scan is the scanning side's own record and takes
//! nothing from what the world shares (entity handles, slots, random draws).
//!
//! # Illusions
//!
//! A side is told which of its own units are illusions: an illusion wears
//! [`EffectId::ILLUSION`](crate::EffectId::ILLUSION), with the time it has
//! left and its full length, and is gone when that runs out. The other side
//! cannot tell a hero from its illusions by anything the protocol says:
//!
//! - [`PlayerView::unit`](crate::PlayerView::unit) of the other side's seat
//!   is present only while the viewing side sees the hero alive without
//!   same-side illusions or a Mischief disguise, and absent while unseen in
//!   fog, dead, masked by illusions, or disguised. Each illusion is a unit of
//!   kind [`Hero`](crate::UnitKind::Hero) whose `owner` is the seat, as the
//!   hero is.
//! - An illusion shows the other side its hero's sheet: kind, hero, owner,
//!   level, attributes, every stat, abilities, equipment, and regeneration.
//!   While the real hero is hidden, the illusion wears the hero's last told
//!   sheet (captured at creation and refreshed only when the viewing side sees
//!   the real hero), keeping its body state (position, facing, health,
//!   statuses, effects less the private marker, cast, forced movement, channel
//!   and aggro) and smooth mana evolution without leaking fogged changes or
//!   snapping on hero arrival. What the bodies do (the damage an illusion
//!   takes and deals, the buffs on it) may give it away, as in Dota.
//! - Effect instance keys ([`EffectView::key`](crate::EffectView::key)) are
//!   assigned after disguise handle renaming so key order never identifies the
//!   hero; [`EffectView::caster`](crate::EffectView::caster) is cleared for
//!   bodies in an exposed opposing disguise group and opposing self-sources.
//!   Airborne missiles, tethers, relocation jumps, and combat events from
//!   before an exposed split clear stale pre-split sources so they do not
//!   identify the hero among its illusions.
//! - Order admission exceptions: abilities whose targeting rules forbid
//!   illusions (such as Morph) or require cast history (such as Spell Steal)
//!   refuse illusions immediately, matching Dota's client targeting feedback.
//! - Handles: enemy handles rotate only when the viewer is first shown a body
//!   of an illusion group or Mischief disguise, and again when an exposed
//!   disguise ends. Once exposed, the other side's prior names for the hero
//!   and its earlier illusions name nothing any more and are reissued in one
//!   batch, ordered by the hidden stream while illusions stand. Once an
//!   exposed disguise ends, the hero is named afresh again before
//!   `PlayerView::unit` names it, so that name says nothing of which body it
//!   was; a disguise that starts and ends unseen in fog rotates nothing.
//! - [`UnitView::objective_ready`](crate::UnitView::objective_ready) tells, for every map
//!   objective (Shrine of Wisdom, Outpost, Watcher, Twin Gate, and Fiend's Gate), which sides may
//!   interact with it under the simulation's current rules. On a fogged Watcher or Shrine of
//!   Wisdom whose state the viewer cannot see, it is redacted to `None` alongside
//!   [`UnitView::lit_for`] and [`UnitView::gathering`].
//! - [`UnitView::deny`](crate::UnitView::deny) tells, on a side's own units and in full views,
//!   whether any allied unit (`AnyAlly`) or specific allied issuers (`Only`) may currently deny
//!   the unit under the simulation's attack rules (including hero-specific thresholds such as
//!   Feast, owner-only Power Cogs, unsuppressed Doom/Shadow Strike, and ethereal attack forms).
//!   Redacted to `None` on every unit of an opposing side.
//! - [`EffectView::inflictor`](crate::EffectView::inflictor) names [`Inflictor::MapRule`] for
//!   map-rule buffs (fountain aura, tower guard, backdoor protection, Glyph fortification, and
//!   outpost capture guard) and [`Inflictor::Item`] for item actives and procs.
//!   [`ForcedView::inflictor`](crate::ForcedView::inflictor) carries the driving ability or item.
//! - [`EventKind::Proc`](crate::EventKind::Proc) reports passive and reactive ability or item
//!   triggers to sides seeing the carrier or target, withholding any unseen unit handle.
//! - A [`LevelUp`](crate::EventKind::LevelUp) of a hero with illusions is told
//!   to the other side once for the hero and once for every illusion of it,
//!   in the order of their names.
//! - An illusion's death is told to everyone, as Dota shows it.
//!
//! A view of everything, and the replay, tell all of it as it is. Whatever
//! makes an illusion also calls off the other side's orders, queued ones
//! and attacks aimed at the hero, as Dota's illusion makers do, so none of
//! them follows the hero under its new name.
//!
//! # Tick modes and slow receivers
//!
//! In [`TickMode::Realtime`](crate::TickMode::Realtime) ticks follow the wall
//! clock, and an order that misses its tick takes effect on a later one. In
//! [`TickMode::Lockstep`](crate::TickMode::Lockstep) the server waits until
//! every connected seat has sent [`ClientMsg::Ack`](crate::ClientMsg::Ack)
//! for the tick, or until its acknowledgement timeout runs out, and then
//! advances without the straggler; a bot may think as long as it needs.
//!
//! Every simulation tick is delivered as one atomic frame: [`ServerMsg::Tick`] carrying a
//! [`SideRecord`](crate::SideRecord) (view, events, and side tag) for seated players and
//! team-locked spectators, or [`ServerMsg::Spectate`] carrying a
//! [`FullRecord`](crate::FullRecord) (whole-map view and events) for open spectators and `.drp`
//! replay streams. An event may name a unit the snapshot no longer holds: it fell on that tick,
//! and the previous snapshot is the one to read it against.
//!
//! # Pauses and match departures
//!
//! Seated players pause and unpause via [`ClientMsg::Match`] with
//! [`MatchAction::Pause`](crate::MatchAction::Pause) and
//! [`MatchAction::Unpause`](crate::MatchAction::Unpause) (subject to the 3:00 early-pause ban,
//! 5-minute per-seat cooldown, 1-second minimum hold, and 5-second/30-second enemy unpause lock);
//! bot seats may also request a debug pause via [`MatchAction::DebugPause`](crate::MatchAction::DebugPause).
//! Permanent abandonment uses [`ClientMsg::Match`] with
//! [`MatchAction::Leave`](crate::MatchAction::Leave), cancelling a match still in draft or
//! recording a mid-match leave and checking team forfeit.
//!
//! While paused, the simulation tick stands still and [`WorldView::pause`](crate::WorldView::pause)
//! carries the active [`PauseView`](crate::PauseView) (`paused_by`, `resume_countdown`,
//! `unpause_lock`). Whenever the visible pause notice changes (who paused, or the whole seconds
//! left on the resume countdown or unpause lock), the server emits another atomic
//! [`ServerMsg::Tick`] / [`ServerMsg::Spectate`] frame with the same tick number and an empty
//! event list; receivers treat a same-tick frame with no events as a pause update rather than a
//! duplicate tick.
//!
//! A slow receiver never stalls the match. A tick waiting to be sent is
//! replaced by the next one, and the events of every tick replaced ride along
//! in the newer snapshot's
//! [`WorldView::skipped_ticks`](crate::WorldView::skipped_ticks), each with
//! its [`Tick`](crate::Tick). A slow client therefore jumps from state to state but is told
//! every tick and every event it may know, in order. The first tick a
//! connection is sent is never replaced: it is the state the client starts
//! from, so one in the lobby when the match begins starts from tick 1 however
//! long it takes to read the match's opening. A connection more than
//! 900 ticks behind (thirty seconds at 30 a second), or whose queue of other
//! messages overflows, is dropped as dead (below).
//!
//! # Connections: liveness and coming back
//!
//! The server sends [`ServerMsg::Ping`] on every connection about once a
//! second, whatever else it sends, so a client that hears nothing for a few
//! seconds knows its connection is dead, even in a quiet lobby. A client
//! answers each with [`ClientMsg::Pong`](crate::ClientMsg::Pong); any message
//! counts. A client times its connection with [`ClientMsg::Probe`](crate::ClientMsg::Probe):
//! the server's network side answers each with [`ServerMsg::Echo`](crate::ServerMsg::Echo) naming the same id as soon as
//! it reads it, ahead of whatever else waits to be sent and without waiting for a tick, and the
//! simulation never sees it, so the round trip a client measures is the line's, whatever the
//! tick rate. Every order read is answered the same way with
//! [`ServerMsg::OrderReceived`](crate::ServerMsg::OrderReceived), naming its sequence number, the
//! earliest tick it can take effect on and when it was read, so a client shows that its click
//! reached the server long before the tick that carries it out. A connection that sends nothing, or takes in nothing of what it is
//! sent, for the server's idle timeout (five seconds by default) is dropped
//! as dead, and so is one whose peer closed it or broke it: the seat it held
//! is free at once. A connection dropped as dead is reset rather than closed:
//! a clean close means the server ended the connection on purpose (the match
//! is over, the `Hello` was refused), and a client does not dial again after
//! one. A connection that has not said `Hello` is told nothing, and one that
//! has not said it within ten seconds is closed.
//!
//! A connection is a TCP stream of frames, or a WebSocket (plain or over TLS)
//! on a port of its own, where every binary message is exactly one frame,
//! length prefix included; everything above is the same on both. A server
//! closes a connection that sends what is no frame (a text message, a
//! message whose prefix disagrees with its size), a frame whose payload is
//! over [`MAX_CLIENT_PAYLOAD_LEN`](crate::MAX_CLIENT_PAYLOAD_LEN), a payload
//! that decodes to no message, or more messages than its allowance: a rate
//! the server sets (a thousand a second by default, two seconds' worth of
//! burst) and four more for every tick it is sent.
//!
//! # How a match ends
//!
//! A match played out ends with [`ServerMsg::MatchOver`]: a winner, or a draw. A match the service
//! that runs the server ends from outside, at the time limit it gave the server or by asking it
//! to stop, ends with [`ServerMsg::MatchAborted`]: nobody won, `reason` says who ended it, and the
//! final numbers come with it when the match had begun. Either is the last message of a
//! connection, followed by a clean close (a client dials no more after it). A connection that
//! simply breaks, with neither, is a network failure, and the seat may take its place again.
//!
//! Some minutes before a time limit the server sends [`ServerMsg::TimeLimitNear`] once to every
//! connection it holds then, with the seconds left. The warning and the abort follow the
//! server's wall clock: they are no part of the simulation, and a replay records the abort (its
//! last message) but not the warning.
//!
//! # Spectators and picks
//!
//! A spectator that comes with a seat's key (reserved, or the key that
//! claimed an unreserved seat) watches live through that seat's eyes and is
//! told its orders ([`ServerMsg::Orders`]); at most a bounded number (seven
//! by default) at once per seat, one more is refused as
//! [`NotAdmitted`](crate::RejectReason::NotAdmitted). Nobody else is told an
//! order live. A spectator without a key is refused unless the server lets
//! anyone watch live (the whole map, or a side's fog through
//! [`ViewAs`](crate::ClientMsg::ViewAs), never an order). Spectator delay
//! buffering, if needed, is handled by a service above the server.
//!
//! A view of the whole map (a replay, a fogless spectator) says of every
//! unit, missile and ground item which sides' views hold it
//! ([`SeenBy`](crate::SeenBy)): Dota's spectator vision toggle, exact,
//! with no client working out the fog itself. A side's view never says it:
//! a side is not told whether the other sees its units.
//!
//! As in Dota, players are not told about spectators: a spectator's or a
//! referee's arrival and departure reach no seat (no
//! [`ParticipantLeft`](crate::ServerMsg::ParticipantLeft), no lobby sent
//! again), only the spectators are told a watcher left, and the
//! [`PlayerId`](crate::PlayerId) a connection is welcomed with counts seats
//! and watchers apart. In [`ServerMsg::LobbyState`](crate::ServerMsg::LobbyState), a seat's unconfirmed
//! selection (`ready == false`) is told to its own side and open spectators
//! only and omitted (`hero: None`) for the opposing side until that seat
//! confirms (`ready == true`); replays record the full lobby and
//! [`DraftFacts::considered`](crate::DraftFacts::considered).
//!
//! A seat picks only among the heroes the server allows (every hero unless
//! it says otherwise); a seat without a pick when the lobby runs out of time
//! is given one of them: the map's default hero while it is among them and
//! free (Shadow Fiend under Solo Mid rules, whose 1v1 is a Shadow Fiend mirror), else one
//! drawn as below. A pick is final once the seat was ready with it,
//! even if it withdraws its readiness: nobody waits for the others' picks to
//! change their own.
//!
//! # Before the match
//!
//! Static map geometry (trees, terrain, fountains, shops) is bundled per
//! [`MapId`](crate::MapId) and identified by
//! [`MatchInfo::map`](crate::MatchInfo::map) when
//! [`ServerMsg::MatchStart`](crate::ServerMsg::MatchStart) begins the match, avoiding large
//! pre-match scenery payloads on the wire.
//!
//! Once every seat is held the draft clock runs on 30 Hz host ticks, and seats submit draft
//! actions via [`ClientMsg::Draft`] ([`DraftAction`](crate::DraftAction)).
//! [`LobbyState::pick`](crate::ServerMsg::LobbyState) carries the active
//! [`PickPhase`](crate::PickPhase) with remaining time as a [`GameSpan`](crate::GameSpan)
//! (re-sent whenever the lobby changes and periodically during Captains Mode and Ability Draft, so
//! a reconnecting client counts down from the span it was told):
//!
//! - **All Pick (`--pick-secs`, Dota's 75 s):** A seat must pick a hero before readying; once
//!   ready with its pick, the hero is locked. When all seats are ready or selection time runs out,
//!   every existing pick is locked. Past selection time (`PickPhase::Late`), a seat without a hero
//!   loses two starting gold for every whole second elapsed; picking during the late window locks
//!   and readies the seat immediately (and unreadying is refused). After thirty seconds, missing
//!   seats are drawn uniformly from the free allowed heroes using the match seed (operator
//!   `--start-after-secs` deadlines may prefer the preset's default hero such as Shadow Fiend in
//!   Solo Mid). A hero some seat holds is refused to the others when `LobbyState::same_heroes` is
//!   false; Dota's 1v1 Solo Mid allows it, so it is true by default.
//! - **Captains Mode (`PickPhase::CaptainsMode`):** Captains claim via
//!   [`DraftAction::SetCaptain`](crate::DraftAction::SetCaptain), ban and draft via
//!   [`DraftAction::Ban`](crate::DraftAction::Ban) and
//!   [`DraftAction::Draft`](crate::DraftAction::Draft) against per-phase and reserve
//!   [`GameSpan`](crate::GameSpan) clocks, then seats take heroes from their team's pool via
//!   [`DraftAction::PickHero`](crate::DraftAction::PickHero).
//! - **Ability Draft (`PickPhase::AbilityDraft`):** Runs a 5-round snake draft over a pool of
//!   hero bodies and abilities drawn from an isolated draft random stream. On its turn, the active
//!   seat submits [`DraftAction::TakeAbility`](crate::DraftAction::TakeAbility) before
//!   [`AbilityDraftSnapshot::left`](crate::AbilityDraftSnapshot::left) expires; a timeout
//!   auto-picks legally so the draft always completes deterministically.
//!
//! Then comes the tactical phase (Dota's strategy time, `--tactical-secs`,
//! 30 s): the heroes are known and the seats plan their start; the match
//! begins when it ends. The kind of player decides whether it is held: a
//! player is a human ([`Role::Player`](crate::Role::Player)) or a bot
//! ([`Role::Bot`](crate::Role::Bot)), declared in `Hello` and shown to
//! everyone in [`LobbySlot::role`](crate::LobbySlot); when every seat is
//! held by a bot there is no tactical phase and the match begins as the last
//! pick is final. A reserved seat may name its kind (`DOTAOSS_SEATS`'s last
//! field): the reservation knows what the account is, so a `Hello` of the
//! other role is refused as
//! [`NotAdmitted`](crate::RejectReason::NotAdmitted) rather than believed,
//! which keeps a human from passing as a bot to skip the phase, and the
//! other way round. Without a named kind the declared role stands.
//!
//! A `Hello` that admits to nothing is answered with
//! [`ServerMsg::Refused`] and the connection closed:
//! [`NotAdmitted`](crate::RejectReason::NotAdmitted) for a missing or wrong
//! key, no open seat, or an unreserved seat asked for mid-match without the
//! key that claimed it, and [`SeatHeld`](crate::RejectReason::SeatHeld) for
//! the right key to a seat a live connection holds: a seat never changes
//! hands while its connection lives.
//!
//! A seat's player may connect again at any moment while the match runs and
//! take the seat back, once its old connection has ended or been found dead,
//! with its hero and everything the simulation holds for it: with reserved
//! seats by the seat's key, and without them by the key its first `Hello`
//! came with, which claimed the seat. A `Hello` without a key takes an
//! unreserved seat in the lobby only. The new connection is sent `Welcome`
//! and `MatchStart` again, then every tick from the next one; the ticks
//! between the two connections are not told.
//!
//! A seat nobody holds is absent: its hero is given no orders (the last one
//! it was given runs its course), and the match neither waits for it nor ends
//! because of it. In lockstep the server waits for the seats held; a seat
//! taken back is waited for from the tick after the one it came back on. A
//! match whose seats are all empty ends early, abandoned and without a
//! result, only when none of them may be taken back, or when the server was
//! told to give up on a match that stood empty a set time; a server may also
//! abandon a match whose lobby ran out of time with no seat held.
//!
//! # Chances
//!
//! Every chance of an attack rolls as Dota rolls it, with its pseudo-random
//! distribution: the `n`-th attempt since a source's last hit hits with `n`
//! times a step worked out from the chance, so runs of misses are short and
//! over many attempts the source hits at its chance. Each source draws from
//! a hidden stream of its own and keeps its run of misses when its chance
//! changes.
//!
//! What sources there are and how they stack follows Dota as well. A unit's
//! evasions (its items, and the uphill miss of a ranged attack thrown up at
//! it) stack diminishingly, each letting through its share of what the
//! others do: `1 - (1 - a)(1 - b)`, rolled at once on the target's sequence.
//! Accuracy stacks the same way and rolls on the attacker's. Each pierce an
//! attacker carries rolls its own, and several may land on one attack, but
//! several Monkey King Bars pierce as one. Critical strikes roll from the
//! strongest down and stop at the first that hits; one that did not roll
//! keeps its run. An opponent who counts attempts learns what Dota players
//! learn, how long a run has gone. Gold bounties and damage ranges are plain
//! draws from hidden streams.
//!
//! # Day and night
//!
//! The time of day crosses no wire: it is a pure function of the tick
//! (`dotaoss_core::time_of_day`), the same for every viewer and every match.
//! The pregame is night, the first day breaks at the horn and each half of
//! the day lasts five minutes. What a unit sees by at the moment rides in its
//! [`UnitView::vision_radius`](crate::UnitView::vision_radius). Sight granted to
//! another team rides separately in [`UnitView::vision_grant`](crate::UnitView::vision_grant),
//! so a neutral objective can light that team's fog without changing allegiance.
//! Only the receiving side and viewers of the whole map are told the grant.
//!
//! # Names
//!
//! The name in [`ClientMsg::Hello`](crate::ClientMsg::Hello), and a name a
//! server reserves a seat under, is shown in
//! [`ServerMsg::LobbyState`](crate::ServerMsg::LobbyState) (and a
//! spectator's in its chat lines) cleaned: every character a chat line may
//! not hold dropped (see Chat below), stacks of combining marks cut,
//! trimmed, and cut to [`MAX_SHOWN_NAME_BYTES`](crate::limits::MAX_SHOWN_NAME_BYTES) (32) bytes of
//! UTF-8 at the last whole character within them; `?` when nothing is left
//! (`dotaoss_core::clean_name`). The server does not refuse a hello for its
//! name. The two input bounds are [`MAX_ANNOUNCED_NAME_BYTES`](crate::limits::MAX_ANNOUNCED_NAME_BYTES)
//! (64) with the chat's character rules (`dotaoss_core::name_fault`): the client
//! library refuses to announce another name, and the server refuses a seat
//! reservation under one.
//!
//! # Build identity and handshake
//!
//! Before any postcard message is decoded, both peers on a connection exchange
//! a raw 40-byte preamble: [`WIRE_PREAMBLE_MAGIC`](crate::WIRE_PREAMBLE_MAGIC)
//! (`b"DOTAOSS1"`) followed by the 32-byte `dotaoss_core::BUILD_ID`
//! (SHA-256 of the wire layout snapshot, protocol limits, and canonical
//! simulation sources). On a mismatch both peers close immediately and report
//! the two builds' 12-hex prefixes without decoding any postcard frame.
//!
//! Once the build preambles match, the client sends [`ClientMsg::Hello`](crate::ClientMsg::Hello)
//! and the server responds with [`ServerMsg::Welcome`](crate::ServerMsg::Welcome)
//! (including a server-minted [`SeatKey`](crate::SeatKey) in `rejoin` for
//! reclaiming the seat on reconnect) or [`ServerMsg::Refused`].
//!
//! Every wire domain invariant is enforced at postcard decode: out-of-domain
//! slots, indices, registered IDs, agent versions, and cheat parameters fail
//! decode as a protocol breach (`Breach::Undecodable`) and close the
//! connection rather than producing
//! [`ServerMsg::OrderRejected`](crate::ServerMsg::OrderRejected).
//!
//! Replay files begin with the same raw 40-byte structure using
//! [`REPLAY_PREAMBLE_MAGIC`](crate::REPLAY_PREAMBLE_MAGIC) (`b"DOTAOSSR"`)
//! before the Zstandard stream (or plain frames), and are played only by the
//! exact build that recorded them.
//!
//! # Compression
//!
//! A replay file is one Zstandard stream (RFC 8878) of its frames, written at
//! level 3 with a 2 MiB window; a player also takes the frames as they are,
//! and tells the two apart by the stream's magic number, which no frame
//! prefix of a replay begins with. A player refuses a stream that asks for a
//! window above 8 MiB, or that unpacks to more than 1024 times the bytes it
//! took from the file (one frame aside): a server's replay unpacks some 87
//! times.
//!
//! A connection may ask for its stream to be compressed with
//! [`ClientMsg::Compress`](crate::ClientMsg::Compress), at any time once it
//! said `Hello` (a client that sends it right behind the hello has everything
//! after the welcome compressed). From then on the server sends
//! everything but chat as [`ServerMsg::Compressed`] parts: one DEFLATE
//! stream (RFC 1951, raw, its 32 KiB window) per connection whose bytes are
//! the frames the connection would carry plainly, flushed after each wire
//! frame, so every part carries one whole frame and unpacks at once. Chat
//! ([`ServerMsg::Heard`]) is never compressed: a line an enemy chose must not
//! share a window with a side's own state, or the size of what follows
//! would tell whether it guessed some of it. A client refuses a part that
//! unpacks to more than
//! [`MAX_UNPACKED_PART_LEN`](crate::MAX_UNPACKED_PART_LEN), a part inside a
//! part, a plain message inside a frame the parts began, and a part that
//! breaks the stream; the connection is then useless and closed. A
//! connection that dials again starts a new stream and asks again.
//!
//! # Chat
//!
//! Chat is beside the match: a line never reaches the simulation, the order
//! line, the acknowledgements or a tick's hash, and no bot needs it. A
//! [`ClientMsg::Say`](crate::ClientMsg::Say) is passed on to its audience as
//! [`ServerMsg::Heard`], the speaker included, or refused to the speaker
//! alone with [`ServerMsg::SayRefused`]. Who hears what, as in Dota:
//!
//! - A seat (alive or dead) speaks to
//!   [`All`](crate::Audience::All): every seat and every spectator; or to
//!   [`Team`](crate::Audience::Team): its side's seats and the spectators
//!   that came with one of its side's seat keys. A spectator without a key
//!   never hears a team line, and nothing tells the other side one was said.
//! - Pings and structured calls go to the speaker's side during a match.
//!   A map spot is snapped down to a 128-unit grid on both axes. A unit
//!   must be named in the side's own handles and visible to that side.
//!   An unknown, hidden or expired handle is refused as
//!   [`NotAllowed`](crate::SayRefusal::NotAllowed). The replay uses the
//!   simulation's handles. Calls name game objects or use a fixed vocabulary.
//!
//! - A spectator speaks to [`Spectators`](crate::Audience::Spectators) only,
//!   and no seat ever hears it. A referee says nothing.
//! - A server may close seat chat, restrict it to team pings and calls, or
//!   allow team or all-chat text. It may also close spectator chat. Lines
//!   outside the policy are refused as [`NotAllowed`](crate::SayRefusal::NotAllowed).
//! - A line is stamped with the live game tick when it was spoken (absent
//!   before the match).
//! - Text is one line of Unicode: trimmed, at most
//!   [`MAX_CHAT_BYTES`](crate::limits::MAX_CHAT_BYTES) bytes and
//!   [`MAX_CHAT_GRAPHEMES`](crate::limits::MAX_CHAT_GRAPHEMES) characters as a reader counts
//!   them, and free of control, line-break, bidirectional, invisible, tag,
//!   private-use and noncharacters and of stacks of more than two combining
//!   marks (`dotaoss_core::chat_text_fault`). A text payload longer than
//!   [`MAX_CHAT_BYTES`](crate::limits::MAX_CHAT_BYTES) bytes fails wire decode
//!   as a protocol breach (`Breach::Undecodable`) and closes the connection;
//!   other character, emptiness, or grapheme-count faults are refused as
//!   [`Unfit`](crate::SayRefusal::Unfit), never cleaned. Names
//!   follow the same character rules but are cleaned rather than refused.
//! - A seat may send three pings or calls in a burst, then one per 75
//!   simulation ticks, up to 200 per match across reconnects. A burst overrun
//!   returns [`TooFast`](crate::SayRefusal::TooFast). An exhausted match budget
//!   returns [`NotAllowed`](crate::SayRefusal::NotAllowed).
//! - Text has its own allowance of five per burst, then one per second:
//!   simulation time per live seat and real time per lobby or spectator
//!   connection. Spectators together get ten per burst and two per second.
//!   Every line counts towards the connection's ingress message allowance.
//! - The replay records every line a seat said, in the lobby and the match,
//!   as [`ReplayRecord::Heard`](crate::ReplayRecord::Heard), where the server
//!   took it in. The server can omit team chat from a replay. In the
//!   pings-only mode it records the structured lines. A replay of the whole map thus shows both sides' team lines; a player
//!   showing it through one side's eyes shows everyone's lines and that
//!   side's own. Spectators' lines are not recorded.
//! - A client checks every line again and drops, without failing, one that
//!   could not have been said to it. Chat counts towards none of the bounds
//!   on messages before the match start or between snapshots.
//!
//! [`ClientMsg::Draft`]: crate::ClientMsg::Draft
//! [`ClientMsg::Match`]: crate::ClientMsg::Match
//! [`ServerMsg::Tick`]: crate::ServerMsg::Tick
//! [`ServerMsg::Spectate`]: crate::ServerMsg::Spectate
//! [`ServerMsg::Ping`]: crate::ServerMsg::Ping
//! [`ServerMsg::Refused`]: crate::ServerMsg::Refused
//! [`ServerMsg::Compressed`]: crate::ServerMsg::Compressed
//! [`ServerMsg::Heard`]: crate::ServerMsg::Heard
//! [`ServerMsg::SayRefused`]: crate::ServerMsg::SayRefused
//! [`ServerMsg::Orders`]: crate::ServerMsg::Orders
//! [`Inflictor::MapRule`]: crate::Inflictor::MapRule
//! [`Inflictor::Item`]: crate::Inflictor::Item
//! [`PlayerView::seen_at`]: crate::PlayerView::seen_at
//! [`PlayerView::creep_score`]: crate::PlayerView::creep_score
//! [`AggroView::draw_wait`]: crate::AggroView::draw_wait
//! [`AggroView::target`]: crate::AggroView::target
//! [`AggroView::aggressive`]: crate::AggroView::aggressive
//! [`AggroView::chasing`]: crate::AggroView::chasing
//! [`UnitView::lit_for`]: crate::UnitView::lit_for
//! [`UnitView::gathering`]: crate::UnitView::gathering
//! [`ServerMsg::MatchOver`]: crate::ServerMsg::MatchOver
//! [`ServerMsg::MatchAborted`]: crate::ServerMsg::MatchAborted
//! [`ServerMsg::TimeLimitNear`]: crate::ServerMsg::TimeLimitNear

//! [`PlayerView::backpack`](crate::PlayerView::backpack) tells only its own
//! side which current item stacks have visited this hero's backpack and
//! the grace left in its three backpack slots. Opponents get `None`, including
//! while the hero is unseen. A view of everything carries this for every hero.
