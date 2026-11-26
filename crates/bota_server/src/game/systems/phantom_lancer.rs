//! Phantom Lancer (`npc_dota_hero_phantom_lancer`), Dota 7.42a:
//! - Q — Spirit Lance (`phantom_lancer_spirit_lance`)
//! - W — Doppelganger (`phantom_lancer_doppelwalk`)
//! - E — Phantom Rush (`phantom_lancer_phantom_edge`)
//! - R — Juxtapose (`phantom_lancer_juxtapose`, Shard invisibility active)
//! - Innate — Illusory Armaments (`phantom_lancer_illusory_armaments`)

use bota_core::heroes::phantom_lancer::data::{
    PHANTOM_LANCER_DOPPELWALK, PHANTOM_LANCER_ILLUSORY_ARMAMENTS, PHANTOM_LANCER_JUXTAPOSE,
    PHANTOM_LANCER_PHANTOM_EDGE, PHANTOM_LANCER_SPIRIT_LANCE,
};
use bota_core::{
    Dispel as CoreDispel, ItemPotency, ModFlags, ModifierKind as Mk, StatDelta, isqrt64,
    point_ahead, rules as r,
};
use bota_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target, UnitKind,
    Vec2,
};

use super::illusion::{IllusionLifetime, IllusionSpec};
use crate::engine::{Entity, Fnv, StateHash};
use crate::game::{Dispel, DispelPower, Modifier, Purpose, RemovalReason, UnitOrder, World};

/// Maximum duration of Phantom Rush speed/evasion boost (5.0s = 150 ticks, per 7.42 replays).
const PHANTOM_RUSH_BOOST_TICKS: u32 = 5 * r::TICKS_PER_SECOND;
/// Maximum fake Spirit Lances fired by illusions with the L20R talent.
const MAX_ILLUSION_LANCES: usize = 10;
/// Maximum concurrent Doppelganger banish entries across all casters.
const MAX_DOPPEL_BANISHES: usize = 32;
/// Maximum concurrent Phantom Rush trackers.
const MAX_RUSH_TRACKERS: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DoppelBanish {
    pub caster: Entity,
    pub center: Vec2,
    pub target_aoe: Fixed,
    pub remaining_ticks: u32,
    pub level: usize,
    pub gathered: Vec<Entity>,
}

impl StateHash for DoppelBanish {
    fn state_hash(&self, fnv: &mut Fnv) {
        self.caster.state_hash(fnv);
        self.center.state_hash(fnv);
        self.target_aoe.state_hash(fnv);
        self.remaining_ticks.state_hash(fnv);
        (self.level as u32).state_hash(fnv);
        self.gathered.state_hash(fnv);
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PhantomRushTracker {
    pub unit: Entity,
    pub owner: Entity,
    pub target: Entity,
    pub last_pos: Vec2,
    pub travel_accum_raw: i64,
    pub passed: Vec<Entity>,
    pub level: usize,
}

impl StateHash for PhantomRushTracker {
    fn state_hash(&self, fnv: &mut Fnv) {
        self.unit.state_hash(fnv);
        self.owner.state_hash(fnv);
        self.target.state_hash(fnv);
        self.last_pos.state_hash(fnv);
        (self.travel_accum_raw as u64).state_hash(fnv);
        self.passed.state_hash(fnv);
        (self.level as u32).state_hash(fnv);
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PhantomLancerState {
    pub(crate) doppel_banishes: Vec<DoppelBanish>,
    pub(crate) rush_trackers: Vec<PhantomRushTracker>,
}

impl StateHash for PhantomLancerState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if self.doppel_banishes.is_empty() && self.rush_trackers.is_empty() {
            return;
        }
        fnv.u8(0x43);
        self.doppel_banishes.state_hash(fnv);
        self.rush_trackers.state_hash(fnv);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for PhantomLancerState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            doppel_banishes: vec![DoppelBanish {
                caster: crate::engine::Specimen::low(),
                center: Vec2::from_ints(100, 200),
                target_aoe: Fixed::from_int(325),
                remaining_ticks: 15,
                level: 2,
                gathered: vec![crate::engine::Specimen::high()],
            }],
            rush_trackers: vec![PhantomRushTracker {
                unit: crate::engine::Specimen::low(),
                owner: crate::engine::Specimen::low(),
                target: crate::engine::Specimen::high(),
                last_pos: Vec2::from_ints(50, 60),
                travel_accum_raw: 1024,
                passed: vec![crate::engine::Specimen::high()],
                level: 3,
            }],
        }
    }
}

impl World {
    fn pl_owner(&self, unit: Entity) -> Entity {
        self.illusion.get(unit).map_or(unit, |ill| ill.owner())
    }

