//! Largo (`npc_dota_hero_largo`) abilities: Catchy Lick, Frogstomp, Croak of Genius,
//! Encore (innate + Shard), and Amphibian Rhapsody (+ Bullbelly Blitz, Hotfeet Hustle,
//! Island Elixir rhythm songs).

use bota_core::heroes::largo::data::{
    LARGO_AMPHIBIAN_RHAPSODY, LARGO_CATCHY_LICK, LARGO_CROAK_OF_GENIUS, LARGO_ENCORE,
    LARGO_FROGSTOMP, LARGO_SONG_DOUBLE_TIME, LARGO_SONG_FIGHT_SONG, LARGO_SONG_GOOD_VIBRATIONS,
};
use bota_core::{Dispel, ModFlags, ModifierKind, StatDelta, rules};
use bota_proto::{AbilityId, DamageKind, EffectId, Fixed, Inflictor, Target, UnitKind, Vec2};

use crate::engine::{Entity, Fnv, StateHash, state_hash};
use crate::game::{CooldownAdjust, Dispel as DispelTarget, DispelPower, Modifier, World};

pub const MAX_LARGO_FROGSTOMPS: usize = 32;
pub const MAX_LARGO_RHAPSODIES: usize = 16;
pub const MAX_LARGO_LICK_CHARGES: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrogstompZone {
    pub caster: Entity,
    pub center: Vec2,
    pub level: u8,
    pub active: bool,
    pub radius: i32,
    pub stomps_left: u8,
    pub interval_ticks: u16,
    pub next_stomp_ticks: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RhapsodyStance {
    pub caster: Entity,
    pub level: u8,
    pub beat_timer: u16,
    pub beat_interval: u16,
    pub grace_ticks: u16,
    pub strummed_this_beat: u8,
    pub first_song_this_beat: Option<AbilityId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LickRunePull {
    pub caster: Entity,
    pub rune: Entity,
    pub start: Vec2,
    pub end: Vec2,
    pub start_tick: u32,
    pub duration: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LickCharge {
    pub unit: Entity,
    pub charges: u8,
    pub max_charges: u8,
    pub restore_ticks: u32,
    pub restore_total: u32,
}

state_hash!(FrogstompZone {
    caster,
    center,
    level,
    active,
    radius,
    stomps_left,
    interval_ticks,
    next_stomp_ticks
});
state_hash!(RhapsodyStance {
    caster,
    level,
    beat_timer,
    beat_interval,
    grace_ticks,
    strummed_this_beat,
    first_song_this_beat
});
state_hash!(LickRunePull {
    caster,
    rune,
    start,
    end,
    start_tick,
    duration
});
state_hash!(LickCharge {
    unit,
    charges,
    max_charges,
    restore_ticks,
    restore_total
});

/// Runtime state for Largo abilities. Contributes zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LargoState {
    pub frogstomps: Vec<FrogstompZone>,
    pub rhapsodies: Vec<RhapsodyStance>,
    pub rune_pulls: Vec<LickRunePull>,
    pub lick_charges: Vec<LickCharge>,
}

impl LargoState {
    pub fn is_empty(&self) -> bool {
        self.frogstomps.is_empty()
            && self.rhapsodies.is_empty()
            && self.rune_pulls.is_empty()
            && self.lick_charges.is_empty()
    }
}

impl StateHash for LargoState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if self.is_empty() {
            return;
        }
        fnv.u8(0x5C);
        self.frogstomps.state_hash(fnv);
        self.rhapsodies.state_hash(fnv);
        self.rune_pulls.state_hash(fnv);
        self.lick_charges.state_hash(fnv);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for LargoState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        let e: Entity = crate::engine::Specimen::high();
        Self {
            rhapsodies: vec![RhapsodyStance {
                caster: e,
                level: 0,
                beat_timer: 3,
                beat_interval: 30,
                grace_ticks: 12,
                strummed_this_beat: 1,
                first_song_this_beat: Some(AbilityId::LARGO_SONG_FIGHT_SONG),
            }],
            frogstomps: vec![FrogstompZone {
                caster: e,
                center: Vec2::ZERO,
                level: 1,
                active: true,
                radius: 350,
                stomps_left: 5,
                interval_ticks: 30,
                next_stomp_ticks: 10,
            }],
            rune_pulls: vec![LickRunePull {
                caster: e,
                rune: e,
                start: Vec2::ZERO,
                end: Vec2::from_ints(100, 0),
                start_tick: 2,
                duration: 9,
            }],
            lick_charges: vec![LickCharge {
                unit: e,
                charges: 1,
                max_charges: 2,
                restore_ticks: 17,
                restore_total: 30,
            }],
        }
    }
}

impl World {
    pub(crate) fn is_largo_song(id: AbilityId) -> bool {
        crate::game::LARGO_SONGS.contains(&id)
    }

    pub(crate) fn is_in_amphibian_rhapsody(&self, entity: Entity) -> bool {
        self.largo.rhapsodies.iter().any(|r| r.caster == entity)
    }

    /// Encore innate buff duration amplification in percent (e.g. `15 + level`).
    pub(crate) fn encore_buff_amp_pct(&self, source: Entity) -> i32 {
        if !self.alive(source)
            || self.wears_illusion(source)
            || self.broken(source)
            || !self.has_ability_or_innate(source, AbilityId::ENCORE)
        {
            return 0;
        }
        self.ab_int(source, &LARGO_ENCORE, "buff_amplification", 0)
    }

    fn encore_has_shard_repeat(&self, caster: Entity) -> bool {
        !self.broken(caster)
            && !self.wears_illusion(caster)
            && self.has_ability_or_innate(caster, AbilityId::ENCORE)
            && self.ab_int(caster, &LARGO_ENCORE, "repeat_buff", 0) > 0
    }

