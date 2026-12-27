//! Ancient Apparition (`npc_dota_hero_ancient_apparition`) abilities:
//! Cold Feet, Ice Vortex, Chilling Touch, Bone Chill (innate), Ice Blast, and Ice Blast Release.

use dotaoss_core::{ModifierKind as Mk, rules};
use dotaoss_proto::{AbilityId as Ab, DamageKind as Dk, Fixed, Inflictor, Team, Vec2};

use super::cadence::{beats, period_of};
use crate::engine::{Entity, Specimen, StateHash};
use crate::game::{AbilityBook, Hit, IdleState, Modifier, World};

use dotaoss_core::heroes::ancient_apparition::data::ANCIENT_APPARITION_CHILLING_TOUCH_V;

pub const MAX_ICE_VORTICES: usize = 16;
pub const MAX_ICE_BLASTS: usize = 16;
pub const COLD_FEET_TICK_INTERVAL: u32 = 15; // 0.5s
/// Dota's Cold Feet slows to the 121st tick after it landed and freezes on that tick, a tick over
/// its 4 s (`wsb_per1`); the freeze is applied one tick before the slow runs out.
pub const COLD_FEET_OUTLASTS_DURATION_TICKS: u32 = 2;

/// Whether a beat of Cold Feet falls `elapsed` ticks after it was applied. The cast deals the first
/// on application (elapsed 0); the next falls 16 ticks on (the half second and the frame the
/// modifier needs to begin), then every half second: Dota's server dealt 12 or 13 damage at 0, 16,
/// 31, 46, ... 106 ticks (`wsb_per1`), then froze at 121 with no beat of its own.
pub fn beats_cold_feet(elapsed: u32) -> bool {
    elapsed > 1 && beats(elapsed - 1, period_of(COLD_FEET_TICK_INTERVAL))
}

/// What each beat of Cold Feet deals: the half second's share of its damage, in whole points (Dota
/// 7.42a, build 7029: rank 1's 25 a second take 12 a beat off a creep, 96 in all).
pub fn cold_feet_beat_damage(dps: u16) -> i32 {
    (u32::from(dps) * COLD_FEET_TICK_INTERVAL / rules::TICKS_PER_SECOND) as i32
}
pub const BONE_CHILL_MAX_STACKS: u16 = 200;

/// Active Ice Blast tracer travelling globally until released or hitting the map edge.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct IceBlastTracer {
    pub owner: Entity,
    pub team: Team,
    pub origin: Vec2,
    pub pos: Vec2,
    pub dir: Vec2,
    pub speed_per_tick: Fixed,
    pub ticks_traveled: u32,
    pub radius_min: i32,
    pub radius_grow: i32,
    pub radius_max: i32,
    pub path_radius: i32,
    pub frostbite_ticks: u32,
    pub kill_pct: u8,
    pub dps: u16,
    pub impact_dmg: i32,
    pub shard_stun_ticks: u32,
    pub sight_radius: i32,
}

/// Released Ice Blast hail projectile flying from launch origin to the tracer's release position.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct IceBlastHail {
    pub owner: Entity,
    pub team: Team,
    pub pos: Vec2,
    pub target_pos: Vec2,
    pub speed_per_tick: Fixed,
    pub explosion_radius: i32,
    pub path_radius: i32,
    pub frostbite_ticks: u32,
    pub kill_pct: u8,
    pub dps: u16,
    pub impact_dmg: i32,
    pub shard_stun_ticks: u32,
    pub sight_radius: i32,
    pub path_hit: Vec<Entity>,
}

/// Active Ice Vortex ground zone slowing, dragging, damaging, and reducing enemy Magic Resistance.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct IceVortexZone {
    pub owner: Entity,
    pub team: Team,
    pub center: Vec2,
    pub radius: i32,
    pub drag_speed_per_tick: Fixed,
    pub slow_pct: i16,
    pub mr_pct: i16,
    pub vision_radius: i32,
    pub dps: i32,
    pub remaining_ticks: u32,
}

/// Match-scoped Ancient Apparition runtime state; emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0x8c)]
pub struct AncientApparitionState {
    pub tracers: Vec<IceBlastTracer>,
    pub hails: Vec<IceBlastHail>,
}

pub fn chilling_touch_bonus_range(book: Option<&AbilityBook>, level: u8) -> i32 {
    let value = ANCIENT_APPARITION_CHILLING_TOUCH_V.attack_range_bonus.value;
    let index = usize::from(level.saturating_sub(1));
    book.map_or_else(|| value.at(index), |book| book.talented(value, index))
        .trunc()
}

pub fn chilling_touch_autocast_ready(
    book: &AbilityBook,
    mana: Fixed,
    mana_cost_rate: i32,
) -> Option<(u8, i32)> {
    let ability = Ab::CHILLING_TOUCH;
    let slot = book.slots.iter().find(|s| s.id == ability)?;
    if slot.level == 0 || !slot.auto_cast || slot.cooldown > 0 {
        return None;
    }
    let base = dotaoss_core::ability_mana_cost(ability, slot.level);
    let cost = dotaoss_core::cost_after(base, mana_cost_rate);
    (mana.to_int() >= cost).then_some((slot.level, cost))
}

#[derive(Default)]
pub struct DebuffTicks {
    pub broken_cold_feet: Vec<Entity>,
    pub freezes: Vec<(Entity, Option<Entity>, u32)>,
    pub dot_hits: Vec<Hit>,
}

pub fn ice_blast_shatter(
    target: Entity,
    hp: Fixed,
    stat: &crate::game::Stats,
    kind: Option<dotaoss_proto::UnitKind>,
    held: &Modifier,
    credit: Option<Entity>,
) -> Option<Hit> {
    let Mk::IceBlast { kill_pct, .. } = held.kind else {
        return None;
    };
    if hp <= Fixed::ZERO
        || stat.invulnerable
        || stat.out_of_world
        || kind == Some(dotaoss_proto::UnitKind::Tormentor)
        || i64::from(hp.raw) * 100 > i64::from(stat.max_hp.raw) * i64::from(kill_pct)
    {
        return None;
    }
    Some(
        Hit::spell_damage(
            credit.or(held.source),
            Some(Inflictor::Ability(Ab::ICE_BLAST)),
            target,
            hp.to_int() + 1,
            Dk::Pure,
        )
        .unamplified()
        .with_removal(true)
        .with_pierces_immunity(true),
    )
}

impl World {
    /// Whether `unit` currently has an active Ice Blast tracer in flight.
    pub fn has_ice_blast_tracer(&self, unit: Entity) -> bool {
        self.ancient_apparition
            .tracers
            .iter()
            .any(|t| t.owner == unit)
    }
}
