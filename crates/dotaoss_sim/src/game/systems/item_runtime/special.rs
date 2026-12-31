//! Item-specific handlers for effects with bespoke state or order rules.

use dotaoss_core::{
    Damage, GoldRange, ItemPotency, ModifierKind, UNHOLY_RAMP_TICKS, item_def, kind_def, rules,
    unholy_borrowed_hp,
};
use dotaoss_proto::{DamageKind, Fixed, Inflictor, ItemId, SlotId, Target, Team, UnitKind};

use super::super::cadence::{beats, period_of};
use crate::game::{
    AeonProcCount, AreaQuery, ChannelingMeteor, Entity, GoldPool, ItemStack, Landed, MantaIllusion,
    MantaSplit, MeteorPayload, Modifier, PendingMeteor, Pierce, StaticChargeDraws, UnitOrder,
    World, wire_id, works_unholy_strength,
};

use crate::game::systems::illusion::{IllusionLifetime, IllusionSpec};

/// Minimum non-removal damage instance that can trigger Mjollnir Static Charge.
const STATIC_CHARGE_MIN_DAMAGE: i32 = 5;

fn is_domination_helm(item: ItemId) -> bool {
    matches!(
        item,
        ItemId::HELM_OF_THE_DOMINATOR | ItemId::HELM_OF_THE_OVERLORD
    )
}

impl World {
    pub fn begin_manta(&mut self, hero: Entity) -> bool {
        if !self.alive(hero) || self.hero.get(hero).is_none() {
            return false;
        }
        let Some(def) = item_def(ItemId::MANTA) else {
            return false;
        };
        let invuln_ticks = def.value_ticks("invuln_duration").max(1);
        // The split begins with a basic dispel and a full disjoint.
        self.dispel(
            hero,
            crate::game::Dispel::Debuffs,
            crate::game::DispelPower::Basic,
        );
        let relocated = self.pos(hero).and_then(|at| {
            self.relocate_unit(
                hero,
                at,
                crate::game::RelocateSpec {
                    disjoint: true,
                    ..Default::default()
                },
            )
            .landing()
        });
        if relocated.is_none() {
            self.disjoint(hero);
        }
        self.call_off_aims_at(hero);
        self.set_order(hero, UnitOrder::Stand);
        // Despawn previous Manta illusions owned by this hero.
        let mut old = Vec::new();
        self.manta.illusions.retain(|entry| {
            if entry.owner == hero {
                old.push(entry.illusion);
                false
            } else {
                self.entities.contains(entry.illusion)
            }
        });
        for ill in old {
            self.despawn(ill);
        }
        self.put_item_modifier(
            hero,
            ItemId::MANTA,
            hero,
            ModifierKind::MantaPhase,
            invuln_ticks,
        );
        self.manta.splits.retain(|split| split.hero != hero);
        self.manta.splits.push(MantaSplit {
            hero,
            land_tick: self.tick + invuln_ticks,
        });
        self.ensure_stats(hero);
        true
    }

    /// Builds `1 + count` formation spots around `from.pos` for Manta Style: the cast origin plus
    /// `count` clear same-elevation spots at Dota's 72-unit Manta formation offset (probing
    /// cardinal and diagonal directions first before local fallback so nearby obstacles neither
    /// collapse the split nor cliff-jump units far away).
    fn manta_formation_slots(
        &self,
        hero: Entity,
        from: crate::game::Transform,
        count: usize,
    ) -> Vec<dotaoss_proto::Vec2> {
        let mut slots = Vec::with_capacity(count + 1);
        slots.push(from.pos);
        let directions: [u16; 8] = [
            0,
            1 << 14,
            1 << 15,
            3 << 14,
            1 << 13,
            3 << 13,
            5 << 13,
            7 << 13,
        ];
        let origin_tier = self.ground.tier(from.pos);
        let min_sep = self
            .hull
            .get(hero)
            .map_or(rules::units(rules::HERO_COLLISION), |hull| hull.collision);
        for offset in [108, 144, 72] {
            let reach = rules::units(offset);
            for &offset_brads in &directions {
                if slots.len() > count {
                    break;
                }
                let facing = dotaoss_proto::Angle {
                    brads: from.facing.brads.wrapping_add(offset_brads),
                };
                let aim = dotaoss_core::point_ahead(from.pos, facing, reach);
                if self.landing_clear(hero, aim)
                    && self.ground.tier(aim) == origin_tier
                    && slots.iter().all(|&taken| !aim.within(taken, min_sep))
                {
                    slots.push(aim);
                }
            }
        }
        if slots.len() < count + 1 {
            let max_drift = rules::units(256);
            let reach = rules::units(108);
            for &offset_brads in &directions {
                if slots.len() > count {
                    break;
                }
                let facing = dotaoss_proto::Angle {
                    brads: from.facing.brads.wrapping_add(offset_brads),
                };
                let aim = dotaoss_core::point_ahead(from.pos, facing, reach);
                if let Some(spot) = self.open_landing_for(hero, aim)
                    && spot.within(from.pos, max_drift)
                    && self.ground.tier(spot) == origin_tier
                    && slots.iter().all(|&taken| !spot.within(taken, min_sep))
                {
                    slots.push(spot);
                }
            }
        }
        while slots.len() < count + 1 {
            slots.push(from.pos);
        }
        slots
    }

