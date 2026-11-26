//! Io (`npc_dota_hero_wisp`) abilities: Tether / Break Tether, Spirits / Spirits In /
//! Spirits Out, Overcharge, Relocate, and Equilibrium (Innate).

use bota_core::heroes::wisp::data::{WISP_OVERCHARGE, WISP_RELOCATE, WISP_SPIRITS, WISP_TETHER};
use bota_core::{
    Dispel as CoreDispel, ModFlags, ModifierKind, StatDelta, isqrt64, move_towards, per_tick, rules,
};
use bota_proto::{AbilityId, DamageKind, EffectId, Fixed, Inflictor, Target, UnitKind, Vec2};

use crate::engine::{Fnv, StateHash, state_hash};
use crate::game::{
    Candidates, Entity, InstantAttackSpec, Landed, Modifier, ModifierRuntime, RemovalReason, World,
};

/// Bounded DoS caps for Io runtime state.
pub const MAX_WISP_TETHERS: usize = 16;
pub const MAX_WISP_SPIRITS: usize = 16;
pub const MAX_WISP_RELOCATES: usize = bota_proto::game_limits::MAX_RELOCATE_WARNINGS;

const TETHER_BEAM_HALF_WIDTH: i64 = 80;
const TETHER_LATCH_STOP_DIST: i32 = 300;
const SPIRIT_CREEP_TOUCH_COOLDOWN: u32 = 15;
const MAX_SPIRIT_CREEP_TOUCHES: usize = 64;

/// Quarter-wave sine table in basis points (`0..=90` degrees -> `0..=10_000`).
const SIN_DEG_BP: [i32; 91] = [
    0, 175, 349, 523, 698, 872, 1045, 1219, 1392, 1564, 1736, 1908, 2079, 2250, 2419, 2588, 2756,
    2924, 3090, 3256, 3420, 3584, 3746, 3907, 4067, 4226, 4384, 4540, 4695, 4848, 5000, 5150, 5299,
    5446, 5592, 5736, 5878, 6018, 6157, 6293, 6428, 6561, 6691, 6820, 6947, 7071, 7193, 7314, 7431,
    7547, 7660, 7771, 7880, 7986, 8090, 8192, 8290, 8387, 8480, 8572, 8660, 8746, 8829, 8910, 8988,
    9063, 9135, 9205, 9272, 9336, 9397, 9455, 9511, 9563, 9613, 9659, 9703, 9744, 9781, 9816, 9848,
    9877, 9903, 9925, 9945, 9962, 9976, 9986, 9994, 9998, 10000,
];

fn cos_sin_bp(deg: i32) -> (i32, i32) {
    let d = deg.rem_euclid(360) as usize;
    let sin = match d {
        0..=90 => SIN_DEG_BP[d],
        91..=180 => SIN_DEG_BP[180 - d],
        181..=270 => -SIN_DEG_BP[d - 180],
        _ => -SIN_DEG_BP[360 - d],
    };
    let c = (d + 90) % 360;
    let cos = match c {
        0..=90 => SIN_DEG_BP[c],
        91..=180 => SIN_DEG_BP[180 - c],
        181..=270 => -SIN_DEG_BP[c - 180],
        _ => -SIN_DEG_BP[360 - c],
    };
    (cos, sin)
}

#[inline]
fn dist_units(a: Vec2, b: Vec2) -> i32 {
    (isqrt64(a.distance_squared(b)) >> Fixed::FRAC_BITS) as i32
}

fn point_to_segment_dist_sq(p: Vec2, a: Vec2, b: Vec2) -> i64 {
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

/// Active Tether link between `caster` (Io) and `ally`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TetherLink {
    pub caster: Entity,
    pub ally: Entity,
    pub level: u8,
    pub latching: bool,
    pub last_beam_dmg_tick: u32,
}

state_hash!(TetherLink {
    caster,
    ally,
    level,
    latching,
    last_beam_dmg_tick
});

/// Single orbiting Spirit particle.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpiritParticle {
    pub offset_mdeg: i32,
    pub creep_touches: Vec<SpiritTouch>,
}

state_hash!(SpiritParticle {
    offset_mdeg,
    creep_touches
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpiritTouch {
    pub victim: Entity,
    pub ready_at: u32,
}

state_hash!(SpiritTouch { victim, ready_at });

/// Active Spirits orbit group around `caster`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpiritOrbit {
    pub caster: Entity,
    pub level: u8,
    pub radius: Fixed,
    pub direction: i8,
    pub angle_mdeg: i32,
    pub remaining_ticks: u32,
    pub scepter_passive: bool,
    pub spawn_accum: u32,
    pub pending_spawns: u8,
    pub wisps: [Option<SpiritParticle>; 5],
}

state_hash!(SpiritOrbit {
    caster,
    level,
    radius,
    direction,
    angle_mdeg,
    remaining_ticks,
    scepter_passive,
    spawn_accum,
    pending_spawns,
    wisps
});

/// Active Relocate state (`phase = 0`: cast delay, `phase = 1`: awaiting automatic return).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RelocateState {
    pub caster: Entity,
    pub level: u8,
    pub origin: Vec2,
    pub dest: Vec2,
    pub phase: u8,
    pub ticks_left: u32,
}

state_hash!(RelocateState {
    caster,
    level,
    origin,
    dest,
    phase,
    ticks_left
});

