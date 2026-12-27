use super::{Budget, Seat};
use super::{distance, enemy, hero_context, is_blocked, mode_is, pending_cast_or_use};
use dotaoss_bot_sdk::memory::{KnownUnit, Snapshot};
use dotaoss_client_sdk::IssuedOrder;
use dotaoss_proto::{
    AbilityId, AbilitySlot, EffectId, Fixed, Order, StatusFlags, TalentSlot, Target, Team,
    UnitKind, UnitView, Vec2,
};
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AuxiliaryHook {
    Ability,
    Level,
    Item,
    Purchase,
    Courier,
}

impl AuxiliaryHook {
    pub const ALL: [Self; 5] = [
        Self::Ability,
        Self::Level,
        Self::Item,
        Self::Purchase,
        Self::Courier,
    ];
}

pub fn auxiliary<B: Budget>(
    meter: &mut B,
    state: &mut Seat<'_>,
    hook: AuxiliaryHook,
) -> Result<(), B::Error> {
    if hook == AuxiliaryHook::Courier {
        return super::courier::run(meter, state);
    }
    let Some((snapshot, own)) = hero_context(state, hook == AuxiliaryHook::Level) else {
        return Ok(());
    };
    let book = state.ability_book(own.id).unwrap_or(&[]);
    let work = match hook {
        AuxiliaryHook::Level => snapshot.units.len() + book.len() + snapshot.talents.len() * 8,
        AuxiliaryHook::Item => {
            snapshot.units.len() * (dotaoss_proto::limits::INVENTORY_SLOTS + 1)
                + dotaoss_proto::limits::INVENTORY_SLOTS * (own.effects.len() + 1)
        }
        _ => snapshot.units.len() * (book.len() + 3) + book.len(),
    };
    meter.charge(8 + work as u64 + state.orders.len() as u64)?;
    let order = match hook {
        AuxiliaryHook::Level => learning(state, snapshot, own),
        AuxiliaryHook::Item => super::items::use_item(state, snapshot, own),
        _ => casting(state, snapshot, own),
    };
    if let Some(order) = order {
        state.order(meter, IssuedOrder::hero(order))?;
    }
    Ok(())
}

fn learning(state: &Seat<'_>, snapshot: &Snapshot, own: &UnitView) -> Option<Order> {
    if state.orders.iter().any(|order| {
        matches!(
            order,
            IssuedOrder::Unit {
                unit: None,
                order: Order::Learn { .. } | Order::LearnTalent { .. } | Order::LearnAttributeBonus,
                ..
            }
        )
    }) {
        return None;
    }
    if let Some(talents) = snapshot
        .talents
        .iter()
        .find(|talents| Some(talents.slot) == state.current_slot)
        && let Some(allowed) = talents.may_learn
    {
        for slot in (0..TalentSlot::COUNT).filter_map(TalentSlot::new) {
            if allowed.has(slot) {
                return Some(Order::LearnTalent { talent: slot });
            }
        }
    }
    state
        .ability_book(own.id)?
        .iter()
        .enumerate()
        .filter(|(_, ability)| ability.learnable() == Some(true))
        .filter_map(|(slot, ability)| {
            Some((
                AbilitySlot::new(u8::try_from(slot).ok()?)?,
                dotaoss_core::ability_def(ability.id)?,
            ))
        })
        .min_by_key(|(slot, definition)| (!definition.ultimate, definition.passive, slot.index()))
        .map(|(slot, _)| Order::Learn { slot })
}

fn is_raze_creep(known: &KnownUnit, team: Team) -> bool {
    known.visible
        && known.unit.team != team
        && known.unit.hp > 0
        && dotaoss_core::kind_def(known.unit.kind).creep
        && known.unit.statuses.bits & (StatusFlags::INVULNERABLE | StatusFlags::MAGIC_IMMUNE) == 0
}

