//! Area recovery and modifier grants, using the ordinary item and aura paths.

use dotaoss_core::{AreaSupport, ItemDef, ModifierKind, cooldown_after, effect_def, rules};
use dotaoss_proto::{Inflictor, ItemId};

use super::item_runtime::ItemProjectile;
use crate::game::{AreaQuery, Dispel, DispelPower, Entity, Modifier, World};

impl World {
    pub fn support_allies(
        &mut self,
        user: Entity,
        item: ItemId,
        def: &ItemDef,
        support: AreaSupport,
    ) -> bool {
        let (Some(at), Some(side)) = (self.pos(user), self.team.get(user).copied()) else {
            return false;
        };
        if support.dispel_self {
            self.dispel(user, Dispel::Debuffs, DispelPower::Basic);
            self.ensure_stats(user);
        }
        let reach = if support.widens_radius {
            self.item_reach(user, support.radius)
        } else {
            rules::units(support.radius)
        };
        let rate = self
            .stats
            .get(user)
            .map_or(rules::NOMINAL_BP, |stats| stats.cooldown_rate_bp);
        let interval = cooldown_after(def.cooldown, rate).saturating_sub(support.lockout_margin);
        // A bearer-only use (Black King Bar, Blade Mail) has its user alone to visit; an area
        // one the bodies near it, in slot order as the entity walk had them.
        let targets = if support.reaches == dotaoss_core::Reach::Bearer {
            self.area_targets_from([user])
        } else {
            self.bodies_within(at, reach)
        };
        for target in targets {
            if !self.support_reaches(
                user,
                target,
                support.reaches,
                support.affects_invulnerable,
                (at, reach),
                side,
            ) {
                continue;
            }
            let locked = self.support_locked(target, def, support);
            if locked && support.lockout_scope == dotaoss_core::SupportLockout::All {
                continue;
            }
            self.support_one(user, target, (item, def), support, locked, interval);
        }
        true
    }

    fn support_reaches(
        &self,
        user: Entity,
        target: Entity,
        reaches: dotaoss_core::Reach,
        affects_invulnerable: bool,
        (at, radius): (dotaoss_proto::Vec2, dotaoss_proto::Fixed),
        side: dotaoss_proto::Team,
    ) -> bool {
        !(reaches == dotaoss_core::Reach::Bearer && target != user)
            && self.team.get(target).copied() == Some(side)
            && self.alive(target)
            && self.reach_takes(reaches, target)
            && (reaches == dotaoss_core::Reach::Bearer
                || self.stats.get(target).is_some_and(|stats| {
                    !stats.out_of_world && (affects_invulnerable || !stats.invulnerable)
                }))
            && self.reaches_hull(at, target, radius)
    }

    fn support_one(
        &mut self,
        user: Entity,
        target: Entity,
        (item, def): (ItemId, &ItemDef),
        support: AreaSupport,
        locked: bool,
        interval: u32,
    ) {
        let with = Inflictor::Item(item);
        self.restore_pools(
            user,
            target,
            (if locked { 0 } else { support.health }, support.mana),
            Some(with),
        );
        let grants = if target == user && !support.self_grants.is_empty() {
            support.self_grants
        } else {
            support.grants
        };
        self.grant_item_templates(user, target, (item, def), grants);
        if !locked && let Some(index) = support.lockout {
            let template = def.modifiers[usize::from(index)];
            self.put_modifier(
                target,
                Modifier::new(
                    template.kind(item, index, self.tick, false),
                    Some(user),
                    Some(with),
                    Some(interval),
                ),
            );
        }
        self.ensure_stats(target);
    }

