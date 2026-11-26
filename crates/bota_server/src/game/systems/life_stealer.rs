//! Lifestealer (`npc_dota_hero_life_stealer`) abilities: Rage, Open Wounds, Feast,
//! Ghoul Frenzy (innate), Infest, and Consume.

use bota_core::heroes::life_stealer::data::{
    LIFE_STEALER_FEAST, LIFE_STEALER_INFEST, LIFE_STEALER_OPEN_WOUNDS, LIFE_STEALER_RAGE,
};
use bota_core::{Dispel as CoreDispel, ModFlags, ModifierKind as Mk, StatDelta, rules};
use bota_proto::{
    AbilityId as Ab, DamageKind as Dk, EffectId as Ef, Fixed, Target, UnitKind, Vec2,
};

use crate::engine::{Entity, Fnv, StateHash, state_hash};
use crate::game::{
    ActionState, Dispel, DispelPower, Errand, InstantAttackSpec, Landed, RemovalReason, UnitOrder,
    World,
};

const MAX_INFESTS: usize = 16;

fn is_creep_unit(kind: UnitKind) -> bool {
    matches!(
        kind,
        UnitKind::CreepMelee
            | UnitKind::CreepFlagbearer
            | UnitKind::CreepRanged
            | UnitKind::CreepSiege
            | UnitKind::CreepNeutral
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InfestLink {
    pub caster: Entity,
    pub host: Entity,
    pub entry_pos: Vec2,
    pub level: u8,
    pub is_enemy_hero: bool,
    pub remaining_ticks: u16,
    pub attack_timer: u8,
    pub regen_timer: u8,
    pub drain_timer: u8,
}

state_hash!(InfestLink {
    caster,
    host,
    entry_pos,
    level,
    is_enemy_hero,
    remaining_ticks,
    attack_timer,
    regen_timer,
    drain_timer
});

/// Match-scoped Lifestealer runtime state; contributes zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LifeStealerState {
    pub infests: Vec<InfestLink>,
}

impl StateHash for LifeStealerState {
    fn state_hash(&self, h: &mut Fnv) {
        if !self.infests.is_empty() {
            h.u8(0x87);
            self.infests.state_hash(h);
        }
    }
}

#[cfg(test)]
impl crate::engine::Specimen for LifeStealerState {
    fn low() -> Self {
        Self::default()
    }
    fn high() -> Self {
        Self {
            infests: vec![crate::engine::Specimen::high()],
        }
    }
}

impl World {
    /// Whether `unit` is currently hidden inside an Infest host.
    pub(crate) fn is_infesting(&self, unit: Entity) -> bool {
        self.modifiers
            .get(unit)
            .is_some_and(|m| m.active().any(|h| h.kind.effect_id() == Ef::INFEST))
    }

    /// Q — Rage: Basic Dispel + Debuff Immunity + +80% Magic Resistance + bonus move speed.
    pub(crate) fn cast_rage(&mut self, caster: Entity, lvl: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        self.dispel(caster, Dispel::Debuffs, DispelPower::Basic);
        let dur = self.ab_ticks(caster, &LIFE_STEALER_RAGE, "duration", lvl);
        let mr = self.ab_int(caster, &LIFE_STEALER_RAGE, "magic_resist", lvl) as i16;
        let ms = self.ab_int(caster, &LIFE_STEALER_RAGE, "movespeed_bonus", lvl) as i16;
        self.apply_ability_mod(
            caster,
            Mk::StatMod {
                effect: Ef::RAGE,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta {
                    magic_resist_pct: mr,
                    move_speed_pct: ms,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::DEBUFF_IMMUNE,
            },
            Some(caster),
            Ab::RAGE,
            Some(dur),
        );
        self.refresh_stats_of(caster);
        true
    }

    /// W — Open Wounds: decaying slow and allied attack/spell lifesteal against target.
    pub(crate) fn cast_open_wounds(&mut self, caster: Entity, lvl: usize, target: Target) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, Ab::OPEN_WOUNDS, target, None, false) else {
            return false;
        };
        if !self.hostile(caster, uc.target) {
            return false;
        }
        let dur = self.ab_ticks(caster, &LIFE_STEALER_OPEN_WOUNDS, "duration", lvl);
        let init_slow = LIFE_STEALER_OPEN_WOUNDS.value("slow_steps").at(0).int() as i16;
        self.apply_ability_mod(
            uc.target,
            Mk::StatMod {
                effect: Ef::OPEN_WOUNDS,
                dispel: CoreDispel::Basic,
                stackable: false,
                delta: StatDelta {
                    move_speed_pct: init_slow,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
            },
            Some(caster),
            Ab::OPEN_WOUNDS,
            Some(dur),
        );
        self.refresh_stats_of(uc.target);
        true
    }

    fn allied_open_wounds_caster(&self, attacker: Entity, target: Entity) -> Option<Entity> {
        if self.is_debuff_immune(target) {
            return None;
        }
        let team = self.team.get(attacker)?;
        self.modifiers
            .get(target)?
            .active()
            .find(|held| held.kind.effect_id() == Ef::OPEN_WOUNDS)?
            .source
            .filter(|&caster| self.team.get(caster) == Some(team))
    }

    /// Bonus attack speed granted by L15L when attacking a target afflicted with Open Wounds.
    pub(crate) fn open_wounds_attack_speed_bonus(&self, attacker: Entity, target: Entity) -> i32 {
        let Some(ow_caster) = self.allied_open_wounds_caster(attacker, target) else {
            return 0;
        };
        let lvl = usize::from(self.carried_level(ow_caster, Ab::OPEN_WOUNDS).max(1) - 1);
        self.ab_int(
            ow_caster,
            &LIFE_STEALER_OPEN_WOUNDS,
            "attack_speed_on_target",
            lvl,
        )
    }

    /// Heals any allied attacker/caster dealing attack or spell damage to an Open Wounds target.
    pub(crate) fn on_damage_landed_open_wounds(&mut self, felt: &[Landed]) {
        for blow in felt {
            if blow.amount <= 0 || blow.removal || blow.reflected {
                continue;
            }
            let Some(attacker) = blow.source.filter(|&e| self.alive(e)) else {
                continue;
            };
            let Some(ow_caster) = self.allied_open_wounds_caster(attacker, blow.target) else {
                continue;
            };
            let lvl = usize::from(self.carried_level(ow_caster, Ab::OPEN_WOUNDS).max(1) - 1);
            let heal_pct = self.ab_int(ow_caster, &LIFE_STEALER_OPEN_WOUNDS, "heal_percent", lvl);
            if heal_pct > 0 {
                let heal_raw = (i64::from(blow.amount) * i64::from(heal_pct) / 100) as i32;
                if heal_raw > 0 {
                    self.mend_part(attacker, attacker, Fixed::from_int(heal_raw));
                }
            }
        }
    }

    fn active_feast_level(&self, attacker: Entity) -> Option<usize> {
        let level = self.carried_level(attacker, Ab::FEAST);
        if level == 0 || self.broken(attacker) || self.wears_illusion(attacker) {
            return None;
        }
        Some(usize::from(level - 1))
    }

    pub(crate) fn feast_creep_deny_percent(&self, attacker: Entity) -> Option<i32> {
        let level = self.active_feast_level(attacker)?;
        Some(self.ab_int(attacker, &LIFE_STEALER_FEAST, "creep_deny_percent", level))
    }

    fn feast_attack_target(&self, attacker: Entity, target: Entity) -> bool {
        self.kind.get(target) != Some(&UnitKind::Roshan) && self.proc_target(attacker, target)
    }

    /// E — Feast bonus physical attack damage (`hp_damage_percent`% of target's max HP).
    pub(crate) fn feast_bonus_damage(&self, attacker: Entity, target: Entity) -> i32 {
        let Some(lvl) = self
            .active_feast_level(attacker)
            .filter(|_| self.feast_attack_target(attacker, target))
        else {
            return 0;
        };
        let max_hp = self.stats.get(target).map_or(0, |s| s.max_hp.to_int());
        if max_hp <= 0 {
            return 0;
        }
        let pct_milli = self
            .ab_val(attacker, &LIFE_STEALER_FEAST, "hp_damage_percent", lvl)
            .0;
        ((i64::from(max_hp) * i64::from(pct_milli)) / 100_000).max(0) as i32
    }

    /// E — Feast lifesteal on landed attack (`hp_leech_percent`% of target's max HP via restoration).
    pub(crate) fn on_attack_landed_life_stealer(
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
        let heal_scale_pct = if self.feast_attack_target(attacker, target) {
            100
        } else if self
            .team
            .get(attacker)
            .is_some_and(|team| self.team.get(target) == Some(team))
            && self
                .kind
                .get(target)
                .is_some_and(|&kind| bota_core::kind_def(kind).lane_creep)
        {
            let percent = self.ab_int(attacker, &LIFE_STEALER_FEAST, "creep_deny_percent", level);
            if i64::from(target_hp_before.raw) * 100
                >= i64::from(stats.max_hp.raw) * i64::from(percent)
            {
                return;
            }
            percent
        } else {
            return;
        };
        let leech_milli = self
            .ab_val(attacker, &LIFE_STEALER_FEAST, "hp_leech_percent", level)
            .0;
        let heal =
            i64::from(stats.max_hp.to_int()) * i64::from(leech_milli) * i64::from(heal_scale_pct)
                / 10_000_000;
        if heal > 0 {
            self.mend_part(attacker, attacker, Fixed::from_int(heal as i32));
        }
    }

    /// R — Infest: enters an allied hero/creep, enemy/neutral creep, or (with Scepter) enemy hero.
    pub(crate) fn cast_infest(&mut self, caster: Entity, lvl: usize, target: Target) -> bool {
        if self.is_infesting(caster) || self.life_stealer.infests.len() >= MAX_INFESTS {
            return false;
        }
        let Some(uc) = self.validate_unit_cast(caster, Ab::INFEST, target, None, true) else {
            return false;
        };
        let host = uc.target;
        if host == caster || self.is_infesting(host) {
            return false;
        }
        let Some(host_kind) = self.kind.get(host).copied() else {
            return false;
        };
        if host_kind != UnitKind::Hero && !is_creep_unit(host_kind) {
            return false;
        }
        let same_team = self.team.get(host) == self.team.get(caster);
        let is_enemy_hero = !same_team && host_kind == UnitKind::Hero;
        let enemy_dur = self.ab_ticks(caster, &LIFE_STEALER_INFEST, "infest_duration_enemy", lvl);
        if is_enemy_hero && enemy_dur == 0 {
            return false;
        }
        if is_enemy_hero
            && (!self.resolve_unit_spell_target(
                caster,
                host,
                Ab::INFEST,
                self.item_wave_c.reflecting,
            ) || self.is_infesting(host))
        {
            // Reflection may already have made the intended host a passenger.
            return true;
        }

        let link = InfestLink {
            caster,
            host,
            entry_pos: uc.from,
            level: lvl as u8,
            is_enemy_hero,
            remaining_ticks: if is_enemy_hero {
                enemy_dur.clamp(1, u32::from(u16::MAX)) as u16
            } else {
                0
            },
            attack_timer: if is_enemy_hero {
                self.infest_attack_interval(caster, lvl)
            } else {
                0
            },
            regen_timer: rules::TICKS_PER_SECOND as u8,
            drain_timer: rules::TICKS_PER_SECOND as u8,
        };
        self.enter_infest(caster, uc.to);
        self.apply_infest_modifiers(link, same_team);
        self.life_stealer.infests.push(link);
        self.refresh_stats_of(caster);
        true
    }

    fn apply_infest_modifiers(&mut self, link: InfestLink, same_team: bool) {
        let InfestLink {
            caster,
            host,
            level,
            is_enemy_hero,
            ..
        } = link;
        self.apply_ability_mod(
            caster,
            Mk::StatMod {
                effect: Ef::INFEST,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::INVULNERABLE,
            },
            Some(caster),
            Ab::INFEST,
            None,
        );
        let (bonus_hp, bonus_ms_pct) = if same_team {
            let level = usize::from(level);
            let hp = self
                .ab_int(caster, &LIFE_STEALER_INFEST, "bonus_health", level)
                .clamp(0, i32::from(u16::MAX)) as u16;
            let ms = self
                .ab_int(caster, &LIFE_STEALER_INFEST, "bonus_movement_speed", level)
                .clamp(0, i32::from(u8::MAX)) as u8;
            (hp, ms)
        } else {
            (0, 0)
        };
        self.apply_ability_mod(
            host,
            Mk::InfestHost {
                bonus_hp,
                bonus_ms_pct,
                disarmed: is_enemy_hero,
            },
            Some(caster),
            Ab::INFEST,
            None,
        );
        self.refresh_stats_of(host);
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
        self.push.remove(caster);
        if let Some(errand) = self.errand.get_mut(caster) {
            *errand = Errand::None;
        }
        if let Some(orders) = self.orders.get_mut(caster) {
            orders.current = UnitOrder::Stand;
            orders.pending = None;
            orders.immediate = None;
        }
        if let Some(transform) = self.transform.get_mut(caster) {
            transform.pos = at;
        }
    }

    /// Sub-ability — Consume: emerges from the Infest host, dealing AoE Magical damage (and
    /// consuming enemy/neutral creeps for healing).
    pub(crate) fn cast_consume(&mut self, caster: Entity) -> bool {
        if !self.life_stealer.infests.iter().any(|l| l.caster == caster) {
            return false;
        }
        self.exit_infest(caster, true);
        true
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

        self.remove_modifiers_where(caster, RemovalReason::Consumed, |h| {
            h.kind.effect_id() == Ef::INFEST
        });
        self.remove_modifiers_where(link.host, RemovalReason::Consumed, |h| {
            h.kind.effect_id() == Ef::INFEST_EFFECT && h.source == Some(caster)
        });
        self.refresh_stats_of(caster);
        let landing = self.resolve_landing_for(caster, at);
        let at = if landing.cleared {
            landing.at
        } else {
            self.open_landing_for(caster, link.entry_pos)
                .or_else(|| {
                    let side = *self.team.get(caster)?;
                    self.open_landing_for(caster, bota_core::fountain_landing_aim(self.map, side))
                })
                .unwrap_or(landing.at)
        };
        if let Some(transform) = self.transform.get_mut(caster) {
            transform.pos = at;
        }
        if self.alive(link.host) {
            self.refresh_stats_of(link.host);
        }

        if explode && self.alive(caster) {
            self.consume_infest_host(link);
            self.damage_infest_exit(caster, at, usize::from(link.level));
        }
    }

    fn consume_infest_host(&mut self, link: InfestLink) {
        let InfestLink { caster, host, .. } = link;
        if self.team.get(host) == self.team.get(caster)
            || !self.kind.get(host).copied().is_some_and(is_creep_unit)
            || !self.alive(host)
        {
            return;
        }
        let creep_hp = self.health.get(host).map_or(Fixed::ZERO, |h| h.hp);
        if creep_hp > Fixed::ZERO {
            self.mend_part(caster, caster, creep_hp);
        }
        let lethal_damage = self
            .stats
            .get(host)
            .map_or(10_000, |s| s.max_hp.to_int().saturating_add(1000));
        self.push_spell_hit(
            Some(caster),
            Ab::INFEST,
            host,
            lethal_damage,
            Dk::Pure,
            rules::NOMINAL_BP,
        );
    }

    fn damage_infest_exit(&mut self, caster: Entity, at: Vec2, level: usize) {
        let radius = self.ab_int(caster, &LIFE_STEALER_INFEST, "radius", level);
        let damage = self.ab_int(caster, &LIFE_STEALER_INFEST, "damage", level);
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);
        let dot_pct = self.ab_int(
            caster,
            &LIFE_STEALER_INFEST,
            "dot_damage_as_pct_of_damage_dealt",
            level,
        );
        let dot_duration = self.ab_ticks(caster, &LIFE_STEALER_INFEST, "dot_duration", level);
        let dot_interval = self
            .ab_ticks(caster, &LIFE_STEALER_INFEST, "dot_tick_interval", level)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let dot_damage = (i64::from(damage) * i64::from(dot_pct) / 100) as i32;
        let burn = Mk::Periodic {
            effect: Ef::INFEST_DOT,
            dispel: CoreDispel::Basic,
            interval_ticks: dot_interval,
            amount: dot_damage,
            kind: Dk::Magical,
            is_heal: false,
            lethal: true,
            since: self.tick,
            delta: StatDelta::ZERO,
            flags: ModFlags::NONE,
        };

        for enemy in self.enemies_in_radius(caster, at, radius, true) {
            self.push_spell_hit(Some(caster), Ab::INFEST, enemy, damage, Dk::Magical, amp);
            if dot_pct > 0 && dot_duration > 0 && dot_damage > 0 {
                self.apply_ability_mod(enemy, burn, Some(caster), Ab::INFEST, Some(dot_duration));
            }
        }
    }

    /// Hook from `fight.rs` when any unit dies:
    /// - Feast permanent max HP gain on creep/hero kills
    /// - Releases any Lifestealer infesting the dying host.
    pub(crate) fn on_unit_death_life_stealer(&mut self, fallen: Entity, killer: Option<Entity>) {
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
            let gain = if enemy && self.is_real_hero(fallen) {
                self.ab_int(k, &LIFE_STEALER_FEAST, "bonus_hp_per_hero", lvl)
            } else if self.kind.get(fallen).is_some_and(|&kind| {
                is_creep_unit(kind) && (enemy || bota_core::kind_def(kind).lane_creep)
            }) {
                self.ab_int(k, &LIFE_STEALER_FEAST, "bonus_hp_per_creep", lvl)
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
                self.apply_ability_mod(
                    k,
                    Mk::Counter {
                        effect: Ef::FEAST,
                        count: prev.saturating_add(gain as u32),
                    },
                    Some(k),
                    Ab::FEAST,
                    None,
                );
                self.refresh_stats_of(k);
            }
        }
    }

    /// Teardown hook on death, reincarnation, reset, or despawn.
    pub(crate) fn teardown_life_stealer(&mut self, entity: Entity, reset: bool) {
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
            self.remove_modifiers_where(entity, RemovalReason::Teardown, |h| {
                h.kind.effect_id() == Ef::FEAST
            });
        }
    }

    /// Per-tick Lifestealer update: decays Open Wounds slow and advances active Infest links.
    pub(crate) fn tick_life_stealer(&mut self) {
        self.tick_open_wounds_decay();
        self.tick_infests();
    }

    fn tick_open_wounds_decay(&mut self) {
        let steps = LIFE_STEALER_OPEN_WOUNDS.value("slow_steps");
        let dur_ticks = LIFE_STEALER_OPEN_WOUNDS
            .value("duration")
            .at(0)
            .secs()
            .ticks();
        let entities = self.take_entity_snapshot();
        for entity in entities.iter().copied() {
            let mut changed = false;
            if let Some(mods) = self.modifiers.get_mut(entity) {
                for held in &mut mods.0 {
                    if let Mk::StatMod {
                        effect: Ef::OPEN_WOUNDS,
                        delta,
                        ..
                    } = &mut held.kind
                        && let Some(left) = held.ticks_left
                    {
                        let elapsed = dur_ticks.saturating_sub(left);
                        let step_idx = (elapsed / rules::TICKS_PER_SECOND) as usize;
                        let slow = steps.at(step_idx).int() as i16;
                        if delta.move_speed_pct != slow {
                            delta.move_speed_pct = slow;
                            changed = true;
                        }
                    }
                }
            }
            if changed {
                self.refresh_stats_of(entity);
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
            let caster_alive = self.alive(link.caster);
            if !caster_alive || !self.alive(link.host) || self.tick_infest_link(link) {
                to_exit.push((link.caster, caster_alive));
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
            transform.pos = position;
        }
        self.tick_infest_regen(link);
        if link.is_enemy_hero {
            return self.tick_infest_attacks(link);
        }
        if self.team.get(link.host) != self.team.get(link.caster) {
            self.tick_infest_creep_drain(link);
        }
        false
    }

    fn tick_infest_regen(&mut self, link: &mut InfestLink) {
        link.regen_timer = link.regen_timer.saturating_sub(1);
        if link.regen_timer > 0 {
            return;
        }
        link.regen_timer = rules::TICKS_PER_SECOND as u8;
        let regen_pct = self.ab_int(
            link.caster,
            &LIFE_STEALER_INFEST,
            "self_regen",
            usize::from(link.level),
        );
        if regen_pct > 0
            && let Some(stats) = self.stats.get(link.caster)
        {
            let heal = (i64::from(stats.max_hp.to_int()) * i64::from(regen_pct) / 100) as i32;
            if heal > 0 {
                self.mend_part(link.caster, link.caster, Fixed::from_int(heal));
            }
        }
    }

    fn tick_infest_creep_drain(&mut self, link: &mut InfestLink) {
        link.drain_timer = link.drain_timer.saturating_sub(1);
        if link.drain_timer > 0 {
            return;
        }
        link.drain_timer = rules::TICKS_PER_SECOND as u8;
        let drain_milli = self
            .ab_val(
                link.caster,
                &LIFE_STEALER_INFEST,
                "creep_max_hp_drain_pct_per_second",
                usize::from(link.level),
            )
            .0;
        if drain_milli > 0
            && let Some(stats) = self.stats.get(link.host)
        {
            let drain =
                (i64::from(stats.max_hp.to_int()) * i64::from(drain_milli) / 100_000).max(1) as i32;
            self.push_spell_hit(
                Some(link.caster),
                Ab::INFEST,
                link.host,
                drain,
                Dk::Pure,
                rules::NOMINAL_BP,
            );
        }
    }

    fn infest_attack_interval(&self, caster: Entity, level: usize) -> u8 {
        self.ab_ticks(caster, &LIFE_STEALER_INFEST, "attack_rate_enemy", level)
            .clamp(1, u32::from(u8::MAX)) as u8
    }

    fn tick_infest_attacks(&mut self, link: &mut InfestLink) -> bool {
        link.attack_timer = link.attack_timer.saturating_sub(1);
        if link.attack_timer == 0 {
            link.attack_timer = self.infest_attack_interval(link.caster, usize::from(link.level));
            self.perform_instant_attack(InstantAttackSpec::with_procs(link.caster, link.host));
        }
        link.remaining_ticks = link.remaining_ticks.saturating_sub(1);
        link.remaining_ticks == 0
    }
}
