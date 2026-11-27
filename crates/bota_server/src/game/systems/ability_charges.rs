use bota_core::Lv;
use bota_core::heroes::{ember_spirit::data::*, void_spirit::data::*};
use bota_proto::AbilityId;

use crate::engine::{Fnv, Specimen, StateHash};
use crate::game::{AbilityState, CooldownAdjust, Entity, World};

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
struct Recharge {
    unit: Entity,
    ability: AbilityId,
    spent: u8,
    left: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen)]
pub struct AbilityCharges(Vec<Recharge>);

impl StateHash for AbilityCharges {
    fn state_hash(&self, fnv: &mut Fnv) {
        if !self.0.is_empty() {
            fnv.u8(0x2d);
            self.0.state_hash(fnv);
        }
    }
}

/// How many charges an ability holds and how long one takes to come back.
fn charge_data(ability: AbilityId) -> Option<(&'static Lv, &'static Lv)> {
    Some(match ability {
        AbilityId::FIRE_REMNANT => (
            &EMBER_SPIRIT_FIRE_REMNANT_V.ability_charges,
            &EMBER_SPIRIT_FIRE_REMNANT_V.ability_charge_restore_time,
        ),
        AbilityId::SLEIGHT_OF_FIST => (
            &EMBER_SPIRIT_SLEIGHT_OF_FIST_V.ability_charges,
            &EMBER_SPIRIT_SLEIGHT_OF_FIST_V.ability_charge_restore_time,
        ),
        AbilityId::ASTRAL_STEP => (
            &VOID_SPIRIT_ASTRAL_STEP_V.ability_charges,
            &VOID_SPIRIT_ASTRAL_STEP_V.ability_charge_restore_time,
        ),
        AbilityId::RESONANT_PULSE => (
            &VOID_SPIRIT_RESONANT_PULSE_V.max_charges,
            &VOID_SPIRIT_RESONANT_PULSE_V.charge_restore_time,
        ),
        _ => return None,
    })
}

impl World {
    fn stored_charge_rank(&self, unit: Entity, ability: AbilityId) -> u8 {
        self.abilities
            .get(unit)
            .and_then(|book| book.slots.iter().find(|held| held.id == ability))
            .map_or(0, |held| held.level)
    }

    fn charge_limit(&self, unit: Entity, ability: AbilityId) -> Option<u8> {
        let (charges, _) = charge_data(ability)?;
        let level = usize::from(self.stored_charge_rank(unit, ability).checked_sub(1)?);
        let mut max = self.lv_int(unit, charges, level);
        if ability == AbilityId::FIRE_REMNANT {
            max = max.max(self.lv_int(
                unit,
                &EMBER_SPIRIT_FIRE_REMNANT_V.scepter_max_charges,
                level,
            ));
        }
        u8::try_from(max).ok().filter(|&max| max > 0)
    }

    fn recharge_time(&self, unit: Entity, ability: AbilityId) -> u32 {
        let Some((_, restore)) = charge_data(ability) else {
            return 1;
        };
        let level = usize::from(self.stored_charge_rank(unit, ability).saturating_sub(1));
        self.cooldown_after_rate(unit, self.lv_ticks(unit, restore, level))
            .max(1)
    }

    fn charge_slot(&self, unit: Entity, ability: AbilityId) -> Option<usize> {
        self.ability_charges
            .0
            .iter()
            .position(|slot| slot.unit == unit && slot.ability == ability)
    }

    pub(crate) fn remaining_charges(&self, unit: Entity, ability: AbilityId) -> Option<u8> {
        let max = self.charge_limit(unit, ability)?;
        let spent = self
            .charge_slot(unit, ability)
            .map_or(0, |at| self.ability_charges.0[at].spent);
        Some(max.saturating_sub(spent))
    }

    pub(crate) fn ability_ready_cooldown(&self, unit: Entity, ability: AbilityState) -> u32 {
        if self.remaining_charges(unit, ability.id) == Some(0)
            && let Some(at) = self.charge_slot(unit, ability.id)
        {
            return ability.cooldown.max(self.ability_charges.0[at].left);
        }
        ability.cooldown
    }