/// Match-scoped Io runtime state. Contributes zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WispState {
    pub tethers: Vec<TetherLink>,
    pub spirits: Vec<SpiritOrbit>,
    pub relocates: Vec<RelocateState>,
    pub tether_attacking: bool,
}

impl StateHash for WispState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if self.tethers.is_empty()
            && self.spirits.is_empty()
            && self.relocates.is_empty()
            && !self.tether_attacking
        {
            return;
        }
        fnv.u8(0x9e);
        self.tethers.state_hash(fnv);
        self.spirits.state_hash(fnv);
        self.relocates.state_hash(fnv);
        self.tether_attacking.state_hash(fnv);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for WispState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        use crate::engine::Specimen;
        Self {
            tethers: Specimen::high(),
            spirits: Specimen::high(),
            relocates: Specimen::high(),
            tether_attacking: true,
        }
    }
}

fn tether_share(amount: Fixed, percent: i32) -> Fixed {
    Fixed {
        raw: (i64::from(amount.raw) * i64::from(percent) / 100).clamp(0, i64::from(i32::MAX))
            as i32,
    }
}

impl World {
    #[must_use]
    pub fn is_wisp_tethered(&self, caster: Entity) -> bool {
        self.wisp.tethers.iter().any(|t| t.caster == caster)
    }

    #[must_use]
    pub fn wisp_tether_ally(&self, caster: Entity) -> Option<Entity> {
        self.wisp
            .tethers
            .iter()
            .find(|t| t.caster == caster)
            .map(|t| t.ally)
    }

    #[must_use]
    pub fn wisp_spirits_radius(&self, caster: Entity) -> Option<i32> {
        self.wisp
            .spirits
            .iter()
            .find(|s| s.caster == caster)
            .map(|s| s.radius.to_int())
    }

    #[must_use]
    pub fn wisp_spirits_count(&self, caster: Entity) -> usize {
        self.wisp
            .spirits
            .iter()
            .find(|s| s.caster == caster)
            .map_or(0, |s| s.wisps.iter().filter(|w| w.is_some()).count())
    }

    pub(crate) fn wisp_spirits_offer_outward(&self, caster: Entity) -> bool {
        self.wisp
            .spirits
            .iter()
            .find(|orbit| orbit.caster == caster)
            .is_some_and(|orbit| {
                let level = usize::from(orbit.level.saturating_sub(1)).min(3);
                orbit.direction < 0
                    || (orbit.direction == 0
                        && orbit.radius <= self.ab_fixed(caster, &WISP_SPIRITS, "min_range", level))
            })
    }

    /// Q — Tether: latches onto a friendly hero or creep.
    pub(crate) fn cast_wisp_tether(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Target::Unit(id) = target else {
            return false;
        };
        let Some(ally) = self.of_wire(id) else {
            return false;
        };
        let valid_kind = self
            .kind
            .get(ally)
            .is_some_and(|&k| bota_core::kind_def(k).struck_by_area_spells);
        if ally == caster
            || !self.alive(caster)
            || !self.alive(ally)
            || !valid_kind
            || self.team.get(ally) != self.team.get(caster)
            || !self.can_see_of(caster, ally)
            || self.blocks_ally_targeting(ally)
        {
            return false;
        }
        let idx = level.min(3);
        let range = WISP_TETHER.cast_range.first().copied().unwrap_or(1600);
        if !self.within_reach(
            caster,
            ally,
            rules::units(self.reach_of(caster, range) + rules::CAST_RANGE_MOTION_BUFFER),
        ) {
            return false;
        }
        self.apply_wisp_tether(caster, ally, idx);
        true
    }

