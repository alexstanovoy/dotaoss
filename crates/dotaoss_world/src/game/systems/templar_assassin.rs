//! Templar Assassin (`npc_dota_hero_templar_assassin`):
//! - Q — Refraction (`templar_assassin_refraction`)
//! - W — Meld (`templar_assassin_meld`)
//! - E — Psi Blades (`templar_assassin_psi_blades`)
//! - D — Trap (`templar_assassin_trap`, linked sub-ability of Psionic Trap)
//! - F (Scepter) — Psionic Projection (`templar_assassin_trap_teleport`)
//! - R — Psionic Trap (`templar_assassin_psionic_trap`)
//! - Innate — Inner Peace (`templar_assassin_inner_peace`)

use dotaoss_core::heroes::templar_assassin::PSIONIC_TRAP_UNIT;
use dotaoss_core::{
    BarrierKind, Control, Dispel as CoreDispel, Laying, ModFlags, ModifierKind as Mk, StatDelta,
    rules as r,
};
use dotaoss_proto::{
    AbilityId as Ab, DamageKind as Dk, EffectId as Ef, Fixed, RelocationCause, Target, UnitKind,
    Vec2,
};

use super::cadence::period_of;
use super::hitting::DamageBasis;
use crate::engine::{Entity, Fnv, Specimen, StateHash};
use crate::game::carriers::Carrier;
use crate::game::{
    AbilityBook, AbilityState, Dispel, DispelPower, HitEffect, Landed, RemovalReason, World,
};
use dotaoss_core::heroes::templar_assassin::data::{
    TEMPLAR_ASSASSIN_INNER_PEACE_V, TEMPLAR_ASSASSIN_MELD_V, TEMPLAR_ASSASSIN_PSI_BLADES_V,
    TEMPLAR_ASSASSIN_PSIONIC_TRAP_V, TEMPLAR_ASSASSIN_REFRACTION_V,
    TEMPLAR_ASSASSIN_TRAP_TELEPORT_V,
};

/// Hard global cap on active Psionic Traps across all owners.
pub(crate) const MAX_PSIONIC_TRAPS: usize = 64;

/// Active Psionic Trap ward tracked by [`TemplarAssassinState`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Specimen)]
pub struct PsionicTrapEntry {
    pub unit: Entity,
    pub owner: Entity,
    pub pos: Vec2,
    pub level: u8,
    pub age_ticks: u16,
    pub faded: bool,
}

/// Stationary anchor for an active Meld buff.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Specimen)]
pub struct MeldAnchor {
    pub unit: Entity,
    pub pos: Vec2,
}

/// Per-unit stationary timer for the Inner Peace innate.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Specimen)]
pub struct MeditationState {
    pub unit: Entity,
    pub pos: Vec2,
    pub still_ticks: u16,
}

/// Active Psionic Projection channel target.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Specimen)]
pub struct ProjectionChannel {
    pub caster: Entity,
    pub trap: Entity,
}

/// Runtime state for Templar Assassin abilities. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen)]
pub struct TemplarAssassinState {
    pub traps: Vec<PsionicTrapEntry>,
    pub meld_anchors: Vec<MeldAnchor>,
    pub meditations: Vec<MeditationState>,
    pub projections: Vec<ProjectionChannel>,
}

impl TemplarAssassinState {
    pub fn is_idle(&self) -> bool {
        let Self {
            traps,
            meld_anchors,
            meditations,
            projections,
        } = self;
        traps.is_empty()
            && meld_anchors.is_empty()
            && meditations.is_empty()
            && projections.is_empty()
    }
}

