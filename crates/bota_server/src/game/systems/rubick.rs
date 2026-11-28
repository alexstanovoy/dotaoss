//! Rubick (`npc_dota_hero_rubick`): Telekinesis with Telekinesis Land and Land Self, Fade Bolt and
//! Arcane Supremacy. Spell Steal lives in `rubick_steal.rs`, the innate Curiosity in
//! `rubick_curiosity.rs`.

use bota_core::heroes::rubick::data::{
    RUBICK_ARCANE_SUPREMACY_V, RUBICK_FADE_BOLT_V, RUBICK_TELEKINESIS_V,
};
use bota_core::{Dispel, ModFlags, ModifierKind, StatDelta, UnitTargets, move_towards, rules};
use bota_proto::{AbilityId as Ab, DamageKind, EffectId as Ef, Target};

use crate::engine::Entity;
use crate::game::area::{AreaQuery, Pierce, Prefer};
use crate::game::carriers::Carrier;
use crate::game::{
    FadeBoltChain, MAX_FADE_BOLT_HITS, MAX_FADE_BOLTS, MAX_TELEKINESIS_LIFTS, RemovalReason,
    TelekinesisLift, World,
};

const fn telekinesis_stun(effect: Ef) -> ModifierKind {
    ModifierKind::StatMod {
        effect,
        dispel: Dispel::Strong,
        delta: StatDelta::ZERO,
        flags: ModFlags::STUNNED,
        stackable: false,
    }
}

/// An enemy aloft is stunned; a thrown ally or caster only stays put and cannot attack, so it
/// may still pick its landing.
const fn held_aloft(friendly: bool) -> ModifierKind {
    if friendly {
        ModifierKind::StatMod {
            effect: Ef::TELEKINESIS,
            dispel: Dispel::Strong,
            delta: StatDelta::ZERO,
            flags: ModFlags::ROOTED.and(ModFlags::DISARMED),
            stackable: false,
        }
    } else {
        telekinesis_stun(Ef::TELEKINESIS)
    }
}