    fn apply_wisp_tether(&mut self, caster: Entity, ally: Entity, idx: usize) {
        self.break_wisp_tether(caster);
        if self.wisp.tethers.len() >= MAX_WISP_TETHERS {
            self.break_wisp_tether(self.wisp.tethers[0].caster);
        }
        let ms_bonus = self.ab_int(caster, &WISP_TETHER, "movespeed", idx) as i16;
        let latch_dist = self.ab_int(caster, &WISP_TETHER, "latch_distance", idx);
        let latching = match (self.pos(caster), self.pos(ally)) {
            (Some(a), Some(b)) => dist_units(a, b) > latch_dist,
            _ => false,
        };
        self.put_modifier(
            caster,
            Modifier {
                runtime: Some(ModifierRuntime::TetherRestoration(Fixed::ZERO)),
                ..Modifier::new(
                    ModifierKind::StatMod {
                        effect: EffectId::WISP_TETHER,
                        dispel: CoreDispel::No,
                        delta: StatDelta {
                            move_speed_pct: ms_bonus,
                            ..StatDelta::ZERO
                        },
                        flags: ModFlags::NONE,
                        stackable: false,
                    },
                    Some(caster),
                    Some(Inflictor::Ability(AbilityId::WISP_TETHER)),
                    None,
                )
            },
        );
        self.apply_ability_mod(
            ally,
            ModifierKind::StatMod {
                effect: EffectId::WISP_TETHER_HASTE,
                dispel: CoreDispel::No,
                delta: StatDelta {
                    move_speed_pct: ms_bonus,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
                stackable: false,
            },
            Some(caster),
            AbilityId::WISP_TETHER,
            None,
        );
        self.wisp.tethers.push(TetherLink {
            caster,
            ally,
            level: (idx + 1) as u8,
            latching,
            last_beam_dmg_tick: 0,
        });
        if let Some(pool) = self.mana.get_mut(caster) {
            pool.tether_restoration = Some(Fixed::ZERO);
        }
        self.mirror_overcharge_to_ally(caster, ally);
        self.refresh_stats_of(caster);
        self.refresh_stats_of(ally);
    }

    /// Break Tether sub-ability.
    pub(crate) fn cast_wisp_tether_break(&mut self, caster: Entity) -> bool {
        if !self.is_wisp_tethered(caster) {
            return false;
        }
        self.break_wisp_tether(caster);
        true
    }

    pub(crate) fn break_wisp_tether(&mut self, caster: Entity) {
        let Some(pos) = self.wisp.tethers.iter().position(|t| t.caster == caster) else {
            return;
        };
        let link = self.wisp.tethers.remove(pos);
        if let Some(pool) = self.mana.get_mut(caster) {
            pool.tether_restoration = None;
        }
        self.remove_modifiers_where(caster, RemovalReason::Teardown, |h| {
            h.kind.effect_id() == EffectId::WISP_TETHER
        });
        if self.entities.contains(link.ally) {
            self.remove_modifiers_where(link.ally, RemovalReason::Teardown, |h| {
                h.source == Some(caster)
                    && matches!(
                        h.kind.effect_id(),
                        EffectId::WISP_TETHER_HASTE | EffectId::WISP_OVERCHARGE
                    )
            });
            self.refresh_stats_of(link.ally);
        }
        if self.entities.contains(caster) {
            self.refresh_stats_of(caster);
        }
    }

    fn mirror_overcharge_to_ally(&mut self, caster: Entity, ally: Entity) {
        let existing = self.modifiers.get(caster).and_then(|m| {
            m.active()
                .find(|h| h.kind.effect_id() == EffectId::WISP_OVERCHARGE)
                .cloned()
        });
        if let Some(oc) = existing {
            self.put_modifier(
                ally,
                Modifier {
                    source: Some(caster),
                    ..oc
                },
            );
            self.refresh_stats_of(ally);
        }
    }

    /// Spirits summons a timed wave, or detonates the current passive orbit with Scepter.
    pub(crate) fn cast_wisp_spirits(&mut self, caster: Entity, level: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let index = level.min(3);
        let passive = self.ab_int(caster, &WISP_SPIRITS, "scepter_slow_pct", index) > 0;
        if let Some(pos) = self.wisp.spirits.iter().position(|s| s.caster == caster) {
            let mut orbit = self.wisp.spirits.remove(pos);
            let wisps = std::mem::take(&mut orbit.wisps);
            self.explode_all_spirits(&orbit, &wisps);
            if passive {
                orbit.spawn_accum = 0;
                orbit.pending_spawns = 0;
                orbit.scepter_passive = true;
                self.wisp.spirits.push(orbit);
            }
        } else if passive {
            self.ensure_scepter_spirit_orbit(caster, (index + 1) as u8);
        }
        if !passive {
            self.start_timed_spirits(caster, index);
        }
        true
    }

    fn start_timed_spirits(&mut self, caster: Entity, index: usize) {
        let data = &WISP_SPIRITS;
        let radius = self.ab_fixed(caster, data, "default_radius", index);
        let duration = self.ab_ticks(caster, data, "spirit_duration", index).max(1);
        let count = self
            .ab_int(caster, data, "spirit_amount", index)
            .clamp(1, 5) as u8;
        let first = SpiritParticle {
            offset_mdeg: 0,
            creep_touches: Vec::new(),
        };
        let wisps = [Some(first), None, None, None, None];
        if self.wisp.spirits.len() >= MAX_WISP_SPIRITS {
            let old = self.wisp.spirits.remove(0);
            self.remove_modifiers_where(old.caster, RemovalReason::Teardown, |held| {
                held.kind.effect_id() == EffectId::WISP_SPIRITS
            });
        }
        self.wisp.spirits.push(SpiritOrbit {
            caster,
            level: (index + 1) as u8,
            radius,
            direction: 0,
            angle_mdeg: 0,
            remaining_ticks: duration,
            scepter_passive: false,
            spawn_accum: 0,
            pending_spawns: count - 1,
            wisps,
        });
        self.apply_ability_mod(
            caster,
            ModifierKind::StatMod {
                effect: EffectId::WISP_SPIRITS,
                dispel: CoreDispel::No,
                delta: StatDelta::ZERO,
                flags: ModFlags::NONE,
                stackable: false,
            },
            Some(caster),
            AbilityId::WISP_SPIRITS,
            Some(duration),
        );
    }

    pub(crate) fn toggle_wisp_spirits_in(&mut self, caster: Entity) -> bool {
        let Some(orbit) = self.wisp.spirits.iter_mut().find(|s| s.caster == caster) else {
            return false;
        };
        orbit.direction = if orbit.direction == -1 { 0 } else { -1 };
        true
    }

    pub(crate) fn toggle_wisp_spirits_out(&mut self, caster: Entity) -> bool {
        let Some(orbit) = self.wisp.spirits.iter_mut().find(|s| s.caster == caster) else {
            return false;
        };
        orbit.direction = if orbit.direction == 1 { 0 } else { 1 };
        true
    }

    fn spirit_world_pos(center: Vec2, radius: Fixed, angle_mdeg: i32, offset_mdeg: i32) -> Vec2 {
        let (cos_bp, sin_bp) = cos_sin_bp((angle_mdeg + offset_mdeg) / 1000);
        let r_raw = i64::from(radius.raw);
        Vec2 {
            x: center.x
                + Fixed {
                    raw: (r_raw * i64::from(cos_bp) / 10_000) as i32,
                },
            y: center.y
                + Fixed {
                    raw: (r_raw * i64::from(sin_bp) / 10_000) as i32,
                },
        }
    }

    fn explode_spirit_at(
        &mut self,
        caster: Entity,
        level_idx: usize,
        pos: Vec2,
        candidates: &Candidates,
    ) {
        let data = &WISP_SPIRITS;
        let explode_r = self.ab_int(caster, data, "explode_radius", level_idx);
        let hero_dmg = self.ab_int(caster, data, "hero_damage", level_idx);
        let slow_pct = self.ab_int(caster, data, "scepter_slow_pct", level_idx) as i16;
        let slow_dur = self.ab_ticks(caster, data, "scepter_slow_duration", level_idx);
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);
        for enemy in self.wisp_enemies_near(
            caster,
            pos,
            self.widened_of(caster, explode_r),
            candidates,
            true,
        ) {
            self.push_spell_hit(
                Some(caster),
                AbilityId::WISP_SPIRITS,
                enemy,
                hero_dmg,
                DamageKind::Magical,
                amp,
            );
            if slow_pct > 0 && slow_dur > 0 && self.kind.get(enemy) == Some(&UnitKind::Hero) {
                self.apply_ability_mod(
                    enemy,
                    ModifierKind::StatMod {
                        effect: EffectId::WISP_SPIRITS_SLOW,
                        dispel: CoreDispel::Basic,
                        delta: StatDelta {
                            move_speed_pct: -slow_pct,
                            ..StatDelta::ZERO
                        },
                        flags: ModFlags::NONE,
                        stackable: false,
                    },
                    Some(caster),
                    AbilityId::WISP_SPIRITS,
                    Some(slow_dur),
                );
                self.refresh_stats_of(enemy);
            }
        }
    }

