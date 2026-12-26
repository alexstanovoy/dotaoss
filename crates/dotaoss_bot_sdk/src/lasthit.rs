//! Plain-attack damage projections and conservative last-hit / deny targeting.

use crate::memory::Snapshot;
use dotaoss_core::{
    Carried, CarriedItem, attack_class_pct, carried_bonus, carried_pierces, hero_def, kind_def,
    magic_resist_bp, mitigate, rules,
};
use dotaoss_proto::{DamageKind, Fixed, StatusFlags, UnitView};

/// The health one plain attack takes off a target: the weakest swing, the
/// shown middle of the damage range, and the strongest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HitRange {
    /// The weakest swing, with no pierce riding on it.
    pub least: i32,
    /// The swing of the shown attack damage, the middle of the range.
    pub mid: i32,
    /// The strongest swing, with the pierce it may carry.
    pub most: i32,
}

/// What the items a unit's working inventory carries add: a muted stack and
/// the backpack are inert.
pub fn carried_of(unit: &UnitView) -> Carried {
    carried_bonus(
        unit.items
            .iter()
            .take(rules::INVENTORY_SLOTS)
            .flatten()
            .filter(|item| item.mute_left().is_zero())
            .map(|item| CarriedItem {
                id: item.id,
                level: item.level,
                charges: item.charges.unwrap_or(0),
                passive: true,
                mode: item.mode,
            }),
        ranged(unit),
    )
}

/// The items of a unit's working inventory, by slot: a muted stack and the
/// backpack are inert.
fn working_items(unit: &UnitView) -> impl Iterator<Item = (usize, dotaoss_proto::ItemId)> + '_ {
    unit.items
        .iter()
        .take(rules::INVENTORY_SLOTS)
        .enumerate()
        .filter_map(|(at, item)| {
            item.filter(|item| item.mute_left().is_zero())
                .map(|item| (at, item.id))
        })
}

/// Whether a unit is a hero that attacks from range, which some items count
/// for.
fn ranged(unit: &UnitView) -> bool {
    unit.hero
        .and_then(hero_def)
        .is_some_and(|hero| hero.unit.projectile_speed.is_some())
}

/// Health an attack takes from a hit-count unit, in its exact health units.
pub fn hit_count_share(attacker: &UnitView, target: &UnitView) -> Option<Fixed> {
    target.hit_health?;
    let count = kind_def(target.kind).hit_count?;
    let striker = if attacker
        .effects
        .iter()
        .any(|effect| effect.id == dotaoss_proto::EffectId::ILLUSION)
    {
        dotaoss_core::Striker::Illusion
    } else {
        dotaoss_core::Striker::of(attacker.kind, ranged(attacker))
    };
    Some(count.taken(
        striker,
        Fixed::from_int(target.max_hp.clamp(0, Fixed::MAX.to_int())),
    ))
}

/// `amount` of magical damage after the magic resistance `target` shows.
pub fn magic_taken(amount: i32, target: &UnitView) -> i32 {
    mitigate(
        amount,
        DamageKind::Magical,
        Fixed::ZERO,
        magic_resist_bp(target.magic_resist),
    )
}

/// Health one plain, uncritical attack of `attacker` takes off `target` by
/// the server's own rules, when the target wears `armor` as the blow lands and
/// the attacker's base damage is `raise` above what its view shows (damage
/// gained before the blow, such as souls from kills on the way). A raise of
/// `roll` makes `least` the swing that draws `roll` above the range's floor.
///
/// Item bonuses count as the working inventory carries them (a muted stack
/// and the backpack are inert). The outgoing amplification a spawn modifier
/// may add is hidden and read as nominal; whether a pierce
/// lands is a roll, so the pierces carried, each of which may land, only
/// raise `most`.
pub fn next_hit_raised(
    attacker: &UnitView,
    target: &UnitView,
    armor: Fixed,
    raise: i32,
) -> HitRange {
    let carried = carried_of(attacker);
    let against = kind_def(target.kind);
    let creeps = if against.creep {
        carried.damage_to_creeps
    } else {
        0
    };
    let class_pct = attack_class_pct(attacker.kind, target.kind);
    let swing = |damage: i32| {
        // Saturating: the attacker's numbers are a peer's word.
        let blow = damage.saturating_add(creeps).saturating_mul(class_pct) / 100;
        mitigate(blow, DamageKind::Physical, armor, 0)
    };
    let least = swing(attacker.attack_damage_min.saturating_add(raise));
    let mid = swing(attacker.attack_damage.max(0).saturating_add(raise));
    let mut most = swing(attacker.attack_damage_max.saturating_add(raise));
    if !against.structure {
        let pierces: i32 = carried_pierces(working_items(attacker), ranged(attacker))
            .map(|(_, pierce)| pierce.damage)
            .fold(0, i32::saturating_add);
        if pierces > 0 {
            let pierce = pierces.saturating_mul(class_pct) / 100;
            most = most.saturating_add(magic_taken(pierce, target));
        }
    }
    HitRange { least, mid, most }
}

/// Plain attack after the attack class and the target's observed armor.
pub fn projected_hit(attacker: &UnitView, target: &UnitView, damage: i32) -> Option<i32> {
    let class = attack_class_pct(attacker.kind, target.kind);
    let amount =
        (i64::from(damage.max(0)) * i64::from(class) / 100).clamp(0, i64::from(i32::MAX)) as i32;
    crate::observed_physical_damage(amount, target.armor)
}

/// Prefer a kill to a deny, then the lowest health, breaking ties by disclosed entity ID.
pub fn target<'a>(
    snapshot: &'a Snapshot,
    own: &UnitView,
) -> Result<Option<&'a UnitView>, &'static str> {
    let mut best: Option<&UnitView> = None;
    for known in &snapshot.units {
        let target = &known.unit;
        if !known.visible
            || target.hp <= 0
            || target.statuses.bits & StatusFlags::INVULNERABLE != 0
            || !kind_def(target.kind).lane_creep
        {
            continue;
        }
        let range = i128::from(own.attack_range.raw.max(0))
            + i128::from(own.bound.raw.max(0))
            + i128::from(target.bound.raw.max(0));
        if crate::geometry::distance_squared(own.pos, target.pos) > range * range {
            continue;
        }
        let hit = projected_hit(own, target, own.attack_damage_min)
            .ok_or("received attack statistics exceed projection range")?;
        if target.hp > hit
            || (target.team == own.team
                && !dotaoss_core::is_deniable(target.kind, target.hp, target.max_hp))
        {
            continue;
        }
        let rank = |unit: &UnitView| (unit.team == own.team, unit.hp, unit.id);
        if best.is_none_or(|previous| rank(target) < rank(previous)) {
            best = Some(target);
        }
    }
    Ok(best)
}
