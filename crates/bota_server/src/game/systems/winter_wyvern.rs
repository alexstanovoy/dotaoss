//! Winter Wyvern (`npc_dota_hero_winter_wyvern`) — Arctic Burn (including Scepter toggle),
//! Splinter Blast, Cold Embrace (including Shard damage buff), Eldwurm's Edda (innate),
//! and Winter's Curse.

use bota_core::heroes::winter_wyvern::data::WINTER_WYVERN_SPLINTER_BLAST;
use bota_core::{Dispel, ModFlags, ModifierKind, StatDelta, isqrt64, per_tick, rules};
use bota_proto::{
    AbilityId, DamageKind, EffectId, Fixed, Inflictor, ItemId, RejectReason, Target, Team, UnitKind,
};

use crate::engine::{Entity, Specimen, StateHash};
use crate::game::{
    CooldownAdjust, ItemStack, Modifier, RemovalReason, TrackingPayload, TrackingProjectile, World,
};
use bota_core::heroes::winter_wyvern::data::{
    WINTER_WYVERN_ARCTIC_BURN_V, WINTER_WYVERN_COLD_EMBRACE_V, WINTER_WYVERN_ELDWURMS_EDDA_V,
    WINTER_WYVERN_SPLINTER_BLAST_V, WINTER_WYVERN_WINTERS_CURSE_V,
};

pub const MAX_ARCTIC_BURN_HITS: usize = 64;
pub const MAX_EDDA_GRANTED: usize = 16;
const MAX_WINTERS_CURSES: usize = 32;
const MAX_CURSE_ENTRANTS: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
struct CurseDuration {
    target: Entity,
    entrants: Vec<Entity>,
    duration_ms: i32,
}

/// Match-scoped Winter Wyvern runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
#[state_hash(ext = 0x67)]
pub struct WinterWyvernState {
    /// `(caster, victim)` pairs already burned during the current non-Scepter Arctic Burn flight.
    pub arctic_burn_hits: Vec<(Entity, Entity)>,
    /// Heroes that have already received their starting Eldwurm's Edda.
    pub edda_granted: Vec<Entity>,
    curse_durations: Vec<CurseDuration>,
}

impl WinterWyvernState {
    pub fn is_idle(&self) -> bool {
        let Self {
            arctic_burn_hits,
            edda_granted,
            curse_durations,
        } = self;
        arctic_burn_hits.is_empty() && edda_granted.is_empty() && curse_durations.is_empty()
    }
}
impl World {
    pub(crate) fn is_arctic_burn_active(&self, unit: Entity) -> bool {
        self.has_effect(unit, EffectId::ARCTIC_BURN_FLIGHT)
    }

