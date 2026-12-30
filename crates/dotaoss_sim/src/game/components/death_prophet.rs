//! World-level deterministic state for Death Prophet's spirits (Exorcism + Witchcraft),
//! and charge-based ability slots (Spirit Siphon + Shard Crypt Swarm).
//! Contributes zero bytes to `World`'s state hash when empty.

use dotaoss_core::Damage;
use dotaoss_proto::{AbilityId, Angle, Fixed, Team, Vec2};

use crate::engine::{Specimen, StateHash};
use crate::game::{Entity, IdleState};

/// Maximum active spirits across a match (bounded safety cap).
pub const MAX_DP_SPIRITS: usize = 256;
/// Maximum in-flight Silence orbs across a match (bounded DoS cap).
pub const MAX_SILENCE_ORBS: usize = 64;

/// A Death Prophet spirit (either Exorcism or Witchcraft innate).
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct DpSpirit {
    pub owner: Entity,
    pub team: Team,
    pub pos: Vec2,
    pub heading: Angle,
    pub target: Option<Entity>,
    /// Where it set out from at its target.
    pub launched_from: Vec2,
    /// Where it still flies on to past the target it struck, before it turns back.
    pub flies_on_to: Option<Vec2>,
    pub returning: bool,
    pub exorcism: bool,
    /// Exorcism 40s duration ended: spirit is flying back to heal DP and despawn.
    pub finishing: bool,
    pub speed: i32,
    pub min_damage: i32,
    pub max_damage: i32,
    /// What the damage has beyond whole points, in parts of 65536.
    pub damage_fraction: u16,
    /// Pending damage (Witchcraft) or heal (finishing Exorcism) upon return to owner.
    pub pending_heal: Fixed,
    /// Remaining lifetime in ticks (used for Witchcraft spirits; 0 = unbounded for Exorcism).
    pub ticks_left: u16,
}

/// Charge tracker for a hero ability (Spirit Siphon or Shard Crypt Swarm).
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct AbilityChargeSlot {
    pub owner: Entity,
    pub ability: AbilityId,
    pub charges: u8,
    pub max_charges: u8,
    pub recharge_left: u32,
}

/// Active Spirit Siphon tether between `caster` and `victim`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct SiphonLink {
    pub caster: Entity,
    pub victim: Entity,
    pub dps: i32,
    pub max_hp_pct: u8,
    pub attack_slow: i16,
    pub break_range: i32,
    pub since: u32,
    pub beats_done: u8,
    pub ticks_left: u16,
}

/// Active Exorcism spirit swarm state on `owner`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ExorcismState {
    pub owner: Entity,
    pub level: u8,
    pub spirits_left: u8,
    pub spawn_accum: u8,
    pub damage_dealt: i64,
    pub ticks_left: u16,
}

/// Match-scoped Death Prophet runtime state. Emits zero bytes to `StateHash` when empty so
/// matches without Death Prophet preserve identical digests.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
pub struct DeathProphetState {
    #[state_hash(ext = 0xec)]
    pub spirits: Vec<DpSpirit>,
    #[state_hash(ext = 0xd6)]
    #[idle_state(skip = "the ability clocks run charges down")]
    pub charges: Vec<AbilityChargeSlot>,
    #[state_hash(ext = 0xd7)]
    pub siphons: Vec<SiphonLink>,
    #[state_hash(ext = 0xd8)]
    pub exorcisms: Vec<ExorcismState>,
}

impl DeathProphetState {
    /// Cleans up Exorcism, spirits, and Spirit Siphon links involving `fallen` on death.
    /// Returns `(siphoned_victims_of_fallen, casters_who_siphoned_fallen)`.
    pub fn clear_on_death(&mut self, fallen: Entity) -> (Vec<Entity>, Vec<Entity>) {
        self.exorcisms.retain(|e| e.owner != fallen);
        self.spirits.retain(|s| s.owner != fallen);
        let (mut victims, mut casters) = (Vec::new(), Vec::new());
        self.siphons.retain(|lk| {
            if lk.caster == fallen {
                victims.push(lk.victim);
                false
            } else if lk.victim == fallen {
                casters.push(lk.caster);
                false
            } else {
                true
            }
        });
        (victims, casters)
    }

