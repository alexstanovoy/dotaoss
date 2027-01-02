//! Order checks on exact facts, shared by world validation and view readers.

#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unreachable,
    clippy::todo,
    clippy::unimplemented,
    clippy::indexing_slicing,
    clippy::string_slice,
    clippy::get_unwrap,
    clippy::arithmetic_side_effects,
    clippy::integer_division,
    clippy::cast_possible_truncation,
    clippy::unchecked_time_subtraction,
    clippy::panic_in_result_fn,
    clippy::allow_attributes_without_reason,
    clippy::disallowed_methods
)]
#![cfg_attr(
    test,
    allow(
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing,
        clippy::string_slice,
        clippy::arithmetic_side_effects,
        clippy::integer_division,
        clippy::cast_possible_truncation,
        clippy::unchecked_time_subtraction,
        clippy::panic_in_result_fn,
        clippy::disallowed_methods,
        reason = "tests assert by panicking",
    )
)]

use crate::{AbilityDef, Behavior, ItemDef, TargetTeam};
use dotaoss_proto::{
    AbilityId, ActionPhase, ActivityFlags, ActivityView, Aim, AttackTarget, EffectId, EntityId,
    Fixed, HeroUpgrades, Inflictor, ItemId, ItemSlot, NavTarget, Order, QueueMode, RejectReason,
    SlotId, StatusFlags, Target, Team, UnitView, Vec2,
};

/// What an alternate press (double-tap or self-cast) of an ability or item slot resolves to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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

/// What an order asks of the body it is given to, by the behaviour flags of what it casts or uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrderClass {
    /// Stop or Hold Position.
    Halt,
    /// Nothing: a skill point, the shop, the bag.
    Bodiless,
    /// A cast of an ability or a use of an item.
    Cast(CastFlags),
    /// A walk, an attack, an errand.
    Body,
}

/// How a cast or a use goes off beside what its unit is doing: Dota's behaviour flags.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CastFlags {
    /// `DOTA_ABILITY_BEHAVIOR_TOGGLE`: it switches something on or off.
    pub toggle: bool,
    /// `DOTA_ABILITY_BEHAVIOR_IMMEDIATE`: it needs neither the body nor a cast point.
    pub immediate: bool,
    /// `DOTA_ABILITY_BEHAVIOR_IGNORE_CHANNEL`
    pub ignores_channel: bool,
    /// `DOTA_ABILITY_BEHAVIOR_IGNORE_PSEUDO_QUEUE`: it is cast through a stun, and waits for
    /// nothing at all.
    pub never_waits: bool,
    /// Cast or item use that runs alongside an active channel without ending or waiting for it
    /// (such as Oblivion Savant casting non-channeled spells during a channel).
    pub keeps_channel: bool,
    /// Immediate unit-targeted item use: deferred by `ReplaceQueued` during a teleport, but
    /// kept alongside an active channel when run immediately (`QueueMode::Now`).
    pub unit_immediate: bool,
}

impl OrderClass {
    /// A cast of `def`, which `through_stun` says a stun does not stop: an upgrade may lend an
    /// ability that.
    #[must_use]
    pub const fn of_ability(def: &AbilityDef, through_stun: bool) -> Self {
        Self::Cast(CastFlags {
            // Bulwark is raised and lowered like a toggle, but Dota's script makes it a cast.
            toggle: def.toggle() && !matches!(def.id, AbilityId::BULWARK),
            immediate: def.immediate(),
            ignores_channel: def.ignores_channel(),
            never_waits: through_stun,
            keeps_channel: false,
            unit_immediate: false,
        })
    }

    #[must_use]
    pub const fn of_item(def: &ItemDef) -> Self {
        Self::of_item_at(def, false)
    }

    /// An item use whose target may be a unit. Immediate unit-targeted item uses leave an
    /// active channel running alongside them when executed immediately.
    #[must_use]
    pub const fn of_item_at(def: &ItemDef, aimed_at_unit: bool) -> Self {
        let unit_immediate = aimed_at_unit
            && def.behavior.has(Behavior::IMMEDIATE)
            && def.point == u32::MIN
            && def.backswing == u32::MIN
            && def.duration == u32::MIN;
        Self::Cast(CastFlags {
            toggle: def.behavior.has(Behavior::TOGGLE),
            immediate: def.immediate,
            ignores_channel: def.ignores_channel,
            never_waits: false,
            keeps_channel: false,
            unit_immediate,
        })
    }

    /// Marks a cast order as keeping an active channel running alongside it.
    #[must_use]
    pub const fn with_keeps_channel(self, keeps: bool) -> Self {
        match self {
            Self::Cast(mut cast) => {
                cast.keeps_channel |= keeps;
                Self::Cast(cast)
            }
            other => other,
        }
    }

    /// What an order asks of `unit`, as its own side sees it. An empty slot asks for a cast.
    #[must_use]
    pub fn observed(unit: &UnitView, order: &Order) -> Self {
        let unknown = Self::Cast(CastFlags::default());
        let oblivion = has_oblivion_savant(unit);
        match *order {
            Order::Move {
                target: NavTarget::None,
            }
            | Order::Attack {
                target: AttackTarget::None,
            } => Self::Halt,
            Order::Move { .. }
            | Order::MoveDirection { .. }
            | Order::Patrol { .. }
            | Order::Attack { .. }
            | Order::Put { .. }
            | Order::Take { .. } => Self::Body,
            Order::Cast { slot, .. } => unit
                .abilities
                .get(usize::from(slot.index()))
                .and_then(|ability| Some((ability, crate::ability_def(ability.id)?)))
                .map_or(unknown, |(ability, def)| {
                    let keeps = oblivion
                        && def.id != AbilityId::LIFE_DRAIN
                        && !def.behavior.has(Behavior::CHANNELLED);
                    Self::of_ability(def, crate::admission::casts_through_stun(unit, ability))
                        .with_keeps_channel(keeps)
                }),
            Order::Use { slot, target } => {
                held_item(unit, slot)
                    .and_then(crate::item_def)
                    .map_or(unknown, |def| {
                        let keeps = oblivion
                            && !def.behavior.has(Behavior::CHANNELLED)
                            && def.scroll().is_none();
                        Self::of_item_at(def, matches!(target, Target::Unit(_)))
                            .with_keeps_channel(keeps)
                    })
            }
            _ => Self::Bodiless,
        }
    }

    /// Whether it leaves a channel under way be when run immediately: a toggle, an immediate
    /// cast that ignores channels, an immediate unit-targeted item use, or a cast explicitly
    /// permitted alongside channels.
    #[must_use]
    pub const fn keeps_channel(self) -> bool {
        match self {
            Self::Bodiless => true,
            Self::Cast(cast) => {
                cast.toggle
                    || cast.keeps_channel
                    || cast.unit_immediate
                    || (cast.immediate && cast.ignores_channel)
            }
            Self::Halt | Self::Body => false,
        }
    }

    /// Whether it runs beside a channel without waiting for [`QueueMode::ReplaceQueued`]: toggles,
    /// casts explicitly allowed beside channels, and immediate casts that ignore channels.
    const fn bypasses_teleport_wait(self) -> bool {
        match self {
            Self::Bodiless | Self::Halt => true,
            Self::Cast(cast) => {
                cast.toggle || cast.keeps_channel || (cast.immediate && cast.ignores_channel)
            }
            Self::Body => false,
        }
    }

    /// Whether it goes off in spite of a channel under way and ends it, rather than wait for it:
    /// what ignores channels without being immediate (Refresher Orb), and what waits for nothing
    /// (Borrowed Time).
    const fn overrides_channel(self) -> bool {
        match self {
            Self::Cast(cast) => {
                !self.bypasses_teleport_wait() && (cast.ignores_channel || cast.never_waits)
            }
            Self::Halt | Self::Bodiless | Self::Body => false,
        }
    }

    const fn immediate(self) -> bool {
        matches!(
            self,
            Self::Cast(CastFlags {
                immediate: true,
                ..
            })
        )
    }

    const fn never_waits(self) -> bool {
        matches!(
            self,
            Self::Cast(CastFlags {
                never_waits: true,
                ..
            })
        )
    }
}

/// What a unit is in the middle of when an order comes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BodyState {
    /// Stunned, or held as a stun holds.
    pub stunned: bool,
    /// In the cast point of a cast.
    pub casting: bool,
    pub channelling: bool,
    /// Not done with the order in hand, whatever it is.
    pub busy: bool,
    /// With orders queued behind the one in hand.
    pub queued: bool,
}

/// What becomes of an accepted order when it is given. None is ever dropped: it is carried out,
/// or it waits and is carried out, or refused with a reason, once what it waits for is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Disposition {
    /// It is carried out at once. A channel under way runs on beside it when `keep_channel`, and
    /// ends otherwise.
    RunNow { keep_channel: bool },
    /// It waits for the stun or the cast point: a cast behind casts already waiting, any other
    /// order in place of whatever waits.
    Wait,
    /// It waits for the order or the channel in hand in place of what is queued, of which a cast
    /// leaves the other immediate casts.
    ReplaceQueue,
    /// It waits behind everything queued.
    Enqueue,
}

/// The precedence of orders over what a unit is doing, read off Dota 7.42a: a stop always goes
/// through, and so does what is cast through a stun; a stun holds everything else; toggles and
/// what is immediate and ignores channels never wait for one and never end one; what only ignores
/// channels ends the channel it does not wait for; the rest interrupts, or waits when
/// [`QueueMode::ReplaceQueued`] asks it to.
#[must_use]
pub const fn dispose(order: OrderClass, body: BodyState, queue: QueueMode) -> Disposition {
    let keep_channel = order.keeps_channel();
    if matches!(order, OrderClass::Bodiless) {
        return Disposition::RunNow { keep_channel };
    }
    if matches!(queue, QueueMode::Append) && (body.busy || body.queued) {
        return Disposition::Enqueue;
    }
    if matches!(order, OrderClass::Halt) {
        return Disposition::RunNow { keep_channel };
    }
    if matches!(queue, QueueMode::ReplaceQueued)
        && body.busy
        && !order.bypasses_teleport_wait()
        && !(body.channelling && order.overrides_channel())
    {
        return Disposition::ReplaceQueue;
    }
    if !order.never_waits() && (body.stunned || (body.casting && !order.immediate())) {
        return Disposition::Wait;
    }
    Disposition::RunNow { keep_channel }
}