    /// How long a granted template lasts: by its user's count of uses for tiered durations
    /// (a Tempest Double and a Nothl Projection soul go on from their hero's count on one of their
    /// own, a Spirit Bear has its own, a hero its seat's), lengthened by artifact potency where its
    /// mark says so.
    fn granted_ticks(&mut self, user: Entity, template: dotaoss_core::ItemModifier) -> u32 {
        if !template.duration_tiers.is_empty() {
            let uses = match self.hero_body_role.get_mut(user) {
                Some(crate::game::HeroBodyRole::TempestDouble { bkb_uses, .. }) => {
                    let uses = *bkb_uses;
                    *bkb_uses = uses.saturating_add(1);
                    uses
                }
                Some(crate::game::HeroBodyRole::SpiritBear { main, .. }) => self
                    .lone_druid
                    .bears
                    .iter_mut()
                    .find(|slot| slot.druid == *main)
                    .map_or(0, |slot| {
                        let uses = slot.bkb_uses;
                        slot.bkb_uses = uses.saturating_add(1);
                        uses
                    }),
                _ => self.seat_of(user).map_or(0, |seat_idx| {
                    let uses = self.seats[seat_idx].bkb_uses;
                    self.seats[seat_idx].bkb_uses = uses.saturating_add(1);
                    uses
                }),
            };
            let tier = usize::from(uses).min(template.duration_tiers.len() - 1);
            template.duration_tiers[tier]
        } else if template.potent_ticks {
            template.ticks * self.neutral_potency_mult(user).max(0) as u32 / 100
        } else {
            template.ticks
        }
    }

    /// Lays one of an item's modifier templates on `target`, as a use by `user`; one that steals
    /// movement starts stealing when it is new.
    pub fn grant_modifier(
        &mut self,
        user: Entity,
        target: Entity,
        (item, def): (ItemId, &ItemDef),
        index: u8,
    ) {
        let with = Inflictor::Item(item);
        let template = def.modifiers[usize::from(index)];
        let ticks = self.granted_ticks(user, template);
        if let Some(movespeed) = template.hex_movespeed {
            self.apply_hex(user, target, with, template.effect, movespeed, ticks);
            return;
        }
        let per_source = effect_def(template.effect).is_some_and(|effect| effect.is_per_source());
        let matches_grant = |held: &Modifier| {
            matches!(
                held.kind,
                ModifierKind::ItemBuff {
                    item: held_item,
                    index: held_index,
                    ..
                } if held_item == item && held_index == index
            ) && (!per_source || held.source == Some(user))
        };
        let fresh = !self
            .modifiers
            .get(target)
            .is_some_and(|on_it| on_it.active().any(matches_grant));
        let mut kind = template.kind(item, index, self.tick, false);
        if template.continuous_dispel
            && !self.blocks_instant_effect(target, template.pierces_immunity)
        {
            self.dispel(target, Dispel::Buffs, DispelPower::Basic);
        }
        let mut mana_room = None;
        if template.temp_mana > 0
            && let ModifierKind::ItemBuff { ref mut amount, .. } = kind
        {
            // An item swapped in this very tick may have changed the maximum the mana comes to.
            self.ensure_stats(target);
            let restored = self.restore_mana_via(
                target,
                dotaoss_proto::Fixed::from_int(template.temp_mana),
                super::restoration::ManaRestore::Temporary,
            );
            *amount = restored.to_int();
            self.tell_healed((user, with), target, 0, *amount);
            mana_room = self.room_for_temporary_mana(target, restored);
        }
        let modifier = Modifier::new(kind, Some(user), Some(with), Some(ticks));
        if template.movement_steal.is_none() && def.curio_scaled("heal_reduce") {
            self.put_stat_modifier(
                target,
                modifier.with_cached_radius(Some(self.neutral_potency_mult(user))),
            );
        } else if let Some(room) = mana_room {
            let extra = crate::game::ModifierExtra {
                runtime: Some(crate::game::ModifierRuntime::ManaRoom(room)),
                ..Default::default()
            };
            self.put_modifier(target, modifier.with_extra(extra));
        } else {
            self.put_modifier(target, modifier);
        }
        if fresh
            && let Some(steal) = template.movement_steal
            && let Some(radius) = self
                .modifiers
                .get(target)
                .and_then(|on_it| on_it.active().find(|held| matches_grant(held)))
                .and_then(|held| self.modifiers.cached_radius(held))
        {
            self.steal_movement(target, item, steal, radius);
        }
    }

