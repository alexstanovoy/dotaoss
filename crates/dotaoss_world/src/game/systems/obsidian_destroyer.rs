//! Outworld Destroyer (`npc_dota_hero_obsidian_destroyer`) — Arcane Orb, Astral Imprisonment,
//! Objurgation (active + passive max mana + Scepter auto-barrier), Essence Flux (innate),
//! and Sanity's Eclipse.

use dotaoss_core::heroes::obsidian_destroyer::stats::PrisonForm;
use dotaoss_core::{BarrierKind, Dispel, Laying, ModFlags, ModifierKind, kind_def, rules};
use dotaoss_proto::{AbilityId, DamageKind, EffectId, Fixed, Inflictor, Target, UnitKind};

use crate::engine::{Entity, Specimen, StateHash};
use crate::game::{Hit, HitEffect, Modifier, Purpose, RemovalReason, World, wire_id};
use dotaoss_core::heroes::obsidian_destroyer::data::{
    OBSIDIAN_DESTROYER_ARCANE_ORB_V, OBSIDIAN_DESTROYER_ASTRAL_IMPRISONMENT_V,
    OBSIDIAN_DESTROYER_EQUILIBRIUM_V, OBSIDIAN_DESTROYER_OBJURGATION_V,
    OBSIDIAN_DESTROYER_SANITY_ECLIPSE_V,
};

pub const MAX_OD_SCEPTER_CDS: usize = 32;
pub const MAX_ASTRAL_STEALS: usize = 64;
pub const MAX_ASTRAL_PRISONS: usize = 32;

/// One side of Astral Imprisonment's steal of max mana: what its caster gained, or what its victim
/// lost. Each goes with the death of the one who has it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct AstralManaSteal {
    pub wearer: Entity,
    pub caster: Entity,
    pub amount: i32,
    pub expires_tick: u32,
}

/// Snapshot of an active Astral Imprisonment banishment so expiry deals exact damage.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct AstralPrison {
    pub victim: Entity,
    pub caster: Entity,
    pub damage: i32,
    pub damage_radius: i32,
    pub is_enemy: bool,
}

/// Match-scoped Outworld Destroyer runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
#[state_hash(ext = 0x66)]
pub struct ObsidianDestroyerState {
    /// `(unit, ready_tick)` for Objurgation Scepter automatic barrier cooldown.
    pub scepter_cd: Vec<(Entity, u32)>,
    /// Active Astral Imprisonment max-mana steals.
    pub mana_steals: Vec<AstralManaSteal>,
    /// Active Astral Imprisonment banishment snapshots.
    pub prisons: Vec<AstralPrison>,
}

impl ObsidianDestroyerState {
    pub fn is_idle(&self) -> bool {
        let Self {
            scepter_cd,
            mana_steals,
            prisons,
        } = self;
        scepter_cd.is_empty() && mana_steals.is_empty() && prisons.is_empty()
    }
}
impl World {
    fn valid_arcane_orb_target(&self, on: Entity) -> bool {
        self.kind
            .get(on)
            .is_some_and(|&k| kind_def(k).struck_by_area_spells)
    }

    fn spend_arcane_orb_mana(&mut self, caster: Entity, lvl: usize) {
        let cost_pct = self
            .lv_int(
                caster,
                &OBSIDIAN_DESTROYER_ARCANE_ORB_V.mana_cost_percentage,
                lvl,
            )
            .clamp(0, 100);
        let mana = self.mana.get(caster).map_or(Fixed::ZERO, |m| m.mana);
        self.spend_mana(caster, mana.scale_pct(cost_pct));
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
        self.spend_arcane_orb_mana(caster, lvl);
        if let Some(stats) = self.stats.get(caster).copied()
            && let Some(action) = self.action.get_mut(caster)
        {
            action.attack_cooldown = dotaoss_core::beats(stats.attack_time);
        }
        self.on_spell_cast_equilibrium(caster, AbilityId::ARCANE_ORB);
        self.launch_orb_attack(caster, on, HitEffect::ArcaneOrb);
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
        self.spend_arcane_orb_mana(by, usize::from(lvl - 1));
        let cd = self.ability_cooldown(by, ab, lvl);
        if let Some(book) = self.abilities.get_mut(by)
            && let Some(slot) = book.slots.iter_mut().find(|s| s.id == ab)
        {
            slot.cooldown = cd;
        }
        self.on_spell_cast_equilibrium(by, ab);
        HitEffect::ArcaneOrb
    }

