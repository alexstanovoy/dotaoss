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

    pub(crate) fn project_ability_charges(
        &self,
        unit: Entity,
        ability: &AbilityState,
    ) -> (u8, u32) {
        if ability.level == 0 {
            return (0, 0);
        }
        if let Some(charges) = self.remaining_charges(unit, ability.id) {
            let left = self
                .charge_slot(unit, ability.id)
                .map_or(0, |at| self.ability_charges.0[at].left);
            return (charges, left);
        }
        if let Some(pool) = self
            .death_prophet
            .charges
            .iter()
            .find(|pool| pool.owner == unit && pool.ability == ability.id)
        {
            return (pool.charges, pool.recharge_left);
        }
        self.specialized_ability_charges(unit, ability)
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

impl World {
    fn specialized_ability_charges(&self, unit: Entity, ability: &AbilityState) -> (u8, u32) {
        let lookup = self.specialized_charge_pool(unit, ability.id);
        lookup.unwrap_or_else(|| (self.unspent_charge_capacity(unit, ability), 0))
    }

    fn specialized_charge_pool(&self, unit: Entity, ability: AbilityId) -> Option<(u8, u32)> {
        use AbilityId as A;

        macro_rules! pool {
            ($rows:expr) => {
                $rows
                    .iter()
                    .find(|row| row.unit == unit)
                    .map(|row| (row.charges, u32::from(row.restore_ticks)))
            };
            ($rows:expr, $id:expr) => {
                $rows
                    .iter()
                    .find(|row| row.unit == unit && row.ability == $id)
                    .map(|row| (row.charges, u32::from(row.restore_ticks)))
            };
        }
        match ability {
            A::SHRAPNEL => self
                .sniper
                .shrapnel_charges
                .iter()
                .find(|row| row.owner == unit)
                .map(|row| (row.charges, row.restore_left)),
            A::POUNCE if self.has_scepter(unit) => pool!(self.slark.pounce_charges),
            A::DEVOUR => pool!(self.doom_bringer.devour_charges),
            A::GLIMPSE => pool!(self.disruptor.glimpse_charges),
            A::EARTHSHOCK => pool!(self.earthshock_charges.0),
            A::TINY_TOSS => pool!(self.tiny.toss_charges),
            A::PROXIMITY_MINES => pool!(self.techies.mine_charges),
            A::HOODWINK_ACORN_SHOT => pool!(self.hoodwink.acorn_charges),
            A::HOODWINK_SCURRY => pool!(self.hoodwink.scurry_charges),
            A::DISRUPTION => pool!(self.shadow_demon.disruption_charges),
            A::DEMONIC_PURGE | A::DEMONIC_CLEANSE => pool!(self.shadow_demon.purge_charges),
            A::SPIN_WEB | A::STICKY_SNARE => pool!(self.broodmother.charges, ability),
            A::DEAD_SHOT | A::SPECTRAL_SLUG => pool!(self.muerta.charges, ability),
            A::ESCAPE_ACT | A::IMPALEMENT_ARTS => self
                .ringmaster
                .charges
                .iter()
                .find(|row| row.unit == unit && row.ability == ability)
                .map(|row| (row.charges, row.restore_ticks)),
            A::CATCHY_LICK => self
                .largo
                .lick_charges
                .iter()
                .find(|row| row.unit == unit)
                .map(|row| (row.charges, row.restore_ticks)),
            A::LEAP => self
                .mirana
                .leap_charges
                .iter()
                .find(|row| row.unit == unit)
                .map(|row| {
                    (
                        row.charges.saturating_add(row.temporary_charges),
                        u32::from(row.restore_ticks),
                    )
                }),
            A::CELESTIAL_QUIVER => pool!(self.mirana.quiver_charges),
            _ => None,
        }
    }

    /// Pools allocated on first spend still have their full capacity beforehand.
    fn unspent_charge_capacity(&self, unit: Entity, ability: &AbilityState) -> u8 {
        use AbilityId as A;
        use bota_core::heroes::{
            abaddon::data::ABADDON_APHOTIC_SHIELD_V,
            bloodseeker::data::BLOODSEEKER_RUPTURE_V,
            broodmother::data::{BROODMOTHER_SPIN_WEB_V, BROODMOTHER_STICKY_SNARE_V},
            clinkz::data::CLINKZ_DEATH_PACT_V,
            death_prophet::data::{DEATH_PROPHET_CARRION_SWARM_V, DEATH_PROPHET_SPIRIT_SIPHON_V},
            disruptor::data::DISRUPTOR_GLIMPSE_V,
            doom_bringer::data::DOOM_BRINGER_DEVOUR_V,
            earth_spirit::data::EARTH_SPIRIT_STONE_CALLER_V,
            hoodwink::data::{HOODWINK_ACORN_SHOT_V, HOODWINK_SCURRY_V},
            keeper_of_the_light::data::KEEPER_OF_THE_LIGHT_RADIANT_BIND_V,
            largo::data::LARGO_CATCHY_LICK_V,
            lich::data::{LICH_DEATH_CHARGE_V, LICH_FROST_SHIELD_V},
            muerta::data::{MUERTA_DEAD_SHOT_V, MUERTA_SPECTRAL_SLUG_V},
            phantom_assassin::data::PHANTOM_ASSASSIN_PHANTOM_STRIKE_V,
            rattletrap::data::RATTLETRAP_ROCKET_FLARE_V,
            ringmaster::data::{RINGMASTER_IMPALEMENT_V, RINGMASTER_THE_BOX_V},
            shadow_demon::data::{SHADOW_DEMON_DEMONIC_PURGE_V, SHADOW_DEMON_DISRUPTION_V},
            slark::data::SLARK_POUNCE_V,
            techies::data::TECHIES_LAND_MINES_V,
            tiny::data::TINY_TOSS_V,
            ursa::data::URSA_EARTHSHOCK_V,
            zeus::data::ZUUS_HEAVENLY_JUMP_V,
        };

        let level = usize::from(ability.level - 1);
        let value = match ability.id {
            A::POUNCE if self.has_scepter(unit) => {
                return self.lv_int(unit, &SLARK_POUNCE_V.max_charges, level).max(1) as u8;
            }
            A::LEAP => return self.leap_capacity(unit, level),
            A::CELESTIAL_QUIVER => return self.quiver_capacity(unit),
            A::SHRAPNEL => return bota_core::rules::SHRAPNEL_CHARGES,
            A::DEMONIC_CLEANSE | A::DEMONIC_PURGE => &SHADOW_DEMON_DEMONIC_PURGE_V.max_charges,
            A::ESCAPE_ACT => &RINGMASTER_THE_BOX_V.max_charges,
            A::APHOTIC_SHIELD => &ABADDON_APHOTIC_SHIELD_V.ability_charges,
            A::CRYPT_SWARM => &DEATH_PROPHET_CARRION_SWARM_V.ability_charges,
            A::DEATH_CHARGE => &LICH_DEATH_CHARGE_V.ability_charges,
            A::DEATH_PACT => &CLINKZ_DEATH_PACT_V.ability_charges,
            A::DEVOUR => &DOOM_BRINGER_DEVOUR_V.ability_charges,
            A::DISRUPTION => &SHADOW_DEMON_DISRUPTION_V.ability_charges,
            A::EARTHSHOCK => &URSA_EARTHSHOCK_V.ability_charges,
            A::FROST_SHIELD => &LICH_FROST_SHIELD_V.ability_charges,
            A::GLIMPSE => &DISRUPTOR_GLIMPSE_V.ability_charges,
            A::HEAVENLY_JUMP => &ZUUS_HEAVENLY_JUMP_V.ability_charges,
            A::HOODWINK_ACORN_SHOT => &HOODWINK_ACORN_SHOT_V.ability_charges,
            A::HOODWINK_SCURRY => &HOODWINK_SCURRY_V.ability_charges,
            A::IMPALEMENT_ARTS => &RINGMASTER_IMPALEMENT_V.ability_charges,
            A::PHANTOM_STRIKE => &PHANTOM_ASSASSIN_PHANTOM_STRIKE_V.ability_charges,
            A::PROXIMITY_MINES => &TECHIES_LAND_MINES_V.ability_charges,
            A::ROCKET_FLARE => &RATTLETRAP_ROCKET_FLARE_V.ability_charges,
            A::RUPTURE => &BLOODSEEKER_RUPTURE_V.ability_charges,
            A::SOLAR_BIND => &KEEPER_OF_THE_LIGHT_RADIANT_BIND_V.ability_charges,
            A::SPECTRAL_SLUG => &MUERTA_SPECTRAL_SLUG_V.ability_charges,
            A::SPIN_WEB => &BROODMOTHER_SPIN_WEB_V.ability_charges,
            A::SPIRIT_SIPHON => &DEATH_PROPHET_SPIRIT_SIPHON_V.ability_charges,
            A::STICKY_SNARE => &BROODMOTHER_STICKY_SNARE_V.ability_charges,
            A::STONE_CALLER => &EARTH_SPIRIT_STONE_CALLER_V.ability_charges,
            A::TINY_TOSS => &TINY_TOSS_V.ability_charges,
            A::DEAD_SHOT => &MUERTA_DEAD_SHOT_V.ability_charges,
            A::CATCHY_LICK => &LARGO_CATCHY_LICK_V.ability_charges,
            _ => return 0,
        };
        let capacity = self.lv_int(unit, value, level);
        if capacity <= 1 && matches!(ability.id, A::APHOTIC_SHIELD | A::SOLAR_BIND) {
            return 0;
        }
        capacity.clamp(0, i32::from(u8::MAX)) as u8
    }
}
