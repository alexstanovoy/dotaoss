//! Brewmaster (`npc_dota_hero_brewmaster`): Thunder Clap, Cinder Brew, Drunken Brawler, the
//! innate Liquid Courage, and Primal Split with its Earth, Storm and Fire Brewlings.

use bota_core::heroes::brewmaster::data::{
    BREWMASTER_CINDER_BREW_V, BREWMASTER_DRUNKEN_BRAWLER_V, BREWMASTER_LIQUID_COURAGE_V,
    BREWMASTER_PRIMAL_SPLIT_V, BREWMASTER_THUNDER_CLAP_V,
};
use bota_core::{
    BREWLING_KITS, BREWLING_UNITS, Dispel, Lv, ModFlags, ModifierKind, Odds, StatDelta,
    clamp_to_map, isqrt64, rules,
};
use bota_proto::game_limits::MAX_ABILITY_SLOTS;
use bota_proto::{AbilityId, DamageKind, EffectId, Fixed, Inflictor, Target, Vec2};

use crate::engine::Entity;
use crate::game::{
    AbilityBook, AbilityState, BRAWLER_STANCES, BrawlerStance, CinderBarrel, CourageWindow,
    HeroBodyRole, HudSlots, Landed, MAX_BREWMASTER_ENTRIES, Modifier, PendingSplit, PrdKey,
    PrdScope, Radius, RemovalReason, SlotProvenance, SubstitutionGroup, World, level_of,
};

/// Drunken Brawler's Fire stance: the stance that strikes critically.
const FIRE_STANCE: u8 = 2;
const _: () = assert!(
    FIRE_STANCE + 1 == BRAWLER_STANCES,
    "Fire is the last stance"
);

/// Where the Earth, Storm and Fire Brewlings step out, around Brewmaster.
const BREWLING_OFFSETS: [(i32, i32); 3] = [(0, 120), (-110, -60), (110, -60)];

impl World {
    /// Q: magical damage around Brewmaster, slowing movement and attacks.
    pub(crate) fn cast_thunder_clap(&mut self, caster: Entity, level: usize) -> bool {
        let Some(from) = self.pos(caster) else {
            return false;
        };
        let radius = self.lv_int(caster, &BREWMASTER_THUNDER_CLAP_V.radius, level);
        let damage = self.lv_int(caster, &BREWMASTER_THUNDER_CLAP_V.damage, level);
        let slow = ModifierKind::StatMod {
            effect: EffectId::THUNDER_CLAP,
            dispel: Dispel::Basic,
            delta: StatDelta {
                move_speed_pct: -(self.lv_int(
                    caster,
                    &BREWMASTER_THUNDER_CLAP_V.movement_slow,
                    level,
                ) as i16),
                attack_speed: -(self.lv_int(
                    caster,
                    &BREWMASTER_THUNDER_CLAP_V.attack_speed_slow,
                    level,
                ) as i16),
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
            stackable: false,
        };
        let duration = self.lv_ticks(caster, &BREWMASTER_THUNDER_CLAP_V.duration, level);
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);
        let victims = self.enemy_area_targets(caster, from, radius, false);
        for &victim in victims.iter() {
            let ability = AbilityId::THUNDER_CLAP;
            self.push_spell_hit(
                Some(caster),
                ability,
                victim,
                damage,
                DamageKind::Magical,
                amp,
            );
            self.apply_ability_mod(victim, slow, Some(caster), ability, Some(duration));
            self.ensure_stats(victim);
        }
        true
    }

    /// W: throws a barrel that douses an area where it lands.
    pub(crate) fn cast_cinder_brew(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some((from, aim, _)) =
            self.validate_point_cast(caster, AbilityId::CINDER_BREW, target, None)
        else {
            return false;
        };
        if self.brewmaster.barrels.len() >= MAX_BREWMASTER_ENTRIES {
            return false;
        }
        let speed = self
            .lv_int(caster, &BREWMASTER_CINDER_BREW_V.projectile_speed, level)
            .max(1);
        let distance = isqrt64(from.distance_squared(aim)) / i64::from(Fixed::ONE.raw);
        let distance = i32::try_from(distance).unwrap_or(i32::MAX);
        let flight = u32::try_from(distance * rules::TICKS_PER_SECOND as i32 / speed).unwrap_or(0);
        self.brewmaster.barrels.push(CinderBarrel {
            caster,
            from,
            at: aim,
            lands_at: self.tick.saturating_add(flight.max(1)),
            level: u8::try_from(level).unwrap_or(0),
        });
        true
    }

