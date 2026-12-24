//! Zeus's abilities: Arc Lightning, Lightning Bolt, Heavenly Jump, Nimbus (Scepter),
//! Lightning Hands (Shard), Thundergod's Wrath, and Static Field innate.

use dotaoss_core::{ModFlags, ModifierKind, UnitTargets, kind_def, rules};
use dotaoss_proto::{
    AbilityId, DamageKind, EffectId, Fixed, Inflictor, Target, Team, UnitKind, Vec2,
};

use super::cadence::period_of;
use crate::engine::Entity;
use crate::game::{
    AreaQuery, ChainLife, CooldownAdjust, CrystalCloneHop, Hit, Modifier, ModifierExtra, Pierce,
    UnitFilter, World,
};
use dotaoss_core::heroes::zeus::HEAVENLY_JUMP_SHOCK_TICKS;
use dotaoss_core::heroes::zeus::data::{
    ZUUS_ARC_LIGHTNING_V, ZUUS_CLOUD_V, ZUUS_HEAVENLY_JUMP_V, ZUUS_LIGHTNING_BOLT_V,
    ZUUS_LIGHTNING_HANDS_V, ZUUS_STATIC_FIELD_V, ZUUS_THUNDERGODS_WRATH_V,
};

impl World {
    pub(crate) fn wears_effect(&self, unit: Entity, effect: EffectId) -> bool {
        self.modifiers
            .get(unit)
            .is_some_and(|m| m.active().any(|h| h.kind.effect_id() == effect))
    }

    /// Static Field innate: deals `damage_health_pct`% of target's current HP as Magical damage.
    pub(crate) fn apply_static_field(&mut self, caster: Entity, target: Entity) {
        self.apply_static_field_share(caster, target, 100);
    }

    /// Static Field at `share_pct` percent of its strength.
    pub(crate) fn apply_static_field_share(
        &mut self,
        caster: Entity,
        target: Entity,
        share_pct: i32,
    ) {
        let health = self.health.get(target).map_or(Fixed::ZERO, |h| h.hp);
        self.apply_static_field_to_health(caster, target, health, share_pct);
    }

    /// Static Field off a `health` that `target` has or had. What a Zeus who died left behind him
    /// still has it.
    fn apply_static_field_to_health(
        &mut self,
        caster: Entity,
        target: Entity,
        health: Fixed,
        share_pct: i32,
    ) {
        if self.wears_illusion(caster)
            || !self.passive_active(caster, AbilityId::STATIC_FIELD)
            || !self.has_ability_or_innate(caster, AbilityId::STATIC_FIELD)
            || !self.alive(target)
            || self.is_spell_blocked(target, false)
            || !self.kind.get(target).is_some_and(|&k| {
                !kind_def(k).structure && k != UnitKind::Ward && k != UnitKind::Courier
            })
        {
            return;
        }
        let pct_milli = self.lv(caster, &ZUUS_STATIC_FIELD_V.damage_health_pct, 0).0;
        let shared_hp = i64::from(health.to_int().max(0)) * i64::from(share_pct) / 100;
        let dmg = (shared_hp * i64::from(pct_milli) / 100_000) as i32;
        if dmg > 0 {
            self.push_spell_hit(
                Some(caster),
                AbilityId::STATIC_FIELD,
                target,
                dmg,
                DamageKind::Magical,
            );
        }
    }

    /// Q — Arc Lightning: unit-targeted chain lightning with L15 `-20%` cd/mana and L20 `+60` dmg.
    pub(crate) fn cast_arc_lightning(
        &mut self,
        caster: Entity,
        lvl: usize,
        target: Target,
    ) -> bool {
        let Some(uc) =
            self.validate_unit_cast(caster, AbilityId::ARC_LIGHTNING, target, None, false)
        else {
            return false;
        };
        let (dmg, leaps, rad, delay) = self.arc_lightning_params(caster, lvl);
        self.apply_static_field(caster, uc.target);
        self.spawn_chain_cast(
            caster,
            AbilityId::ARC_LIGHTNING,
            uc.target,
            dmg,
            DamageKind::Magical,
            100,
            leaps,
            rad,
            delay,
            ChainLife::EndsWithSource,
        );
        true
    }

