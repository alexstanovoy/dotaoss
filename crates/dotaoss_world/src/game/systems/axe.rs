//! Axe's abilities: Berserker's Call, Battle Hunger, Counter Helix, Culling Blade,
//! and innate One Man Army.

use dotaoss_core::{ModifierKind, Talent, facing_gap, facing_towards, kind_def, rules};
use dotaoss_proto::{AbilityId, DamageKind, EffectId, Fixed, Inflictor, Target, UnitKind};

use crate::engine::Entity;
use crate::game::{CooldownAdjust, Radius, World};

/// Quarter-turn in brads (`90°` out of `65536 = 360°`).
const QUARTER_TURN_BRADS: u16 = 16_384;

struct HeroPositions {
    inline: [Option<(Entity, dotaoss_proto::Team, dotaoss_proto::Vec2)>; 16],
    inline_len: usize,
    overflow: Vec<(Entity, dotaoss_proto::Team, dotaoss_proto::Vec2)>,
}

impl HeroPositions {
    fn new() -> Self {
        Self {
            inline: [None; 16],
            inline_len: 0,
            overflow: Vec::new(),
        }
    }

    fn push(&mut self, entry: (Entity, dotaoss_proto::Team, dotaoss_proto::Vec2)) {
        if self.inline_len < self.inline.len() {
            self.inline[self.inline_len] = Some(entry);
            self.inline_len += 1;
        } else {
            self.overflow.push(entry);
        }
    }

    fn any_ally_within(
        &self,
        entity: Entity,
        side: dotaoss_proto::Team,
        at: dotaoss_proto::Vec2,
        radius: Fixed,
    ) -> bool {
        self.inline[..self.inline_len]
            .iter()
            .flatten()
            .chain(self.overflow.iter())
            .any(|&(other, other_side, p)| {
                other != entity && other_side == side && p.within(at, radius)
            })
    }
}

impl World {
    /// Casts Berserker's Call: grants Axe bonus armor and taunts nearby enemies.
    /// With Aghanim's Shard, applies current-level Battle Hunger to affected enemies if learned.
    pub(crate) fn cast_berserkers_call(&mut self, caster: Entity, level: usize) -> bool {
        assert!(level <= rules::BERSERKERS_CALL_ARMOR.len());
        if !self.alive(caster) {
            return false;
        }
        let Some(at) = self.pos(caster) else {
            return false;
        };
        let radius = Radius::aoe(
            self.talented(caster, rules::BERSERKERS_CALL_RADIUS_VALUE, level)
                .trunc(),
        );
        let duration =
            dotaoss_core::ability_rank_value(&rules::BERSERKERS_CALL_DURATION_TICKS, level);
        let armor = self
            .talented(caster, rules::BERSERKERS_CALL_ARMOR_VALUE, level)
            .trunc();
        self.apply_ability_mod(
            caster,
            crate::game::StatBuff {
                effect: EffectId::BERSERKERS_CALL_ARMOR,
                buff: dotaoss_core::Buff::flat(&[(dotaoss_core::Stat::Armor, armor)]),
                undispellable: false,
            },
            Some(caster),
            AbilityId::BERSERKERS_CALL,
            Some(duration),
        );
        let shard = self.has_shard(caster);
        let bh_level = self.carried_level(caster, AbilityId::BATTLE_HUNGER);
        for victim in self.enemy_area_targets(caster, at, radius, true) {
            self.apply_taunt(
                caster,
                victim,
                Inflictor::Ability(AbilityId::BERSERKERS_CALL),
                EffectId::BERSERKERS_CALL,
                duration,
            );
            if shard && bh_level > 0 {
                self.apply_battle_hunger(caster, victim, usize::from(bh_level - 1));
            }
        }
        self.ensure_stats(caster);
        true
    }

    /// Casts Battle Hunger on an enemy hero or basic unit.
    pub(crate) fn cast_battle_hunger(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        assert!(level <= rules::BATTLE_HUNGER_DPS.len());
        let range = dotaoss_core::ability_rank_value(&rules::BATTLE_HUNGER_RANGE, level);
        let Some((on, false)) = self.resolve_ability_unit_target(
            caster,
            AbilityId::BATTLE_HUNGER,
            target,
            Some(range),
            false,
        ) else {
            return false;
        };
        self.apply_battle_hunger(caster, on, level);
        true
    }

