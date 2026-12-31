//! What a cast that went off settles: its cost, its cooldown and what it charges. The ability's
//! [`CastPlan`](dotaoss_core::cast_plan::CastPlan) says at which edge of its action each is due;
//! [`World::settle_cast`] is the one writer of both.

use dotaoss_core::cast_plan::{At, CastClass, cast_plan};
use dotaoss_core::{ability_def, item_def, rules};
use dotaoss_proto::{AbilityId, Fixed};

use crate::game::{AbilityState, CooldownAdjust, Entity, World};

use super::cast::CastCommit;

/// What a cast owes as it goes off: the slot it is cast from as it stood before the cast, its
/// mana, the cooldown its rank starts, what the ability's effect made of that cooldown, and the
/// mana a Nether Ward's zap already took.
#[derive(Clone, Copy)]
pub struct CastBill {
    pub at: usize,
    pub held: AbilityState,
    pub cost: i32,
    pub cooldown: u32,
    pub adjust: CooldownAdjust,
    pub pre_paid_mana: Option<Fixed>,
}

impl World {
    /// Whether a cast of `id` is a cast to the on-cast triggers: neither a toggle (Arctic Burn
    /// is one under a Scepter) nor a stance ([`CastClass::counts_as_cast`]).
    pub fn counts_as_cast(&self, entity: Entity, id: AbilityId) -> bool {
        ability_def(id).is_none_or(|def| cast_plan(def).class.counts_as_cast())
            && !self.ability_is_toggle(entity, id)
    }

    /// Takes the mana a cast owes out of its caster's pool while the cast goes off, and answers
    /// how much. Dota pays before a spell starts, so the copy a shield sends back and the spell
    /// itself find their caster without it (Mana Void reads what its victim misses); yet a cast
    /// that comes to nothing costs nothing, so only [`World::settle_cast`] spends it.
    pub fn set_cast_mana_aside(&mut self, entity: Entity, cost: i32) -> Fixed {
        let Some(pool) = self.mana.get_mut(entity) else {
            return Fixed::ZERO;
        };
        let aside = Fixed::from_int(cost).min(pool.mana).max(Fixed::ZERO);
        pool.mana -= aside;
        aside
    }

    /// Puts back what [`World::set_cast_mana_aside`] took, once the cast has gone off.
    pub fn return_cast_mana(&mut self, entity: Entity, aside: Fixed) {
        if let Some(pool) = self.mana.get_mut(entity) {
            pool.mana += aside;
        }
    }

    /// Settles a cast as it goes off, at its cast point or, for an attack modifier, at the release
    /// of the swing it rides: runs what a cast sets off, then pays the mana and starts the
    /// cooldown its plan puts at that edge. Answers the mana it actually paid.
    pub fn settle_cast(&mut self, commit: CastCommit, bill: CastBill) -> Fixed {
        let CastCommit {
            caster: entity,
            ability,
            target,
            ..
        } = commit;
        let def = ability_def(ability);
        let plan = def.map(cast_plan);
        let edge = match plan.map(|plan| plan.class) {
            Some(CastClass::AttackModifier) => At::AttackRelease,
            _ => At::CastPoint,
        };
        let toggle = def.is_some_and(dotaoss_core::AbilityDef::toggle);
        // A cast while the slot still cools down rides an Oblivion Savant charge, which starts no
        // cooldown of its own.
        let recall_familiars = ability == AbilityId::SUMMON_FAMILIARS && bill.held.auto_cast;
        let recast = bill.held.cooldown > 0 && !toggle && !recall_familiars;
        if recast {
            self.consume_oblivion_savant_charge(entity);
        }
        if !toggle {
            self.record_oblivion_cast(entity, ability);
        }
        let cooldown = plan
            .is_none_or(|plan| plan.cooldown == edge)
            .then(|| bill.adjust.apply(bill.cooldown))
            .flatten()
            .filter(|_| !recast);
        let cost = if plan.is_none_or(|plan| plan.pays == edge) {
            bill.cost
        } else {
            0
        };
        if ability != AbilityId::MISCHIEF {
            self.end_mischief(entity);
        }
        self.expose_caster(entity, target);
        if !matches!(ability, AbilityId::SPIKED_CARAPACE | AbilityId::VENDETTA) {
            self.break_vendetta(entity);
        }
        self.on_ability_cast_weaver(entity, ability);
        // A toggle charges no Magic Stick (Liquipedia, *Magic Stick*).
        let procs_on_cast =
            def.is_some_and(|def| def.procs_magic_stick) && self.counts_as_cast(entity, ability);
        if procs_on_cast {
            self.charge_nearby_items(commit);
            self.on_targeted_by_spell_storm_surge(commit);
            self.on_ability_cast_legion_commander(entity, ability);
            self.on_targeted_by_spell_cold_blooded(commit);
            self.on_ability_cast_windrunner(entity, ability);
            self.on_ability_cast_overload(entity, ability);
            self.extend_arcane_curse_on_cast(entity);
            self.on_ability_cast_marci(entity, ability);
        }
        let (paid_in_blood, paid) = if let Some(already_paid) = bill.pre_paid_mana {
            (false, already_paid)
        } else if self.pay_blood_magic_cost(entity, cost) {
            (true, Fixed::ZERO)
        } else {
            let spent = self.spend_mana(entity, Fixed::from_int(cost));
            if cost > 0 {
                self.on_ability_mana_spent_glacial_guard(entity, cost);
                self.on_mana_spent_nether_ward(entity, cost);
                self.on_mana_spent_largo(entity, cost);
            }
            (false, spent)
        };
        if procs_on_cast {
            self.on_spell_cast_equilibrium(entity, ability);
        }
        let is_attack_ability = def
            .and_then(|def| dotaoss_core::ability_data(def.key))
            .is_some_and(|data| data.behavior.has(dotaoss_core::Behavior::ATTACK));
        if !is_attack_ability {
            self.on_cast_committed_neutral_to(entity, cost, paid_in_blood, commit.unit);
        }
        self.set_ability_cooldown(entity, bill.at, ability, cooldown);
        self.on_ability_cast_rubick(entity, bill.at, ability);
        self.tell_cast(commit, Some(bill.held.level));
        paid
    }

