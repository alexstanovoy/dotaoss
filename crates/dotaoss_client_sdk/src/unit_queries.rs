//! Typed reads over facts a seat was told. Unknown private fields stay unknown.
use dotaoss_proto::{AbilityView, TalentView, Team, UnitKind, UnitView};

/// Unspent ability points of an observed friendly hero across abilities, talents, and Attribute Bonus.
/// O(n²) for at most MAX_ABILITY_SLOTS slots: shared rank groups count once.
pub fn ability_points(unit: &UnitView, talent: Option<&TalentView>, viewer: Team) -> Option<u8> {
    if unit.team != viewer {
        return None;
    }
    if unit.kind != UnitKind::Hero {
        return Some(0);
    }
    let talent = talent?;
    let learned_talents = talent.learned.bits.count_ones() as u8;
    Some(unspent_points(
        unit.level,
        &unit.abilities,
        talent.attribute_bonus,
        learned_talents,
    ))
}
/// O(n²), bounded by the ability-slot limit; the same learn-group registry as the simulation.
pub fn unspent_points(
    level: u8,
    abilities: &[AbilityView],
    attribute_bonus: u8,
    learned_talents: u8,
) -> u8 {
    let mut spent = u16::from(attribute_bonus).saturating_add(u16::from(learned_talents));
    for (at, ability) in abilities
        .iter()
        .take(dotaoss_proto::limits::MAX_ABILITY_SLOTS)
        .enumerate()
    {
        let raze = matches!(
            ability.id,
            dotaoss_proto::AbilityId::RAZE_MID | dotaoss_proto::AbilityId::RAZE_FAR
        );
        if (dotaoss_core::is_linked_sub_ability(ability.id) && !raze)
            || dotaoss_core::is_hero_innate(ability.id)
            || dotaoss_core::ability_def(ability.id).is_some_and(|def| {
                def.granted_at.is_some() || def.granted_by_shard || def.granted_by_scepter
            })
        {
            continue;
        }
        let group = dotaoss_core::learn_group(ability.id);
        if !abilities[..at]
            .iter()
            .any(|other| dotaoss_core::learn_group(other.id) == group)
        {
            spent = spent.saturating_add(u16::from(ability.level.unwrap_or(0)));
        }
    }
    let bonus = if abilities
        .iter()
        .take(dotaoss_proto::limits::MAX_ABILITY_SLOTS)
        .any(|ability| ability.id == dotaoss_proto::AbilityId::INVOKE)
    {
        dotaoss_core::INVOKE_BONUS_ABILITY_POINT_LEVELS
            .iter()
            .filter(|&&at| level >= at)
            .count() as u16
    } else {
        0
    };
    u16::from(level)
        .saturating_add(bonus)
        .saturating_sub(spent)
        .min(u16::from(u8::MAX)) as u8
}

/// What [`item_stock`] answers for an item the shops keep no stock of: it is always on sale.
pub const UNLIMITED_STOCK: i32 = -1;

/// Remaining public stock of the receiving team's shop. O(stock entries).
/// None means a missing limited-stock observation; [`UNLIMITED_STOCK`] means an unlimited item.
pub fn item_stock(
    stock: &[dotaoss_proto::StockView],
    team: Team,
    item: dotaoss_proto::ItemId,
) -> Option<i32> {
    let def = dotaoss_core::item_def(item)?;
    if def.stock.is_none() {
        return Some(UNLIMITED_STOCK);
    }
    stock
        .iter()
        .take(dotaoss_proto::limits::MAX_VIEW_STOCK)
        .find(|row| row.team == team && row.item == item)
        .map(|row| i32::from(row.left))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unspent_points_subtracts_learned_talents_and_clamps_to_zero() {
        assert_eq!(unspent_points(10, &[], 0, 1), 9);
        assert_eq!(unspent_points(20, &[], 2, 3), 15);
        assert_eq!(unspent_points(30, &[], 7, 8), 15);
        assert_eq!(unspent_points(5, &[], 4, 4), 0);
    }
}
