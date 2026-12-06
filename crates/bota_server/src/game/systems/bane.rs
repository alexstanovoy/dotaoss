//! Bane (`npc_dota_hero_bane`): Enfeeble, Brain Sap, Nightmare / Nightmare End,
//! Fiend's Grip, and Ichor of Nyctasha (innate).

use bota_core::{
    Dispel as CoreDispel, ItemPotency, ModFlags, ModifierKind as Mk, StatDelta, clamp_to_map,
    facing_towards, point_ahead, rules,
};
use bota_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target,
};

use crate::engine::{Entity, Specimen, StateHash};
use crate::game::{CooldownAdjust, Hit, Landed, Modifier, RemovalReason, UnitOrder, World};

use super::illusion::{IllusionLifetime, IllusionSpec};
use bota_core::heroes::bane::data::{
    BANE_BRAIN_SAP_V, BANE_ENFEEBLE_V, BANE_FIENDS_GRIP_V, BANE_ICHOR_OF_NYCTASHA_V,
    BANE_NIGHTMARE_V,
};

pub(crate) const MAX_FIENDS_GRIPS: usize = 16;
pub(crate) const MAX_FIENDS_GRIP_ILLUSIONS: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub(crate) struct FiendsGripEntry {
    pub caster: Entity,
    pub victim: Entity,
    pub expires: u32,
    pub reflected: bool,
    pub tick_interval: u16,
    pub next_tick_at: u32,
    pub tick_damage: i32,
    pub mana_drain_milli_per_tick: i32,
    pub damage_amp_bp: i32,
    pub caster_channeling: bool,
    pub illusions: Vec<Entity>,
}

/// Active Bane runtime state (Fiend's Grip channels + Scepter illusions,
/// and transient Brain Sap primary-target tracking).
/// Empty by default, contributing zero bytes to `StateHash` when unused.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
#[state_hash(ext = 0x75)]
pub struct BaneState {
    pub(crate) grips: Vec<FiendsGripEntry>,
    pub(crate) brain_sap_primaries: Vec<(Entity, Entity)>,
}

impl BaneState {
    pub fn is_idle(&self) -> bool {
        let Self {
            grips,
            brain_sap_primaries,
        } = self;
        grips.is_empty() && brain_sap_primaries.is_empty()
    }
}

impl World {
    pub(crate) fn award_terrors(&mut self, fall: &crate::game::FallenBody, killer: Option<Entity>) {
        if !self.is_primary_hero(fall.root) {
            return;
        }
        let victim = fall.body;
        let immune = self.is_debuff_immune(victim);
        let mut sources: Vec<_> = self
            .modifiers
            .get(victim)
            .into_iter()
            .flat_map(|mods| mods.active())
            .filter(|held| {
                held.kind.effect_id() != Ef::BANE_ICHOR_DEBUFF
                    && matches!(held.inflictor, Some(Inflictor::Ability(_)))
                    && bota_core::effect_def(held.kind.effect_id()).is_some_and(|def| def.harmful)
                    && !crate::game::modifier_suppressed_by_immunity(held, immune)
            })
            .filter_map(|held| held.source)
            .collect();
        sources.extend(killer);
        sources.sort_unstable();
        sources.dedup();
        for source in sources {
            if self
                .team
                .get(source)
                .is_some_and(|team| Some(team) != self.team.get(victim))
                && self.carried_level(source, Ab::ICHOR_OF_NYCTASHA) > 0
                && !self.broken(source)
            {
                let cap = self.lv_int(source, &BANE_ICHOR_OF_NYCTASHA_V.max_terrors, 0);
                self.add_modifier_stacks(
                    fall.root,
                    Some(source),
                    Some(Inflictor::Ability(Ab::ICHOR_OF_NYCTASHA)),
                    Ef::BANE_ICHOR_DEBUFF,
                    CoreDispel::No,
                    1,
                    cap as u16,
                    StatDelta::ZERO,
                    None,
                );
            }
        }
    }

