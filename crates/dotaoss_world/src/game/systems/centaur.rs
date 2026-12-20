//! Centaur Warrunner (`npc_dota_hero_centaur`) abilities: Hoof Stomp, Double Edge,
//! Retaliate, Work Horse & Hitch a Ride (Scepter), Stampede, and Horsepower (innate).

use dotaoss_core::heroes::centaur::stats::CartForm;
use dotaoss_core::{
    Dispel as CoreDispel, Laying, ModFlags, ModifierKind as Mk, StatDelta, clamp_to_map,
    point_ahead, rules,
};
use dotaoss_proto::RelocationCause;
use dotaoss_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target, UnitKind,
};

use crate::engine::Entity;
use crate::game::carriers::Carrier;
use crate::game::{
    CentaurCart, Hit, HoofStompWindup, MAX_CENTAUR_CARTS, MAX_HOOF_STOMPS, MAX_STAMPEDES,
    RemovalReason, StampedeActive, World,
};
use dotaoss_core::heroes::centaur::data::{
    CENTAUR_DOUBLE_EDGE_V as DOUBLE_EDGE_V, CENTAUR_HOOF_STOMP_V as HOOF_STOMP_V, CENTAUR_MOUNT_V,
    CENTAUR_RETURN_V as RETALIATE_V, CENTAUR_STAMPEDE_V as STAMPEDE_V,
    CENTAUR_WORK_HORSE_V as WORK_HORSE_V,
};

/// Offset distance behind Centaur where a cart passenger sits.
const CART_TRAIL_OFFSET: i32 = 80;

impl crate::game::Retaliation {
    /// The blow Retaliate strikes back at `attacker` once its attack hit: reflected damage,
    /// through debuff immunity.
    pub(crate) fn blow(self, attacker: Entity) -> Hit {
        let mut back = Hit::spell(
            Some(self.holder),
            Some(Inflictor::Ability(Ab::RETALIATE)),
            attacker,
            self.damage,
            Dk::Physical,
            rules::NOMINAL_BP,
        );
        back.pierces_immunity = true;
        back.reflected = true;
        back
    }
}

impl World {
    /// Whether `unit` is currently riding inside a Centaur Hitch a Ride cart.
    pub(crate) fn is_cart_passenger(&self, unit: Entity) -> bool {
        self.centaur.carts.iter().any(|c| c.passenger == unit)
    }

    /// Whether `unit`'s attack-immunity comes solely from riding Centaur's Hitch a Ride cart,
    /// where the passenger remains able to attack normally (Dota 7.42a build 6997).
    pub(crate) fn cart_only_ethereal(&self, unit: Entity) -> bool {
        if !self.is_cart_passenger(unit) {
            return false;
        }
        let immune = self.is_debuff_immune(unit);
        !self.modifiers.get(unit).is_some_and(|mods| {
            mods.working(immune).any(|held| {
                held.kind.effect_id() != Ef::CENTAUR_CART
                    && (held
                        .kind
                        .held_states()
                        .contains(dotaoss_core::State::ETHEREAL)
                        || crate::game::checked_item_modifier(held.kind)
                            .is_some_and(|t| t.flags.has(ModFlags::ETHEREAL)))
            })
        })
    }

    /// Q — Hoof Stomp: begins a 0.5s wind-up (allowing movement without disarming; Dota 7.42a
    /// build 6997) that pays its mana and detonates at the caster's position when the stomp lands.
    pub(crate) fn cast_hoof_stomp(&mut self, caster: Entity, level: usize) -> bool {
        let Some(side) = self.team.get(caster).copied() else {
            return false;
        };
        if !self.alive(caster) {
            return false;
        }
        let windup_ticks = self
            .lv_ticks(caster, &HOOF_STOMP_V.windup_time, level)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let radius = self.lv_int(caster, &HOOF_STOMP_V.radius, level);
        let damage = self.lv_int(caster, &HOOF_STOMP_V.stomp_damage, level);
        let stun_ticks = self
            .lv_ticks(caster, &HOOF_STOMP_V.stun_duration, level)
            .max(1);
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);
        let mana_cost = self.ability_mana_cost(caster, Ab::HOOF_STOMP, (level + 1) as u8);