    pub(super) fn land_cinder_barrels(&mut self) {
        let tick = self.tick;
        let (landed, flying): (Vec<CinderBarrel>, _) = std::mem::take(&mut self.brewmaster.barrels)
            .into_iter()
            .partition(|barrel| barrel.lands_at <= tick);
        self.brewmaster.barrels = flying;
        for barrel in landed {
            self.douse(barrel);
        }
    }

    /// The barrel strikes every enemy it rolled over for `barrel_impact_damage` and douses them
    /// and every enemy in its spill.
    fn douse(&mut self, barrel: CinderBarrel) {
        let CinderBarrel {
            caster, from, at, ..
        } = barrel;
        let level = usize::from(barrel.level);
        let radius = self.lv_int(caster, &BREWMASTER_CINDER_BREW_V.radius, level);
        let duration = self.lv_ticks(caster, &BREWMASTER_CINDER_BREW_V.duration, level);
        let doused = ModifierKind::StatMod {
            effect: EffectId::CINDER_BREW,
            dispel: Dispel::Basic,
            delta: StatDelta {
                move_speed_pct: -(self.lv_int(
                    caster,
                    &BREWMASTER_CINDER_BREW_V.movement_slow,
                    level,
                ) as i16),
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
            stackable: false,
        };
        let rolled_over = self.rolled_over_by_cinder_barrel(caster, from, at, level);
        let mut victims = self.enemy_area_targets(caster, at, radius, false);
        for &unit in &rolled_over {
            if !victims.contains(&unit) {
                victims.push(unit);
            }
        }
        let ability = AbilityId::CINDER_BREW;
        for &victim in victims.iter() {
            self.apply_ability_mod(victim, doused, Some(caster), ability, Some(duration));
            self.ensure_stats(victim);
        }
        let impact = self.lv_int(
            caster,
            &BREWMASTER_CINDER_BREW_V.barrel_impact_damage,
            level,
        );
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);
        for victim in rolled_over {
            self.push_spell_hit(
                Some(caster),
                ability,
                victim,
                impact,
                DamageKind::Magical,
                amp,
            );
        }
    }

    /// The enemies in the barrel's lane, `projectile_width` wide, from its throw to its spill.
    /// Read when it lands, where they stand then.
    fn rolled_over_by_cinder_barrel(
        &self,
        caster: Entity,
        from: Vec2,
        at: Vec2,
        level: usize,
    ) -> crate::game::area_scratch::AreaTargets {
        let half_width = self.lv_aoe(caster, &BREWMASTER_CINDER_BREW_V.projectile_width, level) / 2;
        let middle = Vec2 {
            x: Fixed {
                raw: from.x.raw / 2 + at.x.raw / 2,
            },
            y: Fixed {
                raw: from.y.raw / 2 + at.y.raw / 2,
            },
        };
        let half_length = isqrt64(from.distance_squared(at)) / 2 / i64::from(Fixed::ONE.raw);
        let reach = i32::try_from(half_length).unwrap_or(i32::MAX / 2) + half_width;
        let mut lane = self.enemy_area_targets(caster, middle, Radius::Widened(reach), false);
        lane.retain(|&unit| {
            let hull = self.hull.get(unit).map_or(Fixed::ZERO, |h| h.bound);
            let edge = rules::units(half_width) + hull;
            self.pos(unit).is_some_and(|spot| {
                bota_core::segment_distance_squared(spot, from, at) <= edge.squared_raw()
            })
        });
        lane
    }

    /// Lengthens `brewer`'s douse on `unit` by `ticks`, answering what it holds then.
    fn prolong_cinder_brew(&mut self, unit: Entity, brewer: Entity, ticks: u32) -> Option<u32> {
        let douse = self.modifiers.get_mut(unit)?.0.iter_mut().find(|held| {
            held.ticks_left != Some(0)
                && held.kind.effect_id() == EffectId::CINDER_BREW
                && held.source == Some(brewer)
        })?;
        douse.prolong(ticks);
        douse.ticks_left
    }

