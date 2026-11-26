//! Grimstroke (`npc_dota_hero_grimstroke`):
//! - Q — Stroke of Fate (`grimstroke_dark_artistry`)
//! - W — Phantom's Embrace (`grimstroke_ink_creature`)
//! - E — Ink Swell (`grimstroke_spirit_walk`)
//! - D (Scepter) — Dark Portrait (`grimstroke_dark_portrait`)
//! - R — Soulbind (`grimstroke_soul_chain`)
//! - Innate — Ink Trail (`grimstroke_ink_trail`)

use bota_core::heroes::grimstroke::PHANTOM_UNIT;
use bota_core::heroes::grimstroke::data::{
    GRIMSTROKE_DARK_ARTISTRY, GRIMSTROKE_DARK_PORTRAIT, GRIMSTROKE_INK_CREATURE,
    GRIMSTROKE_INK_TRAIL, GRIMSTROKE_SOUL_CHAIN, GRIMSTROKE_SPIRIT_WALK,
};
use bota_core::{
    Dispel as CoreDispel, ItemPotency, ModFlags, ModifierKind as Mk, StatDelta, isqrt64,
    move_towards, point_ahead, point_along, rules as r,
};
use bota_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target, Team,
    UnitKind, Vec2,
};

use super::illusion::{IllusionLifetime, IllusionSpec};
use crate::engine::{Fnv, StateHash, state_hash};
use crate::game::{
    Dispel, DispelPower, Entity, Landed, RemovalReason, UnitCast, UnitOrder, World, wire_id,
};

const MAX_GRIMSTROKE_WAVES: usize = 16;
const MAX_PHANTOMS_PER_OWNER: usize = 4;
const MAX_PORTRAITS_PER_OWNER: usize = 2;

/// Active Stroke of Fate linear wave with per-unit escalating Magical damage.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StrokeWave {
    pub owner: Entity,
    pub team: Team,
    pub pos: Vec2,
    pub origin: Vec2,
    pub curve: Fixed,
    pub vision_ticks: u32,
    pub dir: Vec2,
    pub speed_per_tick: Fixed,
    pub distance_left: Fixed,
    pub total_distance: Fixed,
    pub start_radius: i32,
    pub end_radius: i32,
    pub base_damage: i32,
    pub bonus_hero: i32,
    pub bonus_creep: i32,
    pub slow_pct: i32,
    pub slow_ticks: u32,
    pub damage_amp_bp: i32,
    pub heroes_hit: u16,
    pub creeps_hit: u16,
    pub hit: Vec<Entity>,
}

state_hash!(StrokeWave {
    owner,
    team,
    pos,
    origin,
    curve,
    vision_ticks,
    dir,
    speed_per_tick,
    distance_left,
    total_distance,
    start_radius,
    end_radius,
    base_damage,
    bonus_hero,
    bonus_creep,
    slow_pct,
    slow_ticks,
    damage_amp_bp,
    heroes_hit,
    creeps_hit,
    hit
});

/// Active Phantom's Embrace flying or latched phantom.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EmbracePhantom {
    pub owner: Entity,
    pub phantom: Entity,
    pub target: Entity,
    pub level: u8,
    pub phase: PhantomPhase,
    pub ticks_left: u32,
    pub next_tick_in: u16,
    pub damage_amp_bp: i32,
}

state_hash!(EmbracePhantom {
    owner,
    phantom,
    target,
    level,
    phase,
    ticks_left,
    next_tick_in,
    damage_amp_bp
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhantomPhase {
    Outbound,
    Latched,
    Returning { refresh: bool },
}

impl StateHash for PhantomPhase {
    fn state_hash(&self, fnv: &mut Fnv) {
        match self {
            Self::Outbound => fnv.u8(0x39),
            Self::Latched => fnv.u8(0x3a),
            Self::Returning { refresh } => {
                fnv.u8(0x3b);
                refresh.state_hash(fnv);
            }
        }
    }
}

#[cfg(test)]
impl crate::engine::Specimen for PhantomPhase {
    fn low() -> Self {
        Self::Outbound
    }

    fn high() -> Self {
        Self::Returning { refresh: true }
    }
}

/// Active Ink Swell buff ticking periodic tendrils and charging its expiry burst.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InkSwellState {
    pub caster: Entity,
    pub target: Entity,
    pub level: u8,
    pub remaining_ticks: u32,
    pub next_tick_in: u16,
    pub charge_ticks: u32,
    pub damage_amp_bp: i32,
}

state_hash!(InkSwellState {
    caster,
    target,
    level,
    remaining_ticks,
    next_tick_in,
    charge_ticks,
    damage_amp_bp
});

/// Active Soulbind tether linking two enemy heroes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SoulbindPair {
    pub caster: Entity,
    pub primary: Entity,
    pub secondary: Option<Entity>,
    pub level: u8,
    pub remaining_ticks: u32,
    pub bonus_reflect_pct: i32,
}

state_hash!(SoulbindPair {
    caster,
    primary,
    secondary,
    level,
    remaining_ticks,
    bonus_reflect_pct
});

/// Active Dark Portrait illusion record for per-owner cap enforcement and teardown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DarkPortraitRecord {
    pub owner: Entity,
    pub illusion: Entity,
}

state_hash!(DarkPortraitRecord { owner, illusion });

/// Match-scoped Grimstroke runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GrimstrokeState {
    pub strokes: Vec<StrokeWave>,
    pub phantoms: Vec<EmbracePhantom>,
    pub swells: Vec<InkSwellState>,
    pub soulbinds: Vec<SoulbindPair>,
    pub portraits: Vec<DarkPortraitRecord>,
    /// Transient anti-recursion guard during Soulbind single-target spell duplication.
    pub duplicating_soulbind: bool,
    /// Transient bonus spell amp (bp) from L15R Soulbind talent during duplicated cast.
    pub soulbind_bonus_amp_bp: i32,
    pub reflected_dark_portrait: bool,
}

