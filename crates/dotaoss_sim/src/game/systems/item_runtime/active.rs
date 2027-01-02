//! Runs catalogue actives and emits the cast event after a successful use.

use dotaoss_core::{AllyUse, ItemDef, ModifierKind, UseSpec, visibility::item_used_visibility};
use dotaoss_proto::{AbilityId, Inflictor, ItemId, Target, Team};

use crate::game::{Entity, Event, EventVisibility, World, wire_id};

/// Tick-local visibility inputs captured when an item use took effect so its audience can be
/// finalized once same-tick invisibility breaks, disguise endings, and stat refreshes settle.
#[derive(Clone, Copy, Debug)]
pub struct ItemUseVisibilityMeta {
    user: Entity,
    item: ItemId,
    side: Team,
    seen_before: EventVisibility,
    target_seen_before: EventVisibility,
}

impl World {
    /// Uses an item at the moment its cast point lands, and tells it.
    /// `false`: nothing happened and nothing is spent. What it does names
    /// the item as its inflictor.
    pub fn use_effect(
        &mut self,
        user: Entity,
        slot: usize,
        used: (ItemId, &ItemDef),
        target: Target,
    ) -> bool {
        let seen_before = self.who_sees_actor_action(user);
        if !self.acting_as(Inflictor::Item(used.0), |world| {
            world.use_effect_of(user, slot, used, target)
        }) {
            return false;
        }
        self.tell_item_used(user, used.0, target, seen_before);
        true
    }

    /// Tells a use that took effect to the sides that actually saw the user
    /// before or after the effect (unit sight, never bare ground vision), and
    /// to its own side.
    pub fn tell_item_used(
        &mut self,
        user: Entity,
        item: ItemId,
        target: Target,
        seen_before: EventVisibility,
    ) {
        let side = self.team.get(user).copied().unwrap_or(Team::Neutral);
        let seen_after = self.who_sees_actor_action(user);
        let target_unit = match target {
            Target::Unit(id) => Some(id),
            _ => None,
        };
        let target_seen_before = target_unit.map_or(EventVisibility::Nobody, |id| {
            let sees = |team| {
                self.of_wire(id)
                    .is_some_and(|unit| self.sees_now(team, unit))
            };
            EventVisibility::of(sees(Team::Radiant), sees(Team::Dire))
        });
        let at = match target {
            Target::None | Target::Vector { .. } | Target::VectorUnit { .. } => None,
            Target::Pos(pos) => Some(pos),
            Target::Unit(id) => self.of_wire(id).and_then(|aimed| self.pos(aimed)),
        };
        let [radiant, dire] = [Team::Radiant, Team::Dire].map(|team| {
            item_used_visibility(
                item,
                side == team,
                seen_before.tells(team),
                seen_after.tells(team),
                at.map_or(target_unit.is_none(), |at| self.can_see_point(team, at)),
                target_unit.map(|_| target_seen_before.tells(team)),
            )
        });
        if self.building_tick_view {
            self.item_use_meta_scratch.push(ItemUseVisibilityMeta {
                user,
                item,
                side,
                seen_before,
                target_seen_before,
            });
        }
        self.events.push(Event::ItemUsed {
            caster: Some(wire_id(user)),
            item,
            at,
            target: target_unit,
            visible_to: EventVisibility::of(radiant.deliver, dire.deliver),
            point_told_to: EventVisibility::of(radiant.destination, dire.destination),
            target_told_to: EventVisibility::of(radiant.target, dire.target),
            source_told_to: EventVisibility::of(radiant.caster, dire.caster),
        });
    }

    /// Recomputes each tick-local `Event::ItemUsed`'s audience once same-tick invisibility breaks,
    /// disguise endings, exposes, deaths, and stat refreshes have settled, matching the tick's
    /// end-of-tick [`WorldView`](dotaoss_proto::WorldView) visibility.
    pub fn finalize_item_used_events(&mut self, events: &mut [Event]) {
        let mut meta_iter = self.item_use_meta_scratch.iter();
        for event in events.iter_mut() {
            let Event::ItemUsed {
                caster,
                item,
                at,
                target,
                visible_to,
                point_told_to,
                target_told_to,
                source_told_to,
            } = event
            else {
                continue;
            };
            let Some(&meta) = meta_iter.next() else {
                break;
            };
            debug_assert_eq!(*caster, Some(wire_id(meta.user)));
            debug_assert_eq!(*item, meta.item);
            let [radiant, dire] = [Team::Radiant, Team::Dire].map(|team| {
                let own_caster = meta.side == team;
                let caster_after = own_caster
                    || (self.carried(Some(team), meta.user)
                        && !self.mischief_disguises(Some(team), meta.user));
                let target_visible = target.map(|id| {
                    match self.of_wire(id).filter(|&unit| self.carried(None, unit)) {
                        Some(unit) => {
                            self.carried(Some(team), unit)
                                && !self.mischief_disguises(Some(team), unit)
                        }
                        None => meta.target_seen_before.tells(team),
                    }
                });
                item_used_visibility(
                    *item,
                    own_caster,
                    meta.seen_before.tells(team),
                    caster_after,
                    at.map_or(target.is_none(), |pos| self.can_see_point(team, pos)),
                    target_visible,
                )
            });
            *visible_to = EventVisibility::of(radiant.deliver, dire.deliver);
            *point_told_to = EventVisibility::of(radiant.destination, dire.destination);
            *target_told_to = EventVisibility::of(radiant.target, dire.target);
            *source_told_to = EventVisibility::of(radiant.caster, dire.caster);
        }
        debug_assert!(meta_iter.as_slice().is_empty());
        self.item_use_meta_scratch.clear();
    }

