use super::{UnknownReason, Verdict};
use bota_core::{
    CastConditions, ItemDef, ModFlags, cast_refusal, item_def, projected_order_controls,
};
use bota_proto::{
    AbilityId, AbilityView, EffectId, ItemSlot, ItemView, RejectReason, StatusFlags, UnitView,
};

/// What whole-point wire mana proves about paying a nonnegative cost.
/// A positive fractional pool is shown as one, so one cannot prove a one-point cost.
pub fn mana_affordability(mana: i32, cost: i32) -> Verdict {
    if cost < 0 {
        return Verdict::Unknown(UnknownReason::MalformedView);
    }
    if mana == 1 && cost == 1 {
        return Verdict::Unknown(UnknownReason::RoundedMana);
    }
    Verdict::from_check(mana >= cost, bota_proto::RejectReason::NotEnoughMana)
}

pub(super) fn has_effect(unit: &UnitView, id: EffectId) -> bool {
    unit.effects
        .iter()
        .take(bota_proto::limits::MAX_EFFECTS_PER_UNIT)
        .any(|effect| effect.id == id)
}

pub(super) fn illusion(unit: &UnitView) -> bool {
    has_effect(unit, EffectId::ILLUSION)
}

pub(super) fn knows_ability(unit: &UnitView, id: AbilityId) -> bool {
    unit.abilities
        .iter()
        .take(bota_proto::limits::MAX_ABILITY_SLOTS)
        .any(|ability| ability.id == id && ability.level > 0)
}

pub(super) fn active_items(unit: &UnitView) -> impl Iterator<Item = &ItemView> {
    unit.items
        .iter()
        .take(bota_core::rules::INVENTORY_SLOTS)
        .flatten()
        .filter(|item| item.mute_left == 0)
}

pub(super) fn knows_ability_or_innate(unit: &UnitView, id: AbilityId) -> bool {
    knows_ability(unit, id)
        || (!illusion(unit)
            && unit
                .hero
                .and_then(bota_core::hero_def)
                .and_then(|hero| hero.innate)
                == Some(id))
}

pub(super) fn mana_for_costs(unit: &UnitView) -> i32 {
    if knows_ability_or_innate(unit, AbilityId::BLOOD_MAGIC) {
        i32::MAX
    } else {
        unit.mana
    }
}

fn hidden_control(unit: &UnitView) -> bool {
    unit.abilities
        .iter()
        .take(bota_proto::limits::MAX_ABILITY_SLOTS)
        .filter_map(|ability| bota_core::ability_def(ability.id))
        .any(|def| def.hidden_caster_control())
}

pub(super) fn disabled(unit: &UnitView) -> bool {
    unit.statuses.bits & (StatusFlags::STUNNED | StatusFlags::FEARED) != 0
}

/// Admission readiness of an ability, before checking a target. Read from the caster's
/// own side (or a full view): another side is not told which units are illusions.
/// A projected root proves refusal for root-sensitive abilities. A possible leash
/// retains uncertainty when its effect can be present without applying the control.
/// Channeling and silence do not bar admission. This does not promise an effect will occur.
pub fn ability_readiness(unit: &UnitView, ability: &AbilityView) -> Verdict {
    ability_readiness_with_scepter(unit, ability, false)
}

pub(super) fn ability_readiness_with_scepter(
    unit: &UnitView,
    ability: &AbilityView,
    has_blessing: bool,
) -> Verdict {
    if unit.hp <= 0 {
        return Verdict::Illegal(RejectReason::HeroDead);
    }
    let Some(def) = bota_core::ability_def(ability.id).filter(|def| !def.hidden) else {
        return Verdict::Illegal(RejectReason::EmptySlot);
    };
    let effective = bota_core::AbilityDef {
        passive: ability.passive,
        ..*def
    };
    let enrage_while_held = ability.id == AbilityId::URSA_ENRAGE
        && (has_blessing || active_items(unit).any(|item| item.id == bota_core::SCEPTER_ITEM));
    if let Some(reason) = cast_refusal(
        &effective,
        CastConditions {
            illusion: illusion(unit) && !has_effect(unit, EffectId::VENGEANCE_HYBRID),
            level: ability.level,
            cooldown: ability.cooldown_left,
            held: unit.statuses.bits & StatusFlags::STUNNED != 0
                && !enrage_while_held
                && !self_petrified_smash(unit, ability),
            feared: unit.statuses.bits & StatusFlags::FEARED != 0,
            rooted: unit.statuses.bits & StatusFlags::ROOTED != 0,
        },
    ) {
        return Verdict::Illegal(reason);
    }
    let mut ready = ability_resources(ability, mana_for_costs(unit));
    if def.root_disables && possible_control(unit, ModFlags::LEASHED) {
        ready = ready.and(Verdict::Unknown(UnknownReason::RootState));
    }
    if hidden_control(unit)
        || (!def.cast_while_stunned
            && possible_control(unit, ModFlags::STUNNED.and(ModFlags::FEARED)))
        || possible_control(unit, ModFlags::TAUNTED)
    {
        ready.and(Verdict::Unknown(UnknownReason::HiddenState))
    } else {
        ready
    }
}

/// Item readiness for its ordinary use, before choosing a target. As with
/// [`ability_readiness`], the view must be from its own side. Giving an item to an ally
/// may bypass cooldown and mana and is handled by the complete order check instead.
pub fn item_readiness(unit: &UnitView, slot: ItemSlot, item: &ItemView) -> Verdict {
    let ready = item_ready(unit, slot, item, false);
    if item_def(item.id).is_some_and(|def| def.mana_deficit) {
        ready.and(mana_deficit(unit))
    } else {
        ready
    }
}