    fn grant_item_templates(
        &mut self,
        user: Entity,
        target: Entity,
        item: (ItemId, &ItemDef),
        grants: &[u8],
    ) {
        for &index in grants {
            self.grant_modifier(user, target, item, index);
        }
    }

    /// Reusable unit-targeted item active (`UseSpec::TargetEffect`): instant or homing projectile.
    pub fn use_target_effect(
        &mut self,
        user: Entity,
        item: ItemId,
        def: &ItemDef,
        spec: dotaoss_core::TargetEffectSpec,
        target: dotaoss_proto::Target,
    ) -> bool {
        let Some(on) = self.item_live_target(target) else {
            return false;
        };
        let (Some(side), Some(target_side), Some(kind)) = (
            self.team.get(user).copied(),
            self.team.get(on).copied(),
            self.kind.get(on).copied(),
        ) else {
            return false;
        };
        let ally = side == target_side;
        let team_ok = match spec.team {
            dotaoss_core::ItemTargetTeam::Enemy => !ally,
            dotaoss_core::ItemTargetTeam::Ally => ally,
            dotaoss_core::ItemTargetTeam::Both => true,
        };
        if !team_ok || (!self.unrestricted_cast_target() && !self.can_see_of(user, on)) {
            return false;
        }
        if dotaoss_core::kind_def(kind).structure
            || matches!(
                kind,
                dotaoss_proto::UnitKind::Ward | dotaoss_proto::UnitKind::Courier
            )
        {
            return false;
        }
        if self.is_spell_blocked(on, spec.pierces_immunity || ally) {
            return false;
        }
        let reach =
            rules::units(self.reach_of(user, def.cast_range) + rules::CAST_RANGE_MOTION_BUFFER);
        if !self.unrestricted_cast_target() && !self.within_reach(user, on, reach) {
            return false;
        }
        if let Some(missile) = spec.missile {
            return self.pos(user).is_some_and(|from| {
                self.launch_item_projectile(
                    user,
                    item,
                    on,
                    (from, side),
                    ItemProjectile {
                        speed: missile.speed,
                        disjointable: missile.disjointable,
                        blockable: !ally,
                        reflected: self.is_reflecting_cast(),
                    },
                )
            });
        }
        if !ally && self.check_item_spell_shield(user, on, item) {
            return true;
        }
        self.apply_target_effect(user, on, item, def, spec, ally);
        // A reflected or copied effect carries no player order.
        if spec.attack_after_use && !ally && !self.unrestricted_cast_target() {
            self.resume_item_attack(user, on);
        }
        true
    }

    /// Reusable area-of-effect item active (`UseSpec::AreaEffect`): self-centered or point-targeted.
    /// The copy a Lotus Orb sends back goes off around the hero it answers, wherever he stands.
    pub fn use_area_effect(
        &mut self,
        user: Entity,
        item: ItemId,
        def: &ItemDef,
        spec: dotaoss_core::AreaEffectSpec,
        target: dotaoss_proto::Target,
    ) -> bool {
        let (Some(user_pos), Some(side)) = (self.pos(user), self.team.get(user).copied()) else {
            return false;
        };
        let center = match target {
            dotaoss_proto::Target::Pos(at) => {
                let reach = rules::units(self.reach_of(user, def.cast_range));
                if !user_pos.within(at, reach) {
                    return false;
                }
                at
            }
            dotaoss_proto::Target::Unit(id) => {
                let answered = self.of_wire(id).and_then(|unit| self.pos(unit));
                answered.unwrap_or(user_pos)
            }
            _ => user_pos,
        };
        let mut query = AreaQuery::enemies(
            side,
            center,
            self.item_reach(user, spec.radius),
            spec.pierces_immunity.into(),
        );
        if spec.include_invulnerable {
            query = query.including_invulnerable();
        }
        for enemy in self.area_targets(query) {
            if let Some(missile) = spec.missile {
                self.launch_item_projectile(
                    user,
                    item,
                    enemy,
                    (user_pos, side),
                    ItemProjectile {
                        speed: missile.speed,
                        disjointable: missile.disjointable,
                        blockable: true,
                        reflected: self.is_reflecting_cast(),
                    },
                );
            } else {
                self.grant_item_templates(user, enemy, (item, def), spec.enemy_grants);
                self.ensure_stats(enemy);
            }
        }
        true
    }

