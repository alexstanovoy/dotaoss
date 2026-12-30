//! Undying (`npc_dota_hero_undying`):
//! - Q — Decay (`undying_decay`)
//! - W — Soul Rip (`undying_soul_rip`)
//! - E — Tombstone (`undying_tombstone`) + Deathlust Zombies
//! - D (Shard) — Undying Bite (`undying_bite`)
//! - Innate — Ceaseless Dirge (`undying_ceaseless_dirge`)
//! - R — Flesh Golem (`undying_flesh_golem`)

use dotaoss_core::{ModifierKind as Mk, StatDelta};
use dotaoss_proto::{EffectId as Ef, Fixed};

use crate::game::World;

pub fn apply_bite_attack_form(
    stats: &mut crate::game::Stats,
    modifiers: Option<&crate::game::Modifiers>,
) {
    let melee_range = Fixed::from_int(150);
    if (stats.projectile_speed.is_some() || stats.attack_range > melee_range)
        && modifiers.is_some_and(|mods| {
            !crate::game::has_debuff_immunity(mods)
                && mods
                    .active()
                    .any(|held| held.kind.effect_id() == Ef::UNDYING_BITE)
        })
    {
        stats.projectile_speed = None;
        stats.attack_range = melee_range;
    }
}

impl World {
    /// Each independent steal contributes its Strength to one visible Decay counter.
    pub fn decay_counter_strength(kind: Mk, delta: StatDelta) -> Option<u32> {
        match kind {
            Mk::StatMod {
                effect: Ef::DECAY_BUFF | Ef::DECAY_DEBUFF,
                ..
            } => Some(u32::from(delta.str_tenths.unsigned_abs()) / 10),
            _ => None,
        }
    }
    /// Whether `seat` is dead and awaiting Undying's Ceaseless Dirge 2.0s auto-respawn
    /// (`ECON-08`: blocks `Order::Buyback`).
    pub fn has_ceaseless_dirge_pending(&self, seat: &crate::game::Seat) -> bool {
        seat.dead()
            && seat.unit.is_some_and(|hero| {
                self.modifiers.get(hero).is_some_and(|m| {
                    m.active()
                        .any(|h| h.kind.effect_id() == Ef::CEASELESS_DIRGE_BUFF)
                })
            })
    }

    pub fn undying_uses_attack_point_cast(id: dotaoss_proto::AbilityId) -> bool {
        id == dotaoss_proto::AbilityId::UNDYING_BITE
    }
}