    pub(super) fn consume_ability_charge(
        &mut self,
        unit: Entity,
        ability: AbilityId,
    ) -> Option<CooldownAdjust> {
        match self.remaining_charges(unit, ability) {
            None => return Some(CooldownAdjust::None),
            Some(0) => return None,
            _ => {}
        }
        if let Some(at) = self.charge_slot(unit, ability) {
            self.ability_charges.0[at].spent += 1;
        } else {
            let left = self.recharge_time(unit, ability);
            self.ability_charges.0.push(Recharge {
                unit,
                ability,
                spent: 1,
                left,
            });
        }
        Some(if ability == AbilityId::FIRE_REMNANT {
            CooldownAdjust::None
        } else {
            CooldownAdjust::Set(0)
        })
    }

    pub(super) fn refund_ability_charge(&mut self, unit: Entity, ability: AbilityId) {
        if let Some(at) = self.charge_slot(unit, ability) {
            self.ability_charges.0[at].spent -= 1;
            if self.ability_charges.0[at].spent == 0 {
                self.ability_charges.0.remove(at);
            }
        }
    }

    pub(super) fn refresh_ability_charges(&mut self, unit: Entity) {
        self.refresh_matching_ability_charges(unit, |_| true);
    }

    pub(super) fn refresh_matching_ability_charges(
        &mut self,
        unit: Entity,
        allowed: impl Fn(AbilityId) -> bool,
    ) {
        self.clear_matching_ability_charges(unit, &allowed);
        self.death_prophet.refresh_matching_charges(unit, &allowed);
        if allowed(AbilityId::DISRUPTION) || allowed(AbilityId::DEMONIC_PURGE) {
            self.refresh_shadow_demon_charges(unit);
        }
        if allowed(AbilityId::EARTHSHOCK) {
            self.refresh_earthshock_charges(unit);
        }
        if allowed(AbilityId::THE_CALLING) || allowed(AbilityId::DEAD_SHOT) {
            self.refresh_muerta_charges(unit);
        }
        if allowed(AbilityId::TINY_TOSS) {
            self.refresh_tiny_charges(unit);
        }
        if allowed(AbilityId::HOODWINK_SCURRY) {
            self.refresh_hoodwink_charges(unit);
        }
        if allowed(AbilityId::LEAP) {
            self.refresh_mirana_charges(unit);
        }
        if allowed(AbilityId::SPIN_WEB) || allowed(AbilityId::STICKY_SNARE) {
            self.refresh_broodmother_charges(unit);
        }
        if allowed(AbilityId::PROXIMITY_MINES) {
            self.refresh_proximity_mine_charges(unit);
        }
        if allowed(AbilityId::SHRAPNEL) {
            self.sniper
                .shrapnel_charges
                .retain(|charge| charge.owner != unit);
        }
        if allowed(AbilityId::POUNCE) {
            self.slark
                .pounce_charges
                .retain(|charge| charge.unit != unit);
        }
        if allowed(AbilityId::DEVOUR) {
            self.doom_bringer
                .devour_charges
                .retain(|charge| charge.unit != unit);
        }
        if allowed(AbilityId::GLIMPSE) {
            self.disruptor
                .glimpse_charges
                .retain(|charge| charge.unit != unit);
        }
        if allowed(AbilityId::EYES_IN_THE_FOREST) {
            self.treant.eye_charges.retain(|charge| charge.unit != unit);
        }
    }

    pub(crate) fn clear_ability_charges(&mut self, unit: Entity) {
        self.clear_matching_ability_charges(unit, |_| true);
    }

    pub(crate) fn clear_matching_ability_charges(
        &mut self,
        unit: Entity,
        allowed: impl Fn(AbilityId) -> bool,
    ) {
        self.ability_charges
            .0
            .retain(|slot| !(slot.unit == unit && allowed(slot.ability)));
    }

    pub(crate) fn tick_ability_charges(&mut self) {
        let mut slots = std::mem::take(&mut self.ability_charges.0);
        slots.retain_mut(|slot| {
            let Some(limit) = self.charge_limit(slot.unit, slot.ability) else {
                return false;
            };
            slot.spent = slot.spent.min(limit);
            slot.left -= 1;
            if slot.left == 0 {
                slot.spent -= 1;
                slot.left = self.recharge_time(slot.unit, slot.ability);
            }
            slot.spent > 0
        });
        self.ability_charges.0 = slots;
    }
}
