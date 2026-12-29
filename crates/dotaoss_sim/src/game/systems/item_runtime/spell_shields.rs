//! Spell shields shared by items and abilities, and the cast instances a reflected copy runs as.

use dotaoss_core::heroes::antimage::data::ANTIMAGE_COUNTERSPELL_V as CS_V;
use dotaoss_core::{ModifierKind, ReflectPolicy, SpellShieldSpec, ability_def, item_def, rules};
use dotaoss_proto::{EffectId, ItemId, Target, Team, Vec2};

use super::super::spell_block::{SpellReflection, SpellShield};
use super::state::{CastInstance, CasterUpgrades, InstanceChannel};
use crate::game::{CastCx, Dispel, DispelPower, Drift, Entity, World, wire_id};
use dotaoss_core::CastRole;

/// Whether an active Anti-Mage Counterspell shields its wearer.
pub fn wears_counterspell(on_it: &crate::game::Modifiers) -> bool {
    on_it
        .active()
        .any(|held| held.kind.effect_id() == EffectId::COUNTERSPELL)
}

impl World {
    pub fn use_spell_shield(
        &mut self,
        user: Entity,
        item: ItemId,
        target: Target,
        spec: SpellShieldSpec,
        reach: i32,
    ) -> bool {
        let Some(on) = self.item_unit_or_self(user, target) else {
            return false;
        };
        if !self.is_hero_or_creep_hero(on)
            || !self.alive(on)
            || !self.item_ally_in_reach(user, on, reach)
        {
            return false;
        }
        match spec {
            SpellShieldSpec::Block { duration } => {
                // Linken's Sphere active only transfers to an allied hero, not self.
                if on == user {
                    return false;
                }
                let effective = self.item_cooldown(user, item);
                let ticks = if effective > 0 { effective } else { duration };
                self.put_item_modifier(user, item, on, ModifierKind::SpellBlock, ticks);
                true
            }
            SpellShieldSpec::Reflect { duration } => {
                self.dispel(on, Dispel::Debuffs, DispelPower::Basic);
                self.put_item_modifier(user, item, on, ModifierKind::EchoShell, duration);
                true
            }
        }
    }

    /// Consumes a transferred `ModifierKind::SpellBlock` or passive carried Linken's Sphere
    /// on `target` against a hostile cast from `from`.
    pub fn absorb_linkens(&mut self, target: Entity, from: Team) -> bool {
        if self.team.get(target).is_none_or(|&side| side == from) {
            return false;
        }
        // 0. Active Anti-Mage Counterspell blocks all enemy unit-targeted spells during its window
        // without expiring or consuming Linken's Sphere.
        if self.has_effect(target, EffectId::COUNTERSPELL) {
            return true;
        }
        // 1. Transferred Linken's buff takes priority.
        let mut took_block = false;
        self.remove_modifiers_where(target, crate::game::RemovalReason::Consumed, |m| {
            if !took_block && m.kind == ModifierKind::SpellBlock && m.ticks_left != Some(0) {
                took_block = true;
                true
            } else {
                false
            }
        });
        if took_block {
            self.tell_item_proc(ItemId::LINKENS_SPHERE, target, None);
            return true;
        }
        // 2. Passive carried Linken's Sphere (real heroes and Spirit Bear, unmuted, off cooldown).
        if !self.has_hero_inventory(target) || self.owes_wait(target, ItemId::LINKENS_SPHERE) {
            return false;
        }
        let ready_slot = self.inventory.get(target).and_then(|bag| {
            bag.slots
                .iter()
                .take(rules::INVENTORY_SLOTS)
                .position(|held| {
                    held.is_some_and(|stack| {
                        stack.id == ItemId::LINKENS_SPHERE
                            && stack.mute == 0
                            && stack.cooldown == 0
                            && !self.item_muted_for(target, &stack)
                    })
                })
        });
        let Some(slot) = ready_slot else {
            return false;
        };
        let cooldown = self.item_cooldown(target, ItemId::LINKENS_SPHERE);
        if let Some(stack) = self
            .inventory
            .get_mut(target)
            .and_then(|bag| bag.slots[slot].as_mut())
        {
            stack.touched = true;
        }
        self.start_item_cooldown(target, ItemId::LINKENS_SPHERE, cooldown);
        self.tell_item_proc(ItemId::LINKENS_SPHERE, target, None);
        true
    }

    /// Whether `target` currently has an active Lotus Orb Echo Shell or Anti-Mage Counterspell.
    pub fn has_echo_shell(&self, target: Entity) -> bool {
        self.modifiers.get(target).is_some_and(|mods| {
            mods.active().any(|m| {
                m.kind == ModifierKind::EchoShell || m.kind.effect_id() == EffectId::COUNTERSPELL
            })
        })
    }

