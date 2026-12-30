use crate::kits::BrewlingsKit;
use dotaoss_core::heroes::brewmaster::data::{
    BREWMASTER_CINDER_BREW_V, BREWMASTER_DRUNKEN_BRAWLER_V, BREWMASTER_LIQUID_COURAGE_V,
    BREWMASTER_PRIMAL_SPLIT_V, BREWMASTER_THUNDER_CLAP_V,
};
use dotaoss_core::heroes::brewmaster::stats::{DrunkenBrawlerForm, LiquidCourageForm};
use dotaoss_core::{
    BREWLING_KITS, BREWLING_UNITS, Laying, ModFlags, ModifierKind, Odds, StatDelta, clamp_to_map,
    move_towards, rules, segment_distance_squared,
};
use dotaoss_proto::game_limits::MAX_ABILITY_SLOTS;
use dotaoss_proto::{AbilityId, DamageKind, EffectId, Fixed, Inflictor, Vec2};
use dotaoss_sim::engine::Entity;
use dotaoss_sim::game::systems::brewmaster::{BREWLING_OFFSETS, FIRE_STANCE};
use dotaoss_sim::game::{
    AbilityBook, AbilityState, BRAWLER_STANCES, BrawlerStance, CastCx, CastResult, CinderBarrel,
    CourageWindow, HeroBodyRole, HudSlots, Landed, MAX_BREWMASTER_ENTRIES, MAX_WAVE_STRUCK,
    Modifier, PendingSplit, PrdKey, PrdScope, Radius, RemovalReason, SlotProvenance,
    SubstitutionGroup, TrackingProjectile, WENT_OFF, World, level_of, retain_state,
};
use std::num::NonZeroU16;

#[dotaoss_derive::kit(BrewmasterKit)]
impl World {
    /// Q: magical damage around Brewmaster, slowing movement and attacks.
    pub fn cast_thunder_clap(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        let from = self.pos(caster)?;
        let radius = self.lv_int(caster, &BREWMASTER_THUNDER_CLAP_V.radius, level);
        let damage = self.lv_int(caster, &BREWMASTER_THUNDER_CLAP_V.damage, level);
        let slow = self.laid_mod(EffectId::THUNDER_CLAP, caster, level);
        let duration = self.lv_ticks(caster, &BREWMASTER_THUNDER_CLAP_V.duration, level);
        let victims =
            self.enemy_area_targets(caster, from, dotaoss_sim::game::Radius::aoe(radius), false);
        for &victim in victims.iter() {
            let ability = AbilityId::THUNDER_CLAP;
            self.magic_hit(caster, ability, victim, damage);
            self.lay_mod(victim, slow, caster, ability, duration);
            self.ensure_stats(victim);
        }
        WENT_OFF
    }

    /// W: rolls a barrel that damages and drenches along its path before spilling.
    pub fn cast_cinder_brew(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        let (from, aim, _) = self.point_aimed(cast)?;
        if self.brewmaster.barrels.len() >= MAX_BREWMASTER_ENTRIES {
            return None;
        }
        self.brewmaster.barrels.push(CinderBarrel {
            caster,
            position: from,
            at: aim,
            level: u8::try_from(level).unwrap_or(0),
            doused: Vec::new(),
            struck: Vec::new(),
        });
        WENT_OFF
    }

