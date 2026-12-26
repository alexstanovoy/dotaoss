//! What one side is allowed to know about the world right now.

use crate::{
    AbilityId, Aim, Angle, Attribute, Attributes, CreepTier, EffectId, EntityId, EventKind, Fixed,
    GameSpan, HeroId, Inflictor, ItemId, NeutralId, Order, PlayerId, ProjectileModel, RuneKind,
    SlotId, StatusFlags, Talents, Team, Tick, Ticks, UnitKind, Vec2,
};
use serde::{Deserialize, Serialize};

/// What an alternate press (double-tap or Alt+key) of an ability or item slot does, as the
/// simulation's own rules resolve it. Variants are append-only.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AlternateAction {
    /// Cast or use with no target (`Target::None`).
    NoneTarget,
    /// Cast or use aimed at the acting unit itself (`Target::Unit(self)`).
    SelfUnit,
    /// Cast or use aimed at the acting unit's ground position (`Target::Pos(self.pos)`).
    SelfPosition,
    /// Cast or use aimed at or towards the acting unit's own fountain.
    Fountain,
    /// Toggle the ability's auto-cast or alt-cast mode (`Order::ToggleAuto`).
    ToggleAuto,
    /// Switch the item's mode (Ward Dispenser active ward or attribute switch).
    SwitchMode,
}

/// One ability slot of a visible unit, enemy or friendly.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AbilityView {
    /// Which ability sits in this slot.
    pub id: AbilityId,
    /// Current level, absent on the opposing side. Zero means unlearned.
    pub level: Option<u8>,
    /// How far it may be levelled.
    pub max_level: u8,
    /// Ticks remaining before it can be cast again. Zero means ready.
    pub cooldown_left: Ticks,
    /// Mana the next cast would cost at the current level, absent on the opposing side.
    pub mana_cost: Option<i32>,
    /// How far the next cast would reach, in whole world units. Zero for one
    /// that reaches nowhere. Absent on the opposing side.
    pub range: Option<i32>,
    /// How a cast of it is aimed.
    pub aim: Aim,
    /// Whether it works on its own and is never cast.
    pub passive: bool,
    /// Whether it is a toggle that is currently on.
    pub on: bool,
    /// Whether a skill point could be spent on it right now. Absent on a
    /// unit of another side: its unspent points are its own.
    pub learnable: Option<bool>,
    /// Current charges, zero for an uncharged ability or a foreign unit.
    pub charges: u8,
    /// Ticks until the next charge, zero when there is no refill or it is private.
    pub charge_restore_left: Ticks,
    /// Whether this ability button is currently shown on the unit's bar (public).
    pub visible: bool,
    /// Whether this ability slot is currently enabled/activatable by the simulation's rules
    /// (excluding transient mana/cooldown/silence). Own-side and full views only.
    pub enabled: Option<bool>,
}

/// An effect currently on a visible unit.
///
/// As in Dota, it shows who put it on and with what while the viewer sees
/// that unit: the id it names is one of [`WorldView::units`].
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct EffectView {
    pub id: EffectId,
    /// Ticks until it wears off. Absent for one that does not run out.
    pub ticks_left: Option<Ticks>,
    /// How many are held. Absent for one that is not counted. Zero for an
    /// aura's effect that a Break on its source disables while it holds: it
    /// stays on and does nothing, its icon showing 0, as in Dota.
    pub stacks: Option<u32>,
    /// The unit that put it on, its bearer for an innate. Absent for one no
    /// unit put on and when that unit is not in the view.
    pub caster: Option<EntityId>,
    /// The ability, item, or map rule it came from (including [`Inflictor::Item`] for item
    /// actives and [`Inflictor::MapRule`] for fountain aura, tower guard, backdoor protection,
    /// Glyph fortification, and outpost capture guard).
    pub inflictor: Option<Inflictor>,
    /// Ticks it was put on for, or last renewed for: what `ticks_left` counts
    /// down from. Absent exactly when `ticks_left` is.
    pub ticks_total: Option<Ticks>,
    /// The [`StatusFlags::CONTROLS`] this very effect holds on its bearer right now, as the
    /// simulation's own rules read them off it, after immunity: zero for an effect that controls
    /// nothing, and for a control a Debuff Immunity keeps dormant while its `ticks_left` runs on.
    /// The same bit may sit on several effects at once; the control ends with the last of them,
    /// each lasting its own `ticks_left`. A hex holds its silence, disarm and mute too. The
    /// unit's [`statuses`](UnitView::statuses) tell the controls together and do not name every
    /// stun an effect holds (a unit in a Cyclone's air is held, and its conditions do not say so).
    /// Last on the wire.
    pub effective_controls: u32,
}

/// Which damage a [`BarrierView`] soaks.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BarrierKind {
    /// Physical damage alone.
    Physical,
    /// Magical damage alone.
    Magical,
    /// Damage of every kind.
    All,
}

/// A damage barrier a visible unit wears: what is left of it, and what it was put on with.
///
/// Barriers of different kinds are never summed into one figure: a unit wearing a physical
/// and a magical barrier takes magical damage past the first alone. One is told to exactly the
/// sides that are told the effect behind it, with its figures.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BarrierView {
    pub kind: BarrierKind,
    /// Damage it still soaks, whole points rounded up while any is left.
    pub remaining: u32,
    /// What it soaked when it was put on or last renewed. Never less than `remaining`.
    pub maximum: u32,
    /// The effect that shows it, when it has one.
    pub effect: Option<EffectId>,
    /// The ability or item it came from.
    pub inflictor: Option<Inflictor>,
}

/// One item slot of a visible unit.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ItemView {
    /// Which item sits in this slot.
    pub id: ItemId,
    /// Charges left. Absent for an item that has no charges at all.
    pub charges: Option<u8>,
    /// Ticks remaining before the item can be used again. Zero means ready.
    pub cooldown_left: Ticks,
    /// Ticks it stays inert after coming out of the backpack. Zero means
    /// ready.
    pub mute_left: Ticks,
    /// Which attribute it is set to. Absent for an item that is not set to one.
    pub mode: Option<Attribute>,
    /// Mana one use would cost.
    pub mana_cost: i32,
    /// How far one use would reach, in whole world units. Zero for one that
    /// reaches nowhere of its own.
    pub range: i32,
    /// How a use of it is aimed. Absent for one that cannot be used at all.
    pub aim: Option<Aim>,
    /// The seat that bought it.
    pub owner: SlotId,
    /// Whether it is marked to be sold when it next reaches the shop. Absent
    /// on a unit of another side: its owner's plans are its own.
    pub selling: Option<bool>,
    /// What a Ward Dispenser holds of each kind. Absent for any other item.
    /// [`charges`](Self::charges) is the count of the kind that is active.
    pub dispenser: Option<DispenserView>,
    /// Whether it is locked against combining. Absent on a unit of another
    /// side: its owner's plans are its own.
    pub locked: Option<bool>,
    /// Whether, and until when, a [`Disassemble`](crate::Order::Disassemble)
    /// of it is allowed: what the order is allowed by, not where it is
    /// carried (a stash slot out of reach is refused on its own). Absent for
    /// an item that cannot be taken apart now, and on a unit of another side.
    pub disassembly: Option<Disassembly>,
    /// The rune a Bottle holds. Absent for any other item and for a Bottle
    /// holding none. Opponents see the rune kind but not its timer.
    pub rune: Option<StoredRune>,
    /// Remaining lifetime after pickup; absent for an item that does not expire.
    pub expires_in: Option<Ticks>,
    /// Physical item level, counted from one.
    pub level: u8,
    /// The gold its owner's sale of it would pay now: the price of the paid charges while it is
    /// untouched within the ten seconds after its purchase (and within the pregame grace window),
    /// half of it after. Absent for one no shop would buy: an item of `ItemSellable` 0 once its
    /// refund window is over, one holding a free charge or a stored rune, and on a unit of
    /// another side. Where the item is and whether its hero stands are not asked.
    pub sell_price: Option<i32>,
}