fn raze_radius(target: &UnitView) -> i128 {
    i128::from(dotaoss_core::rules::RAZE_RADIUS) * 65536 + i128::from(target.bound.raw.max(0))
}

fn casting(state: &Seat<'_>, snapshot: &Snapshot, own: &UnitView) -> Option<Order> {
    if mode_is(state, "retreat")
        || !own.queue().is_empty()
        || is_blocked(own)
        || pending_cast_or_use(state)
    {
        return None;
    }
    let hero = enemy(snapshot, own, UnitKind::Hero)
        .filter(|target| target.statuses.bits & StatusFlags::MAGIC_IMMUNE == 0);
    let creep = snapshot
        .units
        .iter()
        .filter(|known| is_raze_creep(known, own.team))
        .map(|known| &known.unit)
        .min_by_key(|target| (distance(own.pos, target.pos), target.id));
    for (slot, ability) in state.ability_book(own.id)?.iter().enumerate() {
        if !ability.level.is_some_and(|level| level > 0)
            || ability.passive
            || !ability.cooldown_left().is_zero()
            || ability.mana_cost().unwrap_or(i32::MAX).max(0) > own.mana
        {
            continue;
        }
        let Some(slot) = u8::try_from(slot).ok().and_then(AbilitySlot::new) else {
            continue;
        };
        if let Some(reach) = dotaoss_core::heroes::shadow_fiend::SHADOW_FIEND_RAZES
            .iter()
            .position(|known| *known == ability.id)
        {
            let target = hero
                .filter(|target| radial_fit(own, target, reach))
                .or_else(|| {
                    creep.filter(|target| {
                        i64::from(own.mana)
                            >= i64::from(ability.mana_cost().unwrap_or(i32::MAX).max(0)) * 2
                            && radial_fit(own, target, reach)
                            && creep_cluster(snapshot, own, target) >= 2
                    })
                });
            if let Some(target) = target {
                return Some(if facing_hits(own, target, reach) {
                    Order::Cast {
                        slot,
                        target: Target::None,
                    }
                } else {
                    Order::Move {
                        target: dotaoss_proto::NavTarget::Pos(target.pos),
                    }
                });
            }
        } else if ability.id == AbilityId::REQUIEM
            && own.effects.iter().any(|effect| {
                effect.id == EffectId::SOULS && effect.stacks.is_some_and(|souls| souls > 0)
            })
            && hero.is_some_and(|target| {
                distance(own.pos, target.pos) <= i128::from(own.attack_range.raw.max(0)).pow(2)
            })
        {
            return Some(Order::Cast {
                slot,
                target: Target::None,
            });
        }
    }
    None
}

fn radial_fit(own: &UnitView, target: &UnitView, reach: usize) -> bool {
    let range = i128::from(dotaoss_core::rules::RAZE_DISTANCE[reach]) * 65536;
    let radius = raze_radius(target);
    let lower = (range - radius).max(0);
    let upper = range + radius;
    (lower * lower..=upper * upper).contains(&distance(own.pos, target.pos))
}

fn facing_hits(own: &UnitView, target: &UnitView, reach: usize) -> bool {
    // Project from zero first so received coordinates cannot overflow a Fixed addition.
    let offset = dotaoss_core::raze_landing(Vec2::from_ints(0, 0), own.facing, reach);
    let x = i128::from(own.pos.x.raw) + i128::from(offset.x.raw) - i128::from(target.pos.x.raw);
    let y = i128::from(own.pos.y.raw) + i128::from(offset.y.raw) - i128::from(target.pos.y.raw);
    let radius = raze_radius(target);
    x * x + y * y <= radius * radius
}

fn creep_cluster(snapshot: &Snapshot, own: &UnitView, target: &UnitView) -> usize {
    let radius = Fixed::from_int(dotaoss_core::rules::RAZE_RADIUS);
    snapshot
        .units
        .iter()
        .filter(|known| is_raze_creep(known, own.team) && target.pos.within(known.unit.pos, radius))
        .count()
}
