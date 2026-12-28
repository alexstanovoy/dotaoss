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

/// Why a gold payment was credited. Variants are append-only.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GoldWhy {
    KillBounty,
    FlagbearerBonus,
    Assist,
    Team,
    Boss,
    Ability(AbilityId),
    Item(ItemId),
    Rune,
}

/// Currency credited to a seat. Variants are append-only.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Payment {
    /// Gold credited to a seat (`amount` entered the purse; `gross` is the pre-cap value).
    Gold {
        amount: i32,
        gross: i32,
        why: GoldWhy,
    },
    /// Madstone credited to a seat.
    Madstone { amount: u16 },
}

/// Where and how a dying body was last seen.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DeathPose {
    pub at: Vec2,
    pub facing: Angle,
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
        /// The seats of the enemy heroes besides the killer that dealt damage
        /// to, or put a debuff on, the fallen hero in the twenty seconds
        /// before it fell (Dota's assists), one bit for each: bit `n` is the
        /// seat numbered `n`. Zero for any other unit, and withheld with the
        /// killer from a side that is not told it.
        assists: u16,
        /// The publicly announced hero awarded credit for a real hero death.
        /// May differ from the physical killer. None for other unit deaths or
        /// when no individual hero receives the kill.
        // Keep the optional handle out of the common event footprint.
        credited_hero: Option<Box<EntityId>>,
        /// Where and which way the dying body stood, told only to sides that saw it fall.
        pose: Option<DeathPose>,
        /// Exact event-time disclosure for the death pose, retained only in a full recording.
        audience: Option<Box<SceneAudience>>,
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
        /// Secondary ground point for vector-targeted casts (`end`), under the same disclosure as `point`.
        aim_end: Option<Box<Vec2>>,
        /// The aimed unit, independent of the ground aim of a vector cast.
        target: Option<Box<EntityId>>,
        /// The caster's facing when the cast was committed.
        facing: Option<Angle>,
        /// The ability's carried rank, to the side that can see the ability bar.
        level: Option<u8>,
        /// Exact event-time disclosure, retained only in a full recording.
        audience: Option<Box<SceneAudience>>,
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
    /// Something thrown at a spot hit or went off there, such as a Blood
    /// Grenade bursting or a hook latching onto its catch. Told to the sides
    /// that see the spot, or to the thrower's when none does.
    Landed {
        /// What was thrown.
        inflictor: Inflictor,
        /// Who threw it, told as a blow's dealer is; may name a unit that has
        /// since died.
        caster: Option<EntityId>,
        /// Where it hit or went off.
        at: Vec2,
        /// The missile that landed here; absent in records without flight
        /// identity. Most point-targeted missiles end on this tick, whereas a
        /// returning hook lands when it latches and flies on until
        /// [`EventKind::ProjectileEnded`].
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
        /// Where it stood: a static map tree
        /// ([`MatchInfo::map`](crate::MatchInfo::map)) or one of
        /// [`WorldView::planted_trees`](crate::WorldView::planted_trees).
        at: Vec2,
        /// Who brought it down, told as a blow's dealer is; `None` for one
        /// that ran out of its time.
        by: Option<EntityId>,
    },
    /// One of the map's own trees grew back. Told to the sides that see its
    /// spot.
    TreeGrew {
        /// Where it stands: a static map tree
        /// ([`MatchInfo::map`](crate::MatchInfo::map)).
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
    /// Gold or Madstone credited to a seat.
    ///
    /// Told to the recipient's side and full views; `from` is disclosed only while the viewer
    /// sees that body.
    Paid {
        to: SlotId,
        team: Team,
        payment: Payment,
        from: Option<EntityId>,
    },
    /// An ability or item passive/reactive trigger fired on a unit (cleave sweep, chain
    /// lightning, bash, critical strike, pierce, split shot, echo strike, mana break, spell
    /// proc, spell block, spell reflection, combo breaker, static charge, or on-hit proc).
    ///
    /// Told to sides that see the carrier or the target (and to the carrier's own side); each
    /// unit handle is withheld (`None`) from a side that does not see that unit.
    Proc {
        inflictor: Inflictor,
        carrier: Option<EntityId>,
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

/// The seats a [`EventKind::Died`] names as assisting, in seat order.
pub fn assisting_seats(bits: u16) -> impl Iterator<Item = SlotId> {
    const SEAT_BITS: u8 = 16;
    const _: () = assert!(SEAT_BITS as u32 == u16::BITS);
    (0..SEAT_BITS)
        .filter(move |seat| bits & (1 << seat) != 0)
        .filter_map(SlotId::new)
}
