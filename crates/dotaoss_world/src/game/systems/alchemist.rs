//! Alchemist (`npc_dota_hero_alchemist`) abilities: Acid Spray, Unstable Concoction & Throw,
//! Corrosive Weaponry, Berserk Potion (Shard), Chemical Rage, and Greevil's Greed (innate).

use dotaoss_core::{
    Dispel as CoreDispel, ModFlags, ModifierKind as Mk, StatDelta, kind_def, rules,
};
use dotaoss_proto::{
    AbilityId as Ab, DamageKind as Dk, EffectId as Ef, Inflictor, Period, Target, UnitKind, Vec2,
};

use super::cadence::period_of;
use crate::engine::{Entity, Specimen, StateHash};
use crate::game::area_scratch::AreaTargets;
use crate::game::{
    Dispel, DispelPower, GoldPool, GroundZone, Modifier, RemovalReason, TrackingProjectile, World,
};
use dotaoss_core::heroes::alchemist::data::{
    ALCHEMIST_ACID_SPRAY_V, ALCHEMIST_BERSERK_POTION_V, ALCHEMIST_CHEMICAL_RAGE_V,
    ALCHEMIST_CORROSIVE_WEAPONRY_V, ALCHEMIST_GOBLINS_GREED_V,
    ALCHEMIST_UNSTABLE_CONCOCTION_THROW_V, ALCHEMIST_UNSTABLE_CONCOCTION_V,
};

const MAX_BREWS: usize = 16;
const MAX_ACID_SPRAYS: usize = 16;

/// Active Acid Spray pulse track paired with its projected [`GroundZone`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct AcidSprayPulse {
    pub owner: Entity,
    pub center: Vec2,
    pub radius: i32,
    pub damage: i32,
    pub armor_tenths: i16,
    pub period: Period,
    pub next_tick_in: u16,
    pub remaining_ticks: u32,
}

/// Active Unstable Concoction brew state for one caster.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ConcoctionBrew {
    pub caster: Entity,
    pub level: u8,
    pub elapsed_ticks: u16,
    pub brew_time_ticks: u16,
    pub explosion_ticks: u16,
}

/// Active Chemical Rage transformation windup before the rage buff applies.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ChemicalRageTransform {
    pub caster: Entity,
    pub level: u8,
    pub ticks_left: u16,
}

/// Match-scoped Alchemist runtime state; emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
#[state_hash(ext = 0x81)]
pub struct AlchemistState {
    pub brews: Vec<ConcoctionBrew>,
    pub acid_sprays: Vec<AcidSprayPulse>,
    pub transforms: Vec<ChemicalRageTransform>,
}

impl AlchemistState {
    pub fn is_idle(&self) -> bool {
        let Self {
            brews,
            acid_sprays,
            transforms,
        } = self;
        brews.is_empty() && acid_sprays.is_empty() && transforms.is_empty()
    }
}
impl World {
    /// Whether `unit` is currently brewing an Unstable Concoction.
    pub(crate) fn is_brewing_concoction(&self, unit: Entity) -> bool {
        self.alchemist.brews.iter().any(|b| b.caster == unit)
    }

    /// Q — Acid Spray: spawns a Physical DoT and non-piercing armor reduction GroundZone.
    pub(crate) fn cast_acid_spray(&mut self, caster: Entity, lvl: usize, target: Target) -> bool {
        let Some((_, to, side)) = self.validate_point_cast(caster, Ab::ACID_SPRAY, target, None)
        else {
            return false;
        };
        let script_radius = self.lv_int(caster, &ALCHEMIST_ACID_SPRAY_V.radius, lvl);
        let duration = self.lv_ticks(caster, &ALCHEMIST_ACID_SPRAY_V.duration, lvl);
        let damage = self.lv_int(caster, &ALCHEMIST_ACID_SPRAY_V.damage, lvl);
        let armor_tenths = self
            .laid_stat(Ef::ACID_SPRAY, caster, lvl)
            .delta
            .armor_tenths;
        let tick_rate = self
            .lv_ticks(caster, &ALCHEMIST_ACID_SPRAY_V.tick_rate, lvl)
            .clamp(1, u32::from(u16::MAX)) as u16;
        self.spawn_ground_zone(GroundZone {
            period: Some(period_of(tick_rate)),
            pierces_bkb: true,
            ..GroundZone::new(caster, side, Ab::ACID_SPRAY, to, script_radius, duration)
        });
        if duration > 0 {
            if self.alchemist.acid_sprays.len() >= MAX_ACID_SPRAYS {
                self.alchemist.acid_sprays.remove(0);
            }
            let spray = AcidSprayPulse {
                owner: caster,
                center: to,
                radius: self.lv_aoe(caster, &ALCHEMIST_ACID_SPRAY_V.radius, lvl),
                damage,
                armor_tenths,
                period: period_of(tick_rate),
                next_tick_in: tick_rate,
                remaining_ticks: duration,
            };
            // It burns at once, before it has taken any armor.
            self.pulse_acid_spray(spray);
            self.alchemist.acid_sprays.push(spray);
        }
        true
    }

