use dotaoss_core::heroes::legion_commander::data::{
    LEGION_COMMANDER_DUEL_V, LEGION_COMMANDER_MOMENT_OF_COURAGE_V,
    LEGION_COMMANDER_OUTFIGHT_THEM_V, LEGION_COMMANDER_OVERWHELMING_ODDS_V,
    LEGION_COMMANDER_PRESS_THE_ATTACK_V,
};
use dotaoss_core::{
    BarrierKind, Damage, Dispel as CoreDispel, Laying, ModFlags, ModifierKind as Mk, StatDelta,
    ability_def, kind_def, rules,
};
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, Inflictor, Target, UnitKind, Vec2};
use dotaoss_sim::engine::Entity;
use dotaoss_sim::game::carriers::Carrier;
use dotaoss_sim::game::systems::legion_commander::DUEL_BREAK_DISTANCE;
use dotaoss_sim::game::systems::modifiers::ApplyCtx;
use dotaoss_sim::game::{
    CastCx, CastResult, Dispel, DispelPower, FallenBody, HeroBodyRole, InstantAttackSpec, Landed,
    Modifier, RemovalReason, WENT_OFF, World,
};

#[dotaoss_derive::kit(LegionCommanderKit)]
impl World {
    /// Q — Overwhelming Odds: deals AoE Magical damage around the caster scaling with nearby
    /// enemy real heroes and non-hero units (including illusions), briefly slows non-debuff-immune
    /// enemies, and grants bonus attack speed (plus an All-damage barrier from post-MR hero damage
    /// with Aghanim's Shard). Castable during Duel.
    pub fn cast_overwhelming_odds(&mut self, cast: CastCx) -> CastResult {
        let (caster, lvl) = (cast.caster, cast.level);
        let origin = self.pos(caster).filter(|_| self.alive(caster))?;
        let radius = self.lv_int(caster, &LEGION_COMMANDER_OVERWHELMING_ODDS_V.radius, lvl);
        let enemies =
            self.enemy_area_targets(caster, origin, dotaoss_sim::game::Radius::aoe(radius), true);
        let total_dmg = self.overwhelming_odds_damage(caster, lvl, &enemies);
        self.hit_overwhelming_odds(caster, lvl, total_dmg, &enemies);
        self.grant_overwhelming_odds_haste(caster, lvl);
        WENT_OFF
    }

