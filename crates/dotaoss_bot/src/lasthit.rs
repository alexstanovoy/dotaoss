//! A conservative last hit or deny from currently visible creeps.
use crate::memory::Snapshot;
use dotaoss_proto::{StatusFlags, UnitView};

/// Plain attack after the attack class and the target's observed armor.
pub fn projected_hit(attacker: &UnitView, target: &UnitView, damage: i32) -> Option<i32> {
    let class = dotaoss_core::attack_class_pct(attacker.kind, target.kind);
    let amount =
        (i64::from(damage.max(0)) * i64::from(class) / 100).clamp(0, i64::from(i32::MAX)) as i32;
    dotaoss_client::observed_physical_damage(amount, target.armor)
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
            || !dotaoss_core::kind_def(target.kind).lane_creep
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