    fn finish_manta_split(&mut self, hero: Entity) {
        if !self.alive(hero) {
            return;
        }
        let (Some(def), Some(from)) = (item_def(ItemId::MANTA), self.transform.get(hero).copied())
        else {
            return;
        };
        let count = def.value_int("images_count").clamp(1, 4) as usize;
        let duration_ticks = def.value_ticks("illusion_duration").max(1);
        let potency_pct = def.value_int("illusion_effectiveness").clamp(0, 100) as u8;
        let ranged = self
            .stats
            .get(hero)
            .is_some_and(|stats| !stats.counts_as_melee);
        let dealt_pct = if ranged {
            100 + def.value_int("images_do_damage_percent_ranged")
        } else {
            100 + def.value_int("images_do_damage_percent_melee")
        }
        .max(0);
        let taken_pct = (100 + def.value_int("images_take_damage_percent")).max(100);
        let dealt_bp = dealt_pct * rules::NOMINAL_BP / 100;
        let taken_bp = taken_pct * rules::NOMINAL_BP / 100;
        let mut slots = self.manta_formation_slots(hero, from, count);
        let mut roll = self.rng.for_unit_at_tick(
            crate::game::Purpose::SpellChoice,
            crate::game::wire_id(hero),
            self.tick,
        );
        for i in (1..slots.len()).rev() {
            slots.swap(i, roll.below(i as u32 + 1) as usize);
        }
        if let Some(transform) = self.transform.get_mut(hero) {
            transform.set_down(slots[0]);
        }
        for &pos in &slots[1..] {
            if let Some(illusion) = self.spawn_illusion(IllusionSpec {
                owner: hero,
                template_unit: hero,
                pos,
                facing: from.facing,
                dealt_bp,
                taken_bp,
                item_potency: ItemPotency::from_percent(potency_pct),
                inflictor: Some(Inflictor::Item(ItemId::MANTA)),
                lifetime: IllusionLifetime::OnIllusion(duration_ticks),
                bounty_override: None,
                copy_hp_mana: true,
            }) {
                self.manta.illusions.push(MantaIllusion {
                    owner: hero,
                    illusion,
                });
            }
        }
        self.call_off_aims_at(hero);
        self.settle();
    }

    pub fn toggle_unholy_strength(&mut self, user: Entity, slot: usize, item: ItemId) -> bool {
        if !self.alive(user) {
            return false;
        }
        if let Some((held_item, ramp_ticks)) = self.unholy_strength(user) {
            for stack in self
                .inventory
                .get_mut(user)
                .into_iter()
                .flat_map(|bag| bag.every_stack_mut())
                .filter(|stack| stack.id == held_item)
            {
                stack.active = false;
            }
            self.close_unholy_strength(user, held_item, ramp_ticks);
            if held_item == item {
                return true;
            }
        }
        if let Some(stack) = self
            .inventory
            .get_mut(user)
            .and_then(|bag| bag.usable_stack_mut(slot))
        {
            stack.active = true;
        }
        self.wear_unholy_strength(user, item);
        true
    }

    pub fn unholy_strength_off_on_death(&mut self, entity: Entity) {
        self.remove_modifiers_where(entity, crate::game::RemovalReason::Teardown, |h| {
            matches!(h.kind, ModifierKind::UnholyStrength { .. })
        });
        if let Some(bag) = self.inventory.get_mut(entity) {
            for stack in bag.every_stack_mut() {
                if works_unholy_strength(stack.id) {
                    stack.active = false;
                }
            }
        }
    }

    /// Lets every item toggled on work again for whoever holds it once more: one taken from the
    /// backpack when its mute runs out, one picked up at once, an illusion's as it appears (Dota
    /// 7.42a, build 7029).
    fn resume_unholy_strength(&mut self) {
        let toggled_on = |stack: &ItemStack| stack.active && works_unholy_strength(stack.id);
        let resuming: Vec<(Entity, ItemId)> = self
            .inventory
            .iter()
            .filter(|(_, bag)| bag.slots.iter().flatten().any(toggled_on))
            .filter(|&(entity, _)| {
                self.alive(entity)
                    && (self.is_hero(entity) || self.has_hero_inventory(entity))
                    && self.unholy_strength(entity).is_none()
            })
            .filter_map(|(entity, _)| {
                self.active_item_stacks(entity)
                    .find(|(_, stack)| toggled_on(stack))
                    .map(|(_, stack)| (entity, stack.id))
            })
            .collect();
        for (entity, item) in resuming {
            self.wear_unholy_strength(entity, item);
        }
    }

    fn wear_unholy_strength(&mut self, bearer: Entity, item: ItemId) {
        self.put_item_modifier(
            bearer,
            item,
            bearer,
            ModifierKind::UnholyStrength {
                item,
                ramp_ticks: 0,
                since: self.tick,
            },
            None,
        );
        self.ensure_stats(bearer);
    }

    fn tick_unholy_strength(&mut self) {
        self.grow_unholy_strength();
        // Last, so that one taken up again lends and drains nothing before the next tick.
        self.resume_unholy_strength();
    }