impl StateHash for TemplarAssassinState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if self.traps.is_empty()
            && self.meld_anchors.is_empty()
            && self.meditations.is_empty()
            && self.projections.is_empty()
        {
            return;
        }
        fnv.u8(0x7a);
        (self.traps.len() as u32).state_hash(fnv);
        for t in &self.traps {
            t.unit.state_hash(fnv);
            t.owner.state_hash(fnv);
            t.pos.state_hash(fnv);
            t.level.state_hash(fnv);
            t.age_ticks.state_hash(fnv);
            t.faded.state_hash(fnv);
        }
        (self.meld_anchors.len() as u32).state_hash(fnv);
        for m in &self.meld_anchors {
            m.unit.state_hash(fnv);
            m.pos.state_hash(fnv);
        }
        (self.meditations.len() as u32).state_hash(fnv);
        for m in &self.meditations {
            m.unit.state_hash(fnv);
            m.pos.state_hash(fnv);
            m.still_ticks.state_hash(fnv);
        }
        (self.projections.len() as u32).state_hash(fnv);
        for p in &self.projections {
            p.caster.state_hash(fnv);
            p.trap.state_hash(fnv);
        }
    }
}

fn dist_sq_i64(a: Vec2, b: Vec2) -> i64 {
    let dx = i64::from(a.x.raw) - i64::from(b.x.raw);
    let dy = i64::from(a.y.raw) - i64::from(b.y.raw);
    dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy))
}

impl World {
    /// Whether `unit` currently has Shard-enabled `cast_while_disabled` on Refraction.
    pub(crate) fn can_cast_refraction_while_disabled(&self, unit: Entity, id: Ab) -> bool {
        if id != Ab::REFRACTION {
            return false;
        }
        let lvl = self.carried_level(unit, Ab::REFRACTION);
        if lvl == 0 {
            return false;
        }
        self.lv_int(
            unit,
            &TEMPLAR_ASSASSIN_REFRACTION_V.cast_while_disabled,
            usize::from(lvl - 1).min(3),
        ) > 0
    }

    /// Refraction grants separate damage barriers and bonus attack damage charges.
    pub(crate) fn cast_refraction(&mut self, caster: Entity, lvl: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let d = &TEMPLAR_ASSASSIN_REFRACTION_V;
        let stacks = self
            .lv_int(caster, &d.instances, lvl)
            .clamp(1, u16::MAX.into()) as u16;
        let shield = self.lv_int(caster, &d.shield_per_instance, lvl);
        let dur = self.lv_ticks(caster, &d.duration, lvl);
        if self.lv_int(caster, &d.dispels, lvl) > 0 {
            self.dispel(caster, Dispel::Debuffs, DispelPower::Basic);
        }
        self.remove_modifiers_where(caster, RemovalReason::Replaced, |h| {
            h.kind.effect_id() == Ef::REFRACTION_ABSORB
        });
        if shield > 0 {
            for _ in 0..stacks {
                self.apply_ability_mod(
                    caster,
                    Mk::Barrier {
                        effect: Ef::REFRACTION_ABSORB,
                        dispel: CoreDispel::No,
                        kind: BarrierKind::All,
                        remaining: shield,
                    },
                    Some(caster),
                    Ab::REFRACTION,
                    Some(dur),
                );
            }
        }
        self.apply_ability_stat_mod(
            caster,
            Mk::stacks_mod(
                Ef::REFRACTION_DAMAGE,
                CoreDispel::No,
                stacks,
                stacks,
                StatDelta::ZERO,
            ),
            Some(caster),
            Ab::REFRACTION,
            Some(dur),
        );
        true
    }

    /// W — Meld: stationary invisibility that breaks on movement, cast, or attack.
    pub(crate) fn cast_meld(&mut self, caster: Entity, lvl: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let Some(pos) = self.pos(caster) else {
            return false;
        };
        // Meld stops movement and attack orders (`DONT_RESUME_MOVEMENT | DONT_RESUME_ATTACK`).
        self.set_order(caster, crate::game::UnitOrder::Idle);
        self.apply_ability_mod(
            caster,
            Mk::stat_mod(
                Ef::MELD,
                self.laid_stat(Ef::MELD, caster, lvl).delta,
                ModFlags::NONE,
            ),
            Some(caster),
            Ab::MELD,
            None,
        );
        if let Some(a) = self
            .templar_assassin
            .meld_anchors
            .iter_mut()
            .find(|a| a.unit == caster)
        {
            a.pos = pos;
        } else {
            self.templar_assassin
                .meld_anchors
                .push(MeldAnchor { unit: caster, pos });
        }
        self.ensure_stats(caster);
        true
    }

