use dotaoss_core::heroes::pudge::data::PUDGE_MEAT_HOOK_V;
use dotaoss_core::{
    Control, ModifierKind, facing_towards, kind_def, move_towards, per_tick, point_ahead,
    point_along, rules,
};
use dotaoss_proto::{AbilityId, DamageKind, EffectId, Fixed, FlightEnd, Inflictor, Target, Vec2};
use dotaoss_sim::engine::Entity;
use dotaoss_sim::game::{CastCx, CastResult, Hook, Modifier, Transform, WENT_OFF, World};

#[dotaoss_derive::kit(HookKit)]
impl World {
    /// Throws a hook in the aimed direction, always to its full reach, and holds its thrower
    /// in its followthrough.
    pub fn cast_hook(&mut self, cast: CastCx) -> CastResult {
        let (caster, level, target) = (cast.caster, cast.level, cast.target);
        let Target::Pos(pos) = target else {
            return None;
        };
        let (Some(&Transform { pos: from, facing }), Some(side)) =
            (self.transform.get(caster), self.team.get(caster).copied())
        else {
            return None;
        };
        // The hook flies as far as its cast reaches, a cast range bonus included (Liquipedia,
        // Meat Hook: cast range bonuses lengthen it).
        let range = dotaoss_core::ability_range(AbilityId::MEAT_HOOK, self.upgrades_of(caster));
        let reach = rules::units(self.reach_of(caster, range));
        let aim = if pos == from {
            point_ahead(from, facing, reach)
        } else {
            point_along(from, pos, reach)
        };
        let with = Some(Inflictor::Ability(AbilityId::MEAT_HOOK));
        for &(kind, ticks) in dotaoss_core::ability_def(AbilityId::MEAT_HOOK)
            .into_iter()
            .flat_map(|def| def.caster_modifiers)
        {
            self.put_modifier(caster, Modifier::new(kind, Some(caster), with, Some(ticks)));
        }
        let hook = self.spawn_placed(from, facing_towards(from, aim), side);
        let links = std::array::from_fn(|_| self.spawn_mark(AbilityId::MEAT_HOOK, caster, from, 0));
        self.hook.insert(
            hook,
            Hook {
                owner: caster,
                from,
                aim,
                speed: Fixed::from_int(rules::HOOK_SPEED),
                reach_left: reach,
                radius: rules::units(rules::HOOK_RADIUS),
                damage: self
                    .talented(caster, rules::HOOK_DAMAGE_VALUE, level)
                    .trunc(),
                mana: self.ability_mana_cost(caster, AbilityId::MEAT_HOOK, level as u8 + 1),
                impact: None,
                caught: None,
                returning: false,
                latch_wait: false,
                links,
            },
        );
        self.tell_flight_launch(hook, caster, None, with, Fixed::from_int(rules::HOOK_SPEED));
        WENT_OFF
    }

    /// Lays a hook's chain out evenly between the thrower and the hook.
    fn lay_chain(&mut self, hook: &Hook, home: Vec2, at: Vec2) {
        let count = rules::HOOK_LINKS as i32 + 1;
        for (index, link) in hook.links.into_iter().enumerate() {
            let along = Fixed::from_ratio(index as i32 + 1, count);
            let spot = home + (at - home) * along;
            if let Some(transform) = self.transform.get_mut(link) {
                transform.step_to(spot);
            }
        }
    }

