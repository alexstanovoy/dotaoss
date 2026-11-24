//! World-level deterministic state for Viper's in-flight Nethertoxin projectiles, active
//! Nethertoxin ground pools, active Nose Dive flights, and Scepter Nethertoxin boost ramp.
//! Contributes zero bytes to `World`'s state hash when empty.

use bota_proto::{Team, Vec2};

use crate::engine::{Fnv, StateHash, state_hash};
use crate::game::Entity;

/// Maximum in-flight Nethertoxin projectiles across a match (bounded DoS cap).
pub const MAX_NETHERTOXIN_SHOTS: usize = 64;
/// Maximum active Nethertoxin ground pools across a match (bounded DoS cap).
pub const MAX_NETHERTOXIN_POOLS: usize = 64;

/// An active Nethertoxin ground pool.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NethertoxinPool {
    pub owner: Entity,
    pub team: Team,
    pub pos: Vec2,
    pub radius: i32,
    pub expand_step: i32,
    pub expand_interval: u16,
    pub expand_elapsed: u16,
    pub ticks_left: u16,
    pub min_dps: i32,
    pub max_dps: i32,
    pub attack_slow: u8,
    pub damage_amp_bp: i32,
}

state_hash!(NethertoxinPool {
    owner,
    team,
    pos,
    radius,
    expand_step,
    expand_interval,
    expand_elapsed,
    ticks_left,
    min_dps,
    max_dps,
    attack_slow,
    damage_amp_bp
});

/// An in-flight Nethertoxin projectile travelling to `pool.pos`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NethertoxinShot {
    pub pos: Vec2,
    pub pool: NethertoxinPool,
}

state_hash!(NethertoxinShot { pos, pool });

/// An active Aghanim's Scepter Nose Dive flight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoseDiveFlight {
    pub owner: Entity,
    pub team: Team,
    pub target: Vec2,
    pub radius: i32,
}

state_hash!(NoseDiveFlight {
    owner,
    team,
    target,
    radius
});

/// Per-Viper Scepter Corrosive Skin ramp while standing in his own Nethertoxin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CorrosiveBoost {
    pub viper: Entity,
    pub ticks: u16,
}

state_hash!(CorrosiveBoost { viper, ticks });

/// Match-scoped Viper runtime state. Emits zero bytes to `StateHash` when empty so
/// matches without Viper preserve identical digests.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ViperState {
    pub shots: Vec<NethertoxinShot>,
    pub pools: Vec<NethertoxinPool>,
    pub dives: Vec<NoseDiveFlight>,
    pub corrosive_boosts: Vec<CorrosiveBoost>,
}

impl NethertoxinPool {
    /// Advances the L25 expanding-radius timer by one tick.
    pub fn step_expand(&mut self) {
        if self.expand_step > 0 && self.expand_interval > 0 {
            self.expand_elapsed = self.expand_elapsed.saturating_add(1);
            if self.expand_elapsed >= self.expand_interval {
                self.expand_elapsed = 0;
                self.radius = self.radius.saturating_add(self.expand_step);
            }
        }
    }

    /// Computes the next `ViperNethertoxin` modifier state and half-second beat damage for a victim.
    pub fn step_victim(&self, prev: Option<(u16, u8)>) -> (bota_core::ModifierKind, i32) {
        let (el, bt) = prev.unwrap_or((0, 0));
        let elapsed_ticks = el
            .saturating_add(1)
            .min(bota_core::rules::NETHERTOXIN_MAX_DURATION_TICKS);
        let mut beat_ticks = bt.saturating_add(1);
        let dmg = if beat_ticks >= bota_core::rules::NETHERTOXIN_TICK_INTERVAL_TICKS {
            beat_ticks = 0;
            bota_core::nethertoxin_dps(self.min_dps, self.max_dps, elapsed_ticks) / 2
        } else {
            0
        };
        let kind = bota_core::ModifierKind::ViperNethertoxin {
            min_dps: self.min_dps,
            max_dps: self.max_dps,
            attack_slow: self.attack_slow,
            elapsed_ticks,
            beat_ticks,
            damage_amp_bp: self.damage_amp_bp,
        };
        (kind, dmg)
    }
}

impl ViperState {
    /// Current Scepter Corrosive Skin ramp ticks (`0..=120`) for `viper`.
    pub fn boost_ticks(&self, viper: Entity) -> u16 {
        self.corrosive_boosts
            .iter()
            .find(|b| b.viper == viper)
            .map_or(0, |b| b.ticks)
    }

    /// Current Scepter Corrosive Skin bonus percent (`0..=max_pct`) scaled over `ramp` ticks.
    pub fn boost_pct(&self, viper: Entity, max_pct: i32, ramp: u32) -> i32 {
        let cap = ramp.max(1);
        let ticks = u32::from(self.boost_ticks(viper)).min(cap);
        (i64::from(max_pct) * i64::from(ticks) / i64::from(cap)) as i32
    }

    /// Clears transient dive and boost entries for a detaching unit.
    pub fn clear_unit(&mut self, unit: Entity) {
        self.dives.retain(|d| d.owner != unit);
        self.corrosive_boosts.retain(|b| b.viper != unit);
    }

    /// Updates Scepter Corrosive Skin Nethertoxin ramp counters for the active `vipers`.
    pub fn sync_boosts(&mut self, vipers: &[Entity], cap: u16) {
        self.corrosive_boosts.retain(|b| vipers.contains(&b.viper));
        for &viper in vipers {
            if let Some(entry) = self.corrosive_boosts.iter_mut().find(|b| b.viper == viper) {
                entry.ticks = entry.ticks.saturating_add(1).min(cap);
            } else {
                self.corrosive_boosts
                    .push(CorrosiveBoost { viper, ticks: 1 });
            }
        }
    }

