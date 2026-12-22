//! What a participant asks the units of its seat to do.
//!
//! Every unit a seat drives takes orders of its own, and keeps a queue of
//! orders to take up one after another, as Dota's Shift-queue: see
//! [`ClientMsg::Order::queue`](crate::ClientMsg::Order) and the
//! [`contract`](crate::contract).

use core::num::NonZeroU8;

use crate::{
    AbilityListIndex, AbilitySlot, ArtifactIndex, BoundedModifierSpec, CheatDamage,
    CheatExperience, CheatGameTime, CheatGold, CheatHealthPct, CheatHitDamage, CheatHp,
    CheatMadstone, CheatMana, CheatManaPct, CheatNeutralTier, CheatRestoreBp, EnchantmentIndex,
    EntityId, HeroId, ItemId, ItemSlot, LaneCreepKind, MapPos, ModifierTicks, OutOfBoundsError,
    RuneKind, StashSlot, TalentSlot, Ticks, Vec2,
};
use serde::{Deserialize, Serialize};

/// How a unit order interacts with the unit's current action and pending queue.
///
/// In every mode a stunned unit takes the order and carries it out when the stun ends.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum QueueMode {
    /// Execute immediately, interrupting current action/channel and clearing pending queue. An
    /// immediate cast goes off beside the current action instead and leaves the queue be; beside a
    /// channel only a toggle and an immediate cast that ignores channels do.
    #[default]
    Now,
    /// Shift-queue: append behind the unit's current action and pending queue, whatever the order:
    /// a toggle, an immediate cast and a Stop wait their turn too. A unit with neither an action
    /// nor a queue carries it out at once.
    Append,
    /// Keep the current action/channel running and replace the pending queue with this single order,
    /// firing it as soon as the current action finishes with zero latency. A cast leaves the other
    /// immediate casts pending, which go off before it.
    ///
    /// What goes off beside a channel with [`Now`](Self::Now) does so here too. Stop, Hold Position
    /// and a cast that waits for no channel, such as one that goes off through a stun, still end
    /// the action at once.
    ///
    /// A client sends this during a teleport while its player's "Teleports Require Hold/Stop to
    /// Cancel" is on, and [`Now`](Self::Now), which ends the teleport, while it is off.
    ReplaceQueued,
}

/// Where an order is aimed.
///
/// Which variant is legal depends on the ability or item carrying it. A mismatch is
/// rejected with
/// [`RejectReason::WrongTargetKind`](crate::RejectReason::WrongTargetKind).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Target {
    /// At nothing: the order works on the unit itself, or where it stands.
    None,
    /// At a position on the ground. A server keeps it on the map (see the
    /// [`contract`](crate::contract)).
    Pos(Vec2),
    /// At a live entity. Must be visible to the issuing team.
    Unit(EntityId),
    /// Place a vector-targeted spell at `start`, facing toward `end`.
    Vector { start: Vec2, end: Vec2 },
    /// Aim a vector-targeted spell from a visible unit toward `end`.
    VectorUnit { unit: EntityId, end: Vec2 },
}

/// Where a [`Order::Move`] is aimed.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NavTarget {
    /// Cancel the current order and stand still, attacking nothing.
    None,
    /// Walk to a position on the ground.
    Pos(Vec2),
    /// Follow or interact with a visible unit.
    Unit(EntityId),
}

impl NavTarget {
    pub const fn to_target(self) -> Target {
        match self {
            Self::None => Target::None,
            Self::Pos(pos) => Target::Pos(pos),
            Self::Unit(id) => Target::Unit(id),
        }
    }
}

impl From<NavTarget> for Target {
    fn from(value: NavTarget) -> Self {
        value.to_target()
    }
}

impl TryFrom<Target> for NavTarget {
    type Error = OutOfBoundsError;

    fn try_from(value: Target) -> Result<Self, Self::Error> {
        match value {
            Target::None => Ok(Self::None),
            Target::Pos(pos) => Ok(Self::Pos(pos)),
            Target::Unit(id) => Ok(Self::Unit(id)),
            Target::Vector { .. } | Target::VectorUnit { .. } => {
                Err(OutOfBoundsError::new("NavTarget"))
            }
        }
    }
}

/// Where an [`Order::Attack`] is aimed.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AttackTarget {
    /// Stand still and attack anything that comes into range (hold position).
    None,
    /// Attack-move to a position on the ground.
    Pos(Vec2),
    /// Attack a visible unit (or deny an eligible ally / destroy a rune).
    Unit(EntityId),
}

impl AttackTarget {
    pub const fn to_target(self) -> Target {
        match self {
            Self::None => Target::None,
            Self::Pos(pos) => Target::Pos(pos),
            Self::Unit(id) => Target::Unit(id),
        }
    }
}

impl From<AttackTarget> for Target {
    fn from(value: AttackTarget) -> Self {
        value.to_target()
    }
}

impl TryFrom<Target> for AttackTarget {
    type Error = OutOfBoundsError;

    fn try_from(value: Target) -> Result<Self, Self::Error> {
        match value {
            Target::None => Ok(Self::None),
            Target::Pos(pos) => Ok(Self::Pos(pos)),
            Target::Unit(id) => Ok(Self::Unit(id)),
            Target::Vector { .. } | Target::VectorUnit { .. } => {
                Err(OutOfBoundsError::new("AttackTarget"))
            }
        }
    }
}

/// Where an [`Order::Put`] is aimed.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PutTarget {
    /// Drop the item underfoot.
    None,
    /// Drop the item at a position on the ground.
    Pos(Vec2),
    /// Hand the item to a visible allied unit with a bag.
    Unit(EntityId),
}

impl PutTarget {
    pub const fn to_target(self) -> Target {
        match self {
            Self::None => Target::None,
            Self::Pos(pos) => Target::Pos(pos),
            Self::Unit(id) => Target::Unit(id),
        }
    }
}

impl From<PutTarget> for Target {
    fn from(value: PutTarget) -> Self {
        value.to_target()
    }
}

impl TryFrom<Target> for PutTarget {
    type Error = OutOfBoundsError;

    fn try_from(value: Target) -> Result<Self, Self::Error> {
        match value {
            Target::None => Ok(Self::None),
            Target::Pos(pos) => Ok(Self::Pos(pos)),
            Target::Unit(id) => Ok(Self::Unit(id)),
            Target::Vector { .. } | Target::VectorUnit { .. } => {
                Err(OutOfBoundsError::new("PutTarget"))
            }
        }
    }
}

/// Where an [`Order::Take`] is aimed: a visible ground item or rune.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TakeTarget(pub EntityId);

impl TakeTarget {
    pub const fn unit(id: EntityId) -> Self {
        Self(id)
    }

    pub const fn entity(self) -> EntityId {
        self.0
    }

    pub const fn to_target(self) -> Target {
        Target::Unit(self.0)
    }
}

impl From<EntityId> for TakeTarget {
    fn from(value: EntityId) -> Self {
        Self(value)
    }
}

