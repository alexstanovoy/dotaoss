//! Area recovery and modifier grants, using the ordinary item and aura paths.

use bota_core::{AreaSupport, ItemDef, ModifierKind, cooldown_after, effect_def, rules};
use bota_proto::{Inflictor, ItemId};

use crate::game::{Dispel, DispelPower, Entity, Modifier, Radius, World};

impl World {
    pub(crate) fn support_allies(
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
            self.widened_of(user, support.radius)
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
        let targets = if support.reaches == bota_core::Reach::Bearer {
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
            if locked && support.lockout_scope == bota_core::SupportLockout::All {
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
        reaches: bota_core::Reach,
        affects_invulnerable: bool,
        (at, radius): (bota_proto::Vec2, bota_proto::Fixed),
        side: bota_proto::Team,
    ) -> bool {
        !(reaches == bota_core::Reach::Bearer && target != user)
            && self.team.get(target).copied() == Some(side)
            && self.alive(target)
            && self.reach_takes(reaches, target)
            && (reaches == bota_core::Reach::Bearer
                || self.stats.get(target).is_some_and(|stats| {
                    !stats.out_of_world && (affects_invulnerable || !stats.invulnerable)
                }))
            && self.pos(target).is_some_and(|pos| pos.within(at, radius))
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
        let (health, mana) = self.refill_pools(
            user,
            target,
            if locked { 0 } else { support.health },
            support.mana,
        );
        if health > 0 || mana > 0 {
            self.tell_healed((user, with), target, health, mana);
        }
        let grants = if target == user && !support.self_grants.is_empty() {
            support.self_grants
        } else {
            support.grants
        };
        for &index in grants {
            self.grant_modifier(user, target, (item, def), index);
        }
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
    /// (Tempest Double reads its main hero's tier without incrementing; Spirit Bear tracks its
    /// own counter; main hero reads and increments its seat counter), lengthened by artifact
    /// potency where its mark says so.
    fn granted_ticks(&mut self, user: Entity, template: bota_core::ItemModifier) -> u32 {
        if !template.duration_tiers.is_empty() {
            let uses = match self.hero_body_role.get(user).copied() {
                Some(crate::game::HeroBodyRole::TempestDouble { main, .. }) => {
                    self.seat_of(main).map_or(0, |idx| self.seats[idx].bkb_uses)
                }
                Some(crate::game::HeroBodyRole::SpiritBear { main, .. }) => self
                    .lone_druid
                    .bears
                    .iter_mut()
                    .find(|slot| slot.druid == main)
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

    /// An active damage block's size on `target`: flat plus a share of `user`'s maximum health,
    /// less the ranged penalty for a ranged target.
    fn active_block_amount(
        &self,
        user: Entity,
        target: Entity,
        block: bota_core::ActiveBlock,
    ) -> i32 {
        let caster_max_hp = self
            .stats
            .get(user)
            .map_or(0, |st| st.max_hp.to_int().max(0));
        let bonus = (i64::from(caster_max_hp) * i64::from(block.caster_max_hp_bp)
            / i64::from(rules::NOMINAL_BP)) as i32;
        let ranged = self
            .stats
            .get(target)
            .is_some_and(|st| st.projectile_speed.is_some());
        let total = block.flat.saturating_add(bonus);
        if ranged {
            total.saturating_sub(block.ranged_penalty).max(0)
        } else {
            total.max(0)
        }
    }

    /// Lays one of an item's modifier templates on `target`, as a use by `user`; one that steals
    /// movement starts stealing when it is new.
    pub(crate) fn grant_modifier(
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
        let per_source = effect_def(template.effect).is_some_and(|effect| effect.per_source);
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
        if let Some(block) = template.active_damage_block
            && let ModifierKind::ItemBuff { ref mut amount, .. } = kind
        {
            *amount = self.active_block_amount(user, target, block);
        }
        if template.continuous_dispel
            && !self.blocks_instant_effect(target, template.pierces_immunity)
        {
            self.dispel(target, Dispel::Buffs, DispelPower::Basic);
        }
        if template.temp_mana > 0
            && let Some(pool) = self.mana.get_mut(target)
        {
            pool.mana += bota_proto::Fixed::from_int(template.temp_mana);
        }
        self.put_modifier(
            target,
            Modifier::new(kind, Some(user), Some(with), Some(ticks)),
        );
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

    /// Reusable unit-targeted item active (`UseSpec::TargetEffect`): instant or homing projectile.
    pub(crate) fn use_target_effect(
        &mut self,
        user: Entity,
        item: ItemId,
        def: &ItemDef,
        spec: bota_core::TargetEffectSpec,
        target: bota_proto::Target,
    ) -> bool {
        let bota_proto::Target::Unit(wire) = target else {
            return false;
        };
        let Some(on) = self.of_wire(wire).filter(|&u| self.alive(u)) else {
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
            bota_core::ItemTargetTeam::Enemy => !ally,
            bota_core::ItemTargetTeam::Ally => ally,
            bota_core::ItemTargetTeam::Both => true,
        };
        if !team_ok || (!self.unrestricted_cast_target() && !self.can_see_of(user, on)) {
            return false;
        }
        if bota_core::kind_def(kind).structure
            || matches!(
                kind,
                bota_proto::UnitKind::Ward | bota_proto::UnitKind::Courier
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
        if let Some(speed) = spec.projectile_speed {
            let (Some(from), Some(to)) = (self.pos(user), self.pos(on)) else {
                return false;
            };
            self.spawn_tracking_projectile(
                from,
                side,
                crate::game::TrackingProjectile {
                    owner: user,
                    target: on,
                    last_pos: to,
                    speed,
                    disjointable: spec.disjointable,
                    payload: crate::game::TrackingPayload::ItemEffect {
                        item,
                        source_team: side,
                        blockable: !ally,
                        reflected: self.item_wave_c.reflecting,
                    },
                },
            );
            return true;
        }
        if !ally && self.check_item_spell_shield(user, on, item) {
            return true;
        }
        self.apply_target_effect(user, on, item, def, spec, ally);
        true
    }

    /// Reusable area-of-effect item active (`UseSpec::AreaEffect`): self-centered or point-targeted.
    pub(crate) fn use_area_effect(
        &mut self,
        user: Entity,
        item: ItemId,
        def: &ItemDef,
        spec: bota_core::AreaEffectSpec,
        target: bota_proto::Target,
    ) -> bool {
        let (Some(user_pos), Some(side)) = (self.pos(user), self.team.get(user).copied()) else {
            return false;
        };
        let center = match target {
            bota_proto::Target::Pos(at) => {
                let reach = rules::units(self.reach_of(user, def.cast_range));
                if !user_pos.within(at, reach) {
                    return false;
                }
                at
            }
            _ => user_pos,
        };
        let enemies = self.enemy_area_targets(
            user,
            center,
            Radius::aoe(spec.radius),
            spec.pierces_immunity,
        );
        if let Some(speed) = spec.projectile_speed {
            for enemy in enemies {
                if let Some(to) = self.pos(enemy) {
                    self.spawn_tracking_projectile(
                        user_pos,
                        side,
                        crate::game::TrackingProjectile {
                            owner: user,
                            target: enemy,
                            last_pos: to,
                            speed,
                            disjointable: spec.disjointable,
                            payload: crate::game::TrackingPayload::ItemEffect {
                                item,
                                source_team: side,
                                blockable: false,
                                reflected: false,
                            },
                        },
                    );
                }
            }
        } else {
            for enemy in enemies {
                for &index in spec.enemy_grants {
                    self.grant_modifier(user, enemy, (item, def), index);
                }
                self.ensure_stats(enemy);
            }
        }
        true
    }

    /// Resolves a homing [`crate::game::TrackingPayload::ItemEffect`] projectile on impact.
    pub(crate) fn item_effect_impact(
        &mut self,
        missile: Entity,
        proj: crate::game::TrackingProjectile,
    ) {
        let crate::game::TrackingPayload::ItemEffect {
            item,
            source_team,
            blockable,
            reflected,
        } = proj.payload
        else {
            return;
        };
        let Some(def) = bota_core::item_def(item) else {
            return;
        };
        let target = proj.target;
        if !self.alive(target) {
            return;
        }
        let ally = self.team.get(target).copied() == Some(source_team);
        let at = self.pos(target).unwrap_or(proj.last_pos);
        self.emit_projectile_landed(missile, Inflictor::Item(item), proj.owner, target, at);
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
            bota_core::UseSpec::TargetEffect(spec) => {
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
            bota_core::UseSpec::AreaEffect(spec) => {
                if self.is_spell_blocked(target, spec.pierces_immunity) {
                    return;
                }
                for &index in spec.enemy_grants {
                    self.grant_modifier(proj.owner, target, (item, def), index);
                }
                self.ensure_stats(target);
            }
            effect
                if !ally
                    && (matches!(effect, bota_core::UseSpec::NeutralActive)
                        || item == super::neutral_items_rt::RATTLECAGE) =>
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
        spec: bota_core::TargetEffectSpec,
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
        for &index in grants {
            self.grant_modifier(user, target, (item, def), index);
        }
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
                let amp_bp = self.outgoing_spell_amp_bp(Some(user), dmg.kind);
                self.hits.push_back(crate::game::Hit::spell(
                    Some(user),
                    Some(Inflictor::Item(item)),
                    target,
                    total,
                    dmg.kind,
                    amp_bp,
                ));
            }
        }
    }

    pub(crate) fn steal_movement(
        &mut self,
        user: Entity,
        item: ItemId,
        steal: bota_core::MovementSteal,
        radius: i32,
    ) {
        let (Some(at), Some(side), Some(def)) = (
            self.pos(user),
            self.team.get(user).copied(),
            bota_core::item_def(item),
        ) else {
            return;
        };
        let radius = rules::units(radius);
        let enemies: Vec<_> = self
            .entities
            .iter()
            .filter(|&target| {
                self.alive(target)
                    && self.kind.get(target) == Some(&bota_proto::UnitKind::Hero)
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
            let template = def.modifiers[usize::from(steal.buff)];
            let kind = ModifierKind::ItemBuff {
                item,
                index: steal.buff,
                amount: enemies.len() as i32,
                since: self.tick,
            };
            self.put_modifier(
                user,
                Modifier::new(
                    kind,
                    Some(user),
                    Some(Inflictor::Item(item)),
                    Some(template.ticks),
                ),
            );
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
        let per_source = effect_def(template.effect).is_some_and(|effect| effect.per_source);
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
        let mut fresh = previous.unwrap_or_else(|| {
            Modifier::new(
                template.kind(item, index, self.tick, false),
                Some(user),
                Some(Inflictor::Item(item)),
                Some(template.ticks),
            )
        });
        let count = match previous.map(|held| held.kind) {
            Some(ModifierKind::ItemBuff { amount, .. }) => amount,
            _ => 0,
        }
        .saturating_add(more)
        .min(i32::from(u16::MAX));
        if let ModifierKind::ItemBuff { amount, since, .. } = &mut fresh.kind {
            *amount = count;
            *since = self.tick;
        }
        fresh.ticks_left = Some(template.ticks);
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
                bota_core::item_modifier(held.kind).and_then(|template| template.lockout_family)
                    == Some(family)
            })
        })
    }
}

/// Item immunity is a property of the template, while effect polarity stays in the registry.
pub(crate) fn item_works(kind: ModifierKind, spell_immune: bool) -> bool {
    bota_core::item_modifier(kind).is_none_or(|template| {
        !spell_immune
            || template.pierces_immunity
            || !effect_def(template.effect).is_some_and(|effect| effect.harmful)
    })
}
