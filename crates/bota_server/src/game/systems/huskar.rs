//! Huskar (`npc_dota_hero_huskar`) abilities: Inner Fire, Burning Spear,
//! Berserker's Blood, Blood Magic (innate), and Life Break.

use bota_core::{
    Dispel as CoreDispel, Lv, ModFlags, ModifierKind as Mk, StatDelta, clamp_to_map, isqrt64,
    kind_def, move_towards, per_tick, rules,
};
use bota_proto::{
    AbilityId as Ab, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target, UnitKind,
};

use crate::engine::Entity;
use crate::game::{
    BerserkersShardPending, BurningSpearStack, CooldownAdjust, Dispel, DispelPower, Hit, HitEffect,
    LifeBreakLeap, MAX_BERSERKERS_SHARDS, MAX_BURNING_SPEARS, MAX_LIFE_BREAK_LEAPS, RemovalReason,
    World,
};
use bota_core::heroes::huskar::data::{
    HUSKAR_BERSERKERS_BLOOD_V as BERSERKERS_BLOOD_V, HUSKAR_BURNING_SPEAR_V as BURNING_SPEAR_V,
    HUSKAR_INNER_FIRE_V as INNER_FIRE_V, HUSKAR_LIFE_BREAK_V as LIFE_BREAK_V,
};

/// Maximum distance a Life Break target may move away before the leap aborts.
const LIFE_BREAK_BREAK_DISTANCE: i32 = 1400;

/// Arrival distance in world units for Life Break impact.
const LIFE_BREAK_IMPACT_DISTANCE: i32 = 128;

/// Maximum ticks a Life Break leap may last before timing out (bounded safety cap).
const LIFE_BREAK_MAX_TICKS: u16 = 120;

impl World {
    /// Whether `unit` holds the `Blood Magic` innate (AD-ready: keyed on `AbilityId::BLOOD_MAGIC`,
    /// never on `HeroId::HUSKAR`).
    pub(crate) fn has_blood_magic(&self, unit: Entity) -> bool {
        self.has_ability_or_innate(unit, Ab::BLOOD_MAGIC)
    }

    /// Pays `cost` via Blood Magic (non-lethal Magical self-damage, mitigated by Magic Resistance,
    /// cannot deny self) when `unit` holds `AbilityId::BLOOD_MAGIC`; returns `true` if Blood Magic
    /// handled the cost.
    pub(crate) fn pay_blood_magic_cost(&mut self, unit: Entity, cost: i32) -> bool {
        if !self.has_blood_magic(unit) {
            return false;
        }
        if cost > 0 && !self.wtf && self.alive(unit) {
            self.push_sparing(
                Some(unit),
                unit,
                cost,
                Dk::Magical,
                Some(Inflictor::Ability(Ab::BLOOD_MAGIC)),
                false,
            );
        }
        true
    }

    /// Q — Inner Fire: pays flat HP cost (non-lethal Magical self-damage, reduced by Magic Resist),
    /// deals AoE Magical damage (hits BKB'd enemies mitigated by MR), and silences & knocks back
    /// non-BKB enemies.
    pub(crate) fn cast_inner_fire(&mut self, caster: Entity, level: usize) -> bool {
        let Some(origin) = self.alive(caster).then(|| self.pos(caster)).flatten() else {
            return false;
        };
        let hp_cost = self.lv_int(caster, &INNER_FIRE_V.health_cost, level);
        if hp_cost > 0 && !self.wtf {
            self.push_sparing(
                Some(caster),
                caster,
                hp_cost,
                Dk::Magical,
                Some(Inflictor::Ability(Ab::INNER_FIRE)),
                false,
            );
        }
        let radius = self.lv_int(caster, &INNER_FIRE_V.radius, level);
        let damage = self.lv_int(caster, &INNER_FIRE_V.damage, level);
        let disarm_ticks = self
            .lv_ticks(caster, &INNER_FIRE_V.disarm_duration, level)
            .max(1);
        let max_kb = self.lv_int(caster, &INNER_FIRE_V.knockback_distance, level);
        let min_kb = self.lv_int(caster, &INNER_FIRE_V.min_knockback_distance, level);
        let knockback_ticks = |value: &Lv| self.lv_ticks(caster, value, level).max(1);
        let max_kb_ticks = knockback_ticks(&INNER_FIRE_V.knockback_duration);
        let min_kb_ticks = knockback_ticks(&INNER_FIRE_V.min_knockback_duration);
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);
        let wide_r = self.widened_of(caster, radius).to_int().max(1);

