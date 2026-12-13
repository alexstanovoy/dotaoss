use super::{UnknownReason, Verdict};
use dotaoss_core::control::{Act, observed_control};
use dotaoss_core::{
    CastConditions, ItemDef, ModFlags, cast_refusal, item_def, projected_order_controls,
};
use dotaoss_proto::{
    AbilityId, AbilityView, EffectId, ItemSlot, ItemView, RejectReason, UnitKind, UnitView,
    WorldView,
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
    Verdict::from_check(mana >= cost, dotaoss_proto::RejectReason::NotEnoughMana)
}

pub(super) fn has_effect(unit: &UnitView, id: EffectId) -> bool {
    unit.effects
        .iter()
        .take(dotaoss_proto::limits::MAX_EFFECTS_PER_UNIT)
        .any(|effect| effect.id == id)
}

pub(super) fn illusion(unit: &UnitView) -> bool {
    has_effect(unit, EffectId::ILLUSION)
}

/// Whether `unit` is a clone body of its seat's hero: a non-illusion hero holding an ability that
/// fields clone bodies (or an active Tempest Double / Nothl Projection clone effect, including
/// stolen/drafted clones whose own ability bar omits the summoning spell) and standing on no
/// seat's scoreboard. Its bag is its main's, mirrored.
pub(crate) fn clone_body(view: &WorldView, unit: &UnitView) -> bool {
    unit.kind == UnitKind::Hero
        && !illusion(unit)
        && (unit
            .abilities
            .iter()
            .take(dotaoss_proto::limits::MAX_ABILITY_SLOTS)
            .any(|ability| dotaoss_core::fields_clone_bodies(ability.id))
            || has_effect(unit, EffectId::TEMPEST_DOUBLE_PENALTY)
            || has_effect(unit, EffectId::NOTHL_PROJECTION_SOUL))
        && view
            .players
            .iter()
            .all(|player| player.unit != Some(unit.id))
}

/// Whether `unit` carries a copy of another body's bag: an illusion's or a clone body's.
pub(super) fn copied_bag(view: &WorldView, unit: &UnitView) -> bool {
    illusion(unit) || clone_body(view, unit)
}

/// Whether `unit` is a non-hero specialist body that carries a hero-grade physical inventory
/// (Lone Druid's Spirit Bear).
pub(super) fn spirit_bear(unit: &UnitView) -> bool {
    unit.kind == UnitKind::CreepHero
        && unit
            .abilities
            .iter()
            .take(dotaoss_proto::limits::MAX_ABILITY_SLOTS)
            .any(|ability| dotaoss_core::carries_hero_bag(ability.id))
}

/// Whether `unit` carries an inventory bag (`Hero`, `Courier`, or Spirit Bear).
pub(super) fn has_bag(unit: &UnitView) -> bool {
    matches!(unit.kind, UnitKind::Hero | UnitKind::Courier) || spirit_bear(unit)
}

/// Whether `unit` counts as a hero-grade bag for receiving hero-only items (`Hero` non-illusion
/// or Spirit Bear), matching server `World::may_receive_item`.
pub(super) fn has_hero_bag(unit: &UnitView) -> bool {
    (unit.kind == UnitKind::Hero && !illusion(unit)) || spirit_bear(unit)
}

pub(super) fn knows_ability(unit: &UnitView, id: AbilityId) -> bool {
    unit.abilities
        .iter()
        .take(dotaoss_proto::limits::MAX_ABILITY_SLOTS)
        .any(|ability| ability.id == id && ability.level.is_some_and(|level| level > 0))
}

pub(super) fn active_items(unit: &UnitView) -> impl Iterator<Item = &ItemView> {
    unit.items
        .iter()
        .take(dotaoss_core::rules::INVENTORY_SLOTS)
        .flatten()
        .filter(|item| item.mute_left == 0)
}

pub(crate) fn carries_scepter(unit: &UnitView) -> bool {
    active_items(unit).any(|item| item.id == dotaoss_core::SCEPTER_ITEM)
}

/// Whether `unit` holds an Aghanim's Shard that waits in an active slot for its option to be
/// chosen.
pub(crate) fn carries_shard(unit: &UnitView) -> bool {
    active_items(unit).any(|item| item.id == dotaoss_core::SHARD_ITEM)
}

