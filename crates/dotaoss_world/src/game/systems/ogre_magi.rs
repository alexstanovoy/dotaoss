//! Ogre Magi (`npc_dota_hero_ogre_magi`): Fireblast, Ignite, Bloodlust, Unrefined Fireblast
//! (Scepter), Fire Shield (Shard), Dumb Luck (innate), and Multicast.

use dotaoss_core::heroes::ogre_magi::stats::BloodlustForm;
use dotaoss_core::{
    Control, Dispel, Laying, ModFlags, ModifierKind as Mk, StatDelta, ability_def, item_def,
    kind_def, rules,
};
use dotaoss_proto::{
    AbilityId as Ab, Aim, DamageKind, EffectId as Ef, ItemId, Target, Team, UnitKind, Vec2,
};

use crate::engine::Entity;
use crate::game::{
    Landed, MAX_MULTICAST_PENDING, MulticastKind, PendingMulticast, Purpose, Radius,
    TrackingPayload, TrackingProjectile, World, wire_id,
};
use dotaoss_core::heroes::ogre_magi::data::{
    OGRE_MAGI_BLOODLUST_V as BLOODLUST_V, OGRE_MAGI_FIREBLAST_V as FIREBLAST_V,
    OGRE_MAGI_IGNITE_V as IGNITE_V, OGRE_MAGI_MULTICAST_V as MULTICAST_V,
    OGRE_MAGI_SMASH_V as SHIELD_V, OGRE_MAGI_UNREFINED_FIREBLAST_V as UNREFINED_V,
};

/// Returns `true` for targeted offensive items that Ogre Magi's Multicast can repeat.
/// Excludes non-multicastable items such as Helm of the Dominator / Overlord (`UseSpec::Dominate`).
fn is_multicastable_item(id: ItemId) -> bool {
    let Some(def) = item_def(id) else {
        return false;
    };
    def.ally.is_none()
        && matches!(def.aim, Some(Aim::Unit))
        && !matches!(def.effect, dotaoss_core::UseSpec::Dominate { .. })
}

impl World {
    /// Explicit friendly-only target validation for Bloodlust and Fire Shield (supports heroes,
    /// basic units, and buildings on the caster's team; excludes wards and couriers).
    pub(crate) fn valid_ogre_friendly_target(
        &self,
        caster: Entity,
        ability: Ab,
        on: Entity,
    ) -> bool {
        if self.team.get(on) != self.team.get(caster) {
            return false;
        }
        let Some(def) = ability_def(ability) else {
            return false;
        };
        self.kind.get(on).is_some_and(|&k| {
            !matches!(k, UnitKind::Ward | UnitKind::Courier) && def.targets.takes(k, true)
        })
    }

    /// Rolls Ogre Magi's Multicast extra wave count (`0..=3`) using Strength-scaled chances
    /// (AD-ready: keyed on `AbilityId::MULTICAST`, respects Break).
    fn roll_multicast_extra(&mut self, caster: Entity) -> u8 {
        if self.broken(caster) || self.wears_illusion(caster) {
            return 0;
        }
        let mc_lvl = self.carried_level(caster, Ab::MULTICAST);
        if mc_lvl == 0 {
            return 0;
        }
        let idx = usize::from(mc_lvl - 1);
        let str_div = self
            .lv_int(caster, &MULTICAST_V.strength_for_one_pct, idx)
            .max(1);
        let caster_str = self
            .stats
            .get(caster)
            .map_or(0, |s| s.attributes.strength.to_int().max(0));
        let bonus = caster_str / str_div;
        let c2 = self.lv_int(caster, &MULTICAST_V.multicast_2_times, idx);
        let c3 = self.lv_int(caster, &MULTICAST_V.multicast_3_times, idx);
        let c4 = self.lv_int(caster, &MULTICAST_V.multicast_4_times, idx);
        let p4 = if c4 > 0 {
            (c4 + bonus).clamp(0, 100)
        } else {
            0
        };
        let p3 = if c3 > 0 {
            (c3 + bonus).clamp(0, 100)
        } else {
            0
        };
        let p2 = if c2 > 0 {
            (c2 + bonus).clamp(0, 100)
        } else {
            0
        };
        let roll = self.rng.global(Purpose::Crit).below(100) as i32;
        if roll < p4 {
            3
        } else if roll < p3 {
            2
        } else if roll < p2 {
            1
        } else {
            0
        }
    }

