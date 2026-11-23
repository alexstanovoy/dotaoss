//! Queen of Pain's abilities: Shadow Strike, Blink, Scream of Pain, Sonic Wave, and Succubus.

use bota_core::{
    Control, ModifierKind, Talent, ability_def, clamp_to_map, facing_towards, move_towards, rules,
};
use bota_proto::{
    AbilityId, DamageKind, EffectId, EventKind, Fixed, Inflictor, Target, UnitKind, Vec2,
};

use crate::engine::Entity;
use crate::game::{
    Event, EventVisibility, Hit, HitEffect, Modifier, QopDagger, ScreamBolt, SonicWave, Transform,
    World, wire_id,
};

/// Maximum units one Sonic Wave cone can record as struck (bounded safety cap).
const MAX_SONIC_WAVE_STRUCK: usize = 128;

impl World {
    /// Casts Shadow Strike at `target` (unit target; Aghanim's Scepter also throws daggers at
    /// nearby enemies within `aoe_radius`).
    pub(crate) fn cast_shadow_strike(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        if level >= rules::SHADOW_STRIKE_INITIAL_DAMAGE.len() || !self.alive(caster) {
            return false;
        }
        let Target::Unit(id) = target else {
            return false;
        };
        let Some(on) = self.of_wire(id).filter(|on| self.alive(*on)) else {
            return false;
        };
        let (Some(from), Some(target_pos), Some(side), Some(kind)) = (
            self.pos(caster),
            self.pos(on),
            self.team.get(caster).copied(),
            self.kind.get(on).copied(),
        ) else {
            return false;
        };
        let Some(def) = ability_def(AbilityId::SHADOW_STRIKE) else {
            return false;
        };
        if !self.hostile(caster, on)
            || !self.can_see_of(caster, on)
            || !def.targets.takes(kind, false)
            || !self.spell_reaches(AbilityId::SHADOW_STRIKE, on)
            || self.stats.get(on).is_none_or(|s| s.invulnerable)
        {
            return false;
        }
        let initial_damage = rules::SHADOW_STRIKE_INITIAL_DAMAGE[level];
        let dot_damage = rules::SHADOW_STRIKE_DOT_DAMAGE[level];
        let slow_pct = rules::SHADOW_STRIKE_SLOW_PCT[level].unsigned_abs().min(100) as u8;
        let interval_ticks = self
            .talented(caster, rules::SHADOW_STRIKE_INTERVAL_VALUE, level)
            .secs()
            .ticks()
            .clamp(1, u32::from(u16::MAX)) as u16;
        let scepter_scream = self
            .talented(caster, rules::SHADOW_STRIKE_GENERATE_SCREAM_VALUE, level)
            .int()
            > 0;
        let base_aoe = self
            .talented(caster, rules::SHADOW_STRIKE_AOE_VALUE, level)
            .int();
        let damage_amp_bp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);

        let spawn_dagger = |world: &mut World, victim: Entity, victim_pos: Vec2, primary: bool| {
            let missile = world.spawn();
            world.set_team(missile, side);
            world.transform.insert(
                missile,
                Transform {
                    pos: from,
                    facing: facing_towards(from, victim_pos),
                },
            );
            world.qop_dagger.insert(
                missile,
                QopDagger {
                    owner: caster,
                    target: victim,
                    last_pos: victim_pos,
                    speed: rules::SHADOW_STRIKE_PROJECTILE_SPEED,
                    initial_damage,
                    dot_damage,
                    slow_pct,
                    duration_ticks: rules::SHADOW_STRIKE_DURATION_TICKS,
                    interval_ticks,
                    damage_amp_bp,
                    primary,
                    scepter_scream,
                    source_team: side,
                },
            );
        };