    pub(super) fn encore_repeat(&mut self, caster: Entity, ability: AbilityId, target: Target) {
        let Target::Unit(id) = target else { return };
        let Some(original) = self.of_wire(id) else {
            return;
        };
        if !self.encore_has_shard_repeat(caster)
            || !self.is_real_hero(original)
            || self.team.get(original) != self.team.get(caster)
            || self.push.contains(original)
            || self.held_by_hook(original)
            || self.is_out_of_world(original)
        {
            return;
        }
        let Some(def) =
            bota_core::ability_def(ability).filter(|def| def.aim == bota_proto::Aim::Unit)
        else {
            return;
        };
        let inflictor = Some(Inflictor::Ability(ability));
        let has_buff = self.modifiers.get(original).is_some_and(|mods| {
            mods.active().any(|held| {
                held.source == Some(caster)
                    && held.inflictor == inflictor
                    && held.ticks_left.is_some()
                    && bota_core::effect_def(held.kind.effect_id())
                        .is_some_and(|effect| !effect.harmful)
            })
        });
        if !has_buff {
            return;
        }
        let recipient = if caster == original {
            let range =
                self.ability_cast_range(caster, ability, self.carried_level(caster, ability), true);
            self.nearest_encore_ally(caster, def, range)
        } else {
            Some(caster)
        };
        if let Some(ally) = recipient
            && let Some(hooks) = crate::game::ability_hooks(ability)
        {
            (hooks.on_cast)(self, caster, Target::Unit(crate::game::wire_id(ally)));
        }
    }

    pub(super) fn encore_repeat_item(
        &mut self,
        caster: Entity,
        (item, def): (bota_proto::ItemId, &bota_core::ItemDef),
        target: Target,
    ) {
        if !self.encore_has_shard_repeat(caster) || self.item_wave_c.reflecting {
            return;
        }
        let original = match target {
            Target::Unit(id) => self.of_wire(id),
            Target::None => Some(caster),
            _ => None,
        };
        let Some(original) = original else { return };
        if !self.is_real_hero(original)
            || !self.alive(original)
            || self.team.get(original) != self.team.get(caster)
            || self.push.contains(original)
            || self.held_by_hook(original)
            || self.is_out_of_world(original)
        {
            return;
        }
        let recipient = if caster == original {
            self.nearest_encore_item_ally(caster, def.cast_range)
        } else {
            Some(caster)
        };
        let Some(ally) = recipient else { return };
        let reach = self.reach_of(caster, def.cast_range);
        match def.effect {
            bota_core::UseSpec::SpellShield(bota_core::SpellShieldSpec::Reflect { duration }) => {
                self.dispel(ally, DispelTarget::Debuffs, DispelPower::Basic);
                self.put_modifier(
                    ally,
                    Modifier::new(
                        ModifierKind::EchoShell,
                        Some(caster),
                        Some(Inflictor::Item(item)),
                        Some(duration),
                    ),
                );
            }
            bota_core::UseSpec::SpellShield(bota_core::SpellShieldSpec::Block { duration })
                if original != caster =>
            {
                self.put_modifier(
                    ally,
                    Modifier::new(
                        ModifierKind::SpellBlock,
                        Some(caster),
                        Some(Inflictor::Item(item)),
                        Some(duration),
                    ),
                );
            }
            bota_core::UseSpec::Invisibility(spec) if spec.ally_castable => {
                let _ = self.use_invisibility(
                    caster,
                    item,
                    Target::Unit(crate::game::wire_id(ally)),
                    spec,
                    reach,
                );
            }
            bota_core::UseSpec::StaticCharge => {
                let _ = self.cast_static_charge(
                    caster,
                    Target::Unit(crate::game::wire_id(ally)),
                    reach,
                );
            }
            bota_core::UseSpec::TargetEffect(spec)
                if !spec.ally_grants.is_empty() && matches!(target, Target::Unit(_)) =>
            {
                let _ = self.use_target_effect(
                    caster,
                    item,
                    def,
                    spec,
                    Target::Unit(crate::game::wire_id(ally)),
                );
            }
            _ => {}
        }
    }

    fn nearest_encore_item_ally(&self, caster: Entity, range: i32) -> Option<Entity> {
        let at = self.pos(caster)?;
        let reach = self.reach_of(caster, range);
        self.allies_in_radius(caster, at, reach, false)
            .into_iter()
            .filter(|&ally| {
                ally != caster
                    && self.is_real_hero(ally)
                    && !self.is_escape_boxed(ally)
                    && !self.blocks_ally_targeting(ally)
                    && !self.is_out_of_world(ally)
                    && !self.push.contains(ally)
                    && !self.held_by_hook(ally)
                    && self.within_reach(caster, ally, rules::units(reach))
            })
            .filter_map(|ally| {
                self.pos(ally).map(|pos| {
                    (
                        ally,
                        (pos.x - at.x)
                            .squared_raw()
                            .saturating_add((pos.y - at.y).squared_raw()),
                    )
                })
            })
            .min_by_key(|&(ally, distance)| (distance, ally))
            .map(|(ally, _)| ally)
    }

    fn nearest_encore_ally(
        &self,
        caster: Entity,
        def: &bota_core::AbilityDef,
        range: i32,
    ) -> Option<Entity> {
        let at = self.pos(caster)?;
        self.allies_in_radius(caster, at, self.reach_of(caster, range), false)
            .into_iter()
            .filter(|&ally| {
                self.is_real_hero(ally)
                    && self.aimable(caster, def, ally)
                    && !self.blocks_ally_targeting(ally)
                    && !self.is_out_of_world(ally)
                    && !self.push.contains(ally)
                    && !self.held_by_hook(ally)
                    && self.within_reach(caster, ally, rules::units(self.reach_of(caster, range)))
            })
            .filter_map(|ally| {
                self.pos(ally).map(|pos| {
                    (
                        ally,
                        (pos.x - at.x)
                            .squared_raw()
                            .saturating_add((pos.y - at.y).squared_raw()),
                    )
                })
            })
            .min_by_key(|&(ally, distance)| (distance, ally))
            .map(|(ally, _)| ally)
    }

