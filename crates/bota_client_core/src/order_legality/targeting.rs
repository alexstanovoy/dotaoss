//! Admission rules that depend on the projected spellbook or target.

use bota_core::control::{Act, observed_control};
use bota_core::{AbilityDef, TargetTeam, ability_data, ability_def, admission};
use bota_proto::{
    AbilityId, AbilitySlot, AbilityView, EffectId, HeroUpgrades, RejectReason, StatusFlags,
    UnitKind, UnitView,
};

use super::{UnknownReason, Verdict, readiness};

pub(super) fn uncertain_book_slot(body: &UnitView, slot: AbilitySlot, shown: AbilityId) -> bool {
    // The normal and drafted books map projected slots differently. A hidden innate
    // before this index can shift the projected slot without a wire mapping.
    body.hero.and_then(bota_core::hero_def).is_some_and(|hero| {
        let index = usize::from(slot.0);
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
    let Some(ability) = body.abilities.get(usize::from(slot.0)) else {
        return Verdict::Illegal(RejectReason::EmptySlot);
    };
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
    bota_core::ability_alt_cast(def, upgrades)
        .map_or(Verdict::Unknown(UnknownReason::HiddenState), |allowed| {
            Verdict::from_check(allowed, RejectReason::NotCastable)
        })
}

pub(super) fn cast_readiness(
    body: &UnitView,
    ability: &AbilityView,
    blessed: bool,
    owner: crate::OwnerUpgrades,
) -> Verdict {
    let upgrades = owner.upgrades;
    match ability.id {
        AbilityId::FREEZING_FIELD_STOP | AbilityId::NOTHL_PROJECTION_END
            if ability.level == Some(0) =>
        {
            // The projected level is suppressed outside its channel or transformation,
            // but admission reads the rank kept in the book.
            return Verdict::Unknown(UnknownReason::HiddenState);
        }
        AbilityId::BERSERKERS_BLOOD | AbilityId::DISPERSION => match upgrades {
            Some(upgrades) if !upgrades.shard => {
                return Verdict::Illegal(if ability.id == AbilityId::DISPERSION {
                    RejectReason::NotLearned
                } else {
                    RejectReason::NotCastable
                });
            }
            None => return Verdict::Unknown(UnknownReason::HiddenState),
            _ => (),
        },
        // The zip's buff is the owner's own: a recast while it travels is refused first.
        AbilityId::BALL_LIGHTNING if readiness::has_effect(body, EffectId::BALL_LIGHTNING) => {
            return Verdict::Illegal(RejectReason::Disabled);
        }
        _ => (),
    }
    let ready = readiness::ability_readiness_with_owner(body, ability, blessed, owner);
    if ability.id == AbilityId::ARMAGEDDON {
        // The Phantasm cast that grants this command is tracked in the server's combat state.
        ready.and(Verdict::Unknown(UnknownReason::HiddenState))
    } else {
        ready
    }
}

pub(super) fn unit_target(
    body: &UnitView,
    mark: &UnitView,
    def: &AbilityDef,
    scepter: impl FnOnce() -> Option<bool>,
    upgrades: Option<HeroUpgrades>,
) -> Verdict {
    let allied = body.team == mark.team;
    let self_target = body.id == mark.id;
    if let Some(reason) = bota_core::cast_unit_refusal(def.id, self_target, allied, mark.statuses) {
        return Verdict::Illegal(reason);
    }
    let facts = admission::TargetFacts {
        invulnerable: Some(bota_core::ability_blocked_by_invulnerability(
            def.id,
            mark.statuses.bits & StatusFlags::INVULNERABLE != 0,
            mark.statuses.bits & StatusFlags::SONG_SLEEP_ONLY != 0,
        )),
        ..view_facts(body, mark)
    };
    let admitted = view_verdict(admission::admit_target(
        admission::TargetSpec::of_ability(def),
        facts,
    ));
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
        AbilityId::SPROUT => {
            mark.kind == UnitKind::Courier
                || mark
                    .neutral_creep
                    .and_then(|id| bota_core::NEUTRALS.get(usize::from(id.0)))
                    .is_some_and(|neutral| neutral.def.ancient)
        }
        AbilityId::DEATH_CHARGE => {
            !allied
                || self_target
                || mark.kind == UnitKind::Courier
                || mark
                    .neutral_creep
                    .and_then(|id| bota_core::NEUTRALS.get(usize::from(id.0)))
                    .is_some_and(|neutral| neutral.def.ancient)
        }
        AbilityId::MARCI_BODYGUARD => self_target || !allied || mark.kind != UnitKind::Hero,
        AbilityId::MARCI_DISPOSE | AbilityId::MARCI_REBOUND => {
            if self_target
                || bota_core::kind_def(mark.kind).structure
                || matches!(
                    mark.kind,
                    UnitKind::Ward
                        | UnitKind::WardSentry
                        | UnitKind::WardCombat
                        | UnitKind::Courier
                )
            {
                return Verdict::Illegal(RejectReason::WrongTargetKind);
            }
            if def.id == AbilityId::MARCI_REBOUND && !allied {
                return upgrades.map_or(Verdict::Unknown(UnknownReason::HiddenState), |upgrades| {
                    Verdict::from_check(upgrades.shard, RejectReason::WrongTargetKind)
                });
            }
            false
        }
        AbilityId::BOULDER_SMASH | AbilityId::GEOMAGNETIC_GRIP | AbilityId::PETRIFY => {
            return earth_spirit_unit(body, mark, def.id);
        }
        _ => false,
    };
    Verdict::from_check(
        !rejected
            && (allied
                || !ability_data(def.key)
                    .is_some_and(|data| data.target_team == Some(TargetTeam::Friendly))),
        RejectReason::WrongTargetKind,
    )
}

/// The target stage of admission for a unit an item use names; what is given away is no use.
pub(super) fn item_unit_target(
    body: &UnitView,
    mark: &UnitView,
    def: &bota_core::ItemDef,
    gives: bool,
) -> Verdict {
    if gives {
        return Verdict::Legal;
    }
    view_verdict(admission::admit_target(
        admission::TargetSpec::of_item(def),
        view_facts(body, mark),
    ))
}

/// What a view shows of the unit an order names, as admission reads it.
fn view_facts(body: &UnitView, mark: &UnitView) -> admission::TargetFacts {
    admission::TargetFacts {
        self_target: body.id == mark.id,
        allied: body.team == mark.team,
        invulnerable: Some(mark.statuses.bits & StatusFlags::INVULNERABLE != 0),
        debuff_immune: Some(mark.statuses.bits & StatusFlags::DEBUFF_IMMUNE != 0),
        magic_immune: Some(mark.kind == UnitKind::Courier),
        // Spell Steal's donor history is the server's alone.
        steal_history: None,
    }
}

fn view_verdict(verdict: admission::Verdict) -> Verdict {
    match verdict {
        admission::Verdict::Legal => Verdict::Legal,
        admission::Verdict::Illegal(reason) => Verdict::Illegal(reason),
        admission::Verdict::Unknown => Verdict::Unknown(UnknownReason::HiddenState),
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
        _ => unreachable!(),
    };
    if rejected || (mark.statuses.bits & StatusFlags::INVULNERABLE != 0 && !petrified) {
        Verdict::Illegal(RejectReason::WrongTargetKind)
    } else {
        // Unit-targeted stone spells check cached sight and private control conditions.
        Verdict::Unknown(UnknownReason::HostilitySight)
    }
}