    pub(super) fn snapshot_illusory_armaments(
        &mut self,
        illusion: Entity,
        source: Entity,
        dealt_bp: i32,
    ) {
        if dealt_bp <= 0
            || self.broken(source)
            || self.carried_level(source, Ab::ILLUSORY_ARMAMENTS) == 0
        {
            return;
        }
        let Some(stats) = self.stats.get(source) else {
            return;
        };
        let data = &PHANTOM_LANCER_ILLUSORY_ARMAMENTS;
        let percent = self.ab_int(source, data, "outgoing_floor", 0);
        let floor = (i64::from(stats.damage) * i64::from(percent) / 100) as i32;
        let duration = self.ab_ticks(source, data, "duration", 0);
        self.put_modifier(
            illusion,
            Modifier {
                cached_radius: Some(floor),
                ..Modifier::new(
                    Mk::StatMod {
                        effect: Ef::ILLUSORY_ARMAMENTS_BUFF,
                        dispel: CoreDispel::No,
                        stackable: false,
                        delta: StatDelta::ZERO,
                        flags: ModFlags::NONE,
                    },
                    Some(source),
                    Some(Inflictor::Ability(Ab::ILLUSORY_ARMAMENTS)),
                    Some(duration),
                )
            },
        );
    }

    fn spawn_juxtapose_illusion(
        &mut self,
        owner: Entity,
        pos: Vec2,
        level: usize,
        from_illusion: bool,
        attack_target: Option<Entity>,
    ) -> Option<Entity> {
        if !self.alive(owner) {
            return None;
        }
        let d = &PHANTOM_LANCER_JUXTAPOSE;
        let max_ill = self.ab_int(owner, d, "max_illusions", level).max(1) as usize;
        self.cap_owned_illusions(owner, Ab::JUXTAPOSE, max_ill);

        let dur_key = if from_illusion {
            "illusion_from_illusion_duration"
        } else {
            "illusion_duration"
        };
        let dur = self.ab_ticks(owner, d, dur_key, level).max(1);
        let dealt_bp = (100 + self.ab_int(owner, d, "illusion_damage_out_pct", level)).max(0) * 100;
        let taken_bp = (100 + self.ab_int(owner, d, "illusion_damage_in_pct", level)).max(0) * 100;
        let facing = self
            .transform
            .get(owner)
            .map_or(Angle::default(), |t| t.facing);
        let ill = self.spawn_illusion(IllusionSpec {
            owner,
            template_unit: owner,
            pos,
            facing,
            dealt_bp,
            taken_bp,
            item_potency: ItemPotency::ILLUSION,
            inflictor: Some(Inflictor::Ability(Ab::JUXTAPOSE)),
            lifetime: IllusionLifetime::OnIllusion(dur),
            bounty_override: None,
            copy_hp_mana: true,
        })?;
        if let Some(target) = attack_target
            && self.alive(target)
            && let Some(last_seen) = self.pos(target)
        {
            self.set_order(ill, UnitOrder::Attack { target, last_seen });
        }
        Some(ill)
    }

    fn juxtapose_landing(&mut self, owner: Entity, near_pos: Vec2) -> Vec2 {
        let offset_angle = Angle {
            brads: self.rng.global(Purpose::HitOrder).below(65_536) as u16,
        };
        self.resolve_landing_for(owner, point_ahead(near_pos, offset_angle, r::units(72)))
            .at
    }