    /// Pays mana for a cast whose [`CastPlan`](dotaoss_core::cast_plan::CastPlan) deferred payment
    /// past its cast point (e.g. Hoof Stomp paying when the stomp lands).
    pub fn pay_deferred_cast_mana(&mut self, entity: Entity, cost: i32) -> Fixed {
        if cost <= 0 || self.pay_blood_magic_cost(entity, cost) {
            return Fixed::ZERO;
        }
        let spent = self.spend_mana(entity, Fixed::from_int(cost));
        self.on_ability_mana_spent_glacial_guard(entity, cost);
        self.on_mana_spent_nether_ward(entity, cost);
        self.on_mana_spent_largo(entity, cost);
        spent
    }

    pub fn set_ability_cooldown(
        &mut self,
        entity: Entity,
        at: usize,
        ability: AbilityId,
        cooldown: Option<u32>,
    ) {
        let Some(cooldown) = cooldown else {
            return;
        };
        let one_song_a_beat = Self::is_largo_song(ability) && !self.strums_double_songs(entity);
        if let Some(book) = self.abilities.get_mut(entity) {
            if let Some(held) = book.slots.get_mut(at) {
                held.cooldown = cooldown;
            }
            if one_song_a_beat {
                for held in &mut book.slots {
                    if Self::is_largo_song(held.id) {
                        held.cooldown = cooldown;
                    }
                }
            }
        }
        self.share_savage_roar_cooldown(entity, ability, cooldown);
        self.share_discipline_cooldown(entity, ability, at, cooldown);
        self.sync_astral_spirit_echo_stomp_cooldown(entity, ability, cooldown);
    }

    /// Ticks before the slot can cast, including a possible Scepter recast.
    pub fn cast_wait(
        &self,
        entity: Entity,
        ability: crate::game::AbilityState,
        def: &dotaoss_core::AbilityDef,
    ) -> u32 {
        if let Some(charged_wait) = self.charge_lockout(entity, ability) {
            return charged_wait;
        }
        if ability.cooldown == 0 || def.toggle() {
            return ability.cooldown;
        }
        self.oblivion_recast_wait(entity, ability.id)
            .map_or(ability.cooldown, |wait| wait.min(ability.cooldown))
    }

    /// Gives every real enemy hero near a cast it sees one charge, on the first active stick or
    /// wand of its inventory that has room for it. The cast of any unit a player has charges
    /// them, not a hero's alone.
    fn charge_nearby_items(&mut self, commit: CastCommit) {
        let caster = commit.caster;
        let remains = self.alive(caster);
        // One that dies of its cast is judged as it stood when the cast went off.
        let at = if remains {
            self.pos(caster)
        } else {
            commit.from
        };
        let (Some(at), Some(side), true) = (at, commit.side, commit.by_a_player) else {
            return;
        };
        let mut projecting = Vec::new();
        for other in self.entities.iter() {
            let Some(other_side) = self.team.get(other).copied() else {
                continue;
            };
            let sees = || {
                if remains {
                    self.shows(other_side, caster)
                } else {
                    commit.was_seen_by(other_side)
                }
            };
            if other_side == side || !self.is_real_hero(other) || !sees() {
                continue;
            }
            let Some(from) = self.pos(other) else {
                continue;
            };
            let holder = self.owner.get(other).copied();
            let Some(bag) = self.inventory.get(other) else {
                continue;
            };
            let charged = bag
                .slots
                .iter()
                .take(rules::INVENTORY_SLOTS)
                .enumerate()
                .find_map(|(slot, held)| {
                    let stack = held.as_ref()?;
                    let def = item_def(stack.id)?;
                    let radius = def.charge_radius()?;
                    let gains = stack.mute == 0
                        && stack.charges < def.cast_charges
                        && !super::gear::item_muted_for_foreign_owner(holder, stack)
                        && from.within(
                            at,
                            self.item_passive_reach(other, stack, radius) + commit.bound,
                        );
                    gains.then_some((slot, def.cast_charges))
                });
            if let Some((slot, cap)) = charged
                && let Some(stack) = self
                    .inventory
                    .get_mut(other)
                    .and_then(|bag| bag.slots[slot].as_mut())
            {
                stack.charges = stack.charges.saturating_add(1).min(cap);
                let item = stack.id;
                if self.nothl_counterpart(other).is_some() {
                    projecting.push((other, item));
                }
            }
        }
        for &(unit, item) in &projecting {
            let seen_by_both = self
                .nothl_counterpart(unit)
                .is_some_and(|other| projecting.contains(&(other, item)));
            if !seen_by_both {
                self.note_nothl_charges(unit, item, 1);
            }
        }
    }
}
