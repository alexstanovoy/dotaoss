//! Lich's abilities: Frost Blast, Frost Shield, Sinister Gaze, Ice Spire (Shard),
//! Chain Frost, and Death Charge innate.

use dotaoss_proto::{AbilityId, EffectId};

use crate::engine::Entity;
use crate::game::{ActionPhase, ActionState, Def, Modifier, World};

/// Dota's server (`wsb_per2`): Frost Shield first pulses the third tick after the cast takes
/// effect, a whole second ahead of its interval, and every second after.
pub const FROST_SHIELD_FIRST_PULSE_TICKS: u16 = 3;
/// Dota 7.42a Chain Frost bounce interval before launching at the next target (`0.2s` = 6 ticks).
pub const CHAIN_FROST_BOUNCE_DELAY_TICKS: u32 = 6;

/// Movement speed forced on a unit hypnotized by Lich's Sinister Gaze (`dist * destination% /
/// channel_duration`, truncated to whole units; Dota 7.42a build 6997).
pub fn sinister_gaze_move_speed<'a>(
    working: impl Iterator<Item = &'a Modifier>,
    modifiers: &crate::game::ModifierTable,
) -> Option<i32> {
    working
        .filter(|held| held.kind.effect_id() == EffectId::LICH_SINISTER_GAZE)
        .filter_map(|held| modifiers.cached_radius(held))
        .min()
}

impl World {
    pub fn is_own_ice_spire(&self, lich: Entity, unit: Entity) -> bool {
        self.alive(unit)
            && self.modifiers.get(unit).is_some_and(|m| {
                m.active().any(|h| {
                    h.source == Some(lich) && h.kind.effect_id() == EffectId::LICH_ICE_SPIRE
                })
            })
    }
    pub fn can_target_own_ice_spire(
        &self,
        caster: Entity,
        ability: AbilityId,
        unit: Entity,
    ) -> bool {
        matches!(ability, AbilityId::FROST_SHIELD | AbilityId::CHAIN_FROST)
            && self.is_own_ice_spire(caster, unit)
    }
    pub fn valid_lich_friendly_target(
        &self,
        caster: Entity,
        ability: AbilityId,
        on: Entity,
    ) -> bool {
        if self.team.get(on) != self.team.get(caster) {
            return false;
        }
        match ability {
            AbilityId::FROST_SHIELD => {
                // It goes on an invulnerable building, but on no unit that nothing reaches.
                self.can_target_own_ice_spire(caster, ability, on)
                    || self.kind.get(on).is_some_and(|&k| {
                        dotaoss_core::heroes::lich::FROST_SHIELD
                            .targets
                            .takes(k, true)
                            && (dotaoss_core::kind_def(k).structure
                                || !self.stats.get(on).is_some_and(|stats| stats.invulnerable))
                    })
            }
            AbilityId::DEATH_CHARGE => {
                on != caster
                    && self.kind.get(on).is_some_and(|&k| {
                        dotaoss_core::heroes::lich::DEATH_CHARGE
                            .targets
                            .takes(k, true)
                    })
                    && !self.def.get(on).is_some_and(|Def(d, _)| d.ancient)
            }
            _ => true,
        }
    }
    pub fn gazed_by_sinister_gaze(&self, unit: Entity) -> bool {
        self.working_modifiers(unit)
            .any(|h| h.kind.effect_id() == EffectId::LICH_SINISTER_GAZE)
    }
    pub fn is_channelling_scepter_gaze(&self, unit: Entity) -> bool {
        self.has_scepter(unit)
            && self.action.get(unit).is_some_and(|a| {
                matches!(
                    a.state,
                    ActionState::CastAbility {
                        slot,
                        phase: ActionPhase::During { .. },
                        ..
                    } if self.ability_in(unit, slot) == AbilityId::SINISTER_GAZE
                )
            })
    }
}