    fn grow_unholy_strength(&mut self) {
        let bearers: Vec<(Entity, ItemId, u8)> = self
            .entities
            .iter()
            .filter_map(|entity| {
                self.modifiers.get(entity)?.active().find_map(|held| {
                    if let ModifierKind::UnholyStrength {
                        item, ramp_ticks, ..
                    } = held.kind
                    {
                        Some((entity, item, ramp_ticks))
                    } else {
                        None
                    }
                })
            })
            .collect();
        for (entity, item, ramp_ticks) in bearers {
            if self.settle_lost_unholy_strength(entity) {
                self.ensure_stats(entity);
                continue;
            }
            if ramp_ticks < UNHOLY_RAMP_TICKS {
                let next_ramp = ramp_ticks + 1;
                let delta_hp =
                    unholy_borrowed_hp(item, next_ramp) - unholy_borrowed_hp(item, ramp_ticks);
                if let Some(on_it) = self.modifiers.get_mut(entity) {
                    for held in on_it.iter_mut() {
                        if let ModifierKind::UnholyStrength {
                            ramp_ticks: ref mut r,
                            ..
                        } = held.kind
                        {
                            *r = next_ramp;
                        }
                    }
                }
                let hp_before = self.health.get(entity).map_or(Fixed::ONE, |h| h.hp);
                self.ensure_stats(entity);
                if let Some(pool) = self.health.get_mut(entity) {
                    let max_hp = self.stats.get(entity).map_or(Fixed::ONE, |s| s.max_hp);
                    pool.hp = (hp_before + delta_hp).min(max_hp).max(Fixed::ONE);
                }
            }
            // Non-lethal HP removal drain (45 HP/s = 1.5 HP/tick at 30 Hz).
            let drain_per_sec =
                item_def(item).map_or(45, |def| def.value_int("unholy_health_drain_per_second"));
            if drain_per_sec > 0
                && !self.wears_illusion(entity)
                && let Some(pool) = self.health.get_mut(entity)
            {
                let drain = Fixed::from_ratio(drain_per_sec, rules::TICKS_PER_SECOND as i32);
                pool.hp = (pool.hp - drain).max(Fixed::ONE);
            }
        }
    }

    pub fn trigger_aeon_disk(&mut self, hero: Entity) {
        if !self.alive(hero) {
            return;
        }
        let Some(def) = item_def(ItemId::AEON_DISK) else {
            return;
        };
        self.dispel(
            hero,
            crate::game::Dispel::Debuffs,
            crate::game::DispelPower::Strong,
        );
        let buff_ticks = def.value_ticks("buff_duration").max(1);
        self.put_item_modifier(
            hero,
            ItemId::AEON_DISK,
            hero,
            ModifierKind::ComboBreaker,
            buff_ticks,
        );
        let proc_idx = if let Some(seat) = self.seat_of(hero) {
            let slot = self.seats[seat].slot;
            if let Some(entry) = self
                .item_proc_counters
                .aeon_procs
                .iter_mut()
                .find(|e| e.slot == slot)
            {
                let current = entry.procs;
                entry.procs = entry.procs.saturating_add(1).min(3);
                usize::from(current)
            } else {
                self.item_proc_counters
                    .aeon_procs
                    .push(AeonProcCount { slot, procs: 1 });
                0
            }
        } else {
            0
        };
        let cd_ticks = if self.wtf {
            0
        } else {
            let base = def
                .value("cooldown_duration")
                .map(|levels| levels[proc_idx.min(levels.len() - 1)].secs().ticks())
                .unwrap_or(def.cooldown);
            self.cooldown_after_rate(hero, base)
        };
        self.start_item_cooldown(hero, ItemId::AEON_DISK, cd_ticks);
        let holder = self.item_cooldown_holder(hero, ItemId::AEON_DISK);
        if let Some(bag) = self.inventory.get_mut(holder) {
            for stack in bag.every_stack_mut() {
                if stack.id == ItemId::AEON_DISK {
                    stack.touched = true;
                }
            }
        }
        self.ensure_stats(hero);
        self.tell_item_proc(ItemId::AEON_DISK, hero, None);
    }

    /// Transmute: any enemy creep but an ancient or a creep-hero, whoever controls it: a persuaded
    /// or enchanted creep and a summoned wolf die to it, one a Helm of the Dominator holds does not.
    pub fn cast_transmute(&mut self, user: Entity, target: Target, reach: i32) -> bool {
        let Some(on) = self.item_enemy_creep(user, target, reach, |_, on| !self.is_ancient(on))
        else {
            return false;
        };
        self.settle_transmute(user, on);
        true
    }

