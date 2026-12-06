//! Brewmaster (`npc_dota_hero_brewmaster`): Thunder Clap, Cinder Brew, Drunken Brawler, the
//! innate Liquid Courage, and Primal Split with its Earth, Storm and Fire Brewlings.

use bota_core::heroes::brewmaster::data::{
    BREWMASTER_CINDER_BREW_V, BREWMASTER_DRUNKEN_BRAWLER_V, BREWMASTER_LIQUID_COURAGE_V,
    BREWMASTER_PRIMAL_SPLIT_V, BREWMASTER_THUNDER_CLAP_V,
};
use bota_core::{
    BREWLING_KITS, BREWLING_UNITS, Lv, ModFlags, ModifierKind, Odds, StatDelta, clamp_to_map,
    move_towards, rules, segment_distance_squared,
};
use bota_proto::game_limits::MAX_ABILITY_SLOTS;
use bota_proto::{AbilityId, DamageKind, EffectId, Fixed, Inflictor, Target, Vec2};

use crate::engine::Entity;
use crate::game::{
    AbilityBook, AbilityState, BRAWLER_STANCES, BrawlerStance, CinderBarrel, CourageWindow,
    HeroBodyRole, HudSlots, Landed, MAX_BREWMASTER_ENTRIES, MAX_WAVE_STRUCK, Modifier,
    PendingSplit, PrdKey, PrdScope, Radius, RemovalReason, SlotProvenance, SubstitutionGroup,
    TrackingProjectile, World, level_of,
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
        let victims =
            self.enemy_area_targets(caster, from, crate::game::Radius::aoe(radius), false);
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

    /// W: rolls a barrel that damages and drenches along its path before spilling.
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
        self.brewmaster.barrels.push(CinderBarrel {
            caster,
            position: from,
            at: aim,
            level: u8::try_from(level).unwrap_or(0),
            doused: Vec::new(),
            struck: Vec::new(),
        });
        true
    }

    pub(super) fn roll_cinder_barrels(&mut self) {
        let mut barrels = std::mem::take(&mut self.brewmaster.barrels);
        barrels.retain_mut(|barrel| self.roll_cinder_barrel(barrel));
        self.brewmaster.barrels = barrels;
    }

    fn roll_cinder_barrel(&mut self, barrel: &mut CinderBarrel) -> bool {
        let caster = barrel.caster;
        let level = usize::from(barrel.level);
        let data = &BREWMASTER_CINDER_BREW_V;
        let speed = self.lv_int(caster, &data.projectile_speed, level).max(1);
        let step = Fixed::from_ratio(speed, rules::TICKS_PER_SECOND as i32);
        let next = move_towards(barrel.position, barrel.at, step);
        let spilled = next == barrel.at;
        let drench = self.lv_aoe(caster, &data.projectile_width, level);
        let collision = self.lv_aoe(caster, &data.barrel_width, level);
        let spill = if spilled {
            self.lv_aoe(caster, &data.radius, level)
        } else {
            0
        };
        let reach = drench.max(collision).max(spill) + step.to_int() + 1;
        let victims = self.enemy_area_targets(caster, next, Radius::Widened(reach), false);
        for &victim in &victims {
            let hull = self.hull.get(victim).map_or(Fixed::ZERO, |h| h.bound);
            let Some(spot) = self.pos(victim) else {
                continue;
            };
            let distance = segment_distance_squared(spot, barrel.position, next);
            let reaches = |radius| distance <= (rules::units(radius) + hull).squared_raw();
            let spilled_on = spilled && spot.within(next, rules::units(spill) + hull);
            if (reaches(drench) || spilled_on)
                && barrel.doused.len() < MAX_WAVE_STRUCK
                && !barrel.doused.contains(&victim)
            {
                barrel.doused.push(victim);
                self.douse_with_cinder_brew(caster, victim, level);
            }
            if reaches(collision)
                && barrel.struck.len() < MAX_WAVE_STRUCK
                && !barrel.struck.contains(&victim)
            {
                barrel.struck.push(victim);
                let damage = self.lv_int(caster, &data.barrel_impact_damage, level);
                let kind = DamageKind::Physical;
                let amp = self.outgoing_spell_amp_bp(Some(caster), kind);
                self.push_spell_hit(
                    Some(caster),
                    AbilityId::CINDER_BREW,
                    victim,
                    damage,
                    kind,
                    amp,
                );
            }
        }
        barrel.position = next;
        !spilled
    }

    fn douse_with_cinder_brew(&mut self, caster: Entity, victim: Entity, level: usize) {
        let data = &BREWMASTER_CINDER_BREW_V;
        let duration = self.lv_ticks(caster, &data.duration, level);
        let doused = ModifierKind::StatMod {
            effect: EffectId::CINDER_BREW,
            delta: StatDelta {
                move_speed_pct: -self
                    .lv_int(caster, &data.movement_slow, level)
                    .clamp(0, 100) as i16,
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
            stackable: false,
        };
        self.apply_ability_mod(
            victim,
            doused,
            Some(caster),
            AbilityId::CINDER_BREW,
            Some(duration),
        );
        self.ensure_stats(victim);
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

    /// Magical or pure damage from the brewer's team ignites the douse, extending its clock.
    fn ignite_cinder_brew(&mut self, blow: &Landed) {
        if !matches!(blow.kind, DamageKind::Magical | DamageKind::Pure)
            || blow.removal
            || blow.amount <= 0
        {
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
        let burn = ModifierKind::Periodic {
            effect: EffectId::CINDER_BREW_IGNITE,
            interval_ticks: 8,
            amount: total,
            kind: DamageKind::Magical,
            is_heal: false,
            lethal: true,
            since: self.tick,
            delta: bota_core::PeriodicStats::ZERO,
            flags: ModFlags::NONE,
        };
        self.apply_modifier(
            super::modifiers::ApplyCtx::fixed(blow.target),
            Modifier::new(
                burn,
                Some(brewer),
                Some(Inflictor::Ability(AbilityId::CINDER_BREW)),
                Some(ticks),
            ),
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
            entry.hangover_until = entry.brewed_until.saturating_add(hangover);
        } else if tick >= entry.hangover_until {
            entry.brewed_until = tick.saturating_add(brew);
            entry.hangover_until = entry.brewed_until.saturating_add(hangover);
        }
        self.sync_brawler(caster);
    }

    fn brawler_owner(&self, unit: Entity) -> Entity {
        match self.hero_body_role.get(unit).copied() {
            Some(HeroBodyRole::PrimalSplitSpirit { main, .. }) => main,
            _ => unit,
        }
    }

    /// The stance and whether it is brewed up, for a unit holding Drunken Brawler.
    pub(crate) fn brawler_stance(&self, unit: Entity) -> Option<(u8, bool)> {
        let owner = self.brawler_owner(unit);
        if self.carried_level(owner, AbilityId::DRUNKEN_BRAWLER) == 0 {
            return None;
        }
        let entry = self
            .brewmaster
            .stances
            .iter()
            .find(|entry| entry.hero == owner);
        match self.hero_body_role.get(unit).copied() {
            Some(HeroBodyRole::PrimalSplitSpirit { priority, .. }) => {
                Some((priority, self.has_scepter(owner)))
            }
            _ => Some(entry.map_or((0, false), |entry| {
                (entry.stance, self.tick < entry.brewed_until)
            })),
        }
    }

    fn brawler_boost_pct(&self, unit: Entity, level: usize, brewed: bool) -> i32 {
        if brewed {
            100 + self.lv_int(unit, &BREWMASTER_DRUNKEN_BRAWLER_V.brewed_up_bonus, level)
        } else {
            100
        }
    }

    fn brawler_delta(&self, unit: Entity) -> Option<StatDelta> {
        let (stance, brewed) = self.brawler_stance(unit)?;
        debug_assert!(stance < BRAWLER_STANCES, "a stance past Fire");
        let unit = self.brawler_owner(unit);
        let level = level_of(self, unit, AbilityId::DRUNKEN_BRAWLER);
        let stance_v = &BREWMASTER_DRUNKEN_BRAWLER_V;
        let pct = self.brawler_boost_pct(unit, level, brewed);
        let value = |value: &Lv| (self.lv_int(unit, value, level) * pct / 100) as i16;
        let armor_tenths = (i64::from(self.lv(unit, &stance_v.bonus_armor, level).0)
            * i64::from(pct)
            / 10_000) as i16;
        Some(match stance {
            0 => StatDelta {
                magic_resist_pct: value(&stance_v.magic_resist),
                armor_tenths,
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
            let kind = ModifierKind::stat_mod(EffectId::DRUNKEN_BRAWLER, delta, ModFlags::NONE);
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
                self.brawler_stance(unit).is_some()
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
        let owner = self.brawler_owner(attacker);
        let level = level_of(self, owner, AbilityId::DRUNKEN_BRAWLER);
        let boost = self.brawler_boost_pct(owner, level, brewed);
        let chance =
            self.lv_int(owner, &BREWMASTER_DRUNKEN_BRAWLER_V.crit_chance, level) * boost / 100;
        let key = PrdKey {
            scope: PrdScope::Entity(attacker),
            origin: Inflictor::Ability(AbilityId::DRUNKEN_BRAWLER),
            purpose: 0,
        };
        let odds = Odds::percent(u8::try_from(chance.clamp(0, 100)).unwrap_or(0));
        self.roll_specialist_prd(key, Some(on), odds)?
            .then(|| self.lv_int(owner, &BREWMASTER_DRUNKEN_BRAWLER_V.crit_multiplier, level))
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
            *damage += blow.health_lost;
        } else {
            entry.samples.push_back((tick, blow.health_lost));
        }
        let damage = entry
            .samples
            .iter()
            .map(|&(_, amount)| amount)
            .fold(Fixed::ZERO, std::ops::Add::add);
        let threshold = self.lv_int(hero, &BREWMASTER_LIQUID_COURAGE_V.damage_threshold, 0);
        if damage >= Fixed::from_int(threshold) && tick >= self.brewmaster.courage[at].ready_at {
            self.drink_liquid_courage(hero, at);
        }
    }

    fn drink_liquid_courage(&mut self, hero: Entity, at: usize) {
        let cooldown = self.lv_ticks(hero, &BREWMASTER_LIQUID_COURAGE_V.trigger_cooldown, 0);
        let entry = &mut self.brewmaster.courage[at];
        entry.samples.clear();
        entry.ready_at = self.tick.saturating_add(cooldown);
        let window = self.courage_window(hero, false);
        let duration = self.lv_ticks(hero, &BREWMASTER_LIQUID_COURAGE_V.trigger_duration, 0);
        self.open_courage_window(hero, hero, window, duration);
    }

    /// What Liquid Courage puts on a unit: the caster's status resistance (it grows with the
    /// caster's level) and the speed bonus that toggles every second, and with the Shard's
    /// drink the regeneration of a share of the unit's maximum health.
    fn courage_window(&self, caster: Entity, drunk: bool) -> ModifierKind {
        let data = &BREWMASTER_LIQUID_COURAGE_V;
        let regen_pct = if drunk {
            self.lv_int(caster, &data.max_hp_regen, 0) as i16 * 100
        } else {
            0
        };
        ModifierKind::StatMod {
            effect: EffectId::LIQUID_COURAGE,
            delta: StatDelta {
                status_resist_pct: self.lv_int(caster, &data.status_resist, 0) as i16,
                move_speed_pct: self.lv_int(caster, &data.max_speed, 0) as i16,
                hp_regen_pct: regen_pct,
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
            stackable: false,
        }
    }

    /// Puts the window on `on` for `ticks`. A unit holds one window, whoever opened it: a new
    /// one replaces what the old one carried and runs five seconds from now, but the speed
    /// toggle goes on from where it was, as Dota's does.
    fn open_courage_window(
        &mut self,
        on: Entity,
        source: Entity,
        window: ModifierKind,
        ticks: u32,
    ) {
        let is_window = |held: &Modifier| held.kind.effect_id() == EffectId::LIQUID_COURAGE;
        let elapsed = self
            .modifiers
            .get(on)
            .and_then(|held| held.active().find(|held| is_window(held)))
            .map_or(0, |held| {
                let total = held.ticks_total.unwrap_or_default();
                total.saturating_sub(held.ticks_left.unwrap_or_default())
            });
        self.apply_ability_mod(
            on,
            window,
            Some(source),
            AbilityId::LIQUID_COURAGE,
            Some(ticks),
        );
        if elapsed > 0
            && let Some(held) = self
                .modifiers
                .get_mut(on)
                .and_then(|held| held.0.iter_mut().find(|held| is_window(held)))
        {
            held.ticks_total = held.ticks_left.map(|left| left.saturating_add(elapsed));
        }
        self.ensure_stats(on);
    }

    /// Shard: Liquid Courage drunk to an allied hero, or to oneself. A drink at another sends
    /// a missile; at oneself it lands at once.
    pub(crate) fn cast_liquid_courage(&mut self, caster: Entity, target: Target) -> bool {
        if !self.has_shard(caster) {
            return false;
        }
        let ability = AbilityId::LIQUID_COURAGE;
        let Some(cast) = self.validate_unit_cast(caster, ability, target, None, false) else {
            return false;
        };
        let window = self.courage_window(caster, true);
        let duration = self.lv_ticks(caster, &BREWMASTER_LIQUID_COURAGE_V.drink_duration, 0);
        if cast.target == caster {
            self.open_courage_window(caster, caster, window, duration);
            return true;
        }
        let speed = self.lv_int(caster, &BREWMASTER_LIQUID_COURAGE_V.projectile_speed, 0);
        self.spawn_spell_projectile(
            caster,
            cast.target,
            ability,
            speed,
            false,
            0,
            DamageKind::Magical,
            0,
            Some(window),
            duration,
            0,
            true,
            false,
        );
        true
    }

    /// The missile of a drink lands on its ally.
    pub(crate) fn liquid_courage_impact(&mut self, proj: TrackingProjectile) {
        let crate::game::TrackingPayload::SpellHit {
            modifier: Some(window),
            modifier_ticks,
            ..
        } = proj.payload
        else {
            return;
        };
        if self.alive(proj.target) {
            self.open_courage_window(proj.target, proj.owner, window, modifier_ticks);
        }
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
        let rank = level.min(3);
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
        };
        if brewlings.len() != BREWLING_UNITS.len()
            || !self.substitute_entity(group, duration.max(1), Some(AbilityId::PRIMAL_SPLIT))
        {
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
        self.give_brewling_kit(unit, hero, priority, rank);
        self.sync_brawler(unit);
        self.ensure_stats(unit);
        self.fill_pools(unit);
        Some(unit)
    }

    /// The Brewling's three spells at its rank in HUD slots zero to two, and Cancel at five.
    fn give_brewling_kit(&mut self, unit: Entity, hero: Entity, priority: usize, rank: usize) {
        let mut book = AbilityBook::default();
        let level = u8::try_from(rank + 1).unwrap_or(1);
        let kit = BREWLING_KITS[priority].into_iter().map(|id| (id, level));
        for (id, level) in kit.chain([(AbilityId::PRIMAL_SPLIT_CANCEL, 1)]) {
            let cooldown = if id == AbilityId::PRIMAL_SPLIT_CANCEL {
                bota_core::ability_cooldown(id, 1)
            } else {
                0
            };
            let held = AbilityState {
                id,
                level,
                cooldown,
                auto_cast: false,
            };
            book.push_entry(held, SlotProvenance::NativeFixed);
        }
        // Fire Brewling carries Fire Stance crit via Drunken Brawler (kept off the HUD).
        if priority == usize::from(FIRE_STANCE) {
            let brawler_lvl = self.carried_level(hero, AbilityId::DRUNKEN_BRAWLER);
            if brawler_lvl > 0 {
                book.push_entry(
                    AbilityState {
                        id: AbilityId::DRUNKEN_BRAWLER,
                        level: brawler_lvl,
                        cooldown: 0,
                        auto_cast: false,
                    },
                    SlotProvenance::NativeFixed,
                );
            }
        }
        let mut hud: HudSlots = [None; MAX_ABILITY_SLOTS];
        hud[..3].copy_from_slice(&[Some(0), Some(1), Some(2)]);
        hud[5] = Some(3);
        book.set_hud_slots(hud);
        self.abilities.insert(unit, book);
        self.give_brewling_passives(unit, priority);
    }
}