impl From<TakeTarget> for EntityId {
    fn from(value: TakeTarget) -> Self {
        value.0
    }
}

impl From<TakeTarget> for Target {
    fn from(value: TakeTarget) -> Self {
        value.to_target()
    }
}

impl TryFrom<Target> for TakeTarget {
    type Error = OutOfBoundsError;

    fn try_from(value: Target) -> Result<Self, Self::Error> {
        match value {
            Target::Unit(id) => Ok(Self(id)),
            Target::None | Target::Pos(_) | Target::Vector { .. } | Target::VectorUnit { .. } => {
                Err(OutOfBoundsError::new("TakeTarget"))
            }
        }
    }
}

/// A seat-level or team-level command that acts on the seat rather than a single unit body.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SeatOrder {
    /// Activate the side's Glyph of Fortification: its structures take no
    /// damage for seven seconds, its lane creeps for three, and its towers
    /// of tier two and above shoot five more targets with each shot.
    Glyph,
    /// Buy the seat's dead hero back (`DOTA_UNIT_ORDER_BUYBACK`).
    Buyback,
    /// Use the side's Scan radar (`DOTA_UNIT_ORDER_RADAR`) centered at `at`.
    Scan { at: MapPos },
    /// Eject an item from the seat's stash to the ground at its fountain.
    EjectFromStash { slot: StashSlot },
}

/// The longest an applied modifier may be put on for, in ticks.
pub const MAX_MODIFIER_TICKS: u32 = 1_000_000;

/// Whether a tick count is one an applied modifier may run for.
pub const fn modifier_ticks_bounded(ticks: Ticks) -> bool {
    let count = ticks.count();
    count >= 1 && count <= MAX_MODIFIER_TICKS
}

/// A scale at nominal, in basis points.
const NOMINAL_RATE: i32 = 10_000;

/// Bounded stat changes a cheat may put on one unit.
///
/// Scales are in basis points of the nominal 10_000. Several sources add as
/// deltas of the nominal and never compound. Resistances are additive
/// hundredths of a percentage point.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ModifierSpec {
    /// Magic resistance added, in hundredths of a percentage point.
    pub magic_resist: i32,
    /// Share taken off the duration of stuns, fears and slows, in basis
    /// points: 1_000 makes a five-tick stun four ticks long.
    pub status_resist: i32,
    /// Scale on physical damage dealt before mitigation, 10_000 nominal.
    pub physical_damage: i32,
    /// Scale on magical damage dealt before mitigation, 10_000 nominal.
    pub magic_damage: i32,
    /// Scale on pure damage dealt before mitigation, 10_000 nominal.
    pub pure_damage: i32,
    /// Scale on every cooldown set on the unit, 10_000 nominal.
    pub cooldown_rate: i32,
    /// Scale on every mana cost the unit pays, 10_000 nominal.
    pub mana_cost_rate: i32,
    /// Scale on the unit's movement speed, 10_000 nominal.
    pub move_speed: i32,
    /// Scale on the maximum health the unit is raised with, 10_000 nominal.
    pub max_hp: i32,
    /// Scale on the maximum mana the unit is raised with, 10_000 nominal.
    pub max_mana: i32,
    /// Scale on the gold the unit's seat earns, 10_000 nominal.
    pub gold_income: i32,
    /// Attack speed added, flat, either way within [`ModifierSpec::MAX_ATTACK_SPEED`]: an own
    /// cheat that reaches the attack-speed cap, which no 7.42 inventory does.
    pub attack_speed: i32,
}

impl ModifierSpec {
    /// Every field neutral: no stat changes at all.
    pub const NOMINAL: Self = Self {
        magic_resist: 0,
        status_resist: 0,
        physical_damage: NOMINAL_RATE,
        magic_damage: NOMINAL_RATE,
        pure_damage: NOMINAL_RATE,
        cooldown_rate: NOMINAL_RATE,
        mana_cost_rate: NOMINAL_RATE,
        move_speed: NOMINAL_RATE,
        max_hp: NOMINAL_RATE,
        max_mana: NOMINAL_RATE,
        gold_income: NOMINAL_RATE,
        attack_speed: 0,
    };

    /// The widest magic resistance delta accepted, either way.
    pub const MAX_RESIST: i32 = 10_000;
    /// The most status resistance accepted.
    pub const MAX_STATUS_RESIST: i32 = 9_000;
    /// The lowest scale accepted for every scale field.
    pub const MIN_SCALE: i32 = 2_500;
    /// The highest scale accepted for every scale field.
    pub const MAX_SCALE: i32 = 40_000;
    /// The widest attack speed added accepted, either way.
    pub const MAX_ATTACK_SPEED: i32 = 1_000;

    /// Whether every field lies within the accepted bounds.
    pub const fn is_bounded(&self) -> bool {
        self.magic_resist >= -Self::MAX_RESIST
            && self.magic_resist <= Self::MAX_RESIST
            && self.status_resist >= 0
            && self.status_resist <= Self::MAX_STATUS_RESIST
            && bounded_scale(self.physical_damage)
            && bounded_scale(self.magic_damage)
            && bounded_scale(self.pure_damage)
            && bounded_scale(self.cooldown_rate)
            && bounded_scale(self.mana_cost_rate)
            && bounded_scale(self.move_speed)
            && bounded_scale(self.max_hp)
            && bounded_scale(self.max_mana)
            && bounded_scale(self.gold_income)
            && self.attack_speed >= -Self::MAX_ATTACK_SPEED
            && self.attack_speed <= Self::MAX_ATTACK_SPEED
    }

    /// Whether every field is neutral.
    pub const fn is_nominal(&self) -> bool {
        self.magic_resist == 0
            && self.status_resist == 0
            && self.physical_damage == NOMINAL_RATE
            && self.magic_damage == NOMINAL_RATE
            && self.pure_damage == NOMINAL_RATE
            && self.cooldown_rate == NOMINAL_RATE
            && self.mana_cost_rate == NOMINAL_RATE
            && self.move_speed == NOMINAL_RATE
            && self.max_hp == NOMINAL_RATE
            && self.max_mana == NOMINAL_RATE
            && self.gold_income == NOMINAL_RATE
            && self.attack_speed == 0
    }
}

/// Whether one scale field lies within the accepted bounds.
const fn bounded_scale(value: i32) -> bool {
    value >= ModifierSpec::MIN_SCALE && value <= ModifierSpec::MAX_SCALE
}

