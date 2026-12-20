//! Clockwerk (`npc_dota_hero_rattletrap`):
//! - Q — Battery Assault (`rattletrap_battery_assault`)
//! - W — Power Cogs (`rattletrap_power_cogs`)
//! - E — Rocket Flare (`rattletrap_rocket_flare`)
//! - D (Scepter) — Overclocking (`rattletrap_overclocking`)
//! - F (Shard) — Jetpack (`rattletrap_jetpack`) + Toggle (`rattletrap_jetpack_toggle`)
//! - R — Hookshot (`rattletrap_hookshot`)
//! - Innate — Armor Power (`rattletrap_armor_power`)

use dotaoss_core::heroes::rattletrap::POWER_COG_UNIT;
use dotaoss_core::heroes::rattletrap::stats::JetpackForm;
use dotaoss_core::{
    Dispel as CoreDispel, Laying, ModFlags, ModifierKind as Mk, StatDelta, clamp_to_map,
    facing_towards, move_towards, per_tick, point_ahead, point_along, rules as r,
};
use dotaoss_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, ItemId, Target,
    Team, UnitKind, Vec2,
};

use crate::engine::{Entity, Specimen, StateHash};
use crate::game::{
    CooldownAdjust, Def, Modifier, Purpose, RemovalReason, UnitOrder, WaveArrival, World,
};
use dotaoss_core::heroes::rattletrap::data::{
    RATTLETRAP_BATTERY_ASSAULT_V, RATTLETRAP_HOOKSHOT_V, RATTLETRAP_JETPACK_V,
    RATTLETRAP_OVERCLOCKING_V, RATTLETRAP_POWER_COGS_V, RATTLETRAP_ROCKET_FLARE_V,
};