/// When an item may be taken apart.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Disassembly {
    /// At any time: its rule is always.
    Always,
    /// For this many more ticks, from its being combined, unless it is used
    /// or leaves its owner's hands before then.
    Window { ticks_left: Ticks },
}

/// A rune kept in a Bottle (Dota's Store Rune): it takes effect when the
/// Bottle is used, or by itself when its time runs out.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StoredRune {
    /// Which rune it is.
    pub kind: RuneKind,
    /// Ticks before it takes effect by itself, absent on the opposing side.
    pub ticks_left: Option<Ticks>,
}

/// Which lotus a Lotus Pool grows, by the time of the game.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LotusTier {
    /// A Healing Lotus: until 35:00.
    Healing,
    /// A Great Healing Lotus: from 35:00.
    Great,
    /// A Greater Healing Lotus: from 60:00.
    Greater,
}

/// What a Lotus Pool holds. Both sides are told of both pools, wherever the
/// pools are and whatever their sight.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PoolView {
    /// The pool, as the unit of kind [`UnitKind::LotusPool`] in
    /// [`WorldView::units`].
    pub id: EntityId,
    /// What kind of lotus it holds; one kind at a time.
    pub tier: LotusTier,
    /// How many lotuses it holds.
    pub lotuses: u8,
    /// Ticks before it grows the next, absent when it is full.
    pub next_in: Option<Ticks>,
}

/// A rune lying on the ground that the viewing team can see.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RuneView {
    /// Stable handle for this rune.
    pub id: EntityId,
    /// Where it lies.
    pub pos: Vec2,
    /// Which rune it is.
    pub kind: RuneKind,
    /// The gold it pays every hero of the side that takes it. Absent for any
    /// rune but a Bounty Rune: its worth is fixed when it appears.
    pub gold: Option<i32>,
    /// Which sides see it. Told only in a view of the whole map; absent in a
    /// side's view.
    pub seen_by: Option<SeenBy>,
    /// The absolute game-clock tick at which this rune's spawner replaces
    /// it. None for a persistent spawner. A client may retain this fact
    /// after losing sight, without learning whether a replacement appeared.
    pub expires_at: Option<Tick>,
}

/// The two counts a Ward Dispenser keeps in its one slot, and which of the
/// two kinds a use plants.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DispenserView {
    /// Observer Wards held.
    pub observers: u8,
    /// Sentry Wards held.
    pub sentries: u8,
    /// Whether a use plants a Sentry Ward rather than an Observer Ward.
    pub sentry_active: bool,
}

/// An item lying on the ground that the viewing team can see.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LootView {
    /// Stable handle for this ground item.
    pub id: EntityId,
    /// Where it lies.
    pub pos: Vec2,
    pub item: ItemId,
    /// Charges left. Absent for an item that has no charges at all.
    pub charges: Option<u8>,
    /// Which sides see it. Told only in a view of the whole map (a replay,
    /// a fogless spectator); absent in a side's view. Last on the wire.
    pub seen_by: Option<SeenBy>,
    /// Physical item level, counted from one.
    pub level: u8,
}

/// Which sides' views hold something: what Dota's spectator vision toggle
/// reads. Told only in a view of the whole map, never in a side's view: Dota
/// does not tell a side whether the other sees its units.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct SeenBy {
    pub radiant: bool,
    pub dire: bool,
}

impl SeenBy {
    /// Whether `team`'s view holds it; the jungle's side views nothing.
    pub const fn by(self, team: Team) -> bool {
        match team {
            Team::Radiant => self.radiant,
            Team::Dire => self.dire,
            Team::Neutral | Team::Demo => false,
        }
    }
}