    /// Deals Arcane Orb's bonus Pure damage only when the attack actually lands (never on miss).
    pub(crate) fn on_attack_landed_obsidian_destroyer(
        &mut self,
        by: Entity,
        on: Entity,
        fx: HitEffect,
    ) {
        if fx != HitEffect::ArcaneOrb || !self.alive(on) || !self.foes(by, on) {
            return;
        }
        let level = usize::from(
            self.carried_level(by, AbilityId::ARCANE_ORB)
                .saturating_sub(1),
        );
        let share_milli = self
            .lv(
                by,
                &OBSIDIAN_DESTROYER_ARCANE_ORB_V.mana_pool_damage_pct,
                level,
            )
            .0;
        let mana = self.mana.get(by).map_or(Fixed::ZERO, |m| m.mana);
        let bonus_damage = mana.mul_ratio(share_milli, 100_000).to_int();
        if bonus_damage <= 0 {
            return;
        }
        self.hits.push_back(Hit::spell_damage(
            Some(by),
            Some(Inflictor::Ability(AbilityId::ARCANE_ORB)),
            on,
            bonus_damage,
            DamageKind::Pure,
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
        let Some(uc) =
            self.validate_unit_cast(caster, AbilityId::ASTRAL_IMPRISONMENT, target, None, false)
        else {
            return false;
        };
        let on = uc.target;
        let same_team = self.team.get(on) == Some(&uc.side);
        if !same_team
            && self.item_wave_c.reflecting
            && !self.resolve_unit_spell_target(caster, on, AbilityId::ASTRAL_IMPRISONMENT, true)
        {
            return true;
        }
        // Cast on a debuff-immune unit it is spent, and imprisons nobody.
        if self.blocks_instant_effect(on, false) {
            return true;
        }

        self.cancel_action(on);
        self.disjoint(on);
        if !same_team && self.is_non_illusion_hero(on) {
            self.steal_astral_mana(caster, on, lvl);
        }
        self.imprison_astral_target(caster, on, lvl, same_team);
        true
    }

    fn steal_astral_mana(&mut self, caster: Entity, victim: Entity, level: usize) {
        let data = &OBSIDIAN_DESTROYER_ASTRAL_IMPRISONMENT_V;
        let steal_pct = self.lv_int(caster, &data.mana_capacity_steal, level);
        let duration = self.lv_ticks(caster, &data.mana_capacity_duration, level);
        let capacity = self.stats.get(victim).map_or(0, |s| s.max_mana.to_int());
        let amount = ((capacity * steal_pct + 50) / 100).max(0);
        if amount == 0 || duration == 0 {
            return;
        }
        for (wearer, amount) in [(caster, amount), (victim, -amount)] {
            let steals = &mut self.obsidian_destroyer.mana_steals;
            let evicted = (steals.len() >= MAX_ASTRAL_STEALS).then(|| steals.remove(0));
            steals.push(AstralManaSteal {
                wearer,
                caster,
                amount,
                expires_tick: self.tick.saturating_add(duration),
            });
            if let Some(evicted) = evicted {
                self.sync_astral_mana_steal(evicted.wearer, evicted.amount > 0);
            }
            self.sync_astral_mana_steal(wearer, amount > 0);
        }
    }

    fn imprison_astral_target(
        &mut self,
        caster: Entity,
        on: Entity,
        level: usize,
        same_team: bool,
    ) {
        let data = &OBSIDIAN_DESTROYER_ASTRAL_IMPRISONMENT_V;
        let prison_ticks = self.lv_ticks(caster, &data.prison_duration, level).max(1);
        let damage = self.lv_int(caster, &data.damage, level);
        let damage_radius = self.lv_int(caster, &data.damage_radius, level);
        let allied_ms_pct = self.lv_int(caster, &data.allied_movement_speed_pct, level);
        // Shard allows banished allies to move at `allied_movement_speed_pct`% speed.
        let flags = if same_team && allied_ms_pct > 0 {
            ModFlags::OUT_OF_WORLD
                .and(ModFlags::VISIBLE_OUT_OF_WORLD)
                .and(ModFlags::PHASED)
                .and(ModFlags::DISARMED)
                .and(ModFlags::SILENCED)
                .and(ModFlags::MUTED)
        } else {
            ModFlags::OUT_OF_WORLD.and(ModFlags::STUNNED)
        };
        let form = if same_team {
            PrisonForm::Ally
        } else {
            PrisonForm::Enemy
        };
        let prison_stat = {
            let values = self.caster_values(caster);
            let laying = Laying::new(level, &values).with_form(form);
            Self::effect_stat(EffectId::ASTRAL_IMPRISONMENT_PRISON, &laying).delta
        };

        self.handoff_forced_motion_to_owner(on);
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

        self.put_modifier_allegiant(
            on,
            Modifier::from_delta(
                ModifierKind::stat_mod(EffectId::ASTRAL_IMPRISONMENT_PRISON, prison_stat, flags),
                Some(caster),
                Some(Inflictor::Ability(AbilityId::ASTRAL_IMPRISONMENT)),
                Some(prison_ticks),
            ),
            self.spell_target_allegiance(caster, on),
        );
        self.ensure_stats(on);
    }

    /// Resolves Astral Imprisonment expiry: deals Magical damage to the imprisoned enemy (or
    /// all nearby enemies within `damage_radius` when caster owns Aghanim's Shard).
    pub(crate) fn on_astral_imprisonment_expired(&mut self, unit: Entity) {
        self.ensure_stats(unit);
        if let Some(pos) = self.pos(unit) {
            let landing = self.resolve_landing_for(unit, pos);
            if let Some(transform) = self.transform.get_mut(unit) {
                transform.step_to(landing.at);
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
        if prison.damage_radius > 0 {
            let Some(center) = self.pos(unit) else {
                return;
            };
            let mut targets = self.enemy_area_targets(
                prison.caster,
                center,
                crate::game::Radius::aoe(prison.damage_radius),
                true,
            );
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
                );
            }
        } else if prison.is_enemy && self.alive(unit) {
            self.push_spell_hit(
                Some(prison.caster),
                AbilityId::ASTRAL_IMPRISONMENT,
                unit,
                prison.damage,
                DamageKind::Magical,
            );
        }
    }

    fn objurgation_barrier_amount(&self, caster: Entity, lvl: usize) -> i32 {
        let data = &OBSIDIAN_DESTROYER_OBJURGATION_V;
        let flat = self.lv_int(caster, &data.barrier_flat, lvl);
        let pct = self.lv_int(caster, &data.mana_to_barrier, lvl);
        let max_mp = self.stats.get(caster).map_or(0, |s| s.max_mana.to_int());
        flat.saturating_add(max_mp * pct / 100).max(0)
    }

    /// E — Objurgation: grants an All-damage barrier equal to `barrier_flat + max_mana * mana_to_barrier%`.
    pub(crate) fn cast_objurgation(&mut self, caster: Entity, lvl: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let dur = self
            .lv_ticks(
                caster,
                &OBSIDIAN_DESTROYER_OBJURGATION_V.barrier_duration,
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
                self.ensure_stats(unit);
            }
        }
    }

    /// Innate — Essence Flux (`obsidian_destroyer_equilibrium`): on spell cast or Arcane Orb
    /// attack, rolls `proc_chance`% (30%) to restore `mana_restore`% (or `mana_restore_attack`%)
    /// of max mana. Respects Break.
    pub(crate) fn on_spell_cast_equilibrium(&mut self, caster: Entity, ability: AbilityId) {
        if !self.has_ability_or_innate(caster, AbilityId::EQUILIBRIUM)
            || !self.alive(caster)
            || !self.passive_active(caster, AbilityId::EQUILIBRIUM)
            || self.wears_illusion(caster)
        {
            return;
        }
        let chance = self
            .lv_int(caster, &OBSIDIAN_DESTROYER_EQUILIBRIUM_V.proc_chance, 0)
            .clamp(0, 100) as u32;
        if chance == 0 {
            return;
        }
        let mut draw = self
            .rng
            .for_unit_at_tick(Purpose::EssenceFlux, wire_id(caster), self.tick);
        if draw.below(100) >= chance {
            return;
        }
        let restore = if ability == AbilityId::ARCANE_ORB {
            &OBSIDIAN_DESTROYER_EQUILIBRIUM_V.mana_restore_attack
        } else {
            &OBSIDIAN_DESTROYER_EQUILIBRIUM_V.mana_restore
        };
        let restore_pct = self.lv_int(caster, restore, 0).max(0);
        let max_mp = self.stats.get(caster).map_or(Fixed::ZERO, |s| s.max_mana);
        let gain = max_mp.scale_pct(restore_pct);
        self.restore_mana_from_ability(caster, caster, AbilityId::EQUILIBRIUM, gain);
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
        let data = &OBSIDIAN_DESTROYER_SANITY_ECLIPSE_V;
        let radius = self.lv_int(caster, &data.radius, idx);
        let base_damage = self.lv_int(caster, &data.base_damage, idx);
        let mult_milli = self.lv(caster, &data.damage_multiplier, idx).0;
        let caster_max_mp = self.stats.get(caster).map_or(0, |s| s.max_mana.to_int());

        let mut victims =
            self.enemy_area_targets(caster, aim, crate::game::Radius::aoe(radius), true);
        victims.retain(|&e| self.kind.get(e) == Some(&UnitKind::Hero));

        // Sanity's Eclipse also hits enemy heroes currently banished in Astral Imprisonment.
        let wide_r = self.ability_reach(caster, AbilityId::SANITY_ECLIPSE, radius);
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
            self.hits.push_back(Hit::spell_damage(
                Some(caster),
                Some(Inflictor::Ability(AbilityId::SANITY_ECLIPSE)),
                enemy,
                dmg,
                DamageKind::Magical,
            ));
        }
        true
    }