    /// Applies Battle Hunger at 0-based `level` to `victim` (respecting spell immunity).
    pub(crate) fn apply_battle_hunger(&mut self, caster: Entity, victim: Entity, level: usize) {
        if self.is_spell_blocked(victim, false) {
            return;
        }
        let dps = self
            .talented(caster, rules::BATTLE_HUNGER_DPS_VALUE, level)
            .trunc();
        let slow_pct =
            dotaoss_core::ability_rank_value(&rules::BATTLE_HUNGER_SLOW_PCT, level) as u8;
        let facing_away = self.is_facing_away(victim, caster);
        let stacks_independently = self.has_shard(caster);
        self.apply_ability_stat_mod(
            victim,
            ModifierKind::BattleHunger {
                tick_damage: dps / 2,
                slow_pct,
                since: self.tick,
                facing_away,
                stacks_independently,
            },
            Some(caster),
            AbilityId::BATTLE_HUNGER,
            Some(rules::BATTLE_HUNGER_DURATION_TICKS),
        );
        self.sync_battle_hunger_self_speed(caster);
    }

    /// Whether `victim` is facing away from `axe` (`angle > 90°`, exact integer brads).
    pub(crate) fn is_facing_away(&self, victim: Entity, axe: Entity) -> bool {
        let (Some(vt), Some(at)) = (self.transform.get(victim), self.transform.get(axe)) else {
            return false;
        };
        vt.pos != at.pos
            && facing_gap(vt.facing, facing_towards(vt.pos, at.pos)) > QUARTER_TURN_BRADS
    }

    /// Removes all Battle Hunger instances from `killer` when it kills any unit or building.
    pub(crate) fn clear_battle_hunger_on_kill(&mut self, killer: Entity) {
        let sources: Vec<Entity> = self
            .modifiers
            .get(killer)
            .into_iter()
            .flat_map(|on_it| on_it.active())
            .filter_map(|held| match held.kind {
                ModifierKind::BattleHunger { .. } => held.source,
                _ => None,
            })
            .collect();
        let had = self.modifiers.get(killer).is_some_and(|on_it| {
            on_it
                .iter()
                .any(|held| matches!(held.kind, ModifierKind::BattleHunger { .. }))
        });
        if !had {
            return;
        }
        self.remove_stat_modifiers_where(killer, crate::game::RemovalReason::Consumed, |held| {
            matches!(held.kind, ModifierKind::BattleHunger { .. })
        });
        for src in sources {
            self.sync_battle_hunger_self_speed(src);
        }
    }

    /// Recomputes Axe's L10 Battle Hunger self movement speed buff from active affected units.
    pub(crate) fn sync_battle_hunger_self_speed(&mut self, axe: Entity) {
        let has_talent = self.alive(axe) && self.has_talent(axe, Talent::BattleHungerMoveSpeed);
        let mut affected: u32 = 0;
        if has_talent {
            for entity in self.entities.iter() {
                if self.alive(entity)
                    && self.modifiers.get(entity).is_some_and(|on_it| {
                        on_it.active().any(|held| {
                            held.source == Some(axe)
                                && matches!(held.kind, ModifierKind::BattleHunger { .. })
                        })
                    })
                {
                    affected += 1;
                }
            }
        }
        let per_unit = if has_talent {
            self.talented(axe, rules::BATTLE_HUNGER_SPEED_BONUS_VALUE, 0)
                .trunc()
                .max(0) as u32
        } else {
            0
        };
        let total = affected.saturating_mul(per_unit).min(u32::from(u16::MAX)) as u16;
        if total > 0 {
            self.apply_ability_mod(
                axe,
                crate::game::StatBuff {
                    effect: EffectId::BATTLE_HUNGER_SELF_MOVESPEED,
                    buff: dotaoss_core::Buff::flat(&[(
                        dotaoss_core::Stat::MovePct,
                        i32::from(total),
                    )]),
                    undispellable: false,
                },
                Some(axe),
                AbilityId::BATTLE_HUNGER,
                None,
            );
        } else {
            self.remove_modifiers_where(axe, crate::game::RemovalReason::Replaced, |held| {
                held.kind.effect_id() == EffectId::BATTLE_HUNGER_SELF_MOVESPEED
            });
        }
        self.ensure_stats(axe);
    }

    /// Hooks into `land_strikes`: increments Counter Helix on landed attacks ON Axe
    /// (and on Axe's own landed attacks with Aghanim's Scepter, excluding illusions).
    pub(crate) fn on_attack_landed_counter_helix(&mut self, attacker: Entity, defender: Entity) {
        self.on_attacked_counter_helix(attacker, defender);
        let defender_ignored = self.counter_helix_ignores(defender);
        if !self.wears_illusion(attacker) && self.has_scepter(attacker) && !defender_ignored {
            self.increment_counter_helix(attacker);
        }
    }

