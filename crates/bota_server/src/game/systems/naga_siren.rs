//! Naga Siren (`npc_dota_hero_naga_siren`) abilities: Mirror Image, Ensnare, Rip Tide,
//! Reel In, Eelskin (innate), Song of the Siren, and Song of the Siren Cancel.

use bota_core::heroes::naga_siren::data::{
    NAGA_SIREN_EELSKIN, NAGA_SIREN_ENSNARE, NAGA_SIREN_MIRROR_IMAGE, NAGA_SIREN_REEL_IN,
    NAGA_SIREN_RIP_TIDE, NAGA_SIREN_SONG_OF_THE_SIREN,
};
use bota_core::{
    Dispel, ItemPotency, ModFlags, ModifierKind, StatDelta, move_towards, per_tick, rules,
};
use bota_proto::{AbilityId, DamageKind, EffectId, Fixed, Inflictor, Target, UnitKind};

use super::illusion::{IllusionLifetime, IllusionSpec};
use crate::engine::{Entity, Fnv, StateHash, state_hash};
use crate::game::{CooldownAdjust, Modifier, RemovalReason, UnitOrder, World};

/// Hard per-owner cap on Mirror Image illusions.
pub(crate) const MAX_MIRROR_IMAGE_ILLUSIONS_PER_OWNER: usize = 6;

/// Song of the Siren aura linger duration (0.4s = 12 ticks, matching Dota 7.42).
const SONG_LINGER_TICKS: u32 = 12;

/// Pending Mirror Image split resolving after `invuln_duration`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MirrorImageSplit {
    pub caster: Entity,
    pub level: u8,
    pub land_tick: u32,
}

state_hash!(MirrorImageSplit {
    caster,
    level,
    land_tick
});

/// Active Mirror Image illusion ownership entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MirrorImageIllusion {
    pub owner: Entity,
    pub illusion: Entity,
}

state_hash!(MirrorImageIllusion { owner, illusion });

/// Match-scoped runtime state for Naga Siren; emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NagaSirenState {
    pub splits: Vec<MirrorImageSplit>,
    pub illusions: Vec<MirrorImageIllusion>,
    pub rip_tide_hits: Vec<(Entity, u8)>,
    pub song_casters: Vec<Entity>,
    pub nets: Vec<(Entity, Entity)>,
}

impl StateHash for NagaSirenState {
    fn state_hash(&self, h: &mut Fnv) {
        if !self.splits.is_empty()
            || !self.illusions.is_empty()
            || !self.rip_tide_hits.is_empty()
            || !self.song_casters.is_empty()
            || !self.nets.is_empty()
        {
            h.u8(0x46);
            self.splits.state_hash(h);
            self.illusions.state_hash(h);
            self.rip_tide_hits.state_hash(h);
            self.song_casters.state_hash(h);
            self.nets.state_hash(h);
        }
    }
}

#[cfg(test)]
impl crate::engine::Specimen for NagaSirenState {
    fn low() -> Self {
        Self {
            splits: vec![crate::engine::Specimen::low()],
            illusions: vec![crate::engine::Specimen::low()],
            rip_tide_hits: vec![(crate::engine::Specimen::low(), 1)],
            song_casters: vec![crate::engine::Specimen::low()],
            nets: vec![(
                crate::engine::Specimen::low(),
                crate::engine::Specimen::low(),
            )],
        }
    }
    fn high() -> Self {
        Self {
            splits: vec![crate::engine::Specimen::high()],
            illusions: vec![crate::engine::Specimen::high()],
            rip_tide_hits: vec![(crate::engine::Specimen::high(), 5)],
            song_casters: vec![crate::engine::Specimen::high()],
            nets: vec![(
                crate::engine::Specimen::high(),
                crate::engine::Specimen::high(),
            )],
        }
    }
}

impl World {
    fn naga_heal_with_restoration(&mut self, caster: Entity, target: Entity, amount: Fixed) {
        if amount <= Fixed::ZERO || !self.alive(target) {
            return;
        }
        let healed = super::restoration::heal(
            target,
            amount,
            None,
            &self.stats,
            &mut self.health,
            &mut self.modifiers,
        );
        if healed > Fixed::ZERO {
            self.tell_healed(
                (caster, Inflictor::Ability(AbilityId::SONG_OF_THE_SIREN)),
                target,
                healed.to_int(),
                0,
            );
        }
    }

