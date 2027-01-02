//! What one side is allowed to know about the world right now.

use crate::{
    AbilityId, Aim, Angle, Attribute, Attributes, Beat, CreepTier, DenyEligibility, EffectId,
    EntityId, EventKind, Fixed, GameSpan, HeroId, Inflictor, ItemId, ItemSlot, NeutralId,
    ObjectiveKind, Order, PlayerId, ProjectileModel, RuneKind, SlotId, StatusFlags, Talents, Team,
    Tick, Ticks, UnitKind, Vec2,
};
use serde::{Deserialize, Serialize};

/// A body's active action stage, with no target identity or remaining-time disclosure.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ActionPhase {
    AttackWindup,
    AttackBackswing,
    CastPoint,
    Channel,
    CastBackswing,
}

/// The active action of a visible body, replacing separate cast, channel, and action-phase views.
///
/// `(unit, began)` identifies the action without leaking a counter across illusions. No duration,
/// time remaining, or target is carried; playback rate lives in [`ActivityView`](crate::ActivityView).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct UnitActionView {
    pub began: Tick,
    pub phase: ActionPhase,
    /// Where on the clock the phase would have begun at an even pace: constant while it runs.
    pub phase_zero: Beat,
    /// `None` where the viewer may not know the spell or item.
    pub inflictor: Option<Inflictor>,
}

/// Remaining and total duration of a running cooldown, charge refill, or timed effect.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CooldownView {
    pub left: Ticks,
    pub total: Ticks,
}

/// Effective cooldown and mana-cost scaling rates in basis points (10 000 is nominal).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CastRates {
    pub cooldown_bp: i32,
    pub item_cooldown_bp: i32,
    pub mana_cost_bp: i32,
}

/// Base stat breakdown for own-side HUD panels (green/red bonus deltas, spell amp, slow resist).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct StatPanelView {
    pub base_damage_min: i32,
    pub base_damage_max: i32,
    pub bonus_damage: i32,
    pub base_armor: Fixed,
    pub base_move_speed: Fixed,
    pub base_attack_range: Fixed,
    pub base_hp_regen: Fixed,
    pub base_mana_regen: Fixed,
    pub base_attributes: Option<Attributes>,
    pub spell_amp_bp: i32,
    pub slow_resist_bp: i32,
}

/// Current delivery errand state of a courier.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum CourierPhase {
    #[default]
    AtBase,
    ToHero,
    ToBase,
    ToSecretShop,
    ToOtherHero,
    /// Standing or moving on the map outside base without an active delivery/return/secret-shop errand.
    Waiting,
}

/// Own-side courier status for the HUD courier control widget.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct CourierView {
    pub phase: CourierPhase,
    pub auto_deliver: bool,
    pub carries_for_others: bool,
}

/// Publicly visible Aghanim's upgrades active on a hero body.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct UnitUpgrades {
    pub scepter: bool,
    pub shard: bool,
}

/// Private fields of a unit disclosed only to its own side, spectators, and cheat controllers.
#[derive(Serialize, Deserialize, Debug, Default, PartialEq, Eq, Hash)]
pub struct OwnUnitView {
    pub vision_radius: Fixed,
    pub true_sight_radius: Fixed,
    #[serde(
        deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_QUEUED_ORDERS }>"
    )]
    pub queue: Vec<Order>,
    #[serde(
        deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_HIDDEN_ABILITIES }>"
    )]
    pub hidden_abilities: Vec<AbilityView>,
    pub ability_layout_epoch: u32,
    pub active_item: Option<ItemSlot>,
    pub controllable_by: Option<u16>,
    pub deny: Option<DenyEligibility>,
    pub rates: CastRates,
    pub panel: Option<StatPanelView>,
    pub courier: Option<CourierView>,
}

/// Own-side runtime fields of an ability slot.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct OwnAbilityView {
    pub cooldown: Option<CooldownView>,
    pub mana_cost: i32,
    /// Effective cast reach in whole world units; `Some(0)` denotes global or no-target reach.
    pub range: Option<i32>,
    pub learnable: bool,
    pub enabled: bool,
    pub charges: u8,
    pub charge_restore: Option<CooldownView>,
}