/// A shortcut round the rules, honoured only in a match started with
/// cheats on. Anywhere else it is rejected with
/// [`RejectReason::NoCheats`](crate::RejectReason::NoCheats).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(try_from = "RawCheat")]
pub enum Cheat {
    /// Gold put into the seat's hand. Negative takes gold away, never
    /// below nothing.
    Gold {
        /// How much.
        amount: CheatGold,
    },
    /// Levels the hero goes up at once, to the cap at most.
    Levels {
        /// How many.
        count: u8,
    },
    /// Health and mana back to full, every cooldown and wait cleared.
    Refresh,
    /// An item put into the hero's bag for nothing, or into the stash when
    /// the bag has no room.
    Item { item: ItemId },
    /// A stat change put on one unit for a time, replacing whatever this
    /// cheat put there before.
    ApplyModifier {
        /// Which unit it lands on. Nothing means the unit the order is for.
        target: Target,
        /// What it changes, bounded at decode and construction.
        spec: BoundedModifierSpec,
        /// Ticks it runs, `1..=MAX_MODIFIER_TICKS`.
        ticks: ModifierTicks,
    },
    /// Takes the stat change this cheat put on one unit away.
    ClearModifiers {
        /// Which unit it is taken off. Nothing means the unit the order is
        /// for.
        target: Target,
    },
    /// Every hero no player drives (one a cheat created) goes up so many
    /// levels, to the cap at most (Dota's `-levelbots`).
    LevelBots {
        /// How many.
        count: u8,
    },
    /// Abilities and items cost no mana and leave no cooldown, for every
    /// unit (Dota's `-wtf`, with a refresh), or do again (`-unwtf`).
    Wtf {
        /// Whether they are free.
        on: bool,
    },
    /// The seat's hero stands up at its fountain at once with full pools,
    /// dead or alive (Dota's `-respawn`).
    Respawn,
    /// A hero created where told, driven by no player: on the seat's side,
    /// or the other (Dota's `-createhero NAME [enemy]`).
    CreateHero {
        hero: HeroId,
        /// On the other side.
        enemy: bool,
        /// Where it stands up: the open ground nearest this spot.
        at: Vec2,
    },
    /// A wave in every lane for both sides now (Dota's `-spawncreeps`).
    SpawnCreeps,
    /// Lane waves and neutral camps spawn on their clocks, or not at all
    /// (Dota's `-enablecreepspawn` / `-disablecreepspawn`).
    CreepSpawning {
        /// Whether they spawn.
        on: bool,
    },
    /// Every neutral camp with nothing in its spawn box fills now (Dota's
    /// `-spawnneutrals`).
    SpawnNeutrals,
    /// Every creep of a kind is taken away, with no bounty and nothing done
    /// on its death (Dota's `-killcreeps`).
    KillCreeps {
        /// Whose.
        which: CreepSide,
    },
    /// The pregame ends now: the game clock jumps to the horn (Dota's
    /// `-startgame`). Nothing once the game has begun.
    StartGame,
    /// Each side sees what either sees (Dota's `-allvision`), or its own
    /// again (`-normalvision`).
    AllVision {
        /// Whether the sides share it.
        on: bool,
    },
    /// The seat's hero takes no damage, dead and back again, until turned
    /// off (Dota's Demo Hero's Invulnerable).
    Invulnerable {
        /// Whether it is.
        on: bool,
    },
    /// The seat's hero moves to the open ground nearest a spot at once
    /// (Dota's `-teleport`).
    Teleport {
        /// Where to.
        at: Vec2,
    },
    /// The seat's hero starts over at its fountain: level one, the starting
    /// gold, nothing carried or stashed (Dota's Demo Hero's Reset Hero).
    ResetHero,
    /// Day breaks or night falls now, the cycle going on from there (Dota's
    /// Demo Hero's night toggle).
    TimeOfDay {
        /// Whether it is night from now on.
        night: bool,
    },
    /// A creep camp's worth of lane creeps of the seat's side, or the
    /// other's, at a spot, marching the nearest lane from there (Dota's
    /// Demo Hero's creeps spawned at a spot).
    CreateCreeps {
        /// On the other side.
        enemy: bool,
        /// Where they stand up.
        at: Vec2,
    },
    /// A rune of a kind appears at the map's rune spot nearest a spot, as a
    /// rune of the schedule does (Dota's `dota_spawn_rune`). Refused with
    /// [`RejectReason::BadCheat`](crate::RejectReason::BadCheat) on a map
    /// without rune spots and for a kind the match's rules leave out.
    SpawnRune {
        /// Which rune.
        kind: RuneKind,
        /// The spot the nearest rune spot is found from.
        at: Vec2,
    },
    /// The seat's hero dies by its own hand, as any death by one's own side
    /// (Dota's `-suicide`). Nothing while it lies dead already.
    Suicide,
    /// The seat's buyback cooldown ends now (Dota's `-resetbuyback`). The
    /// respawn time a buyback owes on the next death stays owed.
    ResetBuyback,
    /// A simulator extension: sets the addressed unit's pools to percentages of their current maxima.
    /// Health is 1..=100 and mana is 0..=100, so this never kills a unit.
    SetPools {
        health: CheatHealthPct,
        mana: CheatManaPct,
    },
    /// A simulator extension: unattributed damage before mitigation, through the normal
    /// damage pipeline. Amount is 1..=1000; nothing aimed means the addressed unit.
    Damage {
        target: Target,
        amount: CheatDamage,
        kind: crate::DamageKind,
    },
    /// A simulator extension: applies the existing spell-immunity predicate for a bounded
    /// duration, through a timed modifier. Nothing aimed means the addressed unit.
    SpellImmunity {
        target: Target,
        ticks: ModifierTicks,
    },
    /// The hero the order is for, which a cheat created, leaves the match with its seat and
    /// everything its seat drives (Dota's Hero Demo's Remove). Shared demo units are removed
    /// directly, without a seat. Refused with
    /// [`RejectReason::BadCheat`](crate::RejectReason::BadCheat) for a hero no cheat created.
    RemoveHero,
    /// Every ability of the hero the order is for goes up as far as its level and its points
    /// allow (the learning of Dota's Hero Demo's Level Max).
    MaxAbilities,
    /// A simulator extension: every ability point the hero the order is for spent, and every
    /// talent it took, comes back to be spent again; its level stays.
    UnlearnAbilities,
    /// A simulator extension: stuns a living unit for a bounded number of ticks,
    /// regardless of its immunities and status resistance.
    /// Nothing aimed means the addressed unit.
    Stun {
        target: Target,
        ticks: ModifierTicks,
    },
    /// A simulator extension: bounded control through the ordinary modifier machinery.
    Control {
        target: Target,
        control: crate::ControlKind,
        ticks: ModifierTicks,
    },
    /// A simulator extension: experience put into the hero the order is for, as a kill near it
    /// grants it, its levels rising with it. Amount is `1..=MAX_CHEAT_EXPERIENCE`.
    Experience { amount: CheatExperience },
    /// A simulator extension: the hero the order is for mends shares of its maximum health and
    /// mana, in basis points of each, evenly over `ticks` (`1..=MAX_MODIFIER_TICKS`), as a
    /// drink mends it, but no blow puts it out. At most 10_000 each, at least one above zero.
    Restore {
        health_bp: CheatRestoreBp,
        mana_bp: CheatRestoreBp,
        ticks: ModifierTicks,
    },
    /// A simulator extension: the aimed unit falls at once, felled by the seat's hero through
    /// whatever shields it (a building's protection, invulnerability), as if its last health were
    /// taken: a structure falls by the match's rules, and an Ancient ends the match. Nothing aimed
    /// means the addressed unit.
    Destroy { target: Target },
    /// A simulator extension: the ability on button `slot` of the bar the hero shows (numbered
    /// as for [`Order::Learn`]) goes up one level, without a point or the hero level its next
    /// level waits for, to its last level at most. It lets a tester set up an enemy hero's
    /// abilities by hand.
    LearnAbility { slot: AbilityListIndex },
    /// A simulator extension: grants Madstone to the hero's seat (`1..=MAX_CHEAT_MADSTONE`).
    Madstone { amount: CheatMadstone },
    /// A simulator extension: advances the game clock to `seconds` past the horn
    /// (`0..=MAX_CHEAT_GAME_TIME_SECS`), never moving it backwards.
    SetGameTime { seconds: CheatGameTime },
    /// Dota's Hero Demo's Scepter and Shard buttons: the hero the order is for takes the
    /// upgrade (the Scepter's Blessing when `scepter`, else the Shard) if it has not got it,
    /// and gives it up if it has.
    ToggleUpgrade { scepter: bool },
    /// Dota's Hero Demo's Refresh: the hero the order is for gets its spells and items ready
    /// (`spells`) and its health and mana full (`health`). At least one is asked.
    RefreshHero { spells: bool, health: bool },
    /// Hero Demo's two mid tier-one towers are shown and active, or hidden.
    DemoTowers { on: bool },
    /// Hero Demo's selected unit changes side. A hero's player gains 99,999 gold.
    DemoSwapTeam,
    /// A shared target dummy at the player's hero, on the demo's third team.
    DemoDummy,
    /// Replace the player's hero with the picked hero's default kit.
    DemoChangeHero { hero: HeroId },
    /// Hero Demo's wave switch: enabling spawns now; disabling removes uncontrolled creeps.
    DemoCreeps { on: bool },
    /// A rune 200 units ahead of the player's hero, separated from other runes.
    DemoRune { kind: RuneKind },
    /// One shared creep on the demo's third team at the player's hero.
    DemoSpawnUnit { unit: DemoUnit },
    /// A simulator extension: sets a living unit's health (`1..=max_hp`) and/or mana
    /// (`0..=max_mana`) directly without dealing damage or triggering damage-reactive effects.
    SetVitals {
        target: Target,
        hp: Option<CheatHp>,
        mana: Option<CheatMana>,
    },
    /// A simulator extension: turns a living unit to face `toward` immediately.
    SetFacing { target: Target, toward: Vec2 },
    /// A simulator extension: runs a basic or strong dispel on a living unit's debuffs
    /// (`buffs = false`) or buffs (`buffs = true`) without spawning helper units.
    Dispel {
        target: Target,
        strong: bool,
        buffs: bool,
    },
    /// A simulator extension: equips a validated neutral artifact (and optional enchantment)
    /// directly in the hero's neutral slot at `tier`, optionally activating Dormant Curio potency.
    EquipNeutral {
        tier: CheatNeutralTier,
        artifact: ItemId,
        enchantment: Option<ItemId>,
        curio_boost: bool,
    },
    /// A simulator extension: applies bounded damage (`1..=MAX_CHEAT_HIT_DAMAGE`) through the
    /// normal damage pipeline, optionally attributed to the issuing unit for kill credit/assists.
    Hit {
        target: Target,
        amount: CheatHitDamage,
        kind: crate::DamageKind,
        attributed: bool,
    },
    /// A simulator extension: spawns a validated lane creep or neutral directly on `team` at `at`.
    SpawnUnit {
        unit: DemoUnit,
        team: crate::Team,
        at: Vec2,
    },
    /// A simulator extension: plants a temporary Iron-Branch-style tree at `at` without hero
    /// displacement or inventory slots.
    PlantTree { at: Vec2 },
    /// A simulator extension: adjusts the hero seat's reliable gold directly, clamped within the
    /// seat's purse bounds.
    ReliableGold { amount: CheatGold },
}