    /// Resolves a homing [`crate::game::TrackingPayload::ItemEffect`] projectile on impact.
    pub fn item_effect_impact(&mut self, missile: Entity, proj: crate::game::TrackingProjectile) {
        let crate::game::TrackingPayload::ItemEffect {
            item,
            source_team,
            blockable,
            reflected,
        } = proj.payload
        else {
            return;
        };
        let Some(def) = dotaoss_core::item_def(item) else {
            return;
        };
        let target = proj.target;
        if !self.alive(target) {
            return;
        }
        let ally = self.team.get(target).copied() == Some(source_team);
        let at = self.pos(target).unwrap_or(proj.last_pos);
        self.emit_projectile_landed(missile, &proj, at);
        if blockable && !ally {
            let blocked = if reflected {
                // Reflected projectiles never trigger Lotus Orb again, preventing infinite ping-pong,
                // but Linken's Sphere may still block them.
                self.try_spell_block(target, source_team)
            } else {
                self.check_item_spell_shield(proj.owner, target, item)
            };
            if blocked {
                return;
            }
        }
        match def.effect {
            dotaoss_core::UseSpec::ForcePush(kind @ dotaoss_core::ForceKind::Harpoon { .. })
                if !ally && self.alive(proj.owner) && !self.is_spell_blocked(target, false) =>
            {
                self.apply_force_push(proj.owner, item, target, kind, true);
            }
            dotaoss_core::UseSpec::TargetEffect(spec) => {
                let dispels_cyclone = !ally
                    && spec.enemy_grants.iter().any(|&i| {
                        def.modifiers
                            .get(usize::from(i))
                            .is_some_and(|m| m.continuous_dispel)
                    });
                if self.is_spell_blocked_ext(target, spec.pierces_immunity || ally, dispels_cyclone)
                {
                    return;
                }
                self.apply_target_effect(proj.owner, target, item, def, spec, ally);
            }
            dotaoss_core::UseSpec::AreaEffect(spec) => {
                if self.is_spell_blocked(target, spec.pierces_immunity) {
                    return;
                }
                self.grant_item_templates(proj.owner, target, (item, def), spec.enemy_grants);
                self.ensure_stats(target);
            }
            effect
                if !ally
                    && (matches!(effect, dotaoss_core::UseSpec::NeutralActive(_))
                        || item == super::item_runtime::neutral::RATTLECAGE) =>
            {
                self.land_neutral_missile(proj.owner, target, item);
            }
            _ => {}
        }
    }

    fn apply_target_effect(
        &mut self,
        user: Entity,
        target: Entity,
        item: ItemId,
        def: &ItemDef,
        spec: dotaoss_core::TargetEffectSpec,
        ally: bool,
    ) {
        let grants = if ally {
            if target == user && !spec.self_grants.is_empty() {
                spec.self_grants
            } else {
                spec.ally_grants
            }
        } else {
            spec.enemy_grants
        };
        self.grant_item_templates(user, target, (item, def), grants);
        self.ensure_stats(target);
        if !ally
            && let Some(dmg) = spec.enemy_damage
            && self.alive(target)
        {
            // Build 6997: the caster's attributes scale the blast; the target's do not.
            let caster_attributes = self.stats.get(user).map_or(0, |st| {
                let a = st.attributes;
                (a.strength + a.agility + a.intelligence).to_int()
            });
            let stat_bonus =
                (i64::from(caster_attributes) * i64::from(dmg.caster_attributes_pct) / 100) as i32;
            let total = dmg.base.saturating_add(stat_bonus).max(0);
            if total > 0 {
                self.hits.push_back(crate::game::Hit::spell_damage(
                    Some(user),
                    dotaoss_core::Credit::Item(item),
                    target,
                    total,
                    dmg.kind,
                ));
            }
        }
    }

