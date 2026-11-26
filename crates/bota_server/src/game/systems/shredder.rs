//! Timbersaw (`npc_dota_hero_shredder`) abilities: Whirling Death, Timber Chain,
//! Reactive Armor (passive + Scepter barrier bomb), Flamethrower (Shard),
//! Chakram / Return Chakram, and Exposure Therapy (innate).

use bota_core::heroes::shredder::data::{
    SHREDDER_CHAKRAM, SHREDDER_EXPOSURE_THERAPY, SHREDDER_FLAMETHROWER, SHREDDER_REACTIVE_ARMOR,
    SHREDDER_TIMBER_CHAIN, SHREDDER_WHIRLING_DEATH,
};
use bota_core::{
    BarrierKind, Dispel, ModFlags, ModifierKind, StatDelta, clamp_to_map, facing_towards, isqrt64,
    kind_def, move_towards, point_along, rules, segment_distance_squared,
};
use bota_proto::{AbilityId, Attribute, DamageKind, EffectId, Fixed, Inflictor, Target, Vec2};

use crate::engine::{Fnv, StateHash, state_hash};
use crate::game::{Entity, RemovalReason, Tree, World};

/// Bounded DoS caps on concurrent Timbersaw runtime objects.
pub const MAX_TIMBER_CHAINS: usize = 16;
pub const MAX_REACTIVE_BOMBS: usize = 16;
pub const MAX_FLAMETHROWERS: usize = 16;
pub const MAX_CHAKRAMS: usize = 16;

/// Active Timber Chain flight (extending or pulling Timbersaw to a latched tree).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimberChainFlight {
    pub caster: Entity,
    pub tip: Vec2,
    pub end: Vec2,
    pub speed: i32,
    pub chain_radius: i32,
    pub damage_radius: i32,
    pub damage: i32,
    pub damage_amp_bp: i32,
    /// `0` = extending, `1` = latched to rooted tree, `2` = latched to planted tree.
    pub latched_kind: u8,
    pub latched_idx: u32,
    pub latched_at: Vec2,
    pub hit: Vec<Entity>,
}

state_hash!(TimberChainFlight {
    caster,
    tip,
    end,
    speed,
    chain_radius,
    damage_radius,
    damage,
    damage_amp_bp,
    latched_kind,
    latched_idx,
    latched_at,
    hit
});

/// Active Reactive Armor Scepter barrier-and-explosion bomb.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReactiveArmorBomb {
    pub caster: Entity,
    pub tick_accum: u16,
    pub max_shield: i32,
    pub shield_per_sec: i32,
    pub shield_per_sec_per_enemy: i32,
    pub radius: i32,
    pub explosion_radius: i32,
    pub base_explosion: i32,
    pub damage_amp_bp: i32,
}

state_hash!(ReactiveArmorBomb {
    caster,
    tick_accum,
    max_shield,
    shield_per_sec,
    shield_per_sec_per_enemy,
    radius,
    explosion_radius,
    base_explosion,
    damage_amp_bp
});

/// Active Flamethrower directional cone following the caster's facing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlamethrowerCone {
    pub caster: Entity,
    pub ticks_left: u32,
    pub tick_accum: u16,
    pub dps: i32,
    pub width: i32,
    pub length: i32,
    pub slow_pct: i32,
    pub building_dmg_pct: i32,
    pub building_damage_remainders: Vec<(Entity, i32)>,
    pub linger_ticks: u32,
    pub damage_amp_bp: i32,
}

state_hash!(FlamethrowerCone {
    caster,
    ticks_left,
    tick_accum,
    dps,
    width,
    length,
    slow_pct,
    building_dmg_pct,
    building_damage_remainders,
    linger_ticks,
    damage_amp_bp
});

/// Active Chakram saw blade (outbound, spinning in place, or returning).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChakramSaw {
    pub caster: Entity,
    pub pos: Vec2,
    pub target: Vec2,
    /// `0` = outbound, `1` = spinning, `2` = returning.
    pub phase: u8,
    pub speed: i32,
    pub radius: i32,
    pub pass_damage: i32,
    pub dps: i32,
    pub slow_per_step: i32,
    pub slow_hp_step: i32,
    pub interval_ticks: u16,
    pub tick_accum: u16,
    pub break_distance: i32,
    pub mana_per_sec: i32,
    pub pass_slow_ticks: u32,
    pub damage_amp_bp: i32,
    pub hit: Vec<Entity>,
}

state_hash!(ChakramSaw {
    caster,
    pos,
    target,
    phase,
    speed,
    radius,
    pass_damage,
    dps,
    slow_per_step,
    slow_hp_step,
    interval_ticks,
    tick_accum,
    break_distance,
    mana_per_sec,
    pass_slow_ticks,
    damage_amp_bp,
    hit
});

/// Match-scoped Timbersaw runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ShredderState {
    pub chains: Vec<TimberChainFlight>,
    pub bombs: Vec<ReactiveArmorBomb>,
    pub flamethrowers: Vec<FlamethrowerCone>,
    pub chakrams: Vec<ChakramSaw>,
}

impl StateHash for ShredderState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if self.chains.is_empty()
            && self.bombs.is_empty()
            && self.flamethrowers.is_empty()
            && self.chakrams.is_empty()
        {
            return;
        }
        fnv.u8(0x63);
        self.chains.state_hash(fnv);
        self.bombs.state_hash(fnv);
        self.flamethrowers.state_hash(fnv);
        self.chakrams.state_hash(fnv);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for ShredderState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            chains: vec![TimberChainFlight {
                caster: crate::engine::Specimen::high(),
                tip: Vec2::ZERO,
                end: Vec2::ZERO,
                speed: 2200,
                chain_radius: 90,
                damage_radius: 225,
                damage: 100,
                damage_amp_bp: rules::NOMINAL_BP,
                latched_kind: 1,
                latched_idx: 3,
                latched_at: Vec2::ZERO,
                hit: vec![crate::engine::Specimen::low()],
            }],
            bombs: vec![ReactiveArmorBomb::high()],
            flamethrowers: vec![FlamethrowerCone::high()],
            chakrams: vec![ChakramSaw::high()],
        }
    }
}

