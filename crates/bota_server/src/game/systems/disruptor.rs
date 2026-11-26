//! Disruptor (`npc_dota_hero_disruptor`) abilities:
//! Thunder Strike, Glimpse, Kinetic Field, Kinetic Fence (Shard),
//! Electromagnetic Repulsion (innate), and Static Storm.

use bota_core::heroes::disruptor::data::{
    DISRUPTOR_ELECTROMAGNETIC_REPULSION, DISRUPTOR_GLIMPSE, DISRUPTOR_KINETIC_FENCE,
    DISRUPTOR_KINETIC_FIELD, DISRUPTOR_STATIC_STORM, DISRUPTOR_THUNDER_STRIKE,
};
use bota_core::{
    Dispel as CoreDispel, ModFlags, ModifierKind as Mk, StatDelta, clamp_to_map, isqrt64,
    point_along, rules, segment_distance_squared,
};
use bota_proto::{AbilityId as Ab, DamageKind as Dk, EffectId as Ef, Fixed, Target, Team, Vec2};

use crate::engine::{Entity, Fnv, StateHash, state_hash};
use crate::game::{CooldownAdjust, Landed, World, segment_segment_distance_squared};

use super::cast_helpers::unit_dir_or_facing;

const MAX_GLIMPSES: usize = 16;
const MAX_KINETIC_FIELDS: usize = 16;
const MAX_KINETIC_FENCES: usize = 16;
const MAX_STATIC_STORMS: usize = 16;
const GLIMPSE_HISTORY_LEN: usize = 25;
const GLIMPSE_SAMPLE_INTERVAL: u32 = 5; // 24 intervals * 5 ticks = 120 ticks = 4.0s
const KINETIC_WALL_MARGIN: i32 = 16;

fn closest_fence_point(pos: Vec2, a: Vec2, b: Vec2) -> Vec2 {
    let delta = b - a;
    let relative = pos - a;
    let dx = i128::from(delta.x.raw);
    let dy = i128::from(delta.y.raw);
    let length_squared = (dx * dx + dy * dy).max(1);
    let along = (i128::from(relative.x.raw) * dx + i128::from(relative.y.raw) * dy)
        .clamp(0, length_squared);
    a + Vec2 {
        x: Fixed {
            raw: (dx * along / length_squared) as i32,
        },
        y: Fixed {
            raw: (dy * along / length_squared) as i32,
        },
    }
}

fn kinetic_fence_endpoints(center: Vec2, normal: Vec2, width: Fixed) -> (Vec2, Vec2) {
    let half_width = i64::from(width.raw / 2);
    let offset = Vec2 {
        x: Fixed {
            raw: ((-i64::from(normal.y.raw) * half_width) >> Fixed::FRAC_BITS) as i32,
        },
        y: Fixed {
            raw: ((i64::from(normal.x.raw) * half_width) >> Fixed::FRAC_BITS) as i32,
        },
    };
    (clamp_to_map(center - offset), clamp_to_map(center + offset))
}

fn tick_barrier(formation_left: &mut u16, remaining_ticks: &mut u32) -> bool {
    if *formation_left > 0 {
        *formation_left -= 1;
        return true;
    }
    *remaining_ticks = remaining_ticks.saturating_sub(1);
    *remaining_ticks > 0
}

/// Fixed-size 4-second hero position ring buffer for Glimpse (sampled every 5 ticks).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeroPosHistory {
    pub unit: Entity,
    pub samples: [Vec2; GLIMPSE_HISTORY_LEN],
    pub cursor: u8,
    pub count: u8,
}

impl StateHash for HeroPosHistory {
    fn state_hash(&self, fnv: &mut Fnv) {
        self.unit.state_hash(fnv);
        self.cursor.state_hash(fnv);
        self.count.state_hash(fnv);
        for s in &self.samples {
            s.state_hash(fnv);
        }
    }
}

/// In-flight Glimpse teleport + distance-scaled Magical damage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GlimpseTravel {
    pub caster: Entity,
    pub target: Entity,
    pub dest: Vec2,
    pub remaining_ticks: u16,
    pub min_damage: i32,
    pub max_damage: i32,
    pub dmg_pct: i32,
    pub damage_amp_bp: i32,
}

state_hash!(GlimpseTravel {
    caster,
    target,
    dest,
    remaining_ticks,
    min_damage,
    max_damage,
    dmg_pct,
    damage_amp_bp
});

/// Per-unit Glimpse charge tracker (active when L25R `+2 Glimpse Charges` is learned).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GlimpseCharges {
    pub unit: Entity,
    pub charges: u8,
    pub restore_ticks: u16,
}

state_hash!(GlimpseCharges {
    unit,
    charges,
    restore_ticks
});

/// Per-victim cooldown for Shard `strike_on_touch` on Kinetic Field / Kinetic Fence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BarrierTouchCooldown {
    pub victim: Entity,
    pub ready_tick: u32,
}

state_hash!(BarrierTouchCooldown { victim, ready_tick });

/// Active Kinetic Field circular energy barrier.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KineticField {
    pub owner: Entity,
    pub team: Team,
    pub center: Vec2,
    pub radius: Fixed,
    pub formation_left: u16,
    pub remaining_ticks: u32,
    pub strike_on_touch: bool,
    pub trapped: Vec<Entity>,
    pub touch_cooldowns: Vec<BarrierTouchCooldown>,
}

state_hash!(KineticField {
    owner,
    team,
    center,
    radius,
    formation_left,
    remaining_ticks,
    strike_on_touch,
    trapped,
    touch_cooldowns
});