    pub(crate) fn groovin_stacks(&self, entity: Entity) -> u16 {
        self.modifiers
            .get(entity)
            .and_then(|m| {
                m.active().find_map(|h| match h.kind {
                    ModifierKind::Stacks {
                        effect: EffectId::LARGO_GROOVIN,
                        stacks,
                        ..
                    } => Some(stacks),
                    _ => None,
                })
            })
            .unwrap_or(0)
    }

    pub(crate) fn largo_song_mana_reduction(
        &self,
        entity: Entity,
        id: AbilityId,
        level: u8,
    ) -> i32 {
        if !Self::is_largo_song(id) {
            return 0;
        }
        let stacks = i32::from(self.groovin_stacks(entity));
        if stacks == 0 {
            return 0;
        }
        let idx = usize::from(level.clamp(1, 3) - 1);
        let data = match id {
            AbilityId::LARGO_SONG_FIGHT_SONG => &LARGO_SONG_FIGHT_SONG,
            AbilityId::LARGO_SONG_DOUBLE_TIME => &LARGO_SONG_DOUBLE_TIME,
            _ => &LARGO_SONG_GOOD_VIBRATIONS,
        };
        let per_milli = self
            .ab_val(entity, data, "song_cost_reduction_per_stack", idx)
            .0;
        (i64::from(per_milli) * i64::from(stacks) / 1000) as i32
    }

    // -------------------------------------------------------------------------
    // Q — Catchy Lick
    // -------------------------------------------------------------------------

    pub(crate) fn cast_catchy_lick(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> Option<CooldownAdjust> {
        if self.is_in_amphibian_rhapsody(caster) {
            return None;
        }
        if let Some(rune) = self.lick_rune_target(caster, target) {
            let adjust = self.spend_lick_charge(caster, level)?;
            self.start_lick_rune_pull(caster, rune, level)?;
            return Some(adjust);
        }
        let uc = self.validate_unit_cast(caster, AbilityId::CATCHY_LICK, target, None, false)?;
        let on = uc.target;
        let is_ally = self.team.get(on) == self.team.get(caster);
        if !is_ally
            && self.item_wave_c.reflecting
            && !self.resolve_unit_spell_target(caster, on, AbilityId::CATCHY_LICK, true)
        {
            return Some(CooldownAdjust::None);
        }
        let cd_adjust = self.spend_lick_charge(caster, level)?;
        let polarity = if is_ally {
            DispelTarget::Debuffs
        } else {
            DispelTarget::Buffs
        };
        let dispelled = self.dispel(on, polarity, DispelPower::Basic);
        if dispelled {
            self.refresh_stats_of(on);
            self.grant_catchy_lick_regen(caster, level);
        }
        if is_ally || !self.is_debuff_immune(on) {
            self.pull_catchy_lick_target(caster, on, uc.from, uc.to, is_ally, level);
        }
        if !is_ally {
            let dmg = self.ab_int(caster, &LARGO_CATCHY_LICK, "damage", level);
            let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);
            self.hits.push_back(
                crate::game::Hit::spell(
                    Some(caster),
                    Some(Inflictor::Ability(AbilityId::CATCHY_LICK)),
                    on,
                    dmg,
                    DamageKind::Magical,
                    amp,
                )
                .with_effect(crate::game::HitEffect::CatchyLick { rank: level as u8 }),
            );
        }
        Some(cd_adjust)
    }

    pub(super) fn spend_lick_charge(
        &mut self,
        caster: Entity,
        level: usize,
    ) -> Option<CooldownAdjust> {
        let max = self.ab_int(caster, &LARGO_CATCHY_LICK, "AbilityCharges", level) as u8;
        if max == 0 || self.item_wave_c.reflecting {
            return Some(CooldownAdjust::None);
        }
        let restore = self.ability_cooldown(caster, AbilityId::CATCHY_LICK, (level + 1) as u8);
        self.consume_lick_charge(caster, max, restore)
    }

    pub(super) fn lick_rune_target(&self, caster: Entity, target: Target) -> Option<Entity> {
        let Target::Unit(id) = target else {
            return None;
        };
        let rune = self.of_wire(id)?;
        let side = *self.team.get(caster)?;
        let range = self.ability_cast_range(
            caster,
            AbilityId::CATCHY_LICK,
            self.carried_level(caster, AbilityId::CATCHY_LICK),
            false,
        );
        (self.rune.contains(rune)
            && self.shows(side, rune)
            && !self.rune_is_dragged(rune)
            && self.within_reach(
                caster,
                rune,
                rules::units(self.reach_of(caster, range) + rules::CAST_RANGE_MOTION_BUFFER),
            ))
        .then_some(rune)
    }

    fn start_lick_rune_pull(&mut self, caster: Entity, rune: Entity, level: usize) -> Option<()> {
        let (start, end) = (self.pos(rune)?, self.pos(caster)?);
        let duration = self.ab_ticks(caster, &LARGO_CATCHY_LICK, "pull_duration", level);
        if self.largo.rune_pulls.len() == MAX_LARGO_LICK_CHARGES {
            self.largo.rune_pulls.remove(0);
        }
        if let Some(held) = self.rune.get_mut(rune) {
            held.away = true;
        }
        let end = self.resolve_landing_for(rune, end).at;
        self.largo.rune_pulls.push(LickRunePull {
            caster,
            rune,
            start,
            end,
            start_tick: self.tick,
            duration: duration.max(1),
        });
        Some(())
    }

