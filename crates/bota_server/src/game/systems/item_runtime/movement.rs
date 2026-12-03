//! Blink upgrades, forced displacement, and temporary movement effects.

use bota_core::{BlinkLand, ForceKind, ModifierKind, item_def, rules};
use bota_proto::{EffectId, Fixed, Inflictor, ItemId, Target, Team, UnitKind, Vec2};

use crate::game::{Dispel, DispelPower, Entity, Modifier, Push, PushPhase, World, wire_id};

/// Beat interval in ticks for Overwhelming Blink's Strength-scaled DoT (0.5s).
const OVERWHELMING_DOT_BEAT_TICKS: u16 = 15;

pub(in crate::game::systems) fn overwhelming_blink_beat(
    total_damage: i32,
    duration: u16,
    elapsed: u16,
) -> i32 {
    let beat = OVERWHELMING_DOT_BEAT_TICKS;
    let beats = duration.max(1) / beat;
    if beats == 0 || !elapsed.is_multiple_of(beat) {
        return 0;
    }
    let index = elapsed / beat;
    let previous = total_damage * i32::from(index - 1) / i32::from(beats);
    let current = total_damage * i32::from(index.min(beats)) / i32::from(beats);
    current - previous
}

impl World {
    pub(crate) fn use_blink_with_land(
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
                if heal > 0 {
                    self.mend(user, user, heal);
                }
                if mana > 0 {
                    let cap = self.stats.get(user).map_or(Fixed::ZERO, |s| s.max_mana);
                    if let Some(pool) = self.mana.get_mut(user) {
                        pool.restore(Fixed::from_int(mana), cap);
                    }
                }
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
        let amp_bp = self.item_magic_amp(user);
        let reach = self.widened_of(user, radius);
        let foes = self.foes_within(user, at, reach);
        for foe in foes {
            if self.is_spell_blocked(foe, false) {
                continue;
            }
            self.push_item_magic_hit(user, item, foe, instant, amp_bp);
            let kind = ModifierKind::OverwhelmingBlink {
                move_slow,
                attack_slow,
                total_dot,
                ticks_total: ticks as u16,
                ticks_done: 0,
                damage_amp_bp: amp_bp,
            };
            self.put_item_modifier(user, item, foe, kind, ticks);
            self.ensure_stats(foe);
        }
    }

    pub(crate) fn use_force_push(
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
            if !self.item_wave_c.reflecting && !from.within(tree_at, rules::units(max_reach)) {
                return false;
            }
            let dist =
                bota_core::isqrt64(from.distance_squared(tree_at)) / i64::from(Fixed::ONE.raw);
            let pull_dist = (dist as i32 - min_distance).max(0);
            if pull_dist > 0 {
                let dir = crate::game::systems::cast_helpers::unit_dir_or_facing(
                    from,
                    tree_at,
                    self.facing_of(user),
                );
                self.start_linear_push(user, item, user, Some(dir), pull_dist, pull_ticks);
            }
            return true;
        }
        let Some(on) = self
            .item_unit_target(target)
            .filter(|&u| self.living_unit(u))
        else {
            return false;
        };
        let Some(enemy) = self.item_enemies(user, on) else {
            return false;
        };
        if self.stats.get(on).is_none_or(|s| s.invulnerable)
            || (enemy && !self.can_target_enemy_with_item(user, on))
        {
            return false;
        }
        let effective_reach = match kind {
            ForceKind::Harpoon { .. } if !enemy => return false,
            ForceKind::Force { .. } | ForceKind::Pike { .. }
                if self.locked_in_place(on) || self.rooted(on) =>
            {
                return false;
            }
            ForceKind::Force { .. } | ForceKind::Pike { .. } if enemy => item_def(item)
                .map_or(reach, |def| {
                    self.reach_of(user, self.item_range_at(user, def, on))
                }),
            _ => reach,
        };
        if !self.item_wave_c.reflecting && !self.item_in_reach(user, on, effective_reach) {
            return false;
        }
        if matches!(kind, ForceKind::Harpoon { .. })
            && let Some(def) = item_def(item)
            && def.value_int("projectile_speed") > 0
        {
            return self.spawn_unit_tracking(
                user,
                on,
                def.value_int("projectile_speed"),
                crate::game::TrackingPayload::ItemEffect {
                    item,
                    source_team: self.team.get(user).copied().unwrap_or(Team::Neutral),
                    blockable: true,
                    reflected: self.item_wave_c.reflecting,
                },
            );
        }
        if enemy && self.check_item_spell_shield(user, on, item) {
            return true;
        }