    fn explode_all_spirits(&mut self, orbit: &SpiritOrbit, wisps: &[Option<SpiritParticle>; 5]) {
        let Some(center) = self.pos(orbit.caster) else {
            return;
        };
        let candidates = self.candidates();
        let level = usize::from(orbit.level.saturating_sub(1)).min(3);
        for spirit in wisps.iter().flatten() {
            let pos =
                Self::spirit_world_pos(center, orbit.radius, orbit.angle_mdeg, spirit.offset_mdeg);
            self.explode_spirit_at(orbit.caster, level, pos, &candidates);
        }
    }

    fn wisp_enemies_near(
        &self,
        caster: Entity,
        center: Vec2,
        reach: Fixed,
        candidates: &Candidates,
        widen_by_hull: bool,
    ) -> Vec<Entity> {
        let Some(&side) = self.team.get(caster) else {
            return Vec::new();
        };
        let mut enemies: Vec<_> = self
            .near(caster, center, reach, candidates)
            .filter(|&enemy| self.valid_area_enemy(side, enemy, true))
            .filter(|&enemy| {
                let hull = if widen_by_hull {
                    self.hull.get(enemy).map_or(Fixed::ZERO, |hull| hull.bound)
                } else {
                    Fixed::ZERO
                };
                self.pos(enemy)
                    .is_some_and(|pos| pos.within(center, reach + hull))
            })
            .collect();
        enemies.sort_unstable();
        enemies
    }

    /// E — Overcharge: attack speed, spell amp, and % max-HP regen on Io and tethered ally.
    pub(crate) fn cast_wisp_overcharge(&mut self, caster: Entity, level: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let idx = level.min(3);
        let data = &WISP_OVERCHARGE;
        let dur = self.ab_ticks(caster, data, "duration", idx);
        let bonus_as = self.ab_int(caster, data, "bonus_attack_speed", idx) as i16;
        let bonus_amp = self.ab_int(caster, data, "bonus_spell_amp", idx) as i16;
        let hp_regen_milli_pct = self.ab_val(caster, data, "hp_regen", idx).0;
        let flags = if self.ab_int(caster, data, "unslowable", idx) > 0 {
            ModFlags::UNSLOWABLE
        } else {
            ModFlags::NONE
        };
        self.put_modifier(
            caster,
            Modifier {
                runtime: Some(ModifierRuntime::OverchargeRegen(hp_regen_milli_pct)),
                ..Modifier::new(
                    ModifierKind::StatMod {
                        effect: EffectId::WISP_OVERCHARGE,
                        dispel: CoreDispel::No,
                        delta: StatDelta {
                            attack_speed: bonus_as,
                            spell_amp_pct: bonus_amp,
                            ..StatDelta::ZERO
                        },
                        flags,
                        stackable: false,
                    },
                    Some(caster),
                    Some(Inflictor::Ability(AbilityId::WISP_OVERCHARGE)),
                    Some(dur),
                )
            },
        );
        self.refresh_stats_of(caster);
        if let Some(ally) = self.wisp_tether_ally(caster) {
            self.mirror_overcharge_to_ally(caster, ally);
        }
        true
    }

