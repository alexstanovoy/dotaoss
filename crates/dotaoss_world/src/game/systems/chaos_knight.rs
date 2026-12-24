//! Chaos Knight (`npc_dota_hero_chaos_knight`): Chaos Bolt, Reality Rift, Chaos Strike,
//! Armageddon (innate + cancel sub-ability), and Phantasm.

use dotaoss_core::rules::{self, units};
use dotaoss_core::{
    Control, ItemPotency, ModFlags, ModifierKind as Mk, Odds, StatDelta, clamp_to_map,
    facing_towards, heroes::chaos_knight::REALITY_RIFT_SPACING, move_towards, point_ahead,
    point_along,
};
use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, Fixed, Inflictor, RelocationCause, Target,
    UnitKind, Vec2,
};

use crate::engine::Entity;
use crate::game::carriers::Carrier;
use crate::game::{
    ArmageddonCharge, ArmageddonSpeed, Dispel as WorldDispel, DispelPower, Hit, Landed,
    MAX_ARMAGEDDON_HITS, MAX_ARMAGEDDON_UNITS, MAX_PHANTASM_SPLITS, Modifier, ModifierExtra,
    PhantasmSplit, PseudoRandom, Purpose, RemovalReason, TrackingPayload, TrackingProjectile,
    UnitOrder, World, wire_id,
};

use super::illusion::{IllusionLifetime, IllusionSpec};
use super::strike::{Boost, InstantAttackSpec};
use dotaoss_core::heroes::chaos_knight::data::{
    CHAOS_KNIGHT_ARMAGEDDON_V as ARMA_V, CHAOS_KNIGHT_CHAOS_BOLT_V as BOLT_V,
    CHAOS_KNIGHT_CHAOS_STRIKE_V as STRIKE_V, CHAOS_KNIGHT_PHANTASM_V as PHANTASM_V,
    CHAOS_KNIGHT_REALITY_RIFT_V as RIFT_V,
};

/// Hard cap on active Phantasm / Shard Chaos Bolt illusions per owner.
pub(crate) const MAX_PHANTASM_ILLUSIONS: usize = 12;

/// Search radius for owned illusions pulled by Reality Rift.
const REALITY_RIFT_ILLUSION_RADIUS: i32 = 1375;

impl World {
    fn enforce_phantasm_illusion_cap(&mut self, owner: Entity, incoming: usize) {
        let ph_inf = Some(Inflictor::Ability(Ab::PHANTASM));
        let bolt_inf = Some(Inflictor::Ability(Ab::CHAOS_BOLT));
        let mut active: Vec<(u32, Entity)> = self
            .entities
            .iter()
            .filter_map(|e| {
                let ill = self.illusion.get(e)?;
                if ill.owner() != owner {
                    return None;
                }
                let is_ck = self.modifiers.get(e).is_some_and(|m| {
                    m.iter()
                        .any(|h| h.inflictor == ph_inf || h.inflictor == bolt_inf)
                });
                is_ck.then_some((ill.made, e))
            })
            .collect();
        if active.len() + incoming <= MAX_PHANTASM_ILLUSIONS {
            return;
        }
        active.sort_by_key(|&(made, e)| (made, e.index().0));
        let drop_n = (active.len() + incoming).saturating_sub(MAX_PHANTASM_ILLUSIONS);
        for (_, old) in active.into_iter().take(drop_n) {
            self.despawn(old);
        }
    }

    fn phantasm_illusion_rates(&self, owner: Entity, lvl: usize) -> (i32, i32) {
        let dealt_bp = (100 + self.lv_int(owner, &PHANTASM_V.outgoing_damage, lvl)).max(0) * 100;
        let taken_bp = (100 + self.lv_int(owner, &PHANTASM_V.incoming_damage, lvl)).max(0) * 100;
        (dealt_bp, taken_bp)
    }

    fn spawn_phantasm_illusion(
        &mut self,
        owner: Entity,
        template: Entity,
        spot: (Vec2, dotaoss_proto::Angle),
        dur_ticks: u32,
        inflictor: Inflictor,
        lvl: usize,
    ) -> Option<Entity> {
        self.enforce_phantasm_illusion_cap(owner, 1);
        let (dealt_bp, taken_bp) = if inflictor == Inflictor::Ability(Ab::CHAOS_BOLT) {
            let bolt_lvl = usize::from(self.carried_level(owner, Ab::CHAOS_BOLT).max(1) - 1);
            let red = self
                .lv_int(owner, &BOLT_V.illusion_damage_reduction_pct, bolt_lvl)
                .clamp(0, 100);
            let (_, taken_bp) = self.phantasm_illusion_rates(owner, lvl);
            ((100 - red) * 100, taken_bp)
        } else {
            self.phantasm_illusion_rates(owner, lvl)
        };
        let potency_pct = if inflictor == Inflictor::Ability(Ab::CHAOS_BOLT) {
            self.lv_int(owner, &BOLT_V.illusion_effectiveness, lvl)
        } else {
            self.lv_int(owner, &PHANTASM_V.illusion_effectiveness, lvl)
        };
        let item_potency = ItemPotency::from_percent(u8::try_from(potency_pct).unwrap_or(0));
        self.spawn_illusion(IllusionSpec {
            owner,
            template_unit: template,
            pos: spot.0,
            facing: spot.1,
            dealt_bp,
            taken_bp,
            item_potency,
            inflictor: Some(inflictor),
            lifetime: IllusionLifetime::OnIllusion(dur_ticks),
            bounty_override: None,
            copy_hp_mana: true,
        })
    }

