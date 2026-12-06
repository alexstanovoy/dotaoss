//! What a neutral's spells leave running: chains leaping on, a gust carrying
//! its target, a slow wearing off.

use bota_core::{Act, ModifierKind, NeutralAbility, Spell, move_towards, per_tick, rules};
use bota_proto::DamageKind;

use crate::game::{Chain, World};

use crate::engine::Entity;

impl World {
    /// Runs every chain one tick on: when its wait is over it leaps to the
    /// nearest foe within its radius of the last it struck, seen and not yet
    /// struck, for a share of the last blow. A chain with nowhere to leap
    /// ends.
    pub(super) fn tick_chains(&mut self) {
        let entities = self.take_entity_snapshot();
        for marker in entities.iter().copied() {
            let Some(mut chain) = self.chain.get(marker).cloned() else {
                continue;
            };
            if chain.life == crate::game::ChainLife::EndsWithSource && !self.alive(chain.source) {
                chain.leaps_left = 0;
            }
            chain.wait = chain.wait.saturating_sub(1);
            if chain.leaps_left > 0 && chain.wait == 0 {
                chain.wait = chain.delay;
                if !self.leap(marker, &mut chain) {
                    chain.leaps_left = 0;
                }
            }
            if chain.leaps_left == 0 {
                self.chain.remove(marker);
                self.discard(marker);
            } else {
                self.chain.insert(marker, chain);
            }
        }
        self.recycle_entity_snapshot(entities);
    }

    /// One leap of a chain. False when there was nobody to leap to.
    fn leap(&mut self, marker: Entity, chain: &mut Chain) -> bool {
        let from = chain
            .struck
            .last()
            .filter(|last| self.alive(**last))
            .and_then(|last| self.pos(*last))
            .unwrap_or(chain.at);
        let is_glaive =
            chain.inflictor == bota_proto::Inflictor::Ability(bota_proto::AbilityId::MOON_GLAIVE);
        let mut next = self
            .entities
            .iter()
            .filter(|other| {
                !chain.struck.contains(other)
                    && self.hostile(marker, *other)
                    && self.is_foe(marker, *other)
                    && self
                        .pos(*other)
                        .is_some_and(|pos| pos.within(from, chain.radius))
            })
            .min_by_key(|other| {
                self.pos(*other)
                    .map_or(i64::MAX, |pos| pos.distance_squared(from))
            });
        if next.is_none()
            && is_glaive
            && chain.struck.len() > 1
            && let Some(&last) = chain.struck.last()
        {
            chain.struck.clear();
            chain.struck.push(last);
            next = self
                .entities
                .iter()
                .filter(|other| {
                    *other != last
                        && self.hostile(marker, *other)
                        && self.is_foe(marker, *other)
                        && self
                            .pos(*other)
                            .is_some_and(|pos| pos.within(from, chain.radius))
                })
                .min_by_key(|other| {
                    self.pos(*other)
                        .map_or(i64::MAX, |pos| pos.distance_squared(from))
                });
        }
        let Some(next) = next else {
            return false;
        };
        if chain.inflictor == bota_proto::Inflictor::Ability(bota_proto::AbilityId::ARC_LIGHTNING) {
            self.apply_static_field(chain.source, next);
        }
        if is_glaive {
            self.push_splash_fixed(
                Some(chain.source),
                next,
                bota_proto::Fixed { raw: chain.damage },
                Some(chain.inflictor),
                crate::game::Category::Plain,
            );
        } else if let Some(amp_bp) = chain.damage_amp_bp {
            self.push_hit_with_amp(
                Some(chain.source),
                next,
                chain.damage,
                chain.damage_kind,
                amp_bp,
                Some(chain.inflictor),
            );
        } else {
            self.push_hit(
                Some(chain.source),
                next,
                chain.damage,
                chain.damage_kind,
                Some(chain.inflictor),
            );
        }
        chain.struck.push(next);
        chain.at = self.pos(next).unwrap_or(chain.at);
        chain.leaps_left -= 1;
        chain.damage = (i64::from(chain.damage) * i64::from(chain.keep_pct) / 100) as i32;
        true
    }

