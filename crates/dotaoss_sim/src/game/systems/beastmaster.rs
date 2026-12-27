//! Beastmaster (`npc_dota_hero_beastmaster`) abilities: Wild Axes, Call of the Wild
//! (Razorback, Raptor, Scepter Thunderhide), Inner Beast (innate), and Primal Roar.

use dotaoss_core::heroes::beastmaster::data::BEASTMASTER_THUNDERHIDE_DRUM_V;
use dotaoss_core::{Dispel, Laying, ModifierKind, StatDelta, isqrt64, rules};
use dotaoss_proto::{AbilityId, EffectId, Fixed, Inflictor, Team, Vec2};

use crate::engine::{Specimen, StateHash};
use crate::game::{Entity, Hit, IdleState, Modifier, World};

/// Hard per-owner cap on active Scepter Thunderhides.
pub const MAX_THUNDERHIDES_PER_OWNER: usize = 1;

/// Global cap on concurrent Wild Axes boomerang flights.
pub const MAX_WILD_AXES: usize = 32;

pub const MAX_AXES_AMP: u16 = 64;
pub const SLAM_RADII: [i32; 3] = [550, 450, 350];
pub const SLAM_INTERVAL: u32 = 3 * rules::TICKS_PER_SECOND / 10;
pub const RESUMMON_LOCK: u32 = 3 * rules::TICKS_PER_SECOND;

#[inline]
pub const fn drum_max_stacks() -> u16 {
    BEASTMASTER_THUNDERHIDE_DRUM_V.max_stacks.first().int() as u16
}

#[inline]
pub const fn drum_radius() -> i32 {
    BEASTMASTER_THUNDERHIDE_DRUM_V.aura_radius.first().int()
}

#[inline]
pub const fn drum_decay_ticks() -> u32 {
    dotaoss_core::ticks_of_ms(BEASTMASTER_THUNDERHIDE_DRUM_V.stack_decay_time.first().0)
}

