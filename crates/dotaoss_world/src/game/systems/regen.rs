//! Mending health and mana over time.

use dotaoss_proto::Fixed;

use crate::game::{EntityAllocator, Health, Mana, Stats, Table};

/// Adds what each entity mends to its health and mana, up to its maximum.
/// An entity already dead, a hero lying dead among them, mends nothing.
pub fn regenerate(
    entities: &EntityAllocator,
    stats: &Table<Stats>,
    health: &mut Table<Health>,
    mana: &mut Table<Mana>,
    modifiers: &mut crate::game::ModifierTable,
) {
    for entity in entities.iter() {
        let Some(stat) = stats.get(entity) else {
            continue;
        };
        if health
            .get(entity)
            .is_some_and(|pool| pool.hp <= Fixed::ZERO)
        {
            continue;
        }
        super::restoration::heal_scaled(
            entity,
            super::restoration::Gain {
                amount: stat.hp_regen,
                redirected: stat.hp_regen_redirect,
            },
            None,
            stats,
            health,
            modifiers,
        );
        if let Some(mp) = mana.get_mut(entity)
            && (mp.mana < stat.max_mana || mp.tether_restoration.is_some())
        {
            mp.restore(stat.mana_regen, stat.max_mana);
        }
    }
}