    /// BlockBehavior::SkipPrimaryAndBounce: when Arc Lightning is blocked by Linken's Sphere
    /// on the primary target, skip primary damage/Static Field but still bounce to secondary foes.
    pub(crate) fn bounce_blocked_arc_lightning(
        &mut self,
        caster: Entity,
        lvl: usize,
        target: Target,
    ) {
        let Some(first) = self.unit_aimed_at(target).filter(|&u| self.alive(u)) else {
            return;
        };
        let arc = self.arc_lightning_params(caster, lvl);
        self.leap_arc_on(caster, first, arc, 100);
    }

    /// Has an Arc Lightning leap on from `first`, which it does not strike: each leap with
    /// `static_field_pct` percent of Static Field.
    fn leap_arc_on(
        &mut self,
        caster: Entity,
        first: Entity,
        (dmg, leaps, rad, delay): (i32, u8, i32, u32),
        static_field_pct: i32,
    ) {
        let (Some(side), Some(at)) = (self.team.get(caster).copied(), self.pos(first)) else {
            return;
        };
        if leaps == 0 {
            return;
        }
        let marker = self.spawn_placed(at, dotaoss_proto::Angle::default(), side);
        let reach = self.ability_reach(caster, AbilityId::ARC_LIGHTNING, rad);
        self.chain.insert(
            marker,
            crate::game::Chain {
                source: caster,
                inflictor: dotaoss_proto::Inflictor::Ability(AbilityId::ARC_LIGHTNING),
                at,
                struck: vec![first],
                leaps_left: leaps,
                damage: dmg,
                keep_pct: 100,
                radius: reach,
                delay,
                wait: delay,
                life: ChainLife::EndsWithSource,
                damage_kind: DamageKind::Magical,
                origin: self.running_cast_origin(Some(caster)),
                static_field_pct,
            },
        );
    }

    fn arc_lightning_params(&self, caster: Entity, lvl: usize) -> (i32, u8, i32, u32) {
        let dmg = self.lv_int(caster, &ZUUS_ARC_LIGHTNING_V.arc_damage, lvl);
        let jumps = self.lv_int(caster, &ZUUS_ARC_LIGHTNING_V.jump_count, lvl);
        let rad = self.lv_int(caster, &ZUUS_ARC_LIGHTNING_V.radius, lvl);
        let delay = self
            .lv_ticks(caster, &ZUUS_ARC_LIGHTNING_V.jump_delay, lvl)
            .max(1);
        let leaps = (jumps - 1).clamp(0, 255) as u8;
        (dmg, leaps, rad, delay)
    }

    pub(crate) fn strike_lightning_bolt(
        &mut self,
        caster: Entity,
        lvl: usize,
        spot: Vec2,
        primary: Option<Entity>,
    ) {
        self.light_up_bolt(caster, lvl, spot);
        let aoe = self.lv_int(caster, &ZUUS_LIGHTNING_BOLT_V.aoe_radius, lvl);
        let victims = if aoe > 0 {
            let mut list =
                self.enemy_area_targets(caster, spot, crate::game::Radius::aoe(aoe), true);
            if let Some(p) = primary
                && !list.contains(&p)
            {
                list.push(p);
            }
            list
        } else {
            self.area_targets_from(primary)
        };
        for v in victims {
            if self.alive(v) && !self.is_spell_blocked(v, false) {
                self.apply_static_field(caster, v);
                let blow = self.stun_with_bolt(caster, lvl, v);
                self.hits.push_back(blow);
            }
        }
    }

    /// Lets the side of `caster` see where a bolt strikes.
    fn light_up_bolt(&mut self, caster: Entity, lvl: usize, spot: Vec2) {
        let Some(side) = self.team.get(caster).copied() else {
            return;
        };
        let bolt = &ZUUS_LIGHTNING_BOLT_V;
        let sight_rad = self.lv_aoe(caster, &bolt.sight_radius_day, lvl);
        let ts_rad = self.lv_aoe(caster, &bolt.true_sight_radius, lvl);
        let sight_dur = self.lv_ticks(caster, &bolt.sight_duration, lvl);
        self.add_fow_viewer_with_truesight(side, spot, sight_rad, rules::units(ts_rad), sight_dur);
    }

