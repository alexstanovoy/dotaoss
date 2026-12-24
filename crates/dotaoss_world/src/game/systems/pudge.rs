//! The rot, the dismember, the meat shield and what the flesh heap keeps.

use dotaoss_core::{
    ModifierKind, Ms, ability_def, dismember_bite_damage, move_towards, per_tick, rules,
};
use dotaoss_proto::{AbilityId, DamageKind, EffectId, Fixed, Inflictor, Target};

use super::cadence::{beats, period_of};
use crate::game::{ContactClock, HitEffect, MAX_CONTACT_SOURCES, Modifier, World};

use super::modifiers::rot_beat;
use crate::engine::Entity;

impl World {
    /// Switches the rot on, or off if it already burns. On, its cloud shows
    /// where its owner stands.
    pub fn toggle_rot(&mut self, caster: Entity, level: usize) -> bool {
        let Some(on_it) = self.modifiers.get(caster) else {
            return false;
        };
        let running = on_it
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

    /// One tick of what a rot laid on `on` at `since`: it burns every [`rules::ROT_TICK_TICKS`]
    /// after, in the cloud and out of it.
    pub(super) fn burn_rotting(
        &mut self,
        on: Entity,
        owner: Option<Entity>,
        level: u8,
        since: u32,
    ) {
        let held_for = self.tick - since;
        let Some(owner) = owner.filter(|_| held_for > 0) else {
            return;
        };
        if beats(held_for, period_of(rules::ROT_TICK_TICKS))
            && self.spell_reaches(AbilityId::ROT, on)
        {
            let beat = rot_beat(level, self.has_scepter(owner));
            let with = Some(Inflictor::Ability(AbilityId::ROT));
            self.push_hit(Some(owner), on, beat, DamageKind::Magical, with);
        }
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
    /// Shard: Telekinesis's throw (7.38+ removed Pudge Shard Dismember ally-swallow).
    pub(crate) fn can_swallow_ally(&self, caster: Entity, ability: AbilityId, on: Entity) -> bool {
        self.shard_throws_ally(caster, ability, on)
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
    /// it mends by as much as the bites take.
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

        if !self.hostile(caster, on)
            || !ability_def(AbilityId::DISMEMBER).is_some_and(|def| self.aimable(caster, def, on))
            || !self.spell_reaches(AbilityId::DISMEMBER, on)
            || (!self.unrestricted_cast_target()
                && !self.within_reach(
                    caster,
                    on,
                    rules::units(
                        self.reach_of(caster, rules::DISMEMBER_RANGE)
                            + rules::CAST_RANGE_MOTION_BUFFER,
                    ),
                ))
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
        let limit = rules::units(rules::DISMEMBER_PULL_LIMIT);
        let pulling = !self.stats.get(on).is_some_and(|s| s.forced_move_immune)
            && !self.push.get(on).is_some_and(|p| p.carries())
            && self
                .pos(caster)
                .zip(self.pos(on))
                .is_some_and(|(me, them)| !them.within(me, limit));
        let held = ModifierKind::Dismembered {
            level: level as u8,
            bites: u8::try_from(bites).expect("a dismember bites a handful of times"),
            channel_ms: u16::try_from(channel.0).expect("a dismember holds for seconds"),
            pulling,
        };
        self.put_modifier(
            on,
            Modifier::new(held, Some(caster), with, Some(channel.ticks())),
        );
        self.dismember_bites(caster, on, (level, bites as u32, channel));
        // A Lotus Orb sends the hold back as it is laid: each bites the other once, and neither
        // can keep its own hold from within the other's.
        if self.in_dismember_of(caster, on) {
            self.cancel_instance_channels_except(on, self.current_cast_instance());
            self.dismember_lets_go(caster, target);
            return Some(crate::game::CooldownAdjust::None);
        }
        if self.current_cast_instance() == 0
            && let Some(at) = self.pos(on)
        {
            self.spawn_mark(AbilityId::DISMEMBER, caster, at, 0);
        }
        Some(crate::game::CooldownAdjust::None)
    }

    /// Whether `holder` has `unit` in a dismember.
    fn in_dismember_of(&self, unit: Entity, holder: Entity) -> bool {
        self.modifiers.get(unit).is_some_and(|mods| {
            mods.active().any(|held| {
                matches!(held.kind, ModifierKind::Dismembered { .. }) && held.source == Some(holder)
            })
        })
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
                transform.step_to(landing.at);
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

    fn set_dismember_pulling(&mut self, caster: Entity, on: Entity, pulling: bool) {
        let mut changed = false;
        if let Some(mods) = self.modifiers.get_mut_untracked(on) {
            for held in mods.iter_mut() {
                if held.source == Some(caster)
                    && let ModifierKind::Dismembered { pulling: flag, .. } = &mut held.kind
                    && *flag != pulling
                {
                    *flag = pulling;
                    changed = true;
                }
            }
        }
        if changed {
            self.modifiers.mark_changed(on);
            self.ensure_stats(on);
        }
    }

    /// Pulls what a dismember holds towards its holder, no nearer than
    /// [`rules::DISMEMBER_PULL_LIMIT`] between their centers.
    fn dismember_pulls(&mut self, caster: Entity, on: Entity) {
        if self.stats.get(on).is_some_and(|s| s.forced_move_immune)
            || self.push.get(on).is_some_and(|p| p.carries())
        {
            self.set_dismember_pulling(caster, on, false);
            return;
        }
        let (Some(me), Some(them)) = (self.pos(caster), self.pos(on)) else {
            self.set_dismember_pulling(caster, on, false);
            return;
        };
        let limit = rules::units(rules::DISMEMBER_PULL_LIMIT);
        if them.within(me, limit) {
            self.set_dismember_pulling(caster, on, false);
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
            transform.step_to(next);
        }
        self.forget_walk(on);
        self.set_dismember_pulling(caster, on, !next.within(me, limit));
    }

    /// Puts a meat shield on its caster for the level's time, blocking what
    /// the caster's talents make of the level's block.
    pub fn cast_meat_shield(&mut self, caster: Entity, level: usize) -> bool {
        let block = ModifierKind::MeatShield {
            amount: self
                .talented(caster, rules::MEAT_SHIELD_BLOCK_VALUE, level)
                .trunc(),
        };
        let ticks = dotaoss_core::ability_rank_value(&rules::MEAT_SHIELD_TICKS, level);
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
        let held = self.in_dismember_of(on, caster);
        // What turns invulnerable (a Glyph makes a creep so) breaks the hold.
        let untouchable = self
            .stats
            .get(on)
            .is_some_and(|stats| stats.invulnerable || stats.glyph);
        if !held
            || untouchable
            || !self.alive(on)
            || (self.current_cast_instance() == 0
                && !self.within_reach(
                    caster,
                    on,
                    rules::units(
                        self.reach_of(caster, rules::DISMEMBER_RANGE)
                            + rules::CAST_RANGE_MOTION_BUFFER,
                    ),
                ))
        {
            return false;
        }
        self.dismember_pulls(caster, on);
        if self.current_cast_instance() == 0
            && let (Some(at), Some(shown)) =
                (self.pos(on), self.mark_of(caster, AbilityId::DISMEMBER))
            && let Some(transform) = self.transform.get_mut(shown)
        {
            transform.step_to(at);
        }
        true
    }

    /// Lets go of what a dismember held: what it put on the mark and on
    /// the one holding it is taken off, and the hold shown on it goes.
    pub fn dismember_lets_go(&mut self, caster: Entity, target: Target) {
        if self.current_cast_instance() == 0
            && let Some(shown) = self.mark_of(caster, AbilityId::DISMEMBER)
        {
            self.take_mark(shown);
        }
        if let Some(on) = self.dismember_mark(target) {
            self.take_modifier(on, ModifierKind::Stunned, Some(caster));
            let any = ModifierKind::Dismembered {
                level: 0,
                bites: 0,
                channel_ms: 0,
                pulling: false,
            };
            self.take_modifier(on, any, Some(caster));
            if let Some(from) = self.pos(on)
                && !self.field_placement_clear(self.landing_body(on), from)
            {
                let landing = self.resolve_landing_for(on, from);
                if let Some(transform) = self.transform.get_mut(on) {
                    transform.step_to(landing.at);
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
            let reach = self.ability_reach(hero, AbilityId::FLESH_HEAP, rules::FLESH_HEAP_RANGE);
            // The fallen is dead by now, so it is its side that is looked at,
            // not whether it could still be fought.
            let enemy = self.team.get(hero).is_some_and(|mine| *mine != theirs);
            if hero == fallen || !self.alive(hero) || !self.keeps_flesh_heap(hero) || !enemy {
                continue;
            }
            let debuffed = self.modifiers.get(fallen).is_some_and(|modifiers| {
                modifiers.iter().any(|held| {
                    held.source == Some(hero)
                        && dotaoss_core::effect_def(held.kind.effect_id())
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
            if let Some(on_it) = self.modifiers.get(hero) {
                let kept = on_it.count_of(ModifierKind::flesh_heap);
                self.modifiers.set_count(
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