    /// Spawns a new Exorcism spirit if below [`MAX_DP_SPIRITS`].
    pub fn push_exorcism_spirit(
        &mut self,
        owner: Entity,
        team: Team,
        pos: Vec2,
        level: usize,
        spawn_slot: u8,
    ) {
        if self.spirits.len() >= MAX_DP_SPIRITS {
            return;
        }
        let idx = level.min(dotaoss_core::rules::EXORCISM_MIN_DAMAGE.len() - 1);
        let heading = Angle {
            brads: u16::from(spawn_slot).wrapping_mul(8192),
        };
        self.spirits.push(DpSpirit {
            owner,
            team,
            pos,
            heading,
            target: None,
            launched_from: pos,
            flies_on_to: None,
            returning: false,
            exorcism: true,
            finishing: false,
            speed: dotaoss_core::rules::EXORCISM_SPIRIT_SPEED,
            min_damage: dotaoss_core::rules::EXORCISM_MIN_DAMAGE[idx],
            max_damage: dotaoss_core::rules::EXORCISM_MAX_DAMAGE[idx],
            damage_fraction: 0,
            pending_heal: Fixed::ZERO,
            ticks_left: 0,
        });
    }

    /// Spawns `count` Witchcraft spirits aimed at `target` if below [`MAX_DP_SPIRITS`].
    pub fn push_witchcraft_spirits(
        &mut self,
        owner: Entity,
        team: Team,
        pos: Vec2,
        target: Entity,
        dmg: Damage,
        count: i32,
    ) {
        let (whole, damage_fraction) = dmg.parts();
        let ticks_left =
            dotaoss_core::rules::WITCHCRAFT_SPIRIT_DURATION_TICKS.min(u32::from(u16::MAX)) as u16;
        for _ in 0..count {
            if self.spirits.len() >= MAX_DP_SPIRITS {
                break;
            }
            self.spirits.push(DpSpirit {
                owner,
                team,
                pos,
                heading: Angle::default(),
                target: Some(target),
                launched_from: pos,
                flies_on_to: None,
                returning: false,
                exorcism: false,
                finishing: false,
                speed: dotaoss_core::rules::WITCHCRAFT_SPIRIT_SPEED,
                min_damage: whole,
                max_damage: whole,
                damage_fraction,
                pending_heal: Fixed::ZERO,
                ticks_left,
            });
        }
    }
}

impl DpSpirit {
    /// Distance bounds `(max_distance, give_up_distance)` for this spirit kind.
    pub const fn limits(&self) -> (i32, i32) {
        if self.exorcism {
            (
                dotaoss_core::rules::EXORCISM_MAX_DISTANCE,
                dotaoss_core::rules::EXORCISM_GIVE_UP_DISTANCE,
            )
        } else {
            (
                dotaoss_core::rules::WITCHCRAFT_MAX_DISTANCE,
                dotaoss_core::rules::WITCHCRAFT_GIVE_UP_DISTANCE,
            )
        }
    }

    /// World-unit step per tick for this spirit.
    pub fn step(&self) -> dotaoss_proto::Fixed {
        dotaoss_core::rules::units(
            (self.speed / dotaoss_core::rules::TICKS_PER_SECOND as i32).max(1),
        )
    }

    /// Ability inflictor for hits dealt by this spirit.
    pub const fn ability(&self) -> AbilityId {
        if self.exorcism {
            AbilityId::EXORCISM
        } else {
            AbilityId::WITCHCRAFT
        }
    }

    /// Rolls Physical damage for a hit. Against structures: Exorcism applies both its
    /// `50%` building penalty and the `50%` Hero-vs-Structure armor-class multiplier (`25%`).
    pub fn roll_damage(&self, structure: bool, roll: impl FnOnce(u32) -> u32) -> Damage {
        let whole = if self.max_damage > self.min_damage {
            self.min_damage + roll((self.max_damage - self.min_damage + 1) as u32) as i32
        } else {
            self.min_damage
        };
        let damage = Damage::from_parts(whole, self.damage_fraction);
        if !structure {
            damage
        } else if self.exorcism {
            damage
                .percent(dotaoss_core::rules::EXORCISM_BUILDING_PCT)
                .percent(50)
        } else {
            damage.percent(dotaoss_core::rules::WITCHCRAFT_BUILDING_PCT)
        }
    }

