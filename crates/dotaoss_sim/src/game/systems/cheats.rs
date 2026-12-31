//! Shortcuts round the rules, for trying things out in a match that allows
//! them: Dota's cheats (dota2.fandom.com/wiki/Cheats) and its Demo Hero's
//! panel. Each is carried out here as an ordinary effect of the tick it is
//! taken on, through the rules' own machinery where there is one (levels as
//! experience, a respawn as a respawn, waves and camps as the spawners lay
//! them), so a match with cheats stays as deterministic as one without.

use dotaoss_core::{HERO, fountain_landing_aim, hero_def, rules};
use dotaoss_proto::{
    Cheat, CreepSide, EventKind, HeroId, ItemId, RejectReason, SlotId, Target, Team, UnitKind, Vec2,
};

use crate::game::{
    AppliedModifier, AppliedOrigin, Drift, Entity, Event, EventVisibility, Inventory, ItemStack,
    LandingBody, Level, Modifiers, Seat, UnitOrder, World,
};

/// The seats a match may hold at most, cheats' heroes included: as many as
/// a client takes in a view.
pub const MAX_SEATS_WITH_CHEATS: usize = 10;

impl World {
    /// Carries out a cheat for a seat, through the hero it drives when one
    /// stands.
    pub fn cheat(
        &mut self,
        slot: SlotId,
        unit: Option<Entity>,
        cheat: Cheat,
        events: &mut Vec<Event>,
    ) {
        if self.check_cheat(slot, unit, &cheat).is_err() {
            return;
        }
        self.mark_changed();
        let done = self.apply_cheat(slot, unit, cheat, events);
        self.heed(done);
    }