    /// R — Relocate: global delayed teleport for Io and tethered allied hero with auto-return.
    pub(crate) fn cast_wisp_relocate(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some(origin) = self.pos(caster).filter(|_| self.can_teleport(caster)) else {
            return false;
        };
        let dest = if bota_core::relocate_fountain_target(
            AbilityId::WISP_RELOCATE,
            &target,
            crate::game::wire_id(caster),
        ) {
            let Some(side) = self.team.get(caster).copied() else {
                return false;
            };
            bota_core::fountain_landing_aim(self.map, side)
        } else if let Target::Pos(pos) = target {
            pos
        } else {
            return false;
        };
        let Some(dest) = self.teleport_landing(caster, dest) else {
            return false;
        };
        let idx = level.min(2);
        let delay = self
            .ab_ticks(caster, &WISP_RELOCATE, "cast_delay", idx)
            .max(1);
        self.wisp.relocates.retain(|r| r.caster != caster);
        if self.wisp.relocates.len() >= MAX_WISP_RELOCATES {
            self.wisp.relocates.remove(0);
        }
        self.wisp.relocates.push(RelocateState {
            caster,
            level: (idx + 1) as u8,
            origin,
            dest,
            phase: 0,
            ticks_left: delay,
        });
        true
    }

    /// L25L talent (`special_bonus_unique_wisp_4`): Io attacks tethered ally's target at 50% dmg.
    pub(crate) fn on_attack_landed_wisp(&mut self, attacker: Entity, target: Entity) {
        if self.wisp.tether_attacking
            || self.wisp.tethers.is_empty()
            || !self.alive(attacker)
            || !self.alive(target)
            || self.kind.get(attacker) != Some(&UnitKind::Hero)
        {
            return;
        }
        let linked: Vec<(Entity, usize)> = self
            .wisp
            .tethers
            .iter()
            .filter(|t| t.ally == attacker)
            .map(|t| (t.caster, usize::from(t.level.saturating_sub(1)).min(3)))
            .collect();
        if linked.is_empty() {
            return;
        }
        self.wisp.tether_attacking = true;
        for (caster, lvl_idx) in linked {
            if !self.alive(caster) || self.wears_illusion(caster) {
                continue;
            }
            let pct = self.ab_int(caster, &WISP_TETHER, "tether_attack_damage_pct", lvl_idx);
            if pct > 0 {
                self.perform_instant_attack(InstantAttackSpec {
                    damage_scale_bp: (pct as u16).saturating_mul(100),
                    ..InstantAttackSpec::with_procs(caster, target)
                });
            }
        }
        self.wisp.tether_attacking = false;
    }

    pub(crate) fn apply_wisp_tether_speed_match(&mut self) {
        for link in &self.wisp.tethers {
            if let (Some(ally_ms), Some(caster_st)) = (
                self.stats.get(link.ally).map(|s| s.move_speed),
                self.stats.get_mut(link.caster),
            ) && ally_ms > caster_st.move_speed
            {
                caster_st.move_speed = ally_ms;
            }
        }
    }

    pub(crate) fn tick_wisp(&mut self) {
        self.ensure_scepter_spirits();
        if !self.wisp.tethers.is_empty() || !self.wisp.spirits.is_empty() {
            let candidates = self.candidates();
            self.tick_wisp_tethers(&candidates);
            self.tick_wisp_spirits(&candidates);
        }
        self.tick_wisp_relocates();
    }

    fn tick_wisp_tethers(&mut self, candidates: &Candidates) {
        for index in (0..self.wisp.tethers.len()).rev() {
            let mut link = self.wisp.tethers[index];
            if self.step_tether_link_motion(&mut link) {
                self.transfer_tether_restoration(link);
                self.apply_tether_beam_collision(&mut link, candidates);
                self.wisp.tethers[index] = link;
            } else {
                self.break_wisp_tether(link.caster);
            }
        }
    }

    fn step_tether_link_motion(&mut self, link: &mut TetherLink) -> bool {
        if !self.alive(link.caster)
            || !self.alive(link.ally)
            || self.team.get(link.caster) != self.team.get(link.ally)
        {
            return false;
        }
        let (Some(c_pos), Some(a_pos)) = (self.pos(link.caster), self.pos(link.ally)) else {
            return false;
        };
        let lvl_idx = usize::from(link.level.saturating_sub(1)).min(3);
        if link.latching {
            if dist_units(c_pos, a_pos) <= TETHER_LATCH_STOP_DIST {
                link.latching = false;
            } else {
                let speed =
                    Fixed::from_int(self.ab_int(link.caster, &WISP_TETHER, "latch_speed", lvl_idx));
                let step_pos = move_towards(c_pos, a_pos, per_tick(speed));
                let landed = self.resolve_landing_for(link.caster, step_pos).at;
                if let Some(t) = self.transform.get_mut(link.caster) {
                    t.pos = landed;
                }
                if step_pos == a_pos || dist_units(landed, a_pos) <= TETHER_LATCH_STOP_DIST {
                    link.latching = false;
                }
            }
            return true;
        }
        let break_r = self.ab_aoe(link.caster, &WISP_TETHER, "radius", lvl_idx);
        dist_units(c_pos, a_pos) <= break_r
    }