    /// W — Unstable Concoction: starts brewing for up to 5.0s (self-detonates at 5.5s).
    pub(crate) fn cast_unstable_concoction(&mut self, caster: Entity, lvl: usize) -> bool {
        if !self.alive(caster) || self.is_brewing_concoction(caster) {
            return false;
        }
        let brew_time = self
            .lv_ticks(caster, &ALCHEMIST_UNSTABLE_CONCOCTION_V.brew_time, lvl)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let explosion = self
            .lv_ticks(caster, &ALCHEMIST_UNSTABLE_CONCOCTION_V.brew_explosion, lvl)
            .clamp(u32::from(brew_time), u32::from(u16::MAX)) as u16;
        if self.alchemist.brews.len() >= MAX_BREWS {
            self.alchemist.brews.remove(0);
        }
        self.alchemist.brews.push(ConcoctionBrew {
            caster,
            level: lvl as u8,
            elapsed_ticks: 0,
            brew_time_ticks: brew_time,
            explosion_ticks: explosion,
        });
        self.apply_ability_stat_mod(
            caster,
            Mk::stat_mod(
                Ef::UNSTABLE_CONCOCTION_BREW,
                self.laid_stat(Ef::UNSTABLE_CONCOCTION_BREW, caster, lvl)
                    .delta,
                ModFlags::NONE,
            ),
            Some(caster),
            Ab::UNSTABLE_CONCOCTION,
            Some(u32::from(explosion).saturating_add(1)),
        );
        true
    }

    /// W sub-ability — Unstable Concoction Throw: launches the brewed flask at an enemy hero.
    pub(crate) fn cast_unstable_concoction_throw(
        &mut self,
        caster: Entity,
        target: Target,
    ) -> bool {
        let Some(idx) = self.alchemist.brews.iter().position(|b| b.caster == caster) else {
            return false;
        };
        let cast =
            self.validate_unit_cast(caster, Ab::UNSTABLE_CONCOCTION_THROW, target, None, false);
        let Some(cast) = cast else {
            return false;
        };
        if self.kind.get(cast.target) != Some(&UnitKind::Hero) {
            return false;
        }
        let brew = self.alchemist.brews.remove(idx);
        self.remove_stat_modifiers_where(caster, RemovalReason::Consumed, |h| {
            h.kind.effect_id() == Ef::UNSTABLE_CONCOCTION_BREW
        });

        let lvl = usize::from(brew.level);
        // Dota 7.42a (build 7029): a thrown flask goes by its own numbers, not by those of the brew.
        let (damage, stun_ticks) = self.brewed_values(
            caster,
            brew,
            [
                &ALCHEMIST_UNSTABLE_CONCOCTION_THROW_V.min_damage,
                &ALCHEMIST_UNSTABLE_CONCOCTION_THROW_V.max_damage,
            ],
            [
                &ALCHEMIST_UNSTABLE_CONCOCTION_THROW_V.min_stun,
                &ALCHEMIST_UNSTABLE_CONCOCTION_THROW_V.max_stun,
            ],
        );
        let speed = self.lv_int(
            caster,
            &ALCHEMIST_UNSTABLE_CONCOCTION_THROW_V.projectile_speed,
            lvl,
        );
        let radius = self.lv_int(
            caster,
            &ALCHEMIST_UNSTABLE_CONCOCTION_THROW_V.midair_explosion_radius,
            lvl,
        );
        let (modifier, ticks) = self.concoction_corrosion(caster, brew);
        self.spawn_spell_projectile(
            caster,
            cast.target,
            Ab::UNSTABLE_CONCOCTION_THROW,
            speed,
            false,
            damage,
            Dk::Physical,
            stun_ticks.clamp(0, u32::from(u16::MAX)) as u16,
            modifier,
            ticks,
            radius,
            false,
            true,
        );
        true
    }