    /// What the target's reflecting shield does to one hostile spell of `source_team`, as
    /// [`dotaoss_core::resolve_shields`] rules it.
    fn shield_verdict(
        &self,
        caster: Entity,
        target: Entity,
        source_team: Team,
        policy: ReflectPolicy,
        reflected: bool,
    ) -> dotaoss_core::ShieldVerdict {
        dotaoss_core::resolve_shields(
            policy,
            dotaoss_core::ShieldFacts {
                hostile: self
                    .team
                    .get(target)
                    .is_some_and(|&side| side != source_team),
                reflecting_shield: self.has_echo_shell(target),
                caster_alive: self.alive(caster),
                target_alive: self.alive(target),
                depth: u8::from(reflected || self.cast_tracking.reflecting),
            },
        )
    }

    pub fn spell_reflection(
        &self,
        caster: Entity,
        target: Entity,
        source_team: Team,
        policy: ReflectPolicy,
        reflected: bool,
    ) -> Option<SpellReflection> {
        let side = *self.team.get(target)?;
        self.shield_verdict(caster, target, source_team, policy, reflected)
            .reflects
            .then(|| SpellReflection {
                target,
                side,
                counterspell: self.has_effect(target, EffectId::COUNTERSPELL),
            })
    }

    /// Resolves one hostile spell against the target's shields. The caller sends any copy back
    /// at its own cast or impact moment, before the original lands. A spell block is not spent
    /// on a spell it met as it was cast ([`ReflectPolicy::ReflectLanded`]).
    pub fn resolve_spell_shield(
        &mut self,
        caster: Entity,
        target: Entity,
        source_team: Team,
        policy: ReflectPolicy,
        reflected: bool,
    ) -> SpellShield {
        let verdict = self.shield_verdict(caster, target, source_team, policy, reflected);
        let reflection = self.spell_reflection(caster, target, source_team, policy, reflected);
        let blocked = verdict.absorbs
            || (policy != ReflectPolicy::ReflectLanded
                && self.try_spell_block(target, source_team));
        SpellShield {
            blocked,
            reflection,
        }
    }

    /// Checks Lotus Orb reflection and Linken's Sphere block for a hostile unit-targeted item.
    ///
    /// Per Dota 7.42 rules, Lotus Orb's Echo Shell reflects the hostile cast back at `caster`
    /// WITHOUT blocking the original cast (so both effects occur unless Linken's Sphere is also
    /// active, in which case Echo Shell still reflects and Linken's Sphere blocks the incoming
    /// cast). Returns `true` only when Linken's Sphere blocked the incoming item.
    pub fn check_item_spell_shield(
        &mut self,
        caster: Entity,
        target: Entity,
        item: ItemId,
    ) -> bool {
        if dotaoss_core::is_neutral_item(item) {
            return false;
        }
        let Some(from) = self.team.get(caster).copied() else {
            return false;
        };
        let shield = self.resolve_spell_shield(caster, target, from, ReflectPolicy::Reflect, false);
        if let Some(reflection) = shield.reflection
            && let Some(def) = item_def(item)
        {
            self.cast_tracking.reflecting = true;
            let _ = self.use_effect(target, 0, (item, def), Target::Unit(wire_id(caster)));
            self.cast_tracking.reflecting = false;
            self.finish_spell_reflection(caster, reflection);
        }
        shield.blocked
    }

    /// Unified Lotus Orb reflection + Linken's Sphere / Spell Block check for impact-timed
    /// ability projectiles. A missile that lands as a reflected copy is never reflected again.
    pub fn resolve_projectile_spell_shield(
        &mut self,
        missile: Entity,
        caster: Entity,
        target: Entity,
        ability_id: dotaoss_proto::AbilityId,
        source_team: Team,
        payload_reflected: bool,
    ) -> bool {
        let reflected = payload_reflected || self.lands_as_copy(missile);
        let level = self.carried_level(caster, ability_id).max(1);
        let blocked = self.check_ability_spell_shield(
            caster,
            target,
            ability_id,
            level,
            source_team,
            reflected,
        );
        if !blocked
            && ability_def(ability_id)
                .is_some_and(|def| def.block == dotaoss_core::BlockTiming::Impact)
        {
            self.on_unit_spell_impact(caster, target, ability_id);
        }
        blocked
    }