/// One ability slot of a visible unit, enemy or friendly.
///
/// `level` stays outside `own` and is `None` for opposing units so a future rule change never
/// breaks the wire layout. Publicly visible form ranks live in [`UnitView::look`].
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AbilityView {
    /// Which ability sits in this slot.
    pub id: AbilityId,
    /// Current level, absent on the opposing side. Zero means unlearned.
    pub level: Option<u8>,
    /// How far it may be levelled.
    pub max_level: u8,
    /// How a cast of it is aimed.
    pub aim: Aim,
    /// Whether it works on its own and is never cast.
    pub passive: bool,
    /// Whether it is a toggle that is currently on.
    pub on: bool,
    /// Own-side runtime state; `None` on opposing units.
    pub own: Option<OwnAbilityView>,
}

/// An effect currently on a visible unit.
///
/// As in Dota, it shows who put it on and with what while the viewer sees
/// that unit: the id it names is one of [`WorldView::units`].
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct EffectView {
    pub id: EffectId,
    /// Viewer-local stable instance key distinguishing concurrent effects of the same id.
    pub key: u32,
    /// Remaining and total duration, absent for timeless effects.
    pub time: Option<CooldownView>,
    /// How many are held. Absent for one that is not counted. Zero for an
    /// aura's effect that a Break on its source disables while it holds.
    pub stacks: Option<u32>,
    /// The unit that put it on, its bearer for an innate. Absent for one no
    /// unit put on and when that unit is not in the view.
    pub caster: Option<EntityId>,
    /// The ability, item, or map rule it came from.
    pub inflictor: Option<Inflictor>,
    /// The [`StatusFlags::CONTROLS`] this effect currently enforces after immunity.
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

/// Own-side runtime fields of an item slot.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct OwnItemView {
    pub cooldown: Option<CooldownView>,
    pub mute_left: Ticks,
    pub mana_cost: i32,
    /// Effective cast reach in whole world units; `Some(0)` denotes global or no-target reach.
    pub range: Option<i32>,
    /// Ticks until the next passive charge restores (zero when not recharging).
    pub recharge_left: Ticks,
    pub selling: bool,
    pub locked: bool,
    pub disassembly: Option<Disassembly>,
    pub sell_price: Option<i32>,
    /// Ticks remaining before a stored Bottle rune activates automatically.
    pub rune_left: Option<Ticks>,
}

/// One item slot of a visible unit.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ItemView {
    /// Which item sits in this slot.
    pub id: ItemId,
    /// Physical item level, counted from one.
    pub level: u8,
    /// Charges left. Absent for an item that has no charges at all.
    pub charges: Option<u8>,
    /// Which attribute it is set to. Absent for an item that is not set to one.
    pub mode: Option<Attribute>,
    /// How a use of it is aimed. Absent for one that cannot be used at all.
    pub aim: Option<Aim>,
    /// The seat that bought it.
    pub owner: SlotId,
    /// What a Ward Dispenser holds of each kind. Absent for any other item.
    pub dispenser: Option<DispenserView>,
    /// The rune kind a Bottle currently holds (timer lives in [`OwnItemView::rune_left`]).
    pub rune: Option<RuneKind>,
    /// Remaining lifetime after pickup; absent for an item that does not expire.
    pub expires_in: Option<Ticks>,
    /// Toggle state for switchable items (Radiance, Armlet, Berserker's Sabatons); absent otherwise.
    pub on: Option<bool>,
    /// Own-side runtime state; `None` on opposing units.
    pub own: Option<OwnItemView>,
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
/// pools are and whatever their sight. Tier and next-growth countdown are derived
/// purely from the match clock via `dotaoss_core`.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PoolView {
    /// The pool, as the unit of kind [`UnitKind::LotusPool`] in [`WorldView::units`].
    pub id: EntityId,
    /// How many lotuses it holds.
    pub lotuses: u8,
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
    /// The absolute game-clock tick at which this rune's spawner replaces it.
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
    /// Which sides see it. Told only in a view of the whole map; absent in a
    /// side's view.
    pub seen_by: Option<SeenBy>,
    /// Physical item level, counted from one.
    pub level: u8,
}