    /// Spawns a generalized chain-bounce spell cast for any [`bota_proto::AbilityId`], dealing
    /// initial damage to `initial_target` and bouncing up to `max_leaps` times to the nearest
    /// un-struck visible foe within `radius` (widened by `source`'s AoE bonus).
    #[allow(clippy::too_many_arguments)]
    pub fn spawn_chain_cast(
        &mut self,
        source: Entity,
        ability: bota_proto::AbilityId,
        initial_target: Entity,
        damage: i32,
        damage_kind: DamageKind,
        keep_pct: i32,
        max_leaps: u8,
        radius: i32,
        delay_ticks: u32,
        life: crate::game::ChainLife,
        damage_amp_bp: Option<i32>,
    ) -> bool {
        let Some(side) = self.team.get(source).copied() else {
            return false;
        };
        let Some(at) = self
            .pos(initial_target)
            .filter(|_| self.alive(initial_target))
        else {
            return false;
        };
        let inflictor = bota_proto::Inflictor::Ability(ability);
        if let Some(amp_bp) = damage_amp_bp {
            self.push_hit_with_amp(
                Some(source),
                initial_target,
                damage,
                damage_kind,
                amp_bp,
                Some(inflictor),
            );
        } else {
            self.push_hit(
                Some(source),
                initial_target,
                damage,
                damage_kind,
                Some(inflictor),
            );
        }
        if max_leaps > 0 {
            let delay = delay_ticks.max(1);
            let marker = self.spawn_placed(at, bota_proto::Angle::default(), side);
            let reach = self.widened_of(source, radius);
            self.chain.insert(
                marker,
                Chain {
                    source,
                    inflictor,
                    at,
                    struck: vec![initial_target],
                    leaps_left: max_leaps,
                    damage: damage * keep_pct / 100,
                    keep_pct,
                    radius: reach,
                    delay,
                    wait: delay,
                    life,
                    damage_kind,
                    damage_amp_bp,
                },
            );
        }
        true
    }

    /// Carries every pushed unit a tick on its way. It is held while it
    /// goes, and a body that has come to rest on ground it cannot stand on
    /// is set back on the last that it can.
    pub(super) fn tick_pushes(&mut self) {
        let entities = self.take_entity_snapshot();
        for on in entities.iter().copied() {
            self.tick_push(on);
            if self.horizontal_push.contains(on) {
                self.tick_horizontal_push(on);
            }
        }
        self.recycle_entity_snapshot(entities);
        self.sweep_orphaned_grapple_pulls();
    }

    fn sweep_orphaned_grapple_pulls(&mut self) {
        if self.item_wave_c.grapple_pulls.is_empty() {
            return;
        }
        let orphaned: Vec<Entity> = self
            .item_wave_c
            .grapple_pulls
            .iter()
            .filter(|pull| !self.push.contains(pull.owner))
            .map(|pull| pull.owner)
            .collect();
        for owner in orphaned {
            self.cancel_displaced_motion(owner);
        }
    }