fn has_oblivion_savant(unit: &UnitView) -> bool {
    !unit.is_illusion
        && (unit
            .abilities
            .iter()
            .any(|ab| ab.id == AbilityId::OBLIVION_SAVANT && ab.level.is_none_or(|lvl| lvl > 0))
            || unit.hidden_abilities().iter().any(|ab| {
                ab.id == AbilityId::OBLIVION_SAVANT && ab.level.is_none_or(|lvl| lvl > 0)
            }))
}

fn held_item(unit: &UnitView, slot: ItemSlot) -> Option<ItemId> {
    if slot == ItemSlot::NEUTRAL {
        return unit.neutral.and_then(|equipped| equipped.artifact);
    }
    crate::admission::item_in(unit, slot).map(|item| item.id)
}

/// Whether a unit channels a teleport, as its own side sees it: a scroll or its boots, or an
/// ability of Dota's Teleport Classification ([`AbilityDef::teleport`]).
#[must_use]
pub fn channels_teleport(unit: &UnitView) -> bool {
    let Some(action) = unit.action else {
        return false;
    };
    if action.phase != ActionPhase::Channel {
        return false;
    }
    match action.inflictor {
        Some(Inflictor::Ability(id)) => crate::ability_def(id).is_some_and(|def| def.teleport),
        Some(Inflictor::Item(id)) => crate::item_def(id).is_some_and(|def| def.scroll().is_some()),
        Some(Inflictor::MapRule(_)) => false,
        None => unit.active_item().is_some_and(|slot| {
            // The scroll's own slot is empty once the last scroll is sold while it is read.
            slot == ItemSlot::TOWN_PORTAL
                || held_item(unit, slot)
                    .and_then(crate::item_def)
                    .is_some_and(|def| def.scroll().is_some())
        }),
    }
}

/// How a client whose player has "Teleports Require Hold/Stop to Cancel" on, as Dota has by
/// default, sends an order the player did not queue: while the unit channels a teleport the
/// order asks to wait for it. What goes off beside the channel or in spite of it, and a stop,
/// the server lets through all the same ([`dispose`]). With the setting off every such order is
/// sent [`QueueMode::Now`]. The setting is the client's alone: the server holds nobody to it.
#[must_use]
pub fn teleport_halt_mode(unit: &UnitView) -> QueueMode {
    if channels_teleport(unit) {
        QueueMode::ReplaceQueued
    } else {
        QueueMode::Now
    }
}

/// Whether an order sent as [`teleport_halt_mode`] says waits for the teleport `unit` channels,
/// as its own side sees it.
#[must_use]
pub fn waits_for_teleport(unit: &UnitView, order: &Order) -> bool {
    const CHANNELLING: BodyState = BodyState {
        stunned: false,
        casting: false,
        channelling: true,
        busy: true,
        queued: false,
    };
    channels_teleport(unit)
        && matches!(
            dispose(
                OrderClass::observed(unit, order),
                CHANNELLING,
                QueueMode::ReplaceQueued
            ),
            Disposition::ReplaceQueue
        )
}

/// Whether an order has the target shape its definition takes. Trees are positions;
/// building uses additionally resolve a destination in the world.
#[must_use]
pub const fn aimed_right(aim: Aim, target: &Target) -> bool {
    match aim {
        Aim::Own => matches!(target, Target::None),
        Aim::Point | Aim::Tree => matches!(target, Target::Pos(_)),
        Aim::Building => !matches!(target, Target::Vector { .. } | Target::VectorUnit { .. }),
        Aim::Vector => matches!(target, Target::Vector { .. } | Target::VectorUnit { .. }),
        Aim::Unit => matches!(target, Target::Unit(_)),
    }
}

/// Target restrictions that apply to the resolved body on admission and at commit.
pub const fn cast_unit_refusal(
    ability: AbilityId,
    self_target: bool,
    allied: bool,
    status: StatusFlags,
) -> Option<RejectReason> {
    if (matches!(ability, AbilityId::EMPOWER | AbilityId::DRINKING_BUDDIES) && self_target)
        || (matches!(ability, AbilityId::GEOMAGNETIC_GRIP)
            && allied
            && status.bits & (StatusFlags::ROOTED | StatusFlags::LEASHED) != 0)
    {
        return Some(RejectReason::WrongTargetKind);
    }
    None
}

/// Whether an allied non-self target wears an effect (such as enemy Riki Shard Smoke Screen)
/// whose ally-targeting block depends on enemy upgrade state that a client view cannot certify.
pub fn ally_target_may_be_blocked(
    allied: bool,
    self_target: bool,
    effects: &[dotaoss_proto::EffectView],
) -> bool {
    allied
        && !self_target
        && effects
            .iter()
            .any(|effect| effect.id == dotaoss_proto::EffectId::RIKI_SMOKE_SCREEN)
}

/// Whether this spell exposes its alternate mode with the holder's upgrades.
pub const fn ability_alt_cast(def: &AbilityDef, upgrades: Option<HeroUpgrades>) -> Option<bool> {
    if def.alt_cast() {
        Some(true)
    } else if matches!(def.id, AbilityId::SURGE) {
        match upgrades {
            Some(upgrades) => Some(upgrades.shard),
            None => None,
        }
    } else {
        Some(false)
    }
}

/// Spells excluded from Morph's Scepter echoes by the 7.42a interaction rules.
pub const fn morph_echoable(ability: AbilityId) -> bool {
    !matches!(
        ability,
        AbilityId::HOLY_PERSUASION
            | AbilityId::ENCHANT
            | AbilityId::PHANTOM_STRIKE
            | AbilityId::GOBBLE_UP
            | AbilityId::CHARGE_OF_DARKNESS
            | AbilityId::PLANAR_POCKET
            | AbilityId::DARK_PORTAL
            | AbilityId::TWIN_GATE_WARP
    )
}

/// Whether an order has a target shape supported by the effective ability.
/// Runes use unit handles and trees use ground positions in Wire v2.
#[must_use]
pub const fn ability_aimed_right(def: &AbilityDef, target: &Target) -> bool {
    let behavior = def.behavior;
    let vector = behavior.has(Behavior::VECTOR_TARGETING);
    let unit = def.unit_targeted();
    match target {
        Target::None => {
            behavior.has(Behavior::NO_TARGET) || matches!(def.aim, Aim::Own | Aim::Building)
        }
        Target::Pos(_) => {
            behavior.has(Behavior::POINT) || matches!(def.aim, Aim::Tree | Aim::Building)
        }
        Target::Unit(_) => {
            !matches!(def.aim, Aim::Tree) && (unit || matches!(def.aim, Aim::Building))
        }
        Target::Vector { .. } => vector && (!unit || behavior.has(Behavior::POINT)),
        Target::VectorUnit { .. } => vector && unit,
    }
}

/// A target's two vector points. The caller supplies the validated unit position.
pub fn resolve_vector_cast(
    target: Target,
    unit_pos: impl FnOnce(EntityId) -> Option<Vec2>,
) -> Option<(Vec2, Vec2)> {
    match target {
        Target::Vector { start, end } => {
            Some((crate::clamp_to_map(start), crate::clamp_to_map(end)))
        }
        Target::VectorUnit { unit, end } => Some((unit_pos(unit)?, crate::clamp_to_map(end))),
        _ => None,
    }
}

/// Normalizes self-cast clicks and the upgraded no-target Vortex order.
pub fn ability_cast_target(
    ability: AbilityId,
    scepter: bool,
    caster: EntityId,
    target: Target,
) -> Target {
    if (ability == AbilityId::ELECTRIC_VORTEX && scepter && matches!(target, Target::Unit(_)))
        || (ability == AbilityId::STATIC_REMNANT && target == Target::Unit(caster))
    {
        Target::None
    } else {
        target
    }
}

/// Relocate's self-cast and unpointed order both select the caster's fountain.
pub fn relocate_fountain_target(
    ability: dotaoss_proto::AbilityId,
    target: &Target,
    caster: dotaoss_proto::EntityId,
) -> bool {
    ability == dotaoss_proto::AbilityId::WISP_RELOCATE
        && (matches!(target, Target::None) || matches!(target, Target::Unit(id) if *id == caster))
}

/// Whether an order has the target shape an item definition takes.
#[must_use]
pub const fn item_aimed_right(def: &crate::ItemDef, aim: Aim, target: &Target) -> bool {
    aimed_right(aim, target)
        || ((def.ally_target
            || (!matches!(aim, Aim::Tree) && def.behavior.has(crate::Behavior::UNIT_TARGET)))
            && matches!(target, Target::Unit(_)))
        || (def.target_types.has(crate::UnitTargets::TREE) && matches!(target, Target::Pos(_)))
}

/// Whether the seat that owns a stack prevents its current holder from using it.
/// A free item has no owner restriction. A Rapier with an owner stays muted for
/// other holders until an enemy picks it up and makes it free.
pub fn item_muted_by_owner(
    item: ItemId,
    owner: SlotId,
    holder: Option<SlotId>,
    holder_team: Option<Team>,
    owner_team: impl FnOnce(SlotId) -> Option<Team>,
) -> bool {
    if owner == SlotId::UNOWNED || holder.is_none_or(|seat| seat == owner) {
        return false;
    }
    if item == ItemId::RAPIER {
        return true;
    }
    let same_team = holder_team
        .zip(owner_team(owner))
        .is_none_or(|(a, b)| a == b);
    let Some(def) = crate::item_def(item) else {
        return true;
    };
    if same_team {
        !def.shareable_with_allies()
    } else {
        !def.usable_by_enemies()
    }
}

/// Whether a carried item can be used at all, before its cooldown or charges.
pub fn item_usability(aim: Option<Aim>, mute: u32, illusion: bool) -> Result<Aim, RejectReason> {
    if mute > 0 {
        return Err(RejectReason::NotReady);
    }
    let aim = aim.ok_or(RejectReason::NotCastable)?;
    if illusion {
        return Err(RejectReason::NotCastable);
    }
    Ok(aim)
}

/// Cooldown and charge admission, including giving items and releasing stored runes.
pub fn item_readiness(
    cooldown: bool,
    gives: bool,
    needs_charge: bool,
    charges: u8,
    rune: bool,
) -> Result<(), RejectReason> {
    if !gives && cooldown {
        return Err(RejectReason::OnCooldown);
    }
    if needs_charge && charges == 0 && !rune {
        return Err(RejectReason::NoCharges);
    }
    Ok(())
}

/// Facts about a stack relevant to inventory admission. Views omit `free_charges` and
/// `fresh`; a view reader must retain that uncertainty after checking the other constraints.
#[derive(Clone, Copy, Debug)]
pub struct OrderItemFacts {
    pub id: dotaoss_proto::ItemId,
    pub owner: dotaoss_proto::SlotId,
    pub rune: bool,
    pub free_charges: u8,
    /// Untouched since its purchase and still within the full-refund window
    /// ([`crate::rules::SELL_REFUND_TICKS`]).
    pub fresh: bool,
}