const COG_COUNT: usize = 8;
const MAX_COGS_PER_OWNER: usize = 16;
pub(crate) const MAX_ROCKET_FLARES: usize = 128;
const OVERCLOCKED_ROCKET_OFFSETS: [u16; 2] = [16_384, 49_152];

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct BatteryAssaultState {
    pub unit: Entity,
    pub level: u8,
    pub next_pulse_in: u16,
}
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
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
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct Cog {
    pub unit: Entity,
    pub armed: bool,
    pub destination: Option<Vec2>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct RocketImpact {
    pub radius: i32,
    pub damage: i32,
    pub slow_pct: i16,
    pub slow_ticks: u32,
    pub vision_ticks: u32,
    pub flight_vision_radius: i32,
    pub flight_vision_ticks: u32,
    pub flight_vision_interval: u32,
    pub true_sight: bool,
    pub vision_at: u32,
    pub damage_amp_bp: i32,
}
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct HookshotState {
    pub caster: Entity,
    pub team: Team,
    pub speed_per_tick: Fixed,
    pub stun_radius: i32,
    pub stun_ticks: u32,
    pub damage: i32,
    pub damage_amp_bp: i32,
    pub latched: Entity,
    pub hit: Vec<Entity>,
    pub pull_until: u32,
}
/// Runtime state for Clockwerk; emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
#[state_hash(ext = 0x7d)]
pub struct RattletrapState {
    pub battery: Vec<BatteryAssaultState>,
    pub cog_rings: Vec<CogRing>,
    pub hooks: Vec<HookshotState>,
    pub jetpacks: Vec<Entity>,
}

impl RattletrapState {
    pub fn is_idle(&self) -> bool {
        let Self {
            battery,
            cog_rings,
            hooks,
            jetpacks,
        } = self;
        battery.is_empty() && cog_rings.is_empty() && hooks.is_empty() && jetpacks.is_empty()
    }
}
impl World {
    pub(crate) fn is_power_cog(&self, entity: Entity) -> bool {
        self.def
            .get(entity)
            .is_some_and(|Def(d, _)| core::ptr::eq(*d, &POWER_COG_UNIT))
    }

    pub(crate) fn has_overclocking(&self, unit: Entity) -> bool {
        self.wears_effect(unit, Ef::OVERCLOCKING)
    }

    pub(crate) fn jetpack_flying(&self, unit: Entity) -> bool {
        self.modifiers.get(unit).is_some_and(|mods| {
            mods.active().any(|held| {
                matches!(held.kind, Mk::StatMod {
                effect: Ef::JETPACK, flags, ..
            } if flags.has(ModFlags::FLIES))
            })
        })
    }

    /// Whether `unit` may eat a Chainmail it holds: Armor Power, and a real Chainmail to eat, its
    /// own or the one a mirrored Meepo clone draws from its main. A copy is no Chainmail.
    pub(crate) fn can_consume_chainmail(&self, unit: Entity) -> bool {
        let mirrored =
            self.inventory_role.get(unit) == Some(&crate::game::InventoryRole::CloneMirroredCDs);
        let real = self.physical_inventory(unit)
            || (mirrored
                && self
                    .main_hero_of(unit)
                    .is_some_and(|main| self.physical_inventory(main)));
        self.alive(unit)
            && self.has_ability_or_innate(unit, Ab::ARMOR_POWER)
            && !self.wears_illusion(unit)
            && real
    }

    pub(crate) fn consume_chainmail(&mut self, unit: Entity) {
        let per_chainmail = self.laid_stat(Ef::ARMOR_POWER_CHAINMAIL, unit, 0).delta;
        self.add_modifier_stacks(
            unit,
            Some(unit),
            Some(Inflictor::Item(ItemId::CHAINMAIL)),
            Ef::ARMOR_POWER_CHAINMAIL,
            CoreDispel::No,
            1,
            u16::MAX,
            per_chainmail,
            None,
        );
    }

    /// Q — Battery Assault: periodic random-target shrapnel dealing Magical damage + 0.1s ministun.
    pub(crate) fn cast_battery_assault(&mut self, c: Entity, lvl: usize) -> bool {
        if !self.alive(c) {
            return false;
        }
        let d = &RATTLETRAP_BATTERY_ASSAULT_V;
        let dur = self.lv_ticks(c, &d.duration, lvl);
        self.apply_ability_mod(
            c,
            Mk::state(Ef::BATTERY_ASSAULT, ModFlags::NONE),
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
        let d = &RATTLETRAP_POWER_COGS_V;
        let (radius_value, trigger_value, push_value) = if self.has_overclocking(caster) {
            (
                &d.cogs_radius_overclock,
                &d.trigger_distance_overclock,
                &d.push_duration_overclock,
            )
        } else {
            (&d.cogs_radius, &d.trigger_distance, &d.push_duration)
        };
        let radius = self.lv_int(caster, radius_value, level);
        let duration = self.lv_ticks(caster, &RATTLETRAP_POWER_COGS_V.duration, level);
        let hits = self.lv_int(caster, &RATTLETRAP_POWER_COGS_V.attacks_to_destroy, level) as u16;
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
        let ring = CogRing {
            owner: caster,
            center,
            radius,
            trigger_dist: self.lv_int(caster, trigger_value, level),
            damage: self.lv_int(caster, &RATTLETRAP_POWER_COGS_V.damage, level),
            mana_burn: self.lv_int(caster, &RATTLETRAP_POWER_COGS_V.mana_burn, level),
            mana_burn_dmg_pct: self.lv_int(
                caster,
                &RATTLETRAP_POWER_COGS_V.mana_burn_as_damage_pct,
                level,
            ),
            push_len: self.lv_int(caster, &RATTLETRAP_POWER_COGS_V.push_length, level),
            push_ticks: self.lv_ticks(caster, push_value, level),
            damage_amp_bp: self.outgoing_spell_amp_bp(Some(caster), Dk::Magical),
            cogs,
            level: level as u8,
        };
        self.rattletrap.cog_rings.push(ring);
        self.ensure_stats(caster);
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
            Mk::state(Ef::POWER_COG, ModFlags::NONE),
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
        if self.rocket_count() > MAX_ROCKET_FLARES - rocket_count {
            return None;
        }
        let d = &RATTLETRAP_ROCKET_FLARE_V;
        let adjust = self.consume_ability_charge(caster, Ab::ROCKET_FLARE)?;
        let speed = self.lv_int(caster, &d.speed, level);
        let mut impact = RocketImpact {
            radius: self.lv_int(caster, &d.radius, level),
            damage: self.lv_int(caster, &d.damage, level),
            slow_pct: -self
                .laid_stat(Ef::ROCKET_FLARE_SLOW, caster, level)
                .delta
                .move_speed_pct,
            slow_ticks: self.lv_ticks(caster, &d.slow_duration, level),
            vision_ticks: self.lv_ticks(caster, &d.duration, level),
            flight_vision_radius: self.lv_int(caster, &d.projectile_vision_radius, level),
            flight_vision_ticks: self.lv_ticks(caster, &d.projectile_vision_duration, level),
            flight_vision_interval: self.lv_ticks(caster, &d.projectile_vision_tick_rate, level),
            true_sight: self.lv_int(caster, &d.true_sight, level) > 0,
            vision_at: self.tick,
            damage_amp_bp: self.outgoing_spell_amp_bp(Some(caster), Dk::Magical),
        };
        let extra = &RATTLETRAP_OVERCLOCKING_V;
        if overclocked {
            let damage = 100 + self.lv_int(caster, &extra.rocket_flare_damage_pct, 0);
            let duration = 100 + self.lv_int(caster, &extra.rocket_flare_duration_pct, 0) as u32;
            impact.damage = impact.damage * damage / 100;
            impact.vision_ticks = impact.vision_ticks * duration / 100;
            impact.slow_ticks = impact.slow_ticks * duration / 100;
        }
        let heading = facing_towards(from, to);
        let interval = self.lv_ticks(caster, &extra.rocket_flare_interval, 0);
        let offset =
            r::units(impact.radius * self.lv_int(caster, &extra.rocket_flare_offset_pct, 0) / 100);
        for index in 0..rocket_count {
            let aim = if index == 0 {
                to
            } else {
                let facing = Angle {
                    brads: heading
                        .brads
                        .wrapping_add(OVERCLOCKED_ROCKET_OFFSETS[index - 1]),
                };
                clamp_to_map(point_ahead(to, facing, offset))
            };
            let launch_at = self.tick + index as u32 * interval;
            impact.vision_at = launch_at;
            self.spawn_ground_missile(
                caster,
                (from, aim, team),
                Ab::ROCKET_FLARE,
                speed,
                launch_at,
                WaveArrival::Rocket(impact),
            );
        }
        Some(adjust)
    }

    pub(crate) fn rocket_count(&self) -> usize {
        self.ground_wave
            .iter()
            .filter(|(_, wave)| matches!(wave.on_arrive, Some(WaveArrival::Rocket(_))))
            .count()
    }

    /// D (Scepter) — Overclocking supercharges the caster’s Clockwerk abilities.
    pub(crate) fn cast_overclocking(&mut self, c: Entity) -> bool {
        if !self.alive(c) || !self.has_scepter(c) {
            return false;
        }
        let dur = self.lv_ticks(c, &RATTLETRAP_OVERCLOCKING_V.buff_duration, 0);
        self.apply_ability_stat_mod(
            c,
            Mk::state(Ef::OVERCLOCKING, ModFlags::NONE),
            Some(c),
            Ab::OVERCLOCKING,
            Some(dur),
        );
        true
    }

    /// The three-second recovery slows movement and attacks.
    pub(crate) fn on_overclocking_expired(&mut self, unit: Entity) {
        if !self.alive(unit) {
            return;
        }
        let dur = self.lv_ticks(unit, &RATTLETRAP_OVERCLOCKING_V.debuff_duration, 0);
        if dur > 0 {
            self.apply_ability_stat_mod(
                unit,
                Mk::stat_mod(
                    Ef::OVERCLOCKING_DEBUFF,
                    self.laid_stat(Ef::OVERCLOCKING_DEBUFF, unit, 0).delta,
                    ModFlags::NONE,
                ),
                Some(unit),
                Ab::OVERCLOCKING,
                Some(dur),
            );
        }
    }

    pub(crate) fn cast_jetpack(&mut self, caster: Entity) -> bool {
        if !self.alive(caster) || !self.has_shard(caster) {
            return false;
        }
        let duration = self.lv_ticks(caster, &RATTLETRAP_JETPACK_V.duration, 0);
        let flight = self.jetpack_modifier(caster, true);
        self.apply_ability_stat_mod(caster, flight, Some(caster), Ab::JETPACK, Some(duration));
        if !self.rattletrap.jetpacks.contains(&caster) {
            self.rattletrap.jetpacks.push(caster);
        }
        true
    }

    fn jetpack_modifier(&self, unit: Entity, flying: bool) -> dotaoss_core::DeltaModifier {
        let delta = if flying {
            let values = self.caster_values(unit);
            let laying = Laying::new(0, &values).with_form(if self.has_overclocking(unit) {
                JetpackForm::Overclocked
            } else {
                JetpackForm::Plain
            });
            Self::effect_stat(Ef::JETPACK, &laying).delta
        } else {
            StatDelta::ZERO
        };
        Mk::stat_mod(
            Ef::JETPACK,
            delta,
            if flying {
                ModFlags::FLIES
                    .and(ModFlags::FLYING_VISION)
                    .and(ModFlags::FREE_PATHING)
                    .and(ModFlags::DISARMED)
            } else {
                ModFlags::NONE
            },
        )
    }

    pub(crate) fn cast_jetpack_toggle(&mut self, unit: Entity) -> bool {
        let Some(held) = self.modifiers.get(unit).and_then(|mods| {
            mods.active()
                .find(|held| held.kind.effect_id() == Ef::JETPACK)
                .copied()
        }) else {
            return false;
        };
        let flying = matches!(held.kind, Mk::StatMod { flags, .. } if flags.has(ModFlags::FLIES));
        let kind = self.jetpack_modifier(unit, !flying);
        let mut updated = false;
        self.modifiers.edit_matching_with_delta(
            unit,
            |active| *active == held,
            |active, _extra, delta| {
                if !updated {
                    active.kind = kind.kind;
                    *delta = kind.delta;
                    updated = true;
                }
            },
        );
        self.land_jetpack(unit, &held);
        true
    }

    pub(super) fn land_jetpack(&mut self, unit: Entity, held: &Modifier) {
        self.ensure_stats(unit);
        if matches!(held.kind, Mk::StatMod { flags, .. } if flags.has(ModFlags::FLIES)) {
            self.land_clockwerk_movement(unit);
        }
    }

    fn land_clockwerk_movement(&mut self, unit: Entity) {
        if let Some(pos) = self.pos(unit) {
            let landing = self.resolve_landing_for(unit, pos);
            if let Some(transform) = self.transform.get_mut(unit) {
                transform.step_to(landing.at);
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
        let d = &RATTLETRAP_HOOKSHOT_V;
        let speed = self.lv_int(c, &d.speed, lvl).max(100);
        let latch_radius = self.lv_int(c, &d.latch_radius, lvl);
        let mut stun_radius = self.lv_int(c, &d.stun_radius, lvl);
        let mut stun_ticks = self.lv_ticks(c, &d.duration, lvl);
        let damage = self.lv_int(c, &d.damage, lvl);
        if self.has_overclocking(c) {
            let oc = &RATTLETRAP_OVERCLOCKING_V;
            let r_pct = self.lv_int(c, &oc.hookshot_radius_bonus_pct, 0);
            let d_pct = self.lv_int(c, &oc.hookshot_duration_bonus_pct, 0);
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
        let facing = facing_towards(from, from + dir);
        let mut wave = crate::game::GroundWave::new(
            c,
            from,
            (0, 0),
            range,
            speed,
            crate::game::WaveShape::Swept {
                radius: r::units(latch_radius),
            },
            crate::game::WavePayload::Hookshot {
                stun_radius,
                stun_ticks,
                damage,
                damage_amp_bp: self.outgoing_spell_amp_bp(Some(c), Dk::Magical),
            },
        );
        wave.destination = Some(dotaoss_core::clamp_to_map(point_along(
            from,
            from + dir,
            r::units(range),
        )));
        wave.stop_on_first_hit = true;
        self.spawn_ground_wave(facing, team, wave);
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
        let distance = self.lv_int(
            attacker,
            &RATTLETRAP_POWER_COGS_V.projectile_distance,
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

    #[inline(never)]
    pub(crate) fn tick_rattletrap(&mut self) {
        self.tick_battery_assault();
        self.tick_power_cogs();
        self.tick_jetpacks();
        self.tick_hookshots();
    }

    fn tick_jetpacks(&mut self) {
        // Dota 7.42a build 6997: Jetpack moves the flying hero forward along its facing even
        // without an active move order.
        let mut jetpacks = std::mem::take(&mut self.rattletrap.jetpacks);
        jetpacks.retain(|&unit| {
            if !self.alive(unit) || !self.wears_effect(unit, Ef::JETPACK) {
                return false;
            }
            if !self.jetpack_flying(unit)
                || self.is_out_of_world(unit)
                || self.push.contains(unit)
                || self.controlled(unit, dotaoss_core::Control::Stun)
                || self.rooted(unit)
                || self.feared(unit)
                || self.taunted(unit)
                || self.is_channelling(unit)
            {
                return true;
            }
            if self.orders.get(unit).is_some_and(|order| {
                !matches!(
                    order.current,
                    UnitOrder::Idle | UnitOrder::Stand | UnitOrder::Hold
                )
            }) {
                return true;
            }
            let (Some(tf), Some(stats)) = (
                self.transform.get(unit).copied(),
                self.stats.get(unit).copied(),
            ) else {
                return true;
            };
            let step = per_tick(stats.move_speed);
            if step > Fixed::ZERO {
                let next = clamp_to_map(point_ahead(tf.pos, tf.facing, step));
                if let Some(transform) = self.transform.get_mut(unit) {
                    transform.step_to(next);
                }
            }
            true
        });
        self.rattletrap.jetpacks = jetpacks;
    }

    fn tick_battery_assault(&mut self) {
        let mut battery = std::mem::take(&mut self.rattletrap.battery);
        battery.retain_mut(|pulse| {
            if !self.alive(pulse.unit) || !self.wears_effect(pulse.unit, Ef::BATTERY_ASSAULT) {
                return false;
            }
            pulse.next_pulse_in = pulse.next_pulse_in.saturating_sub(1);
            if pulse.next_pulse_in == 0 {
                pulse.next_pulse_in = self.lv_ticks(
                    pulse.unit,
                    &RATTLETRAP_BATTERY_ASSAULT_V.interval,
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
        let overclocked = self.has_overclocking(caster);
        let radius_value = if overclocked {
            &RATTLETRAP_BATTERY_ASSAULT_V.overclocking_radius
        } else {
            &RATTLETRAP_BATTERY_ASSAULT_V.radius
        };
        let radius = self.lv_int(caster, radius_value, level);
        let side = self.team.get(caster).copied().unwrap_or(Team::Neutral);
        let foes: Vec<_> = self
            .enemy_area_targets(caster, origin, crate::game::Radius::aoe(radius), true)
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
        let data = &RATTLETRAP_BATTERY_ASSAULT_V;
        let base = self.lv_int(caster, &data.damage, level);
        let multiplier = if self.is_hero(target) {
            1
        } else {
            self.lv_int(caster, &data.creep_damage_multiplier, level)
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
            Some(dotaoss_core::ticks_of_ms(100)),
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
            let speed = self.lv_int(
                ring.owner,
                &RATTLETRAP_POWER_COGS_V.projectile_speed,
                usize::from(ring.level),
            );
            move_towards(pos, destination, per_tick(r::units(speed)))
        } else {
            // Clockwerk moves freely through his own stationary cogs, temporarily sinking them
            // (`PHASED`) while passing over them rather than destroying them.
            let sunk =
                self.alive(ring.owner) && self.within_reach(ring.owner, cog.unit, r::units(48));
            let desired = if sunk {
                ModFlags::PHASED
            } else {
                ModFlags::NONE
            };
            let mut changed = false;
            if let Some(mods) = self.modifiers.get_mut(cog.unit)
                && let Some(held) = mods
                    .0
                    .iter_mut()
                    .find(|h| h.kind.effect_id() == Ef::POWER_COG)
            {
                let next_kind = Mk::state(Ef::POWER_COG, desired);
                if held.kind != next_kind {
                    held.kind = next_kind;
                    changed = true;
                }
            }
            if changed {
                self.ensure_stats(cog.unit);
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
                transform.step_to(next);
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
                self.valid_area_enemy(side, enemy, false)
                    && !self.blocks_instant_effect(enemy, false)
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
        if self.blocks_instant_effect(enemy, false) {
            return;
        }
        let drained = self
            .drain_mana(enemy, Fixed::from_int(ring.mana_burn))
            .to_int();
        let damage = ring.damage + drained * ring.mana_burn_dmg_pct / 100;
        self.push_piercing_spell_hit(
            Some(ring.owner),
            Ab::POWER_COGS,
            enemy,
            damage,
            Dk::Magical,
            ring.damage_amp_bp,
        );
        if self
            .stats
            .get(enemy)
            .is_some_and(|stats| stats.forced_move_immune)
            || self.wears_effect(enemy, Ef::POWER_COG_PUSH)
        {
            return;
        }
        self.apply_ability_mod(
            enemy,
            Mk::state(Ef::POWER_COG_PUSH, ModFlags::NONE),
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

    pub(super) fn rocket_flight_vision(&mut self, side: Team, at: Vec2, rocket: &mut RocketImpact) {
        if self.tick >= rocket.vision_at {
            self.rocket_vision(
                side,
                at,
                rocket.flight_vision_radius,
                rocket.flight_vision_ticks,
                rocket.true_sight,
            );
            rocket.vision_at = self.tick + rocket.flight_vision_interval;
        }
    }

    fn rocket_vision(&mut self, side: Team, at: Vec2, radius: i32, ticks: u32, true_sight: bool) {
        let detection = if true_sight {
            r::units(radius)
        } else {
            Fixed::ZERO
        };
        self.add_fow_viewer_with_truesight(side, at, radius, detection, ticks);
    }

    pub(super) fn impact_rocket(
        &mut self,
        owner: Entity,
        side: Team,
        at: Vec2,
        rocket: RocketImpact,
    ) {
        let vision_radius = self.widened_units_of(owner, rocket.radius);
        self.rocket_vision(
            side,
            at,
            vision_radius,
            rocket.vision_ticks,
            rocket.true_sight,
        );
        let slow = Mk::stat_mod(
            Ef::ROCKET_FLARE_SLOW,
            StatDelta {
                move_speed_pct: -rocket.slow_pct,
                ..StatDelta::ZERO
            },
            ModFlags::NONE,
        );
        for enemy in
            self.enemy_area_targets(owner, at, crate::game::Radius::aoe(rocket.radius), true)
        {
            self.push_spell_hit(
                Some(owner),
                Ab::ROCKET_FLARE,
                enemy,
                rocket.damage,
                Dk::Magical,
                rocket.damage_amp_bp,
            );
            self.apply_ability_stat_mod(
                enemy,
                slow,
                Some(owner),
                Ab::ROCKET_FLARE,
                Some(rocket.slow_ticks),
            );
        }
    }

    fn tick_hookshots(&mut self) {
        let mut hooks = std::mem::take(&mut self.rattletrap.hooks);
        hooks.retain_mut(|hook| {
            if !self.alive(hook.caster) || self.is_out_of_world(hook.caster) {
                self.finish_hookshot(hook);
                return false;
            }
            self.tick_hookshot_pull(hook, hook.latched)
        });
        self.rattletrap.hooks = hooks;
    }

    pub(super) fn latch_hookshot(&mut self, wave: &crate::game::GroundWave, target: Entity) {
        let crate::game::WavePayload::Hookshot {
            stun_radius,
            stun_ticks,
            damage,
            damage_amp_bp,
        } = wave.payload
        else {
            return;
        };
        let Some(team) = self.team.get(wave.owner).copied() else {
            return;
        };
        let caster = wave.owner;
        let mut hook = HookshotState {
            caster,
            team,
            speed_per_tick: Fixed::from_ratio(wave.speed, r::TICKS_PER_SECOND as i32),
            stun_radius,
            stun_ticks,
            damage,
            damage_amp_bp,
            latched: target,
            hit: Vec::new(),
            pull_until: self.tick + 2 * r::TICKS_PER_SECOND,
        };
        self.apply_ability_mod(
            caster,
            Mk::state(Ef::HOOKSHOT, ModFlags::NONE),
            Some(caster),
            Ab::HOOKSHOT,
            None,
        );
        if self.foes(caster, target) {
            self.hookshot_hit(&mut hook, target);
        }
        self.rattletrap.hooks.push(hook);
    }

    pub(super) fn hookshot_latchable(&self, caster: Entity, target: Entity) -> bool {
        target != caster
            && self.alive(target)
            && self
                .stats
                .get(target)
                .is_some_and(|stats| !stats.out_of_world && !stats.invulnerable)
            && self.kind.get(target).is_some_and(|&kind| {
                !dotaoss_core::kind_def(kind).structure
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
            transform.step_to(next);
        }
        self.forget_walk(hook.caster);
        let arrived = next.within(to, r::units(96));
        let swept_to = if arrived { to } else { next };
        let stun_radius = self.widened_of(hook.caster, hook.stun_radius);
        let enemies: Vec<_> = self
            .entities
            .iter()
            .filter(|&enemy| {
                !hook.hit.contains(&enemy)
                    && self.valid_area_enemy(hook.team, enemy, true)
                    && self.swept_hit(enemy, from, swept_to, stun_radius)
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
        self.remove_stat_modifiers_where(hook.caster, RemovalReason::Replaced, |held| {
            held.kind.effect_id() == Ef::HOOKSHOT
        });
        self.land_clockwerk_movement(hook.caster);
    }

    fn stop_hookshots(&mut self, unit: Entity, as_target: bool) {
        self.discard_ground_flights(unit, Ab::HOOKSHOT);
        let stopped: Vec<_> = self
            .rattletrap
            .hooks
            .extract_if(.., |hook| {
                hook.caster == unit || (as_target && hook.latched == unit)
            })
            .collect();
        for hook in stopped {
            self.finish_hookshot(&hook);
        }
    }

    /// Cleans up Clockwerk runtime state on death, reincarnation, reset, or despawn.
    #[inline(never)]
    pub(crate) fn teardown_rattletrap(&mut self, entity: Entity, full: bool) {
        self.rattletrap.battery.retain(|b| b.unit != entity);
        self.rattletrap.jetpacks.retain(|&u| u != entity);
        self.stop_hookshots(entity, true);
        if full {
            self.remove_cog_rings(entity);
        }
    }
}
