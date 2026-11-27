//! Lina (`npc_dota_hero_lina`) abilities: Dragon Slave, Light Strike Array, Fiery Soul,
//! Flame Cloak (Scepter), Slow Burn (innate), and Laguna Blade (with Shard Supercharged).

use bota_core::heroes::lina::{
    DRAGON_SLAVE_DATA, FIERY_SOUL_DATA, FLAME_CLOAK_DATA, LAGUNA_BLADE_DATA,
    LIGHT_STRIKE_ARRAY_DATA, SLOW_BURN_DATA,
};
use bota_core::rules;
use bota_core::{Control, Dispel, ModFlags, ModifierKind, StatDelta};
use bota_proto::{AbilityId, DamageKind, EffectId, Fixed, Inflictor, Target, Vec2};

use crate::engine::Entity;
use crate::game::{
    Hit, Landed, LinearWave, MAX_PENDING_LAGUNA, MAX_PENDING_LSA, PendingLaguna, PendingLsa, World,
};

/// Maximum concurrent independent Slow Burn periodic debuffs per target (bounded DoS cap).
const MAX_SLOW_BURN_PER_TARGET: usize = 16;

impl World {
    /// Casts Dragon Slave: launches a linear magical flame wave along the cast direction.
    pub(crate) fn cast_dragon_slave(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some((from, to, team)) =
            self.validate_point_cast(caster, AbilityId::DRAGON_SLAVE, target, None)
        else {
            return false;
        };
        let damage = self.ab_int(caster, DRAGON_SLAVE_DATA, "dragon_slave_damage", level);
        let speed = self.ab_int(caster, DRAGON_SLAVE_DATA, "dragon_slave_speed", level);
        let start_r = self.ab_int(
            caster,
            DRAGON_SLAVE_DATA,
            "dragon_slave_width_initial",
            level,
        );
        let end_r = self.ab_int(caster, DRAGON_SLAVE_DATA, "dragon_slave_width_end", level);
        let distance = self.ab_int(caster, DRAGON_SLAVE_DATA, "dragon_slave_distance", level);
        let dir = Vec2 {
            x: to.x - from.x,
            y: to.y - from.y,
        };
        let dir = if dir.x == Fixed::ZERO && dir.y == Fixed::ZERO {
            let facing = self
                .transform
                .get(caster)
                .map_or(bota_proto::Angle { brads: 0 }, |t| t.facing);
            let ahead = bota_core::point_ahead(from, facing, rules::units(100));
            Vec2 {
                x: ahead.x - from.x,
                y: ahead.y - from.y,
            }
        } else {
            dir
        };
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);
        self.spawn_linear_wave(LinearWave {
            owner: caster,
            team,
            ability: AbilityId::DRAGON_SLAVE,
            origin: from,
            pos: from,
            dir,
            speed_per_tick: rules::units(speed) / Fixed::from_int(rules::TICKS_PER_SECOND as i32),
            distance_left: rules::units(distance),
            total_distance: rules::units(distance),
            start_radius: start_r,
            end_radius: end_r,
            damage,
            damage_kind: DamageKind::Magical,
            damage_amp_bp: amp,
            stun_ticks: 0,
            modifier: None,
            modifier_ticks: 0,
            // Dota 7.42: Magical spell damage hits BKB'd enemies (mitigated by BKB +60% MR).
            pierces_bkb: true,
            hit: Vec::new(),
            shadow_poison_level: None,
            vision_radius: 0,
        });
        true
    }

    /// Casts Light Strike Array: schedules a delayed ground AoE that fells trees, deals Magical
    /// damage (hitting BKB'd enemies), and stuns non-debuff-immune enemies.
    pub(crate) fn cast_light_strike_array(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some((_, center, team)) =
            self.validate_point_cast(caster, AbilityId::LIGHT_STRIKE_ARRAY, target, None)
        else {
            return false;
        };
        let radius = self.ab_int(
            caster,
            LIGHT_STRIKE_ARRAY_DATA,
            "light_strike_array_aoe",
            level,
        );
        let delay = self
            .ab_ticks(
                caster,
                LIGHT_STRIKE_ARRAY_DATA,
                "light_strike_array_delay_time",
                level,
            )
            .max(1);
        let stun_ticks = self.ab_ticks(
            caster,
            LIGHT_STRIKE_ARRAY_DATA,
            "light_strike_array_stun_duration",
            level,
        );
        let damage = self.ab_int(
            caster,
            LIGHT_STRIKE_ARRAY_DATA,
            "light_strike_array_damage",
            level,
        );
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);
        if self.lina.pending_lsa.len() >= MAX_PENDING_LSA {
            self.lina.pending_lsa.remove(0);
        }
        self.lina.pending_lsa.push(PendingLsa {
            caster,
            team,
            level: level as u8,
            center,
            radius,
            damage,
            stun_ticks,
            damage_amp_bp: amp,
            fire_tick: self.tick.saturating_add(delay),
        });
        true
    }

    /// Casts Flame Cloak (Scepter): grants unobstructed movement, Magic Resistance, Spell Amp,
    /// and maximum Fiery Soul stacks.
    pub(crate) fn cast_flame_cloak(&mut self, caster: Entity, _level: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let duration = self.ab_ticks(caster, FLAME_CLOAK_DATA, "flame_cloak_duration", 0);
        let mr = self.ab_int(caster, FLAME_CLOAK_DATA, "magic_resistance", 0);
        let spell_amp = self.ab_int(caster, FLAME_CLOAK_DATA, "spell_amp", 0);
        self.apply_ability_mod(
            caster,
            ModifierKind::StatMod {
                effect: EffectId::LINA_FLAME_CLOAK,
                dispel: Dispel::No,
                stackable: false,
                delta: StatDelta {
                    magic_resist_pct: mr as i16,
                    spell_amp_pct: spell_amp as i16,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::FREE_PATHING,
            },
            Some(caster),
            AbilityId::FLAME_CLOAK,
            Some(duration),
        );
        let max_stacks = self.fiery_soul_max_stacks(caster);
        self.grant_fiery_soul_stacks(caster, max_stacks);
        self.refresh_stats_of(caster);
        true
    }

    /// Casts Laguna Blade: marks the target for `damage_delay`, deals delayed Magical damage,
    /// and with Aghanim's Shard grants Supercharged (raised Fiery Soul stack cap and immediate
    /// max stacks). Linken's Sphere and Lotus Orb are handled once by `cast.rs` via
    /// `BlockTiming::Cast`.
    pub(crate) fn cast_laguna_blade(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some(uc) =
            self.validate_unit_cast(caster, AbilityId::LAGUNA_BLADE, target, None, false)
        else {
            return false;
        };
        let on = uc.target;
        let damage = self.ab_int(caster, LAGUNA_BLADE_DATA, "damage", level);
        let delay = self
            .ab_ticks(caster, LAGUNA_BLADE_DATA, "damage_delay", level)
            .max(1);
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);
        self.apply_ability_mod(
            on,
            ModifierKind::StatMod {
                effect: EffectId::LINA_LAGUNA_BLADE,
                dispel: Dispel::No,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::NONE,
            },
            Some(caster),
            AbilityId::LAGUNA_BLADE,
            Some(delay),
        );
        if self.lina.pending_laguna.len() >= MAX_PENDING_LAGUNA {
            self.lina.pending_laguna.remove(0);
        }
        self.lina.pending_laguna.push(PendingLaguna {
            caster,
            target: on,
            level: level as u8,
            damage,
            damage_amp_bp: amp,
            fire_tick: self.tick.saturating_add(delay),
        });
        let sc_dur = self.ab_ticks(caster, LAGUNA_BLADE_DATA, "supercharge_duration", level);
        let sc_stacks = self.ab_int(caster, LAGUNA_BLADE_DATA, "supercharge_stacks", level);
        if sc_dur > 0 && sc_stacks > 0 {
            self.apply_ability_mod(
                caster,
                ModifierKind::StatMod {
                    effect: EffectId::LINA_SUPER_CHARGED,
                    dispel: Dispel::No,
                    stackable: false,
                    delta: StatDelta::ZERO,
                    flags: ModFlags::NONE,
                },
                Some(caster),
                AbilityId::LAGUNA_BLADE,
                Some(sc_dur),
            );
            self.grant_fiery_soul_stacks(caster, sc_stacks as u16);
            self.refresh_stats_of(caster);
        }
        true
    }

    /// Base Fiery Soul max stacks for `caster` (without Supercharged).
    fn fiery_soul_base_cap(&self, caster: Entity) -> u16 {
        let lvl = self.carried_level(caster, AbilityId::FIERY_SOUL);
        let idx = usize::from(lvl.max(1) - 1);
        self.ab_int(caster, FIERY_SOUL_DATA, "fiery_soul_max_stacks", idx)
            .max(1) as u16
    }

    /// Maximum Fiery Soul stacks for `caster` (base 7, raised to 12 while Supercharged).
    fn fiery_soul_max_stacks(&self, caster: Entity) -> u16 {
        let mut cap = self.fiery_soul_base_cap(caster);
        if self.has_effect(caster, EffectId::LINA_SUPER_CHARGED) {
            let sc = self
                .ab_int(caster, LAGUNA_BLADE_DATA, "supercharge_stacks", 0)
                .max(1) as u16;
            cap = cap.max(sc);
        }
        cap
    }

    /// Grants `add` Fiery Soul stacks to `caster` (up to cap) and refreshes stack duration.
    /// Attack speed and move speed per stack are evaluated dynamically in `stats.rs`.
    pub(crate) fn grant_fiery_soul_stacks(&mut self, caster: Entity, add: u16) {
        if add == 0 || !self.alive(caster) || self.broken(caster) || self.wears_illusion(caster) {
            return;
        }
        let lvl = self.carried_level(caster, AbilityId::FIERY_SOUL);
        if lvl == 0 {
            return;
        }
        let idx = usize::from(lvl - 1);
        let dur = self.ab_ticks(caster, FIERY_SOUL_DATA, "fiery_soul_stack_duration", idx);
        let cap = self.fiery_soul_max_stacks(caster);
        self.add_modifier_stacks(
            caster,
            Some(caster),
            Some(Inflictor::Ability(AbilityId::FIERY_SOUL)),
            EffectId::LINA_FIERY_SOUL,
            Dispel::No,
            add,
            cap,
            StatDelta::ZERO,
            Some(dur),
        );
    }

    /// Runs every tick: fires due Light Strike Array and Laguna Blade impacts, and trims Fiery
    /// Soul stacks back down to base cap once Supercharged expires.
    pub(crate) fn tick_lina(&mut self) {
        self.trim_fiery_soul();
        self.tick_light_strike_arrays();
        self.tick_laguna_blades();
    }

    fn trim_fiery_soul(&mut self) {
        let mut to_trim = Vec::new();
        for e in self.entities.iter() {
            if self.has_effect(e, EffectId::LINA_SUPER_CHARGED) {
                continue;
            }
            let base_cap = self.fiery_soul_base_cap(e);
            let over_cap = self.modifiers.get(e).is_some_and(|m| {
                m.active().any(|h| {
                    matches!(
                        h.kind,
                        ModifierKind::Stacks {
                            effect: EffectId::LINA_FIERY_SOUL,
                            stacks,
                            ..
                        } if stacks > base_cap
                    )
                })
            });
            if over_cap {
                to_trim.push((e, base_cap));
            }
        }
        for (e, base_cap) in to_trim {
            if let Some(mods) = self.modifiers.get_mut(e) {
                for h in mods.0.iter_mut() {
                    if let ModifierKind::Stacks {
                        effect: EffectId::LINA_FIERY_SOUL,
                        ref mut stacks,
                        ref mut max_stacks,
                        ..
                    } = h.kind
                    {
                        *stacks = (*stacks).min(base_cap);
                        *max_stacks = base_cap;
                    }
                }
            }
            self.refresh_stats_of(e);
        }
    }

    fn tick_light_strike_arrays(&mut self) {
        if !self.lina.pending_lsa.is_empty() {
            let mut pending = std::mem::take(&mut self.lina.pending_lsa);
            let mut kept = Vec::with_capacity(pending.len());
            for entry in pending.drain(..) {
                if self.tick < entry.fire_tick {
                    kept.push(entry);
                    continue;
                }
                let widened = self.widened_of(entry.caster, entry.radius).to_int();
                self.fell_trees_along(entry.center, entry.center, widened, entry.caster);
                let enemies =
                    self.enemy_area_targets(entry.caster, entry.center, entry.radius, true);
                for enemy in enemies {
                    self.hits.push_back(Hit::spell(
                        Some(entry.caster),
                        Some(Inflictor::Ability(AbilityId::LIGHT_STRIKE_ARRAY)),
                        enemy,
                        entry.damage,
                        DamageKind::Magical,
                        entry.damage_amp_bp,
                    ));
                    if entry.stun_ticks > 0
                        && !self.is_debuff_immune(enemy)
                        && !self.stats.get(enemy).is_some_and(|s| s.spell_immune)
                    {
                        self.apply_ability_mod(
                            enemy,
                            ModifierKind::Control {
                                control: Control::Stun,
                                effect: EffectId::STUNNED,
                            },
                            Some(entry.caster),
                            AbilityId::LIGHT_STRIKE_ARRAY,
                            Some(entry.stun_ticks),
                        );
                        self.refresh_stats_of(enemy);
                    }
                }
            }
            self.lina.pending_lsa = kept;
        }
    }

    fn tick_laguna_blades(&mut self) {
        if !self.lina.pending_laguna.is_empty() {
            let mut pending = std::mem::take(&mut self.lina.pending_laguna);
            let mut kept = Vec::with_capacity(pending.len());
            for entry in pending.drain(..) {
                if self.tick < entry.fire_tick {
                    kept.push(entry);
                    continue;
                }
                if self.alive(entry.target)
                    && !self
                        .stats
                        .get(entry.target)
                        .is_some_and(|s| s.out_of_world || s.invulnerable)
                {
                    self.hits.push_back(Hit::spell(
                        Some(entry.caster),
                        Some(Inflictor::Ability(AbilityId::LAGUNA_BLADE)),
                        entry.target,
                        entry.damage,
                        DamageKind::Magical,
                        entry.damage_amp_bp,
                    ));
                }
            }
            self.lina.pending_laguna = kept;
        }
    }

    /// Damage reaction for Fiery Soul and Slow Burn (keyed on carried abilities for AD).
    /// Uses pre-barrier `blow.dealt > 0` so barrier-absorbed spells still trigger both.
    /// Slow Burn is non-breakable per VPK 6989 (`breakable: None`) and stacks independently.
    pub(crate) fn on_damage_lina(&mut self, felt: &[Landed]) {
        for blow in felt {
            if !blow.spell
                || blow.removal
                || blow.reflected
                || blow.dealt <= 0
                || blow.inflictor == Some(Inflictor::Ability(AbilityId::SLOW_BURN))
            {
                continue;
            }
            let Some(Inflictor::Ability(_)) = blow.inflictor else {
                continue;
            };
            let Some(by) = blow.source.filter(|&e| self.entities.contains(e)) else {
                continue;
            };
            if !self.alive(by) || self.wears_illusion(by) || !self.foes(by, blow.target) {
                continue;
            }
            if !self.broken(by) && self.carried_level(by, AbilityId::FIERY_SOUL) > 0 {
                self.grant_fiery_soul_stacks(by, 1);
            }
            if self.carried_level(by, AbilityId::SLOW_BURN) > 0 && self.alive(blow.target) {
                let burn_pct = self.ab_int(by, SLOW_BURN_DATA, "burn_damage_pct", 0);
                let burn_secs = self.ab_int(by, SLOW_BURN_DATA, "burn_duration", 0).max(1);
                let burn_ticks = self.ab_ticks(by, SLOW_BURN_DATA, "burn_duration", 0);
                let total_burn = (i64::from(blow.dealt) * i64::from(burn_pct) / 100) as i32;
                let per_tick = (total_burn / burn_secs).max(1);
                if let Some(mods) = self.modifiers.get_mut(blow.target) {
                    let existing = mods
                        .0
                        .iter()
                        .filter(|h| h.kind.effect_id() == EffectId::LINA_SLOW_BURN)
                        .count();
                    if existing >= MAX_SLOW_BURN_PER_TARGET
                        && let Some(pos) = mods
                            .0
                            .iter()
                            .position(|h| h.kind.effect_id() == EffectId::LINA_SLOW_BURN)
                    {
                        mods.0.remove(pos);
                    }
                }
                self.apply_ability_mod(
                    blow.target,
                    ModifierKind::Periodic {
                        effect: EffectId::LINA_SLOW_BURN,
                        dispel: Dispel::Basic,
                        interval_ticks: rules::TICKS_PER_SECOND as u16,
                        amount: per_tick,
                        kind: DamageKind::Magical,
                        is_heal: false,
                        lethal: true,
                        since: self.tick,
                        delta: StatDelta::ZERO,
                        flags: ModFlags::NONE,
                    },
                    Some(by),
                    AbilityId::SLOW_BURN,
                    Some(burn_ticks),
                );
            }
        }
    }

    /// Cleans up pending Lina state on death, despawn, or `ResetHero`.
    pub(crate) fn teardown_lina(&mut self, entity: Entity, full: bool) {
        if full {
            self.lina.pending_lsa.retain(|p| p.caster != entity);
            self.lina
                .pending_laguna
                .retain(|p| p.caster != entity && p.target != entity);
        } else {
            self.lina.pending_laguna.retain(|p| p.target != entity);
        }
    }
}