    /// Tells a passive or reactive ability/item trigger to the sides that see the carrier or
    /// target, withholding any unit handle that side does not see.
    pub fn tell_proc(&mut self, inflictor: Inflictor, carrier: Entity, target: Option<Entity>) {
        let carrier_told_to = self.who_sees_actor_action(carrier);
        let target_told_to =
            target.map_or(EventVisibility::Nobody, |t| self.who_sees_actor_action(t));
        let visible_to = EventVisibility::of(
            carrier_told_to.tells(Team::Radiant) || target_told_to.tells(Team::Radiant),
            carrier_told_to.tells(Team::Dire) || target_told_to.tells(Team::Dire),
        );
        self.events.push(Event::Proc {
            inflictor,
            carrier: wire_id(carrier),
            target: target.map(wire_id),
            visible_to,
            carrier_told_to,
            target_told_to,
        });
    }

    /// Tells a passive or reactive item trigger to the sides that see the carrier or target.
    pub fn tell_item_proc(&mut self, item: ItemId, carrier: Entity, target: Option<Entity>) {
        self.tell_proc(Inflictor::Item(item), carrier, target);
    }

    /// Tells a passive or reactive ability trigger to the sides that see the carrier or target.
    pub fn tell_ability_proc(
        &mut self,
        ability: AbilityId,
        carrier: Entity,
        target: Option<Entity>,
    ) {
        self.tell_proc(Inflictor::Ability(ability), carrier, target);
    }

    /// A use that grants a permanent upgrade (Moon Shard): to the allied hero aimed at, where the
    /// item aims at units, otherwise to the user.
    fn grant_on_use(
        &mut self,
        user: Entity,
        slot: usize,
        def: &ItemDef,
        upgrade: dotaoss_core::HeroUpgrade,
        target: Target,
    ) -> bool {
        // A copied Moon Shard would grant its upgrade and leave the real one in place.
        if !self.spends_physical_item(user, slot) {
            return false;
        }
        let recipient = match target {
            Target::Unit(wire) if def.aim == Some(dotaoss_proto::Aim::Unit) => {
                let Some(on) = self.of_wire(wire).filter(|&u| self.alive(u)) else {
                    return false;
                };
                if self.team.get(on) != self.team.get(user)
                    || !self.is_real_hero(on)
                    || !self.can_see_of(user, on)
                {
                    return false;
                }
                on
            }
            _ => user,
        };
        let granted =
            if upgrade == dotaoss_core::HeroUpgrade::MoonShard && self.is_spirit_bear(recipient) {
                self.grant_spirit_bear_moon_shard(user, recipient)
            } else {
                self.grant_upgrade_on(recipient, upgrade)
            };
        if granted {
            self.ensure_stats(recipient);
        }
        granted
    }

    pub fn grant_spirit_bear_moon_shard(&mut self, source: Entity, bear: Entity) -> bool {
        if self.has_effect(bear, dotaoss_core::MOON_SHARD_EFFECT) {
            return false;
        }
        if let Some(slot) = self
            .lone_druid
            .bears
            .iter_mut()
            .find(|slot| slot.bear == Some(bear))
        {
            slot.moon_shard = true;
        }
        let kind = ModifierKind::state(
            dotaoss_core::MOON_SHARD_EFFECT,
            dotaoss_core::ModFlags::UNDISPELLABLE,
        );
        self.put_stat_modifier(
            bear,
            crate::game::Modifier::from_delta(
                kind,
                Some(source),
                Some(Inflictor::Item(dotaoss_core::MOON_SHARD_ITEM)),
                None,
            ),
        );
        true
    }

