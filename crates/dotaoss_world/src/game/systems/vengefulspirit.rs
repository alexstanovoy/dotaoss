//! Vengeful Spirit (`npc_dota_hero_vengefulspirit`) abilities:
//! Magic Missile, Wave of Terror, Vengeance Aura (with Scepter Strong Illusion),
//! Retribution (innate), and Nether Swap.

use dotaoss_core::heroes::vengefulspirit::WAVE_OF_TERROR_DATA;
use dotaoss_core::heroes::vengefulspirit::data::{
    VENGEFULSPIRIT_COMMAND_AURA_V as VENGEANCE_AURA_V,
    VENGEFULSPIRIT_MAGIC_MISSILE_V as MAGIC_MISSILE_V,
    VENGEFULSPIRIT_NETHER_SWAP_V as NETHER_SWAP_V, VENGEFULSPIRIT_RETRIBUTION_V as RETRIBUTION_V,
    VENGEFULSPIRIT_WAVE_OF_TERROR_V as WAVE_OF_TERROR_V,
};
use dotaoss_core::{
    BarrierKind, Dispel, ItemPotency, Laying, ModFlags, ModifierKind as Mk, isqrt64, point_ahead,
    rules,
};
use dotaoss_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target, Team, Vec2,
};

use super::illusion::{IllusionLifetime, IllusionSpec};
use crate::engine::Entity;
use crate::game::{
    Hit, Modifier, ModifierTable, Prefer, TrackingPayload, TrackingProjectile, UnitOrder,
    WaveSpell, World,
};

