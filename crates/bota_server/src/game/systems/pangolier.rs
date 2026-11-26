//! Pangolier (`npc_dota_hero_pangolier`) — Dota 7.42:
//! - Q — Swashbuckle (`pangolier_swashbuckle`)
//! - W — Shield Crash (`pangolier_shield_crash`, Scepter 4-way Swashbuckle slashes)
//! - E — Lucky Shot (`pangolier_lucky_shot`, breakable PRNG armor + AS slow)
//! - D (Shard) — Roll Up (`pangolier_rollup`) + Stop (`pangolier_rollup_stop`)
//! - R — Rolling Thunder (`pangolier_gyroshell`) + Stop (`pangolier_gyroshell_stop`)
//! - Innate — Fortune Favors the Bold (`pangolier_fortune_favors_the_bold`, breakable aura)

use bota_core::heroes::pangolier::data::{
    PANGOLIER_FORTUNE_FAVORS_THE_BOLD, PANGOLIER_GYROSHELL, PANGOLIER_LUCKY_SHOT, PANGOLIER_ROLLUP,
    PANGOLIER_SHIELD_CRASH, PANGOLIER_SWASHBUCKLE,
};
use bota_core::{
    AbilityData, BarrierKind, Control, Dispel as CoreDispel, ItemPotency, ModFlags,
    ModifierKind as Mk, Odds, StatDelta, facing_towards, move_towards, point_ahead, rules as r,
    turn_towards,
};
use bota_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Target, UnitKind, Vec2,
};

use crate::engine::{Entity, Fnv, StateHash, state_hash};
use crate::game::{
    CooldownAdjust, Dispel, DispelPower, InstantAttackSpec, Landed, PseudoRandom, Purpose,
    RemovalReason, UnitOrder, World, wire_id,
};

const MAX_PANGOLIER_SWASH: usize = 16;
const MAX_PANGOLIER_HOPS: usize = 16;
const MAX_PANGOLIER_ROLLS: usize = 16;
const MAX_PANGOLIER_ROLLUPS: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SwashbuckleState {
    pub caster: Entity,
    pub lvl: usize,
    pub dash_target: Vec2,
    pub slash_dir: Angle,
    pub dashing: bool,
    pub strikes_left: u8,
    pub next_strike_ticks: u16,
}