    pub fn steal_movement(
        &mut self,
        user: Entity,
        item: ItemId,
        steal: dotaoss_core::MovementSteal,
        radius: i32,
    ) {
        let (Some(at), Some(side), Some(def)) = (
            self.pos(user),
            self.team.get(user).copied(),
            dotaoss_core::item_def(item),
        ) else {
            return;
        };
        let radius = rules::units(radius);
        let enemies: Vec<_> = self
            .entities
            .iter()
            .filter(|&target| {
                self.alive(target)
                    && self.is_hero_or_creep_hero(target)
                    && self.team.get(target).copied() != Some(side)
                    && self
                        .stats
                        .get(target)
                        .is_some_and(|stats| !stats.invulnerable && !stats.spell_immune)
                    && self.pos(target).is_some_and(|pos| pos.within(at, radius))
            })
            .collect();
        for target in enemies.iter().copied() {
            self.stack_item_buff(user, target, item, steal.debuff, 1, def);
        }
        if !enemies.is_empty() {
            self.stack_item_buff(user, user, item, steal.buff, enemies.len() as i32, def);
        }
    }

    fn stack_item_buff(
        &mut self,
        user: Entity,
        target: Entity,
        item: ItemId,
        index: u8,
        more: i32,
        def: &ItemDef,
    ) {
        let template = def.modifiers[usize::from(index)];
        let per_source = effect_def(template.effect).is_some_and(|effect| effect.is_per_source());
        let previous = self
            .modifiers
            .get(target)
            .and_then(|on_it| {
                on_it.active().find(|held| {
                    matches!(
                        held.kind,
                        ModifierKind::ItemBuff {
                            item: held_item,
                            index: held_index,
                            ..
                        } if held_item == item && held_index == index
                    ) && (!per_source || held.source == Some(user))
                })
            })
            .copied();
        let mut fresh = match previous {
            Some(held) => self.modifiers.input_from(held),
            None => Modifier::new(
                template.kind(item, index, self.tick, false),
                Some(user),
                Some(Inflictor::Item(item)),
                Some(template.ticks),
            )
            .into(),
        };
        let count = match previous.map(|held| held.kind) {
            Some(ModifierKind::ItemBuff { amount, .. }) => amount,
            _ => 0,
        }
        .saturating_add(more)
        .min(i32::from(u16::MAX));
        if let ModifierKind::ItemBuff { amount, since, .. } = &mut fresh.modifier.kind {
            *amount = count;
            *since = self.tick;
        }
        // What it carries over was already resisted or lengthened as it was laid.
        fresh.modifier.ticks_left = crate::game::OptTicks::some(template.ticks);
        fresh.modifier.ticks_total = crate::game::OptTicks::some(template.ticks);
        self.put_modifier(target, fresh);
    }

    fn support_locked(&self, target: Entity, def: &ItemDef, support: AreaSupport) -> bool {
        let Some(index) = support.lockout else {
            return false;
        };
        let family = def.modifiers[usize::from(index)]
            .lockout_family
            .expect("a lockout has a family");
        self.modifiers.get(target).is_some_and(|on_it| {
            on_it.active().any(|held| {
                dotaoss_core::item_modifier(held.kind).and_then(|template| template.lockout_family)
                    == Some(family)
            })
        })
    }
}

/// Item immunity is a property of the template, while effect polarity stays in the registry.
pub fn item_works(kind: ModifierKind, spell_immune: bool) -> bool {
    dotaoss_core::item_modifier(kind).is_none_or(|template| {
        !spell_immune
            || template.pierces_immunity
            || !effect_def(template.effect).is_some_and(|effect| effect.harmful)
    })
}
