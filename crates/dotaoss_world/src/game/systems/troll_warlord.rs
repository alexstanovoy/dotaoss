//! Troll Warlord (`npc_dota_hero_troll_warlord`) abilities: Switch Stance (innate),
//! Whirling Axes (Ranged fan and Melee spin), Fervor, Berserker's Rage,
//! and Battle Trance.

use dotaoss_core::{
    Dispel, Lv, ModFlags, ModifierKind, StatDelta, facing_towards, per_tick, point_ahead, rules,
    segment_distance_squared,
};
use dotaoss_proto::{
    AbilityId, Angle, DamageKind, EffectId, Fixed, Inflictor, Target, Team, UnitKind, Vec2,
};

use crate::engine::{Entity, Specimen, StateHash};
use crate::game::carriers::Carrier;
use crate::game::{
    Candidates, Hit, HitEffect, InstantAttackSpec, Modifier, Purpose, RemovalReason, UnitOrder,
    World,
};
use dotaoss_core::heroes::troll_warlord::data::{
    TROLL_WARLORD_BATTLE_TRANCE_V, TROLL_WARLORD_BERSERKERS_RAGE_V, TROLL_WARLORD_FERVOR_V,
    TROLL_WARLORD_SWITCH_STANCE_V, TROLL_WARLORD_WHIRLING_AXES_MELEE_V,
    TROLL_WARLORD_WHIRLING_AXES_RANGED_V,
};

/// Bounded caps for Troll Warlord runtime state.
pub const MAX_FERVOR_TRACKERS: usize = 32;
const MAX_AXE_CASTS: usize = 32;
const MAX_AXE_HITS: usize = dotaoss_proto::game_limits::MAX_VIEW_UNITS;
pub const MAX_TRANCE_UNITS: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct FervorTarget {
    pub owner: Entity,
    pub target: Entity,
}

#[derive(Clone, Debug, PartialEq, Eq, Specimen)]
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
    debuff: Modifier,
    debuff_delta: StatDelta,
    dispel_enemy: bool,
    hit: Vec<Entity>,
}

