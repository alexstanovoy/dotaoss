//! Monkey King (`npc_dota_hero_monkey_king`) abilities: Boundless Strike, Tree Dance,
//! Primal Spring (+ Early), Jingu Mastery, Mischief (+ Untransform), Wukong's Command,
//! and Transfiguration.

use bota_core::heroes::monkey_king::data::{
    MONKEY_KING_BOUNDLESS_STRIKE, MONKEY_KING_JINGU_MASTERY, MONKEY_KING_MISCHIEF,
    MONKEY_KING_PRIMAL_SPRING, MONKEY_KING_TRANSFIGURATION, MONKEY_KING_TREE_DANCE,
    MONKEY_KING_WUKONGS_COMMAND,
};
use bota_core::{
    Dispel, ModFlags, ModifierKind, StatDelta, facing_towards, per_tick, point_ahead, point_along,
    rules, segment_distance_squared,
};
use bota_proto::{
    AbilityId, Angle, DamageKind, EffectId, Fixed, Inflictor, Target, Team, UnitKind, Vec2,
};

use crate::engine::{Entity, Fnv, StateHash, state_hash};
use crate::game::{
    Candidates, CooldownAdjust, HitEffect, InstantAttackSpec, Landed, Modifier, Push, PushPhase,
    RemovalReason, World,
};

/// Bounded caps for Monkey King runtime state.
pub const MAX_TREE_PERCHES: usize = 16;
const MAX_MONKEY_KING_LEAPS: usize = 16;
pub const MAX_MK_CHANNELS: usize = 16;
pub const MAX_WUKONG_ARENAS: usize = 8;
pub const MAX_WUKONG_ARENAS_PER_OWNER: usize = 1;
pub const MAX_WUKONG_SOLDIERS: usize = 21;
pub const MAX_SCEPTER_SOLDIERS: usize = 16;
pub const MAX_SCEPTER_SOLDIERS_PER_OWNER: usize = 4;
pub const MAX_SCEPTER_TIMERS: usize = 16;

/// Tree search tolerance when casting Tree Dance at a map coordinate.
const TREE_DANCE_TREE_SNAP: i32 = 160;
const MAX_SOLDIER_JINGU_TARGETS: usize = bota_proto::game_limits::MAX_SEATS;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TreePerch {
    pub unit: Entity,
    pub tree_at: Vec2,
    pub rooted_index: Option<u32>,
}

state_hash!(TreePerch {
    unit,
    tree_at,
    rooted_index
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MkLeapKind {
    TreeDance {
        tree_at: Vec2,
        rooted_index: Option<u32>,
        level: u8,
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
                level,
            } => {
                fnv.u8(0x3e);
                tree_at.state_hash(fnv);
                rooted_index.state_hash(fnv);
                level.state_hash(fnv);
            }
            Self::PrimalSpring { level, channel_bp } => {
                fnv.u8(0x3f);
                level.state_hash(fnv);
                channel_bp.state_hash(fnv);
            }
        }
    }
}

#[cfg(test)]
impl crate::engine::Specimen for MkLeapKind {
    fn low() -> Self {
        Self::TreeDance {
            tree_at: Vec2::ZERO,
            rooted_index: None,
            level: 1,
        }
    }