#[derive(Deserialize)]
#[serde(rename = "Cheat")]
enum RawCheat {
    Gold {
        amount: CheatGold,
    },
    Levels {
        count: u8,
    },
    Refresh,
    Item {
        item: ItemId,
    },
    ApplyModifier {
        target: Target,
        spec: BoundedModifierSpec,
        ticks: ModifierTicks,
    },
    ClearModifiers {
        target: Target,
    },
    LevelBots {
        count: u8,
    },
    Wtf {
        on: bool,
    },
    Respawn,
    CreateHero {
        hero: HeroId,
        enemy: bool,
        at: Vec2,
    },
    SpawnCreeps,
    CreepSpawning {
        on: bool,
    },
    SpawnNeutrals,
    KillCreeps {
        which: CreepSide,
    },
    StartGame,
    AllVision {
        on: bool,
    },
    Invulnerable {
        on: bool,
    },
    Teleport {
        at: Vec2,
    },
    ResetHero,
    TimeOfDay {
        night: bool,
    },
    CreateCreeps {
        enemy: bool,
        at: Vec2,
    },
    SpawnRune {
        kind: RuneKind,
        at: Vec2,
    },
    Suicide,
    ResetBuyback,
    SetPools {
        health: CheatHealthPct,
        mana: CheatManaPct,
    },
    Damage {
        target: Target,
        amount: CheatDamage,
        kind: crate::DamageKind,
    },
    SpellImmunity {
        target: Target,
        ticks: ModifierTicks,
    },
    RemoveHero,
    MaxAbilities,
    UnlearnAbilities,
    Stun {
        target: Target,
        ticks: ModifierTicks,
    },
    Control {
        target: Target,
        control: crate::ControlKind,
        ticks: ModifierTicks,
    },
    Experience {
        amount: CheatExperience,
    },
    Restore {
        health_bp: CheatRestoreBp,
        mana_bp: CheatRestoreBp,
        ticks: ModifierTicks,
    },
    Destroy {
        target: Target,
    },
    LearnAbility {
        slot: AbilityListIndex,
    },
    Madstone {
        amount: CheatMadstone,
    },
    SetGameTime {
        seconds: CheatGameTime,
    },
    ToggleUpgrade {
        scepter: bool,
    },
    RefreshHero {
        spells: bool,
        health: bool,
    },
    DemoTowers {
        on: bool,
    },
    DemoSwapTeam,
    DemoDummy,
    DemoChangeHero {
        hero: HeroId,
    },
    DemoCreeps {
        on: bool,
    },
    DemoRune {
        kind: RuneKind,
    },
    DemoSpawnUnit {
        unit: DemoUnit,
    },
    SetVitals {
        target: Target,
        hp: Option<CheatHp>,
        mana: Option<CheatMana>,
    },
    SetFacing {
        target: Target,
        toward: Vec2,
    },
    Dispel {
        target: Target,
        strong: bool,
        buffs: bool,
    },
    EquipNeutral {
        tier: CheatNeutralTier,
        artifact: ItemId,
        enchantment: Option<ItemId>,
        curio_boost: bool,
    },
    Hit {
        target: Target,
        amount: CheatHitDamage,
        kind: crate::DamageKind,
        attributed: bool,
    },
    SpawnUnit {
        unit: DemoUnit,
        team: crate::Team,
        at: Vec2,
    },
    PlantTree {
        at: Vec2,
    },
    ReliableGold {
        amount: CheatGold,
    },
}