    fn transfer_tether_restoration(&mut self, link: TetherLink) {
        let level = usize::from(link.level.saturating_sub(1)).min(3);
        let health = self
            .modifiers
            .get_mut(link.caster)
            .and_then(|mods| {
                mods.0.iter_mut().find_map(|held| match &mut held.runtime {
                    Some(ModifierRuntime::TetherRestoration(amount)) => {
                        Some(std::mem::take(amount))
                    }
                    _ => None,
                })
            })
            .unwrap_or(Fixed::ZERO);
        let mana = self
            .mana
            .get_mut(link.caster)
            .and_then(|pool| pool.tether_restoration.as_mut().map(std::mem::take))
            .unwrap_or(Fixed::ZERO);
        let mana_percent = self.ab_int(link.caster, &WISP_TETHER, "tether_mana_amp", level);
        let mut mana_gained = Fixed::ZERO;
        if mana > Fixed::ZERO
            && let (Some(stats), Some(pool)) =
                (self.stats.get(link.ally), self.mana.get_mut(link.ally))
        {
            mana_gained =
                pool.restore_without_tether(tether_share(mana, mana_percent), stats.max_mana);
        }
        let mut healed = Fixed::ZERO;
        if health > Fixed::ZERO {
            let percent = self.ab_int(link.caster, &WISP_TETHER, "tether_heal_amp", level);
            let amount = super::restoration::outgoing_heal(
                Some(link.caster),
                link.ally,
                tether_share(health, percent),
                &self.stats,
            );
            healed = super::restoration::heal_no_tether(
                link.ally,
                amount,
                &self.stats,
                &mut self.health,
                &mut self.modifiers,
            );
        }
        self.tell_healed(
            (link.caster, Inflictor::Ability(AbilityId::WISP_TETHER)),
            link.ally,
            healed.to_int(),
            mana_gained.to_int(),
        );
    }

    fn apply_tether_beam_collision(&mut self, link: &mut TetherLink, candidates: &Candidates) {
        let (Some(start), Some(end)) = (self.pos(link.caster), self.pos(link.ally)) else {
            return;
        };
        let middle = start + (end - start) * Fixed::from_ratio(1, 2);
        let reach = Fixed::from_int(dist_units(start, end) / 2 + TETHER_BEAM_HALF_WIDTH as i32 + 2);
        let enemies = self.wisp_enemies_near(link.caster, middle, reach, candidates, false);
        let level = usize::from(link.level.saturating_sub(1)).min(3);
        let slow = self.ab_int(link.caster, &WISP_TETHER, "slow", level) as i16;
        let slow_ticks = self
            .ab_ticks(link.caster, &WISP_TETHER, "slow_duration", level)
            .max(1);
        let dps = self.ab_int(link.caster, &WISP_TETHER, "damage", level);
        let rate = self
            .ab_ticks(link.caster, &WISP_TETHER, "tick_rate", level)
            .max(1);
        let beat = if self.tick.saturating_sub(link.last_beam_dmg_tick) >= rate {
            (i64::from(dps) * i64::from(rate) / i64::from(rules::TICKS_PER_SECOND)) as i32
        } else {
            0
        };
        let amp = self.outgoing_spell_amp_bp(Some(link.caster), DamageKind::Magical);
        for enemy in enemies {
            if !self.pos(enemy).is_some_and(|pos| {
                point_to_segment_dist_sq(pos, start, end) <= TETHER_BEAM_HALF_WIDTH.pow(2)
            }) {
                continue;
            }
            self.slow_tether_beam_enemy(link.caster, enemy, slow, slow_ticks);
            if beat > 0 {
                link.last_beam_dmg_tick = self.tick;
                self.push_spell_hit(
                    Some(link.caster),
                    AbilityId::WISP_TETHER,
                    enemy,
                    beat,
                    DamageKind::Magical,
                    amp,
                );
            }
        }
    }

