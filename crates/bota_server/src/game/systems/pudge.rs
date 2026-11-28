//! The rot, the dismember, the meat shield and what the flesh heap keeps.

use bota_core::{
    ModifierKind, Ms, ability_def, dismember_bite_damage, move_towards, per_tick, rules,
};
use bota_proto::{AbilityId, DamageKind, EffectId, Fixed, Inflictor, Target};

use crate::game::{ContactClock, HitEffect, MAX_CONTACT_SOURCES, Modifier, World};

use crate::engine::Entity;

impl World {
    /// Switches the rot on, or off if it already burns. On, its cloud shows
    /// where its owner stands.
    pub fn toggle_rot(&mut self, caster: Entity, level: usize) -> bool {
        let Some(on_it) = self.modifiers.get(caster) else {
            return false;
        };
        let running = on_it
            .0
            .iter()
            .any(|held| matches!(held.kind, ModifierKind::Rot { .. }));
        if running {
            self.rot_goes_out(caster);
            return true;
        }
        let Some((since, first_beat)) = self.start_rot_cadence(caster) else {
            return false;
        };
        self.put_modifier(
            caster,
            Modifier::new(
                ModifierKind::Rot {
                    level: level as u8,
                    since,
                },
                Some(caster),
                Some(Inflictor::Ability(AbilityId::ROT)),
                None,
            ),
        );
        if first_beat {
            self.rot(caster, level as u8, since);
        }
        if let Some(at) = self.pos(caster) {
            self.spawn_mark(AbilityId::ROT, caster, at, 0);
        }
        true
    }

    fn start_rot_cadence(&mut self, caster: Entity) -> Option<(u32, bool)> {
        let clocks = &mut self.contacts.get_or_insert_with(caster, Default::default).0;
        if let Some(clock) = clocks.iter_mut().find(|clock| is_rot_clock(clock, caster)) {
            let cooling = clock.until != u32::MAX && clock.until > self.tick;
            let since = if cooling {
                clock.until - rules::ROT_TICK_TICKS
            } else {
                self.tick
            };
            clock.until = u32::MAX;
            return Some((since, !cooling));
        }
        if clocks.len() >= MAX_CONTACT_SOURCES {
            return None;
        }
        clocks.push(ContactClock {
            source: caster,
            ability: AbilityId::ROT,
            effect: EffectId::ROT,
            until: u32::MAX,
        });
        Some((self.tick, true))
    }

    /// Puts an entity's rot out, and the cloud shown for it goes with it.
    pub fn rot_goes_out(&mut self, owner: Entity) {
        let since = self.modifiers.get(owner).and_then(|mods| {
            mods.active().find_map(|held| match held.kind {
                ModifierKind::Rot { since, .. } => Some(since),
                _ => None,
            })
        });
        if let Some(since) = since
            && let Some(clocks) = self.contacts.get_mut(owner)
            && let Some(clock) = clocks.0.iter_mut().find(|clock| is_rot_clock(clock, owner))
        {
            let interval = rules::ROT_TICK_TICKS;
            let last_beat = self.tick - (self.tick - since) % interval;
            clock.until = last_beat.saturating_add(interval);
        }
        self.remove_modifiers_where(owner, crate::game::RemovalReason::Replaced, |held| {
            matches!(held.kind, ModifierKind::Rot { .. })
        });
        if let Some(shown) = self.mark_of(owner, AbilityId::ROT) {
            self.take_mark(shown);
        }
    }

    /// Single source of truth for whether `caster` may aim `ability` at an ally through Aghanim's
    /// Shard: Dismember's swallow, or Telekinesis's throw.
    pub(crate) fn can_swallow_ally(&self, caster: Entity, ability: AbilityId, on: Entity) -> bool {
        if self.shard_throws_ally(caster, ability, on) {
            return true;
        }
        let allied = self.team.get(caster).is_some() && self.team.get(caster) == self.team.get(on);
        let Some(kind) = self.kind.get(on).copied() else {
            return false;
        };
        if self.in_duel(on)
            || self.is_out_of_world(on)
            || self.is_swallowed(on)
            || self.is_infesting(on)
            || self.is_cart_passenger(on)
        {
            return false;
        }
        bota_core::shard_ally_dismember(
            ability,
            self.has_shard(caster),
            bota_core::AllySwallowTarget {
                allied,
                self_target: caster == on,
                kind,
                alive: self.alive(on),
                illusion: !self.is_non_illusion_hero(on),
                invulnerable: self.stats.get(on).is_some_and(|s| s.invulnerable),
            },
        )
    }

    /// Whether `unit` is currently swallowed inside Pudge.
    pub(crate) fn is_swallowed(&self, unit: Entity) -> bool {
        self.modifiers.get(unit).is_some_and(|mods| {
            mods.active()
                .any(|held| matches!(held.kind, ModifierKind::Swallowed { .. }))
        })
    }