    /// [`World::cheat`] when it was checked.
    pub fn apply_cheat(
        &mut self,
        slot: SlotId,
        unit: Option<Entity>,
        cheat: Cheat,
        events: &mut Vec<Event>,
    ) -> Result<(), Drift> {
        let giver = self
            .seats
            .iter()
            .position(|seat| seat.slot == slot)
            .ok_or(Drift::new("a cheat is of no seat of the match"))?;
        // What works through a hero works through the one the cheat is aimed at: the giver's
        // own when unnamed, or the named hero's seat; a named non-hero never falls back to giver.
        let hero_seat = match unit {
            None => Some(giver),
            Some(unit) => self.seats.iter().position(|seat| seat.unit == Some(unit)),
        };
        match cheat {
            Cheat::DemoTowers { on } => self.demo_towers(on),
            Cheat::DemoCreeps { on } => self.demo_creeps(on),
            Cheat::DemoRune { kind } => self.demo_rune(giver, kind),
            Cheat::DemoSpawnUnit { unit } => self.demo_spawn_unit(giver, unit),
            Cheat::DemoSwapTeam => {
                if let Some(unit) = unit {
                    self.demo_swap_team(unit);
                }
            }
            Cheat::DemoDummy => self.demo_dummy(giver),
            Cheat::DemoChangeHero { hero, .. } => self.demo_change_hero(giver, hero),
            Cheat::Control {
                target,
                control,
                ticks,
            } => self.cheat_put_modifier(
                unit,
                target,
                dotaoss_core::ModifierKind::Control {
                    control,
                    effect: dotaoss_core::control_effect(control),
                },
                ticks.count(),
            ),
            Cheat::Stun { target, ticks } => {
                self.cheat_put_modifier(
                    unit,
                    target,
                    dotaoss_core::ModifierKind::Stunned,
                    ticks.count(),
                );
            }
            Cheat::SpellImmunity { target, ticks } => {
                self.cheat_put_modifier(
                    unit,
                    target,
                    dotaoss_core::ModifierKind::SpellImmunity,
                    ticks.count(),
                );
            }
            Cheat::Damage {
                target,
                amount,
                kind,
            } => {
                if let Some(target) = unit.and_then(|unit| self.cheat_target(unit, target).ok()) {
                    self.push_hit(None, target, i32::from(amount.get()), kind, None);
                }
            }
            Cheat::SetPools { health, mana } => {
                if let Some(unit) = unit {
                    self.set_pools(unit, health.get(), mana.get());
                }
            }
            Cheat::Destroy { target } => {
                if let Some(hero) = unit
                    && let Ok(target) = self.cheat_target(hero, target)
                {
                    self.kill_by_hp_removal(hero, target);
                }
            }
            Cheat::Gold { amount } => {
                if let Some(seat) = hero_seat {
                    self.seats[seat].adjust_gold(amount.get());
                }
            }
            Cheat::Levels { count } => {
                if let Some(seat) = hero_seat {
                    self.raise_levels(seat, count, events);
                }
            }
            Cheat::Refresh => self.refresh_all(),
            Cheat::Item { item } => {
                if let Some(seat) = hero_seat {
                    self.hand_out(seat, item, events);
                }
            }
            Cheat::ApplyModifier {
                target,
                spec,
                ticks,
            } => {
                if let Some(mark) = unit.and_then(|unit| self.cheat_target(unit, target).ok()) {
                    // Replaces only what a cheat put there before.
                    let mut applied = self.applied.remove(mark).unwrap_or_default();
                    applied.retain(|held| held.origin != AppliedOrigin::Cheat);
                    let fits = applied.try_push(AppliedModifier {
                        spec: spec.get(),
                        ticks_left: Some(ticks.count()),
                        origin: AppliedOrigin::Cheat,
                    });
                    self.applied.insert(mark, applied);
                    if !fits {
                        self.note_drift(Drift::new(
                            "a unit carries more applied modifiers than it may",
                        ));
                    }
                }
            }
            Cheat::ClearModifiers { target } => {
                if let Some(mark) = unit.and_then(|unit| self.cheat_target(unit, target).ok()) {
                    let empty = self.applied.get_mut(mark).is_some_and(|applied| {
                        applied.retain(|held| held.origin != AppliedOrigin::Cheat);
                        applied.is_empty()
                    });
                    if empty {
                        self.applied.remove(mark);
                    }
                }
            }
            Cheat::LevelBots { count } => {
                for index in 0..self.seats.len() {
                    if self.seats[index].created {
                        self.raise_levels(index, count, events);
                    }
                }
            }
            Cheat::Wtf { on } => {
                self.wtf = on;
                if on {
                    self.refresh_all();
                }
            }
            Cheat::Respawn => {
                if let Some(seat) = hero_seat {
                    self.respawn_now(seat);
                }
            }
            Cheat::CreateHero { hero, enemy, at } => {
                let team = self.cheat_side(giver, enemy);
                let body =
                    LandingBody::of_def(hero_def(hero).map_or(&HERO, |hero| hero.unit), team);
                if let Some(at) = self.open_landing_among_bodies(body, at) {
                    self.create_hero(hero, team, at);
                }
            }
            Cheat::SpawnRune { kind, at } => {
                if let Some(spot) = self.nearest_rune_spot(at) {
                    self.put_rune(kind, spot);
                }
            }
            Cheat::SpawnCreeps => {
                let wave = dotaoss_core::latest_wave(self.clock(), self.schedule()).unwrap_or(1);
                self.spawn_wave(wave);
            }
            Cheat::CreepSpawning { on } => self.creeps_halted = !on,
            Cheat::SpawnNeutrals => self.fill_camps_now(),
            Cheat::KillCreeps { which } => self.kill_creeps(which),
            Cheat::StartGame => self.start_game(),
            Cheat::AllVision { on } => self.all_vision = on,
            Cheat::Invulnerable { on } => {
                if let Some(seat) = hero_seat {
                    self.seats[seat].invulnerable = on;
                }
            }
            Cheat::Teleport { at } => {
                if let Some(unit) = unit
                    && let Some(at) = self.open_landing_for(unit, at)
                {
                    self.move_unit_to(unit, at);
                    if self.skip_fountain_linger.0
                        && self.tick <= 20
                        && self.kind.get(unit) == Some(&UnitKind::Hero)
                    {
                        self.remove_modifiers_where(
                            unit,
                            crate::game::RemovalReason::Teardown,
                            |held| {
                                matches!(
                                    held.kind,
                                    dotaoss_core::ModifierKind::Fountain { .. }
                                        | dotaoss_core::ModifierKind::FountainInvulnerable
                                )
                            },
                        );
                        self.disruptor.pos_history.retain(|h| h.unit != unit);
                        self.settle();
                    }
                }
            }
            Cheat::ResetHero => {
                if let Some(seat) = hero_seat {
                    self.reset_hero(seat);
                }
            }
            Cheat::TimeOfDay { night } => {
                let now = self.time_of_day();
                if now.night != night {
                    self.clock_shift.day = self
                        .clock_shift
                        .day
                        .saturating_add(dotaoss_proto::Ticks::new(now.ticks_left));
                }
            }
            Cheat::CreateCreeps { enemy, at } => {
                let team = self.cheat_side(giver, enemy);
                if let Some(at) = self.open_landing(at) {
                    self.spawn_wave_at(team, at);
                }
            }
            Cheat::Suicide => {
                // Dota kills the hero with itself as the attacker.
                if let Some(seat) = hero_seat
                    && let Some(hero) = self.seats[seat].unit.filter(|_| !self.seats[seat].dead())
                {
                    self.bury(vec![(hero, Some(hero))], events);
                }
            }
            Cheat::ResetBuyback => {
                if let Some(seat) = hero_seat {
                    self.seats[seat].buyback.ready_at = self.tick;
                }
            }
            Cheat::RemoveHero => {
                if let Some(unit) = unit.filter(|unit| self.demo_shared.contains(*unit)) {
                    self.despawn(unit);
                    self.settle();
                } else if let Some(seat) = hero_seat {
                    self.remove_created_seat(seat);
                }
            }
            Cheat::MaxAbilities => {
                if let Some(hero) = hero_seat.and_then(|s| self.seats[s].unit) {
                    self.learn_all(hero);
                }
            }
            Cheat::LearnAbility { slot } => {
                if let Some(hero) = hero_seat.and_then(|s| self.seats[s].unit) {
                    self.raise_ability(hero, usize::from(slot));
                }
            }
            Cheat::ToggleUpgrade { scepter } => {
                if !scepter && let Some(bear) = unit.filter(|&u| self.bear_druid(u).is_some()) {
                    self.toggle_bear_shard(bear);
                    self.settle();
                } else if let Some(seat) = hero_seat {
                    let upgrades = &mut self.seats[seat].upgrades;
                    let held = if scepter {
                        &mut upgrades.scepter_blessing
                    } else {
                        &mut upgrades.shard
                    };
                    *held = !*held;
                    self.settle();
                }
            }
            Cheat::RefreshHero { what } => {
                let (spells, health) = (what.spells(), what.health());
                if let Some(bear) = unit.filter(|&u| self.bear_druid(u).is_some()) {
                    self.refresh_hero(bear, spells, health);
                } else if let Some(hero) = hero_seat.and_then(|seat| self.seats[seat].unit) {
                    self.refresh_hero(hero, spells, health);
                }
            }
            Cheat::UnlearnAbilities => {
                if let Some(hero) = hero_seat.and_then(|s| self.seats[s].unit) {
                    self.unlearn_all(hero);
                }
            }
            Cheat::Experience { amount } => {
                if let Some(seat) = hero_seat {
                    self.grant_xp(seat, amount.as_i32(), events);
                }
            }
            Cheat::Restore { amounts, ticks } => {
                if let Some(unit) = unit {
                    self.restore_over(
                        unit,
                        (amounts.health_bp(), amounts.mana_bp()),
                        ticks.count(),
                    );
                }
            }
            Cheat::Madstone { amount } => {
                if let Some(seat) = hero_seat {
                    self.cheat_grant_madstone(seat, amount.get());
                }
            }
            Cheat::SetGameTime { seconds } => {
                let target = self
                    .schedule()
                    .horn
                    .saturating_add(seconds.get().saturating_mul(rules::TICKS_PER_SECOND));
                if target > self.clock() {
                    let ahead = target - self.clock();
                    self.clock_shift.game = self
                        .clock_shift
                        .game
                        .saturating_add(dotaoss_proto::Ticks::new(ahead));
                    self.advance_shop_stock(ahead);
                }
                self.ensure_neutral_offers();
            }
            Cheat::SetVitals { target, vitals } => {
                if let Some(mark) = unit.and_then(|u| self.cheat_target(u, target).ok())
                    && let Some(stats) = self.stats.get(mark).copied()
                {
                    if let Some(hp) = vitals.hp().map(dotaoss_proto::CheatHp::get)
                        && let Some(pool) = self.health.get_mut(mark)
                    {
                        let ceil = stats.max_hp.max(dotaoss_proto::Fixed::ONE);
                        pool.hp = if hp > ceil.to_int() {
                            ceil
                        } else {
                            dotaoss_proto::Fixed::from_int(hp.max(1)).min(ceil)
                        };
                    }
                    if let Some(mana) = vitals.mana().map(dotaoss_proto::CheatMana::get)
                        && let Some(pool) = self.mana.get_mut(mark)
                    {
                        let ceil = stats.max_mana.max(dotaoss_proto::Fixed::ZERO);
                        pool.mana = if mana > ceil.to_int() {
                            ceil
                        } else {
                            dotaoss_proto::Fixed::from_int(mana.max(0)).min(ceil)
                        };
                    }
                    self.ensure_stats(mark);
                }
            }
            Cheat::SetFacing { target, toward } => {
                if let Some(mark) = unit.and_then(|u| self.cheat_target(u, target).ok())
                    && let Some(place) = self.transform.get_mut(mark)
                    && place.pos != toward
                {
                    place.facing = dotaoss_core::facing_towards(place.pos, toward);
                    self.drop_turning_to(mark);
                }
            }
            Cheat::Dispel {
                target,
                strong,
                buffs,
            } => {
                if let Some(mark) = unit.and_then(|u| self.cheat_target(u, target).ok()) {
                    let polarity = if buffs {
                        crate::game::Dispel::Buffs
                    } else {
                        crate::game::Dispel::Debuffs
                    };
                    let power = if strong {
                        crate::game::DispelPower::Strong
                    } else {
                        crate::game::DispelPower::Basic
                    };
                    self.dispel(mark, polarity, power);
                    self.ensure_stats(mark);
                }
            }
            Cheat::EquipNeutral {
                tier,
                artifact,
                enchantment,
                curio_boost,
            } => {
                if let Some(seat) = hero_seat {
                    self.cheat_equip_neutral(
                        seat,
                        tier.map(dotaoss_proto::CheatNeutralTier::get),
                        artifact,
                        enchantment,
                        curio_boost,
                    );
                }
            }
            Cheat::Hit {
                target,
                amount,
                kind,
                attributed,
            } => {
                if let Some(attacker) = unit
                    && let Ok(target) = self.cheat_target(attacker, target)
                {
                    let source = attributed.then_some(attacker);
                    self.push_hit(source, target, amount.as_i32(), kind, None);
                }
            }
            Cheat::SpawnUnit {
                unit: demo_unit,
                team,
                at,
            } => {
                self.spawn_unit_at(demo_unit, team, at, false);
            }
            Cheat::PlantTree { at } => {
                let ticks = match dotaoss_core::item_def(ItemId::IRON_BRANCH).map(|def| def.effect)
                {
                    Some(dotaoss_core::UseSpec::PlantTree { ticks }) => ticks,
                    _ => 20 * rules::TICKS_PER_SECOND,
                };
                let until = self.tick.saturating_add(ticks);
                self.trees.plant_ironwood(at, until);
                self.lay_forest();
                self.settle();
            }
            Cheat::ReliableGold { amount } => {
                if let Some(seat) = hero_seat {
                    self.seats[seat].adjust_reliable_gold(amount.get());
                }
            }
            Cheat::DemoRegen { on } => {
                self.demo_settings.regen_disabled = !on;
            }
            Cheat::DemoXp { on } => {
                self.demo_settings.xp_disabled = !on;
            }
        }
        Ok(())
    }

