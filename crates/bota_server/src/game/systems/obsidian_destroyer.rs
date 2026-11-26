//! Outworld Destroyer (`npc_dota_hero_obsidian_destroyer`) — Arcane Orb, Astral Imprisonment,
//! Objurgation (active + passive max mana + Scepter auto-barrier), Essence Flux (innate),
//! and Sanity's Eclipse.

use bota_core::heroes::obsidian_destroyer::data::{
    OBSIDIAN_DESTROYER_ARCANE_ORB, OBSIDIAN_DESTROYER_ASTRAL_IMPRISONMENT,
    OBSIDIAN_DESTROYER_EQUILIBRIUM, OBSIDIAN_DESTROYER_OBJURGATION,
    OBSIDIAN_DESTROYER_SANITY_ECLIPSE,
};
use bota_core::{BarrierKind, Dispel, ModFlags, ModifierKind, StatDelta, kind_def, rules};
use bota_proto::{AbilityId, DamageKind, EffectId, Fixed, Inflictor, Target, UnitKind};

use crate::engine::{Entity, Fnv, StateHash, state_hash};
use crate::game::{Hit, HitEffect, Modifier, Purpose, RemovalReason, World, wire_id};

pub const MAX_OD_SCEPTER_CDS: usize = 32;
pub const MAX_ASTRAL_STEALS: usize = 64;
pub const MAX_ASTRAL_PRISONS: usize = 32;

/// Active max-mana capacity steal from Astral Imprisonment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AstralManaSteal {
    pub caster: Entity,
    pub victim: Entity,
    pub amount: i32,
    pub expires_tick: u32,
}

state_hash!(AstralManaSteal {
    caster,
    victim,
    amount,
    expires_tick
});

/// Snapshot of an active Astral Imprisonment banishment so expiry deals exact damage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AstralPrison {
    pub victim: Entity,
    pub caster: Entity,
    pub damage: i32,
    pub damage_radius: i32,
    pub is_enemy: bool,
}

state_hash!(AstralPrison {
    victim,
    caster,
    damage,
    damage_radius,
    is_enemy
});

/// Match-scoped Outworld Destroyer runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ObsidianDestroyerState {
    /// `(unit, ready_tick)` for Objurgation Scepter automatic barrier cooldown.
    pub scepter_cd: Vec<(Entity, u32)>,
    /// Active Astral Imprisonment max-mana steals.
    pub mana_steals: Vec<AstralManaSteal>,
    /// Active Astral Imprisonment banishment snapshots.
    pub prisons: Vec<AstralPrison>,
}

impl StateHash for ObsidianDestroyerState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if self.scepter_cd.is_empty() && self.mana_steals.is_empty() && self.prisons.is_empty() {
            return;
        }
        fnv.u8(0x66);
        self.scepter_cd.state_hash(fnv);
        self.mana_steals.state_hash(fnv);
        self.prisons.state_hash(fnv);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for ObsidianDestroyerState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            scepter_cd: vec![(crate::engine::Specimen::high(), 120)],
            mana_steals: vec![AstralManaSteal {
                caster: crate::engine::Specimen::low(),
                victim: crate::engine::Specimen::high(),
                amount: 100,
                expires_tick: 900,
            }],
            prisons: vec![AstralPrison {
                victim: crate::engine::Specimen::high(),
                caster: crate::engine::Specimen::low(),
                damage: 270,
                damage_radius: 0,
                is_enemy: true,
            }],
        }
    }
}

impl World {
    fn valid_arcane_orb_target(&self, on: Entity) -> bool {
        self.kind
            .get(on)
            .is_some_and(|&k| kind_def(k).struck_by_area_spells)
    }

    fn compute_arcane_orb_spend(&mut self, caster: Entity, lvl: usize) -> i32 {
        let data = &OBSIDIAN_DESTROYER_ARCANE_ORB;
        let cost_pct = self
            .ab_int(caster, data, "mana_cost_percentage", lvl)
            .clamp(0, 100);
        let cur_mana = self.mana.get(caster).map_or(Fixed::ZERO, |m| m.mana);
        let spend = Fixed {
            raw: (i64::from(cur_mana.raw) * i64::from(cost_pct) / 100) as i32,
        };
        let remaining = (cur_mana - spend).max(Fixed::ZERO);
        if let Some(m) = self.mana.get_mut(caster) {
            m.mana = remaining;
        }
        let dmg_pct_milli = self.ab_val(caster, data, "mana_pool_damage_pct", lvl).0;
        let bonus = (i64::from(remaining.raw) * i64::from(dmg_pct_milli)
            / (100_000 * i64::from(Fixed::ONE.raw))) as i32;
        bonus.max(0)
    }

