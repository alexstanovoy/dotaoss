//! Lycan (`npc_dota_hero_lycan`) abilities: Summon Wolves, Howl, Feral Impulse,
//! Wolf Bite (Scepter), Pack Hunter (innate), and Shapeshift.

use dotaoss_core::heroes::lycan::data::{
    LYCAN_SHAPESHIFT_V, LYCAN_SUMMON_WOLVES_HIGHTAIL_V as LYCAN_WOLF_HIGHTAIL_V,
    LYCAN_SUMMON_WOLVES_INVISIBILITY_V as LYCAN_WOLF_INVISIBILITY_V,
};
use dotaoss_core::rules;
use dotaoss_proto::{AbilityId, EffectId, Fixed};

use crate::engine::Entity;
use crate::game::{AbilityState, Modifier, RemovalReason, Stats, World};

/// Hard per-owner cap on active Lycan Summon Wolves.
pub const MAX_LYCAN_WOLVES_PER_OWNER: usize = 4;

pub fn apply_lycan_attack_form(stats: &mut Stats, modifiers: Option<&crate::game::Modifiers>) {
    if modifiers.is_some_and(|mods| {
        mods.active()
            .any(|held| held.kind.effect_id() == EffectId::SHAPESHIFT)
    }) {
        stats.attack_range = rules::units(
            dotaoss_core::heroes::lycan::data::LYCAN_WOLF_BITE_V
                .attack_range
                .first()
                .int(),
        );
        stats.projectile_speed = None;
    }
}

pub fn apply_lycan_form<'a>(
    stats: &mut Stats,
    active: impl Iterator<Item = &'a Modifier>,
    night: bool,
    pace_scale_bp: i32,
    modifiers: &crate::game::ModifierTable,
) {
    let mut form = None;
    for held in active {
        let effect = held.kind.effect_id();
        match effect {
            EffectId::LYCAN_WOLF_HIGHTAIL => {
                let speed = LYCAN_WOLF_HIGHTAIL_V.min_movespeed.first().int();
                stats.move_speed = stats.move_speed.max(rules::units(speed));
            }
            EffectId::SHAPESHIFT => form = Some(held),
            EffectId::SHAPESHIFT_SPEED if form.is_none() => form = Some(held),
            _ => {}
        }
    }
    let Some(form) = form else { return };
    let level = modifiers.cached_radius(form).unwrap_or(0) as usize;
    let effect = form.kind.effect_id();
    let speed = LYCAN_SHAPESHIFT_V.speed.at(level).int();
    stats.move_speed = stats
        .move_speed
        .max(Fixed::from_ratio(speed * pace_scale_bp, rules::NOMINAL_BP));
    if effect == EffectId::SHAPESHIFT_SPEED {
        return;
    }
    let bonus_hp = LYCAN_SHAPESHIFT_V.health_bonus.at(level).int();
    stats.max_hp += rules::units(bonus_hp);
    stats.extra_hp_bonus += bonus_hp;
    if night {
        stats.vision += rules::units(LYCAN_SHAPESHIFT_V.bonus_night_vision.at(level).int());
    }
}

pub fn wolf_ability(id: AbilityId) -> AbilityState {
    AbilityState {
        id,
        level: 1,
        cooldown: 0,
        auto_cast: false,
    }
}

impl World {
    pub fn break_lycan_wolf_invisibility(&mut self, wolf: Entity) {
        if self.carried_level(wolf, AbilityId::LYCAN_WOLF_INVISIBILITY) == 0 {
            return;
        }
        self.remove_effect(wolf, RemovalReason::Consumed, EffectId::LYCAN_WOLF_INVIS);
        let fade = LYCAN_WOLF_INVISIBILITY_V.fade_delay.first().secs().ticks();
        let at = self.tick + fade;
        if let Some(summon) = self.timed_summons.0.iter_mut().find(|s| s.entity == wolf) {
            summon.invisible_again_at = Some(at);
        }
    }
}