    /// Takes hold of one unit within reach: it stands stunned, bitten as it
    /// is taken and at every beat of the channel after, and the one holding
    /// it mends by as much as the bites take. With Aghanim's Shard, targeting
    /// an allied real hero swallows them into Pudge instead (halving cooldown).
    pub(crate) fn dismember_takes_hold(
        &mut self,
        caster: Entity,
        target: Target,
    ) -> Option<crate::game::CooldownAdjust> {
        let on = self.dismember_mark(target)?;
        let level = usize::from(self.carried_level(caster, AbilityId::DISMEMBER).max(1) - 1);
        let with = Some(Inflictor::Ability(AbilityId::DISMEMBER));
        let channel = self
            .talented(caster, rules::DISMEMBER_CHANNEL_VALUE, level)
            .secs();

        if self.can_swallow_ally(caster, AbilityId::DISMEMBER, on) {
            if !self.within_reach(
                caster,
                on,
                rules::units(
                    self.reach_of(caster, rules::DISMEMBER_SHARD_ALLY_RANGE)
                        + rules::CAST_RANGE_MOTION_BUFFER,
                ),
            ) {
                return None;
            }
            // At most one swallowed ally per Pudge and no nested Pudge-in-Pudge.
            self.eject_allies_of(caster);
            self.eject_allies_of(on);
            // Clear active actions, projectiles, targets, orders, queues, pushes, hooks, and toggles.
            self.disjoint(on);
            self.cancel_action(on);
            if let Some(action) = self.action.get_mut(on) {
                action.state = crate::game::ActionState::Ready;
            }
            self.target.remove(on);
            if let Some(errand) = self.errand.get_mut(on) {
                *errand = crate::game::Errand::None;
            }
            if let Some(orders) = self.orders.get_mut(on) {
                orders.pending = None;
                orders.immediate = None;
                orders.current = if self.seats.iter().any(|s| s.created && s.unit == Some(on)) {
                    crate::game::UnitOrder::Stand
                } else {
                    crate::game::UnitOrder::Idle
                };
            }
            self.queue.remove(on);
            self.waiting.remove(on);
            self.handling.remove(on);
            self.handoff_forced_motion_to_owner(on);
            self.rot_goes_out(on);
            for hook_entity in self.entities.iter().collect::<Vec<_>>() {
                if let Some(hook) = self.hook.get_mut(hook_entity)
                    && hook.caught == Some(on)
                {
                    hook.caught = None;
                }
            }
            let lock_ticks = u16::try_from(rules::DISMEMBER_SHARD_LOCK_TICKS).unwrap_or(u16::MAX);
            // Untimed: holds indefinitely until the ally exits after lockout or Pudge dies/resets.
            self.put_modifier(
                on,
                Modifier::new(
                    ModifierKind::Swallowed { lock_ticks },
                    Some(caster),
                    with,
                    None,
                ),
            );
            if let Some(pudge_pos) = self.pos(caster)
                && let Some(transform) = self.transform.get_mut(on)
            {
                transform.pos = pudge_pos;
            }
            self.forget_walk(on);
            self.ensure_stats(on);
            return Some(crate::game::CooldownAdjust::Halve);
        }

        if !self.hostile(caster, on)
            || !ability_def(AbilityId::DISMEMBER).is_some_and(|def| self.aimable(caster, def, on))
            || !self.spell_reaches(AbilityId::DISMEMBER, on)
            || !self.within_reach(
                caster,
                on,
                rules::units(
                    self.reach_of(caster, rules::DISMEMBER_RANGE) + rules::CAST_RANGE_MOTION_BUFFER,
                ),
            )
        {
            return None;
        }
        self.put_modifier(
            on,
            Modifier::new(
                ModifierKind::Stunned,
                Some(caster),
                with,
                Some(channel.ticks()),
            ),
        );
        let bites = self
            .talented(caster, rules::DISMEMBER_BITES_VALUE, level)
            .trunc();
        let held = ModifierKind::Dismembered {
            level: level as u8,
            bites: u8::try_from(bites).expect("a dismember bites a handful of times"),
            channel_ms: u16::try_from(channel.0).expect("a dismember holds for seconds"),
        };
        self.put_modifier(
            on,
            Modifier::new(held, Some(caster), with, Some(channel.ticks())),
        );
        self.dismember_bites(caster, on, (level, bites as u32, channel));
        if let Some(at) = self.pos(on) {
            self.spawn_mark(AbilityId::DISMEMBER, caster, at, 0);
        }
        Some(crate::game::CooldownAdjust::None)
    }

