//! Doom (`npc_dota_hero_doom_bringer`) abilities: Devour, Scorched Earth, Infernal Blade,
//! Doom, and Lvl? Pain (innate).

use dotaoss_proto::{Fixed, Inflictor};

use crate::engine::{Entity, Fnv, Specimen, StateHash};
use crate::game::{IdleState, World};
use dotaoss_core::heroes::doom_bringer::data::DOOM_BRINGER_DEVOUR_V;

pub const MAX_DEVOUR_STOLEN_SLOTS: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct DevourPayout {
    pub unit: Entity,
    pub bonus_gold: i32,
    pub ticks_left: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct DoomScepterAura {
    pub caster: Entity,
    pub carrier: Entity,
    pub level: u8,
    pub radius: i32,
    pub does_mute: bool,
    pub does_break: bool,
    pub ticks_left: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct LvlPainCurse {
    pub caster: Entity,
    pub team: dotaoss_proto::Team,
    pub target: Entity,
    pub damage: Fixed,
}

/// Active Doom runtime state. Empty by default (contributes zero bytes to `StateHash`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, IdleState)]
pub struct DoomBringerState {
    #[idle_state(skip = "only tests name it")]
    #[cfg(any(test, feature = "testing"))]
    pub devour_charges: [u8; 0],
    pub devour_payouts: Vec<DevourPayout>,
    pub doom_auras: Vec<DoomScepterAura>,
    /// Who switched a permanent Scorched Earth off: it stays off until cast again.
    pub scorched_earth_off: Vec<Entity>,
}

impl StateHash for DoomBringerState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if !self.devour_payouts.is_empty() {
            fnv.u8(0x9b);
            self.devour_payouts.state_hash(fnv);
        }
        if !self.doom_auras.is_empty() {
            fnv.u8(0x9c);
            self.doom_auras.state_hash(fnv);
        }
        if !self.scorched_earth_off.is_empty() {
            fnv.u8(0x9d);
            self.scorched_earth_off.state_hash(fnv);
        }
    }
}

impl World {
    pub fn devour_ability_radius(
        &self,
        caster: Entity,
        inflictor: Option<Inflictor>,
        radius: i32,
    ) -> i32 {
        let bonus =
            self.devour_shard_bonus(caster, inflictor, &DOOM_BRINGER_DEVOUR_V.bonus_aoe_pct);
        (radius * (100 + bonus) + 50) / 100
    }
    pub fn devour_spell_amp_bp(&self, source: Option<Entity>, inflictor: Option<Inflictor>) -> i32 {
        source.map_or(0, |caster| {
            self.devour_shard_bonus(
                caster,
                inflictor,
                &DOOM_BRINGER_DEVOUR_V.bonus_spell_amp_pct,
            ) * 100
        })
    }
}