    /// Advances spirit lifetime & max-distance tether; returns `false` if spirit should despawn.
    pub fn keep_alive(&mut self, owner_pos: Vec2) -> bool {
        if !self.exorcism {
            if self.ticks_left <= 1 {
                return false;
            }
            self.ticks_left -= 1;
        }
        let (max_d, _) = self.limits();
        if !self
            .pos
            .within(owner_pos, dotaoss_core::rules::units(max_d))
        {
            if !self.exorcism {
                return false;
            }
            self.pos = owner_pos;
            self.flies_on_to = None;
            if !self.finishing {
                self.returning = false;
                self.target = None;
            }
        }
        true
    }

    /// Moves spirit toward `dest` by one tick; returns `true` if within `arrive_dist`.
    pub fn step_to(&mut self, dest: Vec2, arrive_dist: dotaoss_proto::Fixed) -> bool {
        self.pos = dotaoss_core::move_towards(self.pos, dest, self.step());
        self.pos.within(dest, arrive_dist)
    }

    /// Steers an Exorcism spirit toward `dest` with a bounded `turn_rate` (brads/tick).
    /// Scales forward pace down while turning sharply (heuristic throttle, not a direct live
    /// measurement) so the effective turning radius shrinks smoothly below arrival distance and
    /// every spirit reaches `dest` without orbit-locking.
    pub fn steer_toward(&mut self, dest: Vec2, arrive_dist: Fixed, turn_rate: u16) -> bool {
        if self.pos.within(dest, arrive_dist) {
            return true;
        }
        // Heuristic steering throttle: ramp forward pace linearly down to 50% at 90 deg off
        // course, and tighten inside 8 ticks of travel when > 45 deg off course (25% pace, 2x
        // turn rate) to prevent orbit lock.
        let quarter_turn_brads = 16_384;
        let eighth_turn_brads = 8_192;
        let max_turn_throttle_pct = 50;
        let close_turn_steps = 8;
        let close_speed_floor_pct = 25;
        let close_turn_rate_mult: u16 = 2;

        let base_step = self.step();
        let desired = dotaoss_core::facing_towards(self.pos, dest);
        let delta = dotaoss_core::angle_delta(self.heading, desired);
        let abs_delta = delta.abs();
        let mut pct =
            100 - (abs_delta.min(quarter_turn_brads) * max_turn_throttle_pct / quarter_turn_brads);
        let mut rate = turn_rate;
        if abs_delta > eighth_turn_brads
            && self
                .pos
                .within(dest, base_step.mul_ratio(close_turn_steps, 1))
        {
            pct = pct.min(close_speed_floor_pct);
            rate = turn_rate.saturating_mul(close_turn_rate_mult);
        }
        let step = base_step.mul_ratio(pct, 100);
        self.heading = dotaoss_core::turn_towards(self.heading, desired, rate);
        self.pos =
            dotaoss_core::clamp_to_map(dotaoss_core::point_ahead(self.pos, self.heading, step));
        self.pos.within(dest, arrive_dist)
    }

    /// Orbits smoothly around `owner_pos` at `orbit_radius` when no enemy target is in range.
    pub fn orbit_owner(&mut self, owner_pos: Vec2, orbit_radius: Fixed, turn_rate: u16) {
        // Heuristic ~60 deg CCW tangent lead around owner while idling.
        let idle_orbit_lead_brads: u16 = 10_923;
        let step = self.step();
        if self.pos != owner_pos {
            let radial = dotaoss_core::facing_towards(owner_pos, self.pos);
            let tangent_angle = Angle {
                brads: radial.brads.wrapping_add(idle_orbit_lead_brads),
            };
            let goal = dotaoss_core::point_ahead(owner_pos, tangent_angle, orbit_radius);
            let desired = dotaoss_core::facing_towards(self.pos, goal);
            self.heading = dotaoss_core::turn_towards(self.heading, desired, turn_rate);
        }
        self.pos =
            dotaoss_core::clamp_to_map(dotaoss_core::point_ahead(self.pos, self.heading, step));
    }