    /// Spell damage from the brewer's side sets a doused unit alight, once per douse: the douse
    /// lasts `extra_duration` longer, and the burn deals `total_ignite_damage` over all of it.
    /// The barrel's own impact lights nothing.
    fn ignite_cinder_brew(&mut self, blow: &Landed) {
        let barrel = Some(Inflictor::Ability(AbilityId::CINDER_BREW));
        if !blow.spell || blow.removal || blow.amount <= 0 || blow.inflictor == barrel {
            return;
        }
        let Some(brewer) = self.modifiers.get(blow.target).and_then(|held| {
            let doused = held
                .active()
                .find(|held| held.kind.effect_id() == EffectId::CINDER_BREW)?;
            let ignited = held
                .active()
                .any(|held| held.kind.effect_id() == EffectId::CINDER_BREW_IGNITE);
            (!ignited).then_some(doused.source?)
        }) else {
            return;
        };
        let side = |unit| self.team.get(unit).copied();
        if blow
            .source
            .and_then(side)
            .is_none_or(|by| Some(by) != side(brewer))
        {
            return;
        }
        let level = level_of(self, brewer, AbilityId::CINDER_BREW);
        let extra = self.lv_ticks(brewer, &BREWMASTER_CINDER_BREW_V.extra_duration, level);
        let Some(ticks) = self.prolong_cinder_brew(blow.target, brewer, extra) else {
            return;
        };
        let total = self.lv_int(brewer, &BREWMASTER_CINDER_BREW_V.total_ignite_damage, level);
        let seconds = (ticks / rules::TICKS_PER_SECOND).max(1) as i32;
        let burn = ModifierKind::Periodic {
            effect: EffectId::CINDER_BREW_IGNITE,
            dispel: Dispel::Basic,
            interval_ticks: rules::TICKS_PER_SECOND as u16,
            amount: total / seconds,
            kind: DamageKind::Magical,
            is_heal: false,
            lethal: true,
            since: self.tick,
            delta: StatDelta::ZERO,
            flags: ModFlags::NONE,
        };
        self.apply_ability_mod(
            blow.target,
            burn,
            Some(brewer),
            AbilityId::CINDER_BREW,
            Some(ticks),
        );
        self.cinder_brew_fear(brewer, blow.target, level);
    }

    /// The fear talent: the ignited unit runs from the brewer.
    fn cinder_brew_fear(&mut self, brewer: Entity, on: Entity, level: usize) {
        let ticks = self.lv_ticks(brewer, &BREWMASTER_CINDER_BREW_V.fear_duration, level);
        if ticks > 0 {
            let ability = AbilityId::CINDER_BREW;
            self.apply_ability_mod(on, ModifierKind::Feared, Some(brewer), ability, Some(ticks));
            self.ensure_stats(on);
        }
    }

    /// E: steps to the next stance, brewing up when the hangover has passed.
    pub(crate) fn cast_drunken_brawler(&mut self, caster: Entity, _level: usize) -> bool {
        let Some(at) = self.brawler_entry(caster) else {
            return false;
        };
        let stance = &mut self.brewmaster.stances[at].stance;
        *stance = (*stance + 1) % BRAWLER_STANCES;
        self.sync_brawler(caster);
        true
    }

    fn brawler_entry(&mut self, caster: Entity) -> Option<usize> {
        match self
            .brewmaster
            .stances
            .iter()
            .position(|s| s.hero == caster)
        {
            Some(at) => Some(at),
            None if self.brewmaster.stances.len() < MAX_BREWMASTER_ENTRIES => {
                self.brewmaster.stances.push(BrawlerStance {
                    hero: caster,
                    stance: 0,
                    brewed_until: 0,
                    hangover_until: 0,
                });
                Some(self.brewmaster.stances.len() - 1)
            }
            None => None,
        }
    }

    pub(super) fn brew_up_on_cast(&mut self, caster: Entity) {
        let Some(level) = self
            .carried_level(caster, AbilityId::DRUNKEN_BRAWLER)
            .checked_sub(1)
        else {
            return;
        };
        let Some(at) = self.brawler_entry(caster) else {
            return;
        };
        let level = usize::from(level);
        let brew = self.lv_ticks(
            caster,
            &BREWMASTER_DRUNKEN_BRAWLER_V.brewed_up_duration,
            level,
        );
        let extend = self.lv_ticks(
            caster,
            &BREWMASTER_DRUNKEN_BRAWLER_V.brewed_up_duration_extend,
            level,
        );
        let hangover = self.lv_ticks(caster, &BREWMASTER_DRUNKEN_BRAWLER_V.hangover_time, level);
        let tick = self.tick;
        let entry = &mut self.brewmaster.stances[at];
        if tick < entry.brewed_until {
            entry.brewed_until = entry.brewed_until.saturating_add(extend);
        } else if tick >= entry.hangover_until {
            entry.brewed_until = tick.saturating_add(brew);
            entry.hangover_until = entry.brewed_until.saturating_add(hangover);
        }
        self.sync_brawler(caster);
    }