pub const BAG_SLOTS: usize = crate::rules::INVENTORY_SLOTS + crate::rules::BACKPACK_SLOTS;
const _: () = assert!(BAG_SLOTS + crate::rules::STASH_SLOTS == crate::rules::TOWN_PORTAL_SLOT);

pub const fn can_use_item_slot(slot: usize, def: &crate::ItemDef) -> bool {
    in_inventory(slot)
        || in_town_portal(slot)
        || in_neutral(slot)
        || (in_backpack(slot) && def.limits.used_from_backpack)
}

/// Whether a slot is in the active inventory.
pub const fn in_inventory(slot: usize) -> bool {
    slot < crate::rules::INVENTORY_SLOTS
}
pub const fn in_backpack(slot: usize) -> bool {
    slot >= crate::rules::INVENTORY_SLOTS && slot < BAG_SLOTS
}
pub const fn in_stash(slot: usize) -> bool {
    slot >= BAG_SLOTS && slot < BAG_SLOTS + crate::rules::STASH_SLOTS
}
pub const fn in_town_portal(slot: usize) -> bool {
    slot == crate::rules::TOWN_PORTAL_SLOT
}
pub const fn in_neutral(slot: usize) -> bool {
    slot == dotaoss_proto::NEUTRAL_SLOT
}

/// Whether `slot` is one of a hero's known item slots (`0..=NEUTRAL_SLOT`):
/// inventory (`0..6`), backpack (`6..9`), stash (`9..15`), town portal (`15`), or neutral (`16`).
pub const fn valid_item_slot(slot: usize) -> bool {
    slot <= dotaoss_proto::NEUTRAL_SLOT
}

/// What the unit an item use names must be: the one rule the server's admission, its use and a
/// client's verdict read. The Chainmail's consumption is its own case.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemTarget {
    /// A living allied combatant, never a structure, ward or courier (Polliwog Charm).
    AlliedCombatant,
    /// Another living unit of the user's side that [`takes_ally_use`] takes: a hero for an
    /// effect, any unit with a bag for a give. For one aimed at a unit (Healing Salve, Clarity:
    /// `DOTA_UNIT_TARGET_HERO`, friendly) it is the only other unit the use reaches: never an
    /// allied creep, building or courier, nor an enemy.
    Ally(crate::AllyUse),
    /// Its user itself: aimed at nothing or, for an item whose use on another unit is an ally
    /// use and whose script takes an optional unit (`OPTIONAL_UNIT_TARGET`), at the user.
    OwnPools,
    /// Whatever its aim's shape takes ([`item_aimed_right`]), a unit of a kind
    /// [`item_reaches_kind`] allows.
    Shape,
}

/// The [`ItemTarget`] of a use of `def`, whose target gives it `ally` when that target is another
/// unit and the item does something for one.
pub const fn item_target(def: &crate::ItemDef, ally: Option<crate::AllyUse>) -> ItemTarget {
    if def.is_allied_unit_mend() {
        ItemTarget::AlliedCombatant
    } else if let Some(ally) = ally {
        ItemTarget::Ally(ally)
    } else if def.mana_deficit
        || (def.ally.is_some()
            && matches!(def.aim, Some(Aim::Own))
            && def.behavior.has(crate::Behavior::OPTIONAL_UNIT_TARGET))
    {
        ItemTarget::OwnPools
    } else {
        ItemTarget::Shape
    }
}

/// Whether a use aimed at a unit by its shape may name one of `kind`. Shadow Amulet takes heroes
/// alone (`DOTA_UNIT_TARGET_HERO`: "you or a target allied hero", Build 6997), where Glimmer
/// Cape also takes allied creeps.
#[expect(
    clippy::indexing_slicing,
    reason = "match arm restricts item to three static ItemId constants all strictly below ITEMS.len()"
)]
pub const fn item_reaches_kind(item: dotaoss_proto::ItemId, kind: dotaoss_proto::UnitKind) -> bool {
    match item {
        dotaoss_proto::ItemId::SHADOW_AMULET
        | dotaoss_proto::ItemId::PSYCHIC_HEADBAND
        | dotaoss_proto::ItemId(193) => {
            let types = crate::ITEMS[item.0 as usize].target_types;
            (types.has(crate::UnitTargets::HERO)
                && matches!(
                    kind,
                    dotaoss_proto::UnitKind::Hero | dotaoss_proto::UnitKind::CreepHero
                ))
                || (types.has(crate::UnitTargets::CREEP) && crate::kind_def(kind).creep)
        }
        _ => true,
    }
}

/// Whether an allied target of `target_kind` (with `has_bag`) may receive an `AllyUse` item action.
pub const fn takes_ally_use(
    kind: crate::AllyUse,
    target_kind: dotaoss_proto::UnitKind,
    has_bag: bool,
) -> bool {
    match kind {
        crate::AllyUse::Give { .. } => has_bag,
        crate::AllyUse::Effect { .. } => matches!(
            target_kind,
            dotaoss_proto::UnitKind::Hero | dotaoss_proto::UnitKind::CreepHero
        ),
    }
}

/// Whether a living allied unit of `kind` is a valid Town Portal Scroll target.
pub const fn scroll_target_kind(kind: dotaoss_proto::UnitKind, allied: bool, alive: bool) -> bool {
    allied && alive && crate::kind_def(kind).takes_scrolls
}

/// The travel upgrade granted by an active inventory item.
pub const fn travel_boots_level(item: dotaoss_proto::ItemId) -> u8 {
    match item {
        dotaoss_proto::ItemId::TRAVEL_BOOTS => 1,
        dotaoss_proto::ItemId::TRAVEL_BOOTS_2 => 2,
        _ => 0,
    }
}

/// Whether a living allied unit other than the caster is a Boots of Travel destination.
/// Hero-class units (including hero illusions and creep-heroes) require Travel 2;
/// ordinary living allied creeps are valid at Travel 1.
pub const fn travel_boots_target_kind(tier: u8, kind: dotaoss_proto::UnitKind) -> bool {
    if matches!(
        kind,
        dotaoss_proto::UnitKind::Hero | dotaoss_proto::UnitKind::CreepHero
    ) {
        tier >= 2
    } else {
        tier >= 1 && crate::kind_def(kind).creep
    }
}

/// Whether a unit of `kind` may receive a unit-targeted allied mend (e.g. Polliwog Charm):
/// heroes and creeps only — never structures/buildings, wards/banners, or couriers.
pub const fn is_mendable_unit(kind: dotaoss_proto::UnitKind) -> bool {
    matches!(
        kind,
        dotaoss_proto::UnitKind::Hero | dotaoss_proto::UnitKind::CreepHero
    ) || crate::kind_def(kind).creep
}

/// Inventory copies cannot transact their carried stacks; their owner's stash is physical.
pub fn physical_item_refusal(at: usize, copied: bool) -> Result<(), RejectReason> {
    if !in_stash(at) && copied {
        Err(RejectReason::ItemRestricted)
    } else {
        Ok(())
    }
}

pub fn owned_item(
    at: usize,
    copied: bool,
    held: Option<OrderItemFacts>,
    owner: dotaoss_proto::SlotId,
) -> Result<OrderItemFacts, RejectReason> {
    physical_item_refusal(at, copied)?;
    let held = held.ok_or(RejectReason::EmptySlot)?;
    if held.owner != owner {
        return Err(RejectReason::NotYourItem);
    }
    Ok(held)
}

pub fn sale_refusal(
    at: usize,
    copied: bool,
    held: Option<OrderItemFacts>,
    owner: dotaoss_proto::SlotId,
    at_shop: bool,
) -> Result<(), RejectReason> {
    if in_neutral(at) {
        return Err(RejectReason::ItemRestricted);
    }
    let held = owned_item(at, copied, held, owner)?;
    if crate::item_def(held.id).is_some_and(|def| !sellable_now(def.limits, held.fresh))
        || held.free_charges > 0
    {
        return Err(RejectReason::Unsellable);
    }
    if held.rune {
        return Err(RejectReason::HoldsRune);
    }
    if in_town_portal(at) && !at_shop {
        return Err(RejectReason::NotAtShop);
    }
    Ok(())
}

/// Whether buying `def` is barred because the buyer already holds its permanent upgrade
/// (e.g. a second Aghanim's Shard).
pub fn purchase_upgrade_restricted(
    def: &crate::ItemDef,
    upgrades: Option<dotaoss_proto::HeroUpgrades>,
) -> bool {
    def.permanent
        .zip(upgrades)
        .is_some_and(|(grant, u)| grant.upgrade.refuses_another(u))
}

/// Server-canonical purchase check priority shared between `dotaoss_server` and `dotaoss_client_sdk`:
/// catalogue -> duplicate permanent upgrade -> non-empty parts -> gold -> parts in catalogue
/// -> shop access & placement -> stock.
pub fn purchase_order_of_checks(
    catalogue: crate::Catalogue,
    item: dotaoss_proto::ItemId,
    upgrades: Option<dotaoss_proto::HeroUpgrades>,
    parts: &[dotaoss_proto::ItemId],
    affordable: bool,
    placement: impl FnOnce() -> Result<(), RejectReason>,
    in_stock: impl FnOnce() -> bool,
) -> Result<(), RejectReason> {
    let def = catalogue.sold(item).ok_or(RejectReason::UnknownItem)?;
    if purchase_upgrade_restricted(def, upgrades) {
        return Err(RejectReason::ItemRestricted);
    }
    if parts.is_empty() {
        return Err(RejectReason::NothingToBuy);
    }
    if !affordable {
        return Err(RejectReason::NotEnoughGold);
    }
    if !catalogue.sells_every(parts) {
        return Err(RejectReason::UnknownItem);
    }
    placement()?;
    if !in_stock() {
        return Err(RejectReason::OutOfStock);
    }
    Ok(())
}

/// Observable refusal for [`Order::CraftNeutral`](dotaoss_proto::Order::CraftNeutral) before reading
/// per-seat madstone/offer state.
pub const fn craft_neutral_observable(
    enabled: Option<bool>,
    game_seconds: Option<u32>,
) -> Option<RejectReason> {
    if matches!(enabled, Some(false)) {
        return Some(RejectReason::NeutralItemsDisabled);
    }
    if matches!(enabled, Some(true))
        && game_seconds.is_some()
        && !crate::neutral_tier_unlocked(1, game_seconds)
    {
        return Some(RejectReason::NeutralTierLocked);
    }
    None
}

