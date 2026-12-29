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

    pub fn ability_recharge_period(&self, unit: Entity, ability: A) -> u32 {
        self.charge_pool(unit, ability)
            .map_or(0, |pool| pool.period)
    }

    fn charge_slot(&self, unit: Entity, key: A) -> Option<usize> {
        self.death_prophet
            .charges
            .iter()
            .position(|slot| slot.owner == unit && slot.ability == key)
    }

    pub fn effective_charges(&self, unit: Entity, ability: A) -> Option<(u8, u32)> {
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

    pub fn remaining_charges(&self, unit: Entity, ability: A) -> Option<u8> {
        self.effective_charges(unit, ability)
            .map(|(available, _)| available)
    }

    pub fn project_ability_charges(&self, unit: Entity, ability: &AbilityState) -> (u8, u32) {
        if ability.level == 0 {
            return (0, 0);
        }
        if ability.id == A::LAUNCH_FIRE_SPIRIT {
            let charges = self
                .phoenix
                .spirits
                .iter()
                .find(|s| s.caster == unit)
                .map_or(0, |s| s.charges);
            return (charges, 0);
        }
        self.effective_charges(unit, ability.id).unwrap_or_default()
    }

    pub fn charge_lockout(&self, unit: Entity, ability: AbilityState) -> Option<u32> {
        if self.wtf {
            return None;
        }
        let (available, left) = self.effective_charges(unit, ability.id)?;
        (available == 0).then_some(ability.cooldown.max(left))
    }

    /// One stack for each ability that has a cooldown or a running recharge.
    pub fn ability_clock_active(&self, unit: Entity, ability: &AbilityState) -> bool {
        ability.cooldown > 0
            || self
                .effective_charges(unit, ability.id)
                .is_some_and(|(_, left)| left > 0)
    }

    pub fn consume_ability_charge(&mut self, unit: Entity, ability: A) -> Option<CooldownAdjust> {
        let Some(pool) = self.charge_pool(unit, ability) else {
            return Some(CooldownAdjust::None);
        };
        if self.wtf || (self.is_reflecting_cast() && self.planar_redirect != Some((unit, ability)))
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

    pub fn refund_ability_charge(&mut self, unit: Entity, ability: A) {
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

    pub fn advance_ability_recharge(&mut self, unit: Entity, ability: A, ticks: u32) {
        if let Some(pool) = self.charge_pool(unit, ability)
            && let Some(at) = self.charge_slot(unit, pool.key)
            && !keep_recharging(&mut self.death_prophet.charges[at], pool, ticks)
        {
            self.death_prophet.charges.remove(at);
        }
    }

    pub fn refresh_ability_charges(&mut self, unit: Entity) {
        self.refresh_matching_ability_charges(unit, |_| true);
    }

    pub fn refresh_matching_ability_charges(&mut self, unit: Entity, allowed: impl Fn(A) -> bool) {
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

    pub fn snapshot_charge_history(&self, unit: Entity, ability: A) -> Option<RememberedCharges> {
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

    pub fn restore_charge_history(&mut self, unit: Entity, ability: A, saved: RememberedCharges) {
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
    pub fn clear_ability_charges(&mut self, unit: Entity) {
        self.clear_matching_ability_charges(unit, |_| true);
    }

    pub fn clear_matching_ability_charges(&mut self, unit: Entity, allowed: impl Fn(A) -> bool) {
        self.death_prophet
            .charges
            .retain(|slot| slot.owner != unit || !allowed(slot.ability));
    }

    pub fn tick_ability_charges(&mut self) {
        self.adopt_cooldown_into_charges();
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

    /// When an ability gains a multi-charge pool while cooling down (e.g. acquiring a Shard or
    /// Scepter while on regular cooldown), converts that cooldown into one spent charge so the
    /// remaining charges are ready immediately.
    fn adopt_cooldown_into_charges(&mut self) {
        loop {
            let mut found = None;
            'scan: for unit in self.entities.iter() {
                let Some(book) = self.abilities.get(unit) else {
                    continue;
                };
                for (index, held) in book.slots.iter().enumerate() {
                    if held.cooldown == 0
                        || dotaoss_core::ability_def(held.id)
                            .is_some_and(|def| def.granted_by_scepter || def.granted_by_shard)
                    {
                        continue;
                    }
                    let Some(pool) = self.charge_pool(unit, held.id) else {
                        continue;
                    };
                    if pool.key != held.id
                        || pool.capacity <= 1
                        || starts_empty(pool.key)
                        || self.charge_slot(unit, pool.key).is_some()
                    {
                        continue;
                    }
                    found = Some((
                        unit,
                        index,
                        AbilityChargeSlot {
                            owner: unit,
                            ability: pool.key,
                            charges: pool.capacity - 1,
                            max_charges: pool.capacity,
                            recharge_left: held.cooldown.min(pool.period).max(1),
                        },
                    ));
                    break 'scan;
                }
            }
            let Some((unit, index, slot)) = found else {
                break;
            };
            self.death_prophet.charges.push(slot);
            if let Some(held) = self
                .abilities
                .get_mut(unit)
                .and_then(|book| book.slots.get_mut(index))
            {
                held.cooldown = 0;
            }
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