impl World {
    /// Q — Telekinesis: holds the target aloft, then drops it where Telekinesis Land aimed. With
    /// Aghanim's Shard it also throws the caster or an ally, after `shard_teammate_throw_delay`.
    pub(crate) fn cast_telekinesis(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some((on, friendly)) = self.telekinesis_target(caster, target) else {
            return false;
        };
        let (Some(&side), Some(origin)) = (self.team.get(caster), self.pos(on)) else {
            return false;
        };
        let data = &RUBICK_TELEKINESIS_V;
        let lift = if friendly {
            &data.shard_teammate_throw_delay
        } else {
            &data.lift_duration
        };
        let lift_ticks = self.lv_ticks(caster, lift, level).max(1);
        self.rubick.lifts.retain(|lift| lift.target != on);
        if self.rubick.lifts.len() >= MAX_TELEKINESIS_LIFTS {
            return false;
        }
        self.rubick.lifts.push(TelekinesisLift {
            caster,
            target: on,
            side,
            origin,
            land: origin,
            lands_at: self.tick + lift_ticks,
            max_land: self.lv_int(caster, &data.max_land_distance, level),
            radius: self.lv_aoe(caster, &data.radius, level),
            stun_ticks: self.lv_ticks(caster, &data.stun_duration, level),
            landing_damage: self.lv_int(caster, &data.landing_damage, level),
            damage_amp_bp: self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical),
            friendly,
        });
        // One tick past the landing, so the landing itself takes the lift off.
        let aloft = Some(lift_ticks + 1);
        let held = held_aloft(friendly);
        self.apply_ability_stat_mod(on, held, Some(caster), Ab::TELEKINESIS, aloft);
        true
    }

    /// The unit a Telekinesis cast lifts, and whether it is the caster or an ally.
    fn telekinesis_target(&mut self, caster: Entity, target: Target) -> Option<(Entity, bool)> {
        let on = self.unit_aimed_at(target)?;
        if self.shard_throws_ally(caster, Ab::TELEKINESIS, on) {
            return Some((on, true));
        }
        let uc = self.validate_unit_cast(caster, Ab::TELEKINESIS, target, None, false)?;
        let blocked = self.item_wave_c.reflecting
            && !self.resolve_unit_spell_target(caster, uc.target, Ab::TELEKINESIS, true);
        (!blocked).then_some((uc.target, false))
    }

    /// Aghanim's Shard Telekinesis on the caster or a living allied hero or unit.
    pub(crate) fn shard_throws_ally(&self, caster: Entity, ability: Ab, on: Entity) -> bool {
        ability == Ab::TELEKINESIS
            && self.has_shard(caster)
            && self.alive(on)
            && self.team.get(on).is_some()
            && self.team.get(on) == self.team.get(caster)
            && self.kind.get(on).is_some_and(|&kind| {
                let def = bota_core::kind_def(kind);
                !def.structure && def.selectable
            })
    }

    /// Telekinesis Land: moves the landing of the caster's lift of another unit, at most
    /// `max_land_distance` from where it was lifted.
    pub(crate) fn cast_telekinesis_land(&mut self, caster: Entity, target: Target) -> bool {
        self.aim_telekinesis_landing(caster, target, false)
    }

    /// Telekinesis Land Self: the same for a caster that threw itself.
    pub(crate) fn cast_telekinesis_land_self(&mut self, caster: Entity, target: Target) -> bool {
        self.aim_telekinesis_landing(caster, target, true)
    }

    fn aim_telekinesis_landing(&mut self, caster: Entity, target: Target, own: bool) -> bool {
        let Target::Pos(aim) = target else {
            return false;
        };
        let Some(lift) = self
            .rubick
            .lifts
            .iter_mut()
            .rev()
            .find(|lift| lift.caster == caster && (lift.target == caster) == own)
        else {
            return false;
        };
        lift.land = move_towards(lift.origin, aim, rules::units(lift.max_land));
        true
    }

    /// Whether `caster` holds a unit aloft: itself when `own`, another unit otherwise.
    pub(crate) fn rubick_lifts(&self, caster: Entity, own: bool) -> bool {
        self.rubick
            .lifts
            .iter()
            .any(|lift| lift.caster == caster && (lift.target == caster) == own)
    }

    fn tick_telekinesis(&mut self) {
        let mut lifts = std::mem::take(&mut self.rubick.lifts);
        lifts.retain(|lift| {
            // A dispel that takes the lift off ends the throw where the unit hangs.
            if !self.alive(lift.target) || !self.has_effect(lift.target, Ef::TELEKINESIS) {
                return false;
            }
            if lift.lands_at > self.tick {
                return true;
            }
            self.land_telekinesis(*lift);
            false
        });
        lifts.append(&mut self.rubick.lifts);
        self.rubick.lifts = lifts;
    }

    fn land_telekinesis(&mut self, lift: TelekinesisLift) {
        self.remove_modifiers_where(lift.target, RemovalReason::Expired, |held| {
            held.kind.effect_id() == Ef::TELEKINESIS
        });
        let at = self.resolve_landing_for(lift.target, lift.land).at;
        if let Some(transform) = self.transform.get_mut(lift.target) {
            transform.pos = at;
        }
        self.ensure_stats(lift.target);
        let query = AreaQuery::enemies(lift.side, at, rules::units(lift.radius), Pierce::NoBkb);
        let mut struck = self.area_scratch.take();
        self.for_each_in_area(query, |unit| struck.push(unit));
        // The thrown unit is not caught in its own impact (7.42a tooltip note).
        struck.retain(|&unit| unit != lift.target);
        for unit in struck {
            self.stun_telekinesis_impact(lift, unit);
        }
    }

    fn stun_telekinesis_impact(&mut self, lift: TelekinesisLift, unit: Entity) {
        if !self.valid_spell_hit_enemy(lift.side, unit, false) {
            return;
        }
        if lift.landing_damage > 0 {
            let amp = lift.damage_amp_bp;
            let damage = lift.landing_damage;
            self.push_spell_hit(
                Some(lift.caster),
                Ab::TELEKINESIS,
                unit,
                damage,
                DamageKind::Magical,
                amp,
            );
        }
        let stun = telekinesis_stun(Ef::TELEKINESIS_STUN);
        let ticks = Some(lift.stun_ticks);
        self.apply_ability_stat_mod(unit, stun, Some(lift.caster), Ab::TELEKINESIS, ticks);
    }

    /// W — Fade Bolt: strikes the target, then jumps between nearby enemies, each once.
    pub(crate) fn cast_fade_bolt(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, Ab::FADE_BOLT, target, None, false) else {
            return false;
        };
        if self.item_wave_c.reflecting
            && !self.resolve_unit_spell_target(caster, uc.target, Ab::FADE_BOLT, true)
        {
            return true;
        }
        let data = &RUBICK_FADE_BOLT_V;
        let jump_ticks = self.lv_ticks(caster, &data.jump_delay, level).max(1);
        let mut chain = FadeBoltChain {
            caster,
            side: uc.side,
            last: uc.target,
            at: uc.to,
            hit: Vec::new(),
            next_at: self.tick + jump_ticks,
            jump_ticks,
            damage: self.lv_int(caster, &data.damage, level),
            jump_cut_pct: self.lv_int(caster, &data.jump_damage_reduction_pct, level),
            radius: self.lv_aoe(caster, &data.radius, level),
            damage_amp_bp: self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical),
            reduction_pct: self.lv_int(caster, &data.damage_reduction, level) as i16,
            debuff_ticks: self.lv_ticks(caster, &data.duration, level),
        };
        self.strike_fade_bolt(&mut chain, uc.target);
        if self.rubick.fade_bolts.len() >= MAX_FADE_BOLTS {
            self.rubick.fade_bolts.remove(0);
        }
        self.rubick.fade_bolts.push(chain);
        true
    }

    fn strike_fade_bolt(&mut self, chain: &mut FadeBoltChain, victim: Entity) {
        chain.hit.push(victim);
        chain.last = victim;
        chain.at = self.pos(victim).unwrap_or(chain.at);
        let (caster, amp) = (chain.caster, chain.damage_amp_bp);
        self.push_spell_hit(
            Some(caster),
            Ab::FADE_BOLT,
            victim,
            chain.damage,
            DamageKind::Magical,
            amp,
        );
        let weakened = ModifierKind::StatMod {
            effect: Ef::FADE_BOLT_DEBUFF,
            dispel: Dispel::Basic,
            delta: StatDelta {
                outgoing_damage_pct: -chain.reduction_pct,
                spell_amp_pct: -chain.reduction_pct,
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
            stackable: false,
        };
        let ticks = Some(chain.debuff_ticks);
        self.apply_ability_stat_mod(victim, weakened, Some(caster), Ab::FADE_BOLT, ticks);
        chain.damage = chain.damage * (100 - chain.jump_cut_pct) / 100;
    }

    fn tick_fade_bolts(&mut self) {
        let mut chains = std::mem::take(&mut self.rubick.fade_bolts);
        chains.retain_mut(|chain| {
            if chain.next_at > self.tick {
                return true;
            }
            let Some(next) = self.next_fade_bolt_victim(chain) else {
                return false;
            };
            self.strike_fade_bolt(chain, next);
            chain.next_at = self.tick + chain.jump_ticks;
            chain.hit.len() < MAX_FADE_BOLT_HITS
        });
        chains.append(&mut self.rubick.fade_bolts);
        self.rubick.fade_bolts = chains;
    }

    fn next_fade_bolt_victim(&self, chain: &FadeBoltChain) -> Option<Entity> {
        let query = AreaQuery {
            kinds: UnitTargets::HERO.and(UnitTargets::CREEP),
            ..AreaQuery::enemies(
                chain.side,
                chain.at,
                rules::units(chain.radius),
                Pierce::NoBkb,
            )
        };
        self.acquire_where(chain.caster, query, Prefer::Nearest, |unit| {
            !chain.hit.contains(&unit) && self.valid_spell_hit_enemy(chain.side, unit, false)
        })
    }

    /// Keeps every Arcane Supremacy holder's modifier at its learned level: none while broken.
    fn sync_arcane_supremacy(&mut self) {
        let holders = self.rubick_passive_holders(Ab::ARCANE_SUPREMACY, Ef::ARCANE_SUPREMACY);
        for &unit in &holders {
            let level = self.carried_level(unit, Ab::ARCANE_SUPREMACY);
            let delta = (level > 0 && self.alive(unit) && !self.broken(unit)).then(|| {
                let at = usize::from(level - 1);
                let data = &RUBICK_ARCANE_SUPREMACY_V;
                StatDelta {
                    cast_range: self.lv_int(unit, &data.cast_range, at) as i16,
                    spell_amp_pct: self.lv_int(unit, &data.spell_amp, at) as i16,
                    ..StatDelta::ZERO
                }
            });
            self.keep_rubick_passive(unit, Ab::ARCANE_SUPREMACY, Ef::ARCANE_SUPREMACY, delta);
        }
        self.entity_scratch.recycle(holders);
    }

    /// Units holding a passive and units still wearing its modifier (an unlearned or removed
    /// passive must take its modifier off).
    pub(super) fn rubick_passive_holders(&mut self, ability: Ab, effect: Ef) -> Vec<Entity> {
        let mut holders = self.snapshot_carrier(Carrier::Ability(ability), false);
        let wearers = self.snapshot_carrier(Carrier::Effect(effect), false);
        holders.extend_from_slice(&wearers);
        self.entity_scratch.recycle(wearers);
        holders.sort_unstable();
        holders.dedup();
        holders
    }

    fn keep_rubick_passive(
        &mut self,
        unit: Entity,
        ability: Ab,
        effect: Ef,
        delta: Option<StatDelta>,
    ) {
        let kind = delta.map(|delta| ModifierKind::StatMod {
            effect,
            dispel: Dispel::No,
            delta,
            flags: ModFlags::NONE,
            stackable: false,
        });
        let held = self.modifiers.get(unit).and_then(|on_it| {
            on_it
                .active()
                .find(|held| held.kind.effect_id() == effect)
                .map(|held| held.kind)
        });
        if held == kind {
            return;
        }
        self.remove_modifiers_where(unit, RemovalReason::Teardown, |held| {
            held.kind.effect_id() == effect
        });
        if let Some(kind) = kind {
            self.apply_ability_mod(unit, kind, Some(unit), ability, None);
        }
        self.ensure_stats(unit);
    }

    /// Per-tick pass for Rubick's lifts, bolts, Spell Steal flights, layouts and passives.
    /// Drops everything Rubick's kit holds of a unit that is reset or leaves the match: its
    /// permanent Curiosity from kills, its charges and the charges watching it, its last
    /// stealable spell, its stolen cooldowns, its steals in flight, its lifts and its bolts.
    pub(crate) fn teardown_rubick(&mut self, unit: Entity) {
        let state = &mut self.rubick;
        state.kills.retain(|kills| kills.holder != unit);
        state
            .curiosity
            .retain(|charge| charge.holder != unit && charge.from != unit);
        state.sources.retain(|source| source.caster != unit);
        state.history.retain(|held| held.thief != unit);
        state
            .flights
            .retain(|flight| flight.thief != unit && flight.donor != unit);
        state
            .lifts
            .retain(|lift| lift.caster != unit && lift.target != unit);
        state.fade_bolts.retain(|chain| chain.caster != unit);
    }

    pub(crate) fn tick_rubick(&mut self) {
        self.forget_vanished_rubick_units();
        self.tick_telekinesis();
        self.tick_fade_bolts();
        self.tick_spell_steal();
        self.sync_arcane_supremacy();
        self.sync_curiosity();
    }

    /// Lifts, bolts, Curiosity charges and kill stacks whose units left the world end with them.
    fn forget_vanished_rubick_units(&mut self) {
        let world = &self.entities;
        let state = &mut self.rubick;
        state.kills.retain(|kills| world.contains(kills.holder));
        state
            .lifts
            .retain(|lift| world.contains(lift.caster) && world.contains(lift.target));
        state
            .fade_bolts
            .retain(|chain| world.contains(chain.caster));
        state
            .curiosity
            .retain(|charge| world.contains(charge.holder) && world.contains(charge.from));
    }
}