    /// The damage and the stun of a brew as long as it has been brewed, each between its least and
    /// its most.
    fn brewed_values(
        &self,
        caster: Entity,
        brew: ConcoctionBrew,
        damage: [&dotaoss_core::Lv; 2],
        stun: [&dotaoss_core::Lv; 2],
    ) -> (i32, u32) {
        let lvl = usize::from(brew.level);
        let [min_dmg, max_dmg] = damage.map(|value| self.lv_int(caster, value, lvl));
        let [min_stun, max_stun] = stun.map(|value| self.lv_ticks(caster, value, lvl));
        let num = u64::from(brew.elapsed_ticks.min(brew.brew_time_ticks));
        let den = u64::from(brew.brew_time_ticks.max(1));
        let damage = min_dmg + ((i64::from(max_dmg - min_dmg) * num as i64) / den as i64) as i32;
        let stun = min_stun + ((u64::from(max_stun.saturating_sub(min_stun)) * num) / den) as u32;
        (damage, stun)
    }

    fn concoction_corrosion(
        &self,
        caster: Entity,
        brew: ConcoctionBrew,
    ) -> (Option<dotaoss_core::DeltaModifier>, u32) {
        let stacks = u32::from(brew.elapsed_ticks.min(brew.brew_time_ticks))
            .div_ceil(rules::TICKS_PER_SECOND)
            .max(1);
        self.corrosive_weaponry(caster, stacks as u16)
            .map_or((None, 0), |(kind, ticks)| (Some(kind), ticks))
    }

    /// Advances active Unstable Concoction brews, Acid Spray zones, and Chemical Rage transforms.
    #[inline(never)]
    pub(crate) fn tick_alchemist(&mut self) {
        self.tick_greevils_greed();
        self.tick_chemical_rage_transforms();
        self.tick_acid_sprays();
        if self.alchemist.brews.is_empty() {
            return;
        }
        let mut brews = std::mem::take(&mut self.alchemist.brews);
        let mut kept = Vec::with_capacity(brews.len());
        let mut exploded = Vec::new();
        for mut b in brews.drain(..) {
            if !self.alive(b.caster) {
                continue;
            }
            b.elapsed_ticks = b.elapsed_ticks.saturating_add(1);
            if b.elapsed_ticks >= b.explosion_ticks {
                exploded.push(b);
            } else {
                kept.push(b);
            }
        }
        self.alchemist.brews = kept;
        for b in exploded {
            self.detonate_concoction_on_self(b);
        }
    }

    fn tick_acid_sprays(&mut self) {
        if self.alchemist.acid_sprays.is_empty() {
            return;
        }
        let mut sprays = std::mem::take(&mut self.alchemist.acid_sprays);
        let mut kept = Vec::with_capacity(sprays.len());
        for mut spray in sprays.drain(..) {
            if spray.remaining_ticks == 0 {
                continue;
            }
            self.keep_acid_spray_armor(spray);
            if spray.next_tick_in <= 1 {
                self.pulse_acid_spray(spray);
                spray.next_tick_in = spray.period.nearest_ticks().max(1);
            } else {
                spray.next_tick_in -= 1;
            }
            spray.remaining_ticks -= 1;
            if spray.remaining_ticks > 0 {
                kept.push(spray);
            }
        }
        self.alchemist.acid_sprays = kept;
    }

    fn pulse_acid_spray(&mut self, spray: AcidSprayPulse) {
        let corrosion = self
            .passive_active(spray.owner, Ab::CORROSIVE_WEAPONRY)
            .then(|| self.corrosive_weaponry(spray.owner, 1))
            .flatten();
        for enemy in self.acid_spray_victims(spray) {
            if spray.damage > 0 {
                self.push_piercing_spell_hit(
                    Some(spray.owner),
                    Ab::ACID_SPRAY,
                    enemy,
                    spray.damage,
                    Dk::Physical,
                );
            }
            if let Some((kind, ticks)) = corrosion {
                self.apply_corrosive_weaponry(spray.owner, enemy, kind, ticks);
            }
        }
    }

