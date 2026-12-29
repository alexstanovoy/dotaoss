//! What a neutral's spells leave running: chains leaping on, a gust carrying
//! its target, a slow wearing off.

use dotaoss_core::{Act, ModifierKind, NeutralAbility, Spell, move_towards, per_tick};
use dotaoss_proto::DamageKind;

use crate::game::{Chain, World};

use crate::engine::Entity;

impl World {
    /// Runs every chain one tick on: when its wait is over it leaps to the
    /// nearest foe within its radius of the last it struck, seen and not yet
    /// struck, for a share of the last blow. A chain with nowhere to leap
    /// ends.
    pub fn tick_chains(&mut self) {
        if self.chain.is_empty() {
            return;
        }
        let mut markers = self.snapshot_component(|w| &w.chain);
        if self.backwards {
            markers.reverse();
        }
        for marker in markers.iter().copied() {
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
        self.recycle_entity_snapshot(markers);
    }

    /// One leap of a chain. False when there was nobody to leap to.
    fn leap(&mut self, marker: Entity, chain: &mut Chain) -> bool {
        let from = chain
            .struck
            .last()
            .filter(|last| self.alive(**last))
            .and_then(|last| self.pos(*last))
            .unwrap_or(chain.at);
        let is_glaive = chain.inflictor
            == dotaoss_proto::Inflictor::Ability(dotaoss_proto::AbilityId::MOON_GLAIVE);
        let mut candidates = self.area_scratch.take();
        self.for_each_area_candidate(from, chain.radius, |other| {
            if self.entities.contains(other)
                && self.hostile(marker, other)
                && self.is_foe(marker, other)
                && self
                    .pos(other)
                    .is_some_and(|pos| pos.within(from, chain.radius))
            {
                candidates.push_unique(other);
            }
        });
        candidates.sort_unstable();
        let mut next = self.nearest_seeded(
            chain.source,
            from,
            candidates
                .iter()
                .copied()
                .filter(|other| !chain.struck.contains(other)),
        );
        if next.is_none()
            && is_glaive
            && chain.struck.len() > 1
            && let Some(&last) = chain.struck.last()
        {
            chain.struck.clear();
            chain.struck.push(last);
            next = self.nearest_seeded(
                chain.source,
                from,
                candidates.iter().copied().filter(|&other| other != last),
            );
        }
        drop(candidates);
        let Some(next) = next else {
            return false;
        };
        if chain.inflictor
            == dotaoss_proto::Inflictor::Ability(dotaoss_proto::AbilityId::ARC_LIGHTNING)
        {
            self.apply_static_field_share(chain.source, next, chain.static_field_pct);
        }
        if is_glaive {
            self.push_splash_fixed(
                Some(chain.source),
                next,
                dotaoss_proto::Fixed { raw: chain.damage },
                Some(chain.inflictor),
                crate::game::Category::Plain,
            );
        } else {
            self.hits.push_back(
                crate::game::Hit::spell_damage(
                    Some(chain.source),
                    dotaoss_core::Credit::from_inflictor(chain.inflictor),
                    next,
                    chain.damage,
                    chain.damage_kind,
                )
                .with_origin(chain.origin),
            );
        }
        chain.struck.push(next);
        chain.at = self.pos(next).unwrap_or(chain.at);
        chain.leaps_left -= 1;
        chain.damage = (i64::from(chain.damage) * i64::from(chain.keep_pct) / 100) as i32;
        true
    }

    /// Spawns a generalized chain-bounce spell cast for any [`dotaoss_proto::AbilityId`], dealing
    /// initial damage to `initial_target` and bouncing up to `max_leaps` times to the nearest
    /// un-struck visible foe within `radius` (widened by `source`'s AoE bonus).
    #[allow(clippy::too_many_arguments)]
    pub fn spawn_chain_cast(
        &mut self,
        source: Entity,
        ability: dotaoss_proto::AbilityId,
        initial_target: Entity,
        damage: i32,
        damage_kind: DamageKind,
        keep_pct: i32,
        max_leaps: u8,
        radius: i32,
        delay_ticks: u32,
        life: crate::game::ChainLife,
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
        let inflictor = dotaoss_proto::Inflictor::Ability(ability);
        self.push_hit(
            Some(source),
            initial_target,
            damage,
            damage_kind,
            Some(inflictor),
        );
        if max_leaps > 0 {
            let delay = delay_ticks.max(1);
            let marker = self.spawn_placed(at, dotaoss_proto::Angle::default(), side);
            let reach = self.ability_reach(source, ability, radius);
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
                    origin: self.running_cast_origin(Some(source)),
                    static_field_pct: 100,
                },
            );
        }
        true
    }

    /// Carries every pushed unit a tick on its way. It is held while it
    /// goes, and a body that has come to rest on ground it cannot stand on
    /// is set back on the last that it can.
    pub fn tick_pushes(&mut self) {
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
        if self.motion_assist.grapple_pulls.is_empty() {
            return;
        }
        let orphaned: Vec<Entity> = self
            .motion_assist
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
            push.inflictor
                == dotaoss_proto::Inflictor::Ability(dotaoss_proto::AbilityId::POWER_COGS)
        });
        if self.has_effect(on, dotaoss_proto::EffectId::POWER_COG_PUSH)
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
            "forced motion {push:?} is outside dotaoss_core::forced_movement_bounds, so every client \
             session would refuse the views that show it"
        );
        let Some(at) = self.pos(on).filter(|_| self.alive(on)) else {
            self.clear_grapple_pull(on);
            return;
        };
        if push.effect == Some(dotaoss_proto::EffectId::BUNNY_HOP) && self.is_out_of_world(on) {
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
            crate::game::PushPhase::Chase { .. }
            | crate::game::PushPhase::Steered { .. }
            | crate::game::PushPhase::Orbit { .. } => self.tick_along_push(on, at, push),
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
        at: dotaoss_proto::Vec2,
        mut push: crate::game::Push,
    ) -> bool {
        let Some(idx) = self
            .motion_assist
            .grapple_pulls
            .iter()
            .position(|pull| pull.owner == on)
        else {
            return false;
        };
        let mut pull = self.motion_assist.grapple_pulls[idx];
        if pull.slow_ticks > 0 {
            self.apply_grapple_slow(on, pull);
            self.motion_assist.grapple_pulls[idx].slow_ticks = 0;
            pull.slow_ticks = 0;
        }
        let Some(to) = self.pos(pull.target) else {
            self.finish_grapple_pull(on, at, push);
            return true;
        };
        if !self.alive(pull.target)
            || self.is_out_of_world(on)
            || self.is_out_of_world(pull.target)
            || !at.within(to, dotaoss_core::rules::units(pull.break_distance))
        {
            self.finish_grapple_pull(on, at, push);
            return true;
        }
        let step = per_tick(push.speed);
        let land = dotaoss_core::rules::units(pull.land_distance);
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

    fn finish_grapple_pull(
        &mut self,
        on: Entity,
        at: dotaoss_proto::Vec2,
        push: crate::game::Push,
    ) {
        self.clear_grapple_pull(on);
        self.settle_displaced_landing(on, at, Some(push.clear));
        if self.alive(on)
            && !self.landing_deferred(on)
            && !self.pathing_flight(on)
            && let Some(at) = self.pos(on)
        {
            self.land_forced_move(on, at);
        }
    }

    pub fn settle_displaced_landing(
        &mut self,
        on: Entity,
        at: dotaoss_proto::Vec2,
        fallback: Option<dotaoss_proto::Vec2>,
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
        self.motion_assist.grapple_pulls.retain(|p| p.owner != on);
    }

    fn apply_grapple_slow(
        &mut self,
        owner: Entity,
        pull: crate::game::systems::item_runtime::GrapplePull,
    ) {
        let slow = Self::effect_stat(
            dotaoss_proto::EffectId::GRAPPLING_CLAW_SLOW,
            &dotaoss_core::Laying::unbonused(0).with_kept(&[pull.slow_pct]),
        )
        .delta;
        let kind = ModifierKind::stat_mod(
            dotaoss_proto::EffectId::GRAPPLING_CLAW_SLOW,
            slow,
            dotaoss_core::ModFlags::NONE,
        );
        self.lay_mod(
            pull.target,
            kind,
            owner,
            dotaoss_proto::AbilityId::GRAPPLING_CLAW,
            pull.slow_ticks,
        );
        self.ensure_stats(pull.target);
    }

    fn apply_grapple_arrival(
        &mut self,
        owner: Entity,
        pull: crate::game::systems::item_runtime::GrapplePull,
    ) {
        if pull.slow_ticks > 0 {
            self.apply_grapple_slow(owner, pull);
        }
        if !self.disarmed(owner) {
            self.perform_instant_attack(super::strike::InstantAttackSpec::with_procs(
                owner,
                pull.target,
                dotaoss_core::Credit::Attack,
            ));
        }
    }

    fn tick_ground_push(
        &mut self,
        on: Entity,
        at: dotaoss_proto::Vec2,
        mut push: crate::game::Push,
        cog_push: bool,
    ) {
        if push.lasts > 0 && self.tick == push.began {
            return;
        }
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
        let expired = push.lasts > 0 && self.tick.saturating_sub(push.began) >= push.lasts;
        let done = expired || to == at || to == push.aim;
        self.push.insert(on, push);
        if done {
            self.finish_push_position(on, to);
        } else {
            self.move_pushed_unit(on, to);
        }
        if cog_push && done {
            self.clear_cog_push(on);
        }
    }

    /// Lets every purge's slow fall in `rate` equal steps over its full duration.
    pub fn tick_purges(&mut self) {
        let entities = self.take_entity_snapshot();
        for on in entities.iter().copied() {
            if self.tick_neutral_purges_on(on) {
                self.tick_archer_purge_on(on);
            }
        }
        self.recycle_entity_snapshot(entities);
    }

    fn tick_neutral_purges_on(&mut self, on: Entity) -> bool {
        let Some(on_it) = self.modifiers.get_mut_untracked(on) else {
            return false;
        };
        let mut has_archer_purge = false;
        let mut changed = false;
        for held in on_it.iter_mut() {
            if held.cached_effect == dotaoss_proto::EffectId::NECRONOMICON_ARCHER_PURGE {
                has_archer_purge = true;
                continue;
            }
            let (
                ModifierKind::Spell {
                    ability, amount, ..
                },
                Some(left),
            ) = (&mut held.kind, held.ticks_left.get())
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
            let next = Self::purge_step_slow(held.ticks_total.get(), left, ms, start_pct, rate);
            changed |= *amount != next;
            *amount = next;
        }
        if changed {
            self.modifiers.mark_changed(on);
        }
        has_archer_purge
    }

    fn tick_archer_purge_on(&mut self, on: Entity) {
        let archer_ms = dotaoss_core::NECRONOMICON_ARCHER_PURGE_MS;
        let archer_steps = dotaoss_core::NECRONOMICON_ARCHER_PURGE_DECAY_STEPS;
        let archer_start = dotaoss_core::NECRONOMICON_ARCHER_PURGE_START_PCT;
        let mut archer_changed = false;
        self.modifiers.edit_matching_with_delta(
            on,
            |held| held.cached_effect == dotaoss_proto::EffectId::NECRONOMICON_ARCHER_PURGE,
            |held, _, delta| {
                let Some(left) = held.ticks_left.get().filter(|&left| left > 0) else {
                    return;
                };
                let slow_pct = Self::purge_step_slow(
                    held.ticks_total.get(),
                    left,
                    archer_ms,
                    archer_start,
                    archer_steps as i32,
                ) as i16;
                let next_bp = dotaoss_core::percent_to_bp(-slow_pct);
                if delta.move_speed_bp != next_bp {
                    delta.move_speed_bp = next_bp;
                    archer_changed = true;
                }
            },
        );
        if archer_changed {
            self.modifiers.mark_changed(on);
        }
    }

    fn purge_step_slow(
        ticks_total: Option<u32>,
        left: u32,
        ms: i32,
        start_pct: i32,
        rate: i32,
    ) -> u16 {
        let total = ticks_total
            .unwrap_or_else(|| dotaoss_core::ticks_of_ms(ms))
            .max(1);
        let elapsed = total.saturating_sub(left);
        let steps = rate.max(1) as u32;
        let fallen = (elapsed * steps / total).min(steps);
        (start_pct as u32 * (steps - fallen) / steps) as u16
    }
}
