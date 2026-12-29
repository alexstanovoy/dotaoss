//! Io (`npc_dota_hero_wisp`) abilities: Tether / Break Tether, Spirits / Spirits In /
//! Spirits Out, Overcharge, Relocate, and Equilibrium (Innate).

use dotaoss_core::heroes::wisp::{SPIRIT_SPACING_BRADS, SPIRITS_START, spirit_turn_brads};
use dotaoss_core::point_ahead;
use dotaoss_proto::{Angle, Fixed, Vec2};

use crate::engine::{Specimen, StateHash};
use crate::game::{Entity, IdleState, World};
use dotaoss_core::heroes::wisp::data::WISP_SPIRITS_V;

/// Bounded DoS caps for Io runtime state.
pub const MAX_WISP_TETHERS: usize = 16;
pub const MAX_WISP_SPIRITS: usize = 16;
pub const MAX_WISP_RELOCATES: usize = dotaoss_proto::game_limits::MAX_RELOCATE_WARNINGS;

pub const TETHER_LATCH_STOP_DIST: i32 = 300;
pub const SPIRIT_CREEP_TOUCH_COOLDOWN: u32 = 15;
pub const MAX_SPIRIT_CREEP_TOUCHES: usize = 64;
pub const MAX_TETHER_BEAM_TOUCHES: usize = MAX_SPIRIT_CREEP_TOUCHES;

pub fn point_to_segment_dist_sq(p: Vec2, a: Vec2, b: Vec2) -> i64 {
    let (ax, ay) = (i64::from(a.x.to_int()), i64::from(a.y.to_int()));
    let (bx, by) = (i64::from(b.x.to_int()), i64::from(b.y.to_int()));
    let (px, py) = (i64::from(p.x.to_int()), i64::from(p.y.to_int()));
    let (abx, aby) = (bx - ax, by - ay);
    let (apx, apy) = (px - ax, py - ay);
    let ab_sq = abx * abx + aby * aby;
    if ab_sq == 0 {
        return apx * apx + apy * apy;
    }
    let dot = apx * abx + apy * aby;
    if dot <= 0 {
        return apx * apx + apy * apy;
    }
    if dot >= ab_sq {
        let (bpx, bpy) = (px - bx, py - by);
        return bpx * bpx + bpy * bpy;
    }
    let cross = apx * aby - apy * abx;
    (cross * cross) / ab_sq
}

/// Per-target Shard Tether beam burn cadence tracker.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct TetherBeamTouch {
    pub victim: Entity,
    pub next_tick: u32,
}

/// Active Tether link between `caster` (Io) and `ally`.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct TetherLink {
    pub caster: Entity,
    pub ally: Entity,
    pub level: u8,
    pub latching: bool,
    pub base_speed: Fixed,
    pub beam_touches: Vec<TetherBeamTouch>,
}

/// Single orbiting Spirit particle.
#[derive(Clone, Debug, Default, PartialEq, Eq, StateHash, Specimen)]
pub struct SpiritParticle {
    pub creep_touches: Vec<SpiritTouch>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct SpiritTouch {
    pub victim: Entity,
    pub ready_at: u32,
}

/// Active Spirits orbit group around `caster`.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct SpiritOrbit {
    pub caster: Entity,
    pub level: u8,
    pub radius: Fixed,
    pub direction: i8,
    /// Where the first Spirit is, there or gone; each of the rest has its place behind it.
    pub heading: Angle,
    pub remaining_ticks: u32,
    pub scepter_passive: bool,
    pub spawn_accum: u32,
    pub pending_spawns: u8,
    pub wisps: [Option<SpiritParticle>; 5],
}

impl SpiritOrbit {
    /// A new orbit with its first Spirit in it, a step along its way already.
    pub fn starting(caster: Entity, level: u8, radius: Fixed) -> Self {
        let mut orbit = Self {
            caster,
            level,
            radius,
            direction: 0,
            heading: SPIRITS_START,
            remaining_ticks: 0,
            scepter_passive: false,
            spawn_accum: 0,
            pending_spawns: 0,
            wisps: [Some(SpiritParticle::default()), None, None, None, None],
        };
        orbit.turn();
        orbit
    }

