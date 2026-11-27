//! Legion Commander (`npc_dota_hero_legion_commander`) abilities: Overwhelming Odds,
//! Press the Attack, Moment of Courage, Outfight Them! (innate), and Duel.

use bota_core::{
    BarrierKind, Control, Dispel as CoreDispel, ModFlags, ModifierKind as Mk, StatDelta,
    ability_def, kind_def, rules,
};
use bota_proto::{
    AbilityId as Ab, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target, UnitKind, Vec2,
};

use super::modifiers::ApplyCtx;
use crate::engine::Entity;
use crate::game::{
    Dispel, DispelPower, FallenBody, HeroBodyRole, InstantAttackSpec, Landed, Modifier,
    RemovalReason, World,
};
use bota_core::heroes::legion_commander::data::{
    LEGION_COMMANDER_DUEL_V, LEGION_COMMANDER_MOMENT_OF_COURAGE_V,
    LEGION_COMMANDER_OUTFIGHT_THEM_V, LEGION_COMMANDER_OVERWHELMING_ODDS_V,
    LEGION_COMMANDER_PRESS_THE_ATTACK_V,
};

/// Maximum separation between duelists before Duel breaks early (Dota 2000u rule).
const DUEL_BREAK_DISTANCE: i32 = 2000;

impl World {
    /// Whether `unit` is currently inside an active Duel.
    pub(crate) fn in_duel(&self, unit: Entity) -> bool {
        self.modifiers
            .get(unit)
            .is_some_and(|m| m.active().any(|h| h.kind.effect_id() == Ef::DUEL))
    }

    /// Whether `unit` is silenced by any active source other than Duel itself.
    pub(crate) fn silenced_outside_duel(&self, unit: Entity) -> bool {
        let immune = self.is_debuff_immune(unit);
        self.modifiers.get(unit).is_some_and(|m| {
            m.active().any(|h| {
                h.kind.effect_id() != Ef::DUEL
                    && !crate::game::modifier_suppressed_by_immunity(h, immune)
                    && h.kind.controls(Control::Silence)
            })
        })
    }

    /// Whether `unit` may cast Overwhelming Odds during an active Duel (Dota 7.42).
    pub(crate) fn can_cast_overwhelming_odds_in_duel(&self, unit: Entity, ability: Ab) -> bool {
        ability == Ab::OVERWHELMING_ODDS
            && self.in_duel(unit)
            && !self.held(unit)
            && !self.hexed(unit)
            && !self.silenced_outside_duel(unit)
    }

    /// Q — Overwhelming Odds: deals AoE Magical damage around the caster scaling with nearby
    /// enemy real heroes and non-hero units (including illusions), briefly slows non-debuff-immune
    /// enemies, and grants bonus attack speed (plus an All-damage barrier from post-MR hero damage
    /// with Aghanim's Shard). Castable during Duel.
    pub(crate) fn cast_overwhelming_odds(&mut self, caster: Entity, lvl: usize) -> bool {
        let Some(origin) = self.pos(caster).filter(|_| self.alive(caster)) else {
            return false;
        };
        let radius = self.lv_int(caster, &LEGION_COMMANDER_OVERWHELMING_ODDS_V.radius, lvl);
        let enemies = self.enemy_area_targets(caster, origin, radius, true);
        if !enemies.is_empty() {
            let total_dmg = self.overwhelming_odds_damage(caster, lvl, &enemies);
            let eligible_post_mr = self.hit_overwhelming_odds(caster, lvl, total_dmg, &enemies);
            self.grant_overwhelming_odds_bonuses(caster, lvl, eligible_post_mr);
        }
        true
    }

    fn overwhelming_odds_damage(&self, caster: Entity, lvl: usize, enemies: &[Entity]) -> i32 {
        let mut hero_count = 0i32;
        let mut unit_count = 0i32;
        for &e in enemies {
            if self.is_non_illusion_hero(e) {
                hero_count += 1;
            } else {
                unit_count += 1;
            }
        }
        let base_dmg = self.lv_int(caster, &LEGION_COMMANDER_OVERWHELMING_ODDS_V.damage, lvl);
        let per_hero = self.lv_int(
            caster,
            &LEGION_COMMANDER_OVERWHELMING_ODDS_V.damage_per_hero,
            lvl,
        );
        let per_unit = self.lv_int(
            caster,
            &LEGION_COMMANDER_OVERWHELMING_ODDS_V.damage_per_unit,
            lvl,
        );
        base_dmg
            .saturating_add(hero_count.saturating_mul(per_hero))
            .saturating_add(unit_count.saturating_mul(per_unit))
    }