/// Whether a shop buys back an item of these limits: always when it is sellable, and while
/// it is `fresh` when it is only initially sellable (`ItemInitiallySellable`).
pub const fn sellable_now(limits: crate::ItemLimits, fresh: bool) -> bool {
    limits.sellable || (limits.initially_sellable && fresh)
}

#[derive(Clone, Copy, Debug)]
pub struct SwapConditions {
    pub copied: bool,
    pub stash_slots: usize,
    pub stash_access: bool,
    pub has_portal: bool,
}

pub fn swap_refusal(
    from: usize,
    to: usize,
    source: Option<OrderItemFacts>,
    target: Option<OrderItemFacts>,
    facts: SwapConditions,
) -> Result<(), RejectReason> {
    if !(in_stash(from) && in_stash(to)) && facts.copied {
        return Err(RejectReason::ItemRestricted);
    }
    let total = BAG_SLOTS.saturating_add(facts.stash_slots);
    let named = |at| at < total || in_town_portal(at);
    if from == to || !named(from) || !named(to) {
        return Err(RejectReason::EmptySlot);
    }
    let source = source.ok_or(RejectReason::EmptySlot)?;
    if (in_stash(from) || in_stash(to)) && !facts.stash_access {
        return Err(RejectReason::NotAtShop);
    }
    let stows_scroll = facts.has_portal
        && !in_town_portal(from)
        && !in_stash(to)
        && source.id == dotaoss_proto::ItemId::TOWN_PORTAL_SCROLL;
    let leaving = [
        (
            Some(source),
            if stows_scroll {
                crate::rules::TOWN_PORTAL_SLOT
            } else {
                to
            },
        ),
        ((!stows_scroll).then_some(target).flatten(), from),
    ];
    if leaving
        .iter()
        .any(|(held, at)| held.is_some_and(|held| held.rune) && !in_inventory(*at))
    {
        return Err(RejectReason::HoldsRune);
    }
    if leaving.iter().any(|(held, at)| {
        held.and_then(|held| crate::item_def(held.id))
            .is_some_and(|def| {
                (!def.limits.backpack && in_backpack(*at)) || (!def.limits.stash() && in_stash(*at))
            })
    }) {
        return Err(RejectReason::ItemRestricted);
    }
    if in_town_portal(from)
        || (in_town_portal(to)
            && (!facts.has_portal || source.id != dotaoss_proto::ItemId::TOWN_PORTAL_SCROLL))
    {
        return Err(RejectReason::WrongTargetKind);
    }
    Ok(())
}

pub fn put_item_refusal(
    at: usize,
    copied: bool,
    held: Option<OrderItemFacts>,
) -> Result<(), RejectReason> {
    if copied {
        return Err(RejectReason::ItemRestricted);
    }
    if at >= BAG_SLOTS {
        return Err(RejectReason::NotInBag);
    }
    drop_item_refusal(held)
}

/// A stash drop uses the same item restrictions as a drop from the bag.
pub fn stash_ejection_refusal(at: usize, held: Option<OrderItemFacts>) -> Result<(), RejectReason> {
    if !in_stash(at) {
        return Err(RejectReason::NotInBag);
    }
    drop_item_refusal(held)
}

fn drop_item_refusal(held: Option<OrderItemFacts>) -> Result<(), RejectReason> {
    let held = held.ok_or(RejectReason::EmptySlot)?;
    if (held.id == dotaoss_proto::ItemId::RAPIER && held.owner == dotaoss_proto::SlotId::UNOWNED)
        || crate::item_def(held.id).is_some_and(|def| !def.limits.droppable)
    {
        return Err(RejectReason::ItemRestricted);
    }
    if held.rune {
        return Err(RejectReason::HoldsRune);
    }
    Ok(())
}

pub fn put_recipient_refusal(
    same_unit: bool,
    allied: bool,
    receives: bool,
) -> Result<(), RejectReason> {
    if same_unit || !allied || !receives {
        Err(RejectReason::WrongTargetKind)
    } else {
        Ok(())
    }
}

pub fn may_receive_item(
    physical_inventory: bool,
    real_hero: bool,
    id: dotaoss_proto::ItemId,
) -> bool {
    physical_inventory
        && crate::item_def(id).is_some_and(|def| match def.pickup {
            crate::PickupEligibility::InventoryCarrier => true,
            crate::PickupEligibility::RealHero => real_hero,
        })
}

pub fn take_refusal(rune: bool, real_hero: bool, receives_loot: bool) -> Result<(), RejectReason> {
    let takes = if rune { real_hero } else { receives_loot };
    if takes {
        Ok(())
    } else {
        Err(RejectReason::WrongTargetKind)
    }
}

/// Whether the Ward Dispenser in bag slot `at` may be switched. One in a `copied` bag (an
/// illusion's, a Tempest Double's or a clone's) is not a real item to switch.
pub fn switch_refusal(
    at: usize,
    held: Option<dotaoss_proto::ItemId>,
    copied: bool,
) -> Result<(), RejectReason> {
    if at >= BAG_SLOTS {
        return Err(RejectReason::NotInBag);
    }
    if held.ok_or(RejectReason::EmptySlot)? != dotaoss_proto::ItemId::WARD_DISPENSER {
        return Err(RejectReason::NotCastable);
    }
    if copied {
        return Err(RejectReason::ItemRestricted);
    }
    Ok(())
}

pub fn disassembly_refusal(
    stash: bool,
    seat_dead: bool,
    at_base: bool,
    eligible: bool,
) -> Result<(), RejectReason> {
    if stash && !seat_dead && !at_base {
        return Err(RejectReason::NotAtShop);
    }
    if !eligible {
        return Err(RejectReason::NotDisassemblable);
    }
    Ok(())
}

pub fn lock_refusal(id: dotaoss_proto::ItemId) -> Result<(), RejectReason> {
    if crate::is_part_of_a_recipe(id)
        || (id != dotaoss_proto::ItemId::TOWN_PORTAL_SCROLL
            && crate::item_def(id).is_some_and(|def| def.stack_limit > 0))
    {
        Ok(())
    } else {
        Err(RejectReason::CannotLockCombining)
    }
}

pub fn glyph_refusal(team: dotaoss_proto::Team, cooldown_left: u32) -> Result<(), RejectReason> {
    crate::side_index(team).ok_or(RejectReason::NotYourUnit)?;
    if cooldown_left > 0 {
        Err(RejectReason::OnCooldown)
    } else {
        Ok(())
    }
}

/// The world and views already publish talent eligibility; admission consumes that fact.
pub fn learning_refusal(eligible: bool) -> Result<(), RejectReason> {
    if eligible {
        Ok(())
    } else {
        Err(RejectReason::CannotLearn)
    }
}

pub fn ability_target_kind(
    def: &AbilityDef,
    kind: Option<dotaoss_proto::UnitKind>,
    allied: bool,
) -> bool {
    use dotaoss_proto::UnitKind;
    let kind = match kind {
        Some(UnitKind::Summon) => {
            if def.target_flags.has(crate::TargetFlags::NOT_SUMMONED) {
                return false;
            }
            Some(UnitKind::CreepNeutral)
        }
        Some(UnitKind::Roshan | UnitKind::Tormentor)
            if def.target_types.has(crate::UnitTargets::CREEP) =>
        {
            if def.target_flags.has(crate::TargetFlags::NOT_ANCIENTS) {
                return false;
            }
            Some(UnitKind::CreepNeutral)
        }
        other => other,
    };
    (!matches!(def.target_team, Some(TargetTeam::Friendly)) || allied)
        && kind.map_or_else(
            || def.targets.any_kind(),
            |kind| def.targets.takes(kind, allied),
        )
}

const _: () = assert!(dotaoss_proto::MAX_CHEAT_GOLD == crate::rules::MAX_HELD_GOLD);
const _: () =
    assert!(dotaoss_proto::MAX_NEUTRAL_TIER as usize == crate::NEUTRAL_CRAFTING.tiers.len());
const _: () = assert!(dotaoss_proto::StashSlot::FIRST.index() as usize == BAG_SLOTS);
const _: () = assert!(
    dotaoss_proto::StashSlot::LAST.index() as usize + 1 == BAG_SLOTS + crate::rules::STASH_SLOTS
);

/// Resolves the unit definition for a [`dotaoss_proto::DemoUnit`] if valid and spawnable.
pub fn demo_unit_def(unit: dotaoss_proto::DemoUnit) -> Option<&'static crate::UnitDef> {
    use dotaoss_proto::{CreepTier, DemoUnit, UnitKind};
    match unit {
        DemoUnit::Neutral { id } => crate::NeutralKind::of(id)
            .filter(|kind| kind.neutral().offered)
            .map(crate::NeutralKind::def),
        DemoUnit::LaneCreep { kind, tier } => {
            let kind = kind.kind();
            let def = crate::lane_creep_def(kind)?;
            Some(match (kind, tier) {
                (_, CreepTier::Normal) => def,
                (UnitKind::CreepMelee, CreepTier::Super) => &crate::SUPER_MELEE_CREEP,
                (UnitKind::CreepMelee, CreepTier::Mega) => &crate::MEGA_MELEE_CREEP,
                (UnitKind::CreepFlagbearer, CreepTier::Super) => &crate::SUPER_FLAGBEARER_CREEP,
                (UnitKind::CreepFlagbearer, CreepTier::Mega) => &crate::MEGA_FLAGBEARER_CREEP,
                (UnitKind::CreepRanged, CreepTier::Super) => &crate::SUPER_RANGED_CREEP,
                (UnitKind::CreepRanged, CreepTier::Mega) => &crate::MEGA_RANGED_CREEP,
                (UnitKind::CreepSiege, CreepTier::Super) => &crate::SUPER_SIEGE_CREEP,
                (UnitKind::CreepSiege, CreepTier::Mega) => &crate::MEGA_SIEGE_CREEP,
                _ => return None,
            })
        }
    }
}

