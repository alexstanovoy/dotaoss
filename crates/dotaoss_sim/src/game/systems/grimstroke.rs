//! Grimstroke (`npc_dota_hero_grimstroke`):
//! - Q — Stroke of Fate (`grimstroke_dark_artistry`)
//! - W — Phantom's Embrace (`grimstroke_ink_creature`)
//! - E — Ink Swell (`grimstroke_spirit_walk`)
//! - D (Scepter) — Dark Portrait (`grimstroke_dark_portrait`)
//! - R — Soulbind (`grimstroke_soul_chain`)
//! - Innate — Ink Trail (`grimstroke_ink_trail`)

use dotaoss_core::heroes::grimstroke::{SOULBIND_PACE, SOULBIND_SLACK};
use dotaoss_core::{ModFlags, ModifierKind as Mk, isqrt64, point_ahead, rules as r};
use dotaoss_proto::{EffectId as Ef, Fixed, Inflictor, Target, Team, Vec2};

use crate::engine::{Fnv, Specimen, StateHash};
use crate::game::{CastOrigin, Entity, IdleState, Table, Transform, World};

pub const MAX_GRIMSTROKE_WAVES: usize = 16;
pub const MAX_PHANTOMS_PER_OWNER: usize = 4;
pub const MAX_PORTRAITS_PER_OWNER: usize = 2;

/// Active Stroke of Fate linear wave with per-unit escalating Magical damage.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct StrokeWave {
    pub owner: Entity,
    pub team: Team,
    pub pos: Vec2,
    pub origin: Vec2,
    /// How far off it was aimed, and how far to the side it bends halfway there: it is back on
    /// the line where it was aimed, and goes on straight.
    pub aim_distance: Fixed,
    pub curve: Fixed,
    pub vision_ticks: u32,
    pub dir: Vec2,
    pub speed_per_tick: Fixed,
    pub distance_left: Fixed,
    pub total_distance: Fixed,
    pub start_radius: i32,
    pub end_radius: i32,
    pub base_damage: i32,
    pub bonus_hero: i32,
    pub bonus_creep: i32,
    pub slow_pct: i32,
    pub slow_ticks: u32,
    pub heroes_hit: u16,
    pub creeps_hit: u16,
    pub hit: Vec<Entity>,
}

/// Active Phantom's Embrace flying or latched phantom.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct EmbracePhantom {
    pub owner: Entity,
    pub phantom: Entity,
    pub target: Entity,
    pub level: u8,
    pub phase: PhantomPhase,
    pub ticks_left: u32,
    pub next_tick_in: u16,
    pub origin: CastOrigin,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Specimen)]
pub enum PhantomPhase {
    Outbound,
    Latched,
    Returning { refresh: bool },
}

impl StateHash for PhantomPhase {
    fn state_hash(&self, fnv: &mut Fnv) {
        match self {
            Self::Outbound => fnv.u8(0x39),
            Self::Latched => fnv.u8(0x3a),
            Self::Returning { refresh } => {
                fnv.u8(0x3b);
                refresh.state_hash(fnv);
            }
        }
    }
}

/// Active Ink Swell buff ticking periodic tendrils and charging its expiry burst.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct InkSwellState {
    pub caster: Entity,
    pub target: Entity,
    pub level: u8,
    pub remaining_ticks: u32,
    pub next_tick_in: u16,
    pub charge_ticks: u32,
    pub origin: CastOrigin,
}

/// Active Soulbind tether linking two enemy heroes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct SoulbindPair {
    pub caster: Entity,
    pub primary: Entity,
    pub secondary: Option<Entity>,
    pub level: u8,
    pub remaining_ticks: u32,
    pub bonus_reflect_pct: i32,
    pub latch_radius: Fixed,
}

/// Active Dark Portrait illusion record for per-owner cap enforcement and teardown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct DarkPortraitRecord {
    pub owner: Entity,
    pub illusion: Entity,
}

/// Match-scoped Grimstroke runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, IdleState)]
pub struct GrimstrokeState {
    pub strokes: Vec<StrokeWave>,
    pub phantoms: Vec<EmbracePhantom>,
    pub swells: Vec<InkSwellState>,
    pub soulbinds: Vec<SoulbindPair>,
    pub portraits: Vec<DarkPortraitRecord>,
    /// Whose spell is being repeated on the bound partner, and the percent the L15R talent adds
    /// to its damage. Held only while the copy is cast or lands, and no copy is copied again.
    pub soulbound_copy: Option<(Entity, u8)>,
    pub reflected_dark_portrait: bool,
}

