//! Monkey King (`npc_dota_hero_monkey_king`) abilities: Boundless Strike, Tree Dance,
//! Primal Spring (+ Early), Jingu Mastery, Mischief (+ Untransform), Wukong's Command,
//! and Transfiguration.

use dotaoss_core::{Laying, ModFlags, ModifierKind, per_tick, point_ahead, rules};
use dotaoss_proto::{AbilityId, Angle, EffectId, Inflictor, Target, Team, Vec2};

use crate::engine::{Entity, Fnv, Specimen, StateHash};
use crate::game::{IdleState, Push, World};
use dotaoss_core::heroes::monkey_king::data::MONKEY_KING_PRIMAL_SPRING_V;

/// Bounded caps for Monkey King runtime state.
pub const MAX_TREE_PERCHES: usize = 16;
pub const MAX_MONKEY_KING_LEAPS: usize = 16;
pub const MAX_MK_CHANNELS: usize = 16;
pub const MAX_WUKONG_ARENAS: usize = 8;
pub const MAX_WUKONG_ARENAS_PER_OWNER: usize = 1;
pub const MAX_WUKONG_SOLDIERS: usize = 21;
pub const MAX_SCEPTER_SOLDIERS: usize = 16;
pub const MAX_SCEPTER_SOLDIERS_PER_OWNER: usize = 4;
pub const MAX_SCEPTER_TIMERS: usize = 16;

/// Tree search tolerance when casting Tree Dance at a map coordinate.
pub const TREE_DANCE_TREE_SNAP: i32 = 160;
pub const MAX_SOLDIER_JINGU_TARGETS: usize = dotaoss_proto::game_limits::MAX_SEATS;

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct TreePerch {
    pub unit: Entity,
    pub tree_at: Vec2,
    pub rooted_index: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Specimen)]
pub enum MkLeapKind {
    TreeDance {
        tree_at: Vec2,
        rooted_index: Option<u32>,
    },
    PrimalSpring {
        level: u8,
        channel_bp: u16,
    },
}