        for victim in self.enemy_area_targets(caster, origin, radius, true) {
            self.push_spell_hit(
                Some(caster),
                Ab::INNER_FIRE,
                victim,
                damage,
                Dk::Magical,
                amp,
            );
            if self.alive(victim) {
                self.silence_with_inner_fire(caster, victim, disarm_ticks);
                if !self.blocks_instant_effect(victim, false)
                    && let Some(vpos) = self.pos(victim)
                {
                    let dist = Fixed {
                        raw: isqrt64((vpos - origin).length_squared()) as i32,
                    }
                    .to_int();
                    // Push closer targets further toward the edge, clamped to [min_kb, max_kb].
                    let kb_dist = (wide_r - dist).clamp(min_kb, max_kb);
                    let ratio_bp = if max_kb > min_kb {
                        ((kb_dist - min_kb) * 10_000 / (max_kb - min_kb)).clamp(0, 10_000)
                    } else {
                        10_000
                    };
                    let kb_ticks = min_kb_ticks
                        + ((max_kb_ticks.saturating_sub(min_kb_ticks) as u64 * ratio_bp as u64)
                            / 10_000) as u32;
                    self.push_unit_away(
                        caster,
                        victim,
                        Ab::INNER_FIRE,
                        origin,
                        kb_dist,
                        kb_ticks.max(1),
                    );
                }
            }
        }
        true
    }

    fn silence_with_inner_fire(&mut self, caster: Entity, victim: Entity, disarm_ticks: u32) {
        self.apply_ability_stat_mod(
            victim,
            Mk::StatMod {
                effect: Ef::HUSKAR_INNER_FIRE_DISARM,
                dispel: CoreDispel::Basic,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::SILENCED,
            },
            Some(caster),
            Ab::INNER_FIRE,
            Some(disarm_ticks),
        );
    }

    fn valid_burning_spear_target(&self, on: Entity) -> bool {
        self.kind
            .get(on)
            .is_some_and(|&k| kind_def(k).struck_by_area_spells)
    }

    fn pay_burning_spear_hp(&mut self, caster: Entity, level: usize) {
        if self.wtf {
            return;
        }
        let pct = self.lv(caster, &BURNING_SPEAR_V.max_health_cost, level).0;
        let max_hp = self.stats.get(caster).map_or(0, |s| s.max_hp.to_int());
        let cost = (i64::from(max_hp) * i64::from(pct) / 100_000) as i32;
        if cost > 0 {
            self.push_sparing(
                Some(caster),
                caster,
                cost,
                Dk::Magical,
                Some(Inflictor::Ability(Ab::BURNING_SPEAR)),
                false,
            );
        }
    }

    /// W — Manual cast of Burning Spear: obeys attack cooldown and target attackability, then
    /// launches an orb-empowered attack at cast_range (450).
    pub(crate) fn cast_burning_spear(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Target::Unit(id) = target else {
            return false;
        };
        let Some(on) = self.of_wire(id).filter(|&u| self.alive(u)) else {
            return false;
        };
        let ready = self
            .action
            .get(caster)
            .is_some_and(|a| a.attack_cooldown == 0);
        let cast_r = self.ability_cast_range(caster, Ab::BURNING_SPEAR, level as u8 + 1, false);
        let atk_r = self
            .stats
            .get(caster)
            .map_or(0, |s| s.attack_range.to_int());
        let reach = rules::units(cast_r.max(atk_r) + rules::CAST_RANGE_MOTION_BUFFER);
        let ok = ready
            && self.alive(caster)
            && !self.disarmed(caster)
            && self.foes(caster, on)
            && self.can_see_of(caster, on)
            && self.open_to_attack_from(caster, on)
            && self.valid_burning_spear_target(on)
            && self.within_reach(caster, on, reach);
        if ok {
            let cycle = self.attack_cycle_beats(caster);
            if let Some(action) = self.action.get_mut(caster) {
                action.attack_cooldown = cycle;
            }
            self.pay_burning_spear_hp(caster, level);
            self.launch_orb_attack(caster, on, HitEffect::BurningSpear { level: level as u8 });
        }
        ok
    }

    /// Consumes autocast Burning Spear HP cost on a normal attack when enabled and legal.
    pub(crate) fn maybe_consume_burning_spear(&mut self, by: Entity, on: Entity) -> HitEffect {
        let lvl = self.carried_level(by, Ab::BURNING_SPEAR);
        let ok = lvl > 0
            && !self.wears_illusion(by)
            && !self.silenced(by)
            && self.foes(by, on)
            && self.ability_auto_cast(by, Ab::BURNING_SPEAR)
            && self.valid_burning_spear_target(on);
        if !ok {
            return HitEffect::None;
        }
        let idx = usize::from(lvl - 1);
        self.pay_burning_spear_hp(by, idx);
        HitEffect::BurningSpear { level: lvl - 1 }
    }

    /// Applies an independent stacking Burning Spear burn when an orb attack lands.
    /// Includes dormant application during Debuff Immunity. Roshan is excluded from the max-HP bonus.
    pub(crate) fn on_attack_landed_huskar(&mut self, by: Entity, on: Entity, fx: HitEffect) {
        let HitEffect::BurningSpear { level } = fx else {
            return;
        };
        if !self.alive(on) || self.is_spell_blocked(on, false) {
            return;
        }
        let lvl = usize::from(level);
        let flat_dps = self.lv_int(by, &BURNING_SPEAR_V.burn_damage, lvl);
        let max_hp_pct_milli = self.lv(by, &BURNING_SPEAR_V.burn_damage_max_pct, lvl).0;
        let pct_dps = if self.kind.get(on) == Some(&UnitKind::Roshan) {
            0
        } else {
            let target_max_hp = self.stats.get(on).map_or(0, |s| s.max_hp.to_int());
            (i64::from(target_max_hp) * i64::from(max_hp_pct_milli) / 100_000) as i32
        };
        let tick_damage = (flat_dps + pct_dps).max(1);
        let dur = self
            .lv_ticks(by, &BURNING_SPEAR_V.duration, lvl)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let amp = self.outgoing_spell_amp_bp(Some(by), Dk::Magical);

        if self.huskar.burning_spears.len() >= MAX_BURNING_SPEARS {
            self.huskar.burning_spears.remove(0);
        }
        self.huskar.burning_spears.push(BurningSpearStack {
            source: by,
            target: on,
            tick_damage,
            remaining_ticks: dur,
            next_tick_in: rules::TICKS_PER_SECOND as u16,
            damage_amp_bp: amp,
        });
        self.sync_burning_spear_indicator(on, Some(by));
    }

    fn sync_burning_spear_indicator(&mut self, target: Entity, latest_source: Option<Entity>) {
        let (count, max_rem, src) = self
            .huskar
            .burning_spears
            .iter()
            .filter(|s| s.target == target)
            .fold((0u16, 0u16, latest_source), |(c, r, s), st| {
                (
                    c.saturating_add(1),
                    r.max(st.remaining_ticks),
                    s.or(Some(st.source)),
                )
            });
        if count == 0 {
            self.remove_modifiers_where(target, RemovalReason::Expired, |h| {
                h.kind.effect_id() == Ef::HUSKAR_BURNING_SPEAR
            });
            return;
        }
        self.apply_ability_mod(
            target,
            Mk::Stacks {
                effect: Ef::HUSKAR_BURNING_SPEAR,
                dispel: CoreDispel::No,
                stacks: count,
                max_stacks: MAX_BURNING_SPEARS as u16,
                per_stack: StatDelta::ZERO,
            },
            src,
            Ab::BURNING_SPEAR,
            Some(u32::from(max_rem)),
        );
    }

    /// E — Berserker's Blood active (Aghanim's Shard — Cauterize): pays 30% current HP
    /// (non-lethal), immediately applies a Basic Dispel (counting dispelled debuffs), and after
    /// `activation_delay` (3s) heals the consumed HP plus `3%` max HP per dispelled debuff.
    pub(crate) fn cast_berserkers_blood(
        &mut self,
        caster: Entity,
        level: usize,
    ) -> Option<CooldownAdjust> {
        if !self.alive(caster) || self.lv_int(caster, &BERSERKERS_BLOOD_V.activatable, level) <= 0 {
            return None;
        }
        let consumed_hp = self.pay_berserkers_blood_cost(caster, level);
        let dispelled_debuffs = self
            .modifiers
            .get(caster)
            .map_or(0usize, |m| {
                m.active()
                    .filter(|h| {
                        bota_core::effect_def(h.kind.effect_id())
                            .is_some_and(|e| e.harmful && e.dispellable)
                    })
                    .count()
            })
            .min(usize::from(u8::MAX)) as u8;
        self.dispel(caster, Dispel::Debuffs, DispelPower::Basic);
        let delay = self
            .lv_ticks(caster, &BERSERKERS_BLOOD_V.activation_delay, level)
            .clamp(1, u32::from(u16::MAX));
        let heal_pct = self
            .lv_int(
                caster,
                &BERSERKERS_BLOOD_V.activation_heal_pct_per_debuff,
                level,
            )
            .clamp(0, 100) as u8;
        let cd_ticks = self.cooldown_after_rate(
            caster,
            self.lv_ticks(caster, &BERSERKERS_BLOOD_V.activation_cooldown, level),
        );
        self.apply_ability_mod(
            caster,
            Mk::StatMod {
                effect: Ef::HUSKAR_BERSERKERS_BLOOD_SHARD,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::NONE,
            },
            Some(caster),
            Ab::BERSERKERS_BLOOD,
            Some(delay),
        );
        self.huskar.shard_cleanses.retain(|p| p.unit != caster);
        if self.huskar.shard_cleanses.len() >= MAX_BERSERKERS_SHARDS {
            self.huskar.shard_cleanses.remove(0);
        }
        self.huskar.shard_cleanses.push(BerserkersShardPending {
            unit: caster,
            remaining_ticks: delay as u16,
            consumed_hp,
            dispelled_debuffs,
            heal_pct_per_debuff: heal_pct,
        });
        self.ensure_stats(caster);
        Some(CooldownAdjust::Set(cd_ticks))
    }

    fn pay_berserkers_blood_cost(&mut self, caster: Entity, level: usize) -> Fixed {
        let cost_pct = self.lv_int(caster, &BERSERKERS_BLOOD_V.activation_healthcost_pct, level);
        let mut consumed_hp = Fixed::ZERO;
        if cost_pct > 0
            && !self.wtf
            && let Some(hp) = self.health.get_mut(caster)
        {
            let before = hp.hp;
            let cost = Fixed {
                raw: (i64::from(before.raw) * i64::from(cost_pct) / 100) as i32,
            };
            hp.hp = (before - cost).max(Fixed::ONE);
            consumed_hp = (before - hp.hp).max(Fixed::ZERO);
        }
        consumed_hp
    }

    /// R — Life Break: applies a Basic Dispel to caster, grants Debuff Immunity + free pathing,
    /// and leaps toward the enemy target at `charge_speed` (1200 u/s).
    pub(crate) fn cast_life_break(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, Ab::LIFE_BREAK, target, None, false) else {
            return false;
        };
        let speed = self
            .lv_int(caster, &LIFE_BREAK_V.charge_speed, level)
            .max(1);
        let imm_resist = self
            .lv_int(caster, &LIFE_BREAK_V.immunity_resist, level)
            .clamp(0, 100) as i16;
        // Basic dispel on self at cast start.
        self.dispel(caster, Dispel::Debuffs, DispelPower::Basic);
        self.apply_ability_stat_mod(
            caster,
            Mk::StatMod {
                effect: Ef::HUSKAR_LIFE_BREAK_CHARGE,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta {
                    magic_resist_pct: imm_resist,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::DEBUFF_IMMUNE.and(ModFlags::FREE_PATHING),
            },
            Some(caster),
            Ab::LIFE_BREAK,
            Some(u32::from(LIFE_BREAK_MAX_TICKS)),
        );
        self.huskar.leaps.retain(|l| l.caster != caster);
        if self.huskar.leaps.len() >= MAX_LIFE_BREAK_LEAPS {
            let dropped = self.huskar.leaps.remove(0);
            self.end_life_break_charge(dropped.caster);
        }
        self.huskar.leaps.push(LifeBreakLeap {
            caster,
            target: uc.target,
            level: level as u8,
            speed_per_tick: per_tick(rules::units(speed)),
            remaining_ticks: LIFE_BREAK_MAX_TICKS,
            reflected: self.item_wave_c.reflecting,
        });
        self.forget_walk(caster);
        true
    }

    /// Per-tick Huskar update: ticks Burning Spear stacks, Shard delayed cleanses, and Life Break
    /// leaps.
    pub(crate) fn tick_huskar(&mut self) {
        self.tick_burning_spears();
        self.tick_berserkers_shard();
        self.tick_life_break_leaps();
    }

    fn tick_burning_spears(&mut self) {
        if self.huskar.burning_spears.is_empty() {
            return;
        }
        let stacks = std::mem::take(&mut self.huskar.burning_spears);
        let mut kept = Vec::with_capacity(stacks.len());
        let mut touched_targets: Vec<Entity> = Vec::new();
        for mut st in stacks {
            if !self.alive(st.target) {
                continue;
            }
            if st.next_tick_in <= 1 {
                if !self.is_spell_blocked(st.target, false) {
                    self.hits.push_back(Hit::spell(
                        Some(st.source),
                        Some(Inflictor::Ability(Ab::BURNING_SPEAR)),
                        st.target,
                        st.tick_damage,
                        Dk::Magical,
                        st.damage_amp_bp,
                    ));
                }
                st.next_tick_in = rules::TICKS_PER_SECOND as u16;
            } else {
                st.next_tick_in -= 1;
            }
            st.remaining_ticks = st.remaining_ticks.saturating_sub(1);
            if st.remaining_ticks > 0 {
                kept.push(st);
            } else if !touched_targets.contains(&st.target) {
                touched_targets.push(st.target);
            }
        }
        self.huskar.burning_spears = kept;
        for target in touched_targets {
            if self.entities.contains(target) {
                self.sync_burning_spear_indicator(target, None);
            }
        }
    }

    fn tick_berserkers_shard(&mut self) {
        if self.huskar.shard_cleanses.is_empty() {
            return;
        }
        let pending = std::mem::take(&mut self.huskar.shard_cleanses);
        let mut kept = Vec::with_capacity(pending.len());
        for mut item in pending {
            if !self.alive(item.unit) {
                continue;
            }
            if item.remaining_ticks > 1 {
                item.remaining_ticks -= 1;
                kept.push(item);
                continue;
            }
            // Cauterize delayed heal: always restores consumed HP + 3% max HP per dispelled debuff.
            let max_hp = self.stats.get(item.unit).map_or(Fixed::ZERO, |s| s.max_hp);
            let bonus_pct =
                (i64::from(item.dispelled_debuffs) * i64::from(item.heal_pct_per_debuff)).min(100);
            let bonus_heal = Fixed {
                raw: (i64::from(max_hp.raw) * bonus_pct / 100) as i32,
            };
            let heal_amt = item.consumed_hp + bonus_heal;
            if heal_amt > Fixed::ZERO {
                let healed = super::restoration::heal(
                    item.unit,
                    heal_amt,
                    None,
                    &self.stats,
                    &mut self.health,
                    &mut self.modifiers,
                );
                if healed > Fixed::ZERO {
                    self.tell_healed(
                        (item.unit, Inflictor::Ability(Ab::BERSERKERS_BLOOD)),
                        item.unit,
                        healed.to_int(),
                        0,
                    );
                }
            }
            self.ensure_stats(item.unit);
        }
        self.huskar.shard_cleanses = kept;
    }

    fn tick_life_break_leaps(&mut self) {
        if self.huskar.leaps.is_empty() {
            return;
        }
        let leaps = std::mem::take(&mut self.huskar.leaps);
        let mut kept = Vec::with_capacity(leaps.len());
        let break_r = rules::units(LIFE_BREAK_BREAK_DISTANCE);
        let impact_r = rules::units(LIFE_BREAK_IMPACT_DISTANCE);
        for mut leap in leaps {
            if leap.remaining_ticks == 0
                || !self.alive(leap.caster)
                || self.life_break_interrupted(leap.caster)
            {
                self.end_life_break_charge(leap.caster);
                continue;
            }
            let (Some(cpos), Some(tpos)) = (self.pos(leap.caster), self.pos(leap.target)) else {
                self.end_life_break_charge(leap.caster);
                continue;
            };
            if !self.alive(leap.target)
                || !cpos.within(tpos, break_r)
                || self
                    .stats
                    .get(leap.target)
                    .is_some_and(|s| s.out_of_world || s.invulnerable)
            {
                self.end_life_break_charge(leap.caster);
                continue;
            }
            let next = clamp_to_map(move_towards(cpos, tpos, leap.speed_per_tick));
            if let Some(t) = self.transform.get_mut(leap.caster) {
                t.pos = next;
            }
            self.forget_walk(leap.caster);
            if next.within(tpos, impact_r) {
                self.end_life_break_charge(leap.caster);
                self.land_life_break(leap);
                continue;
            }
            leap.remaining_ticks -= 1;
            if leap.remaining_ticks > 0 {
                kept.push(leap);
            } else {
                self.end_life_break_charge(leap.caster);
            }
        }
        // Leaps begun while these resolved (a Lotus Orb's reflection) go on after them, each
        // caster leaping once; one dropped by the bound ends its charge as any other does.
        let begun = std::mem::take(&mut self.huskar.leaps);
        kept.retain(|held| begun.iter().all(|leap| leap.caster != held.caster));
        kept.extend(begun);
        let excess = kept.len().saturating_sub(MAX_LIFE_BREAK_LEAPS);
        for dropped in kept.drain(..excess) {
            self.end_life_break_charge(dropped.caster);
        }
        self.huskar.leaps = kept;
    }

    /// Whether Huskar is leaping at a Life Break target: the leap owns his movement and swings.
    pub(crate) fn is_life_breaking(&self, caster: Entity) -> bool {
        self.huskar.leaps.iter().any(|leap| leap.caster == caster)
    }

    /// A disable that reaches past the leap's debuff immunity stops the motion, as any Dota
    /// motion controller is stopped: a stun, a hex, a cyclone or leaving the world.
    fn life_break_interrupted(&self, caster: Entity) -> bool {
        self.held(caster)
            || self.hexed(caster)
            || self.is_cycloned(caster)
            || self.is_out_of_world(caster)
    }

    fn end_life_break_charge(&mut self, caster: Entity) {
        if self.entities.contains(caster) {
            self.remove_stat_modifiers_where(caster, RemovalReason::Consumed, |h| {
                h.kind.effect_id() == Ef::HUSKAR_LIFE_BREAK_CHARGE
            });
            if self.alive(caster)
                && !self.is_cycloned(caster)
                && !self.is_out_of_world(caster)
                && let Some(pos) = self.pos(caster)
            {
                self.land_forced_move(caster, pos);
            }
        }
    }

    fn land_life_break(&mut self, leap: LifeBreakLeap) {
        if !self.resolve_unit_spell_target(leap.caster, leap.target, Ab::LIFE_BREAK, leap.reflected)
        {
            return;
        }
        let lvl = usize::from(leap.level);
        let slow_pct = self
            .lv_int(leap.caster, &LIFE_BREAK_V.movespeed, lvl)
            .abs()
            .clamp(0, 100) as i16;
        let as_slow = self
            .lv_int(leap.caster, &LIFE_BREAK_V.attack_speed, lvl)
            .abs()
            .clamp(0, 500) as i16;
        let slow_dur = self
            .lv_ticks(leap.caster, &LIFE_BREAK_V.ability_duration, lvl)
            .max(1);
        let taunt_dur = self.lv_ticks(leap.caster, &LIFE_BREAK_V.taunt_duration, lvl);

        self.deal_life_break_damage(&leap, lvl);

        self.apply_ability_mod(
            leap.target,
            Mk::StatMod {
                effect: Ef::HUSKAR_LIFE_BREAK_SLOW,
                dispel: CoreDispel::Basic,
                stackable: false,
                delta: StatDelta {
                    move_speed_pct: -slow_pct,
                    attack_speed: -as_slow,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
            },
            Some(leap.caster),
            Ab::LIFE_BREAK,
            Some(slow_dur),
        );
        if taunt_dur > 0 {
            self.apply_ability_mod(
                leap.target,
                Mk::Taunted {
                    effect: Ef::HUSKAR_LIFE_BREAK_TAUNT,
                },
                Some(leap.caster),
                Ab::LIFE_BREAK,
                Some(taunt_dur),
            );
        }
        self.ensure_stats(leap.target);
    }

    fn deal_life_break_damage(&mut self, leap: &LifeBreakLeap, lvl: usize) {
        let dmg_milli = self.lv(leap.caster, &LIFE_BREAK_V.health_damage, lvl).0;
        let cost_milli = self
            .lv(leap.caster, &LIFE_BREAK_V.health_cost_percent, lvl)
            .0;

        let target_hp = self.health.get(leap.target).map_or(0, |h| h.hp.to_int());
        let target_dmg = (i64::from(target_hp) * i64::from(dmg_milli) / 1000).max(0) as i32;
        if target_dmg > 0 {
            let amp = self.outgoing_spell_amp_bp(Some(leap.caster), Dk::Magical);
            let mut hit = Hit::spell(
                Some(leap.caster),
                Some(Inflictor::Ability(Ab::LIFE_BREAK)),
                leap.target,
                target_dmg,
                Dk::Magical,
                amp,
            );
            hit = hit.with_pierces_immunity(true);
            self.hits.push_back(hit);
        }

        let caster_hp = self.health.get(leap.caster).map_or(0, |h| h.hp.to_int());
        let self_dmg = (i64::from(caster_hp) * i64::from(cost_milli) / 1000).max(0) as i32;
        if self_dmg > 0 && !self.wtf {
            self.push_sparing(
                Some(leap.caster),
                leap.caster,
                self_dmg,
                Dk::Magical,
                Some(Inflictor::Ability(Ab::LIFE_BREAK)),
                false,
            );
        }
    }

    /// Cleans up Huskar runtime state on death, reincarnation, ResetHero, or despawn.
    pub(crate) fn teardown_huskar(&mut self, entity: Entity, full: bool) {
        self.huskar.shard_cleanses.retain(|p| p.unit != entity);
        let mut ended_casters = Vec::new();
        self.huskar.leaps.retain(|l| {
            let drop = l.caster == entity || l.target == entity;
            if drop && l.caster != entity {
                ended_casters.push(l.caster);
            }
            !drop
        });
        for caster in ended_casters {
            if self.entities.contains(caster) {
                self.remove_modifiers_where(caster, RemovalReason::Teardown, |h| {
                    h.kind.effect_id() == Ef::HUSKAR_LIFE_BREAK_CHARGE
                });
            }
        }
        let mut affected: Vec<Entity> = Vec::new();
        self.huskar.burning_spears.retain(|st| {
            let drop = st.target == entity || (full && st.source == entity);
            if drop && st.target != entity && !affected.contains(&st.target) {
                affected.push(st.target);
            }
            !drop
        });
        for target in affected {
            if self.entities.contains(target) {
                self.sync_burning_spear_indicator(target, None);
            }
        }
    }
}
