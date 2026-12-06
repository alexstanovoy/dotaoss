//! Riki: Smoke Screen, Blink Strike, Tricks of the Trade, Cloak and Dagger, and innate Backstab.

use bota_core::rules::*;
use bota_core::{
    Buff, ItemPotency, ModifierKind as Mk, Stat, Talent, clamp_to_map, facing_gap, facing_towards,
    kind_def, point_ahead,
};
use bota_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Inflictor, Target, Team, UnitKind,
};

use crate::engine::Entity;
use crate::game::{
    AreaQuery, CooldownAdjust, Event, GroundZone, Hit, Pierce, TricksChannel, World,
};

impl World {
    pub(in crate::game) fn cloak_fade(level: u8) -> u16 {
        CLOAK_AND_DAGGER_FADE_TICKS[usize::from(level.saturating_sub(1)).min(2)] as u16
    }

    pub(crate) fn blocks_ally_targeting(&self, target: Entity) -> bool {
        if self.is_untargetable(target) {
            return true;
        }
        let blk = |k| {
            matches!(
                k,
                Mk::SmokeScreen {
                    block_targeting: true,
                    ..
                }
            )
        };
        self.modifiers
            .get(target)
            .is_some_and(|m| m.active().any(|h| blk(h.kind)))
    }

    pub(crate) fn cast_smoke_screen(&mut self, caster: Entity, lvl: usize, target: Target) -> bool {
        assert!(lvl <= SMOKE_SCREEN_MISS_PCT.len());
        let Target::Pos(spot) = target else {
            return false;
        };
        let (Some(from), Some(team)) = (self.pos(caster), self.team.get(caster).copied()) else {
            return false;
        };
        if !self.alive(caster)
            || !from.within(spot, units(self.reach_of(caster, SMOKE_SCREEN_RANGE)))
        {
            return false;
        }
        let val = |v| self.talented(caster, v, lvl).trunc();
        let zone = GroundZone {
            modifier: Some(Mk::SmokeScreen {
                miss_pct: bota_core::ability_rank_value(&SMOKE_SCREEN_MISS_PCT, lvl) as u8,
                armor_reduction: val(SMOKE_SCREEN_ARMOR_REDUCTION_VALUE).max(0) as u8,
                block_targeting: val(SMOKE_SCREEN_BLOCK_TARGETING_VALUE) > 0,
            }),
            modifier_ticks: SMOKE_SCREEN_LINGER_TICKS,
            ..GroundZone::new(
                caster,
                team,
                Ab::SMOKE_SCREEN,
                clamp_to_map(spot),
                self.widened_units_of(caster, val(SMOKE_SCREEN_RADIUS_VALUE)),
                bota_core::ability_rank_value(&SMOKE_SCREEN_DURATION_TICKS, lvl),
            )
        };
        self.owned_effects
            .records
            .ground_zones
            .trim_matches(crate::game::MAX_SMOKE_CLOUDS - 1, |zone| {
                zone.ability == Ab::SMOKE_SCREEN
            });
        self.apply_smoke_screen(&zone);
        self.spawn_ground_zone(zone);
        true
    }

    pub(super) fn apply_smoke_screen(&mut self, zone: &GroundZone) {
        let kind = zone.modifier.expect("smoke screen debuff");
        let query = AreaQuery::enemies(zone.team, zone.center, units(zone.radius), Pierce::NoBkb);
        for enemy in self.area_targets(query) {
            self.apply_ability_stat_mod(
                enemy,
                kind,
                Some(zone.owner),
                zone.ability,
                Some(zone.modifier_ticks),
            );
        }
    }

    pub(crate) fn cast_blink_strike(&mut self, caster: Entity, lvl: usize, target: Target) -> bool {
        assert!(lvl <= BLINK_STRIKE_BONUS_DAMAGE.len());
        let ab = Ab::BLINK_STRIKE;
        let rng = self.ability_cast_range(caster, ab, (lvl + 1) as u8, false);
        let Some((on, ally)) =
            self.resolve_ability_unit_target(caster, ab, target, Some(rng), true)
        else {
            return false;
        };
        let Some(ttf) = (on != caster)
            .then(|| self.transform.get(on).copied())
            .flatten()
        else {
            return false;
        };
        let behind = Angle {
            brads: ttf.facing.brads.wrapping_add(32_768),
        };
        let raw = clamp_to_map(point_ahead(
            ttf.pos,
            behind,
            units(BLINK_STRIKE_BEHIND_OFFSET),
        ));
        let dest = if self.clearance.walkable(raw) {
            raw
        } else {
            ttf.pos
        };
        self.place_unit(caster, dest, bota_proto::RelocationCause::Blink);
        if let Some(tf) = self.transform.get_mut(caster) {
            tf.facing = facing_towards(dest, ttf.pos);
        }
        if !ally {
            let buff = Buff::flat(&[(Stat::MovePct, -BLINK_STRIKE_SLOW_PCT)]);
            let slow = crate::game::StatBuff {
                effect: Ef::RIKI_BLINKSTRIKE_SLOW,
                buff,
                undispellable: false,
            };
            self.apply_ability_mod(on, slow, Some(caster), ab, Some(BLINK_STRIKE_SLOW_TICKS));
            self.instant_riki_attack(
                caster,
                on,
                None,
                bota_core::ability_rank_value(&BLINK_STRIKE_BONUS_DAMAGE, lvl),
            );
            self.ensure_stats(on);
        }
        true
    }