impl StateHash for MkLeapKind {
    fn state_hash(&self, fnv: &mut Fnv) {
        match *self {
            Self::TreeDance {
                tree_at,
                rooted_index,
            } => {
                fnv.u8(0x3e);
                tree_at.state_hash(fnv);
                rooted_index.state_hash(fnv);
            }
            Self::PrimalSpring { level, channel_bp } => {
                fnv.u8(0x3f);
                level.state_hash(fnv);
                channel_bp.state_hash(fnv);
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct MonkeyKingLeap {
    pub unit: Entity,
    pub ability: AbilityId,
    pub kind: MkLeapKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct PrimalSpringChannel {
    pub unit: Entity,
    pub target_pos: Vec2,
    pub level: u8,
    pub started_tick: u32,
    pub max_ticks: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct WukongSoldier {
    pub pos: Vec2,
    pub attack_cd: u16,
}

#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct WukongArena {
    pub owner: Entity,
    pub team: Team,
    pub center: Vec2,
    pub outer_radius: i32,
    pub level: u8,
    pub ticks_left: u32,
    pub grace_ticks: u16,
    pub soldiers: Vec<WukongSoldier>,
}

#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ScepterSoldier {
    pub owner: Entity,
    pub team: Team,
    pub pos: Vec2,
    pub ticks_left: u16,
    pub attack_cd: u16,
    pub spawned_at: u32,
    pub jingu: Vec<SoldierJinguMark>,
    pub charges: u16,
    pub charged_until: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct SoldierJinguMark {
    pub target: Entity,
    pub hits: u16,
    pub until: u32,
}

#[derive(Clone, Copy)]
pub struct SoldierAttack {
    pub owner: Entity,
    pub team: Team,
    pub pos: Vec2,
    pub arena: Option<(Vec2, i32)>,
    pub spawned_at: Option<u32>,
    pub jingu_bonus: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ScepterTimer {
    pub owner: Entity,
    pub ticks_left: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct BoundlessJinguWaiver {
    pub caster: Entity,
    pub tick: u32,
    pub remaining: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct MischiefForm {
    pub unit: Entity,
    pub as_creep: bool,
    pub settled: bool,
    #[state_hash(skip = "projection-only disguise sheet metadata")]
    pub creep: Option<dotaoss_core::visibility::MischiefCreepForm>,
}

/// Match-scoped Monkey King runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0x3c)]
pub struct MonkeyKingState {
    pub perches: Vec<TreePerch>,
    pub leaps: Vec<MonkeyKingLeap>,
    pub channels: Vec<PrimalSpringChannel>,
    pub arenas: Vec<WukongArena>,
    pub scepter_soldiers: Vec<ScepterSoldier>,
    pub scepter_timers: Vec<ScepterTimer>,
    pub boundless_jingu_waivers: Vec<BoundlessJinguWaiver>,
    pub mischief_forms: Vec<MischiefForm>,
    pub unperch_settle: Vec<Entity>,
}

/// Sends the soldiers of one ring off, one a tick after those already on their way, to places that
/// start in the north and go round clockwise. Each swings `windup_ticks` after it takes its place.
pub fn spawn_ring_soldiers(
    origin: Vec2,
    center: Vec2,
    radius: i32,
    count: usize,
    move_speed: i32,
    windup_ticks: u32,
    out: &mut Vec<WukongSoldier>,
) {
    if count == 0 || radius <= 0 {
        return;
    }
    let dist = rules::units(radius);
    let step_per_tick = i64::from(per_tick(rules::units(move_speed.max(1))).raw.max(1));
    for i in 0..count {
        if out.len() >= MAX_WUKONG_SOLDIERS {
            break;
        }
        let turned = ((i as u64 * 65_536) / (count as u64)) as u16;
        let north: u16 = 1 << 14;
        let bearing = Angle::from_brads(north.wrapping_sub(turned));
        let pos = dotaoss_core::clamp_to_map(point_ahead(center, bearing, dist));
        let travel_dist = dotaoss_core::isqrt64(origin.distance_squared(pos));
        let travel_ticks = ((travel_dist + step_per_tick - 1) / step_per_tick) as u32;
        let attack_cd = (out.len() as u32)
            .saturating_add(travel_ticks)
            .saturating_add(windup_ticks)
            .min(u32::from(u16::MAX)) as u16;
        out.push(WukongSoldier { pos, attack_cd });
    }
}

pub fn stack_soldier_jingu(
    soldier: &mut ScepterSoldier,
    target: Entity,
    needed: u16,
    until: u32,
    now: u32,
) -> bool {
    soldier.jingu.retain(|mark| mark.until > now);
    if let Some(index) = soldier.jingu.iter().position(|mark| mark.target == target) {
        let mark = &mut soldier.jingu[index];
        mark.hits += 1;
        mark.until = until;
        if mark.hits >= needed {
            soldier.jingu.remove(index);
            return true;
        }
    } else if needed <= 1 {
        return true;
    } else if soldier.jingu.len() < MAX_SOLDIER_JINGU_TARGETS {
        soldier.jingu.push(SoldierJinguMark {
            target,
            hits: 1,
            until,
        });
    }
    false
}

impl World {
    pub fn is_tree_perched(&self, unit: Entity) -> bool {
        self.monkey_king.perches.iter().any(|p| p.unit == unit)
    }

    /// Drops `unit` from its tree perch onto clear ground without applying the tree-felled stun.
    pub fn unperch_without_stun(&mut self, unit: Entity) {
        if !self.is_tree_perched(unit) {
            return;
        }
        self.monkey_king.perches.retain(|p| p.unit != unit);
        self.remove_stat_effect(
            unit,
            crate::game::RemovalReason::Consumed,
            EffectId::TREE_DANCE_PERCH,
        );
        self.ensure_stats(unit);
        if let Some(cur) = self.pos(unit) {
            let landing = self.settle_landing_for(unit, cur).at;
            if let Some(t) = self.transform.get_mut(unit) {
                t.step_to(landing);
            }
        }
    }
    pub fn is_channeling_primal_spring(&self, unit: Entity) -> bool {
        self.monkey_king.channels.iter().any(|c| c.unit == unit)
    }
    pub fn is_mischief_active(&self, unit: Entity) -> bool {
        self.has_effect(unit, EffectId::MISCHIEF_TRANSFORM)
    }
    pub fn near_lane_creep_form(
        &self,
        unit: Entity,
    ) -> Option<dotaoss_core::visibility::MischiefCreepForm> {
        let at = self.pos(unit)?;
        let my_team = self.team.get(unit).copied();
        let radius = dotaoss_core::visibility::mischief_creep_mimic_radius();
        let near_any_lane_creep = self.entities.iter().any(|other| {
            self.alive(other)
                && self
                    .kind
                    .get(other)
                    .is_some_and(|&kind| dotaoss_core::kind_def(kind).lane_creep)
                && self.pos(other).is_some_and(|pos| pos.within(at, radius))
        });
        if !near_any_lane_creep {
            return None;
        }
        // Mischief always draws an allied melee lane creep, so copy tier and upgrades only from
        // the nearest living allied melee or flagbearer creep (falling back to the nearest one
        // anywhere on the map when hiding beside a ranged or enemy creep).
        let best = self
            .entities
            .iter()
            .filter(|&other| {
                self.alive(other)
                    && self.team.get(other).copied() == my_team
                    && matches!(
                        self.kind.get(other).copied(),
                        Some(
                            dotaoss_proto::UnitKind::CreepMelee
                                | dotaoss_proto::UnitKind::CreepFlagbearer
                        )
                    )
            })
            .min_by_key(|&other| {
                let dist = self
                    .pos(other)
                    .map_or(i64::MAX, |pos| pos.distance_squared(at));
                (dist, crate::game::wire_id(other))
            });
        let Some(best) = best else {
            return Some(dotaoss_core::visibility::MischiefCreepForm {
                tier: dotaoss_proto::CreepTier::Normal,
                upgrades: dotaoss_core::lane_creep_upgrade_steps(
                    self.project_match_clock().game,
                    Some(self.schedule().into()),
                ),
            });
        };
        let tier = self
            .creep_tier_shown(best)
            .unwrap_or(dotaoss_proto::CreepTier::Normal);
        let upgrades = if tier == dotaoss_proto::CreepTier::Mega {
            0
        } else {
            self.upgrades
                .get(best)
                .map_or(0, |u| u.0)
                .min(rules::WAVE_UPGRADE_CAP)
        };
        Some(dotaoss_core::visibility::MischiefCreepForm { tier, upgrades })
    }
    pub fn mischief_is_creep(&self, unit: Entity) -> bool {
        self.monkey_king
            .mischief_forms
            .iter()
            .find(|form| form.unit == unit)
            .is_some_and(|form| form.as_creep)
    }
    pub fn mischief_creep_form(
        &self,
        unit: Entity,
    ) -> Option<dotaoss_core::visibility::MischiefCreepForm> {
        self.monkey_king
            .mischief_forms
            .iter()
            .find(|form| form.unit == unit && form.as_creep)
            .and_then(|form| form.creep)
    }
    pub fn mischief_disguises(&self, viewer: Option<Team>, unit: Entity) -> bool {
        let (Some(viewer), Some(side)) = (viewer, self.team.get(unit).copied()) else {
            return false;
        };
        if viewer == side {
            return false;
        }
        if self.has_effect(unit, EffectId::TRANSFIGURATION_HIDDEN) {
            return true;
        }
        if !self.is_mischief_active(unit) {
            return false;
        }
        self.pos(unit).is_some_and(|at| {
            !dotaoss_core::visibility::mischief_revealed_to(side, viewer, |radius| {
                self.enemy_breaks_disguise(side, at, radius)
            })
        })
    }

    /// Whether `unit` is disguised from `viewer` as a non-unit (open-ground Mischief tree
    /// or Transfiguration hidden inside Wukong's Command), so `viewer` carries no unit entry
    /// for it, learns no unit-targeted events about it, and cannot target it by unit ID.
    pub fn mischief_hides_unit(&self, viewer: Option<Team>, unit: Entity) -> bool {
        self.mischief_disguises(viewer, unit) && !self.mischief_is_creep(unit)
    }

    /// Whether `team` sees `entity` as an open-ground Mischief planted tree right now.
    pub fn open_mischief_tree_disguise(&self, team: Team, entity: Entity) -> bool {
        self.entities.contains(entity)
            && self.snapshot_revealed(entity)
            && self.shows(team, entity)
            && self.mischief_hides_unit(Some(team), entity)
            && self.is_mischief_active(entity)
    }
    pub fn tree_dance_target(&self, caster: Entity, target: Target) -> Option<(Vec2, Option<u32>)> {
        let Target::Pos(at) = target else {
            return None;
        };
        let side = *self.team.get(caster)?;
        self.trees
            .nearest_known(side, at, rules::units(TREE_DANCE_TREE_SNAP))
    }
    pub fn impact_primal_spring(
        &mut self,
        caster: Entity,
        victims: impl IntoIterator<Item = Entity>,
        level: u8,
        channel_bp: u16,
    ) {
        let Some(rank) = level.checked_sub(1).filter(|_| self.alive(caster)) else {
            return;
        };
        let idx = usize::from(rank).min(3);
        let data = &MONKEY_KING_PRIMAL_SPRING_V;
        let full_dmg = self.lv_int(caster, &data.impact_damage, idx);
        let dmg = ((i64::from(full_dmg) * i64::from(channel_bp)) / 10_000) as i32;
        let slow = {
            let values = self.caster_values(caster);
            let channeled = Laying::new(idx, &values).with_stacks(channel_bp);
            Self::effect_stat(EffectId::PRIMAL_SPRING_SLOW, &channeled).delta
        };
        let slow_ticks = self
            .lv_ticks(caster, &data.impact_slow_duration, idx)
            .max(1);

        for enemy in victims {
            if dmg > 0 {
                self.magic_hit(caster, AbilityId::PRIMAL_SPRING, enemy, dmg);
            }
            if slow.move_speed_bp < 0 {
                self.lay_stat_mod(
                    enemy,
                    ModifierKind::stat_mod(EffectId::PRIMAL_SPRING_SLOW, slow, ModFlags::NONE),
                    caster,
                    AbilityId::PRIMAL_SPRING,
                    slow_ticks,
                );
            }
        }
    }
    pub fn has_wukong_arena(&self, unit: Entity) -> bool {
        self.monkey_king
            .arenas
            .iter()
            .any(|arena| arena.owner == unit)
    }
    pub fn mk_leap_motion(&self, unit: Entity, push: Push) -> bool {
        self.monkey_king.leaps.iter().any(|leap| {
            leap.unit == unit
                && push.source == unit
                && push.inflictor == Inflictor::Ability(leap.ability)
        })
    }
    pub fn jingu_mastery_stacks(&self, held: &crate::game::Modifier) -> Option<u32> {
        if held.kind.effect_id() != EffectId::JINGU_MASTERY_BUFF {
            return None;
        }
        self.modifiers
            .cached_radius(held)
            .and_then(|charges| u32::try_from(charges).ok())
    }
}
