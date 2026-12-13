//! Things that happened during one tick.
//!
//! A team is sent only the events it may know of, as the
//! [contract](crate::contract) says: those of the units it sees, and of who
//! dealt them only a dealer it sees.

use crate::{
    AbilityId, Angle, EntityId, Fixed, Inflictor, ItemId, LotusTier, ObjectiveKind, RuneKind,
    SeenBy, SlotId, Team, UnitKind, Vec2,
};
use serde::{Deserialize, Serialize};

/// How a chunk of damage is reduced before it is applied.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DamageKind {
    /// Reduced by armor.
    Physical,
    /// Reduced by magic resistance.
    Magical,
    /// Not reduced by anything.
    Pure,
}

/// Why a death credited one component of gold. Variants are append-only.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GoldAwardKind {
    KillBounty,
    FlagbearerBonus,
    AssistGold,
}

/// One actual credit associated with a death, before presentation or aggregation.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct GoldAward {
    pub recipient: SlotId,
    /// The recipient's side, for independent income privacy when a death rewards both sides.
    pub team: Team,
    pub kind: GoldAwardKind,
    /// Gold the recipient's purse took.
    pub amount: i32,
    /// Gold the credit was worth before the purse's cap, after the recipient's income: the
    /// amount Dota's client shows as earned (its floater, coins and sound) when a full purse
    /// takes none of it.
    pub gross: i32,
}

/// How a projectile left the simulation.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FlightEnd {
    Expired,
    Impact,
    Disjointed,
}

/// The permissions at the instant of a spatial event, for replay projection.
/// The per-team stream strips this record after applying it.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct SceneAudience {
    pub event: SeenBy,
    pub source: SeenBy,
    pub target: SeenBy,
    pub point: SeenBy,
    pub level: SeenBy,
}