    /// Checks Lotus Orb reflection and Linken's Sphere / Spell Block for a `BlockTiming::Impact`
    /// hostile unit-targeted ability projectile. Reflects back at `caster` on impact unless
    /// already `reflected`; returns `true` only if Spell Block / Linken's absorbed the impact.
    /// One that met the block as it was cast ([`dotaoss_core::ShieldPolicy`]) lands past it.
    pub fn check_ability_spell_shield(
        &mut self,
        caster: Entity,
        target: Entity,
        ability_id: dotaoss_proto::AbilityId,
        level: u8,
        source_team: Team,
        reflected: bool,
    ) -> bool {
        let policy = ability_def(ability_id).map(dotaoss_core::ShieldPolicy::of);
        // Where no Echo Shell answers it either, nothing is left to meet it (Death Seeker).
        if policy.is_some_and(|policy| {
            policy.reflect == ReflectPolicy::Ignore && !policy.blocked_on_landing()
        }) {
            return false;
        }
        let reflect = policy.map_or(ReflectPolicy::Ignore, |policy| policy.reflect);
        let shield = self.resolve_spell_shield(caster, target, source_team, reflect, reflected);
        if let Some(reflection) = shield.reflection {
            self.reflect_ability(
                caster,
                ability_id,
                level,
                Target::Unit(wire_id(target)),
                reflection,
            );
        }
        shield.blocked
    }

    pub fn reflect_ability_if_echo_shell(
        &mut self,
        caster: Entity,
        ability_id: dotaoss_proto::AbilityId,
        level: u8,
        target: Target,
    ) {
        if let Some(on) = self.unit_aimed_at(target)
            && let (Some(&side), Some(def)) = (self.team.get(caster), ability_def(ability_id))
            && let Some(reflection) = self.spell_reflection(caster, on, side, def.reflect, false)
        {
            self.reflect_ability(caster, ability_id, level, target, reflection);
        }
    }

    /// Casts the copy `reflection`'s shield sends back at `caster`: its wearer casts `ability_id`
    /// at `level` with `caster`'s upgrades and talents, as one [`CastInstance`].
    pub fn reflect_ability(
        &mut self,
        caster: Entity,
        ability_id: dotaoss_proto::AbilityId,
        level: u8,
        target: Target,
        reflection: SpellReflection,
    ) {
        if !self.alive(caster) {
            return;
        }
        let on = reflection.target;
        let level = if ability_id == dotaoss_proto::AbilityId::SOLAR_BIND {
            self.carried_level(caster, dotaoss_proto::AbilityId::SPIRIT_FORM)
                .max(1)
        } else {
            level
        };
        let block_on_cast = ability_def(ability_id).is_some_and(|def| {
            dotaoss_core::ShieldPolicy::of(def).block == dotaoss_core::BlockTiming::Cast
        });
        // The copy meets the spell block of the caster it answers, as the original meets its
        // target's: a chain jumps on past him to his allies.
        let blocked = block_on_cast && self.try_spell_block(caster, reflection.side);
        let back = self.reflected_target(caster, on, ability_id, target);
        let debuff_amp_pct = self.reflected_debuff_amp_of(on);
        let id = self.open_reflected_cast(caster, on, ability_id, level, debuff_amp_pct);
        let queued = self.hits.len();
        self.run_cast_instance(id, CastMoment::Cast, |world| {
            if !blocked {
                world.apply_reflected_ability(id, caster, on, ability_id, level, back);
                // One that flies back is felt as it lands.
                if ability_def(ability_id)
                    .is_some_and(|def| def.block != dotaoss_core::BlockTiming::Impact)
                {
                    world.on_unit_spell_impact(on, caster, ability_id);
                }
            } else if let Some(hooks) = crate::game::ability_hooks(ability_id) {
                let copy = CastCx::of(world, on, ability_id, back);
                (hooks.on_blocked)(world, copy);
            }
        });
        // The copy lands whole before the original does: its blows are felt now, as Dota
        // deals them inside the copy's cast (a reflected Nether Swap hurts its caster before
        // her own swap shields her).
        let copy_hits: Vec<_> = self.hits.drain(queued..).collect();
        for hit in copy_hits {
            self.resolve_single_hit_now(hit);
        }
        self.prune_cast_instances();
        self.finish_spell_reflection(caster, reflection);
    }

    pub fn finish_spell_reflection(&mut self, caster: Entity, reflection: SpellReflection) {
        if reflection.counterspell {
            self.on_counterspell_reflect(reflection.target, caster);
        } else {
            self.tell_item_proc(ItemId::LOTUS_ORB, reflection.target, Some(caster));
        }
    }

    fn reflected_target(
        &self,
        caster: Entity,
        on: Entity,
        ability_id: dotaoss_proto::AbilityId,
        target: Target,
    ) -> Target {
        if let Target::VectorUnit { end, .. } = target
            && dotaoss_core::ability_def(ability_id)
                .is_some_and(|def| def.behavior.has(dotaoss_core::Behavior::VECTOR_TARGETING))
            && let (Some(caster_pos), Some(on_pos)) = (self.pos(caster), self.pos(on))
        {
            let reflected_end = dotaoss_core::clamp_to_map(Vec2 {
                x: caster_pos.x + (on_pos.x - end.x),
                y: caster_pos.y + (on_pos.y - end.y),
            });
            return Target::VectorUnit {
                unit: wire_id(caster),
                end: reflected_end,
            };
        }
        Target::Unit(wire_id(caster))
    }