impl TryFrom<RawCheat> for Cheat {
    type Error = &'static str;

    fn try_from(raw: RawCheat) -> Result<Self, Self::Error> {
        Ok(match raw {
            RawCheat::Gold { amount } => Self::Gold { amount },
            RawCheat::Levels { count } => Self::Levels { count },
            RawCheat::Refresh => Self::Refresh,
            RawCheat::Item { item } => Self::Item { item },
            RawCheat::ApplyModifier {
                target,
                spec,
                ticks,
            } => Self::ApplyModifier {
                target,
                spec,
                ticks,
            },
            RawCheat::ClearModifiers { target } => Self::ClearModifiers { target },
            RawCheat::LevelBots { count } => Self::LevelBots { count },
            RawCheat::Wtf { on } => Self::Wtf { on },
            RawCheat::Respawn => Self::Respawn,
            RawCheat::CreateHero { hero, enemy, at } => Self::CreateHero { hero, enemy, at },
            RawCheat::SpawnCreeps => Self::SpawnCreeps,
            RawCheat::CreepSpawning { on } => Self::CreepSpawning { on },
            RawCheat::SpawnNeutrals => Self::SpawnNeutrals,
            RawCheat::KillCreeps { which } => Self::KillCreeps { which },
            RawCheat::StartGame => Self::StartGame,
            RawCheat::AllVision { on } => Self::AllVision { on },
            RawCheat::Invulnerable { on } => Self::Invulnerable { on },
            RawCheat::Teleport { at } => Self::Teleport { at },
            RawCheat::ResetHero => Self::ResetHero,
            RawCheat::TimeOfDay { night } => Self::TimeOfDay { night },
            RawCheat::CreateCreeps { enemy, at } => Self::CreateCreeps { enemy, at },
            RawCheat::SpawnRune { kind, at } => Self::SpawnRune { kind, at },
            RawCheat::Suicide => Self::Suicide,
            RawCheat::ResetBuyback => Self::ResetBuyback,
            RawCheat::SetPools { health, mana } => Self::SetPools { health, mana },
            RawCheat::Damage {
                target,
                amount,
                kind,
            } => Self::Damage {
                target,
                amount,
                kind,
            },
            RawCheat::SpellImmunity { target, ticks } => Self::SpellImmunity { target, ticks },
            RawCheat::RemoveHero => Self::RemoveHero,
            RawCheat::MaxAbilities => Self::MaxAbilities,
            RawCheat::UnlearnAbilities => Self::UnlearnAbilities,
            RawCheat::Stun { target, ticks } => Self::Stun { target, ticks },
            RawCheat::Control {
                target,
                control,
                ticks,
            } => Self::Control {
                target,
                control,
                ticks,
            },
            RawCheat::Experience { amount } => Self::Experience { amount },
            RawCheat::Restore {
                health_bp,
                mana_bp,
                ticks,
            } => {
                if health_bp.get() == 0 && mana_bp.get() == 0 {
                    return Err("Cheat::Restore requires non-zero health_bp or mana_bp");
                }
                Self::Restore {
                    health_bp,
                    mana_bp,
                    ticks,
                }
            }
            RawCheat::Destroy { target } => Self::Destroy { target },
            RawCheat::LearnAbility { slot } => Self::LearnAbility { slot },
            RawCheat::Madstone { amount } => Self::Madstone { amount },
            RawCheat::SetGameTime { seconds } => Self::SetGameTime { seconds },
            RawCheat::ToggleUpgrade { scepter } => Self::ToggleUpgrade { scepter },
            RawCheat::RefreshHero { spells, health } => {
                if !spells && !health {
                    return Err("Cheat::RefreshHero requires spells or health");
                }
                Self::RefreshHero { spells, health }
            }
            RawCheat::DemoTowers { on } => Self::DemoTowers { on },
            RawCheat::DemoSwapTeam => Self::DemoSwapTeam,
            RawCheat::DemoDummy => Self::DemoDummy,
            RawCheat::DemoChangeHero { hero } => Self::DemoChangeHero { hero },
            RawCheat::DemoCreeps { on } => Self::DemoCreeps { on },
            RawCheat::DemoRune { kind } => Self::DemoRune { kind },
            RawCheat::DemoSpawnUnit { unit } => Self::DemoSpawnUnit { unit },
            RawCheat::SetVitals { target, hp, mana } => {
                if hp.is_none() && mana.is_none() {
                    return Err("Cheat::SetVitals requires hp or mana");
                }
                Self::SetVitals { target, hp, mana }
            }
            RawCheat::SetFacing { target, toward } => Self::SetFacing { target, toward },
            RawCheat::Dispel {
                target,
                strong,
                buffs,
            } => Self::Dispel {
                target,
                strong,
                buffs,
            },
            RawCheat::EquipNeutral {
                tier,
                artifact,
                enchantment,
                curio_boost,
            } => Self::EquipNeutral {
                tier,
                artifact,
                enchantment,
                curio_boost,
            },
            RawCheat::Hit {
                target,
                amount,
                kind,
                attributed,
            } => Self::Hit {
                target,
                amount,
                kind,
                attributed,
            },
            RawCheat::SpawnUnit { unit, team, at } => Self::SpawnUnit { unit, team, at },
            RawCheat::PlantTree { at } => Self::PlantTree { at },
            RawCheat::ReliableGold { amount } => Self::ReliableGold { amount },
        })
    }
}

/// Single units offered by Hero Demo's spawning flyout.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DemoUnit {
    LaneCreep {
        kind: LaneCreepKind,
        tier: crate::CreepTier,
    },
    Neutral {
        id: crate::NeutralId,
    },
}

/// The most experience one [`Cheat::Experience`] puts into a hero: more than every level holds.
pub const MAX_CHEAT_EXPERIENCE: u32 = 1_000_000;
/// The most Madstone one [`Cheat::Madstone`] grants at once.
pub const MAX_CHEAT_MADSTONE: u16 = 1_000;
/// The latest game time [`Cheat::SetGameTime`] may jump to, in seconds past the horn (2 hours).
pub const MAX_CHEAT_GAME_TIME_SECS: u32 = 7_200;
/// The highest health or mana value accepted by [`Cheat::SetVitals`].
pub const MAX_CHEAT_VITALS: i32 = 1_000_000;
/// The highest damage amount accepted by [`Cheat::Hit`].
pub const MAX_CHEAT_HIT_DAMAGE: u32 = 100_000;