    /// Squared raw distance between two positions (for deterministic nearest-target selection).
    pub const fn dist_sq(a: Vec2, b: Vec2) -> i64 {
        let dx = a.x.raw as i64 - b.x.raw as i64;
        let dy = a.y.raw as i64 - b.y.raw as i64;
        dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy))
    }

    /// Resolves a spirit hitting its target at `at`: rolls damage, which Witchcraft heals of before
    /// anything takes from it, and starts the return. Witchcraft spirits strike in passing —
    /// flying on past their target as far as they came from `launched_from` (within owner tether)
    /// before turning back — whereas Exorcism spirits turn back immediately under turn-rate
    /// steering.
    pub fn on_hit(&mut self, structure: bool, at: Vec2, roll: impl FnOnce(u32) -> u32) -> Damage {
        let damage = self.roll_damage(structure, roll);
        if !self.exorcism {
            self.pending_heal = damage.health();
            let past = dotaoss_core::clamp_to_map(at + (at - self.launched_from));
            let reach = dotaoss_core::rules::units(self.limits().0);
            self.flies_on_to = past.within(self.launched_from, reach).then_some(past);
        } else {
            self.flies_on_to = None;
        }
        self.returning = true;
        self.target = None;
        damage
    }
}

impl DeathProphetState {
    #[allow(clippy::too_many_arguments)]
    pub fn push_siphon(
        &mut self,
        caster: Entity,
        victim: Entity,
        dps: i32,
        max_hp_pct: u8,
        attack_slow: i16,
        break_range: i32,
        since: u32,
        ticks_left: u16,
    ) {
        self.siphons.push(SiphonLink {
            caster,
            victim,
            dps,
            max_hp_pct,
            attack_slow,
            break_range,
            since,
            beats_done: 0,
            ticks_left,
        });
    }

    pub fn push_exorcism(&mut self, owner: Entity, level: u8, spirits_left: u8, ticks_left: u16) {
        self.exorcisms.push(ExorcismState {
            owner,
            level,
            spirits_left,
            spawn_accum: 0,
            damage_dealt: 0,
            ticks_left,
        });
    }

    pub fn add_exorcism_damage(&mut self, owner: Entity, dmg: Fixed) {
        if let Some(exo) = self.exorcisms.iter_mut().find(|e| e.owner == owner) {
            exo.damage_dealt = exo.damage_dealt.saturating_add(i64::from(dmg.raw));
        }
    }

    pub fn stolen_attack_speed(&self, caster: Entity) -> i32 {
        self.siphons
            .iter()
            .filter(|s| s.caster == caster)
            .map(|s| i32::from(s.attack_slow))
            .sum()
    }

    pub fn has_siphon(&self, caster: Entity, victim: Entity) -> bool {
        self.siphons
            .iter()
            .any(|s| s.caster == caster && s.victim == victim)
    }

    /// Recalls an active Exorcism swarm on Refresher recast: switches its active spirits to
    /// returning-heal mode instead of paying their heal immediately.
    pub fn recall_exorcism(&mut self, owner: Entity) -> Option<Fixed> {
        let idx = self.exorcisms.iter().position(|e| e.owner == owner)?;
        let old = self.exorcisms.remove(idx);
        self.begin_exorcism_return(owner, old.damage_dealt)
    }

    /// Switches surviving Exorcism spirits to returning-heal mode when 40s ends.
    /// Returns immediate fallback heal only if no Exorcism spirits remain.
    pub fn exorcism_heal(damage: i64) -> Fixed {
        let raw = damage.saturating_mul(i64::from(dotaoss_core::rules::EXORCISM_HEAL_PCT)) / 100;
        Fixed {
            raw: raw.min(i64::from(i32::MAX)) as i32,
        }
    }