    fn cheat_put_modifier(
        &mut self,
        unit: Option<Entity>,
        target: Target,
        kind: dotaoss_core::ModifierKind,
        ticks: u32,
    ) {
        if let Some(mark) = unit.and_then(|u| self.cheat_target(u, target).ok()) {
            self.put_modifier(
                mark,
                crate::game::Modifier::new(kind, None, None, Some(ticks)),
            );
            self.ensure_stats(mark);
        }
    }

    /// Mends basis-point shares of the unit's maximum health and mana evenly over `ticks`,
    /// through the drinks' own mending, which no blow puts out.
    fn restore_over(&mut self, unit: Entity, (health_bp, mana_bp): (u16, u16), ticks: u32) {
        let Some(stats) = self.stats.get(unit).copied() else {
            return;
        };
        let share = |maximum: dotaoss_proto::Fixed, basis_points: u16| {
            (i64::from(maximum.to_int()) * i64::from(basis_points) / 10_000) as i32
        };
        let mends = [
            (share(stats.max_hp, health_bp), true),
            (share(stats.max_mana, mana_bp), false),
        ];
        for (total, health) in mends {
            if total <= 0 {
                continue;
            }
            let per_tick = dotaoss_core::mend_per_tick(total, ticks);
            let kind = if health {
                dotaoss_core::ModifierKind::Mending {
                    effect: dotaoss_proto::EffectId::MENDING,
                    per_tick,
                    breaks: false,
                }
            } else {
                dotaoss_core::ModifierKind::Clarity {
                    effect: dotaoss_proto::EffectId::CLARITY,
                    per_tick,
                    breaks: false,
                }
            };
            self.put_modifier(
                unit,
                crate::game::Modifier::new(kind, None, None, Some(ticks)),
            );
        }
    }

    fn set_pools(&mut self, unit: Entity, health: u8, mana: u8) {
        let Some(stats) = self.stats.get(unit) else {
            return;
        };
        let fraction = |maximum: dotaoss_proto::Fixed, percent: u8| dotaoss_proto::Fixed {
            raw: (i64::from(maximum.raw) * i64::from(percent) / 100) as i32,
        };
        if let Some(pool) = self.health.get_mut(unit) {
            pool.hp = fraction(stats.max_hp, health).max(dotaoss_proto::Fixed::ONE);
        }
        if let Some(pool) = self.mana.get_mut(unit) {
            pool.mana = fraction(stats.max_mana, mana);
        }
    }

    fn foreign_real_unit(&self, slot: SlotId, unit: Option<Entity>) -> bool {
        let Some(target) = unit else {
            return false;
        };
        let Some(owner) = self.owner_seat_of(target) else {
            return false;
        };
        owner != slot
            && !self
                .seat(owner)
                .is_some_and(|owner_seat| owner_seat.created)
    }