    /// Stuns the victim of a bolt and answers the blow it is still to feel.
    fn stun_with_bolt(&mut self, caster: Entity, lvl: usize, victim: Entity) -> Hit {
        let bolt = &ZUUS_LIGHTNING_BOLT_V;
        let stun = self.lv_ticks(caster, &bolt.ministun_duration, lvl);
        self.apply_ability_mod(
            victim,
            ModifierKind::Stunned,
            Some(caster),
            AbilityId::LIGHTNING_BOLT,
            Some(stun),
        );
        Hit::spell_damage(
            Some(caster),
            Some(Inflictor::Ability(AbilityId::LIGHTNING_BOLT)),
            victim,
            self.lv_int(caster, &bolt.damage, lvl),
            DamageKind::Magical,
        )
    }

    /// W — Lightning Bolt: unit or ground-point target (`325` spread_aoe search), ministun, True Sight.
    pub(crate) fn cast_lightning_bolt(
        &mut self,
        caster: Entity,
        lvl: usize,
        target: Target,
    ) -> bool {
        match target {
            Target::Unit(_) => {
                let Some(uc) =
                    self.validate_unit_cast(caster, AbilityId::LIGHTNING_BOLT, target, None, false)
                else {
                    return false;
                };
                if !self.resolve_unit_spell_target(
                    caster,
                    uc.target,
                    AbilityId::LIGHTNING_BOLT,
                    self.item_wave_c.reflecting,
                ) {
                    return true;
                }
                self.strike_lightning_bolt(caster, lvl, uc.to, Some(uc.target));
                true
            }
            Target::Pos(_) => {
                let Some((_, spot, _)) =
                    self.validate_point_cast(caster, AbilityId::LIGHTNING_BOLT, target, None)
                else {
                    return false;
                };
                let spread = self.lv_int(caster, &ZUUS_LIGHTNING_BOLT_V.spread_aoe, lvl);
                let chosen = self
                    .enemy_area_targets(caster, spot, crate::game::Radius::aoe(spread), true)
                    .into_iter()
                    .min_by_key(|&e| {
                        let is_hero = self.kind.get(e) == Some(&UnitKind::Hero);
                        let d2 = self.pos(e).map_or(i64::MAX, |p| spot.distance_squared(p));
                        (!is_hero, d2)
                    });
                // Whom the bolt finds near the spot meets it as one it was aimed at.
                if let Some(on) = chosen
                    && !self.resolve_unit_spell_target(
                        caster,
                        on,
                        AbilityId::LIGHTNING_BOLT,
                        self.item_wave_c.reflecting,
                    )
                {
                    return true;
                }
                let strike_pos = chosen.and_then(|e| self.pos(e)).unwrap_or(spot);
                self.strike_lightning_bolt(caster, lvl, strike_pos, chosen);
                true
            }
            Target::None | Target::Vector { .. } | Target::VectorUnit { .. } => false,
        }
    }

    /// E — Heavenly Jump: leaps forward over `0.5s`, grants flying vision, and early in the hop
    /// shocks the enemies nearest to where it has taken him.
    pub(crate) fn cast_heavenly_jump(
        &mut self,
        caster: Entity,
        lvl: usize,
    ) -> Option<CooldownAdjust> {
        let jump = &ZUUS_HEAVENLY_JUMP_V;
        if !self.alive(caster) {
            return None;
        }
        let (pos, side) = (self.pos(caster)?, *self.team.get(caster)?);
        let cd = self.consume_ability_charge(caster, AbilityId::HEAVENLY_JUMP)?;

        let hop_dist = self.lv_int(caster, &jump.hop_distance, lvl);
        let hop_ticks = self.lv_ticks(caster, &jump.hop_duration, lvl).max(1);
        let hop = Modifier::from_delta(
            ModifierKind::periodic(
                EffectId::ZEUS_HEAVENLY_JUMP,
                period_of(hop_ticks),
                lvl as i32 + 1,
                DamageKind::Magical,
                false,
                true,
                self.tick,
                dotaoss_core::PeriodicStats::ZERO,
                ModFlags::NONE,
            ),
            Some(caster),
            Some(Inflictor::Ability(AbilityId::HEAVENLY_JUMP)),
            Some(hop_ticks),
        )
        .with_extra(ModifierExtra {
            periodic_first_beat: HEAVENLY_JUMP_SHOCK_TICKS,
            ..ModifierExtra::default()
        });
        self.put_modifier(caster, hop);
        let brads = self.transform.get(caster).map_or(0, |t| t.facing.brads);
        if self.crystal_maiden.clone_hops.len() >= crate::game::MAX_CLONE_HOPS {
            self.crystal_maiden.clone_hops.remove(0);
        }
        self.crystal_maiden.clone_hops.push(CrystalCloneHop::new(
            caster,
            brads,
            hop_dist,
            hop_ticks as u16,
        ));
        let vis_rad = self.lv_aoe(caster, &jump.vision_radius, lvl);
        let vis_dur = self.lv_ticks(caster, &jump.vision_duration, lvl);
        self.add_fow_viewer(side, pos, vis_rad, vis_dur);
        Some(cd)
    }