    fn tick_push(&mut self, on: Entity) {
        if self.is_supernova_passenger(on) || self.pangolier_has_hop(on) {
            self.handoff_forced_motion_to_owner(on);
            return;
        }
        let current = self.push.get(on).copied();
        let cog_push = current.is_some_and(|push| {
            push.inflictor == bota_proto::Inflictor::Ability(bota_proto::AbilityId::POWER_COGS)
        });
        if self.wears_effect(on, bota_proto::EffectId::POWER_COG_PUSH)
            && (!cog_push || self.blocks_instant_effect(on, false))
        {
            self.clear_cog_push(on);
            if cog_push {
                return;
            }
        }
        let Some(push) = current else { return };
        debug_assert!(
            push.fits_client_bounds(),
            "forced motion {push:?} is outside bota_core::forced_movement_bounds, so every client \
             session would refuse the views that show it"
        );
        let Some(at) = self.pos(on).filter(|_| self.alive(on)) else {
            self.clear_grapple_pull(on);
            return;
        };
        if push.effect == Some(bota_proto::EffectId::BUNNY_HOP) && self.is_out_of_world(on) {
            self.push.remove(on);
            return;
        }
        if push.is_marci_motion()
            && (self.is_out_of_world(on)
                || !self.entities.contains(push.source)
                || (self.foes(push.source, on) && self.blocks_instant_effect(on, false)))
        {
            self.interrupt_marci_motion(on);
            return;
        }
        if push.kind == crate::game::PushKind::Carry {
            if self.is_channelling(on) {
                self.cancel_action(on);
            }
            self.break_teleport(on);
        }
        match push.phase {
            crate::game::PushPhase::Follow { .. } => self.tick_body_follow(on, at, push),
            crate::game::PushPhase::ReboundDash { .. } => self.tick_rebound_dash(on, at, push),
            crate::game::PushPhase::Grip { .. } => self.tick_grip(on, push),
            crate::game::PushPhase::Arc { .. } => self.tick_arc(on, push),
            crate::game::PushPhase::Ground => {
                if self.tick_grapple_push(on, at, push) {
                    return;
                }
                self.tick_ground_push(on, at, push, cog_push);
            }
        }
    }

    fn tick_grapple_push(
        &mut self,
        on: Entity,
        at: bota_proto::Vec2,
        mut push: crate::game::Push,
    ) -> bool {
        let Some(idx) = self
            .item_wave_c
            .grapple_pulls
            .iter()
            .position(|pull| pull.owner == on)
        else {
            return false;
        };
        let pull = self.item_wave_c.grapple_pulls[idx];
        let Some(to) = self.pos(pull.target) else {
            self.finish_grapple_pull(on, at, push);
            return true;
        };
        if !self.alive(pull.target)
            || self.is_out_of_world(on)
            || self.is_out_of_world(pull.target)
            || !at.within(to, bota_core::rules::units(pull.break_distance))
        {
            self.finish_grapple_pull(on, at, push);
            return true;
        }
        let step = per_tick(push.speed);
        let land = bota_core::rules::units(pull.land_distance);
        if at.within(to, land + step) {
            self.finish_grapple_pull(on, at, push);
            self.apply_grapple_arrival(on, pull);
            return true;
        }
        let next = move_towards(at, to, step);
        push.aim = to;
        if self.landing_clear(on, next) {
            push.clear = next;
        }
        self.push.insert(on, push);
        self.move_pushed_unit(on, next);
        true
    }

    fn finish_grapple_pull(&mut self, on: Entity, at: bota_proto::Vec2, push: crate::game::Push) {
        self.clear_grapple_pull(on);
        self.settle_displaced_landing(on, at, Some(push.clear));
    }

    pub(crate) fn settle_displaced_landing(
        &mut self,
        on: Entity,
        at: bota_proto::Vec2,
        fallback: Option<bota_proto::Vec2>,
    ) {
        if !self.alive(on) {
            return;
        }
        let fallback = fallback.filter(|&spot| self.landing_clear(on, spot));
        if self.landing_deferred(on) {
            self.record_pending_landing(on, self.pathing_capabilities(on), 0, fallback);
            return;
        }
        if self.pathing_flight(on) {
            self.forget_walk(on);
            return;
        }
        let tree_walk = self.stats.get(on).is_some_and(|stats| stats.tree_walking);
        let clear = if tree_walk {
            self.tree_walk_landing_clear(on, at)
        } else {
            self.landing_clear(on, at)
        };
        if clear {
            self.forget_walk(on);
            return;
        }
        if self
            .land_forced_move_safe(on, at, tree_walk, fallback)
            .is_none()
        {
            self.record_pending_landing(on, self.pathing_capabilities(on), 0, fallback);
        }
    }

