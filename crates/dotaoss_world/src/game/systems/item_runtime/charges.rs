//! Charge-based recovery, death-charge passives, and their ground effects.

use dotaoss_core::{HolyLocket, ModifierKind, SoulRelease, clamp_to_map, item_def, rules};
use dotaoss_proto::{EffectId, Inflictor, ItemId, Target, Team, Vec2};

use super::push_bounded;
use crate::engine::{Fnv, Specimen, StateHash};
use crate::game::{Entity, Landed, World};

const MAX_GROUND_DISTILLERS: usize = 32;

/// Dormant or vision-lingering ground soul bottle dropped by Essence Distiller.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Specimen)]
pub struct GroundDistiller {
    pub owner: Entity,
    pub team: Team,
    pub item: ItemId,
    pub at: Vec2,
    pub ticks_left: u32,
    pub latched: bool,
    pub latch_range: i32,
    pub latch_vision: i32,
    pub linger_ticks: u32,
    pub damage_per_second: i32,
    pub duration_ticks: u32,
    pub damage_effect: EffectId,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, StateHash, Specimen)]
#[state_hash(ext = 0xa0)]
pub struct ItemWaveDState {
    pub ground_distillers: Vec<GroundDistiller>,
}

impl ItemWaveDState {
    #[must_use]
    pub fn is_idle(&self) -> bool {
        self.ground_distillers.is_empty()
    }
}

impl StateHash for GroundDistiller {
    fn state_hash(&self, fnv: &mut Fnv) {
        self.owner.state_hash(fnv);
        self.team.state_hash(fnv);
        self.item.state_hash(fnv);
        self.at.state_hash(fnv);
        self.ticks_left.state_hash(fnv);
        self.latched.state_hash(fnv);
        self.latch_range.state_hash(fnv);
        self.latch_vision.state_hash(fnv);
        self.linger_ticks.state_hash(fnv);
        self.damage_per_second.state_hash(fnv);
        self.duration_ticks.state_hash(fnv);
        self.damage_effect.0.state_hash(fnv);
    }
}

impl World {
    /// Active handler for Urn of Shadows, Spirit Vessel, and Essence Distiller.
    pub(crate) fn use_soul_release(
        &mut self,
        user: Entity,
        item: ItemId,
        target: Target,
        spec: SoulRelease,
    ) -> bool {
        let Some((from, side)) = self.item_origin(user) else {
            return false;
        };
        if !self.alive(user) {
            return false;
        }
        let reach = self.item_cast_reach(user, item);
        match target {
            Target::Unit(id) => self.release_soul_to_unit(user, item, id, spec, reach),
            Target::Pos(aim) if spec.ground_duration_ticks > 0 => {
                let aim = clamp_to_map(aim);
                if !from.within(aim, rules::units(reach)) {
                    return false;
                }
                push_bounded(
                    &mut self.item_wave_d.ground_distillers,
                    MAX_GROUND_DISTILLERS,
                    GroundDistiller {
                        owner: user,
                        team: side,
                        item,
                        at: aim,
                        ticks_left: spec.ground_duration_ticks,
                        latched: false,
                        latch_range: spec.latch_range,
                        latch_vision: spec.latch_vision,
                        linger_ticks: spec.linger_vision_ticks,
                        damage_per_second: spec.damage_per_second,
                        duration_ticks: spec.duration_ticks,
                        damage_effect: spec.damage_effect,
                    },
                );
                true
            }
            _ => false,
        }
    }

    fn release_soul_to_unit(
        &mut self,
        user: Entity,
        item: ItemId,
        id: dotaoss_proto::EntityId,
        spec: SoulRelease,
        reach: i32,
    ) -> bool {
        let Some(mark) = self.of_wire(id) else {
            return false;
        };
        let Some(enemy) = self.item_combat_target(user, item, mark, reach) else {
            return false;
        };
        // The hostile modifier ticks even during Debuff Immunity. Its stat effects are dormant.
        let kind = if enemy {
            ModifierKind::SoulDamage {
                effect: spec.damage_effect,
                dps: spec.damage_per_second,
                current_hp_pct: spec.current_hp_drain_pct,
                restoration_cut_pct: spec.restoration_cut_pct,
                true_sight_and_vision: spec.true_sight_and_vision,
                since: self.tick,
            }
        } else {
            ModifierKind::SoulHeal {
                effect: spec.heal_effect,
                heal_per_second: spec.heal_per_second,
            }
        };
        self.put_item_modifier(user, item, mark, kind, spec.duration_ticks);
        true
    }

