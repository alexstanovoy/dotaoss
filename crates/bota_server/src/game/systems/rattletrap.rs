//! Clockwerk (`npc_dota_hero_rattletrap`):
//! - Q — Battery Assault (`rattletrap_battery_assault`)
//! - W — Power Cogs (`rattletrap_power_cogs`)
//! - E — Rocket Flare (`rattletrap_rocket_flare`)
//! - D (Scepter) — Overclocking (`rattletrap_overclocking`)
//! - F (Shard) — Jetpack (`rattletrap_jetpack`) + Toggle (`rattletrap_jetpack_toggle`)
//! - R — Hookshot (`rattletrap_hookshot`)
//! - Innate — Armor Power (`rattletrap_armor_power`)

use bota_core::heroes::rattletrap::POWER_COG_UNIT;
use bota_core::heroes::rattletrap::data::{
    RATTLETRAP_BATTERY_ASSAULT, RATTLETRAP_HOOKSHOT, RATTLETRAP_JETPACK, RATTLETRAP_OVERCLOCKING,
    RATTLETRAP_POWER_COGS, RATTLETRAP_ROCKET_FLARE,
};
use bota_core::{
    Dispel as CoreDispel, ModFlags, ModifierKind as Mk, StatDelta, clamp_to_map, facing_towards,
    move_towards, per_tick, point_ahead, point_along, rules as r,
};
use bota_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, ItemId, Target,
    Team, UnitKind, Vec2,
};

use crate::engine::{Entity, Fnv, StateHash, state_hash};
use crate::game::{CooldownAdjust, Def, Modifier, Purpose, RemovalReason, World};

