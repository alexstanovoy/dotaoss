use dotaoss_core::ability_charges::{GROWS_EMPTY, ability_charge_spec, charged_cast_interval};
use dotaoss_core::heroes::{
    ember_spirit::data::EMBER_SPIRIT_FIRE_REMNANT_V, mirana::data::MIRANA_LEAP_V,
};
use dotaoss_core::rank::Rank;
use dotaoss_proto::AbilityId as A;

use crate::game::{
    AbilityChargeSlot, AbilityState, CooldownAdjust, Entity, RememberedCharges, World,
};

/// Backed by the existing world component used by Earth Spirit's stat calculation.
pub type AbilityCharges = Vec<AbilityChargeSlot>;

/// Pools that begin with no charges and fill from when the ability is first held (build 6997:
/// Lich's Sacrifice "begins the game on cooldown and with no charges").
const STARTS_EMPTY: [A; 1] = [A::DEATH_CHARGE];

fn starts_empty(key: A) -> bool {
    STARTS_EMPTY.contains(&key)
}

fn grows_empty(key: A) -> bool {
    GROWS_EMPTY.contains(&key)
}

/// Whether a pool keeps its slot while full. Any other pool without one is full, whatever its size
/// has become: these two have to remember what they hold.
fn keeps_slot(key: A) -> bool {
    starts_empty(key) || grows_empty(key)
}

#[derive(Clone, Copy)]
struct Pool {
    key: A,
    capacity: u8,
    period: u32,
}

impl Pool {
    /// What it holds before anything was spent.
    fn first_charges(self) -> u8 {
        if starts_empty(self.key) {
            0
        } else {
            self.capacity
        }
    }

    /// What `slot` holds now that the pool may have another size than when it was last counted.
    fn charges_in(self, slot: &AbilityChargeSlot) -> u8 {
        if grows_empty(self.key) {
            return slot.charges.min(self.capacity);
        }
        let spent = slot.max_charges.saturating_sub(slot.charges);
        self.capacity.saturating_sub(spent)
    }

    fn slot(self, owner: Entity, charges: u8) -> AbilityChargeSlot {
        AbilityChargeSlot {
            owner,
            ability: self.key,
            charges,
            max_charges: self.capacity,
            recharge_left: if charges < self.capacity {
                self.period
            } else {
                0
            },
        }
    }
}

impl World {
    fn stored_charge_rank(&self, unit: Entity, ability: A) -> Option<Rank> {
        self.abilities
            .get(unit)?
            .slots
            .iter()
            .filter(|held| held.id == ability)
            .filter_map(AbilityState::rank)
            .max()
    }

    fn charge_key(&self, _unit: Entity, ability: A) -> A {
        ability
    }

    fn charge_pool(&self, unit: Entity, ability: A) -> Option<Pool> {
        let key = self.charge_key(unit, ability);
        let spec = ability_charge_spec(key)?;
        let rank = self.stored_charge_rank(unit, key)?;
        let level = rank.index();
        let mut capacity = self.lv_int(unit, spec.capacity, level);
        match key {
            A::FIRE_REMNANT => {
                capacity = capacity.max(self.lv_int(
                    unit,
                    &EMBER_SPIRIT_FIRE_REMNANT_V.scepter_max_charges,
                    level,
                ));
            }
            A::LEAP => capacity += self.lv_int(unit, &MIRANA_LEAP_V.additional_charges, level),
            A::APHOTIC_SHIELD | A::SOLAR_BIND if capacity <= 1 => return None,
            A::OBLIVION_SAVANT if !self.has_scepter(unit) => return None,
            _ => {}
        }
        let capacity = u8::try_from(capacity).ok().filter(|&max| max > 0)?;
        let period = spec.restore.map_or_else(
            || self.ability_cooldown(unit, key, rank.level()),
            |restore| self.cooldown_after_rate(unit, self.lv_ticks(unit, restore, level)),
        );
        Some(Pool {
            key,
            capacity,
            period: period.max(1),
        })
    }

    pub(super) fn ability_recharge_period(&self, unit: Entity, ability: A) -> u32 {
        self.charge_pool(unit, ability)
            .map_or(0, |pool| pool.period)
    }

    fn charge_slot(&self, unit: Entity, key: A) -> Option<usize> {
        self.death_prophet
            .charges
            .iter()
            .position(|slot| slot.owner == unit && slot.ability == key)
    }

