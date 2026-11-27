//! Lycan (`npc_dota_hero_lycan`) abilities: Summon Wolves, Howl, Feral Impulse,
//! Wolf Bite (Scepter), Pack Hunter (innate), and Shapeshift.

use bota_core::heroes::lycan::LYCAN_WOLF_UNITS;
use bota_core::heroes::lycan::data::{
    LYCAN_FERAL_IMPULSE, LYCAN_HOWL, LYCAN_PACK_HUNTER, LYCAN_SHAPESHIFT, LYCAN_SUMMON_WOLVES,
    LYCAN_SUMMON_WOLVES_CRITICAL_STRIKE as LYCAN_WOLF_CRIPPLE,
    LYCAN_SUMMON_WOLVES_HIGHTAIL as LYCAN_WOLF_HIGHTAIL,
    LYCAN_SUMMON_WOLVES_INVISIBILITY as LYCAN_WOLF_INVISIBILITY,
};
use bota_core::{Dispel, ModFlags, ModifierKind, Odds, StatDelta, rules};
use bota_proto::{AbilityId, DamageKind, EffectId, Fixed, Inflictor, Target, UnitKind, Vec2};

use crate::engine::Entity;
use crate::game::{
    AbilityBook, AbilityState, Hit, Modifier, PseudoRandom, Purpose, RemovalReason, StatBonus,
    Stats, World, wire_id,
};

/// Hard per-owner cap on active Lycan Summon Wolves.
pub(crate) const MAX_LYCAN_WOLVES_PER_OWNER: usize = 4;

/// Aura linger duration for Feral Impulse and Shapeshift speed (0.5s = 15 ticks).
const LYCAN_AURA_LINGER_TICKS: u32 = 15;

pub(super) fn apply_lycan_form<'a>(
    stats: &mut Stats,
    active: impl Iterator<Item = &'a Modifier>,
    night: bool,
    pace_scale_bp: i32,
) {
    let mut form = None;
    for held in active {
        let effect = held.kind.effect_id();
        match effect {
            EffectId::LYCAN_WOLF_HIGHTAIL => {
                let speed = LYCAN_WOLF_HIGHTAIL.value("min_movespeed").first().int();
                stats.move_speed = stats.move_speed.max(rules::units(speed));
            }
            EffectId::SHAPESHIFT | EffectId::WOLF_BITE => form = Some(held),
            EffectId::SHAPESHIFT_SPEED if form.is_none() => form = Some(held),
            _ => {}
        }
    }
    let Some(form) = form else { return };
    let level = form.cached_radius.unwrap_or(0) as usize;
    let effect = form.kind.effect_id();
    let speed = LYCAN_SHAPESHIFT.value("speed").at(level).int();
    stats.move_speed = stats
        .move_speed
        .max(Fixed::from_ratio(speed * pace_scale_bp, rules::NOMINAL_BP));
    if effect == EffectId::SHAPESHIFT_SPEED {
        return;
    }
    stats.max_hp += rules::units(LYCAN_SHAPESHIFT.value("health_bonus").at(level).int());
    if night {
        stats.vision += rules::units(LYCAN_SHAPESHIFT.value("bonus_night_vision").at(level).int());
    }
    if effect == EffectId::WOLF_BITE {
        stats.attack_range = rules::units(
            bota_core::heroes::lycan::data::LYCAN_WOLF_BITE
                .value("attack_range")
                .first()
                .int(),
        );
        stats.projectile_speed = None;
    }
}