/// Whose creeps a [`Cheat::KillCreeps`] takes away.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CreepSide {
    Radiant,
    Dire,
    Neutral,
    All,
}

/// A single instruction to one unit a seat drives.
///
/// A target the issuing team cannot currently see is rejected with
/// [`RejectReason::UnknownTarget`](crate::RejectReason::UnknownTarget).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Order {
    /// Go somewhere, ignoring enemies on the way.
    ///
    /// Aimed at nothing it cancels the current order and stands still,
    /// attacking nothing. Aimed at a position it walks there. Aimed at a unit
    /// it follows that unit.
    Move {
        /// Where to go: nothing to stand still, a position to walk to, a
        /// unit to follow.
        target: NavTarget,
    },
    /// Fight whatever the order is aimed at.
    ///
    /// Aimed at nothing it stands still, but attacks anything that comes into
    /// range. Aimed at a position it walks there, stopping to attack enemies
    /// encountered on the way. Aimed at a unit it attacks that unit, following
    /// it if it moves out of range; against a friendly unit this is a follow,
    /// turning into a deny once the unit is low enough to allow one.
    ///
    /// A hero's attack order at an enemy hero draws nearby enemy creeps and
    /// towers onto the hero; one at a friendly unit calls them off.
    Attack {
        /// What to fight: nothing to hold position, a position to
        /// attack-move to, a unit to attack.
        target: AttackTarget,
    },
    /// Cast one of the unit's abilities. A hero's cast at an enemy hero draws
    /// creeps and towers as an attack order does.
    Cast {
        /// Which ability slot to cast.
        slot: AbilitySlot,
        /// What the ability is aimed at.
        target: Target,
    },
    /// Activate an item in the inventory. Backpack and stash items cannot be
    /// used.
    Use {
        /// Which inventory slot holds the item.
        slot: ItemSlot,
        /// What the item is aimed at.
        target: Target,
    },
    /// Lay an item out of the bag: on the ground, or into an ally's hands.
    ///
    /// Aimed at a position it lands there, aimed at nothing it lands
    /// underfoot, and aimed at an allied unit with a bag it goes into that
    /// bag's first free slot. The unit walks into reach first when it has to.
    Put {
        /// Which bag slot gives the item up. Stash slots take no part.
        slot: ItemSlot,
        /// Where the item goes.
        target: PutTarget,
    },
    /// Take an item or rune lying on the ground into the first free bag slot.
    ///
    /// The unit walks over to it first when it has to. Any unit with a bag may
    /// take any ground item, whoever dropped it.
    ///
    /// It is also the only way a rune is taken: a real hero (not a courier, a summon or an
    /// illusion) walks to within 150 units of the rune and takes it at once. Standing or walking
    /// near a rune takes nothing; an attack order at a rune destroys it instead.
    Take {
        /// The ground item or rune to take.
        target: TakeTarget,
    },
    /// Buy an item, with any of its parts not already held. It goes into the
    /// hero's bag at either base shop or during normal respawn when there
    /// is room, into the stash otherwise. Secret parts need physical shop
    /// access. What the hero carries counts towards a recipe.
    Buy {
        /// What to buy.
        item: ItemId,
    },
    /// Sell an item for part of its cost.
    ///
    /// The stash sells from anywhere. A bag away from the shop marks the stack
    /// for sale instead, and a second order on the same slot unmarks it; a
    /// marked stack is sold once it reaches the shop. While the hero lies
    /// dead only what was bought since it fell sells; the dedicated scroll
    /// slot still requires shop range. Anything else is refused with
    /// [`RejectReason::HeroDead`](crate::RejectReason::HeroDead).
    Sell {
        /// Which slot to empty.
        slot: ItemSlot,
    },
    /// Move an item between two slots, swapping whatever is in the way.
    ///
    /// Stash slots take part at either base shop or during normal respawn.
    Swap {
        /// The slot being moved from.
        from: ItemSlot,
        /// The slot being moved to.
        to: ItemSlot,
    },
    /// Spend a skill point on an ability.
    Learn {
        /// Which ability slot to level.
        slot: AbilitySlot,
    },
    /// Take a talent of the hero's tree. Talents spend no skill point: each
    /// opening level brings a talent point of its own. Interrupts nothing
    /// the body is doing.
    ///
    /// A tier opens at its hero level and takes one of its two talents; the
    /// other opens at levels 27 to 30, a tier a level. A talent is never
    /// unlearned. Refused with
    /// [`RejectReason::CannotLearn`](crate::RejectReason::CannotLearn)
    /// otherwise.
    LearnTalent { talent: TalentSlot },
    /// Spend a skill point on the Attribute Bonus of a hero with a talent
    /// tree: two of every attribute a level, seven levels, level `k` from
    /// hero level `2k`. A level up whose point no ability could take puts
    /// it there by itself. Interrupts nothing the body is doing. Refused
    /// with [`RejectReason::CannotLearn`](crate::RejectReason::CannotLearn)
    /// otherwise.
    LearnAttributeBonus,
    /// Switch which kind of ward a Ward Dispenser plants next, an Observer
    /// Ward or a Sentry Ward: Dota's double tap on the item. It costs no
    /// charge and starts no wait, and interrupts nothing the body is doing.
    /// Refused with [`RejectReason::EmptySlot`](crate::RejectReason::EmptySlot)
    /// for a slot holding nothing and
    /// [`RejectReason::NotCastable`](crate::RejectReason::NotCastable) for one
    /// holding anything but a Ward Dispenser.
    SwitchWard {
        /// The bag slot holding the dispenser.
        slot: ItemSlot,
    },
    /// Walk in a direction without pathfinding: Dota's
    /// `DOTA_UNIT_ORDER_MOVE_TO_DIRECTION`, what its Directional Move key
    /// sends. The unit walks the straight line from where it stands now
    /// through `toward` and keeps going along it, round nothing: ground or a
    /// body in the way stops it there, and it goes on until another order
    /// replaces this one. `toward` is a spot, the cursor's, kept on the map
    /// and read only for its bearing from the unit; one the unit stands on
    /// has no bearing, and the unit stands still.
    MoveDirection {
        /// A spot on the line to walk along, other than the unit's own.
        toward: Vec2,
    },
    /// Take a combined item apart into the parts it was built from, its
    /// recipe among them, each of which is then locked against combining
    /// again (see [`SetCombineLock`](Order::SetCombineLock)): Dota's
    /// `DOTA_UNIT_ORDER_DISASSEMBLE_ITEM`. The parts go where the item was,
    /// and what does not fit lands on the ground at the unit. Needs no body
    /// and interrupts nothing the body is doing. Refused with
    /// [`RejectReason::NotDisassemblable`](crate::RejectReason::NotDisassemblable)
    /// for an item that cannot be taken apart now: the rules are
    /// `dotaoss_core::disassembly`'s.
    Disassemble {
        /// The slot holding the item. A stash slot takes part only while the
        /// unit stands in its home shop area (or the hero lies dead).
        slot: ItemSlot,
    },
    /// Lock an item against combining, or unlock it: Dota's
    /// `DOTA_UNIT_ORDER_SET_ITEM_COMBINE_LOCK`, the right click menu's Lock
    /// Combining. A locked item is not taken as a part of any build, in
    /// the assembly of a bag, the stash or the courier or in the count of a
    /// purchase; it sells and moves as ever. Setting the state it is in is
    /// no change. Needs no body and interrupts nothing the body is doing.
    /// Refused with
    /// [`RejectReason::CannotLockCombining`](crate::RejectReason::CannotLockCombining)
    /// for an item that is part of no recipe.
    SetCombineLock {
        /// The slot holding the item.
        slot: ItemSlot,
        /// Whether it is to be locked.
        locked: bool,
    },
    /// Craft a neutral item from the seat's current offer, choosing `artifact` and `enchantment`
    /// by zero-based index. Spends the current tier's Madstone cost (including any recraft
    /// increment) and replaces whatever sits in the hero's neutral slot.
    CraftNeutral {
        /// Zero-based index into the current offer's artifact options.
        artifact: ArtifactIndex,
        /// Zero-based index into the current offer's enchantment options.
        enchantment: EnchantmentIndex,
    },
    /// Toggle autocast or alt-cast state on an ability slot (`DOTA_UNIT_ORDER_CAST_TOGGLE_AUTO`).
    /// Interrupts nothing the body is doing.
    ToggleAuto {
        /// Which ability slot to toggle.
        slot: AbilitySlot,
    },
    /// Consume Eldwurm's Edda to permanently enhance one basic ability.
    ConsumeEdda {
        /// Which basic ability slot to enhance.
        slot: AbilitySlot,
    },
    /// Patrol between the unit's current position and `to` (`DOTA_UNIT_ORDER_PATROL`),
    /// engaging enemies along the way.
    Patrol {
        /// Destination waypoint to patrol to and from.
        to: Vec2,
    },
    /// Chooses the numbered option of an Aghanim's upgrade the hero holds, as the hero's upgrade
    /// panel does. The hero plays that option and no other of the upgrade for good, and the
    /// upgrade does nothing for it until it chooses.
    ChooseUpgrade {
        /// The upgrade the option belongs to.
        upgrade: UpgradeKind,
        /// The option, counted from 1.
        option: NonZeroU8,
    },
}

