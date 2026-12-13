//! Typed reads over facts a seat was told. Unknown private fields stay unknown.
use dotaoss_proto::{AbilityView, ItemView, TalentView, Team, UnitKind, UnitView};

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
    u16::from(level)
        .saturating_sub(spent)
        .min(u16::from(u8::MAX)) as u8
}
/// Sum of item catalogue costs, independent of remaining charges.
/// O(STASH_SLOTS), over the receiving player's storage only. None is not an empty stash.
pub fn stash_value(stash: Option<&[Option<ItemView>]>) -> Option<i32> {
    let mut value = 0i32;
    for item in stash?
        .iter()
        .take(dotaoss_core::rules::STASH_SLOTS)
        .flatten()
    {
        let def = dotaoss_core::item_def(item.id)?;
        value = value.saturating_add(def.cost);
    }
    Some(value)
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

impl crate::EntityTrack {
    /// A currently observed attack target: the unit it has begun to swing at, not one it only walks up to. O(1); the
    /// folded aggro record names visible units only.
    pub fn attack_target(&self) -> Option<dotaoss_proto::EntityId> {
        if !self.visible || self.unit.hp <= 0 {
            return None;
        }
        self.fight
            .and_then(|fight| fight.target.filter(|_| fight.engaged))
    }
}

/// A finite path expressed through the ordinary ordered movement queue. O(MAX_QUEUED_ORDERS).
/// The first waypoint interrupts; each following one waits for its predecessor to finish.
pub fn movement_path_orders(points: &[dotaoss_proto::Vec2]) -> Option<Vec<crate::IssuedOrder>> {
    if points.len() > dotaoss_core::rules::MAX_QUEUED_ORDERS {
        return None;
    }
    Some(
        points
            .iter()
            .enumerate()
            .map(|(at, &point)| {
                let order = crate::IssuedOrder::hero(dotaoss_proto::Order::Move {
                    target: dotaoss_proto::Target::Pos(point),
                });
                if at == 0 { order } else { order.queued() }
            })
            .collect(),
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NearbyCreeps {
    Lane,
    Neutral,
}
/// Visible living creeps sorted by squared planar distance then identity. O(n log n),
/// n <= MAX_VIEW_UNITS. Pass the current seat view, never remembered bodies.
pub fn nearby_creeps<'a>(
    actor: &UnitView,
    visible: impl Iterator<Item = &'a UnitView>,
    radius: dotaoss_proto::Fixed,
    kind: NearbyCreeps,
    enemies: bool,
) -> Vec<dotaoss_proto::EntityId> {
    let mut found: Vec<_> = visible
        .take(dotaoss_proto::limits::MAX_VIEW_UNITS)
        .filter(|unit| {
            let definition = dotaoss_core::kind_def(unit.kind);
            let eligible = match kind {
                NearbyCreeps::Lane => {
                    definition.lane_creep
                        && (unit.team != actor.team) == enemies
                        && unit.team != Team::Neutral
                }
                NearbyCreeps::Neutral => unit.team == Team::Neutral && definition.creep,
            };
            eligible && unit.id != actor.id && unit.hp > 0 && actor.pos.within(unit.pos, radius)
        })
        .map(|unit| (actor.pos.distance_squared(unit.pos), unit.id))
        .collect();
    found.sort_unstable();
    found.into_iter().map(|(_, id)| id).collect()
}

/// O(1). Received armor can exceed the core's signed intermediate domain; reject it
/// before evaluating physical mitigation. This is a client observation boundary, not a rule change.
pub fn observed_physical_damage(amount: i32, armor: dotaoss_proto::Fixed) -> Option<i32> {
    let factor = 100 * i128::from(dotaoss_proto::Fixed::ONE.raw)
        + 2 * i128::from(dotaoss_core::rules::ARMOR_SCALE) * i128::from(armor.raw).abs();
    let product = i128::from(amount) * factor;
    if armor < dotaoss_proto::Fixed::ZERO
        && !(i128::from(i64::MIN)..=i128::from(i64::MAX)).contains(&product)
    {
        return None;
    }
    Some(dotaoss_core::mitigate(
        amount,
        dotaoss_proto::DamageKind::Physical,
        armor,
        0,
    ))
}
/// O(1) incoming damage from the seat's received statistics, unknown if a physical
/// intermediate would exceed the core projection domain.
pub fn observed_incoming_damage(
    unit: &UnitView,
    amount: i32,
    kind: dotaoss_proto::DamageKind,
) -> Option<i32> {
    match kind {
        dotaoss_proto::DamageKind::Physical => observed_physical_damage(amount, unit.armor),
        _ => Some(dotaoss_core::mitigate(
            amount,
            kind,
            unit.armor,
            dotaoss_core::magic_resist_bp(unit.magic_resist),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::tests::unit_row;
    use dotaoss_proto::{Fixed, Vec2};

    fn creep(idx: u32, team: Team, by: i32) -> UnitView {
        let mut creep = unit_row(idx, UnitKind::CreepMelee, 600);
        creep.team = team;
        creep.pos += Vec2::from_ints(by, 0);
        creep.owner = None;
        creep
    }

    fn found(actor: &UnitView, around: &[UnitView], enemies: bool) -> Vec<u32> {
        nearby_creeps(
            actor,
            around.iter(),
            Fixed::from_int(1000),
            NearbyCreeps::Lane,
            enemies,
        )
        .into_iter()
        .map(|id| id.idx)
        .collect()
    }

    #[test]
    fn a_neutral_actor_counts_the_lane_creeps_of_both_sides_as_enemies() {
        let neutral = UnitView {
            kind: UnitKind::CreepNeutral,
            ..creep(1, Team::Neutral, 0)
        };
        let around = [creep(2, Team::Radiant, 100), creep(3, Team::Dire, 200)];
        assert_eq!(found(&neutral, &around, true), [2, 3]);
        assert_eq!(found(&neutral, &around, false), Vec::<u32>::new());
    }

    #[test]
    fn a_sided_actor_separates_allies_from_enemies() {
        let radiant = creep(1, Team::Radiant, 0);
        let around = [creep(2, Team::Radiant, 100), creep(3, Team::Dire, 200)];
        assert_eq!(found(&radiant, &around, true), [3]);
        assert_eq!(found(&radiant, &around, false), [2]);
    }

    #[test]
    fn unspent_points_subtracts_learned_talents_and_clamps_to_zero() {
        assert_eq!(unspent_points(10, &[], 0, 1), 9);
        assert_eq!(unspent_points(20, &[], 2, 3), 15);
        assert_eq!(unspent_points(30, &[], 7, 8), 15);
        assert_eq!(unspent_points(5, &[], 4, 4), 0);
    }
}