    fn acid_spray_victims(&self, spray: AcidSprayPulse) -> AreaTargets {
        let radius = crate::game::Radius::fixed(spray.radius);
        self.enemy_area_targets(spray.owner, spray.center, radius, true)
    }

    /// Keeps the spray on everybody who stands in it, and for an aura's linger after they leave.
    /// Dota 7.42a (build 7029): an illusion wears it and is burned by it, and loses no armor.
    fn keep_acid_spray_armor(&mut self, spray: AcidSprayPulse) {
        for enemy in self.acid_spray_victims(spray) {
            let armor_tenths = if self.wears_illusion(enemy) {
                0
            } else {
                spray.armor_tenths
            };
            let cut = Mk::stat_mod(
                Ef::ACID_SPRAY,
                StatDelta {
                    armor_tenths,
                    ..StatDelta::ZERO
                },
                ModFlags::NONE,
            );
            let worn = Modifier::from_delta(
                cut,
                Some(spray.owner),
                Some(Inflictor::Ability(Ab::ACID_SPRAY)),
                Some(rules::AURA_LINGER_TICKS),
            );
            self.keep_worn(enemy, worn);
        }
    }

    fn detonate_concoction_on_self(&mut self, brew: ConcoctionBrew) {
        let caster = brew.caster;
        self.remove_modifiers_where(caster, RemovalReason::Expired, |h| {
            h.kind.effect_id() == Ef::UNSTABLE_CONCOCTION_BREW
        });
        if !self.alive(caster) {
            return;
        }
        let Some(pos) = self.pos(caster) else {
            return;
        };
        let lvl = usize::from(brew.level);
        let (damage, stun_ticks) = self.brewed_values(
            caster,
            brew,
            [
                &ALCHEMIST_UNSTABLE_CONCOCTION_V.min_damage,
                &ALCHEMIST_UNSTABLE_CONCOCTION_V.max_damage,
            ],
            [
                &ALCHEMIST_UNSTABLE_CONCOCTION_V.min_stun,
                &ALCHEMIST_UNSTABLE_CONCOCTION_V.max_stun,
            ],
        );
        let radius = self.lv_int(caster, &ALCHEMIST_UNSTABLE_CONCOCTION_V.radius, lvl);
        let (corrosion, corrosion_ticks) = self.concoction_corrosion(caster, brew);
        // The explosion can damage its thrower and leave a dormant stun.
        if !self.is_spell_blocked(caster, false) {
            self.push_spell_hit(
                Some(caster),
                Ab::UNSTABLE_CONCOCTION,
                caster,
                damage,
                Dk::Physical,
            );
            if stun_ticks > 0 {
                self.apply_ability_mod(
                    caster,
                    Mk::Stunned,
                    Some(caster),
                    Ab::UNSTABLE_CONCOCTION,
                    Some(stun_ticks),
                );
            }
            self.ensure_stats(caster);
        }
        // Also hits nearby enemies in explosion radius.
        for enemy in self.enemy_area_targets(caster, pos, crate::game::Radius::aoe(radius), false) {
            if let Some(kind) = corrosion {
                self.apply_corrosive_weaponry(caster, enemy, kind, corrosion_ticks);
            }
            self.push_spell_hit(
                Some(caster),
                Ab::UNSTABLE_CONCOCTION,
                enemy,
                damage,
                Dk::Physical,
            );
            if stun_ticks > 0 {
                self.apply_ability_stat_mod(
                    enemy,
                    Mk::Stunned,
                    Some(caster),
                    Ab::UNSTABLE_CONCOCTION,
                    Some(stun_ticks),
                );
            }
        }
    }

    /// E — Corrosive Weaponry: on attack landed, applies stacking slow + base/attack damage
    /// reduction debuff (`stacks_per_attack = 2`, up to `max_stacks`, `4.0s` duration).
    /// Respects Break; attaches dormantly during Debuff Immunity (suppressed while BKB holds).
    pub(crate) fn on_attack_landed_alchemist(&mut self, attacker: Entity, target: Entity) {
        let lvl_u8 = self.carried_level(attacker, Ab::CORROSIVE_WEAPONRY);
        if lvl_u8 == 0
            || !self.passive_active(attacker, Ab::CORROSIVE_WEAPONRY)
            || self.wears_illusion(attacker)
            || !self.proc_target(attacker, target)
        {
            return;
        }
        let per_hit = self
            .lv_int(
                attacker,
                &ALCHEMIST_CORROSIVE_WEAPONRY_V.stacks_per_attack,
                usize::from(lvl_u8 - 1),
            )
            .clamp(1, i32::from(u16::MAX)) as u16;
        if let Some((kind, ticks)) = self.corrosive_weaponry(attacker, per_hit) {
            self.apply_corrosive_weaponry(attacker, target, kind, ticks);
        }
    }

