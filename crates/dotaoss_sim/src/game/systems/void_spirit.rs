//! Void Spirit's abilities: Intrinsic Edge (innate, in `stats.rs`), Aether Remnant,
//! Dissimilate, Resonant Pulse, and Astral Step.

use dotaoss_core::{clamp_to_map, point_ahead};
use dotaoss_proto::{Angle, EffectId, Fixed, Vec2};

use crate::engine::{Specimen, StateHash};
use crate::game::{Entity, IdleState, World};
use dotaoss_core::heroes::void_spirit::data::{
    VOID_SPIRIT_AETHER_REMNANT_V, VOID_SPIRIT_DISSIMILATE_V,
};

/// Global bounded cap on active Aether Remnants.
pub const MAX_AETHER_REMNANTS: usize = 24;
/// Per-hero bounded cap on concurrent Aether Remnants.
pub const MAX_AETHER_REMNANTS_PER_HERO: usize = 6;
/// Global bounded cap on active Resonant Pulse waves.
pub const MAX_RESONANT_PULSES: usize = 16;

/// An active Aether Remnant traveling to `target_pos` or watching along `gaze`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct AetherRemnant {
    pub owner: Entity,
    pub level: u8,
    pub pos: Vec2,
    pub target_pos: Vec2,
    pub gaze: Angle,
    pub speed_per_tick: Fixed,
    pub arrived: bool,
    pub activate_ticks: u16,
    pub ticks_left: u16,
    pub think_acc: u16,
    pub creep_tick_acc: u16,
    pub shard: bool,
    pub watch_ticks: u16,
}

/// Active forced pull of an enemy toward an Aether Remnant.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct AetherPull {
    pub victim: Entity,
    pub caster: Entity,
    pub dest: Vec2,
    pub safe: Vec2,
}

/// Active Dissimilate banish state with steerable ground portals.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct DissimilateState {
    pub caster: Entity,
    pub level: u8,
    pub portals: Vec<Vec2>,
    pub chosen_idx: u8,
    pub ticks_left: u16,
}

/// Expanding Resonant Pulse and its returning shield charges.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ResonantPulseWave {
    pub caster: Entity,
    pub origin: Vec2,
    pub level: u8,
    pub cur_radius: i32,
    pub max_radius: i32,
    pub speed_per_tick: i32,
    pub hit: Vec<Entity>,
    pub barrier_open: bool,
    pub returns: Vec<Vec2>,
}

/// Indexes targets for full caster teardown. The mark itself is a modifier on the target.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct AstralMarkTarget {
    pub victim: Entity,
    pub caster: Entity,
}

/// Match-scoped Void Spirit runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0x2f)]
pub struct VoidSpiritState {
    pub remnants: Vec<AetherRemnant>,
    pub pulls: Vec<AetherPull>,
    pub dissimilates: Vec<DissimilateState>,
    pub pulses: Vec<ResonantPulseWave>,
    pub astral_marks: Vec<AstralMarkTarget>,
}

pub fn dissimilate_portals(origin: Vec2, facing: Angle, radius: i32, outer: bool) -> Vec<Vec2> {
    let data = &VOID_SPIRIT_DISSIMILATE_V;
    let spokes = data.portals_per_ring.first().int().clamp(0, 6);
    let degrees = data.angle_per_ring_portal.first().int();
    let mut portals = vec![origin];
    // Both rings use the caster's facing and the same spokes. The outer ring doubles the radius.
    for distance in [radius, radius * 2]
        .into_iter()
        .take(if outer { 2 } else { 1 })
    {
        for spoke in 0..spokes {
            let offset = (spoke * degrees * 65_536 + 180) / 360;
            let angle = Angle {
                brads: facing.brads.wrapping_add(offset as u16),
            };
            portals.push(clamp_to_map(point_ahead(
                origin,
                angle,
                Fixed::from_int(distance),
            )));
        }
    }
    portals
}

impl World {
    pub fn aether_watch_ends(
        &self,
        remnant: AetherRemnant,
        distance: i32,
    ) -> impl Iterator<Item = Vec2> {
        let period = VOID_SPIRIT_AETHER_REMNANT_V
            .rotation_speed
            .value
            .talented(usize::from(remnant.level), |key| {
                key == "special_bonus_shard"
            })
            .secs()
            .ticks();
        let turn = u32::from(remnant.watch_ticks) * 65_536 / period;
        let rotating = Angle {
            brads: remnant
                .gaze
                .brads
                .wrapping_add(32_768)
                .wrapping_add(turn as u16),
        };
        [remnant.gaze, rotating]
            .into_iter()
            .take(if remnant.shard { 2 } else { 1 })
            .map(move |angle| point_ahead(remnant.pos, angle, Fixed::from_int(distance)))
    }
    pub fn aether_remnant_sights(
        &self,
    ) -> impl Iterator<Item = super::visibility::RemnantSight> + '_ {
        self.void_spirit
            .remnants
            .iter()
            .filter_map(|&remnant| {
                let side = self
                    .team
                    .get(remnant.owner)
                    .copied()
                    .filter(|_| remnant.arrived && remnant.ticks_left > 0)?;
                let data = &VOID_SPIRIT_AETHER_REMNANT_V;
                let level = usize::from(remnant.level);
                let distance = self.lv_aoe(remnant.owner, &data.remnant_watch_distance, level);
                let radius = self.lv_aoe(remnant.owner, &data.watch_path_vision_radius, level);
                let detection = if remnant.shard {
                    self.lv_int(remnant.owner, &data.truesight_range, level)
                } else {
                    0
                };
                Some(self.aether_watch_ends(remnant, distance).enumerate().map(
                    move |(lane, end)| {
                        (
                            side,
                            remnant.pos,
                            end,
                            radius,
                            if lane == 0 { detection } else { 0 },
                        )
                    },
                ))
            })
            .flatten()
    }
    /// Whether an Aether Remnant drags `unit`, which no order reaches though nothing stuns it.
    pub fn pulled_by_aether_remnant(&self, unit: Entity) -> bool {
        !self.void_spirit.pulls.is_empty()
            && self
                .working_modifiers(unit)
                .any(|held| held.kind.effect_id() == EffectId::AETHER_REMNANT_PULL)
    }
}