/// Which sides' views hold something: what Dota's spectator vision toggle
/// reads. Told only in a view of the whole map, never in a side's view.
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
#[derive(Serialize, Deserialize, Debug, PartialEq, Eq, Hash)]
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
    /// Displayed attack damage (base plus flat bonus, matching the HUD readout).
    /// When percentage modifiers scale a swing, use [`attack_damage_min`](Self::attack_damage_min)
    /// and [`attack_damage_max`](Self::attack_damage_max) for the actual damage roll range.
    pub attack_damage: i32,
    /// Attack range in world units, edge to edge of the [`bound`](Self::bound)s.
    pub attack_range: Fixed,
    /// Duration between the start of one attack and the next, after attack speed.
    pub attack_time: GameSpan,
    /// Duration from the start of an attack to the hit, after attack speed.
    pub attack_point: GameSpan,
    /// Exact attack speed, where 100.0 is the unit's own pace and 200.0 is twice it.
    pub attack_speed: Fixed,
    pub armor: Fixed,
    /// Magic resistance as a fraction, where 1.0 is total immunity.
    pub magic_resist: Fixed,
    /// Collision size: how near another body's centre may come, less that
    /// body's own, in world units. Zero for what has no body.
    pub collision: Fixed,
    /// Bound radius: where its edge is for attack range, cast range and
    /// areas, in world units.
    pub bound: Fixed,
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
    /// Effects currently on the unit, timed and counted alike.
    #[serde(
        deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_EFFECTS_PER_UNIT }>"
    )]
    pub effects: Vec<EffectView>,
    /// The least damage a swing draws, before the target's armor and attack class.
    pub attack_damage_min: i32,
    /// The most damage a swing draws, on the same terms.
    pub attack_damage_max: i32,
    /// Health regained each second, all sources summed. Q16.16 points per second.
    pub hp_regen: Fixed,
    /// Mana regained each second, on the same terms as `hp_regen`.
    pub mana_regen: Fixed,
    /// What a hero's town portal slot holds. Absent for an empty slot and for anything but a hero.
    pub town_portal: Option<ItemView>,
    /// Which neutral creep this is, when `kind` is [`UnitKind::CreepNeutral`].
    pub neutral_creep: Option<NeutralId>,
    /// Status resistance as a fraction.
    pub status_resist: Fixed,
    /// Evasion as a fraction.
    pub evasion: Fixed,
    /// Which sides' views hold it. Told only in a view of the whole map; absent in a side's view.
    pub seen_by: Option<SeenBy>,
    /// Exact health for hit-count units (courier, ward). Absent for any other unit.
    pub hit_health: Option<Fixed>,
    /// Extra sight this unit grants the named team, independently of its own sight and allegiance.
    pub vision_grant: Option<(Team, Fixed)>,
    /// The countdown a side runs by standing near this map objective.
    pub gathering: Option<GatheringView>,
    /// The side a neutral map objective is lit for while it is (a Watcher).
    pub lit_for: Option<Team>,
    /// The visible phase and elevation of forced movement, with no controller handle.
    pub forced: Option<ForcedView>,
    /// The tier of a lane creep at spawn; absent on other units.
    pub creep_tier: Option<CreepTier>,
    /// The body's equipped neutral artifact and/or enchantment, if any.
    pub neutral: Option<NeutralEquipmentView>,
    /// Whether this viewer is shown the unit as an illusion.
    pub is_illusion: bool,
    /// The damage barriers it wears, in the order they soak within a kind.
    #[serde(
        deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_BARRIERS_PER_UNIT }>"
    )]
    pub barriers: Vec<BarrierView>,
    /// Effective public activity modifiers and animation playback rate.
    pub activity: crate::ActivityView,
    /// What created a summon, when the appearance identifies its source.
    pub summoned_by: Option<Inflictor>,
    /// Which unit of Dota's it is, whose model and animations it wears.
    pub template: Option<crate::UnitTemplateId>,
    /// Whether this map objective is currently ready for interaction by each side.
    pub objective_ready: Option<crate::ObjectiveReadiness>,
    /// Active action stage of the body (attack, cast, channel, backswing).
    pub action: Option<UnitActionView>,
    /// Visible host that this unit is latched to or occupies (`None` for enemy Infest).
    pub host: Option<EntityId>,
    /// Publicly visible model rank/appearance variant within its template (e.g. Tiny Grow, Dragon Form).
    pub look: u8,
    /// Publicly visible Aghanim's upgrades active on this hero.
    pub upgrades: UnitUpgrades,
    /// Own-side private unit state; `None` on opposing units.
    pub own: Option<OwnUnitView>,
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
    /// Shoved along the ground by a knockback or an item's push, with no height.
    Pushed,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ForcedView {
    pub phase: ForcedPhase,
    pub height: Fixed,
    /// The ability or item driving this forced motion.
    pub inflictor: Option<Inflictor>,
}