impl World {
    pub(super) fn apply_shapeshift_crit(
        &mut self,
        attacker: Entity,
        boost: &mut super::strike::Boost,
    ) {
        if let Some(ss_lvl) = self.modifiers.get(attacker).and_then(|m| {
            m.active().find_map(|h| {
                matches!(
                    h.kind.effect_id(),
                    bota_proto::EffectId::SHAPESHIFT
                        | bota_proto::EffectId::SHAPESHIFT_SPEED
                        | bota_proto::EffectId::WOLF_BITE
                )
                .then_some(h.cached_radius.unwrap_or(0).max(0) as usize)
            })
        }) {
            let ss_data = &bota_core::heroes::lycan::data::LYCAN_SHAPESHIFT;
            let chance = ss_data.value("crit_chance").at(ss_lvl).int().clamp(0, 100) as u8;
            let mult = ss_data.value("crit_multiplier").at(ss_lvl).int();
            if chance > 0 && mult > 100 {
                let odds = Odds::percent(chance);
                let rng = &self.rng;
                let bank = self.prd.get_or_insert_with(attacker, Default::default);
                let prd = bank.crit.at(7, || {
                    PseudoRandom::new(rng.for_unit(Purpose::Crit, wire_id(attacker), 7))
                });
                if prd.roll(odds) {
                    if mult > boost.crit_pct {
                        boost.crit_pct = mult;
                    }
                    boost.critical = true;
                }
            }
        }
    }