        self.apply_ability_stat_mod(
            caster,
            Mk::Marker {
                effect: Ef::HOOF_STOMP_WINDUP,
            },
            Some(caster),
            Ab::HOOF_STOMP,
            Some(u32::from(windup_ticks)),
        );

        self.centaur.stomps.retain(|s| s.owner != caster);
        if self.centaur.stomps.len() >= MAX_HOOF_STOMPS {
            self.centaur.stomps.remove(0);
        }
        self.centaur.stomps.push(HoofStompWindup {
            owner: caster,
            team: side,
            remaining_ticks: windup_ticks,
            radius,
            damage,
            stun_ticks,
            damage_amp_bp: amp,
            mana_cost,
        });
        true
    }

    /// Cancels an active Hoof Stomp wind-up on Stop/Hold order (Dota 7.34+).
    pub(crate) fn cancel_hoof_stomp_windup(&mut self, caster: Entity) {
        let had = self.centaur.stomps.iter().any(|s| s.owner == caster);
        if had {
            self.centaur.stomps.retain(|s| s.owner != caster);
            self.remove_stat_modifiers_where(caster, RemovalReason::Teardown, |h| {
                h.kind.effect_id() == Ef::HOOF_STOMP_WINDUP
            });
        }
    }

    /// W — Double Edge: melee AoE Strength-scaled Magical nuke dealing non-lethal Magical
    /// self-damage. With Shard, slows enemies and grants stacking Strength per enemy hero hit
    /// before computing damage, scaling linearly off base (pre-buff) Strength.
    pub(crate) fn cast_double_edge(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, Ab::DOUBLE_EDGE, target, None, false) else {
            return false;
        };
        let Some(tpos) = self.pos(uc.target) else {
            return false;
        };
        let radius = self.lv_int(caster, &DOUBLE_EDGE_V.radius, level);
        let victims = self.enemy_area_targets(caster, tpos, crate::game::Radius::aoe(radius), true);
        let heroes_hit = victims
            .iter()
            .filter(|&&enemy| self.alive(enemy) && self.is_non_illusion_hero(enemy))
            .count() as u16;
        // Shard Strength buff applies BEFORE Double Edge calculates its Strength-scaled damage.
        self.gain_double_edge_strength(caster, level, heroes_hit);

        let base_dmg = self.lv_int(caster, &DOUBLE_EDGE_V.edge_damage, level);
        let str_pct = self.lv_int(caster, &DOUBLE_EDGE_V.strength_damage, level);
        let total_str = self
            .stats
            .get(caster)
            .map_or(Fixed::ZERO, |s| s.attributes.strength.max(Fixed::ZERO));
        let raw_dmg = base_dmg
            + ((i64::from(total_str.raw) * i64::from(str_pct)) / (100 * i64::from(Fixed::ONE.raw)))
                as i32;
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);

        self.hit_with_double_edge(caster, level, &victims, raw_dmg, amp);
        // Non-lethal Magical self-damage (cannot kill Centaur).
        let mut self_hit = Hit::spell(
            Some(caster),
            Some(Inflictor::Ability(Ab::DOUBLE_EDGE)),
            caster,
            raw_dmg,
            Dk::Magical,
            amp,
        );
        self_hit.spares = true;
        self.hits.push_back(self_hit);
        true
    }

    fn gain_double_edge_strength(&mut self, caster: Entity, level: usize, heroes_hit: u16) {
        let shard_str_pct = self.lv_int(caster, &DOUBLE_EDGE_V.shard_str_pct, level);
        let shard_str_ticks = self.lv_ticks(caster, &DOUBLE_EDGE_V.shard_str_duration, level);
        let shard_max_stacks = self
            .lv_int(caster, &DOUBLE_EDGE_V.shard_max_stacks, level)
            .clamp(0, 20) as u16;
        if shard_str_pct > 0 && shard_str_ticks > 0 && shard_max_stacks > 0 && heroes_hit > 0 {
            let (existing_stacks, existing_bonus_tenths) = self
                .modifiers
                .get(caster)
                .and_then(|m| {
                    m.active().find_map(|h| match h.kind {
                        Mk::Stacks {
                            effect: Ef::DOUBLE_EDGE_BUFF,
                            stacks,
                            ..
                        } => Some((
                            stacks,
                            i32::from(stacks) * i32::from(self.modifiers.delta(h).str_tenths),
                        )),
                        _ => None,
                    })
                })
                .unwrap_or((0, 0));
            let new_stacks = existing_stacks
                .saturating_add(heroes_hit)
                .min(shard_max_stacks);
            let total_str_tenths = self.stats.get(caster).map_or(0, |s| {
                ((i64::from(s.attributes.strength.raw.max(0)) * 10) / i64::from(Fixed::ONE.raw))
                    as i32
            });
            // Each stack scales linearly off Strength without Double Edge's own buff stacks.
            let base_str_tenths = (total_str_tenths - existing_bonus_tenths).max(0);
            let each = {
                let values = self.caster_values(caster);
                let laying = Laying::new(level, &values).with_wearer_strength(base_str_tenths);
                Self::effect_stat(Ef::DOUBLE_EDGE_BUFF, &laying).delta
            };
            self.apply_ability_stat_mod(
                caster,
                Mk::stacks_mod(
                    Ef::DOUBLE_EDGE_BUFF,
                    CoreDispel::No,
                    new_stacks,
                    shard_max_stacks,
                    each,
                ),
                Some(caster),
                Ab::DOUBLE_EDGE,
                Some(shard_str_ticks),
            );
            self.ensure_stats(caster);
        }
    }

    fn hit_with_double_edge(
        &mut self,
        caster: Entity,
        level: usize,
        victims: &[Entity],
        raw_dmg: i32,
        amp: i32,
    ) {
        let shard_slow = self.laid_stat(Ef::DOUBLE_EDGE_SLOW, caster, level).delta;
        let shard_slow_ticks =
            self.lv_ticks(caster, &DOUBLE_EDGE_V.shard_movement_slow_duration, level);

        for &enemy in victims {
            self.push_spell_hit(
                Some(caster),
                Ab::DOUBLE_EDGE,
                enemy,
                raw_dmg,
                Dk::Magical,
                amp,
            );
            if self.alive(enemy) {
                // The Shard slows the enemy heroes struck, not every unit the damage reaches.
                if shard_slow.move_speed_pct < 0 && shard_slow_ticks > 0 && self.is_hero(enemy) {
                    self.apply_ability_stat_mod(
                        enemy,
                        Mk::stat_mod(Ef::DOUBLE_EDGE_SLOW, shard_slow, ModFlags::NONE),
                        Some(caster),
                        Ab::DOUBLE_EDGE,
                        Some(shard_slow_ticks),
                    );
                }
            }
        }
    }

    /// The first allied L25 Retaliate Aura holder, in slot order, whose aura reaches `defender`.
    fn retaliate_aura_holder(&mut self, defender: Entity) -> Option<Entity> {
        let (dpos, dteam) = (self.pos(defender)?, *self.team.get(defender)?);
        let holders = self.snapshot_carrier(Carrier::Ability(Ab::RETALIATE), false);
        let holder = holders.iter().copied().find(|&e| {
            e != defender
                && self.alive(e)
                && self.team.get(e) == Some(&dteam)
                && !self.broken(e)
                && !self.wears_illusion(e)
                && self.carried_level(e, Ab::RETALIATE) > 0
                && self.lv_int(
                    e,
                    &RETALIATE_V.aura_enabled,
                    usize::from(self.carried_level(e, Ab::RETALIATE) - 1),
                ) > 0
                && self.pos(e).is_some_and(|p| {
                    let r = self.widened_of(e, self.lv_int(e, &RETALIATE_V.aura_radius, 0));
                    p.within(dpos, r)
                })
        });
        self.recycle_entity_snapshot(holders);
        holder
    }

    /// E — Retaliate passive: the answer to an attack of `attacker` on `defender`, struck back
    /// once the attack hits ("Retaliate triggers when the attack hits"): from the defender's own
    /// Retaliate or else its nearest ally's Retaliate Aura, at half damage to a tower.
    pub(crate) fn retaliation(
        &mut self,
        attacker: Entity,
        defender: Entity,
    ) -> Option<crate::game::Retaliation> {
        if !self.alive(attacker) || !self.alive(defender) || !self.foes(attacker, defender) {
            return None;
        }
        // Most matches have no Retaliate at all, and every attack on a hero asks.
        if !self.has_carriers(&[Carrier::Ability(Ab::RETALIATE)]) {
            return None;
        }
        // Check defender's own Retaliate first, else nearest allied L25 Retaliate Aura owner.
        let source = if !self.broken(defender)
            && !self.wears_illusion(defender)
            && self.carried_level(defender, Ab::RETALIATE) > 0
        {
            Some(defender)
        } else if self.is_hero(defender) {
            self.retaliate_aura_holder(defender)
        } else {
            None
        };
        let holder = source?;
        let lvl = usize::from(self.carried_level(holder, Ab::RETALIATE).max(1) - 1);
        let base = self.lv_int(holder, &RETALIATE_V.return_damage, lvl);
        let str_pct = self.lv_int(holder, &RETALIATE_V.return_damage_str, lvl);
        let holder_str = self
            .stats
            .get(holder)
            .map_or(0, |s| s.attributes.strength.to_int().max(0));
        let full = base + (i64::from(holder_str) * i64::from(str_pct) / 100) as i32;
        let damage = if self.kind.get(attacker) == Some(&dotaoss_proto::UnitKind::Tower) {
            full / 2
        } else {
            full
        };
        (damage > 0).then_some(crate::game::Retaliation { holder, damage })
    }

    /// R — Stampede: grants all allied heroes max-speed phased movement that tramples each enemy
    /// once for Strength-scaled Magical damage and 100% movement slow.
    pub(crate) fn cast_stampede(&mut self, caster: Entity, level: usize) -> bool {
        let Some(side) = self.team.get(caster).copied() else {
            return false;
        };
        if !self.alive(caster) {
            return false;
        }
        let base_dur = self.lv_ticks(caster, &STAMPEDE_V.duration, level).max(1);
        let scepter_bonus = self.lv_ticks(caster, &STAMPEDE_V.scepter_bonus_duration, level);
        let duration = base_dur.saturating_add(scepter_bonus);
        self.start_stampede(caster, side, level, duration, false);
        true
    }

    /// Scepter — Work Horse: grants Centaur a self-only Stampede buff using Stampede's duration.
    /// Its cooldown starts when [`Ef::CENTAUR_WORK_HORSE`] ends (Dota 7.42a build 6997).
    pub(crate) fn cast_work_horse(&mut self, caster: Entity) -> bool {
        let Some(side) = self.team.get(caster).copied() else {
            return false;
        };
        if !self.alive(caster) || self.wears_effect(caster, Ef::CENTAUR_WORK_HORSE) {
            return false;
        }
        let duration = self.lv_ticks(caster, &WORK_HORSE_V.duration, 0).max(1);
        self.apply_ability_mod(
            caster,
            Mk::Marker {
                effect: Ef::CENTAUR_WORK_HORSE,
            },
            Some(caster),
            Ab::WORK_HORSE,
            Some(duration),
        );
        let stampede_lvl = usize::from(self.carried_level(caster, Ab::STAMPEDE).max(1) - 1);
        let stampede_dur = self
            .lv_ticks(caster, &STAMPEDE_V.duration, stampede_lvl)
            .max(1);
        self.start_stampede(caster, side, stampede_lvl, stampede_dur, true);
        true
    }

    /// Starts Work Horse's cooldown once its cart buff ends (except on hero reset/teardown).
    pub(super) fn on_centaur_modifier_removed(
        &mut self,
        unit: Entity,
        removed: &crate::game::Modifier,
        reason: RemovalReason,
    ) {
        if removed.kind.effect_id() != Ef::CENTAUR_WORK_HORSE || reason == RemovalReason::Teardown {
            return;
        }
        let Some((at, level)) = self.abilities.get(unit).and_then(|book| {
            book.slots
                .iter()
                .enumerate()
                .find_map(|(at, slot)| (slot.id == Ab::WORK_HORSE).then_some((at, slot.level)))
        }) else {
            return;
        };
        if level > 0 {
            let cooldown = self.ability_cooldown(unit, Ab::WORK_HORSE, level);
            self.set_ability_cooldown(unit, at, Ab::WORK_HORSE, Some(cooldown));
        }
    }

    fn start_stampede(
        &mut self,
        caster: Entity,
        side: dotaoss_proto::Team,
        level: usize,
        duration: u32,
        self_only: bool,
    ) {
        let radius = self.lv_int(caster, &STAMPEDE_V.radius, level);
        let base_dmg = self.lv_int(caster, &STAMPEDE_V.base_damage, level);
        let str_mult = self.lv(caster, &STAMPEDE_V.strength_damage, level);
        let caster_str = self
            .stats
            .get(caster)
            .map_or(0, |s| s.attributes.strength.to_int().max(0));
        let dmg = base_dmg + (i64::from(caster_str) * i64::from(str_mult.0) / 1000) as i32;
        let slow_pct = -self
            .laid_stat(Ef::CENTAUR_STAMPEDE_SLOW, caster, level)
            .delta
            .move_speed_pct;
        let slow_ticks = self
            .lv_ticks(caster, &STAMPEDE_V.slow_duration, level)
            .max(1);
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);

        self.apply_stampede_movement(caster, side, duration, self_only);
        if self.centaur.stampedes.len() >= MAX_STAMPEDES {
            self.centaur.stampedes.remove(0);
        }
        self.centaur.stampedes.push(StampedeActive {
            owner: caster,
            team: side,
            remaining_ticks: duration,
            radius,
            damage: dmg,
            slow_pct,
            slow_ticks,
            damage_amp_bp: amp,
            self_only,
            trampled: Vec::new(),
        });
    }

    fn apply_stampede_movement(
        &mut self,
        caster: Entity,
        side: dotaoss_proto::Team,
        duration: u32,
        self_only: bool,
    ) {
        let runners: Vec<Entity> = if self_only {
            vec![caster]
        } else {
            self.entities
                .iter()
                .filter(|&e| {
                    self.alive(e)
                        && self.team.get(e) == Some(&side)
                        && self.kind.get(e).is_some_and(|&k| {
                            !matches!(k, UnitKind::Courier | UnitKind::Ward)
                                && !dotaoss_core::kind_def(k).structure
                        })
                        && (self.is_hero(e) || self.owner.contains(e))
                })
                .collect()
        };
        for runner in runners {
            self.apply_ability_stat_mod(
                runner,
                Mk::state(Ef::CENTAUR_STAMPEDE, ModFlags::UNSLOWABLE),
                Some(caster),
                Ab::STAMPEDE,
                Some(duration),
            );
        }
    }

    /// Scepter — Hitch a Ride (`centaur_mount`): pulls target allied hero into Centaur's cart
    /// where they are untargetable and follow Centaur while still able to cast and attack.
    pub(crate) fn cast_centaur_mount(&mut self, caster: Entity, target: Target) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, Ab::CENTAUR_MOUNT, target, None, true)
        else {
            return false;
        };
        let ally = uc.target;
        if ally == caster
            || !self.is_non_illusion_hero(ally)
            || self.in_duel(ally)
            || self.is_out_of_world(ally)
            || self.is_swallowed(ally)
            || self.is_infesting(ally)
        {
            return false;
        }
        let Some(driver_pos) = self.pos(caster) else {
            return false;
        };
        let duration = self.lv_ticks(caster, &CENTAUR_MOUNT_V.duration, 0).max(1);
        let break_dist = rules::units(self.lv_int(caster, &CENTAUR_MOUNT_V.break_distance, 0));
        let is_melee = self
            .stats
            .get(ally)
            .is_some_and(|s| s.projectile_speed.is_none());
        let ride = {
            let values = self.caster_values(caster);
            let laying = Laying::new(0, &values).with_form(if is_melee {
                CartForm::MeleePassenger
            } else {
                CartForm::RangedPassenger
            });
            Self::effect_stat(Ef::CENTAUR_CART, &laying).delta
        };

        // Release any previous passenger of this driver or cart holding this ally.
        self.release_cart_for(caster);
        self.release_cart_for(ally);
        self.handoff_forced_motion_to_owner(ally);

        self.apply_ability_mod(
            ally,
            Mk::stat_mod(Ef::CENTAUR_CART, ride, ModFlags::NONE),
            Some(caster),
            Ab::CENTAUR_MOUNT,
            Some(duration),
        );
        self.forget_walk(ally);
        self.ensure_stats(ally);

        if self.centaur.carts.len() >= MAX_CENTAUR_CARTS {
            let evicted = self.centaur.carts.remove(0);
            self.clear_cart_mod(evicted.passenger);
        }
        self.centaur.carts.push(CentaurCart {
            driver: caster,
            passenger: ally,
            remaining_ticks: duration,
            break_distance: break_dist,
            last_driver_pos: driver_pos,
        });
        self.snap_cart_passenger(caster, ally, true);
        true
    }

    fn snap_cart_passenger(&mut self, driver: Entity, passenger: Entity, joining: bool) {
        let Some(dt) = self.transform.get(driver).copied() else {
            return;
        };
        let back = Angle {
            brads: dt.facing.brads.wrapping_add(32_768),
        };
        let pos = clamp_to_map(point_ahead(dt.pos, back, rules::units(CART_TRAIL_OFFSET)));
        if joining {
            self.place_unit(passenger, pos, RelocationCause::Forced);
        } else if let Some(pt) = self.transform.get_mut(passenger) {
            pt.step_to(pos);
        }
        self.forget_walk(passenger);
    }

    fn clear_cart_mod(&mut self, passenger: Entity) {
        self.remove_stat_modifiers_where(passenger, RemovalReason::Teardown, |h| {
            h.kind.effect_id() == Ef::CENTAUR_CART
        });
    }

    fn release_cart_for(&mut self, entity: Entity) {
        let mut released = Vec::new();
        self.centaur.carts.retain(|c| {
            if c.driver == entity || c.passenger == entity {
                released.push(c.passenger);
                false
            } else {
                true
            }
        });
        for passenger in released {
            self.clear_cart_mod(passenger);
        }
    }

    /// Per-tick Centaur update: advances Hoof Stomp wind-ups, Stampede tramples, and carts.
    #[inline(never)]
    pub(crate) fn tick_centaur(&mut self) {
        self.tick_hoof_stomps();
        self.tick_stampedes();
        self.tick_centaur_carts();
    }

    fn tick_hoof_stomps(&mut self) {
        if self.centaur.stomps.is_empty() {
            return;
        }
        let stomps = std::mem::take(&mut self.centaur.stomps);
        let mut kept = Vec::with_capacity(stomps.len());
        for mut s in stomps {
            if !self.alive(s.owner)
                || self.held(s.owner)
                || self.silenced(s.owner)
                || self.feared(s.owner)
            {
                self.remove_stat_modifiers_where(s.owner, RemovalReason::Teardown, |h| {
                    h.kind.effect_id() == Ef::HOOF_STOMP_WINDUP
                });
                continue;
            }
            if s.remaining_ticks > 1 {
                s.remaining_ticks -= 1;
                kept.push(s);
                continue;
            }
            self.remove_stat_modifiers_where(s.owner, RemovalReason::Consumed, |h| {
                h.kind.effect_id() == Ef::HOOF_STOMP_WINDUP
            });
            self.pay_deferred_cast_mana(s.owner, s.mana_cost);
            if !self.alive(s.owner) {
                continue;
            }
            let Some(pos) = self.pos(s.owner) else {
                continue;
            };
            let victims =
                self.enemy_area_targets(s.owner, pos, crate::game::Radius::aoe(s.radius), true);
            for enemy in victims {
                self.push_spell_hit(
                    Some(s.owner),
                    Ab::HOOF_STOMP,
                    enemy,
                    s.damage,
                    Dk::Magical,
                    s.damage_amp_bp,
                );
                if self.alive(enemy) {
                    self.apply_ability_stat_mod(
                        enemy,
                        Mk::Stunned,
                        Some(s.owner),
                        Ab::HOOF_STOMP,
                        Some(s.stun_ticks),
                    );
                }
            }
        }
        self.centaur.stomps = kept;
    }

    fn tick_stampedes(&mut self) {
        if self.centaur.stampedes.is_empty() {
            return;
        }
        let stampedes = std::mem::take(&mut self.centaur.stampedes);
        let mut kept = Vec::with_capacity(stampedes.len());
        for mut st in stampedes {
            if st.remaining_ticks == 0 {
                continue;
            }
            st.remaining_ticks -= 1;
            let runners: Vec<Entity> = if st.self_only {
                if self.alive(st.owner) {
                    vec![st.owner]
                } else {
                    Vec::new()
                }
            } else {
                self.entities
                    .iter()
                    .filter(|&e| {
                        self.alive(e)
                            && self.team.get(e) == Some(&st.team)
                            && self.modifiers.get(e).is_some_and(|m| {
                                m.active().any(|h| {
                                    h.kind.effect_id() == Ef::CENTAUR_STAMPEDE
                                        && h.source == Some(st.owner)
                                })
                            })
                    })
                    .collect()
            };
            self.trample_stampede_targets(&mut st, runners);
            if st.remaining_ticks > 0 {
                kept.push(st);
            }
        }
        self.centaur.stampedes = kept;
    }

    fn trample_stampede_targets(&mut self, st: &mut StampedeActive, runners: Vec<Entity>) {
        for runner in runners {
            let Some(rpos) = self.pos(runner) else {
                continue;
            };
            let victims =
                self.enemy_area_targets(st.owner, rpos, crate::game::Radius::aoe(st.radius), true);
            for enemy in victims {
                if st.trampled.contains(&enemy) {
                    continue;
                }
                st.trampled.push(enemy);
                self.push_spell_hit(
                    Some(st.owner),
                    Ab::STAMPEDE,
                    enemy,
                    st.damage,
                    Dk::Magical,
                    st.damage_amp_bp,
                );
                if self.alive(enemy) {
                    self.apply_ability_stat_mod(
                        enemy,
                        Mk::stat_mod(
                            Ef::CENTAUR_STAMPEDE_SLOW,
                            StatDelta {
                                move_speed_pct: -st.slow_pct,
                                ..StatDelta::ZERO
                            },
                            ModFlags::NONE,
                        ),
                        Some(st.owner),
                        Ab::STAMPEDE,
                        Some(st.slow_ticks),
                    );
                }
            }
        }
    }

    fn tick_centaur_carts(&mut self) {
        if self.centaur.carts.is_empty() {
            return;
        }
        let carts = std::mem::take(&mut self.centaur.carts);
        let mut kept = Vec::with_capacity(carts.len());
        for mut c in carts {
            if c.remaining_ticks == 0 || !self.alive(c.driver) || !self.alive(c.passenger) {
                self.clear_cart_mod(c.passenger);
                continue;
            }
            let Some(dpos) = self.pos(c.driver) else {
                self.clear_cart_mod(c.passenger);
                continue;
            };
            // Hitch a Ride persists through Blink Dagger and other long teleports (Patch 7.36+).
            let _ = c.break_distance;
            c.last_driver_pos = dpos;
            c.remaining_ticks -= 1;
            self.snap_cart_passenger(c.driver, c.passenger, false);
            if c.remaining_ticks == 0 {
                self.clear_cart_mod(c.passenger);
            } else {
                kept.push(c);
            }
        }
        self.centaur.carts = kept;
    }

    #[inline(never)]
    pub(crate) fn teardown_centaur(&mut self, entity: Entity, full: bool) {
        self.release_cart_for(entity);
        self.centaur.stomps.retain(|s| s.owner != entity);
        self.remove_modifiers_where(entity, RemovalReason::Teardown, |h| {
            matches!(
                h.kind.effect_id(),
                Ef::HOOF_STOMP_WINDUP | Ef::CENTAUR_WORK_HORSE | Ef::CENTAUR_CART
            )
        });
        if full {
            self.centaur.stampedes.retain(|s| s.owner != entity);
            self.remove_modifiers_where(entity, RemovalReason::Teardown, |h| {
                matches!(
                    h.kind.effect_id(),
                    Ef::DOUBLE_EDGE_BUFF
                        | Ef::DOUBLE_EDGE_SLOW
                        | Ef::CENTAUR_STAMPEDE
                        | Ef::CENTAUR_STAMPEDE_SLOW
                )
            });
        }
    }
}