/// A swing under way that has not struck yet.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SwingView {
    /// Whom it strikes. Always one of [`WorldView::units`].
    pub target: EntityId,
    /// Ticks until it strikes at the current attack speed, unless broken off first. At least 1.
    pub strike_in: Ticks,
}

/// Whom a unit in the view fights, and how firmly it holds to that.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AggroView {
    /// The unit this describes.
    pub unit: EntityId,
    /// Whom it is set on.
    pub target: Option<EntityId>,
    /// Its swing in the windup.
    pub swing: Option<SwingView>,
    /// Whether this neutral walks back to its camp and takes nothing on.
    pub returning: bool,
    /// Ticks a lane creep keeps its target after an enemy hero's attack order drew it.
    pub held_for: Option<Ticks>,
    /// Ticks before an attack order may draw aggro again.
    pub draw_wait: Option<Ticks>,
    /// Whether the unit has begun to swing at [`target`](Self::target).
    pub engaged: bool,
    /// Whether an enemy its side sees stands in reach of the hero.
    pub aggressive: bool,
    /// Whether the hero walks up to a low-health enemy hero to attack it.
    pub chasing: bool,
}

/// A missile in flight, or what an ability shows where it stands.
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
    /// Who let it go, or whose ability shows it. Absent when not in the view.
    pub source: Option<EntityId>,
    /// Whom it homes on. Absent when not homing or when not in the view.
    pub target: Option<EntityId>,
    /// The ability or item it belongs to. Absent for a plain attack.
    pub inflictor: Option<Inflictor>,
    /// Which sides' views hold it. Told only in a view of the whole map.
    pub seen_by: Option<SeenBy>,
    /// How an attack's missile looks.
    pub model: Option<ProjectileModel>,
    /// Whether a disjoint by the target can remove this projectile.
    pub disjointable: bool,
    /// Whether it follows a unit.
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
    pub origin: Option<Vec2>,
}

/// A tether as seen by one side, even when both its head and source are hidden.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TetherView {
    pub id: EntityId,
    pub inflictor: Inflictor,
    pub viewer: Team,
    pub source: Option<EntityId>,
    pub head: Option<TetherHead>,
    #[serde(
        deserialize_with = "crate::bounded::seq::<_, _, { crate::game_limits::MAX_TETHER_SPANS }>"
    )]
    pub spans: Vec<TetherSpan>,
}

/// The abilities and items of a seat whose hero is dead.
#[derive(Serialize, Deserialize, Debug, PartialEq, Eq, Hash)]
pub struct Kit {
    #[serde(
        deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_ABILITY_SLOTS }>"
    )]
    pub abilities: Vec<AbilityView>,
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::HERO_ITEM_SLOTS }>")]
    pub items: Vec<Option<ItemView>>,
    pub town_portal: Option<ItemView>,
    pub sellable_slots: u32,
    pub reincarnating: bool,
    pub neutral: Option<NeutralEquipmentView>,
    pub max_hp: i32,
    pub max_mana: i32,
    pub recap: Option<DeathRecap>,
}