    fn tick_lick_runes(&mut self) {
        let mut pulls = std::mem::take(&mut self.largo.rune_pulls);
        pulls.retain(|pull| {
            if !self.entities.contains(pull.rune) {
                return false;
            }
            let Some(transform) = self.transform.get_mut(pull.rune) else {
                return false;
            };
            let age = (self.tick - pull.start_tick).min(pull.duration) as i32;
            let duration = pull.duration as i32;
            let lerp = |start: Fixed, end: Fixed| Fixed {
                raw: start.raw
                    + (((i64::from(end.raw) - i64::from(start.raw)) * i64::from(age))
                        / i64::from(duration)) as i32,
            };
            transform.pos = Vec2 {
                x: lerp(pull.start.x, pull.end.x),
                y: lerp(pull.start.y, pull.end.y),
            };
            age < duration
        });
        self.largo.rune_pulls = pulls;
    }

    fn grant_catchy_lick_regen(&mut self, caster: Entity, level: usize) {
        let regen_milli = self
            .ab_val(caster, &LARGO_CATCHY_LICK, "dispel_hp_regen", level)
            .0;
        let dur = self.ab_ticks(caster, &LARGO_CATCHY_LICK, "buff_duration", level);
        self.apply_ability_mod(
            caster,
            ModifierKind::StatMod {
                effect: EffectId::LARGO_CATCHY_LICK_BUFF,
                dispel: Dispel::Basic,
                delta: StatDelta {
                    hp_regen_tenths: (regen_milli / 100) as i16,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
                stackable: false,
            },
            Some(caster),
            AbilityId::CATCHY_LICK,
            Some(dur),
        );
        self.refresh_stats_of(caster);
    }

    fn pull_catchy_lick_target(
        &mut self,
        caster: Entity,
        on: Entity,
        from: Vec2,
        to: Vec2,
        is_ally: bool,
        level: usize,
    ) {
        let key = if is_ally {
            "pull_distance_ally"
        } else {
            "pull_distance"
        };
        let pull_dist = self.ab_int(caster, &LARGO_CATCHY_LICK, key, level);
        let distance = rules::units(pull_dist);
        if from == to {
            return;
        }
        let aim = if to.within(from, distance) {
            from
        } else {
            bota_core::point_ahead(to, bota_core::facing_towards(to, from), distance)
        };
        let duration = self.ab_ticks(caster, &LARGO_CATCHY_LICK, "pull_duration", level);
        self.start_ability_motion(on, caster, AbilityId::CATCHY_LICK, aim, duration, 0);
    }

    fn consume_lick_charge(
        &mut self,
        unit: Entity,
        max_charges: u8,
        restore_total: u32,
    ) -> Option<CooldownAdjust> {
        let restore = restore_total.max(1);
        let idx = if let Some(i) = self.largo.lick_charges.iter().position(|c| c.unit == unit) {
            i
        } else {
            if self.largo.lick_charges.len() >= MAX_LARGO_LICK_CHARGES {
                self.largo.lick_charges.remove(0);
            }
            self.largo.lick_charges.push(LickCharge {
                unit,
                charges: max_charges,
                max_charges,
                restore_ticks: 0,
                restore_total: restore,
            });
            self.largo.lick_charges.len() - 1
        };
        let entry = &mut self.largo.lick_charges[idx];
        entry.max_charges = max_charges;
        entry.restore_total = restore;
        if entry.charges == 0 {
            return None;
        }
        entry.charges -= 1;
        if entry.restore_ticks == 0 && entry.charges < entry.max_charges {
            entry.restore_ticks = restore;
        }
        if entry.charges == 0 {
            Some(CooldownAdjust::Set(entry.restore_ticks))
        } else {
            Some(CooldownAdjust::Set(1))
        }
    }

    // -------------------------------------------------------------------------
    // W — Frogstomp
    // -------------------------------------------------------------------------

    pub(crate) fn cast_frogstomp(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        if self.is_in_amphibian_rhapsody(caster) {
            return false;
        }
        let Some((_, center, _)) =
            self.validate_point_cast(caster, AbilityId::FROGSTOMP, target, None)
        else {
            return false;
        };
        let radius = self.ab_int(caster, &LARGO_FROGSTOMP, "radius", level);
        let total = self.ab_int(caster, &LARGO_FROGSTOMP, "total_ticks", level) as u8;
        let interval = self
            .ab_ticks(caster, &LARGO_FROGSTOMP, "stomp_interval", level)
            .max(1) as u16;
        let delay = self
            .ab_ticks(caster, &LARGO_FROGSTOMP, "delay", level)
            .max(1) as u16;
        if self.largo.frogstomps.len() >= MAX_LARGO_FROGSTOMPS {
            self.largo.frogstomps.remove(0);
        }
        self.largo.frogstomps.push(FrogstompZone {
            caster,
            center,
            level: level as u8,
            active: false,
            radius,
            stomps_left: total,
            interval_ticks: interval,
            next_stomp_ticks: delay,
        });
        true
    }

    fn execute_frogstomp_pulse(&mut self, zone: FrogstompZone) {
        let lvl = usize::from(zone.level);
        let dmg = self.ab_int(zone.caster, &LARGO_FROGSTOMP, "damage_per_stomp", lvl);
        let stun_ticks = self
            .ab_ticks(zone.caster, &LARGO_FROGSTOMP, "stun_duration", lvl)
            .max(1);
        let amp = self.outgoing_spell_amp_bp(Some(zone.caster), DamageKind::Magical);
        for enemy in self.enemies_in_radius(zone.caster, zone.center, zone.radius, true) {
            self.push_spell_hit(
                Some(zone.caster),
                AbilityId::FROGSTOMP,
                enemy,
                dmg,
                DamageKind::Magical,
                amp,
            );
            self.apply_ability_mod(
                enemy,
                ModifierKind::Stunned,
                Some(zone.caster),
                AbilityId::FROGSTOMP,
                Some(stun_ticks),
            );
            self.refresh_stats_of(enemy);
        }
    }

    fn refresh_frogstomp_slow(&mut self, zone: FrogstompZone) {
        let slow = self.ab_int(
            zone.caster,
            &LARGO_FROGSTOMP,
            "slow",
            usize::from(zone.level),
        );
        for enemy in self.enemies_in_radius(zone.caster, zone.center, zone.radius, true) {
            self.apply_ability_mod(
                enemy,
                ModifierKind::StatMod {
                    effect: EffectId::LARGO_FROGSTOMP_SLOW,
                    dispel: Dispel::Basic,
                    delta: StatDelta {
                        move_speed_pct: -(slow as i16),
                        ..StatDelta::ZERO
                    },
                    flags: ModFlags::NONE,
                    stackable: false,
                },
                Some(zone.caster),
                AbilityId::FROGSTOMP,
                Some(2),
            );
            self.refresh_stats_of(enemy);
        }
    }

    // -------------------------------------------------------------------------
    // E — Croak of Genius
    // -------------------------------------------------------------------------

    pub(crate) fn cast_croak_of_genius(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        if self.is_in_amphibian_rhapsody(caster) {
            return false;
        }
        let Some(uc) =
            self.validate_unit_cast(caster, AbilityId::CROAK_OF_GENIUS, target, None, false)
        else {
            return false;
        };
        if self.team.get(uc.target) != self.team.get(caster) {
            return false;
        }
        self.apply_croak_buff(caster, uc.target, level);
        true
    }

    fn apply_croak_buff(&mut self, caster: Entity, recipient: Entity, level: usize) {
        let dur = self.ab_ticks(caster, &LARGO_CROAK_OF_GENIUS, "duration", level);
        self.put_modifier(
            recipient,
            Modifier {
                cached_radius: Some(level as i32),
                ..Modifier::new(
                    ModifierKind::StatMod {
                        effect: EffectId::LARGO_CROAK_OF_GENIUS_BUFF,
                        dispel: Dispel::Basic,
                        delta: StatDelta::ZERO,
                        flags: ModFlags::NONE,
                        stackable: false,
                    },
                    Some(caster),
                    Some(Inflictor::Ability(AbilityId::CROAK_OF_GENIUS)),
                    Some(dur),
                )
            },
        );
        self.refresh_stats_of(recipient);
    }

    pub(crate) fn on_mana_spent_largo(&mut self, spender: Entity, mana_spent: i32) {
        let reduction = self.ab_ticks(spender, &LARGO_CROAK_OF_GENIUS, "duration_reduction", 0);
        if mana_spent <= 0 {
            return;
        }
        let Some(mods) = self.modifiers.get_mut(spender) else {
            return;
        };
        let mut changed = false;
        for held in mods.0.iter_mut().filter(|h| h.ticks_left != Some(0)) {
            if held.kind.effect_id() == EffectId::LARGO_CROAK_OF_GENIUS_BUFF
                && let Some(ref mut left) = held.ticks_left
            {
                *left = left.saturating_sub(reduction);
                changed = true;
            }
        }
        if changed {
            self.refresh_stats_of(spender);
        }
    }

    pub(crate) fn on_damage_largo(&mut self, felt: &[crate::game::Landed]) {
        for hit in felt {
            let Some(source) = hit.source else { continue };
            if hit.amount <= 0 || hit.removal || hit.reflected {
                continue;
            }
            if hit.fatal
                && let crate::game::HitEffect::CatchyLick { rank } = hit.effect
                && self.alive(source)
            {
                self.grant_catchy_lick_regen(source, usize::from(rank));
            }
            if hit.spell_amp_eligible() && self.team.get(source) != self.team.get(hit.target) {
                self.on_spell_damage_largo(source, hit.target, hit.amount, hit.inflictor);
            }
        }
    }

    pub(super) fn croak_reverb_health_bonus(&self, victim: Entity, modifier: &Modifier) -> i32 {
        if modifier.kind.effect_id() != EffectId::LARGO_CROAK_OF_GENIUS_DEBUFF {
            return 0;
        }
        let pct = modifier.cached_radius.unwrap_or(0);
        let hp = self
            .stats
            .get(victim)
            .map_or(0, |stats| stats.max_hp.to_int());
        hp.saturating_mul(pct) / 100
    }

    fn on_spell_damage_largo(
        &mut self,
        attacker: Entity,
        victim: Entity,
        dealt: i32,
        inflictor: Option<Inflictor>,
    ) {
        if dealt <= 0 || inflictor == Some(Inflictor::Ability(AbilityId::CROAK_OF_GENIUS)) {
            return;
        }
        let Some((caster, level)) = self.modifiers.get(attacker).and_then(|m| {
            m.active().find_map(|h| {
                (h.kind.effect_id() == EffectId::LARGO_CROAK_OF_GENIUS_BUFF).then(|| {
                    (
                        h.source.unwrap_or(attacker),
                        h.cached_radius.unwrap_or(0).max(0) as usize,
                    )
                })
            })
        }) else {
            return;
        };
        let max_dist = self.ab_int(caster, &LARGO_CROAK_OF_GENIUS, "max_distance", level);
        if let (Some(ap), Some(vp)) = (self.pos(attacker), self.pos(victim))
            && !ap.within(vp, rules::units(max_dist))
        {
            return;
        }
        let pct = self.ab_int(caster, &LARGO_CROAK_OF_GENIUS, "damage_portion_pct", level);
        let dur_secs = self
            .ab_int(caster, &LARGO_CROAK_OF_GENIUS, "damage_duration", level)
            .max(1);
        let per_sec = ((i64::from(dealt) * i64::from(pct) / 100) as i32 / dur_secs).max(1);
        let hp_pct = self.ab_int(caster, &LARGO_CROAK_OF_GENIUS, "damage_hp_pct", level);
        let duration = dur_secs as u32 * rules::TICKS_PER_SECOND;
        self.put_modifier(
            victim,
            Modifier {
                cached_radius: Some(hp_pct),
                ..Modifier::new(
                    ModifierKind::Periodic {
                        effect: EffectId::LARGO_CROAK_OF_GENIUS_DEBUFF,
                        dispel: Dispel::Basic,
                        delta: StatDelta::ZERO,
                        flags: ModFlags::NONE,
                        interval_ticks: rules::TICKS_PER_SECOND as u16,
                        amount: per_sec,
                        kind: DamageKind::Magical,
                        is_heal: false,
                        lethal: true,
                        since: self.tick,
                    },
                    Some(caster),
                    Some(Inflictor::Ability(AbilityId::CROAK_OF_GENIUS)),
                    Some(duration),
                )
            },
        );
    }

    // -------------------------------------------------------------------------
    // R — Amphibian Rhapsody & 3 Rhythm Songs
    // -------------------------------------------------------------------------

    pub(crate) fn toggle_amphibian_rhapsody(&mut self, caster: Entity, level: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        if self.is_in_amphibian_rhapsody(caster) {
            self.end_amphibian_rhapsody(caster);
            return true;
        }
        let interval = self
            .ab_ticks(caster, &LARGO_AMPHIBIAN_RHAPSODY, "rhythm_interval", level)
            .max(1) as u16;
        let grace = self
            .ab_ticks(
                caster,
                &LARGO_AMPHIBIAN_RHAPSODY,
                "rhythm_grace_period",
                level,
            )
            .max(1) as u16;
        self.apply_ability_mod(
            caster,
            ModifierKind::StatMod {
                effect: EffectId::LARGO_AMPHIBIAN_RHAPSODY,
                dispel: Dispel::No,
                delta: StatDelta::ZERO,
                flags: ModFlags::DISARMED,
                stackable: false,
            },
            Some(caster),
            AbilityId::AMPHIBIAN_RHAPSODY,
            None,
        );
        if self.largo.rhapsodies.len() >= MAX_LARGO_RHAPSODIES {
            self.end_amphibian_rhapsody(self.largo.rhapsodies[0].caster);
        }
        self.largo.rhapsodies.push(RhapsodyStance {
            caster,
            level: level as u8,
            beat_timer: grace,
            beat_interval: interval,
            grace_ticks: grace,
            strummed_this_beat: 0,
            first_song_this_beat: None,
        });
        if let Some(book) = self.abilities.get_mut(caster) {
            let r_lvl = (level + 1) as u8;
            for slot in &mut book.slots {
                if Self::is_largo_song(slot.id) {
                    slot.level = r_lvl;
                }
            }
        }
        self.refresh_stats_of(caster);
        true
    }

    pub(crate) fn end_amphibian_rhapsody(&mut self, caster: Entity) {
        self.largo.rhapsodies.retain(|r| r.caster != caster);
        let removed =
            self.remove_modifiers_where(caster, crate::game::RemovalReason::Expired, |h| {
                h.kind.effect_id() == EffectId::LARGO_AMPHIBIAN_RHAPSODY
            });
        if removed > 0 {
            self.refresh_stats_of(caster);
        }
    }

    fn set_groovin_stacks(&mut self, caster: Entity, level: usize, stacks: u16) {
        self.remove_modifiers_where(caster, crate::game::RemovalReason::Replaced, |h| {
            h.kind.effect_id() == EffectId::LARGO_GROOVIN
        });
        if stacks == 0 {
            self.refresh_stats_of(caster);
            return;
        }
        let max_stacks = self.ab_int(caster, &LARGO_AMPHIBIAN_RHAPSODY, "max_stacks", level) as u16;
        let armor_per = self.ab_int(caster, &LARGO_AMPHIBIAN_RHAPSODY, "armor_per_stack", level);
        let linger = self.ab_ticks(caster, &LARGO_AMPHIBIAN_RHAPSODY, "stack_duration", level);
        self.apply_ability_mod(
            caster,
            ModifierKind::Stacks {
                effect: EffectId::LARGO_GROOVIN,
                dispel: Dispel::No,
                stacks: stacks.min(max_stacks.max(1)),
                max_stacks: max_stacks.max(1),
                per_stack: StatDelta {
                    armor_tenths: (armor_per * 10) as i16,
                    ..StatDelta::ZERO
                },
            },
            Some(caster),
            AbilityId::AMPHIBIAN_RHAPSODY,
            Some(linger),
        );
        self.refresh_stats_of(caster);
    }

    pub(crate) fn cast_largo_song(&mut self, caster: Entity, song: AbilityId) -> bool {
        let Some(r_idx) = self
            .largo
            .rhapsodies
            .iter()
            .position(|r| r.caster == caster)
        else {
            return false;
        };
        let stance = self.largo.rhapsodies[r_idx];
        let lvl = usize::from(stance.level);
        let double_song = self.ab_int(caster, &LARGO_AMPHIBIAN_RHAPSODY, "double_song", lvl) > 0;
        let max_per_beat = if double_song { 2 } else { 1 };
        let on_beat = stance.beat_timer <= stance.grace_ticks * 2;
        if !on_beat
            || stance.strummed_this_beat >= max_per_beat
            || stance.first_song_this_beat == Some(song)
        {
            return true;
        }
        let is_double_strum = stance.strummed_this_beat == 1 && double_song;
        {
            let st = &mut self.largo.rhapsodies[r_idx];
            st.strummed_this_beat += 1;
            if st.first_song_this_beat.is_none() {
                st.first_song_this_beat = Some(song);
            }
        }
        let next = self.groovin_stacks(caster).saturating_add(1);
        self.set_groovin_stacks(caster, lvl, next);
        let stacks = self.groovin_stacks(caster);
        let Some(pos) = self.pos(caster) else {
            return true;
        };
        let radius = self.ab_int(caster, &LARGO_AMPHIBIAN_RHAPSODY, "radius", lvl);
        match song {
            AbilityId::LARGO_SONG_FIGHT_SONG => {
                self.apply_fight_song(caster, pos, radius, lvl);
            }
            AbilityId::LARGO_SONG_DOUBLE_TIME => self.apply_double_time(caster, pos, radius, lvl),
            AbilityId::LARGO_SONG_GOOD_VIBRATIONS => {
                self.apply_good_vibrations(caster, pos, radius, lvl)
            }
            _ => {}
        }
        if is_double_strum
            && (song == AbilityId::LARGO_SONG_FIGHT_SONG
                || stance.first_song_this_beat == Some(AbilityId::LARGO_SONG_FIGHT_SONG))
        {
            let bonus = self.ab_int(caster, &LARGO_SONG_FIGHT_SONG, "damage_per_stack", lvl)
                * i32::from(stacks);
            self.fight_song_damage(caster, pos, radius, bonus);
        }
        true
    }

    fn apply_fight_song(&mut self, caster: Entity, pos: Vec2, radius: i32, lvl: usize) {
        let burst = self.ab_int(caster, &LARGO_SONG_FIGHT_SONG, "burst_damage", lvl);
        self.fight_song_damage(caster, pos, radius, burst);
        let spell_amp = self.ab_int(caster, &LARGO_SONG_FIGHT_SONG, "spell_amp_bonus", lvl);
        let dur = self.ab_ticks(caster, &LARGO_SONG_FIGHT_SONG, "battle_burst_duration", lvl);
        for ally in self.allies_in_radius(caster, pos, radius, true) {
            if self.kind.get(ally) != Some(&UnitKind::Hero) {
                continue;
            }
            self.put_modifier(
                ally,
                Modifier {
                    cached_radius: Some(lvl as i32),
                    ..Modifier::new(
                        ModifierKind::StatMod {
                            effect: EffectId::LARGO_FIGHT_SONG_BUFF,
                            dispel: Dispel::Basic,
                            delta: StatDelta {
                                spell_amp_pct: spell_amp as i16,
                                ..StatDelta::ZERO
                            },
                            flags: ModFlags::NONE,
                            stackable: false,
                        },
                        Some(caster),
                        Some(Inflictor::Ability(AbilityId::LARGO_SONG_FIGHT_SONG)),
                        Some(dur),
                    )
                },
            );
            self.refresh_stats_of(ally);
        }
    }

    fn fight_song_damage(&mut self, caster: Entity, pos: Vec2, radius: i32, damage: i32) {
        if damage <= 0 {
            return;
        }
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);
        for enemy in self.enemies_in_radius(caster, pos, radius, true) {
            self.push_spell_hit(
                Some(caster),
                AbilityId::LARGO_SONG_FIGHT_SONG,
                enemy,
                damage,
                DamageKind::Magical,
                amp,
            );
        }
    }

