//! Troll Warlord (`npc_dota_hero_troll_warlord`) abilities: Switch Stance (innate),
//! Whirling Axes (Ranged fan and Melee spin), Fervor, Berserker's Rage,
//! and Battle Trance.

use bota_core::heroes::troll_warlord::data::{
    TROLL_WARLORD_BATTLE_TRANCE, TROLL_WARLORD_BERSERKERS_RAGE, TROLL_WARLORD_FERVOR,
    TROLL_WARLORD_WHIRLING_AXES_MELEE, TROLL_WARLORD_WHIRLING_AXES_RANGED,
};
use bota_core::{
    Dispel, ModFlags, ModifierKind, StatDelta, facing_towards, per_tick, point_ahead, rules,
    segment_distance_squared,
};
use bota_proto::{
    AbilityId, Angle, DamageKind, EffectId, Fixed, Inflictor, Target, Team, UnitKind, Vec2,
};

use crate::engine::{Entity, Fnv, StateHash, state_hash};
use crate::game::{
    Candidates, Hit, HitEffect, InstantAttackSpec, Modifier, Purpose, RemovalReason, UnitOrder,
    World,
};

/// Bounded caps for Troll Warlord runtime state.
pub const MAX_FERVOR_TRACKERS: usize = 32;
const MAX_AXE_CASTS: usize = 32;
const MAX_AXE_HITS: usize = bota_proto::game_limits::MAX_VIEW_UNITS;
pub const MAX_TRANCE_UNITS: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FervorTarget {
    pub owner: Entity,
    pub target: Entity,
}

state_hash!(FervorTarget { owner, target });

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WhirlingAxes {
    owner: Entity,
    team: Team,
    ability: AbilityId,
    origin: Vec2,
    heading: u16,
    age: u16,
    duration: u16,
    distance: Fixed,
    spread: i32,
    width: i32,
    speed: Fixed,
    damage: i32,
    damage_amp_bp: i32,
    debuff: Modifier,
    dispel_enemy: bool,
    hit: Vec<Entity>,
}

state_hash!(WhirlingAxes {
    owner,
    team,
    ability,
    origin,
    heading,
    age,
    duration,
    distance,
    spread,
    width,
    speed,
    damage,
    damage_amp_bp,
    debuff,
    dispel_enemy,
    hit
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BattleTranceLock {
    pub unit: Entity,
    pub target: Option<Entity>,
}

state_hash!(BattleTranceLock { unit, target });

/// Match-scoped Troll Warlord runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TrollWarlordState {
    pub fervor_targets: Vec<FervorTarget>,
    pub axes: Vec<WhirlingAxes>,
    pub trance_units: Vec<BattleTranceLock>,
}

impl StateHash for TrollWarlordState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if self.fervor_targets.is_empty() && self.axes.is_empty() && self.trance_units.is_empty() {
            return;
        }
        fnv.u8(0x3d);
        self.fervor_targets.state_hash(fnv);
        self.axes.state_hash(fnv);
        self.trance_units.state_hash(fnv);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for TrollWarlordState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            fervor_targets: vec![FervorTarget {
                owner: crate::engine::Specimen::low(),
                target: crate::engine::Specimen::high(),
            }],
            axes: vec![crate::engine::Specimen::high()],
            trance_units: vec![crate::engine::Specimen::high()],
        }
    }
}

impl World {
    pub(crate) fn is_troll_melee(&self, unit: Entity) -> bool {
        self.has_effect(unit, EffectId::TROLL_MELEE_STANCE)
    }

    pub(crate) fn can_cast_battle_trance_while_stunned(&self, unit: Entity) -> bool {
        self.ab_int(unit, &TROLL_WARLORD_BATTLE_TRANCE, "strong_dispel", 0) > 0
    }