    /// Q — Spirit Lance: homing magical projectile that slows and spawns an illusion.
    pub(crate) fn cast_spirit_lance(&mut self, caster: Entity, lvl: usize, target: Target) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, Ab::SPIRIT_LANCE, target, None, false)
        else {
            return false;
        };
        let d = &PHANTOM_LANCER_SPIRIT_LANCE;
        let dmg = self.ab_int(caster, d, "lance_damage", lvl);
        let speed = self.ab_int(caster, d, "lance_speed", lvl).max(1);
        let slow_pct = self.ab_int(caster, d, "movement_speed_pct", lvl);
        let slow_dur = self.ab_ticks(caster, d, "duration", lvl);
        let slow_mod = Mk::StatMod {
            effect: Ef::SPIRIT_LANCE_SLOW,
            dispel: CoreDispel::Basic,
            stackable: false,
            delta: StatDelta {
                move_speed_pct: slow_pct as i16,
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
        };
        let missile = self.spawn_spell_projectile(
            caster,
            uc.target,
            Ab::SPIRIT_LANCE,
            speed,
            true,
            dmg,
            Dk::Magical,
            0,
            Some(slow_mod),
            slow_dur,
            0,
            true,
            true,
        );
        let summon = self.spirit_lance_summon(caster, lvl);
        if let Some(projectile) = self.tracking.get_mut(missile)
            && let crate::game::TrackingPayload::SpellHit { lance_summon, .. } =
                &mut projectile.payload
        {
            *lance_summon = Some(summon);
        }
        self.spawn_illusion_lances(caster, uc.from, uc.target, lvl, dmg, speed);
        true
    }

    fn spawn_illusion_lances(
        &mut self,
        caster: Entity,
        caster_pos: Vec2,
        target: Entity,
        lvl: usize,
        base_dmg: i32,
        speed: i32,
    ) {
        let d = &PHANTOM_LANCER_SPIRIT_LANCE;
        let ill_pct = self.ab_int(caster, d, "illusion_lance_damage_pct", lvl);
        if ill_pct <= 0 || self.item_wave_c.reflecting {
            return;
        }
        let fake_dist = r::units(self.ab_int(caster, d, "fake_lance_distance", lvl));
        let illusions: Vec<Entity> = self
            .owned_illusions(caster)
            .filter(|&unit| {
                self.alive(unit)
                    && !self.is_reflection(unit)
                    && self
                        .pos(unit)
                        .is_some_and(|p| p.within(caster_pos, fake_dist))
            })
            .take(MAX_ILLUSION_LANCES)
            .collect();
        for ill in illusions {
            let share = self.illusion.get(ill).expect("owned illusion").dealt_bp;
            let ill_dmg = (i64::from(base_dmg) * i64::from(ill_pct) * i64::from(share)
                / (100 * i64::from(r::NOMINAL_BP))) as i32;
            self.spawn_spell_projectile(
                ill,
                target,
                Ab::SPIRIT_LANCE,
                speed,
                true,
                ill_dmg,
                Dk::Magical,
                0,
                None,
                0,
                0,
                true,
                false,
            );
        }
    }

    fn spirit_lance_summon(&self, caster: Entity, level: usize) -> crate::game::SpiritLanceSummon {
        let data = &PHANTOM_LANCER_SPIRIT_LANCE;
        crate::game::SpiritLanceSummon {
            level: level as u8 + 1,
            duration: self
                .ab_ticks(caster, data, "illusion_duration", level)
                .max(1),
            dealt_bp: (100 + self.ab_int(caster, data, "illusion_damage_out_pct", level)).max(0)
                * 100,
            taken_bp: (100 + self.ab_int(caster, data, "illusion_damage_in_pct", level)).max(0)
                * 100,
        }
    }

    pub(crate) fn on_spirit_lance_impact(
        &mut self,
        caster: Entity,
        victim: Entity,
        at: Vec2,
        summon: crate::game::SpiritLanceSummon,
    ) {
        if self.wears_illusion(caster)
            || !self.alive(caster)
            || self.is_debuff_immune(victim)
            || self
                .stats
                .get(victim)
                .is_some_and(|stats| stats.spell_immune)
        {
            return;
        }
        let facing = self
            .transform
            .get(caster)
            .map_or(Angle::default(), |t| t.facing);
        let pos = self.resolve_landing_for(caster, at).at;
        if let Some(ill) = self.spawn_illusion(IllusionSpec {
            owner: caster,
            template_unit: caster,
            pos,
            facing,
            dealt_bp: summon.dealt_bp,
            taken_bp: summon.taken_bp,
            item_potency: ItemPotency::ILLUSION,
            inflictor: Some(Inflictor::Ability(Ab::SPIRIT_LANCE)),
            lifetime: IllusionLifetime::OnIllusion(summon.duration),
            bounty_override: None,
            copy_hp_mana: true,
        }) && self.alive(victim)
            && let Some(last_seen) = self.pos(victim)
        {
            self.set_order(
                ill,
                UnitOrder::Attack {
                    target: victim,
                    last_seen,
                },
            );
        }
    }

