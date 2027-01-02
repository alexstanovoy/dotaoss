use dotaoss_core::heroes::life_stealer::INFEST_DRAIN_PERIOD;
use dotaoss_core::heroes::life_stealer::data::{
    LIFE_STEALER_FEAST_V, LIFE_STEALER_INFEST_V, LIFE_STEALER_OPEN_WOUNDS_V, LIFE_STEALER_RAGE_V,
};
use dotaoss_core::{Damage, ModFlags, ModifierKind as Mk, percent_to_bp, rules};
use dotaoss_proto::{
    AbilityId as Ab, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Period, RelocationCause,
    Team, UnitKind, Vec2,
};
use dotaoss_sim::engine::Entity;
use dotaoss_sim::game::carriers::Carrier;
use dotaoss_sim::game::systems::cadence::{beats, period_of};
use dotaoss_sim::game::systems::life_stealer::{
    InfestHostControl, InfestLink, MAX_INFESTS, is_creep_unit,
};
use dotaoss_sim::game::{
    AbilityState, ActionState, CastCx, CastResult, Dispel, DispelPower, Errand, HudSlots,
    InstantAttackSpec, Landed, Modifier, RemovalReason, SlotProvenance, UnitOrder, WENT_OFF, World,
};

#[derive(Clone, Copy)]
struct InfestTarget {
    host: Entity,
    entry_pos: Vec2,
    side: Team,
    host_team: Team,
    same_team: bool,
    is_enemy_hero: bool,
    ordinary_creep: bool,
    enemy_dur: u32,
}

fn classify_infest_host(
    world: &World,
    caster: Entity,
    uc: dotaoss_sim::game::UnitCast,
    lvl: usize,
) -> Option<InfestTarget> {
    let host = uc.target;
    if host == caster || world.is_infesting(host) || world.infest_controls_host(host) {
        return None;
    }
    let hero_host = world.is_hero_or_creep_hero(host);
    let ordinary_creep = !hero_host
        && world
            .kind
            .get(host)
            .is_some_and(|&kind| is_creep_unit(kind) || kind == UnitKind::Summon);
    if !hero_host && !ordinary_creep {
        return None;
    }
    let &host_team = world.team.get(host)?;
    let same_team = host_team == uc.side;
    let is_enemy_hero = !same_team && hero_host;
    let enemy_dur = world.lv_ticks(caster, &LIFE_STEALER_INFEST_V.infest_duration_enemy, lvl);
    if is_enemy_hero && (enemy_dur == 0 || world.is_debuff_immune(host)) {
        return None;
    }
    Some(InfestTarget {
        host,
        entry_pos: uc.from,
        side: uc.side,
        host_team,
        same_team,
        is_enemy_hero,
        ordinary_creep,
        enemy_dur,
    })
}

fn make_infest_link(
    caster: Entity,
    lvl: usize,
    info: InfestTarget,
    control: Option<InfestHostControl>,
    attack_interval: u8,
    since: u32,
) -> InfestLink {
    InfestLink {
        caster,
        host: info.host,
        entry_pos: info.entry_pos,
        level: lvl as u8,
        is_enemy_hero: info.is_enemy_hero,
        remaining_ticks: if info.is_enemy_hero {
            info.enemy_dur.clamp(1, u32::from(u16::MAX)) as u16
        } else {
            0
        },
        // The first attack from inside lands on entry, then once per snapshotted interval.
        attack_timer: attack_interval,
        attack_interval,
        since,
        control,
    }
}

#[dotaoss_derive::kit(LifeStealerKit)]
impl World {
    /// Q — Rage: Basic Dispel + Debuff Immunity + +80% Magic Resistance + bonus move speed.
    pub fn cast_rage(&mut self, cast: CastCx) -> CastResult {
        let (caster, lvl) = (cast.caster, cast.level);
        if !self.alive(caster) {
            return None;
        }
        self.dispel(caster, Dispel::Debuffs, DispelPower::Basic);
        let dur = self.lv_ticks(caster, &LIFE_STEALER_RAGE_V.duration, lvl);
        self.lay_stat_mod(
            caster,
            self.laid_mod(Ef::RAGE, caster, lvl),
            caster,
            Ab::RAGE,
            dur,
        );
        WENT_OFF
    }