    fn enqueue_multicast(
        &mut self,
        caster: Entity,
        kind: MulticastKind,
        target: Entity,
        delay_ticks: u32,
    ) {
        let extra = self.roll_multicast_extra(caster);
        if extra == 0 || self.wave5a.multicasts.len() >= MAX_MULTICAST_PENDING {
            return;
        }
        let delay = delay_ticks.clamp(1, u32::from(u16::MAX)) as u16;
        self.wave5a.multicasts.push(PendingMulticast {
            caster,
            kind,
            target,
            used_targets: vec![target],
            ticks_left: delay,
            delay_ticks: delay,
            waves_left: extra,
        });
    }

    /// Hooks into `World::begin_item` to queue Multicast waves for targeted offensive items.
    pub(crate) fn on_item_cast_ogre_magi(&mut self, caster: Entity, item: ItemId, target: Target) {
        if !is_multicastable_item(item) {
            return;
        }
        let Target::Unit(id) = target else {
            return;
        };
        let Some(on) = self.of_wire(id) else {
            return;
        };
        if !self.foes(caster, on) {
            return;
        }
        let delay = self
            .lv_ticks(caster, &FIREBLAST_V.multicast_delay, 0)
            .max(1);
        self.enqueue_multicast(caster, MulticastKind::Item { id: item }, on, delay);
    }

