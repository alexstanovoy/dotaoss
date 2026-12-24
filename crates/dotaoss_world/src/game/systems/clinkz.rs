//! Clinkz (`npc_dota_hero_clinkz`):
//! - Q — Strafe (`clinkz_strafe`)
//! - W — Searing Arrows (`clinkz_searing_arrows`)
//! - E — Death Pact (`clinkz_death_pact`)
//! - D (Shard) — Burning Barrage (`clinkz_burning_barrage`)
//! - F (Scepter) — Burning Army (`clinkz_burning_army`)
//! - R — Skeleton Walk (`clinkz_wind_walk`)
//! - Innate — Infernal Shred (`clinkz_infernal_shred`)

use dotaoss_core::heroes::clinkz::data::CLINKZ_BURNING_BARRAGE;
use dotaoss_core::heroes::clinkz::stats::StrafeForm;
use dotaoss_core::heroes::clinkz::{
    SKELETON_ARCHER_UNIT, SKELETON_OUTER_COUNT, SKELETON_RING_START,
};
use dotaoss_core::passive_policy::is_breakable;
use dotaoss_core::rank::Rank;
use dotaoss_core::{
    Dispel as CoreDispel, Laying, ModFlags, ModifierKind as Mk, StatDelta, facing_towards,
    move_towards, per_tick, point_ahead, point_along, rules as r, segment_distance_squared,
};
use dotaoss_proto::{
    AbilityId as Ab, Angle, EffectId as Ef, Fixed, Inflictor, Target, Team, UnitKind, Vec2,
};

use super::spawn::SummonSpec;
use super::strike::InstantAttackSpec;
use crate::engine::{Entity, Fnv, Specimen, StateHash};
use crate::game::specialist::SummonMirror;
use crate::game::{
    AbilityBook, CooldownAdjust, Def, Hit, HitEffect, ModifierTable, Modifiers, Purpose,
    RemovalReason, StatBonus, Table, TimedSummons, World,
};
use dotaoss_core::heroes::clinkz::data::{
    CLINKZ_BURNING_ARMY_V, CLINKZ_BURNING_BARRAGE_V, CLINKZ_DEATH_PACT_V, CLINKZ_INFERNAL_SHRED_V,
    CLINKZ_SEARING_ARROWS_V, CLINKZ_STRAFE_V, CLINKZ_WIND_WALK_V,
};

