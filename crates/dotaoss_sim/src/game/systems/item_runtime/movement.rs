//! Blink upgrades, forced displacement, and temporary movement effects.

use dotaoss_core::{BlinkLand, ForceKind, ModifierKind, UseSpec, item_def, rules};
use dotaoss_proto::{EffectId, Fixed, Inflictor, ItemId, Target, Team, UnitKind, Vec2};

use super::super::cadence::{beats, period_of};
use crate::game::{Dispel, DispelPower, Entity, World, wire_id};

/// Beat interval in ticks for Overwhelming Blink's Strength-scaled DoT (1.0s).
const OVERWHELMING_DOT_BEAT_TICKS: u16 = rules::TICKS_PER_SECOND as u16;

pub fn overwhelming_blink_beat(total_damage: i32, duration: u16, elapsed: u16) -> i32 {
    let beat = OVERWHELMING_DOT_BEAT_TICKS;
    let count = duration.max(1) / beat;
    if count == 0 || !beats(u32::from(elapsed), period_of(beat)) {
        return 0;
    }
    let index = elapsed / beat;
    let previous = total_damage * i32::from(index - 1) / i32::from(count);
    let current = total_damage * i32::from(index.min(count)) / i32::from(count);
    current - previous
}

impl World {
    pub fn use_blink_with_land(
        &mut self,
        user: Entity,
        item: ItemId,
        target: Target,
        range: i32,
        on_land: Option<BlinkLand>,
    ) -> bool {
        if !self.blink_to(user, target, range) {
            return false;
        }
        let Some(land) = on_land else {
            return true;
        };
        match land {
            BlinkLand::Restore { heal, mana } => {
                self.restore_with(user, (heal, mana), Inflictor::Item(item));
            }
            BlinkLand::Swift {
                move_pct,
                bonus_agi,
                ticks,
            } => {
                self.put_item_modifier(
                    user,
                    item,
                    user,
                    ModifierKind::SwiftBlink {
                        move_pct,
                        bonus_agi,
                    },
                    ticks,
                );
                self.ensure_stats(user);
            }
            BlinkLand::Overwhelming {
                radius,
                damage_base,
                pct_instant,
                pct_dot,
                move_slow,
                attack_slow,
                ticks,
            } => {
                self.overwhelming_blink_land(
                    user,
                    item,
                    radius,
                    (damage_base, pct_instant, pct_dot),
                    (move_slow, attack_slow),
                    ticks,
                );
            }
        }
        true
    }

    fn overwhelming_blink_land(
        &mut self,
        user: Entity,
        item: ItemId,
        radius: i32,
        (damage_base, pct_instant, pct_dot): (i32, i32, i32),
        (move_slow, attack_slow): (i32, i32),
        ticks: u32,
    ) {
        let Some(at) = self.pos(user) else {
            return;
        };
        let str_val = self
            .stats
            .get(user)
            .map_or(0, |s| s.attributes.strength.to_int().max(0));
        let instant = damage_base + str_val * pct_instant / 100;
        let total_dot = str_val * pct_dot / 100;
        let reach = self.item_reach(user, radius);
        let foes = self.foes_within(user, at, reach);
        for foe in foes {
            if self.is_spell_blocked(foe, false) {
                continue;
            }
            self.push_item_magic_hit(user, item, foe, instant);
            let kind = ModifierKind::OverwhelmingBlink {
                move_slow,
                attack_slow,
                total_dot,
                ticks_total: ticks as u16,
                ticks_done: 0,
            };
            self.put_item_modifier(user, item, foe, kind, ticks);
            self.ensure_stats(foe);
        }
    }