    /// Active handler for Holy Locket: castable on self or any living allied hero within cast range.
    pub(crate) fn use_holy_locket(
        &mut self,
        user: Entity,
        slot: usize,
        item: ItemId,
        target: Target,
        spec: HolyLocket,
    ) -> bool {
        let Some(mark) = self.item_unit_target(target) else {
            return false;
        };
        let reach = self.item_cast_reach(user, item);
        if !self.alive(user) || self.item_combat_target(user, item, mark, reach).is_none() {
            return false;
        }
        let charges = i32::from(self.charges_in(user, slot));
        if charges <= 0 {
            return false;
        }
        if spec.active_heal_amp_pct > 0 && spec.active_buff_ticks > 0 {
            let kind = ModifierKind::HealAmpBuff {
                effect: EffectId::HOLY_LOCKET_BUFF,
                amp_pct: spec.active_heal_amp_pct,
            };
            self.put_item_modifier(user, item, mark, kind, spec.active_buff_ticks);
            self.ensure_stats(mark);
        }
        let hp = charges * spec.hp_per_charge;
        let mana = charges * spec.mana_per_charge;
        self.restore_pools(user, mark, (hp, mana), Some(Inflictor::Item(item)));
        true
    }

    /// Whether a death at `at` charges what `hero` carries. Dota 7.42a (build 7029): a Tempest
    /// Double gathers nothing, and of a hero out in Nothl Projection the nearer of soul and body.
    fn gathers_death_charges(&self, hero: Entity, at: dotaoss_proto::Vec2) -> bool {
        let is_double = self.is_tempest_double(hero);
        let Some(other) = self.nothl_counterpart(hero) else {
            return !is_double;
        };
        let away = |unit| self.pos(unit).map(|from| from.distance_squared(at));
        match (away(hero), away(other)) {
            (Some(own), Some(others)) => own < others || (own == others && !is_double),
            _ => !is_double,
        }
    }

    /// Grants a self-death Vessel charge, charges all nearby allied Urn of Shadows holders
    /// (patch 7.40), and selects one nearest/empty upgraded Vessel/Distiller recipient.
    pub(crate) fn feed_death_charges(&mut self, fall: &crate::game::FallenBody) {
        if !self.is_primary_hero(fall.root) {
            return;
        }
        let fallen = fall.body;
        let Some((at, fallen_team)) = self.item_origin(fallen) else {
            return;
        };
        if !matches!(fallen_team, Team::Radiant | Team::Dire) {
            return;
        }
        if let Some((slot, _, spec)) = self.death_charge_candidate(fallen, |_, spec| {
            spec.self_death == dotaoss_core::SelfDeathCharge::Full
        }) {
            self.add_death_charges(fallen, slot, spec);
        } else if let Some((slot, false, _)) = self.death_charge_candidate(fallen, |_, spec| {
            spec.self_death == dotaoss_core::SelfDeathCharge::OneIfEmpty
        }) {
            let holder = self.item_charge_holder(fallen, slot);
            if let Some(stack) = self
                .inventory
                .get_mut(holder)
                .and_then(|bag| bag.slots[slot].as_mut())
                && stack.charges == 0
            {
                stack.charges = 1;
            }
        }
        let mut urn_grants = Vec::new();
        let mut upgraded_best: Option<(bool, i64, u32)> = None;
        let mut upgraded_winner = None;
        for holder in self.entities.iter() {
            if !self.alive(holder)
                || !self.is_non_illusion_hero(holder)
                || !self.gathers_death_charges(holder, at)
                || self.team.get(holder).copied() != Some(fallen_team.enemy())
            {
                continue;
            }
            let Some(pos) = self.pos(holder) else {
                continue;
            };
            let in_radius = |spec: dotaoss_core::DeathCharge| {
                pos.within(at, self.item_reach(holder, spec.radius))
            };
            if let Some((slot, nonempty, spec)) = self.death_charge_candidate(holder, |id, spec| {
                id != ItemId::URN_OF_SHADOWS && in_radius(spec)
            }) {
                let key = (nonempty, pos.distance_squared(at), holder.index().0);
                if upgraded_best.is_none_or(|best_key| key < best_key) {
                    upgraded_best = Some(key);
                    upgraded_winner = Some((holder, slot, spec));
                }
            }
            let urn_passed_over = self
                .death_charge_candidate(holder, |_, spec| spec.takes_urn_charge && in_radius(spec))
                .is_some();
            if !urn_passed_over
                && let Some((slot, _, spec)) = self.death_charge_candidate(holder, |id, spec| {
                    id == ItemId::URN_OF_SHADOWS && in_radius(spec)
                })
            {
                let holder = self.item_charge_holder(holder, slot);
                if !urn_grants.iter().any(|&(unit, _, _)| unit == holder) {
                    urn_grants.push((holder, slot, spec));
                }
            }
        }
        for (holder, slot, spec) in urn_grants {
            self.add_death_charges(holder, slot, spec);
        }
        if let Some((holder, slot, spec)) = upgraded_winner {
            self.add_death_charges(holder, slot, spec);
        }
    }

    fn death_charge_candidate(
        &self,
        holder: Entity,
        accepts: impl Fn(ItemId, dotaoss_core::DeathCharge) -> bool,
    ) -> Option<(usize, bool, dotaoss_core::DeathCharge)> {
        self.active_item_stacks(holder)
            .filter_map(|(slot, stack)| {
                let spec = item_def(stack.id)?.death_charge?;
                let held = self.held_in_bag(self.item_charge_holder(holder, slot), slot)?;
                accepts(stack.id, spec).then_some(((held.charges > 0, slot), spec))
            })
            .min_by_key(|(key, _)| *key)
            .map(|((nonempty, slot), spec)| (slot, nonempty, spec))
    }