    pub(super) fn effective_charges(&self, unit: Entity, ability: A) -> Option<(u8, u32)> {
        let pool = self.charge_pool(unit, ability)?;
        let slot = self.charge_slot(unit, pool.key).map_or_else(
            || pool.slot(unit, pool.first_charges()),
            |at| self.death_prophet.charges[at],
        );
        let (available, left) = (pool.charges_in(&slot), slot.recharge_left);
        let temporary = if ability == A::CELESTIAL_QUIVER {
            self.temporary_quiver_charges(unit)
        } else {
            0
        };
        Some((available.saturating_add(temporary), left))
    }

    pub(crate) fn remaining_charges(&self, unit: Entity, ability: A) -> Option<u8> {
        self.effective_charges(unit, ability)
            .map(|(available, _)| available)
    }

    pub(crate) fn project_ability_charges(
        &self,
        unit: Entity,
        ability: &AbilityState,
    ) -> (u8, u32) {
        if ability.level == 0 {
            return (0, 0);
        }
        self.effective_charges(unit, ability.id).unwrap_or_default()
    }

    pub(super) fn charge_lockout(&self, unit: Entity, ability: AbilityState) -> Option<u32> {
        if self.wtf {
            return None;
        }
        let (available, left) = self.effective_charges(unit, ability.id)?;
        (available == 0).then_some(ability.cooldown.max(left))
    }

    /// One stack for each ability that has a cooldown or a running recharge.
    pub(super) fn ability_clock_active(&self, unit: Entity, ability: &AbilityState) -> bool {
        ability.cooldown > 0
            || self
                .effective_charges(unit, ability.id)
                .is_some_and(|(_, left)| left > 0)
    }

    pub(crate) fn consume_ability_charge(
        &mut self,
        unit: Entity,
        ability: A,
    ) -> Option<CooldownAdjust> {
        let Some(pool) = self.charge_pool(unit, ability) else {
            return Some(CooldownAdjust::None);
        };
        if self.wtf
            || (self.item_wave_c.reflecting && self.planar_redirect != Some((unit, ability)))
        {
            return Some(CooldownAdjust::None);
        }
        if ability != A::CELESTIAL_QUIVER || !self.consume_temporary_quiver_charge(unit) {
            self.spend_pool(unit, pool)?;
        }
        let adjust = charged_cast_interval(ability).map_or(CooldownAdjust::None, |ticks| {
            CooldownAdjust::Set(self.cooldown_after_rate(unit, ticks))
        });
        Some(adjust)
    }

    fn spend_pool(&mut self, unit: Entity, pool: Pool) -> Option<()> {
        if let Some(at) = self.charge_slot(unit, pool.key) {
            let slot = &mut self.death_prophet.charges[at];
            slot.charges = pool.charges_in(slot).checked_sub(1)?;
            slot.max_charges = pool.capacity;
            if slot.recharge_left == 0 {
                // A kept full slot starts recharging with its first spend.
                slot.recharge_left = pool.period;
            }
        } else {
            let left = pool.first_charges().checked_sub(1)?;
            self.death_prophet.charges.push(pool.slot(unit, left));
        }
        Some(())
    }

    pub(super) fn refund_ability_charge(&mut self, unit: Entity, ability: A) {
        if let Some(at) = self.charge_slot(unit, self.charge_key(unit, ability)) {
            let slot = &mut self.death_prophet.charges[at];
            slot.charges += 1;
            if slot.charges >= slot.max_charges {
                if keeps_slot(slot.ability) {
                    slot.recharge_left = 0;
                } else {
                    self.death_prophet.charges.remove(at);
                }
            }
        }
    }

    pub(super) fn advance_ability_recharge(&mut self, unit: Entity, ability: A, ticks: u32) {
        if let Some(pool) = self.charge_pool(unit, ability)
            && let Some(at) = self.charge_slot(unit, pool.key)
            && !keep_recharging(&mut self.death_prophet.charges[at], pool, ticks)
        {
            self.death_prophet.charges.remove(at);
        }
    }

    pub(super) fn refresh_ability_charges(&mut self, unit: Entity) {
        self.refresh_matching_ability_charges(unit, |_| true);
    }

    pub(super) fn refresh_matching_ability_charges(
        &mut self,
        unit: Entity,
        allowed: impl Fn(A) -> bool,
    ) {
        for slot in &mut self.death_prophet.charges {
            if slot.owner == unit && allowed(slot.ability) && starts_empty(slot.ability) {
                slot.charges = slot.max_charges;
                slot.recharge_left = 0;
            }
        }
        self.clear_matching_ability_charges(unit, |ability| {
            allowed(ability) && !starts_empty(ability)
        });
        for held in &mut self.rubick.history {
            if held.thief == unit && allowed(held.ability) {
                held.charges = None;
            }
        }
        self.morphling
            .charge_history
            .retain(|held| held.owner != unit || !allowed(held.ability));
    }