    pub(crate) fn clear_naga_siren_state(&mut self, entity: Entity, full: bool) {
        self.naga_siren.splits.retain(|s| s.caster != entity);
        self.naga_siren.rip_tide_hits.retain(|&(e, _)| e != entity);
        self.clear_song_effects_of(entity);
        let family = if self.carried_level(entity, AbilityId::EELSKIN) > 0 {
            self.illusion_family(entity)
        } else {
            Vec::new()
        };
        for unit in family {
            if self.remove_modifiers_where(unit, RemovalReason::Teardown, |held| {
                held.source == Some(entity) && held.kind.effect_id() == EffectId::NAGA_EELSKIN
            }) > 0
            {
                self.refresh_stats_of(unit);
            }
        }
        if full {
            self.remove_mirror_images(entity);
        }
        self.clear_ensnare_projectiles(entity);
    }

    fn remove_mirror_images(&mut self, owner: Entity) {
        let mut old = Vec::new();
        self.naga_siren.illusions.retain(|entry| {
            if entry.owner == owner {
                old.push(entry.illusion);
                false
            } else {
                entry.illusion != owner && self.entities.contains(entry.illusion)
            }
        });
        for illusion in old {
            self.despawn(illusion);
        }
    }

    fn clear_song_effects_of(&mut self, caster: Entity) {
        if !self.naga_siren.song_casters.contains(&caster) {
            return;
        }
        self.naga_siren.song_casters.retain(|&c| c != caster);
        let units: Vec<_> = self.entities.iter().collect();
        for unit in units {
            if self.remove_modifiers_where(unit, RemovalReason::Teardown, |held| {
                held.source == Some(caster)
                    && matches!(
                        held.kind.effect_id(),
                        EffectId::SONG_OF_THE_SIREN_AURA
                            | EffectId::SONG_OF_THE_SIREN
                            | EffectId::SONG_OF_THE_SIREN_HEALING
                    )
            }) > 0
            {
                self.refresh_stats_of(unit);
            }
        }
    }

    /// Q — Mirror Image: Basic Dispel + disjoint + brief invulnerable split spawning Naga illusions.
    pub(crate) fn cast_mirror_image(&mut self, caster: Entity, level: usize) -> bool {
        if !self.alive(caster) || self.hero.get(caster).is_none() {
            return false;
        }
        let invuln_ticks = self
            .ab_ticks(caster, &NAGA_SIREN_MIRROR_IMAGE, "invuln_duration", level)
            .max(1);
        self.dispel(
            caster,
            crate::game::Dispel::Debuffs,
            crate::game::DispelPower::Basic,
        );
        self.disjoint(caster);
        self.call_off_aims_at(caster);
        self.set_order(caster, UnitOrder::Stand);

        self.remove_mirror_images(caster);

        self.apply_ability_mod(
            caster,
            ModifierKind::StatMod {
                effect: EffectId::MIRROR_IMAGE_INVULN,
                dispel: Dispel::No,
                delta: StatDelta::ZERO,
                flags: ModFlags::INVULNERABLE.and(ModFlags::STUNNED),
                stackable: false,
            },
            Some(caster),
            AbilityId::MIRROR_IMAGE,
            Some(invuln_ticks),
        );
        self.naga_siren.splits.retain(|s| s.caster != caster);
        self.naga_siren.splits.push(MirrorImageSplit {
            caster,
            level: level as u8,
            land_tick: self.tick + invuln_ticks,
        });
        self.refresh_stats_of(caster);
        true
    }

