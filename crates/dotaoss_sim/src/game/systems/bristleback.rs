//! Bristleback (`npc_dota_hero_bristleback`) abilities: Viscous Nasal Goo, Quill Spray,
//! Bristleback (passive + Scepter active), Hairball (Shard), Warpath, and Prickly (innate).

use dotaoss_core::{degrees_to_brads, facing_gap, facing_towards};
use dotaoss_proto::{AbilityId as Ab, Angle, EffectId as Ef};

use crate::engine::Entity;
use crate::game::World;
use dotaoss_core::heroes::bristleback::data::{
    BRISTLEBACK_BRISTLEBACK_V as BRISTLEBACK_V, BRISTLEBACK_PRICKLY_V as PRICKLY_V,
};

/// Half of Bristleback's rear cone in brads (derived from `bristleback_bristleback.back_angle`).
#[inline]
pub const fn bristleback_back_half_brads() -> u16 {
    degrees_to_brads(BRISTLEBACK_V.back_angle.first().int())
}

/// Half of Bristleback's side cone in brads (derived from `bristleback_bristleback.side_angle`).
#[inline]
pub const fn bristleback_side_half_brads() -> u16 {
    degrees_to_brads(BRISTLEBACK_V.side_angle.first().int())
}

/// Half of Prickly's rear/side cone in brads (derived from `bristleback_prickly.angle`).
#[inline]
pub const fn prickly_half_brads() -> u16 {
    degrees_to_brads(PRICKLY_V.angle.first().int())
}

/// Bounded per-victim cap on independent Quill Spray stack modifiers (exceeds the 500 max-damage
/// cap at every level/talent while guaranteeing Quill Spray can never evict unrelated modifiers).
pub const MAX_QUILL_STACKS_PER_VICTIM: usize = 20;

/// Returns the opposite facing angle (+180° in brads).
#[inline]
pub const fn opposite_facing(facing: Angle) -> Angle {
    Angle {
        brads: facing.brads.wrapping_add(32_768),
    }
}

impl World {
    /// Whether `unit` currently has Bristleback's Aghanim's Scepter active barrage enabled
    /// (facing direction locked).
    pub fn is_bristleback_scepter_active(&self, unit: Entity) -> bool {
        self.modifiers.get(unit).is_some_and(|m| {
            m.active()
                .any(|h| h.kind.effect_id() == Ef::BRISTLEBACK_ACTIVE)
        })
    }
    /// What Prickly adds to what `attacker` does to a `victim` at its sides or behind it, in
    /// thousandths of a percent: 5500 is 5.5 %. A creep is one too (Dota 7.42a, build 7029: at
    /// level 25 a Quill Spray takes 90 off a melee creep behind him, and 76 off one in front).
    /// Whether they are enemies is the caller's to say.
    pub fn prickly_amp_milli(&self, attacker: Entity, victim: Entity) -> i32 {
        if !self.has_ability_or_innate(attacker, Ab::PRICKLY)
            || !self.passive_active(attacker, Ab::PRICKLY)
            || self.wears_illusion(attacker)
        {
            return 0;
        }
        let (Some(att_t), Some(vic_pos)) = (self.transform.get(attacker), self.pos(victim)) else {
            return 0;
        };
        if att_t.pos == vic_pos {
            return 0;
        }
        let gap_from_rear = facing_gap(
            opposite_facing(att_t.facing),
            facing_towards(att_t.pos, vic_pos),
        );
        if gap_from_rear <= prickly_half_brads() {
            self.lv(attacker, &PRICKLY_V.amp_pct, 0).0.max(0)
        } else {
            0
        }
    }
}