    /// Removes active Meld buff and anchor when broken by movement, cast, or death.
    pub(crate) fn break_meld(&mut self, unit: Entity) {
        let had = self
            .modifiers
            .get(unit)
            .is_some_and(|m| m.active().any(|h| h.kind.effect_id() == Ef::MELD));
        if had {
            self.remove_modifiers_where(unit, crate::game::RemovalReason::Consumed, |h| {
                h.kind.effect_id() == Ef::MELD
            });
            self.templar_assassin
                .meld_anchors
                .retain(|a| a.unit != unit);
            self.ensure_stats(unit);
        }
    }

    /// Consumes active Meld on attack launch and returns the Meld strike `HitEffect` if Meld was worn.
    pub(crate) fn consume_meld_on_attack(&mut self, attacker: Entity) -> Option<HitEffect> {
        let wearing = self
            .modifiers
            .get(attacker)
            .is_some_and(|m| m.active().any(|h| h.kind.effect_id() == Ef::MELD));
        if !wearing {
            return None;
        }
        self.break_meld(attacker);
        let lvl = usize::from(self.carried_level(attacker, Ab::MELD).max(1) - 1).min(3);
        let d = &TEMPLAR_ASSASSIN_MELD_V;
        let bonus_damage = self.lv_int(attacker, &d.bonus_damage, lvl);
        let armor_red = self.lv_int(attacker, &d.bonus_armor, lvl).abs();
        let debuff_ticks = self
            .lv_ticks(attacker, &d.debuff_duration, lvl)
            .min(u32::from(u16::MAX)) as u16;
        let bash_ticks = self
            .lv_ticks(attacker, &d.bash_duration, lvl)
            .min(u32::from(u16::MAX)) as u16;
        Some(HitEffect::Meld {
            bonus_damage,
            armor_reduction: armor_red.min(i32::from(i16::MAX)) as i16,
            debuff_ticks,
            bash_ticks,
        })
    }

    /// R — Psionic Trap: spawns a charging invisible trap ward at target point, enforcing per-owner cap.
    pub(crate) fn cast_psionic_trap(&mut self, caster: Entity, lvl: usize, target: Target) -> bool {
        let range = self.ability_cast_range(caster, Ab::PSIONIC_TRAP, (lvl + 1) as u8, false);
        let Some((_from, to, _side)) =
            self.validate_point_cast(caster, Ab::PSIONIC_TRAP, target, Some(range))
        else {
            return false;
        };
        let d = &TEMPLAR_ASSASSIN_PSIONIC_TRAP_V;
        let max_traps = self.lv_int(caster, &d.max_traps, lvl).max(1) as usize;

        let unit = self.spawn_timed_summon(
            caster,
            Ab::PSIONIC_TRAP,
            &PSIONIC_TRAP_UNIT,
            to,
            0,
            None,
            max_traps,
        );
        if self.templar_assassin.traps.len() >= MAX_PSIONIC_TRAPS {
            self.despawn(self.templar_assassin.traps[0].unit);
        }
        self.give_orders(unit);
        self.abilities.insert(
            unit,
            AbilityBook {
                slots: vec![AbilityState {
                    id: Ab::PSIONIC_TRAP_SPRING,
                    level: (lvl + 1) as u8,
                    cooldown: 0,
                    auto_cast: false,
                }],
                ..AbilityBook::default()
            },
        );
        self.set_trap_faded(unit, caster, false);
        self.templar_assassin.traps.push(PsionicTrapEntry {
            unit,
            owner: caster,
            pos: to,
            level: (lvl + 1) as u8,
            age_ticks: 0,
            faded: false,
        });
        true
    }

