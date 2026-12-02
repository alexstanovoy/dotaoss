//! Warlock (`npc_dota_hero_warlock`) abilities: Fatal Bonds, Shadow Word, Upheaval,
//! Eldritch Summoning (innate), and Chaotic Offering.

use bota_core::heroes::warlock::data::{
    WARLOCK_ELDRITCH_SUMMONING_V, WARLOCK_FATAL_BONDS_V, WARLOCK_RAIN_OF_CHAOS_V,
    WARLOCK_SHADOW_WORD_V, WARLOCK_UPHEAVAL_V,
};
use bota_core::heroes::warlock::{
    WARLOCK_GOLEM_SCEPTER_UNITS, WARLOCK_GOLEM_UNITS, WARLOCK_IMP_UNIT,
};
use bota_core::{DamageFlags, Dispel, ModFlags, ModifierKind, StatDelta, clamp_to_map, rules};
use bota_proto::{AbilityId, DamageKind, EffectId, Inflictor, Target, UnitKind, Vec2};

use crate::engine::Entity;
use crate::game::{
    CooldownAdjust, GroundZone, Hit, Landed, Modifier, Prefer, StatBonus, UnitOrder, World,
};

/// Hard per-owner cap on active Warlock Golems.
pub(crate) const MAX_WARLOCK_GOLEMS_PER_OWNER: usize = 4;

/// Hard per-owner cap on active Eldritch Summoning Minor Imps.
pub(crate) const MAX_WARLOCK_IMPS_PER_OWNER: usize = 8;

/// Warlock Golem Permanent Immolation radius (world units) and DPS per ultimate level (VPK 6989).
const GOLEM_IMMOLATION_RADIUS: i32 = 300;
const GOLEM_IMMOLATION_DPS: [i32; 3] = [30, 45, 60];

/// Warlock Golem Flaming Fists Pure AoE damage per ultimate level and radius (VPK 6989).
const FLAMING_FISTS_RADIUS: i32 = 300;
const FLAMING_FISTS_PURE_DAMAGE: [i32; 3] = [40, 50, 60];