impl StateHash for GrimstrokeState {
    fn state_hash(&self, fnv: &mut Fnv) {
        assert!(
            !self.duplicating_soulbind
                && self.soulbind_bonus_amp_bp == 0
                && !self.reflected_dark_portrait
        );
        if self.strokes.is_empty()
            && self.phantoms.is_empty()
            && self.swells.is_empty()
            && self.soulbinds.is_empty()
            && self.portraits.is_empty()
        {
            return;
        }
        fnv.u8(0x36);
        self.strokes.state_hash(fnv);
        self.phantoms.state_hash(fnv);
        self.swells.state_hash(fnv);
        self.soulbinds.state_hash(fnv);
        self.portraits.state_hash(fnv);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for GrimstrokeState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        let caster = Entity::high();
        let target = Entity::low();
        Self {
            strokes: vec![StrokeWave {
                owner: caster,
                team: Team::Dire,
                pos: Vec2::from_ints(11, 22),
                origin: Vec2::ZERO,
                curve: Fixed::ONE,
                vision_ticks: 60,
                dir: Vec2::from_ints(1, 0),
                speed_per_tick: Fixed::from_int(60),
                distance_left: Fixed::from_int(900),
                total_distance: Fixed::from_int(1400),
                start_radius: 120,
                end_radius: 160,
                base_damage: 260,
                bonus_hero: 80,
                bonus_creep: 40,
                slow_pct: 80,
                slow_ticks: 52,
                damage_amp_bp: 12500,
                heroes_hit: 1,
                creeps_hit: 1,
                hit: vec![target],
            }],
            phantoms: vec![EmbracePhantom {
                owner: caster,
                phantom: target,
                target: caster,
                level: 2,
                phase: PhantomPhase::Returning { refresh: true },
                ticks_left: 5,
                next_tick_in: 1,
                damage_amp_bp: 12500,
            }],
            swells: vec![InkSwellState {
                caster,
                target,
                level: 3,
                remaining_ticks: 25,
                next_tick_in: 4,
                charge_ticks: 24,
                damage_amp_bp: 10000,
            }],
            soulbinds: vec![SoulbindPair {
                caster,
                primary: target,
                secondary: Some(caster),
                level: 2,
                remaining_ticks: 180,
                bonus_reflect_pct: 25,
            }],
            portraits: vec![DarkPortraitRecord {
                owner: caster,
                illusion: target,
            }],
            duplicating_soulbind: false,
            soulbind_bonus_amp_bp: 0,
            reflected_dark_portrait: false,
        }
    }
}

impl World {
    /// Marks an enemy hero for tracking by the source's team.
    pub(crate) fn apply_ink_trail(&mut self, caster: Entity, victim: Entity) {
        if self.broken(caster)
            || self.carried_level(caster, Ab::INK_TRAIL) == 0
            || !self.is_hero(victim)
            || !self.alive(victim)
            || !self.foes(caster, victim)
        {
            return;
        }
        let dur = self.ab_ticks(caster, &GRIMSTROKE_INK_TRAIL, "debuff_duration", 0);
        let trail = Mk::StatMod {
            effect: Ef::INK_TRAIL_DEBUFF,
            dispel: CoreDispel::Basic,
            stackable: false,
            delta: StatDelta::ZERO,
            flags: ModFlags::NONE,
        };
        self.apply_ability_mod(victim, trail, Some(caster), Ab::INK_TRAIL, Some(dur));
    }

    /// Q — Stroke of Fate: linear ink wave dealing escalating Magical damage per unit hit + slow.
    pub(crate) fn cast_stroke_of_fate(&mut self, grim: Entity, lvl: usize, target: Target) -> bool {
        let Some((from, to, side)) =
            self.validate_point_cast(grim, Ab::STROKE_OF_FATE, target, None)
        else {
            return false;
        };
        let d = &GRIMSTROKE_DARK_ARTISTRY;
        let range = self.ab_int(grim, d, "AbilityCastRange", lvl).max(1);
        let speed = self.ab_int(grim, d, "projectile_speed", lvl).max(1);
        let start_radius = self.ab_int(grim, d, "start_radius", lvl);
        let end_radius = self.ab_int(grim, d, "end_radius", lvl);
        let base_damage = self.ab_int(grim, d, "damage", lvl);
        let bonus_hero = self.ab_int(grim, d, "bonus_damage_per_hero", lvl);
        let bonus_creep = self.ab_int(grim, d, "bonus_damage_per_creep", lvl);
        let slow_pct = self.ab_int(grim, d, "movement_slow_pct", lvl).abs();
        let slow_ticks = self.ab_ticks(grim, d, "slow_duration", lvl);
        let dir = if to == from {
            let facing = self
                .transform
                .get(grim)
                .map_or(Angle::default(), |t| t.facing);
            point_ahead(from, facing, Fixed::ONE) - from
        } else {
            to - from
        };
        if self.grimstroke.strokes.len() >= MAX_GRIMSTROKE_WAVES {
            self.grimstroke.strokes.remove(0);
        }
        self.grimstroke.strokes.push(StrokeWave {
            owner: grim,
            team: side,
            pos: from,
            origin: from,
            curve: if self.ability_auto_cast(grim, Ab::STROKE_OF_FATE) {
                Fixed::ZERO
            } else {
                let strength = d.value("vector_strength").at(lvl).0;
                Fixed::from_ratio(range * strength, 4000)
            },
            vision_ticks: self.ab_ticks(grim, d, "vision_duration", lvl),
            dir,
            speed_per_tick: Fixed::from_ratio(speed, r::TICKS_PER_SECOND as i32),
            distance_left: Fixed::from_int(range),
            total_distance: Fixed::from_int(range),
            start_radius,
            end_radius,
            base_damage,
            bonus_hero,
            bonus_creep,
            slow_pct,
            slow_ticks,
            damage_amp_bp: self.outgoing_spell_amp_bp(Some(grim), Dk::Magical),
            heroes_hit: 0,
            creeps_hit: 0,
            hit: Vec::new(),
        });
        true
    }