/// What dealt damage, as a [`DeathRecap`] names it.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RecapAttacker {
    Hero(HeroId),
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
    pub player: Option<SlotId>,
    pub level: u8,
}

/// What one ability or item did to the fallen hero within a [`RecapRow`].
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RecapEntry {
    pub source: Inflictor,
    pub damage: i32,
}

/// One source's share of a [`DeathRecap`].
#[derive(Serialize, Deserialize, Debug, PartialEq, Eq, Hash)]
pub struct RecapRow {
    pub attacker: RecapAttacker,
    pub attack: i32,
    #[serde(
        deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_RECAP_ENTRIES }>"
    )]
    pub entries: Vec<RecapEntry>,
    pub total: i32,
}

/// Dota's kill cam for one fall of a hero.
#[derive(Serialize, Deserialize, Debug, PartialEq, Eq, Hash)]
pub struct DeathRecap {
    pub fell_at: Tick,
    pub killer: RecapKiller,
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_RECAP_ROWS }>")]
    pub rows: Vec<RecapRow>,
    pub physical: i32,
    pub magical: i32,
    pub pure: i32,
    pub total: i32,
}

/// One enchantment option offered in a neutral crafting choice.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NeutralEnchantmentView {
    pub item: ItemId,
    pub level: u8,
}

/// One tier row of a seat's private Madstone balance and neutral crafting pool/offer.
#[derive(Serialize, Deserialize, Debug, Default, PartialEq, Eq, Hash)]
pub struct NeutralOfferView {
    /// 1-based neutral tier this row describes (`1..=4`).
    pub tier: u8,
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
    /// Offered or rolled artifact items for this tier, in selection index order.
    #[serde(
        deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_NEUTRAL_ARTIFACTS }>"
    )]
    pub artifacts: Vec<ItemId>,
    /// Offered or rolled enchantments for this tier, in selection index order.
    #[serde(
        deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_NEUTRAL_ENCHANTMENTS }>"
    )]
    pub enchantments: Vec<NeutralEnchantmentView>,
    /// Artifact previously crafted for this tier, if any.
    pub selected_artifact: Option<ItemId>,
    /// Enchantment previously crafted for this tier, if any.
    pub selected_enchantment: Option<NeutralEnchantmentView>,
}

/// A Scan that is looking: where, for how long still, and what its latest look found.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RadarView {
    pub at: Vec2,
    pub ticks_left: Ticks,
    pub found: bool,
}

/// One side's Scan state: shared charges and active radars.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
pub struct ScanView {
    pub team: Team,
    pub charges: u8,
    pub next_charge_in: Option<Ticks>,
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_SCAN_RADARS }>")]
    pub radars: Vec<RadarView>,
}

/// Own-side runtime fields of a hero's neutral slot.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct OwnNeutralView {
    pub cooldown: Option<CooldownView>,
    pub mana_cost: i32,
    pub range: Option<i32>,
    pub on: Option<bool>,
    pub crafted_tier: Option<u8>,
}

/// The equipped neutral artifact (slot 16) and/or enchantment (slot 17), held independently.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NeutralEquipmentView {
    pub artifact: Option<ItemId>,
    pub enchantment: Option<NeutralEnchantmentView>,
    /// Own-side runtime state; `None` on opposing units.
    pub own: Option<OwnNeutralView>,
}

/// Own-side private economy, bag, and progression fields of a seat.
#[derive(Serialize, Deserialize, Debug, Default, PartialEq, Eq, Hash)]
pub struct OwnPlayerView {
    pub xp: i32,
    pub gold: i32,
    pub reliable_gold: i32,
    pub net_worth: i32,
    pub creep_score: CreepScore,
    pub buyback: BuybackView,
    pub backpack: BackpackView,
    pub upgrades: HeroUpgrades,
    #[serde(
        deserialize_with = "crate::bounded::option_seq::<_, _, { crate::limits::STASH_SLOTS }>"
    )]
    pub stash: Option<Vec<Option<ItemView>>>,
    pub kit: Option<Kit>,
    /// Current mana of the dead hero for the dead HUD (`kit_mana / kit.max_mana`).
    pub kit_mana: Option<i32>,
    #[serde(
        deserialize_with = "crate::bounded::option_seq::<_, _, { crate::limits::COURIER_ITEM_SLOTS }>"
    )]
    pub courier_bag: Option<Vec<Option<ItemView>>>,
    pub courier_respawn_left: Option<Ticks>,
    /// Per-tier rolled pools and active craft offer (all tiers when neutral items are enabled).
    #[serde(
        deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_NEUTRAL_TIERS }>"
    )]
    pub neutral_offers: Vec<NeutralOfferView>,
}