    /// W — Doppelganger: basic dispel + disjoint + 1s vanish, then shuffles with 2 new illusions.
    pub(crate) fn cast_doppelganger(&mut self, caster: Entity, lvl: usize, target: Target) -> bool {
        let Some((from, to, _)) = self.validate_point_cast(caster, Ab::DOPPELGANGER, target, None)
        else {
            return false;
        };
        let d = &PHANTOM_LANCER_DOPPELWALK;
        let search_r = self.ab_int(caster, d, "search_radius", lvl);
        let target_aoe = self.widened_of(caster, self.ab_int(caster, d, "target_aoe", lvl));
        let delay = self.ab_ticks(caster, d, "delay", lvl).max(1);
        let ext_dur = self.ab_ticks(caster, d, "illusion_extended_duration", lvl);

        self.dispel(caster, Dispel::Debuffs, DispelPower::Basic);
        self.disjoint(caster);
        self.call_off_aims_at(caster);

        let reach = self.widened_of(caster, search_r);
        let evicted = self
            .phantom_lancer
            .doppel_banishes
            .iter()
            .position(|entry| entry.caster == caster)
            .or_else(|| {
                (self.phantom_lancer.doppel_banishes.len() >= MAX_DOPPEL_BANISHES).then_some(0)
            });
        if let Some(index) = evicted {
            let old = self.phantom_lancer.doppel_banishes.remove(index);
            self.release_doppel_units(&old, RemovalReason::Replaced);
        }
        let eligible: Vec<_> = self
            .owned_illusions(caster)
            .filter(|&unit| {
                self.alive(unit) && !self.is_reflection(unit) && !self.is_out_of_world(unit)
            })
            .collect();
        let gathered: Vec<_> = eligible
            .iter()
            .copied()
            .filter(|&unit| self.pos(unit).is_some_and(|pos| pos.within(from, reach)))
            .collect();
        for ill in eligible {
            let paused = if gathered.contains(&ill) { delay } else { 0 };
            self.extend_doppel_illusion(ill, ext_dur.saturating_add(paused));
        }
        self.banish_doppel_units(caster, &gathered, delay);

        self.phantom_lancer.doppel_banishes.push(DoppelBanish {
            caster,
            center: to,
            target_aoe,
            remaining_ticks: delay,
            level: lvl,
            gathered,
        });
        true
    }

    fn banish_doppel_units(&mut self, caster: Entity, gathered: &[Entity], delay: u32) {
        let banish_mod = Mk::StatMod {
            effect: Ef::DOPPELGANGER_PHASE,
            dispel: CoreDispel::No,
            stackable: false,
            delta: StatDelta::ZERO,
            flags: ModFlags::INVULNERABLE.and(ModFlags::PHASED),
        };
        self.apply_ability_mod(
            caster,
            banish_mod,
            Some(caster),
            Ab::DOPPELGANGER,
            Some(delay),
        );
        self.refresh_stats_of(caster);
        for &ill in gathered {
            self.disjoint(ill);
            self.call_off_aims_at(ill);
            self.apply_ability_mod(ill, banish_mod, Some(caster), Ab::DOPPELGANGER, Some(delay));
            self.refresh_stats_of(ill);
        }
    }

    fn extend_doppel_illusion(&mut self, unit: Entity, ticks: u32) {
        let Some(modifiers) = self.modifiers.get_mut(unit) else {
            return;
        };
        if let Some(held) = modifiers.0.iter_mut().find(|held| {
            matches!(held.kind, Mk::Illusion | Mk::TimedLife)
                && held.ticks_left.is_some_and(|left| left > 0)
        }) {
            held.ticks_left = held.ticks_left.map(|left| left.saturating_add(ticks));
            held.ticks_total = held.ticks_total.map(|total| total.saturating_add(ticks));
        }
    }

    fn release_doppel_units(&mut self, banish: &DoppelBanish, reason: RemovalReason) {
        for unit in std::iter::once(banish.caster).chain(banish.gathered.iter().copied()) {
            if self.remove_modifiers_where(unit, reason, |held| {
                held.kind.effect_id() == Ef::DOPPELGANGER_PHASE
                    && held.source == Some(banish.caster)
            }) > 0
            {
                self.refresh_stats_of(unit);
            }
        }
    }