    pub fn begin_exorcism_return(&mut self, owner: Entity, total_damage: i64) -> Option<Fixed> {
        let total_heal = Self::exorcism_heal(total_damage);
        let count = self
            .spirits
            .iter()
            .filter(|s| s.owner == owner && s.exorcism && !s.finishing)
            .count();
        if count == 0 {
            return Some(total_heal);
        }
        let base = total_heal.raw / count as i32;
        let rem = total_heal.raw % count as i32;
        let mut idx = 0i32;
        for sp in &mut self.spirits {
            if sp.owner == owner && sp.exorcism && !sp.finishing {
                sp.finishing = true;
                sp.returning = true;
                sp.flies_on_to = None;
                sp.target = None;
                sp.pending_heal = Fixed {
                    raw: base + i32::from(idx < rem),
                };
                idx += 1;
            }
        }
        None
    }

    pub fn has_exorcism_activity(&self, owner: Entity) -> bool {
        self.exorcisms.iter().any(|e| e.owner == owner)
            || self.spirits.iter().any(|s| s.owner == owner && s.exorcism)
    }
}

/// Builds a Crypt Swarm expanding-cone [`crate::game::GroundWave`].
#[allow(clippy::too_many_arguments)]
pub fn crypt_swarm_wave(
    owner: Entity,
    origin: Vec2,
    dir: (i32, i32),
    (start_radius, end_radius): (i32, i32),
    damage: i32,
    slow_pct: u8,
    slow_ticks: u16,
) -> crate::game::GroundWave {
    crate::game::GroundWave::new(
        owner,
        origin,
        dir,
        dotaoss_core::rules::CRYPT_SWARM_TRAVEL_RANGE,
        dotaoss_core::rules::CRYPT_SWARM_SPEED,
        crate::game::WaveShape::ExpandingCone {
            start_radius,
            end_radius,
        },
        crate::game::WavePayload::CryptSwarm {
            damage,
            slow_pct,
            slow_ticks,
        },
    )
}

impl SiphonLink {
    /// Advances one tick; returns `(new_beats, still_active)`.
    pub fn step(&mut self, tick: u32) -> (u8, bool) {
        if self.ticks_left == 0 {
            return (0, false);
        }
        let tb = siphon_target_beats(
            tick.saturating_sub(self.since),
            Some(u32::from(self.ticks_left)),
        );
        let beats = tb.saturating_sub(self.beats_done);
        self.beats_done = tb.max(self.beats_done);
        self.ticks_left -= 1;
        (beats, self.ticks_left > 0)
    }
}

impl ExorcismState {
    /// Advances one tick; returns `None` when Exorcism finishes, else `Some(spirits_to_spawn)`.
    pub fn step(&mut self) -> Option<u8> {
        if self.ticks_left <= 1 {
            return None;
        }
        let (spawned, nl, na) = exorcism_step_spawn(self.spirits_left, self.spawn_accum);
        self.spirits_left = nl;
        self.spawn_accum = na;
        self.ticks_left -= 1;
        Some(spawned)
    }
}

/// Target beat count for Spirit Siphon at `elapsed` ticks (`0.25s` interval, 24 total beats).
pub const fn siphon_target_beats(elapsed: u32, ticks_left: Option<u32>) -> u8 {
    let total = (dotaoss_core::rules::SPIRIT_SIPHON_DURATION_TICKS
        * dotaoss_core::rules::SPIRIT_SIPHON_BEATS_PER_SECOND
        / dotaoss_core::rules::TICKS_PER_SECOND) as u8;
    if matches!(ticks_left, Some(1)) {
        total
    } else {
        let b = (elapsed * dotaoss_core::rules::SPIRIT_SIPHON_BEATS_PER_SECOND
            / dotaoss_core::rules::TICKS_PER_SECOND) as u8;
        if b < total { b } else { total }
    }
}

/// Advances Exorcism spirit spawn accumulator by one tick; returns `(spawned, new_left, new_accum)`.
pub const fn exorcism_step_spawn(mut left: u8, mut accum: u8) -> (u8, u8, u8) {
    if left == 0 {
        return (0, 0, accum);
    }
    let rate = dotaoss_core::rules::TICKS_PER_SECOND as u8;
    accum = accum.saturating_add(dotaoss_core::rules::EXORCISM_SPAWNS_PER_SECOND as u8);
    let mut spawned = 0u8;
    while accum >= rate && left > 0 {
        accum -= rate;
        left -= 1;
        spawned += 1;
    }
    (spawned, left, accum)
}