    /// Armor Power eats the real Chainmail `user` holds in `slot`, aimed at itself: a mirrored
    /// clone eats its main's, and its mirror loses it with the main. A copy is no Chainmail.
    fn eat_chainmail(&mut self, user: Entity, slot: usize, target: Target) -> bool {
        if target != Target::Unit(wire_id(user))
            || !self.can_consume_chainmail(user)
            || !self.spends_physical_item(user, slot)
        {
            return false;
        }
        let holder = self.item_charge_holder(user, slot);
        let Some(held) = self
            .inventory
            .get_mut(holder)
            .and_then(|bag| bag.slot_mut(slot))
            .filter(|held| held.is_some_and(|stack| stack.id == ItemId::CHAINMAIL))
        else {
            return false;
        };
        *held = None;
        self.sync_mirrored_inventories();
        self.consume_chainmail(user);
        true
    }

    /// What using an item does to the world.
    fn use_effect_of(
        &mut self,
        user: Entity,
        slot: usize,
        (item, def): (ItemId, &ItemDef),
        target: Target,
    ) -> bool {
        if item == ItemId::CHAINMAIL {
            return self.eat_chainmail(user, slot, target);
        }
        if let Target::Pos(at) = target
            && !def.effect.placement_allowed(self.map, at)
        {
            return false;
        }
        if let Some(grant) = def
            .permanent
            .filter(|grant| grant.on == dotaoss_core::UpgradeOn::Use)
        {
            return self.grant_on_use(user, slot, def, grant.upgrade, target);
        }
        let with = Inflictor::Item(item);
        // What the user carries lengthens the reach the use is checked against, as it lengthened
        // the walk in.
        let reach = if def.effect.ignores_cast_range_bonus() {
            def.cast_range
        } else {
            self.reach_of(user, def.cast_range)
        };
        match def.effect {
            UseSpec::Toggle => {
                if let Some(stack) = self
                    .inventory
                    .get_mut(user)
                    .and_then(|bag| bag.usable_stack_mut(slot))
                {
                    stack.active = !stack.active;
                    self.ensure_stats(user);
                    true
                } else {
                    false
                }
            }
            UseSpec::Wave(_) => self.begin_area_wave(user, item),
            UseSpec::Support(support) => self.support_allies(user, item, def, support),
            UseSpec::TargetEffect(spec) => self.use_target_effect(user, item, def, spec, target),
            UseSpec::AreaEffect(spec) => self.use_area_effect(user, item, def, spec, target),
            UseSpec::Refresh { items } => self.refresh_cooldowns(user, items),
            UseSpec::None => false,
            UseSpec::Mend(drink) => {
                let drink = dotaoss_core::Mend {
                    total: self.item_pool_share(user, def, &target, drink.total),
                    ..drink
                };
                let reach = if drink.eats_a_tree {
                    self.tango_tree_reach(user, target, reach)
                } else {
                    reach
                };
                self.mend_with(
                    user,
                    target,
                    (drink, reach),
                    with,
                    def.is_allied_unit_mend(),
                )
            }
            UseSpec::PlantTree { ticks } => self.plant_a_tree(user, target, ticks, reach),
            UseSpec::FellTree => self.fell_a_tree(user, target, reach),
            UseSpec::Ward { units, ticks } => {
                let level = self.held_in_bag(user, slot).map_or(1, |s| s.level);
                let unit = units[usize::from(level.saturating_sub(1)).min(units.len() - 1)].unit();
                self.stand_ward(user, target, (item, unit), ticks, reach)
            }
            UseSpec::Dispense => self.dispense_ward(user, slot, target),
            UseSpec::Teleport(scroll) => self.begin_teleport(user, target, scroll, def.duration),
            UseSpec::SwitchMode => self.switch_mode(user, slot),
            UseSpec::Phase { ticks, .. } => {
                let ranged = self
                    .stats
                    .get(user)
                    .is_some_and(|stats| !stats.counts_as_melee);
                self.walk_through(user, ranged, ticks, with)
            }
            UseSpec::Blink { range, on_land } => {
                self.use_blink_with_land(user, item, target, self.reach_of(user, range), on_land)
            }
            UseSpec::Restore {
                hp_per_charge,
                mana_per_charge,
                ..
            } => {
                let charges = i32::from(self.charges_in(user, slot));
                let restores = (charges * hp_per_charge, charges * mana_per_charge);
                self.restore_with(user, restores, with)
            }
            UseSpec::Replenish { mana } => {
                let mana = self.item_pool_share(user, def, &target, mana);
                self.replenish_mana(user, target, mana, (with, reach))
            }
            UseSpec::Grenade(_) => self.throw_grenade(user, target, item),
            UseSpec::Ethereal { ticks, magic_pct } => {
                let ghost = ModifierKind::Ethereal {
                    effect: dotaoss_proto::EffectId::GHOST_FORM,
                    pct: magic_pct,
                };
                self.put_item_modifier(user, item, user, ghost, ticks);
                // In force from the use on: the tick's blows and missiles, felt after the use,
                // already meet a ghost.
                self.ensure_stats(user);
                true
            }
            UseSpec::Bottle(drink) => self.use_bottle(user, slot, target, drink),
            UseSpec::Eat { health, mana } => {
                // On an ally the item's own amounts land at the share its ally use names.
                let (health, mana) = match self.ally_use_on(user, def, &target) {
                    Some(AllyUse::Effect { percent }) => {
                        (health * percent / 100, mana * percent / 100)
                    }
                    _ => (health, mana),
                };
                self.eat_item(user, target, (health, mana), with, reach)
            }
            UseSpec::GrisGris => self.consume_grisgris(user),
            UseSpec::TargetNuke {
                damage,
                kind,
                kills_illusions,
                ..
            } => self.use_target_nuke(user, item, target, reach, (damage, kind, kills_illusions)),
            UseSpec::Purge(spec) => self.use_purge(user, item, target, reach, spec),
            UseSpec::ForcePush(kind) => self.use_force_push(user, item, target, kind, reach),
            UseSpec::Cyclone {
                ticks,
                drop_damage,
                ally_castable,
                movable_speed,
            } => self.use_cyclone(
                user,
                item,
                target,
                ticks,
                drop_damage,
                ally_castable,
                movable_speed,
                reach,
            ),
            UseSpec::SpellShield(spec) => self.use_spell_shield(user, item, target, spec, reach),
            UseSpec::Invisibility(spec) => self.use_invisibility(user, item, target, spec, reach),
            UseSpec::Dust {
                radius,
                duration,
                linger,
                slow_pct,
                damage,
            } => self.use_dust(user, item, radius, duration, linger, slow_pct, damage),
            UseSpec::GemScan {
                active_radius,
                duration,
            } => self.use_gem_scan(user, target, active_radius, duration, reach),
            UseSpec::Smoke {
                radius,
                break_radius,
                move_pct,
                ticks,
            } => self.use_smoke(user, item, radius, break_radius, move_pct, ticks),
            UseSpec::SoulRelease(spec) => self.use_soul_release(user, item, target, spec),
            UseSpec::HolyLocket(spec) => self.use_holy_locket(user, slot, item, target, spec),
            UseSpec::Bloodslinger(_) => self.throw_grenade(user, target, item),
            UseSpec::Manta => self.begin_manta(user),
            UseSpec::UnholyToggle => self.toggle_unholy_strength(user, slot, item),
            UseSpec::Transmute => self.cast_transmute(user, target, reach),
            UseSpec::Dominate { overlord } => self
                .helm_target(user, target, reach)
                .is_some_and(|on| self.dominate_unit(user, item, overlord, on)),
            UseSpec::Meteor {
                radius,
                impact_hp_pct,
            } => self.begin_meteor(user, item, target, radius, impact_hp_pct, reach),
            UseSpec::StaticCharge => self.cast_static_charge(user, target, reach),
            UseSpec::RapierToggle => self.toggle_rapier(user, slot),
            UseSpec::GreaterHorn { mega_waves } => self.spawn_greater_horn_waves(user, mega_waves),
            UseSpec::NeutralActive(_) => self.use_neutral_active(user, item, target, reach),
        }
    }