    fn finish_doppelganger(&mut self, banish: DoppelBanish) {
        let caster = banish.caster;
        self.release_doppel_units(&banish, RemovalReason::Expired);
        if !self.alive(caster) {
            return;
        }
        let mut units = Vec::with_capacity(banish.gathered.len() + 3);
        units.push(caster);
        for ill in banish.gathered {
            if self.alive(ill) {
                units.push(ill);
            }
        }
        self.fell_trees_along(
            banish.center,
            banish.center,
            banish.target_aoe.to_int(),
            caster,
        );
        let landing = self.resolve_landing_for(caster, banish.center);
        let spawn_at = if landing.cleared {
            landing.at
        } else {
            self.pos(caster).unwrap_or(landing.at)
        };
        self.spawn_doppel_illusions(caster, spawn_at, banish.level, &mut units);
        self.shuffle_doppel_units(banish.center, banish.target_aoe, units);
    }

    fn spawn_doppel_illusions(
        &mut self,
        caster: Entity,
        center: Vec2,
        lvl: usize,
        units: &mut Vec<Entity>,
    ) {
        let d = &PHANTOM_LANCER_DOPPELWALK;
        let dur = self.ab_ticks(caster, d, "illusion_duration", lvl).max(1);
        let facing = self
            .transform
            .get(caster)
            .map_or(Angle::default(), |t| t.facing);
        let ill1_dealt =
            (100 + self.ab_int(caster, d, "illusion_1_damage_out_pct", lvl)).max(0) * 100;
        let ill1_taken =
            (100 + self.ab_int(caster, d, "illusion_1_damage_in_pct", lvl)).max(0) * 100;
        if let Some(i1) = self.spawn_illusion(IllusionSpec {
            owner: caster,
            template_unit: caster,
            pos: center,
            facing,
            dealt_bp: ill1_dealt,
            taken_bp: ill1_taken,
            item_potency: ItemPotency::ILLUSION,
            inflictor: Some(Inflictor::Ability(Ab::DOPPELGANGER)),
            lifetime: IllusionLifetime::OnIllusion(dur),
            bounty_override: None,
            copy_hp_mana: true,
        }) {
            units.push(i1);
        }
        let ill2_count = self.ab_int(caster, d, "illusion_2_amount", lvl).max(0) as usize;
        let ill2_dealt =
            (100 + self.ab_int(caster, d, "illusion_2_damage_out_pct", lvl)).max(0) * 100;
        let ill2_taken =
            (100 + self.ab_int(caster, d, "illusion_2_damage_in_pct", lvl)).max(0) * 100;
        for _ in 0..ill2_count {
            if let Some(i2) = self.spawn_illusion(IllusionSpec {
                owner: caster,
                template_unit: caster,
                pos: center,
                facing,
                dealt_bp: ill2_dealt,
                taken_bp: ill2_taken,
                item_potency: ItemPotency::ILLUSION,
                inflictor: Some(Inflictor::Ability(Ab::DOPPELGANGER)),
                lifetime: IllusionLifetime::OnIllusion(dur),
                bounty_override: None,
                copy_hp_mana: true,
            }) {
                units.push(i2);
            }
        }
    }

    fn shuffle_doppel_units(&mut self, center: Vec2, radius: Fixed, units: Vec<Entity>) {
        let mut placed = Vec::with_capacity(units.len());
        for unit in units {
            let fallback = self.resolve_landing_for(unit, center);
            let mut landing = if fallback.cleared {
                fallback.at
            } else {
                self.pos(unit).unwrap_or(fallback.at)
            };
            for _ in 0..32 {
                let rng = self.rng.global(Purpose::HitOrder);
                let angle = Angle {
                    brads: rng.below(65_536) as u16,
                };
                let distance = Fixed::from_ratio(
                    isqrt64(i64::from(rng.below(65_536)) * 65_536) as i32,
                    65_536,
                );
                let aim = point_ahead(center, angle, radius * distance);
                let resolved = self.resolve_landing_for(unit, aim);
                let candidate = resolved.at;
                if resolved.cleared
                    && candidate.within(center, radius)
                    && placed
                        .iter()
                        .all(|&(other, at)| !candidate.within(at, self.hulls(unit, other)))
                {
                    landing = candidate;
                    break;
                }
            }
            if let Some(transform) = self.transform.get_mut(unit) {
                transform.pos = landing;
            }
            placed.push((unit, landing));
            self.refresh_stats_of(unit);
        }
    }