        self.apply_force_push(user, item, on, kind, enemy)
    }

    pub(in crate::game::systems) fn apply_force_push(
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
                    [on, user],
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
                    bota_core::isqrt64(from.distance_squared(to)) / i64::from(Fixed::ONE.raw);
                let gap = (dist as i32 - min_distance).clamp(0, max_distance);
                let ranged = self
                    .stats
                    .get(user)
                    .is_some_and(|s| s.projectile_speed.is_some());
                let each = if ranged {
                    gap * pull_distance_pct / 100
                } else {
                    gap / 2
                }
                .max(0);
                if each > 0 {
                    self.push_item_pair(user, item, [user, on], (from, to), each, pull_ticks);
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
        [first, second]: [Entity; 2],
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
        self.start_linear_push(user, item, first, Some(direction), distance, ticks);
        self.start_linear_push(user, item, second, Some(opposite), distance, ticks);
    }

    pub(crate) fn start_linear_push(
        &mut self,
        source: Entity,
        item: ItemId,
        on: Entity,
        dir: Option<Vec2>,
        distance: i32,
        duration: u32,
    ) -> bool {
        self.start_linear_displacement(source, Inflictor::Item(item), on, dir, distance, duration)
    }

    fn nullifier_force_reduction_pct(&self, on: Entity) -> i32 {
        let Some(mods) = self.modifiers.get(on) else {
            return 0;
        };
        let mut best = 0;
        for held in mods.active() {
            if let ModifierKind::ItemBuff { item, index, .. } = held.kind
                && let Some(def) = item_def(item)
                && let Some(template) = def.modifiers.get(usize::from(index))
                && template.continuous_dispel
                && !self.blocks_instant_effect(on, template.pierces_immunity)
            {
                best = best.max(def.value_int("knockback_reduction").clamp(0, 100));
            }
        }
        best
    }

    pub(in crate::game::systems) fn start_linear_displacement(
        &mut self,
        source: Entity,
        inflictor: Inflictor,
        on: Entity,
        dir: Option<Vec2>,
        distance: i32,
        duration: u32,
    ) -> bool {
        let enemy_push = self.team.get(source) != self.team.get(on);
        let distance = if !enemy_push {
            let nullifier_cut = self.nullifier_force_reduction_pct(on);
            (i64::from(distance) * i64::from((100 - nullifier_cut).clamp(0, 100)) / 100) as i32
        } else {
            distance
        };
        let Some(tf) = self.transform.get(on).copied() else {
            return false;
        };
        let distance = rules::units(distance);
        let aim = bota_core::clamp_to_map(match dir {
            Some(dir) => {
                tf.pos
                    + Vec2 {
                        x: dir.x * distance,
                        y: dir.y * distance,
                    }
            }
            None => bota_core::point_ahead(tf.pos, tf.facing, distance),
        });
        let team = self.team.get(source).copied().unwrap_or(Team::Neutral);
        let tree_radius = if matches!(inflictor, Inflictor::Item(_)) {
            self.hull
                .get(on)
                .map_or(rules::HERO_COLLISION, |h| h.collision.to_int())
        } else {
            0
        };
        let push = Push {
            source,
            inflictor,
            team,
            aim,
            speed: Fixed::ZERO,
            clear: tf.pos,
            effect: None,
            kind: crate::game::PushKind::Displace,
            phase: PushPhase::Arc {
                from: tf.pos,
                started: self.tick,
                duration: duration.max(1),
                height: 0,
                tree_radius,
                landing: None,
            },
        };
        let started = self.start_forced_motion(on, push);
        if started
            && matches!(
                inflictor,
                Inflictor::Item(ItemId::FORCE_STAFF | ItemId::HURRICANE_PIKE | ItemId::CADUCEUS)
            )
            && self.modifiers.get(on).is_some_and(|mods| {
                mods.active()
                    .any(|h| matches!(h.kind, ModifierKind::PounceLeash { .. }))
            })
        {
            self.remove_stat_modifiers_where(on, crate::game::RemovalReason::Removed, |h| {
                matches!(h.kind, ModifierKind::PounceLeash { .. })
            });
            self.ensure_stats(on);
        }
        started
    }

    /// Whether `attacker` currently has Hurricane Pike's unlimited-range buff against enemy `target`.
    pub(crate) fn has_pike_unlimited_range(&self, attacker: Entity, target: Entity) -> bool {
        if self.team.get(attacker) == self.team.get(target) {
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

    pub(in crate::game::systems) fn pike_reveals(&self, side: Team, target: Entity) -> bool {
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
    pub(crate) fn consume_pike_attack(&mut self, attacker: Entity, target: Entity) {
        let target_id = wire_id(target);
        let mut changed = false;
        if let Some(mods) = self.modifiers.get_mut(attacker) {
            for m in &mut mods.0 {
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
                        m.ticks_left = Some(0);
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
    pub(crate) fn tango_tree_reach(&self, user: Entity, target: Target, base_reach: i32) -> i32 {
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
    pub(crate) fn use_cyclone(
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
        if !self.living_unit(on)
            || self
                .stats
                .get(on)
                .is_none_or(|s| s.out_of_world || s.invulnerable)
        {
            return false;
        }
        let Some(enemy) = self.item_enemies(user, on) else {
            return false;
        };
        if (enemy && !self.can_target_enemy_with_item(user, on))
            || (!enemy && on != user && !ally_castable)
            || (on != user && !self.item_wave_c.reflecting && !self.item_in_reach(user, on, reach))
        {
            return false;
        }
        if enemy && self.check_item_spell_shield(user, on, item) {
            return true;
        }

        // Basic dispel: debuffs on self/ally, buffs on enemy.
        let dispel_kind = if enemy {
            Dispel::Buffs
        } else {
            Dispel::Debuffs
        };
        self.dispel(on, dispel_kind, DispelPower::Basic);
        self.cancel_action(on);
        self.disjoint(on);
        let effect = if ally_castable {
            EffectId::WIND_WAKER
        } else {
            EffectId::CYCLONE
        };
        let allegiance = if enemy {
            crate::game::ModifierAllegiance::Hostile
        } else {
            crate::game::ModifierAllegiance::Friendly
        };
        let modifier = Modifier::new(
            ModifierKind::Cyclone {
                effect,
                drop_damage: if enemy { drop_damage } else { 0 },
                movable_speed: if on == user { movable_speed } else { 0 },
                damage_amp_bp: self.item_magic_amp(user),
            },
            Some(user),
            Some(Inflictor::Item(item)),
            Some(ticks),
        );
        self.put_modifier_allegiant(on, modifier, allegiance);
        self.ensure_stats(on);
        true
    }

    pub(crate) fn facing_of(&self, entity: Entity) -> bota_proto::Angle {
        self.transform
            .get(entity)
            .map_or(bota_proto::Angle { brads: 0 }, |t| t.facing)
    }
}