    pub fn use_force_push(
        &mut self,
        user: Entity,
        item: ItemId,
        target: Target,
        kind: ForceKind,
        reach: i32,
    ) -> bool {
        if let (
            ForceKind::Harpoon {
                pull_ticks,
                min_distance,
                ..
            },
            Target::Pos(at),
        ) = (kind, target)
        {
            let (Some(from), Some(side)) = (self.pos(user), self.team.get(user).copied()) else {
                return false;
            };
            let Some((tree_at, _)) = self.trees.nearest_known(side, at, rules::units(150)) else {
                return false;
            };
            let max_reach = self.reach_of(user, reach) + rules::CAST_RANGE_MOTION_BUFFER;
            if !self.is_reflecting_cast() && !from.within(tree_at, rules::units(max_reach)) {
                return false;
            }
            let dist =
                dotaoss_core::isqrt64(from.distance_squared(tree_at)) / i64::from(Fixed::ONE.raw);
            let pull_dist = (dist as i32 - min_distance).max(0);
            if pull_dist > 0 && !self.rooted_or_leashed(user) {
                let dir = crate::game::systems::cast_helpers::unit_dir_or_facing(
                    from,
                    tree_at,
                    self.facing_of(user),
                );
                self.start_linear_push(user, item, user, Some(dir), pull_dist, pull_ticks);
            }
            return true;
        }
        let Some(on) = self.item_unit_target(target) else {
            return false;
        };
        let Some(def) = item_def(item) else {
            return false;
        };
        let reach = self.reach_of(user, self.item_range_at(user, def, on));
        let Some(enemy) = self.item_combat_target(user, item, on, reach) else {
            return false;
        };
        // Force Staff and Caduceus refuse the enemy order itself in 7.42a.
        if enemy && matches!(kind, ForceKind::Force { .. }) && self.is_debuff_immune(on) {
            return false;
        }
        if matches!(kind, ForceKind::Force { .. } | ForceKind::Pike { .. })
            && self.force_item_body_blocked(on)
        {
            return false;
        }
        if matches!(kind, ForceKind::Harpoon { .. })
            && def.value_int("projectile_speed") > 0
            && !self.is_reflecting_cast()
        {
            if enemy && self.check_item_spell_shield(user, on, item) {
                return true;
            }
            let launched = self.spawn_unit_tracking(
                user,
                on,
                def.value_int("projectile_speed"),
                crate::game::TrackingPayload::ItemEffect {
                    item,
                    source_team: self.team.get(user).copied().unwrap_or(Team::Neutral),
                    blockable: false,
                    reflected: false,
                },
            );
            if launched && self.stats.get(user).is_some_and(|s| s.counts_as_melee) {
                self.resume_item_attack(user, on);
            }
            return launched;
        }
        if enemy && self.check_item_spell_shield(user, on, item) {
            return true;
        }

        self.apply_force_push(user, item, on, kind, enemy)
    }

    pub fn apply_force_push(
        &mut self,
        user: Entity,
        item: ItemId,
        on: Entity,
        kind: ForceKind,
        enemy: bool,
    ) -> bool {
        match kind {
            ForceKind::Pike {
                push_length,
                push_ticks,
                ..
            } if !enemy => self.start_linear_push(user, item, on, None, push_length, push_ticks),
            ForceKind::Force {
                push_length,
                push_ticks,
                ..
            } => self.push_force_staff(user, item, on, (push_length, push_ticks), enemy),
            ForceKind::Pike {
                enemy_length,
                enemy_push_ticks,
                max_attacks,
                bonus_attack_speed,
                buff_ticks,
                ..
            } => {
                let Some((from, to)) = self.pos(user).zip(self.pos(on)) else {
                    return false;
                };
                self.push_item_pair(
                    user,
                    item,
                    [Some(on), Some(user)],
                    (from, to),
                    enemy_length,
                    enemy_push_ticks,
                );
                let kind = ModifierKind::HurricanePikeRange {
                    target: wire_id(on),
                    attacks_left: max_attacks,
                    bonus_as: bonus_attack_speed,
                };
                self.put_item_modifier(user, item, user, kind, buff_ticks);
                self.ensure_stats(user);
                true
            }
            ForceKind::Harpoon {
                pull_ticks,
                pull_distance_pct,
                min_distance,
                max_distance,
            } => {
                let Some((from, to)) = self.pos(user).zip(self.pos(on)) else {
                    return false;
                };
                let dist =
                    dotaoss_core::isqrt64(from.distance_squared(to)) / i64::from(Fixed::ONE.raw);
                let gap = (dist as i32 - min_distance).clamp(0, max_distance);
                let ranged = self
                    .stats
                    .get(user)
                    .is_some_and(|s| s.projectile_speed.is_some());
                self.on_attack_landed_echo_sabre(user, on, item);
                let each = if ranged {
                    (dist as i32).clamp(0, max_distance) * pull_distance_pct / 100
                } else {
                    gap / 2
                }
                .max(0);
                if each > 0 {
                    let caster_leg = (!self.rooted_or_leashed(user)).then_some(user);
                    self.push_item_pair(
                        user,
                        item,
                        [caster_leg, Some(on)],
                        (from, to),
                        each,
                        pull_ticks,
                    );
                }
                true
            }
        }
    }