    /// `stacks` of Corrosive Weaponry and how long they last. Whether Break keeps them back is the
    /// caller's to ask: Dota 7.42a (build 7029) lays a concoction's while Alchemist is broken.
    fn corrosive_weaponry(
        &self,
        caster: Entity,
        stacks: u16,
    ) -> Option<(dotaoss_core::DeltaModifier, u32)> {
        let rank = usize::from(
            self.carried_level(caster, Ab::CORROSIVE_WEAPONRY)
                .checked_sub(1)?,
        );
        let data = &ALCHEMIST_CORROSIVE_WEAPONRY_V;
        let max_stacks = self
            .lv_int(caster, &data.max_stacks, rank)
            .clamp(1, i32::from(u16::MAX)) as u16;
        (stacks > 0).then(|| {
            (
                Mk::stacks_mod(
                    Ef::CORROSIVE_WEAPONRY,
                    CoreDispel::Basic,
                    stacks,
                    max_stacks,
                    StatDelta::ZERO,
                ),
                self.lv_ticks(caster, &data.debuff_duration, rank),
            )
        })
    }

    pub(super) fn apply_corrosive_weaponry(
        &mut self,
        attacker: Entity,
        target: Entity,
        mut kind: dotaoss_core::DeltaModifier,
        ticks: u32,
    ) {
        if self.carried_level(attacker, Ab::CORROSIVE_WEAPONRY) == 0
            || self.structure(target)
            || matches!(
                self.kind.get(target),
                Some(UnitKind::Roshan | UnitKind::Ward | UnitKind::Courier)
            )
        {
            return;
        }
        let Mk::Stacks {
            ref mut stacks,
            max_stacks,
            ..
        } = kind.kind
        else {
            return;
        };
        let prev = self
            .modifiers
            .get(target)
            .and_then(|m| {
                m.active().find_map(|h| match h.kind {
                    Mk::Stacks {
                        effect: Ef::CORROSIVE_WEAPONRY,
                        stacks,
                        ..
                    } => Some(stacks),
                    _ => None,
                })
            })
            .unwrap_or(0);
        *stacks = prev.saturating_add(*stacks).min(max_stacks);
        self.apply_ability_stat_mod(
            target,
            kind,
            Some(attacker),
            Ab::CORROSIVE_WEAPONRY,
            Some(ticks),
        );
    }

    /// D (Shard) — Berserk Potion: friendly-only projectile applying Basic Dispel, attack speed,
    /// move speed, and HP regen.
    pub(crate) fn cast_berserk_potion(&mut self, caster: Entity, target: Target) -> bool {
        if !self.has_shard(caster) {
            return false;
        }
        let Some(cast) = self.validate_unit_cast(caster, Ab::BERSERK_POTION, target, None, false)
        else {
            return false;
        };
        // Explicit friendly-only check (excluding wards, couriers, structures).
        if self.team.get(cast.target) != self.team.get(caster) {
            return false;
        }
        let valid_kind = self.kind.get(cast.target).is_some_and(|&k| {
            k == UnitKind::Hero
                || (!kind_def(k).structure && k != UnitKind::Ward && k != UnitKind::Courier)
        });
        if !valid_kind {
            return false;
        }
        let speed = self.lv_int(caster, &ALCHEMIST_BERSERK_POTION_V.projectile_speed, 0);
        let dur = self.lv_ticks(caster, &ALCHEMIST_BERSERK_POTION_V.duration, 0);
        let buff = Mk::stat_mod(
            Ef::BERSERK_POTION,
            self.laid_stat(Ef::BERSERK_POTION, caster, 0).delta,
            ModFlags::NONE,
        );
        self.spawn_spell_projectile(
            caster,
            cast.target,
            Ab::BERSERK_POTION,
            speed,
            false,
            0,
            Dk::Magical,
            0,
            Some(buff),
            dur,
            0,
            true,
            false,
        );
        true
    }