    /// The shock of a hop that was cast at `rank`.
    fn shock_heavenly_jump_targets(&mut self, caster: Entity, rank: i32) {
        let (Some(pos), Ok(lvl)) = (self.pos(caster), usize::try_from(rank - 1)) else {
            return;
        };
        let jump = &ZUUS_HEAVENLY_JUMP_V;
        let range = self.lv_int(caster, &jump.range, lvl);
        let max_targets = self.lv_int(caster, &jump.targets, lvl).max(1) as usize;
        let dmg = self.lv_int(caster, &jump.damage, lvl);
        let slow_dur = self.lv_ticks(caster, &jump.duration, lvl);
        let slow_mod = ModifierKind::stat_mod(
            EffectId::ZEUS_STATIC_FIELD_SLOW,
            self.laid_stat(EffectId::ZEUS_STATIC_FIELD_SLOW, caster, lvl)
                .delta,
            ModFlags::NONE,
        );
        let mut cands = self.enemy_area_targets(caster, pos, crate::game::Radius::aoe(range), true);
        cands.retain(|&e| self.can_see_of(caster, e));
        cands.sort_unstable_by_key(|&e| {
            let is_hero = self.kind.get(e) == Some(&UnitKind::Hero);
            let d2 = self.pos(e).map_or(i64::MAX, |p| pos.distance_squared(p));
            (!is_hero, d2, e.index().0)
        });
        for v in cands.into_iter().take(max_targets) {
            self.apply_static_field(caster, v);
            self.push_spell_hit(
                Some(caster),
                AbilityId::HEAVENLY_JUMP,
                v,
                dmg,
                DamageKind::Magical,
            );
            self.apply_ability_mod(
                v,
                slow_mod,
                Some(caster),
                AbilityId::HEAVENLY_JUMP,
                Some(slow_dur),
            );
        }
    }

    /// D (Scepter) — Nimbus: global storm cloud firing Lightning Bolts every `cloud_bolt_interval`.
    pub(crate) fn cast_nimbus(&mut self, caster: Entity, _lvl: usize, target: Target) -> bool {
        if !self.alive(caster) || !self.has_scepter(caster) {
            return false;
        }
        let Some((_, spot, _)) = self.validate_point_cast(caster, AbilityId::NIMBUS, target, None)
        else {
            return false;
        };
        let dur = self.lv_ticks(caster, &ZUUS_CLOUD_V.cloud_duration, 0);
        let hits = self
            .lv_int(caster, &ZUUS_CLOUD_V.tooltip_fragile_pips, 0)
            .max(1) as u16;
        let rad = self.lv_int(caster, &ZUUS_CLOUD_V.cloud_radius, 0);
        let interval = self
            .lv_ticks(caster, &ZUUS_CLOUD_V.cloud_bolt_interval, 0)
            .max(1) as u16;
        let cloud = self.spawn_timed_summon(
            caster,
            AbilityId::NIMBUS,
            &dotaoss_core::heroes::zeus::NIMBUS_UNIT,
            spot,
            dur,
            Some(hits),
            0,
        );
        let kind = ModifierKind::periodic(
            EffectId::ZEUS_CLOUD,
            period_of(interval),
            rad,
            DamageKind::Magical,
            false,
            true,
            self.tick,
            dotaoss_core::PeriodicStats::ZERO,
            ModFlags::NONE,
        );
        self.apply_ability_mod(cloud, kind, Some(caster), AbilityId::NIMBUS, None);
        self.strike_from_nimbus(cloud, caster, rad, true);
        true
    }