    fn finish_mirror_image_split(&mut self, caster: Entity, level: usize) {
        let Some(from) = self
            .transform
            .get(caster)
            .copied()
            .filter(|_| self.alive(caster))
        else {
            return;
        };
        let count = self
            .ab_int(caster, &NAGA_SIREN_MIRROR_IMAGE, "images_count", level)
            .clamp(1, MAX_MIRROR_IMAGE_ILLUSIONS_PER_OWNER as i32) as usize;
        let duration_ticks = self
            .ab_ticks(caster, &NAGA_SIREN_MIRROR_IMAGE, "illusion_duration", level)
            .max(1);
        let outgoing = self.ab_int(caster, &NAGA_SIREN_MIRROR_IMAGE, "outgoing_damage", level);
        let incoming = self.ab_int(caster, &NAGA_SIREN_MIRROR_IMAGE, "incoming_damage", level);
        let dealt_bp = (100 + outgoing).max(0) * rules::NOMINAL_BP / 100;
        let taken_bp = (100 + incoming).max(100) * rules::NOMINAL_BP / 100;

        for nth in 0..count {
            let raw_pos = self.illusion_ring_pos(caster, from, nth, count);
            let pos = self.resolve_landing_for(caster, raw_pos).at;
            if let Some(illusion) = self.spawn_illusion(IllusionSpec {
                owner: caster,
                template_unit: caster,
                pos,
                facing: from.facing,
                dealt_bp,
                taken_bp,
                item_potency: ItemPotency::FULL,
                inflictor: Some(Inflictor::Ability(AbilityId::MIRROR_IMAGE)),
                lifetime: IllusionLifetime::OnIllusion(duration_ticks),
                bounty_override: None,
                copy_hp_mana: true,
            }) {
                self.naga_siren.illusions.push(MirrorImageIllusion {
                    owner: caster,
                    illusion,
                });
            }
        }
        self.call_off_aims_at(caster);
        self.settle();
        self.update_naga_eelskin();
    }