    /// Runs every hook one tick on.
    ///
    /// A hook whose thrower has fallen is given up where it is, and lets go of
    /// whatever it was dragging.
    pub fn tick_hooks(&mut self) {
        if self.hook.is_empty() {
            return;
        }
        let mut hooks = self.snapshot_component(|w| &w.hook);
        if self.backwards {
            hooks.reverse();
        }
        for entity in hooks.iter().copied() {
            let Some(mut hook) = self.hook.get(entity).copied() else {
                continue;
            };
            let Some(at) = self.pos(entity) else {
                self.let_go(entity);
                continue;
            };
            let home = self.pos(hook.owner).unwrap_or(hook.from);
            let step = per_tick(hook.speed);
            if hook.returning {
                // It comes back to where it was thrown from, wherever its
                // thrower has gone (Dota, 2013-09-23). Hooked units land 50u in
                // front of `hook.from` along the hook vector (Dota 7.42).
                let return_to = if hook.caught.is_some_and(|c| self.hull.contains(c)) {
                    point_along(
                        hook.from,
                        hook.aim,
                        rules::units(rules::HOOK_LANDING_OFFSET),
                    )
                } else {
                    hook.from
                };
                if hook.latch_wait {
                    hook.latch_wait = false;
                    if let Some(caught) = hook.caught
                        && let Some(spot) = self.pos(caught)
                    {
                        self.put_at(entity, spot, return_to);
                        self.lay_chain(&hook, home, spot);
                        self.drag(entity, hook.owner, caught, spot);
                        if spot == return_to {
                            self.let_go(entity);
                            continue;
                        }
                        self.hook.insert(entity, hook);
                        continue;
                    }
                }
                let next = move_towards(at, return_to, step);
                self.put_at(entity, next, return_to);
                self.lay_chain(&hook, home, next);
                if let Some(caught) = hook.caught {
                    self.drag(entity, hook.owner, caught, next);
                }
                if next == return_to {
                    self.let_go(entity);
                    continue;
                }
                self.hook.insert(entity, hook);
                continue;
            }
            // The final tick cannot spend more than the remaining range,
            // including when a tiny aim vector rounds its endpoint outward.
            let flight = step.min(hook.reach_left);
            let next = move_towards(at, hook.aim, flight);
            hook.reach_left -= flight;
            self.put_at(entity, next, hook.aim);
            self.lay_chain(&hook, home, next);
            if let Some(caught) = self.caught_at(entity, hook.owner, next, hook.radius) {
                self.hook_hit(entity, home, &mut hook, caught);
            } else if next == hook.aim || hook.reach_left <= Fixed::ZERO {
                hook.returning = true;
            }
            self.hook.insert(entity, hook);
        }
        self.recycle_entity_snapshot(hooks);
    }

    /// The hook latches: its thrower's followthrough lifts at once (Dota 7.34), its side sees
    /// the spot, and what it caught is executed, or held and hurt.
    fn hook_hit(&mut self, hook_entity: Entity, home: Vec2, hook: &mut Hook, caught: Entity) {
        hook.returning = true;
        hook.impact = Some(caught);
        for &(kind, _) in dotaoss_core::ability_def(AbilityId::MEAT_HOOK)
            .into_iter()
            .flat_map(|def| def.caster_modifiers)
        {
            self.take_modifier(hook.owner, kind, Some(hook.owner));
        }
        // Its side sees where it latched for a while.
        if let (Some(at), Some(side)) = (self.pos(caught), self.team.get(hook.owner).copied()) {
            self.add_fow_viewer(
                side,
                at,
                rules::HOOK_VISION_RADIUS,
                rules::HOOK_VISION_TICKS,
            );
        }
        if self.latch_hook_rune(hook_entity, home, hook, caught) {
            return;
        }
        let enemy = self.team.get(caught) != self.team.get(hook.owner);
        // An illusion is a creep to the hook (Dota 7.34: "Now instantly kills illusions"),
        // whereas creep-heroes (e.g. Spirit Bear, Dominated creeps) are treated as heroes.
        let executed = self.wears_illusion(caught)
            || (!self.is_creep_hero(caught)
                && self
                    .kind
                    .get(caught)
                    .is_some_and(|kind| kind_def(*kind).creep));
        if enemy && executed {
            self.emit_hook_landed(hook_entity, hook.owner);
            // A point-target HP removal is neither damage nor a unit-target
            // cast, so nearby camp mates stay asleep. Sources:
            // https://liquipedia.net/dota2/Pudge
            // https://liquipedia.net/dota2/Neutral_Creeps#Drawing_Aggro
            self.kill_by_hp_removal(hook.owner, caught);
            return;
        }
        hook.caught =
            (!self.stats.get(caught).is_some_and(|s| s.forced_move_immune)).then_some(caught);
        if hook.caught.is_some() {
            self.latch_hook_unit(hook_entity, home, hook, caught);
        }
        self.emit_hook_landed(hook_entity, hook.owner);
        if !enemy {
            return;
        }
        let damage = dotaoss_core::Damage::whole(hook.damage)
            .saturating_add(self.hook_pull_damage(hook, caught))
            .ceil();
        self.push_piercing_spell_hit(
            Some(hook.owner),
            AbilityId::MEAT_HOOK,
            caught,
            damage,
            DamageKind::Pure,
        );
    }