    /// Dota 7.42a build 6997 oracle: Batch 16 Hand of Midas (B16:36–41), B17:214 / B17:225.
    fn settle_transmute(&mut self, user: Entity, victim: Entity) {
        let creep_xp = self.bounty.get_mut(victim).map_or(0, |bounty| {
            bounty.gold = GoldRange::ZERO;
            bounty.team = 0;
            bounty.bonus = 0;
            std::mem::take(&mut bounty.xp)
        });
        let neutral = self.team.get(victim) == Some(&Team::Neutral);
        let camp = self.camp_home.get(victim).and_then(|home| home.camp);
        self.kill_by_hp_removal_from(
            Some(user),
            victim,
            Some(Inflictor::Item(ItemId::HAND_OF_MIDAS)),
        );
        if neutral {
            self.award_camp_madstone(user, camp);
        }
        if let Some(seat) = self.combat_seat_of(user) {
            let gold =
                item_def(ItemId::HAND_OF_MIDAS).map_or(160, |def| def.value_int("bonus_gold"));
            let before_gross = self.seats[seat].gold_gross();
            let amount = self.award_gold(seat, gold, GoldPool::Unreliable);
            let gross = i32::try_from(self.seats[seat].gold_gross().saturating_sub(before_gross))
                .unwrap_or(i32::MAX);
            if gross > 0 {
                let to = self.seats[seat].slot;
                let team = self.seats[seat].team;
                let source_told_to = self.who_may_know(victim, Some(team));
                self.events.push(crate::game::Event::Fact {
                    kind: dotaoss_proto::EventKind::Paid {
                        to,
                        team,
                        payment: dotaoss_proto::Payment::Gold {
                            amount,
                            gross,
                            why: dotaoss_proto::GoldWhy::Item(ItemId::HAND_OF_MIDAS),
                        },
                        from: Some(wire_id(victim)),
                    },
                    visible_to: crate::game::EventVisibility::OneTeam(team),
                    gold_hidden_from: None,
                    source_told_to,
                });
            }
            if creep_xp > 0 {
                let mut events = Vec::new();
                self.grant_xp(seat, creep_xp, &mut events);
                self.events.extend(events);
            }
        }
    }

    pub fn helm_target(&self, user: Entity, target: Target, reach: i32) -> Option<Entity> {
        self.item_unit_target(target)
            .filter(|&on| self.can_see_of(user, on) && self.item_in_reach(user, on, reach))
    }

    fn helm_control(&self, unit: Entity) -> Option<(Entity, ItemId)> {
        self.modifiers.get(unit)?.active().find_map(|held| {
            let Some(Inflictor::Item(item)) = held.inflictor else {
                return None;
            };
            let source = held.source?;
            (matches!(held.kind, ModifierKind::Dominated { .. }) && is_domination_helm(item))
                .then_some((source, item))
        })
    }

    pub fn remove_helm_creeps(
        &mut self,
        owner: SlotId,
        keep: Option<Entity>,
        sold: Option<ItemId>,
    ) {
        let doomed: Vec<_> = self
            .entities
            .iter()
            .filter(|&entity| {
                Some(entity) != keep
                    && self.owner.get(entity) == Some(&owner)
                    && self
                        .helm_control(entity)
                        .is_some_and(|(_, item)| sold.is_none_or(|sold| sold == item))
            })
            .collect();
        for unit in doomed {
            self.kill_by_hp_removal_from(None, unit, None);
        }
    }

    /// A dominated creep dies with the helm that holds it, sold or destroyed on the ground. A helm
    /// its owner drops, gives away or puts in a backpack holds it on.
    pub fn on_item_gone(&mut self, owner: SlotId, item: ItemId) {
        if is_domination_helm(item) {
            self.remove_helm_creeps(owner, None, Some(item));
        }
    }

    fn item_enemy_creep(
        &self,
        user: Entity,
        target: Target,
        reach: i32,
        eligible: impl Fn(UnitKind, Entity) -> bool,
    ) -> Option<Entity> {
        let on = self.item_unit_target(target)?;
        if !self.alive(user)
            || !self.alive(on)
            || !self.can_see_of(user, on)
            || self.team.get(on) == self.team.get(user)
        {
            return None;
        }
        let kind = *self.kind.get(on)?;
        (kind_def(kind).creep
            && !matches!(kind, UnitKind::Roshan | UnitKind::Tormentor)
            && !self.is_crystal_clone_entity(on)
            && !self.is_creep_hero(on)
            && !self
                .stats
                .get(on)
                .is_some_and(|stats| stats.invulnerable || stats.out_of_world)
            && eligible(kind, on)
            && self.item_in_reach(user, on, reach))
        .then_some(on)
    }

    pub fn travel_boots_tier(&self, user: Entity) -> u8 {
        self.active_item_stacks(user)
            .map(|(_, stack)| dotaoss_core::travel_boots_level(stack.id))
            .max()
            .unwrap_or(0)
    }

    pub fn travel_boots_tp_cooldown(&self, user: Entity) -> Option<u32> {
        let tier = self.travel_boots_tier(user);
        let id = match tier {
            2 => ItemId::TRAVEL_BOOTS_2,
            1 => ItemId::TRAVEL_BOOTS,
            _ => return None,
        };
        item_def(id).map(|d| d.value_ticks("tp_cooldown"))
    }

    pub fn travel_boots_channel_ticks(&self, user: Entity) -> Option<u32> {
        match self.travel_boots_tier(user) {
            2 => item_def(ItemId::TRAVEL_BOOTS_2).map(|d| d.value_ticks("tp_channel_time")),
            1 => Some(3 * rules::TICKS_PER_SECOND),
            _ => None,
        }
    }

    pub fn begin_meteor(
        &mut self,
        user: Entity,
        item: ItemId,
        target: Target,
        radius: i32,
        impact_hp_pct: i32,
        reach: i32,
    ) -> bool {
        let Target::Pos(at) = target else {
            return false;
        };
        let Some(from) = self.pos(user) else {
            return false;
        };
        if !self.alive(user) || !from.within(at, rules::units(reach)) {
            return false;
        }
        self.break_meteor(user);
        let radius = self.item_reach_units(user, radius);
        self.meteor_channels.channeling.push(ChannelingMeteor {
            caster: user,
            item,
            at,
            radius,
            impact_hp_pct,
        });
        true
    }

