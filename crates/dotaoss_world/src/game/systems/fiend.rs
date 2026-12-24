//! The razes, the souls gathered from what falls, and the requiem the souls
//! feed. His presence is an aura ([`World::tick_auras`]).

use dotaoss_core::{
    Laying, ModFlags, ModifierKind, SHADOW_FIEND_RAZES, Talent, heading_of, kind_def, move_towards,
    per_tick, point_ahead, raze_damage, raze_landing, raze_stack_damage, requiem_fear_ticks,
    requiem_line_damage, requiem_lines, requiem_width, rules, soul_cap,
};
use dotaoss_proto::{AbilityId, Angle, DamageKind, EffectId, Fixed, Inflictor};

use crate::game::{
    CastCx, CastResult, Fear, Hit, HitEffect, Laid, RequiemLine, RequiemPhase, World, plain,
};

use crate::engine::Entity;

impl World {
    /// What a line of Requiem of `level` lays on whoever it burns: the slow of its table, with
    /// the resistance the line tears (`tear`), and the fear.
    pub(crate) fn requiem_holds(level: usize, tear: i32) -> [dotaoss_core::DeltaModifier; 2] {
        let torn = [tear];
        let slow = Self::effect_stat(
            EffectId::REQUIEM_SLOW,
            &Laying::unbonused(level).with_kept(&torn),
        );
        [
            ModifierKind::stat_mod(EffectId::REQUIEM_SLOW, slow.delta, ModFlags::NONE),
            ModifierKind::Feared.into(),
        ]
    }

    /// Burns everything hostile an area spell strikes standing where a raze
    /// lands, see [`World::burns`].
    ///
    /// A raze takes no aim: it lands at its own reach from the caster, along
    /// the line the caster faces. `reach` indexes [`rules::RAZE_DISTANCE`].
    /// Every soul the caster holds as it goes off adds
    /// [`rules::RAZE_DAMAGE_PER_SOUL`].
    pub fn cast_raze(&mut self, caster: Entity, level: usize, reach: usize) -> bool {
        self.cast_raze_hits(caster, level, reach).is_some()
    }

    /// Q, W, E: the three Shadowrazes, each a reach of its own.
    pub(crate) fn cast_shadowraze(&mut self, cast: CastCx) -> CastResult {
        let reach = SHADOW_FIEND_RAZES
            .iter()
            .position(|&raze| raze == cast.ability)?;
        self.cast_raze_hits(cast.caster, cast.level, reach)
            .map(crate::game::CooldownAdjust::Reduce)
    }

    /// Casts Shadowraze and returns the Aghanim's Shard cooldown reduction in ticks
    /// (`0` without Shard or when no enemy heroes are struck), or `None` if refused.
    pub(crate) fn cast_raze_hits(
        &mut self,
        caster: Entity,
        level: usize,
        reach: usize,
    ) -> Option<u32> {
        assert!(level <= rules::RAZE_DAMAGE.len());
        assert!(reach < rules::RAZE_DISTANCE.len());
        if !self.alive(caster) {
            return None;
        }
        let from = self.transform.get(caster).copied()?;
        let at = raze_landing(from.pos, from.facing, reach);
        let radius = self.resolve_radius(caster, crate::game::Radius::aoe(rules::RAZE_RADIUS));
        let struck: Vec<Entity> = self
            .entities
            .iter()
            .filter(|other| {
                let hull = self.hull.get(*other).map_or(Fixed::ZERO, |h| h.bound);
                self.burns((caster, SHADOW_FIEND_RAZES[reach]), *other)
                    && self
                        .pos(*other)
                        .is_some_and(|pos| pos.within(at, radius + hull))
            })
            .collect();
        let which = SHADOW_FIEND_RAZES[reach];
        let amount = raze_damage(level, self.souls_of(caster));
        let stack_damage =
            raze_stack_damage(level, self.has_talent(caster, Talent::RazeStackDamage));
        let shard = self.has_shard(caster);
        let slow_pct = if shard { rules::RAZE_SHARD_SLOW_PCT } else { 0 };
        let swings = self.has_talent(caster, Talent::RazeAttackDamage);
        let mut heroes_hit: u32 = 0;
        for mark in struck {
            if self.is_non_illusion_hero(mark) {
                heroes_hit = heroes_hit.saturating_add(1);
            }
            self.hits.push_back(
                Hit::spell_damage(
                    Some(caster),
                    Some(Inflictor::Ability(which)),
                    mark,
                    amount,
                    DamageKind::Magical,
                )
                .with_effect(HitEffect::Shadowraze {
                    stack_damage,
                    slow_pct,
                }),
            );
            if swings {
                self.raze_strikes((caster, which), mark);
            }
        }
        self.spawn_mark(which, caster, at, rules::MARK_TICKS);
        let reduction = if shard {
            heroes_hit.saturating_mul(rules::RAZE_SHARD_COOLDOWN_REDUCTION_TICKS)
        } else {
            0
        };
        Some(reduction)
    }