/// Static cheat constraints, before world-only target, landing and seat-capacity queries.
pub fn cheat_refusal(
    enabled: bool,
    cheat: dotaoss_proto::Cheat,
    catalogue: crate::Catalogue,
    has_rune_spots: bool,
) -> Result<(), RejectReason> {
    use dotaoss_proto::Cheat;
    cheat_access(enabled)?;
    let valid = match cheat {
        Cheat::Item { item } => catalogue.item(item).is_some(),
        Cheat::DemoChangeHero { hero, .. } | Cheat::CreateHero { hero, .. } => {
            crate::hero_def(hero).is_some()
        }
        Cheat::SpawnRune { .. } => has_rune_spots,
        Cheat::RefreshHero { .. } | Cheat::Restore { .. } | Cheat::SetVitals { .. } => true,
        Cheat::EquipNeutral {
            tier,
            artifact,
            enchantment,
            ..
        } => {
            let has_piece = artifact.is_some() || enchantment.is_some();
            let art_ok = artifact.is_none_or(|a| {
                crate::neutral_artifact_tier(a).is_some_and(|at| tier.is_none_or(|t| at <= t.get()))
            });
            let ench_ok = enchantment.is_none_or(|e| {
                e.level >= 1
                    && match tier {
                        Some(t) => crate::neutral_enchantment_level(t.get(), e.item).is_some(),
                        None => {
                            (1..=4).any(|t| crate::neutral_enchantment_level(t, e.item).is_some())
                        }
                    }
            });
            has_piece && art_ok && ench_ok
        }
        Cheat::SpawnUnit { unit, .. } => demo_unit_def(unit).is_some(),
        Cheat::ApplyModifier { .. }
        | Cheat::Stun { .. }
        | Cheat::Control { .. }
        | Cheat::SpellImmunity { .. }
        | Cheat::Experience { .. }
        | Cheat::Madstone { .. }
        | Cheat::SetGameTime { .. }
        | Cheat::SetPools { .. }
        | Cheat::Damage { .. }
        | Cheat::LearnAbility { .. }
        | Cheat::Hit { .. }
        | Cheat::Gold { .. }
        | Cheat::Levels { .. }
        | Cheat::Refresh
        | Cheat::ClearModifiers { .. }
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
        | Cheat::Teleport { .. }
        | Cheat::ResetHero
        | Cheat::TimeOfDay { .. }
        | Cheat::CreateCreeps { .. }
        | Cheat::Suicide
        | Cheat::ResetBuyback
        | Cheat::RemoveHero
        | Cheat::MaxAbilities
        | Cheat::UnlearnAbilities
        | Cheat::Destroy { .. }
        | Cheat::ToggleUpgrade { .. }
        | Cheat::DemoTowers { .. }
        | Cheat::DemoSwapTeam
        | Cheat::DemoDummy
        | Cheat::DemoCreeps { .. }
        | Cheat::DemoRune { .. }
        | Cheat::DemoSpawnUnit { .. }
        | Cheat::SetFacing { .. }
        | Cheat::Dispel { .. }
        | Cheat::PlantTree { .. }
        | Cheat::ReliableGold { .. }
        | Cheat::DemoRegen { .. }
        | Cheat::DemoXp { .. } => true,
    };
    if valid {
        Ok(())
    } else {
        Err(RejectReason::BadCheat)
    }
}

pub fn ability_resource_refusal(passive: bool, level: u8, cooldown: u32) -> Option<RejectReason> {
    if passive {
        Some(RejectReason::NotCastable)
    } else if level == 0 {
        Some(RejectReason::NotLearned)
    } else if cooldown > 0 {
        Some(RejectReason::OnCooldown)
    } else {
        None
    }
}

/// Whether invulnerability bars the ability. Ensnare can reach a Song sleeper.
pub const fn ability_blocked_by_invulnerability(
    ability: dotaoss_proto::AbilityId,
    invulnerable: bool,
    song_sleep_only: bool,
) -> bool {
    invulnerable && !(ability.0 == dotaoss_proto::AbilityId::ENSNARE.0 && song_sleep_only)
}

/// The shared, visible prerequisites of hostility. Sight and neutral-camp rules
/// additionally depend on world facts which a filtered view may not expose.
pub fn hostile_body(
    mine: Option<dotaoss_proto::Team>,
    theirs: Option<dotaoss_proto::Team>,
    alive: bool,
    invulnerable: bool,
) -> bool {
    mine.zip(theirs)
        .is_some_and(|(mine, theirs)| mine != theirs)
        && alive
        && !invulnerable
}

pub fn cheat_access(enabled: bool) -> Result<(), RejectReason> {
    if enabled {
        Ok(())
    } else {
        Err(RejectReason::NoCheats)
    }
}

/// Public HUD visibility of an ability slot that is present in `UnitView::abilities`.
///
/// Contextual `InsteadOf` replacements are swapped in place on the wire by
/// [`crate::contextual_swap::BAR_SWAPS`], so every non-empty ability present on the bar is visible
/// except hidden innates and the permanently hidden Focus Fire cancel marker. Callers with a full
/// [`dotaoss_proto::UnitView`] should use [`unit_ability_visible`] or [`visible_abilities`] so
/// hero-specific visible empty slots (`*_empty1`/`*_empty2` on Rubick, Doom, and Invoker) are
/// distinguished from hidden spacers (`generic_hidden` on Kez).
pub fn ability_visible(
    id: AbilityId,
    _has_scepter: bool,
    _has_effect: impl Fn(EffectId) -> bool,
) -> bool {
    match id {
        AbilityId::EMPTY | AbilityId::FOCUSFIRE_CANCEL => false,
        _ => {
            crate::contextual_swap::bar_swap_for_sub(id).is_some()
                || crate::ability_def(id).is_none_or(|def| {
                    !(def.innate
                        && def.bar == crate::BarRule::Ordinary
                        && crate::ability_data(def.key)
                            .map_or(def.hidden, |data| data.behavior.has(Behavior::HIDDEN)))
                })
        }
    }
}

/// Whether a hero's script slot key is a visible empty-ability placeholder (`*_empty1`/`*_empty2`)
/// rather than a hidden spacer such as `generic_hidden`.
#[must_use]
pub fn is_visible_empty_slot_key(key: &str) -> bool {
    (key.ends_with("_empty1") || key.ends_with("_empty2"))
        && crate::ability_data(key).is_some_and(|data| !data.behavior.has(Behavior::HIDDEN))
}

fn bar_hero_slots(unit: &dotaoss_proto::UnitView) -> Option<&'static [&'static str]> {
    let hero_id = unit
        .template
        .and_then(|template| template.key())
        .and_then(|key| {
            crate::HEROES
                .iter()
                .find(|hero| hero.key == key)
                .map(|hero| hero.id)
        })
        .or(unit.hero)?;
    crate::hero_data(hero_id).map(|data| data.abilities)
}

/// Public HUD visibility of slot `slot` on `unit.abilities`.
///
/// Shares the exact empty-slot visibility rule across all clients (`dotaoss_lua`, bots, testkit):
/// `AbilityId::EMPTY` is visible when the displayed hero's script seats a non-hidden empty
/// placeholder (`*_empty1`/`*_empty2`, e.g. Rubick, Doom, Invoker) at that index, and hidden when
/// it is a `generic_hidden` spacer (e.g. Kez).
#[must_use]
pub fn unit_ability_visible(unit: &dotaoss_proto::UnitView, slot: usize) -> bool {
    let Some(ability) = unit.abilities.get(slot) else {
        return false;
    };
    if ability.id == AbilityId::EMPTY {
        return bar_hero_slots(unit)
            .and_then(|slots| slots.get(slot))
            .is_some_and(|key| is_visible_empty_slot_key(key));
    }
    if ability.id == AbilityId::LYCAN_WOLF_HIGHTAIL && ability.level == Some(0) {
        return false;
    }
    ability_visible(ability.id, unit.upgrades.scepter, |ef| {
        unit.effects.iter().any(|held| held.id == ef)
    })
}

/// Visible HUD abilities on `unit.abilities` in bar order, using [`unit_ability_visible`].
pub fn visible_abilities(
    unit: &dotaoss_proto::UnitView,
) -> impl Iterator<Item = &dotaoss_proto::AbilityView> {
    unit.abilities
        .iter()
        .enumerate()
        .filter(|&(slot, _)| unit_ability_visible(unit, slot))
        .map(|(_, ability)| ability)
}

/// What an alternate press (double-tap or Alt+key) of an effective ability does, derived directly
/// from the simulation's targeting, alt-cast and self-cast rules.
pub fn ability_alternate_action(
    effective_def: &AbilityDef,
    passive: bool,
    upgrades: HeroUpgrades,
) -> Option<AlternateAction> {
    if passive {
        return None;
    }
    if matches!(
        effective_def.id,
        AbilityId::DARK_PORTAL
            | AbilityId::WISP_RELOCATE
            | AbilityId::TELEPORTATION
            | AbilityId::KEEN_TELEPORT
            | AbilityId::ANTIMAGE_BLINK
            | AbilityId::QOP_BLINK
    ) {
        return Some(AlternateAction::Fountain);
    }
    if ability_alt_cast(effective_def, Some(upgrades)) == Some(true) {
        return Some(AlternateAction::ToggleAuto);
    }
    if !matches!(effective_def.aim, Aim::Own) && effective_def.behavior.has(Behavior::NO_TARGET) {
        return Some(AlternateAction::NoneTarget);
    }
    if effective_def.id == AbilityId::PRESS_THE_ATTACK
        && effective_def.behavior.has(Behavior::POINT)
        && effective_def.behavior.has(Behavior::CAN_SELF_CAST)
    {
        return Some(AlternateAction::SelfPosition);
    }
    let self_refused = matches!(
        crate::admission::native_filter(effective_def).self_target,
        crate::admission::Native::Refuse
    ) || (effective_def.id == AbilityId::DOOM && !upgrades.scepter_blessing)
        || matches!(
            effective_def.id,
            AbilityId::BOULDER_SMASH | AbilityId::GEOMAGNETIC_GRIP | AbilityId::TRICKS_OF_THE_TRADE
        );
    let can_target_self_unit = !self_refused
        && effective_def.unit_targeted()
        && (matches!(
            effective_def.target_team,
            Some(TargetTeam::Friendly | TargetTeam::Both)
        ) || effective_def.behavior.has(Behavior::CAN_SELF_CAST))
        && cast_unit_refusal(effective_def.id, true, true, StatusFlags::default()).is_none();
    if can_target_self_unit {
        return Some(AlternateAction::SelfUnit);
    }
    if effective_def.id != AbilityId::GEOMAGNETIC_GRIP
        && effective_def.behavior.has(Behavior::POINT)
        && (effective_def.behavior.has(Behavior::CAN_SELF_CAST)
            || matches!(effective_def.target_team, Some(TargetTeam::Friendly)))
    {
        return Some(AlternateAction::SelfPosition);
    }
    None
}