/// A unit the viewing team can currently see, or one of its own.
///
/// Every stat is the effective value, after buffs, items and auras.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
pub struct UnitView {
    /// Stable handle for this unit.
    pub id: EntityId,
    pub kind: UnitKind,
    pub team: Team,
    /// Current position.
    pub pos: Vec2,
    /// Which way it is facing.
    pub facing: Angle,
    /// Current health, whole points. At least 1 while any is left.
    pub hp: i32,
    /// Maximum health.
    pub max_hp: i32,
    /// Current mana, whole points. At least 1 while any is left; zero for
    /// units that have none.
    pub mana: i32,
    /// Maximum mana. Zero for units that do not have any.
    pub max_mana: i32,
    /// Movement speed in world units per second.
    pub move_speed: Fixed,
    /// Attack damage per hit, before the target's armor: the middle of the
    /// range a swing draws from, rounded down.
    pub attack_damage: i32,
    /// Attack range in world units, edge to edge of the [`bound`](Self::bound)s.
    pub attack_range: Fixed,
    /// Duration between the start of one attack and the next, after attack speed.
    pub attack_time: GameSpan,
    /// Duration from the start of an attack to the hit, after attack speed.
    pub attack_point: GameSpan,
    /// Attack speed, where 100 is the unit's own pace and 200 is twice it.
    pub attack_speed: i32,
    pub armor: Fixed,
    /// Magic resistance as a fraction, where 1.0 is total immunity.
    pub magic_resist: Fixed,
    /// Collision size: how near another body's centre may come, less that
    /// body's own, in world units. Zero for what has no body.
    pub collision: Fixed,
    /// Bound radius: where its edge is for attack range, cast range and
    /// areas, in world units.
    pub bound: Fixed,
    /// How far this unit lights the fog for its own team at the moment, by
    /// day or by night, in world units. Absent on the opposing side.
    pub vision_radius: Option<Fixed>,
    /// How far it reveals what hides. Absent on the opposing side.
    pub true_sight_radius: Option<Fixed>,
    /// Conditions currently affecting it.
    pub statuses: StatusFlags,
    /// The three attributes, after items. All zero for anything that has none.
    pub attributes: Attributes,
    /// Which attribute pays this unit attack damage. Absent for a unit whose
    /// damage answers to none of them.
    pub primary: Option<Attribute>,
    /// Which hero this is, when `kind` is [`UnitKind::Hero`].
    pub hero: Option<HeroId>,
    /// The seat that owns the unit, for heroes, couriers and controlled units.
    pub owner: Option<SlotId>,
    /// Its level: a hero's own, a courier's its owner's, which it levels
    /// with. Zero for units that do not level.
    pub level: u8,
    /// Ability slots, in slot order, for units that have abilities.
    #[serde(
        deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_ABILITY_SLOTS }>"
    )]
    pub abilities: Vec<AbilityView>,
    /// Item slots in slot order: a hero's six inventory and three backpack
    /// slots, a courier's six. Empty for anything else.
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::HERO_ITEM_SLOTS }>")]
    pub items: Vec<Option<ItemView>>,
    /// Effects currently on the unit, timed and counted alike: at most
    /// [`MAX_EFFECTS_PER_UNIT`](crate::limits::MAX_EFFECTS_PER_UNIT), which the server keeps to.
    #[serde(
        deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_EFFECTS_PER_UNIT }>"
    )]
    pub effects: Vec<EffectView>,
    /// The least damage a swing draws, before the target's armor and attack
    /// class: the base range's floor with every bonus added.
    pub attack_damage_min: i32,
    /// The most damage a swing draws, on the same terms. `attack_damage` is
    /// the middle of the two, rounded down.
    pub attack_damage_max: i32,
    /// Health regained each second, all sources summed: base, strength, items,
    /// auras, consumables and the fountain. Q16.16 points per second.
    pub hp_regen: Fixed,
    /// Mana regained each second, on the same terms as `hp_regen`.
    pub mana_regen: Fixed,
    /// What a hero's town portal slot,
    /// [`ItemSlot::TOWN_PORTAL`](crate::ItemSlot::TOWN_PORTAL), holds.
    /// Absent for an empty slot and for anything but a hero.
    pub town_portal: Option<ItemView>,
    /// Which neutral creep this is, when `kind` is
    /// [`UnitKind::CreepNeutral`].
    pub neutral_creep: Option<NeutralId>,
    /// The cast point it stands in, as Dota shows its caster's animation:
    /// present exactly while [`StatusFlags::CASTING`] is set.
    pub cast: Option<CastView>,
    /// The orders waiting in its queue, the next to be taken up first, as
    /// they were given: told to its own side alone, empty for the other
    /// side's units and for a unit with nothing queued. At most
    /// [`MAX_QUEUED_ORDERS`](crate::limits::MAX_QUEUED_ORDERS).
    #[serde(
        deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_QUEUED_ORDERS }>"
    )]
    pub queue: Vec<Order>,
    /// Status resistance as a fraction: the share taken off the durations
    /// of stuns, fears and slows put on it.
    pub status_resist: Fixed,
    /// Evasion as a fraction: the share of attacks at it that miss.
    pub evasion: Fixed,
    /// Which sides' views hold it: its own side's always, the other's while
    /// it sees it. Told only in a view of the whole map; absent in a side's
    /// view.
    pub seen_by: Option<SeenBy>,
    /// Its health exactly, for a unit whose health is counted in hits (a
    /// courier, a ward): a blow may take a share of a hit there, which the
    /// whole [`hp`](Self::hp) does not tell. Absent for any other unit.
    pub hit_health: Option<Fixed>,
    /// Extra sight this unit grants the named team, independently of its own
    /// sight and allegiance: the receiving team and its current radius.
    /// Told to the receiving side and to viewers of the whole map.
    pub vision_grant: Option<(Team, Fixed)>,
    /// What a cooldown and a mana cost of this unit's abilities and items come to, in basis
    /// points of the table's (10 000 is the table's own), as a pair: a rune or an effect that
    /// shortens them lowers them. Absent while both are the table's own, which most units'
    /// always are. [`AbilityView::mana_cost`] is already worked out under the second.
    pub cast_rates: Option<(i32, i32)>,
    /// The countdown a side runs by standing near this map objective (a Shrine of Wisdom
    /// gathered, a lotus plucked from a Lotus Pool), as Dota's ring on the ground shows it to
    /// whoever sees the objective: the server's particle on the building itself
    /// (`experience_shrine_active`, the progress circle), no side's alone; "a ring particle
    /// effect indicates the gathering time ... also pauses when an enemy interrupts" (Liquipedia,
    /// *Shrine of Wisdom*; *Lotus Pool*: "also reverses"). Absent while none runs.
    pub gathering: Option<GatheringView>,
    /// The side a neutral map objective is lit for while it is (a Watcher a hero of that side
    /// lit), which Dota shows everyone who sees it by its colours, as it does an Outpost's
    /// [`team`](Self::team). Absent for anything else.
    pub lit_for: Option<Team>,
    /// The visible phase and elevation of forced movement, with no controller handle.
    pub forced: Option<ForcedView>,
    /// A visible ability channel, independent of incidental passive activations.
    pub channel: Option<ChannelView>,
    /// The tier of a lane creep at spawn; absent on other units. Flagbearers remain normal.
    pub creep_tier: Option<CreepTier>,
    /// The body's visible action phase, independent of its target. Absent while
    /// idle; units outside sight carry no observation either.
    /// Appended on the wire; no target identity or location is included.
    pub action_phase: Option<ActionPhaseView>,
    /// What the server times the unit's attacks with past the whole [`UnitView::attack_speed`]
    /// (the number Dota's panel shows): the fraction of a point, every fraction of agility
    /// counted, in [`Fixed`]'s 65536ths. `dotaoss_core::exact_attack_speed` puts the two together.
    /// Appended on the wire: none for a unit at a whole speed, a byte.
    pub attack_speed_fraction: u16,
    /// Revision of the ability layout, disclosed to the unit's side and full viewers.
    pub ability_layout_epoch: u32,
    /// Item slot in its cast point or channel, to its own side and full viewers.
    pub active_item: Option<crate::ItemSlot>,
    /// Explicit control, by seat bit. Zero means no seat can drive the unit.
    /// Absent for owner-only control and on the opposing side, but
    /// for a hero a cheat created (every player of a cheat match drives it, from either side),
    /// which names the viewer's own seats as well.
    pub controllable_by: Option<u16>,
    /// The body's equipped neutral artifact, if any.
    pub neutral: Option<NeutralEquipmentView>,
    /// Whether this viewer is shown the unit as an illusion.
    pub is_illusion: bool,
    /// Original model faction when it differs from allegiance, including custom-team creeps.
    pub model_team_override: Option<Team>,
    /// The damage barriers it wears, in the order they soak within a kind. At most
    /// [`MAX_BARRIERS_PER_UNIT`](crate::limits::MAX_BARRIERS_PER_UNIT).
    #[serde(
        deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_BARRIERS_PER_UNIT }>"
    )]
    pub barriers: Vec<BarrierView>,
    /// Effective public activity modifiers and animation playback rate.
    pub activity: crate::ActivityView,
    /// What created a summon, when the appearance identifies its source.
    pub summoned_by: Option<Inflictor>,
    /// The visible host that this hidden body's controller drives during occupancy.
    /// Private to the controlling side and full views.
    pub control_host: Option<EntityId>,
    /// Which unit of Dota's it is, whose model and animations it wears. Public
    /// to every viewer that sees the unit: an illusion shows its original's, and
    /// a disguise the template it poses as. Absent for a body that stands for no
    /// unit of Dota's.
    pub template: Option<crate::UnitTemplateId>,
    /// Whether this map objective (Shrine, Outpost, Watcher, Twin Gate, or Fiend's Gate) is
    /// currently ready for interaction by each side, as the simulation's rules decide it. Absent
    /// on non-objectives and on a fogged Watcher whose state the viewer cannot see.
    pub objective_ready: Option<crate::ObjectiveReadiness>,
    /// Who on this unit's own side may currently deny it, as the simulation's own attack rules
    /// decide it. Absent when no ally may deny it and on every unit of an opposing side.
    pub deny: Option<crate::DenyEligibility>,
    /// Hidden abilities in the unit's book, disclosed to its own side and full views.
    #[serde(
        deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_HIDDEN_ABILITIES }>"
    )]
    pub hidden_abilities: Vec<AbilityView>,
}