    /// A rune comes home with the hook, and its thrower has the hook's mana back (Valve 2018-08-13).
    fn latch_hook_rune(
        &mut self,
        hook_entity: Entity,
        home: Vec2,
        hook: &mut Hook,
        caught: Entity,
    ) -> bool {
        let Some(rune) = self.rune.get_mut(caught) else {
            return false;
        };
        rune.away = true;
        self.restore_mana_from_ability(
            hook.owner,
            hook.owner,
            AbilityId::MEAT_HOOK,
            Fixed::from_int(hook.mana),
        );
        hook.caught = Some(caught);
        hook.latch_wait = true;
        if let Some(spot) = self.pos(caught) {
            self.put_at(hook_entity, spot, hook.from);
            self.lay_chain(hook, home, spot);
        }
        self.emit_hook_landed(hook_entity, hook.owner);
        true
    }

    /// Hands a caught unit's motion and prior orders over to the returning hook.
    fn latch_hook_unit(
        &mut self,
        hook_entity: Entity,
        home: Vec2,
        hook: &mut Hook,
        caught: Entity,
    ) {
        self.clear_displaced_orders(caught);
        if self.push.get(caught).is_some_and(|push| push.carries()) {
            self.interrupt_marci_motion(caught);
            self.handoff_forced_motion_to_owner(caught);
            self.forget_walk(caught);
        }
        self.remove_modifiers_where(caught, dotaoss_sim::game::RemovalReason::Replaced, |h| {
            matches!(h.kind, dotaoss_core::ModifierKind::Pounce { .. })
        });
        self.crystal_maiden.clone_hops.retain(|h| h.unit != caught);
        hook.latch_wait = true;
        if let Some(spot) = self.pos(caught) {
            self.put_at(hook_entity, spot, hook.from);
            self.lay_chain(hook, home, spot);
        }
        self.apply_hook_stun(hook_entity, hook.owner, caught);
    }

    fn emit_hook_landed(&mut self, hook_entity: Entity, owner: Entity) {
        if let (Some(at), Some(side)) = (self.pos(hook_entity), self.team.get(owner).copied()) {
            self.emit_point_projectile_landed(
                hook_entity,
                Inflictor::Ability(AbilityId::MEAT_HOOK),
                owner,
                at,
                side,
            );
        }
    }

    /// Aghanim's Shard's bonus for the distance the hook flew until it touched what it caught,
    /// never less than its minimum. What the hook cannot move is not pulled, and earns nothing.
    fn hook_pull_damage(&self, hook: &Hook, caught: Entity) -> dotaoss_core::Damage {
        let Some(at) = self.pos(caught).filter(|_| hook.caught == Some(caught)) else {
            return dotaoss_core::Damage::ZERO;
        };
        let data = &PUDGE_MEAT_HOOK_V;
        let level =
            dotaoss_core::Rank::learned(self.carried_level(hook.owner, AbilityId::MEAT_HOOK))
                .map_or(0, dotaoss_core::Rank::index);
        let pct = self.lv_int(hook.owner, &data.distance_to_damage, level);
        if pct <= 0 {
            return dotaoss_core::Damage::ZERO;
        }
        let hull = self.hull.get(caught).map_or(Fixed::ZERO, |h| h.bound);
        let center_dist = Fixed {
            raw: dotaoss_core::isqrt64(at.distance_squared(hook.from)).min(i64::from(i32::MAX))
                as i32,
        };
        let contact_dist = (center_dist - hook.radius - hull).max(Fixed::ZERO);
        let bonus = dotaoss_core::Damage::fixed(contact_dist).percent(pct);
        let min_bonus =
            dotaoss_core::Damage::whole(self.lv_int(hook.owner, &data.min_distance_damage, level));
        bonus.max(min_bonus)
    }

