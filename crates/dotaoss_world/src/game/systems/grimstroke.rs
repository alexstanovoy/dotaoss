//! Grimstroke (`npc_dota_hero_grimstroke`):
//! - Q — Stroke of Fate (`grimstroke_dark_artistry`)
//! - W — Phantom's Embrace (`grimstroke_ink_creature`)
//! - E — Ink Swell (`grimstroke_spirit_walk`)
//! - D (Scepter) — Dark Portrait (`grimstroke_dark_portrait`)
//! - R — Soulbind (`grimstroke_soul_chain`)
//! - Innate — Ink Trail (`grimstroke_ink_trail`)

use dotaoss_core::heroes::grimstroke::{
    PHANTOM_START, PHANTOM_UNIT, SOULBIND_PACE, SOULBIND_SLACK,
};
use dotaoss_core::{
    ItemPotency, Lv, ModFlags, ModifierKind as Mk, StatDelta, isqrt64, move_towards, percent_to_bp,
    point_ahead, point_along, rules as r,
};
use dotaoss_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target, Team,
    UnitKind, Vec2,
};

use super::illusion::{IllusionLifetime, IllusionSpec};
use super::modifiers::ApplyCtx;
use crate::engine::{Fnv, Specimen, StateHash};
use crate::game::{
    AbilityModifier, CastOrigin, DamageBasis, Dispel, DispelPower, Entity, Landed, RemovalReason,
    UnitCast, UnitOrder, World, wire_id,
};
use dotaoss_core::heroes::grimstroke::data::{
    GRIMSTROKE_DARK_ARTISTRY_V, GRIMSTROKE_DARK_PORTRAIT_V, GRIMSTROKE_INK_CREATURE_V,
    GRIMSTROKE_INK_TRAIL_V, GRIMSTROKE_SOUL_CHAIN_V, GRIMSTROKE_SPIRIT_WALK_V,
};

const MAX_GRIMSTROKE_WAVES: usize = 16;
const MAX_PHANTOMS_PER_OWNER: usize = 4;
const MAX_PORTRAITS_PER_OWNER: usize = 2;

/// Active Stroke of Fate linear wave with per-unit escalating Magical damage.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct StrokeWave {
    pub owner: Entity,
    pub team: Team,
    pub pos: Vec2,
    pub origin: Vec2,
    /// How far off it was aimed, and how far to the side it bends halfway there: it is back on
    /// the line where it was aimed, and goes on straight.
    pub aim_distance: Fixed,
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
    pub heroes_hit: u16,
    pub creeps_hit: u16,
    pub hit: Vec<Entity>,
}

/// Active Phantom's Embrace flying or latched phantom.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct EmbracePhantom {
    pub owner: Entity,
    pub phantom: Entity,
    pub target: Entity,
    pub level: u8,
    pub phase: PhantomPhase,
    pub ticks_left: u32,
    pub next_tick_in: u16,
    pub origin: CastOrigin,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Specimen)]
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

/// Active Ink Swell buff ticking periodic tendrils and charging its expiry burst.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct InkSwellState {
    pub caster: Entity,
    pub target: Entity,
    pub level: u8,
    pub remaining_ticks: u32,
    pub next_tick_in: u16,
    pub charge_ticks: u32,
    pub origin: CastOrigin,
}

/// Active Soulbind tether linking two enemy heroes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct SoulbindPair {
    pub caster: Entity,
    pub primary: Entity,
    pub secondary: Option<Entity>,
    pub level: u8,
    pub remaining_ticks: u32,
    pub bonus_reflect_pct: i32,
}

/// Active Dark Portrait illusion record for per-owner cap enforcement and teardown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct DarkPortraitRecord {
    pub owner: Entity,
    pub illusion: Entity,
}

