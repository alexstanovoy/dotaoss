//! Venomancer (`npc_dota_hero_venomancer`) abilities: Venomous Gale, Snakebite,
//! Plague Ward, Poison Sting (innate), and Noxious Plague.

use dotaoss_core::isqrt64;
use dotaoss_proto::{EffectId as Ef, Fixed, Vec2};

use crate::game::Modifier;

/// Whether `held` is what has a Noxious Plague go on from its host as it leaves.
pub fn spreads_a_plague(held: &Modifier) -> bool {
    held.effect_id() == Ef::VENOMANCER_NOXIOUS_PLAGUE_CONTAGIOUS
}

pub fn advance_dir(pos: Vec2, dir: Vec2, step: Fixed) -> Vec2 {
    let dx = i64::from(dir.x.raw);
    let dy = i64::from(dir.y.raw);
    let len = isqrt64(dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy)));
    if len <= 0 {
        return Vec2 {
            x: pos.x + step,
            y: pos.y,
        };
    }
    let sx = (i128::from(dx) * i128::from(step.raw) / i128::from(len))
        .clamp(i128::from(i32::MIN), i128::from(i32::MAX)) as i32;
    let sy = (i128::from(dy) * i128::from(step.raw) / i128::from(len))
        .clamp(i128::from(i32::MIN), i128::from(i32::MAX)) as i32;
    Vec2 {
        x: Fixed {
            raw: pos.x.raw.saturating_add(sx),
        },
        y: Fixed {
            raw: pos.y.raw.saturating_add(sy),
        },
    }
}