    fn high() -> Self {
        Self::PrimalSpring {
            level: 4,
            channel_bp: 10_000,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MonkeyKingLeap {
    pub unit: Entity,
    pub ability: AbilityId,
    pub kind: MkLeapKind,
}

state_hash!(MonkeyKingLeap {
    unit,
    ability,
    kind
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PrimalSpringChannel {
    pub unit: Entity,
    pub target_pos: Vec2,
    pub level: u8,
    pub started_tick: u32,
    pub max_ticks: u32,
}

state_hash!(PrimalSpringChannel {
    unit,
    target_pos,
    level,
    started_tick,
    max_ticks
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WukongSoldier {
    pub pos: Vec2,
    pub attack_cd: u16,
}

state_hash!(WukongSoldier { pos, attack_cd });

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WukongArena {
    pub owner: Entity,
    pub team: Team,
    pub center: Vec2,
    pub outer_radius: i32,
    pub level: u8,
    pub ticks_left: u32,
    pub soldiers: Vec<WukongSoldier>,
}

state_hash!(WukongArena {
    owner,
    team,
    center,
    outer_radius,
    level,
    ticks_left,
    soldiers
});

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScepterSoldier {
    pub owner: Entity,
    pub team: Team,
    pub pos: Vec2,
    pub ticks_left: u16,
    pub attack_cd: u16,
    spawned_at: u32,
    jingu: Vec<SoldierJinguMark>,
    charges: u16,
    charged_until: u32,
}

state_hash!(ScepterSoldier {
    owner,
    team,
    pos,
    ticks_left,
    attack_cd,
    spawned_at,
    jingu,
    charges,
    charged_until
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SoldierJinguMark {
    target: Entity,
    hits: u16,
    until: u32,
}

state_hash!(SoldierJinguMark {
    target,
    hits,
    until
});

#[derive(Clone, Copy)]
struct SoldierAttack {
    owner: Entity,
    team: Team,
    pos: Vec2,
    arena: Option<(Vec2, i32)>,
    spawned_at: Option<u32>,
    jingu_bonus: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScepterTimer {
    pub owner: Entity,
    pub ticks_left: u16,
}

state_hash!(ScepterTimer { owner, ticks_left });

/// Match-scoped Monkey King runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MonkeyKingState {
    pub perches: Vec<TreePerch>,
    pub leaps: Vec<MonkeyKingLeap>,
    pub channels: Vec<PrimalSpringChannel>,
    pub arenas: Vec<WukongArena>,
    pub scepter_soldiers: Vec<ScepterSoldier>,
    pub scepter_timers: Vec<ScepterTimer>,
}

impl StateHash for MonkeyKingState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if self.perches.is_empty()
            && self.leaps.is_empty()
            && self.channels.is_empty()
            && self.arenas.is_empty()
            && self.scepter_soldiers.is_empty()
            && self.scepter_timers.is_empty()
        {
            return;
        }
        fnv.u8(0x3c);
        self.perches.state_hash(fnv);
        self.leaps.state_hash(fnv);
        self.channels.state_hash(fnv);
        self.arenas.state_hash(fnv);
        self.scepter_soldiers.state_hash(fnv);
        self.scepter_timers.state_hash(fnv);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for MonkeyKingState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            perches: vec![TreePerch {
                unit: crate::engine::Specimen::high(),
                tree_at: Vec2::ZERO,
                rooted_index: Some(1),
            }],
            leaps: vec![crate::engine::Specimen::high()],
            channels: vec![crate::engine::Specimen::high()],
            arenas: vec![crate::engine::Specimen::high()],
            scepter_soldiers: vec![crate::engine::Specimen::high()],
            scepter_timers: vec![crate::engine::Specimen::high()],
        }
    }
}

fn spawn_ring_soldiers(center: Vec2, radius: i32, count: usize, out: &mut Vec<WukongSoldier>) {
    if count == 0 || radius <= 0 {
        return;
    }
    let dist = rules::units(radius);
    for i in 0..count {
        if out.len() >= MAX_WUKONG_SOLDIERS {
            break;
        }
        let brads = ((i as u64 * 65_536) / (count as u64)) as u16;
        let pos = bota_core::clamp_to_map(point_ahead(center, Angle { brads }, dist));
        out.push(WukongSoldier { pos, attack_cd: 0 });
    }
}

impl World {
    pub(crate) fn is_tree_perched(&self, unit: Entity) -> bool {
        self.monkey_king.perches.iter().any(|p| p.unit == unit)
    }

    pub(crate) fn is_channeling_primal_spring(&self, unit: Entity) -> bool {
        self.monkey_king.channels.iter().any(|c| c.unit == unit)
    }

    pub(crate) fn is_mischief_active(&self, unit: Entity) -> bool {
        self.has_effect(unit, EffectId::MISCHIEF_TRANSFORM)
    }

    pub(crate) fn mischief_disguises(&self, viewer: Option<Team>, unit: Entity) -> bool {
        let (Some(viewer), Some(side)) = (viewer, self.team.get(unit).copied()) else {
            return false;
        };
        if viewer == side {
            return false;
        }
        if self.has_effect(unit, EffectId::WUKONGS_COMMAND_SOLDIER) {
            return true;
        }
        if !self.is_mischief_active(unit) {
            return false;
        }
        let radius = self.ab_int(unit, &MONKEY_KING_MISCHIEF, "reveal_radius", 0);
        self.pos(unit)
            .is_some_and(|at| !self.enemy_breaks_disguise(side, at, rules::units(radius)))
    }

    fn push_mk_leap(
        &mut self,
        unit: Entity,
        aim: Vec2,
        duration: u32,
        ability: AbilityId,
        kind: MkLeapKind,
    ) -> bool {
        let (Some(from), Some(team)) = (self.pos(unit), self.team.get(unit).copied()) else {
            return false;
        };
        if self.push.contains(unit)
            || self.held_by_hook(unit)
            || self.is_out_of_world(unit)
            || self.monkey_king.leaps.len() >= MAX_MONKEY_KING_LEAPS
        {
            return false;
        }
        self.leave_mk_perch(unit);
        self.forget_walk(unit);
        self.monkey_king.leaps.retain(|leap| leap.unit != unit);
        self.monkey_king.leaps.push(MonkeyKingLeap {
            unit,
            ability,
            kind,
        });
        self.push.insert(
            unit,
            Push {
                source: unit,
                inflictor: Inflictor::Ability(ability),
                team,
                aim,
                speed: Fixed::ZERO,
                clear: from,
                effect: None,
                stuns: true,
                phase: PushPhase::Arc {
                    from,
                    started: self.tick,
                    duration: duration.max(1),
                    height: 192,
                    tree_radius: 0,
                    landing: None,
                },
            },
        );
        true
    }

    fn leave_mk_perch(&mut self, unit: Entity) {
        if !self.is_tree_perched(unit) {
            return;
        }
        self.monkey_king.perches.retain(|perch| perch.unit != unit);
        self.remove_modifiers_where(unit, RemovalReason::Consumed, |h| {
            h.kind.effect_id() == EffectId::TREE_DANCE_PERCH
        });
        self.refresh_stats_of(unit);
    }

    fn mk_leap_duration(&self, unit: Entity, to: Vec2, speed: i32) -> u32 {
        let from = self.pos(unit).unwrap_or(to);
        let distance = bota_core::isqrt64(from.distance_squared(to));
        let per_tick = i64::from(per_tick(rules::units(speed.max(1))).raw.max(1));
        ((distance + per_tick - 1) / per_tick) as u32
    }

    fn unperch_unit(&mut self, unit: Entity, apply_stun: bool) {
        let had = self.monkey_king.perches.iter().any(|p| p.unit == unit);
        self.monkey_king.perches.retain(|p| p.unit != unit);
        self.remove_modifiers_where(unit, RemovalReason::Consumed, |h| {
            h.kind.effect_id() == EffectId::TREE_DANCE_PERCH
        });
        if !had {
            return;
        }
        if let Some(cur) = self.pos(unit) {
            let landing = self.resolve_landing_for(unit, cur).at;
            if let Some(t) = self.transform.get_mut(unit) {
                t.pos = landing;
            }
        }
        if apply_stun && self.alive(unit) {
            let stun_ticks = self.ab_ticks(
                unit,
                &MONKEY_KING_TREE_DANCE,
                "unperched_stunned_duration",
                0,
            );
            self.apply_ability_mod(
                unit,
                ModifierKind::StatMod {
                    effect: EffectId::TREE_DANCE_UNPERCHED_STUN,
                    dispel: Dispel::Strong,
                    delta: StatDelta::ZERO,
                    flags: ModFlags::STUNNED,
                    stackable: false,
                },
                Some(unit),
                AbilityId::TREE_DANCE,
                Some(stun_ticks.max(1)),
            );
        }
        self.refresh_stats_of(unit);
    }

    pub(crate) fn end_mischief(&mut self, unit: Entity) {
        if !self.is_mischief_active(unit) {
            return;
        }
        self.remove_modifiers_where(unit, RemovalReason::Consumed, |h| {
            h.kind.effect_id() == EffectId::MISCHIEF_TRANSFORM
        });
        self.refresh_stats_of(unit);
    }

    pub(crate) fn cleanup_monkey_king(&mut self, entity: Entity, full: bool) {
        if full && self.has_ability_slot(entity, AbilityId::JINGU_MASTERY) {
            let victims = self.take_entity_snapshot();
            for victim in victims.iter().copied().filter(|&victim| victim != entity) {
                self.remove_modifiers_where(victim, RemovalReason::Teardown, |held| {
                    held.source == Some(entity)
                        && held.kind.effect_id() == EffectId::JINGU_MASTERY_COUNTER
                });
            }
            self.recycle_entity_snapshot(victims);
        }
        self.monkey_king.perches.retain(|p| p.unit != entity);
        self.monkey_king.leaps.retain(|l| l.unit != entity);
        self.monkey_king.channels.retain(|c| c.unit != entity);
        self.monkey_king.arenas.retain(|a| a.owner != entity);
        self.monkey_king
            .scepter_soldiers
            .retain(|s| s.owner != entity);
        self.monkey_king
            .scepter_timers
            .retain(|t| t.owner != entity);
        self.remove_modifiers_where(entity, RemovalReason::Consumed, |h| {
            matches!(
                h.kind.effect_id(),
                EffectId::TREE_DANCE_PERCH
                    | EffectId::MISCHIEF_TRANSFORM
                    | EffectId::WUKONGS_COMMAND_BUFF
                    | EffectId::WUKONGS_COMMAND_SOLDIER
                    | EffectId::JINGU_MASTERY_BUFF
            ) || (h.inflictor == Some(Inflictor::Ability(AbilityId::MISCHIEF))
                && h.kind.effect_id() == EffectId::SHIELDED)
        });
    }

    fn boundless_strike_victims(
        &self,
        caster: Entity,
        from: Vec2,
        end: Vec2,
        radius: i32,
    ) -> Vec<Entity> {
        let rad_sq = i64::from(rules::units(radius).raw) * i64::from(rules::units(radius).raw);
        let side = self.team.get(caster).copied().unwrap_or(Team::Neutral);
        let mut victims: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&e| {
                self.alive(e)
                    && self.team.get(e).is_some_and(|&t| t != side)
                    && self.kind.get(e).is_some_and(|k| {
                        matches!(
                            k,
                            UnitKind::Hero
                                | UnitKind::CreepMelee
                                | UnitKind::CreepFlagbearer
                                | UnitKind::CreepRanged
                                | UnitKind::CreepSiege
                                | UnitKind::CreepNeutral
                                | UnitKind::Roshan
                        )
                    })
                    && !self
                        .stats
                        .get(e)
                        .is_some_and(|s| s.out_of_world || s.invulnerable)
                    && self
                        .pos(e)
                        .is_some_and(|p| segment_distance_squared(p, from, end) <= rad_sq)
            })
            .collect();
        victims.sort_by_key(|e| e.index().0);
        victims
    }

    /// Q — Boundless Strike: line stun + guaranteed critical strike; Shard leaps to staff end.
    pub(crate) fn cast_boundless_strike(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some((from, to, _)) =
            self.validate_point_cast(caster, AbilityId::BOUNDLESS_STRIKE, target, Some(0))
        else {
            return false;
        };
        let idx = level.min(3);
        let data = &MONKEY_KING_BOUNDLESS_STRIKE;
        let range = self.ab_int(caster, data, "strike_cast_range", idx).max(1);
        let radius = self.ab_aoe(caster, data, "strike_radius", idx).max(1);
        let crit_mult = self
            .ab_int(caster, data, "strike_crit_mult", idx)
            .clamp(100, 1000) as u16;
        let flat_dmg = self.ab_int(caster, data, "strike_flat_damage", idx);
        let stun_ticks = self.ab_ticks(caster, data, "stun_duration", idx).max(1);

        let end = if to == from {
            let facing = self
                .transform
                .get(caster)
                .map_or(Angle::default(), |t| t.facing);
            bota_core::clamp_to_map(point_ahead(from, facing, rules::units(range)))
        } else {
            if let Some(t) = self.transform.get_mut(caster) {
                t.facing = facing_towards(from, to);
            }
            bota_core::clamp_to_map(point_along(from, to, rules::units(range)))
        };

        let victims = self.boundless_strike_victims(caster, from, end, radius);
        for &victim in &victims {
            self.strike_with_staff(caster, victim, flat_dmg, crit_mult, stun_ticks);
        }
        if self.has_shard(caster) {
            let aim = if from.within(to, rules::units(range)) {
                to
            } else {
                end
            };
            self.boundless_shard_spring(caster, aim, end, idx, victims);
        }
        true
    }

    fn strike_with_staff(
        &mut self,
        caster: Entity,
        victim: Entity,
        flat_dmg: i32,
        crit_mult: u16,
        stun_ticks: u32,
    ) {
        self.apply_ability_mod(
            victim,
            ModifierKind::StatMod {
                effect: EffectId::BOUNDLESS_STRIKE_STUN,
                dispel: Dispel::Strong,
                delta: StatDelta::ZERO,
                flags: ModFlags::STUNNED,
                stackable: false,
            },
            Some(caster),
            AbilityId::BOUNDLESS_STRIKE,
            Some(stun_ticks),
        );
        self.refresh_stats_of(victim);
        self.perform_instant_attack(InstantAttackSpec {
            true_strike: true,
            can_miss: false,
            roll_damage: true,
            bonus_flat_damage: flat_dmg,
            min_crit_pct: crit_mult,
            reveal_attacker: true,
            ..InstantAttackSpec::with_procs(caster, victim)
        });
    }

    fn boundless_shard_spring(
        &mut self,
        caster: Entity,
        aim: Vec2,
        end: Vec2,
        index: usize,
        mut victims: Vec<Entity>,
    ) {
        let data = &MONKEY_KING_BOUNDLESS_STRIKE;
        let scaling = self.ab_int(caster, data, "spring_channel_pct", index) as u16 * 100;
        let level = self.carried_level(caster, AbilityId::PRIMAL_SPRING).max(1);
        let alt = self.abilities.get(caster).is_some_and(|book| {
            book.slots
                .iter()
                .any(|held| held.id == AbilityId::BOUNDLESS_STRIKE && held.auto_cast)
        });
        if alt {
            let duration = self.ab_ticks(caster, data, "duration", index);
            self.push_mk_leap(
                caster,
                aim,
                duration,
                AbilityId::BOUNDLESS_STRIKE,
                MkLeapKind::PrimalSpring {
                    level,
                    channel_bp: scaling,
                },
            );
        } else {
            victims.extend(self.primal_spring_victims(caster, end, level));
            victims.sort_unstable();
            victims.dedup();
            self.impact_primal_spring(caster, victims, level, scaling);
        }
    }

    pub(crate) fn tree_dance_target(
        &self,
        caster: Entity,
        target: Target,
    ) -> Option<(Vec2, Option<u32>)> {
        let Target::Pos(at) = target else {
            return None;
        };
        let side = *self.team.get(caster)?;
        self.trees
            .nearest_known(side, at, rules::units(TREE_DANCE_TREE_SNAP))
    }

    /// Leaps atop a tree the caster's side knows about.
    pub(crate) fn cast_tree_dance(
        &mut self,
        caster: Entity,
        target: Target,
    ) -> Option<CooldownAdjust> {
        let from = self.pos(caster)?;
        let (tree_at, rooted_index) = self.tree_dance_target(caster, target)?;
        let level = self.carried_level(caster, AbilityId::TREE_DANCE);
        let range = self.ability_cast_range(caster, AbilityId::TREE_DANCE, level, false);
        if !self.alive(caster) || !from.within(tree_at, rules::units(self.reach_of(caster, range)))
        {
            return None;
        }
        let speed = self.ab_int(caster, &MONKEY_KING_TREE_DANCE, "leap_speed", 0);
        let duration = self.mk_leap_duration(caster, tree_at, speed);
        let kind = MkLeapKind::TreeDance {
            tree_at,
            rooted_index,
            level,
        };
        if !self.push_mk_leap(caster, tree_at, duration, AbilityId::TREE_DANCE, kind) {
            return None;
        }
        if let Some(t) = self.transform.get_mut(caster)
            && tree_at != from
        {
            t.facing = facing_towards(from, tree_at);
        }
        Some(CooldownAdjust::Set(0))
    }

    /// D — Primal Spring channel begin: requires perched state.
    pub(crate) fn primal_spring_begins(
        &mut self,
        caster: Entity,
        target: Target,
    ) -> Option<CooldownAdjust> {
        if !self.is_tree_perched(caster) {
            return None;
        }
        let (_, to, _) =
            self.validate_point_cast(caster, AbilityId::PRIMAL_SPRING, target, None)?;
        let lvl = self
            .carried_level(caster, AbilityId::TREE_DANCE)
            .max(self.carried_level(caster, AbilityId::PRIMAL_SPRING))
            .max(1);
        let max_ticks = self
            .ability_duration(caster, AbilityId::PRIMAL_SPRING, lvl)
            .max(1);
        self.monkey_king.channels.retain(|c| c.unit != caster);
        if self.monkey_king.channels.len() >= MAX_MK_CHANNELS {
            self.monkey_king.channels.remove(0);
        }
        self.monkey_king.channels.push(PrimalSpringChannel {
            unit: caster,
            target_pos: to,
            level: lvl,
            started_tick: self.tick,
            max_ticks,
        });
        Some(CooldownAdjust::None)
    }

    pub(crate) fn primal_spring_holds(&mut self, caster: Entity, _: Target) -> bool {
        self.alive(caster)
            && self.is_tree_perched(caster)
            && self.is_channeling_primal_spring(caster)
    }

    pub(crate) fn primal_spring_ends(&mut self, caster: Entity, _: Target) {
        let Some(pos) = self
            .monkey_king
            .channels
            .iter()
            .position(|c| c.unit == caster)
        else {
            return;
        };
        let ch = self.monkey_king.channels.remove(pos);
        if !self.alive(caster) {
            return;
        }
        let elapsed = self.tick.saturating_sub(ch.started_tick).min(ch.max_ticks);
        let channel_bp = ((u64::from(elapsed) * 10_000) / u64::from(ch.max_ticks.max(1)))
            .clamp(1_000, 10_000) as u16;
        if !self.is_tree_perched(caster) {
            return;
        }
        let speed = self.ab_int(caster, &MONKEY_KING_TREE_DANCE, "spring_leap_speed", 0);
        let duration = self.mk_leap_duration(caster, ch.target_pos, speed);
        self.push_mk_leap(
            caster,
            ch.target_pos,
            duration,
            AbilityId::PRIMAL_SPRING,
            MkLeapKind::PrimalSpring {
                level: ch.level,
                channel_bp,
            },
        );
    }

    pub(crate) fn cast_primal_spring_early(&mut self, caster: Entity) -> bool {
        if !self.is_channeling_primal_spring(caster) {
            return false;
        }
        self.primal_spring_ends(caster, Target::None);
        self.cancel_action(caster);
        true
    }

    fn primal_spring_victims(&self, caster: Entity, at: Vec2, level: u8) -> Vec<Entity> {
        let index = usize::from(level.saturating_sub(1)).min(3);
        let radius = self.ab_int(caster, &MONKEY_KING_PRIMAL_SPRING, "impact_radius", index);
        self.enemies_in_radius(caster, at, radius, true)
    }

    fn impact_primal_spring(
        &mut self,
        caster: Entity,
        victims: Vec<Entity>,
        level: u8,
        channel_bp: u16,
    ) {
        if !self.alive(caster) {
            return;
        }
        let idx = usize::from(level.saturating_sub(1)).min(3);
        let data = &MONKEY_KING_PRIMAL_SPRING;
        let full_dmg = self.ab_int(caster, data, "impact_damage", idx);
        let dmg = ((i64::from(full_dmg) * i64::from(channel_bp)) / 10_000) as i32;
        let full_slow = self.ab_int(caster, data, "impact_movement_slow", idx);
        let slow = ((i64::from(full_slow) * i64::from(channel_bp)) / 10_000).clamp(0, 100) as i16;
        let slow_ticks = self
            .ab_ticks(caster, data, "impact_slow_duration", idx)
            .max(1);
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);

        for enemy in victims {
            if dmg > 0 {
                self.push_spell_hit(
                    Some(caster),
                    AbilityId::PRIMAL_SPRING,
                    enemy,
                    dmg,
                    DamageKind::Magical,
                    amp,
                );
            }
            if slow > 0 {
                self.apply_ability_mod(
                    enemy,
                    ModifierKind::StatMod {
                        effect: EffectId::PRIMAL_SPRING_SLOW,
                        dispel: Dispel::Basic,
                        delta: StatDelta {
                            move_speed_pct: -slow,
                            ..StatDelta::ZERO
                        },
                        flags: ModFlags::NONE,
                        stackable: false,
                    },
                    Some(caster),
                    AbilityId::PRIMAL_SPRING,
                    Some(slow_ticks),
                );
                self.refresh_stats_of(enemy);
            }
        }
    }

    fn consume_jingu_charge(
        &mut self,
        by: Entity,
        on: Entity,
        idx: usize,
        dealt: i32,
        charges: i32,
    ) {
        if let Some(factor) = self.attack_lifesteal_factor(by, on, dealt) {
            let ls_pct = self
                .ab_int(by, &MONKEY_KING_JINGU_MASTERY, "lifesteal", idx)
                .max(0);
            let heal_raw =
                ((i64::from(dealt) * i64::from(ls_pct) * i64::from(factor)) / 10_000) as i32;
            if heal_raw > 0 {
                let healed = super::restoration::heal(
                    by,
                    Fixed::from_int(heal_raw),
                    None,
                    &self.stats,
                    &mut self.health,
                    &mut self.modifiers,
                );
                if healed > Fixed::ZERO {
                    self.tell_healed(
                        (by, Inflictor::Ability(AbilityId::JINGU_MASTERY)),
                        by,
                        healed.to_int(),
                        0,
                    );
                }
            }
        }
        let next = charges - 1;
        if next <= 0 {
            self.remove_modifiers_where(by, RemovalReason::Consumed, |h| {
                h.kind.effect_id() == EffectId::JINGU_MASTERY_BUFF
            });
            self.refresh_stats_of(by);
        } else if let Some(mods) = self.modifiers.get_mut(by) {
            for h in &mut mods.0 {
                if h.ticks_left != Some(0) && h.kind.effect_id() == EffectId::JINGU_MASTERY_BUFF {
                    h.cached_radius = Some(next);
                }
            }
        }
    }

    fn stack_jingu_counter(&mut self, by: Entity, on: Entity, idx: usize) {
        let data = &MONKEY_KING_JINGU_MASTERY;
        let req = self.ab_int(by, data, "required_hits", idx).max(1) as u16;
        let counter_ticks = self.ab_ticks(by, data, "counter_duration", idx).max(1);
        let stacks = self.add_modifier_stacks(
            on,
            Some(by),
            Some(Inflictor::Ability(AbilityId::JINGU_MASTERY)),
            EffectId::JINGU_MASTERY_COUNTER,
            Dispel::No,
            1,
            req,
            StatDelta::ZERO,
            Some(counter_ticks),
        );
        if stacks < req {
            return;
        }
        self.remove_modifiers_where(on, RemovalReason::Consumed, |h| {
            h.source == Some(by) && h.kind.effect_id() == EffectId::JINGU_MASTERY_COUNTER
        });
        let bonus_dmg = self.ab_int(by, data, "bonus_damage", idx) as i16;
        let charges = self.ab_int(by, data, "charges", idx).max(1);
        let max_dur = self.ab_ticks(by, data, "max_duration", idx).max(1);
        let dispel = if self.ab_int(by, data, "buff_is_undispellable", idx) > 0 {
            Dispel::No
        } else {
            Dispel::Basic
        };
        self.put_modifier(
            by,
            Modifier {
                cached_radius: Some(charges),
                ..Modifier::new(
                    ModifierKind::StatMod {
                        effect: EffectId::JINGU_MASTERY_BUFF,
                        dispel,
                        delta: StatDelta {
                            damage: bonus_dmg,
                            ..StatDelta::ZERO
                        },
                        flags: ModFlags::NONE,
                        stackable: false,
                    },
                    Some(by),
                    Some(Inflictor::Ability(AbilityId::JINGU_MASTERY)),
                    Some(max_dur),
                )
            },
        );
        self.refresh_stats_of(by);
    }

    /// E — Jingu Mastery passive on attack landed.
    pub(crate) fn on_attack_landed_monkey_king(&mut self, by: Entity, on: Entity, dealt: i32) {
        if !self.alive(by) || self.wears_illusion(by) {
            return;
        }
        let lvl = self.carried_level(by, AbilityId::JINGU_MASTERY);
        if lvl == 0 {
            return;
        }
        let idx = usize::from(lvl - 1).min(3);
        let active_charges = self.modifiers.get(by).and_then(|m| {
            m.active()
                .find(|h| h.kind.effect_id() == EffectId::JINGU_MASTERY_BUFF)
                .and_then(|h| h.cached_radius)
        });
        if let Some(charges) = active_charges {
            self.consume_jingu_charge(by, on, idx, dealt, charges);
        } else if !self.broken(by)
            && self.alive(on)
            && self.is_hero(on)
            && !self.wears_illusion(on)
            && self.foes(by, on)
        {
            self.stack_jingu_counter(by, on, idx);
        }
    }

    /// Innate — Mischief: disguises caster, disjoints projectiles, grants brief damage immunity.
    pub(crate) fn cast_mischief(&mut self, caster: Entity) -> bool {
        if !self.alive(caster) {
            return false;
        }
        if self.is_mischief_active(caster) {
            self.end_mischief(caster);
            return true;
        }
        let data = &MONKEY_KING_MISCHIEF;
        let ms_pct = self.ab_int(caster, data, "movespeed", 0).clamp(0, 100) as i16;
        let invul_ticks = self.ab_ticks(caster, data, "invul_duration", 0).max(1);
        self.disjoint(caster);
        self.apply_ability_mod(
            caster,
            ModifierKind::StatMod {
                effect: EffectId::SHIELDED,
                dispel: Dispel::No,
                delta: StatDelta::ZERO,
                flags: ModFlags::DAMAGE_IMMUNE,
                stackable: false,
            },
            Some(caster),
            AbilityId::MISCHIEF,
            Some(invul_ticks),
        );
        self.apply_ability_mod(
            caster,
            ModifierKind::StatMod {
                effect: EffectId::MISCHIEF_TRANSFORM,
                dispel: Dispel::No,
                delta: StatDelta {
                    move_speed_pct: ms_pct,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
                stackable: false,
            },
            Some(caster),
            AbilityId::MISCHIEF,
            None,
        );
        self.refresh_stats_of(caster);
        true
    }

    pub(crate) fn cast_untransform(&mut self, caster: Entity) -> bool {
        if !self.is_mischief_active(caster) {
            return false;
        }
        self.end_mischief(caster);
        true
    }

    pub(crate) fn has_wukong_arena(&self, unit: Entity) -> bool {
        self.monkey_king
            .arenas
            .iter()
            .any(|arena| arena.owner == unit)
    }

    pub(crate) fn cast_transfiguration(&mut self, caster: Entity, target: Target) -> bool {
        let (Target::Pos(aim), Some(from)) = (target, self.pos(caster)) else {
            return false;
        };
        let Some(soldier) = self
            .monkey_king
            .arenas
            .iter_mut()
            .find(|arena| arena.owner == caster)
            .and_then(|arena| {
                arena
                    .soldiers
                    .iter_mut()
                    .filter(|soldier| soldier.pos.within(aim, rules::units(160)))
                    .min_by_key(|soldier| soldier.pos.distance_squared(aim))
            })
        else {
            return false;
        };
        let to = std::mem::replace(&mut soldier.pos, from);
        self.leave_mk_perch(caster);
        let landing = self.resolve_landing_for(caster, to).at;
        if let Some(transform) = self.transform.get_mut(caster) {
            transform.pos = landing;
        }
        self.forget_walk(caster);
        let duration = self.ab_ticks(
            caster,
            &MONKEY_KING_TRANSFIGURATION,
            "transfiguration_duration",
            0,
        );
        self.apply_ability_mod(
            caster,
            ModifierKind::StatMod {
                effect: EffectId::WUKONGS_COMMAND_SOLDIER,
                dispel: Dispel::No,
                delta: StatDelta::ZERO,
                flags: ModFlags::INVULNERABLE
                    .and(ModFlags::DISARMED)
                    .and(ModFlags::SILENCED)
                    .and(ModFlags::MUTED)
                    .and(ModFlags::ROOTED),
                stackable: false,
            },
            Some(caster),
            AbilityId::TRANSFIGURATION,
            Some(duration),
        );
        self.refresh_stats_of(caster);
        true
    }

    /// R — Wukong's Command: spawns ring of invulnerable monkey soldiers and bonus armor buff.
    pub(crate) fn cast_wukongs_command(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some((_, to, side)) =
            self.validate_point_cast(caster, AbilityId::WUKONGS_COMMAND, target, None)
        else {
            return false;
        };
        self.end_mischief(caster);
        let idx = level.min(2);
        let data = &MONKEY_KING_WUKONGS_COMMAND;
        let r1 = self.ab_aoe(caster, data, "first_radius", idx);
        let r2 = self.ab_aoe(caster, data, "second_radius", idx);
        let r3 = self.ab_aoe(caster, data, "third_radius", idx);
        let n1 = self.ab_int(caster, data, "num_first_soldiers", idx).max(0) as usize;
        let n2 = self.ab_int(caster, data, "num_second_soldiers", idx).max(0) as usize;
        let n3 = self.ab_int(caster, data, "num_third_soldiers", idx).max(0) as usize;
        let dur_ticks = self.ab_ticks(caster, data, "duration", idx).max(1);
        let outer_radius = if r3 > 0 && n3 > 0 { r3 } else { r2 };

        let mut soldiers = Vec::with_capacity((n1 + n2 + n3).min(MAX_WUKONG_SOLDIERS));
        spawn_ring_soldiers(to, r1, n1, &mut soldiers);
        spawn_ring_soldiers(to, r2, n2, &mut soldiers);
        spawn_ring_soldiers(to, r3, n3, &mut soldiers);

        let owner_count = self
            .monkey_king
            .arenas
            .iter()
            .filter(|a| a.owner == caster)
            .count();
        if owner_count >= MAX_WUKONG_ARENAS_PER_OWNER
            && let Some(pos) = self
                .monkey_king
                .arenas
                .iter()
                .position(|a| a.owner == caster)
        {
            self.monkey_king.arenas.remove(pos);
        }
        if self.monkey_king.arenas.len() >= MAX_WUKONG_ARENAS {
            let evicted = self.monkey_king.arenas.remove(0);
            self.remove_modifiers_where(evicted.owner, RemovalReason::Consumed, |h| {
                h.kind.effect_id() == EffectId::WUKONGS_COMMAND_BUFF
            });
        }
        self.monkey_king.arenas.push(WukongArena {
            owner: caster,
            team: side,
            center: to,
            outer_radius,
            level: (idx + 1) as u8,
            ticks_left: dur_ticks,
            soldiers,
        });
        self.sync_wukong_armor_buff(caster, idx, dur_ticks);
        let initial = self.ab_ticks(caster, &MONKEY_KING_TRANSFIGURATION, "initial_cooldown", 0);
        if let Some(book) = self.abilities.get_mut(caster)
            && let Some(held) = book
                .slots
                .iter_mut()
                .find(|held| held.id == AbilityId::TRANSFIGURATION)
        {
            held.cooldown = held.cooldown.max(initial);
        }
        true
    }

    fn sync_wukong_armor_buff(&mut self, caster: Entity, idx: usize, ticks: u32) {
        let armor = self.ab_int(caster, &MONKEY_KING_WUKONGS_COMMAND, "bonus_armor", idx);
        self.apply_ability_mod(
            caster,
            ModifierKind::StatMod {
                effect: EffectId::WUKONGS_COMMAND_BUFF,
                dispel: Dispel::No,
                delta: StatDelta {
                    armor_tenths: (armor * 10) as i16,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
                stackable: false,
            },
            Some(caster),
            AbilityId::WUKONGS_COMMAND,
            Some(ticks.max(1)),
        );
        self.refresh_stats_of(caster);
    }

    pub(crate) fn on_damage_monkey_king(&mut self, felt: &[Landed]) {
        for blow in felt {
            if blow.amount <= 0 {
                continue;
            }
            let victim = blow.target;
            if self.is_mischief_active(victim) {
                self.end_mischief(victim);
            }
            if blow.source.is_some_and(|source| self.is_hero(source))
                && !self.is_tree_perched(victim)
                && self.carried_level(victim, AbilityId::TREE_DANCE) > 0
            {
                let cd = self.ab_ticks(victim, &MONKEY_KING_TREE_DANCE, "jump_damage_cooldown", 0);
                if let Some(book) = self.abilities.get_mut(victim)
                    && let Some(slot) = book
                        .slots
                        .iter_mut()
                        .find(|s| s.id == AbilityId::TREE_DANCE)
                {
                    slot.cooldown = slot.cooldown.max(cd);
                }
            }
        }
    }

    fn soldier_attack_nearest(&mut self, attack: SoldierAttack, candidates: &Candidates) {
        let owner = attack.owner;
        let Some(stats) = self.stats.get(owner).copied() else {
            return;
        };
        let Some(target) = self
            .near(owner, attack.pos, stats.attack_range, candidates)
            .filter(|&enemy| self.soldier_can_attack(attack, enemy, stats.attack_range))
            .min_by_key(|&enemy| {
                (
                    attack
                        .pos
                        .distance_squared(self.pos(enemy).unwrap_or(attack.pos)),
                    enemy,
                )
            })
        else {
            return;
        };
        let owner_jingu = self
            .modifiers
            .get(owner)
            .and_then(|mods| {
                mods.active().find_map(|held| match held.kind {
                    ModifierKind::StatMod {
                        effect: EffectId::JINGU_MASTERY_BUFF,
                        delta,
                        ..
                    } => Some(i32::from(delta.damage)),
                    _ => None,
                })
            })
            .unwrap_or(0);
        self.perform_instant_attack_with_effect(
            InstantAttackSpec {
                damage_override: Some(stats.damage - owner_jingu + attack.jingu_bonus),
                ..InstantAttackSpec::with_procs(owner, target)
            },
            HitEffect::WukongSoldier {
                at: attack.pos,
                spawned_at: attack.spawned_at,
            },
        );
    }

    fn soldier_can_attack(&self, attack: SoldierAttack, target: Entity, reach: Fixed) -> bool {
        let Some(at) = self.pos(target) else {
            return false;
        };
        let hull = self.hull.get(target).map_or(Fixed::ZERO, |hull| hull.bound);
        if !at.within(attack.pos, reach + hull)
            || !self.hostile_unseen(attack.owner, target)
            || !self.shows(attack.team, target)
            || self.attack_immune(target)
        {
            return false;
        }
        if let Some((center, radius)) = attack.arena {
            return self.is_hero(target) && at.within(center, rules::units(radius));
        }
        if self.structure(target) {
            return self
                .pos(attack.owner)
                .is_some_and(|pos| at.within(pos, reach + hull));
        }
        self.valid_area_enemy(attack.team, target, true)
    }

    pub(super) fn on_wukong_soldier_hit(
        &mut self,
        owner: Entity,
        spawned_at: Option<u32>,
        on: Entity,
    ) {
        let Some(spawned_at) = spawned_at else { return };
        let Some(index) = self
            .monkey_king
            .scepter_soldiers
            .iter()
            .position(|soldier| soldier.owner == owner && soldier.spawned_at == spawned_at)
        else {
            return;
        };
        let level = self.carried_level(owner, AbilityId::JINGU_MASTERY);
        if level == 0 {
            return;
        }
        let data = &MONKEY_KING_JINGU_MASTERY;
        let index_level = usize::from(level - 1);
        let is_jingu_target = self.is_hero(on) && !self.wears_illusion(on) && !self.broken(owner);
        let required = self.ab_int(owner, data, "required_hits", index_level) as u16;
        let until = self.tick + self.ab_ticks(owner, data, "counter_duration", index_level);
        let charges = self.ab_int(owner, data, "charges", index_level) as u16;
        let charged_until = self.tick + self.ab_ticks(owner, data, "max_duration", index_level);
        let soldier = &mut self.monkey_king.scepter_soldiers[index];
        if soldier.charges > 0 && soldier.charged_until > self.tick {
            soldier.charges -= 1;
        } else if is_jingu_target && stack_soldier_jingu(soldier, on, required, until, self.tick) {
            soldier.charges = charges;
            soldier.charged_until = charged_until;
        }
    }

    fn tick_mk_perches(&mut self) {
        if self.monkey_king.perches.is_empty() {
            return;
        }
        let perches = self.monkey_king.perches.clone();
        for p in perches {
            if !self.alive(p.unit) {
                self.unperch_unit(p.unit, false);
                continue;
            }
            let tree_stands = match p.rooted_index {
                Some(idx) => self.trees.rooted_stands(idx as usize),
                None => self.trees.planted().iter().any(|tree| tree.at == p.tree_at),
            };
            if !tree_stands {
                self.unperch_unit(p.unit, true);
            } else if self
                .pos(p.unit)
                .is_some_and(|cur| !cur.within(p.tree_at, rules::units(24)))
            {
                self.unperch_unit(p.unit, false);
            }
        }
    }

    pub(super) fn mk_leap_motion(&self, unit: Entity, push: Push) -> bool {
        self.monkey_king.leaps.iter().any(|leap| {
            leap.unit == unit
                && push.source == unit
                && push.inflictor == Inflictor::Ability(leap.ability)
        })
    }

    pub(super) fn finish_mk_leap(&mut self, unit: Entity, at: Vec2, interrupted: bool) {
        let Some(index) = self
            .monkey_king
            .leaps
            .iter()
            .position(|leap| leap.unit == unit)
        else {
            return;
        };
        let leap = self.monkey_king.leaps.remove(index);
        let mut perched = false;
        if !interrupted
            && let MkLeapKind::TreeDance {
                tree_at,
                rooted_index,
                level,
            } = leap.kind
        {
            self.start_tree_dance_cooldown(unit, level);
            perched = self.land_on_tree(unit, tree_at, rooted_index);
        }
        let landing = if perched {
            at
        } else {
            self.resolve_landing_for(unit, at).at
        };
        if let Some(transform) = self.transform.get_mut(unit) {
            transform.pos = landing;
        }
        if !interrupted && let MkLeapKind::PrimalSpring { level, channel_bp } = leap.kind {
            let victims = self.primal_spring_victims(unit, landing, level);
            self.impact_primal_spring(unit, victims, level, channel_bp);
        }
    }

    fn start_tree_dance_cooldown(&mut self, unit: Entity, level: u8) {
        let cooldown = self.ability_cooldown(unit, AbilityId::TREE_DANCE, level);
        if let Some(book) = self.abilities.get_mut(unit)
            && let Some(held) = book
                .slots
                .iter_mut()
                .find(|held| held.id == AbilityId::TREE_DANCE)
        {
            held.cooldown = held.cooldown.max(cooldown);
        }
    }

    fn land_on_tree(&mut self, unit: Entity, tree_at: Vec2, rooted_index: Option<u32>) -> bool {
        let stands = match rooted_index {
            Some(index) => self.trees.rooted_stands(index as usize),
            None => self.trees.planted().iter().any(|tree| tree.at == tree_at),
        };
        if !stands || self.monkey_king.perches.len() >= MAX_TREE_PERCHES {
            return false;
        }
        self.monkey_king.perches.push(TreePerch {
            unit,
            tree_at,
            rooted_index,
        });
        self.apply_ability_mod(
            unit,
            ModifierKind::StatMod {
                effect: EffectId::TREE_DANCE_PERCH,
                dispel: Dispel::No,
                delta: StatDelta::ZERO,
                flags: ModFlags::FLYING.and(ModFlags::FREE_PATHING),
                stackable: false,
            },
            Some(unit),
            AbilityId::TREE_DANCE,
            None,
        );
        self.refresh_stats_of(unit);
        true
    }

    fn tick_wukong_arenas(&mut self, attacks: &mut Vec<SoldierAttack>) {
        if self.monkey_king.arenas.is_empty() {
            return;
        }
        let mut arenas = std::mem::take(&mut self.monkey_king.arenas);
        let mut alive_arenas = Vec::with_capacity(arenas.len());
        for mut arena in arenas.drain(..) {
            let owner_inside = self.alive(arena.owner)
                && self
                    .pos(arena.owner)
                    .is_some_and(|p| p.within(arena.center, rules::units(arena.outer_radius)));
            if arena.ticks_left == 0 || !owner_inside {
                self.remove_modifiers_where(arena.owner, RemovalReason::Consumed, |h| {
                    h.kind.effect_id() == EffectId::WUKONGS_COMMAND_BUFF
                });
                self.refresh_stats_of(arena.owner);
                continue;
            }
            arena.ticks_left -= 1;
            let atk_cd = self
                .ab_ticks(
                    arena.owner,
                    &MONKEY_KING_WUKONGS_COMMAND,
                    "attack_speed",
                    usize::from(arena.level.saturating_sub(1)).min(2),
                )
                .clamp(1, u32::from(u16::MAX)) as u16;
            for soldier in &mut arena.soldiers {
                if soldier.attack_cd > 0 {
                    soldier.attack_cd -= 1;
                } else {
                    attacks.push(SoldierAttack {
                        owner: arena.owner,
                        team: arena.team,
                        pos: soldier.pos,
                        arena: Some((arena.center, arena.outer_radius)),
                        spawned_at: None,
                        jingu_bonus: 0,
                    });
                    soldier.attack_cd = atk_cd;
                }
            }
            alive_arenas.push(arena);
        }
        self.monkey_king.arenas = alive_arenas;
    }

    fn spawn_scepter_soldier(&mut self, owner: Entity, team: Team, pos: Vec2, dur: u16) {
        let count = self
            .monkey_king
            .scepter_soldiers
            .iter()
            .filter(|s| s.owner == owner)
            .count();
        if count >= MAX_SCEPTER_SOLDIERS_PER_OWNER
            && let Some(p) = self
                .monkey_king
                .scepter_soldiers
                .iter()
                .position(|s| s.owner == owner)
        {
            self.monkey_king.scepter_soldiers.remove(p);
        }
        if self.monkey_king.scepter_soldiers.len() >= MAX_SCEPTER_SOLDIERS {
            self.monkey_king.scepter_soldiers.remove(0);
        }
        self.monkey_king.scepter_soldiers.push(ScepterSoldier {
            owner,
            team,
            pos,
            ticks_left: dur,
            attack_cd: 0,
            spawned_at: self.tick,
            jingu: Vec::new(),
            charges: 0,
            charged_until: 0,
        });
    }

    fn advance_mk_scepter_timers(&mut self) {
        let scepter_owners: Vec<(Entity, Team, Vec2, usize)> = self
            .seats
            .iter()
            .filter_map(|s| {
                let e = s.unit?;
                if !self.alive(e) {
                    return None;
                }
                let lvl = self.carried_level(e, AbilityId::WUKONGS_COMMAND);
                if lvl == 0 || !self.has_scepter(e) {
                    return None;
                }
                Some((e, s.team, self.pos(e)?, usize::from(lvl - 1).min(2)))
            })
            .collect();
        self.monkey_king
            .scepter_timers
            .retain(|t| scepter_owners.iter().any(|(e, _, _, _)| *e == t.owner));
        for (owner, team, pos, idx) in scepter_owners {
            let interval = self
                .ab_ticks(
                    owner,
                    &MONKEY_KING_WUKONGS_COMMAND,
                    "scepter_spawn_interval",
                    idx,
                )
                .clamp(1, u32::from(u16::MAX)) as u16;
            let dur = self
                .ab_ticks(
                    owner,
                    &MONKEY_KING_WUKONGS_COMMAND,
                    "scepter_spawn_duration",
                    idx,
                )
                .clamp(1, u32::from(u16::MAX)) as u16;
            let spawn_now = if let Some(t) = self
                .monkey_king
                .scepter_timers
                .iter_mut()
                .find(|t| t.owner == owner)
            {
                if t.ticks_left <= 1 {
                    t.ticks_left = interval;
                    true
                } else {
                    t.ticks_left -= 1;
                    false
                }
            } else {
                if self.monkey_king.scepter_timers.len() < MAX_SCEPTER_TIMERS {
                    self.monkey_king.scepter_timers.push(ScepterTimer {
                        owner,
                        ticks_left: interval,
                    });
                }
                false
            };
            if spawn_now
                && !self.is_mischief_active(owner)
                && !self.is_tree_perched(owner)
                && !self
                    .stats
                    .get(owner)
                    .is_some_and(|stats| stats.hides || stats.out_of_world)
            {
                self.spawn_scepter_soldier(owner, team, pos, dur);
            }
        }
    }

    fn tick_mk_scepter_soldiers(&mut self, attacks: &mut Vec<SoldierAttack>) {
        self.advance_mk_scepter_timers();
        if self.monkey_king.scepter_soldiers.is_empty() {
            return;
        }
        let mut soldiers = std::mem::take(&mut self.monkey_king.scepter_soldiers);
        let mut alive_s = Vec::with_capacity(soldiers.len());
        for mut s in soldiers.drain(..) {
            if s.ticks_left == 0 || !self.alive(s.owner) {
                continue;
            }
            s.ticks_left -= 1;
            if s.attack_cd > 0 {
                s.attack_cd -= 1;
            } else {
                let atk_cd = self
                    .ab_ticks(s.owner, &MONKEY_KING_WUKONGS_COMMAND, "attack_speed", 0)
                    .clamp(1, u32::from(u16::MAX)) as u16;
                let jingu = self.carried_level(s.owner, AbilityId::JINGU_MASTERY);
                let bonus = if jingu > 0 && s.charges > 0 && s.charged_until > self.tick {
                    self.ab_int(
                        s.owner,
                        &MONKEY_KING_JINGU_MASTERY,
                        "bonus_damage",
                        usize::from(jingu - 1),
                    )
                } else {
                    0
                };
                attacks.push(SoldierAttack {
                    owner: s.owner,
                    team: s.team,
                    pos: s.pos,
                    arena: None,
                    spawned_at: Some(s.spawned_at),
                    jingu_bonus: bonus,
                });
                s.attack_cd = atk_cd;
            }
            alive_s.push(s);
        }
        self.monkey_king.scepter_soldiers = alive_s;
    }

    /// Per-tick pass for Monkey King (O(1) fast-path when no MK state or Scepter owner exists).
    pub(crate) fn tick_monkey_king(&mut self) {
        let has_scepter_wukong = self.seats.iter().any(|s| {
            s.unit.is_some_and(|e| {
                self.carried_level(e, AbilityId::WUKONGS_COMMAND) > 0 && self.has_scepter(e)
            })
        });
        if self.monkey_king.perches.is_empty()
            && self.monkey_king.leaps.is_empty()
            && self.monkey_king.arenas.is_empty()
            && self.monkey_king.scepter_soldiers.is_empty()
            && self.monkey_king.scepter_timers.is_empty()
            && !has_scepter_wukong
        {
            return;
        }
        self.tick_mk_perches();
        let pushes = &self.push;
        self.monkey_king.leaps.retain(|leap| {
            pushes.get(leap.unit).is_some_and(|push| {
                push.source == leap.unit && push.inflictor == Inflictor::Ability(leap.ability)
            })
        });
        let mut attacks = Vec::new();
        self.tick_wukong_arenas(&mut attacks);
        self.tick_mk_scepter_soldiers(&mut attacks);
        if !attacks.is_empty() {
            let candidates = self.candidates();
            for attack in attacks {
                self.soldier_attack_nearest(attack, &candidates);
            }
        }
    }
}

fn stack_soldier_jingu(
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
