//! Ursa (`npc_dota_hero_ursa`) abilities: Earthshock, Overpower, Fury Swipes,
//! Maul (innate), and Enrage.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef};

use crate::engine::Entity;
use crate::game::World;
use dotaoss_core::heroes::ursa::data::URSA_FURY_SWIPES_V;

impl World {
    /// Computes Fury Swipes bonus physical attack damage riding directly on `attacker`'s strike
    /// against `target`. While Broken, does NOT count a new stack, but STILL deals bonus damage
    /// from existing stacks on `target` (Dota 7.42 VPK Note0/Note1).
    pub fn fury_swipes_bonus_damage(&self, attacker: Entity, target: Entity) -> i32 {
        let fs_level = self.carried_level(attacker, Ab::FURY_SWIPES);
        if fs_level == 0 || self.wears_illusion(attacker) || !self.proc_target(attacker, target) {
            return 0;
        }
        let prev = self.stacks_of(target, Ef::FURY_SWIPES);
        let effective = if !self.passive_active(attacker, Ab::FURY_SWIPES) {
            prev
        } else {
            prev.saturating_add(1)
        };
        if effective == 0 {
            return 0;
        }
        let per_stack = self.lv_int(
            attacker,
            &URSA_FURY_SWIPES_V.damage_per_stack,
            usize::from(fs_level - 1),
        );
        (i64::from(effective) * i64::from(per_stack)).clamp(0, i64::from(i32::MAX)) as i32
    }
}