    fn slow_tether_beam_enemy(&mut self, caster: Entity, enemy: Entity, slow: i16, duration: u32) {
        self.apply_ability_mod(
            enemy,
            ModifierKind::StatMod {
                effect: EffectId::WISP_TETHER_SLOW,
                dispel: CoreDispel::Basic,
                delta: StatDelta {
                    move_speed_pct: -slow,
                    attack_speed: -slow,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
                stackable: false,
            },
            Some(caster),
            AbilityId::WISP_TETHER,
            Some(duration),
        );
        self.refresh_stats_of(enemy);
    }

    pub(crate) fn on_damage_wisp(&mut self, blows: &[Landed]) {
        for blow in blows {
            if blow.amount <= 0
                || blow.removal
                || blow.inflictor != Some(Inflictor::Ability(AbilityId::WISP_TETHER))
            {
                continue;
            }
            let Some(caster) = blow.source.filter(|&caster| self.alive(caster)) else {
                continue;
            };
            let level = usize::from(
                self.carried_level(caster, AbilityId::WISP_TETHER)
                    .saturating_sub(1),
            )
            .min(3);
            let percent = self.ab_int(caster, &WISP_TETHER, "damage_to_heal", level);
            let amount = tether_share(Fixed::from_int(blow.amount), percent);
            self.heal_from_ability(caster, caster, AbilityId::WISP_TETHER, amount);
        }
    }

    fn ensure_scepter_spirits(&mut self) {
        let heroes: Vec<Entity> = self.seats.iter().filter_map(|seat| seat.unit).collect();
        for hero in heroes {
            let level = self.carried_level(hero, AbilityId::WISP_SPIRITS);
            if level > 0
                && self.alive(hero)
                && !self.wisp.spirits.iter().any(|orbit| orbit.caster == hero)
                && self.ab_int(
                    hero,
                    &WISP_SPIRITS,
                    "scepter_slow_pct",
                    usize::from(level - 1).min(3),
                ) > 0
            {
                self.ensure_scepter_spirit_orbit(hero, level);
            }
        }
    }

    fn ensure_scepter_spirit_orbit(&mut self, caster: Entity, level: u8) {
        if self.wisp.spirits.len() >= MAX_WISP_SPIRITS {
            return;
        }
        let radius = self.ab_fixed(
            caster,
            &WISP_SPIRITS,
            "default_radius",
            usize::from(level - 1).min(3),
        );
        self.wisp.spirits.push(SpiritOrbit {
            caster,
            level,
            radius,
            direction: 0,
            angle_mdeg: 0,
            remaining_ticks: 0,
            scepter_passive: true,
            spawn_accum: 0,
            pending_spawns: 0,
            wisps: Default::default(),
        });
    }

    fn tick_wisp_spirits(&mut self, candidates: &Candidates) {
        let mut orbits = std::mem::take(&mut self.wisp.spirits);
        orbits.retain_mut(|orbit| self.step_spirit_orbit(orbit, candidates));
        self.wisp.spirits = orbits;
    }

    fn step_spirit_orbit(&mut self, orbit: &mut SpiritOrbit, candidates: &Candidates) -> bool {
        let Some(center) = self.pos(orbit.caster).filter(|_| self.alive(orbit.caster)) else {
            return false;
        };
        orbit.level = self.carried_level(orbit.caster, AbilityId::WISP_SPIRITS);
        if orbit.level == 0 {
            return false;
        }
        let index = usize::from(orbit.level - 1).min(3);
        let passive = self.ab_int(orbit.caster, &WISP_SPIRITS, "scepter_slow_pct", index) > 0;
        if passive && !orbit.scepter_passive {
            orbit.pending_spawns = 0;
            orbit.spawn_accum = 0;
        }
        orbit.scepter_passive = passive;
        if !passive && orbit.remaining_ticks == 0 {
            return false;
        }
        self.advance_spirit_spawns_and_radius(orbit, index);
        orbit.remaining_ticks = orbit.remaining_ticks.saturating_sub(1);
        let expired = !passive && orbit.remaining_ticks == 0;
        for spirit in &mut orbit.wisps {
            let Some(particle) = spirit.as_mut() else {
                continue;
            };
            let pos = Self::spirit_world_pos(
                center,
                orbit.radius,
                orbit.angle_mdeg,
                particle.offset_mdeg,
            );
            if expired || self.spirit_touches_hero(orbit.caster, index, pos, candidates) {
                self.explode_spirit_at(orbit.caster, index, pos, candidates);
                *spirit = None;
            } else {
                self.spirit_hits_creeps(orbit.caster, index, pos, particle, candidates);
            }
        }
        passive
            || (!expired && (orbit.pending_spawns > 0 || orbit.wisps.iter().any(Option::is_some)))
    }

    fn spirit_touches_hero(
        &self,
        caster: Entity,
        level: usize,
        pos: Vec2,
        candidates: &Candidates,
    ) -> bool {
        let radius = self.ab_fixed(caster, &WISP_SPIRITS, "hero_hit_radius", level);
        self.wisp_enemies_near(caster, pos, radius, candidates, false)
            .into_iter()
            .any(|enemy| self.kind.get(enemy) == Some(&UnitKind::Hero))
    }

    fn spirit_hits_creeps(
        &mut self,
        caster: Entity,
        level: usize,
        pos: Vec2,
        particle: &mut SpiritParticle,
        candidates: &Candidates,
    ) {
        let radius = self.ab_int(caster, &WISP_SPIRITS, "hit_radius", level);
        let damage = self.ab_int(caster, &WISP_SPIRITS, "creep_damage", level);
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);
        particle
            .creep_touches
            .retain(|touch| touch.ready_at > self.tick);
        for enemy in self.wisp_enemies_near(
            caster,
            pos,
            self.widened_of(caster, radius),
            candidates,
            true,
        ) {
            if self.kind.get(enemy) == Some(&UnitKind::Hero)
                || particle
                    .creep_touches
                    .iter()
                    .any(|touch| touch.victim == enemy)
                || particle.creep_touches.len() >= MAX_SPIRIT_CREEP_TOUCHES
            {
                continue;
            }
            particle.creep_touches.push(SpiritTouch {
                victim: enemy,
                ready_at: self.tick.saturating_add(SPIRIT_CREEP_TOUCH_COOLDOWN),
            });
            self.push_spell_hit(
                Some(caster),
                AbilityId::WISP_SPIRITS,
                enemy,
                damage,
                DamageKind::Magical,
                amp,
            );
        }
    }