    /// Q — Arcane Orb (manual cast): obeys attack cooldown, attack immunity, and pit rules;
    /// spends % current mana and launches an orb-empowered attack dealing bonus Pure damage on hit.
    pub(crate) fn cast_arcane_orb(&mut self, caster: Entity, lvl: usize, target: Target) -> bool {
        let Target::Unit(id) = target else {
            return false;
        };
        let Some(on) = self.of_wire(id).filter(|&u| self.alive(u)) else {
            return false;
        };
        if !self.alive(caster)
            || self.disarmed(caster)
            || self.silenced(caster)
            || self
                .action
                .get(caster)
                .is_some_and(|a| a.attack_cooldown > 0)
            || !self.foes(caster, on)
            || !self.can_see_of(caster, on)
            || self.attack_immune(on)
            || !self.open_to_attack_from(caster, on)
            || !self.valid_arcane_orb_target(on)
        {
            return false;
        }
        let atk_range = self
            .stats
            .get(caster)
            .map_or(Fixed::ZERO, |s| s.attack_range);
        let reach = atk_range + rules::units(rules::CAST_RANGE_MOTION_BUFFER);
        if !self.within_reach(caster, on, reach) {
            return false;
        }
        let bonus_damage = self.compute_arcane_orb_spend(caster, lvl);
        if let Some(stats) = self.stats.get(caster).copied()
            && let Some(action) = self.action.get_mut(caster)
        {
            action.attack_cooldown = bota_core::beats(stats.attack_time);
        }
        self.on_spell_cast_equilibrium(caster, AbilityId::ARCANE_ORB);
        self.launch_orb_attack(caster, on, HitEffect::ArcaneOrb { bonus_damage });
        true
    }

    /// Q — Arcane Orb (autocast): called on a normal attack swing if autocast is enabled and ready.
    pub(crate) fn maybe_consume_arcane_orb(&mut self, by: Entity, on: Entity) -> HitEffect {
        let ab = AbilityId::ARCANE_ORB;
        let lvl = self.carried_level(by, ab);
        if lvl == 0
            || self.wears_illusion(by)
            || self.silenced(by)
            || !self.foes(by, on)
            || !self.ability_auto_cast(by, ab)
            || !self.valid_arcane_orb_target(on)
            || self.attack_immune(on)
        {
            return HitEffect::None;
        }
        let cd_ready = self
            .abilities
            .get(by)
            .and_then(|b| b.slots.iter().find(|s| s.id == ab))
            .is_some_and(|s| s.cooldown == 0);
        if !cd_ready {
            return HitEffect::None;
        }
        let idx = usize::from(lvl - 1);
        let bonus_damage = self.compute_arcane_orb_spend(by, idx);
        let cd = self.ability_cooldown(by, ab, lvl);
        if let Some(book) = self.abilities.get_mut(by)
            && let Some(slot) = book.slots.iter_mut().find(|s| s.id == ab)
        {
            slot.cooldown = cd;
        }
        self.on_spell_cast_equilibrium(by, ab);
        HitEffect::ArcaneOrb { bonus_damage }
    }

    /// Deals Arcane Orb's bonus Pure damage only when the attack actually lands (never on miss).
    pub(crate) fn on_attack_landed_obsidian_destroyer(
        &mut self,
        by: Entity,
        on: Entity,
        fx: HitEffect,
    ) {
        let HitEffect::ArcaneOrb { bonus_damage } = fx else {
            return;
        };
        if bonus_damage <= 0 || !self.alive(on) || !self.foes(by, on) {
            return;
        }
        let amp = self.outgoing_spell_amp_bp(Some(by), DamageKind::Pure);
        self.hits.push_back(Hit::spell(
            Some(by),
            Some(Inflictor::Ability(AbilityId::ARCANE_ORB)),
            on,
            bonus_damage,
            DamageKind::Pure,
            amp,
        ));
    }

