//! Bane (`npc_dota_hero_bane`): Enfeeble, Brain Sap, Nightmare / Nightmare End,
//! Fiend's Grip, and Ichor of Nyctasha (innate).

use bota_core::heroes::bane::data::{
    BANE_BRAIN_SAP, BANE_ENFEEBLE, BANE_FIENDS_GRIP, BANE_ICHOR_OF_NYCTASHA, BANE_NIGHTMARE,
};
use bota_core::{
    Dispel as CoreDispel, ItemPotency, ModFlags, ModifierKind as Mk, StatDelta, clamp_to_map,
    facing_towards, point_ahead, rules,
};
use bota_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target,
};

use crate::engine::{Entity, Fnv, StateHash};
use crate::game::{CooldownAdjust, Hit, Landed, Modifier, RemovalReason, UnitOrder, World};

use super::illusion::{IllusionLifetime, IllusionSpec};

pub(crate) const MAX_NIGHTMARES: usize = 16;
pub(crate) const MAX_FIENDS_GRIPS: usize = 16;
pub(crate) const MAX_FIENDS_GRIP_ILLUSIONS: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct NightmareEntry {
    pub caster: Entity,
    pub victim: Entity,
    pub direction: Option<Angle>,
    pub speed: Fixed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FiendsGripEntry {
    pub caster: Entity,
    pub victim: Entity,
    pub expires: u32,
    pub reflected: bool,
    pub tick_interval: u16,
    pub next_tick_in: u16,
    pub tick_damage: i32,
    pub mana_drain_milli_per_tick: i32,
    pub damage_amp_bp: i32,
    pub caster_channeling: bool,
    pub illusions: Vec<Entity>,
}

/// Active Bane runtime state (Nightmares, Fiend's Grip channels + Scepter illusions,
/// and transient Brain Sap primary-target tracking).
/// Empty by default, contributing zero bytes to `StateHash` when unused.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BaneState {
    pub(crate) nightmares: Vec<NightmareEntry>,
    pub(crate) grips: Vec<FiendsGripEntry>,
    pub(crate) brain_sap_primaries: Vec<(Entity, Entity)>,
}

crate::engine::state_hash!(NightmareEntry {
    caster,
    victim,
    direction,
    speed
});
crate::engine::state_hash!(FiendsGripEntry {
    caster,
    victim,
    expires,
    reflected,
    tick_interval,
    next_tick_in,
    tick_damage,
    mana_drain_milli_per_tick,
    damage_amp_bp,
    caster_channeling,
    illusions
});

impl StateHash for BaneState {
    fn state_hash(&self, h: &mut Fnv) {
        if self.nightmares.is_empty()
            && self.grips.is_empty()
            && self.brain_sap_primaries.is_empty()
        {
            return;
        }
        h.u8(0x75);
        self.nightmares.state_hash(h);
        self.grips.state_hash(h);
        self.brain_sap_primaries.state_hash(h);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for BaneState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            nightmares: vec![NightmareEntry::high()],
            grips: vec![FiendsGripEntry::high()],
            brain_sap_primaries: vec![(Entity::low(), Entity::high())],
        }
    }
}