#[inline]
fn dist_units(a: Vec2, b: Vec2) -> i32 {
    (isqrt64(a.distance_squared(b)) >> Fixed::FRAC_BITS) as i32
}

fn step_per_tick(speed: i32) -> Fixed {
    let raw = (i64::from(speed) * i64::from(Fixed::ONE.raw) / i64::from(rules::TICKS_PER_SECOND))
        .max(1) as i32;
    Fixed { raw }
}

impl World {
    /// Whether `unit` currently has an active Chakram saw out.
    pub(crate) fn has_active_chakram(&self, unit: Entity) -> bool {
        self.shredder.chakrams.iter().any(|c| c.caster == unit)
    }

    /// Cleans up all Timbersaw runtime state owned by `entity` on death, reincarnation, or reset.
    pub(crate) fn teardown_shredder(&mut self, entity: Entity, _full: bool) {
        self.shredder.chains.retain(|c| c.caster != entity);
        self.shredder.bombs.retain(|b| b.caster != entity);
        self.shredder.flamethrowers.retain(|f| f.caster != entity);
        self.shredder.chakrams.retain(|c| c.caster != entity);
        self.remove_modifiers_where(entity, RemovalReason::Teardown, |h| {
            matches!(
                h.kind.effect_id(),
                EffectId::TIMBER_CHAIN
                    | EffectId::REACTIVE_ARMOR_BOMB
                    | EffectId::FLAMETHROWER
                    | EffectId::CHAKRAM_DISARM
            )
        });
    }

    /// Innate Exposure Therapy (`shredder_exposure_therapy`): restores mana (and HP with L20R
    /// talent) for each tree destroyed by `by`. Respects Break.
    pub(crate) fn on_trees_felled_shredder(&mut self, by: Entity, count: usize) {
        if count == 0
            || !self.alive(by)
            || self.wears_illusion(by)
            || self.broken(by)
            || !self.has_ability_or_innate(by, AbilityId::EXPOSURE_THERAPY)
        {
            return;
        }
        let n = count.min(64) as i64;
        let mana_milli = i64::from(
            self.ab_val(by, &SHREDDER_EXPOSURE_THERAPY, "mana_restore", 0)
                .0,
        );
        if mana_milli > 0
            && let Some(max_mana) = self.stats.get(by).map(|s| s.max_mana)
            && let Some(pool) = self.mana.get_mut(by)
        {
            let gain_raw = (mana_milli * n * i64::from(Fixed::ONE.raw) / 1000) as i32;
            pool.mana = (pool.mana + Fixed { raw: gain_raw }).min(max_mana);
        }
        let hp_per_tree = self.ab_int(by, &SHREDDER_EXPOSURE_THERAPY, "health_restore", 0);
        if hp_per_tree > 0 {
            let heal_amt = hp_per_tree.saturating_mul(n as i32);
            super::restoration::heal(
                by,
                Fixed::from_int(heal_amt),
                None,
                &self.stats,
                &mut self.health,
                &mut self.modifiers,
            );
        }
    }

    /// Casts Whirling Death (`shredder_whirling_death`): destroys trees in AoE, deals Pure
    /// damage + bonus per tree destroyed, and reduces enemy heroes' primary attribute.
    pub(crate) fn cast_whirling_death(&mut self, caster: Entity, level: usize) -> bool {
        let Some(origin) = self.alive(caster).then(|| self.pos(caster)).flatten() else {
            return false;
        };
        let radius = self.ab_int(caster, &SHREDDER_WHIRLING_DEATH, "whirling_radius", level);
        let widened_r = self.widened_of(caster, radius).to_int();
        let trees_felled = self.fell_trees_along(origin, origin, widened_r, caster);

        let base_dmg = self.ab_int(caster, &SHREDDER_WHIRLING_DEATH, "whirling_damage", level);
        let per_tree = self.ab_int(caster, &SHREDDER_WHIRLING_DEATH, "tree_damage_scale", level);
        let total_dmg = base_dmg.saturating_add(per_tree.saturating_mul(trees_felled as i32));
        let stat_pct = self.ab_int(caster, &SHREDDER_WHIRLING_DEATH, "stat_loss_pct", level);
        let stat_univ = self.ab_int(caster, &SHREDDER_WHIRLING_DEATH, "stat_loss_univ", level);
        let dur_ticks = self.ab_ticks(caster, &SHREDDER_WHIRLING_DEATH, "duration", level);
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Pure);