        spawn_dagger(self, on, target_pos, true);
        if base_aoe > 0 {
            let radius = self.widened_of(caster, base_aoe);
            let entities = self.take_entity_snapshot();
            for other in entities.iter().copied() {
                if other == on
                    || !self.alive(other)
                    || !self.hostile(caster, other)
                    || !self.can_see_of(caster, other)
                {
                    continue;
                }
                let Some(other_kind) = self.kind.get(other).copied() else {
                    continue;
                };
                if !def.targets.takes(other_kind, false)
                    || !self.spell_reaches(AbilityId::SHADOW_STRIKE, other)
                    || self.stats.get(other).is_none_or(|s| s.invulnerable)
                {
                    continue;
                }
                if let Some(pos) = self.pos(other)
                    && target_pos.within(pos, radius)
                {
                    spawn_dagger(self, other, pos, false);
                }
            }
            self.recycle_entity_snapshot(entities);
        }
        true
    }

    /// Advances all in-flight Shadow Strike daggers by one tick.
    pub(crate) fn tick_qop_daggers(&mut self) {
        let entities = self.take_entity_snapshot();
        for entity in entities.iter().copied() {
            let Some(mut dagger) = self.qop_dagger.get(entity).copied() else {
                continue;
            };
            if self.alive(dagger.target)
                && let Some(pos) = self.pos(dagger.target)
            {
                dagger.last_pos = pos;
            }
            let step = Fixed::from_ratio(dagger.speed, rules::TICKS_PER_SECOND as i32);
            let Some(next) = self.transform.get_mut(entity).map(|at| {
                let next = move_towards(at.pos, dagger.last_pos, step);
                at.facing = facing_towards(at.pos, dagger.last_pos);
                at.pos = next;
                next
            }) else {
                self.qop_dagger.remove(entity);
                self.discard(entity);
                continue;
            };
            if next == dagger.last_pos {
                self.qop_dagger_impact(entity, dagger);
                self.qop_dagger.remove(entity);
                self.discard(entity);
            } else {
                self.qop_dagger.insert(entity, dagger);
            }
        }
        self.recycle_entity_snapshot(entities);
    }

    /// Disjoints any in-flight Shadow Strike daggers targeting `unit`.
    pub(crate) fn disjoint_qop_daggers(&mut self, unit: Entity) {
        let entities = self.take_entity_snapshot();
        for entity in entities.iter().copied() {
            if self
                .qop_dagger
                .get(entity)
                .is_some_and(|d| d.target == unit)
            {
                self.qop_dagger.remove(entity);
                self.discard(entity);
            }
        }
        self.recycle_entity_snapshot(entities);
    }

    /// Resolves a Shadow Strike dagger arriving at its target.
    fn qop_dagger_impact(&mut self, missile: Entity, dagger: QopDagger) {
        let with = Inflictor::Ability(AbilityId::SHADOW_STRIKE);
        let visible_to = self.who_may_know(dagger.target, None);
        if visible_to != EventVisibility::Nobody {
            self.events.push(Event::Fact {
                kind: EventKind::Landed {
                    inflictor: with,
                    caster: Some(wire_id(dagger.owner)),
                    at: dagger.last_pos,
                    missile: Some(wire_id(missile)),
                },
                visible_to,
                gold_hidden_from: None,
                source_told_to: self.who_may_name(Some(dagger.owner)),
            });
        }
        if !self.alive(dagger.target) {
            return;
        }
        if self
            .stats
            .get(dagger.target)
            .is_none_or(|s| s.invulnerable || s.spell_immune)
        {
            return;
        }
        if dagger.primary
            && let Some(activation) = super::spell_block::absorb(
                dagger.target,
                dagger.source_team,
                &mut self.abilities,
                &self.stats,
                &self.modifiers,
                &self.team,
                self.wtf,
            )
        {
            self.tell_ability_triggered(activation.unit, activation.ability);
            return;
        }

        // Re-applying Shadow Strike on an enemy hero with Scepter triggers Scream of Pain.
        let already_struck_scepter = self.modifiers.get(dagger.target).is_some_and(|mods| {
            mods.active().any(|held| {
                matches!(
                    held.kind,
                    ModifierKind::ShadowStrike {
                        scepter_scream: true,
                        ..
                    }
                )
            })
        });
        if (already_struck_scepter || dagger.scepter_scream)
            && self.modifiers.get(dagger.target).is_some_and(|mods| {
                mods.active()
                    .any(|held| matches!(held.kind, ModifierKind::ShadowStrike { .. }))
            })
        {
            self.emit_scepter_shadow_strike_scream(dagger.owner, dagger.target);
        }

        self.hits.push_back(Hit {
            proc: None,
            blockable_source_team: None,
            source: Some(dagger.owner),
            inflictor: Some(with),
            target: dagger.target,
            amount: dagger.initial_damage,
            kind: DamageKind::Magical,
            damage_amp_bp: dagger.damage_amp_bp,
            attack: false,
            spell: true,
            striker: None,
            pierces: false,
            uphill: false,
            effect: HitEffect::None,
            laid: crate::game::Laid::NONE,
            removal: false,
            spares: false,
            riders: crate::game::Riders::NONE,
            category: crate::game::Category::Plain,
        });

        self.put_modifier(
            dagger.target,
            Modifier::new(
                ModifierKind::ShadowStrike {
                    slow_pct: dagger.slow_pct,
                    tick_damage: dagger.dot_damage,
                    interval_ticks: dagger.interval_ticks,
                    since: self.tick,
                    scepter_scream: dagger.scepter_scream,
                    damage_amp_bp: dagger.damage_amp_bp,
                },
                Some(dagger.owner),
                Some(with),
                Some(dagger.duration_ticks),
            ),
        );
        self.refresh_stats_of(dagger.target);
    }

    /// Deals one periodic magical DoT beat of Shadow Strike.
    pub(crate) fn push_qop_shadow_strike_tick(
        &mut self,
        source: Option<Entity>,
        target: Entity,
        amount: i32,
        damage_amp_bp: i32,
    ) {
        if amount <= 0 || !self.alive(target) {
            return;
        }
        if self
            .stats
            .get(target)
            .is_some_and(|s| s.invulnerable || s.spell_immune)
        {
            return;
        }
        self.hits.push_back(Hit {
            proc: None,
            blockable_source_team: None,
            source,
            inflictor: Some(Inflictor::Ability(AbilityId::SHADOW_STRIKE)),
            target,
            amount,
            kind: DamageKind::Magical,
            damage_amp_bp,
            attack: false,
            spell: true,
            striker: None,
            pierces: false,
            uphill: false,
            effect: HitEffect::None,
            laid: crate::game::Laid::NONE,
            removal: false,
            spares: false,
            riders: crate::game::Riders::NONE,
            category: crate::game::Category::Plain,
        });
    }

    /// Emits a Scream of Pain centered on `origin_hero` at Queen of Pain's current Scream of Pain
    /// level (if learned >= 1), triggered by Aghanim's Scepter Shadow Strike ending/dispelled/re-applied
    /// on a living non-illusion hero.
    pub(crate) fn emit_scepter_shadow_strike_scream(
        &mut self,
        caster: Entity,
        origin_hero: Entity,
    ) {
        if !self.alive(origin_hero)
            || self.kind.get(origin_hero) != Some(&UnitKind::Hero)
            || self.wears_illusion(origin_hero)
        {
            return;
        }
        let scream_level = self.carried_level(caster, AbilityId::SCREAM_OF_PAIN);
        if scream_level == 0 {
            return;
        }
        let Some(center) = self.pos(origin_hero) else {
            return;
        };
        let level_idx = usize::from(scream_level - 1);
        self.launch_scream_of_pain(caster, center, level_idx, false);
    }

    /// Bonus attack speed granted by Queen of Pain's L10 talent (`+35`) when attacking a unit
    /// afflicted by Shadow Strike.
    pub(crate) fn shadow_strike_attack_speed_bonus(
        &self,
        attacker: Entity,
        target: Option<Entity>,
    ) -> i32 {
        let Some(target) = target else {
            return 0;
        };
        let has_talent = self
            .abilities
            .get(attacker)
            .is_some_and(|book| book.has_talent(Talent::ShadowStrikeAttackSpeed));
        if !has_talent {
            return 0;
        }
        let struck = self.modifiers.get(target).is_some_and(|mods| {
            mods.active()
                .any(|held| matches!(held.kind, ModifierKind::ShadowStrike { .. }))
        });
        if struck {
            self.talented(attacker, rules::SHADOW_STRIKE_ATTACK_SPEED_VALUE, 0)
                .int()
        } else {
            0
        }
    }

    /// Casts Queen of Pain's Blink to `target`, disjointing projectiles and (with Aghanim's Shard)
    /// releasing sonic booms at both departure and arrival positions.
    pub(crate) fn cast_qop_blink(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        if level >= rules::QOP_BLINK_RANGE.len() || !self.alive(caster) || self.rooted(caster) {
            return false;
        }
        let Target::Pos(pos) = target else {
            return false;
        };
        let Some(from) = self.pos(caster) else {
            return false;
        };
        let max_range = self.reach_of(caster, rules::QOP_BLINK_RANGE[level]);
        let min_range = rules::QOP_BLINK_MIN_RANGE;
        let aim = if from == pos {
            let facing = self
                .transform
                .get(caster)
                .map_or(bota_proto::Angle::default(), |t| t.facing);
            clamp_to_map(bota_core::point_ahead(
                from,
                facing,
                rules::units(min_range),
            ))
        } else if !from.within(pos, rules::units(max_range)) {
            clamp_to_map(move_towards(from, pos, rules::units(max_range)))
        } else if from.within(pos, rules::units(min_range)) {
            clamp_to_map(move_towards(from, pos, rules::units(min_range)))
        } else {
            clamp_to_map(pos)
        };
        let Some(landing) = self.open_ground_back(caster, from, aim) else {
            return false;
        };

        let shard_damage = self
            .talented(caster, rules::QOP_BLINK_SHARD_DAMAGE_VALUE, level)
            .int();
        let shard_silence_ticks = self
            .talented(caster, rules::QOP_BLINK_SHARD_DURATION_VALUE, level)
            .secs()
            .ticks();
        let shard_aoe_base = self
            .talented(caster, rules::QOP_BLINK_SHARD_AOE_VALUE, level)
            .int();
        let has_shard_boom = shard_damage > 0 && shard_aoe_base > 0;

        if has_shard_boom {
            self.emit_blink_shard_boom(
                caster,
                from,
                shard_aoe_base,
                shard_damage,
                shard_silence_ticks,
            );
        }

        if let Some(transform) = self.transform.get_mut(caster) {
            transform.pos = landing;
            transform.facing = facing_towards(from, landing);
        }
        self.disjoint(caster);

        if has_shard_boom {
            self.emit_blink_shard_boom(
                caster,
                landing,
                shard_aoe_base,
                shard_damage,
                shard_silence_ticks,
            );
        }
        true
    }

    /// Deals Aghanim's Shard Blink burst damage and silence in `base_aoe` around `center`.
    fn emit_blink_shard_boom(
        &mut self,
        caster: Entity,
        center: Vec2,
        base_aoe: i32,
        damage: i32,
        silence_ticks: u32,
    ) {
        let radius = self.widened_of(caster, base_aoe);
        let damage_amp_bp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);
        let with = Inflictor::Ability(AbilityId::QOP_BLINK);
        let entities = self.take_entity_snapshot();
        for victim in entities.iter().copied() {
            if !self.alive(victim) || !self.hostile_unseen(caster, victim) {
                continue;
            }
            let Some(kind) = self.kind.get(victim).copied() else {
                continue;
            };
            if !bota_core::TargetFilter::ENEMY_HEROES_AND_BASIC.takes(kind, false) {
                continue;
            }
            if self
                .stats
                .get(victim)
                .is_none_or(|s| s.invulnerable || s.spell_immune)
            {
                continue;
            }
            let Some(pos) = self.pos(victim) else {
                continue;
            };
            if !center.within(pos, radius) {
                continue;
            }
            self.hits.push_back(Hit {
                proc: None,
                blockable_source_team: None,
                source: Some(caster),
                inflictor: Some(with),
                target: victim,
                amount: damage,
                kind: DamageKind::Magical,
                damage_amp_bp,
                attack: false,
                spell: true,
                striker: None,
                pierces: false,
                uphill: false,
                effect: HitEffect::None,
                laid: crate::game::Laid::NONE,
                removal: false,
                spares: false,
                riders: crate::game::Riders::NONE,
                category: crate::game::Category::Plain,
            });
            if silence_ticks > 0 {
                self.put_modifier(
                    victim,
                    Modifier::new(
                        ModifierKind::Control {
                            control: Control::Silence,
                            effect: EffectId::SILENCED,
                        },
                        Some(caster),
                        Some(with),
                        Some(silence_ticks),
                    ),
                );
            }
        }
        self.recycle_entity_snapshot(entities);
    }

    /// Casts Scream of Pain (instant radial shriek launching non-disjointable homing projectiles).
    pub(crate) fn cast_scream_of_pain(&mut self, caster: Entity, level: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let Some(from) = self.pos(caster) else {
            return false;
        };
        self.launch_scream_of_pain(caster, from, level, true);
        true
    }

    /// Launches Scream of Pain projectiles from `center` against all enemy heroes & basic units
    /// in radius (including invisible units, excluding invulnerable/hidden).
    fn launch_scream_of_pain(
        &mut self,
        caster: Entity,
        center: Vec2,
        level: usize,
        reflect_to_self: bool,
    ) {
        let Some(side) = self.team.get(caster).copied() else {
            return;
        };
        let radius = self.widened_of(caster, rules::SCREAM_OF_PAIN_RADIUS);
        let damage = self
            .talented(caster, rules::SCREAM_OF_PAIN_DAMAGE_VALUE, level)
            .int();
        let damage_amp_bp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);
        let entities = self.take_entity_snapshot();
        for victim in entities.iter().copied() {
            if !self.alive(victim) || !self.hostile_unseen(caster, victim) {
                continue;
            }
            let Some(kind) = self.kind.get(victim).copied() else {
                continue;
            };
            if !bota_core::TargetFilter::ENEMY_HEROES_AND_BASIC.takes(kind, false) {
                continue;
            }
            // Hits invisible units too (hostile_unseen), but skips invulnerable/hidden.
            if self.stats.get(victim).is_none_or(|s| s.invulnerable) {
                continue;
            }
            let Some(victim_pos) = self.pos(victim) else {
                continue;
            };
            if !center.within(victim_pos, radius) {
                continue;
            }
            let missile = self.spawn();
            self.set_team(missile, side);
            self.transform.insert(
                missile,
                Transform {
                    pos: center,
                    facing: facing_towards(center, victim_pos),
                },
            );
            self.scream_bolt.insert(
                missile,
                ScreamBolt {
                    owner: caster,
                    target: victim,
                    last_pos: victim_pos,
                    speed: rules::SCREAM_OF_PAIN_PROJECTILE_SPEED,
                    damage,
                    damage_amp_bp,
                    reflect_to_self,
                },
            );
        }
        self.recycle_entity_snapshot(entities);
    }

    /// Advances all in-flight Scream of Pain projectiles by one tick (non-disjointable).
    pub(crate) fn tick_scream_bolts(&mut self) {
        let entities = self.take_entity_snapshot();
        for entity in entities.iter().copied() {
            let Some(mut bolt) = self.scream_bolt.get(entity).copied() else {
                continue;
            };
            if self.alive(bolt.target)
                && let Some(pos) = self.pos(bolt.target)
            {
                bolt.last_pos = pos;
            }
            let step = Fixed::from_ratio(bolt.speed, rules::TICKS_PER_SECOND as i32);
            let Some(next) = self.transform.get_mut(entity).map(|at| {
                let next = move_towards(at.pos, bolt.last_pos, step);
                at.facing = facing_towards(at.pos, bolt.last_pos);
                at.pos = next;
                next
            }) else {
                self.scream_bolt.remove(entity);
                self.discard(entity);
                continue;
            };
            if next == bolt.last_pos {
                self.scream_bolt_impact(entity, bolt);
                self.scream_bolt.remove(entity);
                self.discard(entity);
            } else {
                self.scream_bolt.insert(entity, bolt);
            }
        }
        self.recycle_entity_snapshot(entities);
    }

    /// Resolves a Scream of Pain projectile landing on its target.
    fn scream_bolt_impact(&mut self, missile: Entity, bolt: ScreamBolt) {
        let with = Inflictor::Ability(AbilityId::SCREAM_OF_PAIN);
        let visible_to = self.who_may_know(bolt.target, None);
        if visible_to != EventVisibility::Nobody {
            self.events.push(Event::Fact {
                kind: EventKind::Landed {
                    inflictor: with,
                    caster: Some(wire_id(bolt.owner)),
                    at: bolt.last_pos,
                    missile: Some(wire_id(missile)),
                },
                visible_to,
                gold_hidden_from: None,
                source_told_to: self.who_may_name(Some(bolt.owner)),
            });
        }
        if !self.alive(bolt.target) {
            return;
        }
        if self
            .stats
            .get(bolt.target)
            .is_none_or(|s| s.invulnerable || s.spell_immune)
        {
            return;
        }
        self.hits.push_back(Hit {
            proc: None,
            blockable_source_team: None,
            source: Some(bolt.owner),
            inflictor: Some(with),
            target: bolt.target,
            amount: bolt.damage,
            kind: DamageKind::Magical,
            damage_amp_bp: bolt.damage_amp_bp,
            attack: false,
            spell: true,
            striker: None,
            pierces: false,
            uphill: false,
            effect: HitEffect::None,
            laid: crate::game::Laid::NONE,
            removal: false,
            spares: false,
            riders: crate::game::Riders::NONE,
            category: crate::game::Category::Plain,
        });

        // 7.42 Self-Reflect: 25% of pre-reduction damage dealt to real enemy heroes (not illusions)
        // is reflected back to Queen of Pain as non-lethal reflected damage (no lifesteal).
        if bolt.reflect_to_self
            && self.kind.get(bolt.target) == Some(&UnitKind::Hero)
            && !self.wears_illusion(bolt.target)
            && self.alive(bolt.owner)
            && !self
                .stats
                .get(bolt.owner)
                .is_some_and(|s| s.invulnerable || s.spell_immune)
        {
            let reflected = bolt.damage * rules::SCREAM_OF_PAIN_SELF_REFLECT_PCT / 100;
            if reflected > 0 {
                self.push_sparing_reflected_hit(
                    Some(bolt.owner),
                    bolt.owner,
                    reflected,
                    DamageKind::Magical,
                    Some(with),
                );
            }
        }
    }

    /// Casts Sonic Wave towards `target` (directional expanding cone, Pure damage, pierces BKB).
    pub(crate) fn cast_sonic_wave(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let Target::Pos(spot) = target else {
            return false;
        };
        let (Some(from), Some(side)) = (self.pos(caster), self.team.get(caster).copied()) else {
            return false;
        };
        let dx = i64::from(spot.x.raw) - i64::from(from.x.raw);
        let dy = i64::from(spot.y.raw) - i64::from(from.y.raw);
        let dist_sq = dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy));
        let (dir_x_milli, dir_y_milli, facing) = if dist_sq > 0 {
            let len = ((dist_sq as u64).isqrt() as i64).max(1);
            (
                (dx.saturating_mul(1000) / len).clamp(-1000, 1000) as i32,
                (dy.saturating_mul(1000) / len).clamp(-1000, 1000) as i32,
                facing_towards(from, spot),
            )
        } else {
            let facing = self
                .transform
                .get(caster)
                .map_or(bota_proto::Angle::default(), |t| t.facing);
            let ahead = bota_core::point_ahead(from, facing, rules::units(1000));
            let fdx = i64::from(ahead.x.raw) - i64::from(from.x.raw);
            let fdy = i64::from(ahead.y.raw) - i64::from(from.y.raw);
            let flen = ((fdx
                .saturating_mul(fdx)
                .saturating_add(fdy.saturating_mul(fdy)) as u64)
                .isqrt() as i64)
                .max(1);
            (
                (fdx.saturating_mul(1000) / flen).clamp(-1000, 1000) as i32,
                (fdy.saturating_mul(1000) / flen).clamp(-1000, 1000) as i32,
                facing,
            )
        };

        let aoe_bonus = self.aoe_bonus_of(caster);
        let final_aoe = bota_core::widened(rules::SONIC_WAVE_FINAL_AOE, aoe_bonus);
        let knockback_distance =
            bota_core::widened(rules::SONIC_WAVE_KNOCKBACK_DISTANCE, aoe_bonus);
        let total_damage = self
            .talented(caster, rules::SONIC_WAVE_DAMAGE_VALUE, level)
            .int();
        let damage_amp_bp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Pure);
        let wave = self.spawn();
        self.set_team(wave, side);
        self.transform.insert(wave, Transform { pos: from, facing });
        self.sonic_wave.insert(
            wave,
            SonicWave {
                owner: caster,
                origin: from,
                dir_x_milli,
                dir_y_milli,
                traveled: 0,
                max_distance: rules::SONIC_WAVE_DISTANCE,
                speed: rules::SONIC_WAVE_SPEED,
                starting_aoe: rules::SONIC_WAVE_STARTING_AOE,
                final_aoe,
                total_damage,
                damage_amp_bp,
                knockback_distance,
                knockback_ticks: rules::SONIC_WAVE_KNOCKBACK_TICKS.min(u32::from(u16::MAX)) as u16,
                tick_rate_ticks: rules::SONIC_WAVE_TICK_RATE_TICKS.clamp(1, u32::from(u16::MAX))
                    as u16,
                struck: Vec::new(),
            },
        );
        true
    }

    /// Advances all active Sonic Wave cones by one tick, applying damage and knockback debuffs.
    pub(crate) fn tick_sonic_waves(&mut self) {
        let entities = self.take_entity_snapshot();
        for entity in entities.iter().copied() {
            let Some(mut wave) = self.sonic_wave.remove(entity) else {
                continue;
            };
            let prev_traveled = wave.traveled;
            let step = (wave.speed / rules::TICKS_PER_SECOND as i32).max(1);
            wave.traveled = (wave.traveled + step).min(wave.max_distance);

            let cur_pos = offset_by_milli(
                wave.origin,
                wave.dir_x_milli as i16,
                wave.dir_y_milli as i16,
                wave.traveled,
            );
            let prev_pos = offset_by_milli(
                wave.origin,
                wave.dir_x_milli as i16,
                wave.dir_y_milli as i16,
                prev_traveled,
            );
            if let Some(transform) = self.transform.get_mut(entity) {
                transform.pos = cur_pos;
            }

            let radius = wave.starting_aoe
                + (i64::from(wave.final_aoe - wave.starting_aoe) * i64::from(wave.traveled)
                    / i64::from(wave.max_distance.max(1))) as i32;
            let radius_fixed = rules::units(radius);

            let candidates = self.take_entity_snapshot();
            for victim in candidates.iter().copied() {
                if wave.struck.len() >= MAX_SONIC_WAVE_STRUCK {
                    break;
                }
                if wave.struck.contains(&victim)
                    || !self.alive(victim)
                    || !self.hostile_unseen(wave.owner, victim)
                {
                    continue;
                }
                let Some(kind) = self.kind.get(victim).copied() else {
                    continue;
                };
                if !bota_core::TargetFilter::ENEMY_HEROES_AND_BASIC.takes(kind, false) {
                    continue;
                }
                // Pierces Debuff Immunity, but skips invulnerable units.
                if self.stats.get(victim).is_none_or(|s| s.invulnerable) {
                    continue;
                }
                let Some(vpos) = self.pos(victim) else {
                    continue;
                };
                if cur_pos.within(vpos, radius_fixed) || prev_pos.within(vpos, radius_fixed) {
                    wave.struck.push(victim);
                    self.apply_sonic_wave_hit(victim, &wave);
                }
            }
            self.recycle_entity_snapshot(candidates);

            if wave.traveled >= wave.max_distance {
                self.discard(entity);
            } else {
                self.sonic_wave.insert(entity, wave);
            }
        }
        self.recycle_entity_snapshot(entities);
    }

    /// Applies Sonic Wave's 1.4s Pure DoT and 1.4s knockback modifiers to `victim`.
    fn apply_sonic_wave_hit(&mut self, victim: Entity, wave: &SonicWave) {
        let with = Inflictor::Ability(AbilityId::SONIC_WAVE);
        let duration = u32::from(wave.knockback_ticks);
        let total_beats = (wave.knockback_ticks / wave.tick_rate_ticks.max(1)).max(1);
        self.put_modifier(
            victim,
            Modifier::new(
                ModifierKind::SonicWaveDamage {
                    total_damage: wave.total_damage,
                    tick_rate_ticks: wave.tick_rate_ticks,
                    total_beats,
                    beats_done: 0,
                    since: self.tick,
                    damage_amp_bp: wave.damage_amp_bp,
                },
                Some(wave.owner),
                Some(with),
                Some(duration),
            ),
        );
        self.put_modifier(
            victim,
            Modifier::new(
                ModifierKind::SonicWaveKnockback {
                    dir_x_milli: wave.dir_x_milli as i16,
                    dir_y_milli: wave.dir_y_milli as i16,
                    distance: wave.knockback_distance,
                    total_ticks: wave.knockback_ticks,
                    step_done: 0,
                },
                Some(wave.owner),
                Some(with),
                Some(duration),
            ),
        );
    }

    /// Deals one Pure damage beat of Sonic Wave (pierces Debuff Immunity).
    pub(crate) fn push_sonic_wave_tick(
        &mut self,
        source: Option<Entity>,
        target: Entity,
        amount: i32,
        damage_amp_bp: i32,
    ) {
        if amount <= 0 || !self.alive(target) {
            return;
        }
        if self.stats.get(target).is_some_and(|s| s.invulnerable) {
            return;
        }
        self.hits.push_back(Hit {
            proc: None,
            blockable_source_team: None,
            source,
            inflictor: Some(Inflictor::Ability(AbilityId::SONIC_WAVE)),
            target,
            amount,
            kind: DamageKind::Pure,
            damage_amp_bp,
            attack: false,
            spell: true,
            striker: None,
            pierces: true,
            uphill: false,
            effect: HitEffect::None,
            laid: crate::game::Laid::NONE,
            removal: false,
            spares: false,
            riders: crate::game::Riders::NONE,
            category: crate::game::Category::Plain,
        });
    }

    /// Steps Sonic Wave knockback by one tick on `entity`.
    ///
    /// In Dota 7.42, Sonic Wave knockback is forced movement only and does NOT stun or disable
    /// the struck unit (it can still cast and attack during the 1.4s push). Movement respects
    /// impassable terrain, cliffs, and buildings via [`World::landing_clear`] / [`World::open_ground_back`].
    pub(crate) fn step_sonic_wave_knockback(
        &mut self,
        entity: Entity,
        dir_x_milli: i16,
        dir_y_milli: i16,
        distance: i32,
        total_ticks: u16,
        step_done: u16,
    ) {
        if !self.alive(entity)
            || total_ticks == 0
            || step_done >= total_ticks
            || self.stats.get(entity).is_some_and(|s| s.forced_move_immune)
        {
            return;
        }
        let prev_dist = i64::from(distance) * i64::from(step_done) / i64::from(total_ticks);
        let next_dist = i64::from(distance) * i64::from(step_done + 1) / i64::from(total_ticks);
        let delta = (next_dist - prev_dist) as i32;
        if delta <= 0 {
            return;
        }
        let Some(pos) = self.pos(entity) else {
            return;
        };
        let desired = clamp_to_map(offset_by_milli(pos, dir_x_milli, dir_y_milli, delta));
        let landed = if self.landing_clear(entity, desired) {
            desired
        } else {
            match self.open_ground_back(entity, pos, desired) {
                Some(clear) => clear,
                None => return,
            }
        };
        if let Some(transform) = self.transform.get_mut(entity) {
            transform.pos = landed;
        }
    }

    /// Whether `entity` has an active (unbroken) Succubus innate.
    pub(crate) fn has_active_succubus(&self, entity: Entity) -> bool {
        self.wears(entity, ModifierKind::Succubus) && !self.broken(entity)
    }

    /// Proximity-scaled Succubus spell lifesteal in basis points (`100 bp = 1%`) for `caster`
    /// damaging `victim`, or `0` if Succubus is absent or broken.
    pub(crate) fn succubus_lifesteal_bp(&self, caster: Entity, victim: Entity) -> i32 {
        if !self.has_active_succubus(caster) {
            return 0;
        }
        let (Some(a), Some(b)) = (self.pos(caster), self.pos(victim)) else {
            return rules::SUCCUBUS_FAR_LIFESTEAL_PCT * 100;
        };
        let dx = i64::from(a.x.raw) - i64::from(b.x.raw);
        let dy = i64::from(a.y.raw) - i64::from(b.y.raw);
        let dist_raw =
            (dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy)) as u64).isqrt() as i64;
        let distance = (dist_raw >> Fixed::FRAC_BITS) as i32;
        let aoe_bonus = self.aoe_bonus_of(caster);
        let close_radius = bota_core::widened(rules::SUCCUBUS_CLOSE_RADIUS, aoe_bonus);
        let max_radius = bota_core::widened(rules::SUCCUBUS_MAX_RADIUS, aoe_bonus);
        bota_core::succubus_lifesteal_bp(
            distance,
            close_radius,
            max_radius,
            rules::SUCCUBUS_CLOSE_LIFESTEAL_PCT,
            rules::SUCCUBUS_FAR_LIFESTEAL_PCT,
        )
    }
}

/// Offsets `origin` by `distance` world units along `(dir_x_milli, dir_y_milli) / 1000`.
fn offset_by_milli(origin: Vec2, dir_x_milli: i16, dir_y_milli: i16, distance: i32) -> Vec2 {
    let dist_raw = i64::from(rules::units(distance).raw);
    let x = (i64::from(origin.x.raw) + dist_raw.saturating_mul(i64::from(dir_x_milli)) / 1000)
        .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
    let y = (i64::from(origin.y.raw) + dist_raw.saturating_mul(i64::from(dir_y_milli)) / 1000)
        .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
    Vec2 {
        x: Fixed { raw: x },
        y: Fixed { raw: y },
    }
}