    /// Resolves Berserk Potion impact on an allied unit: Basic Dispel + stat buff.
    pub(crate) fn berserk_potion_impact(&mut self, proj: TrackingProjectile) {
        let crate::game::TrackingPayload::SpellHit {
            modifier,
            modifier_ticks,
            source_team,
            ..
        } = proj.payload
        else {
            return;
        };
        if !self.alive(proj.target)
            || self.team.get(proj.target) != Some(&source_team)
            || self
                .stats
                .get(proj.target)
                .is_some_and(|s| s.out_of_world || s.invulnerable)
        {
            return;
        }
        self.dispel(proj.target, Dispel::Debuffs, DispelPower::Basic);
        if let Some(mod_kind) = modifier
            && modifier_ticks > 0
        {
            self.apply_ability_stat_mod(
                proj.target,
                mod_kind,
                Some(proj.owner),
                Ab::BERSERK_POTION,
                Some(modifier_ticks),
            );
        }
    }

    /// R — Chemical Rage: Basic Dispel + disjoint + transformation stun (`transformation_time`),
    /// then grants reduced BAT (`1.2/1.1/1.0s`, L20R `-0.1s`) + massive HP regen + bonus move speed.
    pub(crate) fn cast_chemical_rage(&mut self, caster: Entity, lvl: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        self.disjoint(caster);
        self.dispel(caster, Dispel::Debuffs, DispelPower::Basic);
        let transform_ticks =
            self.lv_ticks(caster, &ALCHEMIST_CHEMICAL_RAGE_V.transformation_time, lvl);
        if transform_ticks > 0 {
            self.apply_ability_stat_mod(
                caster,
                Mk::Stunned,
                Some(caster),
                Ab::CHEMICAL_RAGE,
                Some(transform_ticks),
            );
            self.alchemist.transforms.retain(|t| t.caster != caster);
            self.alchemist.transforms.push(ChemicalRageTransform {
                caster,
                level: lvl as u8,
                ticks_left: transform_ticks.min(u32::from(u16::MAX)) as u16,
            });
        } else {
            self.grant_chemical_rage(caster, lvl);
        }
        true
    }

    fn grant_chemical_rage(&mut self, caster: Entity, lvl: usize) {
        let dur = self.lv_ticks(caster, &ALCHEMIST_CHEMICAL_RAGE_V.duration, lvl);
        self.apply_ability_stat_mod(
            caster,
            Mk::stat_mod(
                Ef::CHEMICAL_RAGE,
                self.laid_stat(Ef::CHEMICAL_RAGE, caster, lvl).delta,
                ModFlags::NONE,
            ),
            Some(caster),
            Ab::CHEMICAL_RAGE,
            Some(dur),
        );
    }

    fn tick_chemical_rage_transforms(&mut self) {
        if self.alchemist.transforms.is_empty() {
            return;
        }
        let mut transforms = std::mem::take(&mut self.alchemist.transforms);
        let mut kept = Vec::with_capacity(transforms.len());
        let mut finished = Vec::new();
        for mut transform in transforms.drain(..) {
            if !self.alive(transform.caster) {
                continue;
            }
            if transform.ticks_left <= 1 {
                finished.push(transform);
            } else {
                transform.ticks_left -= 1;
                kept.push(transform);
            }
        }
        self.alchemist.transforms = kept;
        for transform in finished {
            if self.alive(transform.caster) {
                self.grant_chemical_rage(transform.caster, usize::from(transform.level));
            }
        }
    }

    /// Innate — Greevil's Greed: awards stacking bonus unreliable gold on unit kills.
    /// Respects Break and illusions.
    #[inline(never)]
    pub(crate) fn on_kill_goblins_greed(&mut self, killer: Entity, fallen: Entity) {
        if !self.greevils_greed_pays_for(killer, fallen) {
            return;
        }
        let Some(seat_idx) = self.seat_of(killer) else {
            return;
        };
        let step_gold = self.lv_int(killer, &ALCHEMIST_GOBLINS_GREED_V.bonus_bonus_gold, 0);
        let cap_gold = self.lv_int(killer, &ALCHEMIST_GOBLINS_GREED_V.bonus_gold_cap, 0);
        let dur = self.lv_ticks(killer, &ALCHEMIST_GOBLINS_GREED_V.duration, 0);
        let synth_count = self.scepter_synth_count(killer);
        let per_scepter = self.lv_int(killer, &ALCHEMIST_GOBLINS_GREED_V.bonus_gold_per_scepter, 0);

        let gold = self
            .worn_greed(killer)
            .map_or_else(|| self.least_greed(killer), |(stacks, _)| i32::from(stacks));
        let bonus = gold + synth_count as i32 * per_scepter;
        if bonus > 0 {
            self.seats[seat_idx].earn_gold(bonus, GoldPool::Unreliable);
        }
        self.wear_greed(killer, (gold + step_gold).min(cap_gold), Some(dur));
    }