    fn overwhelming_odds_damage(&self, caster: Entity, lvl: usize, enemies: &[Entity]) -> i32 {
        let mut hero_count = 0i32;
        let mut unit_count = 0i32;
        for &e in enemies {
            if self.is_non_illusion_hero(e) && !self.is_spirit_bear(e) {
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
    ) {
        let slow_ticks = self.lv_ticks(
            caster,
            &LEGION_COMMANDER_OVERWHELMING_ODDS_V.slow_duration,
            lvl,
        );
        let slow = self.laid_stat(Ef::OVERWHELMING_ODDS_SLOW, caster, lvl);
        let slow_mod = Mk::stat_mod(Ef::OVERWHELMING_ODDS_SLOW, slow.delta, ModFlags::NONE);
        for &victim in enemies {
            self.magic_hit(caster, Ab::OVERWHELMING_ODDS, victim, total_dmg);
            if slow_ticks > 0 && slow.delta.move_speed_bp < 0 {
                self.lay_stat_mod(victim, slow_mod, caster, Ab::OVERWHELMING_ODDS, slow_ticks);
            }
        }
    }

    fn grant_overwhelming_odds_haste(&mut self, caster: Entity, lvl: usize) {
        let haste = self.laid_stat(Ef::OVERWHELMING_ODDS, caster, lvl);
        let dur = self.lv_ticks(caster, &LEGION_COMMANDER_OVERWHELMING_ODDS_V.duration, lvl);
        if haste.delta.attack_speed > 0 && dur > 0 {
            self.lay_stat_mod(
                caster,
                Mk::stat_mod(Ef::OVERWHELMING_ODDS, haste.delta, ModFlags::NONE),
                caster,
                Ab::OVERWHELMING_ODDS,
                dur,
            );
        }
    }

    /// Grants Overwhelming Odds Shard barrier from post-mitigation damage past barriers
    /// (including full lethal damage on a killing blow, matching live Dota 7.42a).
    #[inline(never)]
    pub fn on_damage_legion_commander(&mut self, felt: &[Landed]) {
        let mut totals: Vec<(Entity, Fixed)> = Vec::new();
        for hit in felt {
            let Some(caster) = hit.source else { continue };
            if hit.inflictor != Some(Inflictor::Ability(Ab::OVERWHELMING_ODDS))
                || hit.removal
                || hit.reflected
                || hit.mitigated <= Damage::ZERO
            {
                continue;
            }
            let lvl = self.carried_level(caster, Ab::OVERWHELMING_ODDS);
            if lvl == 0 {
                continue;
            }
            let count_non_hero = self.lv_int(
                caster,
                &LEGION_COMMANDER_OVERWHELMING_ODDS_V.shield_counts_non_hero_damage,
                usize::from(lvl - 1),
            ) > 0;
            if !count_non_hero && !self.is_real_hero(hit.target) {
                continue;
            }
            let dealt = hit.mitigated.health();
            if let Some((_, sum)) = totals.iter_mut().find(|(c, _)| *c == caster) {
                *sum += dealt;
            } else {
                totals.push((caster, dealt));
            }
        }
        for (caster, dealt) in totals {
            self.grant_overwhelming_odds_barrier(caster, dealt);
        }
    }

    fn grant_overwhelming_odds_barrier(&mut self, caster: Entity, dealt: Fixed) {
        if !self.alive(caster) {
            return;
        }
        let lvl = self.carried_level(caster, Ab::OVERWHELMING_ODDS);
        if lvl == 0 {
            return;
        }
        let idx = usize::from(lvl - 1);
        let shield_pct = self.lv_int(
            caster,
            &LEGION_COMMANDER_OVERWHELMING_ODDS_V.shield_per_damage_pct,
            idx,
        );
        let shield_dur = self.lv_ticks(
            caster,
            &LEGION_COMMANDER_OVERWHELMING_ODDS_V.shield_duration,
            idx,
        );
        let barrier = dealt.mul_ratio(shield_pct, 100).to_int();
        if shield_pct > 0 && shield_dur > 0 && barrier > 0 {
            self.lay_stat_mod(
                caster,
                Mk::Barrier {
                    effect: Ef::OVERWHELMING_ODDS_SHIELD,
                    dispel: CoreDispel::Basic,
                    kind: BarrierKind::All,
                    remaining: barrier,
                },
                caster,
                Ab::OVERWHELMING_ODDS,
                shield_dur,
            );
        }
    }

    /// W — Press the Attack: applies a Strong Dispel, HP regen, and movement speed to a friendly
    /// unit (or all allies within 500 AoE plus the caster with Aghanim's Scepter).
    pub fn cast_press_the_attack(&mut self, cast: CastCx) -> CastResult {
        let (caster, lvl, target) = (cast.caster, cast.level, cast.target);
        if matches!(target, Target::Pos(_)) && self.has_scepter(caster) {
            let (_, point, _) = self.point_aimed(cast)?;
            self.apply_press_the_attack_at(caster, lvl, caster, point);
            return WENT_OFF;
        }
        let uc = self.unit_aimed(cast)?;
        if self.team.get(uc.target) != self.team.get(caster) {
            return None;
        }
        self.apply_press_the_attack_at(caster, lvl, uc.target, uc.to);
        WENT_OFF
    }

    fn apply_press_the_attack_at(&mut self, caster: Entity, lvl: usize, primary: Entity, at: Vec2) {
        let radius = self.lv_int(caster, &LEGION_COMMANDER_PRESS_THE_ATTACK_V.radius, lvl);
        let mut allies = if radius > 0 {
            self.allies_and_couriers_in_radius(caster, at, radius, true)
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
        let immunity_dur = self.lv_ticks(
            caster,
            &LEGION_COMMANDER_PRESS_THE_ATTACK_V.immunity_duration,
            lvl,
        );
        let buff = Mk::stat_mod_stackable(
            Ef::PRESS_THE_ATTACK,
            self.laid_stat(Ef::PRESS_THE_ATTACK, caster, lvl).delta,
            ModFlags::NONE,
        );
        let immunity_mod = (immunity_dur > 0).then_some(Mk::stat_mod(
            Ef::PRESS_THE_ATTACK_IMMUNITY,
            self.laid_stat(Ef::PRESS_THE_ATTACK_IMMUNITY, caster, lvl)
                .delta,
            ModFlags::DEBUFF_IMMUNE,
        ));
        for ally in allies {
            self.dispel(ally, Dispel::Debuffs, DispelPower::Strong);
            self.lay_mod(ally, buff, caster, Ab::PRESS_THE_ATTACK, dur);
            if let Some(imm) = immunity_mod {
                self.lay_mod(ally, imm, caster, Ab::PRESS_THE_ATTACK, immunity_dur);
            }
            self.ensure_stats(ally);
        }
    }

    /// Innate Outfight Them!: whenever a unit carrying `OUTFIGHT_THEM` or an allied real hero
    /// within 1200u casts a non-toggle Magic-Stick-proccing ability, grants an independently
    /// stacking 6s armor buff to the casting hero only (100% for the bearer, 50% for allies).
    pub fn on_ability_cast_legion_commander(&mut self, caster: Entity, ability: Ab) {
        if !self.alive(caster)
            || self.wears_illusion(caster)
            || !self.is_non_illusion_hero(caster)
            || !ability_def(ability).is_some_and(|d| d.procs_magic_stick && !d.toggle())
        {
            return;
        }
        let (Some(cast_pos), Some(cast_team)) = (self.pos(caster), self.team.get(caster).copied())
        else {
            return;
        };
        let bearers: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&u| {
                self.alive(u)
                    && self.team.get(u) == Some(&cast_team)
                    && self.passive_active(u, Ab::OUTFIGHT_THEM)
                    && !self.wears_illusion(u)
                    && self.carried_level(u, Ab::OUTFIGHT_THEM) > 0
                    && self.pos(u).is_some_and(|pos| {
                        let radius = self.lv_int(u, &LEGION_COMMANDER_OUTFIGHT_THEM_V.radius, 0);
                        pos.within(cast_pos, rules::units(radius))
                    })
            })
            .collect();
        for bearer in bearers {
            let armor = {
                let values = self.caster_values(bearer);
                let laying = Laying::new(0, &values).with_on_caster(caster == bearer);
                Self::effect_stat(Ef::OUTFIGHT_THEM_BUFF, &laying)
            };
            let dur = self.lv_ticks(bearer, &LEGION_COMMANDER_OUTFIGHT_THEM_V.duration, 0);
            if armor.delta.armor_tenths <= 0 || dur == 0 {
                continue;
            }
            self.lay_stat_mod(
                caster,
                Mk::stat_mod_stackable(Ef::OUTFIGHT_THEM_BUFF, armor.delta, ModFlags::NONE),
                bearer,
                Ab::OUTFIGHT_THEM,
                dur,
            );
        }
    }

    /// E — Moment of Courage: consumes lifesteal buff on attacker's landed strike (60% against
    /// non-heroes, excluding couriers) and increments the deterministic attack counter on defender.
    pub fn on_attack_landed_legion_commander(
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
        if !has_moc_buff {
            return;
        }
        self.remove_stat_effect(
            attacker,
            RemovalReason::Consumed,
            Ef::MOMENT_OF_COURAGE_LIFESTEAL,
        );
        let moc_lvl = self.carried_level(attacker, Ab::MOMENT_OF_COURAGE);
        let is_courier = self.kind.get(defender) == Some(&UnitKind::Courier);
        if moc_lvl == 0
            || blow.stolen_damage <= dotaoss_core::Damage::ZERO
            || !self.alive(attacker)
            || is_courier
        {
            return;
        }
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
        let heal_amt = blow
            .stolen_damage
            .ratio(i64::from(leech_pct) * i64::from(target_pct), 10_000)
            .health();
        if heal_amt > Fixed::ZERO {
            let healed = dotaoss_sim::game::systems::restoration::lifesteal(
                attacker,
                heal_amt,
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

    fn set_moment_of_courage_counter(&mut self, unit: Entity, remaining: u16, trigger: u16) {
        self.apply_ability_mod(
            unit,
            Mk::stacks_mod(
                Ef::MOMENT_OF_COURAGE,
                CoreDispel::No,
                remaining,
                trigger,
                StatDelta::ZERO,
            ),
            Some(unit),
            Ab::MOMENT_OF_COURAGE,
            None,
        );
    }

    /// E — Moment of Courage: counts down from `trigger_attacks` as swings on LC begin, and
    /// fires a credited counterattack with lifesteal when the count reaches zero.
    pub fn on_attack_start_legion_commander(&mut self, attacker: Entity, defender: Entity) {
        let attacker_ignored = self
            .kind
            .get(attacker)
            .is_some_and(|&k| kind_def(k).structure || k == UnitKind::Ward)
            || self
                .stats
                .get(attacker)
                .is_some_and(|s| s.blind == dotaoss_core::Odds::ALWAYS);
        let lc_attacking = self.in_duel(defender)
            || matches!(
                self.action.get(defender).map(|a| a.state),
                Some(dotaoss_sim::game::ActionState::Attack { .. })
            )
            || self
                .target_of(defender)
                .is_some_and(|t| self.alive(t) && self.in_reach(defender, t));
        if attacker_ignored
            || !lc_attacking
            || !self.alive(defender)
            || !self.passive_active(defender, Ab::MOMENT_OF_COURAGE)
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
        let cur = self.stacks_of(defender, Ef::MOMENT_OF_COURAGE);
        let remaining = if cur == 0 { trigger } else { cur.min(trigger) };
        if remaining > 1 {
            self.set_moment_of_courage_counter(defender, remaining - 1, trigger);
            return;
        }
        self.trigger_moment_of_courage(defender, attacker, slot_idx, level, trigger);
    }

    fn trigger_moment_of_courage(
        &mut self,
        defender: Entity,
        attacker: Entity,
        slot_idx: usize,
        level: u8,
        trigger: u16,
    ) {
        let lvl = usize::from(level - 1);
        self.set_moment_of_courage_counter(defender, trigger, trigger);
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
        self.lay_stat_mod(
            defender,
            Mk::state(Ef::MOMENT_OF_COURAGE_LIFESTEAL, ModFlags::NONE),
            defender,
            Ab::MOMENT_OF_COURAGE,
            buff_dur,
        );
        let quarry = self
            .duel_opponent(defender)
            .or_else(|| self.target_of(defender))
            .unwrap_or(attacker);
        if !self.disarmed(defender)
            && !self.held(defender)
            && self.in_reach(defender, quarry)
            && self.open_to_attack_from(defender, quarry)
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
                ..InstantAttackSpec::with_procs(
                    defender,
                    quarry,
                    dotaoss_core::Credit::Ability(Ab::MOMENT_OF_COURAGE),
                )
            });
        }
    }

    /// R — Duel: locks caster and target enemy hero into mutual forced attacks, silence, and mute
    /// (piercing Debuff Immunity). Whoever survives when the other dies gains permanent bonus
    /// attack damage; Scepter triggers Press the Attack on victory, and L25L subtracts 25s from
    /// Duel cooldown.
    pub fn cast_duel(&mut self, cast: CastCx) -> CastResult {
        let (caster, lvl) = (cast.caster, cast.level);
        let uc = self.unit_aimed(cast)?;
        if !self.is_hero(uc.target) || !self.foes(caster, uc.target) {
            return None;
        }
        let dur = self
            .lv_ticks(caster, &LEGION_COMMANDER_DUEL_V.duration, lvl)
            .max(1);
        let reward = self.lv_int(caster, &LEGION_COMMANDER_DUEL_V.reward_damage, lvl);
        let caster_flags = ModFlags::MUTED.and(ModFlags::PHASED);
        let target_flags = caster_flags.and(ModFlags::TAUNTED).and(ModFlags::SILENCED);
        let duel = |opponent: Entity, flags: ModFlags| {
            Modifier::from_delta(
                Mk::state(Ef::DUEL, flags),
                Some(opponent),
                Some(Inflictor::Ability(Ab::DUEL)),
                Some(dur),
            )
            .with_cached_radius(Some(reward))
        };
        // Build 6997: the challenged target's status resistance sets one
        // deadline that both duelists share.
        let mut on_target = duel(caster, target_flags);
        self.adjust_modifier_duration(uc.target, &mut on_target.modifier);
        for (wearer, opponent, flags) in [
            (caster, uc.target, caster_flags),
            (uc.target, caster, target_flags),
        ] {
            self.cancel_action(wearer);
            self.order_cast_off(wearer);
            let mut modifier = duel(opponent, flags);
            modifier.modifier.ticks_left = on_target.modifier.ticks_left;
            modifier.modifier.ticks_total = on_target.modifier.ticks_total;
            self.apply_modifier(ApplyCtx::fixed(wearer), modifier);
            if let Some(last_seen) = self.pos(opponent) {
                self.set_order(
                    wearer,
                    dotaoss_sim::game::UnitOrder::Attack {
                        target: opponent,
                        last_seen,
                    },
                );
            }
            self.set_target(wearer, opponent);
            self.ensure_stats(wearer);
        }
        WENT_OFF
    }

    /// A linked death can end a Duel on the main or on any of its dying clones.
    #[inline(never)]
    pub fn on_unit_death_legion_commander(&mut self, fall: &FallenBody) {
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
                    Some((
                        h.source?,
                        self.modifiers.cached_radius(h).unwrap_or(10).max(0) as u32,
                    ))
                } else {
                    None
                }
            })
        });
        let Some((opponent, reward)) = duel_info else {
            return;
        };
        self.remove_effect(fallen, RemovalReason::Consumed, Ef::DUEL);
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

    /// Per-tick Duel check and Moment of Courage countdown icon sync.
    #[inline(never)]
    pub fn tick_legion_commander(&mut self) {
        self.sync_moment_of_courage_counters();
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
                self.remove_stat_effect(u, RemovalReason::Consumed, Ef::DUEL);
            }
        }
    }

    fn sync_moment_of_courage_counters(&mut self) {
        let carriers = self.snapshot_carrier(Carrier::Ability(Ab::MOMENT_OF_COURAGE), false);
        for &u in &carriers {
            if !self.alive(u) || self.wears_illusion(u) {
                continue;
            }
            let level = self.carried_level(u, Ab::MOMENT_OF_COURAGE);
            if level == 0 {
                continue;
            }
            let trigger = self
                .lv_int(
                    u,
                    &LEGION_COMMANDER_MOMENT_OF_COURAGE_V.trigger_attacks,
                    usize::from(level - 1),
                )
                .max(1) as u16;
            let cur = self.stacks_of(u, Ef::MOMENT_OF_COURAGE);
            if cur == 0 || cur > trigger {
                self.set_moment_of_courage_counter(u, trigger, trigger);
            }
        }
        self.recycle_entity_snapshot(carriers);
    }
}