    /// Whether a unit is currently swallowed by Pudge and has passed its order lockout.
    pub(crate) fn swallowed_can_exit(&self, unit: Entity) -> bool {
        self.modifiers.get(unit).is_some_and(|mods| {
            mods.active()
                .any(|held| matches!(held.kind, ModifierKind::Swallowed { lock_ticks: 0 }))
        })
    }

    /// Ejects any allied heroes currently swallowed by `caster`.
    pub(crate) fn eject_allies_of(&mut self, caster: Entity) {
        let swallowed: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&e| {
                self.modifiers.get(e).is_some_and(|mods| {
                    mods.active().any(|held| {
                        matches!(held.kind, ModifierKind::Swallowed { .. })
                            && held.source == Some(caster)
                    })
                })
            })
            .collect();
        for ally in swallowed {
            self.eject_swallowed(ally);
        }
    }

    /// Ejects a swallowed allied hero cleanly to valid ground without getting stuck.
    pub(crate) fn eject_swallowed(&mut self, unit: Entity) {
        let carrier = self.modifiers.get(unit).and_then(|mods| {
            mods.active().find_map(|held| {
                matches!(held.kind, ModifierKind::Swallowed { .. })
                    .then_some(held.source)
                    .flatten()
            })
        });
        let origin = carrier
            .and_then(|pudge| self.pos(pudge))
            .or_else(|| self.pos(unit));
        self.remove_modifiers_where(unit, crate::game::RemovalReason::Removed, |held| {
            matches!(held.kind, ModifierKind::Swallowed { .. })
        });
        if let Some(from) = origin {
            let landing = self.resolve_landing_for(unit, from);
            if let Some(transform) = self.transform.get_mut(unit) {
                transform.pos = landing.at;
            }
            self.forget_walk(unit);
        }
        self.ensure_stats(unit);
    }

    /// One bite of a dismember of `level` (from zero) that bites `bites`
    /// times over `channel`: magic damage by the holder's strength, which heals
    /// the holder by the bite's full damage. Its numbers are the holder's,
    /// talents and all.
    pub fn dismember_bites(&mut self, caster: Entity, on: Entity, held: (usize, u32, Ms)) {
        let (level, bites, channel) = held;
        let strength = self
            .stats
            .get(caster)
            .map_or(Fixed::ZERO, |stats| stats.attributes.strength);
        let per_second = self.talented(caster, rules::DISMEMBER_DAMAGE_VALUE, level);
        let factor = self.talented(caster, rules::DISMEMBER_STRENGTH_VALUE, level);
        let amount = dismember_bite_damage(per_second, factor, strength, channel, bites);
        self.push_hit_with_effect(
            Some(caster),
            on,
            amount,
            DamageKind::Magical,
            HitEffect::Dismember,
            Some(Inflictor::Ability(AbilityId::DISMEMBER)),
        );
    }

    /// Pulls what a dismember holds towards its holder, no nearer than
    /// [`rules::DISMEMBER_PULL_LIMIT`] between their centers.
    fn dismember_pulls(&mut self, caster: Entity, on: Entity) {
        if self.stats.get(on).is_some_and(|s| s.forced_move_immune)
            || self.push.get(on).is_some_and(|p| p.carries())
        {
            return;
        }
        let (Some(me), Some(them)) = (self.pos(caster), self.pos(on)) else {
            return;
        };
        let limit = rules::units(rules::DISMEMBER_PULL_LIMIT);
        if them.within(me, limit) {
            return;
        }
        let mut next = move_towards(
            them,
            me,
            per_tick(rules::units(rules::DISMEMBER_PULL_SPEED)),
        );
        if next.within(me, limit) {
            next = move_towards(me, them, limit);
        }
        if let Some(transform) = self.transform.get_mut(on) {
            transform.pos = next;
        }
        self.forget_walk(on);
    }

    /// Puts a meat shield on its caster for the level's time, blocking what
    /// the caster's talents make of the level's block.
    pub fn cast_meat_shield(&mut self, caster: Entity, level: usize) -> bool {
        let block = ModifierKind::MeatShield {
            amount: self
                .talented(caster, rules::MEAT_SHIELD_BLOCK_VALUE, level)
                .trunc(),
        };
        let ticks = rules::MEAT_SHIELD_TICKS[level];
        let with = Some(Inflictor::Ability(AbilityId::MEAT_SHIELD));
        self.put_modifier(
            caster,
            Modifier::new(block, Some(caster), with, Some(ticks)),
        );
        true
    }

    /// Whether a dismember still has something to hold: its mark stands, is
    /// within reach, still wears this dismember's hold and has not turned
    /// invulnerable (a Glyph makes a creep so). The hold shown on it follows
    /// it.
    pub fn dismember_holds(&mut self, caster: Entity, target: Target) -> bool {
        let Some(on) = self.dismember_mark(target) else {
            return false;
        };
        let held = self.modifiers.get(on).is_some_and(|mods| {
            mods.active().any(|m| {
                matches!(m.kind, ModifierKind::Dismembered { .. }) && m.source == Some(caster)
            })
        });
        // What turns invulnerable (a Glyph makes a creep so) breaks the hold.
        let untouchable = self
            .stats
            .get(on)
            .is_some_and(|stats| stats.invulnerable || stats.glyph);
        if !held
            || untouchable
            || !self.alive(on)
            || !self.within_reach(
                caster,
                on,
                rules::units(
                    self.reach_of(caster, rules::DISMEMBER_RANGE) + rules::CAST_RANGE_MOTION_BUFFER,
                ),
            )
        {
            return false;
        }
        self.dismember_pulls(caster, on);
        if let (Some(at), Some(shown)) = (self.pos(on), self.mark_of(caster, AbilityId::DISMEMBER))
            && let Some(transform) = self.transform.get_mut(shown)
        {
            transform.pos = at;
        }
        true
    }

    /// Lets go of what a dismember held: what it put on the mark and on
    /// the one holding it is taken off, and the hold shown on it goes.
    pub fn dismember_lets_go(&mut self, caster: Entity, target: Target) {
        if let Some(shown) = self.mark_of(caster, AbilityId::DISMEMBER) {
            self.take_mark(shown);
        }
        if let Some(on) = self.dismember_mark(target) {
            self.take_modifier(on, ModifierKind::Stunned, Some(caster));
            let any = ModifierKind::Dismembered {
                level: 0,
                bites: 0,
                channel_ms: 0,
            };
            self.take_modifier(on, any, Some(caster));
            if let Some(from) = self.pos(on)
                && !self.field_placement_clear(self.landing_body(on), from)
            {
                let landing = self.resolve_landing_for(on, from);
                if let Some(transform) = self.transform.get_mut(on) {
                    transform.pos = landing.at;
                }
                self.forget_walk(on);
            }
        }
    }

    /// The unit a dismember is aimed at, while it is one.
    fn dismember_mark(&self, target: Target) -> Option<Entity> {
        let Target::Unit(target) = target else {
            return None;
        };
        self.of_wire(target)
    }

    /// Whether an entity is a hero whose innate is the flesh heap.
    fn keeps_flesh_heap(&self, entity: Entity) -> bool {
        self.has_ability_or_innate(entity, AbilityId::FLESH_HEAP)
            || (self.wears_illusion(entity)
                && self.hero_innate(entity) == Some(AbilityId::FLESH_HEAP))
    }

    /// Feeds the flesh heap of every hero standing near an enemy hero's
    /// death, whoever brought it down. Nothing else that falls feeds one.
    /// Flesh Heap also follows credited kills and active harmful debuffs outside
    /// its death radius (Liquipedia, Pudge / Flesh Heap). Necromastery does not.
    pub(crate) fn feed_flesh_heaps(
        &mut self,
        fall: &crate::game::FallenBody,
        credited: Option<Entity>,
    ) {
        if !self.is_primary_hero(fall.root) {
            return;
        }
        let fallen = fall.body;
        let (Some(at), Some(theirs)) = (self.pos(fallen), self.team.get(fallen).copied()) else {
            return;
        };
        for hero in self.entities.iter() {
            // The heap gathers within its own hero's range, which its AoE bonus widens.
            let reach = self.widened_of(hero, rules::FLESH_HEAP_RANGE);
            // The fallen is dead by now, so it is its side that is looked at,
            // not whether it could still be fought.
            let enemy = self.team.get(hero).is_some_and(|mine| *mine != theirs);
            if hero == fallen || !self.alive(hero) || !self.keeps_flesh_heap(hero) || !enemy {
                continue;
            }
            let debuffed = self.modifiers.get(fallen).is_some_and(|modifiers| {
                modifiers.0.iter().any(|held| {
                    held.source == Some(hero)
                        && bota_core::effect_def(held.kind.effect_id())
                            .is_some_and(|def| def.harmful)
                        && !crate::game::disabled_in(&self.modifiers, held)
                })
            });
            if credited != Some(hero)
                && !debuffed
                && !self.pos(hero).is_some_and(|pos| pos.within(at, reach))
            {
                continue;
            }
            if let Some(on_it) = self.modifiers.get_mut(hero) {
                let kept = on_it.count_of(ModifierKind::flesh_heap);
                on_it.set_count(
                    ModifierKind::flesh_heap,
                    kept.saturating_add(1),
                    (hero, AbilityId::FLESH_HEAP),
                );
            }
        }
    }
}

fn is_rot_clock(clock: &ContactClock, owner: Entity) -> bool {
    clock.source == owner && clock.ability == AbilityId::ROT && clock.effect == EffectId::ROT
}
