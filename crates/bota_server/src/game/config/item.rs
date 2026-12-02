//! What using an item does to a world: each [`UseSpec`] of the catalog
//! ([`bota_core::ITEMS`]) turned into the change it makes.

use bota_core::{AllyUse, ItemDef, Mend, ModifierKind, UseSpec, item_def};
use bota_proto::{DispenserView, Inflictor, ItemId, ItemView, StoredRune, Target, Team};

use crate::game::{Entity, Event, EventVisibility, Inventory, ItemStack, Modifier, World, wire_id};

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
        if !self.use_effect_of(user, slot, used, target) {
            return false;
        }
        self.tell_item_used(user, used.0, target, seen_before);
        true
    }

    /// Tells a use that took effect to the sides that actually saw the user
    /// before or after the effect (unit sight, never bare ground vision), and
    /// to its own side.
    pub(crate) fn tell_item_used(
        &mut self,
        user: Entity,
        item: ItemId,
        target: Target,
        seen_before: EventVisibility,
    ) {
        let side = self.team.get(user).copied().unwrap_or(Team::Neutral);
        let seen_after = self.who_sees_actor_action(user);
        let preserves_invisibility = item_def(item)
            .is_some_and(|def| def.behavior.has(bota_core::Behavior::IGNORE_INVISIBLE));
        let visible_to = if preserves_invisibility {
            seen_after
        } else {
            EventVisibility::of(
                seen_before.tells(Team::Radiant) || seen_after.tells(Team::Radiant),
                seen_before.tells(Team::Dire) || seen_after.tells(Team::Dire),
            )
        };
        let at = match target {
            Target::None | Target::Vector { .. } | Target::VectorUnit { .. } => None,
            Target::Pos(pos) => Some(pos),
            Target::Unit(id) => self.of_wire(id).and_then(|aimed| self.pos(aimed)),
        };
        let sees_target = |team| {
            side == team
                || at.is_none_or(|at| self.can_see_point(team, at))
                    && match target {
                        Target::Unit(id) => self
                            .of_wire(id)
                            .is_some_and(|unit| self.sees_now(team, unit)),
                        _ => true,
                    }
        };
        let point_told_to =
            EventVisibility::of(sees_target(Team::Radiant), sees_target(Team::Dire));
        self.events.push(Event::ItemUsed {
            caster: Some(wire_id(user)),
            item,
            at,
            target: match target {
                Target::Unit(id) => Some(id),
                _ => None,
            },
            visible_to,
            point_told_to,
            source_told_to: self.who_may_name(Some(user)),
        });
    }

    /// A use that grants a permanent upgrade (Moon Shard): to the allied hero aimed at, where the
    /// item aims at units, otherwise to the user.
    fn grant_on_use(
        &mut self,
        user: Entity,
        slot: usize,
        def: &ItemDef,
        upgrade: bota_core::HeroUpgrade,
        target: Target,
    ) -> bool {
        // A copied Moon Shard would grant its upgrade and leave the real one in place.
        if !self.spends_physical_item(user, slot) {
            return false;
        }
        let recipient = match target {
            Target::Unit(wire) if def.aim == Some(bota_proto::Aim::Unit) => {
                let Some(on) = self.of_wire(wire).filter(|&u| self.alive(u)) else {
                    return false;
                };
                if self.team.get(on) != self.team.get(user)
                    || !self.is_non_illusion_hero(on)
                    || !self.can_see_of(user, on)
                {
                    return false;
                }
                on
            }
            _ => user,
        };
        let granted = self.grant_upgrade_on(recipient, upgrade);
        if granted {
            self.ensure_stats(recipient);
        }
        granted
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
            .filter(|grant| grant.on == bota_core::UpgradeOn::Use)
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
                let drink = self.shared_with_ally(user, def, target, drink);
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
            UseSpec::Phase {
                pct,
                ranged_pct,
                ticks,
            } => {
                let ranged = self
                    .stats
                    .get(user)
                    .is_some_and(|stats| stats.projectile_speed.is_some());
                self.walk_through(user, if ranged { ranged_pct } else { pct }, ticks, with)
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
                let mana = self.shared_replenish(user, def, target, mana);
                self.replenish_mana(user, target, mana, (with, reach))
            }
            UseSpec::Grenade(_) => self.throw_grenade(user, target, item),
            UseSpec::Ethereal { ticks, magic_pct } => {
                let ghost = ModifierKind::Ethereal { pct: magic_pct };
                self.put_modifier(
                    user,
                    Modifier::new(ghost, Some(user), Some(with), Some(ticks)),
                );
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
                heal_pct,
            } => self.use_target_nuke(
                user,
                item,
                target,
                reach,
                damage,
                kind,
                kills_illusions,
                heal_pct,
            ),
            UseSpec::Purge {
                enemy_ticks,
                enemy_rate,
                ally_ticks,
                ally_speed_pct,
                ally_rate,
                allow_ally,
                radius,
            } => self.use_purge(
                user,
                item,
                target,
                reach,
                crate::game::systems::item_wave_b::PurgeParams {
                    enemy_ticks,
                    enemy_rate,
                    ally_ticks,
                    ally_speed_pct,
                    ally_rate,
                    allow_ally,
                    radius,
                },
            ),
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
            UseSpec::Bloodslinger(spec) => self.throw_bloodslinger(user, item, target, spec),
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
            UseSpec::NeutralActive => self.use_neutral_active(user, item, target, reach),
        }
    }

    /// The drink an item makes of itself for the unit it is aimed at: whole for its user, the
    /// share its ally use names for an ally.
    fn shared_with_ally(&self, user: Entity, def: &ItemDef, target: Target, drink: Mend) -> Mend {
        match self.ally_use_on(user, def, &target) {
            Some(AllyUse::Effect { percent }) => Mend {
                total: drink.total * percent / 100,
                ..drink
            },
            _ => drink,
        }
    }

    /// The mana an item restores to the unit it is aimed at.
    fn shared_replenish(&self, user: Entity, def: &ItemDef, target: Target, mana: i32) -> i32 {
        match self.ally_use_on(user, def, &target) {
            Some(AllyUse::Effect { percent }) => mana * percent / 100,
            _ => mana,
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
    pub fn use_breaks_off(&mut self, user: Entity, def: &ItemDef) {
        match def.effect {
            UseSpec::Teleport(_) => self.break_teleport(user),
            UseSpec::Meteor { .. } => self.break_meteor(user),
            _ => {}
        }
    }

    /// Runs a use to the end of its duration.
    pub fn use_completes(&mut self, user: Entity, slot: usize, def: &ItemDef) {
        match def.effect {
            UseSpec::Teleport(_) => self.teleport_to(user, slot),
            UseSpec::Meteor { .. } => self.complete_meteor(user),
            UseSpec::NeutralActive => self.complete_neutral_active(user, def.id),
            _ => {}
        }
    }
}

/// What a bag looks like on the wire, an empty slot keeping its place; the
/// town portal slot is [`item_view`]'s alone.
///
/// Mana costs carry the holder's mana cost rate; `mana_rate_bp` is
/// [`bota_core::rules::NOMINAL_BP`] for a bag with no body behind it. `clocks` are the
/// waits its seat owes on kinds of item, which a stack shows as its own; `now`
/// is the tick a window to take a build apart is counted from.
pub fn item_views(
    bag: &Inventory,
    mana_rate_bp: i32,
    clocks: &[(ItemId, u32)],
    now: u32,
) -> Vec<Option<ItemView>> {
    let mut views = Vec::new();
    refill_items(&mut views, bag, mana_rate_bp, clocks, now);
    views
}

pub(crate) fn refill_items(
    views: &mut Vec<Option<ItemView>>,
    bag: &Inventory,
    mana_rate_bp: i32,
    clocks: &[(ItemId, u32)],
    now: u32,
) {
    views.clear();
    views.extend(
        bag.slots
            .iter()
            .map(|slot| slot.map(|stack| item_view(&stack, mana_rate_bp, clocks, now))),
    );
}

/// What one stack looks like on the wire, on the terms of [`item_views`].
pub fn item_view(
    stack: &ItemStack,
    mana_rate_bp: i32,
    clocks: &[(ItemId, u32)],
    now: u32,
) -> ItemView {
    let def = item_def(stack.id);
    let waits_as = def.and_then(|def| def.wait_key).unwrap_or(stack.id);
    let owed = clocks
        .iter()
        .filter(|(item, _)| *item == waits_as)
        .map(|(_, left)| *left)
        .max()
        .unwrap_or(0);
    ItemView {
        expires_in: (stack.life > 0).then_some(stack.life),
        level: stack.level,
        id: stack.id,
        charges: def
            .filter(|def| def.charges > 0 || def.cast_charges > 0 || def.death_charge.is_some())
            .map(|_| stack.active_charges()),
        cooldown_left: stack.cooldown.max(owed),
        mute_left: stack.mute,
        mode: stack.mode,
        mana_cost: def.map_or(0, |def| {
            crate::game::cost_after(def.mana_cost, mana_rate_bp)
        }),
        range: def.map_or(0, |def| def.cast_range),
        aim: def.and_then(|def| def.aim),
        for_sale: false,
        owner: stack.owner,
        selling: Some(stack.for_sale),
        dispenser: (stack.id == ItemId::WARD_DISPENSER).then_some(DispenserView {
            observers: stack.charges,
            sentries: stack.sentries,
            sentry_active: stack.sentry_active,
        }),
        locked: Some(stack.locked),
        disassembly: bota_core::disassembly(stack.id, stack.disassemble_until.saturating_sub(now)),
        rune: stack.rune.map(|rune| StoredRune {
            kind: rune.kind,
            ticks_left: rune.ticks_left,
        }),
    }
}