    fn advance_spirit_spawns_and_radius(&self, orbit: &mut SpiritOrbit, idx: usize) {
        let data = &WISP_SPIRITS;
        if orbit.pending_spawns > 0 {
            orbit.spawn_accum += 1;
            if orbit.spawn_accum >= 6 {
                orbit.spawn_accum = 0;
                if let Some(i) = orbit.wisps.iter().position(|w| w.is_none()) {
                    orbit.wisps[i] = Some(SpiritParticle {
                        offset_mdeg: (i as i32) * 72_000,
                        creep_touches: Vec::new(),
                    });
                    orbit.pending_spawns -= 1;
                }
            }
        } else if orbit.scepter_passive && orbit.wisps.iter().any(|w| w.is_none()) {
            let spawn_ticks = self
                .ab_ticks(orbit.caster, data, "spirit_spawn_time", idx)
                .max(1);
            orbit.spawn_accum += 1;
            if orbit.spawn_accum >= spawn_ticks {
                orbit.spawn_accum = 0;
                if let Some(i) = orbit.wisps.iter().position(|w| w.is_none()) {
                    orbit.wisps[i] = Some(SpiritParticle {
                        offset_mdeg: (i as i32) * 72_000,
                        creep_touches: Vec::new(),
                    });
                }
            }
        }
        let rev = self
            .ab_ticks(orbit.caster, data, "revolution_time", idx)
            .max(1);
        orbit.angle_mdeg =
            (orbit.angle_mdeg + (360_000i64 / i64::from(rev)) as i32).rem_euclid(360_000);
        if orbit.direction != 0 {
            let min_r = self.ab_fixed(orbit.caster, data, "min_range", idx);
            let max_r = Fixed::from_int(self.ab_aoe(orbit.caster, data, "max_range", idx));
            let rate = per_tick(Fixed::from_int(self.ab_int(
                orbit.caster,
                data,
                "spirit_movement_rate",
                idx,
            )));
            if orbit.direction < 0 {
                orbit.radius = (orbit.radius - rate).max(min_r);
                if orbit.radius <= min_r {
                    orbit.direction = 0;
                }
            } else {
                orbit.radius = (orbit.radius + rate).min(max_r);
                if orbit.radius >= max_r {
                    orbit.direction = 0;
                }
            }
        }
    }

    fn tick_wisp_relocates(&mut self) {
        let mut relocates = std::mem::take(&mut self.wisp.relocates);
        relocates.retain_mut(|relocate| self.step_wisp_relocate(relocate));
        self.wisp.relocates = relocates;
    }

    fn step_wisp_relocate(&mut self, relocate: &mut RelocateState) -> bool {
        let caster = relocate.caster;
        if !self.alive(caster)
            || (relocate.phase == 0
                && (!self.can_teleport(caster)
                    || self.held(caster)
                    || self.hexed(caster)
                    || self.silenced(caster)))
        {
            return false;
        }
        if relocate.ticks_left > 1 {
            relocate.ticks_left -= 1;
            return true;
        }
        if relocate.phase != 0 {
            self.wisp_teleport_pair(caster, relocate.origin);
            return false;
        }
        let Some(origin) = self.pos(caster) else {
            return false;
        };
        if !self.wisp_teleport_pair(caster, relocate.dest) {
            return false;
        }
        relocate.origin = origin;
        relocate.phase = 1;
        let level = usize::from(relocate.level.saturating_sub(1)).min(2);
        let duration = self
            .ab_ticks(caster, &WISP_RELOCATE, "return_time", level)
            .max(1);
        relocate.ticks_left = duration;
        self.apply_ability_mod(
            caster,
            ModifierKind::StatMod {
                effect: EffectId::WISP_RELOCATE_RETURN,
                dispel: CoreDispel::No,
                delta: StatDelta::ZERO,
                flags: ModFlags::NONE,
                stackable: false,
            },
            Some(caster),
            AbilityId::WISP_RELOCATE,
            Some(duration),
        );
        true
    }

    fn wisp_teleport_pair(&mut self, caster: Entity, destination: Vec2) -> bool {
        if self.in_duel(caster) {
            return false;
        }
        let Some(landing) = self.teleport_landing(caster, destination) else {
            return false;
        };
        self.land_teleport(caster, landing);
        if let Some(ally) = self.wisp_tether_ally(caster)
            && self.can_relocate_tethered_ally(caster, ally)
            && let Some(landing) = self.teleport_landing(ally, destination)
        {
            self.land_teleport(ally, landing);
        }
        true
    }

    fn can_relocate_tethered_ally(&self, caster: Entity, ally: Entity) -> bool {
        self.alive(ally)
            && self.team.get(ally) == self.team.get(caster)
            && !self.in_duel(ally)
            && !self.is_swallowed(ally)
            && !self.is_infesting(ally)
            && self
                .kind
                .get(ally)
                .is_some_and(|&k| bota_core::kind_def(k).struck_by_area_spells)
    }

    pub(crate) fn relocate_warnings(&self) -> Vec<bota_proto::RelocateWarning> {
        self.wisp
            .relocates
            .iter()
            .filter(|r| r.phase == 0)
            .map(|r| bota_proto::RelocateWarning {
                destination: r.dest,
                ticks_left: r.ticks_left,
            })
            .collect()
    }

    pub(crate) fn teardown_wisp(&mut self, entity: Entity, _full: bool) {
        self.break_wisp_tether(entity);
        let linked_casters: Vec<Entity> = self
            .wisp
            .tethers
            .iter()
            .filter(|t| t.ally == entity)
            .map(|t| t.caster)
            .collect();
        for c in linked_casters {
            self.break_wisp_tether(c);
        }
        self.wisp.spirits.retain(|s| s.caster != entity);
        self.wisp.relocates.retain(|r| r.caster != entity);
    }
}