impl StateHash for SwashbuckleState {
    fn state_hash(&self, fnv: &mut Fnv) {
        self.caster.state_hash(fnv);
        (self.lvl as u8).state_hash(fnv);
        self.dash_target.state_hash(fnv);
        self.slash_dir.state_hash(fnv);
        self.dashing.state_hash(fnv);
        self.strikes_left.state_hash(fnv);
        self.next_strike_ticks.state_hash(fnv);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShieldCrashHop {
    pub caster: Entity,
    pub lvl: usize,
    pub start: Vec2,
    pub dest: Vec2,
    pub elapsed: u16,
    pub total: u16,
}

impl StateHash for ShieldCrashHop {
    fn state_hash(&self, fnv: &mut Fnv) {
        self.caster.state_hash(fnv);
        (self.lvl as u8).state_hash(fnv);
        self.start.state_hash(fnv);
        self.dest.state_hash(fnv);
        self.elapsed.state_hash(fnv);
        self.total.state_hash(fnv);
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GyroshellState {
    pub caster: Entity,
    pub lvl: usize,
    pub motion: RollMotion,
    pub ticks_left: u16,
    pub swapped: bool,
    pub cd_end_tick: u32,
}

impl StateHash for GyroshellState {
    fn state_hash(&self, fnv: &mut Fnv) {
        self.caster.state_hash(fnv);
        (self.lvl as u8).state_hash(fnv);
        self.motion.state_hash(fnv);
        self.ticks_left.state_hash(fnv);
        self.swapped.state_hash(fnv);
        self.cd_end_tick.state_hash(fnv);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RollUpState {
    pub caster: Entity,
    pub ticks_left: u16,
    pub swapped: bool,
    pub cd_end_tick: u32,
    pub rolling: Option<RollMotion>,
    pub roll_ticks: u16,
}

impl StateHash for RollUpState {
    fn state_hash(&self, fnv: &mut Fnv) {
        self.caster.state_hash(fnv);
        self.ticks_left.state_hash(fnv);
        self.swapped.state_hash(fnv);
        self.cd_end_tick.state_hash(fnv);
        self.rolling.state_hash(fnv);
        self.roll_ticks.state_hash(fnv);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RollMotion {
    pub facing: Angle,
    pub bounce: Option<Angle>,
    pub bounce_ticks: u16,
    pub ramp_ticks: u16,
}

impl RollMotion {
    fn new(facing: Angle) -> Self {
        Self {
            facing,
            bounce: None,
            bounce_ticks: 0,
            ramp_ticks: 0,
        }
    }
}

state_hash!(RollMotion {
    facing,
    bounce,
    bounce_ticks,
    ramp_ticks
});

/// Match-scoped Pangolier runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PangolierState {
    pub swashbuckles: Vec<SwashbuckleState>,
    pub hops: Vec<ShieldCrashHop>,
    pub rolls: Vec<GyroshellState>,
    pub rollups: Vec<RollUpState>,
}

impl PangolierState {
    pub fn is_empty(&self) -> bool {
        self.swashbuckles.is_empty()
            && self.hops.is_empty()
            && self.rolls.is_empty()
            && self.rollups.is_empty()
    }
}

impl StateHash for PangolierState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if self.is_empty() {
            return;
        }
        fnv.u8(0x32);
        self.swashbuckles.state_hash(fnv);
        self.hops.state_hash(fnv);
        self.rolls.state_hash(fnv);
        self.rollups.state_hash(fnv);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for PangolierState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        let caster = Entity::high();
        let start = Vec2::from_ints(512, 768);
        let dest = Vec2::from_ints(712, 768);
        let facing = Angle { brads: 1000 };
        let motion = RollMotion {
            facing,
            bounce: Some(Angle { brads: 20_000 }),
            bounce_ticks: 6,
            ramp_ticks: 15,
        };
        Self {
            swashbuckles: vec![SwashbuckleState {
                caster,
                lvl: 2,
                dash_target: dest,
                slash_dir: facing,
                dashing: true,
                strikes_left: 3,
                next_strike_ticks: 2,
            }],
            hops: vec![ShieldCrashHop {
                caster,
                lvl: 2,
                start,
                dest,
                elapsed: 3,
                total: 10,
            }],
            rolls: vec![GyroshellState {
                caster,
                lvl: 1,
                motion,
                ticks_left: 200,
                swapped: true,
                cd_end_tick: 900,
            }],
            rollups: vec![RollUpState {
                caster,
                ticks_left: 30,
                swapped: true,
                cd_end_tick: 20,
                rolling: Some(motion),
                roll_ticks: 10,
            }],
        }
    }
}

impl World {
    pub(crate) fn is_pangolier_rolling(&self, u: Entity) -> bool {
        self.pangolier.rolls.iter().any(|r| r.caster == u)
    }

    pub(crate) fn is_pangolier_rolled_up(&self, u: Entity) -> bool {
        self.pangolier.rollups.iter().any(|r| r.caster == u)
    }

    #[cfg(test)]
    pub(crate) fn has_fortune_favors_the_bold_debuff(&self, u: Entity) -> bool {
        let immune = self.is_debuff_immune(u);
        self.modifiers.get(u).is_some_and(|m| {
            m.active().any(|h| {
                h.kind.effect_id() == Ef::FORTUNE_FAVORS_THE_BOLD
                    && !crate::game::modifier_suppressed_by_immunity(h, immune)
            })
        })
    }

    /// Q — Swashbuckle: dashes to target point and fires 4 rapid line slashes applying instant attacks.
    pub(crate) fn cast_swashbuckle(
        &mut self,
        u: Entity,
        lvl: usize,
        target: Target,
    ) -> Option<CooldownAdjust> {
        if self.pangolier_has_hop(u) {
            return None;
        }
        let (point, slash_dir) = match target {
            Target::Vector { start, end } => (Target::Pos(start), Some(facing_towards(start, end))),
            Target::Pos(_) => (target, None),
            _ => return None,
        };
        let (from, dash_target, _) = self.validate_point_cast(u, Ab::SWASHBUCKLE, point, None)?;
        let slash_dir = slash_dir.unwrap_or_else(|| {
            if from == dash_target {
                self.facing_of(u)
            } else {
                facing_towards(from, dash_target)
            }
        });
        let d = &PANGOLIER_SWASHBUCKLE;
        let strikes = self.ab_int(u, d, "strikes", lvl).clamp(1, 10) as u8;
        if self.is_pangolier_rolling(u) {
            self.end_gyroshell(u);
        }
        if self.is_pangolier_rolled_up(u) {
            self.end_rollup(u);
        }
        if let Some(index) = self
            .pangolier
            .swashbuckles
            .iter()
            .position(|state| state.caster == u)
        {
            self.end_swashbuckle(index);
        }
        if self.pangolier.swashbuckles.len() >= MAX_PANGOLIER_SWASH {
            self.end_swashbuckle(0);
        }
        self.pangolier.swashbuckles.push(SwashbuckleState {
            caster: u,
            lvl,
            dash_target,
            slash_dir,
            dashing: true,
            strikes_left: strikes,
            next_strike_ticks: 0,
        });
        self.forget_walk(u);
        Some(CooldownAdjust::Set(self.ab_ticks(
            u,
            d,
            "AbilityCooldown",
            lvl,
        )))
    }

    fn fire_swashbuckle_slash(&mut self, caster: Entity, lvl: usize, dir: Angle, scale_bp: u16) {
        let Some(origin) = self.pos(caster) else {
            return;
        };
        let d = &PANGOLIER_SWASHBUCKLE;
        let range = self.ab_int(caster, d, "range", lvl);
        let radius = self.widened_of(caster, self.ab_int(caster, d, "start_radius", lvl));
        let base_dmg = self.ab_int(caster, d, "damage", lvl);
        let atk_pct = self.ab_int(caster, d, "attack_damage", lvl);
        let hero_atk = self.stats.get(caster).map_or(0, |s| s.damage);
        let slash_dmg = (base_dmg + (hero_atk * atk_pct) / 100).max(1);
        let slow_dur = self.ab_ticks(caster, d, "slow_duration", lvl);
        let slow_pct = self.ab_int(caster, d, "slow_percent", lvl).abs();
        let end = point_ahead(origin, dir, Fixed::from_int(range));
        let potency = self.ab_int(caster, d, "potency", lvl).clamp(0, 100) as u8;
        let targets = self.enemies_in_radius(caster, origin, range + radius.to_int(), true);
        for enemy in targets {
            if !self.pos(enemy).is_some_and(|point| {
                bota_core::segment_distance_squared(point, origin, end) <= radius.squared_raw()
            }) {
                continue;
            }
            let mut spec = InstantAttackSpec::with_procs(caster, enemy);
            spec.damage_override = Some(slash_dmg);
            spec.damage_scale_bp = scale_bp;
            spec.item_potency = Some(ItemPotency::from_percent(potency));
            self.perform_instant_attack(spec);
            if slow_dur > 0 && slow_pct > 0 {
                let slow_mod = Mk::StatMod {
                    effect: Ef::SWASHBUCKLE_SLOW,
                    dispel: CoreDispel::Basic,
                    stackable: false,
                    delta: StatDelta {
                        move_speed_pct: -(slow_pct as i16),
                        ..StatDelta::ZERO
                    },
                    flags: ModFlags::NONE,
                };
                self.apply_ability_mod(
                    enemy,
                    slow_mod,
                    Some(caster),
                    Ab::SWASHBUCKLE,
                    Some(slow_dur),
                );
            }
        }
    }

    /// W — Shield Crash: forward hop dealing AoE Physical damage and granting an all-damage barrier.
    pub(crate) fn cast_shield_crash(&mut self, u: Entity, lvl: usize) -> Option<CooldownAdjust> {
        if let Some(index) = self
            .pangolier
            .swashbuckles
            .iter()
            .position(|state| state.caster == u)
        {
            self.end_swashbuckle(index);
        }
        let start = self.pos(u)?;
        let d = &PANGOLIER_SHIELD_CRASH;
        let dist = if self.is_pangolier_rolled_up(u) {
            0
        } else {
            self.ab_int(u, d, "jump_horizontal_distance", lvl)
        };
        let dest = if dist > 0 {
            point_ahead(start, self.facing_of(u), Fixed::from_int(dist))
        } else {
            start
        };
        let dur_key = if self.is_pangolier_rolling(u) {
            "jump_duration_gyroshell"
        } else {
            "jump_duration"
        };
        let total = self.ab_ticks(u, d, dur_key, lvl).max(1) as u16;
        if let Some(index) = self.pangolier.hops.iter().position(|hop| hop.caster == u) {
            self.cancel_shield_crash(index);
        }
        if self.pangolier.hops.len() >= MAX_PANGOLIER_HOPS {
            self.cancel_shield_crash(0);
        }
        self.pangolier.hops.push(ShieldCrashHop {
            caster: u,
            lvl,
            start,
            dest,
            elapsed: 0,
            total,
        });
        let hop_mod = Mk::StatMod {
            effect: Ef::SHIELD_CRASH_JUMP,
            dispel: CoreDispel::No,
            stackable: false,
            delta: StatDelta::ZERO,
            flags: ModFlags::FLYING.and(ModFlags::PHASED),
        };
        self.apply_ability_mod(
            u,
            hop_mod,
            Some(u),
            Ab::SHIELD_CRASH,
            Some(u32::from(total) + 2),
        );
        self.push.remove(u);
        self.forget_walk(u);
        self.refresh_stats_of(u);
        Some(CooldownAdjust::Set(self.ab_ticks(
            u,
            d,
            "AbilityCooldown",
            lvl,
        )))
    }

    fn cancel_shield_crash(&mut self, index: usize) {
        let caster = self.pangolier.hops.remove(index).caster;
        self.clear_shield_crash_jump(caster);
        self.refresh_stats_of(caster);
        if let Some(at) = self.pos(caster) {
            self.land_forced_move(caster, at);
        }
    }

    fn clear_shield_crash_jump(&mut self, caster: Entity) {
        self.remove_modifiers_where(caster, RemovalReason::Replaced, |held| {
            held.kind.effect_id() == Ef::SHIELD_CRASH_JUMP
        });
    }

    fn land_shield_crash(&mut self, hop: ShieldCrashHop) {
        let u = hop.caster;
        self.clear_shield_crash_jump(u);
        if !self.alive(u) {
            return;
        }
        self.refresh_stats_of(u);
        let landing = self.land_forced_move(u, hop.dest);
        let d = &PANGOLIER_SHIELD_CRASH;
        let radius = self.ab_int(u, d, "radius", hop.lvl);
        let dmg = self.ab_int(u, d, "damage", hop.lvl);
        let base_shield = self.ab_int(u, d, "base_shield", hop.lvl);
        let hero_shield = self.ab_int(u, d, "hero_shield", hop.lvl);
        let dur = self.ab_ticks(u, d, "duration", hop.lvl);
        let amp = self.outgoing_spell_amp_bp(Some(u), Dk::Physical);
        let enemies = self.enemies_in_radius(u, landing, radius, true);
        let mut hero_hits = 0i32;
        for v in enemies {
            if self.is_real_hero(v) {
                hero_hits += 1;
            }
            self.push_spell_hit(Some(u), Ab::SHIELD_CRASH, v, dmg, Dk::Physical, amp);
        }
        let total_barrier = base_shield + hero_shield * hero_hits;
        if total_barrier > 0 {
            let barrier = Mk::Barrier {
                effect: Ef::SHIELD_CRASH_BUFF,
                dispel: CoreDispel::Basic,
                kind: BarrierKind::All,
                remaining: total_barrier,
            };
            self.apply_ability_mod(u, barrier, Some(u), Ab::SHIELD_CRASH, Some(dur));
        }
        if self.has_scepter(u) {
            let swash_lvl = usize::from(self.carried_level(u, Ab::SWASHBUCKLE).max(1) - 1);
            let out_pct = self.ab_int(u, d, "scepter_damage_outgoing_tooltip", hop.lvl);
            let scale_bp = ((out_pct.clamp(1, 200) as u32) * 100) as u16;
            let base_facing = self.facing_of(u);
            for q in 0..4u16 {
                let dir = Angle {
                    brads: base_facing.brads.wrapping_add(q.wrapping_mul(16384)),
                };
                self.fire_swashbuckle_slash(u, swash_lvl, dir, scale_bp);
                self.fire_swashbuckle_slash(u, swash_lvl, dir, scale_bp);
            }
        }
        self.refresh_stats_of(u);
    }

    pub(crate) fn on_damage_pangolier(&mut self, felt: &[Landed]) {
        for blow in felt {
            let Some(source) = blow.source else { continue };
            if blow.reflected || blow.removal || !self.hostile(source, blow.target) {
                continue;
            }
            if blow.attack {
                self.trigger_rollup_roll_away(blow.target, source);
            }
            if blow.amount > 0
                && self.alive(blow.target)
                && (blow.attack
                    || (blow.spell
                        && matches!(blow.inflictor, Some(bota_proto::Inflictor::Ability(_)))))
            {
                self.try_lucky_shot(source, blow.target);
            }
        }
    }

    fn try_lucky_shot(&mut self, by: Entity, on: Entity) {
        if self.broken(by) || self.wears_illusion(by) {
            return;
        }
        let lvl = self.carried_level(by, Ab::LUCKY_SHOT);
        if lvl == 0 {
            return;
        }
        let Some(kind) = self.kind.get(on).copied() else {
            return;
        };
        if bota_core::kind_def(kind).structure
            || matches!(kind, UnitKind::Ward | UnitKind::Courier)
            || self.is_debuff_immune(on)
        {
            return;
        }
        let idx = usize::from(lvl - 1);
        let d = &PANGOLIER_LUCKY_SHOT;
        let chance = self.ab_int(by, d, "chance_pct", idx).clamp(0, 100) as u8;
        let odds = self.fortune_proc_odds(by, on, Odds::percent(chance));
        let rng = &self.rng;
        let bank = self.prd.get_or_insert_with(by, Default::default);
        let prd = bank.lucky_shot.get_or_insert_with(|| {
            PseudoRandom::new(rng.for_unit(Purpose::LuckyShot, wire_id(by), 0))
        });
        if !prd.roll(odds) {
            return;
        }
        let dur = self.ab_ticks(by, d, "duration", idx);
        let armor = self.ab_int(by, d, "armor", idx);
        let attack_slow = self.ab_int(by, d, "attack_slow", idx).abs();
        let debuff = Mk::StatMod {
            effect: Ef::LUCKY_SHOT,
            dispel: CoreDispel::Basic,
            stackable: false,
            delta: StatDelta {
                armor_tenths: -(armor * 10) as i16,
                attack_speed: -(attack_slow as i16),
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
        };
        self.apply_ability_mod(on, debuff, Some(by), Ab::LUCKY_SHOT, Some(dur));
        self.refresh_stats_of(on);
    }

    /// D (Shard) — Roll Up: curls into a stationary debuff-immune ball, pausing Rolling Thunder.
    pub(crate) fn cast_rollup(&mut self, u: Entity, _lvl: usize) -> bool {
        if self.is_pangolier_rolled_up(u) {
            return false;
        }
        let d = &PANGOLIER_ROLLUP;
        let dur = self.ab_ticks(u, d, "duration", 0).max(1) as u16;
        let mr = self.ab_int(u, d, "magic_resistance", 0);
        if self.pangolier.rollups.len() >= MAX_PANGOLIER_ROLLUPS {
            self.end_rollup(self.pangolier.rollups[0].caster);
        }
        self.remove_modifiers_where(u, RemovalReason::Replaced, |held| {
            held.kind.effect_id() == Ef::GYROSHELL
        });
        self.pangolier.rollups.push(RollUpState {
            caster: u,
            ticks_left: dur,
            swapped: false,
            cd_end_tick: 0,
            rolling: None,
            roll_ticks: 0,
        });
        let rollup_mod = Mk::StatMod {
            effect: Ef::ROLLUP,
            dispel: CoreDispel::No,
            stackable: false,
            delta: StatDelta {
                magic_resist_pct: mr as i16,
                ..StatDelta::ZERO
            },
            flags: ModFlags::DEBUFF_IMMUNE
                .and(ModFlags::ROOTED)
                .and(ModFlags::DISARMED),
        };
        self.apply_ability_mod(u, rollup_mod, Some(u), Ab::ROLLUP, Some(u32::from(dur) + 2));
        self.forget_walk(u);
        self.refresh_stats_of(u);
        true
    }

    /// End Roll Up early.
    pub(crate) fn cast_rollup_stop(&self, u: Entity) -> bool {
        self.is_pangolier_rolled_up(u)
    }

    pub(crate) fn finish_pangolier_slot_cast(&mut self, unit: Entity, ability: Ab) {
        match ability {
            Ab::ROLLUP_STOP => self.end_rollup(unit),
            Ab::GYROSHELL_STOP => self.end_gyroshell(unit),
            _ => {}
        }
    }

    pub(crate) fn refresh_rollup_cooldown(&mut self, unit: Entity) {
        if let Some(state) = self
            .pangolier
            .rollups
            .iter_mut()
            .find(|state| state.caster == unit)
        {
            state.cd_end_tick = 0;
        }
    }

    fn end_rollup(&mut self, u: Entity) {
        let Some(index) = self
            .pangolier
            .rollups
            .iter()
            .position(|state| state.caster == u)
        else {
            return;
        };
        let state = self.pangolier.rollups.remove(index);
        self.swap_ability_slot_out(u, Ab::ROLLUP_STOP, Ab::ROLLUP, state.cd_end_tick);
        if state.rolling.is_some()
            && let Some(pos) = self.pos(u)
        {
            self.land_forced_move(u, pos);
        }
        self.remove_modifiers_where(u, RemovalReason::Replaced, |h| {
            h.kind.effect_id() == Ef::ROLLUP
        });
        if let Some(roll) = self.pangolier.rolls.iter().find(|roll| roll.caster == u) {
            let mr = self.ab_int(u, &PANGOLIER_GYROSHELL, "magic_resistance", roll.lvl);
            self.apply_ability_mod(
                u,
                Self::gyroshell_mod(mr),
                Some(u),
                Ab::GYROSHELL,
                Some(u32::from(roll.ticks_left) + 2),
            );
        }
        self.refresh_stats_of(u);
    }

    fn gyroshell_mod(mr: i32) -> Mk {
        Mk::StatMod {
            effect: Ef::GYROSHELL,
            dispel: CoreDispel::No,
            stackable: false,
            delta: StatDelta {
                magic_resist_pct: mr as i16,
                ..StatDelta::ZERO
            },
            flags: ModFlags::DEBUFF_IMMUNE
                .and(ModFlags::UNSLOWABLE)
                .and(ModFlags::PHASED),
        }
    }

    /// R — Rolling Thunder: basic dispel, debuff immunity, and steerable knockback/stun roll.
    pub(crate) fn cast_gyroshell(&mut self, u: Entity, lvl: usize) -> Option<CooldownAdjust> {
        let d = &PANGOLIER_GYROSHELL;
        self.dispel(u, Dispel::Debuffs, DispelPower::Basic);
        let dur = self.ab_ticks(u, d, "duration", lvl).max(1) as u16;
        let mr = self.ab_int(u, d, "magic_resistance", lvl);
        let facing = self.facing_of(u);
        if self.is_pangolier_rolling(u) {
            self.end_gyroshell(u);
        }
        if self.pangolier.rolls.len() >= MAX_PANGOLIER_ROLLS {
            self.end_gyroshell(self.pangolier.rolls[0].caster);
        }
        self.pangolier.rolls.push(GyroshellState {
            caster: u,
            lvl,
            motion: RollMotion::new(facing),
            ticks_left: dur,
            swapped: false,
            cd_end_tick: 0,
        });
        self.apply_ability_mod(
            u,
            Self::gyroshell_mod(mr),
            Some(u),
            Ab::GYROSHELL,
            Some(u32::from(dur) + 2),
        );
        self.forget_walk(u);
        self.refresh_stats_of(u);
        Some(CooldownAdjust::Set(self.ab_ticks(
            u,
            d,
            "AbilityCooldown",
            lvl,
        )))
    }

    /// Stop Rolling Thunder immediately.
    pub(crate) fn cast_gyroshell_stop(&self, u: Entity) -> bool {
        self.is_pangolier_rolling(u)
    }

    fn end_gyroshell(&mut self, u: Entity) {
        let cd_end = self
            .pangolier
            .rolls
            .iter()
            .find(|r| r.caster == u)
            .map(|r| r.cd_end_tick);
        self.pangolier.rolls.retain(|r| r.caster != u);
        if let Some(cd) = cd_end {
            self.swap_ability_slot_out(u, Ab::GYROSHELL_STOP, Ab::GYROSHELL, cd);
        }
        self.remove_modifiers_where(u, RemovalReason::Replaced, |h| {
            h.kind.effect_id() == Ef::GYROSHELL
        });
        if let Some(pos) = self.pos(u) {
            self.land_forced_move(u, pos);
        }
        self.refresh_stats_of(u);
    }

    pub(crate) fn tick_pangolier(&mut self) {
        self.tick_pangolier_fortune_aura();
        self.tick_pangolier_swashbuckles();
        self.tick_pangolier_rollups();
        self.tick_pangolier_rolls();
        self.tick_pangolier_hops();
    }

    fn tick_pangolier_fortune_aura(&mut self) {
        if !self.tick.is_multiple_of(6) {
            return;
        }
        let d = &PANGOLIER_FORTUNE_FAVORS_THE_BOLD;
        let bearers: Vec<(Entity, Vec2, i32)> = self
            .seats
            .iter()
            .filter_map(|seat| {
                let u = seat.unit?;
                if !self.alive(u)
                    || self.broken(u)
                    || self.is_out_of_world(u)
                    || !self.has_ability_or_innate(u, Ab::FORTUNE_FAVORS_THE_BOLD)
                {
                    return None;
                }
                let pos = self.pos(u)?;
                let radius = self.ab_int(u, d, "aura_radius", 0);
                Some((u, pos, radius))
            })
            .collect();
        for (u, pos, radius) in bearers {
            let enemies = self.enemies_in_radius(u, pos, radius, true);
            for v in enemies {
                let debuff = Mk::StatMod {
                    effect: Ef::FORTUNE_FAVORS_THE_BOLD,
                    dispel: CoreDispel::No,
                    stackable: false,
                    delta: StatDelta::ZERO,
                    flags: ModFlags::NONE,
                };
                self.apply_ability_mod(v, debuff, Some(u), Ab::FORTUNE_FAVORS_THE_BOLD, Some(15));
                self.refresh_stats_of(v);
            }
        }
    }

    pub(crate) fn fortune_proc_odds(&self, by: Entity, on: Entity, odds: Odds) -> Odds {
        if odds == Odds::NEVER
            || !self.hostile(by, on)
            || !self.alive(on)
            || self.broken(on)
            || self.is_out_of_world(on)
            || self.is_debuff_immune(by)
            || !self.has_ability_or_innate(on, Ab::FORTUNE_FAVORS_THE_BOLD)
        {
            return odds;
        }
        let data = &PANGOLIER_FORTUNE_FAVORS_THE_BOLD;
        let radius = self.widened_of(on, self.ab_int(on, data, "aura_radius", 0));
        let hull = self.hull.get(by).map_or(Fixed::ZERO, |hull| hull.bound);
        if !self
            .pos(by)
            .zip(self.pos(on))
            .is_some_and(|(from, to)| from.within(to, radius + hull))
        {
            return odds;
        }
        let chance = self.ab_int(on, data, "chance_reduce", 0);
        Odds::parts((u64::from(odds.get()) * (100 + chance).clamp(0, 100) as u64 / 100) as u32)
    }

    fn end_swashbuckle(&mut self, index: usize) {
        let state = self.pangolier.swashbuckles.remove(index);
        if state.dashing
            && let Some(at) = self.pos(state.caster)
        {
            self.land_forced_move(state.caster, at);
        }
    }

    pub(crate) fn pangolier_owns_movement(&self, caster: Entity) -> bool {
        self.pangolier
            .swashbuckles
            .iter()
            .any(|state| state.caster == caster)
            || self.pangolier_has_hop(caster)
            || (self.is_pangolier_rolling(caster) && !self.is_pangolier_rolled_up(caster))
            || self
                .pangolier
                .rollups
                .iter()
                .any(|state| state.caster == caster && state.rolling.is_some())
    }

    pub(crate) fn pangolier_has_hop(&self, caster: Entity) -> bool {
        self.pangolier.hops.iter().any(|hop| hop.caster == caster)
    }

    fn tick_pangolier_swashbuckles(&mut self) {
        if self.pangolier.swashbuckles.is_empty() {
            return;
        }
        let d = &PANGOLIER_SWASHBUCKLE;
        let mut i = 0;
        while i < self.pangolier.swashbuckles.len() {
            let s = self.pangolier.swashbuckles[i];
            if !self.alive(s.caster)
                || self.controlled(s.caster, Control::Stun)
                || self.is_cycloned(s.caster)
                || self.is_out_of_world(s.caster)
                || self.pangolier_has_hop(s.caster)
            {
                self.end_swashbuckle(i);
                continue;
            }
            if s.dashing {
                let speed = self.ab_int(s.caster, d, "dash_speed", s.lvl).max(1);
                let step = Fixed::from_ratio(speed, r::TICKS_PER_SECOND as i32);
                let cur = self.pos(s.caster).unwrap_or(s.dash_target);
                let next = move_towards(cur, s.dash_target, step);
                if let Some(tr) = self.transform.get_mut(s.caster) {
                    tr.pos = next;
                    tr.facing = s.slash_dir;
                }
                if next == s.dash_target {
                    self.land_forced_move(s.caster, s.dash_target);
                    self.pangolier.swashbuckles[i].dashing = false;
                    self.pangolier.swashbuckles[i].next_strike_ticks = 0;
                }
                i += 1;
                continue;
            }
            if self.pangolier.swashbuckles[i].next_strike_ticks > 0 {
                self.pangolier.swashbuckles[i].next_strike_ticks -= 1;
                i += 1;
                continue;
            }
            self.fire_swashbuckle_slash(s.caster, s.lvl, s.slash_dir, r::NOMINAL_BP as u16);
            let interval = self.ab_ticks(s.caster, d, "attack_interval", s.lvl).max(1) as u16;
            self.pangolier.swashbuckles[i].strikes_left = s.strikes_left.saturating_sub(1);
            self.pangolier.swashbuckles[i].next_strike_ticks = interval;
            if self.pangolier.swashbuckles[i].strikes_left == 0 {
                self.pangolier.swashbuckles.remove(i);
            } else {
                i += 1;
            }
        }
    }

    fn tick_pangolier_hops(&mut self) {
        if self.pangolier.hops.is_empty() {
            return;
        }
        let mut landed = Vec::new();
        let mut i = 0;
        while i < self.pangolier.hops.len() {
            let hop = &mut self.pangolier.hops[i];
            hop.elapsed = hop.elapsed.saturating_add(1);
            let cur_elapsed = hop.elapsed;
            let total = hop.total.max(1);
            let caster = hop.caster;
            let nx = hop.start.x.to_int()
                + ((hop.dest.x.to_int() - hop.start.x.to_int()) * i32::from(cur_elapsed))
                    / i32::from(total);
            let ny = hop.start.y.to_int()
                + ((hop.dest.y.to_int() - hop.start.y.to_int()) * i32::from(cur_elapsed))
                    / i32::from(total);
            if self.alive(caster)
                && let Some(tr) = self.transform.get_mut(caster)
            {
                tr.pos = Vec2::from_ints(nx, ny);
            }
            if cur_elapsed >= total || !self.alive(caster) {
                landed.push(self.pangolier.hops.remove(i));
            } else {
                i += 1;
            }
        }
        for hop in landed {
            self.land_shield_crash(hop);
        }
    }

    fn trigger_rollup_roll_away(&mut self, caster: Entity, attacker: Entity) {
        let Some(index) = self
            .pangolier
            .rollups
            .iter()
            .position(|state| state.caster == caster && state.rolling.is_none())
        else {
            return;
        };
        if !self.alive(caster) || self.is_out_of_world(caster) || self.pangolier_has_hop(caster) {
            return;
        }
        let Some((from, at)) = self.pos(attacker).zip(self.pos(caster)) else {
            return;
        };
        let facing = if from == at {
            self.facing_of(caster)
        } else {
            facing_towards(from, at)
        };
        let duration = self.ab_ticks(caster, &PANGOLIER_ROLLUP, "rollup_bounce_duration", 0);
        let state = &mut self.pangolier.rollups[index];
        state.rolling = Some(RollMotion::new(facing));
        state.roll_ticks = duration.max(1) as u16;
    }

    fn tick_pangolier_rollups(&mut self) {
        let mut done = Vec::new();
        for index in 0..self.pangolier.rollups.len() {
            let caster = self.pangolier.rollups[index].caster;
            if !self.pangolier.rollups[index].swapped {
                let cooldown = self.swap_ability_slot_in(caster, Ab::ROLLUP, Ab::ROLLUP_STOP);
                let state = &mut self.pangolier.rollups[index];
                state.swapped = true;
                state.cd_end_tick = cooldown;
            }
            let state = &mut self.pangolier.rollups[index];
            state.ticks_left = state.ticks_left.saturating_sub(1);
            if state.ticks_left == 0 || !self.alive(caster) {
                done.push(caster);
                continue;
            }
            self.advance_rollup(index, caster);
        }
        for caster in done {
            self.end_rollup(caster);
        }
    }

    fn advance_rollup(&mut self, index: usize, caster: Entity) {
        if self.pangolier_has_hop(caster) || self.is_out_of_world(caster) {
            return;
        }
        let Some(mut motion) = self.pangolier.rollups[index].rolling else {
            return;
        };
        self.advance_roll(caster, Ab::ROLLUP, &PANGOLIER_ROLLUP, 0, &mut motion);
        let state = &mut self.pangolier.rollups[index];
        state.roll_ticks = state.roll_ticks.saturating_sub(1);
        state.rolling = (state.roll_ticks > 0).then_some(motion);
        if state.rolling.is_none()
            && let Some(at) = self.pos(caster)
        {
            self.land_forced_move(caster, at);
        }
    }

    fn apply_roll_hits(
        &mut self,
        caster: Entity,
        ability: Ab,
        data: &AbilityData,
        lvl: usize,
        pos: Vec2,
    ) {
        let radius = self.ab_int(caster, data, "hit_radius", lvl);
        let knockback = self.ab_int(caster, data, "knockback_radius", lvl);
        let roll_level = self
            .carried_level(caster, Ab::GYROSHELL)
            .max(self.carried_level(caster, Ab::GYROSHELL_STOP));
        let stun_level = if ability == Ab::ROLLUP {
            usize::from(roll_level.saturating_sub(1))
        } else {
            lvl
        };
        let stun_ticks = self.ab_ticks(caster, data, "stun_duration", stun_level);
        let damage = self.roll_collision_damage(caster, roll_level, ability == Ab::GYROSHELL);
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Physical);
        for victim in self.enemies_in_radius(caster, pos, radius, true) {
            let still_stunned = self.modifiers.get(victim).is_some_and(|modifiers| {
                modifiers.active().any(|held| {
                    held.source == Some(caster) && held.kind.effect_id() == Ef::GYROSHELL_STUNNED
                })
            });
            if still_stunned {
                continue;
            }
            if damage > 0 {
                self.push_spell_hit(Some(caster), ability, victim, damage, Dk::Physical, amp);
            }
            let stun = Mk::StatMod {
                effect: Ef::GYROSHELL_STUNNED,
                dispel: CoreDispel::Strong,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::STUNNED,
            };
            self.apply_ability_mod(victim, stun, Some(caster), ability, Some(stun_ticks));
            if self.is_debuff_immune(victim) {
                continue;
            }
            let knockback_ticks = self.ab_ticks(caster, data, "jump_recover_time", lvl).max(1);
            self.push_unit_away(caster, victim, ability, pos, knockback, knockback_ticks);
        }
    }

    fn roll_collision_damage(&self, caster: Entity, roll_level: u8, include_attack: bool) -> i32 {
        let Some(level) = roll_level.checked_sub(1).map(usize::from) else {
            return 0;
        };
        let data = &PANGOLIER_GYROSHELL;
        let base = self.ab_int(caster, data, "AbilityDamage", level);
        if !include_attack {
            return base;
        }
        let attack = self.stats.get(caster).map_or(0, |stats| stats.damage);
        base + attack * self.ab_int(caster, data, "damage_pct", level) / 100
    }

    fn advance_roll(
        &mut self,
        caster: Entity,
        ability: Ab,
        data: &AbilityData,
        lvl: usize,
        motion: &mut RollMotion,
    ) {
        let Some(at) = self.pos(caster) else { return };
        if motion.bounce_ticks > 0 {
            self.advance_roll_bounce(caster, motion);
            return;
        }
        let ramp = if ability == Ab::GYROSHELL {
            self.ab_ticks(caster, data, "move_speed_ramp_up_time", lvl)
                .max(1) as u16
        } else {
            1
        };
        motion.ramp_ticks = motion.ramp_ticks.saturating_add(1).min(ramp);
        let boosted = motion.ramp_ticks < ramp;
        if let Some(aim) = self
            .roll_steering_target(caster, ability)
            .filter(|&aim| aim != at)
        {
            let key = if boosted {
                "turn_rate_boosted"
            } else {
                "turn_rate"
            };
            let rate = self.ab_int(caster, data, key, lvl).max(1);
            let brads = ((rate * 65_536) / (360 * r::TICKS_PER_SECOND as i32)).max(1) as u16;
            motion.facing = turn_towards(motion.facing, facing_towards(at, aim), brads);
        }
        let speed = self.ab_int(caster, data, "forward_move_speed", lvl).max(1);
        let step = Fixed::from_ratio(
            speed * i32::from(motion.ramp_ticks),
            r::TICKS_PER_SECOND as i32 * i32::from(ramp),
        );
        let next = point_ahead(at, motion.facing, step);
        if self.roll_path_clear(caster, at, next) {
            if let Some(transform) = self.transform.get_mut(caster) {
                transform.pos = next;
                transform.facing = motion.facing;
            }
            let radius = self.ab_int(caster, data, "hit_radius", lvl);
            self.fell_trees_along(at, next, radius, caster);
            self.apply_roll_hits(caster, ability, data, lvl, next);
        } else {
            motion.bounce = Some(self.roll_bounce_direction(caster, at, next, motion.facing));
            motion.bounce_ticks = self.ab_ticks(caster, data, "bounce_duration", lvl).max(1) as u16;
        }
    }

    fn roll_steering_target(&self, caster: Entity, ability: Ab) -> Option<Vec2> {
        if let Some(UnitOrder::Move { pos }) = self.orders.get(caster).map(|orders| orders.current)
        {
            return Some(pos);
        }
        if ability == Ab::GYROSHELL
            && let Some(pending @ crate::game::PendingCast::Ability { slot, .. }) =
                self.pending_cast(caster)
            && self.ability_in(caster, slot) == Ab::SWASHBUCKLE
        {
            return self.cast_spot(caster, pending);
        }
        None
    }

    fn roll_path_clear(&self, caster: Entity, from: Vec2, to: Vec2) -> bool {
        let mut obstacles = self.walking_obstacles(caster, &[]);
        obstacles.field = &self.tree_clearance;
        self.tree_clearance.walkable(to) && obstacles.map_clear(from, to, Fixed::ZERO)
    }

    fn roll_bounce_direction(&self, caster: Entity, at: Vec2, next: Vec2, facing: Angle) -> Angle {
        let x_clear = self.roll_path_clear(caster, at, Vec2 { x: next.x, y: at.y });
        let y_clear = self.roll_path_clear(caster, at, Vec2 { x: at.x, y: next.y });
        let brads = match (x_clear, y_clear) {
            (true, false) => facing.brads.wrapping_neg(),
            (false, true) => 32_768u16.wrapping_sub(facing.brads),
            _ => facing.brads.wrapping_add(32_768),
        };
        Angle { brads }
    }

    fn advance_roll_bounce(&mut self, caster: Entity, motion: &mut RollMotion) {
        let Some(target) = motion.bounce else { return };
        let rate = bota_core::facing_gap(motion.facing, target).div_ceil(motion.bounce_ticks);
        motion.facing = turn_towards(motion.facing, target, rate);
        if let Some(transform) = self.transform.get_mut(caster) {
            transform.facing = motion.facing;
        }
        motion.bounce_ticks -= 1;
        if motion.bounce_ticks == 0 {
            motion.bounce = None;
            motion.ramp_ticks = 0;
        }
    }

    fn tick_pangolier_rolls(&mut self) {
        let mut done = Vec::new();
        for index in 0..self.pangolier.rolls.len() {
            let caster = self.pangolier.rolls[index].caster;
            if !self.pangolier.rolls[index].swapped {
                let cooldown = self.swap_ability_slot_in(caster, Ab::GYROSHELL, Ab::GYROSHELL_STOP);
                let roll = &mut self.pangolier.rolls[index];
                roll.swapped = true;
                roll.cd_end_tick = cooldown;
            }
            if !self.alive(caster) {
                done.push(caster);
                continue;
            }
            if self.is_pangolier_rolled_up(caster) {
                continue;
            }
            let roll = &mut self.pangolier.rolls[index];
            roll.ticks_left = roll.ticks_left.saturating_sub(1);
            if roll.ticks_left == 0 {
                done.push(caster);
                continue;
            }
            let (lvl, mut motion) = (roll.lvl, roll.motion);
            if !self.pangolier_has_hop(caster) && !self.is_out_of_world(caster) {
                self.advance_roll(
                    caster,
                    Ab::GYROSHELL,
                    &PANGOLIER_GYROSHELL,
                    lvl,
                    &mut motion,
                );
                self.pangolier.rolls[index].motion = motion;
            }
        }
        for caster in done {
            self.end_gyroshell(caster);
        }
    }

    /// Cleans up all Pangolier runtime state for `entity` on death, reincarnation, or `ResetHero`.
    pub(crate) fn teardown_pangolier(&mut self, entity: Entity, _full: bool) {
        if let Some(r) = self.pangolier.rolls.iter().find(|r| r.caster == entity) {
            let cd = r.cd_end_tick;
            self.swap_ability_slot_out(entity, Ab::GYROSHELL_STOP, Ab::GYROSHELL, cd);
        }
        if let Some(r) = self.pangolier.rollups.iter().find(|r| r.caster == entity) {
            let cd = r.cd_end_tick;
            self.swap_ability_slot_out(entity, Ab::ROLLUP_STOP, Ab::ROLLUP, cd);
        }
        self.pangolier.swashbuckles.retain(|s| s.caster != entity);
        self.pangolier.hops.retain(|h| h.caster != entity);
        self.pangolier.rolls.retain(|r| r.caster != entity);
        self.pangolier.rollups.retain(|r| r.caster != entity);
    }
}