/// An Aghanim's upgrade that offers numbered options to choose from.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UpgradeKind {
    Scepter,
    Shard,
}

fn visit_target_spots(target: &mut Target, visit: &mut dyn FnMut(&mut Vec2)) {
    match target {
        Target::Pos(spot) => visit(spot),
        Target::Vector { start, end } => {
            visit(start);
            visit(end);
        }
        Target::VectorUnit { end, .. } => visit(end),
        Target::None | Target::Unit(_) => {}
    }
}

fn visit_target_ids(target: &mut Target, visit: &mut dyn FnMut(&mut EntityId)) {
    if let Target::Unit(id) | Target::VectorUnit { unit: id, .. } = target {
        visit(id);
    }
}

impl Cheat {
    /// Calls `visit` on every map position carried by the cheat.
    pub fn visit_spots(&mut self, visit: &mut dyn FnMut(&mut Vec2)) {
        match self {
            Cheat::ApplyModifier { target, .. }
            | Cheat::ClearModifiers { target }
            | Cheat::Damage { target, .. }
            | Cheat::SpellImmunity { target, .. }
            | Cheat::Stun { target, .. }
            | Cheat::Control { target, .. }
            | Cheat::Destroy { target }
            | Cheat::SetVitals { target, .. }
            | Cheat::Dispel { target, .. }
            | Cheat::Hit { target, .. } => visit_target_spots(target, visit),
            Cheat::SetFacing { target, toward } => {
                visit(toward);
                visit_target_spots(target, visit);
            }
            Cheat::CreateHero { at: spot, .. }
            | Cheat::Teleport { at: spot }
            | Cheat::CreateCreeps { at: spot, .. }
            | Cheat::SpawnRune { at: spot, .. }
            | Cheat::SpawnUnit { at: spot, .. }
            | Cheat::PlantTree { at: spot } => visit(spot),
            Cheat::Gold { .. }
            | Cheat::Levels { .. }
            | Cheat::Refresh
            | Cheat::Item { .. }
            | Cheat::LevelBots { .. }
            | Cheat::Wtf { .. }
            | Cheat::Respawn
            | Cheat::SpawnCreeps
            | Cheat::CreepSpawning { .. }
            | Cheat::SpawnNeutrals
            | Cheat::KillCreeps { .. }
            | Cheat::StartGame
            | Cheat::AllVision { .. }
            | Cheat::Invulnerable { .. }
            | Cheat::ResetHero
            | Cheat::TimeOfDay { .. }
            | Cheat::Suicide
            | Cheat::ResetBuyback
            | Cheat::SetPools { .. }
            | Cheat::RemoveHero
            | Cheat::MaxAbilities
            | Cheat::UnlearnAbilities
            | Cheat::Experience { .. }
            | Cheat::LearnAbility { .. }
            | Cheat::Restore { .. }
            | Cheat::Madstone { .. }
            | Cheat::SetGameTime { .. }
            | Cheat::ToggleUpgrade { .. }
            | Cheat::RefreshHero { .. }
            | Cheat::DemoTowers { .. }
            | Cheat::DemoSwapTeam
            | Cheat::DemoDummy
            | Cheat::DemoChangeHero { .. }
            | Cheat::DemoCreeps { .. }
            | Cheat::DemoRune { .. }
            | Cheat::DemoSpawnUnit { .. }
            | Cheat::EquipNeutral { .. }
            | Cheat::ReliableGold { .. } => {}
        }
    }

