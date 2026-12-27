//! Tormentor (`npc_dota_miniboss`) lifecycle, Unyielding Shield, Reflect,
//! The Shining (`miniboss_radiance`), Alleviation (`miniboss_alleviation`), and death rewards.

use dotaoss_core::{
    BarrierKind, Dispel, HeroUpgrade, ModFlags, ModifierKind, TORMENTOR,
    TORMENTOR_ALL_SHARDED_GOLD, TORMENTOR_ALLEVIATION_DURATION_TICKS,
    TORMENTOR_ALLEVIATION_LINGER_TICKS, TORMENTOR_ALLEVIATION_RADIUS,
    TORMENTOR_REFLECT_ILLUSION_MULT, TORMENTOR_REFLECT_RADIUS, TORMENTOR_RELOCATE_DELAY_TICKS,
    TORMENTOR_RESPAWN_TICKS, TORMENTOR_SHINING_ACTIVE_TICKS, TORMENTOR_SHINING_INTERVAL_TICKS,
    TORMENTOR_SHINING_RADIUS, TORMENTOR_SPAWN_AFTER_HORN, rules, time_of_day, tormentor_intervals,
    tormentor_kill_gold, tormentor_reflect_permille, tormentor_shield_cap_fixed,
    tormentor_shield_regen_per_sec, tormentor_shining_pulse_pool,
};
use dotaoss_proto::{
    AbilityId, DamageKind, EffectId, EventKind, Fixed, Inflictor, ItemId, ObjectiveKind,
    RelocationCause, SlotId, Team, UnitKind, Vec2,
};

use crate::engine::{Entity, Fnv, StateHash};
use crate::game::{
    AbilityBook, AbilityState, Event, EventVisibility, GoldPool, Hit, ItemStack, Landed, Modifier,
    RemovalReason, TeardownReason, World,
};

const TORMENTOR_SHINING_PULSE_TICKS: u8 = TORMENTOR_SHINING_INTERVAL_TICKS as u8;
const TORMENTOR_SHINING_LINGER_TICKS: u8 = rules::AURA_LINGER_TICKS as u8;
const _: () = assert!(
    TORMENTOR_SHINING_INTERVAL_TICKS > 0 && TORMENTOR_SHINING_INTERVAL_TICKS <= u8::MAX as u32
);
const _: () = assert!(rules::AURA_LINGER_TICKS > 0 && rules::AURA_LINGER_TICKS <= u8::MAX as u32);

/// Post-death Alleviation ground emitter (`15 s` at the Tormentor's death spot).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AlleviationZone {
    pub at: Vec2,
    pub ticks_left: u16,
}

/// Match-scoped Tormentor state. Emits zero bytes to `StateHash` while untouched.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TormentorState {
    pub spawned: bool,
    pub unit: Option<Entity>,
    pub home: Vec2,
    pub pending_relocation: Option<(Vec2, u32)>,
    pub falls: u32,
    pub respawn_at: u32,
    pub last_cap: Fixed,
    pub shield_frac: Fixed,
    pub shining_left: u16,
    /// Remaining aura linger ticks (`0.5 s`) after `shining_left` ends; delivers 2 final pulses.
    pub shining_linger: u8,
    /// Ticks until the next Shining pulse; combat renewals keep the running cadence.
    pub shining_pulse_in: u8,
    pub alleviations: [AlleviationZone; 2],
}

impl TormentorState {
    pub fn is_idle(&self) -> bool {
        *self == Self::default()
    }
}

impl StateHash for TormentorState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if *self != Self::default() {
            fnv.u8(0xb0);
            self.spawned.state_hash(fnv);
            self.unit.state_hash(fnv);
            self.home.state_hash(fnv);
            match self.pending_relocation {
                None => fnv.u8(0),
                Some((to, at)) => {
                    fnv.u8(1);
                    to.state_hash(fnv);
                    at.state_hash(fnv);
                }
            }
            self.falls.state_hash(fnv);
            self.respawn_at.state_hash(fnv);
            self.last_cap.state_hash(fnv);
            self.shield_frac.state_hash(fnv);
            self.shining_left.state_hash(fnv);
            self.shining_linger.state_hash(fnv);
            self.shining_pulse_in.state_hash(fnv);
            for zone in &self.alleviations {
                zone.at.state_hash(fnv);
                zone.ticks_left.state_hash(fnv);
            }
        }
    }
}

