//! Sand King's abilities: Burrowstrike, Sand Storm, Stinger (`sandking_scorpion_strike`),
//! Epicenter, and Caustic Finale (innate).

use bota_core::heroes::sand_king::data::{
    SANDKING_BURROWSTRIKE, SANDKING_CAUSTIC_FINALE, SANDKING_EPICENTER, SANDKING_SAND_STORM,
    SANDKING_SCORPION_STRIKE,
};
use bota_core::{
    Dispel as CoreDispel, ItemPotency, ModFlags, ModifierKind, StatDelta, clamp_to_map,
    facing_towards, move_towards, rules, segment_distance_squared,
};
use bota_proto::{AbilityId, DamageKind, EffectId, Fixed, Inflictor, Target, Team, Vec2};

use crate::engine::{Fnv, StateHash, state_hash};
use crate::game::{Entity, Hit, InstantAttackSpec, RemovalReason, World};

const MAX_SAND_STORMS: usize = 16;
const MAX_EPICENTERS: usize = 16;
const MAX_SHARD_TIMERS: usize = 16;
const MAX_BURROWSTRIKE_TRAILS: usize = 16;
const STINGER_ITEM_POTENCY: ItemPotency = ItemPotency::from_percent(60);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct BurrowstrikeTrail {
    caster: Entity,
    team: Team,
    from: Vec2,
    to: Vec2,
    radius: i32,
    damage_pct: i32,
    stinger_level: u8,
    pulse_tick: u32,
}