/// The scoreboard entry for one seat.
///
/// Present for every seat in the match, including enemies. Private fields live in [`Self::own`].
#[derive(Serialize, Deserialize, Debug, PartialEq, Eq, Hash)]
pub struct PlayerView {
    pub slot: SlotId,
    pub team: Team,
    pub hero: HeroId,
    pub unit: Option<EntityId>,
    pub level: u8,
    pub kills: u16,
    pub deaths: u16,
    pub assists: u16,
    pub respawn_left: Ticks,
    pub seen_at: Option<Tick>,
    pub bought_back_at: Option<Tick>,
    pub abandoned: bool,
    /// Whether this seat currently has a live connection (false when disconnected or abandoned).
    pub connected: bool,
    /// Own-side private state; `None` for opposing seats.
    pub own: Option<OwnPlayerView>,
}

/// Upgrades already consumed by one hero.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct HeroUpgrades {
    pub shard: bool,
    pub scepter_blessing: bool,
    pub moon_shard: bool,
    pub scepter_option: u8,
    pub shard_option: u8,
}

/// A seat's buyback state, as its own side is told it. Cost is derived from net worth via `dotaoss_core`.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct BuybackView {
    pub ready_at: Tick,
    pub respawn_penalty: Ticks,
}

/// Compact own-side information for predicting the backpack grace of an item new to its hero.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct BackpackView {
    pub used: u16,
    pub grace_left: [u8; crate::limits::BACKPACK_SLOTS],
}

/// A seat's creep score.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct CreepScore {
    pub last_hits: u16,
    pub denies: u16,
}

/// How late one seat's orders take effect, as the server measured it.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct OrderDelayView {
    pub slot: SlotId,
    pub ticks: Ticks,
    pub settled: Option<OrderSettlement>,
}

/// An authoritative input settlement, scoped to the greeted connection.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct OrderSettlement {
    pub connection: Option<PlayerId>,
    pub sequence: u32,
    pub seen: Option<Tick>,
    pub tick: Tick,
}

/// One tick whose snapshot a connection was never sent, with the events of it
/// the connection may know.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SkippedTick {
    pub tick: Tick,
    #[serde(
        deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_EVENTS_PER_BATCH }>"
    )]
    pub events: Vec<EventKind>,
}

/// What one side's shop has left of an item sold from a limited stock.
/// Maximum stock is derived purely from item data via `dotaoss_core`.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StockView {
    pub team: Team,
    pub item: ItemId,
    pub left: u8,
    pub restock_left: Ticks,
}

/// One side's Glyph of Fortification.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct GlyphView {
    pub team: Team,
    pub active_for: Ticks,
    pub ready_after: Option<Ticks>,
    pub charges: Option<u8>,
}

/// A teleport being channelled, as both sides see its destination.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TeleportView {
    pub slot: SlotId,
    pub team: Team,
    pub building: EntityId,
    pub destination: Vec2,
    pub ticks_left: Ticks,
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
    pub attribute_bonus: u8,
    pub may_learn: Option<Talents>,
    pub may_learn_attribute_bonus: Option<bool>,
}

/// Temporary global lighting override.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TimeOfDayOverride {
    Day,
    Night,
}

/// Authoritative match clock state: signed game ticks relative to the horn, pause flag,
/// day/night cycle clock, and any temporary global lighting override.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct MatchClock {
    /// Signed ticks relative to the horn (negative during pregame).
    pub game: i32,
    /// Whether the match is currently paused.
    pub paused: bool,
    /// Day/night cycle clock ticks (including any cheat day/night shift).
    pub day: Ticks,
    /// Temporary global lighting override (e.g. Supernova, Dark Ascension, Eclipse).
    pub light: Option<TimeOfDayOverride>,
}