    pub fn break_meteor(&mut self, user: Entity) {
        self.meteor_channels.channeling.retain(|c| c.caster != user);
    }

    pub fn complete_meteor(&mut self, user: Entity) {
        let Some(pos) = self
            .meteor_channels
            .channeling
            .iter()
            .position(|c| c.caster == user)
        else {
            return;
        };
        let chan = self.meteor_channels.channeling.remove(pos);
        let Some(team) = self.team.get(user).copied() else {
            return;
        };
        let land_ticks = item_def(chan.item)
            .map_or(15, |d| d.value_ticks("land_time"))
            .max(1);
        self.register_owned_record(PendingMeteor {
            caster: user,
            team,
            land_tick: self.tick + land_ticks,
            payload: MeteorPayload::Item {
                item: chan.item,
                at: chan.at,
                radius: chan.radius,
                impact_hp_pct: chan.impact_hp_pct,
            },
        });
    }

    fn land_pending_meteors(&mut self) {
        let now = self.tick;
        let landed = self
            .owned_effects
            .records
            .pending_meteors
            .extract(|meteor| now >= meteor.land_tick);
        for meteor in landed {
            self.land_meteor(meteor);
        }
    }

    fn land_meteor(&mut self, meteor: PendingMeteor) {
        let (item, at, radius, impact_hp_pct) = match meteor.payload {
            MeteorPayload::Item {
                item,
                at,
                radius,
                impact_hp_pct,
            } => (item, at, radius, impact_hp_pct),
            MeteorPayload::Starfall { target, damage } => {
                if self.valid_spell_hit_enemy(meteor.team, target, true) {
                    self.magic_hit(
                        meteor.caster,
                        dotaoss_proto::AbilityId::STARFALL,
                        target,
                        damage,
                    );
                }
                return;
            }
        };
        let Some(def) = item_def(item) else {
            return;
        };
        self.fell_trees_along(at, at, radius, meteor.caster);
        let impact = Damage::whole(def.value_int("impact_damage_units"));
        let building_pct = def.value_int("building_damage_pct").clamp(0, 100);
        let dps = def.value_int("burn_dps_units");
        let slow = def.value_int("burn_slow").clamp(0, 100) as u8;
        let burn_ticks = def.value_ticks("burn_duration").max(1);
        let stun_ticks = def.value_ticks("stun_duration").max(1);
        let targets: Vec<_> = self
            .item_foes_at(meteor.team, at, rules::units(radius))
            .filter_map(|on| {
                let kind = kind_def(*self.kind.get(on)?);
                (self.item_area_admits(on) && (kind.structure || kind.struck_by_area_spells))
                    .then_some((on, kind.structure))
            })
            .collect();
        for (on, building) in targets {
            let (damage, slow_pct, burn_pct) =
                self.meteor_target_impact(on, building, impact, building_pct, impact_hp_pct, slow);
            self.push_damage(
                Some(meteor.caster),
                on,
                damage,
                DamageKind::Magical,
                Some(Inflictor::Item(item)),
            );
            if !building {
                self.put_item_modifier(meteor.caster, item, on, ModifierKind::Stunned, stun_ticks);
            }
            let burn = ModifierKind::MeteorBurn {
                effect: dotaoss_proto::EffectId::METEOR_HAMMER_BURN,
                dps,
                slow_pct,
                building_pct: burn_pct,
                since: self.tick,
            };
            self.put_item_modifier(meteor.caster, item, on, burn, burn_ticks + 1);
        }
    }

    fn meteor_target_impact(
        &self,
        on: Entity,
        building: bool,
        impact: Damage,
        building_pct: i32,
        impact_hp_pct: i32,
        slow: u8,
    ) -> (Damage, u8, u8) {
        if building {
            return (impact.percent(building_pct), 0, building_pct as u8);
        }
        let pct_damage = if impact_hp_pct > 0 {
            self.stats.get(on).map_or(Damage::ZERO, |s| {
                Damage::fixed(s.max_hp).percent(impact_hp_pct)
            })
        } else {
            Damage::ZERO
        };
        (impact.saturating_add(pct_damage), slow, 100)
    }

    pub fn tick_meteor_burn(&mut self, entity: Entity, modifier: Modifier) {
        let ModifierKind::MeteorBurn {
            dps,
            building_pct,
            since,
            ..
        } = modifier.kind
        else {
            return;
        };
        if !self.alive(entity) {
            return;
        }
        let elapsed = self.tick.saturating_sub(since);
        if elapsed == 0 || !beats(elapsed, period_of(rules::TICKS_PER_SECOND)) {
            return;
        }
        let dmg = Damage::whole(dps).percent(i32::from(building_pct));
        if dmg > Damage::ZERO {
            let item = match modifier.inflictor {
                Some(Inflictor::Item(id)) => id,
                _ => ItemId::METEOR_HAMMER,
            };
            self.push_damage(
                modifier.source,
                entity,
                dmg,
                DamageKind::Magical,
                Some(Inflictor::Item(item)),
            );
        }
    }