    /// E — Phantom Rush toggle: flips whether Phantom Rush auto-triggers on attack orders.
    pub(crate) fn toggle_phantom_rush(&mut self, caster: Entity) -> bool {
        let Some(book) = self.abilities.get_mut(caster) else {
            return false;
        };
        let Some(slot) = book.slots.iter_mut().find(|s| s.id == Ab::PHANTOM_RUSH) else {
            return false;
        };
        slot.auto_cast = !slot.auto_cast;
        true
    }

    /// R (Shard active) — Juxtapose active: turns caster invisible with bonus MS and decoy.
    pub(crate) fn cast_juxtapose(&mut self, caster: Entity, lvl: usize) -> bool {
        if !self.has_shard(caster) || !self.alive(caster) {
            return false;
        }
        let Some(pos) = self.pos(caster) else {
            return false;
        };
        let d = &PHANTOM_LANCER_JUXTAPOSE;
        let invis_dur = self.ab_ticks(caster, d, "invis_duration", lvl);
        let invis_ms = self.ab_int(caster, d, "invis_movespeed", lvl);
        if invis_dur == 0 {
            return false;
        }
        self.reveal(caster, false);
        let invis = Mk::StatMod {
            effect: Ef::JUXTAPOSE_INVIS,
            dispel: CoreDispel::Basic,
            stackable: false,
            delta: StatDelta {
                move_speed_pct: invis_ms as i16,
                ..StatDelta::ZERO
            },
            flags: ModFlags::INVISIBLE.and(ModFlags::PHASED),
        };
        self.apply_ability_mod(caster, invis, Some(caster), Ab::JUXTAPOSE, Some(invis_dur));
        self.call_off_aims_at(caster);
        self.refresh_stats_of(caster);
        self.spawn_juxtapose_illusion(caster, pos, lvl, false, None);
        true
    }

    /// Attack-landed hook for Juxtapose illusion procs.
    pub(crate) fn on_attack_landed_phantom_lancer(&mut self, by: Entity, on: Entity) {
        if self.is_reflection(by) {
            return;
        }
        let on_kind = self.kind.get(on).copied();
        if on_kind.is_some_and(|k| k == UnitKind::Ward || k == UnitKind::Courier) {
            return;
        }
        let is_ill = self.wears_illusion(by);
        let owner = self.pl_owner(by);
        let jux_lvl = self.carried_level(owner, Ab::JUXTAPOSE);
        if jux_lvl == 0 || self.broken(by) || !self.alive(owner) {
            return;
        }
        let idx = usize::from(jux_lvl - 1);
        let d = &PHANTOM_LANCER_JUXTAPOSE;
        let chance = if is_ill {
            self.ab_int(owner, d, "illusion_proc_chance_pct", idx)
        } else {
            self.ab_int(owner, d, "proc_chance_pct", idx)
        };
        if chance > 0
            && (self.rng.global(Purpose::HitOrder).below(100) as i32) < chance
            && let Some(pos) = self.pos(by)
        {
            let at = self.juxtapose_landing(owner, pos);
            self.spawn_juxtapose_illusion(owner, at, idx, is_ill, Some(on));
        }
    }

    /// Per-tick update for Doppelganger banishes and Phantom Rush triggers/tracking.
    pub(crate) fn tick_phantom_lancer(&mut self) {
        let has_rush_seat = self.seats.iter().any(|s| {
            s.unit
                .is_some_and(|u| self.carried_level(u, Ab::PHANTOM_RUSH) > 0)
        });
        if self.phantom_lancer.doppel_banishes.is_empty()
            && self.phantom_lancer.rush_trackers.is_empty()
            && !has_rush_seat
        {
            return;
        }
        self.tick_doppel_banishes();
        self.tick_rush_trackers(false);
        if has_rush_seat {
            self.try_trigger_phantom_rush();
        }
    }

    fn tick_doppel_banishes(&mut self) {
        if self.phantom_lancer.doppel_banishes.is_empty() {
            return;
        }
        let mut finished = Vec::new();
        let mut i = 0;
        while i < self.phantom_lancer.doppel_banishes.len() {
            let b = &mut self.phantom_lancer.doppel_banishes[i];
            if b.remaining_ticks <= 1 {
                finished.push(self.phantom_lancer.doppel_banishes.remove(i));
            } else {
                b.remaining_ticks -= 1;
                i += 1;
            }
        }
        for b in finished {
            self.finish_doppelganger(b);
        }
    }

