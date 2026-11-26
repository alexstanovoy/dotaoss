//! Vengeful Spirit (`npc_dota_hero_vengefulspirit`) abilities:
//! Magic Missile, Wave of Terror, Vengeance Aura (with Scepter Strong Illusion),
//! Retribution (innate), and Nether Swap.

use bota_core::heroes::vengefulspirit::{
    MAGIC_MISSILE_DATA, NETHER_SWAP_DATA, RETRIBUTION_DATA, VENGEANCE_AURA_DATA,
    WAVE_OF_TERROR_DATA,
};
use bota_core::{
    BarrierKind, Dispel, ItemPotency, ModFlags, ModifierKind as Mk, StatDelta, isqrt64, per_tick,
    point_ahead, rules,
};
use bota_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target, Team, Vec2,
};

use super::illusion::{IllusionLifetime, IllusionSpec};
use crate::engine::Entity;
use crate::game::{Hit, LinearWave, TrackingPayload, TrackingProjectile, UnitOrder, World};

/// Tree destruction radius at Nether Swap destinations (matches Dota 7.42).
const NETHER_SWAP_TREE_RADIUS: i32 = 300;

/// Aura linger duration for Vengeance Aura (0.5s = 15 ticks).
const VENGEANCE_AURA_LINGER_TICKS: u32 = 15;

impl World {
    /// Returns `true` if `entity` is a Vengeance Aura Scepter Strong Illusion.
    pub(crate) fn is_vengeance_illusion(&self, entity: Entity) -> bool {
        self.has_effect(entity, Ef::VENGEANCE_HYBRID)
    }