    pub fn cast_static_charge(&mut self, user: Entity, target: Target, reach: i32) -> bool {
        let Some(on) = self.item_unit_or_self(user, target) else {
            return false;
        };
        if !self.alive(user) || !self.alive(on) || !self.item_ally_in_reach(user, on, reach) {
            return false;
        }
        let Some(kind) = self.kind.get(on).copied() else {
            return false;
        };
        if kind != UnitKind::Hero && !kind_def(kind).creep {
            return false;
        }
        let duration = item_def(ItemId::MJOLLNIR)
            .map_or(360, |d| d.value_ticks("static_duration"))
            .max(1);
        self.put_item_modifier(
            user,
            ItemId::MJOLLNIR,
            on,
            ModifierKind::StaticCharge { next_proc_tick: 0 },
            duration,
        );
        true
    }

    pub fn toggle_rapier(&mut self, user: Entity, slot: usize) -> bool {
        let holder = self.owner.get(user).copied();
        let Some(stack) = self
            .inventory
            .get_mut(user)
            .and_then(|bag| bag.usable_stack_mut(slot))
        else {
            return false;
        };
        if stack.id != ItemId::RAPIER
            || crate::game::systems::gear::item_muted_for_foreign_owner(holder, stack)
        {
            return false;
        }
        stack.level = if stack.level <= 1 { 2 } else { 1 };
        self.ensure_stats(user);
        true
    }

    pub fn drop_rapiers_on_death(&mut self, entity: Entity) {
        if !self.drops_owned_items(entity) {
            return;
        }
        debug_assert!(
            self.inventory_role.get(entity).is_none() || self.inventory.contains(entity),
            "a body whose bag drops on death still holds it when it falls"
        );
        let Some(pos) = self.pos(entity) else {
            return;
        };
        let mut dropped = Vec::new();
        if let Some(bag) = self.inventory.get_mut(entity) {
            for slot in &mut bag.slots {
                if slot.is_some_and(|s| s.id == ItemId::RAPIER)
                    && let Some(stack) = slot.take()
                {
                    dropped.push(stack);
                }
            }
        }
        for stack in dropped {
            self.lay_loot(stack, pos);
        }
    }

    pub fn receive_rapier(&self, unit: Entity, mut stack: ItemStack) -> ItemStack {
        if stack.id != ItemId::RAPIER {
            return stack;
        }
        if stack.owner != SlotId::UNOWNED {
            let owner_team = self
                .seats
                .iter()
                .find(|s| s.slot == stack.owner)
                .map(|s| s.team);
            let picker_team = self.team.get(unit).copied();
            if owner_team.is_some() && picker_team.is_some() && owner_team != picker_team {
                stack.owner = SlotId::UNOWNED;
            }
        }
        stack
    }

    pub fn tick_special_items(&mut self) {
        let mut ready_splits = Vec::new();
        let now = self.tick;
        self.manta.splits.retain(|split| {
            if now >= split.land_tick {
                ready_splits.push(split.hero);
                false
            } else {
                true
            }
        });
        for hero in ready_splits {
            self.finish_manta_split(hero);
        }
        self.land_pending_meteors();
        self.tick_unholy_strength();
    }

    /// Rolls Static Charge once for each qualifying hit on its wearer.
    #[inline(never)]
    pub fn on_damage_static_charge(&mut self, felt: &[Landed]) {
        let static_def = item_def(ItemId::MJOLLNIR);
        for blow in felt {
            if blow.removal || blow.reflected || blow.amount <= 0 {
                continue;
            }
            // Mjollnir Static Charge proc on buffed target taking >= 5 enemy damage.
            if blow.health_lost >= Fixed::from_int(STATIC_CHARGE_MIN_DAMAGE)
                && self.alive(blow.target)
                && let Some(attacker) = blow.source
                && self.team.get(attacker) != Some(&blow.side)
                && let Some(def) = static_def
                && let Some(next_proc) = self.modifiers.get(blow.target).and_then(|on_it| {
                    on_it.active().find_map(|h| match h.kind {
                        ModifierKind::StaticCharge { next_proc_tick } => Some(next_proc_tick),
                        _ => None,
                    })
                })
                && self.tick >= next_proc
            {
                let chance = def.value_int("static_chance").clamp(0, 100) as u32;
                if self.roll_static_charge(blow.target) < chance {
                    let cd = def.value_ticks("static_cooldown").max(1);
                    if let Some(on_it) = self.modifiers.get_mut(blow.target) {
                        for h in on_it.iter_mut() {
                            if let ModifierKind::StaticCharge {
                                ref mut next_proc_tick,
                            } = h.kind
                            {
                                *next_proc_tick = self.tick + cd;
                            }
                        }
                    }
                    self.fire_static_charge(blow.target, attacker, blow.side, def);
                }
            }
        }
    }

