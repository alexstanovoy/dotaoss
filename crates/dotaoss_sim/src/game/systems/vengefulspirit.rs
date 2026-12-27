//! Vengeful Spirit (`npc_dota_hero_vengefulspirit`) abilities:
//! Magic Missile, Wave of Terror, Vengeance Aura (with Scepter Strong Illusion),
//! Retribution (innate), and Nether Swap.

use dotaoss_core::heroes::vengefulspirit::data::VENGEFULSPIRIT_RETRIBUTION_V as RETRIBUTION_V;
use dotaoss_core::{isqrt64, point_ahead};
use dotaoss_proto::{AbilityId as Ab, Angle, EffectId as Ef, Fixed, Vec2};

use crate::engine::Entity;
use crate::game::{Modifier, ModifierTable, World};

/// Tree destruction radius at Nether Swap destinations (matches Dota 7.42).
pub const NETHER_SWAP_TREE_RADIUS: i32 = 300;

/// Computes a non-zero direction vector from `from` to `to`, falling back to `caster`'s facing.
pub fn direction_or_facing(world: &World, caster: Entity, from: Vec2, to: Vec2) -> Vec2 {
    let raw = to - from;
    if isqrt64(raw.length_squared()) > 0 {
        raw
    } else {
        let facing = world
            .transform
            .get(caster)
            .map_or(Angle::default(), |t| t.facing);
        point_ahead(Vec2::ZERO, facing, Fixed::ONE)
    }
}

/// Whether `book` carries Vengeful Spirit's Retribution innate (counts as melee for items).
pub fn counts_as_melee_book(book: Option<&crate::game::AbilityBook>) -> bool {
    book.is_some_and(|b| {
        b.slots
            .iter()
            .any(|s| s.id == Ab::RETRIBUTION && s.level > 0)
    })
}

/// The armor Wave of Terror stole, if `held` is what it gives: a quarter of a hero's is finer than
/// the tenths a delta holds.
pub fn stolen_armor(held: &Modifier, modifiers: &ModifierTable) -> Option<Fixed> {
    if held.effect_id() != Ef::WAVE_OF_TERROR_BUFF {
        return None;
    }
    modifiers.cached_radius(held).map(Fixed::from_raw)
}

impl World {
    /// Returns `true` if `entity` is a Vengeance Aura Scepter Strong Illusion.
    pub fn is_vengeance_illusion(&self, entity: Entity) -> bool {
        self.has_effect(entity, Ef::VENGEANCE_HYBRID)
    }
    /// Returns the position of a living Vengeance Aura Scepter Strong Illusion for `seat` (for XP).
    pub fn vengeance_illusion_pos(&self, seat: usize) -> Option<Vec2> {
        let hero = self.seats.get(seat)?.unit?;
        let ill = self.entities.iter().find(|&e| {
            self.alive(e)
                && self.is_vengeance_illusion(e)
                && self.illusion.get(e).is_some_and(|i| i.owner() == hero)
        })?;
        self.pos(ill)
    }
    /// Bonus damage percentage from Retribution when `source` attacks/damages `target`.
    pub fn retribution_bonus_pct(
        source: Option<Entity>,
        target_mods: Option<&crate::game::Modifiers>,
        illusions: &crate::game::Table<crate::game::Illusion>,
    ) -> i32 {
        let Some(src) = source else {
            return 0;
        };
        let real_src = illusions.get(src).map_or(src, |i| i.owner());
        let marked = target_mods.is_some_and(|m| {
            m.active().any(|h| {
                h.kind.effect_id() == Ef::RETRIBUTION_TRACKER && h.source == Some(real_src)
            })
        });
        if marked {
            RETRIBUTION_V.bonus_damage.at(0).int().max(0)
        } else {
            0
        }
    }
}