    /// The debuff duration bonus (%) a spell `reflector` sends back carries: its Counterspell's
    /// reflected debuff duration while Counterspell is active, nothing for a Lotus Orb.
    pub fn reflected_debuff_amp_of(&self, reflector: Entity) -> i16 {
        if !self.has_effect(reflector, EffectId::COUNTERSPELL) {
            return 0;
        }
        let rank = self
            .carried_level(reflector, dotaoss_proto::AbilityId::COUNTERSPELL)
            .max(1)
            - 1;
        self.lv_int(
            reflector,
            &CS_V.reflected_debuff_duration_pct,
            usize::from(rank),
        ) as i16
    }

    fn apply_reflected_ability(
        &mut self,
        id: u32,
        caster: Entity,
        on: Entity,
        ability_id: dotaoss_proto::AbilityId,
        level: u8,
        back: Target,
    ) {
        if ability_id == dotaoss_proto::AbilityId::SUNDER {
            let minimum = self.sunder_minimum(caster, usize::from(level.saturating_sub(1)));
            self.cast_sunder_with_minimum(on, back, minimum);
        } else if let Some(neutral) = dotaoss_core::NeutralAbility::of(ability_id) {
            let _ = self.cast_spell(on, neutral, level, back);
        } else if ability_id == dotaoss_proto::AbilityId::NIGHTMARE {
            self.reflect_nightmare(caster, on, level, back);
        } else if ability_id == dotaoss_proto::AbilityId::SOLAR_BIND {
            self.reflect_solar_bind(on, caster, level);
        } else if let Some(hooks) = crate::game::ability_hooks(ability_id) {
            let copy = CastCx::of(self, on, ability_id, back);
            let cast = (hooks.on_cast)(self, copy);
            if cast.is_some() {
                self.open_instance_channel(id, on, ability_id, level, back);
            }
            self.maybe_duplicate_soulbind_ability(on, ability_id, level, back);
        }
    }

    // ---- Cast instances (G-ARCH-8) ----

    /// Records a secondary cast (reflected or Soulbound) with its caster's upgrades and talents.
    #[allow(clippy::too_many_arguments)]
    fn open_cast_instance(
        &mut self,
        caster: Entity,
        executor: Entity,
        ability: dotaoss_proto::AbilityId,
        level: u8,
        role: CastRole,
        upgrades: CasterUpgrades,
        debuff_amp_pct: i16,
    ) -> u32 {
        let instances = &self.cast_tracking.cast_instances;
        debug_assert!(
            instances.len() < MAX_CAST_INSTANCES,
            "{} cast instances held at once",
            instances.len()
        );
        let id = instances
            .iter()
            .map(|instance| instance.id)
            .max()
            .map_or(1, |top| top + 1);
        self.cast_tracking.cast_instances.push(CastInstance {
            id,
            caster,
            executor,
            ability,
            level,
            role,
            upgrades,
            debuff_amp_pct,
            carriers: Vec::new(),
            channel: None,
        });
        id
    }

    /// Records the copy `executor` casts of `caster`'s `ability` at `level`, with `caster`'s
    /// upgrades and talents as they stand now: the copy reads them wherever it lands.
    fn open_reflected_cast(
        &mut self,
        caster: Entity,
        executor: Entity,
        ability: dotaoss_proto::AbilityId,
        level: u8,
        debuff_amp_pct: i16,
    ) -> u32 {
        let upgrades = self.caster_upgrades(caster);
        self.open_cast_instance(
            caster,
            executor,
            ability,
            level,
            CastRole::Reflected,
            upgrades,
            debuff_amp_pct,
        )
    }

    /// Executes a Grimstroke Soulbind duplicate as its own [`CastInstance`] so channels and
    /// tracking missiles coexist with the primary cast without cancelling each other.
    pub fn cast_soulbound_ability(
        &mut self,
        executor: Entity,
        ability: dotaoss_proto::AbilityId,
        level: u8,
        partner: Target,
    ) {
        let parent = self
            .cast_tracking
            .executing
            .last()
            .and_then(|&id| self.cast_instance(id))
            .filter(|instance| {
                instance.role == CastRole::Reflected || instance.caster != instance.executor
            });
        let (caster, upgrades, debuff_amp_pct) = match parent {
            Some(instance) => (instance.caster, instance.upgrades, instance.debuff_amp_pct),
            None => (executor, self.caster_upgrades(executor), 0),
        };
        let id = self.open_cast_instance(
            caster,
            executor,
            ability,
            level,
            CastRole::Soulbound,
            upgrades,
            debuff_amp_pct,
        );
        let _ = self.run_cast_instance(id, CastMoment::Cast, |world| {
            let applied = world.apply_ability_cast(executor, ability, level, partner);
            if applied.is_some() {
                world.open_instance_channel(id, executor, ability, level, partner);
            }
        });
        if self.channel_held(executor)
            && self
                .cast_instance(id)
                .is_some_and(|instance| instance.channel.is_some())
        {
            self.close_instance_channel(id);
            if let Some(hooks) = crate::game::ability_hooks(ability) {
                let _ = self.run_cast_instance(id, CastMoment::Later, |world| {
                    (hooks.on_cancel)(world, executor, partner);
                });
            }
        }
        self.prune_cast_instances();
    }