/// Active Kinetic Fence straight energy wall (Shard-granted).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KineticFence {
    pub owner: Entity,
    pub team: Team,
    pub a: Vec2,
    pub b: Vec2,
    pub normal: Vec2,
    pub half_thickness: Fixed,
    pub formation_left: u16,
    pub remaining_ticks: u32,
    pub strike_on_touch: bool,
    pub touch_cooldowns: Vec<BarrierTouchCooldown>,
}

state_hash!(KineticFence {
    owner,
    team,
    a,
    b,
    normal,
    half_thickness,
    formation_left,
    remaining_ticks,
    strike_on_touch,
    touch_cooldowns
});

/// Active Static Storm ground zone dealing ramping Magical damage and silencing (Scepter: +Muting).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StaticStormZone {
    pub owner: Entity,
    pub team: Team,
    pub center: Vec2,
    pub radius: i32,
    pub total_pulses: u8,
    pub pulses_done: u8,
    pub interval_ticks: u16,
    pub next_pulse_in: u16,
    pub damage_max: i32,
    pub remaining_ticks: u32,
    pub scepter: bool,
    pub damage_amp_bp: i32,
}

state_hash!(StaticStormZone {
    owner,
    team,
    center,
    radius,
    total_pulses,
    pulses_done,
    interval_ticks,
    next_pulse_in,
    damage_max,
    remaining_ticks,
    scepter,
    damage_amp_bp
});

/// Damage accumulator for Disruptor's Electromagnetic Repulsion innate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RepulsionAccum {
    pub unit: Entity,
    pub damage: i32,
    pub last_tick: u32,
}

state_hash!(RepulsionAccum {
    unit,
    damage,
    last_tick
});

/// Match-scoped Disruptor runtime state; emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DisruptorState {
    pub pos_history: Vec<HeroPosHistory>,
    pub glimpses: Vec<GlimpseTravel>,
    pub glimpse_charges: Vec<GlimpseCharges>,
    pub fields: Vec<KineticField>,
    pub fences: Vec<KineticFence>,
    pub storms: Vec<StaticStormZone>,
    pub repulsion: Vec<RepulsionAccum>,
}

impl StateHash for DisruptorState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if !self.pos_history.is_empty()
            || !self.glimpses.is_empty()
            || !self.glimpse_charges.is_empty()
            || !self.fields.is_empty()
            || !self.fences.is_empty()
            || !self.storms.is_empty()
            || !self.repulsion.is_empty()
        {
            fnv.u8(0x8d);
            self.pos_history.state_hash(fnv);
            self.glimpses.state_hash(fnv);
            self.glimpse_charges.state_hash(fnv);
            self.fields.state_hash(fnv);
            self.fences.state_hash(fnv);
            self.storms.state_hash(fnv);
            self.repulsion.state_hash(fnv);
        }
    }
}

#[cfg(test)]
impl crate::engine::Specimen for DisruptorState {
    fn low() -> Self {
        Self::default()
    }
    fn high() -> Self {
        let owner = Entity::high();
        let victim = Entity::low();
        let team = Team::high();
        let center = Vec2::high();
        let touch = BarrierTouchCooldown {
            victim,
            ready_tick: 30,
        };
        Self {
            pos_history: vec![HeroPosHistory {
                unit: victim,
                samples: [center; GLIMPSE_HISTORY_LEN],
                cursor: 1,
                count: 1,
            }],
            glimpses: vec![GlimpseTravel {
                caster: owner,
                target: victim,
                dest: center,
                remaining_ticks: 12,
                min_damage: 25,
                max_damage: 280,
                dmg_pct: 20,
                damage_amp_bp: rules::NOMINAL_BP,
            }],
            glimpse_charges: vec![GlimpseCharges {
                unit: owner,
                charges: 1,
                restore_ticks: 10,
            }],
            fields: vec![KineticField {
                owner,
                team,
                center,
                radius: rules::units(350),
                formation_left: 0,
                remaining_ticks: 30,
                strike_on_touch: true,
                trapped: vec![victim],
                touch_cooldowns: vec![touch],
            }],
            fences: vec![KineticFence {
                owner,
                team,
                a: center,
                b: center + Vec2::from_ints(0, 600),
                normal: Vec2::from_ints(1, 0),
                half_thickness: rules::units(50),
                formation_left: 0,
                remaining_ticks: 30,
                strike_on_touch: true,
                touch_cooldowns: vec![touch],
            }],
            storms: vec![StaticStormZone {
                owner,
                team,
                center,
                radius: 550,
                total_pulses: 20,
                pulses_done: 1,
                interval_ticks: 9,
                next_pulse_in: 9,
                damage_max: 200,
                remaining_ticks: 180,
                scepter: false,
                damage_amp_bp: rules::NOMINAL_BP,
            }],
            repulsion: vec![RepulsionAccum {
                unit: owner,
                damage: 150,
                last_tick: 20,
            }],
        }
    }
}

#[derive(Clone, Copy)]
struct ThunderStrikePulse {
    caster: Entity,
    center: Vec2,
    radius: u16,
    damage: i32,
    slow_pct: u8,
    slow_ticks: u16,
    damage_amp_bp: i32,
}