/// A body's current action stage, with no information about whom it acts on.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UnitActionPhase {
    /// No timed action; the body can be idle or moving.
    IdleMove,
    AttackWindup,
    AttackBackswing,
    CastPoint,
    Channel,
    CastBackswing,
}

/// Raw elapsed animation beats, copied from the action state. Clients convert
/// beats to display time using the public simulation timebase.
/// No duration, deadline, target identity or target-derived value is carried.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ActionPhaseView {
    pub phase: UnitActionPhase,
    pub elapsed: Ticks,
}

/// A countdown a side runs by standing near a map objective.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct GatheringView {
    /// The side it runs for.
    pub side: Team,
    /// Ticks it has run: it runs back while the side is gone or contested.
    pub progress: Ticks,
    /// Ticks it runs to its end.
    pub ticks: Ticks,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ForcedPhase {
    Held,
    Airborne,
    /// Shoved along the ground by a knockback or an item's push, with no height: Force Staff and
    /// its kin, Onslaught, Tidal Wave, Gust. The ability is [`AbilityId(0)`](AbilityId) for an item.
    Pushed,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ForcedView {
    pub ability: AbilityId,
    pub phase: ForcedPhase,
    pub height: Fixed,
    /// The ability or item driving this forced motion (`Inflictor::Item` for Force Staff,
    /// Hurricane Pike, Eul's Scepter, Wind Waker, and the like; `Inflictor::Ability` for
    /// ability-driven motion).
    pub inflictor: Option<Inflictor>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ChannelView {
    pub ability: AbilityId,
    pub elapsed: Ticks,
}

/// A cast in its cast point.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CastView {
    /// The ability being cast, which has an animation of its own. Absent for
    /// the use of an item, whose animation tells no item.
    pub ability: Option<AbilityId>,
    /// Ticks until it goes off, unless it is broken off first. At least 1.
    pub goes_off_in: Ticks,
}

/// A swing under way that has not struck yet.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SwingView {
    /// Whom it strikes. Always one of [`WorldView::units`].
    pub target: EntityId,
    /// Ticks until it strikes at the current attack speed, unless it is
    /// broken off first: a melee blow lands, a ranged missile leaves. At
    /// least 1.
    pub strike_in: Ticks,
}

/// Whom a unit in the view fights, and how firmly it holds to that.
///
/// Every id it names is one of [`WorldView::units`], and it tells nothing of
/// a unit the view does not carry: a unit without an entry is set on nobody
/// the view carries, is not swinging at one and holds no timer on one.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AggroView {
    /// The unit this describes.
    pub unit: EntityId,
    /// Whom it is set on: what it attacks or walks up to attack. Absent when
    /// it is set on nobody, or on a unit this view does not carry. Of an enemy
    /// hero, only whom it has begun to swing at (see [`engaged`](Self::engaged)):
    /// what it walks up to attack is its own side's.
    pub target: Option<EntityId>,
    /// Its swing in the windup. Absent between swings, in the recovery after
    /// one, and when the swing is at a unit this view does not carry.
    pub swing: Option<SwingView>,
    /// Whether this neutral walks back to its camp and takes nothing on.
    pub returning: bool,
    /// Ticks a lane creep keeps its target whatever else turns up, after an
    /// enemy hero's attack order drew it; zero when nothing holds it.
    /// Absent exactly when `target` is: a hold on a unit the view does not
    /// carry is not told.
    pub held_for: Option<Ticks>,
    /// For a hero: ticks before its attack order at an enemy hero may draw
    /// lane creeps again, absent for a hero of another side (its wait is
    /// its own). For a tower: ticks before an enemy hero's attack order may
    /// draw it again. Zero when the next one does, and for anything else.
    pub draw_wait: Option<Ticks>,
    /// Whether the unit has begun to swing at [`target`](Self::target), as
    /// opposed to walking up to it: from the start of its first swing until
    /// the target dies or the unit is set on another, the recovery and the
    /// wait between swings included. Dota names a unit's attack target
    /// exactly then. False when `target` is absent.
    pub engaged: bool,
    /// Whether an enemy its side sees stands in reach of the hero: within its attack range and
    /// 250 units more, the enemy's hull counted in. What Dota's server sets on the unit,
    /// and every client that sees it plays, as the model's aggressive idle and run. Told for
    /// every unit the view carries, whatever its side: the animation is on the unit and not in
    /// its owner's orders. A model with no aggressive sequence plays its plain one.
    pub aggressive: bool,
    /// Whether the hero walks up to an enemy hero at a quarter of its health or less, to attack
    /// it, as the model's chase run shows. Told as `aggressive` is, and independent of it: what
    /// a model plays when both hold is the model's, not the simulation's.
    pub chasing: bool,
}

/// A missile in flight, or what an ability shows where it stands, that the
/// viewing team can see or launched itself.
///
/// Every id it names is one of [`WorldView::units`]: as in Dota, a missile
/// shows who let it go and whom it homes on while the viewer sees them.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ProjectileView {
    /// Stable handle for this projectile.
    pub id: EntityId,
    /// Current position.
    pub pos: Vec2,
    /// Direction of travel.
    pub facing: Angle,
    /// Which side launched it.
    pub team: Team,
    /// Who let it go, or whose ability shows it. Absent when that unit is not
    /// in the view.
    pub source: Option<EntityId>,
    /// Whom it homes on. Absent for one that flies along a line or stands
    /// where it was put, and when that unit is not in the view (see
    /// [`homing`](Self::homing)).
    pub target: Option<EntityId>,
    /// The ability or item it belongs to. Absent for a plain attack.
    pub inflictor: Option<Inflictor>,
    /// Which sides' views hold it. Told only in a view of the whole map;
    /// absent in a side's view.
    pub seen_by: Option<SeenBy>,
    /// How an attack's missile looks, told to whoever sees the missile, even
    /// when [`source`](Self::source) is not: no more than the missile shows,
    /// never who let it go or where. Absent for one an ability or an item
    /// lets fly ([`inflictor`](Self::inflictor) tells its look).
    pub model: Option<ProjectileModel>,
    /// Whether a disjoint by the target can remove this projectile.
    pub disjointable: bool,
    /// Whether it follows a unit, told even when [`target`](Self::target) is
    /// absent because the viewer does not see that unit; false for one that
    /// flies along a line or to a spot. Last on the wire.
    pub homing: bool,
}