    /// W — Open Wounds: decaying slow and allied attack/spell lifesteal against target.
    pub fn cast_open_wounds(&mut self, cast: CastCx) -> CastResult {
        let (caster, lvl) = (cast.caster, cast.level);
        let uc = self.unit_aimed(cast)?;
        if !self.hostile(caster, uc.target) {
            return None;
        }
        let dur = self.lv_ticks(caster, &LIFE_STEALER_OPEN_WOUNDS_V.duration, lvl);
        self.apply_open_wounds(caster, uc.target, lvl, dur);
        WENT_OFF
    }

    fn apply_open_wounds(&mut self, caster: Entity, target: Entity, level: usize, dur: u32) {
        self.put_modifier(
            target,
            Modifier::from_delta(
                self.laid_mod(Ef::OPEN_WOUNDS, caster, level),
                Some(caster),
                Some(Inflictor::Ability(Ab::OPEN_WOUNDS)),
                Some(dur),
            )
            .with_cached_radius(Some(level as i32)),
        );
        self.ensure_stats(target);
    }

    fn allied_open_wounds_caster(&self, attacker: Entity, target: Entity) -> Option<Entity> {
        self.allied_open_wounds_source(attacker, target)
            .map(|(caster, _)| caster)
    }

    /// Heals any allied attacker/caster dealing attack or spell damage to an Open Wounds target.
    pub fn on_damage_landed_open_wounds(&mut self, felt: &[Landed]) {
        for blow in felt {
            if blow.amount <= 0 || blow.removal || blow.reflected {
                continue;
            }
            let Some(attacker) = blow.source.filter(|&e| self.alive(e)) else {
                continue;
            };
            let Some((ow_caster, lvl)) = self.allied_open_wounds_source(attacker, blow.target)
            else {
                continue;
            };
            let heal_pct = self.lv_int(ow_caster, &LIFE_STEALER_OPEN_WOUNDS_V.heal_percent, lvl);
            if heal_pct > 0 {
                let heal_raw = blow.health_lost.scale_pct(heal_pct);
                if heal_raw > Fixed::ZERO {
                    self.mend_part(attacker, attacker, heal_raw);
                }
            }
        }
    }

    fn active_feast_level(&self, attacker: Entity) -> Option<usize> {
        let level = self.carried_level(attacker, Ab::FEAST);
        if level == 0 || !self.passive_active(attacker, Ab::FEAST) || self.wears_illusion(attacker)
        {
            return None;
        }
        Some(usize::from(level - 1))
    }

    fn feast_attack_target(&self, attacker: Entity, target: Entity) -> bool {
        !matches!(
            self.kind.get(target),
            Some(UnitKind::Roshan | UnitKind::Tormentor)
        ) && self.proc_target(attacker, target)
    }

    /// E — Feast lifesteal on landed attack (`hp_leech_percent`% of target's max HP via restoration).
    pub fn on_attack_landed_life_stealer(
        &mut self,
        attacker: Entity,
        target: Entity,
        target_hp_before: Fixed,
    ) {
        let (Some(level), Some(stats)) =
            (self.active_feast_level(attacker), self.stats.get(target))
        else {
            return;
        };
        if !self.feast_attack_target(attacker, target) {
            let denies = self
                .team
                .get(attacker)
                .is_some_and(|team| self.team.get(target) == Some(team))
                && self
                    .kind
                    .get(target)
                    .is_some_and(|&kind| dotaoss_core::kind_def(kind).lane_creep);
            let percent = self.lv_int(attacker, &LIFE_STEALER_FEAST_V.creep_deny_percent, level);
            if !denies
                || i64::from(target_hp_before.raw) * 100
                    >= i64::from(stats.max_hp.raw) * i64::from(percent)
            {
                return;
            }
        }
        let leech_milli = self
            .lv(attacker, &LIFE_STEALER_FEAST_V.hp_leech_percent, level)
            .0;
        let heal = i64::from(stats.max_hp.to_int()) * i64::from(leech_milli) / 100_000;
        if heal > 0 {
            self.mend_part(attacker, attacker, Fixed::from_int(heal as i32));
        }
    }