    /// Q — Arctic Burn: grants unobstructed flying movement, bonus attack range, and current-HP%
    /// burning attacks. With Aghanim's Scepter, toggles flight on/off draining mana per second
    /// with bonus movement speed.
    pub(crate) fn cast_arctic_burn(
        &mut self,
        caster: Entity,
        lvl: usize,
    ) -> Option<CooldownAdjust> {
        if !self.alive(caster) {
            return None;
        }
        let idx = lvl.min(4);
        let data = &WINTER_WYVERN_ARCTIC_BURN_V;
        let scepter = self.has_scepter(caster);

        if scepter && self.is_arctic_burn_active(caster) {
            self.end_arctic_burn(caster);
            return Some(CooldownAdjust::Set(0));
        }

        self.winter_wyvern
            .arctic_burn_hits
            .retain(|&(c, _)| c != caster);
        let range_bonus = self.lv_int(caster, &data.attack_range_bonus, idx) as i16;
        let ms_pct = if scepter {
            self.lv_int(caster, &data.movement_scepter, idx) as i16
        } else {
            0
        };
        let dur = if scepter {
            None
        } else {
            Some(self.lv_ticks(caster, &data.duration, idx).max(1))
        };
        self.apply_ability_stat_mod(
            caster,
            ModifierKind::StatMod {
                effect: EffectId::ARCTIC_BURN_FLIGHT,
                dispel: Dispel::No,
                stackable: false,
                delta: StatDelta {
                    attack_range: range_bonus,
                    move_speed_pct: ms_pct,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::FLIES
                    .and(ModFlags::FLYING_VISION)
                    .and(ModFlags::FREE_PATHING),
            },
            Some(caster),
            AbilityId::ARCTIC_BURN,
            dur,
        );
        Some(if scepter {
            CooldownAdjust::Set(0)
        } else {
            CooldownAdjust::None
        })
    }

    fn end_arctic_burn(&mut self, caster: Entity) {
        self.remove_modifiers_where(caster, RemovalReason::Expired, |h| {
            h.kind.effect_id() == EffectId::ARCTIC_BURN_FLIGHT
        });
    }

    pub(super) fn finish_arctic_burn(&mut self, caster: Entity) {
        self.winter_wyvern
            .arctic_burn_hits
            .retain(|&(c, _)| c != caster);
        self.ensure_stats(caster);
        if self.pathing_flight(caster) {
            return;
        }
        let r = self.lv_aoe(
            caster,
            &WINTER_WYVERN_ARCTIC_BURN_V.tree_destruction_radius,
            0,
        );
        self.settle_free_pathing_end(caster, Some(r));
    }

    /// Applies Arctic Burn slow + current-HP% Magical DoT when an attack lands while flying.
    pub(crate) fn on_attack_landed_winter_wyvern(&mut self, by: Entity, on: Entity) {
        if !self.is_arctic_burn_active(by)
            || self.wears_illusion(by)
            || !self.alive(on)
            || self.structure(on)
            || matches!(self.kind.get(on), Some(UnitKind::Ward | UnitKind::Roshan))
        {
            return;
        }
        let scepter = self.has_scepter(by);
        if !scepter && self.winter_wyvern.arctic_burn_hits.contains(&(by, on)) {
            return;
        }
        if !scepter {
            if self.winter_wyvern.arctic_burn_hits.len() >= MAX_ARCTIC_BURN_HITS {
                self.winter_wyvern.arctic_burn_hits.remove(0);
            }
            self.winter_wyvern.arctic_burn_hits.push((by, on));
        }

        let lvl = self.carried_level(by, AbilityId::ARCTIC_BURN).max(1);
        let idx = usize::from(lvl - 1).min(4);
        let data = &WINTER_WYVERN_ARCTIC_BURN_V;
        let pct_dmg = self.lv_int(by, &data.percent_damage, idx);
        let tick_rate = self.lv_ticks(by, &data.tick_rate, idx).max(1) as u16;
        let slow = self.lv_int(by, &data.move_slow, idx) as i16;
        let dur = self.lv_ticks(by, &data.damage_duration, idx).max(1);

        // Attach unconditionally: `modifier_suppressed_by_immunity` keeps slow dormant under BKB
        // while Magical periodic ticks still deal BKB-mitigated damage.
        self.apply_ability_stat_mod(
            on,
            ModifierKind::Periodic {
                effect: EffectId::ARCTIC_BURN_SLOW,
                dispel: Dispel::Basic,
                interval_ticks: tick_rate,
                amount: pct_dmg,
                kind: DamageKind::Magical,
                is_heal: false,
                lethal: false,
                since: self.tick,
                delta: StatDelta {
                    move_speed_pct: -slow,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
            },
            Some(by),
            AbilityId::ARCTIC_BURN,
            Some(dur),
        );
    }

    /// Periodic beat for `EffectId::ARCTIC_BURN_SLOW`: deals `percent_damage`% of current HP per second.
    pub(crate) fn pulse_arctic_burn(
        &mut self,
        victim: Entity,
        caster: Option<Entity>,
        pct_per_sec: i32,
        interval_ticks: u16,
    ) {
        if !self.alive(victim) || pct_per_sec <= 0 {
            return;
        }
        let cur_hp = self.health.get(victim).map_or(0, |h| h.hp.to_int());
        let dmg = (i64::from(cur_hp) * i64::from(pct_per_sec) * i64::from(interval_ticks)
            / (100 * i64::from(rules::TICKS_PER_SECOND))) as i32;
        if dmg <= 0 {
            return;
        }
        let amp = self.outgoing_spell_amp_bp(caster, DamageKind::Magical);
        let mut hit = crate::game::Hit::spell(
            caster,
            Some(Inflictor::Ability(AbilityId::ARCTIC_BURN)),
            victim,
            dmg,
            DamageKind::Magical,
            amp,
        );
        hit.spares = true;
        self.hits.push_back(hit);
    }

    /// W — Splinter Blast: launches a harmless primary projectile at `target` that shatters onto
    /// all nearby enemies for Magical damage + movement slow (+ L25L stun).
    pub(crate) fn cast_splinter_blast(
        &mut self,
        caster: Entity,
        lvl: usize,
        target: Target,
    ) -> bool {
        let Target::Unit(id) = target else {
            return false;
        };
        let Some(on) = self.of_wire(id).filter(|&u| self.alive(u)) else {
            return false;
        };
        if !self.alive(caster) || on == caster || !self.can_see_of(caster, on) {
            return false;
        }
        let Some(kind) = self.kind.get(on).copied() else {
            return false;
        };
        if !bota_core::TargetFilter::HEROES_AND_BASIC.takes(kind, true) {
            return false;
        }
        if self
            .stats
            .get(on)
            .is_none_or(|s| s.invulnerable || s.out_of_world)
        {
            return false;
        }
        let idx = lvl.min(4);
        let data = &WINTER_WYVERN_SPLINTER_BLAST;
        let range = data.cast_range.first().copied().unwrap_or(1150);
        if !self.within_reach(
            caster,
            on,
            rules::units(self.reach_of(caster, range) + rules::CAST_RANGE_MOTION_BUFFER),
        ) {
            return false;
        }
        let values = &WINTER_WYVERN_SPLINTER_BLAST_V;
        let base_speed = self.lv_int(caster, &values.projectile_speed, idx).max(1);
        let max_time = self.lv_int(caster, &values.projectile_max_time, idx).max(1);
        let (Some(from), Some(to), Some(&source_team)) =
            (self.pos(caster), self.pos(on), self.team.get(caster))
        else {
            return false;
        };
        let dist = (isqrt64(from.distance_squared(to)) >> Fixed::FRAC_BITS) as i32;
        self.spawn_tracking_projectile(
            from,
            source_team,
            TrackingProjectile {
                owner: caster,
                target: on,
                last_pos: to,
                speed: base_speed.max(dist / max_time),
                disjointable: false,
                payload: TrackingPayload::SplinterBlast {
                    level: idx as u8 + 1,
                    source_team,
                    blockable: self.foes(caster, on),
                    reflected: self.item_wave_c.reflecting,
                },
            },
        );
        true
    }

    /// Resolves Splinter Blast's primary projectile impact: checks Linken's/Lotus on enemy primary
    /// target, then shatters secondary projectiles onto all enemies within `split_radius`.
    pub(crate) fn splinter_blast_primary_impact(
        &mut self,
        missile: Entity,
        proj: TrackingProjectile,
    ) {
        let TrackingPayload::SplinterBlast {
            level,
            blockable,
            reflected,
            source_team,
        } = proj.payload
        else {
            return;
        };
        self.emit_projectile_landed(
            missile,
            Inflictor::Ability(AbilityId::SPLINTER_BLAST),
            proj.owner,
            proj.target,
            proj.last_pos,
        );
        if blockable && self.block_splinter_blast(proj, level, reflected, source_team) {
            return;
        }
        self.shatter_splinter_blast(proj, level, reflected, source_team);
    }

    fn block_splinter_blast(
        &mut self,
        proj: TrackingProjectile,
        level: u8,
        reflected: bool,
        source_team: Team,
    ) -> bool {
        if !self.alive(proj.target) {
            return false;
        }
        if self
            .stats
            .get(proj.target)
            .is_some_and(|s| s.invulnerable || s.out_of_world)
        {
            return self.try_spell_block(proj.target, source_team);
        }
        if !reflected
            && !self.item_wave_c.reflecting
            && self.alive(proj.owner)
            && self
                .team
                .get(proj.target)
                .is_some_and(|&t| t != source_team)
            && self.has_echo_shell(proj.target)
        {
            let target_side = self.team.get(proj.target).copied().unwrap_or(source_team);
            let from = self.pos(proj.target).unwrap_or(proj.last_pos);
            let to = self.pos(proj.owner).unwrap_or(from);
            self.spawn_tracking_projectile(
                from,
                target_side,
                TrackingProjectile {
                    owner: proj.target,
                    target: proj.owner,
                    last_pos: to,
                    speed: proj.speed,
                    disjointable: false,
                    payload: TrackingPayload::SplinterBlast {
                        level,
                        source_team: target_side,
                        blockable: true,
                        reflected: true,
                    },
                },
            );
            if self.has_effect(proj.target, EffectId::COUNTERSPELL) {
                self.on_counterspell_reflect(proj.target, proj.owner);
            }
        }
        self.try_spell_block(proj.target, source_team)
    }

    fn shatter_splinter_blast(
        &mut self,
        proj: TrackingProjectile,
        level: u8,
        reflected: bool,
        source_team: Team,
    ) {
        let caster = proj.owner;
        if !self.entities.contains(caster) {
            return;
        }
        let idx = usize::from(level.saturating_sub(1));
        let data = &WINTER_WYVERN_SPLINTER_BLAST_V;
        let split_r = self.lv_int(caster, &data.split_radius, idx);
        let damage = self.lv_int(caster, &data.damage, idx).max(1);
        let slow = self.lv_int(caster, &data.bonus_movespeed, idx) as i16;
        let slow_dur = self.lv_ticks(caster, &data.slow_duration, idx);
        let stun_ticks = self.lv_ticks(caster, &data.stun_duration, idx) as u16;
        let sec_speed = self
            .lv_int(caster, &data.secondary_projectile_speed, idx)
            .max(1);
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);
        let slow_mod = Some(ModifierKind::StatMod {
            effect: EffectId::SPLINTER_BLAST_SLOW,
            dispel: Dispel::Basic,
            stackable: false,
            delta: StatDelta {
                move_speed_pct: slow,
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
        });

        for enemy in self.enemy_area_targets(caster, proj.last_pos, split_r, true) {
            if enemy == proj.target {
                continue;
            }
            let last_pos = self.pos(enemy).unwrap_or(proj.last_pos);
            self.spawn_tracking_projectile(
                proj.last_pos,
                source_team,
                TrackingProjectile {
                    owner: caster,
                    target: enemy,
                    last_pos,
                    speed: sec_speed,
                    disjointable: true,
                    payload: TrackingPayload::SpellHit {
                        lance_summon: None,
                        ability: AbilityId::SPLINTER_BLAST,
                        damage,
                        damage_kind: DamageKind::Magical,
                        damage_amp_bp: amp,
                        stun_ticks,
                        modifier: slow_mod,
                        modifier_ticks: slow_dur,
                        aoe_radius: 0,
                        pierces_bkb: true,
                        blockable: false,
                        reflected,
                        source_team,
                    },
                },
            );
        }
    }

    /// E — Cold Embrace: friendly-only ice cocoon stunning the ally while granting 100% Physical
    /// damage immunity and base + %max-HP healing per second.
    pub(crate) fn cast_cold_embrace(&mut self, caster: Entity, lvl: usize, target: Target) -> bool {
        let Some(on) = self.cold_embrace_target(caster, lvl, target) else {
            return false;
        };
        let data = &WINTER_WYVERN_COLD_EMBRACE_V;
        let dur = self.lv_ticks(caster, &data.duration, lvl).max(1);
        let interval = self.lv_ticks(caster, &data.tick_interval, lvl).max(1) as u16;
        let heal_add = self.lv_int(caster, &data.heal_additive, lvl);
        let heal_pct_milli = self.lv(caster, &data.heal_percentage, lvl).0;
        let max_hp = self.stats.get(on).map_or(0, |s| s.max_hp.to_int());
        let heal_per_sec = heal_add + (max_hp * heal_pct_milli / 100_000);
        let heal_per_beat = (i64::from(heal_per_sec) * i64::from(interval)
            / i64::from(rules::TICKS_PER_SECOND))
        .max(1) as i32;

        self.cancel_action(on);
        self.apply_ability_stat_mod(
            on,
            ModifierKind::Periodic {
                effect: EffectId::COLD_EMBRACE,
                dispel: Dispel::No,
                interval_ticks: interval,
                amount: heal_per_beat,
                kind: DamageKind::Magical,
                is_heal: true,
                lethal: false,
                since: self.tick,
                delta: StatDelta::ZERO,
                flags: ModFlags::STUNNED,
            },
            Some(caster),
            AbilityId::COLD_EMBRACE,
            Some(dur),
        );
        true
    }

    fn cold_embrace_target(&self, caster: Entity, level: usize, target: Target) -> Option<Entity> {
        let Target::Unit(id) = target else {
            return None;
        };
        let on = self.of_wire(id).filter(|&u| self.alive(u))?;
        if !self.alive(caster)
            || self.team.get(on) != self.team.get(caster)
            || !self.can_see_of(caster, on)
        {
            return None;
        }
        if (on != caster && self.blocks_ally_targeting(on))
            || self
                .stats
                .get(on)
                .is_none_or(|s| s.invulnerable || s.out_of_world)
        {
            return None;
        }
        let kind = self.kind.get(on).copied()?;
        if !bota_core::TargetFilter::HEROES_AND_BASIC.takes(kind, true) {
            return None;
        }
        let range = self.ability_cast_range(caster, AbilityId::COLD_EMBRACE, level as u8 + 1, true);
        if caster != on
            && !self.within_reach(
                caster,
                on,
                rules::units(self.reach_of(caster, range) + rules::CAST_RANGE_MOTION_BUFFER),
            )
        {
            return None;
        }
        Some(on)
    }

    /// Cold Embrace Shard expiry hook: grants `+damage_buff_pct`% base attack damage for
    /// `damage_buff_duration` seconds when emerging from the icy cocoon.
    pub(crate) fn on_cold_embrace_expired(&mut self, unit: Entity, removed: &Modifier) {
        if !self.alive(unit) {
            return;
        }
        let Some(caster) = removed.source.filter(|&c| self.entities.contains(c)) else {
            return;
        };
        let data = &WINTER_WYVERN_COLD_EMBRACE_V;
        let dmg_pct = self.lv_int(caster, &data.damage_buff_pct, 0);
        let dur = self.lv_ticks(caster, &data.damage_buff_duration, 0);
        if dmg_pct > 0 && dur > 0 {
            self.apply_ability_stat_mod(
                unit,
                ModifierKind::StatMod {
                    effect: EffectId::COLD_EMBRACE_DAMAGE_BUFF,
                    dispel: Dispel::Basic,
                    stackable: false,
                    delta: StatDelta {
                        damage_pct: dmg_pct as i16,
                        ..StatDelta::ZERO
                    },
                    flags: ModFlags::NONE,
                },
                Some(caster),
                AbilityId::COLD_EMBRACE,
                Some(dur),
            );
        }
    }

    /// R — Winter's Curse: freezes the primary target through BKB and taunts eligible allies.
    /// The primary target and taunted allies take enemy damage only from the caster and the
    /// caster's controlled units. Nearby heroes and creeps extend the curse up to six seconds.
    pub(crate) fn cast_winters_curse(
        &mut self,
        caster: Entity,
        lvl: usize,
        target: Target,
    ) -> bool {
        let Some(uc) =
            self.validate_unit_cast(caster, AbilityId::WINTERS_CURSE, target, None, false)
        else {
            return false;
        };
        let on = uc.target;
        if self.item_wave_c.reflecting
            && !self.resolve_unit_spell_target(caster, on, AbilityId::WINTERS_CURSE, true)
        {
            return true;
        }
        let idx = lvl.min(2);
        let base_ms = self
            .lv(caster, &WINTER_WYVERN_WINTERS_CURSE_V.duration, idx)
            .0;
        let dur_ticks = bota_core::Dec(base_ms).secs().ticks().max(1);
        let durations = &mut self.winter_wyvern.curse_durations;
        durations.retain(|duration| duration.target != on);
        if durations.len() == MAX_WINTERS_CURSES {
            durations.remove(0);
        }
        durations.push(CurseDuration {
            target: on,
            entrants: Vec::new(),
            duration_ms: base_ms,
        });

        self.cancel_action(on);
        let mut curse = Modifier::new(
            ModifierKind::StatMod {
                effect: EffectId::WINTERS_CURSE_AURA,
                dispel: Dispel::No,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::STUNNED,
            },
            Some(caster),
            Some(Inflictor::Ability(AbilityId::WINTERS_CURSE)),
            Some(dur_ticks),
        );
        curse.cached_radius = Some(idx as i32);
        self.put_stat_modifier(on, curse);
        self.apply_winters_curse_taunt_aura(on, caster, idx);
        true
    }

    fn apply_winters_curse_taunt_aura(&mut self, cursed: Entity, caster: Entity, idx: usize) {
        if self
            .stats
            .get(cursed)
            .is_none_or(|s| s.out_of_world || s.invulnerable)
        {
            return;
        }
        let (Some(center), Some(cursed_team)) = (self.pos(cursed), self.team.get(cursed).copied())
        else {
            return;
        };
        let data = &WINTER_WYVERN_WINTERS_CURSE_V;
        let radius = self.lv_int(caster, &data.radius, idx);
        let wide_r = self.widened_of(caster, radius);
        let bonus_as = self.lv_int(caster, &data.bonus_attack_speed, idx) as i16;

        let allies: Vec<Entity> =
            self.entities
                .iter()
                .filter(|&u| {
                    u != cursed
                        && self.alive(u)
                        && !self.blocks_instant_effect(u, false)
                        && self.team.get(u).copied() == Some(cursed_team)
                        && self.kind.get(u).is_some_and(|&k| {
                            bota_core::TargetFilter::HEROES_AND_BASIC.takes(k, true)
                        })
                        && self
                            .stats
                            .get(u)
                            .is_some_and(|s| !s.invulnerable && !s.out_of_world)
                        && self.pos(u).is_some_and(|p| {
                            let bound = self.hull.get(u).map_or(Fixed::ZERO, |h| h.bound);
                            p.within(center, wide_r + bound)
                        })
                })
                .collect();

        self.extend_winters_curse(cursed, caster, idx, &allies);
        for ally in allies {
            let already = self.taunted_by(ally) == Some(cursed);
            if !already {
                self.cancel_action(ally);
                self.order_cast_off(ally);
            }
            self.apply_modifier(
                super::modifiers::ApplyCtx::fixed(ally),
                Modifier::new(
                    ModifierKind::StatMod {
                        effect: EffectId::WINTERS_CURSE_TAUNT,
                        dispel: Dispel::No,
                        stackable: false,
                        delta: StatDelta {
                            attack_speed: bonus_as,
                            ..StatDelta::ZERO
                        },
                        flags: ModFlags::TAUNTED,
                    },
                    Some(cursed),
                    Some(Inflictor::Ability(AbilityId::WINTERS_CURSE)),
                    Some(3),
                ),
            );
            if self.target_of(ally) != Some(cursed) {
                self.set_target(ally, cursed);
            }
            self.ensure_stats(ally);
        }
    }

    fn extend_winters_curse(
        &mut self,
        cursed: Entity,
        caster: Entity,
        idx: usize,
        allies: &[Entity],
    ) {
        let data = &WINTER_WYVERN_WINTERS_CURSE_V;
        let limit = self.lv(caster, &data.max_duration, idx).0;
        let hero_bonus = self.lv(caster, &data.bonus_duration_per_hero, idx).0;
        let creep_bonus = self.lv(caster, &data.bonus_duration_per_creep, idx).0;
        let debuff_amp = self
            .stats
            .get(caster)
            .map_or(0, |stats| stats.debuff_amp_pct)
            + i32::from(self.item_wave_c.reflect_debuff_amp_pct);
        let Some(duration) = self
            .winter_wyvern
            .curse_durations
            .iter_mut()
            .find(|duration| duration.target == cursed)
        else {
            return;
        };
        let before = duration.duration_ms;
        for &ally in allies {
            if duration.duration_ms >= limit || duration.entrants.len() == MAX_CURSE_ENTRANTS {
                break;
            }
            if duration.entrants.contains(&ally) {
                continue;
            }
            let bonus = match self.kind.get(ally).copied() {
                Some(UnitKind::Hero) => hero_bonus,
                Some(kind) if bota_core::kind_def(kind).creep => creep_bonus,
                _ => continue,
            };
            duration.entrants.push(ally);
            duration.duration_ms = (duration.duration_ms + bonus).min(limit);
        }
        if duration.duration_ms == before {
            return;
        }
        let Some(curse) = self.modifiers.get_mut(cursed).and_then(|mods| {
            mods.0
                .iter_mut()
                .find(|m| m.kind.effect_id() == EffectId::WINTERS_CURSE_AURA)
        }) else {
            return;
        };
        let resisted = |ms| {
            super::modifiers::resisted_with_amp(
                self.stats.get(cursed),
                curse.kind,
                bota_core::Dec(ms).secs().ticks(),
                debuff_amp,
            )
        };
        let extra = resisted(duration.duration_ms).saturating_sub(resisted(before));
        curse.prolong(extra);
    }

    /// If `fallen` dies while under `WINTERS_CURSE_AURA`, credits the kill to Winter Wyvern.
    pub(crate) fn winters_curse_override(&self, fallen: Entity) -> Option<Entity> {
        self.modifiers.get(fallen)?.active().find_map(|h| {
            (h.kind.effect_id() == EffectId::WINTERS_CURSE_AURA)
                .then_some(h.source)
                .flatten()
                .filter(|&c| self.entities.contains(c))
        })
    }

    /// Per-tick maintenance: Arctic Burn Scepter mana drain, Winter's Curse taunt aura,
    /// and starting grant / 10:00 unlock tracking for Eldwurm's Edda.
    pub(crate) fn tick_winter_wyvern(&mut self) {
        self.tick_arctic_burn();
        self.tick_winters_curse();
        self.tick_edda_delivery();
    }

    fn tick_arctic_burn(&mut self) {
        let toggled_flyers: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&u| {
                self.modifiers.get(u).is_some_and(|m| {
                    m.active().any(|h| {
                        h.kind.effect_id() == EffectId::ARCTIC_BURN_FLIGHT && h.ticks_left.is_none()
                    })
                })
            })
            .collect();
        for u in toggled_flyers {
            if !self.alive(u) || !self.has_scepter(u) {
                self.end_arctic_burn(u);
                continue;
            }
            let drain_ps = self.lv_int(u, &WINTER_WYVERN_ARCTIC_BURN_V.mana_cost_scepter, 0);
            if drain_ps > 0 {
                let step = per_tick(Fixed::from_int(drain_ps));
                let empty = self.mana.get(u).is_none_or(|m| m.mana <= step);
                self.spend_mana(u, step);
                if empty {
                    self.end_arctic_burn(u);
                }
            }
        }
    }

    fn tick_winters_curse(&mut self) {
        let cursed_units: Vec<(Entity, Entity, usize)> = self
            .entities
            .iter()
            .filter_map(|u| {
                let h = self
                    .modifiers
                    .get(u)?
                    .active()
                    .find(|h| h.kind.effect_id() == EffectId::WINTERS_CURSE_AURA)?;
                let caster = h.source.filter(|&c| self.entities.contains(c))?;
                let idx = h.cached_radius.unwrap_or(0).clamp(0, 2) as usize;
                Some((u, caster, idx))
            })
            .collect();
        self.winter_wyvern.curse_durations.retain(|duration| {
            cursed_units
                .iter()
                .any(|&(target, _, _)| target == duration.target)
        });
        for (cursed, caster, idx) in cursed_units {
            self.apply_winters_curse_taunt_aura(cursed, caster, idx);
        }
    }

    fn edda_cooldown_left(&self) -> u32 {
        let edda_cd = bota_core::item_def(ItemId::ELDWURMS_EDDA).map_or(0, |def| def.cooldown);
        self.schedule()
            .horn
            .saturating_add(edda_cd)
            .saturating_sub(self.clock())
    }

    fn tick_edda_delivery(&mut self) {
        for hero in self.edda_recipients() {
            self.grant_edda(hero);
        }
        let cooldown = self.edda_cooldown_left();
        let granted = self.winter_wyvern.edda_granted.clone();
        for hero in granted {
            if let Some(slot) = self.edda_slot(hero)
                && let Some(bag) = self.inventory.get_mut(hero)
                && let Some(stack) = bag.usable_stack_mut(slot)
            {
                stack.cooldown = cooldown;
            }
        }
    }

    fn edda_recipients(&self) -> Vec<Entity> {
        self.entities
            .iter()
            .filter(|&unit| {
                self.is_non_illusion_hero(unit)
                    && !self.broken(unit)
                    && self.has_ability_or_innate(unit, AbilityId::ELDWURMS_EDDA)
                    && !self.winter_wyvern.edda_granted.contains(&unit)
                    && self
                        .abilities
                        .get(unit)
                        .is_none_or(|book| book.edda_skill.is_none())
                    && self.edda_slot(unit).is_none()
            })
            .collect()
    }

    fn grant_edda(&mut self, hero: Entity) {
        if self.winter_wyvern.edda_granted.len() >= MAX_EDDA_GRANTED {
            return;
        }
        let Some(&owner) = self.owner.get(hero) else {
            return;
        };
        let cooldown = self.edda_cooldown_left();
        let mut stack = ItemStack::granted(ItemId::ELDWURMS_EDDA, owner, self.tick, 0);
        stack.cooldown = cooldown;
        if self
            .inventory
            .get_mut(hero)
            .is_some_and(|bag| super::gear::place_innate_neutral(bag, stack))
        {
            self.winter_wyvern.edda_granted.push(hero);
        }
    }

    fn edda_slot(&self, hero: Entity) -> Option<usize> {
        let holder = self.owner.get(hero).copied();
        let bag = self.inventory.get(hero)?;
        if bag.neutral.is_some_and(|n| {
            n.artifact.id == ItemId::ELDWURMS_EDDA
                && !super::gear::item_muted_for_foreign_owner(holder, &n.artifact)
        }) {
            return Some(bota_proto::NEUTRAL_SLOT);
        }
        bag.slots
            .iter()
            .take(rules::INVENTORY_SLOTS)
            .position(|slot| {
                slot.is_some_and(|item| {
                    item.id == ItemId::ELDWURMS_EDDA
                        && !super::gear::item_muted_for_foreign_owner(holder, &item)
                })
            })
    }

    pub(crate) fn check_consume_edda(&self, hero: Entity, slot: usize) -> Result<(), RejectReason> {
        let book = self.abilities.get(hero).ok_or(RejectReason::EmptySlot)?;
        let skill = book.slot(slot).ok_or(RejectReason::EmptySlot)?;
        if !self.alive(hero)
            || !self.is_non_illusion_hero(hero)
            || !self.physical_inventory(hero)
            || book.edda_skill.is_some()
            || !bota_core::heroes::winter_wyvern::edda_can_upgrade(skill.id)
        {
            return Err(RejectReason::NotCastable);
        }
        let item_slot = self.edda_slot(hero).ok_or(RejectReason::NotCastable)?;
        if self
            .inventory
            .get(hero)
            .and_then(|bag| bag.usable_stack(item_slot))
            .is_some_and(|item| item.cooldown > 0)
        {
            return Err(RejectReason::OnCooldown);
        }
        if !self
            .action_control(hero)
            .allows(bota_core::control::Act::Item)
        {
            return Err(RejectReason::Disabled);
        }
        Ok(())
    }

    pub(crate) fn consume_edda(&mut self, hero: Entity, slot: usize) {
        if self.check_consume_edda(hero, slot).is_err() {
            return;
        }
        let Some((item_slot, definition)) = self.edda_slot(hero).zip(self.def.get(hero)) else {
            return;
        };
        let levels = i32::from(self.level.get(hero).map_or(1, |level| level.0.max(1)) - 1);
        let base_int = definition.0.attributes.intelligence
            + definition.0.per_level.attributes.intelligence * Fixed::from_int(levels);
        let pct = self.lv_int(hero, &WINTER_WYVERN_ELDWURMS_EDDA_V.tooltip_int_pct, 0);
        let bonus_int = (base_int * Fixed::from_ratio(pct, 100)).to_int() as i16;
        let Some(book) = self.abilities.get_mut(hero) else {
            return;
        };
        let group = bota_core::learn_group(book.slots[slot].id);
        book.edda_skill = Some(group);
        for held in &mut book.slots {
            if bota_core::learn_group(held.id) == group {
                held.level += 1;
            }
        }
        if let Some(bag) = self.inventory.get_mut(hero) {
            if item_slot == bota_proto::NEUTRAL_SLOT {
                bag.neutral = None;
            } else {
                bag.slots[item_slot] = None;
            }
        }
        self.apply_ability_mod(
            hero,
            ModifierKind::StatMod {
                effect: EffectId::ELDWURMS_EDDA,
                dispel: Dispel::No,
                stackable: false,
                delta: StatDelta {
                    int_delta: bonus_int,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
            },
            Some(hero),
            AbilityId::ELDWURMS_EDDA,
            None,
        );
        self.sync_shard_abilities();
        self.ensure_stats(hero);
    }

    /// Cleans Winter Wyvern runtime state on Death, Reincarnation, Reset, or Despawn.
    pub(crate) fn teardown_winter_wyvern(&mut self, entity: Entity, full: bool) {
        self.winter_wyvern
            .arctic_burn_hits
            .retain(|&(c, v)| c != entity && v != entity);
        self.winter_wyvern
            .curse_durations
            .retain(|duration| duration.target != entity);
        // Drop any Winter's Curse taunts locked onto `entity` when `entity` leaves play.
        let taunted: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&u| {
                self.modifiers.get(u).is_some_and(|m| {
                    m.active().any(|h| {
                        h.kind.effect_id() == EffectId::WINTERS_CURSE_TAUNT
                            && h.source == Some(entity)
                    })
                })
            })
            .collect();
        for u in taunted {
            self.remove_stat_modifiers_where(u, RemovalReason::Teardown, |h| {
                h.kind.effect_id() == EffectId::WINTERS_CURSE_TAUNT && h.source == Some(entity)
            });
        }
        if full {
            self.winter_wyvern.edda_granted.retain(|&e| e != entity);
        }
    }
}