    fn set_trap_faded(&mut self, unit: Entity, owner: Entity, faded: bool) {
        self.apply_ability_stat_mod(
            unit,
            Mk::state(
                Ef::PSIONIC_TRAP_UNIT,
                if faded {
                    ModFlags::INVISIBLE
                } else {
                    ModFlags::NONE
                },
            ),
            Some(owner),
            Ab::PSIONIC_TRAP,
            None,
        );
    }

    pub(super) fn is_psionic_trap(&self, unit: Entity) -> bool {
        self.templar_assassin
            .traps
            .iter()
            .any(|trap| trap.unit == unit)
    }

    fn nearest_psionic_trap(&self, owner: Entity, at: Vec2) -> Option<PsionicTrapEntry> {
        self.templar_assassin
            .traps
            .iter()
            .copied()
            .filter(|trap| trap.owner == owner && self.alive(trap.unit))
            .min_by_key(|trap| dist_sq_i64(at, trap.pos))
    }

    /// Springs the selected trap or the closest owned trap to the aim point.
    pub(crate) fn cast_psionic_trap_spring(&mut self, caster: Entity, target: Target) -> bool {
        let trap = self
            .templar_assassin
            .traps
            .iter()
            .copied()
            .find(|trap| trap.unit == caster);
        let trap = trap.or_else(|| {
            let at = match target {
                Target::Pos(at) if self.psionic_trap_alt_cast(caster) => at,
                Target::None => self.pos(caster)?,
                _ => return None,
            };
            self.nearest_psionic_trap(caster, at)
        });
        if let Some(trap) = trap {
            self.spring_psionic_trap(trap, false);
        }
        trap.is_some()
    }

    fn psionic_trap_alt_cast(&self, caster: Entity) -> bool {
        self.abilities.get(caster).is_some_and(|book| {
            book.slots
                .iter()
                .any(|slot| slot.id == Ab::PSIONIC_TRAP_SPRING && slot.auto_cast)
        })
    }

    fn spring_psionic_trap(&mut self, trap: PsionicTrapEntry, projection: bool) {
        self.despawn(trap.unit);
        let owner = trap.owner;
        let lvl = usize::from(trap.level.saturating_sub(1)).min(2);
        let d = &TEMPLAR_ASSASSIN_PSIONIC_TRAP_V;
        let radius = self.lv_int(owner, &d.trap_radius, lvl);
        let (slow_dot, duration, silence) = self.charged_trap_effect(trap, lvl, projection);
        let extra = if projection {
            self.lv_int(owner, &TEMPLAR_ASSASSIN_TRAP_TELEPORT_V.extra_damage, 0)
        } else {
            0
        };
        for victim in
            self.enemy_area_targets(owner, trap.pos, crate::game::Radius::aoe(radius), true)
        {
            self.apply_ability_mod(
                victim,
                slow_dot,
                Some(owner),
                Ab::PSIONIC_TRAP,
                Some(duration),
            );
            if silence > 0 {
                self.apply_ability_mod(
                    victim,
                    Mk::Control {
                        control: Control::Silence,
                        effect: Ef::SILENCED,
                    },
                    Some(owner),
                    Ab::PSIONIC_TRAP,
                    Some(silence),
                );
            }
            if extra > 0 {
                self.push_spell_hit(
                    Some(owner),
                    Ab::PSIONIC_PROJECTION,
                    victim,
                    extra,
                    Dk::Magical,
                );
            }
            self.ensure_stats(victim);
        }
    }