    /// The running [`CastInstance`] id (`0` for a primary cast).
    pub fn current_cast_instance(&self) -> u32 {
        self.cast_tracking.executing.last().copied().unwrap_or(0)
    }

    /// The currently executing secondary [`CastInstance`], if a reflected or Soulbound cast is on
    /// the execution stack.
    pub fn active_cast(&self) -> Option<&CastInstance> {
        let id = *self.cast_tracking.executing.last()?;
        self.cast_instance(id)
    }

    /// Whether the active cast is executing as a reflected copy (`CastInstance` reflection seam).
    #[inline]
    pub fn is_reflecting_cast(&self) -> bool {
        self.cast_tracking.reflecting
    }

    /// Runs `run` with the active reflected-cast flag enabled, restoring the prior state on exit.
    pub fn with_reflected_cast<R>(&mut self, run: impl FnOnce(&mut Self) -> R) -> R {
        let prev = self.cast_tracking.reflecting;
        self.cast_tracking.reflecting = true;
        let out = run(self);
        self.cast_tracking.reflecting = prev;
        out
    }

    /// Whether the active cast is an Echo Shell / Counterspell return cast.
    #[inline]
    pub fn is_echo_cast(&self) -> bool {
        self.cast_tracking.echo_cast
    }

    /// Debuff duration amplification (%) carried by the active reflected cast shield.
    #[inline]
    pub fn reflect_debuff_amp_pct(&self) -> i16 {
        self.cast_tracking.reflect_debuff_amp_pct
    }

    /// Whether the currently executing cast is a reflected copy (either at cast time or later
    /// during its channel / projectile impact).
    pub fn running_reflected_cast(&self) -> bool {
        self.cast_tracking.reflecting
            || self
                .cast_tracking
                .executing
                .last()
                .and_then(|&id| self.cast_instance(id))
                .is_some_and(|instance| {
                    instance.role == CastRole::Reflected || instance.caster != instance.executor
                })
    }

    /// Whether `entity` is actively channelling any secondary (reflected or Soulbound) cast
    /// instance.
    pub fn holds_instance_channel(&self, entity: Entity) -> bool {
        self.cast_tracking
            .cast_instances
            .iter()
            .any(|instance| instance.executor == entity && instance.channel.is_some())
    }

    /// Whether `entity` is actively channelling a reflected cast instance.
    pub fn holds_reflected_channel(&self, entity: Entity) -> bool {
        self.cast_tracking.cast_instances.iter().any(|instance| {
            instance.executor == entity
                && instance.role == CastRole::Reflected
                && instance.channel.is_some()
        })
    }

    /// Cancels all active [`CastInstance`] channels executed by `entity` except `keep_id`.
    pub fn cancel_instance_channels_except(&mut self, entity: Entity, keep_id: u32) {
        let ids: Vec<(u32, dotaoss_proto::AbilityId, Target)> = self
            .cast_tracking
            .cast_instances
            .iter()
            .filter_map(|instance| {
                let channel = instance.channel?;
                (instance.executor == entity && instance.id != keep_id).then_some((
                    instance.id,
                    instance.ability,
                    channel.target,
                ))
            })
            .collect();
        for (id, ability, target) in ids {
            self.close_instance_channel(id);
            if let Some(hooks) = crate::game::ability_hooks(ability) {
                let _ = self.run_cast_instance(id, CastMoment::Later, |world| {
                    (hooks.on_cancel)(world, entity, target);
                });
            }
        }
    }

    /// `caster`'s Scepter, Shard and talents as they stand now.
    fn caster_upgrades(&self, caster: Entity) -> CasterUpgrades {
        let book = self.abilities.get(caster);
        let talent_keys = book.and_then(|book| {
            if book.has_tree() {
                book.talent_keys
            } else {
                self.seats
                    .iter()
                    .find(|seat| seat.unit == Some(caster))
                    .and_then(|seat| dotaoss_core::hero_talent_keys(seat.hero))
            }
        });
        CasterUpgrades {
            scepter: self.has_scepter(caster),
            shard: self.has_shard(caster),
            tree: book.and_then(|book| book.tree),
            talent_keys,
            talents: book.map_or_else(dotaoss_proto::Talents::default, |book| book.talents),
        }
    }