    fn add_death_charges(&mut self, holder: Entity, slot: usize, spec: dotaoss_core::DeathCharge) {
        let holder = self.item_charge_holder(holder, slot);
        if let Some(stack) = self
            .inventory
            .get_mut(holder)
            .and_then(|bag| bag.slots[slot].as_mut())
        {
            let gain = if stack.charges == 0 {
                spec.initial_charges
            } else {
                spec.additional_charges
            };
            stack.charges = stack.charges.saturating_add(gain);
            let item = stack.id;
            self.note_nothl_charges(holder, item, i16::from(gain));
        }
    }

    /// Consecrated Wraps damage hook: on enemy player or Roshan damage, resets charge
    /// recharge timer and consumes held charges to grant an all-damage barrier + MS burst.
    pub(crate) fn on_consecrated_wraps_damage(&mut self, blow: &Landed) {
        if !self.is_non_illusion_hero(blow.target) {
            return;
        }
        self.apply_consecrated_wraps_burst(blow.target);
    }

    fn apply_consecrated_wraps_burst(&mut self, target: Entity) {
        self.sync_mirrored_inventory(target);
        let found = self.active_item_stacks(target).find_map(|(slot, stack)| {
            let barrier = item_def(stack.id)?.charge_barrier?;
            Some((slot, stack.id, stack.charges, barrier))
        });
        let Some((slot, item, charges, cb)) = found else {
            return;
        };
        // Reset recharge countdown on player/Roshan damage (Note0).
        let holder = self.item_charge_holder(target, slot);
        if let Some(bag) = self.inventory.get_mut(holder)
            && let Some(stack) = bag.slots[slot].as_mut()
        {
            stack.recharge_left = cb.recharge_ticks.min(u32::from(u16::MAX)) as u16;
            if charges > 0 {
                stack.charges = 0;
                stack.touched = true;
            }
        }
        self.sync_mirrored_inventories();
        if charges == 0 {
            return;
        }
        let added = i32::from(charges) * cb.barrier_per_stack;
        let existing_left = self
            .modifiers
            .get(target)
            .and_then(|on_it| {
                on_it.active().find_map(|h| match h.kind {
                    ModifierKind::ConsecratedBarrier { left, .. } => Some(left),
                    _ => None,
                })
            })
            .unwrap_or(0);
        let new_left = (existing_left + added).min(cb.max_barrier);
        self.put_item_modifier(
            target,
            item,
            target,
            ModifierKind::ConsecratedBarrier {
                left: new_left,
                stacks: charges,
            },
            cb.duration_ticks,
        );
        self.tell_item_proc(item, target, None);
    }

    pub(crate) fn tick_ground_distillers(&mut self) {
        self.retain_item_records(
            |world| &mut world.item_wave_d.ground_distillers,
            |world, bottle| {
                if bottle.ticks_left == 0 {
                    return false;
                }
                bottle.ticks_left -= 1;
                if !bottle.latched
                    && let Some(victim) = world.distiller_target(bottle)
                {
                    let kind = ModifierKind::SoulDamage {
                        effect: bottle.damage_effect,
                        dps: bottle.damage_per_second,
                        current_hp_pct: 0,
                        restoration_cut_pct: 0,
                        true_sight_and_vision: true,
                        since: world.tick,
                    };
                    world.put_item_modifier(
                        bottle.owner,
                        bottle.item,
                        victim,
                        kind,
                        bottle.duration_ticks + 1,
                    );
                    bottle.latched = true;
                    bottle.ticks_left = bottle.linger_ticks;
                }
                bottle.ticks_left > 0
            },
        );
    }

    fn distiller_target(&self, bottle: &GroundDistiller) -> Option<Entity> {
        let reach = rules::units(bottle.latch_range);
        self.entities
            .iter()
            .filter_map(|other| {
                if !self.alive(other)
                    || !self.is_non_illusion_hero(other)
                    || self.team.get(other).copied() != Some(bottle.team.enemy())
                    || self
                        .stats
                        .get(other)
                        .is_some_and(|s| s.invulnerable || s.out_of_world)
                {
                    return None;
                }
                let pos = self.pos(other)?;
                pos.within(bottle.at, reach)
                    .then(|| (pos.distance_squared(bottle.at), other))
            })
            .min_by_key(|(distance, other)| (*distance, other.index().0))
            .map(|(_, other)| other)
    }

    /// Temporary sight circles contributed by Essence Distiller ground bottles.
    pub(crate) fn ground_distiller_sights(
        &self,
    ) -> impl Iterator<Item = (Team, Vec2, i32, bool)> + '_ {
        self.item_wave_d
            .ground_distillers
            .iter()
            .filter_map(|bottle| {
                (bottle.ticks_left > 0 && bottle.latch_vision > 0).then_some((
                    bottle.team,
                    bottle.at,
                    bottle.latch_vision,
                    false,
                ))
            })
    }
}