    pub(super) fn terror_resistance_bp(&self, victim: Entity, source: Entity) -> i32 {
        let debuff_immune = self.is_debuff_immune(victim);
        let stacks = self
            .modifiers
            .get(victim)
            .and_then(|mods| {
                mods.active().find(|held| {
                    held.kind.effect_id() == Ef::BANE_ICHOR_DEBUFF
                        && held.source == Some(source)
                        && !crate::game::modifier_suppressed_by_immunity(held, debuff_immune)
                })
            })
            .and_then(|held| held.kind.stacks())
            .unwrap_or(0);
        let per_stack = BANE_ICHOR_OF_NYCTASHA_V.status_resistance.first().int();
        i32::try_from(stacks).unwrap_or(0) * per_stack * 100
    }

    /// Percentage cast range reduction currently applied to `unit` by an active (non-suppressed)
    /// Bane Enfeeble debuff (`0` when not affected).
    pub(crate) fn enfeeble_cast_range_reduction_pct(&self, unit: Entity) -> i32 {
        let spell_immune = self.stats.get(unit).is_some_and(|s| s.spell_immune);
        let Some(source) = self.modifiers.get(unit).and_then(|m| {
            m.active().find_map(|h| {
                (h.kind.effect_id() == Ef::BANE_ENFEEBLE
                    && !crate::game::modifier_suppressed_by_immunity(h, spell_immune))
                .then_some(h.source)
            })
        }) else {
            return 0;
        };
        let base = BANE_ENFEEBLE_V.cast_reduction.first().int();
        match source {
            Some(src) if self.entities.contains(src) => {
                self.lv_int(src, &BANE_ENFEEBLE_V.cast_reduction, 0)
            }
            _ => base,
        }
        .clamp(0, 95)
    }

    /// Q — Enfeeble: reduces attack damage and cast range and deals Pure DoT.
    pub(crate) fn cast_enfeeble(&mut self, caster: Entity, lvl: usize, target: Target) -> bool {
        let range = self.ability_cast_range(caster, Ab::ENFEEBLE, (lvl + 1) as u8, false);
        let Some(uc) = self.validate_unit_cast(caster, Ab::ENFEEBLE, target, Some(range), false)
        else {
            return false;
        };
        let victim = uc.target;

        let dmg_red = self
            .lv_int(caster, &BANE_ENFEEBLE_V.damage_reduction, lvl)
            .clamp(0, 100) as i16;
        let tick_dmg = self.lv_int(caster, &BANE_ENFEEBLE_V.enfeeble_tick_damage, lvl);
        let interval = self
            .lv_ticks(caster, &BANE_ENFEEBLE_V.damage_tick_rate, lvl)
            .max(1)
            .min(u32::from(u16::MAX)) as u16;
        let duration = self.lv_ticks(caster, &BANE_ENFEEBLE_V.duration, lvl).max(1);
        self.apply_ability_stat_mod(
            victim,
            Mk::Periodic {
                effect: Ef::BANE_ENFEEBLE,
                interval_ticks: interval,
                amount: tick_dmg,
                kind: Dk::Pure,
                is_heal: false,
                lethal: true,
                since: self.tick,
                delta: bota_core::PeriodicStats {
                    damage_pct: -dmg_red,
                    ..bota_core::PeriodicStats::ZERO
                },
                flags: ModFlags::NONE,
            },
            Some(caster),
            Ab::ENFEEBLE,
            Some(duration),
        );
        true
    }

    /// W — Brain Sap: deals Pure BKB-piercing damage and heals caster for damage dealt.
    /// With Aghanim's Shard, becomes an AoE around the target with reduced secondary heal.
    pub(crate) fn cast_brain_sap(&mut self, caster: Entity, lvl: usize, target: Target) -> bool {
        let range = self.ability_cast_range(caster, Ab::BRAIN_SAP, (lvl + 1) as u8, false);
        let Some(uc) = self.validate_unit_cast(caster, Ab::BRAIN_SAP, target, Some(range), false)
        else {
            return false;
        };
        let primary = uc.target;
        let dmg = self.lv_int(caster, &BANE_BRAIN_SAP_V.brain_sap_damage, lvl);
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Pure);

