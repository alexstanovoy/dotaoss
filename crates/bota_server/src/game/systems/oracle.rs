//! Oracle (`npc_dota_hero_oracle`) abilities: Fortune's End, Fate's Edict,
//! Purifying Flames, Rain of Destiny (Shard), Diviner's Deck (Scepter),
//! False Promise, and Prognosticate (Innate).

use bota_core::heroes::oracle::data::{
    ORACLE_DIVINERS_DECK, ORACLE_FALSE_PROMISE, ORACLE_FATES_EDICT, ORACLE_FORTUNES_END,
    ORACLE_PURIFYING_FLAMES, ORACLE_RAIN_OF_DESTINY,
};
use bota_core::{BarrierKind, Dispel as CoreDispel, ModFlags, ModifierKind, StatDelta, rules};
use bota_proto::{AbilityId, DamageKind, EffectId, Fixed, Inflictor, Target, Team, UnitKind, Vec2};

use crate::engine::{Fnv, StateHash, state_hash};
use crate::game::{
    Dispel, DispelPower, Entity, FortunesEndImpact, Hit, Landed, Modifier, Purpose, RemovalReason,
    Stream, TrackingPayload, TrackingProjectile, World, wire_id,
};
use crate::game::{ModifierRuntime, PromiseLedger};

/// Bounded DoS caps for Oracle runtime state.
pub const MAX_ORACLE_CHANNELS: usize = 16;
pub const MAX_RAIN_ZONES: usize = 16;
pub const MAX_DIVINERS_DECKS: usize = 16;
pub const MAX_CONSTANT_PURGE_TARGETS: usize = 64;

/// Rain of Destiny aura linger duration (0.5s = 15 ticks).
const RAIN_LINGER_TICKS: u32 = 15;

/// Diviner's Deck Tarot Card identifiers.
pub const CARD_DEATH: u8 = 0;
pub const CARD_THE_FOOL: u8 = 1;
pub const CARD_THE_WORLD: u8 = 2;
pub const CARD_THE_LOVERS: u8 = 3;
pub const CARD_THE_TOWER: u8 = 4;
const CARD_COUNT: u32 = 5;

fn roll_next_tarot_card(cards: &mut Stream, exclude: u8) -> u8 {
    let index = cards.below(CARD_COUNT - 1) as u8;
    if index >= exclude { index + 1 } else { index }
}

/// Active Fortune's End channel tracking the target and start tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FortunesEndChannel {
    pub caster: Entity,
    pub target: Entity,
    pub level: u8,
    pub started_tick: u32,
}

state_hash!(FortunesEndChannel {
    caster,
    target,
    level,
    started_tick
});

/// Active Rain of Destiny ground zone (Shard).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RainOfDestinyZone {
    pub caster: Entity,
    pub team: Team,
    pub center: Vec2,
    pub radius: i32,
    pub remaining_ticks: u32,
    pub tick_rate: u32,
    pub elapsed_ticks: u32,
    pub dmg_per_sec: i32,
    pub heal_amp: i16,
}

state_hash!(RainOfDestinyZone {
    caster,
    team,
    center,
    radius,
    remaining_ticks,
    tick_rate,
    elapsed_ticks,
    dmg_per_sec,
    heal_amp
});

/// A finished Promise waiting for a target to become vulnerable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PromiseSettlement {
    pub target: Entity,
    pub caster: Option<Entity>,
    ledger: PromiseLedger,
}

state_hash!(PromiseSettlement {
    target,
    caster,
    ledger
});

/// Active Diviner's Deck Tarot Card rotation on a Scepter-holding unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DivinersDeckState {
    pub unit: Entity,
    pub current_card: u8,
    pub next_card: u8,
    pub ticks_left: u32,
    pub tower_cd_ticks: u32,
}

state_hash!(DivinersDeckState {
    unit,
    current_card,
    next_card,
    ticks_left,
    tower_cd_ticks
});

/// Match-scoped Oracle runtime state. Contributes zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OracleState {
    pub channels: Vec<FortunesEndChannel>,
    pub rain_zones: Vec<RainOfDestinyZone>,
    pub false_promises: Vec<PromiseSettlement>,
    pub decks: Vec<DivinersDeckState>,
    pub constant_purge_targets: Vec<Entity>,
}

impl StateHash for OracleState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if self.channels.is_empty()
            && self.rain_zones.is_empty()
            && self.false_promises.is_empty()
            && self.decks.is_empty()
            && self.constant_purge_targets.is_empty()
        {
            return;
        }
        fnv.u8(0x7f);
        self.channels.state_hash(fnv);
        self.rain_zones.state_hash(fnv);
        self.false_promises.state_hash(fnv);
        self.decks.state_hash(fnv);
        self.constant_purge_targets.state_hash(fnv);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for OracleState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        use crate::engine::Specimen;
        Self {
            channels: Specimen::high(),
            rain_zones: Specimen::high(),
            false_promises: Specimen::high(),
            decks: Specimen::high(),
            constant_purge_targets: Specimen::high(),
        }
    }
}