    /// Takes away the illusions an earlier Phantasm of `owner` left.
    fn remove_phantasm_illusions(&mut self, owner: Entity) {
        let phantasm = Some(Inflictor::Ability(Ab::PHANTASM));
        let illusions: Vec<Entity> = self
            .illusion
            .iter()
            .filter(|&(illusion, entry)| {
                entry.owner() == owner
                    && self.modifiers.get(illusion).is_some_and(|mods| {
                        mods.iter()
                            .any(|held| held.kind == Mk::Illusion && held.inflictor == phantasm)
                    })
            })
            .map(|(illusion, _)| illusion)
            .collect();
        for illusion in illusions {
            self.despawn(illusion);
        }
    }

    /// Q — Chaos Bolt: launches a tracking projectile with inverse-proportional random stun and
    /// Magical damage. With Shard, spawns a Phantasm illusion attacking the target on impact.
    pub(crate) fn cast_chaos_bolt(&mut self, caster: Entity, lvl: usize, target: Target) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, Ab::CHAOS_BOLT, target, None, false) else {
            return false;
        };
        let speed = self.lv_int(caster, &BOLT_V.chaos_bolt_speed, lvl);
        let stun_min = self.lv_ticks(caster, &BOLT_V.stun_min, lvl);
        let stun_max = self.lv_ticks(caster, &BOLT_V.stun_max, lvl);
        let dmg_min = self.lv_int(caster, &BOLT_V.damage_min, lvl);
        let dmg_max = self.lv_int(caster, &BOLT_V.damage_max, lvl);
        let roll = self.spell_choice(caster, 1).below(1001);
        let stun_ticks = stun_min + (stun_max.saturating_sub(stun_min) * roll) / 1000;
        let damage = dmg_max - ((dmg_max.saturating_sub(dmg_min) as u32) * roll / 1000) as i32;
        self.spawn_spell_projectile(
            caster,
            uc.target,
            Ab::CHAOS_BOLT,
            speed,
            true,
            damage,
            DamageKind::Magical,
            stun_ticks.min(u32::from(u16::MAX)) as u16,
            None,
            0,
            0,
            false,
            true,
        );
        true
    }

    /// Resolves Chaos Bolt impact: 7.42 Magical damage (hits BKB mitigated by MR), non-piercing
    /// stun, and Aghanim's Shard Phantasm illusion attacking the victim.
    pub(crate) fn chaos_bolt_impact(&mut self, proj: TrackingProjectile) {
        let TrackingPayload::SpellHit {
            damage,
            damage_kind,
            stun_ticks,
            ..
        } = proj.payload
        else {
            return;
        };
        let (owner, target) = (proj.owner, proj.target);
        if !self.alive(target)
            || self
                .stats
                .get(target)
                .is_some_and(|s| s.invulnerable || s.out_of_world)
        {
            return;
        }
        if damage > 0 {
            self.hits.push_back(Hit::spell_damage(
                Some(owner),
                Some(Inflictor::Ability(Ab::CHAOS_BOLT)),
                target,
                damage,
                damage_kind,
            ));
        }
        if stun_ticks > 0 {
            let stun = Mk::Control {
                control: Control::Stun,
                effect: Ef::STUNNED,
            };
            self.apply_ability_stat_mod(
                target,
                stun,
                Some(owner),
                Ab::CHAOS_BOLT,
                Some(u32::from(stun_ticks)),
            );
        }
        let lvl = usize::from(self.carried_level(owner, Ab::CHAOS_BOLT).max(1) - 1);
        let ill_dur = self.lv_ticks(owner, &BOLT_V.illusion_duration, lvl);
        if ill_dur > 0 && self.alive(owner) && !self.wears_illusion(owner) {
            let ph_lvl = usize::from(self.carried_level(owner, Ab::PHANTASM).max(1) - 1);
            let target_pos = self.pos(target).unwrap_or(proj.last_pos);
            let owner_pos = self.pos(owner).unwrap_or(target_pos);
            let spawn_pos = clamp_to_map(move_towards(target_pos, owner_pos, units(72)));
            let facing = facing_towards(spawn_pos, target_pos);
            if let Some(ill) = self.spawn_phantasm_illusion(
                owner,
                owner,
                (spawn_pos, facing),
                ill_dur,
                Inflictor::Ability(Ab::CHAOS_BOLT),
                ph_lvl,
            ) {
                self.set_order(
                    ill,
                    UnitOrder::Attack {
                        target,
                        last_seen: target_pos,
                    },
                );
                self.set_target(ill, target);
            }
        }
    }

    /// W — Reality Rift: teleports the caster onto the rift point, `pull_distance` from the target
    /// towards the caster, puts the target just beyond it and nearby owned illusions around, applies
    /// armor reduction, and orders attacks. The pull does not move a debuff-immune target towards
    /// the caster: the rift opens where it stands.
    pub(crate) fn cast_reality_rift(&mut self, caster: Entity, lvl: usize, target: Target) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, Ab::REALITY_RIFT, target, None, false)
        else {
            return false;
        };
        let on = uc.target;
        let pierces_bkb = self.lv_int(caster, &RIFT_V.pierces_immunity, lvl) > 0;
        let pull = if self.blocks_instant_effect(on, pierces_bkb) {
            Fixed::ZERO
        } else {
            units(self.lv_int(caster, &RIFT_V.pull_distance, lvl))
        };
        let caster_dest = clamp_to_map(move_towards(uc.to, uc.from, pull));
        let beyond = caster_dest + (uc.to - uc.from);
        let target_dest = clamp_to_map(point_along(
            caster_dest,
            beyond,
            units(REALITY_RIFT_SPACING),
        ));
        let facing_target = facing_towards(caster_dest, target_dest);
        self.place_unit(on, target_dest, RelocationCause::Forced);
        if let Some(tf) = self.transform.get_mut(on) {
            tf.facing = facing_towards(target_dest, caster_dest);
        }
        self.place_unit(caster, caster_dest, RelocationCause::Blink);
        if let Some(tf) = self.transform.get_mut(caster) {
            tf.facing = facing_target;
        }
        let rift_radius = units(REALITY_RIFT_ILLUSION_RADIUS);
        let illusions: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&e| {
                self.alive(e)
                    && self.illusion.get(e).is_some_and(|i| i.owner() == caster)
                    && self.pos(e).is_some_and(|p| p.within(uc.from, rift_radius))
            })
            .collect();
        for (idx, ill) in illusions.into_iter().enumerate() {
            let offset_angle = dotaoss_proto::Angle {
                brads: facing_target
                    .brads
                    .wrapping_add(((idx as u16).wrapping_add(1)).wrapping_mul(4096)),
            };
            let ill_pos = clamp_to_map(point_ahead(target_dest, offset_angle, units(72)));
            self.place_unit(ill, ill_pos, RelocationCause::Blink);
            if let Some(tf) = self.transform.get_mut(ill) {
                tf.facing = facing_towards(ill_pos, target_dest);
            }
            self.set_order(
                ill,
                UnitOrder::Attack {
                    target: on,
                    last_seen: target_dest,
                },
            );
            self.set_target(ill, on);
        }
        let delta = self.laid_stat(Ef::REALITY_RIFT_DEBUFF, caster, lvl).delta;
        let dur = self.lv_ticks(caster, &RIFT_V.duration, lvl);
        if delta.armor_tenths < 0 && dur > 0 {
            let debuff = Mk::stat_mod(Ef::REALITY_RIFT_DEBUFF, delta, ModFlags::NONE);
            self.put_stat_modifier(
                on,
                Modifier::from_delta(
                    debuff,
                    Some(caster),
                    Some(Inflictor::Ability(Ab::REALITY_RIFT)),
                    Some(dur),
                )
                .with_pierces_immunity(pierces_bkb),
            );
        }
        self.set_order(
            caster,
            UnitOrder::Attack {
                target: on,
                last_seen: target_dest,
            },
        );
        self.set_target(caster, on);
        true
    }

    /// E — Chaos Strike: passive chance-based critical strike (33.33% + talent) with random
    /// multiplier in `[crit_min, crit_max]`. Inherited by illusions, respects Break, uses
    /// highest-crit resolution.
    pub(crate) fn apply_chaos_strike(&mut self, atk: Entity, on: Entity, boost: &mut Boost) {
        let lvl = self.carried_level(atk, Ab::CHAOS_STRIKE);
        if lvl == 0
            || !self.passive_active(atk, Ab::CHAOS_STRIKE)
            || !self.foes(atk, on)
            || self.structure(on)
            || matches!(self.kind.get(on), Some(UnitKind::Ward | UnitKind::Courier))
        {
            return;
        }
        let idx = usize::from(lvl - 1);
        let src = self.illusion.get(atk).map_or(atk, |i| i.owner());
        let chance_parts = ((self.lv(src, &STRIKE_V.chance, idx).0.max(0) as u64) * 1000)
            .min(u64::from(Odds::WHOLE)) as u32;
        let rng = &self.rng;
        let bank = self.prd.get_or_insert_with(atk, Default::default);
        let prd = bank.get_or_insert_prd(crate::game::PrdBankKey::Crit(4), || {
            PseudoRandom::new(rng.for_unit(Purpose::Crit, wire_id(atk), 4))
        });
        if prd.roll(Odds::parts(chance_parts)) {
            let cmin = self.lv_int(src, &STRIKE_V.crit_min, idx);
            let cmax = self.lv_int(src, &STRIKE_V.crit_max, idx).max(cmin);
            let span = (cmax - cmin + 1) as u32;
            let mult = cmin + self.rng.global(Purpose::Crit).below(span) as i32;
            if mult >= boost.crit_pct {
                boost.crit_pct = mult;
                boost.chaos_strike = true;
            }
            boost.critical = true;
        }
    }

    /// Heals the attacker (including illusions) for Chaos Strike's lifesteal percentage on a
    /// landed Chaos Strike critical strike via `restoration::lifesteal`, applying the global
    /// 40% creep lifesteal penalty (60% efficacy) against non-heroes.
    pub(crate) fn on_chaos_strike_landed(&mut self, by: Entity, on: Entity, blow: &Landed) {
        if !blow.chaos_strike
            || blow.stolen_damage == dotaoss_core::Damage::ZERO
            || !self.passive_active(by, Ab::CHAOS_STRIKE)
            || !self.living_unit(by)
            || self.structure(on)
        {
            return;
        }
        let Some(target_kind) = self.kind.get(on).copied() else {
            return;
        };
        if target_kind == UnitKind::Courier
            || dotaoss_core::kind_def(target_kind).target_class == dotaoss_core::TargetClass::Ward
        {
            return;
        }
        let lvl = self.carried_level(by, Ab::CHAOS_STRIKE);
        if lvl == 0 {
            return;
        }
        let src = self.illusion.get(by).map_or(by, |i| i.owner());
        let lvl = usize::from(lvl - 1);
        let ls_pct = self.lv_int(src, &STRIKE_V.lifesteal, lvl);
        if ls_pct <= 0 {
            return;
        }
        // Global Dota 7.42a lifesteal rule: 40% penalty (60% efficacy) against creeps,
        // routed through restoration::lifesteal so Holy Locket / outgoing heal amp do not apply.
        let creep_pct = if target_kind == UnitKind::Hero {
            100
        } else {
            60
        };
        let heal = blow
            .stolen_damage
            .ratio(i64::from(ls_pct) * i64::from(creep_pct), 10_000)
            .health();
        if heal > Fixed::ZERO {
            let healed = super::restoration::lifesteal(
                by,
                heal,
                &self.stats,
                &mut self.health,
                &mut self.modifiers,
            );
            if healed > Fixed::ZERO {
                self.tell_healed(
                    (by, Inflictor::Ability(Ab::CHAOS_STRIKE)),
                    by,
                    healed.to_int().max(0),
                    0,
                );
            }
        }
    }

    pub(crate) fn armageddon_available(&self, caster: Entity) -> bool {
        self.wave5a.armageddon_ready.contains(&caster)
            && self.entities.iter().any(|illusion| {
                self.illusion
                    .get(illusion)
                    .is_some_and(|i| i.owner() == caster)
                    && self.alive(illusion)
                    && self.modifiers.get(illusion).is_some_and(|mods| {
                        mods.active().any(|m| {
                            m.kind == Mk::Illusion
                                && m.inflictor == Some(Inflictor::Ability(Ab::PHANTASM))
                        })
                    })
            })
    }

    /// Innate active — Armageddon: directional charge forward with nearby illusions, performing
    /// instant attacks against enemies within `hit_radius`.
    pub(crate) fn cast_armageddon(&mut self, caster: Entity, lvl: usize, target: Target) -> bool {
        let Some((from, to, _)) = self.validate_point_cast(caster, Ab::ARMAGEDDON, target, Some(0))
        else {
            return false;
        };
        let dir = if to == from {
            let facing = self
                .transform
                .get(caster)
                .map_or(dotaoss_proto::Angle { brads: 0 }, |t| t.facing);
            point_ahead(Vec2::ZERO, facing, units(100))
        } else {
            to - from
        };
        if !self.armageddon_available(caster)
            || self.wave5a.armageddon_charges.len() >= MAX_ARMAGEDDON_UNITS
        {
            return false;
        }
        self.wave5a.armageddon_ready.retain(|&unit| unit != caster);
        let ill_r = units(self.lv_int(caster, &ARMA_V.illusion_radius, lvl));
        let illusions: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&e| {
                self.alive(e)
                    && self.illusion.get(e).is_some_and(|i| i.owner() == caster)
                    && self.pos(e).is_some_and(|p| p.within(from, ill_r))
            })
            .collect();
        if let Some(index) = self
            .wave5a
            .armageddon_charges
            .iter()
            .position(|c| c.caster == caster)
        {
            let previous = self.wave5a.armageddon_charges.remove(index);
            self.finish_armageddon_charge(&previous);
        }
        self.apply_ability_stat_mod(
            caster,
            Mk::state(Ef::ARMAGEDDON_WINDUP, ModFlags::NONE),
            Some(caster),
            Ab::ARMAGEDDON,
            None,
        );
        self.wave5a.armageddon_charges.push(ArmageddonCharge {
            caster,
            dir,
            ticks_left: 0,
            run_ticks: 0,
            illusions,
            hit_targets: Vec::new(),
            windup_started: Some(self.tick),
            speed_bonus: Fixed::ZERO,
        });
        true
    }

    /// Cancels an active Armageddon charge early (`chaos_knight_armageddons_flank_end`).
    pub(crate) fn cast_armageddon_end(&mut self, caster: Entity) -> bool {
        let Some(pos) = self
            .wave5a
            .armageddon_charges
            .iter()
            .position(|c| c.caster == caster)
        else {
            return false;
        };
        let charge = self.wave5a.armageddon_charges.remove(pos);
        self.finish_armageddon_charge(&charge);
        true
    }

    pub(crate) fn armageddon_owns_movement(&self, unit: Entity) -> bool {
        self.has_effect(unit, Ef::ARMAGEDDON_WINDUP) || self.has_effect(unit, Ef::ARMAGEDDON_CHARGE)
    }

    /// Stop or Hold releases a preparation early and stops a charge already in motion.
    pub(crate) fn stop_armageddon_order(&mut self, caster: Entity) {
        let Some(index) = self
            .wave5a
            .armageddon_charges
            .iter()
            .position(|c| c.caster == caster)
        else {
            return;
        };
        let mut charge = self.wave5a.armageddon_charges.remove(index);
        if charge.windup_started.is_some()
            && !self.action_control(caster).interrupts_movement_channel()
        {
            self.launch_armageddon(&mut charge);
            self.wave5a.armageddon_charges.insert(index, charge);
        } else {
            self.finish_armageddon_charge(&charge);
        }
    }

    fn launch_armageddon(&mut self, charge: &mut ArmageddonCharge) {
        let Some(started) = charge.windup_started.take() else {
            return;
        };
        let caster = charge.caster;
        let windup = self.armageddon_windup(caster);
        let elapsed = self.tick.saturating_sub(started).min(windup);
        let speed = self
            .stats
            .get(caster)
            .map_or(Fixed::ZERO, |stats| stats.move_speed);
        let passive = self
            .wave5a
            .armageddon_speeds
            .iter()
            .find(|held| held.unit == caster)
            .map_or(Fixed::ZERO, |held| {
                Fixed::from_ratio(held.bonus_steps, rules::TICKS_PER_SECOND as i32)
            });
        let max = (speed - passive + units(self.lv_int(caster, &ARMA_V.max_bonus_speed, 0)))
            .mul_ratio(self.lv_int(caster, &ARMA_V.charge_speed_multiplier, 0), 1);
        charge.speed_bonus = (max - speed)
            .max(Fixed::ZERO)
            .mul_ratio(elapsed as i32, windup as i32);
        charge.ticks_left = self.armageddon_run(charge, speed + charge.speed_bonus);
        charge.run_ticks = charge.ticks_left;
        self.remove_stat_modifiers_where(caster, RemovalReason::Consumed, |held| {
            held.kind.effect_id() == Ef::ARMAGEDDON_WINDUP
        });
        let kind = Mk::state(Ef::ARMAGEDDON_CHARGE, ModFlags::NONE);
        let caster_pos = self.pos(caster);
        let facing = self
            .transform
            .get(caster)
            .map_or(dotaoss_proto::Angle { brads: 0 }, |tf| tf.facing);
        let spacing = self.lv_int(caster, &ARMA_V.formation_spacing, 0).max(72);
        for (idx, &ill) in charge.illusions.iter().enumerate() {
            if self.alive(ill)
                && let Some(from) = caster_pos
            {
                let side_sign = if idx % 2 == 0 { 1i32 } else { -1i32 };
                let rank = ((idx / 2) as i32) + 1;
                let perp = dotaoss_proto::Angle {
                    brads: facing.brads.wrapping_add((side_sign * 16_384) as u16),
                };
                let spot = clamp_to_map(point_ahead(from, perp, units((spacing * rank).min(180))));
                self.place_unit(ill, spot, RelocationCause::Blink);
                if let Some(tf) = self.transform.get_mut(ill) {
                    tf.facing = facing;
                }
            }
        }
        for unit in std::iter::once(caster).chain(charge.illusions.iter().copied()) {
            if self.alive(unit) {
                self.apply_ability_stat_mod(
                    unit,
                    kind,
                    Some(caster),
                    Ab::ARMAGEDDON,
                    Some(u32::from(charge.ticks_left)),
                );
            }
        }
    }

    /// How long Armageddon prepares for at most: what its script calls the charge time is the
    /// wind-up's (Dota 7.42a, build 7029).
    fn armageddon_windup(&self, caster: Entity) -> u32 {
        self.lv_ticks(caster, &ARMA_V.max_charge_time, 0).max(1)
    }

    /// The ticks a charge takes over the ground it was aimed across at `speed`, gathering it
    /// evenly from a standstill and giving it up evenly at the end (Dota 7.42a, build 7029).
    fn armageddon_run(&self, charge: &ArmageddonCharge, speed: Fixed) -> u16 {
        let ramps = self.lv_ticks(charge.caster, &ARMA_V.charge_accel_time, 0)
            + self.lv_ticks(charge.caster, &ARMA_V.charge_decel_time, 0);
        let distance = dotaoss_core::isqrt64(charge.dir.length_squared());
        let step = i64::from(dotaoss_core::per_tick(speed).raw.max(1));
        let at_speed = (distance as u64).div_ceil(step as u64);
        u16::try_from(at_speed + u64::from(ramps.div_ceil(2))).unwrap_or(u16::MAX)
    }

    /// R — Phantasm: Basic Dispel, disjoint, brief invulnerability (`invuln_duration`), then
    /// spawns `images_count` illusions (+ Scepter bonus illusion & global allied hero illusions) in
    /// place of those an earlier cast left.
    pub(crate) fn cast_phantasm(&mut self, caster: Entity, lvl: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        self.cast_armageddon_end(caster);
        if let Some(armageddon) = self
            .abilities
            .get_mut(caster)
            .and_then(|book| book.slots.iter_mut().find(|slot| slot.id == Ab::ARMAGEDDON))
        {
            armageddon.cooldown = 0;
            if !self.wave5a.armageddon_ready.contains(&caster)
                && self.wave5a.armageddon_ready.len() < MAX_ARMAGEDDON_UNITS
            {
                self.wave5a.armageddon_ready.push(caster);
            }
        }
        self.dispel(caster, WorldDispel::Debuffs, DispelPower::Basic);
        self.disjoint(caster);
        self.call_off_aims_at(caster);
        self.remove_phantasm_illusions(caster);
        let invuln_ticks = self
            .lv_ticks(caster, &PHANTASM_V.invuln_duration, lvl)
            .max(1);
        let invuln = Mk::stat_mod(Ef::PHANTASM_INVULN, StatDelta::ZERO, ModFlags::NONE);
        self.apply_ability_stat_mod(
            caster,
            invuln,
            Some(caster),
            Ab::PHANTASM,
            Some(invuln_ticks),
        );
        self.wave5a.phantasm_splits.retain(|s| s.caster != caster);
        if self.wave5a.phantasm_splits.len() < MAX_PHANTASM_SPLITS {
            self.wave5a.phantasm_splits.push(PhantasmSplit {
                caster,
                level: lvl as u8,
                ticks_left: invuln_ticks.min(u32::from(u16::MAX)) as u16,
            });
        }
        true
    }

    fn finish_phantasm_split(&mut self, caster: Entity, lvl: usize) {
        if !self.alive(caster) {
            return;
        }
        let Some(from) = self.transform.get(caster).copied() else {
            return;
        };
        let dur = self.lv_ticks(caster, &PHANTASM_V.illusion_duration, lvl);
        let mut count = self.lv_int(caster, &PHANTASM_V.images_count, lvl).max(0) as usize;
        let bonus_chance = self.lv_int(caster, &PHANTASM_V.bonus_illusion_chance, lvl);
        let bonus_count = self
            .lv_int(caster, &PHANTASM_V.bonus_illusion_count, lvl)
            .max(0) as usize;
        if bonus_chance > 0
            && bonus_count > 0
            && self.rng.global(Purpose::Crit).below(100) < bonus_chance as u32
        {
            count += bonus_count;
        }
        let vision_r = self.lv_aoe(caster, &PHANTASM_V.vision_radius, lvl);
        if let Some(side) = self.team.get(caster).copied()
            && vision_r > 0
        {
            self.add_fow_viewer(side, from.pos, vision_r, rules::TICKS_PER_SECOND);
        }
        for nth in 0..count {
            let pos = self.illusion_ring_pos(caster, from, nth, count);
            self.spawn_phantasm_illusion(
                caster,
                caster,
                (pos, from.facing),
                dur,
                Inflictor::Ability(Ab::PHANTASM),
                lvl,
            );
        }
        if self.has_scepter(caster)
            && let Some(side) = self.team.get(caster).copied()
        {
            let allies: Vec<(Entity, crate::game::Transform)> = self
                .entities
                .iter()
                .filter(|&e| {
                    e != caster
                        && self.is_non_illusion_hero(e)
                        && self.alive(e)
                        && self.team.get(e) == Some(&side)
                })
                .filter_map(|e| Some((e, *self.transform.get(e)?)))
                .collect();
            for (ally, ally_tf) in allies {
                let pos = self.illusion_ring_pos(ally, ally_tf, 0, 1);
                self.spawn_phantasm_illusion(
                    caster,
                    ally,
                    (pos, ally_tf.facing),
                    dur,
                    Inflictor::Ability(Ab::PHANTASM),
                    lvl,
                );
            }
        }
        self.call_off_aims_at(caster);
    }

    /// Per-tick update for Chaos Knight's Phantasm split timers, Scepter Phantasm bonus
    /// illusion passive, passive Armageddon speed build-up, and active Armageddon charges.
    #[inline(never)]
    pub(crate) fn tick_chaos_knight(&mut self) {
        self.tick_phantasm_splits();
        self.tick_scepter_phantasm_passive();
        self.tick_armageddon_speed();
        let mut charges = std::mem::take(&mut self.wave5a.armageddon_charges);
        charges.retain_mut(|charge| self.tick_armageddon_charge(charge));
        self.wave5a.armageddon_charges = charges;
    }

    /// Aghanim's Scepter Phantasm passive: whenever any non-Phantasm illusion of a Scepter
    /// Chaos Knight is created (e.g. Manta Style, Illusion Rune, Disruption), roll
    /// `bonus_illusion_chance` (50%) to spawn an extra Phantasm illusion under CK's control.
    fn tick_scepter_phantasm_passive(&mut self) {
        let prev_tick = self.tick.saturating_sub(1);
        let triggers: Vec<(Entity, Entity, crate::game::Transform, usize)> = self
            .illusion
            .iter()
            .filter_map(|(ill_ent, ill)| {
                if ill.made != prev_tick || !self.alive(ill_ent) {
                    return None;
                }
                let template = ill.of;
                if !self.alive(template)
                    || self.wears_illusion(template)
                    || !self.passive_active(template, Ab::PHANTASM)
                {
                    return None;
                }
                let ph_lvl = self.carried_level(template, Ab::PHANTASM);
                if ph_lvl == 0 || !self.has_scepter(template) {
                    return None;
                }
                let is_phantasm = self.modifiers.get(ill_ent).is_some_and(|mods| {
                    mods.active().any(|h| {
                        h.kind == Mk::Illusion
                            && h.inflictor == Some(Inflictor::Ability(Ab::PHANTASM))
                    })
                });
                if is_phantasm {
                    return None;
                }
                let tf = *self.transform.get(ill_ent)?;
                Some((template, ill_ent, tf, usize::from(ph_lvl - 1)))
            })
            .collect();
        for (ck, ill_ent, tf, ph_lvl) in triggers {
            let bonus_chance = self.lv_int(ck, &PHANTASM_V.bonus_illusion_chance, ph_lvl);
            let bonus_count = self
                .lv_int(ck, &PHANTASM_V.bonus_illusion_count, ph_lvl)
                .max(0) as usize;
            if bonus_chance <= 0 || bonus_count == 0 {
                continue;
            }
            if self.spell_choice_about(ck, ill_ent).below(100) < bonus_chance as u32 {
                let dur = self.lv_ticks(ck, &PHANTASM_V.illusion_duration, ph_lvl);
                for nth in 0..bonus_count {
                    let pos = self.illusion_ring_pos(ck, tf, nth, bonus_count);
                    self.spawn_phantasm_illusion(
                        ck,
                        ck,
                        (pos, tf.facing),
                        dur,
                        Inflictor::Ability(Ab::PHANTASM),
                        ph_lvl,
                    );
                }
            }
        }
    }

    fn tick_phantasm_splits(&mut self) {
        // 1. Phantasm invulnerability split completion.
        let mut ready_splits = Vec::new();
        let mut splits = std::mem::take(&mut self.wave5a.phantasm_splits);
        splits.retain_mut(|s| {
            if !self.alive(s.caster) {
                return false;
            }
            if s.ticks_left <= 1 {
                ready_splits.push((s.caster, usize::from(s.level)));
                false
            } else {
                s.ticks_left -= 1;
                true
            }
        });
        self.wave5a.phantasm_splits = splits;
        for (caster, lvl) in ready_splits {
            self.finish_phantasm_split(caster, lvl);
        }
    }

    /// Armageddon's passive speed: it builds each tick Chaos Knight walks, drains while he
    /// stands, and is lost when he attacks ([`World::lose_armageddon_speed`]). Being carried by
    /// forced motion is not walking.
    fn tick_armageddon_speed(&mut self) {
        let carriers = self.snapshot_carrier(Carrier::Ability(Ab::ARMAGEDDON), false);
        for unit in carriers.iter().copied() {
            if !self.alive(unit)
                || self.wears_illusion(unit)
                || self.carried_level(unit, Ab::ARMAGEDDON) == 0
            {
                continue;
            }
            if self.pos(unit).is_none() {
                continue;
            }
            if !self.passive_active(unit, Ab::ARMAGEDDON) {
                self.wave5a.armageddon_speeds.retain(|s| s.unit != unit);
                if self.has_effect(unit, Ef::ARMAGEDDON_SPEED) {
                    self.remove_stat_modifiers_where(unit, RemovalReason::Expired, |h| {
                        h.kind.effect_id() == Ef::ARMAGEDDON_SPEED
                    });
                }
                continue;
            }
            let ticks_per_second = rules::TICKS_PER_SECOND as i32;
            let max_steps = self.lv_int(unit, &ARMA_V.max_bonus_speed, 0) * ticks_per_second;
            let gain = self.lv_int(unit, &ARMA_V.speed_per_second, 0);
            let drain_mult = self.lv_int(unit, &ARMA_V.drain_rate_multiplier, 0).max(1);
            let walked = self
                .motion
                .get(unit)
                .is_some_and(|motion| motion.still == 0 && motion.delta != Vec2::ZERO);
            let entry = if let Some(s) = self
                .wave5a
                .armageddon_speeds
                .iter_mut()
                .find(|s| s.unit == unit)
            {
                s
            } else if self.wave5a.armageddon_speeds.len() < MAX_ARMAGEDDON_UNITS {
                let index = self.wave5a.armageddon_speeds.len();
                self.wave5a.armageddon_speeds.push(ArmageddonSpeed {
                    unit,
                    bonus_steps: 0,
                });
                &mut self.wave5a.armageddon_speeds[index]
            } else {
                continue;
            };
            let previous = entry.bonus_steps;
            entry.bonus_steps = if walked {
                (previous + gain).min(max_steps)
            } else {
                (previous - gain * drain_mult).max(0)
            };
            if entry.bonus_steps != previous {
                if entry.bonus_steps > 0 {
                    let kind = Mk::stat_mod(Ef::ARMAGEDDON_SPEED, StatDelta::ZERO, ModFlags::NONE);
                    let modifier = Modifier::from_delta(
                        kind,
                        Some(unit),
                        Some(Inflictor::Ability(Ab::ARMAGEDDON)),
                        None,
                    )
                    .with_extra(ModifierExtra {
                        move_speed_flat: Fixed::from_ratio(entry.bonus_steps, ticks_per_second),
                        ..ModifierExtra::default()
                    });
                    self.put_modifier(unit, modifier);
                } else {
                    self.remove_modifiers_where(unit, RemovalReason::Expired, |h| {
                        h.kind.effect_id() == Ef::ARMAGEDDON_SPEED
                    });
                }
                self.ensure_stats(unit);
            }
        }
        self.recycle_entity_snapshot(carriers);
    }

    /// An attack throws away the speed Armageddon built.
    pub(crate) fn lose_armageddon_speed(&mut self, unit: Entity) {
        let Some(entry) = self
            .wave5a
            .armageddon_speeds
            .iter_mut()
            .find(|s| s.unit == unit && s.bonus_steps > 0)
        else {
            return;
        };
        entry.bonus_steps = 0;
        self.remove_modifiers_where(unit, RemovalReason::Expired, |h| {
            h.kind.effect_id() == Ef::ARMAGEDDON_SPEED
        });
        self.ensure_stats(unit);
    }

    fn tick_armageddon_charge(&mut self, charge: &mut crate::game::ArmageddonCharge) -> bool {
        let caster = charge.caster;
        if self.action_control(caster).interrupts_movement_channel() || self.is_out_of_world(caster)
        {
            self.finish_armageddon_charge(charge);
            return false;
        }
        if let Some(started) = charge.windup_started {
            if self.tick.saturating_sub(started) < self.armageddon_windup(caster) {
                return true;
            }
            self.launch_armageddon(charge);
        }
        let Some(from) = self.pos(caster) else {
            return false;
        };
        let step = self.armageddon_step(charge);
        let next = clamp_to_map(move_towards(from, from + charge.dir, step));
        self.move_pushed_unit(caster, next);
        if next != from
            && let Some(tf) = self.transform.get_mut(caster)
        {
            tf.facing = facing_towards(from, next);
        }
        let hit_r = self.lv_int(caster, &ARMA_V.hit_radius, 0);
        self.fell_trees_along(from, next, hit_r, caster);
        for &ill in &charge.illusions {
            if self.alive(ill)
                && let Some(ill_from) = self.pos(ill)
            {
                let ill_next = clamp_to_map(move_towards(ill_from, ill_from + charge.dir, step));
                self.move_pushed_unit(ill, ill_next);
                self.fell_trees_along(ill_from, ill_next, hit_r, caster);
                if ill_next != ill_from
                    && let Some(tf) = self.transform.get_mut(ill)
                {
                    tf.facing = facing_towards(ill_from, ill_next);
                }
            }
        }
        for enemy in self.enemy_area_targets(caster, next, crate::game::Radius::aoe(hit_r), true) {
            if !charge.hit_targets.contains(&enemy)
                && charge.hit_targets.len() < MAX_ARMAGEDDON_HITS
            {
                charge.hit_targets.push(enemy);
                self.perform_instant_attack(InstantAttackSpec::with_procs(caster, enemy));
                for &ill in &charge.illusions {
                    if self.alive(ill) {
                        self.perform_instant_attack(InstantAttackSpec::with_procs(ill, enemy));
                    }
                }
            }
        }
        if charge.ticks_left <= 1 {
            self.finish_armageddon_charge(charge);
            false
        } else {
            charge.ticks_left -= 1;
            true
        }
    }

    /// How far a charge goes this tick: slower the nearer it is to either end of its run.
    fn armageddon_step(&self, charge: &ArmageddonCharge) -> Fixed {
        let caster = charge.caster;
        let speed = charge.speed_bonus
            + self
                .stats
                .get(caster)
                .map_or(Fixed::ZERO, |stats| stats.move_speed);
        let paced = |ticks: u16, ramp: u32| {
            let ramp = ramp.max(1);
            speed.mul_ratio(u32::from(ticks).min(ramp) as i32, ramp as i32)
        };
        let run = charge.run_ticks.saturating_sub(charge.ticks_left) + 1;
        let gathering = paced(run, self.lv_ticks(caster, &ARMA_V.charge_accel_time, 0));
        let fading = paced(
            charge.ticks_left.saturating_sub(1),
            self.lv_ticks(caster, &ARMA_V.charge_decel_time, 0),
        );
        dotaoss_core::per_tick(gathering.min(fading))
    }

    fn finish_armageddon_charge(&mut self, charge: &crate::game::ArmageddonCharge) {
        let caster = charge.caster;
        self.remove_stat_modifiers_where(caster, RemovalReason::Expired, |h| {
            matches!(
                h.kind.effect_id(),
                Ef::ARMAGEDDON_CHARGE | Ef::ARMAGEDDON_WINDUP
            )
        });
        for &ill in &charge.illusions {
            self.remove_stat_modifiers_where(ill, RemovalReason::Expired, |h| {
                h.kind.effect_id() == Ef::ARMAGEDDON_CHARGE
            });
        }
    }
}