/// One in-flight boomerang axe from Wild Axes.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct WildAxeFlight {
    pub owner: Entity,
    pub team: Team,
    pub start: Vec2,
    pub target: Vec2,
    pub prev_pos: Vec2,
    pub side: i8,
    pub tick_age: u16,
    pub half_ticks: u16,
    pub radius: i32,
    pub spread: i32,
    pub damage: i32,
    pub amp_tenths: i16,
    pub debuff_ticks: u32,
    pub hit: Vec<Entity>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct RaptorEgg {
    pub owner: Entity,
    pub level: u8,
    pub spawn_at: u32,
    pub phase: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct RaptorClock {
    pub entity: Entity,
    pub owner: Entity,
    pub level: u8,
    pub angle_step: u16,
    pub dive_cd: u32,
    pub diving: Option<Entity>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ThunderhideClock {
    pub entity: Entity,
    pub owner: Entity,
    pub stacks: u16,
    pub decay_at: u32,
    pub last_damaged: Option<u32>,
    pub slam_at: u32,
    pub next_wave: u8,
}

/// Match-scoped Beastmaster runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0x7e)]
pub struct BeastmasterState {
    pub axes: Vec<WildAxeFlight>,
    pub eggs: Vec<RaptorEgg>,
    pub raptors: Vec<RaptorClock>,
    pub thunderhides: Vec<ThunderhideClock>,
}

/// Evaluates a quadratic Bezier curve `B(t)` at `t = num / den` in fixed-point world coords.
pub fn bezier_point(p0: Vec2, p1: Vec2, p2: Vec2, num: i64, den: i64) -> Vec2 {
    let u = den - num;
    let w0 = u * u;
    let w1 = 2 * u * num;
    let w2 = num * num;
    let denom = den * den;
    Vec2 {
        x: Fixed {
            raw: ((w0 * i64::from(p0.x.raw) + w1 * i64::from(p1.x.raw) + w2 * i64::from(p2.x.raw))
                / denom) as i32,
        },
        y: Fixed {
            raw: ((w0 * i64::from(p0.y.raw) + w1 * i64::from(p1.y.raw) + w2 * i64::from(p2.y.raw))
                / denom) as i32,
        },
    }
}

/// Computes the perpendicular unit-scaled offset vector `(nx, ny)` for `dir = to - from`.
pub fn perp_offset(from: Vec2, to: Vec2, scale_units: i32, side: i8) -> Vec2 {
    let dx = i64::from(to.x.raw) - i64::from(from.x.raw);
    let dy = i64::from(to.y.raw) - i64::from(from.y.raw);
    let len = isqrt64(dx * dx + dy * dy);
    let scale = i64::from(rules::units(scale_units).raw) * i64::from(side);
    if len == 0 {
        return Vec2 {
            x: Fixed { raw: 0 },
            y: Fixed { raw: scale as i32 },
        };
    }
    Vec2 {
        x: Fixed {
            raw: (-dy * scale / len) as i32,
        },
        y: Fixed {
            raw: (dx * scale / len) as i32,
        },
    }
}

/// 16-point deterministic integer sine table scaled by 1000 for Raptor orbit.
pub const SIN16: [i64; 16] = [
    0, 383, 707, 924, 1000, 924, 707, 383, 0, -383, -707, -924, -1000, -924, -707, -383,
];

pub fn wild_axes_stack(
    mods: &crate::game::Modifiers,
    caster: Entity,
    amp: i16,
    duration: u32,
) -> crate::game::ModifierWithExtra {
    let stacks = mods
        .active()
        .find_map(|held| match held.kind {
            ModifierKind::Stacks {
                effect: EffectId::WILD_AXES_AMP,
                stacks,
                ..
            } if held.source == Some(caster) => Some(stacks),
            _ => None,
        })
        .unwrap_or(0);
    Modifier::from_delta(
        ModifierKind::stacks_mod(
            EffectId::WILD_AXES_AMP,
            Dispel::Basic,
            stacks.saturating_add(1).min(MAX_AXES_AMP),
            MAX_AXES_AMP,
            StatDelta::ZERO,
        ),
        Some(caster),
        Some(Inflictor::Ability(AbilityId::WILD_AXES)),
        Some(duration),
    )
    .with_cached_radius(Some(i32::from(amp)))
}

pub fn add_drum_stack(hide: &mut ThunderhideClock, tick: u32) {
    hide.decay_at = tick + drum_decay_ticks();
    hide.stacks = (hide.stacks + 1).min(drum_max_stacks());
}

pub fn drum_modifier(source: Entity, stacks: u16) -> crate::game::ModifierWithExtra {
    Modifier::from_delta(
        ModifierKind::stacks_mod(
            EffectId::THUNDERHIDE_DRUM,
            Dispel::No,
            stacks,
            drum_max_stacks(),
            World::effect_stat(EffectId::THUNDERHIDE_DRUM, &Laying::unbonused(0)).delta,
        ),
        Some(source),
        Some(Inflictor::Ability(AbilityId::SUMMON_THUNDERHIDE)),
        Some(drum_decay_ticks()),
    )
    .with_breakable(true)
}

pub fn wild_axes_amp(
    hit: Hit,
    owners: &crate::game::Table<dotaoss_proto::SlotId>,
    table: &crate::game::ModifierTable,
) -> i32 {
    let (Some(source), Some(modifiers)) = (hit.source, table.get(hit.target)) else {
        return 0;
    };
    if hit.removal {
        return 0;
    }
    let seat = owners.get(source);
    let immune = crate::game::has_debuff_immunity(modifiers);
    modifiers
        .active()
        .filter_map(|held| {
            let ModifierKind::Stacks {
                effect: EffectId::WILD_AXES_AMP,
                stacks,
                ..
            } = held.kind
            else {
                return None;
            };
            let caster = held.source?;
            let from_group = caster == source || (seat.is_some() && owners.get(caster) == seat);
            (from_group && !crate::game::modifier_suppressed_by_immunity(held, immune))
                .then_some(i32::from(stacks) * table.cached_radius(held).unwrap_or(0))
        })
        .sum()
}

impl World {
    pub fn is_thunderhide(&self, unit: Entity) -> bool {
        self.beastmaster
            .thunderhides
            .iter()
            .any(|hide| hide.entity == unit)
    }
}