/// Warlock Minor Imp explosion non-hero damage reduction percentage (VPK 6989: 50%).
const IMP_EXPLOSION_NONHERO_REDUCE_PCT: i32 = 50;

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

        let mut linked = vec![uc.target];
        if max_count > 1 {
            let mut extra: Vec<(i64, Entity)> = self
                .enemy_area_targets(caster, uc.to, search_aoe, false)
                .into_iter()
                .filter(|&e| e != uc.target)
                .filter_map(|e| Some((self.pos(e)?.distance_squared(uc.to), e)))
                .collect();
            extra.sort_by_key(|&(d2, e)| (d2, e.index().0));
            for (_, e) in extra.into_iter().take(max_count - 1) {
                linked.push(e);
            }
        }
        for victim in linked {
            self.put_modifier(
                victim,
                Modifier {
                    cached_radius: Some(share_pct),
                    ..Modifier::new(
                        ModifierKind::StatMod {
                            effect: EffectId::FATAL_BONDS,
                            dispel: Dispel::Basic,
                            delta: StatDelta::ZERO,
                            flags: ModFlags::NONE,
                            stackable: false,
                        },
                        Some(caster),
                        Some(Inflictor::Ability(AbilityId::FATAL_BONDS)),
                        Some(dur),
                    )
                },
            );
        }
        true
    }

    /// Fatal Bonds damage sharing: when any bonded unit takes non-removal, non-reflected damage,
    /// shares `share_pct`% of pre-mitigation `original_damage` with the SAME `DamageKind` (not HP
    /// Removal) to all other alive bonded enemies from the same caster with zero recursion.
    pub(crate) fn on_damage_warlock(&mut self, felt: &[Landed]) {
        let mut shared_hits: Vec<Hit> = Vec::new();
        let bond_flags = DamageFlags::REFLECTION
            .union(DamageFlags::NO_SPELL_AMPLIFICATION)
            .union(DamageFlags::NO_SPELL_LIFESTEAL);
        for blow in felt {
            if blow.removal
                || blow.reflected
                || blow.amount <= 0
                || blow.original_damage() <= 0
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
                if held.kind.effect_id() != EffectId::FATAL_BONDS {
                    continue;
                }
                let (Some(caster), Some(share_pct)) = (held.source, held.cached_radius) else {
                    continue;
                };
                let shared =
                    (i64::from(blow.original_damage()) * i64::from(share_pct) / 100) as i32;
                if shared <= 0 {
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
                            h.kind.effect_id() == EffectId::FATAL_BONDS && h.source == Some(caster)
                        })
                    });
                    if linked {
                        let mut hit = Hit::spell(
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
        let ms_pct = self.lv_int(
            caster,
            &WARLOCK_SHADOW_WORD_V.shard_movement_speed_pct,
            level,
        );
        let ally_mod = self.shadow_word_modifier(dps, ms_pct as i16, true);
        let enemy_mod = self.shadow_word_modifier(dps, -(ms_pct as i16), false);
        let mut allies = self.allies_in_radius(caster, uc.to, aoe, true);
        if self.team.get(uc.target) == Some(&uc.side) && !allies.contains(&uc.target) {
            allies.push(uc.target);
        }
        for ally in allies {
            self.apply_ability_stat_mod(
                ally,
                ally_mod,
                Some(caster),
                AbilityId::SHADOW_WORD,
                Some(dur),
            );
        }

        // 7.42 BKB: Shadow Word Magical DoT hits BKB'd enemies (mitigated by BKB +60% MR),
        // while `Periodic.delta` (L10 slow) is suppressed dormantly by `modifier_suppressed_by_immunity`.
        let mut enemies = self.enemy_area_targets(caster, uc.to, aoe, true);
        if self.team.get(uc.target) != Some(&uc.side) && !enemies.contains(&uc.target) {
            enemies.push(uc.target);
        }
        for enemy in enemies {
            self.apply_ability_stat_mod(
                enemy,
                enemy_mod,
                Some(caster),
                AbilityId::SHADOW_WORD,
                Some(dur),
            );
        }
        true
    }

    fn shadow_word_modifier(&self, dps: i32, move_speed_pct: i16, is_heal: bool) -> ModifierKind {
        // Whole-second beats preserve odd per-second values across the full duration.
        ModifierKind::Periodic {
            effect: EffectId::SHADOW_WORD,
            dispel: Dispel::Basic,
            interval_ticks: rules::TICKS_PER_SECOND as u16,
            amount: dps.max(1),
            kind: DamageKind::Magical,
            is_heal,
            lethal: !is_heal,
            since: self.tick,
            delta: StatDelta {
                move_speed_pct,
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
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
            owner: caster,
            team,
            ability: AbilityId::UPHEAVAL,
            center: aim,
            radius,
            remaining_ticks: channel_ticks + 1,
            interval_ticks: u16::MAX,
            next_tick_in: u16::MAX,
            damage: lvl as i32,
            damage_kind: DamageKind::Magical,
            damage_amp_bp: rules::NOMINAL_BP,
            is_heal: false,
            affect_enemies: false,
            affect_allies: false,
            pierces_bkb: true,
            heroes_only: false,
            modifier: None,
            modifier_ticks: 0,
            vision_radius: 0,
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
        let delay_u16 = delay_ticks.min(u32::from(u16::MAX)) as u16;
        self.spawn_ground_zone(GroundZone {
            owner: caster,
            team,
            ability: AbilityId::CHAOTIC_OFFERING,
            center: aim,
            radius: aoe,
            remaining_ticks: delay_ticks,
            interval_ticks: delay_u16,
            next_tick_in: delay_u16,
            damage: level as i32,
            damage_kind: DamageKind::Magical,
            damage_amp_bp: rules::NOMINAL_BP,
            is_heal: false,
            affect_enemies: false,
            affect_allies: false,
            pierces_bkb: true,
            heroes_only: false,
            modifier: None,
            modifier_ticks: stun_ticks,
            vision_radius: 0,
        });
        true
    }

    pub(crate) fn try_land_chaotic_offering(&mut self, zone: &crate::game::GroundZone) -> bool {
        if zone.ability != AbilityId::CHAOTIC_OFFERING {
            return false;
        }
        self.land_chaotic_offering(
            zone.owner,
            zone.damage.max(0) as usize,
            zone.center,
            zone.radius,
            zone.modifier_ticks,
        );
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
        for enemy in self.enemy_area_targets(caster, aim, aoe, true) {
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
        let bonus_armor = self.lv_int(owner, &WARLOCK_RAIN_OF_CHAOS_V.bonus_armor, lvl);
        let bonus_resist = self.lv_int(owner, &WARLOCK_RAIN_OF_CHAOS_V.bonus_damage_resist, lvl);
        self.put_stat_modifier(
            golem,
            Modifier {
                cached_radius: Some(lvl as i32),
                ..Modifier::new(
                    ModifierKind::StatMod {
                        effect: EffectId::WARLOCK_GOLEM_IMMOLATION,
                        dispel: Dispel::No,
                        delta: StatDelta {
                            armor_tenths: (bonus_armor * 10) as i16,
                            incoming_damage_pct: -(bonus_resist as i16),
                            ..StatDelta::ZERO
                        },
                        flags: ModFlags::NONE,
                        stackable: false,
                    },
                    Some(owner),
                    Some(Inflictor::Ability(AbilityId::CHAOTIC_OFFERING)),
                    Some(dur),
                )
            },
        );
        golem
    }

    /// Spawns a bounded Eldritch Summoning Minor Imp owned by `owner` at `pos`.
    pub(crate) fn spawn_warlock_imp(&mut self, owner: Entity, pos: Vec2) -> Entity {
        let dur = self.lv_ticks(owner, &WARLOCK_ELDRITCH_SUMMONING_V.minor_imp_duration, 0);
        let hp = self.lv_int(owner, &WARLOCK_ELDRITCH_SUMMONING_V.imp_health, 0);
        let speed = self.lv_int(owner, &WARLOCK_ELDRITCH_SUMMONING_V.imp_speed, 0);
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
                },
            );
        }
        let extra_ms = speed - WARLOCK_IMP_UNIT.move_speed;
        if extra_ms != 0 {
            self.apply_ability_mod(
                imp,
                ModifierKind::StatMod {
                    effect: EffectId::WARLOCK_IMP_SPEED,
                    dispel: Dispel::No,
                    delta: StatDelta {
                        move_speed: extra_ms as i16,
                        ..StatDelta::ZERO
                    },
                    flags: ModFlags::NONE,
                    stackable: false,
                },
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
                    .then_some(h.cached_radius.unwrap_or(0).max(0) as usize)
            })
        }) else {
            return;
        };
        let Some(at) = self.pos(on) else {
            return;
        };
        let dmg = FLAMING_FISTS_PURE_DAMAGE[lvl.min(2)];
        let amp = self.outgoing_spell_amp_bp(Some(by), DamageKind::Pure);
        for enemy in self.enemy_area_targets(by, at, FLAMING_FISTS_RADIUS, true) {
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
        let rad = self.lv_int(
            owner,
            &WARLOCK_ELDRITCH_SUMMONING_V.tooltip_imp_explode_radius,
            0,
        );
        if dmg <= 0 || rad <= 0 {
            return;
        }
        let amp = self.outgoing_spell_amp_bp(Some(owner), DamageKind::Magical);
        for enemy in self.enemy_area_targets(owner, pos, rad, true) {
            let dealt = if self.is_hero(enemy) {
                dmg
            } else {
                dmg * (100 - IMP_EXPLOSION_NONHERO_REDUCE_PCT) / 100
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
    /// 2. Minor Imp death: explodes dealing Magical damage in `tooltip_imp_explode_radius` (400u).
    /// 3. Innate Eldritch Summoning: enemies dying under Fatal Bonds, Shadow Word, or Upheaval
    ///    spawn a Minor Imp for the caster.
    pub(crate) fn on_unit_death_warlock(&mut self, fallen: Entity) {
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

        // 2. Minor Imp explosion on death (7.42 BKB: Magical damage hits BKB'd enemies).
        if let Some(owner) = self
            .timed_summons
            .0
            .iter()
            .find(|s| s.entity == fallen && s.ability == AbilityId::ELDRITCH_SUMMONING)
            .map(|s| s.owner)
        {
            self.explode_warlock_imp(owner, pos);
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
        let slow_per_sec = self.lv_int(owner, &WARLOCK_UPHEAVAL_V.slow_per_second, lvl);
        let max_slow = self.lv_int(owner, &WARLOCK_UPHEAVAL_V.max_slow, lvl);
        let linger = self
            .lv_ticks(owner, &WARLOCK_UPHEAVAL_V.duration, lvl)
            .max(1);
        let slow_pct = (((elapsed as i64 * i64::from(slow_per_sec))
            / i64::from(rules::TICKS_PER_SECOND)) as i32)
            .max(slow_per_sec / 2)
            .min(max_slow);
        let slow_mod = ModifierKind::StatMod {
            effect: EffectId::UPHEAVAL,
            dispel: Dispel::Basic,
            delta: StatDelta {
                move_speed_pct: -(slow_pct as i16),
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
            stackable: false,
        };
        for enemy in self.enemy_area_targets(owner, center, radius, true) {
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
            let aspd = (((elapsed as i64 * i64::from(aspd_per_sec))
                / i64::from(rules::TICKS_PER_SECOND)) as i32)
                .max(aspd_per_sec / 2)
                .min(aspd_per_sec * 16);
            let ally_mod = ModifierKind::StatMod {
                effect: EffectId::UPHEAVAL_ALLY,
                dispel: Dispel::Basic,
                delta: StatDelta {
                    attack_speed: aspd as i16,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
                stackable: false,
            };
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
                for enemy in self.enemy_area_targets(owner, center, radius, true) {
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
        // 2. Warlock Golem Permanent Immolation (1s Magical aura, breakable, 7.42 BKB rules).
        if self.tick.is_multiple_of(rules::TICKS_PER_SECOND) {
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
                            .then_some(h.cached_radius.unwrap_or(0).max(0) as usize)
                    })?;
                    Some((e, lvl.min(2), pos))
                })
                .collect();
            for (golem, lvl, pos) in golems {
                let dps = GOLEM_IMMOLATION_DPS[lvl];
                let amp = self.outgoing_spell_amp_bp(Some(golem), DamageKind::Magical);
                for enemy in self.enemy_area_targets(golem, pos, GOLEM_IMMOLATION_RADIUS, true) {
                    self.push_spell_hit(
                        Some(golem),
                        AbilityId::CHAOTIC_OFFERING,
                        enemy,
                        dps,
                        DamageKind::Magical,
                        amp,
                    );
                }
            }
        }
    }

    fn tick_warlock_imps(&mut self) {
        // 3. Minor Imp chase AI: order idle imps toward nearest enemy.
        let imps: Vec<(Entity, Vec2)> = self
            .timed_summons
            .0
            .iter()
            .filter(|s| s.ability == AbilityId::ELDRITCH_SUMMONING && self.alive(s.entity))
            .filter_map(|s| Some((s.entity, self.pos(s.entity)?)))
            .collect();
        for (imp, pos) in imps {
            if let Some(target) = self
                .enemy_area_query(imp, pos, 1200, true)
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