    /// Calls `visit` on the entity handle the cheat names, if it names one.
    pub fn visit_ids(&mut self, visit: &mut dyn FnMut(&mut EntityId)) {
        match self {
            Cheat::ApplyModifier { target, .. }
            | Cheat::ClearModifiers { target }
            | Cheat::Damage { target, .. }
            | Cheat::SpellImmunity { target, .. }
            | Cheat::Stun { target, .. }
            | Cheat::Control { target, .. }
            | Cheat::Destroy { target }
            | Cheat::SetVitals { target, .. }
            | Cheat::SetFacing { target, .. }
            | Cheat::Dispel { target, .. }
            | Cheat::Hit { target, .. } => visit_target_ids(target, visit),
            Cheat::Gold { .. }
            | Cheat::Levels { .. }
            | Cheat::Refresh
            | Cheat::Item { .. }
            | Cheat::LevelBots { .. }
            | Cheat::Wtf { .. }
            | Cheat::Respawn
            | Cheat::CreateHero { .. }
            | Cheat::SpawnCreeps
            | Cheat::CreepSpawning { .. }
            | Cheat::SpawnNeutrals
            | Cheat::KillCreeps { .. }
            | Cheat::StartGame
            | Cheat::AllVision { .. }
            | Cheat::Invulnerable { .. }
            | Cheat::Teleport { .. }
            | Cheat::ResetHero
            | Cheat::TimeOfDay { .. }
            | Cheat::CreateCreeps { .. }
            | Cheat::SpawnRune { .. }
            | Cheat::Suicide
            | Cheat::ResetBuyback
            | Cheat::SetPools { .. }
            | Cheat::RemoveHero
            | Cheat::MaxAbilities
            | Cheat::UnlearnAbilities
            | Cheat::Experience { .. }
            | Cheat::LearnAbility { .. }
            | Cheat::Restore { .. }
            | Cheat::Madstone { .. }
            | Cheat::SetGameTime { .. }
            | Cheat::ToggleUpgrade { .. }
            | Cheat::RefreshHero { .. }
            | Cheat::DemoTowers { .. }
            | Cheat::DemoSwapTeam
            | Cheat::DemoDummy
            | Cheat::DemoChangeHero { .. }
            | Cheat::DemoCreeps { .. }
            | Cheat::DemoRune { .. }
            | Cheat::DemoSpawnUnit { .. }
            | Cheat::EquipNeutral { .. }
            | Cheat::SpawnUnit { .. }
            | Cheat::PlantTree { .. }
            | Cheat::ReliableGold { .. } => {}
        }
    }
}

impl Order {
    /// Calls `visit` on every spot of the map the order names: the ground a
    /// target points at, or the line a direction move or patrol follows.
    pub fn visit_spots(&mut self, visit: &mut dyn FnMut(&mut Vec2)) {
        match self {
            Order::Move {
                target: NavTarget::Pos(spot),
            }
            | Order::Attack {
                target: AttackTarget::Pos(spot),
            }
            | Order::Put {
                target: PutTarget::Pos(spot),
                ..
            }
            | Order::MoveDirection { toward: spot }
            | Order::Patrol { to: spot } => visit(spot),
            Order::Cast { target, .. } | Order::Use { target, .. } => {
                visit_target_spots(target, visit);
            }
            Order::Move {
                target: NavTarget::None | NavTarget::Unit(_),
            }
            | Order::Attack {
                target: AttackTarget::None | AttackTarget::Unit(_),
            }
            | Order::Put {
                target: PutTarget::None | PutTarget::Unit(_),
                ..
            }
            | Order::Take { .. }
            | Order::Buy { .. }
            | Order::Sell { .. }
            | Order::ChooseUpgrade { .. }
            | Order::Swap { .. }
            | Order::Learn { .. }
            | Order::LearnTalent { .. }
            | Order::LearnAttributeBonus
            | Order::SwitchWard { .. }
            | Order::Disassemble { .. }
            | Order::SetCombineLock { .. }
            | Order::CraftNeutral { .. }
            | Order::ToggleAuto { .. }
            | Order::ConsumeEdda { .. } => {}
        }
    }

    /// Calls `visit` on the entity handle the order names, if it names one:
    /// the one walk that puts a side's names into an order, and takes them
    /// out again.
    pub fn visit_ids(&mut self, visit: &mut dyn FnMut(&mut EntityId)) {
        match self {
            Order::Move {
                target: NavTarget::Unit(id),
            }
            | Order::Attack {
                target: AttackTarget::Unit(id),
            }
            | Order::Put {
                target: PutTarget::Unit(id),
                ..
            }
            | Order::Take {
                target: TakeTarget(id),
            } => visit(id),
            Order::Cast { target, .. } | Order::Use { target, .. } => {
                visit_target_ids(target, visit);
            }
            Order::Move {
                target: NavTarget::None | NavTarget::Pos(_),
            }
            | Order::Attack {
                target: AttackTarget::None | AttackTarget::Pos(_),
            }
            | Order::Put {
                target: PutTarget::None | PutTarget::Pos(_),
                ..
            }
            | Order::Buy { .. }
            | Order::Sell { .. }
            | Order::ChooseUpgrade { .. }
            | Order::Swap { .. }
            | Order::Learn { .. }
            | Order::LearnTalent { .. }
            | Order::LearnAttributeBonus
            | Order::SwitchWard { .. }
            | Order::MoveDirection { .. }
            | Order::Disassemble { .. }
            | Order::SetCombineLock { .. }
            | Order::CraftNeutral { .. }
            | Order::ToggleAuto { .. }
            | Order::ConsumeEdda { .. }
            | Order::Patrol { .. } => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modifier_spec_is_nominal_checks_all_twelve_fields() {
        assert!(ModifierSpec::NOMINAL.is_nominal());

        let cases: [(&str, ModifierSpec); 13] = [
            (
                "magic_resist",
                ModifierSpec {
                    magic_resist: 100,
                    ..ModifierSpec::NOMINAL
                },
            ),
            (
                "status_resist",
                ModifierSpec {
                    status_resist: 100,
                    ..ModifierSpec::NOMINAL
                },
            ),
            (
                "physical_damage",
                ModifierSpec {
                    physical_damage: NOMINAL_RATE + 100,
                    ..ModifierSpec::NOMINAL
                },
            ),
            (
                "magic_damage",
                ModifierSpec {
                    magic_damage: NOMINAL_RATE + 100,
                    ..ModifierSpec::NOMINAL
                },
            ),
            (
                "pure_damage",
                ModifierSpec {
                    pure_damage: NOMINAL_RATE + 100,
                    ..ModifierSpec::NOMINAL
                },
            ),
            (
                "cooldown_rate",
                ModifierSpec {
                    cooldown_rate: NOMINAL_RATE - 100,
                    ..ModifierSpec::NOMINAL
                },
            ),
            (
                "mana_cost_rate",
                ModifierSpec {
                    mana_cost_rate: NOMINAL_RATE - 100,
                    ..ModifierSpec::NOMINAL
                },
            ),
            (
                "move_speed",
                ModifierSpec {
                    move_speed: NOMINAL_RATE + 100,
                    ..ModifierSpec::NOMINAL
                },
            ),
            (
                "max_hp",
                ModifierSpec {
                    max_hp: NOMINAL_RATE + 100,
                    ..ModifierSpec::NOMINAL
                },
            ),
            (
                "max_mana",
                ModifierSpec {
                    max_mana: NOMINAL_RATE + 100,
                    ..ModifierSpec::NOMINAL
                },
            ),
            (
                "gold_income",
                ModifierSpec {
                    gold_income: NOMINAL_RATE + 100,
                    ..ModifierSpec::NOMINAL
                },
            ),
            (
                "attack_speed_positive",
                ModifierSpec {
                    attack_speed: 50,
                    ..ModifierSpec::NOMINAL
                },
            ),
            (
                "attack_speed_negative",
                ModifierSpec {
                    attack_speed: -50,
                    ..ModifierSpec::NOMINAL
                },
            ),
        ];

        for (field, spec) in cases {
            assert!(
                !spec.is_nominal(),
                "ModifierSpec with non-nominal {field} must not pass is_nominal()"
            );
        }
    }
}