    fn apply_fireblast_hit(&mut self, caster: Entity, lvl: usize, on: Entity, ability: Ab) {
        if !self.alive(on)
            || self
                .stats
                .get(on)
                .is_some_and(|s| s.invulnerable || s.out_of_world)
        {
            return;
        }
        let (dmg, stun_ticks) = if ability == Ab::UNREFINED_FIREBLAST {
            let base = self.lv_int(caster, &UNREFINED_V.base_damage, 0);
            let mult_milli = self.lv(caster, &UNREFINED_V.str_multiplier, 0).0;
            let caster_str = self
                .stats
                .get(caster)
                .map_or(0, |s| s.attributes.strength.to_int().max(0));
            let dmg = base + (caster_str * mult_milli) / 1000;
            let stun = self.lv_ticks(caster, &UNREFINED_V.stun_duration, 0);
            (dmg, stun)
        } else {
            let dmg = self.lv_int(caster, &FIREBLAST_V.fireblast_damage, lvl);
            let stun = self.lv_ticks(caster, &FIREBLAST_V.stun_duration, lvl);
            (dmg, stun)
        };
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);
        if dmg > 0 {
            self.push_spell_hit(Some(caster), ability, on, dmg, DamageKind::Magical, amp);
        }
        if stun_ticks > 0 {
            let stun = Mk::Control {
                control: Control::Stun,
                effect: Ef::STUNNED,
            };
            self.apply_ability_stat_mod(on, stun, Some(caster), ability, Some(stun_ticks));
        }
    }

    /// Q — Fireblast: instant stun and Magical damage. Multicastable!
    pub(crate) fn cast_fireblast(&mut self, caster: Entity, lvl: usize, target: Target) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, Ab::FIREBLAST, target, None, false) else {
            return false;
        };
        self.apply_fireblast_hit(caster, lvl, uc.target, Ab::FIREBLAST);
        if !self.item_wave_c.reflecting {
            let delay = self.lv_ticks(caster, &FIREBLAST_V.multicast_delay, lvl);
            self.enqueue_multicast(
                caster,
                MulticastKind::Ability {
                    id: Ab::FIREBLAST,
                    level: lvl as u8,
                },
                uc.target,
                delay,
            );
        }
        true
    }

    /// D — Unrefined Fireblast (Scepter): costs 35% of current mana, deals STR-scaling Magical
    /// damage and stun. Multicastable!
    pub(crate) fn cast_unrefined_fireblast(&mut self, caster: Entity, target: Target) -> bool {
        if !self.has_scepter(caster) {
            return false;
        }
        let Some(uc) =
            self.validate_unit_cast(caster, Ab::UNREFINED_FIREBLAST, target, None, false)
        else {
            return false;
        };
        self.apply_fireblast_hit(caster, 0, uc.target, Ab::UNREFINED_FIREBLAST);
        if !self.item_wave_c.reflecting {
            let delay = self.lv_ticks(caster, &UNREFINED_V.multicast_delay, 0);
            self.enqueue_multicast(
                caster,
                MulticastKind::Ability {
                    id: Ab::UNREFINED_FIREBLAST,
                    level: 0,
                },
                uc.target,
                delay,
            );
        }
        true
    }

    fn launch_ignite_projectile(
        &mut self,
        caster: Entity,
        lvl: usize,
        target: Entity,
        blockable: bool,
    ) {
        let speed = self.lv_int(caster, &IGNITE_V.projectile_speed, lvl);
        self.spawn_spell_projectile(
            caster,
            target,
            Ab::IGNITE,
            speed,
            true,
            0,
            DamageKind::Magical,
            0,
            None,
            0,
            0,
            false,
            blockable,
        );
    }

    fn pick_ignite_secondary(
        &self,
        caster: Entity,
        center: Vec2,
        radius: i32,
        exclude: Option<Entity>,
    ) -> Option<Entity> {
        let mut candidates: Vec<(bool, bool, bool, i64, Entity)> = self
            .enemy_area_targets(caster, center, crate::game::Radius::aoe(radius), true)
            .into_iter()
            .filter(|&e| Some(e) != exclude && self.can_see_of(caster, e))
            .filter_map(|e| {
                let d2 = self.pos(e)?.distance_squared(center);
                let is_bkb =
                    self.is_debuff_immune(e) || self.stats.get(e).is_some_and(|s| s.spell_immune);
                let already = self.has_effect(e, Ef::OGRE_IGNITE);
                let not_hero = !self.is_hero(e);
                Some((is_bkb, already, not_hero, d2, e))
            })
            .collect();
        candidates.sort_by_key(|&(is_bkb, already, not_hero, d2, e)| {
            (is_bkb, already, not_hero, d2, e.index().0)
        });
        candidates.first().map(|&(_, _, _, _, e)| e)
    }

    /// W — Ignite: launches tracking fireball at primary target plus 1 secondary enemy within
    /// `ignite_multicast_aoe` (1400). Multicastable!
    pub(crate) fn cast_ignite(&mut self, caster: Entity, lvl: usize, target: Target) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, Ab::IGNITE, target, None, false) else {
            return false;
        };
        self.launch_ignite_projectile(caster, lvl, uc.target, true);
        let aoe = self.lv_int(caster, &IGNITE_V.ignite_multicast_aoe, lvl);
        if let Some(secondary) = self.pick_ignite_secondary(caster, uc.from, aoe, Some(uc.target)) {
            self.launch_ignite_projectile(caster, lvl, secondary, false);
        }
        if !self.item_wave_c.reflecting {
            let delay = self.lv_ticks(caster, &IGNITE_V.multicast_delay, lvl);
            self.enqueue_multicast(
                caster,
                MulticastKind::Ability {
                    id: Ab::IGNITE,
                    level: lvl as u8,
                },
                uc.target,
                delay,
            );
        }
        true
    }

    /// Resolves Ignite impact: applies (or extends duration of) slowing Magical DoT.
    pub(crate) fn ignite_impact(&mut self, proj: TrackingProjectile) {
        let (owner, target) = (proj.owner, proj.target);
        if !self.alive(target)
            || self
                .stats
                .get(target)
                .is_some_and(|s| s.invulnerable || s.out_of_world)
        {
            return;
        }
        let lvl = usize::from(self.carried_level(owner, Ab::IGNITE).max(1) - 1);
        let dur = self.lv_ticks(owner, &IGNITE_V.duration, lvl);
        let mut burn = self.lv_int(owner, &IGNITE_V.burn_damage, lvl);
        // Each impact restarts the one-second burn interval, carrying over
        // the remaining duration and the stronger burn.
        let mut remaining = 0;
        self.remove_modifiers_where(target, crate::game::RemovalReason::Replaced, |held| {
            let Mk::Periodic {
                effect: Ef::OGRE_IGNITE,
                amount,
                ..
            } = held.kind
            else {
                return false;
            };
            remaining = held.ticks_left.unwrap_or(0);
            burn = burn.max(amount);
            true
        });
        let kind = Mk::Periodic {
            effect: Ef::OGRE_IGNITE,
            interval_ticks: rules::TICKS_PER_SECOND as u16,
            amount: burn,
            kind: DamageKind::Magical,
            is_heal: false,
            lethal: true,
            since: self.tick,
            delta: dotaoss_core::PeriodicStats::of(
                self.laid_stat(Ef::OGRE_IGNITE, owner, lvl).delta,
            ),
            flags: ModFlags::NONE,
        };
        let added = self.resisted_ticks_on(target, Some(owner), kind, dur);
        let mut ignite = crate::game::Modifier::new(
            kind,
            Some(owner),
            Some(dotaoss_proto::Inflictor::Ability(Ab::IGNITE)),
            Some(remaining.saturating_add(added)),
        );
        ignite.flags = ignite
            .flags
            .with_tick_schedule(dotaoss_core::TickSchedule::ImmediateAndFinal);
        self.apply_modifier(super::modifiers::ApplyCtx::fixed(target), ignite);
        self.ensure_stats(target);
    }

    fn apply_bloodlust_to(&mut self, caster: Entity, lvl: usize, on: Entity) {
        if self.team.get(on) != self.team.get(caster)
            || !self.alive(on)
            || (!self.structure(on) && self.stats.get(on).is_some_and(|s| s.invulnerable))
        {
            return;
        }
        let dur = self.lv_ticks(caster, &BLOODLUST_V.duration, lvl);
        let bonus = {
            let values = self.caster_values(caster);
            let laying = Laying::new(lvl, &values).with_form(if on == caster {
                BloodlustForm::Own
            } else {
                BloodlustForm::Ally
            });
            Self::effect_stat(Ef::BLOODLUST, &laying).delta
        };
        let buff = Mk::stat_mod(Ef::BLOODLUST, bonus, ModFlags::NONE);
        self.apply_ability_stat_mod(on, buff, Some(caster), Ab::BLOODLUST, Some(dur));
    }

    /// E — Bloodlust: friendly-only (heroes, creeps, buildings) movement & attack speed buff.
    /// Multicastable to nearby allies!
    pub(crate) fn cast_bloodlust(&mut self, caster: Entity, lvl: usize, target: Target) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, Ab::BLOODLUST, target, None, true) else {
            return false;
        };
        if self.team.get(uc.target) != self.team.get(caster)
            || (!self.structure(uc.target)
                && self.stats.get(uc.target).is_some_and(|s| s.invulnerable))
        {
            return false;
        }
        self.apply_bloodlust_to(caster, lvl, uc.target);
        if !self.item_wave_c.reflecting {
            let delay = self
                .lv_ticks(caster, &FIREBLAST_V.multicast_delay, 0)
                .max(1);
            self.enqueue_multicast(
                caster,
                MulticastKind::Ability {
                    id: Ab::BLOODLUST,
                    level: lvl as u8,
                },
                uc.target,
                delay,
            );
        }
        true
    }

    fn apply_fire_shield_to(&mut self, caster: Entity, on: Entity) {
        if self.team.get(on) != self.team.get(caster) || !self.alive(on) {
            return;
        }
        let attacks = self.lv_int(caster, &SHIELD_V.attacks, 0).max(1) as u16;
        let dur = self.lv_ticks(caster, &SHIELD_V.duration, 0);
        let shield = Mk::Stacks {
            effect: Ef::FIRE_SHIELD,
            dispel: Dispel::Basic,
            stacks: attacks,
            max_stacks: attacks,
            per_stack: StatDelta::ZERO,
        };
        self.apply_ability_stat_mod(on, shield, Some(caster), Ab::FIRE_SHIELD, Some(dur));
    }

    /// F — Fire Shield (Shard): friendly-only layered attack-damage reduction shield firing
    /// retaliatory fireballs at attackers. Multicastable to nearby allies!
    pub(crate) fn cast_fire_shield(&mut self, caster: Entity, target: Target) -> bool {
        if !self.has_shard(caster) {
            return false;
        }
        let Some(uc) = self.validate_unit_cast(caster, Ab::FIRE_SHIELD, target, None, false) else {
            return false;
        };
        if self.team.get(uc.target) != self.team.get(caster) {
            return false;
        }
        self.apply_fire_shield_to(caster, uc.target);
        if !self.item_wave_c.reflecting {
            let delay = self
                .lv_ticks(caster, &FIREBLAST_V.multicast_delay, 0)
                .max(1);
            self.enqueue_multicast(
                caster,
                MulticastKind::Ability {
                    id: Ab::FIRE_SHIELD,
                    level: 0,
                },
                uc.target,
                delay,
            );
        }
        true
    }

    /// Where a multicast of a friendly `ability` lands next (7.36): on the Ogre himself, then on
    /// heroes, then on buildings, then on creeps, nearest first, never on a unit that already
    /// wears `effect` nor on the unit the cast was aimed at.
    fn pick_friendly_multicast_target(
        &self,
        caster: Entity,
        center: Vec2,
        radius: i32,
        ability: Ab,
        effect: Ef,
        exclude: Entity,
    ) -> Option<Entity> {
        let query = self.ability_area(caster, ability, center, Radius::aoe(radius))?;
        let tier = |unit: Entity| match unit {
            _ if unit == caster => 0,
            _ if self.is_hero(unit) => 1,
            _ if self.kind.get(unit).is_some_and(|&k| kind_def(k).structure) => 2,
            _ => 3,
        };
        let open = self
            .area_targets(query)
            .into_iter()
            .filter(|&unit| unit != exclude && !self.has_effect(unit, effect));
        self.best_ranked(caster, None, open, |unit| {
            let away = self.pos(unit).map(|at| at.distance_squared(center));
            (tier(unit), away)
        })
    }

    /// Fire Shield retaliation launched when a qualifying enemy hero attack spends a charge.
    pub(crate) fn launch_fire_shield_retaliation(
        &mut self,
        target: Entity,
        shield_caster: Entity,
        attacker: Entity,
    ) {
        if !self.alive(attacker) || !self.foes(target, attacker) {
            return;
        }
        let dmg = self.lv_int(shield_caster, &SHIELD_V.damage, 0);
        let speed = self.lv_int(shield_caster, &SHIELD_V.projectile_speed, 0);
        let from = self.pos(target).unwrap_or(Vec2::ZERO);
        let to = self.pos(attacker).unwrap_or(from);
        let side = self.team.get(target).copied().unwrap_or(Team::Neutral);
        let amp = self.outgoing_spell_amp_bp(Some(shield_caster), DamageKind::Magical);
        self.spawn_tracking_projectile(
            from,
            side,
            TrackingProjectile {
                owner: shield_caster,
                target: attacker,
                last_pos: to,
                speed: speed.max(1),
                disjointable: true,
                payload: TrackingPayload::SpellHit {
                    lance_summon: None,
                    ability: Ab::FIRE_SHIELD,
                    damage: dmg,
                    damage_kind: DamageKind::Magical,
                    damage_amp_bp: amp,
                    stun_ticks: 0,
                    modifier: None,
                    modifier_ticks: 0,
                    aoe_radius: 0,
                    pierces_bkb: true,
                    blockable: false,
                    reflected: false,
                    source_team: side,
                },
            },
        );
    }

    #[inline(never)]
    pub(crate) fn on_damage_ogre_magi(&mut self, _felt: &[Landed]) {}

    /// L25 talent (`special_bonus_unique_ogre_magi_3`): 17% chance on attack to cast Fireblast on
    /// the attacked enemy.
    pub(crate) fn on_attack_landed_ogre_magi(&mut self, by: Entity, on: Entity) {
        if self.broken(by)
            || self.wears_illusion(by)
            || !self.foes(by, on)
            || self.structure(on)
            || matches!(self.kind.get(on), Some(UnitKind::Ward | UnitKind::Courier))
        {
            return;
        }
        let fb_lvl = self.carried_level(by, Ab::FIREBLAST);
        if fb_lvl == 0 {
            return;
        }
        let idx = usize::from(fb_lvl - 1);
        let proc_pct = self.lv_int(by, &FIREBLAST_V.fireblast_proc, idx);
        if proc_pct > 0 && self.rng.global(Purpose::Crit).below(100) < proc_pct as u32 {
            self.apply_fireblast_hit(by, idx, on, Ab::FIREBLAST);
            let delay = self.lv_ticks(by, &FIREBLAST_V.multicast_delay, idx);
            self.enqueue_multicast(
                by,
                MulticastKind::Ability {
                    id: Ab::FIREBLAST,
                    level: idx as u8,
                },
                on,
                delay,
            );
        }
    }

    fn valid_multicast_item_target(
        &self,
        caster: Entity,
        def: &dotaoss_core::ItemDef,
        e: Entity,
    ) -> bool {
        if !self.can_see_of(caster, e) {
            return false;
        }
        if matches!(def.effect, dotaoss_core::UseSpec::Transmute) {
            let is_creep = self.kind.get(e).is_some_and(|&k| {
                matches!(
                    k,
                    UnitKind::CreepMelee
                        | UnitKind::CreepRanged
                        | UnitKind::CreepFlagbearer
                        | UnitKind::CreepSiege
                        | UnitKind::CreepNeutral
                )
            });
            return is_creep && !self.def.get(e).is_some_and(|d| d.0.ancient);
        }
        true
    }

    /// Advances queued Ogre Magi Multicast waves by one tick.
    #[inline(never)]
    pub(crate) fn tick_ogre_magi(&mut self) {
        let mut pending = std::mem::take(&mut self.wave5a.multicasts);
        let mut next_pending = Vec::with_capacity(pending.len());
        for mut mc in pending.drain(..) {
            if !self.alive(mc.caster) {
                continue;
            }
            if mc.ticks_left > 1 {
                mc.ticks_left -= 1;
                next_pending.push(mc);
                continue;
            }
            if let Some(origin) = self.pos(mc.caster) {
                match mc.kind {
                    MulticastKind::Ability { id, level } => {
                        self.repeat_multicast_ability(mc.caster, origin, mc.target, id, level);
                    }
                    MulticastKind::Item { id } => self.repeat_multicast_item(&mut mc, origin, id),
                }
            }
            if mc.waves_left > 1 {
                mc.waves_left -= 1;
                mc.ticks_left = mc.delay_ticks;
                next_pending.push(mc);
            }
        }
        self.wave5a.multicasts = next_pending;
    }

    fn repeat_multicast_ability(
        &mut self,
        caster: Entity,
        origin: Vec2,
        target: Entity,
        id: Ab,
        level: u8,
    ) {
        let lvl = usize::from(level);
        match id {
            Ab::FIREBLAST | Ab::UNREFINED_FIREBLAST => {
                self.apply_fireblast_hit(caster, lvl, target, id);
            }
            Ab::IGNITE => {
                let aoe = self.lv_int(caster, &IGNITE_V.ignite_multicast_aoe, lvl);
                if let Some(t) = self
                    .pick_ignite_secondary(caster, origin, aoe, None)
                    .or_else(|| self.alive(target).then_some(target))
                {
                    self.launch_ignite_projectile(caster, lvl, t, false);
                }
            }
            Ab::BLOODLUST => {
                let aoe = self.lv_int(caster, &BLOODLUST_V.multicast_bloodlust_aoe, lvl);
                if let Some(ally) = self.pick_friendly_multicast_target(
                    caster,
                    origin,
                    aoe,
                    Ab::BLOODLUST,
                    Ef::BLOODLUST,
                    target,
                ) {
                    self.apply_bloodlust_to(caster, lvl, ally);
                }
            }
            Ab::FIRE_SHIELD => {
                let aoe = self.lv_int(caster, &SHIELD_V.multicast_fireshield_aoe, 0);
                if let Some(ally) = self.pick_friendly_multicast_target(
                    caster,
                    origin,
                    aoe,
                    Ab::FIRE_SHIELD,
                    Ef::FIRE_SHIELD,
                    target,
                ) {
                    self.apply_fire_shield_to(caster, ally);
                }
            }
            _ => {}
        }
    }

    fn repeat_multicast_item(&mut self, mc: &mut PendingMulticast, origin: Vec2, id: ItemId) {
        let caster = mc.caster;
        if let Some(def) = item_def(id) {
            let search_r = (def.cast_range + 600).max(600);
            // Dota 7.42: item Multicast only targets distinct other valid enemies;
            // never falls back to hitting the same target multiple times.
            let next_target = self
                .enemy_area_targets(caster, origin, crate::game::Radius::aoe(search_r), false)
                .into_iter()
                .find(|&e| {
                    !mc.used_targets.contains(&e)
                        && self.valid_multicast_item_target(caster, def, e)
                });
            if let Some(t) = next_target {
                mc.used_targets.push(t);
                let slot = self
                    .inventory
                    .get(caster)
                    .and_then(|bag| {
                        bag.slots
                            .iter()
                            .position(|s| s.as_ref().is_some_and(|st| st.id == id))
                    })
                    .unwrap_or(0);
                let prev = self.item_wave_c.reflecting;
                self.item_wave_c.reflecting = true;
                let _ = self.use_effect(caster, slot, (id, def), Target::Unit(wire_id(t)));
                self.item_wave_c.reflecting = prev;
            }
        }
    }
}