#[cfg(any(test, feature = "testing"))]
impl crate::engine::Specimen for TormentorState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            spawned: true,
            unit: Some(crate::engine::Specimen::high()),
            home: crate::engine::Specimen::high(),
            pending_relocation: Some((crate::engine::Specimen::high(), 27_102)),
            falls: 2,
            respawn_at: 18_000,
            last_cap: Fixed::from_int(4750),
            shield_frac: Fixed::from_ratio(1, 2),
            shining_left: 300,
            shining_linger: 15,
            shining_pulse_in: 6,
            alleviations: [
                AlleviationZone {
                    at: crate::engine::Specimen::high(),
                    ticks_left: 450,
                },
                AlleviationZone::default(),
            ],
        }
    }
}

impl World {
    /// Spawns, schedules 102-tick Day/Night relocation, ticks shield/Shining, and runs Alleviation.
    pub fn tick_tormentor(&mut self) {
        if !self.objectives.has(ObjectiveKind::Tormentor) {
            return;
        }
        self.tick_tormentor_alleviation();
        let Some([day_chasm, night_chasm]) = self.map.tormentor_chasms else {
            return;
        };
        let clock = self.clock();
        let schedule = self.schedule();
        let desired = if time_of_day(clock, schedule).night {
            night_chasm
        } else {
            day_chasm
        };
        if let Some(unit) = self.tormentor.unit {
            if !self.alive(unit) {
                self.clear_live_tormentor();
                return;
            }
            self.step_tormentor_relocation(unit, desired);
            self.regen_tormentor_shield(unit, clock, schedule);
            self.tick_tormentor_shining(unit, clock, schedule);
            return;
        }
        let due_at = if !self.tormentor.spawned {
            schedule.horn + TORMENTOR_SPAWN_AFTER_HORN
        } else {
            self.tormentor.respawn_at
        };
        if clock >= due_at {
            let prev_desired = if time_of_day(clock.saturating_sub(1), schedule).night {
                night_chasm
            } else {
                day_chasm
            };
            let spawn_at = if clock == due_at && clock >= schedule.horn && prev_desired != desired {
                prev_desired
            } else {
                desired
            };
            self.spawn_tormentor_at(spawn_at, clock, schedule);
            if desired != spawn_at {
                let at = self.tick.saturating_add(TORMENTOR_RELOCATE_DELAY_TICKS);
                self.tormentor.pending_relocation = Some((desired, at));
            }
        }
    }

    fn step_tormentor_relocation(&mut self, unit: Entity, desired: Vec2) {
        if desired == self.tormentor.home {
            self.tormentor.pending_relocation = None;
            return;
        }
        let relocate_at = match self.tormentor.pending_relocation {
            Some((target, at)) if target == desired => at,
            _ => {
                let at = self.tick.saturating_add(TORMENTOR_RELOCATE_DELAY_TICKS);
                self.tormentor.pending_relocation = Some((desired, at));
                at
            }
        };
        if self.tick >= relocate_at {
            self.relocate_tormentor(unit, desired);
        }
    }