impl World {
    /// Q — Thunder Strike: strikes target enemy immediately and periodically for AoE Magical
    /// damage, brief 100% slow, and vision.
    pub(crate) fn cast_thunder_strike(
        &mut self,
        caster: Entity,
        lvl: usize,
        target: Target,
    ) -> bool {
        let Some(cast) = self.validate_unit_cast(caster, Ab::THUNDER_STRIKE, target, None, false)
        else {
            return false;
        };
        let on = cast.target;
        let pulse = self.initial_thunder_strike_pulse(caster, cast.to, lvl);
        let strike = &DISRUPTOR_THUNDER_STRIKE;
        let remaining = self
            .ab_int(caster, strike, "strikes", lvl)
            .clamp(1, i32::from(u8::MAX)) as u8
            - 1;
        let interval = self
            .ab_ticks(caster, strike, "strike_interval", lvl)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let bonus = self
            .ab_int(caster, strike, "strike_damage_bonus", lvl)
            .clamp(0, i32::from(u16::MAX)) as u16;

        self.fire_thunder_strike_pulse(pulse);
        if remaining > 0 && self.alive(on) {
            let duration = u32::from(remaining) * u32::from(interval) + 1;
            self.apply_ability_mod(
                on,
                Mk::ThunderStrike {
                    strikes_left: remaining,
                    strike_idx: 1,
                    interval_ticks: interval,
                    next_strike_in: interval,
                    damage: pulse.damage as u16,
                    bonus_per_strike: bonus,
                    radius: pulse.radius,
                    slow_pct: pulse.slow_pct,
                    slow_ticks: pulse.slow_ticks,
                    damage_amp_bp: pulse.damage_amp_bp,
                },
                Some(caster),
                Ab::THUNDER_STRIKE,
                Some(duration),
            );
            self.refresh_stats_of(on);
        }
        true
    }

    fn initial_thunder_strike_pulse(
        &self,
        caster: Entity,
        center: Vec2,
        level: usize,
    ) -> ThunderStrikePulse {
        let strike = &DISRUPTOR_THUNDER_STRIKE;
        let number = |key| self.ab_int(caster, strike, key, level);
        ThunderStrikePulse {
            caster,
            center,
            radius: number("radius").clamp(1, i32::from(u16::MAX)) as u16,
            damage: number("strike_damage").clamp(0, i32::from(u16::MAX)),
            slow_pct: number("slow_amount").clamp(0, 100) as u8,
            slow_ticks: self
                .ab_ticks(caster, strike, "slow_duration", level)
                .clamp(1, u32::from(u16::MAX)) as u16,
            damage_amp_bp: self.outgoing_spell_amp_bp(Some(caster), Dk::Magical),
        }
    }

    fn fire_thunder_strike_pulse(&mut self, pulse: ThunderStrikePulse) {
        let ThunderStrikePulse {
            caster,
            center,
            radius,
            damage,
            slow_pct,
            slow_ticks,
            damage_amp_bp,
        } = pulse;
        let radius = i32::from(radius);
        if let Some(side) = self.team.get(caster).copied() {
            let vis = self.widened_of(caster, radius).to_int();
            if vis > 0 {
                self.add_fow_viewer(side, center, vis, 60);
            }
        }
        let victims = self.enemies_in_radius(caster, center, radius, true);
        for victim in victims {
            if damage > 0 {
                self.push_spell_hit(
                    Some(caster),
                    Ab::THUNDER_STRIKE,
                    victim,
                    damage,
                    Dk::Magical,
                    damage_amp_bp,
                );
            }
            if self.alive(victim) && !self.is_debuff_immune(victim) && slow_pct > 0 {
                self.apply_ability_mod(
                    victim,
                    Mk::StatMod {
                        effect: Ef::THUNDER_STRIKE_SLOW,
                        dispel: CoreDispel::Basic,
                        stackable: false,
                        delta: StatDelta {
                            move_speed_pct: -i16::from(slow_pct),
                            ..StatDelta::ZERO
                        },
                        flags: ModFlags::NONE,
                    },
                    Some(caster),
                    Ab::THUNDER_STRIKE,
                    Some(u32::from(slow_ticks)),
                );
                self.refresh_stats_of(victim);
            }
        }
    }

    /// W — Glimpse: sends target enemy hero back to their position 4 seconds ago and deals
    /// distance-scaled Magical damage. Supports L25R 2-charge talent.
    pub(crate) fn cast_glimpse(
        &mut self,
        caster: Entity,
        lvl: usize,
        target: Target,
    ) -> Option<CooldownAdjust> {
        let range = self.ability_cast_range(caster, Ab::GLIMPSE, (lvl + 1) as u8, false);
        let cast = self.validate_unit_cast(caster, Ab::GLIMPSE, target, Some(range), false)?;
        let on = cast.target;

        let max_charges = self.ab_int(caster, &DISRUPTOR_GLIMPSE, "AbilityCharges", lvl);
        let adjust = if max_charges > 0 && !self.item_wave_c.reflecting {
            let max_c = max_charges.clamp(1, i32::from(u8::MAX)) as u8;
            let raw_cd = self.ability_cooldown(caster, Ab::GLIMPSE, (lvl + 1) as u8);
            let restore = raw_cd.clamp(1, u32::from(u16::MAX)) as u16;
            let slot_cd = self.spend_glimpse_charge(caster, max_c, restore)?;
            CooldownAdjust::Set(slot_cd)
        } else {
            CooldownAdjust::None
        };

        let cur_pos = cast.to;
        let dest = self.glimpse_pos_4s_ago(on).unwrap_or(cur_pos);
        let dist = (isqrt64(cur_pos.distance_squared(dest)) >> Fixed::FRAC_BITS) as i32;
        let travel_ticks = (dist * rules::TICKS_PER_SECOND as i32 / 600).clamp(2, 54) as u16;
        let min_damage = self.ab_int(caster, &DISRUPTOR_GLIMPSE, "min_damage", lvl);
        let max_damage = self.ab_int(caster, &DISRUPTOR_GLIMPSE, "max_damage", lvl);
        let dmg_pct = self.ab_int(caster, &DISRUPTOR_GLIMPSE, "damage_to_distance_pct", lvl);
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);