impl GrimstrokeState {
    /// What the copy being cast binds into what `source` leaves.
    pub fn soulbound_origin(&self, source: Option<Entity>) -> CastOrigin {
        self.soulbound_copy
            .filter(|&(caster, _)| source == Some(caster))
            .map_or(CastOrigin::Primary, |(_, bonus_pct)| {
                CastOrigin::Soulbound { bonus_pct }
            })
    }
}

impl StateHash for GrimstrokeState {
    fn state_hash(&self, fnv: &mut Fnv) {
        assert!(self.soulbound_copy.is_none());
        assert!(!self.reflected_dark_portrait);
        if self.strokes.is_empty()
            && self.phantoms.is_empty()
            && self.swells.is_empty()
            && self.soulbinds.is_empty()
            && self.portraits.is_empty()
        {
            return;
        }
        fnv.u8(0x36);
        self.strokes.state_hash(fnv);
        self.phantoms.state_hash(fnv);
        self.swells.state_hash(fnv);
        self.soulbinds.state_hash(fnv);
        self.portraits.state_hash(fnv);
    }
}

#[cfg(any(test, feature = "testing"))]
impl crate::engine::Specimen for GrimstrokeState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        let caster = Entity::high();
        let target = Entity::low();
        Self {
            strokes: vec![StrokeWave {
                owner: caster,
                team: Team::Dire,
                pos: Vec2::from_ints(11, 22),
                origin: Vec2::ZERO,
                aim_distance: Fixed::from_int(1300),
                curve: Fixed::ONE,
                vision_ticks: 60,
                dir: Vec2::from_ints(1, 0),
                speed_per_tick: Fixed::from_int(60),
                distance_left: Fixed::from_int(900),
                total_distance: Fixed::from_int(1400),
                start_radius: 120,
                end_radius: 160,
                base_damage: 260,
                bonus_hero: 80,
                bonus_creep: 40,
                slow_pct: 80,
                slow_ticks: 52,
                heroes_hit: 1,
                creeps_hit: 1,
                hit: vec![target],
            }],
            phantoms: vec![EmbracePhantom {
                owner: caster,
                phantom: target,
                target: caster,
                level: 2,
                phase: PhantomPhase::Returning { refresh: true },
                ticks_left: 5,
                next_tick_in: 1,
                origin: CastOrigin::Soulbound { bonus_pct: 25 },
            }],
            swells: vec![InkSwellState {
                caster,
                target,
                level: 3,
                remaining_ticks: 25,
                next_tick_in: 4,
                charge_ticks: 24,
                origin: CastOrigin::Primary,
            }],
            soulbinds: vec![SoulbindPair {
                caster,
                primary: target,
                secondary: Some(caster),
                level: 2,
                remaining_ticks: 180,
                bonus_reflect_pct: 25,
                latch_radius: Fixed::from_int(600),
            }],
            portraits: vec![DarkPortraitRecord {
                owner: caster,
                illusion: target,
            }],
            soulbound_copy: None,
            reflected_dark_portrait: false,
        }
    }
}

