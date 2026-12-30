//! Underlord (`npc_dota_hero_abyssal_underlord`):
//! - Q — Firestorm (`abyssal_underlord_firestorm`)
//! - W — Pit of Malice (`abyssal_underlord_pit_of_malice`)
//! - E — Atrophy Aura (`abyssal_underlord_atrophy_aura`)
//! - R — Fiend's Gate (`abyssal_underlord_dark_portal`)
//! - Innate — Invading Force / Raid Boss (`abyssal_underlord_raid_boss`)

use dotaoss_core::rules as r;
use dotaoss_proto::{AbilityId as Ab, Period, Target, Team, UnitKind, Vec2};

use crate::engine::{Specimen, StateHash};
use crate::game::{Entity, IdleState, World};
use dotaoss_core::heroes::abyssal_underlord::data::{
    ABYSSAL_UNDERLORD_DARK_PORTAL_V, ABYSSAL_UNDERLORD_PORTAL_WARP,
};
use dotaoss_core::heroes::abyssal_underlord::numbers::{FIENDS_GATE_ROOM, PIT_ROOTS_ROOM};

/// Bounded caps for Underlord runtime state.
pub const MAX_FIRESTORMS_PER_OWNER: usize = 4;
pub const MAX_FIRESTORMS: usize = 32;
pub const MAX_PITS_PER_OWNER: usize = 4;
pub const MAX_PITS: usize = 32;
pub const MAX_PIT_ROOTS: usize = PIT_ROOTS_ROOM;
pub const MAX_ATROPHY_STACKS_PER_OWNER: usize = 128;
pub const MAX_DARK_PORTALS: usize = FIENDS_GATE_ROOM;

/// Distance within which an allied hero starts channeling a Fiend's Gate portal
/// (`abyssal_underlord_portal_warp.AbilityCastRange`).
#[inline]
pub const fn portal_use_radius() -> i32 {
    ABYSSAL_UNDERLORD_PORTAL_WARP.cast_range[0]
}

pub static FIENDS_GATE_ENDPOINT: dotaoss_core::UnitDef =
    dotaoss_core::unit_data::UNDERLORD_PORTAL_DEF
        .with_kind(UnitKind::TwinGate)
        .with_ancient(false)
        .with_hull(0, ABYSSAL_UNDERLORD_DARK_PORTAL_V.hull_radius.first().int())
        .with_invulnerable(true);

/// Active Firestorm multi-wave cast (ground-anchored or Shard allied-hero-following).
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ActiveFirestorm {
    pub owner: Entity,
    pub team: Team,
    pub level: u8,
    pub center: Vec2,
    pub radius: i32,
    pub follow: Option<Entity>,
    pub waves_left: u8,
    pub period: Period,
    pub next_wave_in: u16,
    /// Creation-time zone identity for stable `GroundZoneView::id` (projection-only).
    #[state_hash(skip = "projection-only zone identity")]
    pub zone_id: u32,
}

/// Active Pit of Malice ground zone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ActivePit {
    pub owner: Entity,
    pub team: Team,
    pub level: u8,
    pub center: Vec2,
    pub radius: i32,
    pub remaining_ticks: u32,
}

/// A unit a Pit of Malice of `owner`'s rooted: none of them roots it again before `until`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct PitRoot {
    pub owner: Entity,
    pub target: Entity,
    pub until: u32,
}

/// One temporary Atrophy Aura bonus attack damage stack (thousandths of a damage point).
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct AtrophyStack {
    pub owner: Entity,
    pub damage_milli: i32,
    pub expires_tick: u32,
}

/// Active Fiend's Gate two-way portal pair.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct DarkPortalPair {
    pub owner: Entity,
    pub team: Team,
    pub level: u8,
    pub entry: Vec2,
    pub exit: Vec2,
    pub endpoints: [Entity; 2],
    pub remaining_ticks: u32,
    pub dps_tick: u16,
}

/// Match-scoped Underlord runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0x2b)]
pub struct UnderlordState {
    pub firestorms: Vec<ActiveFirestorm>,
    pub pits: Vec<ActivePit>,
    pub atrophy_stacks: Vec<AtrophyStack>,
    pub portals: Vec<DarkPortalPair>,
    pub pit_roots: Vec<PitRoot>,
}

impl World {
    pub fn fiends_gate_at(&self, endpoint: Entity) -> Option<DarkPortalPair> {
        self.underlord
            .portals
            .iter()
            .find(|pair| pair.endpoints.contains(&endpoint))
            .copied()
    }
    pub fn fiends_gate_channel_ticks(
        &self,
        caster: Entity,
        ability: Ab,
        target: Target,
    ) -> Option<u32> {
        if ability != Ab::TWIN_GATE_WARP {
            return None;
        }
        let gate = self.unit_aimed_at(target)?;
        let pair = self.fiends_gate_at(gate)?;
        self.can_use_fiends_gate(caster, pair).then(|| {
            self.lv_ticks(
                pair.owner,
                &ABYSSAL_UNDERLORD_DARK_PORTAL_V.warp_channel_duration,
                usize::from(pair.level),
            )
        })
    }
    pub fn can_use_fiends_gate(&self, caster: Entity, pair: DarkPortalPair) -> bool {
        self.kind.get(caster) == Some(&UnitKind::Hero)
            && self.team.get(caster) == Some(&pair.team)
            && pair.endpoints.iter().all(|&end| self.alive(end))
    }
    pub fn fiends_gate_in_reach(&self, caster: Entity, gate: Entity) -> bool {
        self.fiends_gate_at(gate)
            .is_some_and(|pair| self.can_use_fiends_gate(caster, pair))
            && self.within_reach(caster, gate, r::units(portal_use_radius()))
            && !self.rooted(caster)
            && !self.leashed(caster)
            && !self.is_out_of_world(caster)
    }

    /// Projects active Underlord Firestorm waves into `WorldView.ground_zones`.
    pub fn project_underlord_zones(
        &self,
        viewer: Option<Team>,
        views: &mut Vec<dotaoss_proto::GroundZoneView>,
    ) {
        for storm in &self.underlord.firestorms {
            if storm.waves_left == 0 {
                continue;
            }
            let remaining = u32::from(storm.next_wave_in)
                + u32::from(storm.waves_left.saturating_sub(1))
                    * u32::from(storm.period.nearest_ticks());
            let zone = dotaoss_proto::GroundZoneView {
                id: storm.zone_id,
                inflictor: dotaoss_proto::Inflictor::Ability(Ab::FIRESTORM),
                team: storm.team,
                at: storm.center,
                shape: dotaoss_proto::ZoneShape::Circle {
                    radius: storm.radius,
                },
                host: storm.follow.map(crate::game::wire_id),
                remaining: dotaoss_proto::Ticks::new(remaining),
                formation: dotaoss_proto::Ticks::ZERO,
            };
            match viewer {
                None => views.push(zone),
                Some(team) => dotaoss_core::visibility::project_ground_zones_into(
                    zone,
                    team,
                    |center, radius| self.can_see_circle(team, center, radius),
                    |host| {
                        self.of_wire(host)
                            .is_some_and(|e| self.carried(Some(team), e))
                    },
                    views,
                ),
            }
        }
    }
}
