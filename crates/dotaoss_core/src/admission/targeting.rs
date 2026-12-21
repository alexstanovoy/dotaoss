//! Admission rules that depend on the projected spellbook or target.

use dotaoss_proto::{
    AbilityId, AbilitySlot, AbilityView, EffectId, HeroUpgrades, RejectReason, StatusFlags,
    UnitKind, UnitView,
};

use crate::control::{Act, observed_control};
use crate::{AbilityDef, ItemDef, ability_def};

use super::rules::{TargetFacts, TargetSpec, admit_target, recast_blocking_effect};
use super::{OwnerUpgrades, UnknownReason, Verdict, readiness};

#[expect(
    clippy::indexing_slicing,
    reason = "hero.abilities.get(index) succeeded on the preceding conjunct so ..=index is in bounds"
)]
pub(super) fn uncertain_book_slot(body: &UnitView, slot: AbilitySlot, shown: AbilityId) -> bool {
    // The normal and drafted books map projected slots differently. A hidden innate
    // before this index can shift the projected slot without a wire mapping.
    body.hero.and_then(crate::hero_def).is_some_and(|hero| {
        let index = usize::from(slot.index());
        hero.abilities.get(index).is_some_and(|&id| id != shown)
            && hero.abilities[..=index]
                .iter()
                .any(|&id| ability_def(id).is_some_and(|def| def.hidden))
    })
}

pub(super) fn toggle_auto(
    body: &UnitView,
    slot: AbilitySlot,
    upgrades: Option<HeroUpgrades>,
) -> Verdict {
    if !observed_control(body).allows(Act::Toggle) {
        return Verdict::Illegal(RejectReason::Disabled);
    }
    let index = usize::from(slot.index());
    let Some(ability) = body.abilities.get(index) else {
        return if body.abilities.is_empty() || index >= dotaoss_proto::limits::MAX_ABILITY_SLOTS {
            Verdict::Illegal(RejectReason::EmptySlot)
        } else {
            // Hidden trailing book slots (innates / universal interactions) are omitted from the
            // projected HUD bar; server `check_toggle_auto` refuses them with `NotCastable` rather
            // than `EmptySlot`.
            Verdict::Unknown(UnknownReason::HiddenState)
        };
    };
    if ability.id == AbilityId::EMPTY {
        return Verdict::Illegal(RejectReason::EmptySlot);
    }
    if (ability.level.is_some_and(|level| level > 0)
        && matches!(ability.id, AbilityId::ENSNARE | AbilityId::SHADOW_POISON))
        || uncertain_book_slot(body, slot, ability.id)
    {
        return Verdict::Unknown(UnknownReason::HiddenState);
    }
    let Some(def) =
        ability_def(ability.id).filter(|_| ability.level.is_some_and(|level| level > 0))
    else {
        return Verdict::Illegal(RejectReason::NotCastable);
    };
    crate::ability_alt_cast(def, upgrades)
        .map_or(Verdict::Unknown(UnknownReason::HiddenState), |allowed| {
            Verdict::from_check(allowed, RejectReason::NotCastable)
        })
}

/// Splits ability cast readiness into `(pre_target_blocked, post_target_mana)` matching
/// `World::cast_refusal`'s `cast_blocked -> target -> check_cast_mana` order.
pub(super) fn cast_blocked_and_mana(
    body: &UnitView,
    ability: &AbilityView,
    blessed: bool,
    owner: OwnerUpgrades,
) -> (Verdict, Verdict) {
    let upgrades = owner.upgrades;
    match ability.id {
        AbilityId::ARMAGEDDON => {
            // The Phantasm cast that grants this command is tracked in the server's combat state
            // and checked (`NotReady`) before control, target, or mana refusals.
            return (Verdict::Unknown(UnknownReason::HiddenState), Verdict::Legal);
        }
        AbilityId::FREEZING_FIELD_STOP | AbilityId::NOTHL_PROJECTION_END
            if ability.level == Some(0) =>
        {
            // The projected level is suppressed outside its channel or transformation,
            // but admission reads the rank kept in the book.
            return (Verdict::Unknown(UnknownReason::HiddenState), Verdict::Legal);
        }
        AbilityId::BERSERKERS_BLOOD | AbilityId::DISPERSION => match upgrades {
            Some(upgrades) if !upgrades.shard => {
                return (
                    Verdict::Illegal(if ability.id == AbilityId::DISPERSION {
                        RejectReason::NotLearned
                    } else {
                        RejectReason::NotCastable
                    }),
                    Verdict::Legal,
                );
            }
            None => return (Verdict::Unknown(UnknownReason::HiddenState), Verdict::Legal),
            _ => (),
        },
        // The zip's buff is the owner's own: a recast while it travels is refused first.
        AbilityId::BALL_LIGHTNING if readiness::has_effect(body, EffectId::BALL_LIGHTNING) => {
            return (Verdict::Illegal(RejectReason::Disabled), Verdict::Legal);
        }
        _ => (),
    }
    if recast_blocking_effect(ability.id).is_some_and(|effect| readiness::has_effect(body, effect))
    {
        return (Verdict::Illegal(RejectReason::Disabled), Verdict::Legal);
    }
    readiness::ability_blocked_and_mana(body, ability, blessed, owner)
}