        if self.disruptor.glimpses.len() >= MAX_GLIMPSES {
            self.disruptor.glimpses.remove(0);
        }
        self.disruptor.glimpses.push(GlimpseTravel {
            caster,
            target: on,
            dest,
            remaining_ticks: travel_ticks,
            min_damage,
            max_damage,
            dmg_pct,
            damage_amp_bp: amp,
        });
        Some(adjust)
    }

    fn spend_glimpse_charge(&mut self, unit: Entity, max_c: u8, restore: u16) -> Option<u32> {
        let pos = self
            .disruptor
            .glimpse_charges
            .iter()
            .position(|c| c.unit == unit)
            .unwrap_or_else(|| {
                self.disruptor.glimpse_charges.push(GlimpseCharges {
                    unit,
                    charges: max_c,
                    restore_ticks: 0,
                });
                self.disruptor.glimpse_charges.len() - 1
            });
        let entry = &mut self.disruptor.glimpse_charges[pos];
        if entry.charges == 0 {
            return None;
        }
        entry.charges -= 1;
        if entry.restore_ticks == 0 {
            entry.restore_ticks = restore;
        }
        Some(if entry.charges == 0 {
            u32::from(entry.restore_ticks)
        } else {
            0
        })
    }

    /// Returns `unit`'s recorded position ~4 seconds ago (or earliest recorded sample).
    pub(crate) fn glimpse_pos_4s_ago(&self, unit: Entity) -> Option<Vec2> {
        let hist = self.disruptor.pos_history.iter().find(|h| h.unit == unit)?;
        if hist.count == 0 {
            return None;
        }
        let idx = if usize::from(hist.count) < GLIMPSE_HISTORY_LEN {
            0
        } else {
            usize::from(hist.cursor) % GLIMPSE_HISTORY_LEN
        };
        Some(hist.samples[idx])
    }

    /// E — Kinetic Field: creates a delayed circular energy barrier trapping enemies inside.
    pub(crate) fn cast_kinetic_field(
        &mut self,
        caster: Entity,
        lvl: usize,
        target: Target,
    ) -> bool {
        let Some((_, to, side)) = self.validate_point_cast(caster, Ab::KINETIC_FIELD, target, None)
        else {
            return false;
        };
        let radius = self.widened_of(
            caster,
            self.ab_int(caster, &DISRUPTOR_KINETIC_FIELD, "radius", lvl),
        );
        let formation = self
            .ab_ticks(caster, &DISRUPTOR_KINETIC_FIELD, "formation_time", lvl)
            .min(u32::from(u16::MAX)) as u16;
        let duration = self
            .ab_ticks(caster, &DISRUPTOR_KINETIC_FIELD, "duration", lvl)
            .max(1);
        let strike_on_touch =
            self.ab_int(caster, &DISRUPTOR_KINETIC_FIELD, "strike_on_touch", lvl) > 0;

        if self.disruptor.fields.len() >= MAX_KINETIC_FIELDS {
            self.disruptor.fields.remove(0);
        }
        self.disruptor.fields.push(KineticField {
            owner: caster,
            team: side,
            center: to,
            radius,
            formation_left: formation,
            remaining_ticks: duration,
            strike_on_touch,
            trapped: Vec::new(),
            touch_cooldowns: Vec::new(),
        });
        true
    }

    /// D (Shard) — Kinetic Fence: creates a straight energy wall perpendicular to caster->target.
    pub(crate) fn cast_kinetic_fence(&mut self, caster: Entity, target: Target) -> bool {
        let Some((from, to, side)) =
            self.validate_point_cast(caster, Ab::KINETIC_FENCE, target, None)
        else {
            return false;
        };
        let normal = unit_dir_or_facing(from, to, self.facing_of(caster));
        let width = self.widened_of(
            caster,
            self.ab_int(caster, &DISRUPTOR_KINETIC_FENCE, "wall_width", 0),
        );
        let (a, b) = kinetic_fence_endpoints(to, normal, width);
        let thickness = self
            .ab_int(caster, &DISRUPTOR_KINETIC_FENCE, "wall_thickness", 0)
            .max(16);
        let half_thickness = rules::units(thickness / 2);
        let formation = self
            .ab_ticks(caster, &DISRUPTOR_KINETIC_FENCE, "formation_time", 0)
            .min(u32::from(u16::MAX)) as u16;
        let duration = self
            .ab_ticks(caster, &DISRUPTOR_KINETIC_FENCE, "duration", 0)
            .max(1);
        let strike_on_touch =
            self.ab_int(caster, &DISRUPTOR_KINETIC_FENCE, "strike_on_touch", 0) > 0;

        if self.disruptor.fences.len() >= MAX_KINETIC_FENCES {
            self.disruptor.fences.remove(0);
        }
        self.disruptor.fences.push(KineticFence {
            owner: caster,
            team: side,
            a,
            b,
            normal,
            half_thickness,
            formation_left: formation,
            remaining_ticks: duration,
            strike_on_touch,
            touch_cooldowns: Vec::new(),
        });
        true
    }

    /// R — Static Storm: creates a ground zone silencing (Scepter: +Muting) enemies and dealing
    /// ramping Magical damage over `pulses` pulses.
    pub(crate) fn cast_static_storm(&mut self, caster: Entity, lvl: usize, target: Target) -> bool {
        let Some((_, to, side)) = self.validate_point_cast(caster, Ab::STATIC_STORM, target, None)
        else {
            return false;
        };
        let radius = self.ab_int(caster, &DISRUPTOR_STATIC_STORM, "radius", lvl);
        let pulses = self
            .ab_int(caster, &DISRUPTOR_STATIC_STORM, "pulses", lvl)
            .clamp(1, i32::from(u8::MAX)) as u8;
        let damage_max = self.ab_int(caster, &DISRUPTOR_STATIC_STORM, "damage_max", lvl);
        let duration = self
            .ab_ticks(caster, &DISRUPTOR_STATIC_STORM, "duration", lvl)
            .max(1);
        let interval = (duration / u32::from(pulses)).max(1) as u16;
        let scepter = self.has_scepter(caster);
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);

        if self.disruptor.storms.len() >= MAX_STATIC_STORMS {
            self.disruptor.storms.remove(0);
        }
        self.disruptor.storms.push(StaticStormZone {
            owner: caster,
            team: side,
            center: to,
            radius,
            total_pulses: pulses,
            pulses_done: 0,
            interval_ticks: interval,
            next_pulse_in: 1,
            damage_max,
            remaining_ticks: duration,
            scepter,
            damage_amp_bp: amp,
        });
        true
    }

    /// Per-tick Disruptor update: 4s hero position history, Glimpse charges & arrivals,
    /// Kinetic Field/Fence timers, Static Storm pulses & silence/mute, and Thunder Strike pulses.
    pub(crate) fn tick_disruptor(&mut self) {
        self.record_glimpse_positions();
        self.tick_glimpse_charges();
        self.tick_glimpses();
        self.tick_kinetic_barriers();
        self.tick_static_storms();
        self.tick_thunder_strikes();
    }

    fn any_hero_has_glimpse(&self) -> bool {
        self.seats.iter().any(|s| {
            s.unit.is_some_and(|u| {
                self.abilities
                    .get(u)
                    .is_some_and(|b| b.slots.iter().any(|sl| sl.id == Ab::GLIMPSE))
            })
        })
    }

    fn record_glimpse_positions(&mut self) {
        if !self.tick.is_multiple_of(GLIMPSE_SAMPLE_INTERVAL) || !self.any_hero_has_glimpse() {
            return;
        }
        for u in self.entities.iter() {
            if !self.alive(u) || !self.is_hero(u) {
                continue;
            }
            let Some(pos) = self.pos(u) else {
                continue;
            };
            if let Some(hist) = self.disruptor.pos_history.iter_mut().find(|h| h.unit == u) {
                let idx = usize::from(hist.cursor) % GLIMPSE_HISTORY_LEN;
                hist.samples[idx] = pos;
                hist.cursor = ((idx + 1) % GLIMPSE_HISTORY_LEN) as u8;
                if usize::from(hist.count) < GLIMPSE_HISTORY_LEN {
                    hist.count += 1;
                }
            } else {
                self.disruptor.pos_history.push(HeroPosHistory {
                    unit: u,
                    samples: [pos; GLIMPSE_HISTORY_LEN],
                    cursor: 1,
                    count: 1,
                });
            }
        }
    }

    fn tick_glimpse_charges(&mut self) {
        if self.disruptor.glimpse_charges.is_empty() {
            return;
        }
        let mut entries = std::mem::take(&mut self.disruptor.glimpse_charges);
        for entry in &mut entries {
            let lvl = self.carried_level(entry.unit, Ab::GLIMPSE);
            if lvl == 0 {
                continue;
            }
            let max_c = self
                .ab_int(
                    entry.unit,
                    &DISRUPTOR_GLIMPSE,
                    "AbilityCharges",
                    usize::from(lvl - 1),
                )
                .clamp(0, i32::from(u8::MAX)) as u8;
            if max_c == 0 || entry.charges >= max_c {
                entry.restore_ticks = 0;
                continue;
            }
            if entry.restore_ticks > 1 {
                entry.restore_ticks -= 1;
            } else {
                entry.charges = (entry.charges + 1).min(max_c);
                if entry.charges < max_c {
                    let raw = self.ability_cooldown(entry.unit, Ab::GLIMPSE, lvl);
                    entry.restore_ticks = raw.clamp(1, u32::from(u16::MAX)) as u16;
                } else {
                    entry.restore_ticks = 0;
                }
                if let Some(book) = self.abilities.get_mut(entry.unit)
                    && let Some(slot) = book.slots.iter_mut().find(|s| s.id == Ab::GLIMPSE)
                {
                    slot.cooldown = 0;
                }
            }
        }
        self.disruptor.glimpse_charges = entries;
    }

    fn tick_glimpses(&mut self) {
        if self.disruptor.glimpses.is_empty() {
            return;
        }
        let glimpses = std::mem::take(&mut self.disruptor.glimpses);
        let mut kept = Vec::with_capacity(glimpses.len());
        for mut g in glimpses {
            if !self.alive(g.target) {
                continue;
            }
            if g.remaining_ticks > 1 {
                g.remaining_ticks -= 1;
                kept.push(g);
                continue;
            }
            if self.is_debuff_immune(g.target)
                || self
                    .stats
                    .get(g.target)
                    .is_some_and(|s| s.invulnerable || s.out_of_world)
            {
                continue;
            }
            let landing = self.resolve_landing_for(g.target, g.dest);
            if !landing.cleared {
                continue;
            }
            let cur_pos = self.pos(g.target).unwrap_or(landing.at);
            let dist = (isqrt64(cur_pos.distance_squared(landing.at)) >> Fixed::FRAC_BITS) as i32;
            let dmg = (dist * g.dmg_pct / 100).clamp(g.min_damage, g.max_damage);
            if let Some(t) = self.transform.get_mut(g.target) {
                t.pos = landing.at;
            }
            self.forget_walk(g.target);
            if self.is_channelling(g.target) {
                self.cancel_action(g.target);
            }
            if dmg > 0 {
                self.push_spell_hit(
                    Some(g.caster),
                    Ab::GLIMPSE,
                    g.target,
                    dmg,
                    Dk::Magical,
                    g.damage_amp_bp,
                );
            }
        }
        self.disruptor.glimpses = kept;
    }

    fn tick_kinetic_barriers(&mut self) {
        let mut fields = std::mem::take(&mut self.disruptor.fields);
        fields.retain_mut(|field| {
            let forming = field.formation_left > 0;
            let keep = tick_barrier(&mut field.formation_left, &mut field.remaining_ticks);
            if forming && field.formation_left == 0 {
                field.trapped = self
                    .entities
                    .iter()
                    .filter(|&unit| {
                        self.valid_area_enemy(field.team, unit, true)
                            && self
                                .pos(unit)
                                .is_some_and(|p| p.within(field.center, field.radius))
                    })
                    .collect();
            }
            keep
        });
        self.disruptor.fields = fields;
        self.disruptor.fences.retain_mut(|fence| {
            tick_barrier(&mut fence.formation_left, &mut fence.remaining_ticks)
        });
    }

    /// Captures positions before forced movement, walking, and body separation.
    pub(crate) fn disruptor_barrier_starts(&self) -> Vec<(Entity, Vec2)> {
        if !self.disruptor.fields.iter().any(|f| f.formation_left == 0)
            && !self.disruptor.fences.iter().any(|f| f.formation_left == 0)
        {
            return Vec::new();
        }
        self.entities
            .iter()
            .filter_map(|unit| self.pos(unit).map(|pos| (unit, pos)))
            .collect()
    }

    pub(crate) fn enforce_disruptor_barriers(&mut self, starts: &[(Entity, Vec2)]) {
        if starts.is_empty() {
            return;
        }
        let mut fields = std::mem::take(&mut self.disruptor.fields);
        for field in fields.iter_mut().filter(|f| f.formation_left == 0) {
            self.enforce_kinetic_field(field, starts);
        }
        self.disruptor.fields = fields;

        let mut fences = std::mem::take(&mut self.disruptor.fences);
        for fence in fences.iter_mut().filter(|f| f.formation_left == 0) {
            self.enforce_kinetic_fence(fence, starts);
        }
        self.disruptor.fences = fences;
    }

    fn ignores_kinetic_barrier(&self, unit: Entity) -> bool {
        self.is_debuff_immune(unit)
            || self
                .stats
                .get(unit)
                .is_some_and(|s| s.spell_immune || s.flies)
    }

    fn enforce_kinetic_field(&mut self, field: &mut KineticField, starts: &[(Entity, Vec2)]) {
        let inner_limit = (field.radius - rules::units(KINETIC_WALL_MARGIN)).max(Fixed::ONE);
        let outer_limit = field.radius + rules::units(KINETIC_WALL_MARGIN);
        let mut next_trapped = Vec::new();
        for &(unit, prev_pos) in starts {
            if !self.valid_area_enemy(field.team, unit, true) {
                continue;
            }
            let Some(pos) = self.pos(unit) else {
                continue;
            };
            if self.ignores_kinetic_barrier(unit) {
                if pos.within(field.center, field.radius) {
                    next_trapped.push(unit);
                }
                continue;
            }
            let inside = |at: Vec2| at.within(field.center, field.radius);
            let was_in = field.trapped.contains(&unit) || inside(prev_pos);
            let limit = if was_in {
                next_trapped.push(unit);
                if pos.within(field.center, inner_limit) {
                    continue;
                }
                inner_limit
            } else {
                // An arc can cross both sides of the ring in one tick.
                if !pos.within(field.center, outer_limit)
                    && segment_distance_squared(field.center, prev_pos, pos)
                        > field.radius.squared_raw()
                {
                    continue;
                }
                outer_limit
            };
            let toward = if !was_in && (inside(pos) || !pos.within(field.center, outer_limit)) {
                prev_pos
            } else {
                pos
            };
            let clamped = point_along(field.center, toward, limit);
            self.place_at_barrier(unit, prev_pos, clamped, |at| inside(at) == was_in);
            if field.strike_on_touch
                && self.start_barrier_touch(field.owner, unit, &mut field.touch_cooldowns)
            {
                self.trigger_repulsion_on_victim(field.owner, unit, field.center, true);
            }
        }
        field.trapped = next_trapped;
    }

    fn enforce_kinetic_fence(&mut self, fence: &mut KineticFence, starts: &[(Entity, Vec2)]) {
        let (a, b) = (fence.a, fence.b);
        let thickness_squared = fence.half_thickness.squared_raw();
        let tangent = b - a;
        let normal = if a == b {
            fence.normal
        } else {
            point_along(
                Vec2::ZERO,
                Vec2 {
                    x: tangent.y,
                    y: Fixed::ZERO - tangent.x,
                },
                Fixed::ONE,
            )
        };
        for &(unit, prev_pos) in starts {
            if !self.valid_area_enemy(fence.team, unit, true) || self.ignores_kinetic_barrier(unit)
            {
                continue;
            }
            let Some(pos) = self.pos(unit) else {
                continue;
            };
            let distance = |at| segment_distance_squared(at, a, b);
            if distance(pos) > thickness_squared
                && segment_segment_distance_squared(prev_pos, pos, a, b) != 0
            {
                continue;
            }
            let on_positive_side = |at: Vec2| {
                let rel = at - a;
                i64::from(rel.x.raw) * i64::from(normal.x.raw)
                    + i64::from(rel.y.raw) * i64::from(normal.y.raw)
                    >= 0
            };
            let positive = on_positive_side(prev_pos);
            let offset = fence.half_thickness + rules::units(KINETIC_WALL_MARGIN);
            let origin = closest_fence_point(pos, a, b);
            let clamped = point_along(
                origin,
                origin + normal,
                if positive {
                    offset
                } else {
                    Fixed::ZERO - offset
                },
            );
            self.place_at_barrier(unit, prev_pos, clamped, |at| {
                on_positive_side(at) == positive && distance(at) > thickness_squared
            });
            if fence.strike_on_touch
                && self.start_barrier_touch(fence.owner, unit, &mut fence.touch_cooldowns)
                && let Some(at) = self.pos(unit)
            {
                self.trigger_repulsion_on_victim(
                    fence.owner,
                    unit,
                    closest_fence_point(at, a, b),
                    true,
                );
            }
        }
    }

    fn place_at_barrier(
        &mut self,
        unit: Entity,
        prev_pos: Vec2,
        clamped: Vec2,
        correct_side: impl Fn(Vec2) -> bool,
    ) {
        let landing = self.resolve_landing_for(unit, clamped);
        let at = if landing.cleared && correct_side(landing.at) {
            landing.at
        } else if correct_side(prev_pos) && self.landing_clear(unit, prev_pos) {
            prev_pos
        } else {
            return;
        };
        if let Some(transform) = self.transform.get_mut(unit) {
            transform.pos = at;
        }
    }

    fn start_barrier_touch(
        &self,
        owner: Entity,
        victim: Entity,
        touches: &mut Vec<BarrierTouchCooldown>,
    ) -> bool {
        let previous = touches.iter_mut().find(|c| c.victim == victim);
        if previous.as_ref().is_some_and(|c| self.tick < c.ready_tick) {
            return false;
        }
        let interval = self
            .ab_ticks(
                owner,
                &DISRUPTOR_ELECTROMAGNETIC_REPULSION,
                "shard_touch_interval",
                0,
            )
            .max(1);
        let ready_tick = self.tick.saturating_add(interval);
        if let Some(touch) = previous {
            touch.ready_tick = ready_tick;
        } else {
            touches.push(BarrierTouchCooldown { victim, ready_tick });
        }
        true
    }

    fn tick_static_storms(&mut self) {
        if self.disruptor.storms.is_empty() {
            return;
        }
        let mut storms = std::mem::take(&mut self.disruptor.storms);
        let mut kept = Vec::with_capacity(storms.len());
        for mut storm in storms.drain(..) {
            if storm.remaining_ticks == 0 {
                continue;
            }
            let do_pulse = if storm.next_pulse_in <= 1 && storm.pulses_done < storm.total_pulses {
                storm.pulses_done += 1;
                storm.next_pulse_in = storm.interval_ticks;
                true
            } else {
                storm.next_pulse_in = storm.next_pulse_in.saturating_sub(1);
                false
            };
            let pulse_dmg = if do_pulse {
                // Linearly ramps from 1/N to N/N of `damage_max` DPS.
                let num = i64::from(storm.damage_max)
                    * i64::from(storm.pulses_done)
                    * i64::from(storm.interval_ticks);
                let den = i64::from(storm.total_pulses) * i64::from(rules::TICKS_PER_SECOND);
                (num / den.max(1)).max(1) as i32
            } else {
                0
            };
            let flags = if storm.scepter {
                ModFlags::SILENCED.and(ModFlags::MUTED)
            } else {
                ModFlags::SILENCED
            };
            let victims = self.enemies_in_radius(storm.owner, storm.center, storm.radius, true);
            for victim in victims {
                if do_pulse && pulse_dmg > 0 {
                    self.push_spell_hit(
                        Some(storm.owner),
                        Ab::STATIC_STORM,
                        victim,
                        pulse_dmg,
                        Dk::Magical,
                        storm.damage_amp_bp,
                    );
                }
                if !self.is_debuff_immune(victim) {
                    self.apply_ability_mod(
                        victim,
                        Mk::StatMod {
                            effect: Ef::STATIC_STORM,
                            dispel: CoreDispel::No,
                            stackable: false,
                            delta: StatDelta::ZERO,
                            flags,
                        },
                        Some(storm.owner),
                        Ab::STATIC_STORM,
                        Some(2),
                    );
                }
            }
            storm.remaining_ticks -= 1;
            if storm.remaining_ticks > 0 {
                kept.push(storm);
            }
        }
        self.disruptor.storms = kept;
    }

    fn tick_thunder_strikes(&mut self) {
        let mut pulses = Vec::new();
        for u in self.entities.iter() {
            if !self.alive(u) {
                continue;
            }
            let Some(pos) = self.pos(u) else {
                continue;
            };
            let Some(mods) = self.modifiers.get_mut(u) else {
                continue;
            };
            for h in &mut mods.0 {
                if h.ticks_left == Some(0) {
                    continue;
                }
                if let Mk::ThunderStrike {
                    strikes_left,
                    strike_idx,
                    interval_ticks,
                    next_strike_in,
                    damage,
                    bonus_per_strike,
                    radius,
                    slow_pct,
                    slow_ticks,
                    damage_amp_bp,
                } = &mut h.kind
                {
                    if *strikes_left == 0 {
                        continue;
                    }
                    if *next_strike_in <= 1 {
                        if let Some(caster) = h.source {
                            pulses.push(ThunderStrikePulse {
                                caster,
                                center: pos,
                                radius: *radius,
                                damage: i32::from(*damage)
                                    + i32::from(*strike_idx) * i32::from(*bonus_per_strike),
                                slow_pct: *slow_pct,
                                slow_ticks: *slow_ticks,
                                damage_amp_bp: *damage_amp_bp,
                            });
                        }
                        *strikes_left -= 1;
                        *strike_idx = strike_idx.saturating_add(1);
                        *next_strike_in = *interval_ticks;
                    } else {
                        *next_strike_in -= 1;
                    }
                }
            }
        }
        for pulse in pulses {
            self.fire_thunder_strike_pulse(pulse);
        }
    }

    fn trigger_repulsion_on_victim(
        &mut self,
        owner: Entity,
        victim: Entity,
        origin: Vec2,
        shard_touch: bool,
    ) {
        let int_val = self
            .stats
            .get(owner)
            .map_or(0, |s| s.attributes.intelligence.to_int());
        let dmg_per_int_milli = self
            .ab_val(
                owner,
                &DISRUPTOR_ELECTROMAGNETIC_REPULSION,
                "damage_per_int",
                0,
            )
            .0;
        let dmg = (i64::from(int_val) * i64::from(dmg_per_int_milli) / 1000).max(0) as i32;
        let amp = self.outgoing_spell_amp_bp(Some(owner), Dk::Magical);
        if dmg > 0 {
            self.push_spell_hit(
                Some(owner),
                Ab::ELECTROMAGNETIC_REPULSION,
                victim,
                dmg,
                Dk::Magical,
                amp,
            );
        }
        self.knock_back_from_repulsion(owner, victim, origin, shard_touch);
    }

    fn knock_back_from_repulsion(
        &mut self,
        owner: Entity,
        victim: Entity,
        origin: Vec2,
        shard_touch: bool,
    ) {
        if !self.alive(victim) || self.is_debuff_immune(victim) {
            return;
        }
        let repulsion = &DISRUPTOR_ELECTROMAGNETIC_REPULSION;
        let radius = self.widened_of(owner, self.ab_int(owner, repulsion, "effect_radius", 0));
        let duration = self
            .ab_ticks(owner, repulsion, "knockback_duration", 0)
            .max(1);
        let distance = self.pos(victim).map_or(0, |p| {
            (isqrt64(p.distance_squared(origin)) >> Fixed::FRAC_BITS) as i32
        });
        let mut knockback = (radius.to_int() - distance).max(50);
        if shard_touch {
            let percent = self.ab_int(owner, repulsion, "shard_touch_knockback_pct", 0);
            knockback = (knockback * percent / 100).max(25);
        }
        self.push_unit_away(
            owner,
            victim,
            Ab::ELECTROMAGNETIC_REPULSION,
            origin,
            knockback,
            duration,
        );
    }

    /// Damage hook for Disruptor's Electromagnetic Repulsion innate: accumulating >= 250 enemy
    /// damage within 7s triggers a cooldown-gated AoE Magical blast and knockback around Disruptor.
    pub(crate) fn on_damage_disruptor(&mut self, felt: &[Landed]) {
        for blow in felt {
            if blow.amount <= 0 || blow.removal {
                continue;
            }
            let target = blow.target;
            if !self.alive(target)
                || self.broken(target)
                || self.wears_illusion(target)
                || !self.has_ability_or_innate(target, Ab::ELECTROMAGNETIC_REPULSION)
            {
                continue;
            }
            if blow.source.is_some_and(|src| !self.foes(src, target)) {
                continue;
            }
            if self.charge_repulsion(target, blow.amount)
                && let Some(origin) = self.pos(target)
            {
                let radius = self.ab_int(
                    target,
                    &DISRUPTOR_ELECTROMAGNETIC_REPULSION,
                    "effect_radius",
                    0,
                );
                for victim in self.enemies_in_radius(target, origin, radius, true) {
                    self.trigger_repulsion_on_victim(target, victim, origin, false);
                }
            }
        }
    }

    fn charge_repulsion(&mut self, target: Entity, damage: i32) -> bool {
        let repulsion = &DISRUPTOR_ELECTROMAGNETIC_REPULSION;
        let reset_ticks = self.ab_ticks(target, repulsion, "damage_reset_interval", 0);
        let threshold = self.ab_int(target, repulsion, "damage_threshold", 0);
        let entries = &mut self.disruptor.repulsion;
        let index = entries
            .iter()
            .position(|entry| entry.unit == target)
            .unwrap_or_else(|| {
                entries.push(RepulsionAccum {
                    unit: target,
                    damage: 0,
                    last_tick: self.tick,
                });
                entries.len() - 1
            });
        let entry = &mut entries[index];
        if self.tick.saturating_sub(entry.last_tick) > reset_ticks {
            entry.damage = 0;
        }
        entry.last_tick = self.tick;
        entry.damage = entry.damage.saturating_add(damage);
        if entry.damage < threshold {
            return false;
        }

        let ability = Ab::ELECTROMAGNETIC_REPULSION;
        let cooldown = self.ability_cooldown(target, ability, 1);
        let Some(slot) = self
            .abilities
            .get_mut(target)
            .and_then(|book| book.slots.iter_mut().find(|slot| slot.id == ability))
        else {
            return false;
        };
        if slot.cooldown != 0 {
            return false;
        }
        slot.cooldown = cooldown;
        self.disruptor.repulsion[index].damage = 0;
        true
    }

    /// Cleans up Disruptor runtime state on death, reincarnation, reset, or despawn.
    pub(crate) fn teardown_disruptor(&mut self, entity: Entity, full: bool) {
        self.disruptor
            .glimpses
            .retain(|g| g.target != entity && (!full || g.caster != entity));
        self.disruptor.repulsion.retain(|r| r.unit != entity);
        self.disruptor.pos_history.retain(|h| h.unit != entity);
        for f in &mut self.disruptor.fields {
            f.trapped.retain(|&u| u != entity);
            f.touch_cooldowns.retain(|c| c.victim != entity);
        }
        for f in &mut self.disruptor.fences {
            f.touch_cooldowns.retain(|c| c.victim != entity);
        }
        if full {
            self.disruptor.glimpse_charges.retain(|c| c.unit != entity);
            self.disruptor.fields.retain(|f| f.owner != entity);
            self.disruptor.fences.retain(|f| f.owner != entity);
            self.disruptor.storms.retain(|s| s.owner != entity);
        }
    }
}