    /// Increments Counter Helix on an attack ON Axe, landed or missed: PN 7.42, "Attacks that
    /// miss Axe (due to evasion, blindness, or uphill disadvantage) now count towards the
    /// Counter Helix counter". Axe's own missed attacks count nothing, Scepter or not.
    pub(crate) fn on_attacked_counter_helix(&mut self, attacker: Entity, defender: Entity) {
        if !self.counter_helix_ignores(attacker) {
            self.increment_counter_helix(defender);
        }
    }

    /// Whether Counter Helix counts no attack between a unit and Axe: a building's or a ward's.
    fn counter_helix_ignores(&self, unit: Entity) -> bool {
        self.kind
            .get(unit)
            .is_some_and(|&k| kind_def(k).structure || k == UnitKind::Ward)
    }

    fn increment_counter_helix(&mut self, axe: Entity) {
        if !self.alive(axe) || !self.passive_active(axe, AbilityId::COUNTER_HELIX) {
            return;
        }
        let level = self.carried_level(axe, AbilityId::COUNTER_HELIX);
        if level == 0 {
            return;
        }
        let idx = usize::from(level - 1);
        let trigger = dotaoss_core::ability_rank_value(&rules::COUNTER_HELIX_TRIGGER_ATTACKS, idx);
        let scepter = self.has_scepter(axe);
        let (cur_count, ready_tick) = self
            .modifiers
            .get(axe)
            .and_then(|on_it| {
                on_it.active().find_map(|held| match held.kind {
                    ModifierKind::CounterHelix { count, ready_tick } => Some((count, ready_tick)),
                    _ => None,
                })
            })
            .unwrap_or((0, 0));
        if !scepter && self.tick < ready_tick {
            return;
        }
        let next = cur_count.saturating_add(1);
        if next < trigger {
            let kind = ModifierKind::CounterHelix {
                count: next,
                ready_tick,
            };
            self.apply_ability_mod(axe, kind, Some(axe), AbilityId::COUNTER_HELIX, None);
            return;
        }
        let cd = if scepter {
            0
        } else {
            rules::COUNTER_HELIX_COOLDOWN_TICKS
        };
        let reset = ModifierKind::CounterHelix {
            count: 0,
            ready_tick: self.tick.saturating_add(cd),
        };
        self.apply_ability_mod(axe, reset, Some(axe), AbilityId::COUNTER_HELIX, None);
        let Some(at) = self.pos(axe) else {
            return;
        };
        let damage = self
            .talented(axe, rules::COUNTER_HELIX_DAMAGE_VALUE, idx)
            .trunc();
        for enemy in
            self.enemy_area_targets(axe, at, Radius::aoe(rules::COUNTER_HELIX_RADIUS), true)
        {
            self.hits.push_back(
                crate::game::Hit::spell_damage(
                    Some(axe),
                    Some(Inflictor::Ability(AbilityId::COUNTER_HELIX)),
                    enemy,
                    damage,
                    DamageKind::Pure,
                )
                .with_pierces_immunity(true),
            );
            if scepter {
                let prev_stacks = self
                    .modifiers
                    .get(enemy)
                    .and_then(|on_it| {
                        on_it.active().find_map(|held| match held.kind {
                            ModifierKind::CounterHelixDamageReduction { stacks }
                                if held.source == Some(axe) =>
                            {
                                Some(stacks)
                            }
                            _ => None,
                        })
                    })
                    .unwrap_or(0);
                let stacks = prev_stacks
                    .saturating_add(1)
                    .min(rules::COUNTER_HELIX_SCEPTER_MAX_STACKS);
                self.apply_ability_stat_mod(
                    enemy,
                    ModifierKind::CounterHelixDamageReduction { stacks },
                    Some(axe),
                    AbilityId::COUNTER_HELIX,
                    Some(rules::COUNTER_HELIX_SCEPTER_DEBUFF_TICKS),
                );
            }
        }
    }