    /// R — Infest: enters an allied hero/creep, enemy/neutral creep, or (with Scepter) enemy hero.
    pub fn cast_infest(&mut self, cast: CastCx) -> CastResult {
        let (caster, lvl, target) = (cast.caster, cast.level, cast.target);
        if self.is_infesting(caster) || self.life_stealer.infests.len() >= MAX_INFESTS {
            return None;
        }
        let uc = self.validate_unit_cast(caster, Ab::INFEST, target, None, true)?;
        let info = classify_infest_host(self, caster, uc, lvl)?;
        if info.is_enemy_hero
            && !self.resolve_unit_spell_target(
                caster,
                info.host,
                Ab::INFEST,
                self.is_reflecting_cast(),
            )
        {
            return WENT_OFF;
        }
        let control = if info.ordinary_creep {
            self.begin_infest_host_control(caster, info.host, info.side, info.host_team, lvl)
        } else {
            None
        };
        let attack_interval = if info.is_enemy_hero {
            self.infest_attack_interval(caster, lvl)
        } else {
            0
        };
        let link = make_infest_link(caster, lvl, info, control, attack_interval, self.tick);
        self.dispel(caster, Dispel::Debuffs, DispelPower::Basic);
        self.enter_infest(caster, uc.to);
        self.apply_infest_modifiers(link, info.same_team);
        self.life_stealer.infests.push(link);
        self.ensure_stats(caster);
        if info.is_enemy_hero {
            self.perform_instant_attack(InstantAttackSpec::with_procs(
                caster,
                info.host,
                dotaoss_core::Credit::Attack,
            ));
        }
        if link.control.is_some() {
            self.ensure_stats(info.host);
            self.drain_infested_creep(&link);
        }
        WENT_OFF
    }

    fn begin_infest_host_control(
        &mut self,
        caster: Entity,
        host: Entity,
        team: Team,
        original_team: Team,
        level: usize,
    ) -> Option<InfestHostControl> {
        let controller = self.owner_seat_of(caster)?;
        let control = InfestHostControl {
            controller,
            team,
            original_team,
            original_owner: self.owner.get(host).copied(),
            march: self.march.remove(host),
            lane_ai: self.lane_ai.remove(host),
            neutral_ai: self.neutral_ai.remove(host),
            explicit_hud: self
                .abilities
                .get(host)
                .is_some_and(|book| book.explicit_hud().is_some()),
        };
        self.clear_displaced_orders(host);
        self.neutral_cast_wait.remove(host);
        self.route.remove(host);
        self.owner.insert(host, controller);
        self.change_infest_host_team(host, team);
        self.grant_infest_host_consume(host, (level + 1) as u8);
        Some(control)
    }

    fn grant_infest_host_consume(&mut self, host: Entity, level: u8) {
        self.edit_ability_book(host, |book| {
            let mut hud: HudSlots = book.explicit_hud().copied().unwrap_or_else(|| {
                std::array::from_fn(|slot| (slot < book.slots.len()).then_some(slot as u8))
            });
            let Some(button) = (1..hud.len()).chain([0]).find(|&at| hud[at].is_none()) else {
                return false;
            };
            let Some(entry) = book.push_entry(
                AbilityState {
                    id: Ab::CONSUME,
                    level,
                    cooldown: 0,
                    auto_cast: false,
                },
                SlotProvenance::InfestHost,
            ) else {
                return false;
            };
            hud[button] = Some(entry);
            book.set_hud_slots(hud)
        });
    }

    fn remove_infest_host_consume(&mut self, host: Entity, control: InfestHostControl) {
        self.edit_ability_book(host, |book| {
            book.remove_grants(|source| source == SlotProvenance::InfestHost);
            if !control.explicit_hud {
                book.clear_explicit_hud();
            }
            true
        });
    }

    fn change_infest_host_team(&mut self, host: Entity, team: Team) {
        if self.team.get(host) != Some(&team) {
            self.visibility.remove(host);
            self.set_team(host, team);
            self.call_off_aims(host, |side| side == team);
        }
    }