    fn hit_overwhelming_odds(
        &mut self,
        caster: Entity,
        lvl: usize,
        total_dmg: i32,
        enemies: &[Entity],
    ) -> i64 {
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);
        let slow_ticks = self.lv_ticks(
            caster,
            &LEGION_COMMANDER_OVERWHELMING_ODDS_V.slow_duration,
            lvl,
        );
        let slow_pct = self.lv_int(
            caster,
            &LEGION_COMMANDER_OVERWHELMING_ODDS_V.movement_slow,
            lvl,
        );
        let count_non_hero = self.lv_int(
            caster,
            &LEGION_COMMANDER_OVERWHELMING_ODDS_V.shield_counts_non_hero_damage,
            lvl,
        ) > 0;
        let amp_dmg = (i64::from(total_dmg) * i64::from(amp) / i64::from(rules::NOMINAL_BP)) as i32;
        let mut eligible_post_mr: i64 = 0;
        let slow_mod = Mk::StatMod {
            effect: Ef::OVERWHELMING_ODDS_SLOW,
            dispel: CoreDispel::Basic,
            stackable: false,
            delta: StatDelta {
                move_speed_pct: -(slow_pct as i16),
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
        };
        for &victim in enemies {
            if count_non_hero || self.is_non_illusion_hero(victim) {
                let post_mr = self.stats.get(victim).map_or(amp_dmg, |st| {
                    let after_mr = (i64::from(amp_dmg)
                        * i64::from(rules::NOMINAL_BP - st.magic_resist_bp)
                        / i64::from(rules::NOMINAL_BP))
                    .max(0);
                    (after_mr * i64::from(st.damage_taken_bp) / i64::from(rules::NOMINAL_BP)) as i32
                });
                eligible_post_mr = eligible_post_mr.saturating_add(i64::from(post_mr.max(0)));
            }
            self.push_spell_hit(
                Some(caster),
                Ab::OVERWHELMING_ODDS,
                victim,
                total_dmg,
                Dk::Magical,
                amp,
            );
            if !self.is_debuff_immune(victim) && slow_ticks > 0 && slow_pct > 0 {
                self.apply_ability_stat_mod(
                    victim,
                    slow_mod,
                    Some(caster),
                    Ab::OVERWHELMING_ODDS,
                    Some(slow_ticks),
                );
            }
        }
        eligible_post_mr
    }

    fn grant_overwhelming_odds_bonuses(
        &mut self,
        caster: Entity,
        lvl: usize,
        eligible_post_mr: i64,
    ) {
        let bonus_as = self.lv_int(
            caster,
            &LEGION_COMMANDER_OVERWHELMING_ODDS_V.bonus_attack_speed,
            lvl,
        );
        let dur = self.lv_ticks(caster, &LEGION_COMMANDER_OVERWHELMING_ODDS_V.duration, lvl);
        if bonus_as > 0 && dur > 0 {
            self.apply_ability_mod(
                caster,
                Mk::StatMod {
                    effect: Ef::OVERWHELMING_ODDS,
                    dispel: CoreDispel::Basic,
                    stackable: false,
                    delta: StatDelta {
                        attack_speed: bonus_as as i16,
                        ..StatDelta::ZERO
                    },
                    flags: ModFlags::NONE,
                },
                Some(caster),
                Ab::OVERWHELMING_ODDS,
                Some(dur),
            );
        }
        let shield_pct = self.lv_int(
            caster,
            &LEGION_COMMANDER_OVERWHELMING_ODDS_V.shield_per_damage_pct,
            lvl,
        );
        let shield_dur = self.lv_ticks(
            caster,
            &LEGION_COMMANDER_OVERWHELMING_ODDS_V.shield_duration,
            lvl,
        );
        if shield_pct > 0 && shield_dur > 0 {
            let barrier = (eligible_post_mr * i64::from(shield_pct) / 100)
                .clamp(0, i64::from(i32::MAX)) as i32;
            if barrier > 0 {
                self.apply_ability_mod(
                    caster,
                    Mk::Barrier {
                        effect: Ef::OVERWHELMING_ODDS_SHIELD,
                        dispel: CoreDispel::Basic,
                        kind: BarrierKind::All,
                        remaining: barrier,
                    },
                    Some(caster),
                    Ab::OVERWHELMING_ODDS,
                    Some(shield_dur),
                );
            }
        }
        self.ensure_stats(caster);
    }