    /// Casts Culling Blade: executes target at or below threshold (bypassing death prevention),
    /// or deals normal Pure damage above threshold. Every kill boosts allies, that of any hero's
    /// body resets the cooldown, and that of a hero, though it rises again, grants Axe armor for
    /// good.
    pub(crate) fn cast_culling_blade(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> Option<CooldownAdjust> {
        assert!(level < rules::CULLING_BLADE_DAMAGE.len());
        let (on, false) = self.resolve_ability_unit_target(
            caster,
            AbilityId::CULLING_BLADE,
            target,
            Some(rules::CULLING_BLADE_RANGE),
            true,
        )?
        else {
            return None;
        };
        let threshold = self
            .talented(caster, rules::CULLING_BLADE_DAMAGE_VALUE, level)
            .trunc();
        let hp = self.health.get(on).map_or(Fixed::ZERO, |h| h.hp);
        if hp > Fixed::from_int(threshold) || self.kind.get(on) == Some(&UnitKind::Tormentor) {
            self.push_piercing_spell_hit(
                Some(caster),
                AbilityId::CULLING_BLADE,
                on,
                threshold,
                DamageKind::Pure,
            );
            return Some(CooldownAdjust::None);
        }
        let root = self.linked_root(on).unwrap_or(on);
        let bear = self.is_spirit_bear(on);
        let hero_body = self.is_hero(on) || bear;
        let hero_kill = self.is_primary_hero(root) || bear;
        self.kill_by_hp_removal(caster, on);
        if self.alive(on) {
            return Some(CooldownAdjust::None);
        }
        self.share_culling_blade_boost(caster, level);
        if hero_kill && !self.alive(root) {
            self.gain_culling_blade_armor(caster, level);
        }
        Some(if hero_body {
            CooldownAdjust::Reduce(u32::MAX)
        } else {
            CooldownAdjust::None
        })
    }

    /// Counts one more hero culled at `level`, for the armor it is worth at that rank.
    fn gain_culling_blade_armor(&mut self, caster: Entity, level: usize) {
        let (kills, held_tenths) = self
            .modifiers
            .get(caster)
            .and_then(|on_it| {
                on_it.active().find_map(|held| match held.kind {
                    ModifierKind::Counter {
                        effect: EffectId::CULLING_BLADE_PERMANENT,
                        count,
                    } => Some((count, self.modifiers.delta(held).armor_tenths)),
                    _ => None,
                })
            })
            .unwrap_or((0, 0));
        let mut armor = self
            .laid_stat(EffectId::CULLING_BLADE_PERMANENT, caster, level)
            .delta;
        armor.armor_tenths = armor.armor_tenths.saturating_add(held_tenths);
        let kills = crate::game::Modifier::new(
            ModifierKind::culling_blade_kills(kills.saturating_add(1)),
            Some(caster),
            Some(Inflictor::Ability(AbilityId::CULLING_BLADE)),
            None,
        );
        self.put_stat_modifier(
            caster,
            crate::game::ModifierWithExtra::from(kills).with_delta(armor),
        );
    }

    fn share_culling_blade_boost(&mut self, caster: Entity, level: usize) {
        if let (Some(at), Some(side)) = (self.pos(caster), self.team.get(caster).copied()) {
            let reach = self.ability_reach(
                caster,
                AbilityId::CULLING_BLADE,
                rules::CULLING_BLADE_SPEED_AOE,
            );
            let armor = rules::CULLING_BLADE_ARMOR_BONUS[level];
            let move_pct = rules::CULLING_BLADE_SPEED_BONUS_PCT as u8;
            let duration = self
                .talented(caster, rules::CULLING_BLADE_SPEED_DURATION_VALUE, level)
                .secs()
                .ticks();
            let allies: Vec<Entity> = self
                .entities
                .iter()
                .filter(|&ally| {
                    self.alive(ally)
                        && self.team.get(ally) == Some(&side)
                        && self.kind.get(ally).is_some_and(|&k| {
                            k == UnitKind::Hero
                                || (kind_def(k).struck_by_area_spells && k != UnitKind::Courier)
                        })
                        && !self.stats.get(ally).is_some_and(|s| s.invulnerable)
                        && (ally == caster
                            || self.pos(ally).is_some_and(|p| {
                                let hull = self.hull.get(ally).map_or(Fixed::ZERO, |h| h.bound);
                                p.within(at, reach + hull)
                            }))
                })
                .collect();
            for ally in allies {
                self.apply_ability_stat_mod(
                    ally,
                    crate::game::StatBuff {
                        effect: EffectId::CULLING_BLADE_BOOST,
                        buff: dotaoss_core::Buff::flat(&[
                            (dotaoss_core::Stat::Armor, armor),
                            (dotaoss_core::Stat::MovePct, i32::from(move_pct)),
                        ]),
                        undispellable: false,
                    },
                    Some(caster),
                    AbilityId::CULLING_BLADE,
                    Some(duration),
                );
            }
        }
    }

    /// Per-tick Axe maintenance: One Man Army solo/linger timer, Battle Hunger facing-away
    /// slow state, and L10 Battle Hunger self movement speed buff.
    /// Sets Axe's initial One Man Army state on tick 0 without unearned linger when spawning
    /// beside an allied hero (e.g. fountain spawn or multi-hero arena setup).
    pub(crate) fn init_one_man_army(&mut self) {
        let radius = rules::units(rules::ONE_MAN_ARMY_RADIUS);
        let mut carriers = Vec::new();
        let mut non_illusion_heroes = HeroPositions::new();
        for entity in self.entities.iter() {
            if self.modifiers.get(entity).is_some_and(|m| {
                m.active()
                    .any(|h| matches!(h.kind, ModifierKind::OneManArmy { .. }))
            }) {
                carriers.push(entity);
            }
            if self.is_real_hero(entity)
                && let (Some(side), Some(pos)) = (self.team.get(entity).copied(), self.pos(entity))
            {
                non_illusion_heroes.push((entity, side, pos));
            }
        }
        for entity in carriers {
            let ally_near = self
                .pos(entity)
                .zip(self.team.get(entity).copied())
                .is_some_and(|(at, side)| {
                    non_illusion_heroes.any_ally_within(entity, side, at, radius)
                });
            if let Some(on_it) = self.modifiers.get_mut(entity) {
                for held in on_it.iter_mut() {
                    if let ModifierKind::OneManArmy { linger_ticks } = &mut held.kind {
                        *linger_ticks = if ally_near {
                            0
                        } else {
                            rules::ONE_MAN_ARMY_LINGER_TICKS
                        };
                    }
                }
            }
        }
    }

    #[inline(never)]
    pub(crate) fn tick_axe(&mut self) {
        let entities = self.take_entity_snapshot();
        let radius = rules::units(rules::ONE_MAN_ARMY_RADIUS);
        let mut bh_speed_axes: Vec<Entity> = Vec::new();
        let mut alive_heroes: Option<HeroPositions> = None;
        for &entity in entities.iter() {
            if !self.alive(entity) {
                continue;
            }
            if self.modifiers.get(entity).is_some_and(|m| {
                m.active()
                    .any(|h| matches!(h.kind, ModifierKind::OneManArmy { .. }))
            }) {
                let heroes = alive_heroes.get_or_insert_with(|| {
                    let mut list = HeroPositions::new();
                    for &other in entities.iter() {
                        if self.alive(other)
                            && self.is_real_hero(other)
                            && let (Some(side), Some(pos)) =
                                (self.team.get(other).copied(), self.pos(other))
                        {
                            list.push((other, side, pos));
                        }
                    }
                    list
                });
                let ally_near = self
                    .pos(entity)
                    .zip(self.team.get(entity).copied())
                    .is_some_and(|(at, side)| heroes.any_ally_within(entity, side, at, radius));
                if let Some(on_it) = self.modifiers.get_mut(entity) {
                    for held in on_it.iter_mut() {
                        if let ModifierKind::OneManArmy { linger_ticks } = &mut held.kind {
                            *linger_ticks = if ally_near {
                                linger_ticks.saturating_sub(1)
                            } else {
                                rules::ONE_MAN_ARMY_LINGER_TICKS
                            };
                        }
                    }
                }
            }
            if self.has_talent(entity, Talent::BattleHungerMoveSpeed)
                || self.modifiers.get(entity).is_some_and(|m| {
                    m.active()
                        .any(|h| h.kind.effect_id() == EffectId::BATTLE_HUNGER_SELF_MOVESPEED)
                })
            {
                bh_speed_axes.push(entity);
            }
            let updates: Vec<(usize, bool)> = self
                .modifiers
                .get(entity)
                .into_iter()
                .flat_map(|m| m.iter().enumerate())
                .filter_map(|(idx, held)| {
                    let ModifierKind::BattleHunger { facing_away, .. } = held.kind else {
                        return None;
                    };
                    let away = held
                        .source
                        .is_some_and(|axe| self.alive(axe) && self.is_facing_away(entity, axe));
                    (away != facing_away).then_some((idx, away))
                })
                .collect();
            if !updates.is_empty()
                && let Some(on_it) = self.modifiers.get_mut(entity)
            {
                for (idx, away) in updates {
                    if let Some(ModifierKind::BattleHunger { facing_away, .. }) =
                        on_it.get_mut(idx).map(|h| &mut h.kind)
                    {
                        *facing_away = away;
                    }
                }
            }
        }
        self.recycle_entity_snapshot(entities);
        for axe in bh_speed_axes {
            self.sync_battle_hunger_self_speed(axe);
        }
    }
}