    /// The stance and whether it is brewed up, for a unit holding Drunken Brawler.
    pub(crate) fn brawler_stance(&self, unit: Entity) -> Option<(u8, bool)> {
        if self.carried_level(unit, AbilityId::DRUNKEN_BRAWLER) == 0 {
            return None;
        }
        Some(
            self.brewmaster
                .stances
                .iter()
                .find(|entry| entry.hero == unit)
                .map_or((0, false), |entry| {
                    (entry.stance, self.tick < entry.brewed_until)
                }),
        )
    }

    fn brawler_delta(&self, unit: Entity) -> Option<StatDelta> {
        let (stance, brewed) = self.brawler_stance(unit)?;
        debug_assert!(stance < BRAWLER_STANCES, "a stance past Fire");
        let level = level_of(self, unit, AbilityId::DRUNKEN_BRAWLER);
        let stance_v = &BREWMASTER_DRUNKEN_BRAWLER_V;
        let pct = if brewed {
            self.lv_int(unit, &BREWMASTER_DRUNKEN_BRAWLER_V.brewed_up_bonus, level)
        } else {
            100
        };
        let value = |value: &Lv| (self.lv_int(unit, value, level) * pct / 100) as i16;
        Some(match stance {
            0 => StatDelta {
                magic_resist_pct: value(&stance_v.magic_resist),
                armor_tenths: value(&stance_v.bonus_armor).saturating_mul(10),
                ..StatDelta::ZERO
            },
            1 => StatDelta {
                evasion_pct: value(&stance_v.dodge_chance),
                move_speed_pct: value(&stance_v.bonus_move_speed),
                ..StatDelta::ZERO
            },
            // The Fire stance's crit rolls on attack; its attack speed is a stat.
            FIRE_STANCE => StatDelta {
                attack_speed: value(&stance_v.attack_speed),
                ..StatDelta::ZERO
            },
            _ => StatDelta::ZERO,
        })
    }

    /// Keeps a brawler's stance modifier in step with its stance and Brewed Up.
    fn sync_brawler(&mut self, unit: Entity) {
        let wanted = self.brawler_delta(unit);
        let held = self.modifiers.get(unit).and_then(|held| {
            held.active().find_map(|held| match held.kind {
                ModifierKind::StatMod { effect, delta, .. }
                    if effect == EffectId::DRUNKEN_BRAWLER =>
                {
                    Some(delta)
                }
                _ => None,
            })
        });
        if held == wanted {
            return;
        }
        self.remove_modifiers_where(unit, RemovalReason::Replaced, |held| {
            held.kind.effect_id() == EffectId::DRUNKEN_BRAWLER
        });
        if let Some(delta) = wanted {
            let kind = ModifierKind::StatMod {
                effect: EffectId::DRUNKEN_BRAWLER,
                dispel: Dispel::No,
                delta,
                flags: ModFlags::NONE,
                stackable: false,
            };
            let inflictor = Some(Inflictor::Ability(AbilityId::DRUNKEN_BRAWLER));
            self.apply_modifier(
                super::modifiers::ApplyCtx::fixed(unit),
                Modifier::new(kind, Some(unit), inflictor, None),
            );
        }
        self.ensure_stats(unit);
    }