    /// What a hook catches where it now flies.
    ///
    /// The nearest living unit within its radius of the hook, edge counted,
    /// other than the one who threw it. A structure or a ward is never
    /// caught, nor an invulnerable unit, nor a spell-immune courier (Meat
    /// Hook pierces spell immunity, but not a courier's). A rune lying on the
    /// ground is.
    fn caught_at(&self, hook: Entity, owner: Entity, at: Vec2, radius: Fixed) -> Option<Entity> {
        let mut best: Option<(i64, Entity)> = None;
        let mut consider = |other: Entity| {
            if other == hook || other == owner || !self.entities.contains(other) {
                return;
            }
            // A rune lying on the ground is caught as well as a unit.
            let catchable =
                self.rune.get(other).is_some() || (self.alive(other) && self.latches_onto(other));
            if !catchable {
                return;
            }
            let Some(spot) = self.pos(other) else {
                return;
            };
            let hulls = self.hull.get(other).map_or(Fixed::ZERO, |hull| hull.bound);
            if !spot.within(at, radius + hulls) {
                return;
            }
            let far = at.distance_squared(spot);
            if best.is_none_or(|(nearest, best_entity)| (far, other) < (nearest, best_entity)) {
                best = Some((far, other));
            }
        };
        self.for_each_area_candidate(at, radius, &mut consider);
        for (rune, _) in self.rune.iter() {
            consider(rune);
        }
        best.map(|(_, caught)| caught)
    }

    fn latches_onto(&self, unit: Entity) -> bool {
        let Some(&kind) = self.kind.get(unit) else {
            return false;
        };
        // Valve's Pudge notes say Hook passes through ancient units:
        // https://www.dota2.com/datafeed/herodata?language=english&hero_id=14
        // https://liquipedia.net/dota2/Pudge#Meat_Hook
        if kind_def(kind).fixed || self.def.get(unit).is_some_and(|def| def.0.ancient) {
            return false;
        }
        // Nothing invulnerable is latched onto (Dota 7.03), and a Glyph makes
        // a creep so.
        self.spell_can_hit(AbilityId::MEAT_HOOK, unit)
    }

    /// Moves a hook and turns it the way it is going.
    fn put_at(&mut self, hook: Entity, to: Vec2, facing_at: Vec2) {
        if let Some(at) = self.transform.get_mut(hook) {
            at.facing = facing_towards(at.pos, facing_at);
            at.step_to(to);
        }
    }

    /// Drags what a hook caught to where the hook now is. An enemy is held
    /// there, stunned; an ally or a rune only moved, so what an ally channels
    /// goes on (Dota stopped the hook interrupting allied channels in 2011).
    ///
    /// The hold has no timer and stays active until `let_go` releases the caught unit.
    fn apply_hook_stun(&mut self, hook: Entity, owner: Entity, caught: Entity) {
        let side = self.team.get(caught);
        if side.is_some() && side != self.team.get(owner) {
            let with = Some(Inflictor::Ability(AbilityId::MEAT_HOOK));
            self.put_modifier(
                caught,
                Modifier::new(
                    ModifierKind::Control {
                        control: Control::Stun,
                        effect: EffectId::MEAT_HOOK_CAUGHT,
                    },
                    Some(hook),
                    with,
                    None,
                ),
            );
        }
    }

    fn drag(&mut self, hook: Entity, owner: Entity, caught: Entity, to: Vec2) {
        if let Some(at) = self.transform.get_mut(caught) {
            at.step_to(to);
        }
        self.note_forced_step(caught);
        self.apply_hook_stun(hook, owner, caught);
        self.forget_walk(caught);
    }

    /// Takes a hook and its chain out of the world.
    pub fn let_go(&mut self, hook: Entity) {
        if let Some(flown) = self.hook.remove(hook) {
            if let Some(at) = self.pos(hook) {
                let reason = if flown.impact.is_some() {
                    FlightEnd::Impact
                } else {
                    FlightEnd::Expired
                };
                self.tell_flight_end(hook, at, flown.impact, reason);
            }
            if let Some(caught) = flown.caught {
                self.take_modifier(
                    caught,
                    ModifierKind::Control {
                        control: Control::Stun,
                        effect: EffectId::MEAT_HOOK_CAUGHT,
                    },
                    Some(hook),
                );
            }
            if let Some(caught) = flown.caught.filter(|unit| self.hull.contains(*unit))
                && let Some(at) = self.pos(caught)
            {
                let max_from_cast = rules::units(rules::HOOK_LANDING_OFFSET + 65);
                let landing = self.settle_landing_where(caught, at, |spot| {
                    spot.within(flown.from, max_from_cast)
                });
                if let Some(transform) = self.transform.get_mut(caught) {
                    transform.step_to(landing.at);
                }
                self.note_forced_step(caught);
                self.forget_walk(caught);
            }
            for link in flown.links {
                self.take_mark(link);
            }
        }
        self.hook.remove(hook);
        self.discard(hook);
    }
}