/// Maps a Diviner's Deck card index (`0..5`) to its registered `EffectId`.
#[must_use]
pub const fn deck_card_effect(card: u8) -> EffectId {
    match card {
        CARD_DEATH => EffectId::ORACLE_DECK_DEATH,
        CARD_THE_FOOL => EffectId::ORACLE_DECK_THE_FOOL,
        CARD_THE_WORLD => EffectId::ORACLE_DECK_THE_WORLD,
        CARD_THE_LOVERS => EffectId::ORACLE_DECK_THE_LOVERS,
        _ => EffectId::ORACLE_DECK_THE_TOWER,
    }
}

fn is_diviners_deck_effect(effect: EffectId) -> bool {
    matches!(
        effect,
        EffectId::ORACLE_DECK_DEATH
            | EffectId::ORACLE_DECK_THE_FOOL
            | EffectId::ORACLE_DECK_THE_WORLD
            | EffectId::ORACLE_DECK_THE_LOVERS
            | EffectId::ORACLE_DECK_THE_TOWER
    )
}

impl World {
    fn validate_oracle_unit_target(
        &self,
        caster: Entity,
        ability: AbilityId,
        target: Target,
        allow_magic_immune_ally: bool,
    ) -> Option<(Entity, bool)> {
        let Target::Unit(id) = target else {
            return None;
        };
        let on = self.of_wire(id)?;
        if !self.alive(caster) || !self.alive(on) || self.is_out_of_world(on) {
            return None;
        }
        let kind = self.kind.get(on).copied()?;
        if !bota_core::kind_def(kind).struck_by_area_spells {
            return None;
        }
        let ally = self.team.get(caster) == self.team.get(on);
        if !self.item_wave_c.reflecting {
            if !self.can_see_of(caster, on) {
                return None;
            }
            let lvl = self.carried_level(caster, ability).max(1);
            let range = self.ability_cast_range(caster, ability, lvl, ally);
            if caster != on
                && !self.within_reach(
                    caster,
                    on,
                    rules::units(self.reach_of(caster, range) + rules::CAST_RANGE_MOTION_BUFFER),
                )
            {
                return None;
            }
        }
        if ally {
            if on != caster && self.blocks_ally_targeting(on) {
                return None;
            }
            if !allow_magic_immune_ally
                && (self.is_debuff_immune(on) || self.stats.get(on).is_some_and(|s| s.spell_immune))
            {
                return None;
            }
        }
        Some((on, ally))
    }

    /// Q — Fortune's End: starts channeling on an ally or enemy unit.
    pub(crate) fn fortunes_end_begins(
        &mut self,
        caster: Entity,
        target: Target,
    ) -> Option<crate::game::CooldownAdjust> {
        let (on, _ally) =
            self.validate_oracle_unit_target(caster, AbilityId::FORTUNES_END, target, true)?;
        let level = self.carried_level(caster, AbilityId::FORTUNES_END).max(1);
        let reflected = self.item_wave_c.reflecting;
        self.oracle.channels.retain(|c| c.caster != caster);
        if self.oracle.channels.len() < MAX_ORACLE_CHANNELS {
            self.oracle.channels.push(FortunesEndChannel {
                caster,
                target: on,
                level,
                started_tick: self.tick,
            });
        }
        if reflected {
            self.fortunes_end_release(caster, target);
        }
        Some(crate::game::CooldownAdjust::None)
    }

    /// Q — Fortune's End: per-tick channel maintenance.
    pub(crate) fn fortunes_end_holds(&mut self, caster: Entity, _target: Target) -> bool {
        if !self.alive(caster) {
            return false;
        }
        self.oracle
            .channels
            .iter()
            .any(|channel| channel.caster == caster && self.alive(channel.target))
    }

