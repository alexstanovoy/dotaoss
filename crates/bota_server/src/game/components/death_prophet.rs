//! World-level deterministic state for Death Prophet's spirits (Exorcism + Witchcraft),
//! Silence projectiles, and charge-based ability slots (Spirit Siphon + Shard Crypt Swarm).
//! Contributes zero bytes to `World`'s state hash when empty.

use bota_proto::{AbilityId, Team, Vec2};

use crate::engine::{Fnv, StateHash, state_hash};
use crate::game::Entity;

/// Maximum active spirits across a match (bounded safety cap).
pub const MAX_DP_SPIRITS: usize = 256;
/// Maximum in-flight Silence orbs across a match (bounded DoS cap).
pub const MAX_SILENCE_ORBS: usize = 64;

/// A Death Prophet spirit (either Exorcism or Witchcraft innate).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DpSpirit {
    pub owner: Entity,
    pub team: Team,
    pub pos: Vec2,
    pub target: Option<Entity>,
    pub returning: bool,
    pub exorcism: bool,
    /// Exorcism 40s duration ended: spirit is flying back to heal DP and despawn.
    pub finishing: bool,
    pub speed: i32,
    pub min_damage: i32,
    pub max_damage: i32,
    /// Pending damage (Witchcraft) or heal (finishing Exorcism) upon return to owner.
    pub pending_heal: i32,
    /// Remaining lifetime in ticks (used for Witchcraft spirits; 0 = unbounded for Exorcism).
    pub ticks_left: u16,
}

state_hash!(DpSpirit {
    owner,
    team,
    pos,
    target,
    returning,
    exorcism,
    finishing,
    speed,
    min_damage,
    max_damage,
    pending_heal,
    ticks_left
});

/// A point-targeted Silence projectile traveling to `target_pos`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SilenceOrb {
    pub owner: Entity,
    pub team: Team,
    pub pos: Vec2,
    pub target_pos: Vec2,
    pub radius: i32,
    pub duration_ticks: u32,
}

state_hash!(SilenceOrb {
    owner,
    team,
    pos,
    target_pos,
    radius,
    duration_ticks
});

/// Charge tracker for a hero ability (Spirit Siphon or Shard Crypt Swarm).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AbilityChargeSlot {
    pub owner: Entity,
    pub ability: AbilityId,
    pub charges: u8,
    pub max_charges: u8,
    pub recharge_left: u32,
}

state_hash!(AbilityChargeSlot {
    owner,
    ability,
    charges,
    max_charges,
    recharge_left
});

/// Active Spirit Siphon tether between `caster` and `victim`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

state_hash!(SiphonLink {
    caster,
    victim,
    dps,
    max_hp_pct,
    attack_slow,
    break_range,
    since,
    beats_done,
    ticks_left
});

/// Active Exorcism spirit swarm state on `owner`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExorcismState {
    pub owner: Entity,
    pub level: u8,
    pub spirits_left: u8,
    pub spawn_accum: u8,
    pub damage_dealt: i32,
    pub ticks_left: u16,
}

state_hash!(ExorcismState {
    owner,
    level,
    spirits_left,
    spawn_accum,
    damage_dealt,
    ticks_left
});

/// Match-scoped Death Prophet runtime state. Emits zero bytes to `StateHash` when empty so
/// matches without Death Prophet preserve identical digests.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeathProphetState {
    pub spirits: Vec<DpSpirit>,
    pub silence_orbs: Vec<SilenceOrb>,
    pub charges: Vec<AbilityChargeSlot>,
    pub siphons: Vec<SiphonLink>,
    pub exorcisms: Vec<ExorcismState>,
}

impl DeathProphetState {
    /// Syncs max charges and ticks recharge for `(owner, ability)`.
    /// Returns `true` when the ability recovers from 0 charges to 1 (unblocking cast cooldown).
    pub fn tick_charge(
        &mut self,
        owner: Entity,
        ability: AbilityId,
        max_charges: u8,
        restore: u32,
    ) -> bool {
        let Some(slot) = self
            .charges
            .iter_mut()
            .find(|s| s.owner == owner && s.ability == ability)
        else {
            self.charges.push(AbilityChargeSlot {
                owner,
                ability,
                charges: max_charges,
                max_charges,
                recharge_left: 0,
            });
            return false;
        };
        if max_charges > slot.max_charges {
            let was_zero = slot.charges == 0;
            slot.charges = slot
                .charges
                .saturating_add(max_charges - slot.max_charges)
                .min(max_charges);
            slot.max_charges = max_charges;
            if slot.charges >= slot.max_charges {
                slot.recharge_left = 0;
            }
            if was_zero && slot.charges > 0 {
                return true;
            }
        }
        if slot.charges < slot.max_charges {
            slot.recharge_left = if slot.recharge_left == 0 {
                restore
            } else {
                slot.recharge_left - 1
            };
            if slot.recharge_left == 0 {
                let was_zero = slot.charges == 0;
                slot.charges += 1;
                if slot.charges < slot.max_charges {
                    slot.recharge_left = restore;
                }
                return was_zero;
            }
        }
        false
    }