    fn apply_double_time(&mut self, caster: Entity, pos: Vec2, radius: i32, lvl: usize) {
        let ms_pct = self.ab_int(
            caster,
            &LARGO_SONG_DOUBLE_TIME,
            "movespeed_bonus_burst",
            lvl,
        );
        let dur = self.ab_ticks(
            caster,
            &LARGO_SONG_DOUBLE_TIME,
            "movement_burst_duration",
            lvl,
        );
        let sr_dur = self.ab_ticks(
            caster,
            &LARGO_SONG_DOUBLE_TIME,
            "slow_resistance_burst_duration",
            lvl,
        );
        for ally in self.allies_in_radius(caster, pos, radius, true) {
            self.apply_ability_mod(
                ally,
                ModifierKind::StatMod {
                    effect: EffectId::LARGO_DOUBLE_TIME_BUFF,
                    dispel: Dispel::Basic,
                    delta: StatDelta {
                        move_speed_pct: ms_pct as i16,
                        ..StatDelta::ZERO
                    },
                    flags: ModFlags::NONE,
                    stackable: false,
                },
                Some(caster),
                AbilityId::LARGO_SONG_DOUBLE_TIME,
                Some(dur),
            );
            self.put_modifier(
                ally,
                Modifier {
                    cached_radius: Some(lvl as i32),
                    ..Modifier::new(
                        ModifierKind::StatMod {
                            effect: EffectId::LARGO_DOUBLE_TIME_SLOWRES,
                            dispel: Dispel::Basic,
                            delta: StatDelta::ZERO,
                            flags: ModFlags::NONE,
                            stackable: false,
                        },
                        Some(caster),
                        Some(Inflictor::Ability(AbilityId::LARGO_SONG_DOUBLE_TIME)),
                        Some(sr_dur),
                    )
                },
            );
            self.refresh_stats_of(ally);
        }
    }

