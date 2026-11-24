//! World-level deterministic state for Crystal Maiden's Scepter Freezing Field dwell timers
//! and Shard Crystal Clone slides. Contributes zero bytes to `World`'s state hash when empty.

use bota_core::{Buff, ModifierKind, Stat};
use bota_proto::EffectId;

use crate::engine::{Fnv, StateHash, state_hash};
use crate::game::Entity;

/// Maximum concurrent Crystal Clone hops across a match (bounded DoS cap).
pub const MAX_CLONE_HOPS: usize = 64;

/// Constructs a `StatBuff` modifier kind for Crystal Maiden's slows and aura.
pub fn cm_stat_buff(effect: EffectId, stats: &[(Stat, i32)], undispellable: bool) -> ModifierKind {
    ModifierKind::StatBuff {
        effect,
        buff: Buff::flat(stats),
        undispellable,
    }
}

/// Constructs Glacial Guard's physical damage barrier modifier kind.
pub fn glacial_guard_barrier(left: i32) -> ModifierKind {
    ModifierKind::Barrier {
        effect: EffectId::CRYSTAL_NOVA_BARRIER,
        dispel: bota_core::Dispel::Basic,
        kind: bota_core::BarrierKind::Physical,
        remaining: left,
    }
}

/// Constructs a Frostbite modifier kind.
pub fn frostbite_mod(tick_damage: i32, since: u32, damage_amp_bp: i32) -> ModifierKind {
    ModifierKind::Frostbite {
        tick_damage,
        beats_done: 0,
        since,
        damage_amp_bp,
    }
}

/// Constructs an active Freezing Field modifier kind.
pub fn freezing_field_mod(
    level: u8,
    since: u32,
    scepter: bool,
    damage: i32,
    damage_amp_bp: i32,
) -> ModifierKind {
    ModifierKind::FreezingField {
        level,
        since,
        explosions_done: 0,
        scepter,
        damage,
        damage_amp_bp,
    }
}

/// Tracks how many consecutive ticks an enemy has stood inside a Scepter Freezing Field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FreezingFieldDwell {
    pub caster: Entity,
    pub target: Entity,
    pub ticks_inside: u16,
}

state_hash!(FreezingFieldDwell {
    caster,
    target,
    ticks_inside
});

/// Active Crystal Clone slide on Crystal Maiden (`275` units over `0.3s` = `9` ticks).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CrystalCloneHop {
    pub unit: Entity,
    pub dir_brads: u16,
    pub distance: i32,
    pub total_ticks: u16,
    pub step_done: u16,
}

state_hash!(CrystalCloneHop {
    unit,
    dir_brads,
    distance,
    total_ticks,
    step_done
});

impl CrystalCloneHop {
    pub fn new(unit: Entity, dir_brads: u16, distance: i32, total_ticks: u16) -> Self {
        Self {
            unit,
            dir_brads,
            distance,
            total_ticks,
            step_done: 0,
        }
    }

    /// Returns the world-unit step for this tick and advances `step_done`.
    pub fn next_delta(&mut self) -> Option<i32> {
        if self.total_ticks == 0 || self.step_done >= self.total_ticks {
            return None;
        }
        let (d, t, s) = (
            i64::from(self.distance),
            i64::from(self.total_ticks),
            i64::from(self.step_done),
        );
        self.step_done += 1;
        Some((d * (s + 1) / t - d * s / t) as i32)
    }
}

/// Match-scoped Crystal Maiden runtime state. Emits zero bytes to `StateHash` when empty so
/// matches without Crystal Maiden preserve identical digests.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CrystalMaidenState {
    pub freezing_field_dwell: Vec<FreezingFieldDwell>,
    pub clone_hops: Vec<CrystalCloneHop>,
}

impl CrystalMaidenState {
    /// Advances Scepter Freezing Field dwell timers and returns enemies reaching `limit` ticks.
    pub fn advance_dwell(&mut self, caster: Entity, enemies: &[Entity], limit: u16) -> Vec<Entity> {
        if limit == 0 {
            return Vec::new();
        }
        self.freezing_field_dwell
            .retain(|d| d.caster != caster || enemies.contains(&d.target));
        let mut due = Vec::new();
        for &target in enemies {
            if let Some(d) = self
                .freezing_field_dwell
                .iter_mut()
                .find(|d| d.caster == caster && d.target == target)
            {
                d.ticks_inside = d.ticks_inside.saturating_add(1);
                if d.ticks_inside >= limit {
                    d.ticks_inside = 0;
                    due.push(target);
                }
            } else {
                self.freezing_field_dwell.push(FreezingFieldDwell {
                    caster,
                    target,
                    ticks_inside: 1,
                });
            }
        }
        due
    }
}

impl StateHash for CrystalMaidenState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if !self.freezing_field_dwell.is_empty() {
            fnv.u8(0xe8);
            self.freezing_field_dwell.state_hash(fnv);
        }
        if !self.clone_hops.is_empty() {
            fnv.u8(0xe9);
            self.clone_hops.state_hash(fnv);
        }
    }
}

#[cfg(test)]
impl crate::engine::Specimen for CrystalMaidenState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            freezing_field_dwell: vec![FreezingFieldDwell {
                caster: crate::engine::Specimen::high(),
                target: crate::engine::Specimen::high(),
                ticks_inside: 45,
            }],
            clone_hops: vec![CrystalCloneHop {
                unit: crate::engine::Specimen::high(),
                dir_brads: 8192,
                distance: 275,
                total_ticks: 9,
                step_done: 3,
            }],
        }
    }
}
