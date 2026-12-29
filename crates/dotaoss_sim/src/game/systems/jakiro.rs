//! Jakiro (`npc_dota_hero_jakiro`) abilities:
//! Dual Breath, Ice Path, Liquid Fire, Liquid Ice (linked cooldown-sharing attack modifiers),
//! Double Trouble (innate), and Macropyre (with Scepter Pure/BKB-piercing & ice edges).

use dotaoss_core::isqrt64;
use dotaoss_proto::{AbilityId as Ab, Fixed, Vec2};

use crate::engine::Entity;
use crate::game::World;
use dotaoss_core::heroes::jakiro::data::JAKIRO_DOUBLE_TROUBLE_V as DOUBLE_TROUBLE_V;

/// Percent of a two-headed attacker's damage that Double Trouble takes, by the `rank` it is held
/// at, if any: less with every level of the hero.
pub fn double_trouble_reduction_pct(rank: impl Fn(Ab) -> Option<usize>, hero_level: i32) -> i32 {
    let Some(rank) = rank(Ab::DOUBLE_TROUBLE) else {
        return 0;
    };
    let hero_level = hero_level.clamp(1, i32::from(u8::MAX)) as u8;
    DOUBLE_TROUBLE_V
        .attack_damage_reduction
        .held_at_hero_level(rank, hero_level, |_| false)
        .int()
        .clamp(0, 99)
}

pub fn advance_along(pos: Vec2, dir: Vec2, dist: Fixed) -> Vec2 {
    let len = isqrt64(dir.length_squared());
    if len <= 0 {
        return pos;
    }
    let dx = (i128::from(dir.x.raw) * i128::from(dist.raw) / i128::from(len)) as i32;
    let dy = (i128::from(dir.y.raw) * i128::from(dist.raw) / i128::from(len)) as i32;
    Vec2 {
        x: Fixed {
            raw: pos.x.raw.saturating_add(dx),
        },
        y: Fixed {
            raw: pos.y.raw.saturating_add(dy),
        },
    }
}

impl World {
    pub fn jakiro_orb_reach(&self, caster: Entity, cast_range: i32) -> i32 {
        let base_attack = self.def.get(caster).map_or(0, |held| held.0.attack_range);
        let attack_range = self
            .stats
            .get(caster)
            .map_or(base_attack, |stats| stats.attack_range.to_int());
        let attack_bonus = attack_range.saturating_sub(base_attack).max(0);
        cast_range.saturating_add(attack_bonus).max(attack_range)
    }

    pub fn jakiro_orb_told_reach(&self, caster: Entity, id: Ab, cast_range: i32) -> Option<i32> {
        matches!(id, Ab::LIQUID_FIRE | Ab::LIQUID_ICE)
            .then(|| self.jakiro_orb_reach(caster, cast_range))
    }
}
