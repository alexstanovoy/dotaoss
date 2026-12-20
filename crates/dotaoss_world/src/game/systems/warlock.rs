//! Warlock (`npc_dota_hero_warlock`) abilities: Fatal Bonds, Shadow Word, Upheaval,
//! Eldritch Summoning (innate), and Chaotic Offering.

use dotaoss_core::heroes::warlock::data::{
    WARLOCK_ELDRITCH_SUMMONING_V, WARLOCK_FATAL_BONDS_V, WARLOCK_GOLEM_FLAMING_FISTS_V,
    WARLOCK_GOLEM_PERMANENT_IMMOLATION_V, WARLOCK_IMP_EXPLODE_V, WARLOCK_RAIN_OF_CHAOS_V,
    WARLOCK_SHADOW_WORD_V, WARLOCK_UPHEAVAL_V,
};
use dotaoss_core::heroes::warlock::stats::ShadowWordForm;
use dotaoss_core::heroes::warlock::{
    WARLOCK_GOLEM_SCEPTER_UNITS, WARLOCK_GOLEM_UNITS, WARLOCK_IMP_UNIT,
};
use dotaoss_core::{DamageFlags, Laying, ModFlags, ModifierKind, clamp_to_map, rules};
use dotaoss_proto::{AbilityId, DamageKind, EffectId, Fixed, Inflictor, Target, UnitKind, Vec2};

use crate::engine::Entity;
use crate::game::{
    CooldownAdjust, GroundZone, Hit, Landed, Modifier, Prefer, StatBonus, UnitOrder, World,
};

/// Hard per-owner cap on active Warlock Golems.
pub(crate) const MAX_WARLOCK_GOLEMS_PER_OWNER: usize = 4;

/// Hard per-owner cap on active Eldritch Summoning Minor Imps.
pub(crate) const MAX_WARLOCK_IMPS_PER_OWNER: usize = 8;

impl World {
    /// Q — Fatal Bonds: links primary enemy target and up to `count - 1` nearest enemies
    /// within `search_aoe`; a percentage of damage taken by any bonded enemy is shared as
    /// HP-removal to all other bonded enemies.
    pub(crate) fn cast_fatal_bonds(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, AbilityId::FATAL_BONDS, target, None, false)
        else {
            return false;
        };
        let max_count = self
            .lv_int(caster, &WARLOCK_FATAL_BONDS_V.count, level)
            .max(1) as usize;
        let share_pct = self
            .lv_int(
                caster,
                &WARLOCK_FATAL_BONDS_V.damage_share_percentage,
                level,
            )
            .clamp(0, 100);
        let dur = self.lv_ticks(caster, &WARLOCK_FATAL_BONDS_V.duration, level);
        let search_aoe = self.lv_int(caster, &WARLOCK_FATAL_BONDS_V.search_aoe, level);