    /// W — Press the Attack: applies a Strong Dispel, HP regen, and movement speed to a friendly
    /// unit (or all allies within 500 AoE plus the caster with Aghanim's Scepter).
    pub(crate) fn cast_press_the_attack(
        &mut self,
        caster: Entity,
        lvl: usize,
        target: Target,
    ) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, Ab::PRESS_THE_ATTACK, target, None, false)
        else {
            return false;
        };
        if self.team.get(uc.target) != self.team.get(caster) {
            return false;
        }
        self.apply_press_the_attack_at(caster, lvl, uc.target, uc.to);
        true
    }

    fn apply_press_the_attack_at(&mut self, caster: Entity, lvl: usize, primary: Entity, at: Vec2) {
        let radius = self.lv_int(caster, &LEGION_COMMANDER_PRESS_THE_ATTACK_V.radius, lvl);
        let mut allies = if radius > 0 {
            self.allies_in_radius(caster, at, radius, true)
        } else {
            vec![primary]
        };
        if self.alive(primary)
            && self.team.get(primary) == self.team.get(caster)
            && !allies.contains(&primary)
        {
            allies.push(primary);
        }
        if radius > 0 && self.alive(caster) && !allies.contains(&caster) {
            allies.push(caster);
        }
        let dur = self.lv_ticks(caster, &LEGION_COMMANDER_PRESS_THE_ATTACK_V.duration, lvl);
        let move_speed =
            self.lv_int(caster, &LEGION_COMMANDER_PRESS_THE_ATTACK_V.move_speed, lvl) as i16;
        let hp_regen = self.lv_int(caster, &LEGION_COMMANDER_PRESS_THE_ATTACK_V.hp_regen, lvl);
        let immunity_dur = self.lv_ticks(
            caster,
            &LEGION_COMMANDER_PRESS_THE_ATTACK_V.immunity_duration,
            lvl,
        );
        let immunity_resist = self.lv_int(
            caster,
            &LEGION_COMMANDER_PRESS_THE_ATTACK_V.immunity_resist,
            lvl,
        ) as i16;
        let buff = Mk::StatMod {
            effect: Ef::PRESS_THE_ATTACK,
            dispel: CoreDispel::Basic,
            stackable: false,
            delta: StatDelta {
                move_speed_pct: move_speed,
                hp_regen_tenths: (hp_regen * 10).clamp(i32::from(i16::MIN), i32::from(i16::MAX))
                    as i16,
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
        };
        let immunity_mod = (immunity_dur > 0).then_some(Mk::StatMod {
            effect: Ef::PRESS_THE_ATTACK_IMMUNITY,
            dispel: CoreDispel::Basic,
            stackable: false,
            delta: StatDelta {
                magic_resist_pct: immunity_resist,
                ..StatDelta::ZERO
            },
            flags: ModFlags::DEBUFF_IMMUNE,
        });
        for ally in allies {
            self.dispel(ally, Dispel::Debuffs, DispelPower::Strong);
            self.apply_ability_mod(ally, buff, Some(caster), Ab::PRESS_THE_ATTACK, Some(dur));
            if let Some(imm) = immunity_mod {
                self.apply_ability_mod(
                    ally,
                    imm,
                    Some(caster),
                    Ab::PRESS_THE_ATTACK,
                    Some(immunity_dur),
                );
            }
            self.ensure_stats(ally);
        }
    }

    /// Innate Outfight Them!: whenever a unit carrying `OUTFIGHT_THEM` or an allied real hero
    /// within 1200u casts a non-toggle Magic-Stick-proccing ability, grants an independently
    /// stacking 6s armor buff to the bearer (100%) and nearby allied heroes within 1200u (50%).
    pub(crate) fn on_ability_cast_legion_commander(&mut self, caster: Entity, ability: Ab) {
        if !self.alive(caster)
            || self.wears_illusion(caster)
            || !self.is_non_illusion_hero(caster)
            || !ability_def(ability).is_some_and(|d| d.procs_magic_stick && !d.toggle)
        {
            return;
        }
        let (Some(cast_pos), Some(cast_team)) = (self.pos(caster), self.team.get(caster).copied())
        else {
            return;
        };
        let bearers: Vec<(Entity, Vec2)> = self
            .entities
            .iter()
            .filter_map(|u| {
                if self.alive(u)
                    && self.team.get(u) == Some(&cast_team)
                    && !self.broken(u)
                    && !self.wears_illusion(u)
                    && self.carried_level(u, Ab::OUTFIGHT_THEM) > 0
                {
                    let pos = self.pos(u)?;
                    let radius = self.lv_int(u, &LEGION_COMMANDER_OUTFIGHT_THEM_V.radius, 0);
                    pos.within(cast_pos, rules::units(radius))
                        .then_some((u, pos))
                } else {
                    None
                }
            })
            .collect();
        for (bearer, origin) in bearers {
            let armor_milli = self
                .lv(bearer, &LEGION_COMMANDER_OUTFIGHT_THEM_V.armor, 0)
                .0;
            let armor_tenths = (armor_milli / 100).clamp(0, i32::from(i16::MAX)) as i16;
            let ally_factor = self.lv_int(bearer, &LEGION_COMMANDER_OUTFIGHT_THEM_V.ally_factor, 0);
            let ally_armor_tenths = ((i32::from(armor_tenths) * ally_factor) / 100)
                .clamp(0, i32::from(i16::MAX)) as i16;
            let radius = self.lv_int(bearer, &LEGION_COMMANDER_OUTFIGHT_THEM_V.radius, 0);
            let dur = self.lv_ticks(bearer, &LEGION_COMMANDER_OUTFIGHT_THEM_V.duration, 0);
            if armor_tenths <= 0 || dur == 0 {
                continue;
            }
            self.apply_ability_stat_mod(
                bearer,
                Mk::StatMod {
                    effect: Ef::OUTFIGHT_THEM_BUFF,
                    dispel: CoreDispel::Basic,
                    stackable: true,
                    delta: StatDelta {
                        armor_tenths,
                        ..StatDelta::ZERO
                    },
                    flags: ModFlags::NONE,
                },
                Some(bearer),
                Ab::OUTFIGHT_THEM,
                Some(dur),
            );
            if ally_armor_tenths > 0 {
                let ally_mod = Mk::StatMod {
                    effect: Ef::OUTFIGHT_THEM_BUFF,
                    dispel: CoreDispel::Basic,
                    stackable: true,
                    delta: StatDelta {
                        armor_tenths: ally_armor_tenths,
                        ..StatDelta::ZERO
                    },
                    flags: ModFlags::NONE,
                };
                for ally in self.allies_in_radius(bearer, origin, radius, false) {
                    if !self.hero.contains(ally) {
                        continue;
                    }
                    self.apply_ability_stat_mod(
                        ally,
                        ally_mod,
                        Some(bearer),
                        Ab::OUTFIGHT_THEM,
                        Some(dur),
                    );
                }
            }
        }
    }

    /// E — Moment of Courage: consumes lifesteal buff on attacker's landed strike (60% against
    /// non-heroes, excluding couriers) and increments the deterministic attack counter on defender.
    pub(crate) fn on_attack_landed_legion_commander(
        &mut self,
        attacker: Entity,
        defender: Entity,
        blow: &Landed,
    ) {
        // 1. Consume Moment of Courage lifesteal buff when the bearer lands an attack.
        let has_moc_buff = self.modifiers.get(attacker).is_some_and(|m| {
            m.active()
                .any(|h| h.kind.effect_id() == Ef::MOMENT_OF_COURAGE_LIFESTEAL)
        });
        if has_moc_buff {
            self.remove_stat_modifiers_where(attacker, RemovalReason::Consumed, |h| {
                h.kind.effect_id() == Ef::MOMENT_OF_COURAGE_LIFESTEAL
            });
            let moc_lvl = self.carried_level(attacker, Ab::MOMENT_OF_COURAGE);
            let is_courier = self.kind.get(defender) == Some(&UnitKind::Courier);
            if moc_lvl > 0 && blow.stolen > 0 && self.alive(attacker) && !is_courier {
                let leech_pct = self.lv_int(
                    attacker,
                    &LEGION_COMMANDER_MOMENT_OF_COURAGE_V.hp_leech_percent,
                    usize::from(moc_lvl - 1),
                );
                let target_pct = if self.is_hero(defender) {
                    100
                } else {
                    rules::LIFESTEAL_CREEP_PCT
                };
                let heal_amt = (i64::from(blow.stolen)
                    * i64::from(leech_pct)
                    * i64::from(target_pct)
                    / 10_000) as i32;
                if heal_amt > 0 {
                    let healed = super::restoration::heal_from(
                        Some(attacker),
                        attacker,
                        Fixed::from_int(heal_amt),
                        None,
                        &self.stats,
                        &mut self.health,
                        &mut self.modifiers,
                    );
                    if healed > Fixed::ZERO {
                        self.tell_healed(
                            (attacker, Inflictor::Ability(Ab::MOMENT_OF_COURAGE)),
                            attacker,
                            healed.to_int(),
                            0,
                        );
                    }
                }
            }
        }

        // 2. Moment of Courage: deterministic attack counter when attacked by an enemy unit.
        let attacker_ignored = self
            .kind
            .get(attacker)
            .is_some_and(|&k| kind_def(k).structure || k == UnitKind::Ward);
        if attacker_ignored
            || !self.alive(defender)
            || self.broken(defender)
            || self.wears_illusion(defender)
            || !self.foes(defender, attacker)
        {
            return;
        }
        let Some((slot_idx, level)) = self.abilities.get(defender).and_then(|b| {
            b.slots
                .iter()
                .enumerate()
                .find(|(_, s)| s.id == Ab::MOMENT_OF_COURAGE && s.level > 0 && s.cooldown == 0)
                .map(|(i, s)| (i, s.level))
        }) else {
            return;
        };
        let lvl = usize::from(level - 1);
        let trigger = self
            .lv_int(
                defender,
                &LEGION_COMMANDER_MOMENT_OF_COURAGE_V.trigger_attacks,
                lvl,
            )
            .max(1) as u16;
        let cur = self
            .modifiers
            .get(defender)
            .and_then(|m| {
                m.active().find_map(|h| match h.kind {
                    Mk::Stacks {
                        effect: Ef::MOMENT_OF_COURAGE,
                        stacks,
                        ..
                    } => Some(stacks),
                    _ => None,
                })
            })
            .unwrap_or(0);
        let next = cur.saturating_add(1);
        if next < trigger {
            self.apply_ability_mod(
                defender,
                Mk::Stacks {
                    effect: Ef::MOMENT_OF_COURAGE,
                    dispel: CoreDispel::No,
                    stacks: next,
                    max_stacks: trigger,
                    per_stack: StatDelta::ZERO,
                },
                Some(defender),
                Ab::MOMENT_OF_COURAGE,
                None,
            );
            return;
        }
        self.remove_modifiers_where(defender, RemovalReason::Consumed, |h| {
            h.kind.effect_id() == Ef::MOMENT_OF_COURAGE
        });
        let cd = self.ability_cooldown(defender, Ab::MOMENT_OF_COURAGE, level);
        if let Some(book) = self.abilities.get_mut(defender)
            && let Some(slot) = book.slots.get_mut(slot_idx)
        {
            slot.cooldown = cd;
        }
        let buff_dur = self.lv_ticks(
            defender,
            &LEGION_COMMANDER_MOMENT_OF_COURAGE_V.buff_duration,
            lvl,
        );
        self.apply_ability_stat_mod(
            defender,
            Mk::StatMod {
                effect: Ef::MOMENT_OF_COURAGE_LIFESTEAL,
                dispel: CoreDispel::Basic,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::NONE,
            },
            Some(defender),
            Ab::MOMENT_OF_COURAGE,
            Some(buff_dur),
        );
        if !self.disarmed(defender)
            && self.in_reach(defender, attacker)
            && self.open_to_attack_from(defender, attacker)
        {
            let sec_pct = self
                .lv_int(
                    defender,
                    &LEGION_COMMANDER_MOMENT_OF_COURAGE_V.secondary_attack_damage,
                    lvl,
                )
                .max(1);
            self.perform_instant_attack(InstantAttackSpec {
                roll_damage: true,
                damage_scale_bp: (sec_pct * 100).clamp(1, i32::from(u16::MAX)) as u16,
                ..InstantAttackSpec::with_procs(defender, attacker)
            });
        }
    }

    /// R — Duel: locks caster and target enemy hero into mutual forced attacks, silence, and mute
    /// (piercing Debuff Immunity). Whoever survives when the other dies gains permanent bonus
    /// attack damage; Scepter triggers Press the Attack on victory, and L25L subtracts 25s from
    /// Duel cooldown.
    pub(crate) fn cast_duel(&mut self, caster: Entity, lvl: usize, target: Target) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, Ab::DUEL, target, None, false) else {
            return false;
        };
        if !self.is_hero(uc.target) || !self.foes(caster, uc.target) {
            return false;
        }
        let dur = self
            .lv_ticks(caster, &LEGION_COMMANDER_DUEL_V.duration, lvl)
            .max(1);
        let reward = self.lv_int(caster, &LEGION_COMMANDER_DUEL_V.reward_damage, lvl);
        let duel_kind = Mk::StatMod {
            effect: Ef::DUEL,
            dispel: CoreDispel::No,
            stackable: false,
            delta: StatDelta::ZERO,
            flags: ModFlags::TAUNTED
                .and(ModFlags::SILENCED)
                .and(ModFlags::MUTED),
        };
        let duel = |opponent: Entity| Modifier {
            cached_radius: Some(reward),
            ..Modifier::new(
                duel_kind,
                Some(opponent),
                Some(Inflictor::Ability(Ab::DUEL)),
                Some(dur),
            )
        };
        // Build 6997: the challenged target's status resistance sets one
        // deadline that both duelists share.
        let mut on_target = duel(caster);
        self.adjust_modifier_duration(uc.target, &mut on_target);
        for (wearer, opponent) in [(caster, uc.target), (uc.target, caster)] {
            self.cancel_action(wearer);
            self.order_cast_off(wearer);
            self.apply_modifier(
                ApplyCtx::fixed(wearer),
                Modifier {
                    ticks_left: on_target.ticks_left,
                    ..duel(opponent)
                },
            );
            self.set_target(wearer, opponent);
            self.ensure_stats(wearer);
        }
        true
    }

    /// A linked death can end a Duel on the main or on any of its dying clones.
    pub(crate) fn on_unit_death_legion_commander(&mut self, fall: &FallenBody) {
        let primary = self.is_primary_hero(fall.root);
        for fallen in fall.bodies() {
            self.resolve_duel_on_death(fallen, primary);
        }
        if primary {
            // Death preparation has already dissolved the linked group and set its clones to zero HP.
            let siblings: Vec<_> = self
                .hero_body_role
                .iter()
                .filter_map(|(body, role)| match *role {
                    HeroBodyRole::MeepoClone { main, .. }
                        if main == fall.root && body != fall.body && !self.alive(body) =>
                    {
                        Some(body)
                    }
                    _ => None,
                })
                .collect();
            for sibling in siblings {
                self.resolve_duel_on_death(sibling, primary);
            }
        }
    }

    fn resolve_duel_on_death(&mut self, fallen: Entity, primary: bool) {
        let duel_info = self.modifiers.get(fallen).and_then(|m| {
            m.active().find_map(|h| {
                if h.kind.effect_id() == Ef::DUEL {
                    Some((h.source?, h.cached_radius.unwrap_or(10).max(0) as u32))
                } else {
                    None
                }
            })
        });
        let Some((opponent, reward)) = duel_info else {
            return;
        };
        self.remove_modifiers_where(fallen, RemovalReason::Consumed, |h| {
            h.kind.effect_id() == Ef::DUEL
        });
        let paired = self.remove_modifiers_where(opponent, RemovalReason::Consumed, |h| {
            h.kind.effect_id() == Ef::DUEL && h.source == Some(fallen)
        });
        if paired == 0 || !self.alive(opponent) {
            return;
        }
        if self.wears_illusion(fallen) || self.wears_illusion(opponent) {
            self.ensure_stats(opponent);
            return;
        }
        if reward > 0 && primary && !self.is_tempest_double(opponent) {
            let prev = self
                .modifiers
                .get(opponent)
                .and_then(|m| {
                    m.active().find_map(|h| match h.kind {
                        Mk::Counter {
                            effect: Ef::DUEL_DAMAGE_BOOST,
                            count,
                        } => Some(count),
                        _ => None,
                    })
                })
                .unwrap_or(0);
            self.apply_ability_mod(
                opponent,
                Mk::Counter {
                    effect: Ef::DUEL_DAMAGE_BOOST,
                    count: prev.saturating_add(reward),
                },
                Some(opponent),
                Ab::DUEL,
                None,
            );
        }
        self.ensure_stats(opponent);
        self.apply_duel_victory_upgrades(opponent);
    }

    fn apply_duel_victory_upgrades(&mut self, opponent: Entity) {
        let duel_lvl = self.carried_level(opponent, Ab::DUEL);
        if duel_lvl > 0 {
            let idx = usize::from(duel_lvl - 1);
            if self.lv_int(
                opponent,
                &LEGION_COMMANDER_DUEL_V.trigger_pta_on_victory,
                idx,
            ) > 0
            {
                let pta_lvl = self.carried_level(opponent, Ab::PRESS_THE_ATTACK);
                if pta_lvl > 0
                    && let Some(pos) = self.pos(opponent)
                {
                    self.apply_press_the_attack_at(
                        opponent,
                        usize::from(pta_lvl - 1),
                        opponent,
                        pos,
                    );
                }
            }
            let refresh_ticks = self.lv_ticks(
                opponent,
                &LEGION_COMMANDER_DUEL_V.duel_refresh_on_victory,
                idx,
            );
            if refresh_ticks > 0
                && let Some(book) = self.abilities.get_mut(opponent)
            {
                for slot in &mut book.slots {
                    if slot.id == Ab::DUEL && slot.cooldown > 0 {
                        slot.cooldown = slot.cooldown.saturating_sub(refresh_ticks);
                    }
                }
            }
        }
    }

    /// Per-tick Duel check: ends Duel early if the two duelists separate beyond 2000u, either
    /// leaves play, or one duelist's Duel modifier expires early (e.g. via Status Resistance).
    pub(crate) fn tick_legion_commander(&mut self) {
        let mut to_end: Vec<Entity> = Vec::new();
        for unit in self.entities.iter() {
            let Some(opponent) = self.modifiers.get(unit).and_then(|m| {
                m.active().find_map(|h| {
                    (h.kind.effect_id() == Ef::DUEL)
                        .then_some(h.source)
                        .flatten()
                })
            }) else {
                continue;
            };
            let valid_pair = self.alive(unit)
                && self.alive(opponent)
                && self.in_duel(opponent)
                && self
                    .pos(unit)
                    .zip(self.pos(opponent))
                    .is_some_and(|(a, b)| a.within(b, rules::units(DUEL_BREAK_DISTANCE)));
            if !valid_pair {
                to_end.push(unit);
                to_end.push(opponent);
            }
        }
        for u in to_end {
            if self.entities.contains(u) {
                self.remove_stat_modifiers_where(u, RemovalReason::Consumed, |h| {
                    h.kind.effect_id() == Ef::DUEL
                });
            }
        }
    }
}