    pub fn turn(&mut self) {
        let alive = self.wisps.iter().flatten().count() as u8;
        let turned = spirit_turn_brads(alive);
        self.heading.brads = self.heading.brads.wrapping_sub(turned);
    }

    /// Where the Spirit at `place` is around `center`, whether one is there or not.
    pub fn place_of(&self, place: u16, center: Vec2) -> Vec2 {
        let behind = SPIRIT_SPACING_BRADS.wrapping_mul(place);
        let at = Angle::from_brads(self.heading.brads.wrapping_add(behind));
        point_ahead(center, at, self.radius)
    }

    /// Puts the next Spirit in the first free place once `spawn_ticks` have passed since the last
    /// one, if any is due: with a Scepter they keep coming back, and a cast has only so many.
    pub fn spawn_next(&mut self, spawn_ticks: u32) {
        let due = self.scepter_passive || self.pending_spawns > 0;
        let Some(free) = self.wisps.iter_mut().find(|held| held.is_none() && due) else {
            return;
        };
        self.spawn_accum += 1;
        if self.spawn_accum > spawn_ticks {
            self.spawn_accum = 0;
            self.pending_spawns = self.pending_spawns.saturating_sub(1);
            *free = Some(SpiritParticle::default());
        }
    }
}

/// Active Relocate state (`phase = 0`: cast delay, `phase = 1`: awaiting automatic return).
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct RelocateState {
    pub caster: Entity,
    pub level: u8,
    pub origin: Vec2,
    pub dest: Vec2,
    pub phase: u8,
    pub ticks_left: u32,
}

/// Match-scoped Io runtime state. Contributes zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0x9e)]
pub struct WispState {
    pub tethers: Vec<TetherLink>,
    pub spirits: Vec<SpiritOrbit>,
    pub spirit_radii: Vec<(Entity, Fixed)>,
    pub relocates: Vec<RelocateState>,
    pub tether_attacking: bool,
}

pub fn tether_share(amount: Fixed, percent: i32) -> Fixed {
    Fixed {
        raw: (i64::from(amount.raw) * i64::from(percent) / 100).clamp(0, i64::from(i32::MAX))
            as i32,
    }
}

pub fn match_tether_speeds(
    links: &[TetherLink],
    stats: &mut crate::game::Table<crate::game::Stats>,
) {
    for link in links {
        if let (Some(ally_ms), Some(caster_st)) = (
            stats.get(link.ally).map(|s| s.move_speed),
            stats.get_mut_untracked(link.caster),
        ) {
            caster_st.move_speed = ally_ms.max(link.base_speed);
        }
    }
}

impl World {
    /// Whether this unit casts abilities, uses items, and starts attacks without turning
    /// according to its measured native class policy. Io's innate additionally allows this
    /// while retaining normal movement turning.
    pub fn acts_without_turning(&self, entity: Entity) -> bool {
        self.def.get(entity).is_some_and(|def| {
            dotaoss_core::unit_facing_policy(def.0.kind, def.0.facing_class)
                .is_some_and(|class| !class.attack_requires_facing)
                // Io's innate action-facing rule is independent of the class's movement turning.
                || def.0.template == dotaoss_core::heroes::wisp::WISP.template
        })
    }
    #[must_use]
    pub fn is_wisp_tethered(&self, caster: Entity) -> bool {
        self.wisp.tethers.iter().any(|t| t.caster == caster)
    }
    pub fn wisp_spirits_offer_outward(&self, caster: Entity) -> bool {
        self.wisp
            .spirits
            .iter()
            .find(|orbit| orbit.caster == caster)
            .is_some_and(|orbit| {
                let level = usize::from(orbit.level.saturating_sub(1)).min(3);
                orbit.direction < 0
                    || (orbit.direction == 0
                        && orbit.radius <= self.lv_fixed(caster, &WISP_SPIRITS_V.min_range, level))
            })
    }
    pub fn relocate_warnings(&self) -> impl Iterator<Item = dotaoss_proto::RelocateWarning> {
        self.wisp
            .relocates
            .iter()
            .filter(|r| r.phase == 0)
            .map(|r| dotaoss_proto::RelocateWarning {
                destination: r.dest,
                ticks_left: dotaoss_proto::Ticks::new(r.ticks_left),
            })
    }
}