const COG_COUNT: usize = 8;
const MAX_COGS_PER_OWNER: usize = 16;
pub(crate) const MAX_ROCKET_FLARES: usize = 128;
const OVERCLOCKED_ROCKET_OFFSETS: [u16; 2] = [16_384, 49_152];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BatteryAssaultState {
    pub unit: Entity,
    pub level: u8,
    pub next_pulse_in: u16,
}
state_hash!(BatteryAssaultState {
    unit,
    level,
    next_pulse_in
});

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CogRing {
    pub owner: Entity,
    pub center: Vec2,
    pub radius: i32,
    pub trigger_dist: i32,
    pub damage: i32,
    pub mana_burn: i32,
    pub mana_burn_dmg_pct: i32,
    pub push_len: i32,
    pub push_ticks: u32,
    pub damage_amp_bp: i32,
    pub cogs: Vec<Cog>,
    pub level: u8,
}
state_hash!(CogRing {
    owner,
    center,
    radius,
    trigger_dist,
    damage,
    mana_burn,
    mana_burn_dmg_pct,
    push_len,
    push_ticks,
    damage_amp_bp,
    cogs,
    level
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cog {
    pub unit: Entity,
    pub armed: bool,
    pub destination: Option<Vec2>,
}
state_hash!(Cog {
    unit,
    armed,
    destination
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RocketProjectile {
    pub owner: Entity,
    pub team: Team,
    pub pos: Vec2,
    pub target: Vec2,
    pub speed_per_tick: Fixed,
    pub radius: i32,
    pub damage: i32,
    pub slow_pct: i16,
    pub slow_ticks: u32,
    pub vision_ticks: u32,
    pub flight_vision_radius: i32,
    pub flight_vision_ticks: u32,
    pub flight_vision_interval: u32,
    pub true_sight: bool,
    pub launch_at: u32,
    pub vision_at: u32,
    pub damage_amp_bp: i32,
}
state_hash!(RocketProjectile {
    owner,
    team,
    pos,
    target,
    speed_per_tick,
    radius,
    damage,
    slow_pct,
    slow_ticks,
    vision_ticks,
    flight_vision_radius,
    flight_vision_ticks,
    flight_vision_interval,
    true_sight,
    launch_at,
    vision_at,
    damage_amp_bp
});

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HookshotState {
    pub caster: Entity,
    pub team: Team,
    pub pos: Vec2,
    pub dir: Vec2,
    pub speed_per_tick: Fixed,
    pub dist_left: Fixed,
    pub latch_radius: i32,
    pub stun_radius: i32,
    pub stun_ticks: u32,
    pub damage: i32,
    pub damage_amp_bp: i32,
    pub latched: Option<Entity>,
    pub hit: Vec<Entity>,
    pub pull_until: u32,
}
state_hash!(HookshotState {
    caster,
    team,
    pos,
    dir,
    speed_per_tick,
    dist_left,
    latch_radius,
    stun_radius,
    stun_ticks,
    damage,
    damage_amp_bp,
    latched,
    hit,
    pull_until
});

/// Runtime state for Clockwerk; emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RattletrapState {
    pub battery: Vec<BatteryAssaultState>,
    pub cog_rings: Vec<CogRing>,
    pub rockets: Vec<RocketProjectile>,
    pub hooks: Vec<HookshotState>,
}

impl StateHash for RattletrapState {
    fn state_hash(&self, h: &mut Fnv) {
        if !self.battery.is_empty()
            || !self.cog_rings.is_empty()
            || !self.rockets.is_empty()
            || !self.hooks.is_empty()
        {
            h.u8(0x7d);
            self.battery.state_hash(h);
            self.cog_rings.state_hash(h);
            self.rockets.state_hash(h);
            self.hooks.state_hash(h);
        }
    }
}

#[cfg(test)]
impl crate::engine::Specimen for RattletrapState {
    fn low() -> Self {
        Self::default()
    }
    fn high() -> Self {
        Self {
            battery: vec![crate::engine::Specimen::high()],
            cog_rings: vec![crate::engine::Specimen::high()],
            rockets: vec![crate::engine::Specimen::high()],
            hooks: vec![crate::engine::Specimen::high()],
        }
    }
}

impl World {
    pub(crate) fn is_power_cog(&self, entity: Entity) -> bool {
        self.def
            .get(entity)
            .is_some_and(|Def(d)| core::ptr::eq(*d, &POWER_COG_UNIT))
    }

    pub(crate) fn has_overclocking(&self, unit: Entity) -> bool {
        self.wears_effect(unit, Ef::OVERCLOCKING)
    }

    pub(crate) fn jetpack_flying(&self, unit: Entity) -> bool {
        self.modifiers.get(unit).is_some_and(|mods| {
            mods.active().any(|held| {
                matches!(held.kind, Mk::StatMod {
                effect: Ef::JETPACK, flags, ..
            } if flags.has(ModFlags::FLYING))
            })
        })
    }

    pub(crate) fn can_consume_chainmail(&self, unit: Entity) -> bool {
        self.alive(unit)
            && self.has_ability_or_innate(unit, Ab::ARMOR_POWER)
            && !self.wears_illusion(unit)
    }

    pub(crate) fn consume_chainmail(&mut self, unit: Entity) {
        let armor = self.ab_int(
            unit,
            &bota_core::heroes::rattletrap::data::RATTLETRAP_ARMOR_POWER,
            "armor_per_chainmail",
            0,
        );
        self.add_modifier_stacks(
            unit,
            Some(unit),
            Some(Inflictor::Item(ItemId::CHAINMAIL)),
            Ef::ARMOR_POWER_CHAINMAIL,
            CoreDispel::No,
            1,
            u16::MAX,
            StatDelta {
                armor_tenths: (armor * 10) as i16,
                ..StatDelta::ZERO
            },
            None,
        );
    }

    /// Q — Battery Assault: periodic random-target shrapnel dealing Magical damage + 0.1s ministun.
    pub(crate) fn cast_battery_assault(&mut self, c: Entity, lvl: usize) -> bool {
        if !self.alive(c) {
            return false;
        }
        let d = &RATTLETRAP_BATTERY_ASSAULT;
        let dur = self.ab_ticks(c, d, "duration", lvl);
        self.apply_ability_mod(
            c,
            Mk::StatMod {
                effect: Ef::BATTERY_ASSAULT,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::NONE,
            },
            Some(c),
            Ab::BATTERY_ASSAULT,
            Some(dur),
        );
        self.rattletrap.battery.retain(|b| b.unit != c);
        self.rattletrap.battery.push(BatteryAssaultState {
            unit: c,
            level: lvl as u8,
            next_pulse_in: 1,
        });
        true
    }

    pub(crate) fn cast_power_cogs(&mut self, caster: Entity, level: usize) -> bool {
        let Some(center) = self.pos(caster).filter(|_| self.alive(caster)) else {
            return false;
        };
        let d = &RATTLETRAP_POWER_COGS;
        let (radius_key, trigger_key, push_key) = if self.has_overclocking(caster) {
            (
                "cogs_radius_overclock",
                "trigger_distance_overclock",
                "push_duration_overclock",
            )
        } else {
            ("cogs_radius", "trigger_distance", "push_duration")
        };
        let radius = self.ab_int(caster, d, radius_key, level);
        let duration = self.ab_ticks(caster, d, "duration", level);
        let hits = self.ab_int(caster, d, "attacks_to_destroy", level) as u16;
        self.remove_cog_rings(caster);
        let cogs = (0..COG_COUNT)
            .map(|index| {
                let angle = Angle {
                    brads: (index * 65536 / COG_COUNT) as u16,
                };
                let pos = point_ahead(center, angle, r::units(radius));
                self.spawn_power_cog(caster, pos, duration, hits)
            })
            .collect();
        self.rattletrap.cog_rings.push(CogRing {
            owner: caster,
            center,
            radius,
            trigger_dist: self.ab_int(caster, d, trigger_key, level),
            damage: self.ab_int(caster, d, "damage", level),
            mana_burn: self.ab_int(caster, d, "mana_burn", level),
            mana_burn_dmg_pct: self.ab_int(caster, d, "mana_burn_as_damage_pct", level),
            push_len: self.ab_int(caster, d, "push_length", level),
            push_ticks: self.ab_ticks(caster, d, push_key, level),
            damage_amp_bp: self.outgoing_spell_amp_bp(Some(caster), Dk::Magical),
            cogs,
            level: level as u8,
        });
        self.refresh_stats_of(caster);
        true
    }

    fn spawn_power_cog(&mut self, owner: Entity, pos: Vec2, duration: u32, hits: u16) -> Cog {
        let unit = self.spawn_timed_summon(
            owner,
            Ab::POWER_COGS,
            &POWER_COG_UNIT,
            pos,
            duration,
            Some(hits),
            MAX_COGS_PER_OWNER,
        );
        self.apply_ability_mod(
            unit,
            Mk::StatMod {
                effect: Ef::POWER_COG,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::NONE,
            },
            Some(owner),
            Ab::POWER_COGS,
            Some(duration),
        );
        Cog {
            unit,
            armed: true,
            destination: None,
        }
    }

    fn remove_cog_rings(&mut self, owner: Entity) {
        let previous: Vec<_> = self
            .rattletrap
            .cog_rings
            .extract_if(.., |ring| ring.owner == owner)
            .collect();
        for cog in previous.into_iter().flat_map(|ring| ring.cogs) {
            if self.entities.contains(cog.unit) {
                self.despawn(cog.unit);
            }
        }
    }

    pub(crate) fn cast_rocket_flare(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> Option<CooldownAdjust> {
        let (from, to, team) = self.validate_point_cast(caster, Ab::ROCKET_FLARE, target, None)?;
        let overclocked = self.has_overclocking(caster);
        let rocket_count = if overclocked {
            1 + OVERCLOCKED_ROCKET_OFFSETS.len()
        } else {
            1
        };
        if self.rattletrap.rockets.len() > MAX_ROCKET_FLARES - rocket_count {
            return None;
        }
        let d = &RATTLETRAP_ROCKET_FLARE;
        let charges = self.ab_int(caster, d, "AbilityCharges", level) as u8;
        let adjust = if charges > 0 {
            let restore = self.ab_ticks(caster, d, "AbilityChargeRestoreTime", level);
            match self.spend_ability_charge(caster, Ab::ROCKET_FLARE, charges, restore)? {
                CooldownAdjust::Set(0) if !self.wtf => {
                    CooldownAdjust::Set(bota_core::ticks_of_ms(250))
                }
                other => other,
            }
        } else {
            CooldownAdjust::None
        };
        let mut rocket = RocketProjectile {
            owner: caster,
            team,
            pos: from,
            target: to,
            speed_per_tick: per_tick(r::units(self.ab_int(caster, d, "speed", level))),
            radius: self.ab_int(caster, d, "radius", level),
            damage: self.ab_int(caster, d, "damage", level),
            slow_pct: self.ab_int(caster, d, "slow_pct", level) as i16,
            slow_ticks: self.ab_ticks(caster, d, "slow_duration", level),
            vision_ticks: self.ab_ticks(caster, d, "duration", level),
            flight_vision_radius: self.ab_int(caster, d, "projectile_vision_radius", level),
            flight_vision_ticks: self.ab_ticks(caster, d, "projectile_vision_duration", level),
            flight_vision_interval: self.ab_ticks(caster, d, "projectile_vision_tick_rate", level),
            true_sight: self.ab_int(caster, d, "true_sight", level) > 0,
            launch_at: self.tick,
            vision_at: self.tick,
            damage_amp_bp: self.outgoing_spell_amp_bp(Some(caster), Dk::Magical),
        };
        if overclocked {
            self.supercharge_rocket(&mut rocket);
        }
        self.rattletrap.rockets.push(rocket);
        if overclocked {
            self.queue_overclocking_rockets(rocket);
        }
        Some(adjust)
    }

    fn supercharge_rocket(&self, rocket: &mut RocketProjectile) {
        let d = &RATTLETRAP_OVERCLOCKING;
        let damage = 100 + self.ab_int(rocket.owner, d, "rocket_flare_damage_pct", 0);
        let duration = 100 + self.ab_int(rocket.owner, d, "rocket_flare_duration_pct", 0) as u32;
        rocket.damage = rocket.damage * damage / 100;
        rocket.vision_ticks = rocket.vision_ticks * duration / 100;
        rocket.slow_ticks = rocket.slow_ticks * duration / 100;
    }

    fn queue_overclocking_rockets(&mut self, rocket: RocketProjectile) {
        let d = &RATTLETRAP_OVERCLOCKING;
        let interval = self.ab_ticks(rocket.owner, d, "rocket_flare_interval", 0);
        let offset_pct = self.ab_int(rocket.owner, d, "rocket_flare_offset_pct", 0);
        let offset = r::units(rocket.radius * offset_pct / 100);
        let heading = facing_towards(rocket.pos, rocket.target);
        for (index, turn) in OVERCLOCKED_ROCKET_OFFSETS.into_iter().enumerate() {
            let facing = Angle {
                brads: heading.brads.wrapping_add(turn),
            };
            let destination = point_ahead(rocket.target, facing, offset);
            let launch_at = rocket.launch_at + (index as u32 + 1) * interval;
            self.rattletrap.rockets.push(RocketProjectile {
                target: clamp_to_map(destination),
                launch_at,
                vision_at: launch_at,
                ..rocket
            });
        }
    }

    /// D (Scepter) — Overclocking supercharges the caster’s Clockwerk abilities.
    pub(crate) fn cast_overclocking(&mut self, c: Entity) -> bool {
        if !self.alive(c) || !self.has_scepter(c) {
            return false;
        }
        let dur = self.ab_ticks(c, &RATTLETRAP_OVERCLOCKING, "buff_duration", 0);
        self.apply_ability_mod(
            c,
            Mk::StatMod {
                effect: Ef::OVERCLOCKING,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::NONE,
            },
            Some(c),
            Ab::OVERCLOCKING,
            Some(dur),
        );
        self.refresh_stats_of(c);
        true
    }

    /// The three-second recovery slows movement and attacks.
    pub(crate) fn on_overclocking_expired(&mut self, unit: Entity) {
        if !self.alive(unit) {
            return;
        }
        let dur = self.ab_ticks(unit, &RATTLETRAP_OVERCLOCKING, "debuff_duration", 0);
        if dur > 0 {
            self.apply_ability_mod(
                unit,
                Mk::StatMod {
                    effect: Ef::OVERCLOCKING_DEBUFF,
                    dispel: CoreDispel::Strong,
                    stackable: false,
                    delta: StatDelta {
                        move_speed_pct: -100,
                        attack_speed: -100,
                        ..StatDelta::ZERO
                    },
                    flags: ModFlags::NONE,
                },
                Some(unit),
                Ab::OVERCLOCKING,
                Some(dur),
            );
            self.refresh_stats_of(unit);
        }
    }

    pub(crate) fn cast_jetpack(&mut self, caster: Entity) -> bool {
        if !self.alive(caster) || !self.has_shard(caster) {
            return false;
        }
        let duration = self.ab_ticks(caster, &RATTLETRAP_JETPACK, "duration", 0);
        let flight = self.jetpack_modifier(caster, true);
        self.apply_ability_mod(caster, flight, Some(caster), Ab::JETPACK, Some(duration));
        self.refresh_stats_of(caster);
        true
    }

    fn jetpack_modifier(&self, unit: Entity, flying: bool) -> Mk {
        let speed = if self.has_overclocking(unit) {
            self.ab_int(unit, &RATTLETRAP_OVERCLOCKING, "jetpack_bonus_speed", 0)
        } else {
            self.ab_int(unit, &RATTLETRAP_JETPACK, "bonus_speed", 0)
        };
        Mk::StatMod {
            effect: Ef::JETPACK,
            dispel: CoreDispel::Basic,
            stackable: false,
            delta: StatDelta {
                move_speed_pct: if flying { speed as i16 } else { 0 },
                ..StatDelta::ZERO
            },
            flags: if flying {
                ModFlags::FLYING
                    .and(ModFlags::FREE_PATHING)
                    .and(ModFlags::DISARMED)
            } else {
                ModFlags::NONE
            },
        }
    }

    pub(crate) fn cast_jetpack_toggle(&mut self, unit: Entity) -> bool {
        let Some(held) = self.modifiers.get(unit).and_then(|mods| {
            mods.active()
                .find(|held| held.kind.effect_id() == Ef::JETPACK)
                .copied()
        }) else {
            return false;
        };
        let flying = matches!(held.kind, Mk::StatMod { flags, .. } if flags.has(ModFlags::FLYING));
        let kind = self.jetpack_modifier(unit, !flying);
        if let Some(mods) = self.modifiers.get_mut(unit)
            && let Some(active) = mods.0.iter_mut().find(|active| **active == held)
        {
            active.kind = kind;
        }
        self.land_jetpack(unit, &held);
        true
    }

    pub(super) fn land_jetpack(&mut self, unit: Entity, held: &Modifier) {
        self.refresh_stats_of(unit);
        if matches!(held.kind, Mk::StatMod { flags, .. } if flags.has(ModFlags::FLYING)) {
            self.land_clockwerk_movement(unit);
        }
    }

    fn land_clockwerk_movement(&mut self, unit: Entity) {
        if let Some(pos) = self.pos(unit) {
            let landing = self.resolve_landing_for(unit, pos);
            if let Some(transform) = self.transform.get_mut(unit) {
                transform.pos = landing.at;
            }
            self.forget_walk(unit);
        }
    }

    /// R — Hookshot: long-range grappling hook latching onto first unit (ally or enemy) with BKB-piercing stun.
    pub(crate) fn cast_hookshot(&mut self, c: Entity, lvl: usize, tgt: Target) -> bool {
        let range = self.ability_cast_range(c, Ab::HOOKSHOT, (lvl + 1) as u8, false);
        let Some((from, to, team)) = self.validate_point_cast(c, Ab::HOOKSHOT, tgt, Some(range))
        else {
            return false;
        };
        let d = &RATTLETRAP_HOOKSHOT;
        let speed = self.ab_int(c, d, "speed", lvl).max(100);
        let latch_radius = self.ab_int(c, d, "latch_radius", lvl);
        let mut stun_radius = self.ab_int(c, d, "stun_radius", lvl);
        let mut stun_ticks = self.ab_ticks(c, d, "duration", lvl);
        let damage = self.ab_int(c, d, "damage", lvl);
        if self.has_overclocking(c) {
            let oc = &RATTLETRAP_OVERCLOCKING;
            let r_pct = self.ab_int(c, oc, "hookshot_radius_bonus_pct", 0);
            let d_pct = self.ab_int(c, oc, "hookshot_duration_bonus_pct", 0);
            stun_radius = stun_radius * (100 + r_pct) / 100;
            stun_ticks = (u64::from(stun_ticks) * (100 + d_pct) as u64 / 100) as u32;
        }
        let dir = if to == from {
            let facing = self.transform.get(c).map_or(Angle::default(), |t| t.facing);
            point_ahead(from, facing, Fixed::ONE) - from
        } else {
            to - from
        };
        if let Some(tr) = self.transform.get_mut(c) {
            tr.facing = facing_towards(from, from + dir);
        }
        self.stop_hookshots(c, false);
        self.rattletrap.hooks.push(HookshotState {
            caster: c,
            team,
            pos: from,
            dir,
            speed_per_tick: Fixed::from_ratio(speed, r::TICKS_PER_SECOND as i32),
            dist_left: r::units(range),
            latch_radius,
            stun_radius,
            stun_ticks,
            damage,
            damage_amp_bp: self.outgoing_spell_amp_bp(Some(c), Dk::Magical),
            latched: None,
            hit: Vec::new(),
            pull_until: 0,
        });
        true
    }

    pub(crate) fn owns_power_cog(&self, owner: Entity, unit: Entity) -> bool {
        self.is_power_cog(unit)
            && self
                .timed_summons
                .iter()
                .any(|summon| summon.entity == unit && summon.owner == owner)
    }

    pub(crate) fn on_attack_landed_rattletrap(&mut self, attacker: Entity, target: Entity) {
        if !self.alive(target) || !self.owns_power_cog(attacker, target) {
            return;
        }
        let Some((from, pos)) = self.pos(attacker).zip(self.pos(target)) else {
            return;
        };
        let Some(ring) = self
            .rattletrap
            .cog_rings
            .iter()
            .find(|ring| ring.owner == attacker)
        else {
            return;
        };
        let distance = self.ab_int(
            attacker,
            &RATTLETRAP_POWER_COGS,
            "projectile_distance",
            usize::from(ring.level),
        );
        let direction = if pos == from {
            self.transform
                .get(attacker)
                .map_or(Angle::default(), |at| at.facing)
        } else {
            facing_towards(from, pos)
        };
        let destination = clamp_to_map(point_ahead(pos, direction, r::units(distance)));
        if let Some(cog) = self
            .rattletrap
            .cog_rings
            .iter_mut()
            .flat_map(|ring| &mut ring.cogs)
            .find(|cog| cog.unit == target && cog.destination.is_none())
        {
            cog.destination = Some(destination);
            cog.armed = true;
        }
    }

    pub(crate) fn tick_rattletrap(&mut self) {
        self.tick_battery_assault();
        self.tick_power_cogs();
        self.tick_rocket_flares();
        self.tick_hookshots();
    }

    fn tick_battery_assault(&mut self) {
        let mut battery = std::mem::take(&mut self.rattletrap.battery);
        battery.retain_mut(|pulse| {
            if !self.alive(pulse.unit) || !self.wears_effect(pulse.unit, Ef::BATTERY_ASSAULT) {
                return false;
            }
            pulse.next_pulse_in = pulse.next_pulse_in.saturating_sub(1);
            if pulse.next_pulse_in == 0 {
                pulse.next_pulse_in = self.ab_ticks(
                    pulse.unit,
                    &RATTLETRAP_BATTERY_ASSAULT,
                    "interval",
                    usize::from(pulse.level),
                ) as u16;
                self.fire_battery_assault(*pulse);
            }
            true
        });
        self.rattletrap.battery = battery;
    }

    fn fire_battery_assault(&mut self, pulse: BatteryAssaultState) {
        let caster = pulse.unit;
        let Some(origin) = self.pos(caster) else {
            return;
        };
        let level = usize::from(pulse.level);
        let data = &RATTLETRAP_BATTERY_ASSAULT;
        let overclocked = self.has_overclocking(caster);
        let radius_key = if overclocked {
            "overclocking_radius"
        } else {
            "radius"
        };
        let radius = self.ab_int(caster, data, radius_key, level);
        let side = self.team.get(caster).copied().unwrap_or(Team::Neutral);
        let foes: Vec<_> = self
            .enemies_in_radius(caster, origin, radius, true)
            .into_iter()
            .filter(|&unit| self.shows(side, unit))
            .collect();
        if overclocked {
            for target in foes {
                self.battery_assault_hit(caster, target, level);
            }
        } else if !foes.is_empty() {
            let index = self
                .rng
                .global(Purpose::DamageRoll)
                .below(foes.len() as u32) as usize;
            self.battery_assault_hit(caster, foes[index], level);
        }
    }

    fn battery_assault_hit(&mut self, caster: Entity, target: Entity, level: usize) {
        let data = &RATTLETRAP_BATTERY_ASSAULT;
        let base = self.ab_int(caster, data, "damage", level);
        let multiplier = if self.is_hero(target) {
            1
        } else {
            self.ab_int(caster, data, "creep_damage_multiplier", level)
                .max(1)
        };
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);
        self.push_spell_hit(
            Some(caster),
            Ab::BATTERY_ASSAULT,
            target,
            base * multiplier,
            Dk::Magical,
            amp,
        );
        self.apply_ability_mod(
            target,
            Mk::Stunned,
            Some(caster),
            Ab::BATTERY_ASSAULT,
            Some(bota_core::ticks_of_ms(100)),
        );
    }

    fn tick_power_cogs(&mut self) {
        let mut rings = std::mem::take(&mut self.rattletrap.cog_rings);
        rings.retain_mut(|ring| {
            let mut shocked = Vec::new();
            for index in 0..ring.cogs.len() {
                self.tick_power_cog(ring, index, &mut shocked);
            }
            ring.cogs.retain(|cog| self.alive(cog.unit));
            !ring.cogs.is_empty()
        });
        self.rattletrap.cog_rings = rings;
    }

    fn tick_power_cog(&mut self, ring: &mut CogRing, index: usize, shocked: &mut Vec<Entity>) {
        let mut cog = ring.cogs[index];
        let Some(pos) = self.pos(cog.unit).filter(|_| self.alive(cog.unit)) else {
            return;
        };
        let next = if let Some(destination) = cog.destination {
            let speed = self.ab_int(
                ring.owner,
                &RATTLETRAP_POWER_COGS,
                "projectile_speed",
                usize::from(ring.level),
            );
            move_towards(pos, destination, per_tick(r::units(speed)))
        } else {
            if self.alive(ring.owner) && self.within_reach(ring.owner, cog.unit, r::units(2)) {
                self.despawn(cog.unit);
                return;
            }
            pos
        };
        if cog.armed
            && let Some(target) = self.cog_shock_target(ring, cog, pos, next, shocked)
        {
            shocked.push(target);
            self.shock_with_cog(ring, target, next);
            cog.armed = false;
        }
        if let Some(destination) = cog.destination {
            if let Some(transform) = self.transform.get_mut(cog.unit) {
                transform.pos = next;
            }
            if next == destination {
                cog.destination = None;
            }
        }
        ring.cogs[index] = cog;
    }

    fn cog_shock_target(
        &self,
        ring: &CogRing,
        cog: Cog,
        from: Vec2,
        to: Vec2,
        shocked: &[Entity],
    ) -> Option<Entity> {
        let side = *self.team.get(ring.owner)?;
        self.entities
            .iter()
            .filter(|&enemy| {
                self.valid_area_enemy(side, enemy, true)
                    && !shocked.contains(&enemy)
                    && !self.wears_effect(enemy, Ef::POWER_COG_PUSH)
                    && (cog.destination.is_some()
                        || self.pos(enemy).is_some_and(|pos| {
                            !pos.within(ring.center, r::units(ring.radius - 16))
                        }))
                    && self.swept_hit(enemy, from, to, r::units(ring.trigger_dist))
            })
            .min_by_key(|&enemy| self.pos(enemy).map(|pos| pos.distance_squared(from)))
    }

    fn shock_with_cog(&mut self, ring: &CogRing, enemy: Entity, origin: Vec2) {
        let drained = self.mana.get_mut(enemy).map_or(0, |pool| {
            let cut = Fixed::from_int(ring.mana_burn).min(pool.mana);
            pool.mana -= cut;
            cut.to_int()
        });
        let damage = ring.damage + drained * ring.mana_burn_dmg_pct / 100;
        self.push_piercing_spell_hit(
            Some(ring.owner),
            Ab::POWER_COGS,
            enemy,
            damage,
            Dk::Magical,
            ring.damage_amp_bp,
        );
        if self.is_debuff_immune(enemy)
            || self
                .stats
                .get(enemy)
                .is_some_and(|stats| stats.forced_move_immune)
            || self.wears_effect(enemy, Ef::POWER_COG_PUSH)
        {
            return;
        }
        self.apply_ability_mod(
            enemy,
            Mk::StatMod {
                effect: Ef::POWER_COG_PUSH,
                dispel: CoreDispel::Strong,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::STUNNED,
            },
            Some(ring.owner),
            Ab::POWER_COGS,
            Some(ring.push_ticks),
        );
        self.push_unit_away(
            ring.owner,
            enemy,
            Ab::POWER_COGS,
            origin,
            ring.push_len,
            ring.push_ticks,
        );
    }

    pub(super) fn clear_cog_push(&mut self, unit: Entity) {
        self.remove_modifiers_where(unit, RemovalReason::Consumed, |held| {
            held.kind.effect_id() == Ef::POWER_COG_PUSH
        });
    }

    pub(super) fn end_cog_push(&mut self, unit: Entity) {
        if self
            .push
            .get(unit)
            .is_some_and(|push| push.inflictor == Inflictor::Ability(Ab::POWER_COGS))
        {
            self.push.remove(unit);
            self.land_clockwerk_movement(unit);
        }
    }

    fn tick_rocket_flares(&mut self) {
        let mut rockets = std::mem::take(&mut self.rattletrap.rockets);
        rockets.retain_mut(|rocket| {
            if self.tick < rocket.launch_at {
                return true;
            }
            rocket.pos = move_towards(rocket.pos, rocket.target, rocket.speed_per_tick);
            if rocket.pos == rocket.target {
                self.impact_rocket(*rocket);
                return false;
            }
            if self.tick >= rocket.vision_at {
                let radius = rocket.flight_vision_radius;
                self.rocket_vision(*rocket, radius, rocket.flight_vision_ticks);
                rocket.vision_at = self.tick + rocket.flight_vision_interval;
            }
            true
        });
        self.rattletrap.rockets = rockets;
    }

    fn rocket_vision(&mut self, rocket: RocketProjectile, radius: i32, ticks: u32) {
        let detection = if rocket.true_sight {
            r::units(radius)
        } else {
            Fixed::ZERO
        };
        self.add_fow_viewer_with_truesight(rocket.team, rocket.pos, radius, detection, ticks);
    }

    fn impact_rocket(&mut self, rocket: RocketProjectile) {
        self.rocket_vision(rocket, rocket.radius, rocket.vision_ticks);
        let slow = Mk::StatMod {
            effect: Ef::ROCKET_FLARE_SLOW,
            dispel: CoreDispel::Basic,
            stackable: false,
            delta: StatDelta {
                move_speed_pct: -rocket.slow_pct,
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
        };
        for enemy in self.enemies_in_radius(rocket.owner, rocket.target, rocket.radius, true) {
            self.push_spell_hit(
                Some(rocket.owner),
                Ab::ROCKET_FLARE,
                enemy,
                rocket.damage,
                Dk::Magical,
                rocket.damage_amp_bp,
            );
            self.apply_ability_mod(
                enemy,
                slow,
                Some(rocket.owner),
                Ab::ROCKET_FLARE,
                Some(rocket.slow_ticks),
            );
            self.refresh_stats_of(enemy);
        }
    }

    fn tick_hookshots(&mut self) {
        let mut hooks = std::mem::take(&mut self.rattletrap.hooks);
        hooks.retain_mut(|hook| {
            if !self.alive(hook.caster) || self.is_out_of_world(hook.caster) {
                self.finish_hookshot(hook);
                return false;
            }
            if let Some(target) = hook.latched {
                return self.tick_hookshot_pull(hook, target);
            }
            self.tick_hookshot_flight(hook)
        });
        self.rattletrap.hooks = hooks;
    }

    fn tick_hookshot_flight(&mut self, hook: &mut HookshotState) -> bool {
        let step = hook.speed_per_tick.min(hook.dist_left);
        let prev = hook.pos;
        let next = point_along(prev, prev + hook.dir, step);
        hook.pos = next;
        hook.dist_left -= step;
        let candidate = self
            .entities
            .iter()
            .filter(|&unit| {
                self.hookshot_latchable(hook.caster, unit)
                    && self.swept_hit(unit, prev, next, r::units(hook.latch_radius))
            })
            .min_by_key(|&unit| self.pos(unit).map(|pos| pos.distance_squared(prev)));
        if let Some(target) = candidate {
            hook.latched = Some(target);
            hook.pull_until = self.tick + 2 * r::TICKS_PER_SECOND;
            self.apply_ability_mod(
                hook.caster,
                Mk::StatMod {
                    effect: Ef::HOOKSHOT,
                    dispel: CoreDispel::No,
                    stackable: false,
                    delta: StatDelta::ZERO,
                    flags: ModFlags::PHASED,
                },
                Some(hook.caster),
                Ab::HOOKSHOT,
                None,
            );
            if self.foes(hook.caster, target) {
                self.hookshot_hit(hook, target);
            }
        }
        hook.latched.is_some() || hook.dist_left > Fixed::ZERO
    }

    fn hookshot_latchable(&self, caster: Entity, target: Entity) -> bool {
        target != caster
            && self.alive(target)
            && self
                .stats
                .get(target)
                .is_some_and(|stats| !stats.out_of_world && !stats.invulnerable)
            && self.kind.get(target).is_some_and(|&kind| {
                !bota_core::kind_def(kind).structure
                    && !matches!(kind, UnitKind::Ward | UnitKind::Courier)
            })
    }

    fn tick_hookshot_pull(&mut self, hook: &mut HookshotState, target: Entity) -> bool {
        let positions = self.pos(hook.caster).zip(self.pos(target));
        let Some((from, to)) = positions.filter(|_| {
            self.tick < hook.pull_until && self.hookshot_latchable(hook.caster, target)
        }) else {
            self.finish_hookshot(hook);
            return false;
        };
        let next = move_towards(from, to, hook.speed_per_tick);
        if let Some(transform) = self.transform.get_mut(hook.caster) {
            transform.pos = next;
        }
        self.forget_walk(hook.caster);
        let arrived = next.within(to, r::units(96));
        let swept_to = if arrived { to } else { next };
        let enemies: Vec<_> = self
            .entities
            .iter()
            .filter(|&enemy| {
                !hook.hit.contains(&enemy)
                    && self.valid_area_enemy(hook.team, enemy, true)
                    && self.swept_hit(enemy, from, swept_to, r::units(hook.stun_radius))
            })
            .collect();
        for enemy in enemies {
            self.hookshot_hit(hook, enemy);
        }
        if arrived {
            self.finish_hookshot(hook);
        }
        !arrived
    }

    fn hookshot_hit(&mut self, hook: &mut HookshotState, enemy: Entity) {
        hook.hit.push(enemy);
        self.push_piercing_spell_hit(
            Some(hook.caster),
            Ab::HOOKSHOT,
            enemy,
            hook.damage,
            Dk::Magical,
            hook.damage_amp_bp,
        );
        self.apply_ability_mod(
            enemy,
            Mk::Stunned,
            Some(hook.caster),
            Ab::HOOKSHOT,
            Some(hook.stun_ticks),
        );
    }

    fn finish_hookshot(&mut self, hook: &HookshotState) {
        if hook.latched.is_some() {
            self.remove_modifiers_where(hook.caster, RemovalReason::Replaced, |held| {
                held.kind.effect_id() == Ef::HOOKSHOT
            });
            self.refresh_stats_of(hook.caster);
            self.land_clockwerk_movement(hook.caster);
        }
    }

    fn stop_hookshots(&mut self, unit: Entity, as_target: bool) {
        let stopped: Vec<_> = self
            .rattletrap
            .hooks
            .extract_if(.., |hook| {
                hook.caster == unit || (as_target && hook.latched == Some(unit))
            })
            .collect();
        for hook in stopped {
            self.finish_hookshot(&hook);
        }
    }

    /// Cleans up Clockwerk runtime state on death, reincarnation, reset, or despawn.
    pub(crate) fn teardown_rattletrap(&mut self, entity: Entity, full: bool) {
        self.rattletrap.battery.retain(|b| b.unit != entity);
        self.stop_hookshots(entity, true);
        if full {
            self.rattletrap.rockets.retain(|rk| rk.owner != entity);
            self.remove_cog_rings(entity);
        }
    }
}