    fn push_force_staff(
        &mut self,
        user: Entity,
        item: ItemId,
        on: Entity,
        (push_length, push_ticks): (i32, u32),
        enemy: bool,
    ) -> bool {
        // Force Staff and Caduceus can be cast on a Tormentor without displacing it.
        let accepted = self.start_linear_push(user, item, on, None, push_length, push_ticks)
            || self.kind.get(on) == Some(&UnitKind::Tormentor);
        // Caduceus' active shares the proc effect without starting the passive timers.
        if accepted
            && item == ItemId::CADUCEUS
            && let Some(spec) = item_def(item).and_then(|def| def.spell_cast_proc)
            && (!enemy || !self.is_spell_blocked(on, false))
        {
            self.apply_spell_proc(user, item, on, spec, enemy);
        }
        accepted
    }

    fn push_item_pair(
        &mut self,
        user: Entity,
        item: ItemId,
        [first, second]: [Option<Entity>; 2],
        (from, to): (Vec2, Vec2),
        distance: i32,
        ticks: u32,
    ) {
        let direction =
            crate::game::systems::cast_helpers::unit_dir_or_facing(from, to, self.facing_of(user));
        let opposite = Vec2 {
            x: -direction.x,
            y: -direction.y,
        };
        for (unit, dir) in [(first, direction), (second, opposite)] {
            if let Some(unit) = unit {
                self.start_linear_push(user, item, unit, Some(dir), distance, ticks);
            }
        }
    }

    pub fn start_linear_push(
        &mut self,
        source: Entity,
        item: ItemId,
        on: Entity,
        dir: Option<Vec2>,
        distance: i32,
        duration: u32,
    ) -> bool {
        // Immunity stops only the hostile displacement. The cast still succeeds and any
        // movement of the user (Hurricane Pike) is independent of the victim's immunity.
        if self.foes(source, on) && self.blocks_instant_effect(on, false) {
            // No motion will run the landing hook for this target (Harpoon's attack).
            self.end_item_motion(on, source, item);
            return true;
        }
        if item_def(item).is_some_and(|def| {
            matches!(
                def.effect,
                UseSpec::ForcePush(ForceKind::Force { .. } | ForceKind::Pike { .. })
            )
        }) && self.force_item_body_blocked(on)
        {
            return false;
        }
        self.start_linear_displacement(source, Inflictor::Item(item), on, dir, distance, duration)
    }

    fn force_item_body_blocked(&self, on: Entity) -> bool {
        self.locked_in_place(on) || self.non_dream_coil_leashed(on)
    }