    pub(crate) fn cleanup_troll_warlord(&mut self, entity: Entity, full: bool) {
        if full && self.has_ability_slot(entity, AbilityId::BATTLE_TRANCE) {
            let allies: Vec<_> = self.seats.iter().filter_map(|seat| seat.unit).collect();
            for ally in allies {
                self.remove_modifiers_where(ally, RemovalReason::Teardown, |held| {
                    held.source == Some(entity)
                        && held.kind.effect_id() == EffectId::BATTLE_TRANCE_ALLY
                });
            }
        }
        self.troll_warlord
            .fervor_targets
            .retain(|f| f.owner != entity && f.target != entity);
        self.troll_warlord.axes.retain(|s| s.owner != entity);
        self.troll_warlord.trance_units.retain_mut(|lock| {
            if lock.target == Some(entity) {
                lock.target = None;
            }
            lock.unit != entity
        });
        self.remove_modifiers_where(entity, RemovalReason::Consumed, |h| {
            matches!(
                h.kind.effect_id(),
                EffectId::TROLL_MELEE_STANCE | EffectId::FERVOR_STACKS | EffectId::BATTLE_TRANCE
            )
        });
    }

    /// Innate — Switch Stance: toggles between Ranged (default) and Melee stance.
    pub(crate) fn cast_switch_stance(&mut self, caster: Entity) -> bool {
        if !self.alive(caster) {
            return false;
        }
        if self.is_troll_melee(caster) {
            self.remove_modifiers_where(caster, RemovalReason::Consumed, |h| {
                h.kind.effect_id() == EffectId::TROLL_MELEE_STANCE
            });
        } else {
            self.apply_ability_mod(
                caster,
                ModifierKind::StatMod {
                    effect: EffectId::TROLL_MELEE_STANCE,
                    dispel: Dispel::No,
                    delta: StatDelta::ZERO,
                    flags: ModFlags::NONE,
                    stackable: false,
                },
                Some(caster),
                AbilityId::SWITCH_STANCE,
                None,
            );
        }
        self.refresh_stats_of(caster);
        true
    }