    fn restore_infest_host_control(&mut self, host: Entity, control: InfestHostControl) {
        if !self.alive(host)
            || self.owner.get(host) != Some(&control.controller)
            || self.team.get(host) != Some(&control.team)
        {
            return;
        }
        self.clear_displaced_orders(host);
        self.route.remove(host);
        if let Some(owner) = control
            .original_owner
            .filter(|owner| self.seat(*owner).is_some())
        {
            self.owner.insert(host, owner);
        } else {
            self.owner.remove(host);
        }
        if let Some(march) = control.march {
            self.march.insert(host, march);
        }
        if let Some(ai) = control.lane_ai {
            self.lane_ai.insert(host, ai);
        }
        if let Some(ai) = control.neutral_ai {
            self.neutral_ai.insert(host, ai);
        }
        self.change_infest_host_team(host, control.original_team);
    }

    fn apply_infest_modifiers(&mut self, link: InfestLink, same_team: bool) {
        let InfestLink {
            caster,
            host,
            level,
            ..
        } = link;
        let level = usize::from(level);
        self.apply_ability_stat_mod(
            caster,
            self.laid_mod(Ef::INFEST, caster, level),
            Some(caster),
            Ab::INFEST,
            None,
        );
        let boosted_host = same_team || link.control.is_some();
        let bonus_hp = if boosted_host {
            self.lv_int(caster, &LIFE_STEALER_INFEST_V.bonus_health, level)
                .clamp(0, i32::from(u16::MAX)) as u16
        } else {
            0
        };
        let bonus_ms_pct = if boosted_host {
            self.lv_int(caster, &LIFE_STEALER_INFEST_V.bonus_movement_speed, level)
                .clamp(0, i32::from(u8::MAX)) as u8
        } else {
            0
        };
        let controller_speed = link
            .control
            .and_then(|_| self.stats.get(caster).map(|stats| stats.move_speed));
        let host_dur = link
            .is_enemy_hero
            .then_some(u32::from(link.remaining_ticks));
        self.apply_ability_stat_mod(
            host,
            Mk::InfestHost {
                bonus_hp,
                bonus_ms_pct,
                disarmed: false,
                controller_speed,
            },
            Some(caster),
            Ab::INFEST,
            host_dur,
        );
    }

    fn enter_infest(&mut self, caster: Entity, at: Vec2) {
        self.disjoint(caster);
        self.cancel_action(caster);
        if let Some(action) = self.action.get_mut(caster) {
            action.state = ActionState::Ready;
        }
        self.forget_walk(caster);
        self.target.remove(caster);
        self.queue.remove(caster);
        self.waiting.remove(caster);
        self.handling.remove(caster);
        self.handoff_forced_motion_to_owner(caster);
        if let Some(errand) = self.errand.get_mut(caster) {
            *errand = Errand::None;
        }
        if let Some(orders) = self.orders.get_mut(caster) {
            orders.current = UnitOrder::Stand;
            orders.pending = None;
            orders.immediate = None;
        }
        self.place_unit(caster, at, RelocationCause::Blink);
    }

    /// Sub-ability — Consume: emerges with an area damage burst and kills a controlled creep host.
    pub fn cast_consume(&mut self, cast: CastCx) -> CastResult {
        let caster = cast.caster;
        let rider = self.life_stealer.infests.iter().find_map(|link| {
            if link.caster == caster
                || (link.host == caster
                    && link.control.is_some_and(|control| {
                        self.owner.get(caster) == Some(&control.controller)
                            && self.team.get(caster) == Some(&control.team)
                    }))
            {
                Some(link.caster)
            } else {
                None
            }
        })?;
        self.exit_infest(rider, true);
        WENT_OFF
    }