    /// A beat of what Zeus lays on his cloud or himself, or `false` if `held` is none of it.
    pub(crate) fn pulse_zeus(&mut self, wearer: Entity, held: &Modifier, amount: i32) -> bool {
        match held.effect_id() {
            EffectId::ZEUS_CLOUD => {
                if let Some(zeus) = held.source {
                    self.strike_from_nimbus(wearer, zeus, amount, false);
                }
                true
            }
            EffectId::ZEUS_HEAVENLY_JUMP => {
                self.shock_heavenly_jump_targets(wearer, amount);
                true
            }
            _ => false,
        }
    }

    /// A bolt of the cloud's on the enemy nearest to it. Static Field takes its share of the health
    /// left after the bolt, save for the bolt that comes with the cast: that share is taken of the
    /// health before it, as for any spell Zeus casts.
    fn strike_from_nimbus(&mut self, cloud: Entity, zeus: Entity, rad: i32, with_cast: bool) {
        let Some(cpos) = self.pos(cloud) else {
            return;
        };
        if !self.alive(cloud) {
            return;
        }
        let Some(bolt_lvl) = self
            .carried_level(zeus, AbilityId::LIGHTNING_BOLT)
            .checked_sub(1)
            .map(usize::from)
        else {
            return;
        };
        let Some(query) = self.enemy_area_query(zeus, cpos, crate::game::Radius::aoe(rad), true)
        else {
            return;
        };
        if let Some(on) = self.area_targets(query.nearest()).into_iter().next()
            && let Some(tpos) = self.pos(on)
        {
            // The cloud's bolt strikes one unit whatever a talent makes of Zeus's own.
            self.light_up_bolt(zeus, bolt_lvl, tpos);
            if with_cast {
                self.apply_static_field(zeus, on);
            }
            let blow = self.stun_with_bolt(zeus, bolt_lvl, on);
            self.resolve_single_hit_now(blow);
            if !with_cast {
                self.apply_static_field(zeus, on);
            }
        }
    }

    pub(crate) fn enable_lightning_hands(&mut self, caster: Entity) {
        let kind = ModifierKind::stat_mod(
            EffectId::ZEUS_LIGHTNING_HANDS,
            self.laid_stat(EffectId::ZEUS_LIGHTNING_HANDS, caster, 0)
                .delta,
            ModFlags::NONE,
        );
        self.apply_ability_mod(caster, kind, Some(caster), AbilityId::LIGHTNING_HANDS, None);
        if let Some(book) = self.abilities.get_mut(caster)
            && let Some(s) = book
                .slots
                .iter_mut()
                .find(|s| s.id == AbilityId::LIGHTNING_HANDS)
        {
            s.auto_cast = true;
        }
    }

    /// F (Shard) — Lightning Hands: toggles `+20` attack speed and attack-proc Arc Lightning.
    pub(crate) fn toggle_lightning_hands(&mut self, caster: Entity, _lvl: usize) -> bool {
        if !self.alive(caster) || !self.has_shard(caster) {
            return false;
        }
        if self.wears_effect(caster, EffectId::ZEUS_LIGHTNING_HANDS) {
            self.remove_modifiers_where(caster, crate::game::RemovalReason::Replaced, |h| {
                h.kind.effect_id() == EffectId::ZEUS_LIGHTNING_HANDS
            });
            if let Some(book) = self.abilities.get_mut(caster)
                && let Some(s) = book
                    .slots
                    .iter_mut()
                    .find(|s| s.id == AbilityId::LIGHTNING_HANDS)
            {
                s.auto_cast = false;
            }
        } else {
            self.enable_lightning_hands(caster);
        }
        self.ensure_stats(caster);
        true
    }