    /// Refills all tracked ability charge slots owned by `owner` (used by `-refresh` / Refresher).
    pub fn refresh_charges(&mut self, owner: Entity) {
        self.refresh_matching_charges(owner, |_| true);
    }

    pub(crate) fn refresh_matching_charges(
        &mut self,
        owner: Entity,
        allowed: impl Fn(AbilityId) -> bool,
    ) {
        for slot in &mut self.charges {
            if slot.owner == owner && allowed(slot.ability) {
                slot.charges = slot.max_charges;
                slot.recharge_left = 0;
            }
        }
    }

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

    /// Spends one charge for `(owner, ability)`; returns `(charges_left, recharge_left)`.
    pub fn spend_charge(
        &mut self,
        owner: Entity,
        ability: AbilityId,
        max_charges: u8,
        restore: u32,
    ) -> Option<(u8, u32)> {
        let idx = match self
            .charges
            .iter()
            .position(|s| s.owner == owner && s.ability == ability)
        {
            Some(i) => i,
            None => {
                self.charges.push(AbilityChargeSlot {
                    owner,
                    ability,
                    charges: max_charges,
                    max_charges,
                    recharge_left: 0,
                });
                self.charges.len() - 1
            }
        };
        let slot = &mut self.charges[idx];
        if max_charges > slot.max_charges {
            slot.charges = slot
                .charges
                .saturating_add(max_charges - slot.max_charges)
                .min(max_charges);
            slot.max_charges = max_charges;
        }
        if slot.charges == 0 {
            return None;
        }
        slot.charges -= 1;
        if slot.recharge_left == 0 && slot.charges < slot.max_charges {
            slot.recharge_left = restore;
        }
        Some((slot.charges, slot.recharge_left))
    }

    /// Advances all Silence orbs by `step` and returns those that reached their target point.
    pub fn advance_silence_orbs(&mut self, step: bota_proto::Fixed) -> Vec<SilenceOrb> {
        if self.silence_orbs.is_empty() {
            return Vec::new();
        }
        let mut arrived = Vec::new();
        for mut orb in std::mem::take(&mut self.silence_orbs) {
            orb.pos = bota_core::move_towards(orb.pos, orb.target_pos, step);
            if orb.pos == orb.target_pos {
                arrived.push(orb);
            } else {
                self.silence_orbs.push(orb);
            }
        }
        arrived
    }