    pub(crate) fn tick_rush_trackers(&mut self, moved: bool) {
        if self.phantom_lancer.rush_trackers.is_empty() {
            return;
        }
        let mut trackers = std::mem::take(&mut self.phantom_lancer.rush_trackers);
        let mut spawns = Vec::new();
        trackers.retain_mut(|tracker| {
            let unit = tracker.unit;
            let target = tracker.target;
            let attacking = matches!(self.orders.get(unit).map(|orders| orders.current),
                Some(UnitOrder::Attack { target: current, .. }) if current == target);
            if attacking
                && self.has_effect(unit, Ef::PHANTOM_RUSH_BOOST)
                && self.can_rush_target(unit, target)
                && let Some(pos) = self.pos(unit)
            {
                if moved {
                    self.track_rush_spawns(tracker, pos, &mut spawns);
                }
                if !self.in_reach(unit, target) {
                    return true;
                }
            }
            self.release_phantom_rush(unit, RemovalReason::Expired);
            false
        });
        self.phantom_lancer.rush_trackers = trackers;
        for (owner, pos, target) in spawns {
            let level = self.carried_level(owner, Ab::JUXTAPOSE);
            if level > 0 {
                let at = self.juxtapose_landing(owner, pos);
                self.spawn_juxtapose_illusion(
                    owner,
                    at,
                    usize::from(level - 1),
                    false,
                    Some(target),
                );
            }
        }
    }

    fn track_rush_spawns(
        &self,
        tracker: &mut PhantomRushTracker,
        pos: Vec2,
        spawns: &mut Vec<(Entity, Vec2, Entity)>,
    ) {
        let from = std::mem::replace(&mut tracker.last_pos, pos);
        let data = &PHANTOM_LANCER_PHANTOM_EDGE;
        let (owner, level) = (tracker.owner, tracker.level);
        let travel = self.ab_int(owner, data, "illusion_spawn_travel_distance", level);
        let radius = self.ab_int(owner, data, "illusion_spawn_radius", level);
        if travel > 0 {
            let step = isqrt64(pos.distance_squared(from).max(0));
            let threshold = i64::from(r::units(travel).raw);
            tracker.travel_accum_raw += step;
            if tracker.travel_accum_raw >= threshold {
                tracker.travel_accum_raw %= threshold;
                spawns.push((owner, pos, tracker.target));
            }
        }
        if radius > 0 && from != pos {
            let pad = r::units(radius);
            let reach = pad
                + Fixed {
                    raw: isqrt64(pos.distance_squared(from).max(0)) as i32,
                };
            self.bodies.near(pos, reach, |body| {
                let target = body.entity;
                if self.hostile(tracker.unit, target)
                    && self.pos(target).is_some_and(|at| {
                        bota_core::segment_distance_squared(at, from, pos) <= pad.squared_raw()
                    })
                    && !tracker.passed.contains(&target)
                {
                    tracker.passed.push(target);
                    spawns.push((owner, pos, target));
                }
            });
        }
    }

    fn release_phantom_rush(&mut self, unit: Entity, reason: RemovalReason) {
        if self.remove_modifiers_where(unit, reason, |held| {
            held.kind.effect_id() == Ef::PHANTOM_RUSH_BOOST
        }) > 0
        {
            self.refresh_stats_of(unit);
        }
    }

    fn can_rush_target(&self, unit: Entity, target: Entity) -> bool {
        self.alive(unit)
            && !self.broken(unit)
            && !self.is_out_of_world(unit)
            && self.can_attack(unit)
            && self.hostile(unit, target)
            && !self.attack_immune(target)
            && self.open_to_attack_from(unit, target)
    }

    fn try_trigger_phantom_rush(&mut self) {
        let units: Vec<_> = self
            .seats
            .iter()
            .filter_map(|seat| seat.unit)
            .filter(|&unit| self.carried_level(unit, Ab::PHANTOM_RUSH) > 0)
            .flat_map(|unit| std::iter::once(unit).chain(self.owned_illusions(unit)))
            .collect();
        for unit in units {
            self.try_trigger_phantom_rush_for(unit);
        }
    }

