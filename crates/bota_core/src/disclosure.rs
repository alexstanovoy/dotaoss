use bota_proto::{
    AbilityId, EffectId, EffectView, EntityId, Inflictor, LotusTier, StatusFlags, Team, Vec2,
};

use crate::{GrowthClock, POOL_GROWTH, POOL_MAX_LOTUSES, rules::Schedule};

/// The actor named by a public objective event belongs to the acting side.
pub fn objective_actor(
    viewer: Team,
    acting_side: Team,
    actor: Option<EntityId>,
) -> Option<EntityId> {
    actor.filter(|_| viewer == acting_side)
}

/// A visible body can be linked to an enemy seat while the viewer sees no same-side image of it:
/// what the viewer cannot see tells it nothing, not even that it stands.
pub fn enemy_seat_hero_visible(visible: bool, has_image: bool) -> bool {
    visible && !has_image
}

/// An event affecting a unit is known to the unit's side and to sides that witnessed it.
pub fn knows_unit_event(viewer: Team, subject: Option<Team>, witnessed: bool) -> bool {
    subject == Some(viewer) || witnessed
}

/// An attack's target is identified by sight of either a unit or a ground object.
pub fn attack_target(target: &mut Option<EntityId>, visible: impl FnOnce(EntityId) -> bool) {
    *target = target.filter(|&id| visible(id));
}

/// Whether an effect contributes a stun disclosed only to the wearer's side.
pub fn wearer_only_stun(effect: EffectId) -> bool {
    effect == EffectId::HOOK_FOLLOWTHROUGH
}

/// The wearer's side needs its hidden stun for order admission.
pub fn wearer_statuses(bits: u32, own_side: bool, wearer_only: bool) -> u32 {
    if own_side {
        bits | if wearer_only { StatusFlags::STUNNED } else { 0 }
    } else {
        let hidden = if wearer_only { StatusFlags::STUNNED } else { 0 };
        bits & !(StatusFlags::PRIVATE | hidden)
    }
}

/// The modifiers visible on an identified illusion.
pub fn shown_illusion(effects: &[EffectView]) -> bool {
    effects.iter().any(|effect| {
        matches!(
            effect.id,
            EffectId::ILLUSION | EffectId::REFLECTION_ILLUSION | EffectId::VENGEANCE_HYBRID
        )
    })
}

/// The effects of visibly distinct ability images. Ability-stamped markers keep these
/// distinguishable without revealing camouflaged illusions of the same hero.
pub fn public_illusion_effect(id: EffectId, inflictor: Option<Inflictor>) -> bool {
    match (id, inflictor) {
        (EffectId::REFLECTION_ILLUSION | EffectId::VENGEANCE_HYBRID, _)
        | (
            EffectId::ILLUSION,
            Some(Inflictor::Ability(
                AbilityId::REFLECTION
                | AbilityId::WALL_OF_REPLICA
                | AbilityId::NORMAL_PUNCH
                | AbilityId::DARK_PORTRAIT
                | AbilityId::VENGEANCE_AURA,
            )),
        ) => true,
        (EffectId::ILLUSION, Some(Inflictor::Ability(AbilityId::CONJURE_IMAGE))) => {
            crate::heroes::terrorblade::data::TERRORBLADE_CONJURE_IMAGE_V
                .appear_as_illusion.first().int() > 0
        }
        _ => false,
    }
}

pub fn redact_illusion_timer(effects: &mut Vec<EffectView>) {
    effects.retain(|effect| effect.id != EffectId::TIMED_LIFE);
    for effect in effects
        .iter_mut()
        .filter(|effect| effect.id == EffectId::ILLUSION)
    {
        effect.ticks_left = None;
        effect.ticks_total = None;
    }
}

/// A rooted tree can be learned from any cell the trunk covers.
pub fn sees_rooted_tree(at: Vec2, sees_cell: impl FnMut((usize, usize)) -> bool) -> bool {
    crate::tree_cells(at).any(sees_cell)
}

/// A pool's visible or estimated count advances only by the public conversion and growth rules.
pub fn advance_lotuses(held: u8, from: LotusTier, to: LotusTier, growths: u32) -> u8 {
    let converted = crate::rounded_up(held, from, to);
    u32::from(converted)
        .saturating_add(growths)
        .min(u32::from(POOL_MAX_LOTUSES)) as u8
}

/// The growth a side can infer between samples, using the public game clock.
pub fn infer_lotuses(
    held: u8,
    mut tier: LotusTier,
    before: u32,
    now: u32,
    schedule: Schedule,
) -> u8 {
    let growth = GrowthClock {
        first_after_horn: POOL_GROWTH.first,
        period: POOL_GROWTH.period,
        cap: u32::MAX,
    };
    let mut count = held;
    let mut clock = before;
    for (after_horn, next_tier) in [
        (crate::GREAT_AFTER_HORN, LotusTier::Great),
        (crate::GREATER_AFTER_HORN, LotusTier::Greater),
    ] {
        let change = schedule.horn.saturating_add(after_horn);
        if change > now || next_tier <= tier {
            continue;
        }
        let end = change.saturating_sub(1).max(clock);
        let blooms = growth
            .count(end, schedule)
            .saturating_sub(growth.count(clock, schedule));
        count = advance_lotuses(count, tier, tier, blooms);
        count = advance_lotuses(count, tier, next_tier, 0);
        tier = next_tier;
        clock = end;
    }
    let blooms = growth
        .count(now, schedule)
        .saturating_sub(growth.count(clock, schedule));
    advance_lotuses(count, tier, tier, blooms)
}

/// The estimate's timer follows the public schedule and its own capacity.
pub fn lotus_next_growth(estimated: u8, clock: u32, schedule: Schedule) -> Option<u32> {
    (estimated < POOL_MAX_LOTUSES).then(|| crate::next_growth_in(clock, schedule))
}