        let enemies = self.enemies_in_radius(caster, origin, radius, true);
        for enemy in enemies {
            if self.is_hero(enemy) {
                let delta = self.whirling_death_stat_delta(enemy, stat_pct, stat_univ);
                self.apply_ability_mod(
                    enemy,
                    ModifierKind::StatMod {
                        effect: EffectId::WHIRLING_DEATH_DEBUFF,
                        dispel: Dispel::Basic,
                        delta,
                        flags: ModFlags::NONE,
                        stackable: true,
                    },
                    Some(caster),
                    AbilityId::WHIRLING_DEATH,
                    Some(dur_ticks),
                );
                self.refresh_stats_of(enemy);
            }
            if !self.is_debuff_immune(enemy) {
                self.push_spell_hit(
                    Some(caster),
                    AbilityId::WHIRLING_DEATH,
                    enemy,
                    total_dmg,
                    DamageKind::Pure,
                    amp,
                );
            }
        }
        true
    }

    fn whirling_death_stat_delta(&self, enemy: Entity, stat_pct: i32, stat_univ: i32) -> StatDelta {
        let Some(st) = self.stats.get(enemy) else {
            return StatDelta::ZERO;
        };
        let primary = self.def.get(enemy).and_then(|d| d.0.primary);
        let s = st.attributes.strength.to_int();
        let a = st.attributes.agility.to_int();
        let i = st.attributes.intelligence.to_int();
        match primary {
            Some(Attribute::Strength) => StatDelta {
                str_delta: -((s * stat_pct / 100).clamp(0, i16::MAX as i32) as i16),
                ..StatDelta::ZERO
            },
            Some(Attribute::Agility) => StatDelta {
                agi_delta: -((a * stat_pct / 100).clamp(0, i16::MAX as i32) as i16),
                ..StatDelta::ZERO
            },
            Some(Attribute::Intelligence) => StatDelta {
                int_delta: -((i * stat_pct / 100).clamp(0, i16::MAX as i32) as i16),
                ..StatDelta::ZERO
            },
            None => StatDelta {
                str_delta: -((s * stat_univ / 100).clamp(0, i16::MAX as i32) as i16),
                agi_delta: -((a * stat_univ / 100).clamp(0, i16::MAX as i32) as i16),
                int_delta: -((i * stat_univ / 100).clamp(0, i16::MAX as i32) as i16),
                ..StatDelta::ZERO
            },
        }
    }

    pub(crate) fn is_timber_chaining(&self, caster: Entity) -> bool {
        self.has_effect(caster, EffectId::TIMBER_CHAIN)
    }

    /// Casts Timber Chain (`shredder_timber_chain`): fires a chain along the cast direction that
    /// latches onto the first tree hit, pulls Timbersaw there, destroys the tree, and deals Pure
    /// damage along the pull path.
    pub(crate) fn cast_timber_chain(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let aim = match target {
            Target::Pos(p) => Some(p),
            Target::Unit(id) => self.of_wire(id).and_then(|u| self.pos(u)),
            Target::None | Target::Vector { .. } | Target::VectorUnit { .. } => None,
        };
        let Some((origin, aim)) = self
            .alive(caster)
            .then(|| self.pos(caster).zip(aim))
            .flatten()
        else {
            return false;
        };
        if self.shredder.chains.len() >= MAX_TIMBER_CHAINS {
            return false;
        }
        let max_range = self.reach_of(
            caster,
            self.ab_int(caster, &SHREDDER_TIMBER_CHAIN, "AbilityCastRange", level),
        );
        let speed = self.ab_int(caster, &SHREDDER_TIMBER_CHAIN, "speed", level);
        let chain_radius = self.ab_int(caster, &SHREDDER_TIMBER_CHAIN, "chain_radius", level);
        let damage_radius = self.ab_int(caster, &SHREDDER_TIMBER_CHAIN, "radius", level);
        let damage = self.ab_int(caster, &SHREDDER_TIMBER_CHAIN, "damage", level);
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Pure);
        let end = clamp_to_map(point_along(origin, aim, rules::units(max_range)));
        if let Some(t) = self.transform.get_mut(caster) {
            t.facing = facing_towards(origin, end);
        }
        if self.clear_timber_pull(caster, RemovalReason::Replaced) {
            self.refresh_stats_of(caster);
        }
        self.shredder.chains.retain(|c| c.caster != caster);
        self.shredder.chains.push(TimberChainFlight {
            caster,
            tip: origin,
            end,
            speed,
            chain_radius,
            damage_radius,
            damage,
            damage_amp_bp: amp,
            latched_kind: 0,
            latched_idx: 0,
            latched_at: Vec2::ZERO,
            hit: Vec::new(),
        });
        true
    }

    /// Reactive Armor passive (`shredder_reactive_armor`): grants stacking armor and HP regen
    /// whenever an enemy attack lands or misses. Respects Break.
    pub(crate) fn on_attack_resolved_shredder(&mut self, attacker: Entity, target: Entity) {
        if !self.alive(target)
            || self.wears_illusion(target)
            || self.broken(target)
            || !self.foes(attacker, target)
            || !self.has_ability_or_innate(target, AbilityId::REACTIVE_ARMOR)
        {
            return;
        }
        let lvl = self.carried_level(target, AbilityId::REACTIVE_ARMOR);
        if lvl == 0 {
            return;
        }
        let idx = usize::from(lvl - 1);
        let add = if self.is_hero(attacker) {
            self.ab_int(
                target,
                &SHREDDER_REACTIVE_ARMOR,
                "stacks_per_hero_attack",
                idx,
            )
        } else {
            1
        };
        self.grant_reactive_armor_stacks(target, idx, add);
    }

    fn grant_reactive_armor_stacks(&mut self, unit: Entity, idx: usize, add: i32) {
        let cap = self
            .ab_int(unit, &SHREDDER_REACTIVE_ARMOR, "stack_limit", idx)
            .clamp(1, u16::MAX as i32) as u16;
        let armor_milli = self
            .ab_val(unit, &SHREDDER_REACTIVE_ARMOR, "bonus_armor", idx)
            .0;
        let regen_milli = self
            .ab_val(unit, &SHREDDER_REACTIVE_ARMOR, "bonus_hp_regen", idx)
            .0;
        let dur_ticks = self.ab_ticks(unit, &SHREDDER_REACTIVE_ARMOR, "stack_duration", idx);
        let per_stack = StatDelta {
            armor_tenths: ((armor_milli + 50) / 100) as i16,
            hp_regen_tenths: (regen_milli / 100) as i16,
            hp_regen_hundredths: (regen_milli % 100 / 10) as i16,
            ..StatDelta::ZERO
        };
        self.add_modifier_stacks(
            unit,
            Some(unit),
            Some(Inflictor::Ability(AbilityId::REACTIVE_ARMOR)),
            EffectId::REACTIVE_ARMOR_STACK,
            Dispel::No,
            add.max(1) as u16,
            cap,
            per_stack,
            Some(dur_ticks),
        );
    }

    /// Casts Reactive Armor Scepter active: grants max Reactive Armor stacks and an escalating
    /// all-damage barrier that explodes for Magical AoE damage when it ends or breaks.
    pub(crate) fn cast_reactive_armor(&mut self, caster: Entity, level: usize) -> bool {
        if !self.alive(caster) || !self.has_scepter(caster) {
            return false;
        }
        if self.shredder.bombs.len() >= MAX_REACTIVE_BOMBS {
            return false;
        }
        let cap = self.ab_int(caster, &SHREDDER_REACTIVE_ARMOR, "stack_limit", level);
        self.grant_reactive_armor_stacks(caster, level, cap);

        let initial_shield = self.ab_int(caster, &SHREDDER_REACTIVE_ARMOR, "initial_shield", level);
        let max_shield = self.ab_int(caster, &SHREDDER_REACTIVE_ARMOR, "max_shield", level);
        let shield_per_sec = self.ab_int(caster, &SHREDDER_REACTIVE_ARMOR, "shield_per_sec", level);
        let shield_per_sec_per_enemy = self.ab_int(
            caster,
            &SHREDDER_REACTIVE_ARMOR,
            "shield_per_sec_per_enemy",
            level,
        );
        let radius = self.ab_int(caster, &SHREDDER_REACTIVE_ARMOR, "radius", level);
        let explosion_radius =
            self.ab_int(caster, &SHREDDER_REACTIVE_ARMOR, "explosion_radius", level);
        let base_explosion = self.ab_int(caster, &SHREDDER_REACTIVE_ARMOR, "base_explosion", level);
        let dur_ticks = self.ab_ticks(caster, &SHREDDER_REACTIVE_ARMOR, "duration", level);
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);

        self.apply_ability_mod(
            caster,
            ModifierKind::Barrier {
                effect: EffectId::REACTIVE_ARMOR_BOMB,
                dispel: Dispel::No,
                kind: BarrierKind::All,
                remaining: initial_shield.min(max_shield),
            },
            Some(caster),
            AbilityId::REACTIVE_ARMOR,
            Some(dur_ticks),
        );
        self.shredder.bombs.retain(|b| b.caster != caster);
        self.shredder.bombs.push(ReactiveArmorBomb {
            caster,
            tick_accum: 0,
            max_shield,
            shield_per_sec,
            shield_per_sec_per_enemy,
            radius,
            explosion_radius,
            base_explosion,
            damage_amp_bp: amp,
        });
        true
    }

    /// Casts Flamethrower (`shredder_flamethrower`, Shard): emits a directional flame cone
    /// following the caster's facing for `duration` seconds.
    pub(crate) fn cast_flamethrower(&mut self, caster: Entity) -> bool {
        if !self.alive(caster) || self.shredder.flamethrowers.len() >= MAX_FLAMETHROWERS {
            return false;
        }
        let dps = self.ab_int(caster, &SHREDDER_FLAMETHROWER, "damage_per_second", 0);
        let dur_ticks = self.ab_ticks(caster, &SHREDDER_FLAMETHROWER, "duration", 0);
        let width = self.ab_int(caster, &SHREDDER_FLAMETHROWER, "width", 0);
        let length = self.ab_int(caster, &SHREDDER_FLAMETHROWER, "length", 0);
        let slow_pct = self.ab_int(caster, &SHREDDER_FLAMETHROWER, "move_slow_pct", 0);
        let building_dmg_pct = self.ab_int(caster, &SHREDDER_FLAMETHROWER, "building_dmg_pct", 0);
        let linger_ticks =
            self.ab_ticks(caster, &SHREDDER_FLAMETHROWER, "debuff_linger_duration", 0);
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);

        self.apply_ability_mod(
            caster,
            ModifierKind::StatMod {
                effect: EffectId::FLAMETHROWER,
                dispel: Dispel::No,
                delta: StatDelta::ZERO,
                flags: ModFlags::NONE,
                stackable: false,
            },
            Some(caster),
            AbilityId::FLAMETHROWER,
            Some(dur_ticks),
        );
        self.shredder.flamethrowers.retain(|f| f.caster != caster);
        self.shredder.flamethrowers.push(FlamethrowerCone {
            caster,
            ticks_left: dur_ticks,
            tick_accum: 15, // Apply immediately on the first tick.
            dps,
            width,
            length,
            slow_pct,
            building_dmg_pct,
            building_damage_remainders: Vec::new(),
            linger_ticks,
            damage_amp_bp: amp,
        });
        true
    }

    /// Casts Chakram (`shredder_chakram`): throws a spinning saw blade to the target point,
    /// disarming the caster until it returns.
    pub(crate) fn cast_chakram(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        if self.has_active_chakram(caster) || self.shredder.chakrams.len() >= MAX_CHAKRAMS {
            return false;
        }
        let Some((origin, aim, _)) =
            self.validate_point_cast(caster, AbilityId::CHAKRAM, target, None)
        else {
            return false;
        };
        let speed = self.ab_int(caster, &SHREDDER_CHAKRAM, "speed", level);
        let radius = self.ab_int(caster, &SHREDDER_CHAKRAM, "radius", level);
        let pass_damage = self.ab_int(caster, &SHREDDER_CHAKRAM, "pass_damage", level);
        let dps = self.ab_int(caster, &SHREDDER_CHAKRAM, "damage_per_second", level);
        let slow_per_step = self.ab_int(caster, &SHREDDER_CHAKRAM, "slow", level);
        let slow_hp_step = self
            .ab_int(caster, &SHREDDER_CHAKRAM, "slow_health_percentage", level)
            .max(1);
        let interval_ticks = self
            .ab_ticks(caster, &SHREDDER_CHAKRAM, "damage_interval", level)
            .max(1) as u16;
        let break_distance = self.ab_int(caster, &SHREDDER_CHAKRAM, "break_distance", level);
        let mana_per_sec = self.ab_int(caster, &SHREDDER_CHAKRAM, "mana_per_second", level);
        let pass_slow_ticks = self.ab_ticks(caster, &SHREDDER_CHAKRAM, "pass_slow_duration", level);
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Pure);

        self.apply_ability_mod(
            caster,
            ModifierKind::StatMod {
                effect: EffectId::CHAKRAM_DISARM,
                dispel: Dispel::No,
                delta: StatDelta::ZERO,
                flags: ModFlags::DISARMED,
                stackable: false,
            },
            Some(caster),
            AbilityId::CHAKRAM,
            None,
        );
        self.shredder.chakrams.push(ChakramSaw {
            caster,
            pos: origin,
            target: aim,
            phase: 0,
            speed,
            radius,
            pass_damage,
            dps,
            slow_per_step,
            slow_hp_step,
            interval_ticks,
            tick_accum: 0,
            break_distance,
            mana_per_sec,
            pass_slow_ticks,
            damage_amp_bp: amp,
            hit: Vec::new(),
        });
        true
    }

    /// Casts Return Chakram (`shredder_return_chakram`): recalls the caster's active saw blade.
    pub(crate) fn can_recall_chakram(&self, caster: Entity) -> bool {
        self.shredder
            .chakrams
            .iter()
            .any(|saw| saw.caster == caster && saw.phase < 2)
    }

    pub(crate) fn cast_return_chakram(&mut self, caster: Entity) -> bool {
        let Some(saw) = self
            .shredder
            .chakrams
            .iter_mut()
            .find(|c| c.caster == caster && c.phase < 2)
        else {
            return false;
        };
        saw.phase = 2;
        saw.hit.clear();
        true
    }

    /// Advances all active Timbersaw abilities by one tick.
    pub(crate) fn tick_shredder(&mut self) {
        if self.shredder.chains.is_empty()
            && self.shredder.bombs.is_empty()
            && self.shredder.flamethrowers.is_empty()
            && self.shredder.chakrams.is_empty()
        {
            return;
        }
        self.tick_timber_chains();
        self.tick_reactive_bombs();
        self.tick_flamethrowers();
        self.tick_chakrams();
    }

    fn tick_timber_chains(&mut self) {
        let mut chains = std::mem::take(&mut self.shredder.chains);
        chains.retain_mut(|chain| {
            if !self.alive(chain.caster) {
                return false;
            }
            let step = step_per_tick(chain.speed);
            if chain.latched_kind == 0 {
                self.extend_timber_chain(chain, step)
            } else {
                self.pull_timber_chain(chain, step)
            }
        });
        self.shredder.chains = chains;
    }

    fn extend_timber_chain(&mut self, chain: &mut TimberChainFlight, step: Fixed) -> bool {
        let previous = chain.tip;
        chain.tip = move_towards(previous, chain.end, step);
        let Some((tree, at)) = self.first_tree_along(previous, chain.tip, chain.chain_radius)
        else {
            return chain.tip != chain.end;
        };
        (chain.latched_kind, chain.latched_idx) = match tree {
            Tree::Rooted(index) => (1, index as u32),
            Tree::Planted(id) => (2, id),
        };
        chain.latched_at = at;
        self.forget_walk(chain.caster);
        self.apply_ability_mod(
            chain.caster,
            ModifierKind::StatMod {
                effect: EffectId::TIMBER_CHAIN,
                dispel: Dispel::No,
                delta: StatDelta::ZERO,
                flags: ModFlags::PHASED.and(ModFlags::DISARMED),
                stackable: false,
            },
            Some(chain.caster),
            AbilityId::TIMBER_CHAIN,
            None,
        );
        true
    }

    fn pull_timber_chain(&mut self, chain: &mut TimberChainFlight, step: Fixed) -> bool {
        if self.held(chain.caster) {
            self.clear_timber_pull(chain.caster, RemovalReason::Dispelled);
            return false;
        }
        let Some(previous) = self.pos(chain.caster) else {
            self.clear_timber_pull(chain.caster, RemovalReason::Teardown);
            return false;
        };
        let next = move_towards(previous, chain.latched_at, step);
        if let Some(transform) = self.transform.get_mut(chain.caster) {
            transform.pos = next;
        }
        self.timber_chain_hits(chain, previous, next);
        if next != chain.latched_at {
            return true;
        }
        let tree = if chain.latched_kind == 1 {
            Tree::Rooted(chain.latched_idx as usize)
        } else {
            Tree::Planted(chain.latched_idx)
        };
        if self.trees.spot(tree) == Some(chain.latched_at) {
            self.fell_tree(tree, chain.caster);
        }
        let landed = self.resolve_landing_for(chain.caster, chain.latched_at);
        if let Some(transform) = self.transform.get_mut(chain.caster) {
            transform.pos = landed.at;
        }
        self.clear_timber_pull(chain.caster, RemovalReason::Expired);
        false
    }

    fn clear_timber_pull(&mut self, caster: Entity, reason: RemovalReason) -> bool {
        self.remove_modifiers_where(caster, reason, |held| {
            held.kind.effect_id() == EffectId::TIMBER_CHAIN
        }) != 0
    }

    fn timber_chain_hits(&mut self, chain: &mut TimberChainFlight, from: Vec2, to: Vec2) {
        let pad = i64::from(rules::units(chain.damage_radius).raw);
        let pad2 = pad * pad;
        let enemies: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&enemy| {
                self.alive(enemy)
                    && self.foes(chain.caster, enemy)
                    && !chain.hit.contains(&enemy)
                    && self
                        .kind
                        .get(enemy)
                        .is_some_and(|&kind| kind_def(kind).struck_by_area_spells)
                    && self
                        .pos(enemy)
                        .is_some_and(|pos| segment_distance_squared(pos, from, to) <= pad2)
            })
            .collect();
        for enemy in enemies {
            chain.hit.push(enemy);
            if !self.is_debuff_immune(enemy) {
                self.push_spell_hit(
                    Some(chain.caster),
                    AbilityId::TIMBER_CHAIN,
                    enemy,
                    chain.damage,
                    DamageKind::Pure,
                    chain.damage_amp_bp,
                );
            }
        }
    }

    fn first_tree_along(&self, from: Vec2, to: Vec2, radius: i32) -> Option<(Tree, Vec2)> {
        let mid = Vec2 {
            x: Fixed {
                raw: ((i64::from(from.x.raw) + i64::from(to.x.raw)) / 2) as i32,
            },
            y: Fixed {
                raw: ((i64::from(from.y.raw) + i64::from(to.y.raw)) / 2) as i32,
            },
        };
        let pad = i64::from(rules::units(radius).raw);
        let pad2 = pad * pad;
        let reach = pad
            + (i64::from(to.x.raw) - i64::from(from.x.raw))
                .abs()
                .max((i64::from(to.y.raw) - i64::from(from.y.raw)).abs())
                / 2
            + 1;
        let mut best: Option<(i64, Tree, Vec2)> = None;
        for i in self.trees.rooted_near(mid, reach) {
            let at = self.trees.spots()[i];
            if segment_distance_squared(at, from, to) <= pad2 {
                let d2 = from.distance_squared(at);
                if best.is_none_or(|(bd, _, _)| d2 < bd) {
                    best = Some((d2, Tree::Rooted(i), at));
                }
            }
        }
        for tree in self.trees.planted() {
            if segment_distance_squared(tree.at, from, to) <= pad2 {
                let d2 = from.distance_squared(tree.at);
                if best.is_none_or(|(bd, _, _)| d2 < bd) {
                    best = Some((d2, Tree::Planted(tree.id), tree.at));
                }
            }
        }
        best.map(|(_, t, at)| (t, at))
    }

    fn tick_reactive_bombs(&mut self) {
        for index in 0..self.shredder.bombs.len() {
            let bomb = &mut self.shredder.bombs[index];
            bomb.tick_accum += 1;
            if bomb.tick_accum < rules::TICKS_PER_SECOND as u16 {
                continue;
            }
            bomb.tick_accum = 0;
            let bomb = *bomb;
            let Some(origin) = self.pos(bomb.caster) else {
                continue;
            };
            let nearby_heroes = self
                .enemies_in_radius(bomb.caster, origin, bomb.radius, true)
                .into_iter()
                .filter(|&enemy| self.is_hero(enemy))
                .count() as i32;
            let gain = bomb
                .shield_per_sec
                .saturating_add(bomb.shield_per_sec_per_enemy.saturating_mul(nearby_heroes));
            if let Some(modifiers) = self.modifiers.get_mut(bomb.caster)
                && let Some(remaining) =
                    modifiers
                        .0
                        .iter_mut()
                        .find_map(|held| match &mut held.kind {
                            ModifierKind::Barrier {
                                effect: EffectId::REACTIVE_ARMOR_BOMB,
                                remaining,
                                ..
                            } => Some(remaining),
                            _ => None,
                        })
            {
                *remaining = remaining.saturating_add(gain).min(bomb.max_shield);
            }
        }
    }

    pub(crate) fn finish_reactive_bomb(
        &mut self,
        caster: Entity,
        remaining: i32,
        reason: RemovalReason,
    ) {
        let Some(index) = self
            .shredder
            .bombs
            .iter()
            .position(|bomb| bomb.caster == caster)
        else {
            return;
        };
        let bomb = self.shredder.bombs.remove(index);
        if matches!(reason, RemovalReason::Expired | RemovalReason::Consumed) {
            self.explode_reactive_bomb(bomb, remaining);
        }
    }

    pub(crate) fn finish_depleted_reactive_bombs(&mut self) {
        for index in (0..self.shredder.bombs.len()).rev() {
            let caster = self.shredder.bombs[index].caster;
            self.remove_modifiers_where(caster, RemovalReason::Consumed, |held| {
                matches!(held.kind, ModifierKind::Barrier {
                    effect: EffectId::REACTIVE_ARMOR_BOMB, remaining, ..
                } if remaining <= 0)
            });
        }
    }

    fn explode_reactive_bomb(&mut self, bomb: ReactiveArmorBomb, remaining: i32) {
        let Some(origin) = self.pos(bomb.caster) else {
            return;
        };
        let dmg = bomb.base_explosion.saturating_add(remaining.max(0));
        let enemies = self.enemies_in_radius(bomb.caster, origin, bomb.explosion_radius, true);
        for enemy in enemies {
            if self.is_hero(enemy) {
                self.push_spell_hit(
                    Some(bomb.caster),
                    AbilityId::REACTIVE_ARMOR,
                    enemy,
                    dmg,
                    DamageKind::Magical,
                    bomb.damage_amp_bp,
                );
            }
        }
    }

    fn tick_flamethrowers(&mut self) {
        let mut cones = std::mem::take(&mut self.shredder.flamethrowers);
        let mut kept = Vec::with_capacity(cones.len());
        for mut cone in cones.drain(..) {
            if !self.alive(cone.caster) || cone.ticks_left == 0 {
                self.remove_modifiers_where(cone.caster, RemovalReason::Expired, |h| {
                    h.kind.effect_id() == EffectId::FLAMETHROWER
                });
                continue;
            }
            cone.ticks_left -= 1;
            cone.tick_accum += 1;
            if cone.tick_accum >= 15 {
                cone.tick_accum = 0;
                self.pulse_flamethrower(&mut cone);
            }
            if cone.ticks_left > 0 {
                kept.push(cone);
            } else {
                self.remove_modifiers_where(cone.caster, RemovalReason::Expired, |h| {
                    h.kind.effect_id() == EffectId::FLAMETHROWER
                });
            }
        }
        self.shredder.flamethrowers = kept;
    }

    fn pulse_flamethrower(&mut self, cone: &mut FlamethrowerCone) {
        let targets = self.flamethrower_targets(cone);
        cone.building_damage_remainders
            .retain(|&(building, _)| self.alive(building));
        for (enemy, is_building) in targets {
            if is_building {
                self.burn_building(cone, enemy);
            } else {
                self.apply_flamethrower_burn(cone, enemy);
            }
        }
    }

    fn flamethrower_targets(&self, cone: &FlamethrowerCone) -> Vec<(Entity, bool)> {
        let Some(tr) = self.transform.get(cone.caster).copied() else {
            return Vec::new();
        };
        let len = self.widened_of(cone.caster, cone.length);
        let half_w = self.widened_of(cone.caster, cone.width).to_int() / 2;
        let end = bota_core::point_ahead(tr.pos, tr.facing, len);
        let pad = i64::from(rules::units(half_w).raw);
        let forward_x = i128::from(end.x.raw) - i128::from(tr.pos.x.raw);
        let forward_y = i128::from(end.y.raw) - i128::from(tr.pos.y.raw);
        let length_squared = forward_x * forward_x + forward_y * forward_y;
        let inside = |point: Vec2| {
            let x = i128::from(point.x.raw) - i128::from(tr.pos.x.raw);
            let y = i128::from(point.y.raw) - i128::from(tr.pos.y.raw);
            let along = x * forward_x + y * forward_y;
            let across = (x * forward_y - y * forward_x).abs();
            length_squared > 0
                && (0..=length_squared).contains(&along)
                && across * length_squared <= along * i128::from(pad) * i128::from(len.raw)
        };
        let caster_team = self.team.get(cone.caster);
        self.entities
            .iter()
            .filter_map(|e| {
                if !self.alive(e)
                    || self
                        .team
                        .get(e)
                        .is_none_or(|team| Some(team) == caster_team)
                {
                    return None;
                }
                let k = *self.kind.get(e)?;
                let kd = kind_def(k);
                if !kd.struck_by_area_spells && !kd.structure {
                    return None;
                }
                let p = self.pos(e)?;
                inside(p).then_some((e, kd.structure))
            })
            .collect()
    }

    fn apply_flamethrower_burn(&mut self, cone: &FlamethrowerCone, enemy: Entity) {
        if let Some(mods) = self.modifiers.get_mut(enemy)
            && let Some(burn) = mods.0.iter_mut().find(|held| {
                held.ticks_left != Some(0) && held.kind.effect_id() == EffectId::FLAMETHROWER_DAMAGE
            })
        {
            burn.ticks_left = Some(cone.linger_ticks);
            return;
        }
        self.apply_ability_mod(
            enemy,
            ModifierKind::Periodic {
                effect: EffectId::FLAMETHROWER_DAMAGE,
                dispel: Dispel::Basic,
                interval_ticks: 15,
                amount: cone.dps / 2,
                kind: DamageKind::Magical,
                is_heal: false,
                lethal: true,
                delta: StatDelta {
                    move_speed_pct: -(cone.slow_pct as i16),
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
                since: self.tick,
            },
            Some(cone.caster),
            AbilityId::FLAMETHROWER,
            Some(cone.linger_ticks),
        );
        self.refresh_stats_of(enemy);
    }

    fn burn_building(&mut self, cone: &mut FlamethrowerCone, building: Entity) {
        let mut damage = cone.dps * cone.building_dmg_pct;
        let remainders = &mut cone.building_damage_remainders;
        if let Some((_, remainder)) = remainders
            .iter_mut()
            .find(|(target, _)| *target == building)
        {
            damage += *remainder;
            *remainder = damage % 200;
        } else if damage % 200 != 0 {
            remainders.push((building, damage % 200));
        }
        if damage >= 200 {
            self.push_spell_hit(
                Some(cone.caster),
                AbilityId::FLAMETHROWER,
                building,
                damage / 200,
                DamageKind::Magical,
                cone.damage_amp_bp,
            );
        }
    }

    fn tick_chakrams(&mut self) {
        let mut saws = std::mem::take(&mut self.shredder.chakrams);
        saws.retain_mut(|saw| self.tick_chakram(saw));
        self.shredder.chakrams = saws;
    }

    fn tick_chakram(&mut self, saw: &mut ChakramSaw) -> bool {
        if !self.alive(saw.caster) {
            self.clear_chakram_disarm(saw.caster, RemovalReason::Teardown);
            return false;
        }
        match saw.phase {
            0 => {
                let target = saw.target;
                self.move_chakram(saw, target);
                if saw.pos == saw.target {
                    saw.phase = 1;
                    saw.tick_accum = 0;
                }
                true
            }
            1 => {
                self.tick_stationary_chakram(saw);
                true
            }
            _ => {
                let Some(caster_pos) = self.pos(saw.caster) else {
                    return false;
                };
                self.move_chakram(saw, caster_pos);
                if dist_units(saw.pos, caster_pos) > 64 {
                    return true;
                }
                self.clear_chakram_disarm(saw.caster, RemovalReason::Expired);
                false
            }
        }
    }

    fn clear_chakram_disarm(&mut self, caster: Entity, reason: RemovalReason) {
        self.remove_modifiers_where(caster, reason, |held| {
            held.kind.effect_id() == EffectId::CHAKRAM_DISARM
        });
    }

    fn move_chakram(&mut self, saw: &mut ChakramSaw, toward: Vec2) {
        let previous = saw.pos;
        let next = move_towards(previous, toward, step_per_tick(saw.speed));
        saw.pos = next;
        let radius = self.widened_of(saw.caster, saw.radius).to_int();
        self.fell_trees_along(previous, next, radius, saw.caster);
        self.chakram_pass_hits(saw, previous, next, radius);
    }

    fn tick_stationary_chakram(&mut self, saw: &mut ChakramSaw) {
        let break_radius = self.widened_of(saw.caster, saw.break_distance).to_int();
        let too_far = self
            .pos(saw.caster)
            .is_some_and(|pos| dist_units(pos, saw.pos) > break_radius);
        let out_of_mana = !self.pay_chakram_upkeep(saw);
        if too_far || out_of_mana {
            saw.phase = 2;
            saw.hit.clear();
            return;
        }
        let enemies = self.enemies_in_radius(saw.caster, saw.pos, saw.radius, true);
        for &enemy in &enemies {
            self.apply_chakram_slow(
                saw.caster,
                enemy,
                saw.slow_per_step,
                saw.slow_hp_step,
                saw.pass_slow_ticks,
            );
        }
        saw.tick_accum += 1;
        if saw.tick_accum < saw.interval_ticks {
            return;
        }
        saw.tick_accum = 0;
        let damage = saw.dps * i32::from(saw.interval_ticks) / rules::TICKS_PER_SECOND as i32;
        for enemy in enemies {
            if !self.is_debuff_immune(enemy) {
                self.push_spell_hit(
                    Some(saw.caster),
                    AbilityId::CHAKRAM,
                    enemy,
                    damage,
                    DamageKind::Pure,
                    saw.damage_amp_bp,
                );
            }
        }
    }

    fn pay_chakram_upkeep(&mut self, saw: &ChakramSaw) -> bool {
        if self.wtf {
            return true;
        }
        let Some(pool) = self.mana.get_mut(saw.caster) else {
            return false;
        };
        let drain_raw = (i64::from(saw.mana_per_sec) * i64::from(Fixed::ONE.raw)
            / i64::from(rules::TICKS_PER_SECOND)) as i32;
        if pool.mana.raw <= drain_raw {
            pool.mana = Fixed::ZERO;
            return false;
        }
        pool.mana.raw -= drain_raw;
        true
    }

    fn chakram_pass_hits(&mut self, saw: &mut ChakramSaw, prev: Vec2, next: Vec2, widened_r: i32) {
        let pad = i64::from(rules::units(widened_r).raw);
        let pad2 = pad * pad;
        let enemies: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&e| {
                self.alive(e)
                    && self.foes(saw.caster, e)
                    && !saw.hit.contains(&e)
                    && self
                        .kind
                        .get(e)
                        .is_some_and(|&k| kind_def(k).struck_by_area_spells)
                    && self
                        .pos(e)
                        .is_some_and(|p| segment_distance_squared(p, prev, next) <= pad2)
            })
            .collect();
        for enemy in enemies {
            saw.hit.push(enemy);
            self.apply_chakram_slow(
                saw.caster,
                enemy,
                saw.slow_per_step,
                saw.slow_hp_step,
                saw.pass_slow_ticks,
            );
            if !self.is_debuff_immune(enemy) {
                self.push_spell_hit(
                    Some(saw.caster),
                    AbilityId::CHAKRAM,
                    enemy,
                    saw.pass_damage,
                    DamageKind::Pure,
                    saw.damage_amp_bp,
                );
            }
        }
    }

    fn apply_chakram_slow(
        &mut self,
        caster: Entity,
        enemy: Entity,
        slow_per_step: i32,
        slow_hp_step: i32,
        dur_ticks: u32,
    ) {
        let missing_pct =
            self.health
                .get(enemy)
                .zip(self.stats.get(enemy))
                .map_or(0, |(health, stats)| {
                    let max_hp = i64::from(stats.max_hp.raw).max(1);
                    let missing = (max_hp - i64::from(health.hp.raw)).clamp(0, max_hp);
                    (missing * 100 / max_hp) as i32
                });
        let steps = missing_pct / slow_hp_step.max(1);
        let slow = (steps * slow_per_step).clamp(0, 100) as i16;
        self.apply_ability_mod(
            enemy,
            ModifierKind::StatMod {
                effect: EffectId::CHAKRAM_DEBUFF,
                dispel: Dispel::No,
                delta: StatDelta {
                    move_speed_pct: -slow,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
                stackable: false,
            },
            Some(caster),
            AbilityId::CHAKRAM,
            Some(dur_ticks),
        );
        self.refresh_stats_of(enemy);
    }
}