    fn apply_good_vibrations(&mut self, caster: Entity, pos: Vec2, radius: i32, lvl: usize) {
        let heal_amt = self.ab_int(caster, &LARGO_SONG_GOOD_VIBRATIONS, "heal_burst", lvl);
        for ally in self.allies_in_radius(caster, pos, radius, true) {
            if self.kind.get(ally) != Some(&UnitKind::Hero) {
                continue;
            }
            let healed = super::restoration::heal(
                ally,
                Fixed::from_int(heal_amt),
                None,
                &self.stats,
                &mut self.health,
                &mut self.modifiers,
            );
            if healed > Fixed::ZERO {
                self.tell_healed(
                    (
                        caster,
                        Inflictor::Ability(AbilityId::LARGO_SONG_GOOD_VIBRATIONS),
                    ),
                    ally,
                    healed.to_int(),
                    0,
                );
            }
        }
    }

    pub(crate) fn on_attack_landed_largo(&mut self, by: Entity, on: Entity, dealt: i32) {
        if dealt <= 0 || self.structure(on) || self.kind.get(on) == Some(&UnitKind::Ward) {
            return;
        }
        let Some((caster, level)) = self.modifiers.get(by).and_then(|m| {
            m.active().find_map(|h| {
                (h.kind.effect_id() == EffectId::LARGO_FIGHT_SONG_BUFF).then(|| {
                    (
                        h.source.unwrap_or(by),
                        h.cached_radius.unwrap_or(0).max(0) as usize,
                    )
                })
            })
        }) else {
            return;
        };
        let bonus_pct = self.ab_int(caster, &LARGO_SONG_FIGHT_SONG, "magic_damage_bonus", level);
        let extra = (i64::from(dealt) * i64::from(bonus_pct) / 100) as i32;
        if extra > 0 {
            let amp = self.outgoing_spell_amp_bp(Some(by), DamageKind::Magical);
            self.push_spell_hit(
                Some(by),
                AbilityId::LARGO_SONG_FIGHT_SONG,
                on,
                extra,
                DamageKind::Magical,
                amp,
            );
        }
    }