    pub(super) fn tick_brawlers(&mut self) {
        let brawlers: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&unit| {
                self.carried_level(unit, AbilityId::DRUNKEN_BRAWLER) > 0
                    || self.has_effect(unit, EffectId::DRUNKEN_BRAWLER)
            })
            .collect();
        for unit in brawlers {
            self.sync_brawler(unit);
        }
        let tick = self.tick;
        let held = |entry: &BrawlerStance| entry.stance != 0 || tick < entry.hangover_until;
        self.brewmaster.stances.retain(held);
    }

    /// The Fire stance's critical strike, rolled on the attacker's own pseudo-random streak.
    pub(crate) fn drunken_brawler_crit(&mut self, attacker: Entity, on: Entity) -> Option<i32> {
        let (FIRE_STANCE, brewed) = self.brawler_stance(attacker)? else {
            return None;
        };
        if self.broken(attacker) || !self.foes(attacker, on) {
            return None;
        }
        let level = level_of(self, attacker, AbilityId::DRUNKEN_BRAWLER);
        let boost = if brewed {
            self.lv_int(
                attacker,
                &BREWMASTER_DRUNKEN_BRAWLER_V.brewed_up_bonus,
                level,
            )
        } else {
            100
        };
        let chance =
            self.lv_int(attacker, &BREWMASTER_DRUNKEN_BRAWLER_V.crit_chance, level) * boost / 100;
        let key = PrdKey {
            scope: PrdScope::Entity(attacker),
            origin: Inflictor::Ability(AbilityId::DRUNKEN_BRAWLER),
            purpose: 0,
        };
        let odds = Odds::percent(u8::try_from(chance.clamp(0, 100)).unwrap_or(0));
        self.roll_specialist_prd(key, odds)?.then(|| {
            self.lv_int(
                attacker,
                &BREWMASTER_DRUNKEN_BRAWLER_V.crit_multiplier,
                level,
            )
        })
    }

    /// Innate: heavy damage inside a short window brings status resistance and speed.
    fn count_liquid_courage(&mut self, blow: &Landed) {
        let hero = blow.target;
        if !self.is_positive_hostile_harm(blow)
            || self.carried_level(hero, AbilityId::LIQUID_COURAGE) == 0
        {
            return;
        }
        let window = self.lv_ticks(hero, &BREWMASTER_LIQUID_COURAGE_V.damage_reset_interval, 0);
        let tick = self.tick;
        let at = match self.brewmaster.courage.iter().position(|w| w.hero == hero) {
            Some(at) => at,
            None if self.brewmaster.courage.len() < MAX_BREWMASTER_ENTRIES => {
                self.brewmaster.courage.push(CourageWindow {
                    hero,
                    samples: Default::default(),
                    window_until: tick.saturating_add(window),
                    ready_at: 0,
                });
                self.brewmaster.courage.len() - 1
            }
            None => return,
        };
        let entry = &mut self.brewmaster.courage[at];
        entry.window_until = tick.saturating_add(window);
        entry
            .samples
            .retain(|&(at, _)| tick.saturating_sub(at) <= window);
        if let Some((at, damage)) = entry.samples.back_mut().filter(|sample| sample.0 == tick) {
            debug_assert_eq!(*at, tick);
            *damage = damage.saturating_add(blow.paid_damage());
        } else {
            entry.samples.push_back((tick, blow.paid_damage()));
        }
        let damage = entry
            .samples
            .iter()
            .map(|&(_, amount)| amount)
            .fold(0i32, i32::saturating_add);
        let threshold = self.lv_int(hero, &BREWMASTER_LIQUID_COURAGE_V.damage_threshold, 0);
        if damage >= threshold && tick >= self.brewmaster.courage[at].ready_at {
            self.drink_liquid_courage(hero, at);
        }
    }

    fn drink_liquid_courage(&mut self, hero: Entity, at: usize) {
        let cooldown = self.lv_ticks(hero, &BREWMASTER_LIQUID_COURAGE_V.trigger_cooldown, 0);
        let entry = &mut self.brewmaster.courage[at];
        entry.samples.clear();
        entry.ready_at = self.tick.saturating_add(cooldown);
        let kind = ModifierKind::StatMod {
            effect: EffectId::LIQUID_COURAGE,
            dispel: Dispel::No,
            delta: StatDelta {
                status_resist_pct: self.lv_int(hero, &BREWMASTER_LIQUID_COURAGE_V.status_resist, 0)
                    as i16,
                move_speed_pct: self.lv_int(hero, &BREWMASTER_LIQUID_COURAGE_V.max_speed, 0) as i16,
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
            stackable: false,
        };
        let duration = self.lv_ticks(hero, &BREWMASTER_LIQUID_COURAGE_V.trigger_duration, 0);
        let ability = AbilityId::LIQUID_COURAGE;
        self.apply_ability_mod(hero, kind, Some(hero), ability, Some(duration));
        self.ensure_stats(hero);
    }

    pub(crate) fn on_damage_brewmaster(&mut self, felt: &[Landed]) {
        for blow in felt {
            self.ignite_cinder_brew(blow);
            self.count_liquid_courage(blow);
        }
    }

    /// R: Brewmaster leaves the world after the split delay, and his Brewlings take his place.
    pub(crate) fn cast_primal_split(&mut self, caster: Entity, level: usize) -> bool {
        if self.brewmaster.splits.len() >= MAX_BREWMASTER_ENTRIES
            || self
                .brewmaster
                .splits
                .iter()
                .any(|split| split.hero == caster)
            || self.specialist_substituted(caster)
        {
            return false;
        }
        let delay = self.lv_ticks(caster, &BREWMASTER_PRIMAL_SPLIT_V.split_duration, level);
        self.brewmaster.splits.push(PendingSplit {
            hero: caster,
            at_tick: self.tick.saturating_add(delay.max(1)),
            level: u8::try_from(level).unwrap_or(0),
        });
        true
    }

    pub(super) fn tick_pending_splits(&mut self) {
        let tick = self.tick;
        let (due, waiting): (Vec<PendingSplit>, _) = std::mem::take(&mut self.brewmaster.splits)
            .into_iter()
            .partition(|split| split.at_tick <= tick);
        self.brewmaster.splits = waiting;
        for split in due {
            if self.alive(split.hero) && !self.specialist_substituted(split.hero) {
                self.split_into_brewlings(split.hero, usize::from(split.level));
            }
        }
    }

    fn split_into_brewlings(&mut self, hero: Entity, level: usize) {
        let Some(from) = self.pos(hero) else {
            return;
        };
        let bonus = if self.has_scepter(hero) {
            self.lv_int(hero, &BREWMASTER_PRIMAL_SPLIT_V.scepter_bonus_levels, level)
        } else {
            0
        };
        let rank = (level + usize::try_from(bonus).unwrap_or(0)).min(3);
        let brewlings: Vec<Entity> = (0..BREWLING_UNITS.len())
            .filter_map(|priority| {
                let (x, y) = BREWLING_OFFSETS[priority];
                let at = clamp_to_map(from + Vec2::from_ints(x, y));
                self.spawn_brewling(hero, priority, rank, at)
            })
            .collect();
        let duration = self.lv_ticks(hero, &BREWMASTER_PRIMAL_SPLIT_V.duration, rank);
        let group = SubstitutionGroup {
            original: hero,
            alternatives: brewlings.clone(),
            priority_order: brewlings.clone(),
            expires_at: self.tick.saturating_add(duration.max(1)),
        };
        if brewlings.len() != BREWLING_UNITS.len() || !self.substitute_entity(group) {
            for brewling in brewlings {
                self.despawn(brewling);
            }
        }
    }

    fn spawn_brewling(
        &mut self,
        hero: Entity,
        priority: usize,
        rank: usize,
        at: Vec2,
    ) -> Option<Entity> {
        let def = &BREWLING_UNITS[priority][rank];
        let ability = AbilityId::PRIMAL_SPLIT;
        let unit = self.spawn_timed_summon(hero, ability, def, at, 0, None, BREWLING_UNITS.len());
        let role = HeroBodyRole::PrimalSplitSpirit {
            main: hero,
            priority: u8::try_from(priority).ok()?,
            carries_auras: priority == 0,
        };
        if !self.set_hero_body_role(unit, role) {
            self.despawn(unit);
            return None;
        }
        let level = level_of(self, hero, ability);
        let hp = self.lv_int(hero, &BREWMASTER_PRIMAL_SPLIT_V.bonus_brewling_hp, level);
        let damage = self.lv_int(hero, &BREWMASTER_PRIMAL_SPLIT_V.bonus_damage, level);
        let bonus = self.stat_bonus.get_or_insert_with(unit, Default::default);
        bonus.max_hp = bonus.max_hp.saturating_add(hp);
        bonus.damage = bonus.damage.saturating_add(damage);
        self.give_brewling_kit(unit, priority, rank);
        self.ensure_stats(unit);
        self.fill_pools(unit);
        Some(unit)
    }

    /// The Brewling's three spells at its rank in HUD slots zero to two, and Cancel at five.
    fn give_brewling_kit(&mut self, unit: Entity, priority: usize, rank: usize) {
        let mut book = AbilityBook::default();
        let level = u8::try_from(rank + 1).unwrap_or(1);
        let kit = BREWLING_KITS[priority].into_iter().map(|id| (id, level));
        for (id, level) in kit.chain([(AbilityId::PRIMAL_SPLIT_CANCEL, 1)]) {
            let held = AbilityState {
                id,
                level,
                cooldown: 0,
                auto_cast: false,
            };
            book.push_entry(held, SlotProvenance::NativeFixed);
        }
        let mut hud: HudSlots = [None; MAX_ABILITY_SLOTS];
        hud[..3].copy_from_slice(&[Some(0), Some(1), Some(2)]);
        hud[5] = Some(3);
        book.set_hud_slots(hud);
        self.abilities.insert(unit, book);
        self.give_brewling_passives(unit, priority);
    }
}