    /// W — Astral Imprisonment: banishes an ally or enemy (`out_of_world` + `invulnerable`),
    /// stealing max mana from enemy heroes and dealing Magical damage (AoE with Shard) on expiry.
    pub(crate) fn cast_astral_imprisonment(
        &mut self,
        caster: Entity,
        lvl: usize,
        target: Target,
    ) -> bool {
        let Some((on, same_team)) = self.astral_target(caster, lvl, target) else {
            return false;
        };
        if !same_team
            && self.item_wave_c.reflecting
            && !self.resolve_unit_spell_target(caster, on, AbilityId::ASTRAL_IMPRISONMENT, true)
        {
            return true;
        }

        self.cancel_action(on);
        self.disjoint(on);
        if !same_team && self.is_real_hero(on) {
            self.steal_astral_mana(caster, on, lvl);
        }
        self.imprison_astral_target(caster, on, lvl, same_team);
        true
    }

    fn astral_target(
        &self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> Option<(Entity, bool)> {
        let Target::Unit(id) = target else {
            return None;
        };
        let on = self.of_wire(id).filter(|&u| self.alive(u))?;
        if !self.alive(caster) || (!self.item_wave_c.reflecting && !self.can_see_of(caster, on)) {
            return None;
        }
        let kind = self.kind.get(on).copied()?;
        if !bota_core::TargetFilter::HEROES_AND_BASIC.takes(kind, true) {
            return None;
        }
        if self
            .stats
            .get(on)
            .is_none_or(|s| s.invulnerable || s.out_of_world)
        {
            return None;
        }
        let same_team = self.team.get(on) == self.team.get(caster);
        if same_team && on != caster && self.blocks_ally_targeting(on) {
            return None;
        }
        // Astral Imprisonment does not pierce Debuff Immunity on enemies or allies (`NOT_MAGIC_IMMUNE_ALLIES`).
        if self.is_debuff_immune(on) || self.stats.get(on).is_some_and(|s| s.spell_immune) {
            return None;
        }
        let data = &OBSIDIAN_DESTROYER_ASTRAL_IMPRISONMENT;
        let range = self.ab_int(caster, data, "AbilityCastRange", level);
        if caster != on
            && !self.item_wave_c.reflecting
            && !self.within_reach(
                caster,
                on,
                rules::units(self.reach_of(caster, range) + rules::CAST_RANGE_MOTION_BUFFER),
            )
        {
            return None;
        }
        Some((on, same_team))
    }

    fn steal_astral_mana(&mut self, caster: Entity, victim: Entity, level: usize) {
        let data = &OBSIDIAN_DESTROYER_ASTRAL_IMPRISONMENT;
        let steal_pct = self.ab_int(caster, data, "mana_capacity_steal", level);
        let duration = self.ab_ticks(caster, data, "mana_capacity_duration", level);
        let capacity = self.stats.get(victim).map_or(0, |s| s.max_mana.to_int());
        let amount = (capacity * steal_pct / 100).max(0);
        if amount == 0 || duration == 0 {
            return;
        }
        let steals = &mut self.obsidian_destroyer.mana_steals;
        let evicted = (steals.len() >= MAX_ASTRAL_STEALS).then(|| steals.remove(0));
        steals.push(AstralManaSteal {
            caster,
            victim,
            amount,
            expires_tick: self.tick.saturating_add(duration),
        });
        if let Some(evicted) = evicted {
            self.sync_astral_mana_steal(evicted.caster, true);
            self.sync_astral_mana_steal(evicted.victim, false);
        }
        self.sync_astral_mana_steal(caster, true);
        self.sync_astral_mana_steal(victim, false);
    }

    fn imprison_astral_target(
        &mut self,
        caster: Entity,
        on: Entity,
        level: usize,
        same_team: bool,
    ) {
        let data = &OBSIDIAN_DESTROYER_ASTRAL_IMPRISONMENT;
        let prison_ticks = self.ab_ticks(caster, data, "prison_duration", level).max(1);
        let damage = self.ab_int(caster, data, "damage", level);
        let damage_radius = self.ab_int(caster, data, "damage_radius", level);
        let allied_ms_pct = self.ab_int(caster, data, "allied_movement_speed_pct", level);
        // Shard allows banished allies to move at `allied_movement_speed_pct`% speed.
        let (flags, ms_delta) = if same_team && allied_ms_pct > 0 {
            let slow = -(100 - allied_ms_pct).clamp(0, 100) as i16;
            (
                ModFlags::OUT_OF_WORLD
                    .and(ModFlags::VISIBLE_OUT_OF_WORLD)
                    .and(ModFlags::DISARMED)
                    .and(ModFlags::SILENCED)
                    .and(ModFlags::MUTED),
                slow,
            )
        } else {
            (ModFlags::OUT_OF_WORLD.and(ModFlags::STUNNED), 0)
        };

        self.obsidian_destroyer.prisons.retain(|p| p.victim != on);
        if self.obsidian_destroyer.prisons.len() >= MAX_ASTRAL_PRISONS {
            self.obsidian_destroyer.prisons.remove(0);
        }
        self.obsidian_destroyer.prisons.push(AstralPrison {
            victim: on,
            caster,
            damage,
            damage_radius,
            is_enemy: !same_team,
        });

        self.put_modifier(
            on,
            Modifier::new(
                ModifierKind::StatMod {
                    effect: EffectId::ASTRAL_IMPRISONMENT_PRISON,
                    dispel: Dispel::No,
                    stackable: false,
                    delta: StatDelta {
                        move_speed_pct: ms_delta,
                        ..StatDelta::ZERO
                    },
                    flags,
                },
                Some(caster),
                Some(Inflictor::Ability(AbilityId::ASTRAL_IMPRISONMENT)),
                Some(prison_ticks),
            ),
        );
        self.refresh_stats_of(on);
    }

    /// Resolves Astral Imprisonment expiry: deals Magical damage to the imprisoned enemy (or
    /// all nearby enemies within `damage_radius` when caster owns Aghanim's Shard).
    pub(crate) fn on_astral_imprisonment_expired(&mut self, unit: Entity) {
        self.refresh_stats_of(unit);
        if let Some(pos) = self.pos(unit) {
            let landing = self.resolve_landing_for(unit, pos);
            if let Some(transform) = self.transform.get_mut(unit) {
                transform.pos = landing.at;
            }
        }
        let Some(index) = self
            .obsidian_destroyer
            .prisons
            .iter()
            .position(|p| p.victim == unit)
        else {
            return;
        };
        let prison = self.obsidian_destroyer.prisons.remove(index);
        if prison.damage <= 0 || !self.entities.contains(prison.caster) {
            return;
        }
        let amp = self.outgoing_spell_amp_bp(Some(prison.caster), DamageKind::Magical);
        if prison.damage_radius > 0 {
            let Some(center) = self.pos(unit) else {
                return;
            };
            let mut targets =
                self.enemies_in_radius(prison.caster, center, prison.damage_radius, true);
            if prison.is_enemy && self.alive(unit) && !targets.contains(&unit) {
                targets.push(unit);
            }
            for enemy in targets {
                self.push_spell_hit(
                    Some(prison.caster),
                    AbilityId::ASTRAL_IMPRISONMENT,
                    enemy,
                    prison.damage,
                    DamageKind::Magical,
                    amp,
                );
            }
        } else if prison.is_enemy && self.alive(unit) {
            self.push_spell_hit(
                Some(prison.caster),
                AbilityId::ASTRAL_IMPRISONMENT,
                unit,
                prison.damage,
                DamageKind::Magical,
                amp,
            );
        }
    }

    fn objurgation_barrier_amount(&self, caster: Entity, lvl: usize) -> i32 {
        let data = &OBSIDIAN_DESTROYER_OBJURGATION;
        let flat = self.ab_int(caster, data, "barrier_flat", lvl);
        let pct = self.ab_int(caster, data, "mana_to_barrier", lvl);
        let max_mp = self.stats.get(caster).map_or(0, |s| s.max_mana.to_int());
        flat.saturating_add(max_mp * pct / 100).max(0)
    }

    /// E — Objurgation: grants an All-damage barrier equal to `barrier_flat + max_mana * mana_to_barrier%`.
    pub(crate) fn cast_objurgation(&mut self, caster: Entity, lvl: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let dur = self
            .ab_ticks(
                caster,
                &OBSIDIAN_DESTROYER_OBJURGATION,
                "barrier_duration",
                lvl,
            )
            .max(1);
        let amount = self.objurgation_barrier_amount(caster, lvl);
        self.apply_ability_mod(
            caster,
            ModifierKind::Barrier {
                effect: EffectId::OBJURGATION_BARRIER,
                dispel: Dispel::Basic,
                kind: BarrierKind::All,
                remaining: amount,
            },
            Some(caster),
            AbilityId::OBJURGATION,
            Some(dur),
        );
        true
    }

    /// Finishes the automatic trigger once the hit queue has been resolved.
    pub(crate) fn complete_objurgation_scepter_triggers(&mut self, triggered: &[Entity]) {
        for &unit in triggered {
            if self.alive(unit) {
                self.dispel(
                    unit,
                    crate::game::Dispel::Debuffs,
                    crate::game::DispelPower::Strong,
                );
                self.refresh_stats_of(unit);
            }
        }
    }

    /// Innate — Essence Flux (`obsidian_destroyer_equilibrium`): on spell cast or Arcane Orb
    /// attack, rolls `proc_chance`% (30%) to restore `mana_restore`% (or `mana_restore_attack`%)
    /// of max mana. Respects Break.
    pub(crate) fn on_spell_cast_equilibrium(&mut self, caster: Entity, ability: AbilityId) {
        if !self.has_ability_or_innate(caster, AbilityId::EQUILIBRIUM)
            || !self.alive(caster)
            || self.broken(caster)
            || self.wears_illusion(caster)
        {
            return;
        }
        let data = &OBSIDIAN_DESTROYER_EQUILIBRIUM;
        let chance = self.ab_int(caster, data, "proc_chance", 0).clamp(0, 100) as u32;
        if chance == 0 {
            return;
        }
        let mut draw =
            self.rng
                .for_unit(Purpose::ItemProc, wire_id(caster), (self.tick & 0xff) as u8);
        if draw.below(100) >= chance {
            return;
        }
        let key = if ability == AbilityId::ARCANE_ORB {
            "mana_restore_attack"
        } else {
            "mana_restore"
        };
        let restore_pct = self.ab_int(caster, data, key, 0).max(0);
        let max_mp = self.stats.get(caster).map_or(Fixed::ZERO, |s| s.max_mana);
        let gain = Fixed {
            raw: (i64::from(max_mp.raw) * i64::from(restore_pct) / 100) as i32,
        };
        if gain > Fixed::ZERO
            && let Some(m) = self.mana.get_mut(caster)
        {
            m.mana = (m.mana + gain).min(max_mp);
        }
    }

    /// R — Sanity's Eclipse: AoE Magical nuke dealing `base_damage + (caster_max_mana - target_max_mana).max(0) * damage_multiplier`
    /// to all enemy heroes in radius (including units banished by Astral Imprisonment).
    pub(crate) fn cast_sanity_eclipse(
        &mut self,
        caster: Entity,
        lvl: usize,
        target: Target,
    ) -> bool {
        let Some((_, aim, _)) =
            self.validate_point_cast(caster, AbilityId::SANITY_ECLIPSE, target, None)
        else {
            return false;
        };
        let idx = lvl.min(2);
        let data = &OBSIDIAN_DESTROYER_SANITY_ECLIPSE;
        let radius = self.ab_int(caster, data, "radius", idx);
        let base_damage = self.ab_int(caster, data, "base_damage", idx);
        let mult_milli = self.ab_val(caster, data, "damage_multiplier", idx).0;
        let caster_max_mp = self.stats.get(caster).map_or(0, |s| s.max_mana.to_int());
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);

        let mut victims: Vec<Entity> = self
            .enemies_in_radius(caster, aim, radius, true)
            .into_iter()
            .filter(|&e| self.kind.get(e) == Some(&UnitKind::Hero))
            .collect();

        // Sanity's Eclipse also hits enemy heroes currently banished in Astral Imprisonment.
        let wide_r = self.widened_of(caster, radius);
        let imprisoned: Vec<Entity> = self
            .obsidian_destroyer
            .prisons
            .iter()
            .filter(|p| {
                let bound = self.hull.get(p.victim).map_or(Fixed::ZERO, |h| h.bound);
                self.foes(caster, p.victim)
                    && self.alive(p.victim)
                    && self.kind.get(p.victim) == Some(&UnitKind::Hero)
                    && self
                        .pos(p.victim)
                        .is_some_and(|pos| pos.within(aim, wide_r + bound))
            })
            .map(|p| p.victim)
            .collect();
        for e in imprisoned {
            if !victims.contains(&e) {
                victims.push(e);
            }
        }

        for enemy in victims {
            let enemy_max_mp = self.stats.get(enemy).map_or(0, |s| s.max_mana.to_int());
            let diff = (caster_max_mp - enemy_max_mp).max(0);
            let dmg = base_damage.saturating_add((diff * mult_milli) / 1000);
            if dmg <= 0 {
                continue;
            }
            self.hits.push_back(Hit::spell(
                Some(caster),
                Some(Inflictor::Ability(AbilityId::SANITY_ECLIPSE)),
                enemy,
                dmg,
                DamageKind::Magical,
                amp,
            ));
        }
        true
    }