    /// Pushes an in-flight Nethertoxin shot, evicting the oldest if at [`MAX_NETHERTOXIN_SHOTS`].
    pub fn push_shot(&mut self, shot: NethertoxinShot) {
        if self.shots.len() >= MAX_NETHERTOXIN_SHOTS {
            self.shots.remove(0);
        }
        self.shots.push(shot);
    }

    /// Pushes an active Nethertoxin ground pool, evicting the oldest if at [`MAX_NETHERTOXIN_POOLS`].
    pub fn push_pool(&mut self, pool: NethertoxinPool) {
        if self.pools.len() >= MAX_NETHERTOXIN_POOLS {
            self.pools.remove(0);
        }
        self.pools.push(pool);
    }

    /// Advances all in-flight Nethertoxin shots by `step`, promoting arrivals to ground pools.
    pub fn advance_shots(&mut self, step: bota_proto::Fixed) {
        for mut shot in std::mem::take(&mut self.shots) {
            shot.pos = bota_core::move_towards(shot.pos, shot.pool.pos, step);
            if shot.pos == shot.pool.pos {
                self.push_pool(shot.pool);
            } else {
                self.shots.push(shot);
            }
        }
    }

    /// Extracts `(ability, since, damage, amp_bp, pierces_immunity)` for Viper's 1.0s DoTs.
    pub fn dot_beat(
        kind: bota_core::ModifierKind,
        is_building: bool,
    ) -> Option<(bota_proto::AbilityId, u32, i32, i32, bool)> {
        use bota_core::ModifierKind as Mk;
        use bota_proto::AbilityId;
        match kind {
            Mk::ViperPoisonAttack {
                stacks,
                dps_milli,
                building_dmg_pct,
                since,
                damage_amp_bp,
                ..
            } => {
                let mut d = (i64::from(dps_milli) * i64::from(stacks) / 1000) as i32;
                if is_building {
                    d = d * i32::from(building_dmg_pct) / 100;
                }
                Some((
                    AbilityId::POISON_ATTACK,
                    since,
                    d,
                    damage_amp_bp,
                    is_building,
                ))
            }
            Mk::CorrosiveSkinSlow {
                dps,
                since,
                damage_amp_bp,
                ..
            } => Some((AbilityId::CORROSIVE_SKIN, since, dps, damage_amp_bp, false)),
            Mk::ViperStrike {
                dps,
                since,
                damage_amp_bp,
                ..
            } => Some((AbilityId::VIPER_STRIKE, since, dps, damage_amp_bp, true)),
            _ => None,
        }
    }

    /// Reads existing `(stacks, since)` of `ViperPoisonAttack` on `mods`.
    pub fn poison_state(mods: Option<&crate::game::Modifiers>) -> Option<(u8, u32)> {
        mods?.active().find_map(|h| match h.kind {
            bota_core::ModifierKind::ViperPoisonAttack { stacks, since, .. } => {
                Some((stacks, since))
            }
            _ => None,
        })
    }

    /// Reads existing `since` tick of `CorrosiveSkinSlow` on `mods`.
    pub fn corrosive_since(mods: Option<&crate::game::Modifiers>) -> Option<u32> {
        mods?.active().find_map(|h| match h.kind {
            bota_core::ModifierKind::CorrosiveSkinSlow { since, .. } => Some(since),
            _ => None,
        })
    }

    /// Reads existing `(elapsed_ticks, beat_ticks)` of `ViperNethertoxin` on `mods`.
    pub fn nethertoxin_state(mods: Option<&crate::game::Modifiers>) -> Option<(u16, u8)> {
        mods?.active().find_map(|h| match h.kind {
            bota_core::ModifierKind::ViperNethertoxin {
                elapsed_ticks,
                beat_ticks,
                ..
            } => Some((elapsed_ticks, beat_ticks)),
            _ => None,
        })
    }
}

impl StateHash for ViperState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if !self.shots.is_empty() {
            fnv.u8(0xd0);
            self.shots.state_hash(fnv);
        }
        if !self.pools.is_empty() {
            fnv.u8(0xd1);
            self.pools.state_hash(fnv);
        }
        if !self.dives.is_empty() {
            fnv.u8(0xd2);
            self.dives.state_hash(fnv);
        }
        if !self.corrosive_boosts.is_empty() {
            fnv.u8(0xd3);
            self.corrosive_boosts.state_hash(fnv);
        }
    }
}

#[cfg(test)]
impl crate::engine::Specimen for ViperState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        let pool = NethertoxinPool {
            owner: crate::engine::Specimen::high(),
            team: Team::Radiant,
            pos: Vec2::from_ints(500, 0),
            radius: 400,
            expand_step: 25,
            expand_interval: 15,
            expand_elapsed: 5,
            ticks_left: 180,
            min_dps: 45,
            max_dps: 125,
            attack_slow: 60,
            damage_amp_bp: 10_000,
        };
        Self {
            shots: vec![NethertoxinShot {
                pos: Vec2::ZERO,
                pool,
            }],
            pools: vec![pool],
            dives: vec![NoseDiveFlight {
                owner: crate::engine::Specimen::high(),
                team: Team::Radiant,
                target: Vec2::from_ints(600, 0),
                radius: 500,
            }],
            corrosive_boosts: vec![CorrosiveBoost {
                viper: crate::engine::Specimen::high(),
                ticks: 60,
            }],
        }
    }
}