    fn spawn_tormentor_at(&mut self, at: Vec2, clock: u32, schedule: rules::Schedule) {
        let unit = self.spawn_body(&TORMENTOR, Team::Neutral, at);
        self.give_hull(unit, &TORMENTOR);
        let passive = |id| AbilityState {
            id,
            level: 1,
            cooldown: 0,
            auto_cast: false,
        };
        self.abilities.insert(
            unit,
            AbilityBook {
                tree: None,
                talent_keys: None,
                talents: dotaoss_proto::Talents::default(),
                attribute_bonus: 0,
                free_levels: 0,
                edda_skill: None,
                layout: Default::default(),
                aoe_kept: Vec::new(),
                slots: vec![
                    passive(AbilityId::MINIBOSS_UNYIELDING_SHIELD),
                    passive(AbilityId::MINIBOSS_REFLECT),
                    passive(AbilityId::MINIBOSS_RADIANCE),
                    passive(AbilityId::MINIBOSS_ALLEVIATION),
                ],
            },
        );
        let cap = tormentor_shield_cap_fixed(clock, schedule);
        let whole = cap.to_int().max(0);
        self.put_modifier(
            unit,
            Modifier::new(
                ModifierKind::Barrier {
                    effect: EffectId::MINIBOSS_UNYIELDING_SHIELD,
                    dispel: Dispel::No,
                    kind: BarrierKind::All,
                    remaining: whole,
                },
                Some(unit),
                Some(Inflictor::Ability(AbilityId::MINIBOSS_UNYIELDING_SHIELD)),
                None,
            ),
        );
        self.put_modifier(
            unit,
            Modifier::from_delta(
                ModifierKind::state(EffectId::MINIBOSS_REFLECT, ModFlags::NONE),
                Some(unit),
                Some(Inflictor::Ability(AbilityId::MINIBOSS_REFLECT)),
                None,
            ),
        );
        self.tormentor.spawned = true;
        self.tormentor.unit = Some(unit);
        self.tormentor.home = at;
        self.tormentor.pending_relocation = None;
        self.tormentor.last_cap = cap;
        self.tormentor.shield_frac = cap - Fixed::from_int(whole);
        self.tormentor.shining_left = 0;
        self.tormentor.shining_linger = 0;
        self.tormentor.shining_pulse_in = 0;
        self.tormentor_known_alive = [false, false];
        self.ensure_stats(unit);
    }

    fn relocate_tormentor(&mut self, unit: Entity, to: Vec2) {
        self.tormentor.home = to;
        self.tormentor.pending_relocation = None;
        self.place_unit(unit, to, RelocationCause::Placed);
        self.call_off_aims(unit, |_| true);
        self.disjoint_tracking_projectiles(unit);
    }

    fn regen_tormentor_shield(&mut self, unit: Entity, clock: u32, schedule: rules::Schedule) {
        let new_cap = tormentor_shield_cap_fixed(clock, schedule);
        let cap_growth = Fixed {
            raw: new_cap
                .raw
                .saturating_sub(self.tormentor.last_cap.raw)
                .max(0),
        };
        self.tormentor.last_cap = new_cap;
        let per_sec = tormentor_shield_regen_per_sec(tormentor_intervals(clock, schedule));
        let step_raw = (i64::from(per_sec).saturating_mul(i64::from(Fixed::ONE.raw))
            / i64::from(rules::TICKS_PER_SECOND))
        .clamp(0, i64::from(i32::MAX)) as i32;
        let step = Fixed {
            raw: cap_growth.raw.saturating_add(step_raw),
        };
        let frac = self.tormentor.shield_frac;
        if let Some(mods) = self.modifiers.get_mut(unit)
            && let Some(remaining) = mods.iter_mut().find_map(|held| {
                if held.ticks_left != Some(0)
                    && let ModifierKind::Barrier {
                        effect: EffectId::MINIBOSS_UNYIELDING_SHIELD,
                        ref mut remaining,
                        ..
                    } = held.kind
                {
                    Some(remaining)
                } else {
                    None
                }
            })
        {
            let (whole, next_frac) = advance_shield_fixed(*remaining, frac, step, new_cap);
            *remaining = whole;
            self.tormentor.shield_frac = next_frac;
            return;
        }
        let (whole, next_frac) = advance_shield_fixed(0, frac, step, new_cap);
        self.tormentor.shield_frac = next_frac;
        if whole > 0 {
            self.put_modifier(
                unit,
                Modifier::new(
                    ModifierKind::Barrier {
                        effect: EffectId::MINIBOSS_UNYIELDING_SHIELD,
                        dispel: Dispel::No,
                        kind: BarrierKind::All,
                        remaining: whole,
                    },
                    Some(unit),
                    Some(Inflictor::Ability(AbilityId::MINIBOSS_UNYIELDING_SHIELD)),
                    None,
                ),
            );
        }
    }