state_hash!(BurrowstrikeTrail {
    caster,
    team,
    from,
    to,
    radius,
    damage_pct,
    stinger_level,
    pulse_tick
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActiveSandStorm {
    pub owner: Entity,
    pub team: Team,
    pub center: Vec2,
    pub radius: i32,
    pub dps: i32,
    pub damage_amp_bp: i32,
    pub tick_rate: u16,
    pub next_beat_in: u16,
    pub remaining_ticks: u32,
    pub fade_delay: u16,
    pub fade_left: u16,
    pub invisible: bool,
    pub slow_pct: i16,
    pub blind_pct: i16,
}

state_hash!(ActiveSandStorm {
    owner,
    team,
    center,
    radius,
    dps,
    damage_amp_bp,
    tick_rate,
    next_beat_in,
    remaining_ticks,
    fade_delay,
    fade_left,
    invisible,
    slow_pct,
    blind_pct
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActiveEpicenter {
    pub owner: Entity,
    pub team: Team,
    pub level_idx: u8,
    pub pulses_total: u16,
    pub pulses_done: u16,
    pub total_ticks: u32,
    pub elapsed_ticks: u32,
    pub damage: i32,
    pub damage_amp_bp: i32,
    pub base_radius: i32,
    pub radius_inc: i32,
    pub slow_ms: i16,
    pub slow_as: i16,
    pub slow_ticks: u32,
}

state_hash!(ActiveEpicenter {
    owner,
    team,
    level_idx,
    pulses_total,
    pulses_done,
    total_ticks,
    elapsed_ticks,
    damage,
    damage_amp_bp,
    base_radius,
    radius_inc,
    slow_ms,
    slow_as,
    slow_ticks
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EpicenterShardTimer {
    pub owner: Entity,
    pub next_in: u16,
}

state_hash!(EpicenterShardTimer { owner, next_in });

/// Match-scoped Sand King runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SandKingState {
    pub storms: Vec<ActiveSandStorm>,
    pub epicenters: Vec<ActiveEpicenter>,
    pub shard_timers: Vec<EpicenterShardTimer>,
    trails: Vec<BurrowstrikeTrail>,
}

impl StateHash for SandKingState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if self.storms.is_empty()
            && self.epicenters.is_empty()
            && self.shard_timers.is_empty()
            && self.trails.is_empty()
        {
            return;
        }
        fnv.u8(0x93);
        self.storms.state_hash(fnv);
        self.epicenters.state_hash(fnv);
        self.shard_timers.state_hash(fnv);
        self.trails.state_hash(fnv);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for SandKingState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            storms: Vec::new(),
            epicenters: Vec::new(),
            trails: Vec::new(),
            shard_timers: vec![EpicenterShardTimer {
                owner: crate::engine::Specimen::high(),
                next_in: 90,
            }],
        }
    }
}

impl World {
    /// Q — Burrowstrike: burrows to target point/unit along a line, dealing Magical damage
    /// (hits BKB), stunning non-BKB enemies, and applying Caustic Finale.
    pub(crate) fn cast_burrowstrike(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let ab = AbilityId::BURROWSTRIKE;
        let Some((from, raw_to, side)) = self.validate_point_cast(caster, ab, target, Some(0))
        else {
            return false;
        };
        // Point validation checks unit visibility before reflection or spell block can trigger.
        if let Some(on) = self.unit_aimed_at(target)
            && self.foes(caster, on)
            && !self.resolve_unit_spell_target(caster, on, ab, self.item_wave_c.reflecting)
        {
            return true;
        }
        let idx = level.min(3);
        let data = &SANDKING_BURROWSTRIKE;
        let max_range = self.reach_of(caster, self.ab_int(caster, data, "AbilityCastRange", idx));
        let clamped_to = if from.within(raw_to, rules::units(max_range)) {
            raw_to
        } else {
            clamp_to_map(move_towards(from, raw_to, rules::units(max_range)))
        };
        let landing = self.resolve_landing_for(caster, clamped_to).at;

        if let Some(tr) = self.transform.get_mut(caster) {
            if landing != from {
                tr.facing = facing_towards(from, landing);
            }
            tr.pos = landing;
        }
        self.forget_walk(caster);
        self.reset_sand_storm_fade(caster);

        self.hit_burrowstrike_targets(caster, side, idx, from, landing);
        self.schedule_burrowstrike_trail(caster, side, idx, from, landing);
        true
    }

    fn hit_burrowstrike_targets(
        &mut self,
        caster: Entity,
        side: Team,
        idx: usize,
        from: Vec2,
        landing: Vec2,
    ) {
        let ab = AbilityId::BURROWSTRIKE;
        let data = &SANDKING_BURROWSTRIKE;
        let width = self.ab_int(caster, data, "burrow_width", idx);
        let stun_ticks = self.ab_ticks(caster, data, "burrow_duration", idx).max(1);
        let damage = self.ab_int(caster, data, "AbilityDamage", idx);
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);
        let widened_w = self.widened_of(caster, width);

        let victims = self.burrowstrike_targets(side, from, landing, widened_w);
        for e in victims {
            if damage > 0 {
                self.hits.push_back(Hit::spell(
                    Some(caster),
                    Some(Inflictor::Ability(ab)),
                    e,
                    damage,
                    DamageKind::Magical,
                    amp,
                ));
            }
            let immune =
                self.is_debuff_immune(e) || self.stats.get(e).is_some_and(|s| s.spell_immune);
            if !immune {
                self.apply_ability_mod(
                    e,
                    ModifierKind::StatMod {
                        effect: EffectId::BURROWSTRIKE_STUN,
                        dispel: CoreDispel::Strong,
                        stackable: false,
                        delta: StatDelta::ZERO,
                        flags: ModFlags::STUNNED,
                    },
                    Some(caster),
                    ab,
                    Some(stun_ticks),
                );
                self.refresh_stats_of(e);
                self.apply_caustic_finale(caster, e);
            }
        }
    }

    fn burrowstrike_targets(&self, side: Team, from: Vec2, to: Vec2, radius: Fixed) -> Vec<Entity> {
        self.entities
            .iter()
            .filter(|&e| self.valid_area_enemy(side, e, true))
            .filter(|&e| {
                let hull = self.hull.get(e).map_or(Fixed::ZERO, |h| h.bound);
                let reach = radius + hull;
                let reach_sq = i64::from(reach.raw) * i64::from(reach.raw);
                self.pos(e)
                    .is_some_and(|p| segment_distance_squared(p, from, to) <= reach_sq)
            })
            .collect()
    }

    fn schedule_burrowstrike_trail(
        &mut self,
        caster: Entity,
        team: Team,
        idx: usize,
        from: Vec2,
        to: Vec2,
    ) {
        let stinger_level = self.carried_level(caster, AbilityId::SCORPION_STRIKE);
        if !self.has_scepter(caster)
            || stinger_level == 0
            || self.sand_king.trails.len() == MAX_BURROWSTRIKE_TRAILS
        {
            return;
        }
        let data = &SANDKING_BURROWSTRIKE;
        let radius = self.ab_int(caster, data, "spine_radius", idx);
        let delay = self.ab_ticks(caster, data, "spine_duration", idx);
        let damage_pct = self.ab_int(caster, data, "spine_damage_pct", idx);
        self.sand_king.trails.push(BurrowstrikeTrail {
            caster,
            team,
            from,
            to,
            radius,
            damage_pct,
            stinger_level,
            pulse_tick: self.tick.saturating_add(delay),
        });
    }

    fn tick_burrowstrike_trails(&mut self) {
        let mut index = 0;
        while let Some(&trail) = self.sand_king.trails.get(index) {
            if self.tick < trail.pulse_tick {
                index += 1;
                continue;
            }
            self.sand_king.trails.remove(index);
            let radius = self.widened_of(trail.caster, trail.radius);
            let level = usize::from(trail.stinger_level - 1).min(3);
            for target in self.burrowstrike_targets(trail.team, trail.from, trail.to, radius) {
                self.stinger_attack(trail.caster, target, level, true, trail.damage_pct);
            }
        }
    }

    /// W — Sand Storm: creates a sandstorm around the cast point dealing periodic Magical damage
    /// (hits BKB), granting invisibility after 0.7s inside the storm and L25 slow/blind.
    /// Ends if the caster leaves the radius or dies.
    pub(crate) fn cast_sand_storm(&mut self, caster: Entity, level: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let (Some(center), Some(side)) = (self.pos(caster), self.team.get(caster).copied()) else {
            return false;
        };
        let idx = level.min(3);
        let data = &SANDKING_SAND_STORM;
        let duration = self.ab_ticks(caster, data, "AbilityDuration", idx).max(1);
        let radius = self.ab_int(caster, data, "sand_storm_radius", idx);
        let dps = self.ab_int(caster, data, "sand_storm_damage", idx);
        let tick_rate = self
            .ab_ticks(caster, data, "damage_tick_rate", idx)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let fade_delay = self
            .ab_ticks(caster, data, "fade_delay", idx)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let slow_pct = self
            .ab_int(caster, data, "sand_storm_slow", idx)
            .clamp(0, 100) as i16;
        let blind_pct = self.ab_int(caster, data, "blind_pct", idx).clamp(0, 100) as i16;
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);

        self.end_sand_storm(caster);
        if self.sand_king.storms.len() >= MAX_SAND_STORMS {
            let old = self.sand_king.storms.remove(0);
            self.remove_sand_storm_mod(old.owner);
        }
        self.sand_king.storms.push(ActiveSandStorm {
            owner: caster,
            team: side,
            center,
            radius,
            dps,
            damage_amp_bp: amp,
            tick_rate,
            next_beat_in: tick_rate,
            remaining_ticks: duration,
            fade_delay,
            fade_left: fade_delay,
            invisible: false,
            slow_pct,
            blind_pct,
        });
        self.apply_ability_mod(
            caster,
            ModifierKind::StatMod {
                effect: EffectId::SAND_STORM,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::NONE,
            },
            Some(caster),
            AbilityId::SAND_STORM,
            Some(duration),
        );
        self.refresh_stats_of(caster);
        true
    }

    pub(crate) fn reset_sand_storm_fade(&mut self, caster: Entity) {
        let mut broke_invis = false;
        for s in &mut self.sand_king.storms {
            if s.owner == caster {
                s.fade_left = s.fade_delay;
                if s.invisible {
                    s.invisible = false;
                    broke_invis = true;
                }
            }
        }
        if broke_invis {
            self.set_sand_storm_invis(caster, false);
        }
    }

    fn set_sand_storm_invis(&mut self, caster: Entity, invis: bool) {
        if let Some(mods) = self.modifiers.get_mut(caster) {
            for h in &mut mods.0 {
                if let ModifierKind::StatMod {
                    effect: EffectId::SAND_STORM,
                    ref mut flags,
                    ..
                } = h.kind
                {
                    *flags = if invis {
                        ModFlags::INVISIBLE
                    } else {
                        ModFlags::NONE
                    };
                }
            }
        }
        self.refresh_stats_of(caster);
    }

    fn remove_sand_storm_mod(&mut self, caster: Entity) {
        if self.entities.contains(caster) {
            self.remove_modifiers_where(caster, RemovalReason::Consumed, |h| {
                h.kind.effect_id() == EffectId::SAND_STORM
            });
            self.refresh_stats_of(caster);
        }
    }

    fn end_sand_storm(&mut self, caster: Entity) {
        let before = self.sand_king.storms.len();
        self.sand_king.storms.retain(|s| s.owner != caster);
        if self.sand_king.storms.len() != before {
            self.remove_sand_storm_mod(caster);
        }
    }

    /// E — Stinger (`sandking_scorpion_strike`): strikes all enemies in AoE around target point
    /// with an instant attack + bonus attack damage (+40% in inner radius) and movement slow.
    pub(crate) fn cast_scorpion_strike(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let ab = AbilityId::SCORPION_STRIKE;
        let Some((from, to, _)) = self.validate_point_cast(caster, ab, target, None) else {
            return false;
        };
        if to != from
            && let Some(tr) = self.transform.get_mut(caster)
        {
            tr.facing = facing_towards(from, to);
        }
        self.reset_sand_storm_fade(caster);

        let idx = level.min(3);
        let data = &SANDKING_SCORPION_STRIKE;
        let radius = self.ab_int(caster, data, "radius", idx);
        let inner_radius = self.ab_int(caster, data, "inner_radius", idx);
        let widened_inner = self.widened_of(caster, inner_radius);
        for target in self.enemies_in_radius(caster, to, radius, true) {
            let hull = self.hull.get(target).map_or(Fixed::ZERO, |h| h.bound);
            let in_inner = self
                .pos(target)
                .is_some_and(|p| p.within(to, widened_inner + hull));
            self.stinger_attack(caster, target, idx, in_inner, 100);
        }
        true
    }

    fn stinger_attack(
        &mut self,
        caster: Entity,
        v: Entity,
        idx: usize,
        in_inner: bool,
        damage_pct: i32,
    ) {
        let ab = AbilityId::SCORPION_STRIKE;
        let data = &SANDKING_SCORPION_STRIKE;
        let inner_bonus_pct = self.ab_int(caster, data, "inner_radius_bonus_damage_pct", idx);
        let damage_scale = (100 + inner_bonus_pct * i32::from(in_inner)) * damage_pct;
        self.perform_instant_attack(InstantAttackSpec {
            true_strike: true,
            can_miss: false,
            roll_damage: true,
            bonus_flat_damage: self.ab_int(caster, data, "attack_damage", idx),
            damage_scale_bp: damage_scale as u16,
            item_potency: Some(STINGER_ITEM_POTENCY),
            reveal_attacker: true,
            ..InstantAttackSpec::with_procs(caster, v)
        });
        let slow_pct = self.ab_int(caster, data, "strike_slow", idx).clamp(0, 100) as i16;
        let slow_ticks = self.ab_ticks(caster, data, "debuff_duration", idx);
        if self.alive(v)
            && !self.is_debuff_immune(v)
            && !self.stats.get(v).is_some_and(|s| s.spell_immune)
            && slow_pct > 0
            && slow_ticks > 0
        {
            self.apply_ability_mod(
                v,
                ModifierKind::StatMod {
                    effect: EffectId::SCORPION_STRIKE_SLOW,
                    dispel: CoreDispel::Basic,
                    stackable: false,
                    delta: StatDelta {
                        move_speed_pct: -slow_pct,
                        ..StatDelta::ZERO
                    },
                    flags: ModFlags::NONE,
                },
                Some(caster),
                ab,
                Some(slow_ticks),
            );
            self.refresh_stats_of(v);
        }
    }

    /// Innate — Caustic Finale: applies venom debuff on attacks; explodes on death for AoE
    /// Magical damage (hits BKB). Respects Break!
    pub(crate) fn on_attack_landed_sand_king(&mut self, atk: Entity, def: Entity) {
        self.reset_sand_storm_fade(atk);
        self.apply_caustic_finale(atk, def);
    }

    pub(crate) fn apply_caustic_finale(&mut self, atk: Entity, def: Entity) {
        if !self.alive(atk)
            || !self.alive(def)
            || self.wears_illusion(atk)
            || self.broken(atk)
            || !self.has_ability_or_innate(atk, AbilityId::CAUSTIC_FINALE)
            || !self.proc_target(atk, def)
            || self.is_debuff_immune(def)
            || self.stats.get(def).is_some_and(|s| s.spell_immune)
        {
            return;
        }
        let dur = self
            .ab_ticks(atk, &SANDKING_CAUSTIC_FINALE, "caustic_finale_duration", 0)
            .max(1);
        self.apply_ability_mod(
            def,
            ModifierKind::StatMod {
                effect: EffectId::CAUSTIC_FINALE_ORB,
                dispel: CoreDispel::Basic,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::NONE,
            },
            Some(atk),
            AbilityId::CAUSTIC_FINALE,
            Some(dur),
        );
    }

    /// Called before `teardown_unit_combat_state` on unit death: explodes Caustic Finale venom!
    pub(crate) fn on_death_sand_king(&mut self, fallen: Entity) {
        let Some(pos) = self.pos(fallen) else {
            return;
        };
        let source = self.modifiers.get(fallen).and_then(|m| {
            m.active()
                .find(|h| h.kind.effect_id() == EffectId::CAUSTIC_FINALE_ORB)
                .and_then(|h| h.source)
        });
        let Some(caster) = source.filter(|&c| self.entities.contains(c)) else {
            return;
        };
        let max_hp = self.stats.get(fallen).map_or(0, |s| s.max_hp.to_int());
        let data = &SANDKING_CAUSTIC_FINALE;
        let radius = self.ab_int(caster, data, "caustic_finale_radius", 0);
        let flat = self.ab_int(caster, data, "caustic_finale_damage_flat", 0);
        let pct_milli = self.ab_val(caster, data, "caustic_finale_damage_pct", 0).0;
        let pct_dmg = (i64::from(max_hp) * i64::from(pct_milli) / 100_000) as i32;
        let dmg = flat.saturating_add(pct_dmg);
        if dmg <= 0 {
            return;
        }
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);
        let enemies = self.enemies_in_radius(caster, pos, radius, true);
        for e in enemies {
            if e != fallen {
                self.hits.push_back(Hit::spell(
                    Some(caster),
                    Some(Inflictor::Ability(AbilityId::CAUSTIC_FINALE)),
                    e,
                    dmg,
                    DamageKind::Magical,
                    amp,
                ));
            }
        }
    }

    /// R — Epicenter: after the 2.0s cast point, emits expanding seismic pulses around the caster
    /// dealing Magical damage (hits BKB) and slowing move/attack speed.
    pub(crate) fn cast_epicenter(&mut self, caster: Entity, level: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let Some(side) = self.team.get(caster).copied() else {
            return false;
        };
        self.reset_sand_storm_fade(caster);

        let idx = level.min(2);
        let data = &SANDKING_EPICENTER;
        let pulses = self
            .ab_int(caster, data, "epicenter_pulses", idx)
            .clamp(1, 64) as u16;
        let damage = self.ab_int(caster, data, "epicenter_damage", idx);
        let base_radius = self.ab_int(caster, data, "epicenter_radius_base", idx);
        let radius_inc = self.ab_int(caster, data, "epicenter_radius_increment", idx);
        let slow_ms = self.ab_int(caster, data, "epicenter_slow", idx) as i16;
        let slow_as = self.ab_int(caster, data, "epicenter_slow_as", idx) as i16;
        let slow_ticks = self.ab_ticks(caster, data, "linger_duration", idx).max(1);
        let total_ticks = self.ab_ticks(caster, data, "AbilityDuration", idx).max(1);
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);

        if self.sand_king.epicenters.len() >= MAX_EPICENTERS {
            self.sand_king.epicenters.remove(0);
        }
        self.sand_king.epicenters.push(ActiveEpicenter {
            owner: caster,
            team: side,
            level_idx: idx as u8,
            pulses_total: pulses,
            pulses_done: 0,
            total_ticks,
            elapsed_ticks: 0,
            damage,
            damage_amp_bp: amp,
            base_radius,
            radius_inc,
            slow_ms,
            slow_as,
            slow_ticks,
        });
        self.apply_ability_mod(
            caster,
            ModifierKind::StatMod {
                effect: EffectId::EPICENTER,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::NONE,
            },
            Some(caster),
            AbilityId::EPICENTER,
            Some(total_ticks),
        );
        self.refresh_stats_of(caster);
        true
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_epicenter_pulse(
        &mut self,
        caster: Entity,
        center: Vec2,
        radius: i32,
        damage: i32,
        amp_bp: i32,
        slow_ms: i16,
        slow_as: i16,
        slow_ticks: u32,
    ) {
        // 7.42 BKB: Magical damage hits BKB'd enemies; slow respects BKB.
        let enemies = self.enemies_in_radius(caster, center, radius, true);
        for e in enemies {
            if damage > 0 {
                self.hits.push_back(Hit::spell(
                    Some(caster),
                    Some(Inflictor::Ability(AbilityId::EPICENTER)),
                    e,
                    damage,
                    DamageKind::Magical,
                    amp_bp,
                ));
            }
            let immune =
                self.is_debuff_immune(e) || self.stats.get(e).is_some_and(|s| s.spell_immune);
            if !immune {
                self.apply_ability_mod(
                    e,
                    ModifierKind::StatMod {
                        effect: EffectId::EPICENTER_SLOW,
                        dispel: CoreDispel::Basic,
                        stackable: false,
                        delta: StatDelta {
                            move_speed_pct: slow_ms,
                            attack_speed: slow_as,
                            ..StatDelta::ZERO
                        },
                        flags: ModFlags::NONE,
                    },
                    Some(caster),
                    AbilityId::EPICENTER,
                    Some(slow_ticks),
                );
                self.refresh_stats_of(e);
            }
        }
    }

    /// Per-tick Sand King update: advances Sand Storms, Epicenters, and Shard passive pulses.
    pub(crate) fn tick_sand_king(&mut self) {
        self.tick_sand_storms();
        self.tick_epicenters();
        self.tick_epicenter_shard();
        self.tick_burrowstrike_trails();
    }

    fn tick_sand_storms(&mut self) {
        if self.sand_king.storms.is_empty() {
            return;
        }
        let storms = std::mem::take(&mut self.sand_king.storms);
        let mut kept = Vec::with_capacity(storms.len());
        for mut st in storms {
            if !self.alive(st.owner) || st.remaining_ticks == 0 {
                self.remove_sand_storm_mod(st.owner);
                continue;
            }
            let widened_rad = self.widened_of(st.owner, st.radius);
            let inside = self
                .pos(st.owner)
                .is_some_and(|p| p.within(st.center, widened_rad));
            if !inside {
                self.remove_sand_storm_mod(st.owner);
                continue;
            }

            // Fade delay -> invisibility while inside Sand Storm.
            if !st.invisible {
                if st.fade_left <= 1 {
                    st.fade_left = 0;
                    st.invisible = true;
                    self.set_sand_storm_invis(st.owner, true);
                } else {
                    st.fade_left -= 1;
                }
            }

            // Periodic Magical damage + L25 slow/blind aura.
            if st.next_beat_in <= 1 {
                st.next_beat_in = st.tick_rate;
                self.pulse_sand_storm(&st);
            } else {
                st.next_beat_in -= 1;
            }

            st.remaining_ticks = st.remaining_ticks.saturating_sub(1);
            if st.remaining_ticks > 0 {
                kept.push(st);
            } else {
                self.remove_sand_storm_mod(st.owner);
            }
        }
        self.sand_king.storms = kept;
    }

    fn pulse_sand_storm(&mut self, st: &ActiveSandStorm) {
        let beat_dmg = st.dps * i32::from(st.tick_rate) / rules::TICKS_PER_SECOND as i32;
        let enemies = self.enemies_in_radius(st.owner, st.center, st.radius, true);
        for e in enemies {
            if beat_dmg > 0 {
                self.hits.push_back(Hit::spell(
                    Some(st.owner),
                    Some(Inflictor::Ability(AbilityId::SAND_STORM)),
                    e,
                    beat_dmg,
                    DamageKind::Magical,
                    st.damage_amp_bp,
                ));
            }
            if (st.slow_pct > 0 || st.blind_pct > 0)
                && !self.is_debuff_immune(e)
                && !self.stats.get(e).is_some_and(|s| s.spell_immune)
            {
                self.apply_ability_mod(
                    e,
                    ModifierKind::StatMod {
                        effect: EffectId::SAND_STORM_SLOW,
                        dispel: CoreDispel::Basic,
                        stackable: false,
                        delta: StatDelta {
                            move_speed_pct: -st.slow_pct,
                            evasion_pct: -st.blind_pct,
                            ..StatDelta::ZERO
                        },
                        flags: ModFlags::NONE,
                    },
                    Some(st.owner),
                    AbilityId::SAND_STORM,
                    Some(15),
                );
                self.refresh_stats_of(e);
            }
        }
    }

    fn tick_epicenters(&mut self) {
        if self.sand_king.epicenters.is_empty() {
            return;
        }
        let epis = std::mem::take(&mut self.sand_king.epicenters);
        let mut kept = Vec::with_capacity(epis.len());
        for mut ep in epis {
            if !self.alive(ep.owner) {
                continue;
            }
            ep.elapsed_ticks = ep.elapsed_ticks.saturating_add(1);
            let target_done = ((u64::from(ep.elapsed_ticks) * u64::from(ep.pulses_total))
                / u64::from(ep.total_ticks.max(1)))
            .min(u64::from(ep.pulses_total)) as u16;
            if let Some(pos) = self.pos(ep.owner) {
                while ep.pulses_done < target_done {
                    let rad = ep.base_radius + i32::from(ep.pulses_done) * ep.radius_inc;
                    self.emit_epicenter_pulse(
                        ep.owner,
                        pos,
                        rad,
                        ep.damage,
                        ep.damage_amp_bp,
                        ep.slow_ms,
                        ep.slow_as,
                        ep.slow_ticks,
                    );
                    ep.pulses_done += 1;
                }
            }
            if ep.elapsed_ticks < ep.total_ticks && ep.pulses_done < ep.pulses_total {
                kept.push(ep);
            }
        }
        self.sand_king.epicenters = kept;
    }

    /// Aghanim's Shard passive Epicenter pulse every `shard_interval` (3.0s) around any living
    /// non-illusion hero who has Epicenter learned and Shard active.
    fn tick_epicenter_shard(&mut self) {
        let holders: Vec<(Entity, u8)> = self
            .entities
            .iter()
            .filter_map(|e| {
                if !self.alive(e) || self.wears_illusion(e) || !self.has_shard(e) {
                    return None;
                }
                let lvl = self.carried_level(e, AbilityId::EPICENTER);
                (lvl > 0).then_some((e, lvl))
            })
            .collect();
        self.sand_king
            .shard_timers
            .retain(|t| holders.iter().any(|(e, _)| *e == t.owner));
        for (owner, lvl) in holders {
            let idx = usize::from(lvl - 1).min(2);
            let data = &SANDKING_EPICENTER;
            if self.ab_int(owner, data, "proc_passively", idx) <= 0 {
                continue;
            }
            let interval = self
                .ab_ticks(owner, data, "shard_interval", idx)
                .clamp(1, u32::from(u16::MAX)) as u16;
            let trigger = if let Some(timer) = self
                .sand_king
                .shard_timers
                .iter_mut()
                .find(|t| t.owner == owner)
            {
                if timer.next_in <= 1 {
                    timer.next_in = interval;
                    true
                } else {
                    timer.next_in -= 1;
                    false
                }
            } else {
                if self.sand_king.shard_timers.len() < MAX_SHARD_TIMERS {
                    self.sand_king.shard_timers.push(EpicenterShardTimer {
                        owner,
                        next_in: interval,
                    });
                }
                false
            };
            if trigger && let Some(pos) = self.pos(owner) {
                let rad = self.ab_int(owner, data, "shard_radius", idx);
                let dmg = self.ab_int(owner, data, "epicenter_damage", idx);
                let slow_ms = self.ab_int(owner, data, "epicenter_slow", idx) as i16;
                let slow_as = self.ab_int(owner, data, "epicenter_slow_as", idx) as i16;
                let slow_ticks = self.ab_ticks(owner, data, "linger_duration", idx).max(1);
                let amp = self.outgoing_spell_amp_bp(Some(owner), DamageKind::Magical);
                self.emit_epicenter_pulse(owner, pos, rad, dmg, amp, slow_ms, slow_as, slow_ticks);
            }
        }
    }

    pub(crate) fn teardown_sand_king(&mut self, entity: Entity, full: bool) {
        if full {
            self.sand_king.trails.retain(|trail| trail.caster != entity);
        }
        self.end_sand_storm(entity);
        self.sand_king.epicenters.retain(|e| e.owner != entity);
        self.sand_king.shard_timers.retain(|t| t.owner != entity);
    }
}
