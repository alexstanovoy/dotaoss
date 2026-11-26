//! Nyx Assassin (`npc_dota_hero_nyx_assassin`) abilities: Impale, Mind Flare,
//! Spiked Carapace, Burrow / Unburrow (Scepter), Vendetta, and Scarab Metabolism (innate).

use bota_core::heroes::nyx_assassin::data::{
    NYX_ASSASSIN_BURROW, NYX_ASSASSIN_IMPALE, NYX_ASSASSIN_JOLT, NYX_ASSASSIN_SCARAB_METABOLISM,
    NYX_ASSASSIN_SPIKED_CARAPACE, NYX_ASSASSIN_VENDETTA,
};
use bota_core::{
    Dispel as CoreDispel, ModFlags, ModifierKind as Mk, StatDelta, per_tick, rules,
    segment_distance_squared,
};
use bota_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target, Team, Vec2,
};

use super::cast_helpers::{step_in_direction, unit_direction};
use crate::engine::{Entity, Fnv, StateHash, state_hash};
use crate::game::{
    Category, Hit, HitEffect, Laid, Landed, RemovalReason, Riders, VendettaStrike, World,
};

const MAX_NYX_IMPALES: usize = 32;
const MAX_CARAPACE_TRACKS: usize = 16;
const MAX_SCARAB_TRACKS: usize = 32;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NyxImpale {
    pub owner: Entity,
    pub team: Team,
    pub pos: Vec2,
    pub dir: Vec2,
    pub distance_left: Fixed,
    pub speed_per_tick: Fixed,
    pub width: i32,
    pub damage: i32,
    pub damage_amp_bp: i32,
    pub stun_ticks: u32,
    pub hit: Vec<Entity>,
}

state_hash!(NyxImpale {
    owner,
    team,
    pos,
    dir,
    distance_left,
    speed_per_tick,
    width,
    damage,
    damage_amp_bp,
    stun_ticks,
    hit
});

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CarapaceTrack {
    pub wearer: Entity,
    pub reflected_sources: Vec<Entity>,
}

state_hash!(CarapaceTrack {
    wearer,
    reflected_sources
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScarabHurt {
    pub unit: Entity,
    pub last_tick: u32,
}

state_hash!(ScarabHurt { unit, last_tick });

/// Deferred Spiked Carapace reflection emitted by `hitting_system` and resolved in `World`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CarapaceTrigger {
    pub wearer: Entity,
    pub attacker: Entity,
    pub amount: i32,
    pub kind: Dk,
}

/// Runtime state for Nyx Assassin's Impale waves, Spiked Carapace reflection memory,
/// and Scarab Metabolism out-of-combat damage timestamps.
/// Emits zero bytes to `StateHash` when empty so existing determinism pins stay unchanged.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NyxAssassinState {
    pub impales: Vec<NyxImpale>,
    pub carapace: Vec<CarapaceTrack>,
    pub scarab_hurt: Vec<ScarabHurt>,
}

impl NyxAssassinState {
    pub fn is_empty(&self) -> bool {
        self.impales.is_empty() && self.carapace.is_empty() && self.scarab_hurt.is_empty()
    }

    pub(crate) fn can_reflect(&self, wearer: Entity, attacker: Entity) -> bool {
        self.carapace
            .iter()
            .find(|track| track.wearer == wearer)
            .is_none_or(|track| {
                track.reflected_sources.len() < bota_proto::game_limits::MAX_VIEW_UNITS
                    && !track.reflected_sources.contains(&attacker)
            })
    }

    pub(crate) fn record_reflection(&mut self, wearer: Entity, attacker: Entity) {
        if let Some(track) = self.carapace.iter_mut().find(|t| t.wearer == wearer) {
            track.reflected_sources.push(attacker);
            return;
        }
        if self.carapace.len() >= MAX_CARAPACE_TRACKS {
            self.carapace.remove(0);
        }
        self.carapace.push(CarapaceTrack {
            wearer,
            reflected_sources: vec![attacker],
        });
    }
}