    /// A Static Charge roll in `0..100` for a blow on `holder` this tick. Every roll of a tick
    /// takes the next draws of the holder's stream at that tick, so neither a later blow in the
    /// same tick nor a blow in another tick repeats a draw.
    pub fn roll_static_charge(&mut self, holder: Entity) -> u32 {
        let now = self.tick;
        let draws = &mut self.item_proc_counters.static_charge_draws;
        draws.retain(|entry| entry.tick == now);
        let drawn = draws
            .iter()
            .find(|entry| entry.holder == holder)
            .map_or(0, |entry| entry.drawn);
        let mut stream = self.rng.for_static_charge(wire_id(holder), now, drawn);
        let roll = stream.below(100);
        let drawn = drawn.saturating_add(u8::try_from(stream.draws()).unwrap_or(u8::MAX));
        match draws.iter_mut().find(|entry| entry.holder == holder) {
            Some(entry) => entry.drawn = drawn,
            None => draws.push(StaticChargeDraws {
                holder,
                tick: now,
                drawn,
            }),
        }
        roll
    }

    /// Dota 7.42 Starforge passive Frostfire Burn: applies a distinct 3.0s 60 DPS + 15% slow
    /// debuff (`ModifierKind::StarforgeFrostfireBurn`) when a hard disable (Stun, Hex, Cyclone,
    /// Fear, Taunt, Sleep, or Banish) inflicted by an unmuted Starforge holder ends on an enemy
    /// non-structure unit.
    pub fn on_hard_disable_ended_starforge(
        &mut self,
        victim: Entity,
        disable_source: Option<Entity>,
    ) {
        let Some(source) = disable_source else {
            return;
        };
        let Some(victim_team) = self.team.get(victim).copied() else {
            return;
        };
        if !self.alive(victim)
            || self.team.get(source) == Some(&victim_team)
            || !self.struck_by_area_spells(victim)
            || self.illusion.get(source).is_some()
        {
            return;
        }
        if !self
            .active_item_stacks(source)
            .any(|(_, stack)| stack.id == ItemId::STARFORGE)
        {
            return;
        }
        self.ensure_stats(victim);
        if self
            .stats
            .get(victim)
            .is_some_and(|s| s.out_of_world || s.invulnerable)
        {
            return;
        }
        let Some(def) = item_def(ItemId::STARFORGE) else {
            return;
        };
        let dur = def.value_ticks("passive_debuff_duration").max(1);
        let slow = def.value_int("slow_pct").clamp(0, 100) as u8;
        let dps = def.value_int("burn_per_second");
        let kind = ModifierKind::StarforgeFrostfireBurn {
            dps,
            slow_pct: slow,
            since: self.tick,
        };
        self.put_item_modifier(source, ItemId::STARFORGE, victim, kind, dur + 1);
        self.tell_item_proc(ItemId::STARFORGE, source, Some(victim));
    }

    /// Periodic 1.0s burn tick for Starforge passive Frostfire Burn.
    pub fn tick_starforge_frostfire_burn(&mut self, entity: Entity, modifier: Modifier) {
        let ModifierKind::StarforgeFrostfireBurn { dps, since, .. } = modifier.kind else {
            return;
        };
        let since_then = self.tick.saturating_sub(since);
        if since_then == 0 || !beats(since_then, period_of(rules::TICKS_PER_SECOND)) {
            return;
        }
        if !self.alive(entity) || dps <= 0 {
            return;
        }
        self.push_hit(
            modifier.source,
            entity,
            dps,
            DamageKind::Magical,
            Some(Inflictor::Item(ItemId::STARFORGE)),
        );
    }

    fn fire_static_charge(
        &mut self,
        holder: Entity,
        attacker: Entity,
        holder_side: Team,
        def: &'static dotaoss_core::ItemDef,
    ) {
        let Some(center) = self.pos(holder) else {
            return;
        };
        let max_extra = def.value_int("static_strikes").max(1) as usize;
        let damage = def.value_int("static_damage");
        let radius = rules::units(def.value_int("static_radius"));
        let mut enemies = self.area_targets(
            AreaQuery::enemies(holder_side, center, radius, Pierce::NoBkb).seen_by(holder_side),
        );
        enemies.sort_by_key(|&e| {
            if e == attacker {
                -1
            } else {
                self.pos(e)
                    .map_or(i64::MAX, |pos| center.distance_squared(pos))
            }
        });
        let max_strikes = if enemies.first() == Some(&attacker) {
            max_extra + 1
        } else {
            max_extra
        };
        let caster = self
            .modifiers
            .get(holder)
            .and_then(|m| {
                m.active().find_map(|h| {
                    matches!(h.kind, ModifierKind::StaticCharge { .. }).then_some(h.source)
                })
            })
            .flatten()
            .unwrap_or(holder);
        if !enemies.is_empty() {
            self.tell_item_proc(ItemId::MJOLLNIR, holder, Some(attacker));
        }
        for target in enemies.into_iter().take(max_strikes) {
            self.push_item_magic_hit(caster, ItemId::MJOLLNIR, target, damage);
        }
    }
}

/// Trusted read-only views of toggled items, for a critic or shaping beside the simulation;
/// none of it is sent on the wire or read by a tick.
impl World {
    /// The health a living unit's Unholy Strength (Armlet of Mordiggian, Berserker's
    /// Sabatons) has lent it so far: what toggling it off would take back. Nothing for a
    /// unit without it, or a fallen one.
    pub fn unholy_borrowed_hp(&self, entity: Entity) -> Fixed {
        if !self.alive(entity) {
            return Fixed::ZERO;
        }
        self.unholy_strength(entity)
            .map_or(Fixed::ZERO, |(item, ramp_ticks)| {
                dotaoss_core::unholy_borrowed_hp(item, ramp_ticks)
            })
    }