/// A visible part of the line between the source and head of a tethered projectile.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct TetherSpan {
    pub start: Vec2,
    pub end: Vec2,
    pub reaches_source: bool,
    pub reaches_head: bool,
}

/// The motion of a tethered projectile, available while its head is in sight.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct TetherHead {
    pub cast_direction: Angle,
    pub speed: Fixed,
    pub returning: bool,
    pub caught: Option<EntityId>,
    /// The return destination is known to the casting side. An opponent sees
    /// it only while the visible thrower is standing there.
    pub origin: Option<Vec2>,
}

/// A tether as seen by one side, even when both its head and source are hidden.
/// A whole-map stream carries the two observations independently.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TetherView {
    pub id: EntityId,
    pub inflictor: Inflictor,
    pub viewer: Team,
    /// The source when it is visible to this viewer.
    pub source: Option<EntityId>,
    pub head: Option<TetherHead>,
    #[serde(
        deserialize_with = "crate::bounded::seq::<_, _, { crate::game_limits::MAX_TETHER_SPANS }>"
    )]
    pub spans: Vec<TetherSpan>,
}

/// The abilities and items of a seat whose hero is dead.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Kit {
    /// The ability slots, in slot order.
    #[serde(
        deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_ABILITY_SLOTS }>"
    )]
    pub abilities: Vec<AbilityView>,
    /// The inventory and backpack slots, in slot order.
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::HERO_ITEM_SLOTS }>")]
    pub items: Vec<Option<ItemView>>,
    /// What the town portal slot holds. Absent when it is empty.
    pub town_portal: Option<ItemView>,
    /// Slots whose Sell would be accepted during this death. Bit positions
    /// are inventory/stash slot ids, including the dedicated town-portal id.
    /// The whole kit is private to the owner's side and full views.
    pub sellable_slots: u32,
    /// Waiting for reincarnation at the fall position rather than normal respawn.
    pub reincarnating: bool,
    /// The fallen body's equipped neutral artifact, if any.
    pub neutral: Option<NeutralEquipmentView>,
    /// Maximum health of the fallen hero for the dead HUD (`0 / max_hp`).
    pub max_hp: i32,
    /// Maximum mana of the fallen hero for the dead HUD (`mana / max_mana`).
    pub max_mana: i32,
    /// What Dota's kill cam tells of the fall, for the fallen hero's side and full views. Absent
    /// while the seat waits to be reincarnated, which counts no fall.
    pub recap: Option<DeathRecap>,
}

/// What dealt damage, as a [`DeathRecap`] names it: Dota keys its kill cam by the attacker's
/// unit type, so every illusion of a hero is that hero and every creep of one kind is one source.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RecapAttacker {
    /// A hero, or an illusion or clone of it.
    Hero(HeroId),
    /// Any other unit: its kind, which neutral creep it is and which tier of lane creep.
    Unit {
        kind: UnitKind,
        neutral: Option<NeutralId>,
        tier: Option<CreepTier>,
    },
}

/// The unit that landed a fallen hero's killing blow.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RecapKiller {
    pub attacker: RecapAttacker,
    /// The seat that controls the killer: a hero's own, an owned creep's owner. Absent for a
    /// lane creep, a tower and a neutral. Dota's panel shows this seat's name beside the unit's.
    pub player: Option<SlotId>,
    /// The killer's level when it struck, as its unit view tells it; zero for a unit that has
    /// none.
    pub level: u8,
}

/// What one ability or item did to the fallen hero within a [`RecapRow`].
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RecapEntry {
    pub source: Inflictor,
    /// The damage it dealt, every blow counted in whole points rounded up.
    pub damage: i32,
}

/// One source's share of a [`DeathRecap`].
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
pub struct RecapRow {
    pub attacker: RecapAttacker,
    /// The damage of its attacks and of whatever no ability or item dealt.
    pub attack: i32,
    /// What its abilities and items dealt, the most damage first, at most
    /// [`MAX_RECAP_ENTRIES`](crate::MAX_RECAP_ENTRIES) of them: the rest only count in `total`.
    #[serde(
        deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_RECAP_ENTRIES }>"
    )]
    pub entries: Vec<RecapEntry>,
    /// All it dealt: the attacks and every entry, those that did not fit included.
    pub total: i32,
}

/// Dota's kill cam for one fall of a hero: who landed the killing blow and the damage the hero
/// took in the [`RECAP_WINDOW_TICKS`](crate::RECAP_WINDOW_TICKS) up to it, by source.
///
/// A blow counts for the whole points it took off the hero, rounded up (the killing blow for what
/// was left), after armor, resistance and barriers. The window runs across lives: what a hero took
/// before a buyback counts toward its next fall.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
pub struct DeathRecap {
    /// The tick the hero fell.
    pub fell_at: Tick,
    pub killer: RecapKiller,
    /// The sources, the most damage first, as Dota's panel lists them: all of them while at most
    /// [`MAX_RECAP_ROWS`](crate::MAX_RECAP_ROWS) dealt damage, else the heroes alone and the most
    /// damaging of those. Sources of equal damage keep the order of their first blow.
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_RECAP_ROWS }>")]
    pub rows: Vec<RecapRow>,
    /// All the physical damage of the window, rows shown or not.
    pub physical: i32,
    /// All the magical damage of the window.
    pub magical: i32,
    /// All the pure damage of the window.
    pub pure: i32,
    /// All the damage of the window: physical, magical and pure together.
    pub total: i32,
}

/// One enchantment option offered in a neutral crafting choice.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NeutralEnchantmentView {
    pub item: ItemId,
    pub level: u8,
}

/// A seat's private Madstone balance and current neutral crafting offer.
///
/// Carried on [`PlayerView::neutral_offer`] for the seat's own side and full replay recordings;
/// withheld (`None`) from opposing teams and live open spectators.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct NeutralOfferView {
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
    /// them (the tier unlocked and the Madstone in hand).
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

/// A Scan that is looking: where, for how long still, and what its latest look found.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RadarView {
    /// The centre of the area it looks in, `dotaoss_core::rules::SCAN_RADIUS` wide.
    pub at: Vec2,
    /// Ticks until it ends; zero on its final tick.
    pub ticks_left: Ticks,
    /// Whether the latest look found an enemy hero in the area.
    pub found: bool,
}

/// One side's Scan state: shared charges and active radars.
///
/// Present only for the viewing side in a team view, and for both sides in a full view.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
pub struct ScanView {
    /// The side whose Scan it is (`Team::Radiant` or `Team::Dire`).
    pub team: Team,
    /// Charges the side currently holds.
    pub charges: u8,
    /// Ticks until the next charge arrives; absent when at full charges.
    pub next_charge_in: Option<Ticks>,
    /// Active scans currently looking, oldest first.
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_SCAN_RADARS }>")]
    pub radars: Vec<RadarView>,
}