    fn clear_grapple_pull(&mut self, on: Entity) {
        self.push.remove(on);
        self.kez.grapples.retain(|g| g.owner != on);
        self.item_wave_c.grapple_pulls.retain(|p| p.owner != on);
    }

    fn apply_grapple_arrival(
        &mut self,
        owner: Entity,
        pull: crate::game::systems::item_runtime::GrapplePull,
    ) {
        let slow = bota_core::StatDelta {
            move_speed_pct: -i16::try_from(pull.slow_pct).unwrap_or(0),
            ..bota_core::StatDelta::ZERO
        };
        let kind = ModifierKind::stat_mod(
            bota_proto::EffectId::GRAPPLING_CLAW_SLOW,
            slow,
            bota_core::ModFlags::NONE,
        );
        self.apply_ability_mod(
            pull.target,
            kind,
            Some(owner),
            bota_proto::AbilityId::GRAPPLING_CLAW,
            Some(pull.slow_ticks),
        );
        self.ensure_stats(pull.target);
        self.perform_instant_attack(super::strike::InstantAttackSpec::with_procs(
            owner,
            pull.target,
        ));
    }

    fn tick_ground_push(
        &mut self,
        on: Entity,
        at: bota_proto::Vec2,
        mut push: crate::game::Push,
        cog_push: bool,
    ) {
        let next = move_towards(at, push.aim, per_tick(push.speed));
        let next = if push.kind == crate::game::PushKind::Displace {
            self.clamp_forced_step(on, at, next)
        } else {
            next
        };
        let to = if self.clearance.walkable(next) {
            next
        } else {
            at
        };
        if self.landing_clear(on, to) {
            push.clear = to;
        }
        let done = to == at || to == push.aim;
        self.push.insert(on, push);
        if done {
            self.finish_push_position(on, to);
        } else {
            self.move_pushed_unit(on, to);
        }
        if cog_push {
            if done {
                self.clear_cog_push(on);
            }
        } else if push.kind == crate::game::PushKind::Carry
            && push.source != on
            && !self.is_spell_blocked(on, false)
            && !self.blocks_instant_effect(on, false)
        {
            self.put_modifier(
                on,
                crate::game::Modifier::new(
                    ModifierKind::Stunned,
                    Some(push.source),
                    Some(push.inflictor),
                    Some(2),
                ),
            );
        }
    }

    /// Lets every purge's slow fall: from its start by a fifth of it for
    /// every second that has gone, so that the last second holds a fifth.
    pub(super) fn tick_purges(&mut self) {
        let entities = self.take_entity_snapshot();
        for on in entities.iter().copied() {
            let Some(on_it) = self.modifiers.get_mut_untracked(on) else {
                continue;
            };
            let mut changed = false;
            for held in on_it.0.iter_mut() {
                let (
                    ModifierKind::Spell {
                        ability, amount, ..
                    },
                    Some(left),
                ) = (&mut held.kind, held.ticks_left)
                else {
                    continue;
                };
                let Spell::Cast {
                    act:
                        Act::Purge {
                            start_pct,
                            rate,
                            ms,
                        },
                    ..
                } = *ability.spell()
                else {
                    continue;
                };
                if left == 0 || *ability != NeutralAbility::Purge {
                    continue;
                }
                let seconds_left = (left - 1) / rules::TICKS_PER_SECOND + 1;
                let seconds_in = (ms as u32).div_ceil(1000).saturating_sub(seconds_left);
                let fallen = start_pct as u32 * seconds_in / rate as u32;
                let next = (start_pct as u32).saturating_sub(fallen) as u16;
                changed |= *amount != next;
                *amount = next;
            }
            if changed {
                self.modifiers.mark_changed(on);
            }
        }
        self.recycle_entity_snapshot(entities);
    }
}