    fn enforce_phantom_cap(&mut self, grim: Entity) {
        let mut owned = self
            .grimstroke
            .phantoms
            .iter()
            .enumerate()
            .filter(|(_, p)| p.owner == grim);
        if owned.clone().count() < MAX_PHANTOMS_PER_OWNER {
            return;
        }
        if let Some((index, _)) = owned.next() {
            let old = self.grimstroke.phantoms.remove(index);
            if old.phase == PhantomPhase::Latched {
                self.remove_phantom_debuff(old.target, old.owner);
            }
            if self.entities.contains(old.phantom) {
                self.despawn(old.phantom);
            }
        }
    }

    /// W — Phantom's Embrace: launches a destroyable hit-count phantom that latches, silences,
    /// deals Magical DoT, and rends + refreshes cooldown if unbroken.
    pub(crate) fn cast_phantoms_embrace(
        &mut self,
        grim: Entity,
        lvl: usize,
        target: Target,
    ) -> bool {
        let Some(uc) = self.validate_unit_cast(grim, Ab::PHANTOMS_EMBRACE, target, None, false)
        else {
            return false;
        };
        let Some(&t_kind) = self.kind.get(uc.target) else {
            return false;
        };
        if bota_core::kind_def(t_kind).structure
            || matches!(t_kind, UnitKind::Ward | UnitKind::Courier)
        {
            return false;
        }
        self.enforce_phantom_cap(grim);
        let d = &GRIMSTROKE_INK_CREATURE;
        let pips = self.ab_int(grim, d, "destroy_attacks", lvl).max(1) as u16;
        let latch_ticks = self.ab_ticks(grim, d, "latch_duration", lvl).max(1);
        let interval = self.ab_ticks(grim, d, "tick_interval", lvl).max(1) as u16;
        let phantom = self.spawn_timed_summon(
            grim,
            Ab::PHANTOMS_EMBRACE,
            &PHANTOM_UNIT,
            uc.from,
            latch_ticks.saturating_add(300),
            Some(pips),
            MAX_PHANTOMS_PER_OWNER,
        );
        self.grimstroke.phantoms.push(EmbracePhantom {
            owner: grim,
            phantom,
            target: uc.target,
            level: lvl as u8,
            phase: PhantomPhase::Outbound,
            ticks_left: latch_ticks,
            next_tick_in: interval,
            damage_amp_bp: self.outgoing_spell_amp_bp(Some(grim), Dk::Magical),
        });
        true
    }