    fn exit_infest(&mut self, caster: Entity, explode: bool) {
        let Some(idx) = self
            .life_stealer
            .infests
            .iter()
            .position(|l| l.caster == caster)
        else {
            return;
        };
        let link = self.life_stealer.infests.remove(idx);
        let at = self
            .pos(link.host)
            .or_else(|| self.pos(caster))
            .unwrap_or(Vec2::ZERO);
        let consume =
            explode && self.alive(caster) && self.alive(link.host) && link.control.is_some();
        // Dota 7.42a build 6997: Shard Infest DoT uses the host's HP before removing Infest's
        // bonus health modifier.
        let consumed_hp = consume
            .then(|| self.health.get(link.host).map(|h| h.hp))
            .flatten();

        self.remove_effect(caster, RemovalReason::Consumed, Ef::INFEST);
        self.remove_modifiers_where(link.host, RemovalReason::Consumed, |h| {
            h.kind.effect_id() == Ef::INFEST_EFFECT && h.source == Some(caster)
        });
        if let Some(control) = link.control {
            self.remove_infest_host_consume(link.host, control);
            if !consume {
                self.restore_infest_host_control(link.host, control);
            }
        }
        self.ensure_stats(caster);
        let landing = if explode && consume {
            self.settle_landing_ignoring(caster, link.host, at)
        } else {
            self.settle_landing_for(caster, at)
        };
        let at = if landing.cleared {
            landing.at
        } else {
            self.open_landing_for(caster, link.entry_pos)
                .or_else(|| {
                    let side = *self.team.get(caster)?;
                    self.open_landing_for(
                        caster,
                        dotaoss_core::fountain_landing_aim(self.map, side),
                    )
                })
                .unwrap_or(landing.at)
        };
        self.place_unit(caster, at, RelocationCause::Blink);
        if self.alive(link.host) {
            self.ensure_stats(link.host);
        }

        if explode && self.alive(caster) {
            self.restart_infest_cooldown(caster);
            if consume {
                self.kill_by_hp_removal(caster, link.host);
            }
            self.damage_infest_exit(caster, at, usize::from(link.level), consumed_hp);
        }
    }

    fn restart_infest_cooldown(&mut self, caster: Entity) {
        let Some((slot_idx, level)) = self.abilities.get(caster).and_then(|book| {
            book.slots
                .iter()
                .enumerate()
                .find(|(_, slot)| slot.id == Ab::INFEST && slot.level > 0)
                .map(|(idx, slot)| (idx, slot.level))
        }) else {
            return;
        };
        let cd = self.ability_cooldown(caster, Ab::INFEST, level);
        if let Some(book) = self.abilities.get_mut(caster)
            && let Some(slot) = book.slots.get_mut(slot_idx)
        {
            slot.cooldown = cd;
        }
    }

    fn damage_infest_exit(
        &mut self,
        caster: Entity,
        at: Vec2,
        level: usize,
        consumed_hp: Option<Fixed>,
    ) {
        let radius = self.lv_int(caster, &LIFE_STEALER_INFEST_V.radius, level);
        let damage = self.lv_int(caster, &LIFE_STEALER_INFEST_V.damage, level);
        let dot_pct = self.lv_int(
            caster,
            &LIFE_STEALER_INFEST_V.dot_damage_as_pct_of_damage_dealt,
            level,
        );
        let dot_duration = self.lv_ticks(caster, &LIFE_STEALER_INFEST_V.dot_duration, level);
        let dot_interval = self
            .lv_ticks(caster, &LIFE_STEALER_INFEST_V.dot_tick_interval, level)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let beats = (dot_duration / u32::from(dot_interval)).max(1);
        let blood = Damage::fixed(consumed_hp.unwrap_or_default())
            .ratio(i64::from(dot_pct), 100 * i64::from(beats));
        let (dot_damage, fraction) = Modifier::split_damage_amount(blood);
        let burn = Mk::periodic(
            Ef::INFEST_DOT,
            period_of(dot_interval),
            dot_damage,
            Dk::Magical,
            false,
            true,
            self.tick,
            dotaoss_core::PeriodicStats::ZERO,
            ModFlags::NONE,
        );

        let open_wounds_level = (dot_duration > 0)
            .then(|| self.learned_rank(caster, Ab::OPEN_WOUNDS))
            .flatten();
        for enemy in
            self.enemy_area_targets(caster, at, dotaoss_sim::game::Radius::aoe(radius), true)
        {
            self.magic_hit(caster, Ab::INFEST, enemy, damage);
            if let Some(ow_lvl) = open_wounds_level {
                self.apply_open_wounds(caster, enemy, ow_lvl, dot_duration);
            }
            if dot_damage > 0 {
                self.put_modifier(
                    enemy,
                    Modifier::from_delta(
                        burn,
                        Some(caster),
                        Some(Inflictor::Ability(Ab::INFEST)),
                        Some(dot_duration),
                    )
                    .with_damage_fraction(fraction),
                );
            }
        }
    }