    fn charged_trap_effect(
        &self,
        trap: PsionicTrapEntry,
        lvl: usize,
        projection: bool,
    ) -> (dotaoss_core::DeltaModifier, u32, u32) {
        let owner = trap.owner;
        let d = &TEMPLAR_ASSASSIN_PSIONIC_TRAP_V;
        let duration = self.lv_ticks(owner, &d.trap_duration, lvl).max(1);
        let interval = self.lv_ticks(owner, &d.damage_tick_rate, lvl).max(1);
        let max_charge = self
            .lv_ticks(owner, &d.trap_max_charge_duration, lvl)
            .max(1);
        let charge = if projection {
            max_charge
        } else {
            u32::from(trap.age_ticks).min(max_charge)
        };
        let slow = {
            let values = self.caster_values(owner);
            let laying = Laying::new(lvl, &values).with_age(charge, max_charge);
            Self::effect_stat(Ef::PSIONIC_TRAP_SLOW, &laying).delta
        };
        let damage = if charge == max_charge {
            self.lv_int(owner, &d.trap_bonus_damage, lvl) / (duration / interval).max(1) as i32
        } else {
            0
        };
        let min_silence = self.lv_ticks(owner, &d.min_silence_duration, lvl);
        let max_silence = self.lv_ticks(owner, &d.max_silence_duration, lvl);
        let silence = min_silence + max_silence.saturating_sub(min_silence) * charge / max_charge;
        let slow_dot = Mk::periodic(
            Ef::PSIONIC_TRAP_SLOW,
            period_of(interval),
            damage,
            Dk::Magical,
            false,
            true,
            self.tick,
            dotaoss_core::PeriodicStats::of(slow),
            ModFlags::NONE,
        );
        (slow_dot, duration, silence)
    }

    /// F (Scepter) — Psionic Projection: begins channeling to teleport to the closest trap to `target`.
    pub(crate) fn psionic_projection_begins(
        &mut self,
        caster: Entity,
        target: Target,
    ) -> Option<crate::game::CooldownAdjust> {
        if !self.alive(caster)
            || !self.has_scepter(caster)
            || self.rooted(caster)
            || self.leashed(caster)
        {
            return None;
        }
        let aim = match target {
            Target::Pos(p) => p,
            Target::Unit(id) => self.of_wire(id).and_then(|u| self.pos(u))?,
            Target::None => self.pos(caster)?,
            _ => return None,
        };
        let trap = self.nearest_psionic_trap(caster, aim)?.unit;
        self.templar_assassin
            .projections
            .retain(|p| p.caster != caster);
        self.templar_assassin
            .projections
            .push(ProjectionChannel { caster, trap });
        Some(crate::game::CooldownAdjust::None)
    }

    /// Per-tick channel check for Psionic Projection: aborts if rooted, leashed, or target trap is gone.
    pub(crate) fn psionic_projection_holds(&mut self, caster: Entity, _target: Target) -> bool {
        !self.rooted(caster)
            && !self.leashed(caster)
            && self
                .templar_assassin
                .projections
                .iter()
                .find(|p| p.caster == caster)
                .is_some_and(|p| self.alive(p.trap))
    }

    /// Cancels an interrupted Psionic Projection channel.
    pub(crate) fn psionic_projection_cancels(&mut self, caster: Entity, _target: Target) {
        self.templar_assassin
            .projections
            .retain(|p| p.caster != caster);
    }

    /// Completes Psionic Projection: teleports caster to the trap via `resolve_landing_for` and springs it.
    pub(crate) fn psionic_projection_completes(&mut self, caster: Entity, _target: Target) {
        let Some(pos_idx) = self
            .templar_assassin
            .projections
            .iter()
            .position(|p| p.caster == caster)
        else {
            return;
        };
        let proj = self.templar_assassin.projections.remove(pos_idx);
        let Some(trap) = self
            .templar_assassin
            .traps
            .iter()
            .copied()
            .find(|t| t.unit == proj.trap && self.alive(t.unit))
        else {
            return;
        };
        let landing = self.resolve_landing_for(caster, trap.pos);
        self.place_unit(caster, landing.at, RelocationCause::Teleport);
        let arrived = self.pos(caster);
        let mut anchors = self.templar_assassin.meld_anchors.iter_mut();
        if let (Some(anchor), Some(at)) = (anchors.find(|anchor| anchor.unit == caster), arrived) {
            // The Projection takes a melded caster along.
            *anchor = MeldAnchor {
                unit: caster,
                pos: at,
            };
        }
        self.disjoint(caster);
        self.spring_psionic_trap(trap, true);
    }