    pub(crate) fn tricks_begins(
        &mut self,
        caster: Entity,
        target: Target,
    ) -> Option<CooldownAdjust> {
        let ab = Ab::TRICKS_OF_THE_TRADE;
        let from = self.alive(caster).then(|| self.pos(caster)).flatten()?;
        let team = self.team.get(caster).copied()?;
        let lvl = usize::from(self.carried_level(caster, ab).max(1) - 1);
        let scepter = self.has_scepter(caster);
        let rng = self.ability_cast_range(caster, ab, (lvl + 1) as u8, false);
        let reach = units(self.reach_of(caster, rng));
        let (center, ally) = match target {
            Target::Pos(spot) if from.within(spot, reach) => (clamp_to_map(spot), None),
            Target::Unit(id) if scepter => {
                let on = self.of_wire(id).filter(|&u| u != caster && self.alive(u))?;
                let def = bota_core::ability_def(ab)?;
                let ok = self.team.get(on) == Some(&team)
                    && self
                        .kind
                        .get(on)
                        .is_some_and(|&k| def.targets.takes(k, true))
                    && self.within_reach(
                        caster,
                        on,
                        units(
                            self.reach_of(caster, rng) + bota_core::rules::CAST_RANGE_MOTION_BUFFER,
                        ),
                    );
                ok.then(|| self.pos(on).map(|p| (p, Some(on)))).flatten()?
            }
            _ => return None,
        };
        let dur = TRICKS_OF_THE_TRADE_CHANNEL_TICKS
            + if ally.is_some() {
                TRICKS_OF_THE_TRADE_SCEPTER_DURATION_TICKS
            } else {
                0
            };
        let attacks = TRICKS_OF_THE_TRADE_ATTACK_COUNT
            + if ally.is_some() {
                TRICKS_OF_THE_TRADE_SCEPTER_BONUS_ATTACKS
            } else {
                0
            };
        self.disjoint(caster);
        self.place_unit(caster, center, bota_proto::RelocationCause::Blink);
        self.apply_ability_mod(
            caster,
            Mk::TricksOfTheTradePhase,
            Some(caster),
            ab,
            Some(dur),
        );
        if let Some(host) = ally {
            let buff = Buff::flat(&[(Stat::MovePct, TRICKS_OF_THE_TRADE_SCEPTER_MS_PCT)]);
            let m = crate::game::StatBuff {
                effect: Ef::RIKI_TRICKS_OF_THE_TRADE_ALLY,
                buff,
                undispellable: true,
            };
            self.apply_ability_stat_mod(host, m, Some(caster), ab, Some(dur));
        }
        self.ensure_stats(caster);
        let pct = self
            .talented(caster, TRICKS_OF_THE_TRADE_BASE_DMG_PCT_VALUE, lvl)
            .trunc();
        self.riki.tricks.retain(|c| c.caster != caster);
        self.riki.tricks.push(TricksChannel {
            caster,
            team,
            center,
            ally,
            radius: self.widened_of(caster, TRICKS_OF_THE_TRADE_RADIUS),
            attacks_left: attacks,
            interval_ticks: (dur / u32::from(attacks.saturating_sub(1).max(1))).max(1) as u16,
            next_attack_tick: self.tick,
            fixed_damage: bota_core::ability_rank_value(&TRICKS_OF_THE_TRADE_DAMAGE, lvl),
            base_dmg_pct: pct,
        });
        self.fire_tricks_wave(caster);
        Some(CooldownAdjust::None)
    }