    fn try_trigger_phantom_rush_for(&mut self, u: Entity) {
        if self.has_effect(u, Ef::PHANTOM_RUSH_BOOST) || self.is_reflection(u) {
            return;
        }
        let Some(UnitOrder::Attack { target, .. }) = self.orders.get(u).map(|o| o.current) else {
            return;
        };
        if !self.can_rush_target(u, target) || self.in_reach(u, target) {
            return;
        }
        let Some(slot) = self
            .abilities
            .get(u)
            .and_then(|b| b.slots.iter().find(|s| s.id == Ab::PHANTOM_RUSH))
            .copied()
        else {
            return;
        };
        // `auto_cast == true` disables Phantom Rush; default (`false`) is enabled.
        if slot.level == 0 || slot.cooldown > 0 || slot.auto_cast {
            return;
        }
        let owner = self.pl_owner(u);
        let lvl = usize::from(slot.level - 1);
        let d = &PHANTOM_LANCER_PHANTOM_EDGE;
        let (Some(u_pos), Some(t_pos)) = (self.pos(u), self.pos(target)) else {
            return;
        };
        let min_d = r::units(self.ab_int(owner, d, "min_distance", lvl));
        let max_d = r::units(self.ab_int(owner, d, "max_distance", lvl));
        if u_pos.within(t_pos, min_d) || !u_pos.within(t_pos, max_d) {
            return;
        }
        self.activate_phantom_rush(u, owner, target, u_pos, slot.level, lvl);
    }

    fn activate_phantom_rush(
        &mut self,
        u: Entity,
        owner: Entity,
        target: Entity,
        u_pos: Vec2,
        slot_level: u8,
        lvl: usize,
    ) {
        let cd = self.ability_cooldown(u, Ab::PHANTOM_RUSH, slot_level);
        if let Some(book) = self.abilities.get_mut(u)
            && let Some(s) = book.slots.iter_mut().find(|s| s.id == Ab::PHANTOM_RUSH)
        {
            s.cooldown = cd;
        }
        let d = &PHANTOM_LANCER_PHANTOM_EDGE;
        let boost = Mk::StatMod {
            effect: Ef::PHANTOM_RUSH_BOOST,
            dispel: CoreDispel::Basic,
            stackable: false,
            delta: StatDelta {
                agi_delta: self.ab_int(owner, d, "bonus_agility", lvl) as i16,
                evasion_pct: self.ab_int(owner, d, "evasion", lvl) as i16,
                ..StatDelta::ZERO
            },
            flags: ModFlags::PHASED,
        };
        self.put_modifier(
            u,
            Modifier {
                cached_radius: Some(self.ab_int(owner, d, "bonus_speed", lvl)),
                ..Modifier::new(
                    boost,
                    Some(owner),
                    Some(Inflictor::Ability(Ab::PHANTOM_RUSH)),
                    Some(PHANTOM_RUSH_BOOST_TICKS),
                )
            },
        );
        self.refresh_stats_of(u);
        if self.phantom_lancer.rush_trackers.len() >= MAX_RUSH_TRACKERS {
            let old = self.phantom_lancer.rush_trackers.remove(0);
            self.release_phantom_rush(old.unit, RemovalReason::Replaced);
        }
        self.phantom_lancer.rush_trackers.push(PhantomRushTracker {
            unit: u,
            owner,
            target,
            last_pos: u_pos,
            travel_accum_raw: 0,
            passed: Vec::new(),
            level: lvl,
        });
    }

    pub(crate) fn teardown_phantom_lancer(&mut self, entity: Entity) {
        let mut released = Vec::new();
        self.phantom_lancer.rush_trackers.retain(|tracker| {
            let drop =
                tracker.unit == entity || tracker.owner == entity || tracker.target == entity;
            if drop {
                released.push(tracker.unit);
            }
            !drop
        });
        for unit in released {
            self.release_phantom_rush(unit, RemovalReason::Teardown);
        }
        if let Some(index) = self
            .phantom_lancer
            .doppel_banishes
            .iter()
            .position(|b| b.caster == entity)
        {
            let old = self.phantom_lancer.doppel_banishes.remove(index);
            self.release_doppel_units(&old, RemovalReason::Teardown);
        }
        self.remove_modifiers_where(entity, RemovalReason::Teardown, |held| {
            matches!(
                held.kind.effect_id(),
                Ef::DOPPELGANGER_PHASE | Ef::JUXTAPOSE_INVIS
            )
        });
    }
}