impl World {
    /// R — Soulbind: BKB-piercing leash binding target enemy hero to nearest other enemy hero;
    pub fn soulbind_leash_kind() -> dotaoss_core::DeltaModifier {
        Mk::state(Ef::SOULBIND, ModFlags::LEASHED)
    }
    /// The step a soulbound unit takes from `from` towards `to`: the chain slows whoever walks
    /// away from his partner the further they are apart, down to nothing at its full length.
    pub fn soulbound_step(&self, unit: Entity, from: Vec2, to: Vec2, step: Fixed) -> Fixed {
        let Some((pair, partner)) = self.soulbind_of(unit) else {
            return step;
        };
        let Some(at) = self.pos(partner) else {
            return step;
        };
        let along = |axis: fn(Vec2) -> Fixed| {
            (i64::from((axis(to) - axis(from)).raw) * i64::from((axis(from) - axis(at)).raw)) >> 16
        };
        if along(|at| at.x) + along(|at| at.y) <= 0 {
            return step;
        }
        let length = (pair.latch_radius - r::units(SOULBIND_SLACK)).max(Fixed::ZERO);
        let gap = Fixed {
            raw: isqrt64(from.distance_squared(at)) as i32,
        };
        let left = (length - gap).max(Fixed::ZERO);
        step.min(dotaoss_core::per_tick(left) * Fixed::from_int(SOULBIND_PACE))
    }
    /// What Grimstroke's talent makes of a blow amplified by `bp`: whatever an ability or an item
    /// of his side deals a unit in Soulbind is raised, whether the cast was repeated or not
    /// (measured on build 7029).
    pub fn raised_by_soulbind(&self, blow: &crate::game::Hit, bp: i32) -> i32 {
        if blow.attack || blow.inflictor().is_none() {
            return bp;
        }
        let bonus_pct = self
            .grimstroke
            .soulbinds
            .iter()
            .filter(|pair| pair.primary == blow.target || pair.secondary == Some(blow.target))
            .map(|pair| pair.bonus_reflect_pct)
            .max()
            .unwrap_or(0);
        (i64::from(bp) * i64::from(100 + bonus_pct) / 100) as i32
    }
    pub fn unrestricted_cast_target(&self) -> bool {
        self.is_reflecting_cast()
            || self.grimstroke.soulbound_copy.is_some()
            || self.planar_item_redirect
            || self.cast_origin.is_some()
    }
    pub fn with_soulbind_copy(
        &mut self,
        caster: Entity,
        target: Target,
        cast: impl FnOnce(&mut Self, Target),
    ) {
        let Some((partner, bonus_pct)) = self.soulbind_copy_target(caster, target) else {
            return;
        };
        self.within_soulbound_copy(caster, bonus_pct, |world| cast(world, partner));
    }
    /// Runs `run` as the copy of `caster`'s spell on a bound partner.
    pub fn within_soulbound_copy(
        &mut self,
        caster: Entity,
        bonus_pct: u8,
        run: impl FnOnce(&mut Self),
    ) {
        let queued = self.hits.len();
        let around = self.grimstroke.soulbound_copy.replace((caster, bonus_pct));
        run(self);
        self.bind_cast_into_hits(queued);
        self.grimstroke.soulbound_copy = around;
    }
    /// Runs the landing of what `caster` threw as part of a cast of `origin`, so that the blows
    /// and effects it leaves are bound as those of the cast itself, and of no other that is running.
    pub fn within_cast_of(
        &mut self,
        caster: Entity,
        inflictor: Inflictor,
        origin: CastOrigin,
        run: impl FnOnce(&mut Self),
    ) {
        let echo = self.cast_origin.take();
        let copy = self.grimstroke.soulbound_copy.take();
        match (origin, inflictor) {
            (CastOrigin::Soulbound { bonus_pct }, _) => {
                self.within_soulbound_copy(caster, bonus_pct, run);
            }
            (CastOrigin::Echo { .. }, Inflictor::Ability(ability)) => {
                self.with_cast_origin(caster, ability, origin, |world| {
                    let queued = world.hits.len();
                    run(world);
                    world.bind_cast_into_hits(queued);
                });
            }
            _ => run(self),
        }
        self.cast_origin = echo;
        self.grimstroke.soulbound_copy = copy;
    }
}

/// Movement speed ceiling a taut Soulbind leash places on `unit` while facing away from its
/// bound partner.
pub fn soulbind_speed_cap(
    grimstroke: &GrimstrokeState,
    transform: &Table<Transform>,
    unit: Entity,
) -> Option<Fixed> {
    let (pair, partner) = grimstroke.soulbinds.iter().find_map(|&pair| {
        let secondary = pair.secondary?;
        if pair.primary == unit {
            Some((pair, secondary))
        } else {
            (secondary == unit).then_some((pair, pair.primary))
        }
    })?;
    let tr = transform.get(unit)?;
    let at = transform.get(partner)?.pos;
    let forward = point_ahead(tr.pos, tr.facing, Fixed::ONE) - tr.pos;
    let away = tr.pos - at;
    let dot = ((i64::from(forward.x.raw) * i64::from(away.x.raw)) >> 16)
        + ((i64::from(forward.y.raw) * i64::from(away.y.raw)) >> 16);
    if dot <= 0 {
        return None;
    }
    let length = (pair.latch_radius - r::units(SOULBIND_SLACK)).max(Fixed::ZERO);
    let gap = Fixed {
        raw: isqrt64(tr.pos.distance_squared(at)) as i32,
    };
    let left = (length - gap).max(Fixed::ZERO);
    Some(left * Fixed::from_int(SOULBIND_PACE))
}