        let query = crate::game::AreaQuery::enemies(
            uc.side,
            uc.to,
            self.widened_of(caster, search_aoe),
            crate::game::Pierce::NoBkb,
        )
        .seen_by(uc.side)
        .nearest();
        let extra = self
            .area_targets(query)
            .into_iter()
            .filter(|&unit| unit != uc.target);
        let group_id = self
            .modifiers
            .iter()
            .flat_map(|(_, mods)| mods.active())
            .filter_map(|held| match held.kind {
                ModifierKind::FatalBonds { group_id, .. } if held.source == Some(caster) => {
                    Some(group_id)
                }
                _ => None,
            })
            .max()
            .unwrap_or_default()
            + 1;
        let linked = std::iter::once(uc.target).chain(extra).take(max_count);
        for victim in linked {
            self.put_modifier(
                victim,
                Modifier::new(
                    ModifierKind::FatalBonds {
                        group_id,
                        share_pct: share_pct as u8,
                    },
                    Some(caster),
                    Some(Inflictor::Ability(AbilityId::FATAL_BONDS)),
                    Some(dur),
                ),
            );
        }
        true
    }

    /// Fatal Bonds damage sharing: when any bonded unit takes non-removal, non-reflected damage,
    /// shares `share_pct`% of pre-mitigation `original_damage` with the SAME `DamageKind` (not HP
    /// Removal) to all other alive bonded enemies from the same caster with zero recursion.
    #[inline(never)]
    pub(crate) fn on_damage_warlock(&mut self, felt: &[Landed]) {
        let mut shared_hits: Vec<Hit> = Vec::new();
        let bond_flags = DamageFlags::REFLECTION
            .union(DamageFlags::NO_SPELL_AMPLIFICATION)
            .union(DamageFlags::NO_SPELL_LIFESTEAL);
        for blow in felt {
            if blow.removal
                || blow.reflected
                || blow.amount <= 0
                || blow.raw_amount == dotaoss_core::Damage::ZERO
                || blow.inflictor == Some(Inflictor::Ability(AbilityId::FATAL_BONDS))
                || self.is_debuff_immune(blow.target)
                || self.stats.get(blow.target).is_some_and(|s| s.spell_immune)
            {
                continue;
            }
            let Some(mods) = self.modifiers.get(blow.target) else {
                continue;
            };
            for held in mods.active() {
                let (
                    ModifierKind::FatalBonds {
                        group_id,
                        share_pct,
                    },
                    Some(caster),
                ) = (held.kind, held.source)
                else {
                    continue;
                };
                let shared = blow.raw_amount.percent(i32::from(share_pct)).health();
                if shared == Fixed::ZERO {
                    continue;
                }
                for other in self.entities.iter() {
                    if other == blow.target
                        || !self.alive(other)
                        || !self.foes(caster, other)
                        || self.is_debuff_immune(other)
                        || self.stats.get(other).is_some_and(|s| s.spell_immune)
                    {
                        continue;
                    }
                    let linked = self.modifiers.get(other).is_some_and(|m| {
                        m.active().any(|h| {
                            h.source == Some(caster) && matches!(h.kind, ModifierKind::FatalBonds { group_id: id, .. } if id == group_id)
                        })
                    });
                    if linked {
                        let mut hit = Hit::spell_fixed(
                            Some(caster),
                            Some(Inflictor::Ability(AbilityId::FATAL_BONDS)),
                            other,
                            shared,
                            blow.kind,
                            rules::NOMINAL_BP,
                        )
                        .with_flags(bond_flags);
                        hit.spell = false;
                        hit.pierces_immunity = false;
                        shared_hits.push(hit);
                    }
                }
            }
        }
        for hit in shared_hits {
            self.hits.push_back(hit);
        }
    }

    /// W — Shadow Word: applies periodic heal to allies and periodic Magical DoT to enemies
    /// in `spell_aoe` (250u) around the target, plus L10 Left talent MS buff/slow.
    pub(crate) fn cast_shadow_word(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, AbilityId::SHADOW_WORD, target, None, false)
        else {
            return false;
        };
        let dps = self.lv_int(caster, &WARLOCK_SHADOW_WORD_V.damage, level);
        let dur = self.lv_ticks(caster, &WARLOCK_SHADOW_WORD_V.duration, level);
        let aoe = self.lv_int(caster, &WARLOCK_SHADOW_WORD_V.spell_aoe, level);
        let on = uc.target;
        let ally = self.team.get(on) == Some(&uc.side);
        let word = {
            let values = self.caster_values(caster);
            let laying = Laying::new(level, &values).with_form(ShadowWordForm::on(ally));
            Self::effect_stat(EffectId::SHADOW_WORD, &laying).delta
        };
        let interval = rules::TICKS_PER_SECOND as u16 / 2;
        let kind = ModifierKind::periodic(
            EffectId::SHADOW_WORD,
            interval,
            dps,
            DamageKind::Magical,
            ally,
            !ally,
            self.tick,
            dotaoss_core::PeriodicStats::of(word),
            ModFlags::NONE,
        );
        self.put_stat_modifier(
            on,
            Modifier::from_delta(
                kind,
                Some(caster),
                Some(Inflictor::Ability(AbilityId::SHADOW_WORD)),
                Some(dur),
            )
            .with_cached_radius(Some(aoe)),
        );
        true
    }

    pub(super) fn pulse_shadow_word(&mut self, carrier: Entity, word: &Modifier, elapsed: u32) {
        let ModifierKind::Periodic {
            interval_ticks,
            amount: dps,
            ..
        } = word.kind
        else {
            return;
        };
        let delta = self.modifiers.delta(word);
        let (Some(caster), Some(center), Some(radius)) = (
            word.source,
            self.pos(carrier),
            self.modifiers.cached_radius(word),
        ) else {
            return;
        };
        if self.is_out_of_world(carrier) {
            return;
        }
        let speed = i32::from(delta.move_speed_pct.abs());
        let kept = [speed];
        let [enemy_slow, ally_haste] = [false, true].map(|ally| {
            let laying = Laying::unbonused(0)
                .with_form(ShadowWordForm::on(ally))
                .with_kept(&kept);
            Self::effect_stat(EffectId::SHADOW_WORD, &laying).delta
        });
        let interval = u32::from(interval_ticks.max(1));
        let before = elapsed.saturating_sub(interval);
        let paid =
            |ticks: u32| i64::from(dps) * i64::from(ticks) / i64::from(rules::TICKS_PER_SECOND);
        let damage = (paid(elapsed) - paid(before)) as i32;
        let allies = self.allies_in_radius(caster, center, radius, true);
        let enemies =
            self.enemy_area_targets(caster, center, crate::game::Radius::aoe(radius), true);
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);
        for (target, ally) in allies
            .into_iter()
            .map(|ally| (ally, true))
            .chain(enemies.into_iter().map(|enemy| (enemy, false)))
        {
            if target != carrier && !self.has_effect(target, EffectId::SHADOW_WORD) {
                self.apply_ability_mod(
                    target,
                    ModifierKind::stat_mod(
                        EffectId::SHADOW_WORD,
                        if ally { ally_haste } else { enemy_slow },
                        ModFlags::NONE,
                    ),
                    Some(caster),
                    AbilityId::SHADOW_WORD,
                    Some(interval + 1),
                );
            }
            if ally {
                self.heal_from_ability(
                    caster,
                    target,
                    AbilityId::SHADOW_WORD,
                    Fixed::from_ratio(dps, 2),
                );
            } else {
                self.push_spell_hit(
                    Some(caster),
                    AbilityId::SHADOW_WORD,
                    target,
                    damage,
                    DamageKind::Magical,
                    amp,
                );
            }
        }
    }

    /// E — Upheaval channel begin: spawns a channeled `GroundZone` at the target point.
    pub(crate) fn upheaval_begins(
        &mut self,
        caster: Entity,
        target: Target,
    ) -> Option<CooldownAdjust> {
        let lvl = usize::from(
            self.carried_level(caster, AbilityId::UPHEAVAL)
                .saturating_sub(1),
        );
        let (_, aim, team) = self.validate_point_cast(caster, AbilityId::UPHEAVAL, target, None)?;
        self.owned_effects
            .records
            .ground_zones
            .retain(|z| !(z.owner == caster && z.ability == AbilityId::UPHEAVAL));
        let radius = self.lv_int(caster, &WARLOCK_UPHEAVAL_V.aoe, lvl);
        let channel_ticks = self
            .ability_duration(caster, AbilityId::UPHEAVAL, (lvl + 1) as u8)
            .max(1);
        self.spawn_ground_zone(GroundZone {
            interval_ticks: u16::MAX,
            next_tick_in: u16::MAX,
            damage: lvl as i32,
            pierces_bkb: true,
            ..GroundZone::new(
                caster,
                team,
                AbilityId::UPHEAVAL,
                aim,
                radius,
                channel_ticks + 1,
            )
        });
        Some(CooldownAdjust::None)
    }

    pub(crate) fn upheaval_holds(&mut self, caster: Entity, _target: Target) -> bool {
        self.alive(caster)
            && self.owned_effects.records.ground_zones.iter().any(|z| {
                z.owner == caster && z.ability == AbilityId::UPHEAVAL && z.remaining_ticks > 0
            })
    }

    pub(crate) fn upheaval_ends(&mut self, caster: Entity, _target: Target) {
        self.owned_effects
            .records
            .ground_zones
            .retain(|z| !(z.owner == caster && z.ability == AbilityId::UPHEAVAL));
    }

    /// R — Chaotic Offering: schedules a 0.5s meteor landing delay before applying the
    /// BKB-piercing AoE stun and summoning bounded Warlock Golem(s) (2 with Scepter).
    pub(crate) fn cast_chaotic_offering(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some((_, aim, team)) =
            self.validate_point_cast(caster, AbilityId::CHAOTIC_OFFERING, target, None)
        else {
            return false;
        };
        let aoe = self.lv_int(caster, &WARLOCK_RAIN_OF_CHAOS_V.aoe, level);
        let stun_ticks = self.lv_ticks(caster, &WARLOCK_RAIN_OF_CHAOS_V.stun_duration, level);
        let delay_ticks = self
            .lv_ticks(caster, &WARLOCK_RAIN_OF_CHAOS_V.stun_delay, level)
            .max(1);
        self.spawn_ground_zone(GroundZone {
            fells_trees: true,
            modifier_ticks: stun_ticks,
            ..GroundZone::new(
                caster,
                team,
                AbilityId::CHAOTIC_OFFERING,
                aim,
                aoe,
                delay_ticks,
            )
            .with_impact(
                self.tick,
                crate::game::GroundImpactPayload::Offering { level: level as u8 },
            )
        });
        true
    }

    pub(crate) fn land_chaotic_offering(
        &mut self,
        caster: Entity,
        level: usize,
        aim: Vec2,
        aoe: i32,
        stun_ticks: u32,
    ) {
        for enemy in self.enemy_area_targets(caster, aim, crate::game::Radius::aoe(aoe), true) {
            self.apply_ability_stat_mod(
                enemy,
                ModifierKind::Stunned,
                Some(caster),
                AbilityId::CHAOTIC_OFFERING,
                Some(stun_ticks),
            );
        }
        let scepter_count = self.lv_int(
            caster,
            &WARLOCK_RAIN_OF_CHAOS_V.number_of_golems_scepter,
            level,
        );
        let scepter = scepter_count > 0;
        let count = if scepter { scepter_count as usize } else { 1 };
        for i in 0..count {
            let offset_x = if count > 1 {
                if i == 0 { -64 } else { 64 }
            } else {
                0
            };
            let pos = clamp_to_map(Vec2 {
                x: aim.x + rules::units(offset_x),
                y: aim.y,
            });
            self.spawn_warlock_golem(caster, level, pos, scepter);
        }
    }

    fn spawn_warlock_golem(
        &mut self,
        owner: Entity,
        level: usize,
        pos: Vec2,
        scepter: bool,
    ) -> Entity {
        let lvl = level.min(2);
        let def = if scepter {
            &WARLOCK_GOLEM_SCEPTER_UNITS[lvl]
        } else {
            &WARLOCK_GOLEM_UNITS[lvl]
        };
        let dur = self.lv_ticks(owner, &WARLOCK_RAIN_OF_CHAOS_V.golem_duration, lvl);
        let golem = self.spawn_timed_summon(
            owner,
            AbilityId::CHAOTIC_OFFERING,
            def,
            pos,
            dur,
            None,
            MAX_WARLOCK_GOLEMS_PER_OWNER,
        );
        self.put_stat_modifier(
            golem,
            Modifier::from_delta(
                ModifierKind::stat_mod(
                    EffectId::WARLOCK_GOLEM_IMMOLATION,
                    self.laid_stat(EffectId::WARLOCK_GOLEM_IMMOLATION, owner, lvl)
                        .delta,
                    ModFlags::NONE,
                ),
                Some(owner),
                Some(Inflictor::Ability(AbilityId::CHAOTIC_OFFERING)),
                Some(dur),
            )
            .with_cached_radius(Some(lvl as i32)),
        );
        golem
    }

    /// Spawns a bounded Eldritch Summoning Minor Imp owned by `owner` at `pos`.
    pub(crate) fn spawn_warlock_imp(&mut self, owner: Entity, pos: Vec2) -> Entity {
        let dur = self.lv_ticks(owner, &WARLOCK_ELDRITCH_SUMMONING_V.minor_imp_duration, 0);
        let hp = self.lv_int(owner, &WARLOCK_ELDRITCH_SUMMONING_V.imp_health, 0);
        let imp = self.spawn_timed_summon(
            owner,
            AbilityId::ELDRITCH_SUMMONING,
            &WARLOCK_IMP_UNIT,
            clamp_to_map(pos),
            dur,
            None,
            MAX_WARLOCK_IMPS_PER_OWNER,
        );
        let extra_hp = (hp - WARLOCK_IMP_UNIT.max_hp).max(0);
        if extra_hp > 0 {
            self.stat_bonus.insert(
                imp,
                StatBonus {
                    max_hp: extra_hp,
                    damage: 0,
                    ..Default::default()
                },
            );
        }
        let extra_speed = self.laid_stat(EffectId::WARLOCK_IMP_SPEED, owner, 0).delta;
        if extra_speed.move_speed != 0 {
            self.apply_ability_mod(
                imp,
                ModifierKind::stat_mod(EffectId::WARLOCK_IMP_SPEED, extra_speed, ModFlags::NONE),
                Some(owner),
                AbilityId::ELDRITCH_SUMMONING,
                Some(dur),
            );
        }
        self.ensure_stats(imp);
        self.fill_pools(imp);
        imp
    }

    /// Warlock Golem Flaming Fists (breakable): melee attacks deal 40/50/60 Pure AoE bonus
    /// damage (piercing BKB) to enemies in 300 radius around the attacked target.
    pub(crate) fn on_attack_landed_warlock(&mut self, by: Entity, on: Entity, dealt: i32) {
        if dealt <= 0 || self.broken(by) {
            return;
        }
        let Some(lvl) = self.modifiers.get(by).and_then(|m| {
            m.active().find_map(|h| {
                (h.kind.effect_id() == EffectId::WARLOCK_GOLEM_IMMOLATION)
                    .then_some(self.modifiers.cached_radius(h).unwrap_or(0).max(0) as usize)
            })
        }) else {
            return;
        };
        let Some(at) = self.pos(on) else {
            return;
        };
        let dmg = WARLOCK_GOLEM_FLAMING_FISTS_V.damage.at(lvl.min(2)).int();
        let radius = WARLOCK_GOLEM_FLAMING_FISTS_V.radius.at(lvl.min(2)).int();
        let amp = self.outgoing_spell_amp_bp(Some(by), DamageKind::Pure);
        for enemy in self.enemy_area_targets(by, at, crate::game::Radius::aoe(radius), true) {
            let mut hit = Hit::spell(
                Some(by),
                Some(Inflictor::Ability(AbilityId::CHAOTIC_OFFERING)),
                enemy,
                dmg,
                DamageKind::Pure,
                amp,
            );
            hit.pierces_immunity = true;
            self.hits.push_back(hit);
        }
    }

    fn explode_warlock_imp(&mut self, owner: Entity, pos: Vec2) {
        let dmg = self.lv_int(owner, &WARLOCK_ELDRITCH_SUMMONING_V.imp_explode, 0);
        let rad = self.lv_int(owner, &WARLOCK_IMP_EXPLODE_V.explosion_radius, 0);
        if dmg <= 0 || rad <= 0 {
            return;
        }
        let nonhero_reduce = WARLOCK_IMP_EXPLODE_V.explosion_nonhero_reduce.first().int();
        let amp = self.outgoing_spell_amp_bp(Some(owner), DamageKind::Magical);
        for enemy in self.enemy_area_targets(owner, pos, crate::game::Radius::aoe(rad), true) {
            let dealt = if self.is_hero(enemy) {
                dmg
            } else {
                dmg * (100 - nonhero_reduce) / 100
            };
            if dealt > 0 {
                self.push_spell_hit(
                    Some(owner),
                    AbilityId::ELDRITCH_SUMMONING,
                    enemy,
                    dealt,
                    DamageKind::Magical,
                    amp,
                );
            }
        }
    }

    /// Triggers a Minor Imp's explosion when its 15s `TimedLife` expires in `tick_expiries`.
    pub(crate) fn on_warlock_imp_lapsed(&mut self, entity: Entity) {
        let Some(owner) = self
            .timed_summons
            .0
            .iter()
            .find(|s| s.entity == entity && s.ability == AbilityId::ELDRITCH_SUMMONING)
            .map(|s| s.owner)
        else {
            return;
        };
        if let Some(pos) = self.pos(entity) {
            self.explode_warlock_imp(owner, pos);
        }
    }

    /// Death hook for Warlock:
    /// 1. L25 Right talent (`golem_on_death`): spawns a Chaotic Offering Golem on caster death.
    /// 2. A Minor Imp that detonates on contact explodes. An enemy kill defuses it.
    /// 3. Innate Eldritch Summoning: enemies dying under Fatal Bonds, Shadow Word, or Upheaval
    ///    spawn a Minor Imp for the caster.
    #[inline(never)]
    pub(super) fn on_unit_death_warlock(
        &mut self,
        fallen: Entity,
        credit: &super::fight::FallCredit,
    ) {
        let Some(pos) = self.pos(fallen) else {
            return;
        };

        // 1. L25 Right talent: Golem on death (AD-ready: keyed on CHAOTIC_OFFERING).
        let ult_lvl = self.carried_level(fallen, AbilityId::CHAOTIC_OFFERING);
        if ult_lvl > 0 && !self.wears_illusion(fallen) {
            let idx = usize::from(ult_lvl - 1);
            if self.lv_int(fallen, &WARLOCK_RAIN_OF_CHAOS_V.golem_on_death, idx) > 0 {
                let scepter = self.has_scepter(fallen);
                self.spawn_warlock_golem(fallen, idx, pos, scepter);
            }
        }

        if self.timed_summons.iter().any(|summon| {
            summon.entity == fallen && summon.ability == AbilityId::ELDRITCH_SUMMONING
        }) {
            if !credit
                .killer
                .is_some_and(|killer| killer != fallen && self.is_hero(killer))
            {
                self.on_warlock_imp_lapsed(fallen);
            }
            return;
        }

        // 3. Innate Eldritch Summoning: spawn Minor Imp when an enemy dies under Warlock's spells.
        if self.structure(fallen) || self.kind.get(fallen) == Some(&UnitKind::Ward) {
            return;
        }
        let warlock_owner = self
            .modifiers
            .get(fallen)
            .into_iter()
            .flat_map(|m| m.active())
            .find_map(|h| {
                matches!(
                    h.kind.effect_id(),
                    EffectId::FATAL_BONDS | EffectId::SHADOW_WORD | EffectId::UPHEAVAL
                )
                .then_some(h.source)
                .flatten()
            });
        if let Some(owner) = warlock_owner
            && self.carried_level(owner, AbilityId::ELDRITCH_SUMMONING) > 0
            && !self.broken(owner)
            && !self.wears_illusion(owner)
            && self.foes(owner, fallen)
        {
            self.spawn_warlock_imp(owner, pos);
        }
    }

    /// Per-tick pass for Warlock:
    /// 1. Active Upheaval channels (ramping slow, ally AS talent, ramping Magical DoT, Shard Imps).
    /// 2. Warlock Golem Permanent Immolation periodic Magical aura.
    /// 3. Minor Imp chase AI (orders idle imps to attack nearest enemy).
    #[inline(never)]
    pub(crate) fn tick_warlock(&mut self) {
        self.tick_upheavals();
        self.tick_golem_immolation();
        self.tick_warlock_imps();
    }

    fn tick_upheavals(&mut self) {
        // 1. Upheaval zones.
        let mut upheavals: Vec<(Entity, usize, Vec2, i32, u32)> = Vec::new();
        for z in self.owned_effects.records.ground_zones.iter_mut() {
            if z.ability != AbilityId::UPHEAVAL || z.remaining_ticks == 0 {
                continue;
            }
            z.modifier_ticks = z.modifier_ticks.saturating_add(1);
            upheavals.push((
                z.owner,
                z.damage.max(0) as usize,
                z.center,
                z.radius,
                z.modifier_ticks,
            ));
        }
        for (owner, lvl, center, radius, elapsed) in upheavals {
            if self.alive(owner) {
                self.apply_upheaval_slow_and_as(owner, lvl, center, radius, elapsed);
                self.tick_upheaval_damage_and_imps(owner, lvl, center, radius, elapsed);
            }
        }
    }

    fn apply_upheaval_slow_and_as(
        &mut self,
        owner: Entity,
        lvl: usize,
        center: Vec2,
        radius: i32,
        elapsed: u32,
    ) {
        let linger = self
            .lv_ticks(owner, &WARLOCK_UPHEAVAL_V.duration, lvl)
            .max(1);
        let [slow, haste] = [EffectId::UPHEAVAL, EffectId::UPHEAVAL_ALLY].map(|effect| {
            let values = self.caster_values(owner);
            let laying = Laying::new(lvl, &values).with_age(elapsed, 0);
            Self::effect_stat(effect, &laying).delta
        });
        let slow_mod = ModifierKind::stat_mod(EffectId::UPHEAVAL, slow, ModFlags::NONE);
        for enemy in self.enemy_area_targets(owner, center, crate::game::Radius::aoe(radius), true)
        {
            self.apply_ability_mod(
                enemy,
                slow_mod,
                Some(owner),
                AbilityId::UPHEAVAL,
                Some(linger),
            );
        }

        let aspd_per_sec = self.lv_int(owner, &WARLOCK_UPHEAVAL_V.aspd_per_second, lvl);
        if aspd_per_sec > 0 {
            let ally_mod = ModifierKind::stat_mod(EffectId::UPHEAVAL_ALLY, haste, ModFlags::NONE);
            for ally in self.allies_in_radius(owner, center, radius, true) {
                self.apply_ability_mod(
                    ally,
                    ally_mod,
                    Some(owner),
                    AbilityId::UPHEAVAL,
                    Some(linger),
                );
            }
        }
    }

    fn tick_upheaval_damage_and_imps(
        &mut self,
        owner: Entity,
        lvl: usize,
        center: Vec2,
        radius: i32,
        elapsed: u32,
    ) {
        let dmg_interval = self
            .lv_ticks(owner, &WARLOCK_UPHEAVAL_V.damage_tick_interval, lvl)
            .max(1);
        if elapsed.is_multiple_of(dmg_interval) {
            let elapsed_secs = (elapsed / rules::TICKS_PER_SECOND) as i32;
            let base_dmg = self.lv_int(owner, &WARLOCK_UPHEAVAL_V.base_damage, lvl);
            let dps = self.lv_int(owner, &WARLOCK_UPHEAVAL_V.damage_per_second, lvl);
            let max_dmg = self.lv_int(owner, &WARLOCK_UPHEAVAL_V.max_damage, lvl);
            let dmg = (base_dmg + elapsed_secs * dps).min(max_dmg);
            if dmg > 0 {
                let amp = self.outgoing_spell_amp_bp(Some(owner), DamageKind::Magical);
                for enemy in
                    self.enemy_area_targets(owner, center, crate::game::Radius::aoe(radius), true)
                {
                    self.push_spell_hit(
                        Some(owner),
                        AbilityId::UPHEAVAL,
                        enemy,
                        dmg,
                        DamageKind::Magical,
                        amp,
                    );
                }
            }
        }

        let imps_interval = self
            .lv_ticks(owner, &WARLOCK_UPHEAVAL_V.imps_interval, lvl)
            .max(1);
        if self.has_shard(owner) && elapsed.is_multiple_of(imps_interval) {
            self.spawn_warlock_imp(owner, center);
        }
    }

    fn tick_golem_immolation(&mut self) {
        // 2. Warlock Golem Permanent Immolation (`tick_interval` = 0.5 s Magical aura, breakable;
        //    cadence verified live on Dota 7.42a build 7029).
        let interval_ticks = WARLOCK_GOLEM_PERMANENT_IMMOLATION_V
            .tick_interval
            .first()
            .secs()
            .ticks()
            .max(1);
        if self.tick.is_multiple_of(interval_ticks) {
            let golems: Vec<(Entity, usize, Vec2)> = self
                .entities
                .iter()
                .filter_map(|e| {
                    if !self.alive(e) || self.broken(e) {
                        return None;
                    }
                    let pos = self.pos(e)?;
                    let lvl = self.modifiers.get(e)?.active().find_map(|h| {
                        (h.kind.effect_id() == EffectId::WARLOCK_GOLEM_IMMOLATION)
                            .then_some(self.modifiers.cached_radius(h).unwrap_or(0).max(0) as usize)
                    })?;
                    Some((e, lvl.min(2), pos))
                })
                .collect();
            let radius = WARLOCK_GOLEM_PERMANENT_IMMOLATION_V
                .aura_radius
                .first()
                .int();
            for (golem, lvl, pos) in golems {
                let dps = WARLOCK_GOLEM_PERMANENT_IMMOLATION_V
                    .aura_damage
                    .at(lvl)
                    .int();
                let beat_dmg = dotaoss_core::Damage::whole(dps).ratio(
                    i64::from(interval_ticks),
                    i64::from(rules::TICKS_PER_SECOND),
                );
                let amp = self.outgoing_spell_amp_bp(Some(golem), DamageKind::Magical);
                for enemy in
                    self.enemy_area_targets(golem, pos, crate::game::Radius::aoe(radius), true)
                {
                    self.push_spell_damage(
                        Some(golem),
                        AbilityId::CHAOTIC_OFFERING,
                        enemy,
                        beat_dmg,
                        DamageKind::Magical,
                        amp,
                    );
                }
            }
        }
    }

    fn tick_warlock_imps(&mut self) {
        // 3. Minor Imp chase AI: order idle imps toward nearest enemy (build 7029 imps actively
        //    seek targets beyond their 500u AttackAcquisitionRange).
        let imps: Vec<(Entity, Vec2)> = self
            .timed_summons
            .0
            .iter()
            .filter(|s| s.ability == AbilityId::ELDRITCH_SUMMONING && self.alive(s.entity))
            .filter_map(|s| Some((s.entity, self.pos(s.entity)?)))
            .collect();
        for (imp, pos) in imps {
            if let Some(target) = self
                .enemy_area_query(
                    imp,
                    pos,
                    crate::game::Radius::aoe(
                        dotaoss_core::engine_constants::WARLOCK_IMP_CHASE_RADIUS,
                    ),
                    true,
                )
                .and_then(|query| self.acquire(imp, query, Prefer::HeroThenNearest))
                && let Some(tpos) = self.pos(target)
            {
                let armed = self.modifiers.get(imp).is_some_and(|m| {
                    m.active().any(|h| {
                        h.kind == ModifierKind::TimedLife
                            && h.ticks_total
                                .zip(h.ticks_left)
                                .is_some_and(|(tot, left)| tot.saturating_sub(left) >= 15)
                    })
                });
                if armed && pos.within(tpos, rules::units(125)) {
                    // Explode on contact after brief arming delay.
                    self.kill_by_hp_removal(imp, imp);
                } else {
                    self.set_order(
                        imp,
                        UnitOrder::Attack {
                            target,
                            last_seen: tpos,
                        },
                    );
                }
            }
        }
    }
}