    fn cast_instance(&self, id: u32) -> Option<&CastInstance> {
        self.cast_tracking
            .cast_instances
            .iter()
            .find(|instance| instance.id == id)
    }

    fn cast_instance_mut(&mut self, id: u32) -> Option<&mut CastInstance> {
        self.cast_tracking
            .cast_instances
            .iter_mut()
            .find(|instance| instance.id == id)
    }

    /// The upgrades `hero`'s body casts with while it runs another caster's cast: a reflected
    /// copy reads its caster's Scepter and Shard (Dota 7.38).
    fn borrowed_upgrades(&self, hero: Entity) -> Option<CasterUpgrades> {
        let &id = self.cast_tracking.executing.last()?;
        self.cast_instance(id)
            .filter(|instance| {
                instance.executor == hero
                    && (instance.role == CastRole::Reflected
                        || instance.caster != instance.executor)
            })
            .map(|instance| instance.upgrades)
    }

    /// Whether `hero` casts with a Scepter for the copy it runs now; `None` when it runs none.
    pub fn borrowed_scepter(&self, hero: Entity) -> Option<bool> {
        self.borrowed_upgrades(hero)
            .map(|upgrades| upgrades.scepter)
    }

    /// Whether `hero` casts with a Shard for the copy it runs now; `None` when it runs none.
    pub fn borrowed_shard(&self, hero: Entity) -> Option<bool> {
        self.borrowed_upgrades(hero).map(|upgrades| upgrades.shard)
    }

    /// Whether `missile` lands as a reflected copy, which no shield sends back again.
    fn lands_as_copy(&self, missile: Entity) -> bool {
        self.cast_tracking.cast_instances.iter().any(|instance| {
            instance.role.depth() >= dotaoss_core::MAX_REFLECTION_DEPTH
                && instance.carriers.contains(&missile)
        })
    }

    /// Lands `missile` by `land`, as the cast instance it carries if it carries one.
    pub fn land_as_carried_cast(&mut self, missile: Entity, land: impl FnOnce(&mut World)) {
        let carried = self
            .cast_tracking
            .cast_instances
            .iter()
            .find(|instance| instance.carriers.contains(&missile))
            .map(|instance| instance.id);
        match carried {
            Some(id) => {
                let _ = self.run_cast_instance(id, CastMoment::Later, land);
            }
            None => land(self),
        }
    }

    /// Lets `missile` land as the cast running now, if one runs.
    pub fn carry_running_cast(&mut self, missile: Entity) {
        if let Some(&id) = self.cast_tracking.executing.last()
            && let Some(instance) = self.cast_instance_mut(id)
            && !instance.carriers.contains(&missile)
        {
            instance.carriers.push(missile);
        }
    }

    /// Lets `missile` land as a copy `reflector` sends back at `caster` of `caster`'s `ability`.
    pub fn carry_reflected_cast(
        &mut self,
        missile: Entity,
        caster: Entity,
        reflector: Entity,
        ability: dotaoss_proto::AbilityId,
    ) {
        let level = self.carried_level(caster, ability).max(1);
        let debuff_amp_pct = self.reflected_debuff_amp_of(reflector);
        let id = self.open_reflected_cast(caster, reflector, ability, level, debuff_amp_pct);
        if let Some(instance) = self.cast_instance_mut(id) {
            instance.carriers.push(missile);
        }
    }

    /// Runs `run` as the cast `id`: its executor's body casts at the cast's level with its
    /// caster's upgrades and talents. While a reflected copy is cast the flags the hero code
    /// reads are up; where it lands or channels later only its shield's debuff bonus is.
    fn run_cast_instance<R>(
        &mut self,
        id: u32,
        moment: CastMoment,
        run: impl FnOnce(&mut World) -> R,
    ) -> Option<R> {
        let instance = self.cast_instance(id)?;
        let (executor, ability, level, upgrades) = (
            instance.executor,
            instance.ability,
            instance.level,
            instance.upgrades,
        );
        let reflected = instance.role == CastRole::Reflected;
        let borrow_book = reflected || instance.caster != instance.executor;
        let debuff_amp_pct = instance.debuff_amp_pct;
        if self.cast_tracking.executing.len() >= MAX_RUNNING_CASTS {
            self.note_drift(Drift::new("casts set one another off too deep"));
            return None;
        }
        let state = &mut self.cast_tracking;
        let flags = (
            state.reflecting,
            state.echo_cast,
            state.reflect_debuff_amp_pct,
        );
        if reflected && (moment == CastMoment::Cast || debuff_amp_pct != 0) {
            state.reflecting = true;
            state.reflect_debuff_amp_pct = debuff_amp_pct;
        }
        if reflected && moment == CastMoment::Cast {
            state.echo_cast = true;
        }
        state.executing.push(id);
        let lent = borrow_book
            .then(|| self.lend_book(executor, ability, level, upgrades))
            .flatten();
        let first_hit = self.hits.len();
        let result = run(self);
        if reflected && debuff_amp_pct != 0 {
            for hit in self.hits.iter_mut().skip(first_hit) {
                if hit.reflect_debuff_amp_pct == 0 {
                    hit.reflect_debuff_amp_pct = debuff_amp_pct;
                }
            }
        }
        if let Some(lent) = lent {
            self.return_book(executor, ability, lent);
        }
        let state = &mut self.cast_tracking;
        let popped = state.executing.pop();
        debug_assert_eq!(popped, Some(id), "cast instances run out of order");
        (
            state.reflecting,
            state.echo_cast,
            state.reflect_debuff_amp_pct,
        ) = flags;
        Some(result)
    }