/// A single thing that happened on one tick.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
pub enum EventKind {
    /// A unit took damage.
    Damaged {
        /// Who dealt it, if anyone; may name a unit that has since died.
        /// `None` to a side that does not see the dealer.
        source: Option<EntityId>,
        /// Who took it.
        target: EntityId,
        /// Health actually lost, after armor and resistance.
        amount: i32,
        /// Which reduction applied.
        kind: DamageKind,
        /// The ability or item that dealt it. Absent for an attack's own
        /// blow.
        inflictor: Option<Inflictor>,
        /// Whether it removed health rather than dealt damage (Dota's HP
        /// Removal): reduced as damage of its `kind` is, it set off nothing
        /// that answers to damage.
        removal: bool,
        /// Whether it was the damage of an attack's critical strike: the swing's damage multiplied
        /// by an item's chance of one (a Crystalys, a Daedalus). Told so that a front end can set
        /// it apart from the plain damage around it, as Dota's overhead alert for a critical strike
        /// does.
        critical: bool,
    },
    /// An attack did not land: the target evaded it, or it was thrown
    /// uphill and missed.
    Missed {
        /// Who swung; may name a unit that has since died. `None` to a side
        /// that does not see the swinger.
        source: Option<EntityId>,
        /// Who it was swung at.
        target: EntityId,
    },
    /// A unit was mended by somebody's hand: an item drunk or a charge
    /// spent. Passive regeneration and the fountain are not told of.
    Healed {
        /// Who mended it. `None` to a side that does not see the mender.
        source: Option<EntityId>,
        /// Who was mended.
        target: EntityId,
        /// Health the mending is good for: no more than it holds, no more
        /// than was missing when it began. A mend paid out over time may
        /// still be cut short by a blow.
        amount: i32,
        /// Mana it restores alongside, on the same counting.
        mana: i32,
        /// The item or ability that mends it.
        inflictor: Option<Inflictor>,
    },
    /// A unit died.
    Died {
        /// The unit that died.
        unit: EntityId,
        /// The unit that dealt the killing blow. Hidden from a side that is
        /// not told the physical attacker; it is not replaced by kill credit.
        killer: Option<EntityId>,
        /// Whether the killer was on the same team, making this a deny.
        denied: bool,
        /// Retired: always zero. `bounty` tells it.
        gold: i32,
        /// Gold paid to the credited hero's seat: its bounty and assist-gold
        /// share, a flagbearer's bonus and a tower's team bounty on top.
        /// On a deny only a tower's half team bounty. A shared nonhero finish
        /// reports the total paid to its recipients. Absent to the side that did not earn a
        /// non-hero kill: another's income is its own. A hero kill's gold
        /// is public, as Dota's kill feed tells it.
        bounty: Option<i32>,
        /// The seats of the enemy heroes besides the killer that dealt damage
        /// to, or put a debuff on, the fallen hero in the twenty seconds
        /// before it fell (Dota's assists), one bit for each: bit `n` is the
        /// seat numbered `n`. Zero for any other unit, and withheld with the
        /// killer from a side that is not told it.
        assists: u16,
        /// Disclosed credit components, when a breakdown is provided. Each side learns only
        /// its own recipients' awards; a full spectator learns all of them. An income recipient
        /// can receive this fact without seeing the fallen unit or its killer.
        #[serde(
            deserialize_with = "crate::bounded::option_boxed_seq::<_, _, { crate::limits::MAX_DEATH_GOLD_AWARDS }>"
        )]
        awards: Option<Box<Vec<GoldAward>>>,
        /// The publicly announced hero awarded credit for a real hero death.
        /// May differ from the physical killer. None for other unit deaths or
        /// when no individual hero receives the kill.
        // Keep the optional handle out of the common event footprint.
        credited_hero: Option<Box<EntityId>>,
        /// What `bounty` was worth before the purse's cap: gold the credited hero's seat was
        /// due, counted as `bounty` counts it, whether or not a full purse took it. Told as
        /// `bounty` is. Saturates at `u16::MAX`, far above what one fall pays, which keeps the
        /// event no larger than the limits of a batch allow.
        bounty_gross: Option<u16>,
    },
    /// A unit's ability took effect.
    ///
    /// A cast is told at the moment of effect, not when the order was issued.
    AbilityCast {
        /// Who cast it.
        caster: EntityId,
        ability: AbilityId,
        /// The ground aim, when this perspective is entitled to the order's point.
        point: Option<Vec2>,
        /// The aimed unit, independent of the ground aim of a vector cast.
        target: Option<Box<EntityId>>,
        /// The caster's facing when the cast was committed.
        facing: Option<Angle>,
        /// The ability's carried rank, to the side that can see the ability bar.
        level: Option<u8>,
        /// Exact event-time disclosure, retained only in a full recording.
        audience: Option<SceneAudience>,
    },
    /// A hero gained a level. Not sent for a level gained while it is dead,
    /// and told to the other side only when it sees the hero.
    LevelUp {
        /// Which hero.
        unit: EntityId,
        /// The level just reached.
        level: u8,
    },
    /// A seat bought an item, or was handed one by a cheat. Told to its own
    /// team alone.
    ItemBought {
        /// Which seat bought it.
        slot: SlotId,
        /// What was bought.
        item: ItemId,
    },
    /// A building was destroyed.
    StructureDestroyed {
        /// Which building.
        unit: EntityId,
        /// Which team lost it.
        team: Team,
        /// What kind of building it was.
        kind: UnitKind,
        /// The lane it stands on, from zero, if it belongs to one.
        lane: Option<u8>,
        /// Its tier, from one, if it has one (a tower's).
        tier: Option<u8>,
        /// Whether a barracks feeds the ranged creeps; absent for any other building.
        ranged: Option<bool>,
    },
    /// A teleport channel ended, told on the tick it did and to both sides, as
    /// its [`TeleportView`](crate::TeleportView) is.
    Teleported {
        /// The seat whose hero channelled it.
        slot: SlotId,
        /// Whether the hero arrived. False when the channel was broken off or
        /// found no ground to land on.
        landed: bool,
    },
    /// Something thrown at a spot came down there and went off, as a Blood
    /// Grenade bursts. Told to the sides that see the spot, or to the
    /// thrower's when none does.
    Landed {
        /// What was thrown.
        inflictor: Inflictor,
        /// Who threw it, told as a blow's dealer is; may name a unit that has
        /// since died.
        caster: Option<EntityId>,
        /// Where it went off.
        at: Vec2,
        /// The missile that ended here; absent in records without flight identity.
        missile: Option<EntityId>,
    },
    /// A building changed hands: an Outpost captured. Told to both sides.
    Captured {
        /// Which building.
        unit: EntityId,
        /// The side that holds it now.
        team: Team,
        /// The hero whose channel took it; `None` to the other side.
        by: Option<EntityId>,
    },
    /// A Shrine of Wisdom was gathered. Told to both sides.
    ShrineActivated {
        /// Which shrine.
        unit: EntityId,
        /// The side that gathered it.
        team: Team,
        /// Experience each of the side's heroes it rewarded was given.
        xp: i32,
        /// The gatherer it rewarded; `None` to the other side.
        by: Option<EntityId>,
    },
    /// A tree came down: one of the map's own eaten by a Tango or cut down,
    /// or one put up felled or run out of its time. Told to the sides that
    /// see its spot, as the forest a side is shown changes only where it
    /// looks ([`WorldView::felled_trees`](crate::WorldView::felled_trees)).
    TreeFelled {
        /// Where it stood: a spot of
        /// [`MatchInfo::trees`](crate::MatchInfo::trees) or of
        /// [`WorldView::planted_trees`](crate::WorldView::planted_trees).
        at: Vec2,
        /// Who brought it down, told as a blow's dealer is; `None` for one
        /// that ran out of its time.
        by: Option<EntityId>,
    },
    /// One of the map's own trees grew back. Told to the sides that see its
    /// spot.
    TreeGrew {
        /// Where it stands: a spot of
        /// [`MatchInfo::trees`](crate::MatchInfo::trees).
        at: Vec2,
    },
    /// A unit used an item and it took effect, as an
    /// [`AbilityCast`](EventKind::AbilityCast) tells an ability's: told at the
    /// moment of effect, to the sides that see the user where it stood or where
    /// it stands after, and to the user's own. A Blink Dagger is told with
    /// the user's two places in the views before and after.
    ItemUsed {
        /// Who used it, told as a blow's dealer is.
        caster: Option<EntityId>,
        item: ItemId,
        /// The spot the use was aimed at: the point itself, or where the aimed
        /// unit stood. Absent for a use aimed at nothing or a point withheld from this side.
        at: Option<Vec2>,
        /// The aimed unit, when any. Another side that cannot see it receives neither its id nor
        /// its position; full streams retain it so replay POVs can apply unit sight.
        target: Option<EntityId>,
    },
    /// A rune appeared at a spot of the map. Told only to sides whose
    /// completed-tick snapshot shows it.
    RuneSpawned {
        /// Which rune.
        kind: RuneKind,
        /// Where it lies.
        at: Vec2,
    },
    /// A hero took a rune and it took effect, at once or out of a Bottle.
    /// Told to the sides that see the hero, and to its own.
    RuneActivated {
        /// The hero.
        unit: EntityId,
        /// Which rune.
        kind: RuneKind,
        /// Whether it came out of a Bottle.
        bottled: bool,
        /// The gold a Bounty Rune paid every hero of the hero's side. Absent
        /// for any other rune.
        gold: Option<i32>,
    },
    /// A hero took a rune into a Bottle. Its contents are told only to its own side.
    RuneBottled {
        /// The hero.
        unit: EntityId,
        /// Which rune.
        kind: RuneKind,
    },
    /// A hero destroyed a rune with an attack order: neither a last hit nor
    /// a deny. Told to the attacker's side, and to other sides only when
    /// they see both the spot and the attacker.
    RuneDenied {
        /// The hero.
        unit: EntityId,
        /// Which rune.
        kind: RuneKind,
        /// Where it lay.
        at: Vec2,
        /// The hero's side.
        team: Team,
    },
    /// A Lotus Pool grew a lotus. Told to both sides.
    LotusGrown {
        /// The pool.
        pool: EntityId,
        /// Which lotus.
        tier: LotusTier,
    },
    /// A hero plucked a lotus from a pool and has it in its bag. Told to
    /// both sides.
    LotusPlucked {
        /// The pool.
        pool: EntityId,
        /// The hero; `None` to a side that does not see it.
        unit: Option<EntityId>,
        /// Which lotus.
        tier: LotusTier,
    },
    /// A map boss fell; both sides know which side landed the last hit.
    BossFell {
        objective: ObjectiveKind,
        team: Option<Team>,
        /// The observed physical killer of Roshan, regardless of sight of the boss.
        killer: Option<EntityId>,
    },

    /// Public ground loot was destroyed by a seat, or by a unit of a side.
    ItemDestroyed {
        item: ItemId,
        by: Option<SlotId>,
        team: Team,
    },
    /// Public ground loot was picked up by a seat.
    ItemTaken {
        item: ItemId,
        by: SlotId,
        team: Team,
    },
    /// A placed item announced to both sides, including its map location.
    ItemPlaced { item: ItemId, team: Team, at: Vec2 },
    /// A boss announces its roar globally, without revealing coordinates or entity handles.
    BossRoared {
        objective: ObjectiveKind,
        team: Team,
    },
    /// A unit reached its attack point: a melee strike or a ranged launch.
    /// Told to sides that see the attacker at this Events envelope's tick.
    AttackLaunched {
        attacker: EntityId,
        /// Absent when that side does not see the target.
        target: Option<EntityId>,
    },
    /// A unit's warp through a Twin Gate ran its whole channel and carried
    /// it to the other gate. Told to a side that sees either gate or the
    /// unit where it arrives.
    GateWarped {
        /// The gate the channel was made at.
        from: EntityId,
        /// The gate it came out of.
        to: EntityId,
        /// The unit; `None` to a side that does not see it arrive.
        unit: Option<EntityId>,
    },
    /// All of the opposing side's barracks fell; this side now spawns mega creeps.
    MegaCreeps { team: Team },
    /// A seat bought its dead hero back (Dota's `dota_buyback`). Told to
    /// everyone, as Dota's line and stinger are; what it cost is not told.
    BoughtBack {
        /// The seat that bought back.
        slot: SlotId,
    },
    /// Retired item-state event. Never emitted; its tag and payload remain reserved.
    RetiredItemState {
        unit: EntityId,
        slot: crate::ItemSlot,
        item: ItemId,
        active: bool,
    },
    /// A side's Scan, told again in every batch of events to the side itself and to a spectator
    /// who sees all, never to the other side, from the first time the side's Scan was used or
    /// touched: until then the side holds what `dotaoss_core::ScanLedger::untouched` says of the
    /// game clock, so a match nobody scans in sends what it sent before. The other side is told
    /// nothing of it, whatever a scan found.
    Scan {
        /// The side whose Scan it is.
        team: Team,
        /// Charges the side holds.
        charges: u8,
        /// Ticks until the next charge arrives; none while the side holds every charge.
        next_charge_in: Option<u32>,
        /// The scans of the side that are looking now, oldest first.
        #[serde(
            deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_SCAN_RADARS }>"
        )]
        radars: Vec<RadarView>,
    },
    /// A seat's private neutral crafting state, restated per tick when neutral items are enabled.
    /// Told only to the seat's own side and to full spectators/replays, never to the opponent.
    NeutralCrafting(Box<NeutralCraftingView>),
    /// A unit's position jumped: it was put somewhere in an instant, so that a client must not
    /// draw it moving through the places between. Told, by the rule that sets the unit down, for
    /// every such placement the simulation makes (a Blink, a teleport's arrival, a swap, a pull
    /// to a spot), however short the distance, and never for movement: walking, a dash or a
    /// forced motion that carries the unit step by step is movement whatever its step. No
    /// distance decides which is which. Sent when the tick that made the jump is over.
    ///
    /// A side is told it when it owns the unit or saw it where it stood or sees it where it now
    /// stands, with only the end it sees: a unit that blinks into fog is told as `from` alone,
    /// one that blinks out of it as `to` alone.
    PositionDiscontinuity {
        /// The unit that jumped.
        entity: EntityId,
        /// Where it stood, absent to a side that did not see it there.
        from: Option<Vec2>,
        /// Where it stands now, absent to a side that does not see it there.
        to: Option<Vec2>,
        cause: RelocationCause,
        /// The ability or item behind the jump, when one is: the Blink Dagger of a blink, the
        /// scroll of a teleport. Absent to a side that is not told the unit's own cast.
        inflictor: Option<Inflictor>,
    },
    /// A newly launched projectile. Its owner and homing target are named only in sight.
    ProjectileLaunched {
        missile: EntityId,
        team: Team,
        source: Option<Box<EntityId>>,
        target: Option<Box<EntityId>>,
        inflictor: Option<Inflictor>,
        from: Vec2,
        facing: Angle,
        speed: Fixed,
        audience: Option<SceneAudience>,
    },
    /// A projectile's flight ended. A piercing hit does not end the flight.
    ProjectileEnded {
        missile: EntityId,
        team: Team,
        at: Vec2,
        target: Option<EntityId>,
        reason: FlightEnd,
        audience: Option<SceneAudience>,
    },
    /// The appearance of a body created by the match or a summon.
    UnitSpawned {
        unit: EntityId,
        kind: UnitKind,
        hero: Option<crate::HeroId>,
        source: Option<Box<EntityId>>,
        inflictor: Option<Inflictor>,
        at: Vec2,
        facing: Angle,
        audience: Option<SceneAudience>,
    },
    /// A body returned with its original identity.
    UnitRespawned {
        unit: EntityId,
        at: Vec2,
        facing: Angle,
        audience: Option<SceneAudience>,
    },
    /// Where a dying body was seen, separate from a public kill announcement.
    UnitDeathPose {
        unit: EntityId,
        at: Vec2,
        facing: Angle,
        audience: Option<SceneAudience>,
    },
    /// A passive or reactive item trigger fired on a unit (chain lightning, bash, critical
    /// strike, pierce, cleave, split shot, echo strike, mana break, spell proc, spell block,
    /// spell reflection, combo breaker, static charge, or cooldown on-hit proc).
    ///
    /// Told to the sides that see the carrier or the target (and to the carrier's own side);
    /// each unit handle is withheld (`None`) from a side that does not see that unit.
    ItemProc {
        /// Which item triggered.
        item: ItemId,
        /// The unit carrying or wearing the triggered item; `None` to a side that does not see it.
        carrier: Option<EntityId>,
        /// The unit the trigger acted on, when targeted or distinct; `None` for self-only procs
        /// or when unseen by this side.
        target: Option<EntityId>,
    },
}