/// The equipped neutral artifact and its optional enchantment.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NeutralEquipmentView {
    pub artifact: ItemId,
    pub enchantment: Option<NeutralEnchantmentView>,
    /// Ticks before it can be used again. Zero on the opposing side.
    pub cooldown_left: Ticks,
    /// Effective mana cost. Absent on the opposing side.
    pub mana_cost: Option<i32>,
    /// Whether the artifact's toggle is enabled. False on the opposing side.
    pub active: bool,
}

/// The scoreboard entry for one seat.
///
/// Present for every seat in the match, including enemies. Fields that are
/// hidden from the viewing team are absent individually.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
pub struct PlayerView {
    /// Which seat this describes.
    pub slot: SlotId,
    /// Which side the seat plays for.
    pub team: Team,
    /// Which hero was picked. Set even while the hero is dead.
    pub hero: HeroId,
    /// The hero's unit. For the seat's own side and full spectator views this
    /// names the hero's one id from its first standing to the end of the match,
    /// dead or alive (as Dota's hero is one entity; while
    /// [`respawn_left`](Self::respawn_left) is above zero it stands nowhere and
    /// is in no view's units). For the opposing side it is present only while
    /// that viewer currently sees the hero alive with no same-side illusions
    /// and no Mischief disguise, and absent while the hero is unseen in fog,
    /// dead, or disguised/illusion-masked (see the [`contract`](crate::contract)).
    pub unit: Option<EntityId>,
    /// Hero level, as of [`seen_at`](Self::seen_at): for a seat of the other
    /// side the level its hero had when the viewing side last saw it, as
    /// Dota's scoreboard shows it.
    pub level: u8,
    /// Experience gathered over the whole match, on the terms of `level`.
    pub xp: i32,
    /// Unspent gold, the reliable share included. Absent for the opposing team.
    pub gold: Option<i32>,
    /// The six stash slots at the home shop, in slot order. Absent for the
    /// opposing team.
    #[serde(
        deserialize_with = "crate::bounded::option_seq::<_, _, { crate::limits::STASH_SLOTS }>"
    )]
    pub stash: Option<Vec<Option<ItemView>>>,
    /// What the dead hero carries and has learned, and its numbers and kill cam. Absent while the
    /// hero stands, and for the opposing team.
    pub kit: Option<Kit>,
    /// Kills scored.
    pub kills: u16,
    /// Times died.
    pub deaths: u16,
    /// Kills assisted.
    pub assists: u16,
    /// Ticks until respawn. Zero when alive.
    pub respawn_left: Ticks,
    /// Its last hits and denies. Absent for the opposing team: Dota's
    /// scoreboard shows a player's creep score to the player alone.
    pub creep_score: Option<CreepScore>,
    /// The tick `level` and `xp` are as of: the view's own tick for a seat of
    /// the viewing side and in a view of everything; for a seat of the other
    /// side the tick its hero was last seen, absent when it never was (the
    /// level is then one and the experience zero).
    pub seen_at: Option<Tick>,
    /// This hero's item-instance backpack history, in bag then stash slot
    /// order. Own side only; absent for opponents.
    pub backpack: Option<BackpackView>,
    /// The tick of the seat's latest buyback; none before its first. Public,
    /// as Dota tells every player when anyone last bought back.
    pub bought_back_at: Option<Tick>,
    /// The seat's buyback. Own side only; absent for opponents, who are told
    /// neither its cost nor its cooldown.
    pub buyback: Option<BuybackView>,
    /// Consumed upgrades, for this player's team and full views.
    pub upgrades: Option<HeroUpgrades>,
    /// Effective Scepter upgrade, under the same visibility as [`Self::upgrades`].
    pub scepter_active: Option<bool>,
    /// Gold and owned item value at this tick, for its team and full recordings.
    pub current_net_worth: Option<i32>,
    /// What the seat's courier carries while it lies dead, in slot order: the courier is in no
    /// view's units then, and a purchase counts its items as the seat's own. Absent while the
    /// courier stands (its unit in the view carries them), without a courier, and for the
    /// opposing team.
    #[serde(
        deserialize_with = "crate::bounded::option_seq::<_, _, { crate::limits::COURIER_ITEM_SLOTS }>"
    )]
    pub courier_bag: Option<Vec<Option<ItemView>>>,
    /// Ticks before the seat's dead courier stands again. Nonzero while the courier lies dead;
    /// absent while it stands, without a courier, and for the opposing team.
    pub courier_respawn_left: Option<Ticks>,
    /// The reliable share of [`gold`](Self::gold), absent on the opposing side. What is left is
    /// [`unreliable_gold`](Self::unreliable_gold): the only gold a death takes, and the gold a
    /// purchase spends first.
    pub reliable_gold: Option<i32>,
    /// Whether this player has permanently abandoned the match.
    pub abandoned: bool,
    /// How long this player's hero would lie dead if it fell now to a hero, in ticks, as Dota's
    /// gold tooltip shows its Death Time: the wait of its level, the match's fixed respawn time
    /// where it has one, and the penalty a buyback left owed on its next death. Absent for the
    /// opposing team.
    pub death_time: Option<Ticks>,
    /// This seat's private Madstone balance and current neutral crafting offer when neutral items
    /// are enabled. Own side and full replay recordings only; absent for opponents and live open
    /// spectators.
    pub neutral_offer: Option<NeutralOfferView>,
}

/// Upgrades already consumed by one hero.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct HeroUpgrades {
    pub shard: bool,
    pub scepter_blessing: bool,
    pub moon_shard: bool,
    /// The numbered option of the Scepter the hero chose, counted from 1; 0 until it chooses or
    /// when the hero's Scepter offers none. Appended on the wire.
    pub scepter_option: u8,
    /// The numbered option of the Shard the hero chose, as [`Self::scepter_option`]. Appended on
    /// the wire.
    pub shard_option: u8,
}

/// A seat's buyback, as its own side is told it.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct BuybackView {
    /// What a buyback costs the seat now: `dotaoss_core::buyback_cost` of what
    /// it is worth, which moves with its gold and its items.
    pub cost: i32,
    /// The tick the seat may buy back from: at or before the view's tick
    /// when no cooldown runs, zero before any buyback.
    pub ready_at: Tick,
    /// Ticks the hero's next death that is no reincarnation lasts longer for
    /// a buyback since its last such death; zero when none is owed.
    pub respawn_penalty: Ticks,
}

/// Compact own-side information for predicting the backpack grace of an item new to its hero.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct BackpackView {
    /// Bits of the hero's bag and stash slots whose current stacks this hero has
    /// held in its bag before: they get no grace on entering its backpack. Empty
    /// slots have no bit set.
    pub used: u16,
    /// Grace ticks left in each backpack slot, or zero when not in grace.
    pub grace_left: [u8; crate::limits::BACKPACK_SLOTS],
}

/// A seat's creep score.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CreepScore {
    /// Enemy creeps last hit.
    pub last_hits: u16,
    /// Friendly creeps denied.
    pub denies: u16,
}