    /// Gives `executor`'s book the caster's talents and `ability` at `level` for as long as the
    /// cast runs on its body.
    fn lend_book(
        &mut self,
        executor: Entity,
        ability: dotaoss_proto::AbilityId,
        level: u8,
        upgrades: CasterUpgrades,
    ) -> Option<LentBook> {
        let book = self.abilities.get_mut(executor)?;
        let talents = (book.tree, book.talent_keys, book.talents);
        (book.tree, book.talent_keys, book.talents) =
            (upgrades.tree, upgrades.talent_keys, upgrades.talents);
        let level = if let Some(slot) = book.slots.iter_mut().find(|slot| slot.id == ability) {
            Some(core::mem::replace(&mut slot.level, level))
        } else {
            book.slots.push(crate::game::AbilityState {
                id: ability,
                level,
                cooldown: 0,
                auto_cast: false,
            });
            None
        };
        Some(LentBook { talents, level })
    }

    fn return_book(&mut self, executor: Entity, ability: dotaoss_proto::AbilityId, lent: LentBook) {
        let Some(book) = self.abilities.get_mut(executor) else {
            return;
        };
        (book.tree, book.talent_keys, book.talents) = lent.talents;
        match lent.level {
            None => {
                if let Some(at) = book.slots.iter().rposition(|slot| slot.id == ability) {
                    book.slots.remove(at);
                }
            }
            Some(level) => {
                if let Some(slot) = book.slots.iter_mut().find(|slot| slot.id == ability) {
                    slot.level = level;
                }
            }
        }
    }

    /// Lets the copy `id` channel on its executor's body for its ability's channel time.
    fn open_instance_channel(
        &mut self,
        id: u32,
        executor: Entity,
        ability: dotaoss_proto::AbilityId,
        level: u8,
        target: Target,
    ) {
        let state = crate::game::AbilityState {
            id: ability,
            level,
            cooldown: 0,
            auto_cast: false,
        };
        let ticks = self.ability_channel_duration(executor, state, target);
        if ticks == 0 {
            return;
        }
        let is_reflected = self
            .cast_instance(id)
            .is_some_and(|instance| instance.role == CastRole::Reflected);
        if is_reflected {
            self.cancel_action_except(executor, id);
            self.order_cast_off(executor);
            self.set_order(executor, crate::game::UnitOrder::Stand);
        }
        let ends_at = self.tick.saturating_add(ticks);
        if let Some(instance) = self.cast_instance_mut(id) {
            instance.channel = Some(InstanceChannel {
                target,
                ends_at,
                ticked: false,
            });
        }
    }

    /// Carries every channel a cast instance holds one tick on, and forgets the instances
    /// nothing holds any longer.
    pub fn tick_cast_instances(&mut self) {
        let channels: Vec<u32> = self
            .cast_tracking
            .cast_instances
            .iter()
            .filter(|instance| instance.channel.is_some())
            .map(|instance| instance.id)
            .collect();
        for id in channels {
            self.tick_instance_channel(id);
        }
        self.prune_cast_instances();
    }

    fn instance_channel_interrupted(
        &self,
        entity: Entity,
        ability: dotaoss_proto::AbilityId,
    ) -> bool {
        if !self.alive(entity)
            || self.is_out_of_world(entity)
            || self.is_cycloned(entity)
            || self.is_skewering(entity)
        {
            return true;
        }
        let oo_in_duel = self.can_cast_overwhelming_odds_in_duel(entity, ability);
        let mut ctrl = self.action_control(entity);
        ctrl.held = self.channel_held(entity);
        ctrl.silenced = !oo_in_duel && self.channel_silence_blocks(entity, ability);
        if oo_in_duel {
            ctrl.taunted = false;
        }
        if ability_def(ability).is_some_and(|def| def.root_disables()) {
            ctrl.interrupts_movement_ability_channel()
        } else {
            ctrl.interrupts_ability_channel()
        }
    }