        self.bane.brain_sap_primaries.push((caster, primary));
        let mut hit = Hit::spell(
            Some(caster),
            Some(Inflictor::Ability(Ab::BRAIN_SAP)),
            primary,
            dmg,
            Dk::Pure,
            amp,
        );
        hit.pierces_immunity = true;
        self.hits.push_back(hit);

        let shard_radius = self.lv_int(caster, &BANE_BRAIN_SAP_V.shard_radius, lvl);
        if shard_radius > 0
            && let Some(pos) = self.pos(primary)
        {
            for enemy in
                self.enemy_area_targets(caster, pos, crate::game::Radius::aoe(shard_radius), true)
            {
                if enemy == primary {
                    continue;
                }

                let mut sec = Hit::spell(
                    Some(caster),
                    Some(Inflictor::Ability(Ab::BRAIN_SAP)),
                    enemy,
                    dmg,
                    Dk::Pure,
                    amp,
                );
                sec.pierces_immunity = true;
                self.hits.push_back(sec);
            }
        }
        true
    }

    pub(crate) fn cast_nightmare(&mut self, caster: Entity, lvl: usize, target: Target) -> bool {
        let Some(cast) = self.validate_unit_cast(caster, Ab::NIGHTMARE, target, None, false) else {
            return false;
        };
        let (from, to) = bota_core::resolve_vector_cast(target, |_| Some(cast.to))
            .unwrap_or((cast.from, cast.to));
        let direction = self.nightmare_direction(caster, from, to);
        self.begin_nightmare(caster, cast.target, lvl, direction);
        true
    }

    pub(super) fn reflect_nightmare(
        &mut self,
        caster: Entity,
        reflector: Entity,
        level: u8,
        back: Target,
    ) {
        let Some((from, to)) = self.pos(caster).zip(self.pos(reflector)) else {
            return;
        };
        let Some(cast) = self.validate_unit_cast(reflector, Ab::NIGHTMARE, back, None, false)
        else {
            return;
        };
        if self.try_spell_block(caster, cast.side) {
            return;
        }
        let direction = match back {
            Target::VectorUnit { end, .. } if end != from => {
                self.nightmare_direction(caster, from, end)
            }
            _ => self
                .nightmare_direction(caster, from, to)
                .map(|angle| Angle {
                    brads: angle.brads.wrapping_add(32_768),
                }),
        };
        self.begin_nightmare(reflector, caster, usize::from(level - 1), direction);
    }

    fn nightmare_direction(
        &self,
        caster: Entity,
        from: bota_proto::Vec2,
        to: bota_proto::Vec2,
    ) -> Option<Angle> {
        if self.abilities.get(caster).is_some_and(|book| {
            book.slots
                .iter()
                .any(|slot| slot.id == Ab::NIGHTMARE && slot.auto_cast)
        }) {
            return None;
        }
        if from == to {
            self.transform.get(caster).map(|tf| tf.facing)
        } else {
            Some(facing_towards(from, to))
        }
    }

    fn begin_nightmare(
        &mut self,
        caster: Entity,
        victim: Entity,
        lvl: usize,
        direction: Option<Angle>,
    ) {
        self.end_nightmares(caster, false);
        self.remove_nightmare(victim);
        let spell = &BANE_NIGHTMARE_V;
        let allegiance = self.spell_target_allegiance(caster, victim);
        let speed = self.lv_int(caster, &spell.walk_speed, lvl);
        let with = Some(Inflictor::Ability(Ab::NIGHTMARE));
        let duration = |value| Some(self.lv_ticks(caster, value, lvl).max(1));
        let invulnerability = Modifier::new(
            Mk::state(Ef::BANE_NIGHTMARE_INVULN, ModFlags::INVULNERABLE),
            Some(caster),
            with,
            duration(&spell.nightmare_invuln_time),
        )
        .with_allegiance(allegiance);
        let sleep = Modifier::new(
            Mk::state(
                Ef::BANE_NIGHTMARE,
                ModFlags::STUNNED.and(ModFlags::ZERO_VISION),
            ),
            Some(caster),
            with,
            duration(&spell.ability_duration),
        )
        .with_allegiance(allegiance)
        .with_extra(crate::game::ModifierExtra {
            runtime: direction.map(|direction| crate::game::ModifierRuntime::NightmareWalk {
                direction,
                speed: Fixed::from_ratio(speed, rules::TICKS_PER_SECOND as i32),
            }),
            ..Default::default()
        });
        self.put_modifier(victim, invulnerability);
        self.put_stat_modifier(victim, sleep);
    }

    fn nightmare_on(&self, target: Entity) -> Option<&Modifier> {
        self.modifiers
            .get(target)?
            .active()
            .find(|held| held.kind.effect_id() == Ef::BANE_NIGHTMARE)
    }

    pub(crate) fn has_live_nightmare(&self, caster: Entity) -> bool {
        self.nightmare_on(caster).is_some()
            || self.modifiers.iter().any(|(_, row)| {
                row.active().any(|held| {
                    held.source == Some(caster) && held.kind.effect_id() == Ef::BANE_NIGHTMARE
                })
            })
    }

    pub(crate) fn cast_nightmare_end(&mut self, caster: Entity) -> bool {
        self.end_nightmares(caster, true)
    }

    fn end_nightmares(&mut self, caster: Entity, include_target: bool) -> bool {
        let units: Vec<_> = self
            .modifiers
            .iter()
            .filter_map(|(unit, row)| {
                row.active()
                    .any(|held| {
                        held.kind.effect_id() == Ef::BANE_NIGHTMARE
                            && (held.source == Some(caster) || (include_target && unit == caster))
                    })
                    .then_some(unit)
            })
            .collect();
        for &unit in &units {
            self.remove_nightmare(unit);
        }
        !units.is_empty()
    }

    fn remove_nightmare(&mut self, victim: Entity) {
        self.remove_modifiers_where(victim, RemovalReason::Removed, |held| {
            held.kind.effect_id() == Ef::BANE_NIGHTMARE
        });
    }

    pub(super) fn remove_nightmare_invulnerability(
        &mut self,
        target: Entity,
        source: Option<Entity>,
    ) {
        self.remove_stat_modifiers_where(target, RemovalReason::Removed, |held| {
            held.source == source && held.kind.effect_id() == Ef::BANE_NIGHTMARE_INVULN
        });
    }

    pub(super) fn tick_nightmare(&mut self, victim: Entity, held: &Modifier) {
        if let Some(crate::game::ModifierRuntime::NightmareWalk { direction, speed }) =
            self.modifiers.runtime(held)
            && !self.blocks_instant_effect(victim, false)
            && !self.rooted(victim)
            && let Some(pos) = self.pos(victim)
        {
            let dest = clamp_to_map(point_ahead(pos, direction, speed));
            let clear = self.landing_clear(victim, dest);
            if let Some(transform) = self.transform.get_mut(victim) {
                transform.facing = direction;
                if clear {
                    transform.step_to(dest);
                }
            }
        }
    }

    pub(crate) fn fiends_grip_begins(
        &mut self,
        caster: Entity,
        target: Target,
    ) -> Option<CooldownAdjust> {
        let level = self.carried_level(caster, Ab::FIENDS_GRIP).checked_sub(1)?;
        let cast = self.validate_unit_cast(caster, Ab::FIENDS_GRIP, target, None, false)?;
        self.start_fiends_grip(caster, cast.target, usize::from(level), false);
        Some(CooldownAdjust::None)
    }

    pub(super) fn reflect_fiends_grip(&mut self, caster: Entity, reflector: Entity, level: u8) {
        let target = Target::Unit(crate::game::wire_id(caster));
        let Some(cast) = self.validate_unit_cast(reflector, Ab::FIENDS_GRIP, target, None, false)
        else {
            return;
        };
        if self.try_spell_block(caster, cast.side) {
            return;
        }
        self.cancel_action(reflector);
        self.order_cast_off(reflector);
        self.set_order(reflector, UnitOrder::Stand);
        self.end_bane_grip_for_caster(caster, false);
        self.start_fiends_grip(reflector, caster, usize::from(level - 1), true);
    }

    fn start_fiends_grip(&mut self, caster: Entity, victim: Entity, level: usize, reflected: bool) {
        if !self.grimstroke.duplicating_soulbind || reflected {
            self.teardown_grips(|grip| grip.caster == caster);
        }
        if self.bane.grips.len() >= MAX_FIENDS_GRIPS {
            let oldest = self.bane.grips.remove(0);
            self.release_grip(&oldest);
        }
        let spell = &BANE_FIENDS_GRIP_V;
        let duration = self
            .lv_ticks(caster, &spell.ability_channel_time, level)
            .max(1);
        self.apply_ability_stat_mod(
            victim,
            Mk::state(Ef::BANE_FIENDS_GRIP, ModFlags::STUNNED),
            Some(caster),
            Ab::FIENDS_GRIP,
            Some(duration),
        );
        let duration = self.grip_ticks(caster, victim).unwrap_or(0);
        if duration == 0 {
            return;
        }
        let illusions = if reflected {
            Vec::new()
        } else {
            self.spawn_fiends_grip_illusions(caster, victim, level, duration)
        };
        let interval = self
            .lv_ticks(caster, &spell.fiend_grip_tick_interval, level)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let beats = i64::from(interval);
        let ticks_per_sec = i64::from(rules::TICKS_PER_SECOND);
        let damage = i64::from(self.lv_int(caster, &spell.fiend_grip_damage, level));
        let mana = i64::from(self.lv_int(caster, &spell.fiend_grip_mana_drain, level));
        let mut grip = FiendsGripEntry {
            caster,
            victim,
            reflected,
            expires: self.tick.saturating_add(duration),
            tick_interval: interval,
            next_tick_at: self.tick + u32::from(bota_core::TickPhase::Immediate.delay(interval)),
            tick_damage: (damage * beats / ticks_per_sec) as i32,
            mana_drain_milli_per_tick: (mana * 1000 * beats / ticks_per_sec) as i32,
            damage_amp_bp: self.outgoing_spell_amp_bp(Some(caster), Dk::Pure),
            caster_channeling: true,
            illusions,
        };
        self.advance_fiends_grip_beat(&mut grip);
        self.bane.grips.push(grip);
    }

    fn grip_ticks(&self, caster: Entity, victim: Entity) -> Option<u32> {
        self.modifiers
            .get(victim)?
            .active()
            .find(|held| {
                held.source == Some(caster) && held.kind.effect_id() == Ef::BANE_FIENDS_GRIP
            })?
            .ticks_left
    }

    fn spawn_fiends_grip_illusions(
        &mut self,
        caster: Entity,
        victim: Entity,
        lvl: usize,
        channel_ticks: u32,
    ) -> Vec<Entity> {
        let mut illusions = Vec::new();
        let ill_count = self
            .lv_int(caster, &BANE_FIENDS_GRIP_V.illusion_count, lvl)
            .clamp(0, MAX_FIENDS_GRIP_ILLUSIONS as i32) as usize;
        if ill_count == 0 {
            return illusions;
        }
        let extra_in = self.lv_int(
            caster,
            &BANE_FIENDS_GRIP_V.scepter_incoming_illusion_damage,
            lvl,
        );
        let taken_bp = extra_in.max(100) * 100;
        let (Some(tf), Some(vp)) = (self.transform.get(caster).copied(), self.pos(victim)) else {
            return illusions;
        };
        let fg_inf = Some(Inflictor::Ability(Ab::FIENDS_GRIP));
        for nth in 0..ill_count {
            let angle = Angle {
                brads: tf
                    .facing
                    .brads
                    .wrapping_add(if nth % 2 == 0 { 16_384 } else { 49_152 }),
            };
            let pos = clamp_to_map(point_ahead(tf.pos, angle, rules::units(120)));
            let facing = facing_towards(pos, vp);
            if let Some(ill) = self.spawn_illusion(IllusionSpec {
                owner: caster,
                template_unit: caster,
                pos,
                facing,
                dealt_bp: 0,
                taken_bp,
                item_potency: ItemPotency::ILLUSION,
                inflictor: fg_inf,
                lifetime: IllusionLifetime::OnIllusion(channel_ticks),
                bounty_override: Some((0, 0)),
                copy_hp_mana: true,
            }) {
                self.set_order(ill, UnitOrder::Stand);
                illusions.push(ill);
            }
        }
        illusions
    }

    pub(crate) fn fiends_grip_during(&mut self, caster: Entity, _target: Target) -> bool {
        self.bane.grips.iter().any(|grip| {
            grip.caster == caster
                && !grip.reflected
                && grip.caster_channeling
                && self.alive(grip.victim)
                && self.grip_ticks(caster, grip.victim).is_some()
        })
    }

    pub(crate) fn fiends_grip_ends(&mut self, caster: Entity, _target: Target) {
        self.end_bane_grip_for_caster(caster, false);
    }

    pub(super) fn holds_reflected_grip(&self, caster: Entity) -> bool {
        self.bane
            .grips
            .iter()
            .any(|grip| grip.caster == caster && grip.reflected && grip.caster_channeling)
    }

    pub(super) fn cancel_reflected_grip(&mut self, caster: Entity) {
        self.teardown_grips(|grip| grip.caster == caster && grip.reflected);
    }

    fn end_bane_grip_for_caster(&mut self, caster: Entity, reflected: bool) {
        for grip in &mut self.bane.grips {
            if grip.caster == caster && grip.reflected == reflected {
                grip.caster_channeling = false;
            }
        }
        self.teardown_grips(|grip| !grip.caster_channeling && grip.illusions.is_empty());
    }

    fn teardown_grips(&mut self, mut ends: impl FnMut(&FiendsGripEntry) -> bool) {
        let mut grips = std::mem::take(&mut self.bane.grips);
        grips.retain_mut(|grip| {
            if ends(grip) {
                self.release_grip(grip);
                false
            } else {
                true
            }
        });
        self.bane.grips = grips;
    }

    fn release_grip(&mut self, grip: &FiendsGripEntry) {
        self.remove_stat_modifiers_where(grip.victim, RemovalReason::Teardown, |held| {
            held.source == Some(grip.caster) && held.kind.effect_id() == Ef::BANE_FIENDS_GRIP
        });
        for &illusion in &grip.illusions {
            self.despawn(illusion);
        }
    }

    fn grip_interrupted(&self, unit: Entity) -> bool {
        if !self.alive(unit) || self.is_out_of_world(unit) {
            return true;
        }
        let mut ctrl = self.action_control(unit);
        ctrl.held = self.channel_held(unit);
        ctrl.silenced = self.cast_silence_blocks(unit, Ab::FIENDS_GRIP);
        ctrl.interrupts_ability_channel()
    }

    pub(crate) fn tick_bane(&mut self) {
        let mut grips = std::mem::take(&mut self.bane.grips);
        grips.retain_mut(|grip| self.tick_fiends_grip(grip));
        self.bane.grips = grips;
    }

    fn tick_fiends_grip(&mut self, grip: &mut FiendsGripEntry) -> bool {
        if self.tick >= grip.expires
            || !self.alive(grip.victim)
            || self.grip_ticks(grip.caster, grip.victim).is_none()
        {
            self.release_grip(grip);
            return false;
        }
        if self.grip_interrupted(grip.caster) {
            grip.caster_channeling = false;
        }
        grip.illusions.retain(|&illusion| {
            if self.grip_interrupted(illusion) {
                self.despawn(illusion);
                false
            } else {
                true
            }
        });
        if !grip.caster_channeling && grip.illusions.is_empty() {
            self.release_grip(grip);
            return false;
        }
        self.advance_fiends_grip_beat(grip);
        true
    }

    fn advance_fiends_grip_beat(&mut self, grip: &mut FiendsGripEntry) {
        if self.tick >= grip.next_tick_at {
            self.apply_fiends_grip_beat(grip);
            grip.next_tick_at = self.tick.saturating_add(u32::from(grip.tick_interval));
        }
    }

    fn apply_fiends_grip_beat(&mut self, g: &FiendsGripEntry) {
        let mut hit = Hit::spell(
            Some(g.caster),
            Some(Inflictor::Ability(Ab::FIENDS_GRIP)),
            g.victim,
            g.tick_damage,
            Dk::Pure,
            g.damage_amp_bp,
        );
        hit.pierces_immunity = true;
        self.hits.push_back(hit);
        if g.mana_drain_milli_per_tick > 0
            && let Some(max_mp) = self.stats.get(g.victim).map(|s| s.max_mana)
        {
            let drain_raw =
                (i64::from(max_mp.raw) * i64::from(g.mana_drain_milli_per_tick) / 100_000) as i32;
            let drain = Fixed {
                raw: drain_raw.max(0),
            };
            let taken = self.drain_mana(g.victim, drain);
            self.restore_mana_from_ability(g.caster, g.caster, Ab::FIENDS_GRIP, taken);
        }
    }

    pub(crate) fn react_to_nightmare_hits(&mut self, felt: &[Landed]) {
        for blow in felt {
            if blow.fatal || blow.removal || (!blow.attack && blow.amount <= 0) {
                continue;
            }
            let Some(held) = self.nightmare_on(blow.target).copied() else {
                continue;
            };
            if blow.source == held.source
                || (self.drafted_kits.enabled
                    && blow.attack
                    && blow.source.is_some_and(|attacker| {
                        self.hero_innate(attacker) == Some(Ab::ICHOR_OF_NYCTASHA)
                            || self.carried_level(attacker, Ab::NIGHTMARE) > 0
                    }))
            {
                continue;
            }
            let mut transferred = self.modifiers.input_from(held);
            self.remove_nightmare(blow.target);
            if blow.attack
                && let (Some(caster), Some(attacker)) = (held.source, blow.source)
                && self.nightmare_can_transfer_to(attacker)
            {
                self.remove_nightmare(attacker);
                let base_ticks = self
                    .learned_rank(caster, Ab::NIGHTMARE)
                    .map(|lvl| {
                        self.lv_ticks(caster, &BANE_NIGHTMARE_V.ability_duration, lvl)
                            .max(1)
                    })
                    .or(held.ticks_total);
                transferred.modifier.ticks_left = base_ticks;
                transferred.modifier.ticks_total = base_ticks;
                transferred.modifier = transferred
                    .modifier
                    .with_allegiance(self.spell_target_allegiance(caster, attacker));
                self.put_stat_modifier(attacker, transferred);
            }
        }
    }

    fn nightmare_can_transfer_to(&self, attacker: Entity) -> bool {
        self.alive(attacker)
            && self.kind.get(attacker).is_some_and(|&kind| {
                use bota_proto::UnitKind;
                !matches!(kind, UnitKind::Tower | UnitKind::Ward | UnitKind::Courier)
                    && bota_core::heroes::bane::NIGHTMARE
                        .targets
                        .takes(kind, false)
            })
            && self.stats.get(attacker).is_some_and(|stats| {
                !stats.spell_immune && !stats.invulnerable && !stats.out_of_world
            })
            && !self.blocks_instant_effect(attacker, false)
    }

    pub(crate) fn on_damage_bane(&mut self, felt: &[Landed]) {
        let primaries = std::mem::take(&mut self.bane.brain_sap_primaries);
        for blow in felt {
            if blow.amount > 0
                && blow.inflictor == Some(Inflictor::Ability(Ab::BRAIN_SAP))
                && let Some(caster) = blow.source.filter(|&c| self.alive(c))
            {
                let heal_pct = if primaries.contains(&(caster, blow.target)) {
                    100
                } else {
                    self.lv_int(caster, &BANE_BRAIN_SAP_V.shard_secondary_target_heal_pct, 0)
                };
                let amount = blow.health_lost.scale_pct(heal_pct);
                self.heal_from_ability(caster, caster, Ab::BRAIN_SAP, amount);
            }
        }
    }

    pub(crate) fn teardown_bane(&mut self, entity: Entity, full: bool) {
        self.remove_nightmare(entity);
        self.teardown_grips(|grip| grip.caster == entity || grip.victim == entity);
        for grip in &mut self.bane.grips {
            grip.illusions.retain(|&illusion| illusion != entity);
        }
        self.teardown_grips(|grip| !grip.caster_channeling && grip.illusions.is_empty());
        if full {
            self.bane
                .brain_sap_primaries
                .retain(|&(caster, target)| caster != entity && target != entity);
        }
    }
}
