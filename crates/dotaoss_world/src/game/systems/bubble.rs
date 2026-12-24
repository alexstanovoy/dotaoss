//! Water bubbles: the barrier a Marshmage puts on an ally, and the mend it
//! bursts into.
//!
//! The cast that puts one up is [`World::cast_spell`]'s: it lays a
//! `ModifierKind::Spell` of the bubble's ability on the ally, the damage it
//! can still soak as its `amount` and its life as its time.

use dotaoss_core::{Act, FourLevels, NeutralAbility, Spell, at_level, kind_def, rules};
use dotaoss_proto::{Fixed, UnitKind};

use crate::game::{Entity, World};

/// The bubble an ability puts up, if it puts one up.
fn bubble_of(ability: NeutralAbility) -> Option<(FourLevels, i32, i32)> {
    match *ability.spell() {
        Spell::Cast {
            act:
                Act::Bubble {
                    absorb,
                    heal_pct,
                    radius,
                    ..
                },
            ..
        } => Some((absorb, heal_pct, radius)),
        _ => None,
    }
}

/// Whether `ability` puts up a magical-damage bubble.
pub(crate) fn is_bubble(ability: NeutralAbility) -> bool {
    bubble_of(ability).is_some()
}

impl World {
    pub(super) fn burst_bubble(
        &mut self,
        on: Entity,
        source: Option<Entity>,
        ability: NeutralAbility,
        level: u8,
    ) {
        let Some((absorb, heal_pct, radius)) = bubble_of(ability) else {
            return;
        };
        let heal = at_level(&absorb, level) * heal_pct / 100;
        if heal == 0 {
            return;
        }
        let (Some(side), Some(at)) = (self.team.get(on).copied(), self.pos(on)) else {
            return;
        };
        let caster = source.unwrap_or(on);
        let reach = if radius > 0 {
            self.ability_reach(
                caster,
                ability.id(),
                self.devour_ability_radius(
                    caster,
                    Some(dotaoss_proto::Inflictor::Ability(ability.id())),
                    radius,
                ),
            )
        } else {
            rules::units(0)
        };
        for ally in self.entities.iter().collect::<Vec<_>>() {
            let near =
                ally == on || (radius > 0 && self.pos(ally).is_some_and(|p| p.within(at, reach)));
            if near && self.team.get(ally).copied() == Some(side) && self.living_unit(ally) {
                self.mend(on, ally, heal);
            }
        }
    }

    /// Whether a unit is alive and not a building, a ward or a missile.
    pub(crate) fn living_unit(&self, entity: Entity) -> bool {
        self.alive(entity)
            && self
                .kind
                .get(entity)
                .is_some_and(|kind| !kind_def(*kind).structure && *kind != UnitKind::Ward)
    }

    /// Mends a unit by `amount`, up to its maximum.
    pub(crate) fn mend(&mut self, source: Entity, entity: Entity, amount: i32) {
        self.mend_part(source, entity, Fixed::from_int(amount));
    }

    /// Mends a unit by `amount`, a fraction of a point included, up to its
    /// maximum: the share its Health Restoration lets through.
    pub(crate) fn mend_part(&mut self, source: Entity, entity: Entity, amount: Fixed) {
        super::restoration::heal_from(
            Some(source),
            entity,
            amount,
            None,
            &self.stats,
            &mut self.health,
            &mut self.modifiers,
        );
    }
}

/// The share of a heal of `amount` a Health Restoration of `bp` lets through.
pub(crate) fn restored(amount: Fixed, bp: i32) -> Fixed {
    let raw = i64::from(amount.raw) * i64::from(bp) / i64::from(dotaoss_core::rules::NOMINAL_BP);
    Fixed {
        raw: raw.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
    }
}