    /// The gold a kill brings before any other, which Greevil's Greed counts from.
    fn least_greed(&self, bearer: Entity) -> i32 {
        self.lv_int(bearer, &ALCHEMIST_GOBLINS_GREED_V.bonus_gold, 0)
    }

    /// The stacks of Greevil's Greed on `bearer`, each a gold the next kill brings, and what they
    /// are worn as.
    fn worn_greed(&self, bearer: Entity) -> Option<(u16, Modifier)> {
        self.modifiers
            .get(bearer)?
            .active()
            .find_map(|held| match held.kind {
                Mk::Stacks {
                    effect: Ef::GOBLINS_GREED,
                    stacks,
                    ..
                } => Some((stacks, *held)),
                _ => None,
            })
    }

    fn wear_greed(&mut self, bearer: Entity, gold: i32, ticks: Option<u32>) {
        let cap = self.lv_int(bearer, &ALCHEMIST_GOBLINS_GREED_V.bonus_gold_cap, 0);
        let count = |gold: i32| gold.clamp(1, i32::from(u16::MAX)) as u16;
        self.apply_ability_stat_mod(
            bearer,
            Mk::stacks_mod(
                Ef::GOBLINS_GREED,
                CoreDispel::No,
                count(gold),
                count(cap),
                self.laid_stat(Ef::GOBLINS_GREED, bearer, 0).delta,
            ),
            Some(bearer),
            Ab::GOBLINS_GREED,
            ticks,
        );
    }

    /// Has the stacks of Greevil's Greed be worth what the talent makes of them now, those gathered
    /// before it was learned too, and the least there ever is of them once they are worth any damage.
    fn tick_greevils_greed(&mut self) {
        for seat in 0..self.seats.len() {
            let Some(bearer) = self.seats[seat].unit else {
                continue;
            };
            if self.carried_level(bearer, Ab::GOBLINS_GREED) == 0 || !self.alive(bearer) {
                continue;
            }
            let worth = self.laid_stat(Ef::GOBLINS_GREED, bearer, 0).delta;
            match self.worn_greed(bearer) {
                Some((stacks, held)) if self.modifiers.delta(&held) != worth => {
                    self.wear_greed(bearer, i32::from(stacks), held.ticks_left.get());
                }
                None if worth != StatDelta::ZERO => {
                    self.wear_greed(bearer, self.least_greed(bearer), None);
                }
                _ => {}
            }
        }
    }

    fn greevils_greed_pays_for(&self, killer: Entity, fallen: Entity) -> bool {
        if !self.alive(killer)
            || self.carried_level(killer, Ab::GOBLINS_GREED) == 0
            || !self.passive_active(killer, Ab::GOBLINS_GREED)
            || self.wears_illusion(killer)
        {
            return false;
        }
        if self.wears_illusion(fallen) || self.team.get(fallen) == self.team.get(killer) {
            return false;
        }
        self.kind.get(fallen).is_some_and(|&k| {
            !kind_def(k).structure && k != UnitKind::Ward && k != UnitKind::Courier
        })
    }

    /// Innate — Greevil's Greed Bounty Rune multiplier: grants additional reliable gold
    /// (`gold * (bounty_multiplier - 1)`) to any unbroken bearer on `side`.
    pub(crate) fn pay_goblins_greed_bounty_rune(&mut self, side: dotaoss_proto::Team, gold: i32) {
        if gold <= 0 {
            return;
        }
        let bearers: Vec<(usize, Entity)> = self
            .seats
            .iter()
            .enumerate()
            .filter(|(_, s)| s.team == side)
            .filter_map(|(i, s)| s.unit.map(|u| (i, u)))
            .filter(|&(_, u)| {
                self.alive(u)
                    && self.carried_level(u, Ab::GOBLINS_GREED) > 0
                    && self.passive_active(u, Ab::GOBLINS_GREED)
            })
            .collect();
        for (seat_idx, bearer) in bearers {
            let mult = self.lv_int(bearer, &ALCHEMIST_GOBLINS_GREED_V.bounty_multiplier, 0);
            if mult > 1 {
                self.seats[seat_idx].earn_gold(gold * (mult - 1), GoldPool::Reliable);
            }
        }
    }