    /// Q — Fortune's End: releases a shared `TrackingProjectile` bolt on channel end/cancel.
    pub(crate) fn fortunes_end_release(&mut self, caster: Entity, _target: Target) {
        let Some(idx) = self.oracle.channels.iter().position(|c| c.caster == caster) else {
            return;
        };
        let ch = self.oracle.channels.remove(idx);
        let lvl_idx = usize::from(ch.level.saturating_sub(1)).min(3);
        let data = &ORACLE_FORTUNES_END;
        let max_ch = self.ab_ticks(caster, data, "channel_time", lvl_idx).max(1);
        let min_root = self.ab_ticks(caster, data, "minimum_purge_duration", lvl_idx);
        let max_root = self.ab_ticks(caster, data, "maximum_purge_duration", lvl_idx);
        let elapsed = self.tick.saturating_sub(ch.started_tick).min(max_ch);
        let span = max_root.saturating_sub(min_root);
        let root_ticks =
            min_root + ((u64::from(span) * u64::from(elapsed)) / u64::from(max_ch)) as u32;
        let speed = self.ab_int(caster, data, "bolt_speed", lvl_idx).max(1);
        let dmg = self.ab_int(caster, data, "damage", lvl_idx);
        let radius = self.ab_int(caster, data, "radius", lvl_idx);
        let purge_constantly = self.ab_int(caster, data, "purge_constantly", lvl_idx) > 0;
        let from = self.pos(caster).unwrap_or(Vec2::ZERO);
        let source_team = self.team.get(caster).copied().unwrap_or(Team::Neutral);
        self.spawn_tracking_projectile(
            from,
            source_team,
            TrackingProjectile {
                owner: caster,
                target: ch.target,
                last_pos: self.pos(ch.target).unwrap_or(from),
                speed,
                disjointable: false,
                payload: TrackingPayload::FortunesEnd(FortunesEndImpact {
                    damage: dmg,
                    damage_amp_bp: self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical),
                    root_ticks,
                    radius,
                    purge_constantly,
                    reflected: self.item_wave_c.reflecting,
                    source_team,
                }),
            },
        );
    }

    /// Resolves a Fortune's End `TrackingProjectile` arrival: Basic Dispel debuffs on allies in
    /// AoE, Magical nuke + Basic Dispel buffs + Root on enemies in AoE.
    pub(crate) fn impact_fortunes_end_projectile(
        &mut self,
        missile: Entity,
        proj: TrackingProjectile,
        impact: FortunesEndImpact,
    ) {
        let ability = AbilityId::FORTUNES_END;
        let impact_pos = if self.alive(proj.target) {
            self.pos(proj.target).unwrap_or(proj.last_pos)
        } else {
            proj.last_pos
        };
        self.emit_projectile_landed(
            missile,
            Inflictor::Ability(ability),
            proj.owner,
            proj.target,
            impact_pos,
        );
        let reach = self.widened_of(proj.owner, impact.radius);
        let candidates = self.candidates();
        let mut targets: Vec<_> = self
            .near(proj.owner, impact_pos, reach, &candidates)
            .filter(|&target| self.fortunes_end_reaches(target, impact_pos, reach))
            .collect();
        targets.sort_unstable();
        for target in targets {
            if self.team.get(target) == Some(&impact.source_team) {
                self.dispel(target, Dispel::Debuffs, DispelPower::Basic);
            } else {
                self.apply_fortunes_end_enemy(
                    Hit {
                        reflected: impact.reflected,
                        ..Hit::spell(
                            Some(proj.owner),
                            Some(Inflictor::Ability(ability)),
                            target,
                            impact.damage,
                            DamageKind::Magical,
                            impact.damage_amp_bp,
                        )
                    },
                    impact.root_ticks,
                    impact.purge_constantly,
                );
            }
        }
    }

    fn fortunes_end_reaches(&self, target: Entity, center: Vec2, reach: Fixed) -> bool {
        self.alive(target)
            && !self.is_out_of_world(target)
            && self.kind.get(target).is_some_and(|&kind| {
                let def = bota_core::kind_def(kind);
                def.struck_by_area_spells && def.selectable
            })
            && self.pos(target).is_some_and(|pos| {
                let hull = self.hull.get(target).map_or(Fixed::ZERO, |hull| hull.bound);
                pos.within(center, reach + hull)
            })
    }

    fn apply_fortunes_end_enemy(&mut self, hit: Hit, root_ticks: u32, purge_constantly: bool) {
        let enemy = hit.target;
        let caster = hit.source;
        self.hits.push_back(hit);
        if !self.is_debuff_immune(enemy) && !self.stats.get(enemy).is_some_and(|s| s.spell_immune) {
            self.dispel(enemy, Dispel::Buffs, DispelPower::Basic);
        }
        if root_ticks > 0 {
            let root_mod = ModifierKind::StatMod {
                effect: EffectId::ORACLE_FORTUNES_END,
                dispel: CoreDispel::Basic,
                delta: StatDelta::ZERO,
                flags: ModFlags::ROOTED,
                stackable: false,
            };
            self.put_modifier(
                enemy,
                Modifier {
                    runtime: purge_constantly.then_some(ModifierRuntime::FortunesEndPurge),
                    ..Modifier::new(
                        root_mod,
                        caster,
                        Some(Inflictor::Ability(AbilityId::FORTUNES_END)),
                        Some(root_ticks),
                    )
                },
            );
            if purge_constantly
                && !self.oracle.constant_purge_targets.contains(&enemy)
                && self.oracle.constant_purge_targets.len() < MAX_CONSTANT_PURGE_TARGETS
            {
                self.oracle.constant_purge_targets.push(enemy);
            }
            self.refresh_stats_of(enemy);
        }
    }

    /// W — Fate's Edict: disarms an enemy (no MR granted) OR grants 100% Magic Resistance to an
    /// ally (no disarm).
    pub(crate) fn cast_fates_edict(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some((on, ally)) =
            self.validate_oracle_unit_target(caster, AbilityId::FATES_EDICT, target, false)
        else {
            return false;
        };
        let idx = level.min(3);
        let data = &ORACLE_FATES_EDICT;
        let dur = self.ab_ticks(caster, data, "duration", idx);
        let mr_pct = self.ab_int(caster, data, "magic_damage_resistance_pct_tooltip", idx) as i16;
        let mod_kind = if ally {
            ModifierKind::StatMod {
                effect: EffectId::ORACLE_FATES_EDICT_RESISTANCE,
                dispel: CoreDispel::Basic,
                delta: StatDelta {
                    magic_resist_pct: mr_pct,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
                stackable: false,
            }
        } else {
            ModifierKind::StatMod {
                effect: EffectId::ORACLE_FATES_EDICT,
                dispel: CoreDispel::Basic,
                delta: StatDelta::ZERO,
                flags: ModFlags::DISARMED,
                stackable: false,
            }
        };
        self.apply_ability_mod(
            on,
            mod_kind,
            Some(caster),
            AbilityId::FATES_EDICT,
            Some(dur),
        );
        self.refresh_stats_of(on);
        true
    }

    /// E — Purifying Flames: instant Magical nuke (non-lethal on allies, +25% enemy damage with
    /// L15L talent) followed by stackable healing every 0.1 seconds.
    pub(crate) fn cast_purifying_flames(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some((on, ally)) =
            self.validate_oracle_unit_target(caster, AbilityId::PURIFYING_FLAMES, target, false)
        else {
            return false;
        };
        let idx = level.min(3);
        let data = &ORACLE_PURIFYING_FLAMES;
        let base_dmg = self.ab_int(caster, data, "damage", idx);
        let dmg = if ally {
            base_dmg
        } else {
            let mult_milli = self
                .ab_val(caster, data, "damage_modifier", idx)
                .0
                .max(1000);
            ((i64::from(base_dmg) * i64::from(mult_milli)) / 1000) as i32
        };
        let heal_per_sec = self.ab_int(caster, data, "heal_per_second", idx);
        let dur = self.ab_ticks(caster, data, "duration", idx);
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);
        self.hits.push_back(Hit {
            spares: ally,
            reflected: self.item_wave_c.reflecting,
            ..Hit::spell(
                Some(caster),
                Some(Inflictor::Ability(AbilityId::PURIFYING_FLAMES)),
                on,
                dmg,
                DamageKind::Magical,
                amp,
            )
        });
        let interval = self.ab_ticks(caster, data, "tick_rate", idx).max(1);
        self.apply_ability_mod(
            on,
            ModifierKind::Periodic {
                effect: EffectId::ORACLE_PURIFYING_FLAMES,
                dispel: CoreDispel::Basic,
                flags: ModFlags::NONE,
                interval_ticks: interval as u16,
                amount: Fixed::from_ratio(
                    heal_per_sec * interval as i32,
                    rules::TICKS_PER_SECOND as i32,
                )
                .raw,
                kind: DamageKind::Magical,
                is_heal: true,
                delta: StatDelta::ZERO,
                lethal: false,
                since: self.tick,
            },
            Some(caster),
            AbilityId::PURIFYING_FLAMES,
            Some(dur),
        );
        self.refresh_stats_of(on);
        true
    }

    /// D — Rain of Destiny (Aghanim's Shard): ground zone healing allies (+15% heal amp) and
    /// damaging enemies (-15% heal amp) every second.
    pub(crate) fn cast_rain_of_destiny(&mut self, caster: Entity, target: Target) -> bool {
        let Some((_, aim, _)) =
            self.validate_point_cast(caster, AbilityId::RAIN_OF_DESTINY, target, None)
        else {
            return false;
        };
        let data = &ORACLE_RAIN_OF_DESTINY;
        let radius = self.ab_int(caster, data, "radius", 0);
        let duration = self.ab_ticks(caster, data, "duration", 0);
        let tick_rate = self.ab_ticks(caster, data, "tick_rate", 0).max(1);
        let dmg_per_sec = self.ab_int(caster, data, "damage", 0);
        let heal_amp = self.ab_int(caster, data, "heal_amp", 0) as i16;
        let team = self.team.get(caster).copied().unwrap_or(Team::Radiant);
        if self.oracle.rain_zones.len() >= MAX_RAIN_ZONES {
            self.oracle.rain_zones.remove(0);
        }
        self.oracle.rain_zones.push(RainOfDestinyZone {
            caster,
            team,
            center: aim,
            radius,
            remaining_ticks: duration,
            tick_rate,
            elapsed_ticks: 0,
            dmg_per_sec,
            heal_amp,
        });
        self.pulse_rain_of_destiny_auras(caster, aim, radius, heal_amp);
        true
    }

    fn pulse_rain_of_destiny_auras(
        &mut self,
        caster: Entity,
        center: Vec2,
        radius: i32,
        heal_amp: i16,
    ) {
        for ally in self.allies_in_radius(caster, center, radius, true) {
            self.apply_ability_mod(
                ally,
                ModifierKind::StatMod {
                    effect: EffectId::ORACLE_RAIN_OF_DESTINY,
                    dispel: CoreDispel::No,
                    delta: StatDelta {
                        heal_amp_pct: heal_amp,
                        ..StatDelta::ZERO
                    },
                    flags: ModFlags::NONE,
                    stackable: false,
                },
                Some(caster),
                AbilityId::RAIN_OF_DESTINY,
                Some(RAIN_LINGER_TICKS),
            );
            self.refresh_stats_of(ally);
        }
        for enemy in self.enemies_in_radius(caster, center, radius, true) {
            self.apply_ability_mod(
                enemy,
                ModifierKind::StatMod {
                    effect: EffectId::ORACLE_RAIN_OF_DESTINY,
                    dispel: CoreDispel::No,
                    delta: StatDelta {
                        heal_amp_pct: -heal_amp,
                        ..StatDelta::ZERO
                    },
                    flags: ModFlags::NONE,
                    stackable: false,
                },
                Some(caster),
                AbilityId::RAIN_OF_DESTINY,
                Some(RAIN_LINGER_TICKS),
            );
            self.refresh_stats_of(enemy);
        }
    }

    /// R — False Promise: friendly-hero-only Strong Dispel + delays all incoming damage and
    /// doubles all delayed healing until expiry.
    pub(crate) fn cast_false_promise(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Target::Unit(id) = target else {
            return false;
        };
        let Some(on) = self.of_wire(id) else {
            return false;
        };
        if !self.alive(caster)
            || !self.alive(on)
            || self.team.get(on) != self.team.get(caster)
            || self.kind.get(on) != Some(&UnitKind::Hero)
            || !self.can_see_of(caster, on)
            || (on != caster && self.blocks_ally_targeting(on))
        {
            return false;
        }
        let idx = level.min(2);
        let range =
            self.ability_cast_range(caster, AbilityId::FALSE_PROMISE, (idx + 1) as u8, true);
        if caster != on
            && !self.within_reach(
                caster,
                on,
                rules::units(self.reach_of(caster, range) + rules::CAST_RANGE_MOTION_BUFFER),
            )
        {
            return false;
        }
        self.dispel(on, Dispel::Debuffs, DispelPower::Strong);
        self.apply_false_promise_buff(caster, on, idx);
        true
    }

    fn apply_false_promise_buff(&mut self, caster: Entity, on: Entity, idx: usize) {
        let data = &ORACLE_FALSE_PROMISE;
        let dur = self.ab_ticks(caster, data, "duration", idx);
        let bonus_armor = self.ab_int(caster, data, "bonus_armor", idx);
        let heal_amp_pct = self.ab_int(caster, data, "heal_amp_pct", idx);
        let mut ledger = self
            .modifiers
            .get_mut(on)
            .and_then(|mods| mods.promise_ledger())
            .copied()
            .unwrap_or_default();
        ledger.healing_bonus_pct = heal_amp_pct;
        self.put_modifier(
            on,
            Modifier {
                runtime: Some(ModifierRuntime::FalsePromise(ledger)),
                ..Modifier::new(
                    ModifierKind::StatMod {
                        effect: EffectId::ORACLE_FALSE_PROMISE,
                        dispel: CoreDispel::No,
                        delta: StatDelta {
                            armor_tenths: (bonus_armor * 10) as i16,
                            ..StatDelta::ZERO
                        },
                        flags: ModFlags::NONE,
                        stackable: false,
                    },
                    Some(caster),
                    Some(Inflictor::Ability(AbilityId::FALSE_PROMISE)),
                    Some(dur),
                )
            },
        );
        if let Some(index) = self
            .oracle
            .false_promises
            .iter()
            .position(|fp| fp.target == on)
            && let Some(active) = self
                .modifiers
                .get_mut(on)
                .and_then(|mods| mods.promise_ledger())
        {
            *active = self.oracle.false_promises.remove(index).ledger;
            active.healing_bonus_pct = heal_amp_pct;
        }
        self.refresh_stats_of(on);
    }

    pub(crate) fn on_false_promise_expired(&mut self, target: Entity, removed: &Modifier) {
        if let Some(ModifierRuntime::FalsePromise(ledger)) = removed.runtime
            && (ledger.healing > 0 || ledger.lethal_damage > 0 || ledger.nonlethal_damage > 0)
        {
            self.oracle.false_promises.push(PromiseSettlement {
                target,
                caster: removed.source,
                ledger,
            });
        }
    }

    pub(crate) fn settle_false_promises(&mut self) {
        let mut pending = std::mem::take(&mut self.oracle.false_promises);
        pending.retain(|&promise| {
            if !self.alive(promise.target) {
                return false;
            }
            if self.is_spell_blocked(promise.target, true) {
                return true;
            }
            self.settle_false_promise(promise);
            false
        });
        self.oracle.false_promises = pending;
    }

    fn settle_false_promise(&mut self, promise: PromiseSettlement) {
        let PromiseSettlement {
            target,
            caster,
            ledger,
        } = promise;
        let healing = ledger
            .healing
            .saturating_mul(i64::from(100 + ledger.healing_bonus_pct))
            / 100;
        let net = healing
            .saturating_sub(ledger.lethal_damage)
            .saturating_sub(ledger.nonlethal_damage);
        if net > 0 {
            self.heal_false_promise(target, caster, net);
        } else if net < 0 {
            let net_damage = |damage: i64| {
                damage
                    .saturating_neg()
                    .saturating_add(i64::from(Fixed::ONE.raw - 1))
                    >> Fixed::FRAC_BITS
            };
            let lethal = net_damage(healing.saturating_sub(ledger.lethal_damage));
            let has_lethal_damage = self
                .health
                .get(target)
                .is_some_and(|pool| lethal << Fixed::FRAC_BITS >= i64::from(pool.hp.raw));
            self.hits.push_back(Hit {
                spell: false,
                removal: true,
                spares: !has_lethal_damage,
                ..Hit::spell(
                    ledger.attacker.or(caster),
                    ledger
                        .inflictor
                        .or(Some(Inflictor::Ability(AbilityId::FALSE_PROMISE))),
                    target,
                    net_damage(net).min(i64::from(i32::MAX)) as i32,
                    DamageKind::Pure,
                    rules::NOMINAL_BP,
                )
            });
        }
    }

    fn heal_false_promise(&mut self, target: Entity, caster: Option<Entity>, net: i64) {
        let (Some(stats), Some(pool)) = (self.stats.get(target), self.health.get_mut(target))
        else {
            return;
        };
        let before = pool.hp;
        let restored = Fixed {
            raw: net.min(i64::from(i32::MAX)) as i32,
        };
        pool.hp = (pool.hp + restored).min(stats.max_hp);
        let gained = pool.hp - before;
        if gained > Fixed::ZERO
            && let Some(caster) = caster
        {
            self.tell_healed(
                (caster, Inflictor::Ability(AbilityId::FALSE_PROMISE)),
                target,
                gained.to_int(),
                0,
            );
        }
    }

    /// Returns whether `unit` currently has Diviner's Deck: The Fool (+100% gold gain) active.
    #[must_use]
    pub fn oracle_fool_gold_bonus_pct(&self, unit: Entity) -> i32 {
        if self.has_effect(unit, EffectId::ORACLE_DECK_THE_FOOL) {
            self.ab_int(unit, &ORACLE_DIVINERS_DECK, "gold_bonus_pct", 0)
        } else {
            0
        }
    }

    /// Returns the currently active and next Tarot Card for `unit` if Diviner's Deck is active.
    #[must_use]
    pub fn oracle_diviners_deck_cards(&self, unit: Entity) -> Option<(u8, u8)> {
        self.oracle
            .decks
            .iter()
            .find(|d| d.unit == unit)
            .map(|d| (d.current_card, d.next_card))
    }

    fn apply_diviners_card(&mut self, unit: Entity, card: u8, duration: u32) {
        self.remove_modifiers_where(unit, RemovalReason::Teardown, |h| {
            is_diviners_deck_effect(h.kind.effect_id())
        });
        let data = &ORACLE_DIVINERS_DECK;
        let kind = match card {
            CARD_DEATH => ModifierKind::StatMod {
                effect: EffectId::ORACLE_DECK_DEATH,
                dispel: CoreDispel::No,
                delta: StatDelta {
                    spell_amp_pct: self.ab_int(unit, data, "spell_amplification", 0) as i16,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
                stackable: false,
            },
            CARD_THE_FOOL => ModifierKind::StatMod {
                effect: EffectId::ORACLE_DECK_THE_FOOL,
                dispel: CoreDispel::No,
                delta: StatDelta::ZERO,
                flags: ModFlags::NONE,
                stackable: false,
            },
            CARD_THE_WORLD => ModifierKind::StatMod {
                effect: EffectId::ORACLE_DECK_THE_WORLD,
                dispel: CoreDispel::No,
                delta: StatDelta::ZERO,
                flags: ModFlags::NONE,
                stackable: false,
            },
            CARD_THE_LOVERS => ModifierKind::StatMod {
                effect: EffectId::ORACLE_DECK_THE_LOVERS,
                dispel: CoreDispel::No,
                delta: StatDelta {
                    heal_amp_pct: self.ab_int(unit, data, "heal_amplification", 0) as i16,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
                stackable: false,
            },
            _ => {
                let barrier = self.ab_int(unit, data, "barrier_amount", 0).max(1);
                ModifierKind::Barrier {
                    effect: EffectId::ORACLE_DECK_THE_TOWER,
                    kind: BarrierKind::All,
                    dispel: CoreDispel::No,
                    remaining: barrier,
                }
            }
        };
        self.apply_ability_mod(
            unit,
            kind,
            Some(unit),
            AbilityId::DIVINERS_DECK,
            Some(duration),
        );
        self.refresh_stats_of(unit);
    }

    /// Damage hook for Oracle: resets Diviner's Deck (The Tower) barrier restore timer.
    pub(crate) fn on_damage_oracle(&mut self, felt: &[Landed]) {
        if self.oracle.decks.is_empty() {
            return;
        }
        let restore_ticks = ORACLE_DIVINERS_DECK
            .value("barrier_restore_time")
            .at(0)
            .secs()
            .ticks();
        for blow in felt {
            if blow.amount <= 0 && blow.dealt <= 0 {
                continue;
            }
            if let Some(deck) = self
                .oracle
                .decks
                .iter_mut()
                .find(|d| d.unit == blow.target && d.current_card == CARD_THE_TOWER)
            {
                deck.tower_cd_ticks = restore_ticks;
            }
        }
    }

    /// Per-tick pass for Oracle.
    pub(crate) fn tick_oracle(&mut self) {
        self.tick_oracle_constant_purge();
        self.tick_oracle_rain_zones();
        self.tick_oracle_hero_passives();
    }

    fn tick_oracle_constant_purge(&mut self) {
        if self.oracle.constant_purge_targets.is_empty() {
            return;
        }
        let mut targets = std::mem::take(&mut self.oracle.constant_purge_targets);
        targets.retain(|&e| {
            self.alive(e)
                && self.modifiers.get(e).is_some_and(|m| {
                    m.active().any(|h| {
                        h.kind.effect_id() == EffectId::ORACLE_FORTUNES_END
                            && h.runtime == Some(ModifierRuntime::FortunesEndPurge)
                    })
                })
        });
        for &enemy in &targets {
            if !self.is_debuff_immune(enemy) {
                self.dispel(enemy, Dispel::Buffs, DispelPower::Basic);
            }
        }
        self.oracle.constant_purge_targets = targets;
    }

    fn tick_oracle_rain_zones(&mut self) {
        if self.oracle.rain_zones.is_empty() {
            return;
        }
        let mut zones = std::mem::take(&mut self.oracle.rain_zones);
        let mut pulses = Vec::new();
        zones.retain_mut(|z| {
            if z.remaining_ticks == 0 {
                return false;
            }
            z.remaining_ticks -= 1;
            z.elapsed_ticks += 1;
            pulses.push((*z, z.elapsed_ticks.is_multiple_of(z.tick_rate)));
            z.remaining_ticks > 0
        });
        self.oracle.rain_zones = zones;
        for (z, do_dmg) in pulses {
            self.pulse_rain_of_destiny_auras(z.caster, z.center, z.radius, z.heal_amp);
            if do_dmg && z.dmg_per_sec > 0 {
                let amp = self.outgoing_spell_amp_bp(Some(z.caster), DamageKind::Magical);
                for enemy in self.enemies_in_radius(z.caster, z.center, z.radius, true) {
                    self.push_spell_hit(
                        Some(z.caster),
                        AbilityId::RAIN_OF_DESTINY,
                        enemy,
                        z.dmg_per_sec,
                        DamageKind::Magical,
                        amp,
                    );
                }
                for ally in self.allies_in_radius(z.caster, z.center, z.radius, true) {
                    let healed = super::restoration::heal_from(
                        Some(z.caster),
                        ally,
                        Fixed::from_int(z.dmg_per_sec),
                        None,
                        &self.stats,
                        &mut self.health,
                        &mut self.modifiers,
                    );
                    if healed > Fixed::ZERO {
                        self.tell_healed(
                            (z.caster, Inflictor::Ability(AbilityId::RAIN_OF_DESTINY)),
                            ally,
                            healed.to_int(),
                            0,
                        );
                    }
                }
            }
        }
    }

    fn tick_oracle_hero_passives(&mut self) {
        let heroes: Vec<Entity> = self.seats.iter().filter_map(|s| s.unit).collect();
        for hero in heroes {
            if !self.alive(hero) {
                continue;
            }
            if self.has_ability_or_innate(hero, AbilityId::PROGNOSTICATE)
                && !self.has_effect(hero, EffectId::ORACLE_PROGNOSTICATE)
            {
                self.apply_ability_mod(
                    hero,
                    ModifierKind::StatMod {
                        effect: EffectId::ORACLE_PROGNOSTICATE,
                        dispel: CoreDispel::No,
                        delta: StatDelta::ZERO,
                        flags: ModFlags::NONE,
                        stackable: false,
                    },
                    Some(hero),
                    AbilityId::PROGNOSTICATE,
                    None,
                );
            }
            self.tick_diviners_deck_for(hero);
        }
    }

    pub(crate) fn knows_prognostications(&self, viewer: Option<Team>) -> bool {
        let Some(viewer) = viewer else {
            return false;
        };
        self.seats.iter().any(|seat| {
            viewer == seat.team
                && seat
                    .unit
                    .is_some_and(|hero| self.has_ability_or_innate(hero, AbilityId::PROGNOSTICATE))
        })
    }

    fn diviners_deck_stream(&self, hero: Entity) -> Stream {
        self.rng
            .for_unit_at_tick(Purpose::DivinersDeck, wire_id(hero), self.tick)
    }

    fn tick_diviners_deck_for(&mut self, hero: Entity) {
        let active = self.carried_level(hero, AbilityId::DIVINERS_DECK) > 0
            && self.ab_int(hero, &ORACLE_DIVINERS_DECK, "enabled", 0) > 0;
        if !active {
            if let Some(pos) = self.oracle.decks.iter().position(|d| d.unit == hero) {
                self.oracle.decks.remove(pos);
                self.remove_modifiers_where(hero, RemovalReason::Teardown, |h| {
                    is_diviners_deck_effect(h.kind.effect_id())
                });
                self.refresh_stats_of(hero);
            }
            return;
        }
        let dur = self
            .ab_ticks(hero, &ORACLE_DIVINERS_DECK, "duration", 0)
            .max(1);
        let Some(pos) = self.oracle.decks.iter().position(|d| d.unit == hero) else {
            let mut cards = self.diviners_deck_stream(hero);
            let cur = cards.below(CARD_COUNT) as u8;
            let next = roll_next_tarot_card(&mut cards, cur);
            if self.oracle.decks.len() >= MAX_DIVINERS_DECKS {
                self.oracle.decks.remove(0);
            }
            self.oracle.decks.push(DivinersDeckState {
                unit: hero,
                current_card: cur,
                next_card: next,
                ticks_left: dur,
                tower_cd_ticks: 0,
            });
            self.apply_diviners_card(hero, cur, dur);
            return;
        };
        if self.oracle.decks[pos].ticks_left <= 1 {
            let new_cur = self.oracle.decks[pos].next_card;
            let new_next = roll_next_tarot_card(&mut self.diviners_deck_stream(hero), new_cur);
            let d = &mut self.oracle.decks[pos];
            d.current_card = new_cur;
            d.next_card = new_next;
            d.ticks_left = dur;
            d.tower_cd_ticks = 0;
            self.apply_diviners_card(hero, new_cur, dur);
        } else {
            self.oracle.decks[pos].ticks_left -= 1;
            let d = &mut self.oracle.decks[pos];
            if d.current_card == CARD_THE_TOWER && d.tower_cd_ticks > 0 {
                d.tower_cd_ticks -= 1;
                if d.tower_cd_ticks == 0 {
                    let left = d.ticks_left;
                    self.apply_diviners_card(hero, CARD_THE_TOWER, left);
                }
            }
        }
    }

    /// Exhaustive teardown of Oracle runtime state on Death, Reincarnation, Reset, or Despawn.
    pub(crate) fn teardown_oracle(&mut self, entity: Entity, full: bool) {
        self.oracle.channels.retain(|c| c.caster != entity);
        self.oracle.false_promises.retain(|fp| fp.target != entity);
        self.oracle.constant_purge_targets.retain(|&e| e != entity);
        if full {
            self.oracle.rain_zones.retain(|z| z.caster != entity);
            self.oracle.decks.retain(|d| d.unit != entity);
        }
    }
}