    /// Hook from `fight.rs` when any unit dies:
    /// - Feast permanent max HP gain on creep/hero kills
    /// - Releases any Lifestealer infesting the dying host.
    #[inline(never)]
    pub fn on_unit_death_life_stealer(
        &mut self,
        fall: &dotaoss_sim::game::FallenBody,
        killer: Option<Entity>,
    ) {
        let fallen = fall.body;
        // Release infest passenger if host died.
        let passengers: Vec<Entity> = self
            .life_stealer
            .infests
            .iter()
            .filter(|l| l.host == fallen)
            .map(|l| l.caster)
            .collect();
        for caster in passengers {
            self.exit_infest(caster, true);
        }

        // Feast permanent max HP gain on kill.
        if let Some(k) = killer
            && self.alive(k)
            && let Some(lvl) = self.active_feast_level(k)
        {
            let enemy = self.foes(k, fallen);
            let gain = if enemy && (self.is_primary_hero(fall.root) || self.is_spirit_bear(fallen))
            {
                self.lv_int(k, &LIFE_STEALER_FEAST_V.bonus_hp_per_hero, lvl)
            } else if self.kind.get(fallen).is_some_and(|&kind| {
                is_creep_unit(kind) && (enemy || dotaoss_core::kind_def(kind).lane_creep)
            }) {
                self.lv_int(k, &LIFE_STEALER_FEAST_V.bonus_hp_per_creep, lvl)
            } else {
                0
            };
            if gain > 0 {
                let prev = self
                    .modifiers
                    .get(k)
                    .and_then(|m| {
                        m.active().find_map(|h| match h.kind {
                            Mk::Counter {
                                effect: Ef::FEAST,
                                count,
                            } => Some(count),
                            _ => None,
                        })
                    })
                    .unwrap_or(0);
                self.apply_ability_stat_mod(
                    k,
                    Mk::Counter {
                        effect: Ef::FEAST,
                        count: prev.saturating_add(gain as u32),
                    },
                    Some(k),
                    Ab::FEAST,
                    None,
                );
            }
        }
    }

    /// Teardown hook on death, reincarnation, reset, or despawn.
    #[inline(never)]
    pub fn teardown_life_stealer(&mut self, entity: Entity, reset: bool) {
        if self.life_stealer.infests.iter().any(|l| l.caster == entity) {
            self.exit_infest(entity, false);
        }
        let passengers: Vec<Entity> = self
            .life_stealer
            .infests
            .iter()
            .filter(|l| l.host == entity)
            .map(|l| l.caster)
            .collect();
        for caster in passengers {
            self.exit_infest(caster, false);
        }
        if reset {
            self.remove_effect(entity, RemovalReason::Teardown, Ef::FEAST);
        }
    }

    /// Per-tick Lifestealer update: decays Open Wounds slow and advances active Infest links.
    #[inline(never)]
    pub fn tick_life_stealer(&mut self) {
        self.tick_open_wounds_decay();
        self.tick_infests();
    }

    fn tick_open_wounds_decay(&mut self) {
        let steps = LIFE_STEALER_OPEN_WOUNDS_V.slow_steps.value;
        let entities = self.snapshot_carrier(Carrier::Effect(Ef::OPEN_WOUNDS), false);
        for entity in entities.iter().copied() {
            let mut changed = false;
            self.modifiers.edit_matching_with_delta(
                entity,
                |held| {
                    matches!(
                        held.kind,
                        Mk::StatMod {
                            effect: Ef::OPEN_WOUNDS,
                            ..
                        }
                    ) && held.ticks_left.is_some()
                },
                |held, _extra, delta| {
                    if let Some(left) = held.ticks_left.get() {
                        // Time since it was put on: the length it was admitted
                        // for already counts status resistance and debuff amp.
                        let elapsed = held.ticks_total.unwrap_or(left).saturating_sub(left);
                        let step_idx = (elapsed / rules::TICKS_PER_SECOND) as usize;
                        let slow = percent_to_bp(steps.at(step_idx).int() as i16);
                        if delta.move_speed_bp != slow {
                            delta.move_speed_bp = slow;
                            changed = true;
                        }
                    }
                },
            );
            if changed {
                self.modifiers.mark_changed(entity);
                self.ensure_stats(entity);
            }
        }
        self.recycle_entity_snapshot(entities);
    }

