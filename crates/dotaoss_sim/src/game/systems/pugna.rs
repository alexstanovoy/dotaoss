//! Pugna (`npc_dota_hero_pugna`) abilities: Nether Blast, Decrepify, Nether Ward,
//! Oblivion Savant (innate + Scepter recast charges), and Life Drain.

use dotaoss_proto::{AbilityId, Period, Team, Vec2};

use crate::engine::{Specimen, StateHash};
use crate::game::{CastOrigin, Entity, IdleState, World};
use dotaoss_core::heroes::pugna::data::PUGNA_LIFE_DRAIN_V;

/// Bounded cap on concurrent pending Nether Blasts.
pub const MAX_NETHER_BLASTS: usize = 32;
/// Bounded cap on concurrent Life Drain channels.
pub const MAX_LIFE_DRAINS: usize = 16;

/// Delayed Nether Blast explosion waiting on `delay` ticks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct NetherBlastPending {
    pub caster: Entity,
    pub side: Team,
    pub center: Vec2,
    pub radius: i32,
    pub damage: i32,
    pub structure_pct: i32,
    pub ticks_left: u16,
}

/// Active Nether Ward metadata for aura and mana-spent zaps.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct NetherWardEntry {
    pub ward: Entity,
    pub owner: Entity,
    pub side: Team,
    pub level: u8,
    pub radius: i32,
    pub base_damage: i32,
    pub mana_mult_milli: i32,
}

/// An active Life Drain link, including an independent Lotus reflection.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct LifeDrainLink {
    pub caster: Entity,
    pub target: Entity,
    pub ally: bool,
    pub ward_refract: bool,
    pub ward_pct: i32,
    pub channeled: bool,
    pub break_distance: i32,
    pub dps: i32,
    pub period: Period,
    pub elapsed: u32,
    pub origin: CastOrigin,
}

/// A recent cast waiting out the Scepter recast buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct OblivionRecast {
    pub caster: Entity,
    pub ability: AbilityId,
    pub ready_at: u32,
}

/// Match-scoped Pugna runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0x94)]
pub struct PugnaState {
    pub blasts: Vec<NetherBlastPending>,
    pub wards: Vec<NetherWardEntry>,
    pub drains: Vec<LifeDrainLink>,
    #[idle_state(skip = "a lifetime stat bonus")]
    pub destroyed_towers: u16,
    pub oblivion_recasts: Vec<OblivionRecast>,
    #[idle_state(skip = "only tests name it")]
    #[cfg(any(test, feature = "testing"))]
    pub oblivion_charges: [u8; 0],
}

impl World {
    /// Whether `caster` may target `unit` as an allied Nether Ward for Decrepify or Shard Life Drain.
    pub fn can_target_nether_ward(&self, caster: Entity, ability: AbilityId, unit: Entity) -> bool {
        if !self.is_allied_nether_ward(caster, unit) {
            return false;
        }
        match ability {
            AbilityId::DECREPIFY => true,
            AbilityId::LIFE_DRAIN => {
                self.lv_int(caster, &PUGNA_LIFE_DRAIN_V.shard_damage_pct_from_ward, 0) > 0
            }
            _ => false,
        }
    }
    /// Whether `unit` is currently channeling with Oblivion Savant at work.
    pub fn is_channelling_oblivion_drain(&self, unit: Entity) -> bool {
        self.is_channelling(unit)
            && self.passive_active(unit, AbilityId::OBLIVION_SAVANT)
            && !self.wears_illusion(unit)
            && self.has_ability_or_innate(unit, AbilityId::OBLIVION_SAVANT)
    }
    pub fn oblivion_recast_wait(&self, caster: Entity, ability: AbilityId) -> Option<u32> {
        if !self.passive_active(caster, AbilityId::OBLIVION_SAVANT)
            || self.wears_illusion(caster)
            || self.oblivion_savant_charges(caster) == 0
        {
            return None;
        }
        Some(
            self.pugna
                .oblivion_recasts
                .iter()
                .find(|cast| cast.caster == caster && cast.ability == ability)
                .map_or(0, |cast| cast.ready_at.saturating_sub(self.tick)),
        )
    }
    /// Whether any living enemy Nether Ward is within zap radius of `caster`.
    pub fn has_enemy_nether_ward_in_range(&self, caster: Entity) -> bool {
        if self.pugna.wards.is_empty() || !self.alive(caster) {
            return false;
        }
        let (Some(c_pos), Some(c_side)) = (self.pos(caster), self.team.get(caster).copied()) else {
            return false;
        };
        if c_side == Team::Neutral {
            return false;
        }
        self.pugna.wards.iter().any(|w| {
            w.side != c_side
                && self.alive(w.ward)
                && self.pos(w.ward).is_some_and(|w_pos| {
                    c_pos.within(
                        w_pos,
                        self.ability_reach(w.owner, AbilityId::NETHER_WARD, w.radius),
                    )
                })
        })
    }
    pub fn retain_drain_links(
        &mut self,
        mut keep: impl FnMut(&mut Self, &mut LifeDrainLink) -> bool,
    ) {
        let mut links = std::mem::take(&mut self.pugna.drains);
        let mut ended = Vec::new();
        links.retain_mut(|link| {
            if keep(self, link) {
                return true;
            }
            ended.push(*link);
            false
        });
        self.pugna.drains = links;
        for link in ended {
            self.clear_drain_markers(link);
        }
    }
}