    /// One tick of the channel the cast `id` holds: its ability's hooks run it on the executor's
    /// body as they run a channel of its own, and end it when it runs out, when the executor
    /// falls or is held, or when the hook lets go.
    fn tick_instance_channel(&mut self, id: u32) {
        let Some(instance) = self.cast_instance(id) else {
            return;
        };
        let (executor, ability) = (instance.executor, instance.ability);
        let Some(channel) = instance.channel else {
            return;
        };
        let Some(hooks) = crate::game::ability_hooks(ability) else {
            self.close_instance_channel(id);
            return;
        };
        let target = channel.target;
        let interrupted = self.instance_channel_interrupted(executor, ability);
        let end = if interrupted {
            Some(ChannelEnd::Interrupted)
        } else {
            let holds = self
                .run_cast_instance(id, CastMoment::Later, |world| {
                    (hooks.on_during)(world, executor, target)
                })
                .unwrap_or(false);
            if !holds && !channel.ticked {
                // The hero code gave its copy no channel of its own (it runs it unchanneled):
                // nothing to end.
                self.close_instance_channel(id);
                return;
            }
            if let Some(held) = self.cast_instance_mut(id).and_then(|i| i.channel.as_mut()) {
                held.ticked = true;
            }
            if !holds {
                Some(ChannelEnd::Interrupted)
            } else if self.tick >= channel.ends_at {
                Some(ChannelEnd::Completed)
            } else {
                None
            }
        };
        let Some(end) = end else {
            return;
        };
        self.close_instance_channel(id);
        self.run_cast_instance(id, CastMoment::Later, |world| match end {
            ChannelEnd::Interrupted => (hooks.on_cancel)(world, executor, target),
            ChannelEnd::Completed => (hooks.on_complete)(world, executor, target),
        });
    }

    fn close_instance_channel(&mut self, id: u32) {
        if let Some(instance) = self.cast_instance_mut(id) {
            instance.channel = None;
        }
    }

    /// Forgets the cast instances no missile in flight and no channel holds any longer.
    pub fn prune_cast_instances(&mut self) {
        if !self.cast_tracking.executing.is_empty() {
            return;
        }
        let tracking = &self.tracking;
        self.cast_tracking.cast_instances.retain_mut(|instance| {
            instance
                .carriers
                .retain(|&missile| tracking.get(missile).is_some());
            !instance.carriers.is_empty() || instance.channel.is_some()
        });
    }
}

/// When a cast instance runs: as its copy is cast, or later, where it lands or channels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CastMoment {
    Cast,
    Later,
}

#[derive(Clone, Copy)]
enum ChannelEnd {
    Interrupted,
    Completed,
}

/// What an executor's book held before a cast instance lent it its caster's talents and ability:
/// the talents, and the ability's own level (`None`: the book did not hold it).
struct LentBook {
    talents: (
        Option<&'static dotaoss_core::TalentTree>,
        Option<&'static [&'static str; 8]>,
        dotaoss_proto::Talents,
    ),
    level: Option<u8>,
}

/// How many cast instances may run inside one another: a copy's cast, its Soulbind double and
/// what they set off.
const MAX_RUNNING_CASTS: usize = 8;

/// How many cast instances the world holds at once: one per missile or channel in flight.
const MAX_CAST_INSTANCES: usize = 4096;

#[cfg(test)]
mod order_seam_tests {
    use super::*;
    use dotaoss_core::Rank;
    use dotaoss_proto::AbilityId;

    #[test]
    fn cast_instance_tracks_active_reflected_cast_without_leaking_after_exit() {
        let mut world = World::new(&crate::game::systems::kit_calls::STUB_KITS);
        let caster = world.spawn();
        let reflector = world.spawn();

        assert_eq!(world.current_cast_instance(), 0);
        assert!(world.active_cast().is_none());
        assert!(!world.is_reflecting_cast());

        let id = world.open_reflected_cast(caster, reflector, AbilityId::MIST_COIL, 3, 25);
        let seen = world.run_cast_instance(id, CastMoment::Cast, |w| {
            let active = w.active_cast().expect("active cast instance");
            (
                active.id,
                active.role,
                active.level,
                w.is_reflecting_cast(),
                w.is_echo_cast(),
                w.reflect_debuff_amp_pct(),
            )
        });
        assert_eq!(seen, Some((id, CastRole::Reflected, 3, true, true, 25)));
        assert!(world.active_cast().is_none());
        assert!(!world.is_reflecting_cast());
        assert_eq!(Rank::learned(0), None);
        assert_eq!(Rank::learned(3).map(Rank::index), Some(2));
    }
}