    fn non_dream_coil_leashed(&self, entity: Entity) -> bool {
        let Some(on_it) = self.modifiers.get(entity) else {
            return false;
        };
        let cache = on_it.state_cache();
        if !cache.held.contains(dotaoss_core::State::LEASHED) {
            return false;
        }
        on_it.working(cache.debuff_immune).any(|held| {
            held.held_states().contains(dotaoss_core::State::LEASHED)
                && held.effect_id() != EffectId::DREAM_COIL
        })
    }

    pub fn start_linear_displacement(
        &mut self,
        source: Entity,
        inflictor: Inflictor,
        on: Entity,
        dir: Option<Vec2>,
        distance: i32,
        duration: u32,
    ) -> bool {
        let distance = self.scale_allied_forced_distance(source, on, distance);
        let Some(tf) = self.transform.get(on).copied() else {
            return false;
        };
        let distance = rules::units(distance);
        let aim = dotaoss_core::clamp_to_map(match dir {
            Some(dir) => {
                tf.pos
                    + Vec2 {
                        x: dir.x * distance,
                        y: dir.y * distance,
                    }
            }
            None => dotaoss_core::point_ahead(tf.pos, tf.facing, distance),
        });
        self.start_linear_push_to(source, on, inflictor, aim, duration, None)
    }

    /// What an item's pull does where it sets `on` down, pulled by `by`: a melee bearer of Harpoon
    /// takes the foe on.
    pub fn end_item_motion(&mut self, on: Entity, by: Entity, item: ItemId) {
        let Some(def) = item_def(item) else {
            return;
        };
        if on == by
            || !self.alive(on)
            || !matches!(def.effect, UseSpec::ForcePush(ForceKind::Harpoon { .. }))
        {
            return;
        }
        let melee = self
            .stats
            .get(by)
            .is_some_and(|stats| stats.counts_as_melee);
        if melee {
            self.resume_item_attack(by, on);
        }
    }

    /// A follow-up is a standing attack order. Range, windup and the attack timer still apply.
    pub fn resume_item_attack(&mut self, user: Entity, target: Entity) {
        if self.alive(user)
            && !self.disarmed(user)
            && self.hostile(user, target)
            && let Some(last_seen) = self.pos(target)
        {
            self.set_order(user, crate::game::UnitOrder::Attack { target, last_seen });
        }
    }

    /// Whether `attacker` currently has Hurricane Pike's unlimited-range buff against enemy `target`.
    pub fn has_pike_unlimited_range(&self, attacker: Entity, target: Entity) -> bool {
        if self.team.get(attacker) == self.team.get(target)
            || self
                .stats
                .get(attacker)
                .is_none_or(|s| s.projectile_speed.is_none())
        {
            return false;
        }
        let target_id = wire_id(target);
        self.modifiers.get(attacker).is_some_and(|mods| {
            mods.active().any(|m| {
                matches!(
                    m.kind,
                    ModifierKind::HurricanePikeRange {
                        target: id,
                        attacks_left,
                        ..
                    } if id == target_id && attacks_left > 0
                )
            })
        })
    }

    pub fn pike_reveals(&self, side: Team, target: Entity) -> bool {
        self.alive(target)
            && self.stats.get(target).is_some_and(|stats| {
                !stats.hides && !stats.out_of_world && !stats.true_sight_immune
            })
            && self
                .effect_candidates(EffectId::HURRICANE_PIKE_RANGE)
                .any(|attacker| {
                    self.team.get(attacker) == Some(&side)
                        && self.alive(attacker)
                        && self.has_pike_unlimited_range(attacker, target)
                })
    }

    /// Consumes one Hurricane Pike unlimited-range attack charge when `attacker` strikes `target`.
    pub fn consume_pike_attack(&mut self, attacker: Entity, target: Entity) {
        let target_id = wire_id(target);
        let mut changed = false;
        if let Some(mods) = self.modifiers.get_mut(attacker) {
            for m in mods.iter_mut() {
                if let ModifierKind::HurricanePikeRange {
                    target: id,
                    attacks_left,
                    ..
                } = &mut m.kind
                    && *id == target_id
                    && *attacks_left > 0
                {
                    *attacks_left -= 1;
                    if *attacks_left == 0 {
                        m.ticks_left = crate::game::OptTicks::some(0);
                    }
                    changed = true;
                    break;
                }
            }
        }
        if changed {
            self.remove_modifiers_where(attacker, crate::game::RemovalReason::Consumed, |m| {
                m.ticks_left == Some(0)
            });
            self.ensure_stats(attacker);
        }
    }