    fn lycan_heal_with_restoration(
        &mut self,
        source: Entity,
        ability: AbilityId,
        target: Entity,
        amount: Fixed,
    ) {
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
                (source, Inflictor::Ability(ability)),
                target,
                healed.to_int(),
                0,
            );
        }
    }

    fn wolf_bite_owner(&self, unit: Entity) -> Option<Entity> {
        self.modifiers.get(unit)?.active().find_map(|held| {
            (held.kind.effect_id() == EffectId::WOLF_BITE)
                .then_some(held.source)
                .flatten()
        })
    }

    fn dominated_owner(&self, unit: Entity) -> Option<Entity> {
        self.modifiers.get(unit)?.active().find_map(|held| {
            matches!(held.kind, ModifierKind::Dominated { .. })
                .then_some(held.source)
                .flatten()
        })
    }

    fn lycan_controlled_owner(&self, unit: Entity) -> Entity {
        let controller = self
            .illusion
            .get(unit)
            .map(|illusion| illusion.owner())
            .or_else(|| {
                self.timed_summons
                    .0
                    .iter()
                    .find(|s| s.entity == unit)
                    .map(|s| s.owner)
            })
            .or_else(|| self.dominated_owner(unit))
            .unwrap_or(unit);
        self.wolf_bite_owner(controller).unwrap_or(controller)
    }

    fn lycan_owned_units(&self, owner: Entity) -> Vec<Entity> {
        let mut units = self.illusion_family(owner);
        let summons = self
            .timed_summons
            .0
            .iter()
            .filter(|summon| summon.owner == owner && self.alive(summon.entity));
        units.extend(summons.map(|summon| summon.entity));
        units.extend(
            self.entities
                .iter()
                .filter(|&unit| self.alive(unit) && self.dominated_owner(unit) == Some(owner)),
        );
        units
    }

    pub(crate) fn clear_lycan_state(&mut self, caster: Entity, full: bool) {
        self.despawn_lycan_wolves(caster);
        if !full
            || !(self.has_ability_slot(caster, AbilityId::SHAPESHIFT)
                || self.has_ability_slot(caster, AbilityId::FERAL_IMPULSE))
        {
            return;
        }
        let units: Vec<_> = self.entities.iter().collect();
        for unit in units {
            if self.remove_modifiers_where(unit, RemovalReason::Teardown, |held| {
                held.source == Some(caster)
                    && matches!(
                        held.kind.effect_id(),
                        EffectId::WOLF_BITE | EffectId::SHAPESHIFT_SPEED | EffectId::FERAL_IMPULSE
                    )
            }) > 0
            {
                self.refresh_stats_of(unit);
            }
        }
    }

    fn despawn_lycan_wolves(&mut self, owner: Entity) {
        let mut wolves = Vec::new();
        self.timed_summons.0.retain(|summon| {
            if summon.owner == owner && summon.ability == AbilityId::SUMMON_WOLVES {
                wolves.push(summon.entity);
                false
            } else {
                true
            }
        });
        for wolf in wolves {
            self.despawn(wolf);
        }
    }

    /// Q — Summon Wolves: replaces previous wolves and spawns bounded controllable Wolf summons
    /// (scaling HP, damage and BAT by rank; Shard grants an extra wolf and Hightail).
    pub(crate) fn cast_summon_wolves(&mut self, caster: Entity, level: usize) -> bool {
        let Some(from) = self.pos(caster).filter(|_| self.alive(caster)) else {
            return false;
        };
        let lvl = level.min(3);
        self.despawn_lycan_wolves(caster);
        let count = self
            .ab_int(caster, &LYCAN_SUMMON_WOLVES, "wolf_count", lvl)
            .clamp(1, MAX_LYCAN_WOLVES_PER_OWNER as i32) as usize;
        for i in 0..count {
            let offset_x = (i as i32 - (count as i32 - 1) / 2) * 80;
            let raw = Vec2 {
                x: from.x + rules::units(offset_x),
                y: from.y + rules::units(80),
            };
            let pos = self.resolve_landing_for(caster, raw).at;
            self.spawn_single_wolf(caster, lvl, pos);
        }
        true
    }

    fn spawn_single_wolf(&mut self, caster: Entity, lvl: usize, pos: Vec2) {
        let dur = self
            .ab_ticks(caster, &LYCAN_SUMMON_WOLVES, "wolf_duration", lvl)
            .max(1);
        let target_hp = self.ab_int(caster, &LYCAN_SUMMON_WOLVES, "wolf_hp", lvl);
        let target_dmg = self.ab_int(caster, &LYCAN_SUMMON_WOLVES, "wolf_damage", lvl);
        let def = &LYCAN_WOLF_UNITS[lvl];
        let wolf = self.spawn_timed_summon(
            caster,
            AbilityId::SUMMON_WOLVES,
            def,
            pos,
            dur,
            None,
            MAX_LYCAN_WOLVES_PER_OWNER,
        );
        let extra_hp = (target_hp - def.max_hp).max(0);
        let extra_dmg = (target_dmg - def.damage).max(0);
        if extra_hp > 0 || extra_dmg > 0 {
            self.stat_bonus.insert(
                wolf,
                StatBonus {
                    max_hp: extra_hp,
                    damage: extra_dmg,
                },
            );
        }
        self.configure_lycan_wolf(caster, wolf, lvl, dur);
        self.refresh_stats_of(wolf);
        self.fill_pools(wolf);
    }

    fn configure_lycan_wolf(&mut self, caster: Entity, wolf: Entity, level: usize, duration: u32) {
        self.apply_ability_mod(
            wolf,
            lycan_buff(EffectId::LYCAN_WOLF, ModFlags::NONE),
            Some(caster),
            AbilityId::SUMMON_WOLVES,
            Some(duration),
        );
        let mut book = AbilityBook::default();
        if level >= 2 {
            book.slots
                .push(wolf_ability(AbilityId::LYCAN_WOLF_INVISIBILITY));
        }
        if level >= 3 {
            book.slots.push(wolf_ability(AbilityId::LYCAN_WOLF_CRIPPLE));
        }
        if self.has_bonus_key(caster, "special_bonus_shard") {
            book.slots
                .push(wolf_ability(AbilityId::LYCAN_WOLF_HIGHTAIL));
        }
        if !book.slots.is_empty() {
            self.abilities.insert(wolf, book);
        }
        self.restore_lycan_wolf_invisibility(wolf);
    }

    pub(crate) fn cast_wolf_hightail(&mut self, wolf: Entity, _level: usize) -> bool {
        let data = &LYCAN_WOLF_HIGHTAIL;
        self.apply_ability_mod(
            wolf,
            ModifierKind::StatMod {
                effect: EffectId::LYCAN_WOLF_HIGHTAIL,
                dispel: Dispel::No,
                flags: ModFlags::PHASED.and(ModFlags::UNBOUNDED_SPEED),
                stackable: false,
                delta: StatDelta {
                    evasion_pct: data.value("evasion").first().int() as i16,
                    attack_speed: data.value("bonus_attack_speed").first().int() as i16,
                    ..StatDelta::ZERO
                },
            },
            Some(wolf),
            AbilityId::LYCAN_WOLF_HIGHTAIL,
            Some(data.value("duration").first().secs().ticks()),
        );
        self.break_lycan_wolf_invisibility(wolf);
        self.refresh_stats_of(wolf);
        true
    }

    fn restore_lycan_wolf_invisibility(&mut self, wolf: Entity) {
        if self.alive(wolf) && self.has_ability_slot(wolf, AbilityId::LYCAN_WOLF_INVISIBILITY) {
            self.apply_ability_mod(
                wolf,
                lycan_buff(EffectId::LYCAN_WOLF_INVIS, ModFlags::INVISIBLE),
                Some(wolf),
                AbilityId::LYCAN_WOLF_INVISIBILITY,
                None,
            );
            self.refresh_stats_of(wolf);
        }
    }

    pub(crate) fn break_lycan_wolf_invisibility(&mut self, wolf: Entity) {
        if self.carried_level(wolf, AbilityId::LYCAN_WOLF_INVISIBILITY) == 0 {
            return;
        }
        self.remove_modifiers_where(wolf, RemovalReason::Consumed, |held| {
            held.kind.effect_id() == EffectId::LYCAN_WOLF_INVIS
        });
        let fade = LYCAN_WOLF_INVISIBILITY
            .value("fade_delay")
            .first()
            .secs()
            .ticks();
        self.apply_ability_mod(
            wolf,
            lycan_buff(EffectId::LYCAN_WOLF_FADE, ModFlags::NONE),
            Some(wolf),
            AbilityId::LYCAN_WOLF_INVISIBILITY,
            Some(fade),
        );
        self.refresh_stats_of(wolf);
    }

    pub(super) fn lycan_modifier_expired(&mut self, unit: Entity, held: &Modifier) {
        match held.kind.effect_id() {
            EffectId::LYCAN_WOLF_FADE => self.restore_lycan_wolf_invisibility(unit),
            EffectId::SHAPESHIFT_TRANSFORM if self.alive(unit) => {
                self.finish_shapeshift(unit, held.cached_radius.unwrap_or(0) as usize);
            }
            _ => {}
        }
    }

    /// W — Howl: reduces enemy armor and attack damage (global at Night; within 2000u of Lycan
    /// and his wolves during Day). Debuff attaches unconditionally (dormant under BKB in 7.42).
    pub(crate) fn cast_howl(&mut self, caster: Entity, level: usize) -> bool {
        let Some(pos) = self.pos(caster).filter(|_| self.alive(caster)) else {
            return false;
        };
        let dur = self.ab_ticks(caster, &LYCAN_HOWL, "howl_duration", level);
        let dmg_red = self.ab_int(caster, &LYCAN_HOWL, "attack_damage_reduction", level);
        let total_red =
            self.ab_int(caster, &LYCAN_HOWL, "total_attack_damage_reduction", level) > 0;
        let armor = self.ab_int(caster, &LYCAN_HOWL, "armor", level);
        let radius = self.ab_int(caster, &LYCAN_HOWL, "radius", level);
        let delta = if total_red {
            StatDelta {
                armor_tenths: -(armor * 10) as i16,
                outgoing_damage_pct: -(dmg_red as i16),
                ..StatDelta::ZERO
            }
        } else {
            StatDelta {
                armor_tenths: -(armor * 10) as i16,
                damage_pct: -(dmg_red as i16),
                ..StatDelta::ZERO
            }
        };
        let howl_mod = ModifierKind::StatMod {
            effect: EffectId::HOWL,
            dispel: Dispel::Basic,
            delta,
            flags: ModFlags::NONE,
            stackable: false,
        };
        let victims = self.howl_victims(caster, pos, radius, self.time_of_day().night);
        for victim in victims {
            self.apply_ability_mod(victim, howl_mod, Some(caster), AbilityId::HOWL, Some(dur));
            self.refresh_stats_of(victim);
        }
        true
    }

    fn howl_victims(&self, caster: Entity, pos: Vec2, radius: i32, night: bool) -> Vec<Entity> {
        let mut victims = Vec::new();
        if night {
            for e in self.entities.iter() {
                if self.alive(e)
                    && self.foes(caster, e)
                    && !self.structure(e)
                    && self.kind.get(e) != Some(&UnitKind::Ward)
                    && !self
                        .stats
                        .get(e)
                        .is_some_and(|s| s.invulnerable || s.out_of_world)
                {
                    victims.push(e);
                }
            }
            return victims;
        }
        let mut origins = vec![pos];
        for s in &self.timed_summons.0 {
            if s.owner == caster
                && s.ability == AbilityId::SUMMON_WOLVES
                && self.alive(s.entity)
                && let Some(wpos) = self.pos(s.entity)
            {
                origins.push(wpos);
            }
        }
        for origin in origins {
            for enemy in self.enemy_area_targets(caster, origin, radius, true) {
                if !victims.contains(&enemy) {
                    victims.push(enemy);
                }
            }
        }
        victims
    }

    /// D (Scepter) — Wolf Bite: transforms a friendly hero (not self) into a Shapeshift wolf
    /// with unslowable 550 MS, 40% crit, bonus HP, night vision, melee range, and Pack Hunter ownership.
    pub(crate) fn cast_wolf_bite(&mut self, caster: Entity, _level: usize, target: Target) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, AbilityId::WOLF_BITE, target, None, false)
        else {
            return false;
        };
        if uc.target == caster || self.team.get(uc.target) != Some(&uc.side) {
            return false;
        }
        let ss_lvl = usize::from(
            self.carried_level(caster, AbilityId::SHAPESHIFT)
                .max(1)
                .saturating_sub(1),
        )
        .min(2);
        let dur = self.ab_ticks(caster, &LYCAN_SHAPESHIFT, "duration", ss_lvl);
        self.put_modifier(
            uc.target,
            Modifier {
                cached_radius: Some(ss_lvl as i32),
                ..Modifier::new(
                    ModifierKind::StatMod {
                        effect: EffectId::WOLF_BITE,
                        dispel: Dispel::No,
                        delta: StatDelta::ZERO,
                        flags: ModFlags::UNSLOWABLE.and(ModFlags::UNBOUNDED_SPEED),
                        stackable: false,
                    },
                    Some(caster),
                    Some(Inflictor::Ability(AbilityId::WOLF_BITE)),
                    Some(dur),
                )
            },
        );
        self.refresh_stats_of(uc.target);
        true
    }

    /// R — Shapeshift: transforms Lycan and grants all Lycan-controlled units unslowable 550 MS
    /// and 40% Critical Strike (160/200/240%), plus bonus HP and +1000 night vision on Lycan.
    pub(crate) fn cast_shapeshift(&mut self, caster: Entity, level: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let lvl = level.min(2);
        let delay = self.ab_ticks(caster, &LYCAN_SHAPESHIFT, "transformation_time", lvl);
        self.put_modifier(
            caster,
            Modifier {
                cached_radius: Some(lvl as i32),
                ..Modifier::new(
                    lycan_buff(EffectId::SHAPESHIFT_TRANSFORM, ModFlags::NONE),
                    Some(caster),
                    Some(Inflictor::Ability(AbilityId::SHAPESHIFT)),
                    Some(delay),
                )
            },
        );
        true
    }

    fn finish_shapeshift(&mut self, caster: Entity, lvl: usize) {
        let dur = self.ab_ticks(caster, &LYCAN_SHAPESHIFT, "duration", lvl);
        self.put_modifier(
            caster,
            Modifier {
                cached_radius: Some(lvl as i32),
                ..Modifier::new(
                    ModifierKind::StatMod {
                        effect: EffectId::SHAPESHIFT,
                        dispel: Dispel::No,
                        delta: StatDelta::ZERO,
                        flags: ModFlags::UNSLOWABLE.and(ModFlags::UNBOUNDED_SPEED),
                        stackable: false,
                    },
                    Some(caster),
                    Some(Inflictor::Ability(AbilityId::SHAPESHIFT)),
                    Some(dur),
                )
            },
        );
        self.pulse_shapeshift_speed(caster, lvl);
        self.refresh_stats_of(caster);
    }

    fn pulse_shapeshift_speed(&mut self, caster: Entity, lvl: usize) {
        for unit in self.lycan_owned_units(caster) {
            if unit == caster {
                continue;
            }
            self.put_modifier(
                unit,
                Modifier {
                    cached_radius: Some(lvl as i32),
                    ..Modifier::new(
                        ModifierKind::StatMod {
                            effect: EffectId::SHAPESHIFT_SPEED,
                            dispel: Dispel::No,
                            delta: StatDelta::ZERO,
                            flags: ModFlags::UNSLOWABLE.and(ModFlags::UNBOUNDED_SPEED),
                            stackable: false,
                        },
                        Some(caster),
                        Some(Inflictor::Ability(AbilityId::SHAPESHIFT)),
                        Some(LYCAN_AURA_LINGER_TICKS),
                    )
                },
            );
            self.refresh_stats_of(unit);
        }
    }

    pub(crate) fn on_attack_landed_lycan(
        &mut self,
        by: Entity,
        on: Entity,
        blow: &crate::game::Landed,
    ) {
        if self.structure(on) || self.kind.get(on) == Some(&UnitKind::Ward) {
            return;
        }
        self.try_lycan_wolf_cripple(by, on);
        self.apply_pack_hunter_on_hit(by, on, blow);
    }

    fn try_lycan_wolf_cripple(&mut self, by: Entity, on: Entity) {
        if self.carried_level(by, AbilityId::LYCAN_WOLF_CRIPPLE) == 0 || self.broken(by) {
            return;
        }
        let owner = self.lycan_controlled_owner(by);
        let data = &LYCAN_WOLF_CRIPPLE;
        let chance = data.value("maim_chance").first().int() as u8;
        let rng = &self.rng;
        let bank = self.prd.get_or_insert_with(by, Default::default);
        let prd = bank.crit.at(8, || {
            crate::game::PseudoRandom::new(rng.for_unit(Purpose::Crit, wire_id(by), 8))
        });
        if !prd.roll(Odds::percent(chance)) {
            return;
        }
        let kind = ModifierKind::Periodic {
            interval_ticks: rules::TICKS_PER_SECOND as u16,
            amount: data.value("maim_damage").first().int(),
            kind: DamageKind::Physical,
            is_heal: false,
            lethal: true,
            since: self.tick,
            effect: EffectId::LYCAN_WOLF_CRIPPLE,
            dispel: Dispel::Basic,
            delta: StatDelta {
                move_speed_pct: -self.ab_int(owner, data, "maim_movement_speed", 0) as i16,
                attack_speed: -data.value("maim_attack_speed").first().int() as i16,
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
        };
        self.apply_ability_mod(
            on,
            kind,
            Some(by),
            AbilityId::LYCAN_WOLF_CRIPPLE,
            Some(data.value("maim_duration").first().secs().ticks()),
        );
        self.refresh_stats_of(on);
    }

    fn apply_pack_hunter_on_hit(&mut self, by: Entity, on: Entity, blow: &crate::game::Landed) {
        let owner = self.lycan_controlled_owner(by);
        if self.carried_level(owner, AbilityId::PACK_HUNTER) == 0
            || !self.alive(owner)
            || !self.alive(by)
            || !self.alive(on)
            || self.broken(owner)
            || self.broken(by)
            || !self.foes(owner, on)
            || self.is_debuff_immune(on)
            || self.stats.get(on).is_some_and(|stats| stats.spell_immune)
        {
            return;
        }
        let data = &LYCAN_PACK_HUNTER;
        let range = rules::units(self.ab_int(owner, data, "mark_range", 0));
        if self
            .pos(by)
            .zip(self.pos(owner))
            .is_some_and(|(attacker, lycan)| attacker.within(lycan, range))
            && let Some(&side) = self.team.get(owner)
        {
            self.apply_ability_mod(
                on,
                ModifierKind::PackHunterMark {
                    owner: wire_id(owner),
                    side,
                },
                Some(by),
                AbilityId::PACK_HUNTER,
                Some(self.ab_ticks(owner, data, "mark_duration", 0)),
            );
            self.refresh_stats_of(on);
        }
        let stacks = self.modifiers.get(on).map_or(0, |mods| {
            mods.active()
                .filter(|held| {
                    matches!(held.kind, ModifierKind::PackHunterMark { owner: marked_by, .. }
                if marked_by == wire_id(owner))
                })
                .count() as i32
        });
        if stacks == 0 {
            return;
        }
        let damage = self.ab_int(owner, data, "bonus_damage", 0) * stacks * blow.dealt / 100;
        if damage > 0 {
            self.hits.push_back(Hit {
                spell: false,
                ..Hit::spell(
                    Some(by),
                    Some(Inflictor::Ability(AbilityId::PACK_HUNTER)),
                    on,
                    damage,
                    DamageKind::Physical,
                    rules::NOMINAL_BP,
                )
            });
        }
        let heal_pct = self.ab_int(owner, data, "lifesteal", 0);
        let heal = Fixed::from_ratio(blow.stolen * heal_pct * stacks, 100);
        self.lycan_heal_with_restoration(owner, AbilityId::PACK_HUNTER, by, heal);
    }

    /// Per-tick pass for Lycan: pulses Feral Impulse aura (owner + all owned units, respects Break)
    /// and Shapeshift speed/crit aura to owned units (zero full-entity scans when inactive).
    pub(crate) fn tick_lycan(&mut self) {
        self.sync_wolf_hightail();
        let mut feral_carriers: Vec<(Entity, usize)> = Vec::new();
        let mut shapeshifted: Vec<(Entity, usize)> = Vec::new();
        for seat in &self.seats {
            let Some(e) = seat.unit else {
                continue;
            };
            if !self.alive(e) || self.is_swallowed(e) {
                continue;
            }
            if !self.wears_illusion(e) && !self.broken(e) {
                let fi = self.carried_level(e, AbilityId::FERAL_IMPULSE);
                if fi > 0 {
                    feral_carriers.push((e, usize::from(fi - 1)));
                }
            }
            if let Some(lvl) = self.modifiers.get(e).and_then(|m| {
                m.active().find_map(|h| {
                    (h.kind.effect_id() == EffectId::SHAPESHIFT)
                        .then_some(h.cached_radius.unwrap_or(0).max(0) as usize)
                })
            }) {
                shapeshifted.push((e, lvl));
            }
        }
        for (owner, lvl) in feral_carriers {
            self.pulse_feral_impulse(owner, lvl);
        }
        for (caster, lvl) in shapeshifted {
            self.pulse_shapeshift_speed(caster, lvl);
        }
    }
    fn sync_wolf_hightail(&mut self) {
        let wolves: Vec<_> = self
            .timed_summons
            .0
            .iter()
            .filter(|wolf| {
                wolf.ability == AbilityId::SUMMON_WOLVES
                    && self.has_bonus_key(wolf.owner, "special_bonus_shard")
                    && !self.has_ability_slot(wolf.entity, AbilityId::LYCAN_WOLF_HIGHTAIL)
            })
            .map(|wolf| wolf.entity)
            .collect();
        for wolf in wolves {
            self.abilities
                .get_or_insert_with(wolf, AbilityBook::default)
                .slots
                .push(wolf_ability(AbilityId::LYCAN_WOLF_HIGHTAIL));
        }
    }

    fn pulse_feral_impulse(&mut self, caster: Entity, level: usize) {
        let delta = StatDelta {
            damage_pct: self.ab_int(caster, &LYCAN_FERAL_IMPULSE, "bonus_damage", level) as i16,
            hp_regen_tenths: (self.ab_int(caster, &LYCAN_FERAL_IMPULSE, "bonus_hp_regen", level)
                * 10) as i16,
            ..StatDelta::ZERO
        };
        let modifier = ModifierKind::StatMod {
            effect: EffectId::FERAL_IMPULSE,
            dispel: Dispel::No,
            delta,
            flags: ModFlags::NONE,
            stackable: false,
        };
        for unit in self.lycan_owned_units(caster) {
            self.apply_ability_mod(
                unit,
                modifier,
                Some(caster),
                AbilityId::FERAL_IMPULSE,
                Some(LYCAN_AURA_LINGER_TICKS),
            );
            self.refresh_stats_of(unit);
        }
    }
}

fn lycan_buff(effect: EffectId, flags: ModFlags) -> ModifierKind {
    ModifierKind::StatMod {
        effect,
        dispel: Dispel::No,
        delta: StatDelta::ZERO,
        flags,
        stackable: false,
    }
}

fn wolf_ability(id: AbilityId) -> AbilityState {
    AbilityState {
        id,
        level: 1,
        cooldown: 0,
        auto_cast: false,
    }
}