    // -------------------------------------------------------------------------
    // Per-tick (split cleanly <= 70 LOC each) & Teardown
    // -------------------------------------------------------------------------

    pub(crate) fn tick_largo(&mut self) {
        if self.largo.is_empty() {
            return;
        }
        self.tick_largo_charges_and_frogstomps();
        self.tick_lick_runes();
        self.tick_largo_rhapsodies();
    }

    fn tick_largo_charges_and_frogstomps(&mut self) {
        for ch in &mut self.largo.lick_charges {
            if ch.charges < ch.max_charges && ch.restore_ticks > 0 {
                ch.restore_ticks -= 1;
                if ch.restore_ticks == 0 {
                    ch.charges += 1;
                    if ch.charges < ch.max_charges {
                        ch.restore_ticks = ch.restore_total;
                    }
                }
            }
        }
        if self.largo.frogstomps.is_empty() {
            return;
        }
        let mut zones = std::mem::take(&mut self.largo.frogstomps);
        let mut kept = Vec::with_capacity(zones.len());
        for mut z in zones.drain(..) {
            if z.stomps_left == 0 {
                continue;
            }
            z.next_stomp_ticks = z.next_stomp_ticks.saturating_sub(1);
            if z.next_stomp_ticks == 0 {
                self.execute_frogstomp_pulse(z);
                z.active = true;
                z.stomps_left -= 1;
                z.next_stomp_ticks = z.interval_ticks;
            }
            if z.active {
                self.refresh_frogstomp_slow(z);
            }
            if z.stomps_left > 0 {
                kept.push(z);
            }
        }
        self.largo.frogstomps = kept;
    }