    pub(crate) fn on_attack_landed_templar_assassin(
        &mut self,
        by: Entity,
        on: Entity,
        blow: &Landed,
    ) {
        if !self.wears_illusion(by) && self.foes(by, on) {
            self.consume_refraction_damage(by);
        }
        self.spill_psi_blades(by, on, blow);
    }

    fn consume_refraction_damage(&mut self, unit: Entity) {
        let Some(mods) = self.modifiers.get_mut(unit) else {
            return;
        };
        for held in mods.iter_mut() {
            if held.ticks_left == Some(0) {
                continue;
            }
            if let Mk::Stacks {
                effect: Ef::REFRACTION_DAMAGE,
                stacks,
                ..
            } = &mut held.kind
                && *stacks > 0
            {
                *stacks -= 1;
                if *stacks == 0 {
                    held.ticks_left = crate::game::OptTicks::some(0);
                }
                self.ensure_stats(unit);
                return;
            }
        }
    }

    fn spill_psi_blades(&mut self, by: Entity, on: Entity, blow: &Landed) {
        let level = self.carried_level(by, Ab::PSI_BLADES);
        if level == 0 || !self.passive_active(by, Ab::PSI_BLADES) || !self.accepts_psi_blades(on) {
            return;
        }
        let (Some(from), Some(at)) = (self.pos(by), self.pos(on)) else {
            return;
        };
        let idx = usize::from(level - 1).min(3);
        let data = &TEMPLAR_ASSASSIN_PSI_BLADES_V;
        let range = r::units(self.lv_int(by, &data.attack_spill_range, idx));
        let width = Fixed::from_ratio(self.lv_aoe(by, &data.attack_spill_width, idx), 2);
        let pct = self.lv_int(by, &data.attack_spill_pct, idx);
        let meld = if self.foes(by, on) && self.lv_int(by, &data.meld_strike_spills, idx) > 0 {
            blow.effect
        } else {
            HitEffect::None
        };
        let mut dealt = blow.amount(DamageBasis::AfterMitigation);
        if let HitEffect::Meld { bonus_damage, .. } = meld {
            // The bonus lands beside the blow, against the same armor.
            let blow_raw = blow.dealt_damage.floor().max(1);
            dealt = dealt.ratio(
                i64::from(blow_raw) + i64::from(bonus_damage),
                blow_raw.into(),
            );
        }
        // Every victim on the spill line takes the same share of what the target took.
        let damage = dealt.percent(pct).health();
        if damage <= dotaoss_proto::Fixed::ZERO {
            return;
        }
        for victim in self.psi_blades_victims(by, on, at, at - from, range, width) {
            if let HitEffect::Meld {
                armor_reduction,
                debuff_ticks,
                bash_ticks,
                ..
            } = meld
            {
                self.apply_ability_stat_mod(
                    victim,
                    meld_armor(armor_reduction),
                    Some(by),
                    Ab::MELD,
                    Some(u32::from(debuff_ticks)),
                );
                if bash_ticks > 0 {
                    self.apply_ability_stat_mod(
                        victim,
                        Mk::Stunned,
                        Some(by),
                        Ab::MELD,
                        Some(u32::from(bash_ticks)),
                    );
                }
            }
            self.hits.push_back(
                crate::game::Hit::spell_damage(
                    Some(by),
                    Some(dotaoss_proto::Inflictor::Ability(Ab::PSI_BLADES)),
                    victim,
                    damage,
                    Dk::Pure,
                )
                .unamplified()
                .with_pierces_immunity(true),
            );
        }
    }