    pub fn item_pool_share(
        &self,
        user: Entity,
        def: &ItemDef,
        target: &Target,
        amount: i32,
    ) -> i32 {
        match self.ally_use_on(user, def, target) {
            Some(AllyUse::Effect { percent }) => amount * percent / 100,
            _ => amount,
        }
    }

    /// Every tick a use runs on. `false`: it breaks off.
    pub fn use_goes_on(&mut self, user: Entity, def: &ItemDef) -> bool {
        match def.effect {
            UseSpec::Teleport(_) => self.teleport_holds(user),
            _ => true,
        }
    }

    /// Breaks a use off before its end.
    pub fn use_breaks_off(&mut self, user: Entity, slot: usize, def: &ItemDef) {
        match def.effect {
            UseSpec::Teleport(_) => {
                self.break_teleport(user);
                self.spend_read_scroll(user, slot);
            }
            UseSpec::Meteor { .. } => self.break_meteor(user),
            _ => {}
        }
    }

    /// Runs a use to the end of its duration.
    pub fn use_completes(&mut self, user: Entity, slot: usize, def: &ItemDef) {
        match def.effect {
            UseSpec::Teleport(_) => {
                self.teleport_to(user, slot);
                self.spend_read_scroll(user, slot);
            }
            UseSpec::Meteor { .. } => self.complete_meteor(user),
            _ => {}
        }
    }
}
