//! Bane (`npc_dota_hero_bane`): Enfeeble, Brain Sap, Nightmare / Nightmare End,
//! Fiend's Grip, and Ichor of Nyctasha (innate).

use dotaoss_proto::EffectId as Ef;

use crate::engine::{Entity, Specimen, StateHash};
use crate::game::{CastOrigin, IdleState, World, retain_state};

use dotaoss_core::heroes::bane::data::{BANE_ENFEEBLE_V, BANE_ICHOR_OF_NYCTASHA_V};

pub const MAX_FIENDS_GRIPS: usize = 16;
pub const MAX_FIENDS_GRIP_ILLUSIONS: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct FiendsGripEntry {
    pub caster: Entity,
    pub victim: Entity,
    pub instance: u32,
    pub expires: u32,
    pub tick_interval: u16,
    pub next_tick_at: u32,
    pub tick_damage: i32,
    pub mana_drain_milli_per_tick: i32,
    pub origin: CastOrigin,
    pub caster_channeling: bool,
    pub illusions: Vec<Entity>,
}

/// Active Bane runtime state (Fiend's Grip channels + Scepter illusions,
/// and transient Brain Sap primary-target tracking).
/// Empty by default, contributing zero bytes to `StateHash` when unused.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0x75)]
pub struct BaneState {
    pub grips: Vec<FiendsGripEntry>,
    pub brain_sap_primaries: Vec<(Entity, Entity)>,
}

impl World {
    pub fn terror_resistance_bp(&self, victim: Entity, source: Entity) -> i32 {
        let debuff_immune = self.is_debuff_immune(victim);
        let stacks = self
            .modifiers
            .get(victim)
            .and_then(|mods| {
                mods.active().find(|held| {
                    held.kind.effect_id() == Ef::BANE_ICHOR_DEBUFF
                        && held.source == Some(source)
                        && !crate::game::modifier_suppressed_by_immunity(held, debuff_immune)
                })
            })
            .and_then(|held| held.kind.stacks())
            .unwrap_or(0);
        let per_stack = BANE_ICHOR_OF_NYCTASHA_V.status_resistance.first().int();
        i32::try_from(stacks).unwrap_or(0) * per_stack * 100
    }
    /// Percentage cast range reduction currently applied to `unit` by an active (non-suppressed)
    /// Bane Enfeeble debuff (`0` when not affected).
    pub fn enfeeble_cast_range_reduction_pct(&self, unit: Entity) -> i32 {
        let spell_immune = self.stats.get(unit).is_some_and(|s| s.spell_immune);
        let Some(source) = self.modifiers.get(unit).and_then(|m| {
            m.active().find_map(|h| {
                (h.kind.effect_id() == Ef::BANE_ENFEEBLE
                    && !crate::game::modifier_suppressed_by_immunity(h, spell_immune))
                .then_some(h.source)
            })
        }) else {
            return 0;
        };
        let base = BANE_ENFEEBLE_V.cast_reduction.first().int();
        match source {
            Some(src) if self.entities.contains(src) => {
                self.lv_int(src, &BANE_ENFEEBLE_V.cast_reduction, 0)
            }
            _ => base,
        }
        .clamp(0, 95)
    }
    pub fn has_live_nightmare(&self, caster: Entity) -> bool {
        self.nightmare_on(caster).is_some()
            || self.modifiers.iter().any(|(_, row)| {
                row.active().any(|held| {
                    held.source == Some(caster) && held.kind.effect_id() == Ef::BANE_NIGHTMARE
                })
            })
    }
    pub fn teardown_grips(&mut self, mut ends: impl FnMut(&FiendsGripEntry) -> bool) {
        retain_state!(self.bane.grips, |grip| {
            if ends(grip) {
                self.release_grip(grip);
                false
            } else {
                true
            }
        });
    }
}