    /// Whether a seat may issue a cheat now: cheats on, what it names real
    /// and in bounds, and a hero standing for what works through one.
    pub fn check_cheat(
        &self,
        slot: SlotId,
        unit: Option<Entity>,
        cheat: &Cheat,
    ) -> Result<(), RejectReason> {
        dotaoss_core::cheat_access(self.cheats)?;
        let seat = self.seat(slot).ok_or(RejectReason::NotYourUnit)?;
        if seat.created || self.foreign_real_unit(slot, unit) {
            return Err(RejectReason::NotYourUnit);
        }
        dotaoss_core::cheat_refusal(
            self.cheats,
            *cheat,
            self.catalogue,
            !self.map.rune_spots.is_empty(),
        )?;
        let living = |unit: Option<Entity>| -> Result<Entity, RejectReason> {
            let unit = unit.ok_or(RejectReason::HeroDead)?;
            if !self.alive(unit) {
                return Err(RejectReason::HeroDead);
            }
            Ok(unit)
        };
        let hero_unit = |unit: Option<Entity>| -> Result<(), RejectReason> {
            if let Some(unit) = unit
                && !self.seats.iter().any(|seat| seat.unit == Some(unit))
            {
                return Err(RejectReason::NotAHero);
            }
            Ok(())
        };
        match cheat {
            Cheat::DemoTowers { .. } | Cheat::DemoCreeps { .. } => {}
            Cheat::DemoSwapTeam => {
                unit.ok_or(RejectReason::HeroDead)?;
            }
            Cheat::DemoDummy
            | Cheat::DemoChangeHero { .. }
            | Cheat::DemoRune { .. }
            | Cheat::DemoSpawnUnit { .. } => {
                if seat.unit.is_none() {
                    return Err(RejectReason::HeroDead);
                }
                if let Cheat::DemoSpawnUnit { unit } = cheat
                    && super::demo::demo_unit_def(*unit).is_none()
                {
                    return Err(RejectReason::BadCheat);
                }
            }
            Cheat::Stun { target, .. } | Cheat::Control { target, .. } => {
                let mark = self.cheat_target(living(unit)?, *target)?;
                living(Some(mark))?;
            }
            Cheat::SpellImmunity { target, .. } => {
                self.cheat_target(living(unit)?, *target)?;
            }
            Cheat::Damage { target, .. } => {
                let target = self.cheat_target(living(unit)?, *target)?;
                if !self.alive(target) {
                    return Err(RejectReason::BadCheat);
                }
            }
            Cheat::Destroy { target } => {
                let target = self.cheat_target(unit.ok_or(RejectReason::HeroDead)?, *target)?;
                if !self.alive(target) {
                    return Err(RejectReason::BadCheat);
                }
            }
            Cheat::SetPools { .. } => {
                let unit = living(unit)?;
                if self.health.get(unit).is_none() || self.mana.get(unit).is_none() {
                    return Err(RejectReason::BadCheat);
                }
            }
            Cheat::ApplyModifier { target, .. } | Cheat::ClearModifiers { target } => {
                self.cheat_target(living(unit)?, *target)?;
            }
            Cheat::Item { .. } => hero_unit(unit)?,
            Cheat::CreateHero { hero, enemy, at } => {
                if self.seats.len() >= MAX_SEATS_WITH_CHEATS {
                    return Err(RejectReason::BadCheat);
                }
                let side = if *enemy {
                    super::fight::other_side(seat.team)
                } else {
                    seat.team
                };
                let body =
                    LandingBody::of_def(hero_def(*hero).map_or(&HERO, |hero| hero.unit), side);
                self.open_landing_among_bodies(body, *at)
                    .ok_or(RejectReason::ClosedGround)?;
            }
            Cheat::CreateCreeps { at, .. } => {
                self.open_landing(*at).ok_or(RejectReason::ClosedGround)?;
            }
            Cheat::SpawnRune { kind, at } => {
                if !self.runes.has(*kind) {
                    return Err(RejectReason::BadCheat);
                }
                self.nearest_rune_spot(*at).ok_or(RejectReason::BadCheat)?;
            }
            Cheat::Teleport { at } => {
                let unit = living(unit)?;
                self.open_landing_for(unit, *at)
                    .ok_or(RejectReason::ClosedGround)?;
            }
            Cheat::RemoveHero => {
                let unit = unit.ok_or(RejectReason::HeroDead)?;
                if self.demo_shared.contains(unit) {
                    return Ok(());
                }
                hero_unit(Some(unit))?;
                if !self
                    .seats
                    .iter()
                    .any(|seat| seat.created && seat.unit == Some(unit))
                {
                    return Err(RejectReason::BadCheat);
                }
            }
            Cheat::Restore { .. } | Cheat::MaxAbilities | Cheat::UnlearnAbilities => {
                let unit = unit.ok_or(RejectReason::HeroDead)?;
                hero_unit(Some(unit))?;
                living(Some(unit))?;
            }
            Cheat::ToggleUpgrade { scepter } => {
                let unit = unit.ok_or(RejectReason::HeroDead)?;
                if *scepter || self.bear_druid(unit).is_none() {
                    hero_unit(Some(unit))?;
                }
                living(Some(unit))?;
            }
            Cheat::RefreshHero { .. } => {
                let unit = unit.ok_or(RejectReason::HeroDead)?;
                if self.bear_druid(unit).is_none() {
                    hero_unit(Some(unit))?;
                }
                living(Some(unit))?;
            }
            Cheat::LearnAbility { slot } => {
                let unit = unit.ok_or(RejectReason::HeroDead)?;
                hero_unit(Some(unit))?;
                living(Some(unit))?;
                let raisable = self
                    .abilities
                    .get(unit)
                    .is_some_and(|book| book.can_raise_slot(usize::from(*slot)));
                if !raisable {
                    return Err(RejectReason::BadCheat);
                }
            }
            Cheat::Madstone { .. } => {
                if !self.neutral_crafting.enabled {
                    return Err(RejectReason::NeutralItemsDisabled);
                }
                hero_unit(unit)?;
            }
            Cheat::SetGameTime { seconds } => {
                let target = self
                    .schedule()
                    .horn
                    .saturating_add(seconds.get().saturating_mul(rules::TICKS_PER_SECOND));
                if target < self.clock() {
                    return Err(RejectReason::BadCheat);
                }
            }
            Cheat::SetVitals { target, vitals } => {
                let mark = self.cheat_target(living(unit)?, *target)?;
                living(Some(mark))?;
                if vitals.hp().is_some() && self.health.get(mark).is_none() {
                    return Err(RejectReason::BadCheat);
                }
                if vitals.mana().is_some() && self.mana.get(mark).is_none() {
                    return Err(RejectReason::BadCheat);
                }
            }
            Cheat::SetFacing { target, toward } => {
                let mark = self.cheat_target(living(unit)?, *target)?;
                living(Some(mark))?;
                let pos = self.pos(mark).ok_or(RejectReason::BadCheat)?;
                if pos == *toward {
                    return Err(RejectReason::BadCheat);
                }
            }
            Cheat::Dispel { target, .. } => {
                let mark = self.cheat_target(living(unit)?, *target)?;
                living(Some(mark))?;
            }
            Cheat::EquipNeutral { .. } => {
                if !self.neutral_crafting.enabled {
                    return Err(RejectReason::NeutralItemsDisabled);
                }
                hero_unit(unit)?;
                let hero = unit.or(seat.unit).ok_or(RejectReason::HeroDead)?;
                if !self.inventory.contains(hero) {
                    return Err(RejectReason::HeroDead);
                }
            }
            Cheat::Hit { target, .. } => {
                let mark = self.cheat_target(living(unit)?, *target)?;
                if !self.alive(mark) {
                    return Err(RejectReason::BadCheat);
                }
            }
            Cheat::SpawnUnit {
                unit: demo_unit,
                team,
                at,
            } => {
                if self.entities.iter().count() >= dotaoss_proto::game_limits::MAX_VIEW_UNITS {
                    return Err(RejectReason::BadCheat);
                }
                let def = super::demo::demo_unit_def(*demo_unit).ok_or(RejectReason::BadCheat)?;
                let body = LandingBody::of_def(def, *team);
                self.open_landing_among_bodies(body, *at)
                    .ok_or(RejectReason::ClosedGround)?;
            }
            Cheat::PlantTree { at } => {
                if self.trees.planted_count() >= dotaoss_proto::limits::MAX_PLANTED_TREES {
                    return Err(RejectReason::BadCheat);
                }
                if self.map.boss_zones.iter().any(|zone| zone.contains(*at)) {
                    return Err(RejectReason::BadCheat);
                }
                if !self.clearance.stands_clear(*at)
                    || self
                        .trees
                        .nearest(*at, rules::units(rules::TREE_RADIUS))
                        .is_some()
                {
                    return Err(RejectReason::ClosedGround);
                }
            }
            Cheat::Gold { .. }
            | Cheat::ReliableGold { .. }
            | Cheat::Levels { .. }
            | Cheat::Experience { .. }
            | Cheat::Respawn
            | Cheat::Invulnerable { .. }
            | Cheat::ResetHero
            | Cheat::Suicide
            | Cheat::ResetBuyback => hero_unit(unit)?,
            Cheat::Refresh
            | Cheat::LevelBots { .. }
            | Cheat::Wtf { .. }
            | Cheat::SpawnCreeps
            | Cheat::CreepSpawning { .. }
            | Cheat::SpawnNeutrals
            | Cheat::KillCreeps { .. }
            | Cheat::StartGame
            | Cheat::AllVision { .. }
            | Cheat::TimeOfDay { .. }
            | Cheat::DemoRegen { .. }
            | Cheat::DemoXp { .. } => {}
        }
        Ok(())
    }