    fn sync_astral_mana_steal(&mut self, unit: Entity, caster: bool) {
        if !self.entities.contains(unit) {
            return;
        }
        let effect = if caster {
            EffectId::ASTRAL_MANA_STEAL_BUFF
        } else {
            EffectId::ASTRAL_MANA_STEAL_DEBUFF
        };
        let latest = self
            .obsidian_destroyer
            .mana_steals
            .iter()
            .filter(|steal| (if caster { steal.caster } else { steal.victim }) == unit)
            .max_by_key(|steal| steal.expires_tick);
        if let Some(steal) = latest {
            self.store_modifier(
                unit,
                Modifier::new(
                    ModifierKind::StatMod {
                        effect,
                        dispel: Dispel::No,
                        stackable: false,
                        delta: StatDelta::ZERO,
                        flags: ModFlags::NONE,
                    },
                    Some(steal.caster),
                    Some(Inflictor::Ability(AbilityId::ASTRAL_IMPRISONMENT)),
                    Some(steal.expires_tick.saturating_sub(self.tick)),
                ),
            );
        } else {
            self.remove_modifiers_where(unit, RemovalReason::Expired, |h| {
                h.kind.effect_id() == effect
            });
        }
        self.refresh_stats_of(unit);
    }

    /// Per-tick maintenance: expires Astral max-mana steals and Scepter cooldowns.
    pub(crate) fn tick_obsidian_destroyer(&mut self) {
        let now = self.tick;
        if !self.obsidian_destroyer.scepter_cd.is_empty() {
            self.obsidian_destroyer
                .scepter_cd
                .retain(|&(_, ready)| ready > now);
        }
        self.remove_astral_mana_steals(|steal| steal.expires_tick <= now);
    }

    fn remove_astral_mana_steals(&mut self, mut remove: impl FnMut(&AstralManaSteal) -> bool) {
        let mut expired = Vec::new();
        self.obsidian_destroyer.mana_steals.retain(|steal| {
            if remove(steal) {
                expired.push((steal.caster, steal.victim));
                false
            } else {
                true
            }
        });
        for (caster, victim) in expired {
            self.sync_astral_mana_steal(caster, true);
            self.sync_astral_mana_steal(victim, false);
        }
    }

    /// Cleans Outworld Destroyer runtime state on Death, Reincarnation, Reset, or Despawn.
    pub(crate) fn teardown_obsidian_destroyer(&mut self, entity: Entity, full: bool) {
        self.obsidian_destroyer
            .prisons
            .retain(|p| p.victim != entity && (!full || p.caster != entity));
        if full {
            self.obsidian_destroyer
                .scepter_cd
                .retain(|&(e, _)| e != entity);
            self.remove_astral_mana_steals(|steal| {
                steal.caster == entity || steal.victim == entity
            });
        }
    }
}