/// How late one seat's orders take effect, as the server measured it.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct OrderDelayView {
    pub slot: SlotId,
    /// Ticks the latest applied order of this seat that named its view took
    /// effect after the earliest tick it could have: zero for an order given on
    /// the view of tick `T` that took effect on tick `T + 1`.
    pub ticks: Ticks,
    /// Last command removed from this seat's delay line, processed before
    /// this snapshot. Available after this seat first has a measured applied
    /// order. Told to its side's players and locked watchers, never live open
    /// spectators (including those borrowing a seat's eyes).
    pub settled: Option<OrderSettlement>,
}

/// An authoritative input settlement, scoped to the greeted connection.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct OrderSettlement {
    /// Public connection identity from Welcome; absent for an in-process match.
    pub connection: Option<PlayerId>,
    /// Sender's order number, interpreted only within that connection.
    pub sequence: u32,
    /// Snapshot the sender based this order on, when it stamped one.
    pub seen: Option<Tick>,
    /// Simulation tick whose snapshot first contains this order's effects
    /// or its refusal. Queueing a body action does not complete that action.
    pub tick: Tick,
}

/// One tick whose snapshot a connection was never sent, with the events of it
/// the connection may know.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SkippedTick {
    pub tick: Tick,
    /// Its events, in the order the simulation produced them.
    #[serde(
        deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_EVENTS_PER_BATCH }>"
    )]
    pub events: Vec<EventKind>,
}

/// What one side's shop has left of an item sold from a limited stock.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StockView {
    /// Whose shop.
    pub team: Team,
    pub item: ItemId,
    /// How many may be bought right now. Zero refuses a purchase.
    pub left: u8,
    /// How many the shop holds at most.
    pub max: u8,
    /// Ticks until the shop gains one more. Zero while it holds `max`.
    pub restock_left: Ticks,
}

/// One side's Glyph of Fortification. A side is told its own in full; of the
/// other side's it is told only that it is active, so
/// the other side's cooldown stays hidden.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct GlyphView {
    /// The side whose Glyph it is.
    pub team: Team,
    /// Ticks its structures still take no damage for; zero when it is not
    /// active.
    pub active_for: Ticks,
    /// Ticks until the side may activate it; zero when it is ready. Absent
    /// in the other side's view: its cooldown is its own.
    pub ready_after: Option<Ticks>,
    /// Charges the side holds (Dota 7.42: two at most, each back six minutes after it was
    /// spent). Absent in the other side's view, as its wait is.
    pub charges: Option<u8>,
}

/// A teleport being channelled, as both sides see its destination.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TeleportView {
    /// The seat whose hero channels it; its hero is
    /// [`PlayerView::unit`] of that seat.
    pub slot: SlotId,
    /// The side it brings a hero to.
    pub team: Team,
    /// The allied building it was aimed at.
    pub building: EntityId,
    /// Where the hero lands when the channel runs out.
    pub destination: Vec2,
    /// Ticks until it lands, unless it is broken off first. At least 1.
    pub ticks_left: Ticks,
    /// Ticks the whole channel takes.
    pub ticks_total: Ticks,
}

/// The public warning for an incoming Relocate.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RelocateWarning {
    pub destination: Vec2,
    pub ticks_left: Ticks,
}

/// The talents of one seat's hero.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TalentView {
    pub slot: SlotId,
    pub learned: Talents,
    /// Levels of the Attribute Bonus learned, up to seven.
    pub attribute_bonus: u8,
    /// The talents that could be taken right now: empty for a hero that is
    /// down. Absent for a seat of the other side: its points are its own. A hero a cheat
    /// created is told as an own seat's, from either side.
    pub may_learn: Option<Talents>,
    /// Whether a skill point could go into the Attribute Bonus right now:
    /// false for a hero that is down. Absent for a seat of the other side,
    /// except as for `may_learn`.
    pub may_learn_attribute_bonus: Option<bool>,
}

/// Everything one team is allowed to know, as of one tick.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct WorldView {
    /// Which tick this describes. Divide by
    /// [`MatchInfo::tick_rate`](crate::MatchInfo::tick_rate) for seconds since
    /// the start.
    pub tick: Tick,
    /// Whose eyes this is through. Absent for a view of everything.
    pub viewer: Option<Team>,
    /// Every unit currently visible and every unit of the viewing team,
    /// sorted by [`EntityId`].
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_VIEW_UNITS }>")]
    pub units: Vec<UnitView>,
    /// Every projectile currently visible and every one the viewing team
    /// launched, sorted by [`EntityId`].
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_PROJECTILES }>")]
    pub projectiles: Vec<ProjectileView>,
    /// The scoreboard, one entry per seat, sorted by [`SlotId`].
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_SEATS }>")]
    pub players: Vec<PlayerView>,
    /// Which of the map's own trees are down, as indices into
    /// [`MatchInfo::trees`](crate::MatchInfo::trees), ascending: as the
    /// viewing side last saw them, or right now in a view of everything.
    /// A tree felled, or grown back, where the side has no sight is told
    /// once it sees that tree's ground again.
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_STATIC_TREES }>")]
    pub felled_trees: Vec<u32>,
    /// Where the trees put up during the match stand, on the same terms:
    /// those the viewing side saw put up and has not seen gone, in the order
    /// it first saw them; every one standing in a view of everything.
    #[serde(
        deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_PLANTED_TREES }>"
    )]
    pub planted_trees: Vec<Vec2>,
    /// Every item lying on the ground currently visible, sorted by
    /// [`EntityId`].
    #[serde(
        deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_SNAPSHOT_LOOT }>"
    )]
    pub loot: Vec<LootView>,
    /// Whom the units fight, at most one entry a unit of
    /// [`units`](Self::units), sorted by [`EntityId`].
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_VIEW_UNITS }>")]
    pub aggro: Vec<AggroView>,
    /// The order delay of every seat this view is through whose applied
    /// orders named the view they were given on, sorted by [`SlotId`]. Empty
    /// until such an order takes effect.
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_SEATS }>")]
    pub order_delays: Vec<OrderDelayView>,
    /// Every tick after the previous snapshot the receiver was sent and before
    /// this one, oldest first, each with its events: a receiver too slow for
    /// every snapshot is sent the latest one. Empty when none was skipped.
    #[serde(deserialize_with = "crate::bounded::skipped_ticks")]
    pub skipped_ticks: Vec<SkippedTick>,
    /// What the shop has left of each item sold from a limited stock, for
    /// the viewing side, or for both sides in a view of everything; sorted
    /// by [`Team`], then by [`ItemId`].
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_VIEW_STOCK }>")]
    pub stock: Vec<StockView>,
    /// The talents of every seat of the viewing side whose hero has a tree,
    /// fallen or standing. Full views carry every seat with a tree. Sorted by [`SlotId`].
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_SEATS }>")]
    pub talents: Vec<TalentView>,
    /// Every teleport being channelled, whichever side reads it: Dota shows
    /// a teleport's destination to both sides through the fog. Sorted by
    /// [`SlotId`].
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_SEATS }>")]
    pub teleports: Vec<TeleportView>,
    /// The Glyph of Fortification of both sides, sorted by [`Team`]: the
    /// viewing side's in full, the other's without its cooldown.
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_SEATS }>")]
    pub glyphs: Vec<GlyphView>,
    /// How far cheats moved the clocks, absent while they never did.
    pub clock: Option<ClockShift>,
    /// Every rune lying on the ground currently visible, sorted by
    /// [`EntityId`]. A client that kept sight of a spot remembers what it
    /// saw there on its own.
    #[serde(
        deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_SNAPSHOT_RUNES }>"
    )]
    pub runes: Vec<RuneView>,
    /// Every Lotus Pool and what it holds, sorted by [`EntityId`]. Last on
    /// the wire.
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_LOTUS_POOLS }>")]
    pub pools: Vec<PoolView>,
    /// Public death times and persistent sightings of enabled map lairs, sorted by map index.
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_LAIRS }>")]
    pub lairs: Vec<LairView>,
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, { crate::game_limits::MAX_TETHERS }>")]
    /// Position and motion of the parts of each tether authorized for this snapshot.
    pub tethers: Vec<TetherView>,
    /// How the cheat switches of the match stand, so a client that joins late or again reads the
    /// state instead of guessing it. Present only in a match that allows cheats. Appended on the
    /// wire.
    pub cheats: Option<CheatSwitches>,
    /// Location of the next power rune, for a team with Prognosticate.
    pub predicted_power_rune: Option<Vec2>,
    /// Incoming Relocate destinations are public, including through fog.
    #[serde(
        deserialize_with = "crate::bounded::seq::<_, _, { crate::game_limits::MAX_RELOCATE_WARNINGS }>"
    )]
    pub relocate_warnings: Vec<RelocateWarning>,
    /// The viewing side's zones, enemy zones in sight, and public Split Earth echoes.
    /// Enemy timers are zero.
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, { crate::MAX_GROUND_ZONES_VIEW }>")]
    pub ground_zones: Vec<GroundZoneView>,
    /// The match pause, including a resume countdown while one is running.
    pub pause: Option<PauseView>,
    /// Stable identities and semantic kinds of the same perspective-authorized planted trees.
    #[serde(
        deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_PLANTED_TREES }>"
    )]
    pub planted_tree_states: Vec<PlantedTreeView>,
    /// Temporary global lighting, absent during the natural day/night cycle.
    pub time_of_day_override: Option<TimeOfDayOverride>,
    /// Authorized Scan state (charges & active radars), sorted by [`Team`].
    /// Team views carry only their own side; full views carry both playable sides.
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, 2>")]
    pub scans: Vec<ScanView>,
}