    /// An attack that lands has Static Field take its share of the health `target` had before it,
    /// and Lightning Hands let an Arc Lightning go.
    pub(crate) fn on_attack_landed_zeus(
        &mut self,
        attacker: Entity,
        target: Entity,
        health_before: Fixed,
    ) {
        if self.alive(attacker) {
            self.apply_static_field_to_health(attacker, target, health_before, 100);
        }
        self.let_loose_lightning_hands(attacker, target);
    }

    /// Lightning Hands lets its Arc Lightning go whether or not the attack hits.
    pub(crate) fn on_attack_missed_zeus(&mut self, attacker: Entity, target: Entity) {
        self.let_loose_lightning_hands(attacker, target);
    }

    fn let_loose_lightning_hands(&mut self, attacker: Entity, target: Entity) {
        if !self.alive(attacker)
            || self.wears_illusion(attacker)
            || !self.passive_active(attacker, AbilityId::LIGHTNING_HANDS)
            || !self.alive(target)
        {
            return;
        }
        if !self.wears_effect(attacker, EffectId::ZEUS_LIGHTNING_HANDS)
            || !self.kind.get(target).is_some_and(|&k| {
                !kind_def(k).structure && k != UnitKind::Ward && k != UnitKind::Courier
            })
        {
            return;
        }
        let raw_arc = self.carried_level(attacker, AbilityId::ARC_LIGHTNING);
        let arc_lvl = if raw_arc == 0 && self.drafted_kits.enabled {
            1
        } else {
            raw_arc
        };
        if arc_lvl == 0 {
            return;
        }
        let idx = usize::from(arc_lvl - 1);
        let (base_dmg, leaps, rad, delay) = self.arc_lightning_params(attacker, idx);
        let pct = self.lv_int(
            attacker,
            &ZUUS_LIGHTNING_HANDS_V.arc_lightning_damage_pct,
            0,
        );
        let dmg = base_dmg * pct / 100;
        if dmg > 0 {
            self.push_spell_hit(
                Some(attacker),
                AbilityId::ARC_LIGHTNING,
                target,
                dmg,
                DamageKind::Magical,
            );
            self.leap_arc_on(attacker, target, (dmg, leaps, rad, delay), pct);
        }
    }

    /// R — Thundergod's Wrath: global Magical damage and True Sight on all enemy heroes.
    pub(crate) fn cast_thundergods_wrath(&mut self, caster: Entity, lvl: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let Some(side) = self.team.get(caster).copied() else {
            return false;
        };
        let dmg = self.lv_int(caster, &ZUUS_THUNDERGODS_WRATH_V.damage, lvl);
        let sight_rad = self.lv_aoe(caster, &ZUUS_THUNDERGODS_WRATH_V.sight_radius_day, lvl);
        let sight_dur = self.lv_ticks(caster, &ZUUS_THUNDERGODS_WRATH_V.sight_duration, lvl);
        let query = AreaQuery::enemies(side, Vec2::ZERO, Fixed::MAX, Pierce::NoBkb)
            .of_kinds(UnitTargets::HERO)
            .with_filter(UnitFilter::EXCLUDE_ILLUSIONS.and(UnitFilter::INCLUDE_CREEP_HEROES))
            .including_invulnerable();
        let mut enemies = self.area_targets(query);
        enemies.retain(|&unit| self.team.get(unit) != Some(&Team::Neutral));
        for &v in &enemies {
            if let Some(vpos) = self.pos(v) {
                self.add_fow_viewer_with_truesight(
                    side,
                    vpos,
                    sight_rad,
                    rules::units(sight_rad),
                    sight_dur,
                );
            }
        }
        // Refresh sight before applying damage so Thundergod's Wrath reveals invisible targets
        // prior to the bolt landing (and the caster's side observes the damage event).
        self.refresh_sight();
        for v in enemies {
            if !self.is_spell_blocked(v, false) {
                self.apply_static_field(caster, v);
                self.push_spell_hit(
                    Some(caster),
                    AbilityId::THUNDERGODS_WRATH,
                    v,
                    dmg,
                    DamageKind::Magical,
                );
            }
        }
        true
    }
}
