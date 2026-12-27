//! Mirana (`npc_dota_hero_mirana`) abilities: Starstorm, Sacred Arrow, Leap,
//! Celestial Quiver (innate), and Moonlight Shadow.

use dotaoss_core::ItemPotency;
use dotaoss_core::heroes::mirana::data::MIRANA_CELESTIAL_QUIVER_V;
use dotaoss_proto::{Fixed, Team, Vec2};

use crate::engine::{Entity, Specimen, StateHash};
use crate::game::{HitEffect, IdleState, World};

pub const MAX_SACRED_ARROWS: usize = 24;
pub const MAX_SCEPTER_HITS_PER_ARROW: usize = 64;
pub const MAX_MIRANA_LEAPS: usize = 16;
pub const MAX_MIRANA_SLOTS: usize = 20;
pub const MAX_MOONLIGHT_BUFFS: usize = 20;

/// Active Sacred Arrow linear skillshot projectile.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct SacredArrow {
    pub caster: Entity,
    /// Set when a copy of the shot is launched in its direction.
    #[state_hash(ext = 0x68)]
    pub body: Option<Entity>,
    pub team: Team,
    pub origin: Vec2,
    pub pos: Vec2,
    pub dir_x_milli: i16,
    pub dir_y_milli: i16,
    pub speed_per_tick: Fixed,
    pub width: i32,
    pub max_range: Fixed,
    pub traveled: Fixed,
    pub max_stun_range: i32,
    pub min_stun_ticks: u16,
    pub max_stun_ticks: u16,
    pub base_damage: i32,
    pub bonus_damage: i32,
    pub vision_radius: i32,
    pub impact_vision_ticks: u32,
    pub scepter_radius: i32,
    pub scepter_starstorm_pct: i32,
    pub starstorm_dmg: i32,
    pub scepter_hit: Vec<Entity>,
}

/// Active Mirana Leap forward jump.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct MiranaLeap {
    pub unit: Entity,
    pub dir_x_milli: i16,
    pub dir_y_milli: i16,
    pub step_per_tick: Fixed,
    pub distance_left: Fixed,
}

/// Bonus arrows from the active Leap buff. Regular Quiver charges use the shared clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct MiranaChargeSlot {
    pub unit: Entity,
    #[state_hash(skip = "test-only field excluded from production StateHash")]
    #[cfg(any(test, feature = "testing"))]
    pub charges: u8,
    pub temporary_charges: u8,
}

impl MiranaChargeSlot {
    pub fn get_or_insert(slots: &mut Vec<Self>, unit: Entity, _capacity: u8) -> &mut Self {
        let index = slots
            .iter()
            .position(|entry| entry.unit == unit)
            .unwrap_or_else(|| {
                if slots.len() >= MAX_MIRANA_SLOTS {
                    slots.remove(0);
                }
                slots.push(Self {
                    unit,
                    #[cfg(any(test, feature = "testing"))]
                    charges: _capacity,
                    temporary_charges: 0,
                });
                slots.len() - 1
            });
        &mut slots[index]
    }
}

/// Active Moonlight Shadow fade/re-fade state on an allied hero.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct MoonlightBuff {
    pub unit: Entity,
    pub caster: Entity,
    pub fade_delay: u16,
    pub fade_left: u16,
    pub remaining: u16,
    pub move_pct: i16,
    pub evasion_pct: i16,
    pub outgoing_dmg_pct: i16,
}

/// Match-scoped Mirana runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0x60)]
pub struct MiranaState {
    pub arrows: Vec<SacredArrow>,
    pub leaps: Vec<MiranaLeap>,
    pub quiver_charges: Vec<MiranaChargeSlot>,
    pub moonlight: Vec<MoonlightBuff>,
}

impl World {
    pub fn temporary_quiver_charges(&self, unit: Entity) -> u8 {
        if !self.has_leap_buff(unit) {
            return 0;
        }
        self.mirana
            .quiver_charges
            .iter()
            .find(|slot| slot.unit == unit)
            .map_or(0, |slot| slot.temporary_charges)
    }
    pub fn quiver_potency(
        &self,
        attacker: Entity,
        effect: HitEffect,
        base: ItemPotency,
    ) -> ItemPotency {
        if matches!(effect, HitEffect::CelestialQuiver { .. }) {
            let bonus = self.lv_int(attacker, &MIRANA_CELESTIAL_QUIVER_V.bonus_potency, 0);
            ItemPotency::from_bp(base.basis_points().saturating_add((bonus * 100) as u16))
        } else {
            base
        }
    }
}