    pub(crate) fn snapshot_charge_history(
        &self,
        unit: Entity,
        ability: A,
    ) -> Option<RememberedCharges> {
        let pool = self.charge_pool(unit, ability)?;
        let at = self.charge_slot(unit, pool.key)?;
        let slot = self.death_prophet.charges[at];
        let spent = slot
            .max_charges
            .saturating_sub(slot.charges)
            .min(pool.capacity);
        if spent == 0 {
            return None;
        }
        let period = pool.period.max(1);
        let left = slot.recharge_left.min(period).max(1);
        Some(RememberedCharges {
            spent,
            next_ready_at: self.tick.saturating_add(left),
            period,
        })
    }

    pub(crate) fn restore_charge_history(
        &mut self,
        unit: Entity,
        ability: A,
        saved: RememberedCharges,
    ) {
        let Some(pool) = self.charge_pool(unit, ability) else {
            return;
        };
        let (spent, recharge_left) =
            remaining_remembered_charges(saved, self.tick, pool.capacity, pool.period)
                .unwrap_or((0, 0));
        if spent == 0 && !starts_empty(pool.key) {
            return;
        }
        let charges = pool.capacity - spent;
        if let Some(at) = self.charge_slot(unit, pool.key) {
            let slot = &mut self.death_prophet.charges[at];
            slot.max_charges = pool.capacity;
            slot.charges = slot.charges.min(charges);
            slot.recharge_left = slot.recharge_left.max(recharge_left).min(pool.period);
        } else {
            self.death_prophet.charges.push(AbilityChargeSlot {
                owner: unit,
                ability: pool.key,
                charges,
                max_charges: pool.capacity,
                recharge_left,
            });
        }
    }

    #[inline(never)]
    pub(crate) fn clear_ability_charges(&mut self, unit: Entity) {
        self.clear_matching_ability_charges(unit, |_| true);
    }

    pub(crate) fn clear_matching_ability_charges(
        &mut self,
        unit: Entity,
        allowed: impl Fn(A) -> bool,
    ) {
        self.death_prophet
            .charges
            .retain(|slot| slot.owner != unit || !allowed(slot.ability));
    }

    pub(crate) fn tick_ability_charges(&mut self) {
        let mut slots: AbilityCharges = std::mem::take(&mut self.death_prophet.charges);
        slots.retain_mut(|slot| {
            let Some(pool) = self.charge_pool(slot.owner, slot.ability) else {
                return false;
            };
            if pool.key != slot.ability {
                return false;
            }
            let ticks = u32::from(self.time_dilation_allows_cd_tick(slot.owner));
            keep_recharging(slot, pool, ticks)
        });
        self.death_prophet.charges = slots;
        for key in STARTS_EMPTY.into_iter().chain(GROWS_EMPTY) {
            self.open_kept_slots(key);
        }
    }

    /// Opens the slot of `key` for each holder that has none yet.
    fn open_kept_slots(&mut self, key: A) {
        let holders = self.snapshot_carrier(crate::game::carriers::Carrier::Ability(key), false);
        for unit in holders.iter().copied() {
            if self.charge_slot(unit, key).is_some() {
                continue;
            }
            if let Some(pool) = self.charge_pool(unit, key).filter(|pool| pool.key == key) {
                let charges = pool.first_charges();
                self.death_prophet.charges.push(pool.slot(unit, charges));
            }
        }
        self.recycle_entity_snapshot(holders);
    }
}

/// Advances a slot's recharge, answering whether the slot stays: while it recharges, and once full
/// where its pool [`keeps_slot`].
fn keep_recharging(slot: &mut AbilityChargeSlot, pool: Pool, ticks: u32) -> bool {
    slot.charges = pool.charges_in(slot);
    slot.max_charges = pool.capacity;
    if slot.charges < pool.capacity {
        advance_recharge(slot, pool, ticks);
    }
    if slot.charges < pool.capacity {
        return true;
    }
    slot.recharge_left = 0;
    keeps_slot(pool.key)
}

fn advance_recharge(slot: &mut AbilityChargeSlot, pool: Pool, ticks: u32) {
    if slot.recharge_left == 0 {
        // A full pool has just grown: the wait for the first new charge starts here.
        slot.recharge_left = pool.period;
        return;
    }
    slot.recharge_left = slot.recharge_left.min(pool.period);
    if ticks >= slot.recharge_left {
        slot.charges += 1;
        slot.recharge_left = pool.period;
    } else {
        slot.recharge_left -= ticks;
    }
}