impl World {
    pub(crate) fn award_terrors(&mut self, victim: Entity, killer: Option<Entity>) {
        if !self.is_real_hero(victim) {
            return;
        }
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
                let cap = self.ab_int(source, &BANE_ICHOR_OF_NYCTASHA, "max_terrors", 0);
                self.add_modifier_stacks(
                    victim,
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
        let per_stack = BANE_ICHOR_OF_NYCTASHA
            .value("status_resistance")
            .first()
            .int();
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
        let base = BANE_ENFEEBLE.value("cast_reduction").first().int();
        match source {
            Some(src) if self.entities.contains(src) => {
                self.ab_int(src, &BANE_ENFEEBLE, "cast_reduction", 0)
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
            .ab_int(caster, &BANE_ENFEEBLE, "damage_reduction", lvl)
            .clamp(0, 100) as i16;
        let tick_dmg = self.ab_int(caster, &BANE_ENFEEBLE, "enfeeble_tick_damage", lvl);
        let interval = self
            .ab_ticks(caster, &BANE_ENFEEBLE, "damage_tick_rate", lvl)
            .max(1)
            .min(u32::from(u16::MAX)) as u16;
        let duration = self
            .ab_ticks(caster, &BANE_ENFEEBLE, "duration", lvl)
            .max(1);
        self.apply_ability_mod(
            victim,
            Mk::Periodic {
                effect: Ef::BANE_ENFEEBLE,
                dispel: CoreDispel::Basic,
                interval_ticks: interval,
                amount: tick_dmg,
                kind: Dk::Pure,
                is_heal: false,
                lethal: true,
                since: self.tick,
                delta: StatDelta {
                    damage_pct: -dmg_red,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
            },
            Some(caster),
            Ab::ENFEEBLE,
            Some(duration),
        );
        self.refresh_stats_of(victim);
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
        let dmg = self.ab_int(caster, &BANE_BRAIN_SAP, "brain_sap_damage", lvl);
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

        let shard_radius = self.ab_int(caster, &BANE_BRAIN_SAP, "shard_radius", lvl);
        if shard_radius > 0
            && let Some(pos) = self.pos(primary)
        {
            for enemy in self.enemies_in_radius(caster, pos, shard_radius, true) {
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
        let direction = self.nightmare_direction(caster, cast.from, cast.to);
        self.begin_nightmare(caster, cast.target, lvl, direction);
        true
    }

    pub(super) fn reflect_nightmare(&mut self, caster: Entity, reflector: Entity, level: u8) {
        let Some((from, to)) = self.pos(caster).zip(self.pos(reflector)) else {
            return;
        };
        let target = Target::Unit(crate::game::wire_id(caster));
        let Some(cast) = self.validate_unit_cast(reflector, Ab::NIGHTMARE, target, None, false)
        else {
            return;
        };
        if self.try_spell_block(caster, cast.side) {
            return;
        }
        let direction = self
            .nightmare_direction(caster, from, to)
            .map(|angle| Angle {
                brads: angle.brads.wrapping_add(32_768),
            });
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
        self.end_nightmares(|n| n.caster == caster);
        let spell = &BANE_NIGHTMARE;
        let invuln = self
            .ab_ticks(caster, spell, "nightmare_invuln_time", lvl)
            .max(1);
        let sleep = self.ab_ticks(caster, spell, "AbilityDuration", lvl).max(1);
        let speed = self.ab_int(caster, spell, "walk_speed", lvl);
        let entry = NightmareEntry {
            caster,
            victim,
            direction,
            speed: Fixed::from_ratio(speed, rules::TICKS_PER_SECOND as i32),
        };
        self.put_nightmare(entry, Some(invuln), sleep, true);
    }

    fn put_nightmare(
        &mut self,
        entry: NightmareEntry,
        invuln: Option<u32>,
        sleep: u32,
        resist: bool,
    ) {
        self.end_nightmares(|n| n.victim == entry.victim);
        if self.bane.nightmares.len() >= MAX_NIGHTMARES {
            let oldest = self.bane.nightmares.remove(0);
            self.clear_nightmare(oldest);
        }
        let ally = self.team.get(entry.caster) == self.team.get(entry.victim);
        for (effect, flags, ticks) in [
            (Ef::BANE_NIGHTMARE_INVULN, ModFlags::INVULNERABLE, invuln),
            (Ef::BANE_NIGHTMARE, ModFlags::STUNNED, Some(sleep)),
        ] {
            let Some(ticks) = ticks else { continue };
            let modifier = Modifier::new(
                Mk::StatMod {
                    effect,
                    dispel: CoreDispel::Basic,
                    stackable: false,
                    delta: StatDelta::ZERO,
                    flags,
                },
                Some(entry.caster),
                Some(Inflictor::Ability(Ab::NIGHTMARE)),
                Some(ticks),
            );
            if resist && !ally {
                self.put_modifier(entry.victim, modifier);
            } else {
                self.store_modifier(entry.victim, modifier);
            }
        }
        self.refresh_stats_of(entry.victim);
        self.bane.nightmares.push(entry);
    }

    pub(crate) fn has_live_nightmare(&self, caster: Entity) -> bool {
        self.bane
            .nightmares
            .iter()
            .any(|entry| entry.caster == caster || entry.victim == caster)
    }

    pub(crate) fn cast_nightmare_end(&mut self, caster: Entity) -> bool {
        self.end_nightmares(|n| n.caster == caster || n.victim == caster)
    }

    fn end_nightmares(&mut self, mut ends: impl FnMut(&NightmareEntry) -> bool) -> bool {
        let mut ended = false;
        let mut entries = std::mem::take(&mut self.bane.nightmares);
        entries.retain(|&entry| {
            if ends(&entry) {
                self.clear_nightmare(entry);
                ended = true;
                false
            } else {
                true
            }
        });
        self.bane.nightmares = entries;
        ended
    }

    fn clear_nightmare(&mut self, entry: NightmareEntry) {
        self.remove_modifiers_where(entry.victim, RemovalReason::Teardown, |held| {
            held.source == Some(entry.caster)
                && matches!(
                    held.kind.effect_id(),
                    Ef::BANE_NIGHTMARE | Ef::BANE_NIGHTMARE_INVULN
                )
        });
        self.refresh_stats_of(entry.victim);
    }

    fn tick_nightmares(&mut self) {
        let mut entries = std::mem::take(&mut self.bane.nightmares);
        entries.retain(|&nightmare| {
            if !self.alive(nightmare.victim) || self.nightmare_ticks(nightmare).is_none() {
                self.clear_nightmare(nightmare);
                return false;
            }
            if let Some(direction) = nightmare.direction
                && !self.is_debuff_immune(nightmare.victim)
                && !self.rooted(nightmare.victim)
                && let Some(pos) = self.pos(nightmare.victim)
            {
                let dest = clamp_to_map(point_ahead(pos, direction, nightmare.speed));
                let clear = self.landing_clear(nightmare.victim, dest);
                if let Some(transform) = self.transform.get_mut(nightmare.victim) {
                    transform.facing = direction;
                    if clear {
                        transform.pos = dest;
                    }
                }
            }
            true
        });
        self.bane.nightmares = entries;
    }

    fn nightmare_ticks(&self, entry: NightmareEntry) -> Option<u32> {
        self.modifiers
            .get(entry.victim)?
            .active()
            .find(|held| {
                held.source == Some(entry.caster) && held.kind.effect_id() == Ef::BANE_NIGHTMARE
            })?
            .ticks_left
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
        let spell = &BANE_FIENDS_GRIP;
        let duration = self
            .ab_ticks(caster, spell, "AbilityChannelTime", level)
            .max(1);
        self.apply_ability_mod(
            victim,
            Mk::StatMod {
                effect: Ef::BANE_FIENDS_GRIP,
                dispel: CoreDispel::Strong,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::STUNNED,
            },
            Some(caster),
            Ab::FIENDS_GRIP,
            Some(duration),
        );
        self.refresh_stats_of(victim);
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
            .ab_ticks(caster, spell, "fiend_grip_tick_interval", level)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let beats = i64::from(interval);
        let ticks_per_sec = i64::from(rules::TICKS_PER_SECOND);
        let damage = i64::from(self.ab_int(caster, spell, "fiend_grip_damage", level));
        let mana = i64::from(self.ab_int(caster, spell, "fiend_grip_mana_drain", level));
        self.bane.grips.push(FiendsGripEntry {
            caster,
            victim,
            reflected,
            expires: self.tick.saturating_add(duration),
            tick_interval: interval,
            next_tick_in: interval,
            tick_damage: (damage * beats / ticks_per_sec) as i32,
            mana_drain_milli_per_tick: (mana * 1000 * beats / ticks_per_sec) as i32,
            damage_amp_bp: self.outgoing_spell_amp_bp(Some(caster), Dk::Pure),
            caster_channeling: true,
            illusions,
        });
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
            .ab_int(caster, &BANE_FIENDS_GRIP, "illusion_count", lvl)
            .clamp(0, MAX_FIENDS_GRIP_ILLUSIONS as i32) as usize;
        if ill_count == 0 {
            return illusions;
        }
        let extra_in = self.ab_int(
            caster,
            &BANE_FIENDS_GRIP,
            "scepter_incoming_illusion_damage",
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
        self.remove_modifiers_where(grip.victim, RemovalReason::Teardown, |held| {
            held.source == Some(grip.caster) && held.kind.effect_id() == Ef::BANE_FIENDS_GRIP
        });
        self.refresh_stats_of(grip.victim);
        for &illusion in &grip.illusions {
            self.despawn(illusion);
        }
    }

    fn grip_interrupted(&self, unit: Entity) -> bool {
        !self.alive(unit)
            || self.is_out_of_world(unit)
            || self.held(unit)
            || self.feared(unit)
            || self.taunted(unit)
            || self.hexed(unit)
    }

    pub(crate) fn tick_bane(&mut self) {
        self.tick_nightmares();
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
        grip.next_tick_in -= 1;
        if grip.next_tick_in == 0 {
            self.apply_fiends_grip_beat(grip);
            grip.next_tick_in = grip.tick_interval;
        }
        true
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
            if drain > Fixed::ZERO
                && let Some(v_mana) = self.mana.get_mut(g.victim)
            {
                let taken = v_mana.mana.min(drain);
                v_mana.mana -= taken;
                if taken > Fixed::ZERO
                    && self.alive(g.caster)
                    && let Some(c_max) = self.stats.get(g.caster).map(|s| s.max_mana)
                    && let Some(c_mana) = self.mana.get_mut(g.caster)
                {
                    c_mana.mana = (c_mana.mana + taken).min(c_max);
                }
            }
        }
    }

    pub(crate) fn react_to_nightmare_hits(&mut self, felt: &[Landed]) {
        for blow in felt {
            if blow.fatal || blow.removal || (!blow.attack && blow.amount <= 0) {
                continue;
            }
            let Some(index) = self
                .bane
                .nightmares
                .iter()
                .position(|n| n.victim == blow.target)
            else {
                continue;
            };
            let entry = self.bane.nightmares[index];
            if blow.source == Some(entry.caster) {
                continue;
            }
            let Some(remaining) = self.nightmare_ticks(entry) else {
                continue;
            };
            self.bane.nightmares.remove(index);
            self.clear_nightmare(entry);
            if blow.attack
                && let Some(attacker) = blow.source
                && self.nightmare_can_transfer_to(attacker)
            {
                self.put_nightmare(
                    NightmareEntry {
                        victim: attacker,
                        ..entry
                    },
                    None,
                    remaining,
                    false,
                );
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
            && !self.is_debuff_immune(attacker)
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
                    self.ab_int(
                        caster,
                        &BANE_BRAIN_SAP,
                        "shard_secondary_target_heal_pct",
                        0,
                    )
                };
                let amount = (i64::from(blow.amount) * i64::from(heal_pct) / 100) as i32;
                let healed = super::restoration::heal(
                    caster,
                    Fixed::from_int(amount),
                    None,
                    &self.stats,
                    &mut self.health,
                    &mut self.modifiers,
                );
                if healed > Fixed::ZERO {
                    self.tell_healed(
                        (caster, Inflictor::Ability(Ab::BRAIN_SAP)),
                        caster,
                        healed.to_int(),
                        0,
                    );
                }
            }
        }
    }

    pub(crate) fn teardown_bane(&mut self, entity: Entity, full: bool) {
        self.end_nightmares(|nightmare| nightmare.caster == entity || nightmare.victim == entity);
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