    /// E — Ink Swell: friendly-only MS + periodic AoE Magical tendrils that explode on expiry
    /// for scaling AoE Magical damage + Stun (Shard: Basic Dispel on cast, +40% damage, heal).
    pub(crate) fn cast_ink_swell(&mut self, grim: Entity, lvl: usize, target: Target) -> bool {
        let Some(uc) = self.validate_unit_cast(grim, Ab::INK_SWELL, target, None, false) else {
            return false;
        };
        if self.team.get(uc.target) != Some(&uc.side) {
            return false;
        }
        let d = &GRIMSTROKE_SPIRIT_WALK;
        let dur = self.ab_ticks(grim, d, "buff_duration", lvl).max(1);
        let ms_pct = self.ab_int(grim, d, "movespeed_bonus_pct", lvl);
        let tick_rate = self.ab_ticks(grim, d, "tick_rate", lvl).max(1) as u16;
        if self.has_shard(grim) {
            self.dispel(uc.target, Dispel::Debuffs, DispelPower::Basic);
        }
        let buff = Mk::StatMod {
            effect: Ef::INK_SWELL_BUFF,
            dispel: CoreDispel::Basic,
            stackable: false,
            delta: StatDelta {
                move_speed_pct: ms_pct as i16,
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
        };
        self.apply_ability_mod(
            uc.target,
            buff,
            Some(grim),
            Ab::INK_SWELL,
            Some(dur.saturating_add(1)),
        );
        self.refresh_stats_of(uc.target);
        self.grimstroke.swells.retain(|s| s.target != uc.target);
        if self.grimstroke.swells.len() >= MAX_GRIMSTROKE_WAVES {
            let removed = self.grimstroke.swells.remove(0);
            self.remove_modifiers_where(removed.target, RemovalReason::Expired, |held| {
                held.kind.effect_id() == Ef::INK_SWELL_BUFF
            });
            self.refresh_stats_of(removed.target);
        }
        self.grimstroke.swells.push(InkSwellState {
            caster: grim,
            target: uc.target,
            level: lvl as u8,
            remaining_ticks: dur,
            next_tick_in: tick_rate,
            charge_ticks: 0,
            damage_amp_bp: self.outgoing_spell_amp_bp(Some(grim), Dk::Magical),
        });
        true
    }

    fn enforce_portrait_cap(&mut self, grim: Entity) {
        self.prune_dark_portraits();
        let mut owned = self
            .grimstroke
            .portraits
            .iter()
            .enumerate()
            .filter(|(_, p)| p.owner == grim);
        if owned.clone().count() >= MAX_PORTRAITS_PER_OWNER
            && let Some((index, _)) = owned.next()
        {
            let old = self.grimstroke.portraits.remove(index);
            self.despawn(old.illusion);
        }
    }

    fn prune_dark_portraits(&mut self) {
        let entities = &self.entities;
        let health = &self.health;
        self.grimstroke.portraits.retain(|p| {
            entities.contains(p.illusion)
                && health.get(p.illusion).is_some_and(|h| h.hp > Fixed::ZERO)
        });
    }

    fn finish_dark_portrait(
        &mut self,
        grim: Entity,
        illusion: Entity,
        uc: UnitCast,
        dur: u32,
        ms_bonus: i32,
        mr_pct: i32,
    ) {
        let buff = Mk::StatMod {
            effect: Ef::DARK_PORTRAIT_BUFF,
            dispel: CoreDispel::No,
            stackable: false,
            delta: StatDelta {
                move_speed_pct: ms_bonus as i16,
                magic_resist_pct: mr_pct as i16,
                ..StatDelta::ZERO
            },
            flags: ModFlags::DEBUFF_IMMUNE,
        };
        self.apply_ability_mod(illusion, buff, Some(grim), Ab::DARK_PORTRAIT, Some(dur));
        if self.carried_level(grim, Ab::INK_TRAIL) > 0
            && self.carried_level(illusion, Ab::INK_TRAIL) == 0
            && let Some(book) = self.abilities.get_mut(illusion)
        {
            book.slots.push(crate::game::AbilityState {
                id: Ab::INK_TRAIL,
                level: 1,
                cooldown: 0,
                auto_cast: false,
            });
        }
        self.refresh_stats_of(illusion);
        self.set_target(illusion, uc.target);
        self.set_order(
            illusion,
            UnitOrder::Attack {
                target: uc.target,
                last_seen: uc.to,
            },
        );
        self.grimstroke.portraits.push(DarkPortraitRecord {
            owner: grim,
            illusion,
        });
    }

    /// D (Scepter) — Dark Portrait: spawns a Debuff-Immune illusion of target enemy hero with
    /// 125% outgoing damage, 275% incoming damage, +25% MS, and 90% magic resistance.
    pub(crate) fn cast_dark_portrait(&mut self, grim: Entity, _lvl: usize, target: Target) -> bool {
        if !self.has_scepter(grim) && !self.grimstroke.reflected_dark_portrait {
            return false;
        }
        let Some(uc) = self.validate_unit_cast(grim, Ab::DARK_PORTRAIT, target, None, false) else {
            return false;
        };
        if self.team.get(uc.target) == Some(&uc.side) || !self.is_hero(uc.target) {
            return false;
        }
        self.enforce_portrait_cap(grim);
        let d = &GRIMSTROKE_DARK_PORTRAIT;
        let dur = self.ab_ticks(grim, d, "illusion_duration", 0).max(1);
        let dealt_bp = (100 + self.ab_int(grim, d, "images_do_damage_percent", 0)) * 100;
        let taken_bp = (100 + self.ab_int(grim, d, "images_take_damage_percent", 0)) * 100;
        let ms_bonus = self.ab_int(grim, d, "images_movespeed_bonus", 0);
        let mr_pct = self.ab_int(grim, d, "immunity_resist", 0);
        let spawn_pos = self.resolve_landing_for(uc.target, uc.to).at;
        let facing = self
            .transform
            .get(uc.target)
            .map_or(Angle::default(), |t| t.facing);
        let Some(illusion) = self.spawn_illusion(IllusionSpec {
            owner: grim,
            template_unit: uc.target,
            pos: spawn_pos,
            facing,
            dealt_bp,
            taken_bp,
            item_potency: ItemPotency::ILLUSION,
            inflictor: Some(Inflictor::Ability(Ab::DARK_PORTRAIT)),
            lifetime: IllusionLifetime::OnIllusion(dur),
            bounty_override: None,
            copy_hp_mana: false,
        }) else {
            return false;
        };
        self.finish_dark_portrait(grim, illusion, uc, dur, ms_bonus, mr_pct);
        true
    }

    /// R — Soulbind: BKB-piercing leash binding target enemy hero to nearest other enemy hero;
    /// single-target spells cast on either hero duplicate onto the other.
    pub(crate) fn cast_soulbind(&mut self, grim: Entity, lvl: usize, target: Target) -> bool {
        let Some(uc) = self.validate_unit_cast(grim, Ab::SOULBIND, target, None, false) else {
            return false;
        };
        if self.team.get(uc.target) == Some(&uc.side) || !self.is_hero(uc.target) {
            return false;
        }
        let d = &GRIMSTROKE_SOUL_CHAIN;
        let dur = self.ab_ticks(grim, d, "chain_duration", lvl).max(1);
        let latch_r = self.ab_int(grim, d, "chain_latch_radius", lvl);
        let bonus_reflect = self.ab_int(grim, d, "bonus_reflected_spell_damage", lvl);
        self.replace_soulbinds_touching(uc.target);
        let mut pair = SoulbindPair {
            caster: grim,
            primary: uc.target,
            secondary: None,
            level: lvl as u8,
            remaining_ticks: dur,
            bonus_reflect_pct: bonus_reflect,
        };
        if self.grimstroke.soulbinds.len() >= MAX_GRIMSTROKE_WAVES {
            let old = self.grimstroke.soulbinds.remove(0);
            self.clear_soulbind(old);
        }
        self.bind_soulbind_partner(&mut pair, uc.to, latch_r);
        self.grimstroke.soulbinds.push(pair);
        true
    }

    fn replace_soulbinds_touching(&mut self, target: Entity) {
        for index in (0..self.grimstroke.soulbinds.len()).rev() {
            let pair = self.grimstroke.soulbinds[index];
            if pair.primary == target || pair.secondary == Some(target) {
                self.grimstroke.soulbinds.remove(index);
                self.clear_soulbind(pair);
            }
        }
    }

    fn bind_soulbind_partner(&mut self, pair: &mut SoulbindPair, center: Vec2, radius: i32) {
        let Some(secondary) = self.find_soulbind_partner(pair.caster, pair.primary, center, radius)
        else {
            return;
        };
        pair.secondary = Some(secondary);
        let leash = Mk::StatMod {
            effect: Ef::SOULBIND,
            dispel: CoreDispel::No,
            stackable: false,
            delta: StatDelta::ZERO,
            flags: ModFlags::LEASHED,
        };
        for on in [pair.primary, secondary] {
            self.apply_ability_mod(
                on,
                leash,
                Some(pair.caster),
                Ab::SOULBIND,
                Some(pair.remaining_ticks.saturating_add(1)),
            );
            self.refresh_stats_of(on);
        }
    }

    fn clear_soulbind(&mut self, pair: SoulbindPair) {
        let Some(secondary) = pair.secondary else {
            return;
        };
        for on in [pair.primary, secondary] {
            self.remove_modifiers_where(on, RemovalReason::Expired, |modifier| {
                modifier.kind.effect_id() == Ef::SOULBIND && modifier.source == Some(pair.caster)
            });
            self.refresh_stats_of(on);
        }
    }

    fn find_soulbind_partner(
        &self,
        caster: Entity,
        primary: Entity,
        center: Vec2,
        latch_radius: i32,
    ) -> Option<Entity> {
        self.enemies_in_radius(caster, center, latch_radius, true)
            .into_iter()
            .filter(|&e| {
                e != primary
                    && self.is_real_hero(e)
                    && self.team.get(e) == self.team.get(primary)
                    && !self
                        .grimstroke
                        .soulbinds
                        .iter()
                        .any(|pair| pair.primary == e || pair.secondary == Some(e))
            })
            .min_by_key(|&e| self.pos(e).map_or(i64::MAX, |p| center.distance_squared(p)))
    }

    pub(super) fn unrestricted_cast_target(&self) -> bool {
        self.item_wave_c.reflecting || self.grimstroke.duplicating_soulbind
    }

    fn soulbind_copy_target(&self, caster: Entity, target: Target) -> Option<(Target, i32)> {
        if self.grimstroke.duplicating_soulbind || self.item_wave_c.reflecting {
            return None;
        }
        let Target::Unit(wire) = target else {
            return None;
        };
        let victim = self.of_wire(wire)?;
        if !self.foes(caster, victim) {
            return None;
        }
        self.grimstroke.soulbinds.iter().find_map(|pair| {
            let secondary = pair.secondary?;
            let partner = if pair.primary == victim {
                secondary
            } else if secondary == victim {
                pair.primary
            } else {
                return None;
            };
            (self.alive(partner)
                && !self.is_out_of_world(partner)
                && self
                    .stats
                    .get(partner)
                    .is_some_and(|stats| !stats.invulnerable))
            .then(|| (Target::Unit(wire_id(partner)), pair.bonus_reflect_pct * 100))
        })
    }

    pub(super) fn maybe_duplicate_soulbind_ability(
        &mut self,
        caster: Entity,
        ability: Ab,
        level: u8,
        target: Target,
    ) {
        let Some(def) = bota_core::ability_def(ability) else {
            return;
        };
        if matches!(ability, Ab::SOULBIND | Ab::MARCI_REBOUND)
            || !(def.aim == bota_proto::Aim::Unit || def.point_or_unit)
        {
            return;
        }
        self.with_soulbind_copy(caster, target, |world, partner| {
            if let Some(blocked) = world.block_aimed_ability(caster, ability, def, partner, false) {
                if !blocked {
                    world.apply_ability_cast(caster, ability, level, partner);
                }
                world.reflect_cast_shield(caster, ability, level, partner);
            }
        });
    }

    pub(super) fn with_soulbind_copy(
        &mut self,
        caster: Entity,
        target: Target,
        cast: impl FnOnce(&mut Self, Target),
    ) {
        let Some((partner, amp)) = self.soulbind_copy_target(caster, target) else {
            return;
        };
        self.grimstroke.duplicating_soulbind = true;
        self.grimstroke.soulbind_bonus_amp_bp = amp;
        cast(self, partner);
        self.grimstroke.soulbind_bonus_amp_bp = 0;
        self.grimstroke.duplicating_soulbind = false;
    }

    fn remove_phantom_debuff(&mut self, target: Entity, owner: Entity) {
        self.remove_modifiers_where(target, RemovalReason::Expired, |h| {
            h.kind.effect_id() == Ef::PHANTOMS_EMBRACE_DEBUFF && h.source == Some(owner)
        });
        self.refresh_stats_of(target);
    }

    /// Advances Stroke of Fate waves, Phantom's Embrace phantoms, Ink Swell buffs, and Soulbind
    /// tethers each tick.
    pub(crate) fn tick_grimstroke(&mut self) {
        self.tick_strokes();
        self.tick_phantoms();
        self.tick_ink_swells();
        self.tick_soulbinds();
        self.prune_dark_portraits();
    }

    fn tick_strokes(&mut self) {
        let mut waves = std::mem::take(&mut self.grimstroke.strokes);
        waves.retain_mut(|wave| {
            self.advance_stroke(wave);
            wave.distance_left > Fixed::ZERO
        });
        self.grimstroke.strokes = waves;
    }

    fn advance_stroke(&mut self, wave: &mut StrokeWave) {
        let from = wave.pos;
        wave.distance_left -= wave.speed_per_tick.min(wave.distance_left);
        let traveled = wave.total_distance - wave.distance_left;
        let progress = Fixed::from_ratio(traveled.raw, wave.total_distance.raw);
        let straight = point_along(wave.origin, wave.origin + wave.dir, traveled);
        let side = Vec2 {
            x: -wave.dir.y,
            y: wave.dir.x,
        };
        let bend = wave.curve * progress * (Fixed::ONE - progress) * Fixed::from_int(4);
        wave.pos = point_along(straight, straight + side, bend);
        let radius = wave.start_radius
            + (Fixed::from_int(wave.end_radius - wave.start_radius) * progress).to_int();
        self.add_fow_viewer(wave.team, wave.pos, radius, wave.vision_ticks);
        let mut victims = self.enemies_in_line(wave.owner, from, wave.pos, radius, true);
        victims.sort_by_key(|&unit| {
            self.pos(unit)
                .map_or(i64::MAX, |pos| pos.distance_squared(from))
        });
        for victim in victims {
            if wave.hit.len() == crate::game::MAX_WAVE_STRUCK {
                break;
            }
            if !wave.hit.contains(&victim) {
                self.stroke_hit(wave, victim);
            }
        }
    }

    fn stroke_hit(&mut self, wave: &mut StrokeWave, victim: Entity) {
        wave.hit.push(victim);
        let damage = wave.base_damage
            + i32::from(wave.heroes_hit) * wave.bonus_hero
            + i32::from(wave.creeps_hit) * wave.bonus_creep;
        if self.is_hero(victim) {
            wave.heroes_hit += 1;
        } else {
            wave.creeps_hit += 1;
        }
        let slow = Mk::StatMod {
            effect: Ef::STROKE_OF_FATE_SLOW,
            dispel: CoreDispel::Basic,
            stackable: false,
            delta: StatDelta {
                move_speed_pct: -(wave.slow_pct as i16),
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
        };
        self.apply_ability_mod(
            victim,
            slow,
            Some(wave.owner),
            Ab::STROKE_OF_FATE,
            Some(wave.slow_ticks),
        );
        self.push_spell_hit(
            Some(wave.owner),
            Ab::STROKE_OF_FATE,
            victim,
            damage,
            Dk::Magical,
            wave.damage_amp_bp,
        );
        self.refresh_stats_of(victim);
    }

    fn tick_latched_phantom(&mut self, ph: &mut EmbracePhantom, t_pos: Vec2) {
        let lvl = usize::from(ph.level);
        let d = &GRIMSTROKE_INK_CREATURE;
        if let Some(tr) = self.transform.get_mut(ph.phantom) {
            tr.pos = t_pos;
        }
        ph.ticks_left = ph.ticks_left.saturating_sub(1);
        ph.next_tick_in = ph.next_tick_in.saturating_sub(1);
        if ph.next_tick_in == 0 {
            let interval = self.ab_ticks(ph.owner, d, "tick_interval", lvl).max(1);
            ph.next_tick_in = interval as u16;
            let dps = self.ab_int(ph.owner, d, "damage_per_second", lvl);
            let damage = dps * interval as i32 / r::TICKS_PER_SECOND as i32;
            self.phantom_damage(*ph, damage);
        }
        if ph.ticks_left == 0 {
            self.phantom_damage(*ph, self.ab_int(ph.owner, d, "pop_damage", lvl));
            self.return_phantom(ph, true);
        }
    }

    fn phantom_damage(&mut self, ph: EmbracePhantom, damage: i32) {
        if damage > 0 {
            self.push_spell_hit(
                Some(ph.owner),
                Ab::PHANTOMS_EMBRACE,
                ph.target,
                damage,
                Dk::Magical,
                ph.damage_amp_bp,
            );
        }
    }

    fn return_phantom(&mut self, ph: &mut EmbracePhantom, refresh: bool) {
        if ph.phase == PhantomPhase::Latched {
            self.remove_phantom_debuff(ph.target, ph.owner);
        }
        ph.phase = PhantomPhase::Returning { refresh };
    }

    fn tick_phantoms(&mut self) {
        let mut phantoms = std::mem::take(&mut self.grimstroke.phantoms);
        phantoms.retain_mut(|ph| self.advance_phantom(ph));
        self.grimstroke.phantoms = phantoms;
    }

    fn advance_phantom(&mut self, ph: &mut EmbracePhantom) -> bool {
        if !self.alive(ph.phantom) {
            if ph.phase == PhantomPhase::Latched {
                self.remove_phantom_debuff(ph.target, ph.owner);
            }
            return false;
        }
        if !matches!(ph.phase, PhantomPhase::Returning { .. }) {
            let dead = !self.alive(ph.target);
            if dead
                || self.is_debuff_immune(ph.target)
                || self
                    .stats
                    .get(ph.target)
                    .is_none_or(|stat| stat.invulnerable || stat.out_of_world || stat.hides)
            {
                self.return_phantom(ph, dead);
            }
        }
        if let PhantomPhase::Returning { refresh } = ph.phase {
            if self.alive(ph.owner)
                && !self.is_out_of_world(ph.owner)
                && let Some(to) = self.pos(ph.owner)
            {
                if !self.fly_phantom(*ph, to, "return_projectile_speed") {
                    return true;
                }
                if refresh && let Some(book) = self.abilities.get_mut(ph.owner) {
                    for slot in book
                        .slots
                        .iter_mut()
                        .filter(|slot| slot.id == Ab::PHANTOMS_EMBRACE)
                    {
                        slot.cooldown = 0;
                    }
                }
            }
            self.despawn(ph.phantom);
            return false;
        }
        let Some(to) = self.pos(ph.target) else {
            self.return_phantom(ph, false);
            return true;
        };
        if ph.phase == PhantomPhase::Latched {
            self.tick_latched_phantom(ph, to);
        } else if self.fly_phantom(*ph, to, "speed") {
            self.latch_phantom(ph);
        }
        true
    }

    fn fly_phantom(&mut self, ph: EmbracePhantom, to: Vec2, speed_key: &str) -> bool {
        let speed = self.ab_int(
            ph.owner,
            &GRIMSTROKE_INK_CREATURE,
            speed_key,
            usize::from(ph.level),
        );
        let step = Fixed::from_ratio(speed, r::TICKS_PER_SECOND as i32);
        let Some(tr) = self.transform.get_mut(ph.phantom) else {
            return true;
        };
        tr.pos = move_towards(tr.pos, to, step);
        tr.pos == to
    }

    fn latch_phantom(&mut self, ph: &mut EmbracePhantom) {
        ph.phase = PhantomPhase::Latched;
        let silence = Mk::StatMod {
            effect: Ef::PHANTOMS_EMBRACE_DEBUFF,
            dispel: CoreDispel::No,
            stackable: false,
            delta: StatDelta::ZERO,
            flags: ModFlags::SILENCED,
        };
        self.apply_ability_mod(
            ph.target,
            silence,
            Some(ph.owner),
            Ab::PHANTOMS_EMBRACE,
            Some(ph.ticks_left),
        );
        self.apply_ink_trail(ph.owner, ph.target);
        self.refresh_stats_of(ph.target);
    }

    pub(super) fn heal_ink_swell_ally(&mut self, blow: &Landed) {
        let crate::game::HitEffect::InkSwellHeal { ally, heal_bp } = blow.effect else {
            return;
        };
        let Some(caster) = blow.source.filter(|_| self.alive(ally)) else {
            return;
        };
        let healed = super::restoration::heal(
            ally,
            Fixed::from_ratio(blow.amount * heal_bp, r::NOMINAL_BP),
            None,
            &self.stats,
            &mut self.health,
            &mut self.modifiers,
        )
        .to_int();
        if healed > 0 {
            self.tell_healed((caster, Inflictor::Ability(Ab::INK_SWELL)), ally, healed, 0);
        }
    }

    fn ink_swell_damage(&mut self, sw: InkSwellState, victim: Entity, damage: i32) {
        if damage <= 0 {
            return;
        }
        let lvl = usize::from(sw.level);
        let d = &GRIMSTROKE_SPIRIT_WALK;
        let bonus = self.ab_int(sw.caster, d, "shard_bonus_damage_pct", lvl);
        let heal = self.ab_int(sw.caster, d, "shard_heal_pct", lvl);
        let heal_bp = if self.is_hero(victim) {
            heal * 100
        } else {
            heal * self
                .talented(sw.caster, d.value("shard_creep_penalty"), lvl)
                .0
                / 10
        };
        let mut hit = crate::game::Hit::spell(
            Some(sw.caster),
            Some(Inflictor::Ability(Ab::INK_SWELL)),
            victim,
            damage * (100 + bonus) / 100,
            Dk::Magical,
            sw.damage_amp_bp,
        );
        if heal_bp > 0 {
            hit.effect = crate::game::HitEffect::InkSwellHeal {
                ally: sw.target,
                heal_bp,
            };
        }
        self.hits.push_back(hit);
    }

    fn tick_ink_swells(&mut self) {
        let mut swells = std::mem::take(&mut self.grimstroke.swells);
        swells.retain_mut(|sw| self.advance_ink_swell(sw));
        self.grimstroke.swells = swells;
    }

    fn advance_ink_swell(&mut self, sw: &mut InkSwellState) -> bool {
        if !self.alive(sw.target) || !self.has_effect(sw.target, Ef::INK_SWELL_BUFF) {
            return false;
        }
        let Some(center) = self.pos(sw.target) else {
            return false;
        };
        sw.remaining_ticks -= 1;
        sw.next_tick_in -= 1;
        if sw.next_tick_in != 0 && sw.remaining_ticks != 0 {
            return true;
        }
        let lvl = usize::from(sw.level);
        let d = &GRIMSTROKE_SPIRIT_WALK;
        let radius = self.ab_int(sw.caster, d, "radius", lvl);
        let enemies = self.enemies_in_radius(sw.caster, center, radius, true);
        let threshold = self
            .ab_ticks(sw.caster, d, "max_threshold_duration", lvl)
            .max(1);
        if sw.next_tick_in == 0 {
            let interval = self.ab_ticks(sw.caster, d, "tick_rate", lvl).max(1);
            sw.next_tick_in = interval as u16;
            if enemies.iter().any(|&victim| self.is_hero(victim)) {
                sw.charge_ticks = (sw.charge_ticks + interval).min(threshold);
            }
            for &victim in &enemies {
                self.ink_swell_damage(
                    *sw,
                    victim,
                    self.ab_int(sw.caster, d, "damage_per_tick", lvl),
                );
            }
        }
        if sw.remaining_ticks == 0 {
            self.remove_modifiers_where(sw.target, RemovalReason::Expired, |h| {
                h.kind.effect_id() == Ef::INK_SWELL_BUFF
            });
            self.explode_ink_swell(*sw, enemies, threshold);
            return false;
        }
        true
    }

    fn explode_ink_swell(&mut self, sw: InkSwellState, enemies: Vec<Entity>, threshold: u32) {
        let lvl = usize::from(sw.level);
        let d = &GRIMSTROKE_SPIRIT_WALK;
        let damage = self.ab_int(sw.caster, d, "max_damage", lvl) * sw.charge_ticks as i32
            / threshold as i32;
        let stun = self.ab_ticks(sw.caster, d, "max_stun", lvl) * sw.charge_ticks / threshold;
        for victim in enemies {
            if stun > 0 {
                self.apply_ability_mod(
                    victim,
                    Mk::Stunned,
                    Some(sw.caster),
                    Ab::INK_SWELL,
                    Some(stun),
                );
                self.refresh_stats_of(victim);
            }
            self.ink_swell_damage(sw, victim, damage);
        }
    }

    fn tick_soulbinds(&mut self) {
        let len = self.grimstroke.soulbinds.len();
        for index in (0..len).rev() {
            let mut pair = self.grimstroke.soulbinds[index];
            if self.advance_soulbind(&mut pair) {
                self.grimstroke.soulbinds[index] = pair;
            } else {
                self.grimstroke.soulbinds.remove(index);
                self.clear_soulbind(pair);
            }
        }
    }

    fn advance_soulbind(&mut self, pair: &mut SoulbindPair) -> bool {
        pair.remaining_ticks = pair.remaining_ticks.saturating_sub(1);
        if pair.remaining_ticks == 0
            || !self.alive(pair.primary)
            || !self.entities.contains(pair.caster)
        {
            return false;
        }
        let Some(primary) = self.pos(pair.primary) else {
            return false;
        };
        let d = &GRIMSTROKE_SOUL_CHAIN;
        let lvl = usize::from(pair.level);
        let radius = self.ab_int(pair.caster, d, "chain_latch_radius", lvl);
        let max_gap = self.ab_int(pair.caster, d, "chain_break_distance", lvl);
        if let Some(secondary) = pair.secondary {
            if let Some(other) = self.pos(secondary).filter(|&other| {
                self.alive(secondary)
                    && !self.is_out_of_world(secondary)
                    && !self.is_out_of_world(pair.primary)
                    && primary.within(other, r::units(max_gap))
            }) {
                self.clamp_soulbind(*pair, secondary, primary, other, radius);
                return true;
            }
            self.clear_soulbind(*pair);
            pair.secondary = None;
        }
        if !self.is_out_of_world(pair.primary) {
            self.bind_soulbind_partner(pair, primary, radius);
        }
        true
    }

    fn clamp_soulbind(
        &mut self,
        pair: SoulbindPair,
        secondary: Entity,
        from: Vec2,
        to: Vec2,
        radius: i32,
    ) {
        let leash = r::units(radius);
        if from.within(to, leash) {
            return;
        }
        let distance = Fixed {
            raw: isqrt64(from.distance_squared(to)) as i32,
        };
        let excess = distance - leash;
        let primary_forced = self.push.contains(pair.primary) || self.held_by_hook(pair.primary);
        let secondary_forced = self.push.contains(secondary) || self.held_by_hook(secondary);
        let half = excess / Fixed::from_int(2);
        if !primary_forced {
            self.land_soulbind_unit(
                pair.primary,
                point_along(from, to, if secondary_forced { excess } else { half }),
            );
        }
        if !secondary_forced {
            self.land_soulbind_unit(
                secondary,
                point_along(
                    to,
                    from,
                    if primary_forced {
                        excess
                    } else {
                        excess - half
                    },
                ),
            );
        }
    }

    fn land_soulbind_unit(&mut self, unit: Entity, aim: Vec2) {
        let land = self.resolve_landing_for(unit, aim).at;
        if let Some(transform) = self.transform.get_mut(unit) {
            transform.pos = land;
        }
    }

    pub(crate) fn on_damage_grimstroke(&mut self, blow: &Landed) {
        self.heal_ink_swell_ally(blow);
        if (blow.attack || blow.spell)
            && blow.amount > 0
            && !blow.removal
            && let Some(by) = blow.source
        {
            self.apply_ink_trail(by, blow.target);
        }
    }

    /// Cleans up Grimstroke runtime state across Death, Reincarnation, Reset, and Despawn.
    pub(crate) fn teardown_grimstroke(&mut self, entity: Entity, full: bool) {
        if full {
            self.grimstroke.strokes.retain(|w| w.owner != entity);
        }
        self.teardown_phantoms(entity, full);
        self.grimstroke
            .swells
            .retain(|s| s.target != entity && (!full || s.caster != entity));
        self.teardown_soulbinds(entity, full);
        if full {
            let mut drop_portraits = Vec::new();
            self.grimstroke.portraits.retain(|p| {
                let drop = p.owner == entity || p.illusion == entity;
                if drop {
                    drop_portraits.push(*p);
                }
                !drop
            });
            for p in drop_portraits {
                if p.illusion != entity && self.entities.contains(p.illusion) {
                    self.despawn(p.illusion);
                }
            }
        }
    }
    fn teardown_phantoms(&mut self, entity: Entity, full: bool) {
        for index in (0..self.grimstroke.phantoms.len()).rev() {
            let mut ph = self.grimstroke.phantoms[index];
            if ph.phantom == entity || (full && ph.owner == entity) {
                self.grimstroke.phantoms.remove(index);
                if ph.phase == PhantomPhase::Latched {
                    self.remove_phantom_debuff(ph.target, ph.owner);
                }
                if ph.phantom != entity && self.entities.contains(ph.phantom) {
                    self.despawn(ph.phantom);
                }
            } else if ph.target == entity && !matches!(ph.phase, PhantomPhase::Returning { .. }) {
                self.return_phantom(&mut ph, true);
                self.grimstroke.phantoms[index] = ph;
            }
        }
    }

    fn teardown_soulbinds(&mut self, entity: Entity, full: bool) {
        for index in (0..self.grimstroke.soulbinds.len()).rev() {
            let pair = self.grimstroke.soulbinds[index];
            if pair.primary == entity || (full && pair.caster == entity) {
                self.grimstroke.soulbinds.remove(index);
                self.clear_soulbind(pair);
            } else if pair.secondary == Some(entity) {
                self.grimstroke.soulbinds[index].secondary = None;
                self.clear_soulbind(pair);
            }
        }
    }
}