    pub(crate) fn tricks_during(&mut self, caster: Entity, _target: Target) -> bool {
        if !self.wears(caster, Mk::TricksOfTheTradePhase) {
            return false;
        }
        let Some(i) = self.riki.tricks.iter().position(|c| c.caster == caster) else {
            return false;
        };
        if let Some(host) = self.riki.tricks[i].ally {
            if !self.alive(host) {
                return false;
            }
            if let Some(pos) = self.pos(host) {
                self.riki.tricks[i].center = pos;
                if let Some(tf) = self.transform.get_mut(caster) {
                    tf.step_to(pos);
                }
            }
        }
        let final_phase_tick = self.modifiers.get(caster).is_some_and(|mods| {
            mods.active()
                .any(|h| h.kind == Mk::TricksOfTheTradePhase && h.ticks_left == Some(1))
        });
        if self.riki.tricks[i].attacks_left > 0
            && (self.tick >= self.riki.tricks[i].next_attack_tick
                || (final_phase_tick
                    && self.tick.saturating_add(1) >= self.riki.tricks[i].next_attack_tick))
        {
            self.fire_tricks_wave(caster);
        }
        true
    }

    pub(crate) fn teardown_tricks(&mut self, unit: Entity) {
        self.tricks_ends(unit, Target::None);
        while let Some(caster) = self
            .riki
            .tricks
            .iter()
            .find_map(|channel| (channel.ally == Some(unit)).then_some(channel.caster))
        {
            self.cancel_action(caster);
            self.tricks_ends(caster, Target::None);
        }
    }

    pub(crate) fn tricks_ends(&mut self, caster: Entity, _target: Target) {
        let ally = self
            .riki
            .tricks
            .iter()
            .find(|c| c.caster == caster)
            .and_then(|c| c.ally);
        self.riki.tricks.retain(|c| c.caster != caster);
        self.remove_stat_modifiers_where(caster, crate::game::RemovalReason::Replaced, |h| {
            h.kind == Mk::TricksOfTheTradePhase
        });
        if let Some(host) = ally {
            let id = Ef::RIKI_TRICKS_OF_THE_TRADE_ALLY;
            self.remove_stat_modifiers_where(host, crate::game::RemovalReason::Replaced, |h| {
                h.source == Some(caster) && h.kind.effect_id() == id
            });
        }
    }

    pub(crate) fn tricks_duration_ticks(&self, caster: Entity) -> u32 {
        let extra = if self.has_scepter(caster) {
            TRICKS_OF_THE_TRADE_SCEPTER_DURATION_TICKS
        } else {
            0
        };
        TRICKS_OF_THE_TRADE_CHANNEL_TICKS + extra
    }

    fn fire_tricks_wave(&mut self, caster: Entity) {
        let Some(i) = self.riki.tricks.iter().position(|c| c.caster == caster) else {
            return;
        };
        let ch = self.riki.tricks[i];
        if ch.attacks_left == 0 {
            return;
        }
        self.riki.tricks[i].attacks_left -= 1;
        self.riki.tricks[i].next_attack_tick =
            self.tick.saturating_add(u32::from(ch.interval_ticks));
        let mut cands = self.area_targets(
            AreaQuery::enemies(ch.team, ch.center, ch.radius, Pierce::Bkb).seen_by(ch.team),
        );
        cands.retain(|&e| !self.attack_immune(e));
        let base = self.stats.get(caster).map_or(0, |s| s.base_attack_damage);
        let dmg = bota_core::tricks_of_the_trade_damage(ch.fixed_damage, base, ch.base_dmg_pct);
        let mut choice = self.spell_choice(caster, 0);
        for _ in 0..cands.len().min(TRICKS_OF_THE_TRADE_INTERVAL_TARGETS) {
            let pick = choice.below(cands.len() as u32) as usize;
            let victim = cands.swap_remove(pick);
            self.instant_riki_attack(caster, victim, Some(dmg), 0);
        }
    }

    fn instant_riki_attack(
        &mut self,
        caster: Entity,
        target: Entity,
        dmg: Option<i32>,
        bonus: i32,
    ) {
        self.perform_instant_attack(super::strike::InstantAttackSpec {
            damage_override: dmg,
            bonus_flat_damage: bonus,
            reveal_attacker: true,
            ..super::strike::InstantAttackSpec::with_procs(caster, target)
        });
    }

    pub(crate) fn is_backstab_angle(&self, a: Entity, d: Entity) -> bool {
        let (Some(at), Some(dt)) = (self.transform.get(a), self.transform.get(d)) else {
            return false;
        };
        at.pos == dt.pos
            || facing_gap(facing_towards(at.pos, dt.pos), dt.facing) <= BACKSTAB_ANGLE_BRADS
    }

    fn can_backstab(&self, a: Entity, d: Entity) -> bool {
        !self.broken(a)
            && !self.wears_illusion(a)
            && self.wears(a, Mk::RikiInnateBackstab)
            && self.kind.get(d).is_some_and(|&k| {
                !kind_def(k).structure && !matches!(k, UnitKind::Ward | UnitKind::Tormentor)
            })
    }