    pub fn roll_cinder_barrels(&mut self) {
        retain_state!(self.brewmaster.barrels, |barrel| self
            .roll_cinder_barrel(barrel));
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
                self.push_spell_hit(Some(caster), AbilityId::CINDER_BREW, victim, damage, kind);
            }
        }
        barrel.position = next;
        !spilled
    }

    fn douse_with_cinder_brew(&mut self, caster: Entity, victim: Entity, level: usize) {
        let data = &BREWMASTER_CINDER_BREW_V;
        let duration = self.lv_ticks(caster, &data.duration, level);
        let doused = self.laid_mod(EffectId::CINDER_BREW, caster, level);
        self.lay_mod(victim, doused, caster, AbilityId::CINDER_BREW, duration);
        self.ensure_stats(victim);
    }

    /// Magical or pure damage from the brewer's team ignites the douse, extending its clock
    /// and restarting the single Cinder Brew duration bar from what remains.
    fn ignite_cinder_brew(&mut self, blow: &Landed) {
        if !matches!(blow.kind, DamageKind::Magical | DamageKind::Pure)
            || blow.removal
            || blow.amount <= 0
        {
            return;
        }
        let Some((brewer, remaining)) = self.modifiers.get(blow.target).and_then(|held| {
            let doused = held
                .active()
                .find(|held| held.kind.effect_id() == EffectId::CINDER_BREW)?;
            if matches!(doused.kind, ModifierKind::Periodic { .. }) {
                return None;
            }
            Some((doused.source?, doused.ticks_left.get()?))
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
        let ticks = remaining.saturating_add(extra);
        let total = self.lv_int(brewer, &BREWMASTER_CINDER_BREW_V.total_ignite_damage, level);
        let slow = dotaoss_core::PeriodicStats::of(
            self.laid_stat(EffectId::CINDER_BREW, brewer, level).delta,
        );
        let burn = ModifierKind::pulsed(
            EffectId::CINDER_BREW,
            const { NonZeroU16::new(8).expect("it pulses at least once") },
            total,
            DamageKind::Magical,
            false,
            true,
            self.tick,
            slow,
            ModFlags::NONE,
        );
        self.remove_effect(blow.target, RemovalReason::Replaced, EffectId::CINDER_BREW);
        self.apply_modifier(
            dotaoss_sim::game::systems::modifiers::ApplyCtx::fixed(blow.target),
            Modifier::from_delta(
                burn,
                Some(brewer),
                Some(Inflictor::Ability(AbilityId::CINDER_BREW)),
                Some(ticks),
            ),
        );
        self.ensure_stats(blow.target);
        self.cinder_brew_fear(brewer, blow.target, level);
    }

    /// The fear talent: the ignited unit runs from the brewer.
    fn cinder_brew_fear(&mut self, brewer: Entity, on: Entity, level: usize) {
        let ticks = self.lv_ticks(brewer, &BREWMASTER_CINDER_BREW_V.fear_duration, level);
        if ticks > 0 {
            let ability = AbilityId::CINDER_BREW;
            self.lay_mod(on, ModifierKind::Feared, brewer, ability, ticks);
            self.ensure_stats(on);
        }
    }

    /// E: steps to the next stance, brewing up when the hangover has passed.
    pub fn cast_drunken_brawler(&mut self, cast: CastCx) -> CastResult {
        let caster = cast.caster;
        let at = self.brawler_entry(caster)?;
        let stance = &mut self.brewmaster.stances[at].stance;
        *stance = (*stance + 1) % BRAWLER_STANCES;
        self.sync_brawler(caster);
        WENT_OFF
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

    pub fn brew_up_on_cast(&mut self, caster: Entity) {
        if matches!(
            self.hero_body_role.get(caster),
            Some(HeroBodyRole::PrimalSplitSpirit { .. })
        ) {
            return;
        }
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
            let left = entry.brewed_until.saturating_sub(tick);
            self.lay_brewed_up(caster, caster, extend, left, true);
        } else if tick >= entry.hangover_until {
            entry.brewed_until = tick.saturating_add(brew);
            entry.hangover_until = entry.brewed_until.saturating_add(hangover);
            self.lay_brewed_up(caster, caster, brew, brew, false);
        }
        self.sync_brawler(caster);
    }

    fn lay_brewed_up(
        &mut self,
        unit: Entity,
        source: Entity,
        delta_ticks: u32,
        fallback_ticks: u32,
        extend: bool,
    ) {
        if extend
            && let Some(held) = self.modifiers.get_mut(unit).and_then(|mods| {
                mods.iter_mut().find(|held| {
                    held.ticks_left != Some(0) && held.kind.effect_id() == EffectId::BREWED_UP
                })
            })
        {
            held.prolong(delta_ticks);
            return;
        }
        let kind = ModifierKind::stat_mod(EffectId::BREWED_UP, StatDelta::ZERO, ModFlags::NONE);
        let inflictor = Some(Inflictor::Ability(AbilityId::DRUNKEN_BRAWLER));
        self.apply_modifier(
            dotaoss_sim::game::systems::modifiers::ApplyCtx::fixed(unit),
            Modifier::from_delta(kind, Some(source), inflictor, Some(fallback_ticks.max(1))),
        );
    }

    fn brawler_owner(&self, unit: Entity) -> Entity {
        match self.hero_body_role.get(unit).copied() {
            Some(HeroBodyRole::PrimalSplitSpirit { main, .. }) => main,
            _ => unit,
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
        let owner = self.brawler_owner(unit);
        let level = level_of(self, owner, AbilityId::DRUNKEN_BRAWLER);
        let form = DrunkenBrawlerForm::stance(stance, brewed);
        let values = self.caster_values(owner);
        let laying = Laying::new(level, &values).with_form(form);
        Some(Self::effect_stat(EffectId::DRUNKEN_BRAWLER, &laying).delta)
    }

    /// Keeps a brawler's stance modifier in step with its stance and Brewed Up.
    fn sync_brawler(&mut self, unit: Entity) {
        let wanted = self.brawler_delta(unit);
        let held = self.modifiers.get(unit).and_then(|held| {
            held.active().find_map(|held| match held.kind {
                ModifierKind::StatMod { effect, .. } if effect == EffectId::DRUNKEN_BRAWLER => {
                    Some(self.modifiers.delta(held))
                }
                _ => None,
            })
        });
        if held == wanted {
            return;
        }
        self.remove_effect(unit, RemovalReason::Replaced, EffectId::DRUNKEN_BRAWLER);
        if let Some(delta) = wanted {
            let kind = ModifierKind::stat_mod(EffectId::DRUNKEN_BRAWLER, delta, ModFlags::NONE);
            let inflictor = Some(Inflictor::Ability(AbilityId::DRUNKEN_BRAWLER));
            self.apply_modifier(
                dotaoss_sim::game::systems::modifiers::ApplyCtx::fixed(unit),
                Modifier::from_delta(kind, Some(unit), inflictor, None),
            );
        }
        self.ensure_stats(unit);
    }

    pub fn tick_brawlers(&mut self) {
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
        let entities = &self.entities;
        let held = |entry: &BrawlerStance| {
            entities.contains(entry.hero) && (entry.stance != 0 || tick < entry.hangover_until)
        };
        self.brewmaster.stances.retain(held);
    }

    /// The Fire stance's critical strike, rolled on the attacker's own pseudo-random streak.
    pub fn drunken_brawler_crit(&mut self, attacker: Entity, on: Entity) -> Option<i32> {
        let (FIRE_STANCE, brewed) = self.brawler_stance(attacker)? else {
            return None;
        };
        if !self.passive_active(attacker, AbilityId::DRUNKEN_BRAWLER) || !self.foes(attacker, on) {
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

    /// Innate: heavy damage without a 7 s lull brings status resistance and speed.
    fn count_liquid_courage(&mut self, blow: &Landed) {
        let hero = blow.target;
        if !self.is_positive_hostile_harm(blow)
            || self.carried_level(hero, AbilityId::LIQUID_COURAGE) == 0
            || !self.passive_active(hero, AbilityId::LIQUID_COURAGE)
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
                    damage: Fixed::ZERO,
                    window_until: tick.saturating_add(window),
                });
                self.brewmaster.courage.len() - 1
            }
            None => return,
        };
        let entry = &mut self.brewmaster.courage[at];
        if tick > entry.window_until {
            entry.damage = Fixed::ZERO;
        }
        entry.window_until = tick.saturating_add(window);
        entry.damage += blow.health_lost;
        let damage = entry.damage;
        let threshold = self.lv_int(hero, &BREWMASTER_LIQUID_COURAGE_V.damage_threshold, 0);
        let ready = self
            .abilities
            .get(hero)
            .and_then(|book| {
                book.slots
                    .iter()
                    .find(|s| s.id == AbilityId::LIQUID_COURAGE)
            })
            .is_some_and(|slot| slot.cooldown == 0);
        if damage >= Fixed::from_int(threshold) && ready {
            self.drink_liquid_courage(hero, at);
        }
    }

    fn drink_liquid_courage(&mut self, hero: Entity, at: usize) {
        let cooldown = self.lv_ticks(hero, &BREWMASTER_LIQUID_COURAGE_V.trigger_cooldown, 0);
        self.brewmaster.courage[at].damage = Fixed::ZERO;
        if let Some(book) = self.abilities.get_mut(hero)
            && let Some(slot) = book
                .slots
                .iter_mut()
                .find(|s| s.id == AbilityId::LIQUID_COURAGE)
        {
            slot.cooldown = cooldown;
        }
        let window = self.courage_window(hero, false);
        let duration = self.lv_ticks(hero, &BREWMASTER_LIQUID_COURAGE_V.trigger_duration, 0);
        self.open_courage_window(hero, hero, window, duration);
    }

    /// What Liquid Courage puts on a unit: the caster's status resistance (it grows with the
    /// caster's level) and the speed bonus that toggles every second, and with the Shard's
    /// drink the regeneration of a share of the unit's maximum health.
    fn courage_window(&self, caster: Entity, drunk: bool) -> dotaoss_core::DeltaModifier {
        let values = self.caster_values(caster);
        let form = if drunk {
            LiquidCourageForm::Drunk
        } else {
            LiquidCourageForm::Triggered
        };
        let laying = Laying::new(0, &values).with_form(form);
        ModifierKind::stat_mod(
            EffectId::LIQUID_COURAGE,
            Self::effect_stat(EffectId::LIQUID_COURAGE, &laying).delta,
            ModFlags::NONE,
        )
    }

    /// Puts the window on `on` for `ticks`. A unit holds one window, whoever opened it: a new
    /// one replaces what the old one carried and runs five seconds from now, but the speed
    /// toggle goes on from where it was, as Dota's does.
    fn open_courage_window(
        &mut self,
        on: Entity,
        source: Entity,
        window: dotaoss_core::DeltaModifier,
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
        self.lay_mod(on, window, source, AbilityId::LIQUID_COURAGE, ticks);
        if elapsed > 0
            && let Some(held) = self
                .modifiers
                .get_mut(on)
                .and_then(|held| held.iter_mut().find(|held| is_window(held)))
        {
            held.ticks_total = dotaoss_sim::game::OptTicks::from_option(
                held.ticks_left.map(|left| left.saturating_add(elapsed)),
            );
        }
        self.ensure_stats(on);
    }

    /// Shard: Liquid Courage drunk to an allied hero, or to oneself. A drink at another sends
    /// a missile; at oneself it lands at once.
    pub fn cast_liquid_courage(&mut self, cast: CastCx) -> CastResult {
        let (caster, target) = (cast.caster, cast.target);
        if !self.has_shard(caster) {
            return None;
        }
        let ability = AbilityId::LIQUID_COURAGE;
        let aimed = self.validate_unit_cast(caster, ability, target, None, false)?;
        let window = self.courage_window(caster, true);
        let duration = self.lv_ticks(caster, &BREWMASTER_LIQUID_COURAGE_V.drink_duration, 0);
        if aimed.target == caster {
            self.open_courage_window(caster, caster, window, duration);
            return WENT_OFF;
        }
        let speed = self.lv_int(caster, &BREWMASTER_LIQUID_COURAGE_V.projectile_speed, 0);
        self.spawn_spell_projectile(
            caster,
            aimed.target,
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
        WENT_OFF
    }

    /// The missile of a drink lands on its ally.
    pub fn liquid_courage_impact(&mut self, proj: TrackingProjectile) {
        let dotaoss_sim::game::TrackingPayload::SpellHit {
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

    pub fn on_damage_brewmaster(&mut self, felt: &[Landed]) {
        for blow in felt {
            self.ignite_cinder_brew(blow);
            self.count_liquid_courage(blow);
        }
    }

    /// R: Brewmaster leaves the world after the split delay, and his Brewlings take his place.
    pub fn cast_primal_split(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        if self.brewmaster.splits.len() >= MAX_BREWMASTER_ENTRIES
            || self
                .brewmaster
                .splits
                .iter()
                .any(|split| split.hero == caster)
            || self.specialist_substituted(caster)
        {
            return None;
        }
        let delay = self.lv_ticks(caster, &BREWMASTER_PRIMAL_SPLIT_V.split_duration, level);
        self.brewmaster.splits.push(PendingSplit {
            hero: caster,
            at_tick: self.tick.saturating_add(delay.max(1)),
            level: u8::try_from(level).unwrap_or(0),
        });
        self.cancel_action(caster);
        self.disjoint(caster);
        self.ensure_stats(caster);
        WENT_OFF
    }

    pub fn tick_pending_splits(&mut self) {
        let tick = self.tick;
        let (due, waiting): (Vec<PendingSplit>, _) = std::mem::take(&mut self.brewmaster.splits)
            .into_iter()
            .partition(|split| split.at_tick <= tick);
        self.brewmaster.splits = waiting;
        for split in due {
            self.ensure_stats(split.hero);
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
        self.brew_up_scepter_brewling(unit, hero, priority);
        self.sync_brawler(unit);
        self.ensure_stats(unit);
        self.fill_pools(unit);
        Some(unit)
    }

    fn brew_up_scepter_brewling(&mut self, unit: Entity, hero: Entity, priority: usize) {
        if !self.has_scepter(hero) {
            return;
        }
        let Some(level) = self
            .carried_level(hero, AbilityId::DRUNKEN_BRAWLER)
            .checked_sub(1)
        else {
            return;
        };
        let Some(at) = self.brawler_entry(unit) else {
            return;
        };
        let level = usize::from(level);
        let brew = self.lv_ticks(
            hero,
            &BREWMASTER_DRUNKEN_BRAWLER_V.brewed_up_duration,
            level,
        );
        let hangover = self.lv_ticks(hero, &BREWMASTER_DRUNKEN_BRAWLER_V.hangover_time, level);
        let entry = &mut self.brewmaster.stances[at];
        entry.stance = u8::try_from(priority).unwrap_or(0);
        entry.brewed_until = self.tick.saturating_add(brew);
        entry.hangover_until = entry.brewed_until.saturating_add(hangover);
        self.lay_brewed_up(unit, hero, brew, brew, false);
    }

    /// The Brewling's three spells at its rank in HUD slots zero to two, and Cancel at five.
    fn give_brewling_kit(&mut self, unit: Entity, hero: Entity, priority: usize, rank: usize) {
        let mut book = AbilityBook::default();
        let level = u8::try_from(rank + 1).unwrap_or(1);
        let kit = BREWLING_KITS[priority].into_iter().map(|id| (id, level));
        for (id, level) in kit.chain([(AbilityId::PRIMAL_SPLIT_CANCEL, 1)]) {
            let cooldown = if id == AbilityId::PRIMAL_SPLIT_CANCEL {
                dotaoss_core::ability_cooldown(id, 1)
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
        hud[5] = self.has_scepter(hero).then_some(3);
        book.set_hud_slots(hud);
        self.abilities.insert(unit, book);
        self.give_brewling_passives(unit, priority);
    }
}