impl crate::engine::StateHash for WhirlingAxes {
    fn state_hash(&self, fnv: &mut crate::engine::Fnv) {
        let Self {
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
            debuff,
            debuff_delta,
            dispel_enemy,
            hit,
        } = self;
        owner.state_hash(fnv);
        team.state_hash(fnv);
        ability.state_hash(fnv);
        origin.state_hash(fnv);
        heading.state_hash(fnv);
        age.state_hash(fnv);
        duration.state_hash(fnv);
        distance.state_hash(fnv);
        spread.state_hash(fnv);
        width.state_hash(fnv);
        speed.state_hash(fnv);
        damage.state_hash(fnv);
        debuff.hash_with_delta(debuff_delta, fnv);
        dispel_enemy.state_hash(fnv);
        hit.state_hash(fnv);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct BattleTranceLock {
    pub unit: Entity,
    pub target: Option<Entity>,
}

/// Match-scoped Troll Warlord runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
#[state_hash(ext = 0x3d)]
pub struct TrollWarlordState {
    pub fervor_targets: Vec<FervorTarget>,
    pub axes: Vec<WhirlingAxes>,
    pub trance_units: Vec<BattleTranceLock>,
    /// Who fell in melee stance and is to rise in it.
    pub fallen_in_melee: Vec<Entity>,
}

impl TrollWarlordState {
    pub fn is_idle(&self) -> bool {
        let Self {
            fervor_targets,
            axes,
            trance_units,
            fallen_in_melee,
        } = self;
        fervor_targets.is_empty()
            && axes.is_empty()
            && trance_units.is_empty()
            && fallen_in_melee.is_empty()
    }
}
impl World {
    pub(crate) fn is_troll_melee(&self, unit: Entity) -> bool {
        self.has_effect(unit, EffectId::TROLL_MELEE_STANCE)
    }

    pub(crate) fn can_cast_battle_trance_while_stunned(&self, unit: Entity) -> bool {
        self.lv_int(unit, &TROLL_WARLORD_BATTLE_TRANCE_V.strong_dispel, 0) > 0
    }
}

/// Troll Warlord's Battle Stance innate: continuous `+1` armor per `30` bonus attack speed
/// in both Ranged and Melee stances (not breakable in Dota 7.42a).
pub(super) fn battle_stance_armor(
    book: Option<&crate::game::AbilityBook>,
    attack_speed: Fixed,
    base_as: Fixed,
) -> Fixed {
    let has_stance = book.is_some_and(|b| {
        b.slots
            .iter()
            .any(|slot| slot.id == AbilityId::SWITCH_STANCE && slot.level > 0)
    });
    if !has_stance {
        return Fixed::ZERO;
    }
    let interval = TROLL_WARLORD_SWITCH_STANCE_V
        .attack_speed_interval
        .first()
        .int()
        .max(1);
    let per = TROLL_WARLORD_SWITCH_STANCE_V
        .armor_per_interval
        .first()
        .int()
        .max(0);
    let bonus_as = (attack_speed - base_as).max(Fixed::ZERO);
    if bonus_as <= Fixed::ZERO || per <= 0 {
        return Fixed::ZERO;
    }
    Fixed {
        raw: (i64::from(bonus_as.raw) * i64::from(per) / i64::from(interval))
            .clamp(0, i64::from(i32::MAX)) as i32,
    }
}

impl World {
    #[inline(never)]
    pub(crate) fn cleanup_troll_warlord(&mut self, entity: Entity, full: bool) {
        if full && self.has_ability_slot(entity, AbilityId::BATTLE_TRANCE) {
            for ally in self.kit_carrying_heroes() {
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
        let in_melee = self.is_troll_melee(entity) && self.is_non_illusion_hero(entity);
        self.remove_modifiers_where(entity, RemovalReason::Consumed, |h| {
            matches!(
                h.kind.effect_id(),
                EffectId::TROLL_MELEE_STANCE | EffectId::FERVOR_STACKS | EffectId::BATTLE_TRANCE
            )
        });
        self.troll_warlord
            .fallen_in_melee
            .retain(|&unit| unit != entity);
        if in_melee && !full {
            self.troll_warlord.fallen_in_melee.push(entity);
        }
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
            self.ensure_stats(caster);
        } else {
            self.take_melee_stance(caster);
        }
        true
    }

    fn take_melee_stance(&mut self, unit: Entity) {
        self.apply_ability_stat_mod(
            unit,
            ModifierKind::Marker {
                effect: EffectId::TROLL_MELEE_STANCE,
            },
            Some(unit),
            AbilityId::SWITCH_STANCE,
            None,
        );
    }

    /// Whoever fell in melee stance is in it again as soon as it is up.
    fn tick_fallen_in_melee(&mut self) {
        let mut fallen = std::mem::take(&mut self.troll_warlord.fallen_in_melee);
        fallen.retain(|&unit| {
            let up = self.alive(unit);
            if up {
                self.take_melee_stance(unit);
            }
            !up
        });
        self.troll_warlord.fallen_in_melee = fallen;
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
        let data = &TROLL_WARLORD_WHIRLING_AXES_RANGED_V;
        let index = level.min(3);
        let ability = AbilityId::WHIRLING_AXES_RANGED;
        let heading = if to == origin {
            self.transform.get(caster).map_or(0, |at| at.facing.brads)
        } else {
            facing_towards(origin, to).brads
        };
        let distance = rules::units(self.lv_int(caster, &data.axe_range, index));
        let speed = per_tick(rules::units(self.lv_int(caster, &data.axe_speed, index)));
        let duration = ((distance.raw + speed.raw - 1) / speed.raw) as u16;
        let debuff = self.whirling_axes_debuff(
            caster,
            ability,
            index,
            EffectId::WHIRLING_AXES_SLOW,
            &TROLL_WARLORD_WHIRLING_AXES_RANGED_V.axe_slow_duration,
        );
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
            spread: self.lv_int(caster, &data.axe_spread, index),
            width: self.lv_aoe(caster, &data.axe_width, index),
            damage: self.lv_int(caster, &data.axe_damage, index),
            debuff: debuff.modifier,
            debuff_delta: debuff.delta.unwrap_or(StatDelta::ZERO),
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
        let data = &TROLL_WARLORD_WHIRLING_AXES_MELEE_V;
        let index = level.min(3);
        let ability = AbilityId::WHIRLING_AXES_MELEE;
        let width = self.lv_aoe(caster, &data.hit_radius, index);
        let debuff = self.whirling_axes_debuff(
            caster,
            ability,
            index,
            EffectId::WHIRLING_AXES_BLIND,
            &TROLL_WARLORD_WHIRLING_AXES_MELEE_V.blind_duration,
        );
        self.store_whirling_axes(WhirlingAxes {
            owner: caster,
            team,
            ability,
            origin,
            age: 0,
            spread: 0,
            heading: self.transform.get(caster).map_or(0, |at| at.facing.brads),
            duration: self.lv_ticks(caster, &data.whirl_duration, index) as u16,
            // The outer edge of the axes, not their middle, is what comes as far as `max_range`.
            distance: rules::units(self.lv_aoe(caster, &data.max_range, index) - width),
            width,
            speed: per_tick(rules::units(self.lv_int(
                caster,
                &data.axe_movement_speed,
                index,
            ))),
            damage: self.lv_int(caster, &data.damage, index),
            debuff: debuff.modifier,
            debuff_delta: debuff.delta.unwrap_or(StatDelta::ZERO),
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
        duration: &Lv,
    ) -> crate::game::ModifierWithExtra {
        let pierces = if ability == AbilityId::WHIRLING_AXES_MELEE {
            &TROLL_WARLORD_WHIRLING_AXES_MELEE_V.pierces_magic_immunity
        } else {
            &TROLL_WARLORD_WHIRLING_AXES_RANGED_V.pierces_magic_immunity
        };
        Modifier::from_delta(
            ModifierKind::stat_mod(
                effect,
                self.laid_stat(effect, caster, index).delta,
                Default::default(),
            ),
            Some(caster),
            Some(Inflictor::Ability(ability)),
            Some(self.lv_ticks(caster, duration, index)),
        )
        .with_pierces_immunity(self.lv_int(caster, pierces, index) > 0)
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
        if cast.dispel_enemy && !self.blocks_instant_effect(enemy, cast.debuff.pierces_immunity()) {
            self.dispel_enemy(enemy);
        }
        let hit = Hit::spell_damage(
            Some(cast.owner),
            Some(Inflictor::Ability(cast.ability)),
            enemy,
            cast.damage,
            DamageKind::Magical,
        )
        .with_pierces_immunity(cast.debuff.pierces_immunity());
        self.hits.push_back(hit);
        self.put_stat_modifier(
            enemy,
            crate::game::ModifierWithExtra::from(cast.debuff).with_delta(cast.debuff_delta),
        );
    }

    fn proc_berserkers_rage(&mut self, by: Entity, on: Entity, idx: usize) {
        let data = &TROLL_WARLORD_BERSERKERS_RAGE_V;
        let melee = self
            .stats
            .get(by)
            .is_some_and(|s| s.projectile_speed.is_none());
        if melee {
            let chance = self.lv_int(by, &data.ensnare_chance, idx).clamp(0, 100) as u32;
            if chance > 0 && self.rng.global(Purpose::Accuracy).below(100) < chance {
                let dur = self.lv_ticks(by, &data.ensnare_duration, idx).max(1);
                self.apply_ability_stat_mod(
                    on,
                    ModifierKind::state(EffectId::BERSERKERS_RAGE_ENSNARE, Default::default()),
                    Some(by),
                    AbilityId::BERSERKERS_RAGE,
                    Some(dur),
                );
            }
            return;
        }
        let chance = self.lv_int(by, &data.maim_chance, idx).clamp(0, 100) as u32;
        if chance == 0 || self.rng.global(Purpose::Accuracy).below(100) >= chance {
            return;
        }
        let dur = self.lv_ticks(by, &data.maim_duration, idx).max(1);
        let dmg = self.lv_int(by, &data.maim_damage, idx);
        if dmg > 0 {
            self.push_spell_hit(
                Some(by),
                AbilityId::BERSERKERS_RAGE,
                on,
                dmg,
                DamageKind::Physical,
            );
        }
        self.apply_ability_stat_mod(
            on,
            ModifierKind::stat_mod(
                EffectId::BERSERKERS_RAGE_MAIM,
                self.laid_stat(EffectId::BERSERKERS_RAGE_MAIM, by, idx)
                    .delta,
                Default::default(),
            ),
            Some(by),
            AbilityId::BERSERKERS_RAGE,
            Some(dur),
        );
    }

    fn proc_fervor(&mut self, by: Entity, on: Entity, idx: usize) {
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
            self.ensure_stats(by);
            if self.has_shard(by) {
                self.fire_fervor_shard(by, on, idx, 0);
            }
            return;
        }
        let stacks = self.add_fervor_stacks(by, idx, 1);

        if self.has_shard(by) {
            self.fire_fervor_shard(by, on, idx, stacks);
        }
    }

    /// Puts `added` more stacks of Fervor on `by`, all of them worth what one is now.
    fn add_fervor_stacks(&mut self, by: Entity, rank: usize, added: u16) -> u16 {
        let max_stacks = self.lv_int(by, &TROLL_WARLORD_FERVOR_V.max_stacks, rank);
        let stacks = self.add_modifier_stacks(
            by,
            Some(by),
            Some(Inflictor::Ability(AbilityId::FERVOR)),
            EffectId::FERVOR_STACKS,
            Dispel::No,
            added,
            max_stacks.clamp(1, 100) as u16,
            self.laid_stat(EffectId::FERVOR_STACKS, by, rank).delta,
            None,
        );
        self.ensure_stats(by);
        stacks
    }

    /// A talent or a level learned raises the stacks already there.
    fn refresh_fervor_stacks(&mut self) {
        let wearers = self.snapshot_carrier(Carrier::Effect(EffectId::FERVOR_STACKS), false);
        for &unit in &wearers {
            let Some(rank) = self.carried_level(unit, AbilityId::FERVOR).checked_sub(1) else {
                continue;
            };
            let rank = usize::from(rank).min(3);
            let worth = self.laid_stat(EffectId::FERVOR_STACKS, unit, rank).delta;
            let stale = self.modifiers.get(unit).is_some_and(|on_it| {
                on_it.active().any(|held| {
                    held.kind.effect_id() == EffectId::FERVOR_STACKS
                        && self.modifiers.delta(held) != worth
                })
            });
            if stale {
                self.add_fervor_stacks(unit, rank, 0);
            }
        }
        self.recycle_entity_snapshot(wearers);
    }

    fn fire_fervor_shard(&mut self, by: Entity, on: Entity, index: usize, stacks: u16) {
        let base = self.lv_int(by, &TROLL_WARLORD_FERVOR_V.base_chance, index);
        let per_stack = self.lv_int(
            by,
            &TROLL_WARLORD_FERVOR_V.extra_attack_chance_per_stack,
            index,
        );
        let chance = (base + per_stack * i32::from(stacks)).clamp(0, 100) as u32;
        if chance == 0 || self.rng.global(Purpose::Accuracy).below(100) >= chance {
            return;
        }
        let Some(origin) = self.pos(by) else { return };
        let Some(stats) = self.stats.get(by) else {
            return;
        };
        let stance = &TROLL_WARLORD_SWITCH_STANCE_V;
        let stance_range = if self.is_troll_melee(by) {
            stance.bonus_range.at(0).int()
        } else {
            0
        };
        let attack_range = stats.attack_range.to_int() + stance_range;
        let speed = self
            .def
            .get(by)
            .and_then(|def| def.0.projectile_speed)
            .unwrap_or(
                dotaoss_core::heroes::troll_warlord::data::NPC_DOTA_HERO_TROLL_WARLORD
                    .projectile_speed,
            );
        let buffer = self.lv_int(by, &TROLL_WARLORD_FERVOR_V.range_buffer, index);
        let side = self.team.get(by).copied().unwrap_or(Team::Neutral);
        let enemies = self.enemy_area_targets(
            by,
            origin,
            crate::game::Radius::aoe(attack_range + buffer),
            true,
        );
        let mut visible = enemies
            .iter()
            .copied()
            .filter(|&enemy| self.shows(side, enemy));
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
        if !self.alive(by) || self.wears_illusion(by) {
            return;
        }
        let br_lvl = self.carried_level(by, AbilityId::BERSERKERS_RAGE);
        if br_lvl > 0
            && self.passive_active(by, AbilityId::BERSERKERS_RAGE)
            && self.alive(on)
            && self.foes(by, on)
        {
            self.proc_berserkers_rage(by, on, usize::from(br_lvl - 1).min(3));
        }
        // The first hit on any target resets Fervor. Repeat hits build stacks,
        // including on a structure, a ward or a denied ally.
        let fv_lvl = self.carried_level(by, AbilityId::FERVOR);
        if fv_lvl > 0 && self.passive_active(by, AbilityId::FERVOR) {
            self.proc_fervor(by, on, usize::from(fv_lvl - 1).min(3));
        }
    }

    fn share_battle_trance_with_allies(&mut self, caster: Entity, idx: usize, dur: u32) {
        let Some(side) = self.team.get(caster).copied() else {
            return;
        };
        let allies: Vec<Entity> = self
            .kit_carrying_heroes()
            .into_iter()
            .filter(|&e| e != caster && self.alive(e) && self.team.get(e) == Some(&side))
            .collect();
        let shared = self
            .laid_stat(EffectId::BATTLE_TRANCE_ALLY, caster, idx)
            .delta;
        for ally in allies {
            self.apply_ability_stat_mod(
                ally,
                ModifierKind::stat_mod(EffectId::BATTLE_TRANCE_ALLY, shared, Default::default()),
                Some(caster),
                AbilityId::BATTLE_TRANCE,
                Some(dur),
            );
        }
    }

    /// R — Battle Trance: dispels self, grants AS/MS/SR/Lifesteal, HP >= 1 floor, forced attack.
    pub(crate) fn cast_battle_trance(&mut self, caster: Entity, level: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let idx = level.min(2);
        let data = &TROLL_WARLORD_BATTLE_TRANCE_V;
        let power = if self.lv_int(caster, &data.strong_dispel, idx) > 0 {
            crate::game::DispelPower::Strong
        } else {
            crate::game::DispelPower::Basic
        };
        self.dispel(caster, crate::game::Dispel::Debuffs, power);

        let dur = self.lv_ticks(caster, &data.trance_duration, idx).max(1);
        self.apply_ability_stat_mod(
            caster,
            ModifierKind::stat_mod(
                EffectId::BATTLE_TRANCE,
                self.laid_stat(EffectId::BATTLE_TRANCE, caster, idx).delta,
                Default::default(),
            ),
            Some(caster),
            AbilityId::BATTLE_TRANCE,
            Some(dur),
        );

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
        let share_pct = self.lv_int(caster, &data.attack_speed_share_percent, idx);
        if share_pct > 0 {
            self.share_battle_trance_with_allies(caster, idx, dur);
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
            && self
                .troll_warlord
                .trance_units
                .iter()
                .any(|lock| lock.unit == unit && lock.target.is_some())
    }

    fn trance_target(&self, lock: BattleTranceLock, candidates: &Candidates) -> Option<Entity> {
        let origin = self.pos(lock.unit)?;
        let side = *self.team.get(lock.unit)?;
        let range = rules::units(self.lv_aoe(lock.unit, &TROLL_WARLORD_BATTLE_TRANCE_V.range, 0));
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
            if !self.alive(unit) || !self.has_effect(unit, EffectId::BATTLE_TRANCE) {
                self.clear_trance_attack(unit, lock.target);
                return false;
            }
            let previous = lock.target;
            lock.target = self.trance_target(*lock, candidates);
            if lock.target.is_none() {
                self.clear_trance_attack(unit, previous);
            }
            self.set_trance_attack_states(unit, lock.target.is_some());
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

    fn set_trance_attack_states(&mut self, unit: Entity, attacking: bool) {
        if let Some(mods) = self.modifiers.get_mut(unit) {
            for held in mods.iter_mut() {
                if let ModifierKind::StatMod {
                    effect: EffectId::BATTLE_TRANCE,
                    flags,
                    ..
                } = &mut held.kind
                {
                    *flags = ModFlags::PHASED.and(ModFlags::UNSLOWABLE).when(attacking);
                }
            }
        }
    }

    #[inline(never)]
    pub(crate) fn tick_troll_warlord(&mut self) {
        self.tick_fallen_in_melee();
        self.refresh_fervor_stacks();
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

#[cfg(test)]
mod tests {
    use dotaoss_core::percent_to_bp;

    use super::*;
    use crate::engine::{Fnv, StateHash};

    #[test]
    fn whirling_axes_hashes_debuff_delta_inline_like_base() {
        let mut delta = StatDelta::ZERO;
        delta.move_speed_bp = percent_to_bp(-35);
        let dm = ModifierKind::stat_mod(EffectId::WHIRLING_AXES_SLOW, delta, ModFlags::NONE);
        let debuff = Modifier::from_delta(
            dm,
            None,
            Some(Inflictor::Ability(AbilityId::WHIRLING_AXES_RANGED)),
            Some(90),
        );
        let axes = WhirlingAxes {
            owner: crate::engine::Specimen::low(),
            team: Team::Radiant,
            ability: AbilityId::WHIRLING_AXES_RANGED,
            origin: Vec2::from_ints(100, 200),
            heading: 1234,
            age: 3,
            duration: 30,
            distance: Fixed::from_int(900),
            spread: 25,
            width: 100,
            speed: Fixed::from_int(1500),
            damage: 90,
            debuff: debuff.modifier,
            debuff_delta: debuff.delta.unwrap_or(StatDelta::ZERO),
            dispel_enemy: false,
            hit: Vec::new(),
        };

        let mut actual = Fnv::new();
        axes.state_hash(&mut actual);

        // Base layout: every field in declaration order, with `debuff` hashed with `debuff_delta`
        // inline (no trailing separate `debuff_delta` bytes).
        let mut expected = Fnv::new();
        axes.owner.state_hash(&mut expected);
        axes.team.state_hash(&mut expected);
        axes.ability.state_hash(&mut expected);
        axes.origin.state_hash(&mut expected);
        axes.heading.state_hash(&mut expected);
        axes.age.state_hash(&mut expected);
        axes.duration.state_hash(&mut expected);
        axes.distance.state_hash(&mut expected);
        axes.spread.state_hash(&mut expected);
        axes.width.state_hash(&mut expected);
        axes.speed.state_hash(&mut expected);
        axes.damage.state_hash(&mut expected);
        axes.debuff
            .hash_with_delta(&axes.debuff_delta, &mut expected);
        axes.dispel_enemy.state_hash(&mut expected);
        axes.hit.state_hash(&mut expected);

        assert_eq!(
            actual.done(),
            expected.done(),
            "WhirlingAxes StateHash must hash debuff_delta inline inside debuff (matching base)"
        );
    }
}