    /// The maximum-health increase a living unit's Unholy Strength currently contributes via
    /// bonus strength, accounting for fractional base strength crossing a whole strength point.
    pub(crate) fn unholy_max_hp_loan(&self, entity: Entity) -> Fixed {
        if !self.alive(entity) {
            return Fixed::ZERO;
        }
        let Some((item, ramp_ticks)) = self.unholy_strength(entity) else {
            return Fixed::ZERO;
        };
        let Some(stats) = self.stats.get(entity) else {
            return dotaoss_core::unholy_borrowed_hp(item, ramp_ticks);
        };
        let str_with = stats.attributes.strength;
        let bonus_str = dotaoss_core::unholy_strength_bonus_str(item, ramp_ticks);
        let str_without = (str_with - bonus_str).max(Fixed::ZERO);
        let hp_delta = (dotaoss_core::strength_health(str_with)
            - dotaoss_core::strength_health(str_without))
        .max(0);
        Fixed::from_int(hp_delta)
    }

    /// Whether the item in one of a living unit's working slots is toggled on, as what the
    /// toggle does reads it. Working slots are the main inventory (`0..INVENTORY_SLOTS`) and
    /// [`dotaoss_proto::NEUTRAL_SLOT`]; the backpack and the stash work nothing. A muted stack,
    /// or one its holder may not use (another seat's unshareable item, a Rapier muted for
    /// its holder), is never on. By the item's use:
    ///
    /// - Unholy toggle (Armlet of Mordiggian, Berserker's Sabatons): on while its Unholy
    ///   Strength stands. The stack's own mark stays on while the item is put away or muted.
    /// - Plain toggle (Radiance's burn, Stonefeather Satchel): the stack's own mark. For
    ///   the Satchel on is Feathers (`dotaoss_core::stonefeather_bonus`), off is Stones.
    /// - Divine Rapier: on is its Spell Amplification mode (stack level 2), off its attack
    ///   damage mode (level 1).
    /// - Any other item: never on; it has no toggle.
    pub fn item_slot_active(&self, entity: Entity, slot: usize) -> bool {
        if !self.alive(entity) {
            return false;
        }
        let Some(stack) = self
            .inventory
            .get(entity)
            .and_then(|bag| bag.carried_stack(slot))
        else {
            return false;
        };
        let holder = self.owner.get(entity).copied();
        if stack.mute > 0 || crate::game::systems::gear::item_muted_for_foreign_owner(holder, stack)
        {
            return false;
        }
        match item_def(stack.id).map(|def| def.effect) {
            Some(dotaoss_core::UseSpec::UnholyToggle) => self
                .unholy_strength(entity)
                .is_some_and(|(item, _)| item == stack.id),
            Some(dotaoss_core::UseSpec::Toggle) => stack.active,
            Some(dotaoss_core::UseSpec::RapierToggle) => stack.level >= 2,
            _ => false,
        }
    }

    /// Whether a unit's neutral artifact is toggled on (Stonefeather Satchel's Feathers).
    pub fn neutral_item_active(&self, entity: Entity) -> bool {
        self.item_slot_active(entity, dotaoss_proto::NEUTRAL_SLOT)
    }

    /// The item and ramp of a unit's standing Unholy Strength.
    fn unholy_strength(&self, entity: Entity) -> Option<(ItemId, u8)> {
        self.modifiers
            .get(entity)?
            .active()
            .find_map(|held| match held.kind {
                ModifierKind::UnholyStrength {
                    item, ramp_ticks, ..
                } => Some((item, ramp_ticks)),
                _ => None,
            })
    }

    /// Takes back what Unholy Strength lent, whatever the item is left toggled to.
    fn close_unholy_strength(&mut self, entity: Entity, held_item: ItemId, ramp_ticks: u8) {
        let hp_before = self.health.get(entity).map_or(Fixed::ONE, |h| h.hp);
        let hp_lost = unholy_borrowed_hp(held_item, ramp_ticks);
        self.remove_modifiers_where(entity, crate::game::RemovalReason::Replaced, |h| {
            matches!(h.kind, ModifierKind::UnholyStrength { .. })
        });
        self.ensure_stats(entity);
        if let Some(pool) = self.health.get_mut(entity) {
            let cap = self.stats.get(entity).map_or(hp_before, |s| s.max_hp);
            pool.hp = (hp_before - hp_lost).max(Fixed::ONE).min(cap);
        }
    }

    pub fn settle_lost_unholy_strength(&mut self, entity: Entity) -> bool {
        let Some((item, ramp_ticks)) = self.unholy_strength(entity) else {
            return false;
        };
        if !self.stats.contains(entity) {
            return false;
        }
        let still_held = self.alive(entity)
            && self
                .active_item_stacks(entity)
                .any(|(_, stack)| stack.id == item && stack.active);
        if still_held {
            return false;
        }
        if self.alive(entity) {
            self.close_unholy_strength(entity, item, ramp_ticks);
        } else {
            self.unholy_strength_off_on_death(entity);
        }
        true
    }

    pub fn settle_all_lost_unholy_strength(&mut self) {
        let bearers: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&entity| self.unholy_strength(entity).is_some())
            .collect();
        for entity in bearers {
            let _ = self.settle_lost_unholy_strength(entity);
        }
    }
}