impl StateHash for NyxAssassinState {
    fn state_hash(&self, h: &mut Fnv) {
        if !self.is_empty() {
            h.u8(0x8b);
            self.impales.state_hash(h);
            self.carapace.state_hash(h);
            self.scarab_hurt.state_hash(h);
        }
    }
}

#[cfg(test)]
impl crate::engine::Specimen for NyxAssassinState {
    fn low() -> Self {
        Self::default()
    }
    fn high() -> Self {
        Self {
            impales: Vec::new(),
            carapace: Vec::new(),
            scarab_hurt: vec![ScarabHurt {
                unit: crate::engine::Specimen::high(),
                last_tick: 1,
            }],
        }
    }
}

impl World {
    /// Whether `unit` is currently Burrowed (`modifier_nyx_assassin_burrow`).
    pub(crate) fn is_burrowed(&self, unit: Entity) -> bool {
        self.modifiers
            .get(unit)
            .is_some_and(|m| m.active().any(|h| h.kind.effect_id() == Ef::NYX_BURROW))
    }

    /// Bonus cast range granted by Burrow to Impale and Mind Flare (`+400`).
    pub(crate) fn burrow_cast_range_bonus(&self, unit: Entity, id: Ab) -> i32 {
        if matches!(id, Ab::NYX_IMPALE | Ab::MIND_FLARE) && self.is_burrowed(unit) {
            self.ab_int(unit, &NYX_ASSASSIN_BURROW, "cast_range", 0)
        } else {
            0
        }
    }

    /// Cooldown reduction percentage granted by Burrow to Impale and Mind Flare (`25%`).
    pub(crate) fn burrow_cooldown_reduction_pct(&self, unit: Entity, id: Ab) -> i32 {
        if matches!(id, Ab::NYX_IMPALE | Ab::MIND_FLARE) && self.is_burrowed(unit) {
            self.ab_int(unit, &NYX_ASSASSIN_BURROW, "cooldown_reduction", 0)
                .clamp(0, 99)
        } else {
            0
        }
    }

    /// Q — Impale: sends rock spikes in a straight line dealing Magical damage (hits BKB'd
    /// enemies) and knocking non-BKB enemies airborne (strong-dispellable stun).
    pub(crate) fn cast_nyx_impale(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        let Some((from, to, side)) =
            self.validate_point_cast(caster, Ab::NYX_IMPALE, target, Some(0))
        else {
            return false;
        };
        let fallback = self
            .transform
            .get(caster)
            .map_or(Angle::default(), |t| t.facing);
        let dir = unit_direction(from, to, fallback);
        let speed = self
            .ab_int(caster, &NYX_ASSASSIN_IMPALE, "speed", level)
            .max(1);
        let width = self.ab_aoe(caster, &NYX_ASSASSIN_IMPALE, "width", level);
        let base_length = self.ab_int(caster, &NYX_ASSASSIN_IMPALE, "length", level);
        let length = (base_length + self.burrow_cast_range_bonus(caster, Ab::NYX_IMPALE)).max(1);
        let damage = self.ab_int(caster, &NYX_ASSASSIN_IMPALE, "impale_damage", level);
        let stun_ticks = self
            .ab_ticks(caster, &NYX_ASSASSIN_IMPALE, "duration", level)
            .max(1);
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);