/// Temporary global lighting.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TimeOfDayOverride {
    Day,
    Night,
}

/// Gameplay creation kind; the renderer resolves its model from the local install.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TreeKind {
    #[default]
    Ordinary,
    Acorn,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlantedTreeView {
    pub id: u32,
    pub pos: Vec2,
    pub kind: TreeKind,
}

/// An active circular ground effect currently disclosed to this perspective.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct GroundZoneView {
    /// Index within the authorized zones of this snapshot.
    pub id: u32,
    pub ability: AbilityId,
    pub team: Team,
    pub center: Vec2,
    pub radius: i32,
    pub remaining_ticks: Ticks,
    /// Time until this effect first becomes active, when its timer belongs to the view.
    pub formation_ticks: Ticks,
}

/// Pause timers are measured in 30 Hz ticks while the simulation is stopped.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct PauseView {
    pub paused_by: Option<SlotId>,
    /// Zero while waiting for a player to request resumption.
    pub resume_countdown: Ticks,
    /// How long the opposing side must wait before it can request resumption.
    pub unpause_lock: Ticks,
}

/// The cheat switches of a match, as the Hero Demo's panel turns them.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CheatSwitches {
    /// Both sides see the whole map (`AllVision`).
    pub all_vision: bool,
    /// Lane creeps spawn (`CreepSpawning`).
    pub creeps: bool,
    /// Spells cost no mana and wait for no cooldown (`Wtf`).
    pub free_spells: bool,
    /// The demo mid tier-one towers are enabled.
    pub towers: bool,
}

/// How far cheats moved the clocks of a match: the game clock (`-startgame`)
/// and, past it, the time of day (Demo Hero's night toggle). Both only ever
/// go forward.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ClockShift {
    /// Ticks the game clock runs ahead of the tick.
    pub game: Ticks,
    /// Ticks the time of day runs ahead of the game clock.
    pub day: Ticks,
}

impl PlayerView {
    /// The unreliable share of the unspent gold: what it holds beyond its
    /// [`reliable_gold`](Self::reliable_gold), clamped to non-negative. Absent where either is.
    #[must_use]
    pub fn unreliable_gold(&self) -> Option<i32> {
        self.gold()?
            .checked_sub(self.reliable_gold()?)
            .map(|gold| gold.max(0))
    }
}

impl WorldView {
    /// A projectile by its stable handle.
    pub fn projectile(&self, id: EntityId) -> Option<&ProjectileView> {
        let index = self
            .projectiles
            .binary_search_by_key(&id, |projectile| projectile.id)
            .ok()?;
        self.projectiles.get(index)
    }

    /// The tick of the game clock: the view's tick, moved on by
    /// `-startgame`. The game time a clock shows is this less
    /// [`MatchRules::pregame_ticks`](crate::MatchRules::pregame_ticks).
    pub fn game_tick(&self) -> Tick {
        self.tick
            .saturating_add(self.clock.map_or(Ticks::ZERO, |shift| shift.game))
    }

    /// The tick the time of day is read off (`dotaoss_core::time_of_day`).
    pub fn day_tick(&self) -> Tick {
        self.game_tick()
            .saturating_add(self.clock.map_or(Ticks::ZERO, |shift| shift.day))
    }

    /// The unit with this id, if it is in [`units`](Self::units).
    pub fn unit(&self, id: EntityId) -> Option<&UnitView> {
        let at = self.units.binary_search_by_key(&id, |u| u.id).ok()?;
        self.units.get(at)
    }

    /// The scoreboard entry of this seat, if it is in [`players`](Self::players).
    pub fn player(&self, slot: SlotId) -> Option<&PlayerView> {
        if let Some(player) = self.players.get(usize::from(slot.index()))
            && player.slot == slot
        {
            return Some(player);
        }
        let at = self.players.binary_search_by_key(&slot, |p| p.slot).ok()?;
        self.players.get(at)
    }

    /// The authorized Scan state for `team`, if present in this snapshot.
    pub fn scan(&self, team: Team) -> Option<&ScanView> {
        self.scans.iter().find(|scan| scan.team == team)
    }
}

/// Public evidence about one boss. The selected respawn time and hidden unit are absent.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct LairView {
    /// Index into the current map's lair definitions.
    pub lair: u8,
    /// Most recent public death on the authoritative game clock.
    pub fell_at: Option<Tick>,
    /// Teams that have seen or heard him alive since that death. A side receives only its bit.
    pub alive_known_by: SeenBy,
    /// Number of public deaths, used to resolve the next respawn bounds.
    pub falls: u32,
    /// Exact respawn on the game clock, for the team with Prognosticate.
    pub predicted_respawn_at: Option<Tick>,
}