/// Gameplay creation kind of a planted tree.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TreeKind {
    #[default]
    Ordinary,
    Acorn,
}

/// One planted tree disclosed to this perspective, with viewer-local stable identity.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PlantedTreeView {
    pub id: u32,
    pub pos: Vec2,
    pub kind: TreeKind,
}

/// Geometric shape of an active ground zone.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ZoneShape {
    Circle { radius: i32 },
    Ring { inner: i32, outer: i32 },
    Wall { end: Vec2, half_width: i32 },
}

/// An active ground effect currently disclosed to this perspective.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct GroundZoneView {
    /// Viewer-local identity so hidden enemy zones never leak their count.
    pub id: u32,
    pub inflictor: Inflictor,
    pub team: Team,
    pub at: Vec2,
    pub shape: ZoneShape,
    pub host: Option<EntityId>,
    pub remaining: Ticks,
    pub formation: Ticks,
}

/// One temporary or dynamic sight source lighting the map for a side: explicit fog-of-war
/// viewers (`AddFOWViewer`) as well as dynamic sight sources (projectiles, zones, Sun Strike,
/// and post-death vision) whose `until` is the next tick.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SightView {
    pub team: Team,
    pub at: Vec2,
    pub radius: i32,
    pub until: Tick,
    pub flying: bool,
    pub true_sight: Fixed,
}

/// An active paired hero portal (e.g. Underlord's Fiend's Gate) disclosed to this perspective.
///
/// Only portals visible to the viewer (own team, or at least one endpoint in sight) are included
/// in [`WorldView::portals`]. For opposing viewers seeing only one end, the unseen end's
/// coordinates are replaced with the seen end's coordinates and its handle in `endpoints` is
/// `None`. Visible Fiend's Gate portals expose their remaining duration (`remaining`), matching
/// the visible portal entity lifetime in Dota.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PortalView {
    pub team: Team,
    pub entry: Vec2,
    pub exit: Vec2,
    pub endpoints: [Option<EntityId>; 2],
    pub remaining: Ticks,
}

/// Pause timers are measured in 30 Hz ticks while the simulation is stopped.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct PauseView {
    pub paused_by: Option<SlotId>,
    pub resume_countdown: Ticks,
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
    /// Health and mana regeneration is enabled (`DemoRegen`).
    pub regen: bool,
    /// Hero experience gain is enabled (`DemoXp`).
    pub xp: bool,
}

/// Public evidence about one map boss (Roshan or Tormentor).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct LairView {
    /// Which boss objective this row describes.
    pub objective: ObjectiveKind,
    /// Index into the current map's lair definitions (or `0` for Tormentor).
    pub lair: u8,
    /// Most recent public death on the authoritative game clock.
    pub fell_at: Option<Tick>,
    /// Teams that have seen or heard it alive since that death. A side receives only its bit.
    pub alive_known_by: SeenBy,
    /// Number of public deaths, used to resolve the next respawn bounds.
    pub falls: u32,
    /// Exact respawn on the game clock, for the team with Prognosticate.
    pub predicted_respawn_at: Option<Tick>,
}

/// Open post-freeze extension point for facts added in future minor revisions of Protocol v2.
///
/// Internal visibility and handle-translation matches omit `_` so any future appended variant
/// must declare its visibility audience and entity-handle remapping before the crate compiles.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum LaterFact {
    /// Reserved variant 0 so wire layout reflection records `LaterFact` as an enum before the
    /// first post-freeze minor revision appends a real fact. Never emitted on the wire.
    Reserved,
    /// Total duration of the channel currently held by `unit`. When the duration depends on a
    /// target's status resistance (`resisted_by`), the fact is disclosed only to viewers that see
    /// both `unit` and that target.
    ChannelTotal {
        unit: EntityId,
        total: Ticks,
        resisted_by: Option<EntityId>,
    },
    /// Effective Area of Effect bonus carried by `unit`: flat world units added first, then percent.
    AoeBonus {
        unit: EntityId,
        team: Team,
        units: Fixed,
        pct: i32,
    },
    /// Additional active teleport channel for a seat that already has a primary row in
    /// [`WorldView::teleports`] (e.g. Tempest Double, Meepo clone, or Spirit Bear). Carried only
    /// in fogless spectator/replay views so team projection can filter all active channels by
    /// sight before deduplicating to one row per seat.
    ExtraTeleport(TeleportView),
}