pub(super) fn item_ready(unit: &UnitView, slot: ItemSlot, item: &ItemView, gives: bool) -> Verdict {
    if unit.hp <= 0 {
        return Verdict::Illegal(RejectReason::HeroDead);
    }
    let def = match item_in_usable_slot(item, slot) {
        Ok(def) => def,
        Err(reason) => return Verdict::Illegal(reason),
    };
    if let Err(reason) = bota_core::item_usability(def.aim, item.mute_left, illusion(unit)) {
        return Verdict::Illegal(reason);
    }
    let needs_charge = def.charges > 0 || def.cast_charges > 0;
    if needs_charge && item.charges.is_none() {
        return Verdict::Unknown(UnknownReason::MalformedView);
    }
    let resources = item_resource_check(item, mana_for_costs(unit), gives);
    if disabled(unit)
        || (def.behavior.has(bota_core::Behavior::ROOT_DISABLES)
            && unit.statuses.bits & StatusFlags::ROOTED != 0)
    {
        return resources.and(Verdict::Illegal(RejectReason::Disabled));
    }
    if def.behavior.has(bota_core::Behavior::ROOT_DISABLES)
        && possible_control(unit, ModFlags::LEASHED)
    {
        return resources.and(Verdict::Unknown(UnknownReason::RootState));
    }
    resources.and(item_control(unit))
}

pub(super) fn possible_control(unit: &UnitView, flags: ModFlags) -> bool {
    unit.effects
        .iter()
        .take(bota_proto::limits::MAX_EFFECTS_PER_UNIT)
        .any(|effect| (projected_order_controls(effect.id).0 & flags.0) != 0)
}

pub(super) fn item_control(unit: &UnitView) -> Verdict {
    if disabled(unit) {
        return Verdict::Illegal(RejectReason::Disabled);
    }
    let flags = ModFlags::MUTED
        .and(ModFlags::STUNNED)
        .and(ModFlags::FEARED)
        .and(ModFlags::TAUNTED);
    if hidden_control(unit) || possible_control(unit, flags) {
        Verdict::Unknown(UnknownReason::HiddenState)
    } else {
        Verdict::Legal
    }
}

/// Whether the shown pool proves a positive mana deficit. At a rounded maximum
/// it cannot distinguish a full pool from a small remaining deficit.
pub fn mana_deficit(unit: &UnitView) -> Verdict {
    use bota_proto::RejectReason;
    if unit.max_mana < 0 || unit.mana < 0 {
        return Verdict::Illegal(RejectReason::NotReady);
    }
    if unit.mana < unit.max_mana {
        return Verdict::Legal;
    }
    // Maximum mana is floored, while any positive current pool shows at least one.
    // Thus (shown current, maximum) = (1, 0) can still have a positive deficit.
    if unit.mana == unit.max_mana || (unit.mana == 1 && unit.max_mana == 0) {
        return Verdict::Unknown(UnknownReason::RoundedMana);
    }
    Verdict::Illegal(RejectReason::NotReady)
}

/// Resource-only readiness for a slot hint or a projected mana budget. Caster state and
/// targets need the full readiness/order APIs. Unknown mana is deliberately retained.
pub fn ability_resources(ability: &AbilityView, mana: i32) -> Verdict {
    if let Some(reason) =
        bota_core::ability_resource_refusal(ability.passive, ability.level, ability.cooldown_left)
    {
        return Verdict::Illegal(reason);
    }
    mana_affordability(mana, ability.mana_cost)
}

/// Resource-only ordinary item use. A stored rune needs no charge. This says nothing
/// about caster control, inventory copies or the recipient's mana deficit.
pub fn item_resources(item: &ItemView, slot: ItemSlot, mana: i32) -> Verdict {
    match item_in_usable_slot(item, slot) {
        Ok(_) => item_resource_check(item, mana, false),
        Err(reason) => Verdict::Illegal(reason),
    }
}

fn item_in_usable_slot(item: &ItemView, slot: ItemSlot) -> Result<&'static ItemDef, RejectReason> {
    let def = item_def(item.id).ok_or(RejectReason::EmptySlot)?;
    bota_core::can_use_item_slot(usize::from(slot.0), def)
        .then_some(def)
        .ok_or(RejectReason::WrongTargetKind)
}

fn self_petrified_smash(unit: &UnitView, ability: &AbilityView) -> bool {
    ability.id == bota_proto::AbilityId::BOULDER_SMASH
        && unit.effects.iter().any(|effect| {
            effect.id == bota_proto::EffectId::EARTH_SPIRIT_PETRIFIED
                && effect.caster == Some(unit.id)
        })
}

fn item_resource_check(item: &ItemView, mana: i32, gives: bool) -> Verdict {
    if let Err(reason) = bota_core::item_usability(item.aim, item.mute_left, false) {
        return Verdict::Illegal(reason);
    }
    if let Err(reason) = bota_core::item_readiness(
        item.cooldown_left > 0,
        gives,
        item.charges.is_some(),
        item.charges.unwrap_or(0),
        item.rune.is_some(),
    ) {
        return Verdict::Illegal(reason);
    }
    if gives {
        Verdict::Legal
    } else {
        mana_affordability(mana, item.mana_cost)
    }
}