    fn tick_infests(&mut self) {
        if self.life_stealer.infests.is_empty() {
            return;
        }
        let mut links = std::mem::take(&mut self.life_stealer.infests);
        let mut to_exit = Vec::new();
        for link in &mut links {
            let still_inside = self.alive(link.caster) && self.is_infesting(link.caster);
            if !still_inside || !self.alive(link.host) || self.tick_infest_link(link) {
                to_exit.push((link.caster, still_inside));
            }
        }
        self.life_stealer.infests = links;
        for (caster, explode) in to_exit {
            self.exit_infest(caster, explode);
        }
    }

    /// Advances a live Infest and reports when the passenger should emerge.
    fn tick_infest_link(&mut self, link: &mut InfestLink) -> bool {
        if let Some(position) = self.pos(link.host)
            && let Some(transform) = self.transform.get_mut(link.caster)
        {
            transform.step_to(position);
        }
        if link.is_enemy_hero {
            return self.tick_infest_attacks(link);
        }
        if link.control.is_some() {
            self.update_infest_host_speed(link);
            let elapsed = self.tick.saturating_sub(link.since);
            if elapsed > 0 && beats(elapsed, INFEST_DRAIN_PERIOD) {
                self.drain_infested_creep(link);
            }
        }
        false
    }

    fn update_infest_host_speed(&mut self, link: &InfestLink) {
        self.ensure_stats(link.caster);
        let Some(speed) = self.stats.get(link.caster).map(|stats| stats.move_speed) else {
            return;
        };
        let Some(host) = self.modifiers.get_mut_untracked(link.host) else {
            return;
        };
        for held in host.iter_mut() {
            if held.source == Some(link.caster)
                && let Mk::InfestHost {
                    controller_speed, ..
                } = &mut held.kind
                && *controller_speed != Some(speed)
            {
                *controller_speed = Some(speed);
                self.modifiers.mark_changed(link.host);
                self.ensure_stats(link.host);
                break;
            }
        }
    }

    /// One beat of the health an infested creep loses. It is no damage, and nothing answers to it.
    fn drain_infested_creep(&mut self, link: &InfestLink) {
        let drain_milli = self
            .lv(
                link.caster,
                &LIFE_STEALER_INFEST_V.creep_max_hp_drain_pct_per_second,
                usize::from(link.level),
            )
            .0;
        if drain_milli > 0
            && let Some(stats) = self.stats.get(link.host)
        {
            let drain = Damage::fixed(stats.max_hp).ratio(
                i64::from(drain_milli) * i64::from(INFEST_DRAIN_PERIOD.get()),
                100_000 * i64::from(Period::SECOND.get()),
            );
            self.spend_health(link.host, drain);
        }
    }

    fn infest_attack_interval(&self, caster: Entity, level: usize) -> u8 {
        self.lv_ticks(caster, &LIFE_STEALER_INFEST_V.attack_rate_enemy, level)
            .clamp(1, u32::from(u8::MAX)) as u8
    }

    fn tick_infest_attacks(&mut self, link: &mut InfestLink) -> bool {
        link.attack_timer = link.attack_timer.saturating_sub(1);
        if link.attack_timer == 0 {
            link.attack_timer = link.attack_interval.max(1);
            self.perform_instant_attack(InstantAttackSpec::with_procs(
                link.caster,
                link.host,
                dotaoss_core::Credit::Attack,
            ));
        }
        link.remaining_ticks = link.remaining_ticks.saturating_sub(1);
        link.remaining_ticks == 0
    }
}