pub(super) fn knows_ability_or_innate(unit: &UnitView, id: AbilityId) -> bool {
    knows_ability(unit, id)
        || (!illusion(unit)
            && unit
                .hero
                .and_then(dotaoss_core::hero_def)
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

/// Admission readiness of an ability, before checking a target. Use the caster's live
/// seat snapshot, which includes admission evidence for the caster's side.
/// A visible root or leash can refuse a root-sensitive cast. Effects that may apply
/// control under conditions the view does not expose can leave readiness unknown.
/// Channeling and silence do not bar admission. This does not promise an effect will occur.
pub fn ability_readiness(unit: &UnitView, ability: &AbilityView) -> Verdict {
    ability_readiness_with_owner(unit, ability, false, crate::OwnerUpgrades::default())
}

/// Whether what the owner is known to hold lets `ability` start while its caster is held:
/// Refraction with Aghanim's Shard (`cast_while_disabled`), and Battle Trance with its
/// strong-dispel talent (`strong_dispel`), as the world's control rules grant them.
fn casts_while_held(unit: &UnitView, ability: &AbilityView, owner: crate::OwnerUpgrades) -> bool {
    let key = match ability.id {
        AbilityId::REFRACTION => "cast_while_disabled",
        AbilityId::BATTLE_TRANCE => "strong_dispel",
        _ => return false,
    };
    let Some(value) = dotaoss_core::ability_def(ability.id)
        .and_then(|def| dotaoss_core::ability_data(def.key))
        .and_then(|data| data.find(key))
    else {
        return false;
    };
    let context = crate::AbilityEvalContext::from_unit_for_targeting(unit).with_owner(owner);
    let rank = usize::from(ability.level.unwrap_or(0).max(1) - 1);
    crate::eval_ability_value(value, rank, &context).0 > 0
}

pub(super) fn ability_readiness_with_owner(
    unit: &UnitView,
    ability: &AbilityView,
    has_blessing: bool,
    owner: crate::OwnerUpgrades,
) -> Verdict {
    if unit.hp <= 0 {
        return Verdict::Illegal(RejectReason::HeroDead);
    }
    let Some(def) = dotaoss_core::ability_def(ability.id).filter(|def| {
        !def.every_unit
            && !matches!(
                def.id,
                AbilityId::CAPTURE | AbilityId::LAMP_USE | AbilityId::TWIN_GATE_WARP
            )
    }) else {
        return Verdict::Illegal(RejectReason::EmptySlot);
    };
    let effective = dotaoss_core::AbilityDef {
        passive: ability.passive,
        ..*def
    };
    let enrage_while_held =
        ability.id == AbilityId::URSA_ENRAGE && (has_blessing || carries_scepter(unit));
    let oo_in_duel = matches!(
        ability.id,
        AbilityId::OVERWHELMING_ODDS | AbilityId::PRESS_THE_ATTACK
    ) && has_effect(unit, EffectId::DUEL);
    let disable_exempt = enrage_while_held || casts_while_held(unit, ability, owner);
    let held_exempt = disable_exempt || self_petrified_smash(unit, ability);
    let control = observed_control(unit);
    if let Some(reason) = cast_refusal(
        &effective,
        CastConditions {
            illusion: illusion(unit) && !has_effect(unit, EffectId::VENGEANCE_HYBRID),
            level: ability.level.unwrap_or(0),
            cooldown: ability.cooldown_left,
            held: control.held && !held_exempt,
            feared: (control.feared && !disable_exempt) || (control.taunted && !oo_in_duel),
            rooted: control.rooted || control.leashed,
            muted: control.muted,
        },
    ) {
        return Verdict::Illegal(reason);
    }
    // The shared cast check already established rank, cooldown and passive state.
    let mut ready = ability
        .mana_cost
        .map_or(Verdict::Unknown(UnknownReason::HiddenState), |cost| {
            mana_affordability(mana_for_costs(unit), cost)
        });
    if def.behavior.has(dotaoss_core::Behavior::AFFECTED_BY_MUTE)
        && possible_control(unit, ModFlags::MUTED)
    {
        ready = ready.and(Verdict::Unknown(UnknownReason::HiddenState));
    }
    if def.root_disables() && possible_control(unit, ModFlags::LEASHED) {
        ready = ready.and(Verdict::Unknown(UnknownReason::RootState));
    }
    if (!def.cast_while_stunned
        && !held_exempt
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
    // The projected aim is the effective one: an upgrade can make a passive entry usable.
    if let Err(reason) = dotaoss_core::item_usability(item.aim, item.mute_left, illusion(unit)) {
        return Verdict::Illegal(reason);
    }
    let needs_charge = def.charges > 0 || def.cast_charges > 0;
    if needs_charge && item.charges.is_none() {
        return Verdict::Unknown(UnknownReason::MalformedView);
    }
    let resources = item_resource_check(item, mana_for_costs(unit), gives);
    let control = observed_control(unit);
    if !control.allows(Act::Item)
        || (def.behavior.has(dotaoss_core::Behavior::ROOT_DISABLES) && !control.allows_teleport())
    {
        return resources.and(Verdict::Illegal(RejectReason::Disabled));
    }
    if def.behavior.has(dotaoss_core::Behavior::ROOT_DISABLES)
        && possible_control(unit, ModFlags::LEASHED)
    {
        return resources.and(Verdict::Unknown(UnknownReason::RootState));
    }
    resources.and(possible_item_control(unit))
}

pub(super) fn possible_control(unit: &UnitView, flags: ModFlags) -> bool {
    unit.effects
        .iter()
        .take(dotaoss_proto::limits::MAX_EFFECTS_PER_UNIT)
        .any(|effect| (projected_order_controls(effect.id).0 & flags.0) != 0)
}

pub(super) fn item_control(unit: &UnitView) -> Verdict {
    if !observed_control(unit).allows(Act::Item) {
        return Verdict::Illegal(RejectReason::Disabled);
    }
    possible_item_control(unit)
}

fn possible_item_control(unit: &UnitView) -> Verdict {
    let flags = ModFlags::MUTED
        .and(ModFlags::STUNNED)
        .and(ModFlags::FEARED)
        .and(ModFlags::TAUNTED);
    if possible_control(unit, flags) {
        Verdict::Unknown(UnknownReason::HiddenState)
    } else {
        Verdict::Legal
    }
}

/// Whether the shown pool proves a non-zero mana capacity (Dota 7.42a: Enchanted Mango
/// is usable even at full mana as long as the receiver has a positive maximum mana pool).
/// At a floored zero maximum it cannot distinguish zero capacity from a small positive pool.
pub fn mana_deficit(unit: &UnitView) -> Verdict {
    use dotaoss_proto::RejectReason;
    if unit.max_mana < 0 || unit.mana < 0 {
        return Verdict::Illegal(RejectReason::NotReady);
    }
    if unit.max_mana > 0 {
        return Verdict::Legal;
    }
    Verdict::Unknown(UnknownReason::RoundedMana)
}

/// Resource-only readiness for a slot hint or a projected mana budget. Caster state and
/// targets need the full readiness/order APIs. Unknown mana is deliberately retained.
pub fn ability_resources(ability: &AbilityView, mana: i32) -> Verdict {
    let (Some(level), Some(cost)) = (ability.level, ability.mana_cost) else {
        return Verdict::Unknown(UnknownReason::HiddenState);
    };
    if let Some(reason) =
        dotaoss_core::ability_resource_refusal(ability.passive, level, ability.cooldown_left)
    {
        return Verdict::Illegal(reason);
    }
    mana_affordability(mana, cost)
}

/// Resource-only ordinary item use. A stored rune needs no charge. This says nothing
/// about caster control, inventory copies or the recipient's mana deficit.
pub fn item_resources(item: &ItemView, slot: ItemSlot, mana: i32) -> Verdict {
    match item_in_usable_slot(item, slot)
        .and_then(|_| dotaoss_core::item_usability(item.aim, item.mute_left, false))
    {
        Ok(_) => item_resource_check(item, mana, false),
        Err(reason) => Verdict::Illegal(reason),
    }
}

fn item_in_usable_slot(item: &ItemView, slot: ItemSlot) -> Result<&'static ItemDef, RejectReason> {
    let def = item_def(item.id).ok_or(RejectReason::EmptySlot)?;
    dotaoss_core::can_use_item_slot(usize::from(slot.0), def)
        .then_some(def)
        .ok_or(RejectReason::WrongTargetKind)
}

fn self_petrified_smash(unit: &UnitView, ability: &AbilityView) -> bool {
    ability.id == dotaoss_proto::AbilityId::BOULDER_SMASH
        && unit.effects.iter().any(|effect| {
            effect.id == dotaoss_proto::EffectId::EARTH_SPIRIT_PETRIFIED
                && effect.caster == Some(unit.id)
        })
}

fn item_resource_check(item: &ItemView, mana: i32, gives: bool) -> Verdict {
    if let Err(reason) = dotaoss_core::item_readiness(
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::order_legality::pseudo_queue::tests::dummy_body;
    use dotaoss_proto::{HeroId, ItemId, SlotId, StatusFlags};

    fn ready_item(id: ItemId) -> ItemView {
        let def = item_def(id).expect("item definition");
        ItemView {
            alternate_action: None,
            id,
            charges: (def.charges > 0).then_some(def.charges),
            cooldown_left: 0,
            mute_left: 0,
            mode: None,
            mana_cost: def.mana_cost,
            range: def.cast_range,
            aim: def.aim,
            owner: SlotId(0),
            selling: Some(false),
            dispenser: None,
            locked: Some(false),
            disassembly: None,
            rune: None,
            expires_in: None,
            level: 1,
            sell_price: None,
        }
    }

    #[test]
    fn learned_meat_hook_only_blocks_readiness_during_the_hold() {
        let mut unit = dummy_body(500, false);
        unit.hero = Some(HeroId::PUDGE);
        let hook = dotaoss_core::ability_def(AbilityId::MEAT_HOOK).expect("Meat Hook");
        unit.abilities.push(AbilityView {
            alternate_action: None,
            enabled: None,
            visible: true,
            id: hook.id,
            level: Some(1),
            max_level: hook.max_level,
            cooldown_left: 0,
            mana_cost: Some(dotaoss_core::ability_mana_cost(hook.id, 1)),
            range: Some(hook.range),
            aim: hook.aim,
            passive: false,
            on: false,
            learnable: Some(false),
            charges: 0,
            charge_restore_left: 0,
            courier_role: None,
        });
        let bkb = dotaoss_core::item_by_key("item_black_king_bar").expect("Black King Bar");
        for (bits, expected) in [
            (0, Verdict::Legal),
            (
                StatusFlags::STUNNED,
                Verdict::Illegal(RejectReason::Disabled),
            ),
            (StatusFlags::CHANNELLING, Verdict::Legal),
        ] {
            unit.statuses.bits = bits;
            assert_eq!(ability_readiness(&unit, &unit.abilities[0]), expected);
            for (slot, id) in [
                (ItemSlot::TOWN_PORTAL, ItemId::TOWN_PORTAL_SCROLL),
                (ItemSlot(0), bkb),
                (ItemSlot(1), ItemId::BLINK_DAGGER),
            ] {
                assert_eq!(
                    item_readiness(&unit, slot, &ready_item(id)),
                    expected,
                    "{id:?}"
                );
            }
        }
    }

    /// The world projects an upgraded Chainmail as a unit-aimed use, though its catalogue entry
    /// is not usable: the projected aim decides.
    #[test]
    fn an_item_projected_with_an_aim_is_usable_though_its_entry_has_none() {
        let unit = dummy_body(500, false);
        let mut chainmail = ready_item(ItemId::CHAINMAIL);
        assert_eq!(item_def(ItemId::CHAINMAIL).expect("Chainmail").aim, None);
        assert_eq!(
            item_readiness(&unit, ItemSlot(0), &chainmail),
            Verdict::Illegal(RejectReason::NotCastable)
        );
        chainmail.aim = Some(dotaoss_proto::Aim::Unit);
        assert_eq!(
            item_readiness(&unit, ItemSlot(0), &chainmail),
            Verdict::Legal
        );
    }
}