    /// The side a cheat puts what it creates on: the seat's, or the other.
    fn cheat_side(&self, seat: usize, enemy: bool) -> Team {
        let own = self.seats[seat].team;
        match (own, enemy) {
            (own, false) => own,
            (Team::Radiant, true) => Team::Dire,
            (_, true) => Team::Radiant,
        }
    }

    /// Takes a seat's hero up so many levels, to the cap at most, by granting the experience the
    /// levels are worth. Their points are left for whoever asked for the levels to spend, while
    /// anything can take them.
    fn raise_levels(&mut self, seat: usize, count: u8, events: &mut Vec<Event>) {
        let level = self.seats[seat].level;
        let wanted = level.saturating_add(count).min(rules::HERO_MAX_LEVEL);
        if wanted <= level {
            return;
        }
        let needed = rules::XP_THRESHOLDS[usize::from(wanted - 1)] - self.seats[seat].xp;
        self.raise_xp(
            seat,
            needed.max(0),
            crate::game::AbilityBook::auto_attribute_bonus,
            events,
        );
    }

    /// Resets per-unit internal passive cooldowns, charge timers, and charge pools on `-refresh`
    /// / `RefreshHero`.
    fn refresh_unit_internal_cooldowns(&mut self, unit: Entity) {
        self.refresh_ability_charges(unit);
        self.item_proc_counters
            .echo_cooldowns
            .retain(|&(e, _)| e != unit);
        self.item_proc_counters
            .spell_proc_cooldowns
            .retain(|&(e, _, _)| e != unit);
        self.razor.storm_surge_cds.retain(|c| c.owner != unit);
        self.gyrocopter.side_gunners.retain(|c| c.owner != unit);
        if let Some(on_it) = self.modifiers.get_mut(unit) {
            for held in on_it.iter_mut() {
                if let dotaoss_core::ModifierKind::CounterHelix { ready_tick, .. } = &mut held.kind
                {
                    *ready_tick = 0;
                }
            }
        }
    }

    /// Dota's `-refresh`: every hero and illusion of both sides with full
    /// pools and nothing on cooldown, every seat's item waits gone, and both
    /// Glyphs ready. Buyback stays as it is: Dota's refresh calls none of
    /// its setters.
    fn refresh_unit_spells(&mut self, unit: Entity) {
        if let Some(book) = self.abilities.get_mut(unit) {
            for slot in book.slots.iter_mut() {
                slot.cooldown = 0;
            }
        }
        if let Some(bag) = self.inventory.get_mut(unit) {
            for stack in bag.every_stack_mut() {
                refresh_item_stack(stack);
            }
        }
        self.refresh_unit_internal_cooldowns(unit);
    }