    /// Tango / Shared Tango can eat a planted Ironwood Tree from 450 units away (Dota 7.42a).
    pub fn tango_tree_reach(&self, user: Entity, target: Target, base_reach: i32) -> i32 {
        let Target::Pos(at) = target else {
            return base_reach;
        };
        if matches!(
            self.trees.nearest(at, rules::units(rules::TREE_RADIUS)),
            Some(crate::game::Tree::Planted(_))
        ) {
            base_reach.max(self.reach_of(user, 450))
        } else {
            base_reach
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn use_cyclone(
        &mut self,
        user: Entity,
        item: ItemId,
        target: Target,
        ticks: u32,
        drop_damage: i32,
        ally_castable: bool,
        movable_speed: i32,
        reach: i32,
    ) -> bool {
        let Some(on) = self.item_unit_or_self(user, target) else {
            return false;
        };
        let Some(enemy) = self.item_combat_target(user, item, on, reach) else {
            return false;
        };
        if !enemy && on != user && !ally_castable {
            return false;
        }
        if enemy && self.check_item_spell_shield(user, on, item) {
            return true;
        }

        // The lift dodges no missile in flight: one that dispels it (Nullifier) lands and ends it
        // (Dota 7.42a, build 7029).
        // The instant effects need a susceptible victim. The timed lift can outlast immunity
        // and deals its drop damage on expiry even if it stayed dormant the whole time.
        if !enemy || !self.blocks_instant_effect(on, false) {
            let dispel = if enemy {
                Dispel::Buffs
            } else {
                Dispel::Debuffs
            };
            self.dispel(on, dispel, DispelPower::Basic);
            self.cancel_action(on);
            self.handoff_forced_motion_to_owner(on);
        }
        let effect = if ally_castable {
            EffectId::WIND_WAKER
        } else {
            EffectId::CYCLONE
        };
        self.put_item_modifier(
            user,
            item,
            on,
            ModifierKind::Cyclone {
                effect,
                drop_damage: if enemy { drop_damage } else { 0 },
                movable_speed: if on == user { movable_speed } else { 0 },
            },
            ticks,
        );
        self.ensure_stats(on);
        true
    }

    pub fn facing_of(&self, entity: Entity) -> dotaoss_proto::Angle {
        self.transform
            .get(entity)
            .map_or(dotaoss_proto::Angle { brads: 0 }, |t| t.facing)
    }

    /// Rotates every actively cycloned unit's facing each tick (2 revolutions per second),
    /// skipping movable cyclones such as self-cast Wind Waker.
    pub fn tick_cyclone_spin(&mut self) {
        let spin_step = ((u32::from(u16::MAX) + 1) / (rules::TICKS_PER_SECOND / 2)) as u16;
        for (entity, on_it) in self.modifiers.iter() {
            let cache = on_it.state_cache();
            if !cache.held.contains(dotaoss_core::State::STUNNED)
                || !self.entities.contains(entity)
                || !self.health.get(entity).is_some_and(|h| h.hp > Fixed::ZERO)
            {
                continue;
            }
            if on_it.working(cache.debuff_immune).any(|held| {
                matches!(
                    held.kind,
                    ModifierKind::Cyclone {
                        movable_speed: 0,
                        ..
                    }
                )
            }) && let Some(transform) = self.transform.get_mut(entity)
            {
                transform.facing.brads = transform.facing.brads.wrapping_add(spin_step);
            }
        }
    }
}