        if self.nyx.impales.len() >= MAX_NYX_IMPALES {
            self.nyx.impales.remove(0);
        }
        self.nyx.impales.push(NyxImpale {
            owner: caster,
            team: side,
            pos: from,
            dir,
            distance_left: rules::units(length),
            speed_per_tick: per_tick(rules::units(speed)),
            width,
            damage,
            damage_amp_bp: amp,
            stun_ticks,
            hit: Vec::new(),
        });
        true
    }

    /// W — Mind Flare (`nyx_assassin_jolt`): unit-targeted Magical damage scaling off target's
    /// Max Mana + burns a percentage of target's Max Mana. Linken's/Lotus handled by `cast.rs`.
    pub(crate) fn cast_mind_flare(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        let Some(cast) = self.validate_unit_cast(caster, Ab::MIND_FLARE, target, None, false)
        else {
            return false;
        };
        let on = cast.target;
        let max_mana = self.stats.get(on).map_or(0, |s| s.max_mana.to_int());
        let dmg_pct = self.ab_int(caster, &NYX_ASSASSIN_JOLT, "max_mana_as_damage_pct", level);
        let burn_val = self.ab_val(caster, &NYX_ASSASSIN_JOLT, "mana_burn_pct", level);
        let damage =
            (i64::from(max_mana) * i64::from(dmg_pct) / 100).clamp(0, i64::from(i32::MAX)) as i32;
        // `burn_val.0` is in thousandths (e.g. 12.5% = 12_500).
        let burn_mana = (i64::from(max_mana) * i64::from(burn_val.0) / 100_000)
            .clamp(0, i64::from(i32::MAX)) as i32;
        if burn_mana > 0
            && !self.is_debuff_immune(on)
            && !self.stats.get(on).is_some_and(|s| s.spell_immune)
            && let Some(mp) = self.mana.get_mut(on)
        {
            mp.mana = (mp.mana - Fixed::from_int(burn_mana)).max(Fixed::ZERO);
        }
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);
        self.push_hit_with_amp(
            Some(caster),
            on,
            damage,
            Dk::Magical,
            amp,
            Some(Inflictor::Ability(Ab::MIND_FLARE)),
        );
        true
    }

    /// E — Spiked Carapace: reflects and negates the first damage instance from each enemy controlled by a player
    /// for 2.0s and stuns them. Does NOT break Vendetta invisibility. When cast while Burrowed,
    /// also immediately stuns all non-BKB enemies within `carapace_radius` (350).
    pub(crate) fn cast_spiked_carapace(&mut self, caster: Entity, level: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let dur = self
            .ab_ticks(
                caster,
                &NYX_ASSASSIN_SPIKED_CARAPACE,
                "reflect_duration",
                level,
            )
            .max(1);
        self.nyx.carapace.retain(|t| t.wearer != caster);
        self.apply_ability_mod(
            caster,
            Mk::StatMod {
                effect: Ef::NYX_SPIKED_CARAPACE,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::NONE,
            },
            Some(caster),
            Ab::SPIKED_CARAPACE,
            Some(dur),
        );
        if self.is_burrowed(caster)
            && let Some(pos) = self.pos(caster)
        {
            let radius = self.ab_int(caster, &NYX_ASSASSIN_BURROW, "carapace_radius", 0);
            let stun_ticks = self
                .ab_ticks(
                    caster,
                    &NYX_ASSASSIN_SPIKED_CARAPACE,
                    "stun_duration",
                    level,
                )
                .max(1);
            // Raw `radius` passed to `enemies_in_radius` (already widens by AoE bonus!).
            let victims = self.enemies_in_radius(caster, pos, radius, false);
            for victim in victims {
                self.apply_ability_mod(
                    victim,
                    Mk::StatMod {
                        effect: Ef::STUNNED,
                        dispel: CoreDispel::Strong,
                        stackable: false,
                        delta: StatDelta::ZERO,
                        flags: ModFlags::STUNNED,
                    },
                    Some(caster),
                    Ab::SPIKED_CARAPACE,
                    Some(stun_ticks),
                );
                self.refresh_stats_of(victim);
            }
        }
        true
    }

    /// Resolves a Spiked Carapace reflection triggered in `hitting_system`.
    pub(crate) fn trigger_spiked_carapace(&mut self, trig: CarapaceTrigger) {
        if !self.alive(trig.attacker) {
            return;
        }
        let lvl = usize::from(self.carried_level(trig.wearer, Ab::SPIKED_CARAPACE).max(1) - 1);
        let reflect_pct = self.ab_int(
            trig.wearer,
            &NYX_ASSASSIN_SPIKED_CARAPACE,
            "damage_reflect_pct",
            lvl,
        );
        let stun_ticks = self
            .ab_ticks(
                trig.wearer,
                &NYX_ASSASSIN_SPIKED_CARAPACE,
                "stun_duration",
                lvl,
            )
            .max(1);
        let reflected_amount = (i64::from(trig.amount) * i64::from(reflect_pct) / 100)
            .clamp(0, i64::from(i32::MAX)) as i32;
        if reflected_amount > 0 {
            self.hits.push_back(Hit {
                source: Some(trig.wearer),
                target: trig.attacker,
                inflictor: Some(Inflictor::Ability(Ab::SPIKED_CARAPACE)),
                amount: reflected_amount,
                kind: trig.kind,
                damage_amp_bp: rules::NOMINAL_BP,
                attack: false,
                spell: true,
                striker: None,
                pierces: false,
                uphill: false,
                effect: HitEffect::None,
                blockable_source_team: None,
                proc: None,
                laid: Laid::NONE,
                removal: false,
                spares: false,
                reflected: true,
                pierces_immunity: false,
                riders: Riders::NONE,
                category: Category::Plain,
                no_lifesteal: true,
                chaos_strike: false,
                vendetta: None,
                tidebringer: None,
            });
        }
        if !self.is_debuff_immune(trig.attacker)
            && !self
                .stats
                .get(trig.attacker)
                .is_some_and(|s| s.spell_immune)
        {
            self.apply_ability_mod(
                trig.attacker,
                Mk::StatMod {
                    effect: Ef::STUNNED,
                    dispel: CoreDispel::Strong,
                    stackable: false,
                    delta: StatDelta::ZERO,
                    flags: ModFlags::STUNNED,
                },
                Some(trig.wearer),
                Ab::SPIKED_CARAPACE,
                Some(stun_ticks),
            );
            self.refresh_stats_of(trig.attacker);
        }
    }

    /// D — Burrow (Scepter): roots, disarms, turns invisible, grants 40% damage reduction,
    /// triples Scarab Metabolism regen, +400 cast range & 25% CDR on Impale/Mind Flare.
    pub(crate) fn cast_burrow(&mut self, caster: Entity, _level: usize) -> bool {
        if !self.alive(caster) || self.is_burrowed(caster) {
            return false;
        }
        self.break_vendetta(caster);
        let dmg_red = self
            .ab_int(caster, &NYX_ASSASSIN_BURROW, "damage_reduction", 0)
            .clamp(0, 100) as i16;
        self.forget_walk(caster);
        self.apply_ability_mod(
            caster,
            Mk::StatMod {
                effect: Ef::NYX_BURROW,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta {
                    incoming_damage_pct: -dmg_red,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::ROOTED
                    .and(ModFlags::DISARMED)
                    .and(ModFlags::INVISIBLE),
            },
            Some(caster),
            Ab::BURROW,
            None,
        );
        self.refresh_stats_of(caster);
        true
    }

    /// F — Unburrow (Scepter linked sub-ability): exits Burrow cleanly.
    pub(crate) fn cast_unburrow(&mut self, caster: Entity, _level: usize) -> bool {
        if !self.is_burrowed(caster) {
            return false;
        }
        self.remove_modifiers_where(caster, RemovalReason::Consumed, |h| {
            h.kind.effect_id() == Ef::NYX_BURROW
        });
        self.refresh_stats_of(caster);
        true
    }

    /// R — Vendetta: phased invisibility + bonus MS + attack range; attacking out of Vendetta
    /// deals massive Pure bonus damage (pierces BKB) and applies 4s Break. With Shard, also grants
    /// 15s of free pathing and +200 flat MS.
    pub(crate) fn cast_vendetta(&mut self, caster: Entity, level: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        if self.is_burrowed(caster) {
            self.remove_modifiers_where(caster, RemovalReason::Consumed, |h| {
                h.kind.effect_id() == Ef::NYX_BURROW
            });
        }
        let dur = self
            .ab_ticks(caster, &NYX_ASSASSIN_VENDETTA, "duration", level)
            .max(1);
        let ms_pct = self
            .ab_int(caster, &NYX_ASSASSIN_VENDETTA, "movement_speed", level)
            .clamp(0, 100) as i16;
        let atk_range = self
            .ab_int(caster, &NYX_ASSASSIN_VENDETTA, "attack_range_bonus", level)
            .clamp(0, i32::from(i16::MAX)) as i16;
        self.apply_ability_mod(
            caster,
            Mk::StatMod {
                effect: Ef::NYX_VENDETTA,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta {
                    move_speed_pct: ms_pct,
                    attack_range: atk_range,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::INVISIBLE.and(ModFlags::PHASED),
            },
            Some(caster),
            Ab::VENDETTA,
            Some(dur),
        );
        let shard_dur = self.ab_ticks(
            caster,
            &NYX_ASSASSIN_VENDETTA,
            "free_pathing_duration",
            level,
        );
        let shard_ms = self
            .ab_int(
                caster,
                &NYX_ASSASSIN_VENDETTA,
                "free_pathing_movement_speed_bonus",
                level,
            )
            .clamp(0, i32::from(i16::MAX)) as i16;
        if shard_dur > 0 {
            self.apply_ability_mod(
                caster,
                Mk::StatMod {
                    effect: Ef::NYX_VENDETTA_FAST,
                    dispel: CoreDispel::No,
                    stackable: false,
                    delta: StatDelta {
                        move_speed: shard_ms,
                        ..StatDelta::ZERO
                    },
                    flags: ModFlags::FREE_PATHING,
                },
                Some(caster),
                Ab::VENDETTA,
                Some(shard_dur),
            );
        }
        self.refresh_stats_of(caster);
        true
    }

    /// Removes Vendetta invisibility and Shard free-pathing buff.
    pub(crate) fn break_vendetta(&mut self, unit: Entity) {
        let removed = self.remove_modifiers_where(unit, RemovalReason::Consumed, |h| {
            matches!(h.kind.effect_id(), Ef::NYX_VENDETTA | Ef::NYX_VENDETTA_FAST)
        });
        if removed > 0 {
            self.refresh_stats_of(unit);
        }
    }

    fn has_vendetta(&self, unit: Entity) -> bool {
        self.modifiers.get(unit).is_some_and(|mods| {
            mods.active()
                .any(|held| held.kind.effect_id() == Ef::NYX_VENDETTA)
        })
    }

    pub(crate) fn vendetta_attack_point(&self, attacker: Entity, point: u32) -> u32 {
        if !self.has_vendetta(attacker) {
            return point;
        }
        let level = usize::from(self.carried_level(attacker, Ab::VENDETTA).saturating_sub(1));
        let bonus = self.ab_int(
            attacker,
            &NYX_ASSASSIN_VENDETTA,
            "attack_animation_bonus",
            level,
        );
        point * (100 - bonus.clamp(0, 100) as u32) / 100
    }

    /// Consumes Vendetta on launch and carries its damage and Break to impact.
    pub(crate) fn consume_vendetta_on_attack(
        &mut self,
        attacker: Entity,
    ) -> Option<VendettaStrike> {
        if !self.has_vendetta(attacker) {
            return None;
        }
        self.break_vendetta(attacker);
        let lvl = usize::from(self.carried_level(attacker, Ab::VENDETTA).max(1) - 1);
        let bonus_damage = self.ab_int(attacker, &NYX_ASSASSIN_VENDETTA, "bonus_damage", lvl);
        let break_ticks = self.ab_ticks(attacker, &NYX_ASSASSIN_VENDETTA, "break_duration", lvl);
        Some(VendettaStrike {
            bonus_damage,
            break_ticks,
        })
    }

    /// Applies Vendetta's bonus Pure damage (piercing BKB) and Break debuff when the attack lands.
    pub(crate) fn on_vendetta_attack_landed(
        &mut self,
        attacker: Entity,
        target: Entity,
        VendettaStrike {
            bonus_damage,
            break_ticks,
        }: VendettaStrike,
    ) {
        if !self.foes(attacker, target) || !self.living_unit(target) {
            return;
        }
        if bonus_damage > 0 {
            self.hits.push_back(Hit {
                source: Some(attacker),
                target,
                inflictor: Some(Inflictor::Ability(Ab::VENDETTA)),
                amount: bonus_damage,
                kind: Dk::Pure,
                damage_amp_bp: self.outgoing_spell_amp_bp(Some(attacker), Dk::Pure),
                attack: false,
                spell: true,
                striker: None,
                pierces: false,
                uphill: false,
                effect: HitEffect::None,
                blockable_source_team: None,
                proc: None,
                laid: Laid::NONE,
                removal: false,
                spares: false,
                reflected: false,
                pierces_immunity: true,
                riders: Riders::NONE,
                category: Category::Plain,
                no_lifesteal: false,
                chaos_strike: false,
                vendetta: None,
                tidebringer: None,
            });
        }
        if break_ticks > 0
            && !self.is_debuff_immune(target)
            && !self.stats.get(target).is_some_and(|s| s.spell_immune)
        {
            self.apply_ability_mod(
                target,
                Mk::StatMod {
                    effect: Ef::NYX_VENDETTA_BREAK,
                    dispel: CoreDispel::No,
                    stackable: false,
                    delta: StatDelta::ZERO,
                    flags: ModFlags::BROKEN,
                },
                Some(attacker),
                Ab::VENDETTA,
                Some(break_ticks),
            );
            self.refresh_stats_of(target);
        }
    }

    /// Records non-removal `breaks_regen` enemy damage for Scarab Metabolism's out-of-combat timer.
    pub(crate) fn on_damage_nyx_assassin(&mut self, felt: &[Landed]) {
        for blow in felt {
            if blow.amount <= 0 || blow.removal {
                continue;
            }
            let Some(src) = blow.source else {
                continue;
            };
            if src == blow.target || !self.foes(src, blow.target) {
                continue;
            }
            let breaks = self
                .kind
                .get(src)
                .zip(self.team.get(src))
                .is_some_and(|(&k, &s)| bota_core::breaks_regen(k, s, blow.side));
            if !breaks {
                continue;
            }
            if self.carried_level(blow.target, Ab::SCARAB_METABOLISM) == 0 {
                continue;
            }
            if let Some(entry) = self
                .nyx
                .scarab_hurt
                .iter_mut()
                .find(|s| s.unit == blow.target)
            {
                entry.last_tick = self.tick;
            } else {
                if self.nyx.scarab_hurt.len() >= MAX_SCARAB_TRACKS {
                    self.nyx.scarab_hurt.remove(0);
                }
                self.nyx.scarab_hurt.push(ScarabHurt {
                    unit: blow.target,
                    last_tick: self.tick,
                });
            }
        }
    }

    /// Computes Scarab Metabolism active state for `unit` and updates its visible buff modifier.
    fn tick_scarab_metabolism(&mut self) {
        let carriers: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&e| {
                self.alive(e)
                    && !self.wears_illusion(e)
                    && self.carried_level(e, Ab::SCARAB_METABOLISM) > 0
            })
            .collect();
        for unit in carriers {
            let broken = self.broken(unit);
            let burrowed = self.is_burrowed(unit);
            let breaks_on_dmg =
                self.ab_int(unit, &NYX_ASSASSIN_SCARAB_METABOLISM, "breaks_on_damage", 0) > 0;
            let ooc_ticks = self.ab_ticks(
                unit,
                &NYX_ASSASSIN_SCARAB_METABOLISM,
                "out_of_combat_time",
                0,
            );
            let in_combat = breaks_on_dmg
                && !burrowed
                && self
                    .nyx
                    .scarab_hurt
                    .iter()
                    .find(|s| s.unit == unit)
                    .is_some_and(|s| self.tick.saturating_sub(s.last_tick) < ooc_ticks);
            let active = !broken && !in_combat;
            let had = self.modifiers.get(unit).is_some_and(|m| {
                m.active()
                    .any(|h| h.kind.effect_id() == Ef::NYX_SCARAB_METABOLISM)
            });
            if active && !had {
                // Bonus MS and regen are computed dynamically in `stats.rs` so level-ups and
                // L25R updates apply immediately without stale baked deltas.
                self.apply_ability_mod(
                    unit,
                    Mk::StatMod {
                        effect: Ef::NYX_SCARAB_METABOLISM,
                        dispel: CoreDispel::No,
                        stackable: false,
                        delta: StatDelta::ZERO,
                        flags: ModFlags::NONE,
                    },
                    Some(unit),
                    Ab::SCARAB_METABOLISM,
                    None,
                );
                self.refresh_stats_of(unit);
            } else if !active && had {
                self.remove_modifiers_where(unit, RemovalReason::Consumed, |h| {
                    h.kind.effect_id() == Ef::NYX_SCARAB_METABOLISM
                });
                self.refresh_stats_of(unit);
            }
        }
    }

    pub(crate) fn tick_nyx_assassin(&mut self) {
        self.tick_scarab_metabolism();
        // Unburrow cleanly if Scepter is lost.
        let burrowed_units: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&e| self.is_burrowed(e) && !self.has_scepter(e))
            .collect();
        for u in burrowed_units {
            self.remove_modifiers_where(u, RemovalReason::Consumed, |h| {
                h.kind.effect_id() == Ef::NYX_BURROW
            });
            self.refresh_stats_of(u);
        }
        // Prune expired Spiked Carapace tracks.
        self.nyx.carapace.retain(|t| {
            self.modifiers.get(t.wearer).is_some_and(|m| {
                m.active()
                    .any(|h| h.kind.effect_id() == Ef::NYX_SPIKED_CARAPACE)
            })
        });
        self.tick_nyx_impales();
    }

    fn tick_nyx_impales(&mut self) {
        if self.nyx.impales.is_empty() {
            return;
        }
        let impales = std::mem::take(&mut self.nyx.impales);
        let mut kept = Vec::with_capacity(impales.len());
        for mut imp in impales {
            let prev = imp.pos;
            let step = imp.speed_per_tick.min(imp.distance_left);
            let next = bota_core::clamp_to_map(step_in_direction(prev, imp.dir, step));
            imp.pos = next;
            imp.distance_left = Fixed {
                raw: imp.distance_left.raw.saturating_sub(step.raw).max(0),
            };
            let victims: Vec<Entity> = self
                .entities
                .iter()
                .filter(|&e| {
                    !imp.hit.contains(&e)
                        && self.valid_area_enemy(imp.team, e, true)
                        && self.pos(e).is_some_and(|p| {
                            let hull = self.hull.get(e).map_or(Fixed::ZERO, |h| h.bound);
                            let r = i64::from(rules::units(imp.width).raw + hull.raw);
                            segment_distance_squared(p, prev, next) <= r * r
                        })
                })
                .collect();
            for victim in victims {
                imp.hit.push(victim);
                self.push_hit_with_amp(
                    Some(imp.owner),
                    victim,
                    imp.damage,
                    Dk::Magical,
                    imp.damage_amp_bp,
                    Some(Inflictor::Ability(Ab::NYX_IMPALE)),
                );
                self.apply_ability_mod(
                    victim,
                    Mk::StatMod {
                        effect: Ef::NYX_IMPALE,
                        dispel: CoreDispel::Strong,
                        stackable: false,
                        delta: StatDelta::ZERO,
                        flags: ModFlags::STUNNED,
                    },
                    Some(imp.owner),
                    Ab::NYX_IMPALE,
                    Some(imp.stun_ticks),
                );
                self.refresh_stats_of(victim);
            }
            if imp.distance_left > Fixed::ZERO {
                kept.push(imp);
            }
        }
        self.nyx.impales = kept;
    }

    pub(crate) fn teardown_nyx_assassin(&mut self, entity: Entity, full: bool) {
        self.nyx.carapace.retain(|t| t.wearer != entity);
        self.nyx.scarab_hurt.retain(|s| s.unit != entity);
        self.remove_modifiers_where(entity, RemovalReason::Teardown, |h| {
            matches!(
                h.kind.effect_id(),
                Ef::NYX_BURROW | Ef::NYX_VENDETTA | Ef::NYX_VENDETTA_FAST | Ef::NYX_SPIKED_CARAPACE
            )
        });
        if full {
            self.nyx.impales.retain(|imp| imp.owner != entity);
            self.remove_modifiers_where(entity, RemovalReason::Teardown, |h| {
                h.kind.effect_id() == Ef::NYX_SCARAB_METABOLISM
            });
        }
    }
}