fn remaining_remembered_charges(
    saved: RememberedCharges,
    now: u32,
    capacity: u8,
    current_period: u32,
) -> Option<(u8, u32)> {
    if saved.spent == 0 {
        return None;
    }
    let period = saved.period.max(1);
    let (spent, recharge_left) = if now >= saved.next_ready_at {
        let past = now - saved.next_ready_at;
        let recovered = 1 + (past / period);
        let left_spent = u32::from(saved.spent).saturating_sub(recovered);
        if left_spent == 0 {
            return None;
        }
        let rem = period - (past % period);
        (left_spent as u8, rem.min(current_period).max(1))
    } else {
        (
            saved.spent,
            (saved.next_ready_at - now).min(current_period).max(1),
        )
    };
    let spent = spent.min(capacity);
    (spent > 0).then_some((spent, recharge_left))
}

#[cfg(test)]
mod tests {
    use dotaoss_proto::{HeroId, TalentSlot};

    use super::*;
    use crate::game::tests::support::HeroTestFixture;

    /// `hero` at level 25 with `ability` at `rank`, its pool counted.
    fn holder(hero: HeroId, ability: A, rank: u8) -> HeroTestFixture {
        let mut fx = HeroTestFixture::new(hero, 900);
        fx.set_level_and_skills(fx.hero, 25, []);
        set_rank(&mut fx, ability, rank);
        fx.step(2);
        fx
    }

    fn set_rank(fx: &mut HeroTestFixture, ability: A, rank: u8) {
        let book = fx.world.abilities.get_mut(fx.hero).expect("a hero's book");
        let slot = book.slots.iter_mut().find(|held| held.id == ability);
        slot.expect("the hero's own ability").level = rank;
    }

    fn charges(fx: &HeroTestFixture, ability: A) -> u8 {
        let held = fx.world.remaining_charges(fx.hero, ability);
        held.expect("a pool")
    }

    /// Hoodwink's talent of one more Scurry charge.
    fn take_scurry_talent(fx: &mut HeroTestFixture) {
        let book = fx.world.abilities.get_mut(fx.hero).expect("a hero's book");
        let talents = book.talents.with(TalentSlot::of::<3>());
        book.talents = talents.expect("the other talent of its tier is untaken");
    }

    /// Dota 7.42a (build 7029): a full Scurry still holds two charges as its talent makes room for
    /// a third.
    #[test]
    fn room_a_talent_adds_to_a_full_pool_comes_empty_and_recharges() {
        let mut fx = holder(HeroId::HOODWINK, A::HOODWINK_SCURRY, 4);
        assert_eq!(charges(&fx, A::HOODWINK_SCURRY), 2);
        take_scurry_talent(&mut fx);
        assert_eq!(charges(&fx, A::HOODWINK_SCURRY), 2);
        let period = fx
            .world
            .ability_recharge_period(fx.hero, A::HOODWINK_SCURRY);
        fx.step(period);
        assert_eq!(charges(&fx, A::HOODWINK_SCURRY), 2);
        fx.step(1);
        assert_eq!(charges(&fx, A::HOODWINK_SCURRY), 3);
    }

    #[test]
    fn a_refresh_fills_a_grown_pool_to_its_present_size() {
        let mut fx = holder(HeroId::HOODWINK, A::HOODWINK_SCURRY, 4);
        take_scurry_talent(&mut fx);
        fx.step(2);
        fx.world.refresh_ability_charges(fx.hero);
        assert_eq!(charges(&fx, A::HOODWINK_SCURRY), 3);
        fx.step(2);
        assert_eq!(charges(&fx, A::HOODWINK_SCURRY), 3);
    }

    /// Dota 7.42a (build 7029): Spin Web goes from three charges to five as it is ranked up, and
    /// from four to six with one of them spent.
    #[test]
    fn a_rank_brings_its_new_charges_at_once() {
        let mut fx = holder(HeroId::BROODMOTHER, A::SPIN_WEB, 1);
        assert_eq!(charges(&fx, A::SPIN_WEB), 3);
        set_rank(&mut fx, A::SPIN_WEB, 2);
        assert_eq!(charges(&fx, A::SPIN_WEB), 5);
        assert!(
            fx.world
                .consume_ability_charge(fx.hero, A::SPIN_WEB)
                .is_some()
        );
        set_rank(&mut fx, A::SPIN_WEB, 3);
        assert_eq!(charges(&fx, A::SPIN_WEB), 6);
    }
}