    fn accepts_psi_blades(&self, unit: Entity) -> bool {
        self.kind.get(unit).is_some_and(|&kind| {
            !dotaoss_core::kind_def(kind).structure
                && !matches!(kind, UnitKind::Ward | UnitKind::Courier)
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn psi_blades_victims(
        &self,
        by: Entity,
        on: Entity,
        at: Vec2,
        axis: Vec2,
        range: Fixed,
        width: Fixed,
    ) -> Vec<Entity> {
        let len = i128::from(dotaoss_core::isqrt64(axis.length_squared()));
        if len == 0 {
            return Vec::new();
        }
        let (x, y) = (i128::from(axis.x.raw), i128::from(axis.y.raw));
        let mut victims: Vec<_> = self
            .entities
            .iter()
            .filter_map(|victim| {
                if victim == on
                    || !self.foes(by, victim)
                    || !self.alive(victim)
                    || !self.accepts_psi_blades(victim)
                    || self
                        .stats
                        .get(victim)
                        .is_none_or(|s| s.out_of_world || s.invulnerable)
                {
                    return None;
                }
                let position = self.pos(victim)?;
                let offset = position - at;
                let (ox, oy) = (i128::from(offset.x.raw), i128::from(offset.y.raw));
                let along = ox * x + oy * y;
                let aside = (ox * y - oy * x).abs();
                (along > 0
                    && along <= i128::from(range.raw) * len
                    && aside <= i128::from(width.raw) * len)
                    .then_some((dist_sq_i64(at, position), victim))
            })
            .collect();
        victims.sort_unstable();
        victims.into_iter().map(|(_, victim)| victim).collect()
    }

    #[inline(never)]
    pub(crate) fn tick_templar_assassin(&mut self) {
        self.tick_psionic_traps();
        let moved: Vec<_> = self
            .templar_assassin
            .meld_anchors
            .iter()
            .filter_map(|anchor| {
                (!self.alive(anchor.unit) || self.pos(anchor.unit) != Some(anchor.pos))
                    .then_some(anchor.unit)
            })
            .collect();
        for unit in moved {
            self.break_meld(unit);
        }
        self.tick_inner_peace();
    }

    fn tick_psionic_traps(&mut self) {
        let mut traps = std::mem::take(&mut self.templar_assassin.traps);
        for trap in &mut traps {
            trap.age_ticks = trap.age_ticks.saturating_add(1);
            if !trap.faded
                && u32::from(trap.age_ticks)
                    >= self.lv_ticks(
                        trap.owner,
                        &TEMPLAR_ASSASSIN_PSIONIC_TRAP_V.trap_fade_time,
                        usize::from(trap.level.saturating_sub(1)).min(2),
                    )
            {
                trap.faded = true;
                self.set_trap_faded(trap.unit, trap.owner, true);
            }
        }
        self.templar_assassin.traps = traps;
    }

    fn tick_inner_peace(&mut self) {
        let carriers = self.snapshot_carrier(Carrier::Ability(Ab::INNER_PEACE), false);
        let units: Vec<_> = carriers
            .iter()
            .copied()
            .filter(|&unit| {
                self.alive(unit)
                    && !self.wears_illusion(unit)
                    && self.carried_level(unit, Ab::INNER_PEACE) > 0
            })
            .collect();
        self.recycle_entity_snapshot(carriers);
        self.templar_assassin
            .meditations
            .retain(|m| units.contains(&m.unit));
        for unit in units {
            let Some(pos) = self.pos(unit) else { continue };
            if !self.passive_active(unit, Ab::INNER_PEACE) {
                self.reset_inner_peace(unit);
                continue;
            }
            let still_ticks = if let Some(m) = self
                .templar_assassin
                .meditations
                .iter_mut()
                .find(|m| m.unit == unit)
            {
                m.still_ticks = if m.pos == pos {
                    m.still_ticks.saturating_add(1)
                } else {
                    0
                };
                m.pos = pos;
                m.still_ticks
            } else {
                self.templar_assassin.meditations.push(MeditationState {
                    unit,
                    pos,
                    still_ticks: 0,
                });
                0
            };
            self.update_inner_peace(unit, u32::from(still_ticks));
        }
    }

    fn update_inner_peace(&mut self, unit: Entity, still_ticks: u32) {
        let delay = self.lv_ticks(
            unit,
            &TEMPLAR_ASSASSIN_INNER_PEACE_V.time_until_meditation,
            0,
        );
        if still_ticks < delay {
            self.clear_inner_peace(unit);
            return;
        }
        let regen = {
            let values = self.caster_values(unit);
            let laying = Laying::new(0, &values).with_age(still_ticks - delay, 0);
            Self::effect_stat(Ef::INNER_PEACE, &laying).delta
        };
        let peace = Mk::stat_mod(Ef::INNER_PEACE, regen, ModFlags::NONE);
        // The regen is the same tick after tick once ramped: putting it on
        // again would only re-derive the meditating unit.
        let held = self.modifiers.get(unit).is_some_and(|on_it| {
            on_it.active().any(|h| {
                h.kind == peace.kind
                    && self.modifiers.delta(h) == peace.delta
                    && h.source == Some(unit)
                    && h.ticks_left.is_none()
            })
        });
        if !held {
            self.apply_ability_mod(unit, peace, Some(unit), Ab::INNER_PEACE, None);
        }
    }

    pub(crate) fn reset_inner_peace(&mut self, unit: Entity) {
        if let Some(m) = self
            .templar_assassin
            .meditations
            .iter_mut()
            .find(|m| m.unit == unit)
        {
            m.still_ticks = 0;
            self.clear_inner_peace(unit);
        }
    }

    fn clear_inner_peace(&mut self, unit: Entity) {
        // Removing marks the unit's stats changed even when nothing goes.
        if self.has_effect(unit, Ef::INNER_PEACE)
            && self.remove_modifiers_where(unit, RemovalReason::Consumed, |h| {
                h.kind.effect_id() == Ef::INNER_PEACE
            }) > 0
        {
            self.ensure_stats(unit);
        }
    }

    /// Lifecycle teardown for Templar Assassin state on Death, Reincarnation, Reset, and Despawn.
    #[inline(never)]
    pub(crate) fn teardown_templar_assassin(&mut self, entity: Entity, full: bool) {
        self.break_meld(entity);
        self.templar_assassin
            .meld_anchors
            .retain(|a| a.unit != entity);
        self.templar_assassin
            .meditations
            .retain(|m| m.unit != entity);
        self.templar_assassin
            .projections
            .retain(|p| p.caster != entity && p.trap != entity);
        self.remove_modifiers_where(entity, crate::game::RemovalReason::Teardown, |h| {
            matches!(
                h.kind.effect_id(),
                Ef::REFRACTION_ABSORB | Ef::REFRACTION_DAMAGE | Ef::MELD | Ef::INNER_PEACE
            )
        });
        self.templar_assassin
            .traps
            .retain(|trap| trap.unit != entity);
        if full {
            let owned: Vec<_> = self
                .templar_assassin
                .traps
                .iter()
                .filter(|trap| trap.owner == entity)
                .map(|trap| trap.unit)
                .collect();
            for unit in owned {
                self.despawn(unit);
            }
        }
    }
}

pub(super) fn meld_armor(reduction: i16) -> dotaoss_core::DeltaModifier {
    let kept = [i32::from(reduction)];
    let laying = Laying::unbonused(0).with_kept(&kept);
    Mk::stat_mod_stackable(
        Ef::MELD_ARMOR,
        World::effect_stat(Ef::MELD_ARMOR, &laying).delta,
        ModFlags::NONE,
    )
}