    pub(crate) fn backstab_potency(&self, a: Entity, d: Entity, base: ItemPotency) -> ItemPotency {
        if !self.can_backstab(a, d)
            || (!self.wears(a, Mk::TricksOfTheTradePhase) && !self.is_backstab_angle(a, d))
        {
            return base;
        }
        let lvl = self.level.get(a).map_or(1, |l| l.0.max(1));
        let bonus = bota_core::backstab_bonus_potency_bp(lvl).max(0) as u16;
        ItemPotency::from_bp(base.basis_points().saturating_add(bonus))
    }

    pub(crate) fn apply_backstab_hit(&mut self, a: Entity, d: Entity, force_behind: bool) {
        if !self.can_backstab(a, d) || (!force_behind && !self.is_backstab_angle(a, d)) {
            return;
        }
        let Some(agi) = self.stats.get(a).map(|s| s.attributes.agility) else {
            return;
        };
        let lvl = self.level.get(a).map_or(1, |l| l.0.max(1));
        let tal = self.has_talent(a, Talent::BackstabMultiplier);
        let dmg = bota_core::backstab_damage(agi, lvl, tal, self.team.get(a) == self.team.get(d));
        if dmg <= 0 {
            return;
        }
        let amp = self.outgoing_damage_amp_bp(Some(a), Dk::Physical);
        let inf = Some(Inflictor::Ability(Ab::RIKI_INNATE_BACKSTAB));
        let mut hit = Hit::spell(Some(a), inf, d, dmg, Dk::Physical, amp);
        hit.spell = false;
        self.hits.push_back(hit);
    }

    pub(crate) fn break_cloak_and_dagger(&mut self, unit: Entity) {
        let lvl = self.carried_level(unit, Ab::CLOAK_AND_DAGGER);
        if lvl == 0 {
            return;
        }
        let fade = Self::cloak_fade(lvl);
        if let Some(m) = self.modifiers.get_mut(unit) {
            for h in &mut m.0 {
                if let Mk::CloakAndDagger {
                    faded, fade_left, ..
                } = &mut h.kind
                {
                    *faded = false;
                    *fade_left = fade;
                }
            }
        }
        self.ensure_stats(unit);
    }

    pub(crate) fn award_cloak_and_dagger_xp(
        &mut self,
        fallen: Option<usize>,
        earners: Team,
        killer: Option<usize>,
        events: &mut Vec<Event>,
    ) {
        let assisters = fallen
            .map(|idx| self.seats[idx].assisted_by(self.tick, None))
            .unwrap_or_default();
        for i in 0..self.seats.len() {
            let Some(hero) = (self.seats[i].team == earners)
                .then(|| self.seats[i].unit)
                .flatten()
            else {
                continue;
            };
            let lvl = self.carried_level(hero, Ab::CLOAK_AND_DAGGER);
            if lvl == 0 || self.broken(hero) {
                continue;
            }
            if killer == Some(i) {
                self.grant_xp(
                    i,
                    CLOAK_AND_DAGGER_XP_KILL[usize::from(lvl - 1).min(2)],
                    events,
                );
            } else if assisters.contains(&self.seats[i].slot) {
                self.grant_xp(i, CLOAK_AND_DAGGER_XP_ASSIST, events);
            }
        }
    }

    pub(crate) fn tick_riki(&mut self) {
        for hero in self.kit_carrying_heroes() {
            if !self.alive(hero) {
                continue;
            }
            let lvl = self.carried_level(hero, Ab::CLOAK_AND_DAGGER);
            if lvl == 0 {
                continue;
            }
            let idx = usize::from(lvl - 1).min(2);
            let ms = self
                .talented(hero, CLOAK_AND_DAGGER_INVIS_MS_VALUE, idx)
                .int()
                .max(0) as u8;
            let broken = self.broken(hero);
            let mut changed = false;
            let found = self.modifiers.get_mut(hero).is_some_and(|m| {
                m.0.iter_mut().any(|h| {
                    let Mk::CloakAndDagger {
                        faded,
                        fade_left,
                        bonus_ms_pct,
                    } = &mut h.kind
                    else {
                        return false;
                    };
                    if *bonus_ms_pct != ms {
                        *bonus_ms_pct = ms;
                        changed = true;
                    }
                    if !*faded && !broken {
                        *fade_left = fade_left.saturating_sub(1);
                        if *fade_left == 0 {
                            *faded = true;
                            changed = true;
                        }
                    }
                    true
                })
            });
            if !found {
                let k = Mk::CloakAndDagger {
                    faded: false,
                    fade_left: Self::cloak_fade(lvl),
                    bonus_ms_pct: ms,
                };
                self.apply_ability_mod(hero, k, Some(hero), Ab::CLOAK_AND_DAGGER, None);
                changed = true;
            }
            if changed {
                self.ensure_stats(hero);
            }
        }
    }
}