/// How a unit's position came to jump. Variants are append-only.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum RelocationCause {
    /// The unit put itself at a spot in an instant, with no channel before it: a Blink Dagger.
    Blink,
    /// The arrival of a teleport the unit channelled or waited for: a Town Portal Scroll, a
    /// Twin Gate, a Relocate.
    Teleport,
    /// Two units exchanged their places.
    Swap,
    /// Another unit's effect put it at a spot in an instant, or a forced motion that has
    /// ended set it down.
    #[default]
    Forced,
    /// The match put it there with no unit's effect behind it: a cheat of a test or demo match.
    Placed,
}

/// One enchantment option offered in a neutral crafting choice.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NeutralEnchantmentView {
    pub item: ItemId,
    pub level: u8,
}

/// A seat's private Madstone balance and current neutral crafting offer.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
pub struct NeutralCraftingView {
    pub slot: SlotId,
    pub madstone: u16,
    /// Maximum Madstone this seat may hold until the next tier unlocks; absent once unlimited.
    pub madstone_cap: Option<u16>,
    /// Highest tier crafted so far (`0` when none crafted yet, otherwise `1..=4`).
    pub crafted_tier: u8,
    /// Completed top-tier recrafts (`0` on the first top-tier craft).
    pub recrafts: u16,
    /// Tier of the current offer (`1..=4`), if one is open to craft or recraft.
    pub offer_tier: Option<u8>,
    /// Madstone cost of the current offer, including any recraft increment.
    pub craft_cost: Option<u16>,
    /// Offered artifact items, in selection index order. Empty until the seat can craft one of
    /// them (the tier unlocked and the Madstone in hand): a side learns no option of a tier before
    /// it can take one.
    #[serde(
        deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_NEUTRAL_ARTIFACTS }>"
    )]
    pub artifacts: Vec<ItemId>,
    /// Offered enchantments, in selection index order. Empty as long as `artifacts` is.
    #[serde(
        deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_NEUTRAL_ENCHANTMENTS }>"
    )]
    pub enchantments: Vec<NeutralEnchantmentView>,
}

/// A Scan that is looking: where, for how long still, and what its latest look found. It tells
/// presence and nothing else: no count, no hero, no place of any hero. A scan looks as it is
/// placed and then every `dotaoss_core::rules::SCAN_LOOK_TICKS` of its lifetime.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RadarView {
    /// The centre of the area it looks in, `dotaoss_core::rules::SCAN_RADIUS` wide.
    pub at: Vec2,
    /// Ticks until it ends; 0 in the batch of its last tick.
    pub ticks_left: u32,
    /// Whether the latest look found an enemy hero in the area. Looked for again at every
    /// look, so it may change while the scan runs.
    pub found: bool,
}

/// The seats a [`EventKind::Died`] names as assisting, in seat order.
pub fn assisting_seats(bits: u16) -> impl Iterator<Item = SlotId> {
    (0..u16::BITS as u8)
        .filter(move |seat| bits & (1 << seat) != 0)
        .map(SlotId)
}