    /// Q — Magic Missile: launches a tracking projectile that deals Magical damage and stuns
    /// on impact. With Aghanim's Shard, bounces once to a nearby enemy (prioritizing heroes)
    /// within `bounce_range_pct`% of cast range.
    pub(crate) fn cast_magic_missile(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, Ab::MAGIC_MISSILE, target, None, false)
        else {
            return false;
        };
        let speed = self.ab_int(caster, MAGIC_MISSILE_DATA, "magic_missile_speed", level);
        let damage = self.ab_int(caster, MAGIC_MISSILE_DATA, "magic_missile_damage", level);
        let stun_ticks = self
            .ab_ticks(caster, MAGIC_MISSILE_DATA, "magic_missile_stun", level)
            .min(u32::from(u16::MAX)) as u16;
        self.spawn_spell_projectile(
            caster,
            uc.target,
            Ab::MAGIC_MISSILE,
            speed,
            true,
            damage,
            Dk::Magical,
            stun_ticks,
            None,
            0,
            0,
            true,
            true,
        );
        true
    }

    /// Resolves a Magic Missile impact (called from `spell_hit_impact` after Linken's/Lotus):
    /// deals Magical damage (hitting BKB'd enemies), applies non-piercing stun, and bounces once
    /// if the caster owns Aghanim's Shard and this was the primary missile.
    pub(crate) fn magic_missile_impact(&mut self, mut proj: TrackingProjectile) {
        let TrackingPayload::SpellHit {
            damage,
            damage_kind,
            damage_amp_bp,
            stun_ticks,
            ref mut blockable,
            reflected,
            source_team,
            ..
        } = proj.payload
        else {
            return;
        };
        let target = proj.target;
        if !self.alive(target)
            || self
                .stats
                .get(target)
                .is_some_and(|s| s.invulnerable || s.out_of_world)
        {
            return;
        }
        if self.team.get(target).is_some_and(|&t| t != source_team) {
            if damage > 0 {
                self.hits.push_back(Hit::spell(
                    Some(proj.owner),
                    Some(Inflictor::Ability(Ab::MAGIC_MISSILE)),
                    target,
                    damage,
                    damage_kind,
                    damage_amp_bp,
                ));
            }
            if stun_ticks > 0 {
                self.apply_ability_mod(
                    target,
                    Mk::Stunned,
                    Some(proj.owner),
                    Ab::MAGIC_MISSILE,
                    Some(u32::from(stun_ticks)),
                );
                self.refresh_stats_of(target);
            }
        }

        if *blockable && !reflected && self.has_shard(proj.owner) {
            *blockable = false;
            self.bounce_magic_missile(proj, source_team);
        }
    }

    fn bounce_magic_missile(&mut self, mut proj: TrackingProjectile, side: Team) {
        let level = usize::from(self.carried_level(proj.owner, Ab::MAGIC_MISSILE).max(1) - 1);
        let range = self.ab_int(proj.owner, MAGIC_MISSILE_DATA, "AbilityCastRange", level);
        let percent = self.ab_int(proj.owner, MAGIC_MISSILE_DATA, "bounce_range_pct", level);
        let radius = (i64::from(range) * i64::from(percent) / 100) as i32;
        let center = self.pos(proj.target).unwrap_or(proj.last_pos);
        let next = self
            .enemies_in_radius(proj.owner, center, radius, true)
            .into_iter()
            .filter(|&entity| entity != proj.target && self.can_see_of(proj.owner, entity))
            .min_by_key(|&entity| {
                let distance = self
                    .pos(entity)
                    .map_or(i64::MAX, |pos| pos.distance_squared(center));
                (!self.is_hero(entity), distance, entity.index().0)
            });
        if let Some(target) = next {
            proj.target = target;
            proj.last_pos = self.pos(target).unwrap_or(center);
            self.spawn_tracking_projectile(center, side, proj);
        }
    }

    /// W — Wave of Terror: sends a linear wave dealing Magical damage, reducing armor and base
    /// attack damage, and granting ground vision along its path.
    pub(crate) fn cast_wave_of_terror(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some((from, to, side)) =
            self.validate_point_cast(caster, Ab::WAVE_OF_TERROR, target, Some(0))
        else {
            return false;
        };
        let speed = self
            .ab_int(caster, WAVE_OF_TERROR_DATA, "wave_speed", level)
            .max(1);
        let width = self.ab_int(caster, WAVE_OF_TERROR_DATA, "wave_width", level);
        let damage = self.ab_int(caster, WAVE_OF_TERROR_DATA, "damage", level);
        let armor_red = self.ab_int(caster, WAVE_OF_TERROR_DATA, "armor_reduction", level);
        let atk_red = self.ab_int(caster, WAVE_OF_TERROR_DATA, "attack_reduction", level);
        let dur_ticks = self
            .ab_ticks(caster, WAVE_OF_TERROR_DATA, "AbilityDuration", level)
            .max(1);
        let base_range = WAVE_OF_TERROR_DATA
            .cast_range
            .first()
            .copied()
            .unwrap_or(1400);
        let range = self.reach_of(caster, base_range);
        let total_distance = rules::units(range.max(1));
        let dir = direction_or_facing(self, caster, from, to);
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);

        let debuff = Mk::StatMod {
            effect: Ef::WAVE_OF_TERROR,
            dispel: Dispel::Basic,
            stackable: false,
            delta: StatDelta {
                armor_tenths: (armor_red * 10).clamp(i32::from(i16::MIN), i32::from(i16::MAX))
                    as i16,
                outgoing_damage_pct: -(atk_red.clamp(0, 100) as i16),
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
        };
        self.spawn_linear_wave(LinearWave {
            owner: caster,
            team: side,
            ability: Ab::WAVE_OF_TERROR,
            origin: from,
            pos: from,
            dir,
            speed_per_tick: per_tick(rules::units(speed)),
            distance_left: total_distance,
            start_radius: width,
            end_radius: width,
            total_distance,
            damage,
            damage_kind: Dk::Magical,
            damage_amp_bp: amp,
            pierces_bkb: true,
            modifier: Some(debuff),
            modifier_ticks: dur_ticks,
            stun_ticks: 0,
            hit: Vec::new(),
            shadow_poison_level: None,
            vision_radius: 0,
        });
        true
    }

    /// Grants vision along a moving Wave of Terror projectile.
    pub(crate) fn on_wave_of_terror_step(&mut self, owner: Entity, side: Team, pos: Vec2) {
        let radius = self.ab_aoe(owner, WAVE_OF_TERROR_DATA, "vision_aoe", 0);
        let ticks = self.ab_ticks(owner, WAVE_OF_TERROR_DATA, "vision_duration", 0);
        if radius > 0 && ticks > 0 {
            self.add_fow_viewer(side, pos, radius, ticks);
        }
    }

    /// L20 Right talent (`steal_pct`): when Wave of Terror hits an enemy hero, Vengeful Spirit
    /// steals `steal_pct`% of the reduced armor and attack damage as a self-buff.
    pub(crate) fn on_wave_of_terror_hit_hero(&mut self, owner: Entity, victim: Entity) {
        if !self.alive(owner) || !self.is_hero(victim) || self.is_debuff_immune(victim) {
            return;
        }
        let lvl = usize::from(self.carried_level(owner, Ab::WAVE_OF_TERROR).max(1) - 1);
        let steal_pct = self.ab_int(owner, WAVE_OF_TERROR_DATA, "steal_pct", lvl);
        if steal_pct <= 0 {
            return;
        }
        let armor_red = self
            .ab_int(owner, WAVE_OF_TERROR_DATA, "armor_reduction", lvl)
            .abs();
        let atk_red = self
            .ab_int(owner, WAVE_OF_TERROR_DATA, "attack_reduction", lvl)
            .abs();
        let dur_ticks = self
            .ab_ticks(owner, WAVE_OF_TERROR_DATA, "AbilityDuration", lvl)
            .max(1);
        let stolen_armor_tenths = (armor_red * 10 * steal_pct / 100) as i16;
        let stolen_dmg_pct = (atk_red * steal_pct / 100) as i16;
        self.apply_ability_mod(
            owner,
            Mk::StatMod {
                effect: Ef::WAVE_OF_TERROR_BUFF,
                dispel: Dispel::Basic,
                stackable: false,
                delta: StatDelta {
                    armor_tenths: stolen_armor_tenths,
                    outgoing_damage_pct: stolen_dmg_pct,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
            },
            Some(owner),
            Ab::WAVE_OF_TERROR,
            Some(dur_ticks),
        );
        self.refresh_stats_of(owner);
    }

    /// R — Nether Swap: swaps positions with target hero (ally or enemy, not self), destroys
    /// trees at both destinations, grants a universal damage barrier (`damage` value for 10s)
    /// to caster (and ally if cast on ally), and deals Magical damage piercing BKB to enemy.
    pub(crate) fn cast_nether_swap(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, Ab::NETHER_SWAP, target, None, false) else {
            return false;
        };
        if uc.target == caster {
            return false;
        }
        let is_enemy = self.team.get(uc.target) != Some(&uc.side);
        let (Some(caster_pos), Some(target_pos)) = (self.pos(caster), self.pos(uc.target)) else {
            return false;
        };
        self.swap_nether_positions(caster, uc.target, caster_pos, target_pos);

        let amount = self.ab_int(caster, NETHER_SWAP_DATA, "damage", level);
        let shield_ticks = self
            .ab_ticks(caster, NETHER_SWAP_DATA, "damage_reduction_duration", level)
            .max(1);
        let shield = Mk::Barrier {
            effect: Ef::NETHER_SWAP_SHIELD,
            dispel: Dispel::Basic,
            kind: BarrierKind::All,
            remaining: amount,
        };
        if amount > 0 {
            self.apply_ability_mod(
                caster,
                shield,
                Some(caster),
                Ab::NETHER_SWAP,
                Some(shield_ticks),
            );
            self.refresh_stats_of(caster);
        }
        if is_enemy {
            self.cancel_action(uc.target);
            if amount > 0 {
                let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);
                self.hits.push_back(
                    Hit::spell(
                        Some(caster),
                        Some(Inflictor::Ability(Ab::NETHER_SWAP)),
                        uc.target,
                        amount,
                        Dk::Magical,
                        amp,
                    )
                    .with_pierces_immunity(true),
                );
            }
        } else if amount > 0 {
            self.apply_ability_mod(
                uc.target,
                shield,
                Some(caster),
                Ab::NETHER_SWAP,
                Some(shield_ticks),
            );
            self.refresh_stats_of(uc.target);
        }
        true
    }

    fn swap_nether_positions(
        &mut self,
        caster: Entity,
        target: Entity,
        caster_pos: Vec2,
        target_pos: Vec2,
    ) {
        self.fell_trees_along(caster_pos, caster_pos, NETHER_SWAP_TREE_RADIUS, caster);
        self.fell_trees_along(target_pos, target_pos, NETHER_SWAP_TREE_RADIUS, caster);
        for (unit, at) in [(caster, target_pos), (target, caster_pos)] {
            if let Some(transform) = self.transform.get_mut(unit) {
                transform.pos = at;
            }
            if let Some(route) = self.route.get_mut(unit) {
                *route = crate::game::Route::none();
            }
        }
    }

    /// Per-tick Vengeance Aura distribution for any carrier with `VENGEANCE_AURA` learned
    /// (AD-ready: keyed on `carried_level`, respects Break).
    pub(crate) fn tick_vengefulspirit(&mut self) {
        let carriers: Vec<(Entity, u8, Vec2, Team)> = self
            .entities
            .iter()
            .filter_map(|e| {
                let lvl = self.carried_level(e, Ab::VENGEANCE_AURA);
                if lvl == 0 || !self.can_emit_aura(e) || self.broken(e) {
                    return None;
                }
                // Regular illusions don't emit Vengeance Aura, but Scepter Strong Illusions do.
                if self.wears_illusion(e) && !self.is_vengeance_illusion(e) {
                    return None;
                }
                Some((e, lvl, self.pos(e)?, self.team.get(e).copied()?))
            })
            .collect();
        for (carrier, lvl_1, from, side) in carriers {
            let lvl = usize::from(lvl_1 - 1);
            let radius = self.ab_int(carrier, VENGEANCE_AURA_DATA, "aura_radius", lvl);
            let bonus = self.ab_int(carrier, VENGEANCE_AURA_DATA, "bonus_base_damage", lvl);
            let self_mult = self.ab_int(carrier, VENGEANCE_AURA_DATA, "self_multiplier", lvl);
            let self_bonus = (bonus * (100 + self_mult)) / 100;
            let reach = self.widened_of(carrier, radius);
            let allies: Vec<Entity> = self
                .entities
                .iter()
                .filter(|&u| {
                    self.alive(u)
                        && self.team.get(u) == Some(&side)
                        && self.is_hero(u)
                        && !self.stats.get(u).is_some_and(|s| s.invulnerable)
                        && self.pos(u).is_some_and(|p| p.within(from, reach))
                })
                .collect();
            for ally in allies {
                let pct = if ally == carrier { self_bonus } else { bonus };
                self.apply_ability_mod(
                    ally,
                    Mk::StatMod {
                        effect: Ef::VENGEANCE_AURA,
                        dispel: Dispel::No,
                        stackable: false,
                        delta: StatDelta {
                            damage_pct: pct as i16,
                            ..StatDelta::ZERO
                        },
                        flags: ModFlags::NONE,
                    },
                    Some(carrier),
                    Ab::VENGEANCE_AURA,
                    Some(VENGEANCE_AURA_LINGER_TICKS),
                );
            }
        }
    }

    /// Handles Vengeful Spirit's Retribution innate and Aghanim's Scepter Strong Illusion on death.
    /// Invoked AFTER `bury_seat` so `seats[idx].respawn_left` holds the real full respawn duration.
    pub(crate) fn on_hero_death_vengefulspirit(
        &mut self,
        fallen: Entity,
        killer: Option<Entity>,
        death_transform: Option<crate::game::Transform>,
    ) {
        if !self.is_real_hero(fallen) {
            return;
        }
        if self.carried_level(fallen, Ab::RETRIBUTION) > 0
            && let Some(killer) = killer.filter(|&unit| {
                self.alive(unit) && self.is_real_hero(unit) && self.foes(fallen, unit)
            })
        {
            self.mark_retribution_killer(fallen, killer);
        }
        let aura_level = self.carried_level(fallen, Ab::VENGEANCE_AURA);
        if aura_level > 0
            && self.has_scepter(fallen)
            && let Some(at) = death_transform
        {
            self.spawn_vengeance_illusion(fallen, at, usize::from(aura_level - 1));
        }
    }

    fn mark_retribution_killer(&mut self, fallen: Entity, killer: Entity) {
        self.clear_retribution_marks(fallen);
        self.apply_ability_mod(
            killer,
            Mk::StatMod {
                effect: Ef::RETRIBUTION_TRACKER,
                dispel: Dispel::No,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::NONE,
            },
            Some(fallen),
            Ab::RETRIBUTION,
            None,
        );
    }

    fn clear_retribution_marks(&mut self, source: Entity) {
        let entities = self.take_entity_snapshot();
        for target in entities.iter().copied() {
            self.remove_modifiers_where(target, crate::game::RemovalReason::Teardown, |held| {
                held.kind.effect_id() == Ef::RETRIBUTION_TRACKER && held.source == Some(source)
            });
        }
        self.recycle_entity_snapshot(entities);
    }

    fn spawn_vengeance_illusion(
        &mut self,
        fallen: Entity,
        at: crate::game::Transform,
        level: usize,
    ) {
        self.despawn_vengeance_illusions(fallen);
        let damage_bp = |key| self.ab_int(fallen, VENGEANCE_AURA_DATA, key, level).max(1) * 100;
        let lifetime_ticks = self
            .seat_of(fallen)
            .map_or(3000, |index| {
                self.seats[index].respawn_left.saturating_add(60)
            })
            .max(60);
        let Some(illusion) = self.spawn_illusion(IllusionSpec {
            owner: fallen,
            template_unit: fallen,
            pos: at.pos,
            facing: at.facing,
            dealt_bp: damage_bp("scepter_illusion_damage_out_pct"),
            taken_bp: damage_bp("scepter_illusion_damage_in_pct"),
            item_potency: ItemPotency::FULL,
            inflictor: Some(Inflictor::Ability(Ab::VENGEANCE_AURA)),
            lifetime: IllusionLifetime::OnIllusion(lifetime_ticks),
            bounty_override: Some((0, 0)),
            copy_hp_mana: false,
        }) else {
            return;
        };
        self.illusion
            .get_mut(illusion)
            .expect("spawn_illusion inserts Illusion")
            .strong = true;
        self.apply_ability_mod(
            illusion,
            Mk::StatMod {
                effect: Ef::VENGEANCE_HYBRID,
                dispel: Dispel::No,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::NONE,
            },
            Some(fallen),
            Ab::VENGEANCE_AURA,
            None,
        );
        self.refresh_stats_of(illusion);
        self.fill_pools(illusion);
        self.set_order(illusion, UnitOrder::Stand);
    }

    /// Returns the position of a living Vengeance Aura Scepter Strong Illusion owned by `seat`'s
    /// hero and despawns it so the hero respawns at the illusion's location.
    pub(crate) fn take_vengeance_illusion_respawn_pos(&mut self, seat: usize) -> Option<Vec2> {
        let hero = self.seats.get(seat)?.unit?;
        let ill = self.entities.iter().find(|&e| {
            self.alive(e)
                && self.is_vengeance_illusion(e)
                && self.illusion.get(e).is_some_and(|i| i.owner() == hero)
        })?;
        let pos = self.pos(ill)?;
        self.despawn(ill);
        Some(pos)
    }

    /// Returns the position of a living Vengeance Aura Scepter Strong Illusion for `seat` (for XP).
    pub(crate) fn vengeance_illusion_pos(&self, seat: usize) -> Option<Vec2> {
        let hero = self.seats.get(seat)?.unit?;
        let ill = self.entities.iter().find(|&e| {
            self.alive(e)
                && self.is_vengeance_illusion(e)
                && self.illusion.get(e).is_some_and(|i| i.owner() == hero)
        })?;
        self.pos(ill)
    }

    /// Bonus damage percentage from Retribution when `source` attacks/damages `target`.
    pub(crate) fn retribution_bonus_pct(
        source: Option<Entity>,
        target_mods: Option<&crate::game::Modifiers>,
        illusions: &crate::game::Table<crate::game::Illusion>,
    ) -> i32 {
        let Some(src) = source else {
            return 0;
        };
        let real_src = illusions.get(src).map_or(src, |i| i.owner());
        let marked = target_mods.is_some_and(|m| {
            m.active().any(|h| {
                h.kind.effect_id() == Ef::RETRIBUTION_TRACKER && h.source == Some(real_src)
            })
        });
        if marked {
            RETRIBUTION_DATA.value("bonus_damage").at(0).int().max(0)
        } else {
            0
        }
    }

    fn despawn_vengeance_illusions(&mut self, owner: Entity) {
        let olds: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&e| {
                self.is_vengeance_illusion(e)
                    && self.illusion.get(e).is_some_and(|i| i.owner() == owner)
            })
            .collect();
        for ill in olds {
            self.despawn(ill);
        }
    }

    pub(crate) fn teardown_vengefulspirit(&mut self, entity: Entity, full: bool) {
        if full {
            self.despawn_vengeance_illusions(entity);
            self.clear_retribution_marks(entity);
        }
    }
}

/// Computes a non-zero direction vector from `from` to `to`, falling back to `caster`'s facing.
pub(crate) fn direction_or_facing(world: &World, caster: Entity, from: Vec2, to: Vec2) -> Vec2 {
    let raw = to - from;
    if isqrt64(raw.length_squared()) > 0 {
        raw
    } else {
        let facing = world
            .transform
            .get(caster)
            .map_or(Angle::default(), |t| t.facing);
        point_ahead(Vec2::ZERO, facing, Fixed::ONE)
    }
}