    fn refresh_all(&mut self) {
        let heroes: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&entity| self.kind.get(entity) == Some(&UnitKind::Hero))
            .collect();
        for unit in heroes {
            self.fill_pools(unit);
            self.refresh_unit_spells(unit);
        }
        for seat in &mut self.seats {
            seat.item_clocks.clear();
        }
        self.body_item_clocks = crate::engine::SparseTable::new();
        let now = self.tick;
        for glyph in &mut self.glyphs {
            let mut held = glyph.held(now);
            if held.charges < rules::GLYPH_MAX_CHARGES {
                held.next_charge = Some(now);
            }
            glyph.keep(held);
            glyph.usable_at = now;
        }
        self.refresh_scans();
    }

    /// A hero's spells and items made ready and its pools filled, as asked.
    pub(crate) fn refresh_hero(&mut self, hero: Entity, spells: bool, health: bool) {
        if health {
            self.fill_pools(hero);
        }
        if spells {
            self.refresh_unit_spells(hero);
            if let Some(seat) = self.seats.iter_mut().find(|seat| seat.unit == Some(hero)) {
                seat.item_clocks.clear();
            }
            self.body_item_clocks.remove(hero);
        }
    }

    /// Puts an item into the hero's bag for nothing, or into the stash when
    /// the bag has no room. Told of as a purchase.
    pub fn hand_out(&mut self, seat: usize, item: ItemId, events: &mut Vec<Event>) {
        let owner = self.seats[seat].slot;
        if let Some(grant) = dotaoss_core::item_def(item)
            .and_then(|def| def.permanent)
            .filter(|grant| {
                matches!(
                    grant.on,
                    dotaoss_core::UpgradeOn::Purchase | dotaoss_core::UpgradeOn::Assemble
                )
            })
        {
            if grant.upgrade.held(self.seats[seat].upgrades) {
                return;
            }
            if let Some(unit) = self.seats[seat].unit
                && self.numbered_upgrade_options_of(unit) == 0
                && self.grant_upgrade_on(unit, grant.upgrade)
            {
                self.sync_shard_abilities();
                self.settle();
                events.push(Event::Fact {
                    kind: EventKind::ItemBought { slot: owner, item },
                    visible_to: EventVisibility::OneTeam(self.seats[seat].team),
                    gold_hidden_from: None,
                    source_told_to: EventVisibility::Everyone,
                });
                return;
            }
        }
        // An item no shop sells (a lotus, Cheese) comes as it does from a
        // drop: the cheat hands out anything the catalog knows.
        let Some(stack) = ItemStack::bought(item, owner, self.tick).or_else(|| {
            dotaoss_core::item_def(item)
                .map(|def| ItemStack::granted(item, owner, self.tick, def.charges))
        }) else {
            return;
        };
        let in_hand = self.seats[seat].unit.is_some_and(|unit| {
            self.take_in_at_once(unit, item, None)
                || self
                    .inventory
                    .get_mut(unit)
                    .is_some_and(|bag| bag.receive(stack))
        });
        if !in_hand && !self.seats[seat].stash.receive(stack) {
            return;
        }
        events.push(Event::Fact {
            kind: EventKind::ItemBought { slot: owner, item },
            visible_to: EventVisibility::OneTeam(self.seats[seat].team),
            gold_hidden_from: None,
            source_told_to: EventVisibility::Everyone,
        });
    }

    /// Dota's `-respawn`: a fallen hero stands up now where a respawn stands
    /// it (its fountain, or where it fell on a map that raises heroes so); a
    /// standing one is moved to its fountain with its pools full. What a buyback left
    /// its next death owing is owed no more: Dota's respawn clears it.
    fn respawn_now(&mut self, seat: usize) {
        self.seats[seat].buyback.respawn_penalty = 0;
        match self.seats[seat].unit {
            _ if self.seats[seat].dead() => self.respawn(seat),
            None => {}
            Some(unit) => {
                let fountain = fountain_landing_aim(self.map, self.seats[seat].team);
                let Some(at) = self.open_landing_for(unit, fountain) else {
                    return;
                };
                self.move_unit_to(unit, at);
                self.fill_pools(unit);
            }
        }
    }

    /// Moves a unit to a spot at once, its walk and its orders let go.
    pub fn move_unit_to(&mut self, unit: Entity, at: Vec2) {
        self.place_unit(unit, at, dotaoss_proto::RelocationCause::Placed);
        self.forget_walk(unit);
        self.queue.remove(unit);
        self.waiting.remove(unit);
        let default_order = if self.seats.iter().any(|s| s.created && s.unit == Some(unit)) {
            UnitOrder::Stand
        } else {
            UnitOrder::Idle
        };
        self.set_order(unit, default_order);
        self.settle();
    }

    /// A hero no player drives, on a seat of its own made for it: it stands
    /// where it is put, at level one, and earns as a seat does. It has no
    /// courier.
    pub fn create_hero(&mut self, hero: dotaoss_proto::HeroId, team: Team, at: Vec2) {
        // The lowest place no seat holds: one a removed hero left is taken again, so the
        // places stay within the seats a match may hold.
        let free = (0..dotaoss_proto::MAX_SEATS as u8)
            .filter_map(SlotId::new)
            .find(|slot| !self.seats.iter().any(|seat| seat.slot == *slot))
            .ok_or(Drift::new("a hero is created with every seat taken"));
        let Some(slot) = self.heed(free) else {
            return;
        };
        let mut seat = Seat::new(slot, team, hero, 0, rules::STASH_SLOTS);
        seat.created = true;
        let unit = self.spawn_hero(team, at, slot, hero);
        self.set_order(unit, UnitOrder::Stand);
        seat.unit = Some(unit);
        let at_index = self.seats.partition_point(|held| held.slot < slot);
        self.seats.insert(at_index, seat);
        if self.neutral_crafting.enabled {
            let crafting = &mut self.neutral_crafting.seats;
            crafting.insert(
                at_index.min(crafting.len()),
                crate::game::NeutralCraftingSeat::default(),
            );
            self.ensure_neutral_offers();
        }
        debug_assert!(
            self.seats
                .windows(2)
                .all(|pair| pair[0].slot < pair[1].slot),
            "seats stay sorted by slot"
        );
        self.settle();
        self.tell_unit_spawned(unit, None, None);
    }

    /// Dota's `-killcreeps`: the creeps of a side, the neutrals or all of
    /// them taken off the map, with no bounty and nothing done on their
    /// death.
    fn kill_creeps(&mut self, which: CreepSide) {
        let doomed: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&entity| {
                let lane = matches!(
                    self.kind.get(entity),
                    Some(
                        UnitKind::CreepMelee
                            | UnitKind::CreepFlagbearer
                            | UnitKind::CreepRanged
                            | UnitKind::CreepSiege
                    )
                );
                let neutral = self.kind.get(entity) == Some(&UnitKind::CreepNeutral);
                let team = self.team.get(entity).copied();
                match which {
                    CreepSide::Radiant => lane && team == Some(Team::Radiant),
                    CreepSide::Dire => lane && team == Some(Team::Dire),
                    CreepSide::Neutral => neutral,
                    CreepSide::All => lane || neutral,
                }
            })
            .collect();
        for creep in doomed {
            self.despawn(creep);
        }
        self.settle();
    }

    /// Dota's `-startgame`: the pregame ends now, the game clock moved on to
    /// the horn on the next tick, and what waits on the game clock (the
    /// Glyph's first use, the seats' first scroll) moved on with it.
    fn start_game(&mut self) {
        let next = self.clock().saturating_add(1);
        let horn = self.schedule().horn;
        if next >= horn {
            return;
        }
        let ahead = horn - next;
        self.clock_shift.game = self
            .clock_shift
            .game
            .saturating_add(dotaoss_proto::Ticks::new(ahead));
        self.advance_shop_stock(ahead);
        for glyph in &mut self.glyphs {
            if let Some(due) = &mut glyph.next_charge {
                *due = due.saturating_sub(ahead);
            }
            glyph.usable_at = glyph.usable_at.saturating_sub(ahead);
        }
        for seat in &mut self.seats {
            for (_, left) in &mut seat.item_clocks {
                *left = left.saturating_sub(ahead);
            }
        }
        let bodies: Vec<Entity> = self.body_item_clocks.iter().map(|(body, _)| body).collect();
        for body in bodies {
            if let Some(clocks) = self.body_item_clocks.get_mut(body) {
                clocks.0.retain_mut(|(_, left)| {
                    *left = left.saturating_sub(ahead);
                    *left > 0
                });
                if clocks.0.is_empty() {
                    self.body_item_clocks.remove(body);
                }
            }
        }
    }

    fn reset_ability_book(&mut self, unit: Entity, slot: SlotId, hero: HeroId) {
        let epoch = self
            .abilities
            .get(unit)
            .map_or(0, crate::game::AbilityBook::layout_epoch);
        let mut book = self.fresh_hero_book_for(slot, hero);
        book.inherit_layout_epoch(epoch, self.layout_view_tick());
        self.abilities.insert(unit, book);
    }

    /// Demo Hero's Reset Hero: the seat's hero starts over where it stands
    /// (or at its fountain when absent), at level one with the starting gold,
    /// nothing carried or stashed and nothing learned.
    fn reset_hero(&mut self, seat: usize) {
        let (slot, team, hero) = (
            self.seats[seat].slot,
            self.seats[seat].team,
            self.seats[seat].hero,
        );
        let def = hero_def(hero).map_or(&HERO, |def| def.unit);
        let body = crate::game::LandingBody::of_def(def, team);
        let aim = self.seats[seat]
            .unit
            .and_then(|u| self.pos(u))
            .unwrap_or_else(|| fountain_landing_aim(self.map, team));
        let Some(at) = self.open_landing_as(body, aim) else {
            return;
        };
        self.reset_seat_progress(seat, slot, team, hero);
        // The same hero starts over: nothing learned, carried or worn.
        let Some(unit) = self.seats[seat].unit else {
            self.clear_neutral_items_rt_slot(slot);
            let unit = self.spawn_hero(team, at, slot, hero);
            if self.seats[seat].created {
                self.set_order(unit, UnitOrder::Stand);
            }
            self.seats[seat].unit = Some(unit);
            self.settle();
            return;
        };
        self.teardown_specialist(unit, crate::game::TeardownReason::Reset);
        self.detach_body(unit);
        self.teardown_unit_combat_state(unit, crate::game::TeardownReason::Reset);
        let mut changes = super::restoration::Changes::of(self.modifiers.get(unit));
        if let Some(on_it) = self.modifiers.get(unit) {
            for held in on_it.active() {
                changes.note(held.kind);
            }
        }
        self.prd.remove(unit);
        self.level.insert(unit, Level(1));
        self.reset_ability_book(unit, slot, hero);
        let mut bag = Inventory::of_hero(slot, self.tick);
        if self.has_ability_or_innate(unit, dotaoss_proto::AbilityId::GRIS_GRIS) {
            super::gear::place_innate_neutral(
                &mut bag,
                crate::game::ItemStack::granted(
                    dotaoss_proto::ItemId::GRISGRIS,
                    slot,
                    self.tick,
                    1,
                ),
            );
        }
        self.inventory.insert(unit, bag);
        let worn = def
            .innate
            .iter()
            .map(|&kind| crate::game::Modifier::new(kind, Some(unit), None, None))
            .collect();
        self.modifiers.insert(unit, Modifiers::from_vec(worn));
        self.refresh_restoration(unit, changes);
        if let Some(courier) = self.seats[seat].courier {
            self.remove_modifiers_where(courier, crate::game::RemovalReason::Teardown, |held| {
                held.kind == dotaoss_core::ModifierKind::Flying
            });
            self.set_level(courier, 1);
            self.errand.insert(courier, crate::game::Errand::None);
            self.inventory
                .insert(courier, Inventory::empty(dotaoss_proto::COURIER_ITEM_SLOTS));
        }
        self.raise_fallen_hero(seat, at);
    }

    pub fn reset_seat_progress(&mut self, seat: usize, slot: SlotId, team: Team, hero: HeroId) {
        let mut fresh = Seat::new(slot, team, hero, rules::STARTING_GOLD, rules::STASH_SLOTS);
        let old = &self.seats[seat];
        fresh.unit = old.unit;
        fresh.created = old.created;
        fresh.invulnerable = old.invulnerable;
        fresh.no_auto_attack = old.no_auto_attack;
        fresh.courier = old.courier;
        fresh.courier_left = old.courier_left;
        fresh.kills = old.kills;
        fresh.deaths = old.deaths;
        fresh.assists = old.assists;
        fresh.last_hits = old.last_hits;
        fresh.denies = old.denies;
        fresh.hero_damage = old.hero_damage;
        fresh.structure_damage = old.structure_damage;
        self.seats[seat] = fresh;
        self.drafted_kits.clear_talent_gold(slot);
        self.recent_teleports.0.retain(|entry| entry.seat != slot);
        if self.neutral_crafting.enabled
            && let Some(nc) = self.neutral_crafting.seats.get_mut(seat)
        {
            *nc = crate::game::NeutralCraftingSeat::default();
            self.ensure_neutral_offers();
        }
    }

    /// Dota's Hero Demo's Remove: a seat a cheat created leaves the match, its hero and every
    /// unit it drives taken off the map with nothing done on their death. The seats after it
    /// close up, and what remembered it by place forgets it.
    pub fn remove_created_seat(&mut self, index: usize) {
        let created = self
            .seats
            .get(index)
            .filter(|seat| seat.created)
            .map(|seat| (seat.slot, seat.unit))
            .ok_or(Drift::new("a seat no cheat created is to be removed"));
        let Some((slot, unit)) = self.heed(created) else {
            return;
        };
        let mut driven: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&entity| self.owner.get(entity) == Some(&slot))
            .collect();
        if let Some(hero) = unit
            && !driven.contains(&hero)
        {
            driven.push(hero);
        }
        for unit in driven {
            if !self.entities.contains(unit) {
                continue;
            }
            self.despawn(unit);
        }
        self.seats.remove(index);
        self.item_proc_counters
            .aeon_procs
            .retain(|proc| proc.slot != slot);
        self.clear_neutral_items_rt_slot(slot);
        if index < self.neutral_crafting.seats.len() {
            self.neutral_crafting.seats.remove(index);
        }
        for seat in &mut self.seats {
            seat.hurt_by.retain(|hurt| hurt.by != slot);
        }
        self.recent_teleports.0.retain(|entry| entry.seat != slot);
        // Ground items owned by the removed seat leave with it; stacks of its ownership held
        // by another unit become that holder's so a new hero reusing the slot inherits nothing.
        let ground_loot: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&entity| {
                self.loot
                    .get(entity)
                    .is_some_and(|loot| loot.0.owner == slot)
            })
            .collect();
        for loot in ground_loot {
            self.loot.remove(loot);
            self.despawn(loot);
        }
        let holders: Vec<(Entity, SlotId)> = self
            .entities
            .iter()
            .filter_map(|entity| Some((entity, *self.owner.get(entity)?)))
            .collect();
        for (holder, holder_slot) in holders {
            if let Some(bag) = self.inventory.get_mut(holder) {
                for stack in bag.every_stack_mut() {
                    if stack.owner == slot {
                        stack.owner = holder_slot;
                        stack.for_sale = false;
                    }
                }
            }
        }
        for seat in &mut self.seats {
            for stack in seat.stash.every_stack_mut() {
                if stack.owner == slot {
                    stack.owner = seat.slot;
                    stack.for_sale = false;
                }
            }
        }
        self.settle();
    }

    /// The learning of Dota's Hero Demo's Level Max: every ability a point raises goes up, a
    /// level at a time in slot order, until no point or no level is left, and the points left go
    /// into the Attribute Bonus.
    fn learn_all(&mut self, hero: Entity) {
        let slots = self.abilities.get(hero).map_or(0, |book| book.slots.len());
        // Each pass raises some slot or ends; no slot rises more than its cap.
        for _ in 0..usize::from(rules::HERO_MAX_LEVEL) {
            let mut raised = false;
            for slot in 0..slots {
                raised |= self.learn(hero, slot);
            }
            if !raised {
                break;
            }
        }
        // What no ability can take goes into the Attribute Bonus, as a level's point does by
        // itself in a match: Level Max is the whole of the hero's learning.
        for _ in 0..rules::ATTRIBUTE_BONUS_MAX_LEVEL {
            if !self.learn_attribute_bonus(hero) {
                break;
            }
        }
        self.settle();
    }

    /// One level more of the ability in `slot`, as a point would give it but without the point or
    /// the hero level it waits for; the abilities that learn together rise together.
    fn raise_ability(&mut self, hero: Entity, slot: usize) {
        let Some(book) = self.abilities.get_mut(hero) else {
            return;
        };
        if !book.can_raise_slot(slot) {
            return;
        }
        let Some(learned) = book.raise_slot(slot) else {
            return;
        };
        book.free_levels = book.free_levels.saturating_add(1);
        self.sync_shard_abilities();
        self.after_learning(hero, learned);
        self.settle();
    }

    /// Every point a hero spent comes back: what it learned of its own abilities stands at
    /// nothing again, the Attribute Bonus too, and its talents are untaken. What its level
    /// grants it keeps. Any toggle of an unlearned ability goes off, and any cast or channel
    /// of one is cancelled before its level is zeroed.
    fn unlearn_all(&mut self, hero: Entity) {
        let Some(held_ids): Option<Vec<dotaoss_proto::AbilityId>> = self
            .abilities
            .get(hero)
            .map(|book| book.slots.iter().map(|s| s.id).collect())
        else {
            return;
        };
        let unlearned = |id: dotaoss_proto::AbilityId| {
            held_ids.contains(&id)
                && !dotaoss_core::ABILITIES[usize::from(id.0)].every_unit
                && !crate::game::is_non_learnable_extra_ability(id)
                && dotaoss_core::ability_def(id).is_some_and(|def| {
                    def.granted_at.is_none() && !def.granted_by_shard && !def.granted_by_scepter
                })
        };
        if unlearned(dotaoss_proto::AbilityId::ROT) {
            self.rot_goes_out(hero);
        }
        if unlearned(dotaoss_proto::AbilityId::VOODOO_RESTORATION) {
            self.voodoo_restoration_off(hero);
        }
        self.death_prophet
            .charges
            .retain(|c| !(c.owner == hero && unlearned(c.ability)));
        if unlearned(dotaoss_proto::AbilityId::POUNCE) {
            self.slark.pounce_charges.retain(|c| c.unit != hero);
        }
        if unlearned(dotaoss_proto::AbilityId::SHRAPNEL) {
            self.sniper.shrapnel_charges.retain(|c| c.owner != hero);
        }
        if let Some(crate::game::ActionState::CastAbility { slot, .. }) =
            self.action.get(hero).map(|action| action.state)
            && unlearned(self.ability_in(hero, slot))
        {
            self.cancel_action(hero);
        }
        // A cast still being walked to would otherwise carry the hero on to its target; an immediate
        // cast needs no clearing, for it is refused at level zero when it goes off.
        let clear_pending = self
            .orders
            .get(hero)
            .and_then(|orders| orders.pending)
            .is_some_and(|cast| {
                matches!(
                    cast,
                    crate::game::PendingCast::Ability { slot, .. }
                        if unlearned(self.ability_in(hero, slot))
                )
            });
        if clear_pending && let Some(orders) = self.orders.get_mut(hero) {
            orders.pending = None;
        }
        let Some(book) = self.abilities.get_mut(hero) else {
            return;
        };
        // The hero's own abilities alone: what the map lends every unit (an objective's
        // interaction) is no learning.
        let edda_skill = book.edda_skill;
        for held in book.slots.iter_mut() {
            if unlearned(held.id) {
                held.level = u8::from(edda_skill == Some(dotaoss_core::learn_group(held.id)));
            }
        }
        book.attribute_bonus = 0;
        book.free_levels = 0;
        book.talents = dotaoss_proto::Talents::default();
        self.sync_shard_abilities();
        self.settle();
    }

    /// The unit a modifier cheat lands on: the one it names, else the one
    /// the order is for.
    pub fn cheat_target(&self, unit: Entity, target: Target) -> Result<Entity, RejectReason> {
        match target {
            Target::None => Ok(unit),
            Target::Unit(id) => {
                let mark = self.of_wire(id).ok_or(RejectReason::UnknownTarget)?;
                if self.def.get(mark).is_none() {
                    return Err(RejectReason::UnknownTarget);
                }
                Ok(mark)
            }
            Target::Pos(_) | Target::Vector { .. } | Target::VectorUnit { .. } => {
                Err(RejectReason::WrongTargetKind)
            }
        }
    }
}

/// Clears item cooldowns, backpack mute, and recharge timers, and refills charge-restoring
/// items (such as Hand of Midas) to their maximum charges for `-refresh` / hero refresh cheats.
fn refresh_item_stack(stack: &mut ItemStack) {
    stack.cooldown = 0;
    stack.mute = 0;
    stack.recharge_left = 0;
    if let Some(def) = dotaoss_core::item_def(stack.id)
        && def.max_charges > 0
        && def.charge_restore_ticks > 0
        && def.charge_barrier.is_none()
    {
        stack.charges = def.max_charges;
    }
}