/// Everything one team is allowed to know, as of one tick.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct WorldView {
    pub tick: Tick,
    pub viewer: Option<Team>,
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_VIEW_UNITS }>")]
    pub units: Vec<UnitView>,
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_PROJECTILES }>")]
    pub projectiles: Vec<ProjectileView>,
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_SEATS }>")]
    pub players: Vec<PlayerView>,
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_STATIC_TREES }>")]
    pub felled_trees: Vec<u32>,
    #[serde(
        deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_PLANTED_TREES }>"
    )]
    pub planted_trees: Vec<PlantedTreeView>,
    #[serde(
        deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_SNAPSHOT_LOOT }>"
    )]
    pub loot: Vec<LootView>,
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_VIEW_UNITS }>")]
    pub aggro: Vec<AggroView>,
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_SEATS }>")]
    pub order_delays: Vec<OrderDelayView>,
    #[serde(deserialize_with = "crate::bounded::skipped_ticks")]
    pub skipped_ticks: Vec<SkippedTick>,
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_VIEW_STOCK }>")]
    pub stock: Vec<StockView>,
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_SEATS }>")]
    pub talents: Vec<TalentView>,
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_SEATS }>")]
    pub teleports: Vec<TeleportView>,
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_SEATS }>")]
    pub glyphs: Vec<GlyphView>,
    /// Authoritative game clock, pause state, day/night clock, and temporary lighting override.
    pub clock: MatchClock,
    /// Authoritative team kill scores `[Radiant, Dire]`.
    pub scores: [u16; 2],
    #[serde(
        deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_SNAPSHOT_RUNES }>"
    )]
    pub runes: Vec<RuneView>,
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_LOTUS_POOLS }>")]
    pub pools: Vec<PoolView>,
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_LAIRS }>")]
    pub lairs: Vec<LairView>,
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, { crate::game_limits::MAX_TETHERS }>")]
    pub tethers: Vec<TetherView>,
    pub cheats: Option<CheatSwitches>,
    pub predicted_power_rune: Option<Vec2>,
    #[serde(
        deserialize_with = "crate::bounded::seq::<_, _, { crate::game_limits::MAX_RELOCATE_WARNINGS }>"
    )]
    pub relocate_warnings: Vec<RelocateWarning>,
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, { crate::MAX_GROUND_ZONES_VIEW }>")]
    pub ground_zones: Vec<GroundZoneView>,
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_PORTALS }>")]
    pub portals: Vec<PortalView>,
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_SIGHTS }>")]
    pub sights: Vec<SightView>,
    pub pause: Option<PauseView>,
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, 2>")]
    pub scans: Vec<ScanView>,
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_LATER_FACTS }>")]
    pub later: Vec<LaterFact>,
}

impl PlayerView {
    /// The unreliable share of the unspent gold: what it holds beyond its
    /// [`reliable_gold`](Self::reliable_gold), clamped to non-negative. Absent on opposing seats.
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

    /// The non-negative game-clock tick, given the match's pregame length.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "clamped explicitly to 0..=u32::MAX"
    )]
    pub fn game_tick(&self, pregame: Ticks) -> Tick {
        let raw = i64::from(self.clock.game).saturating_add(i64::from(pregame.count()));
        Tick::new(raw.clamp(0, i64::from(u32::MAX)) as u32)
    }

    /// The tick the time of day is read off (`dotaoss_core::time_of_day`).
    pub const fn day_tick(&self) -> Tick {
        Tick::new(self.clock.day.count())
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