const MAX_SKELETON_ARCHERS: usize = 12;
pub(crate) const MAX_BARRAGE_WAVES: usize = 128;
pub(crate) const MAX_BURNING_ARMIES: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct DeathPactHp {
    pub unit: Entity,
    pub bonus_hp: i32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct BarrageChannel {
    pub caster: Entity,
    pub dir: Vec2,
    pub waves_left: u8,
    pub next_wave_in: u16,
    pub interval: u16,
    pub range: i32,
    pub width: i32,
    pub damage_pct: u16,
    pub searing_bonus: i32,
}
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct BarrageWave {
    channel: BarrageChannel,
    origin: Vec2,
    position: Vec2,
    end: Vec2,
    hit: Vec<Entity>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct BurningArmySpawn {
    pub owner: Entity,
    pub origin: Vec2,
    pub dir: Vec2,
    pub spawned: u8,
    pub total: u8,
    pub range: i32,
    pub next_in: u16,
    pub interval: u16,
    pub duration: u32,
    pub hits: u16,
}
/// Runtime state for Clinkz; emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen)]
pub struct ClinkzState {
    pub death_pact_hp: Vec<DeathPactHp>,
    pub walk_fades: Vec<(Entity, u32)>,
    pub barrages: Vec<BarrageChannel>,
    pub waves: Vec<BarrageWave>,
    pub armies: Vec<BurningArmySpawn>,
}

impl ClinkzState {
    pub fn is_idle(&self) -> bool {
        let Self {
            death_pact_hp,
            walk_fades,
            barrages,
            waves,
            armies,
        } = self;
        death_pact_hp.is_empty()
            && walk_fades.is_empty()
            && barrages.is_empty()
            && waves.is_empty()
            && armies.is_empty()
    }
}

impl StateHash for ClinkzState {
    fn state_hash(&self, h: &mut Fnv) {
        if !self.death_pact_hp.is_empty()
            || !self.walk_fades.is_empty()
            || !self.waves.is_empty()
            || !self.barrages.is_empty()
            || !self.armies.is_empty()
        {
            h.u8(0x7c);
            self.walk_fades.state_hash(h);
            self.waves.state_hash(h);
            self.death_pact_hp.state_hash(h);
            self.barrages.state_hash(h);
            self.armies.state_hash(h);
        }
    }
}

/// The Infernal Shred an attack pierces armor by: what its target holds of the same Clinkz, and
/// what the attack adds, which Dota lays before the damage and not after it.
#[derive(Clone, Copy)]
pub(super) struct ArmorShred {
    clinkz: Entity,
    added: u16,
}

impl ArmorShred {
    pub(super) fn of(
        blow: &Hit,
        summons: &TimedSummons,
        teams: &Table<Team>,
        books: &Table<AbilityBook>,
        modifiers: &ModifierTable,
    ) -> Option<Self> {
        let by = blow.source.filter(|_| blow.attack)?;
        let owner = summons
            .iter()
            .find(|summon| summon.entity == by && summon.ability == Ab::SKELETON_WALK)
            .map(|summon| summon.owner);
        let clinkz = owner.unwrap_or(by);
        let broken = modifiers.get(clinkz).is_some_and(crate::game::has_break);
        let works = !(broken && is_breakable(Ab::INFERNAL_SHRED))
            && teams.get(clinkz) != teams.get(blow.target)
            && books.get(clinkz).is_some_and(|book| {
                book.active_entries()
                    .any(|(_, slot)| slot.id == Ab::INFERNAL_SHRED && slot.level > 0)
            });
        let stacks = if owner.is_some() {
            &CLINKZ_INFERNAL_SHRED_V.skeleton_stacks
        } else {
            &CLINKZ_INFERNAL_SHRED_V.hero_stacks
        };
        Some(Self {
            clinkz,
            added: if works {
                stacks.first().int() as u16
            } else {
                0
            },
        })
    }

    /// The percentage of the target's armor the attack ignores.
    pub(super) fn percent(self, on_target: Option<&Modifiers>) -> u16 {
        let held = on_target
            .into_iter()
            .flat_map(Modifiers::active)
            .filter(|held| held.source == Some(self.clinkz))
            .filter_map(|held| match held.kind {
                Mk::Stacks {
                    effect: Ef::CLINKZ_INFERNAL_SHRED,
                    stacks,
                    ..
                } => Some(stacks),
                _ => None,
            })
            .max()
            .unwrap_or(0);
        let most = CLINKZ_INFERNAL_SHRED_V.max_armor_piercing_pct.first().int() as u16;
        held.saturating_add(self.added).min(most)
    }
}

impl World {
    /// Whether `entity` is a Clinkz Skeleton Archer summon.
    pub(crate) fn is_skeleton_archer(&self, entity: Entity) -> bool {
        self.def
            .get(entity)
            .is_some_and(|Def(d, _)| core::ptr::eq(*d, &SKELETON_ARCHER_UNIT))
    }

    pub(super) fn skeleton_archer_owner(&self, archer: Entity) -> Option<Entity> {
        self.timed_summons
            .iter()
            .find(|s| s.entity == archer && s.ability == Ab::SKELETON_WALK)
            .map(|s| s.owner)
    }

    fn spawn_skeleton_archer(
        &mut self,
        owner: Entity,
        pos: Vec2,
        duration: u32,
        hits: u16,
    ) -> Entity {
        let landing = self.resolve_landing_for(owner, pos);
        let archer = self.spawn_summon_with(
            owner,
            Ab::SKELETON_WALK,
            &SKELETON_ARCHER_UNIT,
            landing.at,
            duration.max(1),
            Some(hits.max(1)),
            MAX_SKELETON_ARCHERS,
            SummonSpec {
                mirror: SummonMirror::AttackRange,
                ..SummonSpec::default()
            },
        );
        let ww_lvl = usize::from(self.carried_level(owner, Ab::SKELETON_WALK).max(1) - 1).min(2);
        let dmg_pct = self.lv_int(owner, &CLINKZ_WIND_WALK_V.damage_percent, ww_lvl);
        let owner_dmg = self.stats.get(owner).map_or(50, |s| s.damage);
        let archer_dmg = (owner_dmg * dmg_pct / 100).max(1);
        let max_hp = self.stat_bonus.get(archer).map_or(0, |b| b.max_hp);
        self.stat_bonus.insert(
            archer,
            StatBonus {
                max_hp,
                damage: archer_dmg - SKELETON_ARCHER_UNIT.damage,
                ..Default::default()
            },
        );
        self.apply_ability_mod(
            archer,
            Mk::state(Ef::CLINKZ_BURNING_ARMY, ModFlags::NONE),
            Some(owner),
            Ab::SKELETON_WALK,
            Some(duration.max(1)),
        );
        self.strafe_archer(owner, archer);
        self.ensure_stats(archer);
        archer
    }

    pub(crate) fn cast_strafe(&mut self, caster: Entity, level: usize) -> bool {
        let data = &CLINKZ_STRAFE_V;
        let Some(origin) = self.pos(caster).filter(|_| self.alive(caster)) else {
            return false;
        };
        let strafe = self.laid_stat(Ef::CLINKZ_STRAFE, caster, level).delta;
        let duration = self.lv_ticks(caster, &data.duration, level);
        self.apply_strafe(caster, caster, strafe, duration);
        let radius = self.ability_reach(
            caster,
            Ab::STRAFE,
            self.lv_int(caster, &data.strafe_skeleton_radius, level),
        );
        for archer in self.skeleton_archers(caster) {
            if self
                .pos(archer)
                .is_some_and(|pos| pos.within(origin, radius))
            {
                self.strafe_archer(caster, archer);
            }
        }
        true
    }

    fn skeleton_archers(&self, owner: Entity) -> Vec<Entity> {
        self.timed_summons
            .iter()
            .filter(|s| s.owner == owner && s.ability == Ab::SKELETON_WALK && self.alive(s.entity))
            .map(|s| s.entity)
            .collect()
    }

    fn strafe_archer(&mut self, owner: Entity, archer: Entity) {
        let Some(buff) = self.modifiers.get(owner).and_then(|mods| {
            mods.active()
                .find(|held| held.kind.effect_id() == Ef::CLINKZ_STRAFE)
        }) else {
            return;
        };
        if let (Mk::StatMod { .. }, Some(duration)) = (buff.kind, buff.ticks_left.get()) {
            let delta = self.modifiers.delta(buff);
            let share = {
                let values = self.caster_values(owner);
                let laying = Laying::new(0, &values)
                    .with_form(StrafeForm::Archer)
                    .with_stacks(delta.attack_speed.max(0) as u16);
                Self::effect_stat(Ef::CLINKZ_STRAFE, &laying).delta
            };
            self.apply_strafe(owner, archer, share, duration);
        }
    }

    fn apply_strafe(&mut self, owner: Entity, unit: Entity, strafe: StatDelta, ticks: u32) {
        self.apply_ability_stat_mod(
            unit,
            Mk::stat_mod(Ef::CLINKZ_STRAFE, strafe, ModFlags::NONE),
            Some(owner),
            Ab::STRAFE,
            Some(ticks),
        );
    }

    pub(crate) fn cast_searing_arrows(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some(on) = self.unit_aimed_at(target) else {
            return false;
        };
        if !self.alive(caster) || self.disarmed(caster) || !self.searing_arrow_target(caster, on) {
            return false;
        }
        let effect = self.searing_arrow_effect(caster, level);
        self.launch_orb_attack(caster, on, effect);
        true
    }

    pub(super) fn searing_arrow_target(&self, caster: Entity, target: Entity) -> bool {
        self.foes(caster, target)
            && self.may_attack_on_order(caster, target)
            && self.open_to_attack_from(caster, target)
            && self
                .stats
                .get(caster)
                .is_some_and(|stats| self.within_reach(caster, target, stats.attack_range))
    }

    fn searing_arrow_effect(&self, caster: Entity, level: usize) -> HitEffect {
        let data = &CLINKZ_SEARING_ARROWS_V;
        HitEffect::SearingArrows {
            bonus_damage: self.lv_int(caster, &data.damage_bonus, level),
            multishot: self.lv_int(caster, &data.has_multishot, level) > 0,
        }
    }

    /// Consumes autocast Searing Arrows mana on a normal swing if enabled, ready, and legal.
    pub(crate) fn maybe_consume_searing_arrows(&mut self, by: Entity, on: Entity) -> HitEffect {
        let ab = Ab::SEARING_ARROWS;
        let lvl = self.carried_level(by, ab);
        let ok = lvl > 0
            && !self.wears_illusion(by)
            && !self.silenced(by)
            && self.foes(by, on)
            && self.ability_auto_cast(by, ab)
            && !self.attack_immune(on);
        if !ok || !self.pay_attack_modifier_cost(by, ab, lvl) {
            return HitEffect::None;
        }
        self.searing_arrow_effect(by, usize::from(lvl - 1))
    }

    pub(crate) fn valid_death_pact_target(
        &self,
        caster: Entity,
        target: Entity,
        level: usize,
    ) -> bool {
        let friendly = self.team.get(caster) == self.team.get(target);
        if friendly {
            return self.is_skeleton_archer(target);
        }
        let cap = self.lv_int(caster, &CLINKZ_DEATH_PACT_V.creep_level, level);
        self.def.get(target).is_some_and(|Def(unit, _)| {
            dotaoss_core::kind_def(unit.kind).creep
                && !self.is_ancient_or_creep_hero(target)
                && !matches!(unit.kind, UnitKind::Roshan | UnitKind::Tormentor)
                && i32::from(
                    self.level
                        .get(target)
                        .map_or(unit.base_level, |level| level.0),
                ) <= cap
        })
    }

    pub(crate) fn cast_death_pact(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> Option<CooldownAdjust> {
        let data = &CLINKZ_DEATH_PACT_V;
        let cast = self.validate_unit_cast(caster, Ab::DEATH_PACT, target, None, false)?;
        if !self.valid_death_pact_target(caster, cast.target, level) {
            return None;
        }
        let adjust = self.consume_ability_charge(caster, Ab::DEATH_PACT)?;
        self.kill_by_hp_removal(caster, cast.target);
        let gain = self.lv_int(caster, &data.health_gain, level);
        let duration = self.lv_ticks(caster, &data.duration, level);
        self.apply_death_pact_health(caster, gain, duration);
        Some(adjust)
    }

    fn apply_death_pact_health(&mut self, caster: Entity, gain: i32, duration: u32) {
        let before = self.health.get(caster).map_or(Fixed::ZERO, |pool| pool.hp);
        self.clinkz
            .death_pact_hp
            .retain(|entry| entry.unit != caster);
        self.clinkz.death_pact_hp.push(DeathPactHp {
            unit: caster,
            bonus_hp: gain,
        });
        self.apply_ability_stat_mod(
            caster,
            Mk::state(Ef::CLINKZ_DEATH_PACT, ModFlags::NONE),
            Some(caster),
            Ab::DEATH_PACT,
            Some(duration),
        );
        let new_hp = if self.has_effect(caster, Ef::ICE_BLAST) {
            before
        } else {
            before + Fixed::from_int(gain)
        };
        self.set_death_pact_health(caster, new_hp);
    }

    pub(super) fn end_death_pact(&mut self, unit: Entity) {
        self.clinkz.death_pact_hp.retain(|entry| entry.unit != unit);
        let before = self.health.get(unit).map_or(Fixed::ZERO, |pool| pool.hp);
        self.ensure_stats(unit);
        self.set_death_pact_health(unit, before);
    }

    fn set_death_pact_health(&mut self, unit: Entity, amount: Fixed) {
        if let (Some(stats), Some(pool)) = (self.stats.get(unit), self.health.get_mut(unit)) {
            pool.hp = amount.min(stats.max_hp);
        }
    }

    /// D (Shard) — Burning Barrage: channeled volley of 6 piercing arrows applying attack modifiers.
    pub(crate) fn cast_burning_barrage(&mut self, c: Entity, _lvl: usize, tgt: Target) -> bool {
        if !self.has_shard(c) {
            return false;
        }
        let Some((from, to, _side)) = self.validate_point_cast(c, Ab::BURNING_BARRAGE, tgt, None)
        else {
            return false;
        };
        let d = &CLINKZ_BURNING_BARRAGE;
        let values = &CLINKZ_BURNING_BARRAGE_V;
        let waves = self.lv_int(c, &values.wave_count, 0).clamp(1, 20) as u8;
        let bonus_range = self
            .stats
            .get(c)
            .zip(self.def.get(c))
            .map_or(0, |(stats, Def(unit, _))| {
                (stats.attack_range.to_int() - unit.attack_range).max(0)
            });
        let range = self.lv_int(c, &values.range, 0) + bonus_range;
        let width = self.lv_int(c, &values.projectile_width, 0).max(50);
        let dmg_pct = self.lv_int(c, &values.damage_pct, 0).clamp(1, 200) as u16;
        let chan_ticks = dotaoss_core::ticks_of_ms(d.channel[0].0 as i32);
        let interval = (chan_ticks / u32::from(waves)).max(1) as u16;
        let dir = if to == from {
            let facing = self.transform.get(c).map_or(Angle::default(), |t| t.facing);
            point_ahead(from, facing, Fixed::ONE) - from
        } else {
            to - from
        };
        if let Some(tr) = self.transform.get_mut(c) {
            tr.facing = facing_towards(from, from + dir);
        }
        let searing_bonus = Rank::learned(self.carried_level(c, Ab::SEARING_ARROWS))
            .filter(|_| self.ability_auto_cast(c, Ab::SEARING_ARROWS))
            .map_or(0, |rank| {
                self.lv_int(c, &CLINKZ_SEARING_ARROWS_V.damage_bonus, rank.index())
            });
        self.clinkz.barrages.retain(|b| b.caster != c);
        self.clinkz.barrages.push(BarrageChannel {
            caster: c,
            dir,
            waves_left: waves,
            next_wave_in: 1,
            interval,
            range,
            width,
            damage_pct: dmg_pct,
            searing_bonus,
        });
        self.apply_ability_mod(
            c,
            Mk::state(Ef::CLINKZ_BURNING_BARRAGE, ModFlags::NONE),
            Some(c),
            Ab::BURNING_BARRAGE,
            Some(chan_ticks),
        );
        true
    }

    pub(crate) fn burning_barrage_holds(&mut self, c: Entity, _tgt: Target) -> bool {
        let Some(idx) = self.clinkz.barrages.iter().position(|b| b.caster == c) else {
            return false;
        };
        if !self.alive(c) {
            self.clinkz.barrages.remove(idx);
            return false;
        }
        let b = &mut self.clinkz.barrages[idx];
        b.next_wave_in = b.next_wave_in.saturating_sub(1);
        if b.next_wave_in == 0 && b.waves_left > 0 {
            b.waves_left -= 1;
            b.next_wave_in = b.interval;
            let snap = *b;
            self.fire_barrage_wave(snap);
        }
        true
    }

    pub(crate) fn burning_barrage_ends(&mut self, c: Entity, _tgt: Target) {
        self.clinkz.barrages.retain(|b| b.caster != c);
        self.remove_modifiers_where(c, RemovalReason::Replaced, |h| {
            h.kind.effect_id() == Ef::CLINKZ_BURNING_BARRAGE
        });
    }

    fn fire_barrage_wave(&mut self, channel: BarrageChannel) {
        if self.clinkz.waves.len() >= MAX_BARRAGE_WAVES {
            return;
        }
        let Some(origin) = self.pos(channel.caster) else {
            return;
        };
        self.clinkz.waves.push(BarrageWave {
            channel,
            origin,
            position: origin,
            end: point_along(origin, origin + channel.dir, r::units(channel.range)),
            hit: Vec::new(),
        });
    }

    fn tick_barrage_wave(&mut self, wave: &mut BarrageWave) -> bool {
        let channel = wave.channel;
        let Some(side) = self.team.get(channel.caster).copied() else {
            return false;
        };
        let speed = self
            .stats
            .get(channel.caster)
            .and_then(|stats| stats.projectile_speed)
            .unwrap_or(r::units(900));
        let next = move_towards(wave.position, wave.end, per_tick(speed));
        let width = self.ability_reach(channel.caster, Ab::BURNING_BARRAGE, channel.width);
        let targets: Vec<_> = self
            .entities
            .iter()
            .filter(|&target| {
                !wave.hit.contains(&target)
                    && self.valid_area_enemy(side, target, true)
                    && self.attack_open_from_position(target, wave.origin)
                    && self.swept_hit(target, wave.position, next, width)
            })
            .collect();
        for target in targets {
            wave.hit.push(target);
            self.perform_instant_attack(InstantAttackSpec {
                damage_scale_bp: channel.damage_pct.saturating_mul(100),
                bonus_flat_damage: channel.searing_bonus,
                roll_damage: true,
                ..InstantAttackSpec::with_procs(channel.caster, target)
            });
        }
        wave.position = next;
        next != wave.end
    }

    pub(super) fn swept_hit(&self, target: Entity, from: Vec2, to: Vec2, radius: Fixed) -> bool {
        let bound = self.hull.get(target).map_or(Fixed::ZERO, |hull| hull.bound);
        self.pos(target).is_some_and(|pos| {
            segment_distance_squared(pos, from, to) <= (radius + bound).squared_raw()
        })
    }

    /// F (Scepter) — Burning Army: spawns a line of 6 fiery Skeleton Archers.
    pub(crate) fn cast_burning_army(&mut self, c: Entity, _lvl: usize, tgt: Target) -> bool {
        if !self.has_scepter(c) || self.clinkz.armies.len() >= MAX_BURNING_ARMIES {
            return false;
        }
        let aim = match tgt {
            Target::Vector { start, .. } => Target::Pos(start),
            _ => tgt,
        };
        let Some((from, to, _side)) = self.validate_point_cast(c, Ab::BURNING_ARMY, aim, None)
        else {
            return false;
        };
        let d = &CLINKZ_BURNING_ARMY_V;
        let count = self.lv_int(c, &d.count, 0).clamp(1, 12) as u8;
        let range = self.lv_int(c, &d.range, 0).max(100);
        let interval = self.lv_ticks(c, &d.spawn_interval, 0).max(1) as u16;
        let rank = self.carried_level(c, Ab::SKELETON_WALK).checked_sub(1);
        if self.drafted_kits.enabled && rank.is_none() {
            return false;
        }
        let ww_lvl = rank.map_or(0, usize::from).min(2);
        let dur = self.lv_ticks(c, &CLINKZ_WIND_WALK_V.skeleton_duration, ww_lvl);
        let hits = self
            .lv_int(c, &CLINKZ_WIND_WALK_V.skeleton_health, ww_lvl)
            .max(1) as u16;
        let dir = match tgt {
            Target::Vector { end, .. } if end != to => end - to,
            _ if to != from => to - from,
            _ => {
                let facing = self.transform.get(c).map_or(Angle::default(), |t| t.facing);
                point_ahead(to, facing, Fixed::ONE) - to
            }
        };
        self.clinkz.armies.push(BurningArmySpawn {
            owner: c,
            origin: to,
            dir,
            spawned: 0,
            total: count,
            range,
            next_in: 1,
            interval,
            duration: dur,
            hits,
        });
        true
    }

    /// R — Skeleton Walk: grants invisibility and movement speed, spawning Skeleton Archers on break.
    pub(crate) fn cast_skeleton_walk(&mut self, c: Entity, lvl: usize) -> bool {
        if !self.alive(c) {
            return false;
        }
        let d = &CLINKZ_WIND_WALK_V;
        let dur = self.lv_ticks(c, &d.duration, lvl);
        let fade = self.lv_ticks(c, &d.fade_time, lvl);
        self.clinkz.walk_fades.retain(|&(unit, _)| unit != c);
        self.clinkz.walk_fades.push((c, self.tick + fade));
        self.apply_ability_stat_mod(
            c,
            Mk::stat_mod(
                Ef::CLINKZ_WIND_WALK,
                self.laid_stat(Ef::CLINKZ_WIND_WALK, c, lvl).delta,
                ModFlags::NONE,
            ),
            Some(c),
            Ab::SKELETON_WALK,
            Some(dur),
        );
        true
    }

    /// Breaks Skeleton Walk invisibility (on attack or cast) and spawns Skeleton Archers around `c`.
    pub(crate) fn break_skeleton_walk(&mut self, c: Entity) {
        let had = self.remove_modifiers_where(c, RemovalReason::Consumed, |h| {
            h.kind.effect_id() == Ef::CLINKZ_WIND_WALK
        });
        if had == 0 || !self.alive(c) {
            return;
        }
        self.end_skeleton_walk(c);
    }

    pub(super) fn end_skeleton_walk(&mut self, c: Entity) {
        self.clinkz.walk_fades.retain(|&(unit, _)| unit != c);
        if !self.alive(c) {
            return;
        }
        self.ensure_stats(c);
        let Some(origin) = self.pos(c) else { return };
        let Some(rank) = self.carried_level(c, Ab::SKELETON_WALK).checked_sub(1) else {
            return;
        };
        let ww_lvl = usize::from(rank).min(2);
        let d = &CLINKZ_WIND_WALK_V;
        let count = self.lv_int(c, &d.skeleton_count, ww_lvl).clamp(1, 10) as u32;
        let offset = r::units(self.lv_int(c, &d.skeleton_offset, ww_lvl));
        let inner_offset = r::units(self.lv_int(c, &d.skeleton_offset_min, ww_lvl));
        let dur = self.lv_ticks(c, &d.skeleton_duration, ww_lvl);
        let hits = self.lv_int(c, &d.skeleton_health, ww_lvl).max(1) as u16;
        // The ring opens due south whichever way Clinkz faces, and past the first pair closes in.
        for i in 0..count {
            let around = Angle {
                brads: SKELETON_RING_START
                    .brads
                    .wrapping_add((i * (1 << u16::BITS) / count) as u16),
            };
            let distance = if i < SKELETON_OUTER_COUNT {
                offset
            } else {
                inner_offset
            };
            self.spawn_skeleton_archer(c, point_ahead(origin, around, distance), dur, hits);
        }
    }

    pub(super) fn searing_multishot(&mut self, by: Entity, on: Entity, bonus_damage: i32) {
        let targets: Vec<_> = self
            .entities
            .iter()
            .filter(|&target| target != on && self.searing_arrow_target(by, target))
            .collect();
        if targets.is_empty() {
            return;
        }
        let index = self
            .rng
            .global(Purpose::DamageRoll)
            .below(targets.len() as u32) as usize;
        let speed = self.stats.get(by).and_then(|stats| stats.projectile_speed);
        self.perform_instant_attack(InstantAttackSpec {
            bonus_flat_damage: bonus_damage,
            roll_damage: true,
            projectile_speed: speed,
            ..InstantAttackSpec::with_procs(by, targets[index])
        });
    }

    pub(super) fn coordinate_skeleton_archers(&mut self, owner: Entity, target: Entity) {
        for archer in self.skeleton_archers(owner) {
            if self.searing_arrow_target(archer, target) {
                self.target.insert(archer, crate::game::Target(target));
            }
        }
    }

    pub(super) fn skeleton_attack_damage(&self, by: Entity, on: Entity, damage: i32) -> i32 {
        let Some(owner) = self.skeleton_archer_owner(by) else {
            return damage;
        };
        let bonus = self
            .carried_level(owner, Ab::SEARING_ARROWS)
            .checked_sub(1)
            .map_or(0, |level| {
                let level = usize::from(level);
                let data = &CLINKZ_SEARING_ARROWS_V;
                self.lv_int(owner, &data.damage_bonus, level)
                    * self.lv_int(owner, &data.skeleton_damage_pct, level)
                    / 100
            });
        let building = self
            .kind
            .get(on)
            .is_some_and(|&kind| dotaoss_core::kind_def(kind).structure);
        let reduction = if building {
            self.lv_int(
                owner,
                &CLINKZ_WIND_WALK_V.skeleton_building_damage_reduction,
                0,
            )
        } else {
            0
        };
        (damage + bonus) * (100 - reduction) / 100
    }

    pub(crate) fn on_attack_landed_clinkz(&mut self, by: Entity, on: Entity) {
        if !self.alive(on) {
            return;
        }
        let archer_owner = self.skeleton_archer_owner(by);
        let source = archer_owner.unwrap_or(by);
        if self.passive_active(source, Ab::INFERNAL_SHRED)
            && self.has_ability_or_innate(source, Ab::INFERNAL_SHRED)
            && !self
                .kind
                .get(on)
                .is_some_and(|k| matches!(k, UnitKind::Ward | UnitKind::Courier))
        {
            let stack_count = if archer_owner.is_some() {
                &CLINKZ_INFERNAL_SHRED_V.skeleton_stacks
            } else {
                &CLINKZ_INFERNAL_SHRED_V.hero_stacks
            };
            let stacks = self.lv_int(source, stack_count, 0);
            self.apply_infernal_shred(source, on, stacks as u16);
        }
    }

    fn apply_infernal_shred(&mut self, caster: Entity, target: Entity, add: u16) {
        let d = &CLINKZ_INFERNAL_SHRED_V;
        let max_stacks = self.lv_int(caster, &d.max_armor_piercing_pct, 0).max(1) as u16;
        let dur = self.lv_ticks(caster, &d.duration, 0);
        self.add_modifier_stacks(
            target,
            Some(caster),
            Some(Inflictor::Ability(Ab::INFERNAL_SHRED)),
            Ef::CLINKZ_INFERNAL_SHRED,
            CoreDispel::No,
            add,
            max_stacks,
            StatDelta::ZERO,
            Some(dur),
        );
    }

    #[inline(never)]
    pub(crate) fn tick_clinkz(&mut self) {
        self.tick_skeleton_walk_fades();
        let mut waves = std::mem::take(&mut self.clinkz.waves);
        waves.retain_mut(|wave| self.tick_barrage_wave(wave));
        self.clinkz.waves = waves;
        let mut armies = std::mem::take(&mut self.clinkz.armies);
        armies.retain_mut(|army| self.tick_burning_army(army));
        self.clinkz.armies = armies;
    }

    fn tick_skeleton_walk_fades(&mut self) {
        let fades: Vec<_> = self
            .clinkz
            .walk_fades
            .extract_if(.., |&mut (_, until)| self.tick >= until)
            .collect();
        for (unit, _) in fades {
            if let Some(mods) = self.modifiers.get_mut(unit)
                && let Some(held) = mods
                    .iter_mut()
                    .find(|held| held.kind.effect_id() == Ef::CLINKZ_WIND_WALK)
                && let Mk::StatMod { flags, .. } = &mut held.kind
            {
                *flags = flags.and(ModFlags::INVISIBLE).and(ModFlags::PHASED);
                self.ensure_stats(unit);
            }
        }
    }

    fn tick_burning_army(&mut self, army: &mut BurningArmySpawn) -> bool {
        if !self.entities.contains(army.owner) {
            return false;
        }
        army.next_in = army.next_in.saturating_sub(1);
        if army.next_in == 0 {
            let step = army.range * i32::from(army.spawned)
                / i32::from(army.total.saturating_sub(1).max(1));
            let pos = point_along(army.origin, army.origin + army.dir, r::units(step));
            self.spawn_skeleton_archer(army.owner, pos, army.duration, army.hits);
            army.spawned += 1;
            army.next_in = army.interval;
        }
        army.spawned < army.total
    }

    /// Cleans up Clinkz runtime state on death, reincarnation, reset, or despawn.
    #[inline(never)]
    pub(crate) fn teardown_clinkz(&mut self, entity: Entity, full: bool) {
        self.clinkz.barrages.retain(|b| b.caster != entity);
        self.clinkz.walk_fades.retain(|&(unit, _)| unit != entity);
        self.clinkz.death_pact_hp.retain(|e| e.unit != entity);
        if full {
            self.clinkz.armies.retain(|a| a.owner != entity);
            self.clinkz
                .waves
                .retain(|wave| wave.channel.caster != entity);
        }
    }
}