    /// Whether `caster` (carrying unbroken Greevil's Greed) can melt Aghanim's Scepter onto
    /// `ally` (including self). The Scepter must be a real one, and the recipient a seat's own
    /// hero, whom the upgrade is kept for: no Tempest Double or Meepo clone gives or takes one.
    pub(crate) fn can_gift_scepter(&self, caster: Entity, ally: Entity) -> bool {
        self.carried_level(caster, Ab::GOBLINS_GREED) > 0
            && self.passive_active(caster, Ab::GOBLINS_GREED)
            && self.physical_inventory(caster)
            && self.alive(ally)
            && self.seat_of(ally).is_some()
            && self.team.get(ally) == self.team.get(caster)
            && (ally == caster || !self.blocks_ally_targeting(ally))
            && !self.upgrades_of(ally).scepter_blessing
    }

    /// Consumes Aghanim's Scepter from `slot` to grant permanent Scepter Blessing to an allied
    /// hero and increments `ALCHEMIST_SCEPTER_SYNTH` on `caster` (+20 damage, +3 Greed gold).
    pub(crate) fn try_gift_scepter(&mut self, caster: Entity, slot: usize, target: Target) -> bool {
        let Target::Unit(id) = target else {
            return false;
        };
        let Some(ally) = self.of_wire(id) else {
            return false;
        };
        if !self.can_gift_scepter(caster, ally) {
            return false;
        }
        let Some(stack) = self
            .inventory
            .get(caster)
            .and_then(|bag| bag.usable_stack(slot))
        else {
            return false;
        };
        if stack.id != dotaoss_core::SCEPTER_ITEM
            || super::gear::item_muted_for_foreign_owner(self.owner.get(caster).copied(), stack)
        {
            return false;
        }
        if !self.grant_upgrade_on(ally, dotaoss_core::HeroUpgrade::Scepter) {
            return false;
        }
        if let Some(seat) = self.seats.iter_mut().find(|s| s.unit == Some(ally)) {
            seat.scepter_gifted = true;
        }
        if let Some(bag) = self.inventory.get_mut(caster)
            && let Some(held) = bag.slot_mut(slot)
        {
            *held = None;
        }
        let next = self.scepter_synth_count(caster).saturating_add(1);
        self.apply_ability_mod(
            caster,
            Mk::Counter {
                effect: Ef::ALCHEMIST_SCEPTER_SYNTH,
                count: next,
            },
            Some(caster),
            Ab::GOBLINS_GREED,
            None,
        );
        self.sync_shard_abilities();
        self.ensure_stats(caster);
        self.ensure_stats(ally);
        true
    }

    /// Number of Scepters gifted via Greevil's Greed Synth on `unit`.
    pub(crate) fn scepter_synth_count(&self, unit: Entity) -> u32 {
        self.modifiers
            .get(unit)
            .and_then(|m| {
                m.active().find_map(|h| match h.kind {
                    Mk::Counter {
                        effect: Ef::ALCHEMIST_SCEPTER_SYNTH,
                        count,
                    } => Some(count),
                    _ => None,
                })
            })
            .unwrap_or(0)
    }

    /// Cleans up Alchemist runtime state on death, reincarnation, or ResetHero.
    #[inline(never)]
    pub(crate) fn teardown_alchemist(&mut self, entity: Entity, reset: bool) {
        self.alchemist.brews.retain(|b| b.caster != entity);
        self.alchemist.transforms.retain(|t| t.caster != entity);
        self.remove_modifiers_where(entity, RemovalReason::Teardown, |h| {
            h.kind.effect_id() == Ef::UNSTABLE_CONCOCTION_BREW
        });
        if reset {
            self.alchemist.acid_sprays.retain(|s| s.owner != entity);
            self.remove_modifiers_where(entity, RemovalReason::Teardown, |h| {
                matches!(
                    h.kind.effect_id(),
                    Ef::GOBLINS_GREED | Ef::ALCHEMIST_SCEPTER_SYNTH
                )
            });
        }
    }
}