    pub(crate) fn cast_whirling_axes_ranged(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some((origin, to, team)) =
            self.validate_point_cast(caster, AbilityId::WHIRLING_AXES_RANGED, target, Some(0))
        else {
            return false;
        };
        let data = &TROLL_WARLORD_WHIRLING_AXES_RANGED;
        let index = level.min(3);
        let ability = AbilityId::WHIRLING_AXES_RANGED;
        let heading = if to == origin {
            self.transform.get(caster).map_or(0, |at| at.facing.brads)
        } else {
            facing_towards(origin, to).brads
        };
        let distance = rules::units(self.ab_int(caster, data, "axe_range", index));
        let speed = per_tick(rules::units(self.ab_int(caster, data, "axe_speed", index)));
        let slow = self.ab_int(caster, data, "movement_speed", index) as i16;
        let duration = ((distance.raw + speed.raw - 1) / speed.raw) as u16;
        self.store_whirling_axes(WhirlingAxes {
            owner: caster,
            team,
            ability,
            origin,
            heading,
            age: 0,
            duration,
            distance,
            speed,
            spread: self.ab_int(caster, data, "axe_spread", index),
            width: self.ab_aoe(caster, data, "axe_width", index),
            damage: self.ab_int(caster, data, "axe_damage", index),
            damage_amp_bp: self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical),
            debuff: self.whirling_axes_debuff(
                caster,
                ability,
                index,
                EffectId::WHIRLING_AXES_SLOW,
                StatDelta {
                    move_speed_pct: -slow,
                    ..StatDelta::ZERO
                },
                "axe_slow_duration",
            ),
            dispel_enemy: self.has_scepter(caster),
            hit: Vec::new(),
        });
        true
    }

    pub(crate) fn cast_whirling_axes_melee(&mut self, caster: Entity, level: usize) -> bool {
        let (Some(origin), Some(team)) = (self.pos(caster), self.team.get(caster).copied()) else {
            return false;
        };
        if !self.alive(caster) {
            return false;
        }
        if self.has_scepter(caster) {
            self.dispel(
                caster,
                crate::game::Dispel::Debuffs,
                crate::game::DispelPower::Basic,
            );
        }
        let data = &TROLL_WARLORD_WHIRLING_AXES_MELEE;
        let index = level.min(3);
        let ability = AbilityId::WHIRLING_AXES_MELEE;
        let blind = self.ab_int(caster, data, "blind_pct", index) as i16;
        self.store_whirling_axes(WhirlingAxes {
            owner: caster,
            team,
            ability,
            origin,
            age: 0,
            spread: 0,
            heading: self.transform.get(caster).map_or(0, |at| at.facing.brads),
            duration: self.ab_ticks(caster, data, "whirl_duration", index) as u16,
            distance: rules::units(self.ab_aoe(caster, data, "max_range", index)),
            width: self.ab_aoe(caster, data, "hit_radius", index),
            speed: per_tick(rules::units(self.ab_int(
                caster,
                data,
                "axe_movement_speed",
                index,
            ))),
            damage: self.ab_int(caster, data, "damage", index),
            damage_amp_bp: self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical),
            debuff: self.whirling_axes_debuff(
                caster,
                ability,
                index,
                EffectId::WHIRLING_AXES_BLIND,
                StatDelta {
                    evasion_pct: -blind,
                    ..StatDelta::ZERO
                },
                "blind_duration",
            ),
            dispel_enemy: false,
            hit: Vec::new(),
        });
        true
    }

    fn whirling_axes_debuff(
        &self,
        caster: Entity,
        ability: AbilityId,
        index: usize,
        effect: EffectId,
        delta: StatDelta,
        duration_key: &'static str,
    ) -> Modifier {
        let data = if ability == AbilityId::WHIRLING_AXES_MELEE {
            &TROLL_WARLORD_WHIRLING_AXES_MELEE
        } else {
            &TROLL_WARLORD_WHIRLING_AXES_RANGED
        };
        Modifier {
            pierces_immunity: self.ab_int(caster, data, "pierces_magic_immunity", index) > 0,
            ..Modifier::new(
                ModifierKind::StatMod {
                    effect,
                    dispel: Dispel::Basic,
                    delta,
                    flags: ModFlags::NONE,
                    stackable: false,
                },
                Some(caster),
                Some(Inflictor::Ability(ability)),
                Some(self.ab_ticks(caster, data, duration_key, index)),
            )
        }
    }

    fn store_whirling_axes(&mut self, cast: WhirlingAxes) {
        if self.troll_warlord.axes.len() >= MAX_AXE_CASTS {
            self.troll_warlord.axes.remove(0);
        }
        self.troll_warlord.axes.push(cast);
    }

    fn pulse_whirling_axes(&mut self, cast: &mut WhirlingAxes, candidates: &Candidates) {
        let melee = cast.ability == AbilityId::WHIRLING_AXES_MELEE;
        let origin = if melee {
            self.pos(cast.owner).unwrap_or(cast.origin)
        } else {
            cast.origin
        };
        let reach = cast.distance + rules::units(cast.width);
        let paths = whirling_trajectories(cast, origin, melee);
        let mut enemies: Vec<_> = self
            .near(cast.owner, origin, reach, candidates)
            .filter(|&enemy| {
                self.kind.get(enemy) != Some(&UnitKind::Roshan)
                    && self.valid_area_enemy(cast.team, enemy, true)
            })
            .collect();
        enemies.sort_unstable();
        for enemy in enemies {
            if cast.hit.len() >= MAX_AXE_HITS {
                break;
            }
            if cast.hit.contains(&enemy) || !self.axes_intersect(enemy, cast.width, &paths) {
                continue;
            }
            cast.hit.push(enemy);
            self.land_whirling_axe(cast, enemy);
        }
        cast.origin = origin;
    }

    fn axes_intersect(&self, enemy: Entity, width: i32, paths: &[(Vec2, Vec2)]) -> bool {
        let Some(at) = self.pos(enemy) else {
            return false;
        };
        let hull = self.hull.get(enemy).map_or(Fixed::ZERO, |hull| hull.bound);
        let radius_squared = (rules::units(width) + hull).squared_raw();
        paths
            .iter()
            .any(|&(from, to)| segment_distance_squared(at, from, to) <= radius_squared)
    }

    fn land_whirling_axe(&mut self, cast: &WhirlingAxes, enemy: Entity) {
        if cast.dispel_enemy && (cast.debuff.pierces_immunity || !self.is_debuff_immune(enemy)) {
            self.dispel_enemy(enemy);
        }
        let hit = Hit::spell(
            Some(cast.owner),
            Some(Inflictor::Ability(cast.ability)),
            enemy,
            cast.damage,
            DamageKind::Magical,
            cast.damage_amp_bp,
        )
        .with_pierces_immunity(cast.debuff.pierces_immunity);
        self.hits.push_back(hit);
        self.put_modifier(enemy, cast.debuff);
        self.refresh_stats_of(enemy);
    }

    fn proc_berserkers_rage(&mut self, by: Entity, on: Entity, idx: usize) {
        let data = &TROLL_WARLORD_BERSERKERS_RAGE;
        let melee = self
            .stats
            .get(by)
            .is_some_and(|s| s.projectile_speed.is_none());
        if melee {
            let chance = self.ab_int(by, data, "ensnare_chance", idx).clamp(0, 100) as u32;
            if chance > 0 && self.rng.global(Purpose::Accuracy).below(100) < chance {
                let dur = self.ab_ticks(by, data, "ensnare_duration", idx).max(1);
                self.apply_ability_mod(
                    on,
                    ModifierKind::StatMod {
                        effect: EffectId::BERSERKERS_RAGE_ENSNARE,
                        dispel: Dispel::Basic,
                        delta: StatDelta::ZERO,
                        flags: ModFlags::ROOTED,
                        stackable: false,
                    },
                    Some(by),
                    AbilityId::BERSERKERS_RAGE,
                    Some(dur),
                );
                self.refresh_stats_of(on);
            }
            return;
        }
        let chance = self.ab_int(by, data, "maim_chance", idx).clamp(0, 100) as u32;
        if chance == 0 || self.rng.global(Purpose::Accuracy).below(100) >= chance {
            return;
        }
        let dur = self.ab_ticks(by, data, "maim_duration", idx).max(1);
        let ms_slow = self.ab_int(by, data, "maim_slow", idx).clamp(0, 100) as i16;
        let as_slow = self.ab_int(by, data, "maim_attack_slow", idx).clamp(0, 200) as i16;
        let dmg = self.ab_int(by, data, "maim_damage", idx);
        if dmg > 0 {
            let amp = self.outgoing_damage_amp_bp(Some(by), DamageKind::Physical);
            self.push_spell_hit(
                Some(by),
                AbilityId::BERSERKERS_RAGE,
                on,
                dmg,
                DamageKind::Physical,
                amp,
            );
        }
        self.apply_ability_mod(
            on,
            ModifierKind::StatMod {
                effect: EffectId::BERSERKERS_RAGE_MAIM,
                dispel: Dispel::Basic,
                delta: StatDelta {
                    move_speed_pct: -ms_slow,
                    attack_speed: -as_slow,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
                stackable: false,
            },
            Some(by),
            AbilityId::BERSERKERS_RAGE,
            Some(dur),
        );
        self.refresh_stats_of(on);
    }

    fn proc_fervor(&mut self, by: Entity, on: Entity, idx: usize) {
        let data = &TROLL_WARLORD_FERVOR;
        let as_per = self.ab_int(by, data, "attack_speed", idx) as i16;
        let max_stacks = self.ab_int(by, data, "max_stacks", idx).clamp(1, 100) as u16;
        let same_target = self
            .troll_warlord
            .fervor_targets
            .iter()
            .find(|f| f.owner == by)
            .is_some_and(|f| f.target == on);
        if !same_target {
            self.troll_warlord.fervor_targets.retain(|f| f.owner != by);
            if self.troll_warlord.fervor_targets.len() >= MAX_FERVOR_TRACKERS {
                self.troll_warlord.fervor_targets.remove(0);
            }
            self.troll_warlord.fervor_targets.push(FervorTarget {
                owner: by,
                target: on,
            });
            self.remove_modifiers_where(by, RemovalReason::Consumed, |h| {
                h.kind.effect_id() == EffectId::FERVOR_STACKS
            });
        }
        let stacks = self.add_modifier_stacks(
            by,
            Some(by),
            Some(Inflictor::Ability(AbilityId::FERVOR)),
            EffectId::FERVOR_STACKS,
            Dispel::No,
            1,
            max_stacks,
            StatDelta {
                attack_speed: as_per,
                ..StatDelta::ZERO
            },
            None,
        );
        self.refresh_stats_of(by);

        if self.has_shard(by) {
            self.fire_fervor_shard(by, on, idx, stacks);
        }
    }

    fn fire_fervor_shard(&mut self, by: Entity, on: Entity, index: usize, stacks: u16) {
        let data = &TROLL_WARLORD_FERVOR;
        let base = self.ab_int(by, data, "base_chance", index);
        let per_stack = self.ab_int(by, data, "extra_attack_chance_per_stack", index);
        let chance = (base + per_stack * i32::from(stacks)).clamp(0, 100) as u32;
        if chance == 0 || self.rng.global(Purpose::Accuracy).below(100) >= chance {
            return;
        }
        let Some(origin) = self.pos(by) else { return };
        let Some(stats) = self.stats.get(by) else {
            return;
        };
        let stance = &bota_core::heroes::troll_warlord::data::TROLL_WARLORD_SWITCH_STANCE;
        let stance_range = if self.is_troll_melee(by) {
            stance.value("bonus_range").at(0).int()
        } else {
            0
        };
        let attack_range = stats.attack_range.to_int() + stance_range;
        let speed = self
            .def
            .get(by)
            .and_then(|def| def.0.projectile_speed)
            .unwrap_or(
                bota_core::heroes::troll_warlord::data::NPC_DOTA_HERO_TROLL_WARLORD
                    .projectile_speed,
            );
        let buffer = self.ab_int(by, data, "range_buffer", index);
        let side = self.team.get(by).copied().unwrap_or(Team::Neutral);
        let enemies = self.enemies_in_radius(by, origin, attack_range + buffer, true);
        let mut visible = enemies.into_iter().filter(|&enemy| self.shows(side, enemy));
        if let Some(target) = visible
            .clone()
            .find(|&enemy| enemy != on)
            .or_else(|| visible.next())
        {
            self.perform_instant_attack_with_effect(
                InstantAttackSpec {
                    projectile_speed: Some(rules::units(speed)),
                    ..InstantAttackSpec::with_procs(by, target)
                },
                HitEffect::FervorShard,
            );
        }
    }

    pub(crate) fn on_attack_landed_troll_warlord(&mut self, by: Entity, on: Entity) {
        if !self.alive(by) || !self.alive(on) || self.wears_illusion(by) || self.broken(by) {
            return;
        }
        let br_lvl = self.carried_level(by, AbilityId::BERSERKERS_RAGE);
        if br_lvl > 0
            && !self.structure(on)
            && self.kind.get(on) != Some(&UnitKind::Ward)
            && self.foes(by, on)
        {
            self.proc_berserkers_rage(by, on, usize::from(br_lvl - 1).min(3));
        }
        let fv_lvl = self.carried_level(by, AbilityId::FERVOR);
        if fv_lvl > 0 {
            self.proc_fervor(by, on, usize::from(fv_lvl - 1).min(3));
        }
    }

    fn share_battle_trance_with_allies(&mut self, caster: Entity, shared_as: i16, dur: u32) {
        let Some(side) = self.team.get(caster).copied() else {
            return;
        };
        let allies: Vec<Entity> = self
            .seats
            .iter()
            .filter_map(|s| s.unit)
            .filter(|&e| e != caster && self.alive(e) && self.team.get(e) == Some(&side))
            .collect();
        for ally in allies {
            self.apply_ability_mod(
                ally,
                ModifierKind::StatMod {
                    effect: EffectId::BATTLE_TRANCE_ALLY,
                    dispel: Dispel::Basic,
                    delta: StatDelta {
                        attack_speed: shared_as,
                        ..StatDelta::ZERO
                    },
                    flags: ModFlags::NONE,
                    stackable: false,
                },
                Some(caster),
                AbilityId::BATTLE_TRANCE,
                Some(dur),
            );
            self.refresh_stats_of(ally);
        }
    }

    /// R — Battle Trance: dispels self, grants AS/MS/SR/Lifesteal, HP >= 1 floor, forced attack.
    pub(crate) fn cast_battle_trance(&mut self, caster: Entity, level: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let idx = level.min(2);
        let data = &TROLL_WARLORD_BATTLE_TRANCE;
        let power = if self.ab_int(caster, data, "strong_dispel", idx) > 0 {
            crate::game::DispelPower::Strong
        } else {
            crate::game::DispelPower::Basic
        };
        self.dispel(caster, crate::game::Dispel::Debuffs, power);

        let dur = self.ab_ticks(caster, data, "trance_duration", idx).max(1);
        let bonus_as = self.ab_int(caster, data, "attack_speed", idx) as i16;
        let bonus_ms = self.ab_int(caster, data, "movement_speed", idx) as i16;
        let status_res = self.ab_int(caster, data, "status_resistance", idx) as i16;
        self.apply_ability_mod(
            caster,
            ModifierKind::StatMod {
                effect: EffectId::BATTLE_TRANCE,
                dispel: Dispel::No,
                delta: StatDelta {
                    attack_speed: bonus_as,
                    move_speed_pct: bonus_ms,
                    status_resist_pct: status_res,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
                stackable: false,
            },
            Some(caster),
            AbilityId::BATTLE_TRANCE,
            Some(dur),
        );
        self.refresh_stats_of(caster);

        if !self
            .troll_warlord
            .trance_units
            .iter()
            .any(|lock| lock.unit == caster)
        {
            if self.troll_warlord.trance_units.len() >= MAX_TRANCE_UNITS {
                self.troll_warlord.trance_units.remove(0);
            }
            self.troll_warlord.trance_units.push(BattleTranceLock {
                unit: caster,
                target: None,
            });
        }
        self.queue.remove(caster);
        self.waiting.remove(caster);
        self.set_order(caster, UnitOrder::Stand);
        let share_pct = self.ab_int(caster, data, "attack_speed_share_percent", idx);
        if share_pct > 0 {
            let shared_as = ((i32::from(bonus_as) * share_pct) / 100) as i16;
            self.share_battle_trance_with_allies(caster, shared_as, dur);
        }
        true
    }

    fn tick_whirling_axes(&mut self, candidates: &Candidates) {
        let mut axes = std::mem::take(&mut self.troll_warlord.axes);
        axes.retain_mut(|cast| {
            if cast.ability == AbilityId::WHIRLING_AXES_MELEE && !self.alive(cast.owner) {
                return false;
            }
            cast.age += 1;
            self.pulse_whirling_axes(cast, candidates);
            cast.age < cast.duration
        });
        self.troll_warlord.axes = axes;
    }

    pub(crate) fn trance_reveals(&self, team: Team, target: Entity) -> bool {
        !self.is_out_of_world(target)
            && self.troll_warlord.trance_units.iter().any(|lock| {
                lock.target == Some(target)
                    && self.team.get(lock.unit) == Some(&team)
                    && self.alive(lock.unit)
                    && self.has_effect(lock.unit, EffectId::BATTLE_TRANCE)
            })
    }

    pub(crate) fn locks_trance_commands(&self, unit: Entity) -> bool {
        self.has_effect(unit, EffectId::BATTLE_TRANCE)
    }

    fn trance_target(&self, lock: BattleTranceLock, candidates: &Candidates) -> Option<Entity> {
        let origin = self.pos(lock.unit)?;
        let side = *self.team.get(lock.unit)?;
        let range = rules::units(self.ab_int(lock.unit, &TROLL_WARLORD_BATTLE_TRANCE, "range", 0));
        let eligible = |enemy| {
            self.valid_area_enemy(side, enemy, true)
                && self.pos(enemy).is_some_and(|at| at.within(origin, range))
                && !self.attack_immune(enemy)
        };
        if let Some(target) = lock.target.filter(|&target| eligible(target)) {
            return Some(target);
        }
        self.near(lock.unit, origin, range, candidates)
            .filter(|&enemy| eligible(enemy) && self.shows(side, enemy))
            .min_by_key(|&enemy| {
                (
                    !self.is_hero(enemy),
                    self.pos(enemy)
                        .map_or(i64::MAX, |at| origin.distance_squared(at)),
                    enemy,
                )
            })
    }

    fn tick_battle_trance_targets(&mut self, candidates: &Candidates) {
        let mut locks = std::mem::take(&mut self.troll_warlord.trance_units);
        locks.retain_mut(|lock| {
            let unit = lock.unit;
            if !self.alive(unit) || !self.locks_trance_commands(unit) {
                self.clear_trance_attack(unit, lock.target);
                return false;
            }
            let previous = lock.target;
            lock.target = self.trance_target(*lock, candidates);
            if lock.target.is_none() {
                self.clear_trance_attack(unit, previous);
            }
            self.set_trance_slow_immunity(unit, lock.target.is_some());
            if let Some(target) = lock.target {
                let last_seen = self.pos(target).unwrap_or(Vec2::ZERO);
                if let Some(orders) = self.orders.get_mut(unit) {
                    orders.current = UnitOrder::Attack { target, last_seen };
                }
                self.set_target(unit, target);
            }
            true
        });
        self.troll_warlord.trance_units = locks;
    }

    fn clear_trance_attack(&mut self, unit: Entity, target: Option<Entity>) {
        if let Some(orders) = self.orders.get_mut(unit)
            && matches!(orders.current, UnitOrder::Attack { target: old, .. } if Some(old) == target)
        {
            orders.current = UnitOrder::Idle;
            self.target.remove(unit);
        }
    }

    fn set_trance_slow_immunity(&mut self, unit: Entity, attacking: bool) {
        if let Some(mods) = self.modifiers.get_mut(unit) {
            for held in &mut mods.0 {
                if let ModifierKind::StatMod {
                    effect: EffectId::BATTLE_TRANCE,
                    flags,
                    ..
                } = &mut held.kind
                {
                    *flags = if attacking {
                        ModFlags::UNSLOWABLE
                    } else {
                        ModFlags::NONE
                    };
                }
            }
        }
    }

    pub(crate) fn tick_troll_warlord(&mut self) {
        if self.troll_warlord.axes.is_empty() && self.troll_warlord.trance_units.is_empty() {
            return;
        }
        let candidates = self.candidates();
        self.tick_whirling_axes(&candidates);
        self.tick_battle_trance_targets(&candidates);
    }
}

fn whirling_trajectories(cast: &WhirlingAxes, origin: Vec2, melee: bool) -> Vec<(Vec2, Vec2)> {
    let (before, after) = (cast.age - 1, cast.age);
    if !melee {
        let point = |tick, heading| {
            let travel = (cast.speed * Fixed::from_int(i32::from(tick))).min(cast.distance);
            point_ahead(origin, Angle { brads: heading }, travel)
        };
        return (-2..=2)
            .map(|index| {
                let offset = (index * cast.spread * 65_536 / (4 * 360)) as u16;
                let heading = cast.heading.wrapping_add(offset);
                (point(before, heading), point(after, heading))
            })
            .collect();
    }
    let point = |tick: u16, center, offset| {
        let radial_step = cast.speed * Fixed::from_int(i32::from(tick.min(cast.duration - tick)));
        let travel = radial_step.min(cast.distance);
        let arc = i64::from(cast.speed.raw) * i64::from(tick) * 10_430;
        let swept = (arc / i64::from(cast.distance.raw.max(1))) as u16;
        let heading = cast.heading.wrapping_add(offset).wrapping_add(swept);
        point_ahead(center, Angle { brads: heading }, travel)
    };
    [0, 32_768]
        .into_iter()
        .map(|offset| {
            (
                point(before, cast.origin, offset),
                point(after, origin, offset),
            )
        })
        .collect()
}