    /// The attack damage a raze with the level-25 talent deals besides its
    /// burn: a swing's damage, rolled as a swing rolls it and weighed by the
    /// attack classes, as physical damage that never misses. No attack
    /// modifier rides with it: no crit, no pierce, nothing against creeps
    /// only.
    fn raze_strikes(&mut self, (caster, raze): (Entity, AbilityId), mark: Entity) {
        if !self.alive(mark)
            || self.is_out_of_world(mark)
            || self.stats.get(mark).is_some_and(|stats| stats.invulnerable)
        {
            return;
        }
        let Some(stats) = self.stats.get(caster).copied() else {
            return;
        };
        let amount = stats.damage + self.roll_damage(stats.damage_spread, stats.roll_count);
        let mut laid = Laid::NONE;
        let (amount, effect) = self.class_attack_damage(
            mark,
            amount,
            self.class_pct_of(caster, mark),
            HitEffect::None,
            &mut laid,
        );
        let mut hit = Hit::spell_damage(
            Some(caster),
            Some(Inflictor::Ability(raze)),
            mark,
            amount,
            DamageKind::Physical,
        )
        .with_effect(effect);
        hit.spell = false;
        hit.laid = laid;
        self.hits.push_back(hit.unamplified());
    }

    /// Lets the gathered souls go as lines flying out of the caster, one to
    /// a soul up to [`rules::REQUIEM_LINES_MAX`]. What is let go is not
    /// spent; with nothing gathered the cast still happens and nothing goes
    /// out.
    pub fn cast_requiem(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level.min(2));
        let lines = self.requiem_lines_of(caster);
        plain(self.release_lines(caster, level, lines, true))
    }

    /// The lines `caster` has souls for. A drafted requiem without what gathers them has the most
    /// an unupgraded one can hold.
    fn requiem_lines_of(&self, caster: Entity) -> u32 {
        let souls = self.souls_of(caster);
        if souls == 0 && self.drafted_kits.enabled && !self.gathers_souls(caster) {
            requiem_lines(soul_cap(false))
        } else {
            requiem_lines(souls)
        }
    }

    /// The requiem a fallen Shadow Fiend lets go where he fell, once his
    /// death has taken its share of the souls: a line for every one left, though its script
    /// speaks of half (measured on build 7029), whatever the cooldown and the mana say. Its lines
    /// only burn. Nothing goes out while the requiem is unlearned.
    pub fn requiem_on_death(&mut self, fallen: Entity) {
        let level = self.carried_level(fallen, AbilityId::REQUIEM);
        if level == 0 {
            return;
        }
        let lines = self.requiem_lines_of(fallen);
        let level = usize::from(level - 1).min(rules::REQUIEM_LINE_DAMAGE.len() - 1);
        self.release_lines(fallen, level, lines, false);
    }

    /// Sends `lines` lines of a requiem out of the caster, spread evenly round
    /// it, the first due east whichever way the caster faces.
    fn release_lines(&mut self, caster: Entity, level: usize, lines: u32, frightens: bool) -> bool {
        assert!(level < rules::REQUIEM_LINE_DAMAGE.len());
        assert!(lines <= rules::REQUIEM_LINES_MAX);
        let (Some(from), Some(side)) = (
            self.transform.get(caster).copied(),
            self.team.get(caster).copied(),
        ) else {
            return false;
        };
        let hold = requiem_fear_ticks(level, self.has_talent(caster, Talent::RequiemFear));
        let fear = Fear {
            first: hold.first,
            line: hold.line,
            most: hold.most,
            tear_pct: rules::REQUIEM_MAGIC_BREAK_PCT[level],
        };
        // How far the lines fly and how wide they catch both take the caster's AoE bonus.
        let aoe_bonus = self.aoe_bonus_of(caster);
        let distance = self.ability_reach(caster, AbilityId::REQUIEM, rules::REQUIEM_LINE_DISTANCE);
        let scepter = self.has_scepter(caster);
        let speed = if scepter {
            rules::REQUIEM_SCEPTER_LINE_SPEED
        } else {
            rules::REQUIEM_LINE_SPEED
        };
        // Scepter lines return only on an active cast (not on death release).
        let returns = frightens && scepter;
        // Keep `origin` at `Vec2::ZERO` when `returns == false` so non-Scepter lines hash 0 extra bytes.
        let origin = if returns {
            from.pos
        } else {
            dotaoss_proto::Vec2::ZERO
        };
        for nth in 0..lines {
            let facing = Angle {
                brads: (nth * 65536 / lines) as u16,
            };
            let aim = point_ahead(from.pos, facing, distance);
            let line = self.spawn_placed(from.pos, facing, side);
            self.requiem_line.insert(
                line,
                RequiemLine {
                    owner: caster,
                    origin,
                    aim,
                    speed: Fixed::from_int(speed),
                    travelled: Fixed::ZERO,
                    distance,
                    aoe_bonus,
                    damage: requiem_line_damage(level),
                    level: level as u8,
                    frightens,
                    fear,
                    struck: Vec::new(),
                    phase: RequiemPhase::Outward { returns },
                    healed: Fixed::ZERO,
                    return_ticks: 0,
                },
            );
        }
        true
    }

    /// Flies every line of a requiem one tick on.
    ///
    /// A line burns everything hostile an area spell strikes within its width of
    /// where it now flies, once each per leg, frightening it as
    /// [`HitEffect::Requiem`] says when the line frightens. With Aghanim's
    /// Scepter, an active cast's lines spawn a fresh returning line on reaching
    /// max distance, homing back to their caster, narrowing as they return, and
    /// healing their caster on arrival for accumulated non-illusion damage dealt.
    pub fn tick_requiem_lines(&mut self) {
        // Safe map-wide travel ceiling (~26,000 units diagonal) so cross-map TP returns still arrive.
        const MAX_RETURN_UNITS: i64 = 26_000;
        let mut lines = self.snapshot_component(|world| &world.requiem_line);
        if self.backwards {
            lines.reverse();
        }
        for entity in lines.iter().copied() {
            // Taken out while it flies, so that what it has struck is moved, not copied; every
            // way on puts it back or puts it out.
            let Some(mut line) = self.requiem_line.remove(entity) else {
                continue;
            };
            let Some(at) = self.pos(entity) else {
                self.put_out(entity);
                continue;
            };
            if matches!(line.phase, RequiemPhase::Returning { .. })
                && self.alive(line.owner)
                && let Some(owner_pos) = self.pos(line.owner)
            {
                line.aim = owner_pos;
            }
            let step = per_tick(line.speed);
            let next = move_towards(at, line.aim, step);
            let width = match line.phase {
                RequiemPhase::Outward { .. } => {
                    line.travelled = (line.travelled + step).min(line.distance);
                    requiem_width(line.travelled, line.distance, line.aoe_bonus)
                }
                RequiemPhase::Returning { .. } => {
                    line.return_ticks = line.return_ticks.saturating_add(1);
                    line.travelled = (line.travelled + step).min(line.distance);
                    let remaining = (line.distance - line.travelled).max(Fixed::ZERO);
                    requiem_width(remaining, line.distance, line.aoe_bonus)
                }
            };
            if let Some(transform) = self.transform.get_mut(entity) {
                if next != at {
                    transform.facing = dotaoss_core::facing_towards(at, next);
                }
                transform.step_to(next);
            }
            // In slot order, as the blows land in it and draw what they draw in it. What a line
            // struck already is checked last, on the few it reaches.
            let mut crossed = self.positioned_within(next, width);
            crossed.retain(|&other| {
                other != entity
                    && self.burns((entity, AbilityId::REQUIEM), other)
                    && !line.struck.contains(&other)
                    && !self.behind_requiem_line(entity, &line, other)
            });
            let max_ticks = (MAX_RETURN_UNITS * i64::from(rules::TICKS_PER_SECOND)
                / i64::from(line.speed.to_int().max(1)))
            .max(1) as u32;
            let arriving = next == line.aim;
            let timed_out = line.return_ticks >= max_ticks;
            for other in crossed {
                self.cross(entity, &line, other, arriving, timed_out);
                line.struck.push(other);
            }
            match line.phase {
                RequiemPhase::Outward { returns } => {
                    if arriving || line.travelled >= line.distance {
                        let side = self.team.get(entity).copied();
                        self.put_out(entity);
                        if returns && let Some(side) = side {
                            let target = self
                                .pos(line.owner)
                                .filter(|_| self.alive(line.owner))
                                .unwrap_or(line.origin);
                            let facing = if target != next {
                                dotaoss_core::facing_towards(next, target)
                            } else {
                                Angle { brads: 0 }
                            };
                            // Spawn a fresh entity so clients render a distinct returning wave.
                            let back = self.spawn_placed(next, facing, side);
                            self.requiem_line.insert(
                                back,
                                RequiemLine {
                                    phase: RequiemPhase::Returning {
                                        heal_pct: rules::REQUIEM_SCEPTER_HEAL_PCT,
                                    },
                                    struck: Vec::new(),
                                    damage: line.damage * rules::REQUIEM_SCEPTER_RETURN_DAMAGE_PCT
                                        / 100,
                                    travelled: Fixed::ZERO,
                                    aim: target,
                                    healed: Fixed::ZERO,
                                    return_ticks: 0,
                                    ..line
                                },
                            );
                        }
                    } else {
                        self.requiem_line.insert(entity, line);
                    }
                }
                RequiemPhase::Returning { .. } => {
                    if arriving || timed_out {
                        if arriving && line.healed > Fixed::ZERO && self.alive(line.owner) {
                            super::restoration::heal_from(
                                Some(line.owner),
                                line.owner,
                                line.healed,
                                None,
                                &self.stats,
                                &mut self.health,
                                &mut self.modifiers,
                            );
                        }
                        self.put_out(entity);
                    } else {
                        self.requiem_line.insert(entity, line);
                    }
                }
            }
        }
        self.recycle_entity_snapshot(lines);
    }

    /// Whether `other` stands no further on than where an outward line set out from: however wide
    /// the line, it never burns what it flies away from (measured on build 7029).
    fn behind_requiem_line(&self, line_entity: Entity, line: &RequiemLine, other: Entity) -> bool {
        if matches!(line.phase, RequiemPhase::Returning { .. }) {
            return false;
        }
        let (Some(flown), Some(at)) = (self.transform.get(line_entity), self.pos(other)) else {
            return false;
        };
        let back = Angle::from_brads(flown.facing.brads().wrapping_add(1 << 15));
        let from = point_ahead(flown.pos, back, line.travelled);
        let ahead = heading_of(flown.facing);
        let along = i64::from((at.x - from.x).raw) * i64::from(ahead.x.to_int())
            + i64::from((at.y - from.y).raw) * i64::from(ahead.y.to_int());
        along <= 0
    }

    /// What a line of a requiem does to one it crosses: a burn that, from a
    /// line that frightens, frightens what it does not kill.
    fn cross(
        &mut self,
        line_entity: Entity,
        line: &RequiemLine,
        other: Entity,
        arriving: bool,
        timed_out: bool,
    ) {
        let (heal_pct, returning_line) = match line.phase {
            RequiemPhase::Outward { .. } => (0, None),
            RequiemPhase::Returning { .. } if timed_out && !arriving => (0, None),
            RequiemPhase::Returning { heal_pct } if arriving => (heal_pct, None),
            RequiemPhase::Returning { heal_pct } => (heal_pct, Some(line_entity)),
        };
        let effect = if line.frightens {
            HitEffect::Requiem {
                level: line.level,
                fear: line.fear,
                heal_pct,
                line: returning_line,
            }
        } else {
            HitEffect::None
        };
        self.hits.push_back(
            Hit::spell_damage(
                Some(line.owner),
                Some(Inflictor::Ability(AbilityId::REQUIEM)),
                other,
                line.damage,
                DamageKind::Magical,
            )
            .with_effect(effect),
        );
    }

    /// Whether a raze or a requiem line of one side, from what and with
    /// which ability, lands on another entity: anything hostile to it that
    /// area spells strike, seen or not, and the ability reaches for spell
    /// immunity. As in Dota, an area hits whatever stands in it, in the fog or
    /// invisible, but never a building or a ward.
    pub(super) fn burns(&self, (from, with): (Entity, AbilityId), other: Entity) -> bool {
        self.hostile_unseen(from, other)
            && self.spell_reaches(with, other)
            && self.struck_by_area_spells(other)
    }

    /// Takes a line of a requiem out of the world.
    fn put_out(&mut self, line: Entity) {
        self.requiem_line.remove(line);
        self.discard(line);
    }

    /// Lets a share of the souls go when the one holding them falls: a
    /// feast under way ends first, then [`rules::SOULS_LOST_ON_DEATH_PCT`]
    /// of what is left goes, rounded down.
    pub fn let_souls_go(&mut self, fallen: Entity) {
        self.end_feast(fallen);
        let held = self.souls_of(fallen);
        self.set_souls(fallen, held - held * rules::SOULS_LOST_ON_DEATH_PCT / 100);
    }

    /// Hands the soul of what has fallen to whoever brought it down.
    ///
    /// Only a killer that gathers souls takes any, and only up to
    /// [`World::soul_cap`]; a count a feast has carried past it stays
    /// where it is. A hero is worth [`rules::SOULS_PER_HERO`], anything
    /// else [`rules::SOULS_PER_UNIT`]; a structure or a ward is worth
    /// nothing. A broken killer takes none: the necromastery "Does not grant
    /// stacks while disabled by Break. However, their already existing stacks
    /// still fully work" (Liquipedia, Break).
    pub fn feed_souls(&mut self, fallen: Entity, killer: Option<Entity>) {
        let Some(killer) = killer.filter(|killer| *killer != fallen) else {
            return;
        };
        if self
            .kind
            .get(fallen)
            .copied()
            .is_none_or(|kind| !kind_def(kind).leaves_a_death)
        {
            return;
        }
        if !self.gathers_souls(killer) || !self.passive_active(killer, AbilityId::NECROMASTERY) {
            return;
        }
        let worth = if self.is_hero(fallen) {
            rules::SOULS_PER_HERO
        } else {
            rules::SOULS_PER_UNIT
        };
        let (held, cap) = (self.souls_of(killer), self.soul_cap(killer));
        if held < cap {
            self.set_souls(killer, held.saturating_add(worth).min(cap));
        }
    }

    /// Whether an entity gathers souls at all: it is a hero whose innate is
    /// the necromastery.
    pub fn gathers_souls(&self, entity: Entity) -> bool {
        self.has_ability_or_innate(entity, AbilityId::NECROMASTERY)
            || (self.wears_illusion(entity)
                && self.hero_innate(entity) == Some(AbilityId::NECROMASTERY))
    }

    /// How many souls an entity may gather from kills, its talent included.
    /// Zero for one that gathers none.
    pub fn soul_cap(&self, entity: Entity) -> u32 {
        if self.gathers_souls(entity) {
            soul_cap(self.has_talent(entity, Talent::NecroSoulCap))
        } else {
            0
        }
    }

    /// Whether an entity has learned a talent. A fallen hero's book is on
    /// its seat and answers nothing here.
    pub fn has_talent(&self, entity: Entity, talent: Talent) -> bool {
        self.abilities
            .get(entity)
            .is_some_and(|book| book.has_talent(talent))
    }

    /// Souls an entity holds right now, those a feast has taken included.
    pub fn souls_of(&self, entity: Entity) -> u32 {
        self.modifiers
            .get(entity)
            .map_or(0, |on_it| on_it.count_of(ModifierKind::souls))
    }

    /// Sets the souls an entity holds.
    pub(crate) fn set_souls(&mut self, entity: Entity, count: u32) {
        self.modifiers.set_count(
            ModifierKind::souls,
            count,
            (entity, AbilityId::NECROMASTERY),
        );
    }

    /// The active rank of a carried ability. A retained grant rank has no effect without its upgrade.
    pub fn carried_level(&self, entity: Entity, id: AbilityId) -> u8 {
        if !self.ability_upgrade_enabled(entity, id) {
            return 0;
        }
        self.abilities.get(entity).map_or(0, |book| {
            book.active_entries()
                .find(|(_, slot)| slot.id == id)
                .map_or(0, |(_, slot)| {
                    slot.level + self.scepter_ability_levels(entity, slot.id)
                })
        })
    }

    /// The learned rank as an index into the ability's per-rank values.
    pub fn learned_rank(&self, entity: Entity, id: AbilityId) -> Option<usize> {
        self.carried_level(entity, id)
            .checked_sub(1)
            .map(usize::from)
    }
}