/// Match-scoped Grimstroke runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GrimstrokeState {
    pub strokes: Vec<StrokeWave>,
    pub phantoms: Vec<EmbracePhantom>,
    pub swells: Vec<InkSwellState>,
    pub soulbinds: Vec<SoulbindPair>,
    pub portraits: Vec<DarkPortraitRecord>,
    /// Whose spell is being repeated on the bound partner, and the percent the L15R talent adds
    /// to its damage. Held only while the copy is cast or lands, and no copy is copied again.
    pub soulbound_copy: Option<(Entity, u8)>,
    pub reflected_dark_portrait: bool,
}

impl GrimstrokeState {
    pub fn is_idle(&self) -> bool {
        let Self {
            strokes,
            phantoms,
            swells,
            soulbinds,
            portraits,
            soulbound_copy,
            reflected_dark_portrait,
        } = self;
        strokes.is_empty()
            && phantoms.is_empty()
            && swells.is_empty()
            && soulbinds.is_empty()
            && portraits.is_empty()
            && soulbound_copy.is_none()
            && !*reflected_dark_portrait
    }

    /// What the copy being cast binds into what `source` leaves.
    pub fn soulbound_origin(&self, source: Option<Entity>) -> CastOrigin {
        self.soulbound_copy
            .filter(|&(caster, _)| source == Some(caster))
            .map_or(CastOrigin::Primary, |(_, bonus_pct)| {
                CastOrigin::Soulbound { bonus_pct }
            })
    }
}