/// What an alternate press (double-tap or self-cast) of an item does, derived from its `UseSpec`,
/// target team and effective wire `aim` (which includes temporarily consumable items such as
/// Chainmail when promoted to `Aim::Unit`).
pub fn item_alternate_action(
    def: &crate::ItemDef,
    effective_aim: Option<Aim>,
) -> Option<AlternateAction> {
    let aim = effective_aim?;
    match def.effect {
        crate::UseSpec::Dispense | crate::UseSpec::SwitchMode => Some(AlternateAction::SwitchMode),
        crate::UseSpec::Teleport(_) | crate::UseSpec::Blink { .. } => {
            Some(AlternateAction::Fountain)
        }
        crate::UseSpec::PlantTree { .. } => Some(AlternateAction::SelfPosition),
        crate::UseSpec::Cyclone { .. }
        | crate::UseSpec::ForcePush(_)
        | crate::UseSpec::SpellShield(_)
        | crate::UseSpec::Purge(crate::PurgeSpec {
            allow_ally: true, ..
        }) => Some(AlternateAction::SelfUnit),
        _ => match aim {
            Aim::Unit
                if def.ally_target
                    || matches!(
                        def.target_team,
                        Some(TargetTeam::Friendly | TargetTeam::Both)
                    )
                    || def.aim.is_none() =>
            {
                Some(AlternateAction::SelfUnit)
            }
            Aim::Point if matches!(def.target_team, Some(TargetTeam::Friendly)) => {
                Some(AlternateAction::SelfPosition)
            }
            _ => None,
        },
    }
}

/// What an alternate press (double-tap or Alt+key) of a visible unit's ability slot does,
/// derived purely from the snapshot's rules and upgrades.
#[must_use]
pub fn unit_ability_alternate_action(
    view: &dotaoss_proto::WorldView,
    unit: &dotaoss_proto::UnitView,
    ability: &dotaoss_proto::AbilityView,
) -> Option<AlternateAction> {
    let def = crate::ability_def(ability.id)?;
    let ctx = crate::admission::TargetingContext::observed(unit, view);
    let upgrades = HeroUpgrades {
        scepter_blessing: ctx.scepter,
        shard: ctx.shard,
        scepter_option: ctx.scepter_option,
        shard_option: ctx.shard_option,
        ..Default::default()
    };
    let eff = ctx.targeting(def, ability.on);
    ability_alternate_action(&eff, ability.passive, upgrades)
}

/// What an alternate press (double-tap or self-cast) of a visible item slot does,
/// derived purely from the item's definition and effective wire aim.
#[must_use]
pub fn item_view_alternate_action(item: &dotaoss_proto::ItemView) -> Option<AlternateAction> {
    let def = crate::item_def(item.id)?;
    item_alternate_action(def, item.aim)
}

/// Inputs from which a visible unit's effective public [`ActivityView`] is derived.
#[derive(Clone, Copy, Debug)]
pub struct ActivityFacts {
    pub move_speed: Fixed,
    pub base_move_speed: i32,
    /// True when an unslowable/haste rule or haste speed floor holds on the unit.
    pub hasted: bool,
    /// Visual flight (`Stats::flies`), distinct from ground unobstructed movement.
    pub flies: bool,
    /// True when the unit is actively walking/moving (even if blocked by body collision).
    pub moving: bool,
    /// Unit's authored KV `MovementSpeedActivityModifiers` `(name, min_speed)` sorted ascending.
    pub move_speed_modifiers: &'static [(&'static str, i32)],
    pub action_phase: Option<ActionPhase>,
    /// Effective attack speed (already clamped to `MIN_ATTACK_SPEED..=MAX_ATTACK_SPEED`).
    pub attack_speed: Fixed,
    pub cast_speed_pct: i32,
    pub cast_time_reduction_pct: i32,
}

