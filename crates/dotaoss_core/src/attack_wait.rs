//! From which moment of an attack an item's passive waits before it goes off again.

use dotaoss_proto::ItemId;

/// A moment of an attack.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttackMoment {
    /// The attack point: a swing falls, a missile leaves.
    Launch,
    /// The blow that hits. One that is dodged or evaded never comes to it.
    Impact,
}

/// The items that wait from the impact for what their attack lays, and lay it only if they do not
/// wait by then. Of the three that wait for it, a dodged missile costs Orb of Venom and Witch Blade
/// their cooldown and Parasma nothing, and of two Parasma missiles in the air one lays its poison
/// (Dota 7.42a, build 7029).
const LAID_AT_IMPACT: &[ItemId] = &[ItemId::DEVASTATOR];

/// From when an item waits for what its attack lays on the struck.
pub fn laid_wait_from(item: ItemId) -> AttackMoment {
    if LAID_AT_IMPACT.contains(&item) {
        AttackMoment::Impact
    } else {
        AttackMoment::Launch
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::item_def;

    #[test]
    fn every_item_that_waits_from_the_impact_lays_something_and_waits() {
        for &item in LAID_AT_IMPACT {
            let def = item_def(item).expect("a listed item is catalogued");
            assert!(def.on_attack.is_some(), "{} lays nothing", def.key);
            assert!(def.cooldown > 0, "{} waits for nothing", def.key);
        }
    }

    #[test]
    fn poison_and_witch_blade_wait_from_the_launch() {
        assert_eq!(laid_wait_from(ItemId::WITCH_BLADE), AttackMoment::Launch);
        assert_eq!(laid_wait_from(ItemId::ORB_OF_VENOM), AttackMoment::Launch);
        assert_eq!(laid_wait_from(ItemId::DEVASTATOR), AttackMoment::Impact);
    }
}