/// Tree destruction radius at Nether Swap destinations (matches Dota 7.42).
const NETHER_SWAP_TREE_RADIUS: i32 = 300;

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
        let speed = self.lv_int(caster, &MAGIC_MISSILE_V.magic_missile_speed, level);
        let damage = self.lv_int(caster, &MAGIC_MISSILE_V.magic_missile_damage, level);
        let stun_ticks = self
            .lv_ticks(caster, &MAGIC_MISSILE_V.magic_missile_stun, level)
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
    pub(crate) fn magic_missile_impact(&mut self, proj: TrackingProjectile) {
        let TrackingPayload::SpellHit {
            damage,
            damage_kind,
            stun_ticks,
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
                self.hits.push_back(Hit::spell_damage(
                    Some(proj.owner),
                    Some(Inflictor::Ability(Ab::MAGIC_MISSILE)),
                    target,
                    damage,
                    damage_kind,
                ));
            }
            if stun_ticks > 0 {
                self.apply_ability_stat_mod(
                    target,
                    Mk::Stunned,
                    Some(proj.owner),
                    Ab::MAGIC_MISSILE,
                    Some(u32::from(stun_ticks)),
                );
            }
        }

        self.bounce_magic_missile(proj);
    }

    /// Has a Shard's first missile leap on from its target, be it hit or shielded by Linken's.
    pub(crate) fn bounce_magic_missile(&mut self, mut proj: TrackingProjectile) {
        let TrackingPayload::SpellHit {
            ref mut blockable,
            reflected,
            source_team: side,
            ..
        } = proj.payload
        else {
            return;
        };
        if !*blockable || reflected || !self.has_shard(proj.owner) {
            return;
        }
        *blockable = false;
        let level = usize::from(self.carried_level(proj.owner, Ab::MAGIC_MISSILE).max(1) - 1);
        let range = self.lv_int(proj.owner, &MAGIC_MISSILE_V.ability_cast_range, level);
        let range = self.reach_of(proj.owner, range);
        let percent = self.lv_int(proj.owner, &MAGIC_MISSILE_V.bounce_range_pct, level);
        let radius = (i64::from(range) * i64::from(percent) / 100) as i32;
        let center = self.pos(proj.target).unwrap_or(proj.last_pos);
        let next = self
            .enemy_area_query(proj.owner, center, crate::game::Radius::aoe(radius), true)
            .and_then(|query| {
                self.acquire_where(proj.owner, query, Prefer::HeroThenNearest, |entity| {
                    entity != proj.target
                })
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
            .lv_int(caster, &WAVE_OF_TERROR_V.wave_speed, level)
            .max(1);
        let width = self.lv_int(caster, &WAVE_OF_TERROR_V.wave_width, level);
        let damage = self.lv_int(caster, &WAVE_OF_TERROR_V.damage, level);
        let dur_ticks = self
            .lv_ticks(caster, &WAVE_OF_TERROR_V.ability_duration, level)
            .max(1);
        let base_range = WAVE_OF_TERROR_DATA
            .cast_range
            .first()
            .copied()
            .unwrap_or(1400);
        let range = self.reach_of(caster, base_range);

        let debuff = Mk::stat_mod(
            Ef::WAVE_OF_TERROR,
            self.laid_stat(Ef::WAVE_OF_TERROR, caster, level).delta,
            ModFlags::NONE,
        );
        let mut spell = WaveSpell::magical(Ab::WAVE_OF_TERROR, damage);
        spell.modifier = Some((debuff, dur_ticks));
        let radius = self
            .ability_reach(caster, Ab::WAVE_OF_TERROR, width)
            .to_int();
        self.spawn_spell_wave(
            caster,
            (from, to, side),
            (range.max(1), speed),
            (radius, radius),
            spell,
            true,
        );
        true
    }

    /// Grants vision along a moving Wave of Terror projectile.
    pub(crate) fn on_wave_of_terror_step(&mut self, owner: Entity, side: Team, pos: Vec2) {
        let radius = self.lv_aoe(owner, &WAVE_OF_TERROR_V.vision_aoe, 0);
        let ticks = self.lv_ticks(owner, &WAVE_OF_TERROR_V.vision_duration, 0);
        if radius > 0 && ticks > 0 {
            self.add_fow_viewer(side, pos, radius, ticks);
        }
    }

    /// L20 Right talent (`steal_pct`): as Wave of Terror comes to an enemy hero, and before it takes
    /// anything off him, Vengeful Spirit gains `steal_pct`% of his whole points of armor and of his
    /// attack damage.
    pub(crate) fn on_wave_of_terror_hit_hero(&mut self, owner: Entity, victim: Entity) {
        if !self.alive(owner) || !self.is_hero(victim) || self.blocks_instant_effect(victim, false)
        {
            return;
        }
        let lvl = usize::from(self.carried_level(owner, Ab::WAVE_OF_TERROR).max(1) - 1);
        let steal_pct = self.lv_int(owner, &WAVE_OF_TERROR_V.steal_pct, lvl);
        if steal_pct <= 0 {
            return;
        }
        let Some(stats) = self.stats.get(victim) else {
            return;
        };
        let has = [
            stats.armor.to_int().max(0),
            stats.damage + stats.damage_spread / 2,
        ];
        let stolen = {
            let values = self.caster_values(owner);
            let laying = Laying::new(lvl, &values).with_kept(&has);
            Self::effect_stat(Ef::WAVE_OF_TERROR_BUFF, &laying)
        };
        let dur_ticks = self
            .lv_ticks(owner, &WAVE_OF_TERROR_V.ability_duration, lvl)
            .max(1);
        self.put_stat_modifier(
            owner,
            Modifier::from_delta(
                Mk::stat_mod_stackable(Ef::WAVE_OF_TERROR_BUFF, stolen.delta, ModFlags::NONE),
                Some(owner),
                Some(Inflictor::Ability(Ab::WAVE_OF_TERROR)),
                Some(dur_ticks),
            )
            .with_cached_radius(Some(stolen.armor.raw)),
        );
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
        if !self.swap_positions(caster, uc.target, NETHER_SWAP_TREE_RADIUS) {
            return false;
        }

        let amount = self.lv_int(caster, &NETHER_SWAP_V.damage, level);
        let shield_ticks = self
            .lv_ticks(caster, &NETHER_SWAP_V.damage_reduction_duration, level)
            .max(1);
        let shield = Mk::Barrier {
            effect: Ef::NETHER_SWAP_SHIELD,
            dispel: Dispel::Basic,
            kind: BarrierKind::All,
            remaining: amount,
        };
        if amount > 0 {
            self.apply_ability_stat_mod(
                caster,
                shield,
                Some(caster),
                Ab::NETHER_SWAP,
                Some(shield_ticks),
            );
        }
        if is_enemy {
            self.cancel_action(uc.target);
            if amount > 0 {
                self.hits.push_back(
                    Hit::spell_damage(
                        Some(caster),
                        Some(Inflictor::Ability(Ab::NETHER_SWAP)),
                        uc.target,
                        amount,
                        Dk::Magical,
                    )
                    .with_pierces_immunity(true),
                );
            }
        } else if amount > 0 {
            self.apply_ability_stat_mod(
                uc.target,
                shield,
                Some(caster),
                Ab::NETHER_SWAP,
                Some(shield_ticks),
            );
        }
        true
    }

    /// Per-tick Vengeance Aura distribution for any carrier with `VENGEANCE_AURA` learned
    /// (AD-ready: keyed on `carried_level`, respects Break).
    #[inline(never)]
    pub(crate) fn tick_vengefulspirit(&mut self) {
        let carriers: Vec<(Entity, u8, Vec2, Team)> = self
            .entities
            .iter()
            .filter_map(|e| {
                let lvl = self.carried_level(e, Ab::VENGEANCE_AURA);
                if lvl == 0 || !self.can_emit_aura(e) || !self.passive_active(e, Ab::VENGEANCE_AURA)
                {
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
            let radius = self.lv_int(carrier, &VENGEANCE_AURA_V.aura_radius, lvl);
            let [others, own] = [false, true].map(|on_caster| {
                let values = self.caster_values(carrier);
                let laying = Laying::new(lvl, &values).with_on_caster(on_caster);
                Self::effect_stat(Ef::VENGEANCE_AURA, &laying).delta
            });
            let reach = self.ability_reach(carrier, Ab::VENGEANCE_AURA, radius);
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
                let bonus = if ally == carrier { own } else { others };
                self.apply_ability_mod(
                    ally,
                    Mk::stat_mod(Ef::VENGEANCE_AURA, bonus, ModFlags::NONE),
                    Some(carrier),
                    Ab::VENGEANCE_AURA,
                    Some(rules::AURA_LINGER_TICKS),
                );
            }
        }
    }

    /// Marks the enemy hero that brought a hero with Retribution down.
    pub(crate) fn mark_retribution_on_fall(
        &mut self,
        fall: &crate::game::FallenBody,
        killer: Option<Entity>,
    ) {
        let fallen = fall.root;
        if self.is_primary_hero(fallen)
            && self.carried_level(fallen, Ab::RETRIBUTION) > 0
            && let Some(killer) = killer.filter(|&unit| {
                self.alive(unit) && self.is_non_illusion_hero(unit) && self.foes(fallen, unit)
            })
        {
            self.mark_retribution_killer(fallen, killer);
        }
    }

    /// Handles Vengeful Spirit's Aghanim's Scepter Strong Illusion on death.
    /// Invoked AFTER `bury_seat` so `seats[idx].respawn_left` holds the real full respawn duration.
    #[inline(never)]
    pub(crate) fn on_hero_death_vengefulspirit(
        &mut self,
        fall: &crate::game::FallenBody,
        death_transform: Option<crate::game::Transform>,
    ) {
        if !self.is_primary_hero(fall.root) {
            return;
        }
        let fallen = fall.root;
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
            Mk::state(Ef::RETRIBUTION_TRACKER, ModFlags::NONE),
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
        let damage_bp = |value| self.lv_int(fallen, value, level).max(1) * 100;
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
            dealt_bp: damage_bp(&VENGEANCE_AURA_V.scepter_illusion_damage_out_pct),
            taken_bp: damage_bp(&VENGEANCE_AURA_V.scepter_illusion_damage_in_pct),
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
        self.set_illusion_full_vision(illusion);
        self.apply_ability_stat_mod(
            illusion,
            Mk::state(Ef::VENGEANCE_HYBRID, ModFlags::NONE),
            Some(fallen),
            Ab::VENGEANCE_AURA,
            None,
        );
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
            RETRIBUTION_V.bonus_damage.at(0).int().max(0)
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

    #[inline(never)]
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

/// Whether `book` carries Vengeful Spirit's Retribution innate (counts as melee for items).
pub(crate) fn counts_as_melee_book(book: Option<&crate::game::AbilityBook>) -> bool {
    book.is_some_and(|b| {
        b.slots
            .iter()
            .any(|s| s.id == Ab::RETRIBUTION && s.level > 0)
    })
}

/// The armor Wave of Terror stole, if `held` is what it gives: a quarter of a hero's is finer than
/// the tenths a delta holds.
pub(super) fn stolen_armor(held: &Modifier, modifiers: &ModifierTable) -> Option<Fixed> {
    if held.effect_id() != Ef::WAVE_OF_TERROR_BUFF {
        return None;
    }
    modifiers.cached_radius(held).map(Fixed::from_raw)
}