    fn tick_largo_rhapsodies(&mut self) {
        if self.largo.rhapsodies.is_empty() {
            return;
        }
        let mut list = std::mem::take(&mut self.largo.rhapsodies);
        let mut kept = Vec::with_capacity(list.len());
        for mut rh in list.drain(..) {
            if !self.alive(rh.caster) {
                continue;
            }
            rh.beat_timer += 1;
            if rh.beat_timer >= rh.beat_interval {
                rh.beat_timer = 0;
                if rh.strummed_this_beat == 0 {
                    let cur = self.groovin_stacks(rh.caster);
                    if cur > 0 {
                        self.set_groovin_stacks(rh.caster, usize::from(rh.level), cur - 1);
                    }
                }
                rh.strummed_this_beat = 0;
                rh.first_song_this_beat = None;
            }
            self.pulse_groovin_ally_armor(rh.caster, usize::from(rh.level));
            kept.push(rh);
        }
        self.largo.rhapsodies = kept;
    }

    fn pulse_groovin_ally_armor(&mut self, caster: Entity, lvl: usize) {
        let ally_pct = self.ab_int(caster, &LARGO_AMPHIBIAN_RHAPSODY, "armor_ally_pct", lvl);
        let stacks = i32::from(self.groovin_stacks(caster));
        if ally_pct <= 0 || stacks <= 0 {
            return;
        }
        let Some(pos) = self.pos(caster) else {
            return;
        };
        let armor_per = self.ab_int(caster, &LARGO_AMPHIBIAN_RHAPSODY, "armor_per_stack", lvl);
        let ally_armor_tenths = (armor_per * stacks * 10 * ally_pct / 100) as i16;
        let radius = self.ab_int(caster, &LARGO_AMPHIBIAN_RHAPSODY, "radius", lvl);
        for ally in self.allies_in_radius(caster, pos, radius, false) {
            self.apply_ability_mod(
                ally,
                ModifierKind::StatMod {
                    effect: EffectId::LARGO_GROOVIN_ALLY_ARMOR,
                    dispel: Dispel::No,
                    delta: StatDelta {
                        armor_tenths: ally_armor_tenths,
                        ..StatDelta::ZERO
                    },
                    flags: ModFlags::NONE,
                    stackable: false,
                },
                Some(caster),
                AbilityId::AMPHIBIAN_RHAPSODY,
                Some(15),
            );
            self.refresh_stats_of(ally);
        }
    }

    pub(crate) fn teardown_largo(&mut self, entity: Entity, full: bool) {
        self.end_amphibian_rhapsody(entity);
        self.largo
            .rune_pulls
            .retain(|r| r.rune != entity && (!full || r.caster != entity));
        if full {
            self.largo.frogstomps.retain(|f| f.caster != entity);
            self.largo.lick_charges.retain(|c| c.unit != entity);
            self.remove_modifiers_where(entity, crate::game::RemovalReason::Teardown, |h| {
                matches!(
                    h.kind.effect_id(),
                    EffectId::LARGO_GROOVIN
                        | EffectId::LARGO_CROAK_OF_GENIUS_BUFF
                        | EffectId::LARGO_CATCHY_LICK_BUFF
                )
            });
        }
    }
}