    /// Returns true if `unit` is a live, vulnerable, in-world Radiant/Dire body eligible for Tormentor effects.
    fn tormentor_body_eligible(&self, unit: Entity) -> bool {
        self.alive(unit)
            && matches!(self.team.get(unit), Some(Team::Radiant | Team::Dire))
            && !self
                .stats
                .get(unit)
                .is_none_or(|s| s.invulnerable || s.out_of_world)
    }

    /// Eligible Radiant/Dire body for Tormentor AoE checks (alive, vulnerable, in-world, within `reach + hull`).
    fn tormentor_unit_in_reach(&self, center: Vec2, reach: Fixed, unit: Entity) -> bool {
        self.tormentor_body_eligible(unit)
            && self.pos(unit).is_some_and(|at| {
                let hull = self.hull.get(unit).map_or(Fixed::ZERO, |h| h.bound);
                center.within(at, reach + hull)
            })
    }

    fn tick_tormentor_shining(&mut self, unit: Entity, clock: u32, schedule: rules::Schedule) {
        if self.tormentor.shining_left > 0 {
            self.tormentor.shining_left -= 1;
            if self.tormentor.shining_left == 0 {
                self.tormentor.shining_linger = TORMENTOR_SHINING_LINGER_TICKS;
            }
        } else {
            if self.has_effect(unit, EffectId::MINIBOSS_RADIANCE) {
                self.remove_effect(unit, RemovalReason::Expired, EffectId::MINIBOSS_RADIANCE);
            }
            if self.tormentor.shining_linger == 0 {
                return;
            }
            self.tormentor.shining_linger -= 1;
        }
        self.tormentor.shining_pulse_in -= 1;
        if self.tormentor.shining_pulse_in > 0 {
            return;
        }
        self.tormentor.shining_pulse_in = TORMENTOR_SHINING_PULSE_TICKS;
        let Some(center) = self.pos(unit) else {
            return;
        };
        let reach = rules::units(TORMENTOR_SHINING_RADIUS);
        let targets: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&other| {
                other != unit
                    && self.tormentor_unit_in_reach(center, reach, other)
                    && self.struck_by_area_spells(other)
            })
            .collect();
        if targets.is_empty() {
            return;
        }
        let pool = tormentor_shining_pulse_pool(tormentor_intervals(clock, schedule));
        let share_raw = (i64::from(pool.raw) / targets.len() as i64) as i32;
        if share_raw <= 0 {
            return;
        }
        for target in targets {
            self.hits.push_back(
                Hit::spell_damage(
                    Some(unit),
                    dotaoss_core::Credit::Ability(AbilityId::MINIBOSS_RADIANCE),
                    target,
                    Fixed { raw: share_raw },
                    DamageKind::Magical,
                )
                .unamplified(),
            );
        }
    }

    fn tick_tormentor_alleviation(&mut self) {
        let mut centers = [None, None];
        for (slot, zone) in self.tormentor.alleviations.iter_mut().enumerate() {
            if zone.ticks_left > 0 {
                centers[slot] = Some(zone.at);
                zone.ticks_left -= 1;
                if zone.ticks_left == 0 {
                    zone.at = Vec2::ZERO;
                }
            }
        }
        for center in centers.into_iter().flatten() {
            self.apply_alleviation_at(center);
        }
    }

    fn apply_alleviation_at(&mut self, center: Vec2) {
        let reach = rules::units(TORMENTOR_ALLEVIATION_RADIUS);
        let targets: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&u| {
                self.struck_by_area_spells(u) && self.tormentor_unit_in_reach(center, reach, u)
            })
            .collect();
        let inf = Some(Inflictor::Ability(AbilityId::MINIBOSS_ALLEVIATION));
        for target in targets {
            let had = self.has_effect(target, EffectId::MINIBOSS_ALLEVIATION_ACTIVE);
            self.put_modifier(
                target,
                Modifier::from_delta(
                    ModifierKind::state(EffectId::MINIBOSS_ALLEVIATION_ACTIVE, ModFlags::NONE),
                    None,
                    inf,
                    Some(TORMENTOR_ALLEVIATION_LINGER_TICKS),
                ),
            );
            if !had {
                self.ensure_stats(target);
            }
        }
    }

    /// Activates The Shining and reflects incoming non-removal, non-reflected damage.
    #[inline(never)]
    pub fn on_damage_tormentor(&mut self, felt: &[Landed]) {
        let Some(tormentor) = self.tormentor.unit else {
            return;
        };
        let intervals = tormentor_intervals(self.clock(), self.schedule());
        let permille = tormentor_reflect_permille(intervals, self.tormentor.falls);
        let radius = rules::units(TORMENTOR_REFLECT_RADIUS);
        for blow in felt {
            if blow.target != tormentor
                || blow.removal
                || blow.reflected
                || blow.raw_amount == dotaoss_core::Damage::ZERO
            {
                continue;
            }
            self.activate_tormentor_shining(tormentor);
            if permille <= 0 {
                continue;
            }
            let center = self.pos(tormentor).unwrap_or(blow.at);
            let (heroes, illusions) = self.tormentor_reflect_targets(center, radius, blow.source);
            let credit = dotaoss_core::Credit::Ability(AbilityId::MINIBOSS_REFLECT);
            if heroes.is_empty()
                && let Some(attacker) = blow.source
                && self.alive(attacker)
                && !self.is_hero(attacker)
                && !self.is_spirit_bear(attacker)
                && self.is_combat_unit_non_building(attacker)
                && let Some(hp) = self
                    .health
                    .get(attacker)
                    .map(|pool| pool.hp)
                    .filter(|&hp| hp > Fixed::ZERO)
            {
                let mut kill = Hit::spell_damage(
                    Some(tormentor),
                    credit,
                    attacker,
                    hp,
                    dotaoss_proto::DamageKind::Pure,
                )
                .unamplified()
                .with_removal(true)
                .with_reactive();
                kill.spell = false;
                self.hits.push_back(kill);
            }
            if heroes.is_empty() && illusions.is_empty() {
                continue;
            }
            let denom = 1000 * (heroes.len().max(1) as i64);
            let share = blow.raw_amount.ratio(i64::from(permille), denom);
            if share == dotaoss_core::Damage::ZERO {
                continue;
            }
            for hero in heroes {
                if !self.is_debuff_immune(hero)
                    && !self.stats.get(hero).is_some_and(|s| s.spell_immune)
                {
                    self.hits.push_back(Hit::reflection(
                        Some(tormentor),
                        hero,
                        share,
                        blow.kind,
                        credit,
                    ));
                }
            }
            let illusion_share = share.ratio(i64::from(TORMENTOR_REFLECT_ILLUSION_MULT), 1);
            for ill in illusions {
                if !self.is_debuff_immune(ill)
                    && !self.stats.get(ill).is_some_and(|s| s.spell_immune)
                {
                    self.hits.push_back(Hit::reflection(
                        Some(tormentor),
                        ill,
                        illusion_share,
                        blow.kind,
                        credit,
                    ));
                }
            }
        }
    }

    fn activate_tormentor_shining(&mut self, tormentor: Entity) {
        if self.tormentor.shining_left == 0 && self.tormentor.shining_linger == 0 {
            self.tormentor.shining_pulse_in = TORMENTOR_SHINING_PULSE_TICKS;
        }
        if self.tormentor.shining_left == 0
            && !self.has_effect(tormentor, EffectId::MINIBOSS_RADIANCE)
        {
            self.put_modifier(
                tormentor,
                Modifier::from_delta(
                    ModifierKind::state(EffectId::MINIBOSS_RADIANCE, ModFlags::NONE),
                    Some(tormentor),
                    Some(Inflictor::Ability(AbilityId::MINIBOSS_RADIANCE)),
                    None,
                ),
            );
        }
        self.tormentor.shining_left = TORMENTOR_SHINING_ACTIVE_TICKS;
        self.tormentor.shining_linger = 0;
    }

    fn tormentor_reflect_targets(
        &self,
        center: Vec2,
        radius: Fixed,
        attacker: Option<Entity>,
    ) -> (Vec<Entity>, Vec<Entity>) {
        let mut heroes = Vec::new();
        let mut illusions = Vec::new();
        for unit in self.entities.iter() {
            let is_hero = self.kind.get(unit) == Some(&UnitKind::Hero);
            if !is_hero && !self.is_spirit_bear(unit) {
                continue;
            }
            let in_range = self.tormentor_unit_in_reach(center, radius, unit);
            if self.wears_illusion(unit) {
                if in_range {
                    illusions.push(unit);
                }
            } else if in_range || (Some(unit) == attacker && self.tormentor_body_eligible(unit)) {
                heroes.push(unit);
            }
        }
        (heroes, illusions)
    }

    /// Handles Tormentor death: BossFell event, Greater Horn drop, Alleviation emitter, and rewards.
    pub fn bury_tormentor(&mut self, unit: Entity, killer_team: Option<Team>) {
        if self.tormentor.unit != Some(unit) {
            return;
        }
        let falls = self.tormentor.falls.saturating_add(1);
        let killer_team = killer_team.filter(|&t| matches!(t, Team::Radiant | Team::Dire));
        self.events.push(Event::Fact {
            kind: EventKind::BossFell {
                objective: ObjectiveKind::Tormentor,
                team: killer_team,
                killer: None,
            },
            visible_to: EventVisibility::Everyone,
            gold_hidden_from: None,
            source_told_to: EventVisibility::Everyone,
        });
        if let Some(at) = self.pos(unit) {
            self.start_tormentor_alleviation(at);
            if self.catalogue.holds(ItemId::HORN_OF_BATTLE_GREATER)
                && let Some(stack) = ItemStack::dropped(ItemId::HORN_OF_BATTLE_GREATER)
            {
                self.lay_loot(stack, at);
            }
        }
        self.clear_live_tormentor();
        self.tormentor.falls = falls;
        self.tormentor_fell_at = Some(self.clock());
        self.tormentor_known_alive = [false, false];
        self.tormentor.respawn_at = self.clock().saturating_add(TORMENTOR_RESPAWN_TICKS);
        if let Some(team) = killer_team {
            self.reward_tormentor_kill(team, falls, unit);
        }
    }

    fn start_tormentor_alleviation(&mut self, at: Vec2) {
        let slot = self
            .tormentor
            .alleviations
            .iter()
            .position(|z| z.ticks_left == 0)
            .unwrap_or(0);
        self.tormentor.alleviations[slot] = AlleviationZone {
            at,
            ticks_left: TORMENTOR_ALLEVIATION_DURATION_TICKS,
        };
        self.apply_alleviation_at(at);
    }

    fn reward_tormentor_kill(&mut self, team: Team, falls: u32, tormentor: Entity) {
        let from = Some(crate::game::wire_id(tormentor));
        let source_told_to = self.who_may_know(tormentor, Some(team));
        let mut paid_events = Vec::new();
        if falls == 1 {
            let gold = tormentor_kill_gold(1);
            for seat in self.seats.iter_mut().filter(|s| s.team == team) {
                let before_gross = seat.gold_gross();
                let amount = seat.earn_gold(gold, GoldPool::Unreliable);
                let gross = i32::try_from(seat.gold_gross().saturating_sub(before_gross))
                    .unwrap_or(i32::MAX);
                if gross > 0 {
                    paid_events.push((seat.slot, seat.team, amount, gross));
                }
            }
            for (to, team, amount, gross) in paid_events {
                self.events.push(Event::Fact {
                    kind: EventKind::Paid {
                        to,
                        team,
                        payment: dotaoss_proto::Payment::Gold {
                            amount,
                            gross,
                            why: dotaoss_proto::GoldWhy::Boss,
                        },
                        from,
                    },
                    visible_to: EventVisibility::OneTeam(team),
                    gold_hidden_from: None,
                    source_told_to,
                });
            }
            return;
        }
        let mut eligible: Vec<(i32, SlotId, usize)> = self
            .seats
            .iter()
            .enumerate()
            .filter(|(_, s)| s.team == team && !s.upgrades.shard)
            .map(|(idx, s)| (self.owned_net_worth(s), s.slot, idx))
            .collect();
        if eligible.is_empty() {
            for seat in self.seats.iter_mut().filter(|s| s.team == team) {
                let before_gross = seat.gold_gross();
                let amount = seat.earn_gold(TORMENTOR_ALL_SHARDED_GOLD, GoldPool::Unreliable);
                let gross = i32::try_from(seat.gold_gross().saturating_sub(before_gross))
                    .unwrap_or(i32::MAX);
                if gross > 0 {
                    paid_events.push((seat.slot, seat.team, amount, gross));
                }
            }
            for (to, team, amount, gross) in paid_events {
                self.events.push(Event::Fact {
                    kind: EventKind::Paid {
                        to,
                        team,
                        payment: dotaoss_proto::Payment::Gold {
                            amount,
                            gross,
                            why: dotaoss_proto::GoldWhy::Boss,
                        },
                        from,
                    },
                    visible_to: EventVisibility::OneTeam(team),
                    gold_hidden_from: None,
                    source_told_to,
                });
            }
            return;
        }
        eligible.sort_by_key(|&(nw, slot, _)| (nw, slot));
        eligible.truncate(2);
        let pick = if eligible.len() == 1 {
            0
        } else {
            let mut rng = self.rng.for_tormentor(falls);
            rng.below(eligible.len() as u32) as usize
        };
        let chosen = eligible[pick].2;
        HeroUpgrade::Shard.grant(&mut self.seats[chosen].upgrades);
        let gold = tormentor_kill_gold(falls);
        for (idx, seat) in self.seats.iter_mut().enumerate() {
            if seat.team == team && idx != chosen {
                let before_gross = seat.gold_gross();
                let amount = seat.earn_gold(gold, GoldPool::Unreliable);
                let gross = i32::try_from(seat.gold_gross().saturating_sub(before_gross))
                    .unwrap_or(i32::MAX);
                if gross > 0 {
                    paid_events.push((seat.slot, seat.team, amount, gross));
                }
            }
        }
        for (to, team, amount, gross) in paid_events {
            self.events.push(Event::Fact {
                kind: EventKind::Paid {
                    to,
                    team,
                    payment: dotaoss_proto::Payment::Gold {
                        amount,
                        gross,
                        why: dotaoss_proto::GoldWhy::Boss,
                    },
                    from,
                },
                visible_to: EventVisibility::OneTeam(team),
                gold_hidden_from: None,
                source_told_to,
            });
        }
        self.sync_shard_abilities();
        if let Some(hero) = self.seats[chosen].unit
            && self.entities.contains(hero)
        {
            self.ensure_stats(hero);
        }
    }

    fn clear_live_tormentor(&mut self) {
        self.tormentor.unit = None;
        self.tormentor.pending_relocation = None;
        self.tormentor.last_cap = Fixed::ZERO;
        self.tormentor.shield_frac = Fixed::ZERO;
        self.tormentor.shining_left = 0;
        self.tormentor.shining_linger = 0;
        self.tormentor.shining_pulse_in = 0;
    }

    /// Cleans up `TormentorState::unit` if despawned directly outside `bury_tormentor`.
    #[inline(never)]
    pub fn teardown_tormentor(&mut self, entity: Entity, reason: TeardownReason) {
        if matches!(reason, TeardownReason::Despawn | TeardownReason::Reset)
            && self.tormentor.unit == Some(entity)
        {
            self.clear_live_tormentor();
            self.tormentor.respawn_at = self.clock().saturating_add(TORMENTOR_RESPAWN_TICKS);
        }
    }
}

fn advance_shield_fixed(remaining: i32, frac: Fixed, step: Fixed, cap: Fixed) -> (i32, Fixed) {
    let rem_raw = (i64::from(remaining) << Fixed::FRAC_BITS).clamp(0, i64::from(i32::MAX)) as i32;
    let next = Fixed {
        raw: rem_raw
            .saturating_add(frac.raw)
            .saturating_add(step.raw)
            .min(cap.raw),
    };
    let whole = next.to_int().max(0);
    let next_frac = Fixed {
        raw: next
            .raw
            .saturating_sub((i64::from(whole) << Fixed::FRAC_BITS).min(i64::from(i32::MAX)) as i32),
    };
    (whole, next_frac)
}