/// Derives a visible unit's public activity modifiers and effective animation playback rate in
/// basis points (`10_000` = 1.0x) solely from simulation rules and authored KV tables.
///
/// Only thresholds present in Dota's KV (`MovementSpeedActivityModifiers`) and active simulation
/// states (`hasted`, `flies`, `moving`) set modifier bits; unprobed global cutoffs (such as
/// `INJURED` HP fraction or universal speed ratios) are never fabricated.
pub fn derive_activity(facts: ActivityFacts) -> ActivityView {
    let mut bits = 0u32;
    let kv_mod = facts
        .move_speed_modifiers
        .iter()
        .rev()
        .find(|&&(_, min_speed)| facts.move_speed >= Fixed::from_int(min_speed))
        .map(|&(name, _)| name);
    let is_haste = facts.hasted || matches!(kv_mod, Some("haste" | "run_haste"));
    if is_haste {
        bits |= ActivityFlags::HASTE;
    } else if let Some(name) = kv_mod {
        match name {
            "run_fast" | "fast_run" | "sprint" => bits |= ActivityFlags::RUN_FAST,
            "walk" | "jog" | "trot" => bits |= ActivityFlags::WALK,
            _ => {}
        }
    }
    if facts.flies {
        bits |= ActivityFlags::FLYING;
    }
    if facts.moving {
        bits |= ActivityFlags::MOVING;
    }

    let nominal = i64::from(ActivityView::NOMINAL_RATE_BP);
    #[expect(
        clippy::arithmetic_side_effects,
        clippy::integer_division,
        clippy::cast_possible_truncation,
        reason = "divisors are strictly positive (> 0 / BASE_ATTACK_SPEED / clamp(1, 100)); products are widened to i64 and clamped to u32 before casting"
    )]
    let rate_bp = match facts.action_phase {
        None => {
            if facts.base_move_speed > 0 {
                let base_raw = i64::from(Fixed::from_int(facts.base_move_speed).raw);
                let speed_raw = i64::from(facts.move_speed.raw.max(0));
                ((speed_raw * nominal) / base_raw).clamp(0, i64::from(u32::MAX)) as u32
            } else {
                ActivityView::NOMINAL_RATE_BP
            }
        }
        Some(ActionPhase::AttackWindup | ActionPhase::AttackBackswing) => {
            let base_as_raw = i64::from(Fixed::from_int(crate::rules::BASE_ATTACK_SPEED).raw);
            let as_raw = i64::from(facts.attack_speed.raw.max(0));
            ((as_raw * nominal) / base_as_raw).clamp(1, i64::from(u32::MAX)) as u32
        }
        Some(ActionPhase::CastPoint | ActionPhase::CastBackswing) => {
            let num = i64::from((100 + facts.cast_speed_pct).max(1)) * nominal;
            let den = i64::from((100 - facts.cast_time_reduction_pct).clamp(1, 100));
            (num / den).clamp(1, i64::from(u32::MAX)) as u32
        }
        Some(ActionPhase::Channel) => ActivityView::NOMINAL_RATE_BP,
    };

    ActivityView {
        modifiers: ActivityFlags { bits },
        rate_bp,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effective_targeting;

    const CHANNELLING: BodyState = BodyState {
        stunned: false,
        casting: false,
        channelling: true,
        busy: true,
        queued: false,
    };

    fn every_class() -> Vec<OrderClass> {
        let casts = (0..64u8).map(|bits| {
            let has = |bit: u8| bits & (1 << bit) != 0;
            OrderClass::Cast(CastFlags {
                toggle: has(0),
                immediate: has(1),
                ignores_channel: has(2),
                never_waits: has(3),
                keeps_channel: has(4),
                unit_immediate: has(5),
            })
        });
        [OrderClass::Halt, OrderClass::Bodiless, OrderClass::Body]
            .into_iter()
            .chain(casts)
            .collect()
    }

    fn every_body() -> impl Iterator<Item = BodyState> {
        (0..32u8).map(|bits| {
            let has = |bit: u8| bits & (1 << bit) != 0;
            BodyState {
                stunned: has(0),
                casting: has(1),
                channelling: has(2),
                // A cast or a channel is itself the order in hand.
                busy: has(3) || has(1) || has(2),
                queued: has(4),
            }
        })
    }

    #[test]
    fn a_stop_goes_through_whatever_the_unit_is_doing() {
        for body in every_body() {
            for queue in [QueueMode::Now, QueueMode::ReplaceQueued] {
                assert_eq!(
                    dispose(OrderClass::Halt, body, queue),
                    Disposition::RunNow {
                        keep_channel: false
                    },
                    "{body:?} {queue:?}"
                );
            }
        }
    }

    #[test]
    fn an_order_that_needs_no_body_never_waits_nor_ends_a_channel() {
        for body in every_body() {
            for queue in [QueueMode::Now, QueueMode::Append, QueueMode::ReplaceQueued] {
                assert_eq!(
                    dispose(OrderClass::Bodiless, body, queue),
                    Disposition::RunNow { keep_channel: true },
                    "{body:?} {queue:?}"
                );
            }
        }
    }

    #[test]
    fn a_stunned_unit_carries_nothing_out_but_a_stop_and_what_waits_for_nothing() {
        for class in every_class() {
            if matches!(class, OrderClass::Halt | OrderClass::Bodiless) || class.never_waits() {
                continue;
            }
            for body in every_body().filter(|body| body.stunned) {
                for queue in [QueueMode::Now, QueueMode::Append, QueueMode::ReplaceQueued] {
                    assert!(
                        !matches!(dispose(class, body, queue), Disposition::RunNow { .. }),
                        "{class:?} {body:?} {queue:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn what_waits_for_nothing_goes_off_in_a_stun_a_cast_point_and_a_channel() {
        for class in every_class()
            .into_iter()
            .filter(|class| class.never_waits())
        {
            for body in every_body() {
                assert!(
                    matches!(
                        dispose(class, body, QueueMode::Now),
                        Disposition::RunNow { .. }
                    ),
                    "{class:?} {body:?}"
                );
            }
            assert!(
                matches!(
                    dispose(class, CHANNELLING, QueueMode::ReplaceQueued),
                    Disposition::RunNow { .. }
                ),
                "{class:?}"
            );
        }
    }

    #[test]
    fn an_unqueued_order_never_enters_the_queue() {
        for class in every_class() {
            for body in every_body() {
                assert!(
                    matches!(
                        dispose(class, body, QueueMode::Now),
                        Disposition::RunNow { .. } | Disposition::Wait
                    ),
                    "{class:?} {body:?}"
                );
            }
        }
    }

    #[test]
    fn a_cast_point_holds_all_but_immediate_casts() {
        let casting = BodyState {
            casting: true,
            busy: true,
            ..BodyState::default()
        };
        for class in every_class() {
            let beside = match class {
                OrderClass::Halt | OrderClass::Bodiless => true,
                OrderClass::Cast(cast) => cast.immediate || cast.never_waits,
                OrderClass::Body => false,
            };
            assert_eq!(
                matches!(
                    dispose(class, casting, QueueMode::Now),
                    Disposition::RunNow { .. }
                ),
                beside,
                "{class:?}"
            );
        }
    }

    /// Read off Dota 7.42a: what becomes of each order in the middle of a teleport of a hero whose
    /// player has "Teleports Require Hold/Stop to Cancel" on ([`QueueMode::ReplaceQueued`]), and off
    /// or in any other channel ([`QueueMode::Now`]).
    #[test]
    fn channels_answer_orders_as_dota_does() {
        const KEEPS: Disposition = Disposition::RunNow { keep_channel: true };
        const ENDS: Disposition = Disposition::RunNow {
            keep_channel: false,
        };
        const HELD: Disposition = Disposition::ReplaceQueue;
        let item = |key| {
            let id = crate::item_by_key(key).expect("a known item");
            OrderClass::of_item(crate::item_def(id).expect("a live item"))
        };
        let item_on_unit = |key| {
            let id = crate::item_by_key(key).expect("a known item");
            OrderClass::of_item_at(crate::item_def(id).expect("a live item"), true)
        };
        let ability = |id| {
            let def = crate::ability_def(id).expect("a live ability");
            OrderClass::of_ability(def, def.cast_while_stunned)
        };
        let enrage = crate::ability_def(AbilityId::URSA_ENRAGE).expect("a live ability");
        for (name, class, waiting, now) in [
            ("a walk", OrderClass::Body, HELD, ENDS),
            ("a stop", OrderClass::Halt, ENDS, ENDS),
            ("Black King Bar", item("item_black_king_bar"), HELD, ENDS),
            ("Manta Style", item("item_manta"), HELD, ENDS),
            ("Dagon", item("item_dagon"), HELD, ENDS),
            ("Blink Dagger", item("item_blink"), HELD, ENDS),
            ("Power Treads", item("item_power_treads"), HELD, ENDS),
            ("Mango", item("item_enchanted_mango"), HELD, ENDS),
            (
                "Mango on a unit",
                item_on_unit("item_enchanted_mango"),
                HELD,
                KEEPS,
            ),
            (
                "Healing Salve on a unit",
                item_on_unit("item_flask"),
                HELD,
                KEEPS,
            ),
            (
                "Clarity on a unit",
                item_on_unit("item_clarity"),
                HELD,
                KEEPS,
            ),
            (
                "Holy Locket on a unit",
                item_on_unit("item_holy_locket"),
                HELD,
                KEEPS,
            ),
            (
                "Glimmer Cape on a unit",
                item_on_unit("item_glimmer_cape"),
                KEEPS,
                KEEPS,
            ),
            ("Faerie Fire", item("item_faerie_fire"), HELD, ENDS),
            (
                "Lotus Orb on a unit",
                item_on_unit("item_lotus_orb"),
                HELD,
                ENDS,
            ),
            (
                "Force Staff on a unit",
                item_on_unit("item_force_staff"),
                HELD,
                ENDS,
            ),
            ("Shiva's Guard", item("item_shivas_guard"), KEEPS, KEEPS),
            ("Phase Boots", item("item_phase_boots"), KEEPS, KEEPS),
            ("Blade Mail", item("item_blade_mail"), KEEPS, KEEPS),
            ("Divine Rapier", item("item_rapier"), KEEPS, KEEPS),
            ("Armlet", item("item_armlet"), KEEPS, KEEPS),
            ("Radiance", item("item_radiance"), KEEPS, KEEPS),
            ("Refresher Orb", item("item_refresher"), ENDS, ENDS),
            ("Windrun", ability(AbilityId::WINDRUN), HELD, ENDS),
            ("Hoof Stomp", ability(AbilityId::HOOF_STOMP), HELD, ENDS),
            ("Hex", ability(AbilityId::HEX), HELD, ENDS),
            ("Blade Fury", ability(AbilityId::BLADE_FURY), KEEPS, KEEPS),
            ("Rot", ability(AbilityId::ROT), KEEPS, KEEPS),
            ("Split Shot", ability(AbilityId::SPLIT_SHOT), KEEPS, KEEPS),
            ("Bulwark", ability(AbilityId::BULWARK), HELD, ENDS),
            (
                "Borrowed Time",
                ability(AbilityId::BORROWED_TIME),
                ENDS,
                ENDS,
            ),
            ("Enrage", OrderClass::of_ability(enrage, false), HELD, ENDS),
            (
                "Enrage with a Scepter",
                OrderClass::of_ability(enrage, true),
                ENDS,
                ENDS,
            ),
        ] {
            assert_eq!(
                dispose(class, CHANNELLING, QueueMode::ReplaceQueued),
                waiting,
                "{name}, waiting for the channel"
            );
            assert_eq!(
                dispose(class, CHANNELLING, QueueMode::Now),
                now,
                "{name}, at once"
            );
        }
    }

    #[test]
    fn harpoon_allows_tree_position_and_unit_targets() {
        let def = crate::item_def(ItemId::HARPOON).expect("Harpoon item def");
        let aim = def.aim.expect("Harpoon has active aim");
        let unit = Target::Unit(EntityId::new(1, 1));
        let tree_pos = Target::Pos(Vec2::from_ints(1000, 1000));
        assert!(item_aimed_right(def, aim, &unit));
        assert!(
            item_aimed_right(def, aim, &tree_pos),
            "Harpoon must accept tree position targets (Dota 7.42a)"
        );
        assert!(!item_aimed_right(def, aim, &Target::None));
    }

    #[test]
    fn scepter_and_talent_point_aims_accept_point_and_unit() {
        let unit = Target::Unit(EntityId::new(2, 1));
        let pos = Target::Pos(Vec2::from_ints(1200, 1200));

        // QoP Shadow Strike: Unit without Scepter, a ground position only with it (Dota 7.42a).
        let ss = crate::ability_def(AbilityId::SHADOW_STRIKE).expect("Shadow Strike");
        assert!(ability_aimed_right(ss, &unit));
        assert!(!ability_aimed_right(ss, &pos));
        let scepter = HeroUpgrades {
            scepter_blessing: true,
            ..Default::default()
        };
        let ss_scepter = effective_targeting(ss, scepter, false, |_| false);
        assert!(ability_aimed_right(&ss_scepter, &pos));
        assert!(!ability_aimed_right(&ss_scepter, &unit));

        // AA Cold Feet: Unit without L25 AoE talent, Point or Unit with Aim::Point.
        let cf = crate::ability_def(AbilityId::COLD_FEET).expect("Cold Feet");
        assert!(ability_aimed_right(cf, &unit));
        assert!(!ability_aimed_right(cf, &pos));
        let cf_aoe = effective_targeting(cf, HeroUpgrades::default(), false, |key| {
            key == "special_bonus_unique_ancient_apparition_1"
        });
        assert!(ability_aimed_right(&cf_aoe, &pos));
        assert!(ability_aimed_right(&cf_aoe, &unit));

        // Earthshaker Enchant Totem: Own without Scepter, Pos or Unit(self) with Aim::Point;
        // Dota 7.42a refuses a no-target order with Scepter.
        let et = crate::ability_def(AbilityId::ENCHANT_TOTEM).expect("Enchant Totem");
        assert!(ability_aimed_right(et, &Target::None));
        assert!(!ability_aimed_right(et, &pos));
        let et_scepter = effective_targeting(et, scepter, false, |_| false);
        assert!(ability_aimed_right(&et_scepter, &pos));
        assert!(!ability_aimed_right(&et_scepter, &Target::None));
        assert!(ability_aimed_right(&et_scepter, &unit));

        // Phoenix Supernova: no target without Scepter, a unit only with it (Dota 7.42a).
        let nova = crate::ability_def(AbilityId::SUPERNOVA).expect("Supernova");
        assert!(ability_aimed_right(nova, &Target::None));
        let nova_scepter = effective_targeting(nova, scepter, false, |_| false);
        assert!(!ability_aimed_right(&nova_scepter, &Target::None));
        assert!(ability_aimed_right(&nova_scepter, &unit));
    }

    #[test]
    fn v6_alternate_actions_cover_abilities_and_items_generically() {
        let none = HeroUpgrades::default();
        let alt_of = |id: AbilityId, upgrades: HeroUpgrades, auto: bool| {
            let def = crate::ability_def(id).expect("ability def");
            let eff = effective_targeting(def, upgrades, auto, |_| false);
            let passive = crate::ability_passive(id, upgrades);
            ability_alternate_action(&eff, passive, upgrades)
        };
        assert_eq!(
            alt_of(AbilityId::DARK_PORTAL, none, false),
            Some(AlternateAction::Fountain)
        );
        assert_eq!(
            alt_of(AbilityId::WISP_RELOCATE, none, false),
            Some(AlternateAction::Fountain)
        );
        assert_eq!(
            alt_of(AbilityId::STATIC_REMNANT, none, false),
            Some(AlternateAction::NoneTarget)
        );
        assert_eq!(
            alt_of(AbilityId::REINCARNATION, none, false),
            Some(AlternateAction::SelfUnit)
        );
        assert_eq!(
            alt_of(AbilityId::STONE_FORM_SELF_CAST, none, false),
            Some(AlternateAction::ToggleAuto)
        );
        assert_eq!(
            alt_of(AbilityId::STONE_FORM_SELF_CAST, none, true),
            Some(AlternateAction::ToggleAuto)
        );
        assert_eq!(alt_of(AbilityId::EMPOWER, none, false), None);

        // Contextual InsteadOf abilities are swapped on the wire by BAR_SWAPS, so any
        // primary or sub-ability present on the bar stays visible (no enemy-bar hole).
        assert!(ability_visible(
            AbilityId::UNSTABLE_CONCOCTION,
            false,
            |e| e == EffectId::UNSTABLE_CONCOCTION_BREW
        ));
        assert!(ability_visible(
            AbilityId::UNSTABLE_CONCOCTION_THROW,
            false,
            |e| e == EffectId::UNSTABLE_CONCOCTION_BREW
        ));
        assert!(ability_visible(AbilityId::FREEZING_FIELD, true, |e| {
            e == EffectId::FREEZING_FIELD
        }));
        assert!(ability_visible(AbilityId::ARMAGEDDON, false, |e| {
            e == EffectId::ARMAGEDDON_CHARGE
        }));
        for swap in crate::contextual_swap::BAR_SWAPS {
            assert!(
                ability_visible(swap.sub, false, |_| false),
                "BAR_SWAPS sub {:?} must be visible when projected on the bar",
                swap.sub
            );
        }
        assert!(!ability_visible(AbilityId::EMPTY, false, |_| false));
        assert!(!ability_visible(AbilityId::FOCUSFIRE_CANCEL, false, |e| {
            e == EffectId::FOCUSFIRE
        }));

        // Items: Chainmail normal vs consumable, Ward Dispenser, Blink, TP, Glimmer, Dagon.
        let chainmail = crate::item_def(ItemId::CHAINMAIL).expect("chainmail");
        assert_eq!(item_alternate_action(chainmail, chainmail.aim), None);
        assert_eq!(
            item_alternate_action(chainmail, Some(Aim::Unit)),
            Some(AlternateAction::SelfUnit)
        );
        let dispenser = crate::item_def(ItemId::WARD_DISPENSER).expect("dispenser");
        assert_eq!(
            item_alternate_action(dispenser, dispenser.aim),
            Some(AlternateAction::SwitchMode)
        );
        let treads = crate::item_def(ItemId::POWER_TREADS).expect("treads");
        assert_eq!(
            item_alternate_action(treads, treads.aim),
            Some(AlternateAction::SwitchMode)
        );
        let blink = crate::item_def(ItemId::BLINK_DAGGER).expect("blink");
        assert_eq!(
            item_alternate_action(blink, blink.aim),
            Some(AlternateAction::Fountain)
        );
        let tp = crate::item_def(ItemId::TOWN_PORTAL_SCROLL).expect("tp");
        assert_eq!(
            item_alternate_action(tp, tp.aim),
            Some(AlternateAction::Fountain)
        );
        let glimmer = crate::item_def(ItemId::GLIMMER_CAPE).expect("glimmer");
        assert_eq!(
            item_alternate_action(glimmer, glimmer.aim),
            Some(AlternateAction::SelfUnit)
        );
        let dagon = crate::item_def(ItemId::DAGON).expect("dagon");
        assert_eq!(item_alternate_action(dagon, dagon.aim), None);
    }

    #[test]
    fn unit_ability_visible_distinguishes_empty_placeholders_from_hidden_spacers() {
        let make_bar =
            |hero: dotaoss_proto::HeroId, ids: &[AbilityId]| -> dotaoss_proto::UnitView {
                let def = crate::hero_def(hero).expect("hero def");
                dotaoss_proto::UnitView {
                    activity: Default::default(),
                    objective_ready: None,
                    barriers: Vec::new(),
                    id: EntityId::new(1, 1),
                    kind: dotaoss_proto::UnitKind::Hero,
                    team: Team::Radiant,
                    pos: Vec2::ZERO,
                    facing: dotaoss_proto::Angle::default(),
                    hp: 500,
                    max_hp: 500,
                    mana: 500,
                    max_mana: 500,
                    move_speed: Fixed::from_int(300),
                    attack_damage: 50,
                    attack_damage_min: 50,
                    attack_damage_max: 50,
                    hp_regen: Fixed::ZERO,
                    mana_regen: Fixed::ZERO,
                    town_portal: None,
                    neutral_creep: None,
                    status_resist: Fixed::ZERO,
                    evasion: Fixed::ZERO,
                    hit_health: None,
                    vision_grant: None,
                    gathering: None,
                    lit_for: None,
                    forced: None,
                    creep_tier: None,
                    action: None,
                    seen_by: None,
                    attack_range: Fixed::from_int(500),
                    attack_time: dotaoss_proto::GameSpan::from_millis(1700),
                    attack_point: dotaoss_proto::GameSpan::from_millis(500),
                    attack_speed: Fixed::from_int(100),
                    armor: Fixed::from_int(2),
                    magic_resist: Fixed::from_ratio(25, 100),
                    collision: Fixed::from_int(27),
                    bound: Fixed::from_int(24),
                    statuses: StatusFlags::default(),
                    attributes: dotaoss_proto::Attributes::ZERO,
                    primary: None,
                    hero: Some(hero),
                    owner: Some(SlotId::of::<0>()),
                    level: 1,
                    abilities: ids
                        .iter()
                        .map(|&id| dotaoss_proto::AbilityView {
                            id,
                            level: Some(0),
                            max_level: crate::ability_def(id).map_or(0, |d| d.max_level),
                            aim: Aim::Own,
                            passive: id == AbilityId::EMPTY,
                            on: false,
                            own: None,
                        })
                        .collect(),
                    items: Vec::new(),
                    effects: Vec::new(),
                    is_illusion: false,
                    neutral: None,
                    host: None,
                    look: 0,
                    upgrades: dotaoss_proto::UnitUpgrades::default(),
                    template: dotaoss_proto::UnitTemplateId::of_key(def.key),
                    summoned_by: None,
                    own: None,
                }
            };
        let rubick = make_bar(
            dotaoss_proto::HeroId::RUBICK,
            &[
                AbilityId::TELEKINESIS,
                AbilityId::FADE_BOLT,
                AbilityId::ARCANE_SUPREMACY,
                AbilityId::EMPTY,
                AbilityId::EMPTY,
                AbilityId::SPELL_STEAL,
            ],
        );
        assert_eq!(visible_abilities(&rubick).count(), 6);
        assert!(unit_ability_visible(&rubick, 3) && unit_ability_visible(&rubick, 4));

        let doom = make_bar(
            dotaoss_proto::HeroId::DOOM_BRINGER,
            &[
                AbilityId::DEVOUR,
                AbilityId::SCORCHED_EARTH,
                AbilityId::INFERNAL_BLADE,
                AbilityId::EMPTY,
                AbilityId::EMPTY,
                AbilityId::DOOM,
            ],
        );
        assert_eq!(visible_abilities(&doom).count(), 6);
        assert!(unit_ability_visible(&doom, 3) && unit_ability_visible(&doom, 4));

        let kez = make_bar(
            dotaoss_proto::HeroId::KEZ,
            &[
                AbilityId::ECHO_SLASH,
                AbilityId::GRAPPLING_CLAW,
                AbilityId::KAZURAI_KATANA,
                AbilityId::SWITCH_DISCIPLINE,
                AbilityId::EMPTY,
                AbilityId::RAPTOR_DANCE,
            ],
        );
        assert_eq!(visible_abilities(&kez).count(), 5);
        assert!(!unit_ability_visible(&kez, 4));
    }

    #[test]
    fn non_hidden_innates_outside_hero_ability_books_are_passive() {
        for hero in &crate::HEROES {
            let Some(innate_id) = hero.innate else {
                continue;
            };
            if hero.abilities.contains(&innate_id) {
                continue;
            }
            let def = crate::ability_def(innate_id).expect("innate ability def");
            let hidden = crate::ability_data(def.key)
                .map_or(def.hidden, |data| data.behavior.has(Behavior::HIDDEN));
            if !hidden {
                assert!(
                    def.passive,
                    "{} non-hidden innate {} outside HERO_DEF.abilities must be passive",
                    hero.key, def.key
                );
            }
        }
    }

    #[test]
    fn v2_derive_activity_uses_kv_tables_and_data_backed_rates_without_hand_thresholds() {
        let cm_mods = crate::move_speed_activity_modifiers(
            Some(dotaoss_proto::HeroId::CRYSTAL_MAIDEN),
            dotaoss_proto::UnitKind::Hero,
        );
        assert_eq!(cm_mods, &[("walk", 0), ("run", 320), ("run_fast", 345)]);
        let courier_mods =
            crate::move_speed_activity_modifiers(None, dotaoss_proto::UnitKind::Courier);
        assert_eq!(courier_mods, &[("haste", 550)]);

        let base = ActivityFacts {
            move_speed: Fixed::from_int(280),
            base_move_speed: 280,
            hasted: false,
            flies: false,
            moving: false,
            move_speed_modifiers: cm_mods,
            action_phase: None,
            attack_speed: Fixed::from_int(100),
            cast_speed_pct: 0,
            cast_time_reduction_pct: 0,
        };
        // Crystal Maiden at 280 MS (< 320) selects KV "walk" at 1.0x rate.
        let cm_walk = derive_activity(base);
        assert_eq!(cm_walk.modifiers.bits, ActivityFlags::WALK);
        assert_eq!(cm_walk.rate_bp, 10_000);

        // Crystal Maiden at 320 MS selects KV "run" (normal, 0 modifier bits).
        let cm_run = derive_activity(ActivityFacts {
            move_speed: Fixed::from_int(320),
            ..base
        });
        assert_eq!(cm_run.modifiers.bits, 0);

        // Crystal Maiden at 345 MS selects KV "run_fast".
        let cm_fast = derive_activity(ActivityFacts {
            move_speed: Fixed::from_int(345),
            ..base
        });
        assert_eq!(cm_fast.modifiers.bits, ActivityFlags::RUN_FAST);

        // Active haste rule overrides KV speed class and coexists with visual flight.
        let hasted = derive_activity(ActivityFacts {
            move_speed: Fixed::from_int(550),
            hasted: true,
            flies: true,
            ..base
        });
        assert_eq!(
            hasted.modifiers.bits,
            ActivityFlags::HASTE | ActivityFlags::FLYING
        );

        // Hero with no KV MovementSpeedActivityModifiers gets no invented speed bits even at 550 MS.
        let pudge_mods = crate::move_speed_activity_modifiers(
            Some(dotaoss_proto::HeroId::PUDGE),
            dotaoss_proto::UnitKind::Hero,
        );
        assert!(pudge_mods.is_empty());
        let pudge_fast = derive_activity(ActivityFacts {
            move_speed: Fixed::from_int(550),
            base_move_speed: 280,
            move_speed_modifiers: pudge_mods,
            ..base
        });
        assert_eq!(pudge_fast.modifiers.bits, 0);
        assert_eq!(pudge_fast.rate_bp, 19_642);

        // Courier at 550 MS hits its KV ("haste", 550) entry.
        let courier_haste = derive_activity(ActivityFacts {
            move_speed: Fixed::from_int(550),
            base_move_speed: 290,
            move_speed_modifiers: courier_mods,
            flies: true,
            ..base
        });
        assert_eq!(
            courier_haste.modifiers.bits,
            ActivityFlags::HASTE | ActivityFlags::FLYING
        );

        let attack = derive_activity(ActivityFacts {
            action_phase: Some(ActionPhase::AttackWindup),
            attack_speed: Fixed::from_int(250),
            ..base
        });
        assert_eq!(attack.rate_bp, 25_000);

        let cast = derive_activity(ActivityFacts {
            action_phase: Some(ActionPhase::CastPoint),
            cast_speed_pct: 50,
            cast_time_reduction_pct: 20,
            ..base
        });
        assert_eq!(cast.rate_bp, 18_750);
    }
}