pub(super) fn unit_target(
    body: &UnitView,
    mark: &UnitView,
    def: &AbilityDef,
    scepter: impl FnOnce() -> Option<bool>,
    omniscient: bool,
    blocked: bool,
) -> Verdict {
    let allied = body.team == mark.team;
    let self_target = body.id == mark.id;
    if let Some(reason) = crate::cast_unit_refusal(def.id, self_target, allied, mark.statuses) {
        return Verdict::Illegal(reason);
    }
    let facts = TargetFacts {
        invulnerable: Some(blocked),
        ..view_facts(body, mark, omniscient)
    };
    let admitted = admit_target(TargetSpec::of_ability(def), facts);
    if admitted != Verdict::Legal {
        return admitted;
    }
    let rejected = match def.id {
        AbilityId::HOLY_PERSUASION if allied && !self_target => {
            return Verdict::Unknown(UnknownReason::HiddenState);
        }
        AbilityId::BLOODLUST | AbilityId::FIRE_SHIELD => {
            !allied
                || matches!(
                    mark.kind,
                    UnitKind::Ward
                        | UnitKind::WardSentry
                        | UnitKind::WardCombat
                        | UnitKind::Courier
                )
        }
        AbilityId::DOOM if self_target => {
            return scepter().map_or(Verdict::Unknown(UnknownReason::HiddenState), |has| {
                Verdict::from_check(has, RejectReason::WrongTargetKind)
            });
        }
        AbilityId::DOOM => allied,
        AbilityId::SPROUT | AbilityId::DEATH_CHARGE => {
            (def.id == AbilityId::DEATH_CHARGE && (!allied || self_target))
                || mark.kind == UnitKind::Courier
                || mark
                    .neutral_creep
                    .and_then(|id| crate::NEUTRALS.get(usize::from(id.0)))
                    .is_some_and(|neutral| neutral.def.ancient)
        }
        AbilityId::BOULDER_SMASH | AbilityId::GEOMAGNETIC_GRIP | AbilityId::PETRIFY => {
            return earth_spirit_unit(body, mark, def.id);
        }
        _ => false,
    };
    // The caller checks side and kind against the upgraded targeting row.
    Verdict::from_check(!rejected, RejectReason::WrongTargetKind)
}

/// The target stage of admission for a unit an item use names; what is given away is no use.
pub(super) fn item_unit_target(
    body: &UnitView,
    mark: &UnitView,
    def: &ItemDef,
    gives: bool,
    omniscient: bool,
) -> Verdict {
    if gives {
        return Verdict::Legal;
    }
    admit_target(TargetSpec::of_item(def), view_facts(body, mark, omniscient))
}

/// What a view shows of the unit an order names, as admission reads it.
fn view_facts(body: &UnitView, mark: &UnitView, omniscient: bool) -> TargetFacts {
    TargetFacts {
        self_target: body.id == mark.id,
        allied: body.team == mark.team,
        illusion: (omniscient || body.team == mark.team || mark.is_illusion)
            .then_some(mark.is_illusion),
        invulnerable: Some(mark.statuses.bits & StatusFlags::INVULNERABLE != 0),
        debuff_immune: Some(mark.statuses.bits & StatusFlags::DEBUFF_IMMUNE != 0),
        magic_immune: Some(mark.kind == UnitKind::Courier),
        // Spell Steal's donor history is the server's alone.
        steal_history: None,
        has_mana: Some(mark.max_mana > 0),
    }
}

fn earth_spirit_unit(body: &UnitView, mark: &UnitView, id: AbilityId) -> Verdict {
    let petrified = readiness::has_effect(mark, EffectId::EARTH_SPIRIT_PETRIFIED)
        || readiness::has_effect(mark, EffectId::EARTH_SPIRIT_PETRIFIED_ENEMY);
    let allied = body.team == mark.team;
    let self_target = body.id == mark.id;
    let rejected = match id {
        AbilityId::BOULDER_SMASH => self_target && !petrified,
        AbilityId::GEOMAGNETIC_GRIP => {
            self_target || (!allied && !petrified) || readiness::has_effect(mark, EffectId::DUEL)
        }
        AbilityId::PETRIFY => mark.kind != UnitKind::Hero,
        _ => return Verdict::Unknown(UnknownReason::HiddenState),
    };
    if rejected || (mark.statuses.bits & StatusFlags::INVULNERABLE != 0 && !petrified) {
        Verdict::Illegal(RejectReason::WrongTargetKind)
    } else {
        // Unit-targeted stone spells check cached sight and private control conditions.
        Verdict::Unknown(UnknownReason::HostilitySight)
    }
}
