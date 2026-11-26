use bota_core::AbilityData;
use bota_core::heroes::{ember_spirit::data::*, void_spirit::data::*};
use bota_proto::AbilityId;

use crate::engine::{Fnv, StateHash, state_hash};
use crate::game::{AbilityState, CooldownAdjust, Entity, World};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Recharge {
    unit: Entity,
    ability: AbilityId,
    spent: u8,
    left: u32,
}

state_hash!(Recharge {
    unit,
    ability,
    spent,
    left
});

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AbilityCharges(Vec<Recharge>);

impl StateHash for AbilityCharges {
    fn state_hash(&self, fnv: &mut Fnv) {
        if !self.0.is_empty() {
            fnv.u8(0x2d);
            self.0.state_hash(fnv);
        }
    }
}

#[cfg(test)]
impl crate::engine::Specimen for AbilityCharges {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self(vec![Recharge {
            unit: Entity::high(),
            ability: AbilityId::FIRE_REMNANT,
            spent: 2,
            left: 100,
        }])
    }
}

fn charge_data(ability: AbilityId) -> Option<(&'static AbilityData, &'static str, &'static str)> {
    Some(match ability {
        AbilityId::FIRE_REMNANT => (
            &EMBER_SPIRIT_FIRE_REMNANT,
            "AbilityCharges",
            "AbilityChargeRestoreTime",
        ),
        AbilityId::SLEIGHT_OF_FIST => (
            &EMBER_SPIRIT_SLEIGHT_OF_FIST,
            "AbilityCharges",
            "AbilityChargeRestoreTime",
        ),
        AbilityId::ASTRAL_STEP => (
            &VOID_SPIRIT_ASTRAL_STEP,
            "AbilityCharges",
            "AbilityChargeRestoreTime",
        ),
        AbilityId::RESONANT_PULSE => (
            &VOID_SPIRIT_RESONANT_PULSE,
            "max_charges",
            "charge_restore_time",
        ),
        _ => return None,
    })
}

impl World {
    fn charge_limit(&self, unit: Entity, ability: AbilityId) -> Option<u8> {
        let (data, key, _) = charge_data(ability)?;
        let level = usize::from(self.carried_level(unit, ability).checked_sub(1)?);
        let mut max = self.ab_int(unit, data, key, level);
        if ability == AbilityId::FIRE_REMNANT {
            max = max.max(self.ab_int(unit, data, "scepter_max_charges", level));
        }
        u8::try_from(max).ok().filter(|&max| max > 0)
    }

    fn recharge_time(&self, unit: Entity, ability: AbilityId) -> u32 {
        let Some((data, _, key)) = charge_data(ability) else {
            return 1;
        };
        let level = usize::from(self.carried_level(unit, ability).saturating_sub(1));
        self.cooldown_after_rate(unit, self.ab_ticks(unit, data, key, level))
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