    /// W — Ensnare: homing disjointable projectile applying Root (and Break + BKB pierce with Scepter).
    pub(crate) fn cast_ensnare(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, AbilityId::ENSNARE, target, None, false)
        else {
            return false;
        };
        let dur = self.ab_ticks(caster, &NAGA_SIREN_ENSNARE, "duration", level);
        let speed = self
            .ab_int(caster, &NAGA_SIREN_ENSNARE, "net_speed", level)
            .max(1);
        let pierces_bkb = self.ab_int(
            caster,
            &NAGA_SIREN_ENSNARE,
            "can_target_magic_immune",
            level,
        ) > 0;
        let does_break = self.ab_int(caster, &NAGA_SIREN_ENSNARE, "does_break", level) > 0;
        let flags = if does_break {
            ModFlags::ROOTED.and(ModFlags::BROKEN)
        } else {
            ModFlags::ROOTED
        };
        let ensnare_mod = ModifierKind::StatMod {
            effect: EffectId::ENSNARE,
            dispel: Dispel::Basic,
            delta: StatDelta::ZERO,
            flags,
            stackable: false,
        };
        self.spawn_spell_projectile(
            caster,
            uc.target,
            AbilityId::ENSNARE,
            speed,
            true,
            0,
            DamageKind::Magical,
            0,
            Some(ensnare_mod),
            dur,
            0,
            pierces_bkb,
            true,
        );
        true
    }

    pub(crate) fn ensnare_excludes_target(&self, target: Entity) -> bool {
        self.stats.get(target).is_none_or(|stats| {
            stats.out_of_world
                || bota_core::ability_blocked_by_invulnerability(
                    AbilityId::ENSNARE,
                    stats.invulnerable,
                    stats.song_sleep_only,
                )
        })
    }

    pub(crate) fn on_ensnare_impact(
        &mut self,
        caster: Entity,
        victim: Entity,
        ensnare_mod: ModifierKind,
        dur: u32,
        pierces_bkb: bool,
    ) {
        if !self.alive(victim) || self.ensnare_excludes_target(victim) {
            return;
        }
        let immune =
            self.is_debuff_immune(victim) || self.stats.get(victim).is_some_and(|s| s.spell_immune);
        if self.is_channelling(victim) && (pierces_bkb || !immune) {
            self.cancel_action(victim);
        }
        self.apply_ability_mod(
            victim,
            ensnare_mod,
            Some(caster),
            AbilityId::ENSNARE,
            Some(dur),
        );
        self.refresh_stats_of(victim);
        self.try_reel_in_autocast(caster);
    }

    fn try_reel_in_autocast(&mut self, caster: Entity) {
        if !self.alive(caster)
            || self.is_casting(caster)
            || self.is_channelling(caster)
            || self.pending_cast(caster).is_some()
            || self.item_wave_c.reflecting
        {
            return;
        }
        let Some((index, _)) = self.abilities.get(caster).and_then(|book| {
            book.slots.iter().enumerate().find(|(_, slot)| {
                slot.id == AbilityId::REEL_IN_AD
                    && slot.auto_cast
                    && slot.level > 0
                    && slot.cooldown == 0
            })
        }) else {
            return;
        };
        if self.reel_in_steps(caster).is_empty() {
            return;
        }
        self.order_cast(
            caster,
            crate::game::PendingCast::Ability {
                slot: bota_proto::AbilitySlot(index as u8),
                target: Target::None,
            },
        );
    }

    pub(crate) fn ensnare_reel_in_slot(&self, caster: Entity, slot: usize) -> Option<usize> {
        let book = self.abilities.get(caster)?;
        if book.slots.get(slot)?.id != AbilityId::ENSNARE {
            return None;
        }
        book.slots
            .iter()
            .position(|slot| slot.id == AbilityId::REEL_IN_AD)
    }

    pub(crate) fn reel_in_begins(
        &mut self,
        caster: Entity,
        _target: Target,
    ) -> Option<CooldownAdjust> {
        (!self.reel_in_steps(caster).is_empty()).then_some(CooldownAdjust::None)
    }

    pub(crate) fn reel_in_holds(&mut self, caster: Entity, _target: Target) -> bool {
        let steps = self.reel_in_steps(caster);
        for &(target, next, still_pulling) in &steps {
            if let Some(transform) = self.transform.get_mut(target) {
                transform.pos = next;
            }
            if still_pulling {
                self.store_modifier(
                    target,
                    Modifier::new(
                        ModifierKind::StatMod {
                            effect: EffectId::REEL_IN,
                            dispel: Dispel::No,
                            delta: StatDelta::ZERO,
                            flags: ModFlags::NONE,
                            stackable: false,
                        },
                        Some(caster),
                        Some(Inflictor::Ability(AbilityId::REEL_IN)),
                        Some(1),
                    ),
                );
            }
        }
        steps.iter().any(|&(_, _, still_pulling)| still_pulling)
    }

    pub(crate) fn reel_in_ends(&mut self, _caster: Entity, _target: Target) {}

    fn reel_in_steps(&self, caster: Entity) -> Vec<(Entity, bota_proto::Vec2, bool)> {
        let Some(pos) = self.pos(caster).filter(|_| self.alive(caster)) else {
            return Vec::new();
        };
        let radius = rules::units(self.ab_aoe(caster, &NAGA_SIREN_REEL_IN, "radius", 0));
        let stop = rules::units(self.ab_int(caster, &NAGA_SIREN_REEL_IN, "min_pull_distance", 0));
        let step = per_tick(rules::units(self.ab_int(
            caster,
            &NAGA_SIREN_REEL_IN,
            "pull_strength",
            0,
        )));
        let candidates = self.near(caster, pos, radius, &self.candidates);
        candidates
            .filter_map(|target| {
                if !self.reel_in_eligible(caster, target) {
                    return None;
                }
                let from = self.pos(target)?;
                if !from.within(pos, radius) || from.within(pos, stop) {
                    return None;
                }
                let distance = Fixed {
                    raw: bota_core::isqrt64(from.distance_squared(pos)) as i32,
                };
                let remaining = distance - stop;
                let next = move_towards(from, pos, step.min(remaining));
                let hull = self.hull.get(target).map_or(Fixed::ZERO, |h| h.collision);
                self.walking_obstacles(target, &[])
                    .clear(from, next, hull)
                    .then_some((target, next, step < remaining))
            })
            .collect()
    }

    fn reel_in_eligible(&self, caster: Entity, target: Entity) -> bool {
        let immune =
            self.is_debuff_immune(target) || self.stats.get(target).is_some_and(|s| s.spell_immune);
        self.alive(target)
            && self.foes(caster, target)
            && self
                .stats
                .get(target)
                .is_some_and(|stats| !stats.out_of_world)
            && self.modifiers.get(target).is_some_and(|mods| {
                mods.active().any(|held| {
                    held.source == Some(caster)
                        && held.kind.effect_id() == EffectId::ENSNARE
                        && !crate::game::modifier_suppressed_by_immunity(held, immune)
                })
            })
    }

    /// E — Rip Tide passive: every Nth attack landed by Naga or her illusions releases AoE
    /// Magical damage + armor reduction around the carrier and each illusion (breakable, AD-ready).
    pub(crate) fn on_attack_landed_naga_siren(&mut self, by: Entity, on: Entity) {
        if self.structure(on) || self.kind.get(on) == Some(&UnitKind::Ward) {
            return;
        }
        let owner = self.illusion.get(by).map_or(by, |ill| ill.owner());
        let lvl = self.carried_level(owner, AbilityId::RIP_TIDE);
        if lvl == 0 || self.broken(owner) || self.broken(by) || !self.alive(by) {
            return;
        }
        let idx = usize::from(lvl - 1);
        let threshold = self.ab_int(owner, &NAGA_SIREN_RIP_TIDE, "hits", idx).max(1) as u8;
        if self.bump_rip_tide_counter(owner, threshold) {
            self.trigger_rip_tide(owner, idx);
        }
    }

    fn bump_rip_tide_counter(&mut self, owner: Entity, threshold: u8) -> bool {
        let count = if let Some(entry) = self
            .naga_siren
            .rip_tide_hits
            .iter_mut()
            .find(|(e, _)| *e == owner)
        {
            entry.1 = entry.1.saturating_add(1);
            entry.1
        } else {
            self.naga_siren.rip_tide_hits.push((owner, 1));
            1
        };
        if count < threshold {
            return false;
        }
        if let Some(entry) = self
            .naga_siren
            .rip_tide_hits
            .iter_mut()
            .find(|(e, _)| *e == owner)
        {
            entry.1 = 0;
        }
        true
    }

    fn trigger_rip_tide(&mut self, owner: Entity, idx: usize) {
        let radius = self.ab_int(owner, &NAGA_SIREN_RIP_TIDE, "radius", idx);
        let mut victims = Vec::new();
        for origin in self.illusion_family(owner) {
            if self.alive(origin)
                && let Some(pos) = self.pos(origin)
            {
                victims.extend(self.enemies_in_radius(owner, pos, radius, true));
            }
        }
        victims.sort_unstable_by_key(|&unit| unit);
        victims.dedup();
        let dmg = self.ab_int(owner, &NAGA_SIREN_RIP_TIDE, "damage", idx);
        let dur = self.ab_ticks(owner, &NAGA_SIREN_RIP_TIDE, "duration", idx);
        let armor_milli = self
            .ab_val(owner, &NAGA_SIREN_RIP_TIDE, "armor_reduction", idx)
            .0;
        let amp = self.outgoing_spell_amp_bp(Some(owner), DamageKind::Magical);
        let debuff = ModifierKind::StatMod {
            effect: EffectId::RIP_TIDE,
            dispel: Dispel::Basic,
            delta: StatDelta {
                armor_tenths: (armor_milli / 100) as i16,
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
            stackable: false,
        };
        for enemy in victims {
            self.push_spell_hit(
                Some(owner),
                AbilityId::RIP_TIDE,
                enemy,
                dmg,
                DamageKind::Magical,
                amp,
            );
            self.apply_ability_mod(enemy, debuff, Some(owner), AbilityId::RIP_TIDE, Some(dur));
            self.refresh_stats_of(enemy);
        }
    }

    /// R — Song of the Siren: puts nearby non-BKB enemies to Sleep (stunned + invulnerable)
    /// and heals nearby allies (% max HP/s, plus Shard % max mana/s).
    pub(crate) fn cast_song_of_the_siren(&mut self, caster: Entity, level: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let dur = self.ab_ticks(caster, &NAGA_SIREN_SONG_OF_THE_SIREN, "duration", level);
        self.put_modifier(
            caster,
            Modifier {
                cached_radius: Some(level as i32),
                ..Modifier::new(
                    ModifierKind::StatMod {
                        effect: EffectId::SONG_OF_THE_SIREN_AURA,
                        dispel: Dispel::No,
                        delta: StatDelta::ZERO,
                        flags: ModFlags::NONE,
                        stackable: false,
                    },
                    Some(caster),
                    Some(Inflictor::Ability(AbilityId::SONG_OF_THE_SIREN)),
                    Some(dur),
                )
            },
        );
        if !self.naga_siren.song_casters.contains(&caster) {
            self.naga_siren.song_casters.push(caster);
        }
        self.pulse_song_of_the_siren(caster, level, false);
        true
    }

    pub(crate) fn song_cancel_slot(
        &self,
        caster: Entity,
    ) -> Option<(usize, &crate::game::AbilityState)> {
        if !self.has_effect(caster, EffectId::SONG_OF_THE_SIREN_AURA) {
            return None;
        }
        self.abilities
            .get(caster)?
            .slots
            .iter()
            .enumerate()
            .find(|(_, slot)| slot.id == AbilityId::SONG_OF_THE_SIREN_CANCEL)
    }

    /// Song of the Siren Cancel: ends an active Song immediately.
    pub(crate) fn cast_song_of_the_siren_cancel(&mut self, caster: Entity) -> bool {
        if !self.has_effect(caster, EffectId::SONG_OF_THE_SIREN_AURA) {
            return false;
        }
        self.clear_song_effects_of(caster);
        true
    }

    fn pulse_song_of_the_siren(&mut self, caster: Entity, level: usize, do_heal_beat: bool) {
        let Some(pos) = self.pos(caster).filter(|_| self.alive(caster)) else {
            return;
        };
        let radius = self.ab_int(caster, &NAGA_SIREN_SONG_OF_THE_SIREN, "radius", level);
        let sleep = ModifierKind::StatMod {
            effect: EffectId::SONG_OF_THE_SIREN,
            dispel: Dispel::No,
            delta: StatDelta::ZERO,
            flags: ModFlags::STUNNED,
            stackable: false,
        };
        for enemy in self.song_targets(caster, pos, radius) {
            if self.is_debuff_immune(enemy) || self.stats.get(enemy).is_some_and(|s| s.spell_immune)
            {
                continue;
            }
            self.store_modifier(
                enemy,
                Modifier::new(
                    sleep,
                    Some(caster),
                    Some(Inflictor::Ability(AbilityId::SONG_OF_THE_SIREN)),
                    Some(SONG_LINGER_TICKS),
                ),
            );
            self.refresh_stats_of(enemy);
        }
        self.pulse_song_healing(caster, pos, radius, level, do_heal_beat);
    }

    fn song_targets(&self, caster: Entity, pos: bota_proto::Vec2, radius: i32) -> Vec<Entity> {
        let reach = self.widened_of(caster, radius);
        self.near(caster, pos, reach, &self.candidates)
            .filter(|&target| {
                let hull = self.hull.get(target).map_or(Fixed::ZERO, |h| h.bound);
                self.alive(target)
                    && self.foes(caster, target)
                    && self.kind.get(target).is_some_and(|&kind| {
                        let def = bota_core::kind_def(kind);
                        def.selectable && def.struck_by_area_spells
                    })
                    && !self.ensnare_excludes_target(target)
                    && self
                        .pos(target)
                        .is_some_and(|at| at.within(pos, reach + hull))
            })
            .collect()
    }

    fn pulse_song_healing(
        &mut self,
        caster: Entity,
        pos: bota_proto::Vec2,
        radius: i32,
        level: usize,
        do_heal_beat: bool,
    ) {
        let heal_pct = self.ab_int(caster, &NAGA_SIREN_SONG_OF_THE_SIREN, "heal_pct", level);
        let mana_pct = self.ab_int(caster, &NAGA_SIREN_SONG_OF_THE_SIREN, "mana_pct", level);
        if heal_pct <= 0 && mana_pct <= 0 {
            return;
        }
        let heal_buff = ModifierKind::StatMod {
            effect: EffectId::SONG_OF_THE_SIREN_HEALING,
            dispel: Dispel::No,
            delta: StatDelta::ZERO,
            flags: ModFlags::NONE,
            stackable: false,
        };
        let mut allies = self.allies_in_radius(caster, pos, radius, true);
        if !allies.contains(&caster) {
            allies.push(caster);
        }
        for ally in allies {
            self.apply_ability_mod(
                ally,
                heal_buff,
                Some(caster),
                AbilityId::SONG_OF_THE_SIREN,
                Some(SONG_LINGER_TICKS),
            );
            if !do_heal_beat {
                continue;
            }
            if let Some(st) = self.stats.get(ally).copied() {
                if heal_pct > 0 {
                    let heal = Fixed {
                        raw: (i64::from(st.max_hp.raw) * i64::from(heal_pct) / 100) as i32,
                    };
                    self.naga_heal_with_restoration(caster, ally, heal);
                }
                if mana_pct > 0 {
                    let mana_add = Fixed {
                        raw: (i64::from(st.max_mana.raw) * i64::from(mana_pct) / 100) as i32,
                    };
                    if mana_add > Fixed::ZERO
                        && let Some(m) = self.mana.get_mut(ally)
                    {
                        m.mana = (m.mana + mana_add).min(st.max_mana);
                    }
                }
            }
        }
    }

    pub(super) fn illusion_family(&self, owner: Entity) -> Vec<Entity> {
        let mut family = vec![owner];
        family.extend(self.entities.iter().filter(|&unit| {
            self.alive(unit)
                && self
                    .illusion
                    .get(unit)
                    .is_some_and(|illusion| illusion.owner() == owner)
        }));
        family
    }

    fn update_naga_eelskin(&mut self) {
        let owners: Vec<_> = self
            .seats
            .iter()
            .filter_map(|s| s.unit)
            .filter(|&unit| self.alive(unit) && self.carried_level(unit, AbilityId::EELSKIN) > 0)
            .collect();
        for owner in owners {
            let family = self.illusion_family(owner);
            let radius = rules::units(self.ab_aoe(owner, &NAGA_SIREN_EELSKIN, "radius", 0));
            let per_unit = self
                .ab_val(owner, &NAGA_SIREN_EELSKIN, "evasion_per_naga", 0)
                .0;
            for &unit in &family {
                let count = self
                    .pos(unit)
                    .filter(|_| !self.broken(owner) && !self.broken(unit))
                    .map_or(0, |at| {
                        family
                            .iter()
                            .filter(|&&member| {
                                self.pos(member).is_some_and(|pos| pos.within(at, radius))
                            })
                            .count() as i32
                    });
                self.sync_eelskin_for_unit(unit, owner, (count * per_unit).clamp(0, 100_000));
            }
        }
    }

    fn sync_eelskin_for_unit(&mut self, unit: Entity, owner: Entity, evasion: i32) {
        let matches = |held: &Modifier| {
            held.source == Some(owner) && held.kind.effect_id() == EffectId::NAGA_EELSKIN
        };
        let current = self
            .modifiers
            .get(unit)
            .and_then(|mods| mods.active().find(|held| matches(held)))
            .and_then(|held| held.cached_radius)
            .unwrap_or(0);
        if current == evasion {
            return;
        }
        if evasion == 0 {
            self.remove_modifiers_where(unit, RemovalReason::Replaced, matches);
        } else {
            self.put_modifier(
                unit,
                Modifier {
                    cached_radius: Some(evasion),
                    ..Modifier::new(
                        ModifierKind::StatMod {
                            effect: EffectId::NAGA_EELSKIN,
                            dispel: Dispel::No,
                            delta: StatDelta::ZERO,
                            flags: ModFlags::NONE,
                            stackable: false,
                        },
                        Some(owner),
                        Some(Inflictor::Ability(AbilityId::EELSKIN)),
                        None,
                    )
                },
            );
        }
        self.refresh_stats_of(unit);
    }

    fn tick_active_songs(&mut self) {
        if self.naga_siren.song_casters.is_empty() {
            return;
        }
        let mut songs: Vec<(Entity, usize, u32)> = Vec::new();
        let casters = self.naga_siren.song_casters.clone();
        for caster in casters {
            if !self.alive(caster) || self.is_swallowed(caster) {
                self.clear_song_effects_of(caster);
                continue;
            }
            let found = self.modifiers.get(caster).and_then(|mods| {
                mods.active().find_map(|held| {
                    if held.kind.effect_id() == EffectId::SONG_OF_THE_SIREN_AURA
                        && let (Some(left), Some(total)) = (held.ticks_left, held.ticks_total)
                    {
                        let lvl = held.cached_radius.unwrap_or(0).max(0) as usize;
                        Some((lvl, total.saturating_sub(left)))
                    } else {
                        None
                    }
                })
            });
            if let Some((lvl, elapsed)) = found {
                songs.push((caster, lvl, elapsed));
            } else {
                self.clear_song_effects_of(caster);
            }
        }
        for (caster, lvl, elapsed) in songs {
            let do_heal = elapsed > 0 && elapsed.is_multiple_of(rules::TICKS_PER_SECOND);
            self.pulse_song_of_the_siren(caster, lvl, do_heal);
        }
    }

    /// Per-tick pass for Naga Siren: resolves due Mirror Image splits, pulses active
    /// Song of the Siren auras, and refreshes Eelskin evasion (zero scans when inactive).
    pub(crate) fn tick_naga_siren(&mut self) {
        if !self.naga_siren.splits.is_empty() {
            let mut due = Vec::new();
            self.naga_siren.splits.retain(|split| {
                if self.tick >= split.land_tick {
                    due.push(*split);
                    false
                } else {
                    true
                }
            });
            for split in due {
                self.finish_mirror_image_split(split.caster, usize::from(split.level));
            }
        }
        if !self.naga_siren.illusions.is_empty() {
            self.naga_siren
                .illusions
                .retain(|entry| self.entities.contains(entry.illusion));
        }
        self.tick_active_songs();
        self.update_naga_eelskin();
    }
}