    /// Spawns a new Exorcism spirit if below [`MAX_DP_SPIRITS`].
    pub fn push_exorcism_spirit(&mut self, owner: Entity, team: Team, pos: Vec2, level: usize) {
        if self.spirits.len() >= MAX_DP_SPIRITS {
            return;
        }
        let idx = level.min(bota_core::rules::EXORCISM_MIN_DAMAGE.len() - 1);
        self.spirits.push(DpSpirit {
            owner,
            team,
            pos,
            target: None,
            returning: false,
            exorcism: true,
            finishing: false,
            speed: bota_core::rules::EXORCISM_SPIRIT_SPEED,
            min_damage: bota_core::rules::EXORCISM_MIN_DAMAGE[idx],
            max_damage: bota_core::rules::EXORCISM_MAX_DAMAGE[idx],
            pending_heal: 0,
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
        dmg: i32,
        count: i32,
    ) {
        let ticks_left =
            bota_core::rules::WITCHCRAFT_SPIRIT_DURATION_TICKS.min(u32::from(u16::MAX)) as u16;
        for _ in 0..count {
            if self.spirits.len() >= MAX_DP_SPIRITS {
                break;
            }
            self.spirits.push(DpSpirit {
                owner,
                team,
                pos,
                target: Some(target),
                returning: false,
                exorcism: false,
                finishing: false,
                speed: bota_core::rules::WITCHCRAFT_ATTACK_SPIRIT_SPEED,
                min_damage: dmg,
                max_damage: dmg,
                pending_heal: 0,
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
                bota_core::rules::EXORCISM_MAX_DISTANCE,
                bota_core::rules::EXORCISM_GIVE_UP_DISTANCE,
            )
        } else {
            (
                bota_core::rules::WITCHCRAFT_MAX_DISTANCE,
                bota_core::rules::WITCHCRAFT_GIVE_UP_DISTANCE,
            )
        }
    }

    /// World-unit step per tick for this spirit.
    pub fn step(&self) -> bota_proto::Fixed {
        bota_core::rules::units((self.speed / bota_core::rules::TICKS_PER_SECOND as i32).max(1))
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
    pub fn roll_damage(&self, structure: bool, roll: impl FnOnce(u32) -> u32) -> i32 {
        let mut dmg = if self.max_damage > self.min_damage {
            self.min_damage + roll((self.max_damage - self.min_damage + 1) as u32) as i32
        } else {
            self.min_damage
        };
        if structure {
            dmg = if self.exorcism {
                (i64::from(dmg) * i64::from(bota_core::rules::EXORCISM_BUILDING_PCT) * 50 / 10_000)
                    as i32
            } else {
                (i64::from(dmg) * i64::from(bota_core::rules::WITCHCRAFT_BUILDING_PCT) / 100) as i32
            };
        }
        dmg
    }

    /// Witchcraft return heal amount (`50%` of pending dealt damage).
    pub const fn witchcraft_heal(&self) -> i32 {
        (self.pending_heal as i64 * bota_core::rules::WITCHCRAFT_HEAL_PCT as i64 / 100) as i32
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
        if !self.pos.within(owner_pos, bota_core::rules::units(max_d)) {
            if !self.exorcism {
                return false;
            }
            self.pos = owner_pos;
            if !self.finishing {
                self.returning = false;
                self.target = None;
            }
        }
        true
    }

    /// Moves spirit toward `dest` by one tick; returns `true` if within `arrive_dist`.
    pub fn step_to(&mut self, dest: Vec2, arrive_dist: bota_proto::Fixed) -> bool {
        self.pos = bota_core::move_towards(self.pos, dest, self.step());
        self.pos.within(dest, arrive_dist)
    }

    /// Squared raw distance between two positions (for deterministic nearest-target selection).
    pub const fn dist_sq(a: Vec2, b: Vec2) -> i64 {
        let dx = a.x.raw as i64 - b.x.raw as i64;
        let dy = a.y.raw as i64 - b.y.raw as i64;
        dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy))
    }

    /// Resolves a spirit hitting its target: rolls damage, updates Witchcraft heal, starts return.
    pub fn on_hit(&mut self, structure: bool, roll: impl FnOnce(u32) -> u32) -> i32 {
        let dmg = self.roll_damage(structure, roll);
        if dmg > 0 && !self.exorcism {
            self.pending_heal = self.pending_heal.saturating_add(dmg);
        }
        self.returning = true;
        self.target = None;
        dmg
    }
}

impl DeathProphetState {
    pub fn push_silence_orb(
        &mut self,
        owner: Entity,
        team: Team,
        pos: Vec2,
        target_pos: Vec2,
        radius: i32,
        duration_ticks: u32,
    ) {
        if self.silence_orbs.len() >= MAX_SILENCE_ORBS {
            self.silence_orbs.remove(0);
        }
        self.silence_orbs.push(SilenceOrb {
            owner,
            team,
            pos,
            target_pos,
            radius,
            duration_ticks,
        });
    }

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

    pub fn add_exorcism_damage(&mut self, owner: Entity, dmg: i32) {
        if let Some(exo) = self.exorcisms.iter_mut().find(|e| e.owner == owner) {
            exo.damage_dealt = exo.damage_dealt.saturating_add(dmg);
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

    pub fn take_exorcism(&mut self, owner: Entity) -> Option<i32> {
        let mut returning_heal = 0i32;
        self.spirits.retain(|s| {
            if s.owner == owner && s.exorcism {
                if s.finishing {
                    returning_heal = returning_heal.saturating_add(s.pending_heal);
                }
                false
            } else {
                true
            }
        });
        let active_heal = self
            .exorcisms
            .iter()
            .position(|e| e.owner == owner)
            .map(|i| bota_core::exorcism_end_heal(self.exorcisms.remove(i).damage_dealt));
        match (active_heal, returning_heal > 0) {
            (Some(a), _) => Some(a.saturating_add(returning_heal)),
            (None, true) => Some(returning_heal),
            (None, false) => None,
        }
    }

    /// Switches surviving Exorcism spirits to returning-heal mode when 40s ends.
    /// Returns immediate fallback heal only if no Exorcism spirits remain.
    pub fn begin_exorcism_return(&mut self, owner: Entity, total_damage: i32) -> Option<i32> {
        let total_heal = bota_core::exorcism_end_heal(total_damage);
        let count = self
            .spirits
            .iter()
            .filter(|s| s.owner == owner && s.exorcism && !s.finishing)
            .count();
        if count == 0 {
            return Some(total_heal);
        }
        let base = total_heal / count as i32;
        let rem = total_heal % count as i32;
        let mut idx = 0i32;
        for sp in &mut self.spirits {
            if sp.owner == owner && sp.exorcism && !sp.finishing {
                sp.finishing = true;
                sp.returning = true;
                sp.target = None;
                sp.pending_heal = base + i32::from(idx < rem);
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
    aoe_bonus: i32,
    damage: i32,
    damage_amp_bp: i32,
    slow_pct: u8,
    slow_ticks: u16,
) -> crate::game::GroundWave {
    crate::game::GroundWave {
        owner,
        origin,
        dir_x_milli: dir.0,
        dir_y_milli: dir.1,
        traveled: 0,
        max_distance: bota_core::rules::CRYPT_SWARM_TRAVEL_RANGE,
        speed: bota_core::rules::CRYPT_SWARM_SPEED,
        shape: crate::game::WaveShape::ExpandingCone {
            start_radius: bota_core::widened(bota_core::rules::CRYPT_SWARM_START_RADIUS, aoe_bonus),
            end_radius: bota_core::widened(bota_core::rules::CRYPT_SWARM_END_RADIUS, aoe_bonus),
        },
        pierces_immunity: false,
        struck: Vec::new(),
        payload: crate::game::WavePayload::CryptSwarm {
            damage,
            damage_amp_bp,
            slow_pct,
            slow_ticks,
        },
    }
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
    let total = (bota_core::rules::SPIRIT_SIPHON_DURATION_TICKS
        * bota_core::rules::SPIRIT_SIPHON_BEATS_PER_SECOND
        / bota_core::rules::TICKS_PER_SECOND) as u8;
    if matches!(ticks_left, Some(1)) {
        total
    } else {
        let b = (elapsed * bota_core::rules::SPIRIT_SIPHON_BEATS_PER_SECOND
            / bota_core::rules::TICKS_PER_SECOND) as u8;
        if b < total { b } else { total }
    }
}

/// Advances Exorcism spirit spawn accumulator by one tick; returns `(spawned, new_left, new_accum)`.
pub const fn exorcism_step_spawn(mut left: u8, mut accum: u8) -> (u8, u8, u8) {
    if left == 0 {
        return (0, 0, accum);
    }
    let rate = bota_core::rules::TICKS_PER_SECOND as u8;
    accum = accum.saturating_add(bota_core::rules::EXORCISM_SPAWNS_PER_SECOND as u8);
    let mut spawned = 0u8;
    while accum >= rate && left > 0 {
        accum -= rate;
        left -= 1;
        spawned += 1;
    }
    (spawned, left, accum)
}

impl StateHash for DeathProphetState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if !self.spirits.is_empty() {
            fnv.u8(0xec);
            self.spirits.state_hash(fnv);
        }
        if !self.silence_orbs.is_empty() {
            fnv.u8(0xd5);
            self.silence_orbs.state_hash(fnv);
        }
        if !self.charges.is_empty() {
            fnv.u8(0xd6);
            self.charges.state_hash(fnv);
        }
        if !self.siphons.is_empty() {
            fnv.u8(0xd7);
            self.siphons.state_hash(fnv);
        }
        if !self.exorcisms.is_empty() {
            fnv.u8(0xd8);
            self.exorcisms.state_hash(fnv);
        }
    }
}

#[cfg(test)]
impl crate::engine::Specimen for DeathProphetState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            spirits: vec![DpSpirit {
                owner: crate::engine::Specimen::high(),
                team: Team::Radiant,
                pos: Vec2::ZERO,
                target: Some(crate::engine::Specimen::low()),
                returning: false,
                exorcism: true,
                finishing: false,
                speed: 525,
                min_damage: 62,
                max_damage: 68,
                pending_heal: 0,
                ticks_left: 0,
            }],
            silence_orbs: vec![SilenceOrb {
                owner: crate::engine::Specimen::high(),
                team: Team::Radiant,
                pos: Vec2::ZERO,
                target_pos: Vec2::from_ints(500, 0),
                radius: 450,
                duration_ticks: 105,
            }],
            charges: vec![AbilityChargeSlot {
                owner: crate::engine::Specimen::high(),
                ability: AbilityId::SPIRIT_SIPHON,
                charges: 2,
                max_charges: 4,
                recharge_left: 300,
            }],
            siphons: vec![SiphonLink {
                caster: crate::engine::Specimen::high(),
                victim: crate::engine::Specimen::low(),
                dps: 50,
                max_hp_pct: 2,
                attack_slow: 120,
                break_range: 750,
                since: 1,
                beats_done: 0,
                ticks_left: 180,
            }],
            exorcisms: vec![ExorcismState {
                owner: crate::engine::Specimen::high(),
                level: 0,
                spirits_left: 10,
                spawn_accum: 0,
                damage_dealt: 0,
                ticks_left: 1200,
            }],
        }
    }
}