    /// Has `unit` wear the effect of what it gained, or of what it lost, for as long as any of it
    /// lasts.
    fn sync_astral_mana_steal(&mut self, unit: Entity, gained: bool) {
        if !self.entities.contains(unit) {
            return;
        }
        let effect = if gained {
            EffectId::ASTRAL_MANA_STEAL_BUFF
        } else {
            EffectId::ASTRAL_MANA_STEAL_DEBUFF
        };
        let latest = self
            .obsidian_destroyer
            .mana_steals
            .iter()
            .filter(|steal| steal.wearer == unit && (steal.amount > 0) == gained)
            .max_by_key(|steal| steal.expires_tick);
        if let Some(steal) = latest {
            self.apply_modifier(
                super::modifiers::ApplyCtx::fixed(unit),
                Modifier::new(
                    ModifierKind::Marker { effect },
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
        self.ensure_stats(unit);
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
                expired.push((steal.wearer, steal.amount > 0));
                false
            } else {
                true
            }
        });
        for (wearer, gained) in expired {
            self.sync_astral_mana_steal(wearer, gained);
        }
    }

    pub(super) fn refresh_objurgation_on_death(&mut self, entity: Entity) {
        self.obsidian_destroyer
            .scepter_cd
            .retain(|&(unit, _)| unit != entity);
    }

    /// Cleans Outworld Destroyer runtime state on Death, Reincarnation, Reset, or Despawn.
    #[inline(never)]
    pub(crate) fn teardown_obsidian_destroyer(&mut self, entity: Entity, full: bool) {
        self.obsidian_destroyer
            .prisons
            .retain(|p| p.victim != entity && (!full || p.caster != entity));
        if full {
            self.obsidian_destroyer
                .scepter_cd
                .retain(|&(e, _)| e != entity);
        }
        self.remove_astral_mana_steals(|steal| {
            steal.wearer == entity || (full && steal.caster == entity)
        });
    }
}