impl StateHash for GrimstrokeState {
    fn state_hash(&self, fnv: &mut Fnv) {
        assert!(self.soulbound_copy.is_none());
        assert!(!self.reflected_dark_portrait);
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

impl World {
    /// Marks an enemy hero for tracking by the source's team.
    pub(crate) fn apply_ink_trail(&mut self, caster: Entity, victim: Entity) {
        if !self.passive_active(caster, Ab::INK_TRAIL)
            || self.wears_illusion(caster)
            || self.carried_level(caster, Ab::INK_TRAIL) == 0
            || !self.is_hero(victim)
            || !self.alive(victim)
            || !self.foes(caster, victim)
        {
            return;
        }
        let dur = self.lv_ticks(caster, &GRIMSTROKE_INK_TRAIL_V.debuff_duration, 0);
        let trail = Mk::state(Ef::INK_TRAIL_DEBUFF, ModFlags::NONE);
        self.apply_ability_mod(victim, trail, Some(caster), Ab::INK_TRAIL, Some(dur));
    }

    /// Q — Stroke of Fate: linear ink wave dealing escalating Magical damage per unit hit + slow.
    pub(crate) fn cast_stroke_of_fate(&mut self, grim: Entity, lvl: usize, target: Target) -> bool {
        let Some((from, to, side)) =
            self.validate_point_cast(grim, Ab::STROKE_OF_FATE, target, None)
        else {
            return false;
        };
        let d = &GRIMSTROKE_DARK_ARTISTRY_V;
        let range = self.lv_int(grim, &d.ability_cast_range, lvl).max(1);
        let speed = self.lv_int(grim, &d.projectile_speed, lvl).max(1);
        let start_radius = self.lv_int(grim, &d.start_radius, lvl);
        let end_radius = self.lv_int(grim, &d.end_radius, lvl);
        let base_damage = self.lv_int(grim, &d.damage, lvl);
        let bonus_hero = self.lv_int(grim, &d.bonus_damage_per_hero, lvl);
        let bonus_creep = self.lv_int(grim, &d.bonus_damage_per_creep, lvl);
        let slow_pct = -i32::from(
            self.laid_stat(Ef::STROKE_OF_FATE_SLOW, grim, lvl)
                .delta
                .move_speed_pct(),
        );
        let slow_ticks = self.lv_ticks(grim, &d.slow_duration, lvl);
        let dir = if to == from {
            let facing = self
                .transform
                .get(grim)
                .map_or(Angle::default(), |t| t.facing);
            point_ahead(from, facing, Fixed::ONE) - from
        } else {
            to - from
        };
        let aim_distance = Fixed {
            raw: isqrt64(from.distance_squared(to)) as i32,
        };
        if self.grimstroke.strokes.len() >= MAX_GRIMSTROKE_WAVES {
            self.grimstroke.strokes.remove(0);
        }
        let stroke = StrokeWave {
            owner: grim,
            team: side,
            pos: from,
            origin: from,
            aim_distance,
            curve: if self.ability_auto_cast(grim, Ab::STROKE_OF_FATE) {
                Fixed::ZERO
            } else {
                aim_distance.mul_ratio(d.vector_strength.at(lvl).0, 4000)
            },
            vision_ticks: self.lv_ticks(grim, &d.vision_duration, lvl),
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
            heroes_hit: 0,
            creeps_hit: 0,
            hit: Vec::new(),
        };
        self.grimstroke.strokes.push(stroke);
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
        if dotaoss_core::kind_def(t_kind).structure
            || matches!(t_kind, UnitKind::Ward | UnitKind::Courier)
        {
            return false;
        }
        self.enforce_phantom_cap(grim);
        let d = &GRIMSTROKE_INK_CREATURE_V;
        let pips = self.lv_int(grim, &d.destroy_attacks, lvl).max(1) as u16;
        let latch_ticks = self.lv_ticks(grim, &d.latch_duration, lvl).max(1);
        let phantom = self.spawn_timed_summon(
            grim,
            Ab::PHANTOMS_EMBRACE,
            &PHANTOM_UNIT,
            move_towards(uc.from, uc.to, r::units(PHANTOM_START)),
            latch_ticks.saturating_add(300),
            Some(pips),
            MAX_PHANTOMS_PER_OWNER,
        );
        let origin = self.running_cast_origin(Some(grim));
        self.grimstroke.phantoms.push(EmbracePhantom {
            owner: grim,
            phantom,
            target: uc.target,
            level: lvl as u8,
            phase: PhantomPhase::Outbound,
            ticks_left: latch_ticks,
            // Its first bite comes as it latches.
            next_tick_in: 1,
            origin,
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
        let d = &GRIMSTROKE_SPIRIT_WALK_V;
        let dur = self.lv_ticks(grim, &d.buff_duration, lvl).max(1);
        let tick_rate = self.lv_ticks(grim, &d.tick_rate, lvl).max(1) as u16;
        if self.has_shard(grim) {
            self.dispel(uc.target, Dispel::Debuffs, DispelPower::Basic);
        }
        let buff = Mk::stat_mod(
            Ef::INK_SWELL_BUFF,
            self.laid_stat(Ef::INK_SWELL_BUFF, grim, lvl).delta,
            ModFlags::NONE,
        );
        self.apply_ability_stat_mod(
            uc.target,
            buff,
            Some(grim),
            Ab::INK_SWELL,
            Some(dur.saturating_add(1)),
        );
        self.grimstroke.swells.retain(|s| s.target != uc.target);
        if self.grimstroke.swells.len() >= MAX_GRIMSTROKE_WAVES {
            let removed = self.grimstroke.swells.remove(0);
            self.remove_stat_modifiers_where(removed.target, RemovalReason::Expired, |held| {
                held.kind.effect_id() == Ef::INK_SWELL_BUFF
            });
        }
        let origin = self.running_cast_origin(Some(grim));
        self.grimstroke.swells.push(InkSwellState {
            caster: grim,
            target: uc.target,
            level: lvl as u8,
            remaining_ticks: dur,
            next_tick_in: tick_rate,
            charge_ticks: 0,
            origin,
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

    fn finish_dark_portrait(&mut self, grim: Entity, illusion: Entity, uc: UnitCast, dur: u32) {
        let buff = Mk::stat_mod(
            Ef::DARK_PORTRAIT_BUFF,
            self.laid_stat(Ef::DARK_PORTRAIT_BUFF, grim, 0).delta,
            ModFlags::DEBUFF_IMMUNE,
        );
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
        self.set_illusion_full_vision(illusion);
        self.ensure_stats(illusion);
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
        let d = &GRIMSTROKE_DARK_PORTRAIT_V;
        let dur = self.lv_ticks(grim, &d.illusion_duration, 0).max(1);
        let dealt_bp = (100 + self.lv_int(grim, &d.images_do_damage_percent, 0)) * 100;
        let taken_bp = (100 + self.lv_int(grim, &d.images_take_damage_percent, 0)) * 100;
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
            item_potency: ItemPotency::from_percent(
                self.lv_int(grim, &d.illusion_effectiveness, 0) as u8,
            ),
            inflictor: Some(Inflictor::Ability(Ab::DARK_PORTRAIT)),
            lifetime: IllusionLifetime::OnIllusion(dur),
            bounty_override: None,
            copy_hp_mana: false,
        }) else {
            return false;
        };
        self.finish_dark_portrait(grim, illusion, uc, dur);
        true
    }

    /// R — Soulbind: BKB-piercing leash binding target enemy hero to nearest other enemy hero;
    fn soulbind_leash_kind() -> dotaoss_core::DeltaModifier {
        Mk::state(Ef::SOULBIND, ModFlags::LEASHED)
    }

    /// single-target spells cast on either hero duplicate onto the other.
    pub(crate) fn cast_soulbind(&mut self, grim: Entity, lvl: usize, target: Target) -> bool {
        let Some(uc) = self.validate_unit_cast(grim, Ab::SOULBIND, target, None, false) else {
            return false;
        };
        if self.team.get(uc.target) == Some(&uc.side) || !self.is_hero(uc.target) {
            return false;
        }
        let d = &GRIMSTROKE_SOUL_CHAIN_V;
        let base_dur = self.lv_ticks(grim, &d.chain_duration, lvl).max(1);
        let mut sample = crate::game::Modifier::from_delta(
            Self::soulbind_leash_kind(),
            Some(grim),
            Some(Inflictor::Ability(Ab::SOULBIND)),
            Some(base_dur),
        )
        .modifier;
        self.adjust_modifier_duration(uc.target, &mut sample);
        let dur = sample.ticks_left.unwrap_or(base_dur).max(1);
        let latch_r = self.lv_int(grim, &d.chain_latch_radius, lvl);
        let bonus_reflect = self.lv_int(grim, &d.bonus_reflected_spell_damage, lvl);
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
        // The chain is on its target from the start, and looks for another to bind him to.
        self.chain_soulbound(&pair, pair.primary);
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
        self.chain_soulbound(pair, secondary);
    }

    fn chain_soulbound(&mut self, pair: &SoulbindPair, on: Entity) {
        self.apply_modifier(
            super::modifiers::ApplyCtx::fixed(on),
            crate::game::Modifier::from_delta(
                Self::soulbind_leash_kind(),
                Some(pair.caster),
                Some(Inflictor::Ability(Ab::SOULBIND)),
                Some(pair.remaining_ticks.saturating_add(1)),
            ),
        );
        self.ensure_stats(on);
    }

    fn clear_soulbind(&mut self, pair: SoulbindPair) {
        self.unchain_soulbound(&pair, pair.primary);
        if let Some(secondary) = pair.secondary {
            self.unchain_soulbound(&pair, secondary);
        }
    }

    fn unchain_soulbound(&mut self, pair: &SoulbindPair, on: Entity) {
        self.remove_stat_modifiers_where(on, RemovalReason::Expired, |modifier| {
            modifier.kind.effect_id() == Ef::SOULBIND && modifier.source == Some(pair.caster)
        });
    }

    /// The step a soulbound unit takes from `from` towards `to`: the chain slows whoever walks
    /// away from his partner the further they are apart, down to nothing at its full length.
    pub(super) fn soulbound_step(&self, unit: Entity, from: Vec2, to: Vec2, step: Fixed) -> Fixed {
        let Some((pair, partner)) = self.soulbind_of(unit) else {
            return step;
        };
        let Some(at) = self.pos(partner) else {
            return step;
        };
        let along = |axis: fn(Vec2) -> Fixed| {
            (i64::from((axis(to) - axis(from)).raw) * i64::from((axis(from) - axis(at)).raw)) >> 16
        };
        if along(|at| at.x) + along(|at| at.y) <= 0 {
            return step;
        }
        let length = r::units(
            self.lv_int(
                pair.caster,
                &GRIMSTROKE_SOUL_CHAIN_V.chain_latch_radius,
                usize::from(pair.level),
            ) - SOULBIND_SLACK,
        );
        let gap = Fixed {
            raw: isqrt64(from.distance_squared(at)) as i32,
        };
        let left = (length - gap).max(Fixed::ZERO);
        step.min(dotaoss_core::per_tick(left) * Fixed::from_int(SOULBIND_PACE))
    }

    /// The bound pair `unit` is of, and whom it binds him to.
    fn soulbind_of(&self, unit: Entity) -> Option<(SoulbindPair, Entity)> {
        self.grimstroke.soulbinds.iter().find_map(|&pair| {
            let secondary = pair.secondary?;
            if pair.primary == unit {
                Some((pair, secondary))
            } else {
                (secondary == unit).then_some((pair, pair.primary))
            }
        })
    }

    /// What Grimstroke's talent makes of a blow amplified by `bp`: whatever an ability or an item
    /// of his side deals a unit in Soulbind is raised, whether the cast was repeated or not
    /// (measured on build 7029).
    pub(super) fn raised_by_soulbind(&self, blow: &crate::game::Hit, bp: i32) -> i32 {
        if blow.attack || blow.inflictor.is_none() {
            return bp;
        }
        let bonus_pct = self
            .grimstroke
            .soulbinds
            .iter()
            .filter(|pair| pair.primary == blow.target || pair.secondary == Some(blow.target))
            .map(|pair| pair.bonus_reflect_pct)
            .max()
            .unwrap_or(0);
        (i64::from(bp) * i64::from(100 + bonus_pct) / 100) as i32
    }

    fn find_soulbind_partner(
        &self,
        caster: Entity,
        primary: Entity,
        center: Vec2,
        latch_radius: i32,
    ) -> Option<Entity> {
        self.enemy_area_targets(caster, center, crate::game::Radius::aoe(latch_radius), true)
            .into_iter()
            .filter(|&e| {
                e != primary
                    && self.is_non_illusion_hero(e)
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
        self.item_wave_c.reflecting
            || self.grimstroke.soulbound_copy.is_some()
            || self.planar_item_redirect
            || self.cast_origin.is_some()
    }

    fn soulbind_copy_target(&self, caster: Entity, target: Target) -> Option<(Target, u8)> {
        if self.grimstroke.soulbound_copy.is_some() {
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
            .then(|| {
                // The talent raises it on the partner as it does on the target.
                (Target::Unit(wire_id(partner)), 0)
            })
        })
    }

    pub(super) fn maybe_duplicate_soulbind_ability(
        &mut self,
        caster: Entity,
        ability: Ab,
        level: u8,
        target: Target,
    ) {
        let Some(def) = dotaoss_core::ability_def(ability) else {
            return;
        };
        if matches!(ability, Ab::SOULBIND | Ab::MARCI_REBOUND)
            || !(def.aim == dotaoss_proto::Aim::Unit || def.point_or_unit())
        {
            return;
        }
        self.with_soulbind_copy(caster, target, |world, partner| {
            if let Some(shield) = world.block_aimed_ability(caster, def, partner, false) {
                if let Some(reflection) = shield.reflection {
                    world.reflect_ability(caster, ability, level, partner, reflection);
                }
                if !shield.blocked {
                    world.cast_soulbound_ability(caster, ability, level, partner);
                }
            }
        });
    }

    pub(super) fn with_soulbind_copy(
        &mut self,
        caster: Entity,
        target: Target,
        cast: impl FnOnce(&mut Self, Target),
    ) {
        let Some((partner, bonus_pct)) = self.soulbind_copy_target(caster, target) else {
            return;
        };
        self.within_soulbound_copy(caster, bonus_pct, |world| cast(world, partner));
    }

    /// Runs `run` as the copy of `caster`'s spell on a bound partner.
    fn within_soulbound_copy(
        &mut self,
        caster: Entity,
        bonus_pct: u8,
        run: impl FnOnce(&mut Self),
    ) {
        let queued = self.hits.len();
        let around = self.grimstroke.soulbound_copy.replace((caster, bonus_pct));
        run(self);
        self.bind_cast_into_hits(queued);
        self.grimstroke.soulbound_copy = around;
    }

    /// Runs the landing of what `caster` threw as part of a cast of `origin`, so that the blows
    /// and effects it leaves are bound as those of the cast itself, and of no other that is running.
    pub(super) fn within_cast_of(
        &mut self,
        caster: Entity,
        inflictor: Inflictor,
        origin: CastOrigin,
        run: impl FnOnce(&mut Self),
    ) {
        let echo = self.cast_origin.take();
        let copy = self.grimstroke.soulbound_copy.take();
        match (origin, inflictor) {
            (CastOrigin::Soulbound { bonus_pct }, _) => {
                self.within_soulbound_copy(caster, bonus_pct, run);
            }
            (CastOrigin::Echo { .. }, Inflictor::Ability(ability)) => {
                self.with_cast_origin(caster, ability, origin, |world| {
                    let queued = world.hits.len();
                    run(world);
                    world.bind_cast_into_hits(queued);
                });
            }
            _ => run(self),
        }
        self.cast_origin = echo;
        self.grimstroke.soulbound_copy = copy;
    }

    fn remove_phantom_debuff(&mut self, target: Entity, owner: Entity) {
        self.remove_stat_modifiers_where(target, RemovalReason::Expired, |h| {
            h.kind.effect_id() == Ef::PHANTOMS_EMBRACE_DEBUFF && h.source == Some(owner)
        });
    }

    /// Advances Stroke of Fate waves, Phantom's Embrace phantoms, Ink Swell buffs, and Soulbind
    /// tethers each tick.
    #[inline(never)]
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
        let bend = if traveled < wave.aim_distance {
            let way = Fixed::from_ratio(traveled.raw, wave.aim_distance.raw);
            wave.curve * way * (Fixed::ONE - way) * Fixed::from_int(4)
        } else {
            Fixed::ZERO
        };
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
        if self.is_non_illusion_hero(victim) || self.is_creep_hero(victim) {
            wave.heroes_hit += 1;
        } else {
            wave.creeps_hit += 1;
        }
        let slow = Mk::stat_mod(
            Ef::STROKE_OF_FATE_SLOW,
            StatDelta {
                move_speed_bp: percent_to_bp(-(wave.slow_pct as i16)),
                ..StatDelta::ZERO
            },
            ModFlags::NONE,
        );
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
        );
        self.ensure_stats(victim);
    }

    fn tick_latched_phantom(&mut self, ph: &mut EmbracePhantom, t_pos: Vec2) {
        let lvl = usize::from(ph.level);
        let d = &GRIMSTROKE_INK_CREATURE_V;
        let offset = r::units(self.lv_int(ph.owner, &d.latched_unit_offset, lvl));
        let behind = self.transform.get(ph.target).map_or(t_pos, |target| {
            let back = Angle::from_brads(target.facing.brads().wrapping_add(1 << 15));
            point_ahead(t_pos, back, offset)
        });
        if let Some(tr) = self.transform.get_mut(ph.phantom) {
            tr.step_to(behind);
        }
        ph.ticks_left = ph.ticks_left.saturating_sub(1);
        ph.next_tick_in = ph.next_tick_in.saturating_sub(1);
        if ph.next_tick_in == 0 {
            let interval = self.lv_ticks(ph.owner, &d.tick_interval, lvl).max(1);
            ph.next_tick_in = interval as u16;
            let dps = self.lv_int(ph.owner, &d.damage_per_second, lvl);
            let damage = dps * interval as i32 / r::TICKS_PER_SECOND as i32;
            self.phantom_damage(*ph, damage);
        }
        if ph.ticks_left == 0 {
            self.phantom_damage(*ph, self.lv_int(ph.owner, &d.pop_damage, lvl));
            self.return_phantom(ph, true);
        }
    }

    fn phantom_damage(&mut self, ph: EmbracePhantom, damage: i32) {
        if damage > 0 {
            self.push_late_spell_hit(
                ph.origin,
                Some(ph.owner),
                Ab::PHANTOMS_EMBRACE,
                ph.target,
                damage,
                Dk::Magical,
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
            // Debuff immunity keeps it off, but does not shake it off once it holds on.
            if dead
                || (ph.phase == PhantomPhase::Outbound && self.is_debuff_immune(ph.target))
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
                let speed = &GRIMSTROKE_INK_CREATURE_V.return_projectile_speed;
                if !self.fly_phantom(*ph, to, speed, Fixed::ZERO) {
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
            return true;
        }
        let d = &GRIMSTROKE_INK_CREATURE_V;
        let reach = self.lv_int(ph.owner, &d.latched_unit_offset, usize::from(ph.level));
        if self.fly_phantom(*ph, to, &d.speed, r::units(reach)) {
            self.latch_phantom(ph);
        }
        true
    }

    /// Flies a phantom a tick on, and answers whether it has come within `reach` of `to`.
    fn fly_phantom(&mut self, ph: EmbracePhantom, to: Vec2, speed: &Lv, reach: Fixed) -> bool {
        let speed = self.lv_int(ph.owner, speed, usize::from(ph.level));
        let step = Fixed::from_ratio(speed, r::TICKS_PER_SECOND as i32);
        let Some(tr) = self.transform.get_mut(ph.phantom) else {
            return true;
        };
        tr.step_to(move_towards(tr.pos, to, step));
        tr.pos.within(to, reach)
    }

    fn latch_phantom(&mut self, ph: &mut EmbracePhantom) {
        ph.phase = PhantomPhase::Latched;
        let silence = Mk::state(Ef::PHANTOMS_EMBRACE_DEBUFF, ModFlags::SILENCED);
        // The phantom holds on as long as the silence does: it is resisted once, here, where it latches.
        ph.ticks_left =
            self.resisted_ticks_on(ph.target, Some(ph.owner), silence.kind, ph.ticks_left);
        self.apply_modifier(
            ApplyCtx::fixed(ph.target),
            silence.input(Some(ph.owner), Ab::PHANTOMS_EMBRACE, Some(ph.ticks_left)),
        );
        self.ensure_stats(ph.target);
    }

    pub(super) fn heal_ink_swell_ally(&mut self, blow: &Landed) {
        let crate::game::HitEffect::InkSwellHeal { ally, heal_bp } = blow.effect else {
            return;
        };
        let Some(caster) = blow.source.filter(|_| self.alive(ally)) else {
            return;
        };
        self.heal_from_ability(
            caster,
            ally,
            Ab::INK_SWELL,
            blow.amount(DamageBasis::Raw)
                .ratio(i64::from(heal_bp), i64::from(r::NOMINAL_BP))
                .health(),
        );
    }

    fn ink_swell_damage(&mut self, sw: InkSwellState, victim: Entity, damage: i32) {
        if damage <= 0 {
            return;
        }
        let lvl = usize::from(sw.level);
        let d = &GRIMSTROKE_SPIRIT_WALK_V;
        let bonus = self.lv_int(sw.caster, &d.shard_bonus_damage_pct, lvl);
        let heal = self.lv_int(sw.caster, &d.shard_heal_pct, lvl);
        let heal_bp = if self.is_hero(victim) {
            heal * 100
        } else {
            heal * self.lv_talented(sw.caster, &d.shard_creep_penalty, lvl).0 / 10
        };
        let mut hit = crate::game::Hit::spell_damage(
            Some(sw.caster),
            Some(Inflictor::Ability(Ab::INK_SWELL)),
            victim,
            damage * (100 + bonus) / 100,
            Dk::Magical,
        )
        .with_origin(sw.origin);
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
        let d = &GRIMSTROKE_SPIRIT_WALK_V;
        let radius = self.lv_int(sw.caster, &d.radius, lvl);
        let enemies =
            self.enemy_area_targets(sw.caster, center, crate::game::Radius::aoe(radius), true);
        let threshold = self
            .lv_ticks(sw.caster, &d.max_threshold_duration, lvl)
            .max(1);
        if sw.next_tick_in == 0 {
            let interval = self.lv_ticks(sw.caster, &d.tick_rate, lvl).max(1);
            sw.next_tick_in = interval as u16;
            if enemies.iter().any(|&victim| self.is_hero(victim)) {
                sw.charge_ticks = (sw.charge_ticks + interval).min(threshold);
            }
            for &victim in &enemies {
                self.ink_swell_damage(*sw, victim, self.lv_int(sw.caster, &d.damage_per_tick, lvl));
            }
        }
        if sw.remaining_ticks == 0 {
            self.remove_modifiers_where(sw.target, RemovalReason::Expired, |h| {
                h.kind.effect_id() == Ef::INK_SWELL_BUFF
            });
            self.explode_ink_swell(*sw, &enemies, threshold);
            return false;
        }
        true
    }

    fn explode_ink_swell(&mut self, sw: InkSwellState, enemies: &[Entity], threshold: u32) {
        let lvl = usize::from(sw.level);
        let d = &GRIMSTROKE_SPIRIT_WALK_V;
        let damage =
            self.lv_int(sw.caster, &d.max_damage, lvl) * sw.charge_ticks as i32 / threshold as i32;
        let stun = self.lv_ticks(sw.caster, &d.max_stun, lvl) * sw.charge_ticks / threshold;
        for &victim in enemies {
            if stun > 0 {
                self.apply_ability_stat_mod(
                    victim,
                    Mk::Stunned,
                    Some(sw.caster),
                    Ab::INK_SWELL,
                    Some(stun),
                );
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
        let d = &GRIMSTROKE_SOUL_CHAIN_V;
        let lvl = usize::from(pair.level);
        let radius = self.lv_int(pair.caster, &d.chain_latch_radius, lvl);
        let max_gap = r::units(radius)
            .mul_ratio(self.lv(pair.caster, &d.leash_limit_multiplier, lvl).0, 1000);
        if let Some(secondary) = pair.secondary {
            if self.alive(secondary)
                && !self.is_out_of_world(secondary)
                && !self.is_out_of_world(pair.primary)
                && (self.pos(secondary)).is_some_and(|other| primary.within(other, max_gap))
            {
                return true;
            }
            self.unchain_soulbound(pair, secondary);
            pair.secondary = None;
        }
        if !self.is_out_of_world(pair.primary) {
            self.bind_soulbind_partner(pair, primary, radius);
        }
        true
    }

    #[inline(never)]
    pub(crate) fn on_damage_grimstroke(&mut self, blow: &Landed) {
        self.heal_ink_swell_ally(blow);
        // Only what his abilities deal leaves a trail: no attack, no item, and no cast without
        // damage does (measured on build 7029).
        if blow.is_ability_damage()
            && !blow.attack
            && blow.amount > 0
            && !blow.removal
            && let Some(by) = blow.source
        {
            self.apply_ink_trail(by, blow.target);
        }
    }

    /// Cleans up Grimstroke runtime state across Death, Reincarnation, Reset, and Despawn.
    #[inline(never)]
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
                aim_distance: Fixed::from_int(1300),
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
                origin: CastOrigin::Soulbound { bonus_pct: 25 },
            }],
            swells: vec![InkSwellState {
                caster,
                target,
                level: 3,
                remaining_ticks: 25,
                next_tick_in: 4,
                charge_ticks: 24,
                origin: CastOrigin::Primary,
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
            soulbound_copy: None,
            reflected_dark_portrait: false,
        }
    }
}
