use dotaoss_core::heroes::zeus::HEAVENLY_JUMP_SHOCK_TICKS;
use dotaoss_core::heroes::zeus::data::{
    ZUUS_ARC_LIGHTNING_V, ZUUS_CLOUD_V, ZUUS_HEAVENLY_JUMP_V, ZUUS_LIGHTNING_BOLT_V,
    ZUUS_LIGHTNING_HANDS_V, ZUUS_STATIC_FIELD_V, ZUUS_THUNDERGODS_WRATH_V,
};
use dotaoss_core::{ModFlags, ModifierKind, UnitTargets, kind_def, rules};
use dotaoss_proto::{
    AbilityId, DamageKind, EffectId, Fixed, Inflictor, Target, Team, UnitKind, Vec2,
};
use dotaoss_sim::engine::Entity;
use dotaoss_sim::game::systems::cadence::period_of;
use dotaoss_sim::game::{
    AreaQuery, CastCx, CastResult, ChainLife, CrystalCloneHop, Hit, Modifier, ModifierExtra,
    Pierce, UnitFilter, WENT_OFF, World,
};

#[dotaoss_derive::kit(ZeusKit)]
impl World {
    /// Static Field innate: deals `damage_health_pct`% of target's current HP as Magical damage.
    pub fn apply_static_field(&mut self, caster: Entity, target: Entity) {
        self.apply_static_field_share(caster, target, 100);
    }

    /// Static Field at `share_pct` percent of its strength.
    pub fn apply_static_field_share(&mut self, caster: Entity, target: Entity, share_pct: i32) {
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
            self.magic_hit(caster, AbilityId::STATIC_FIELD, target, dmg);
        }
    }

    /// Q — Arc Lightning: unit-targeted chain lightning with L15 `-20%` cd/mana and L20 `+60` dmg.
    pub fn cast_arc_lightning(&mut self, cast: CastCx) -> CastResult {
        let (caster, lvl) = (cast.caster, cast.level);
        let uc = self.unit_aimed(cast)?;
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
        WENT_OFF
    }

    /// BlockBehavior::SkipPrimaryAndBounce: when Arc Lightning is blocked by Linken's Sphere
    /// on the primary target, skip primary damage/Static Field but still bounce to secondary foes.
    pub fn bounce_blocked_arc_lightning(&mut self, cast: CastCx) {
        let (caster, lvl, target) = (cast.caster, cast.level, cast.target);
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
            dotaoss_sim::game::Chain {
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

    pub fn strike_lightning_bolt(
        &mut self,
        caster: Entity,
        lvl: usize,
        spot: Vec2,
        primary: Option<Entity>,
    ) {
        self.light_up_bolt(caster, lvl, spot);
        if let Some(victim) = primary {
            self.strike_bolt_victim(caster, lvl, victim);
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
        self.lay_mod(
            victim,
            ModifierKind::Stunned,
            caster,
            AbilityId::LIGHTNING_BOLT,
            stun,
        );
        Hit::spell_damage(
            Some(caster),
            dotaoss_core::Credit::Ability(AbilityId::LIGHTNING_BOLT),
            victim,
            self.lv_int(caster, &bolt.damage, lvl),
            DamageKind::Magical,
        )
    }

    fn strike_bolt_victim(&mut self, caster: Entity, lvl: usize, victim: Entity) {
        if self.alive(victim) && !self.is_spell_blocked(victim, false) {
            self.apply_static_field(caster, victim);
            let blow = self.stun_with_bolt(caster, lvl, victim);
            self.hits.push_back(blow);
        }
    }

    fn cast_ground_lightning_bolt(&mut self, caster: Entity, lvl: usize, spot: Vec2) {
        let reflecting = self.is_reflecting_cast();
        let aoe = self.lv_int(caster, &ZUUS_LIGHTNING_BOLT_V.aoe_radius, lvl);
        if aoe > 0 {
            self.light_up_bolt(caster, lvl, spot);
            let victims =
                self.enemy_area_targets(caster, spot, dotaoss_sim::game::Radius::aoe(aoe), true);
            for victim in victims {
                if self.resolve_unit_spell_target(
                    caster,
                    victim,
                    AbilityId::LIGHTNING_BOLT,
                    reflecting,
                ) {
                    self.strike_bolt_victim(caster, lvl, victim);
                }
            }
            return;
        }
        let spread = self.lv_int(caster, &ZUUS_LIGHTNING_BOLT_V.spread_aoe, lvl);
        let chosen = self
            .enemy_area_targets(caster, spot, dotaoss_sim::game::Radius::aoe(spread), true)
            .into_iter()
            .min_by_key(|&e| {
                let is_hero = self.kind.get(e) == Some(&UnitKind::Hero);
                let d2 = self.pos(e).map_or(i64::MAX, |p| spot.distance_squared(p));
                (!is_hero, d2)
            });
        let strike_pos = chosen.and_then(|e| self.pos(e)).unwrap_or(spot);
        self.light_up_bolt(caster, lvl, strike_pos);
        // Whom the bolt finds near the spot meets it as one it was aimed at.
        if let Some(on) = chosen
            && self.resolve_unit_spell_target(caster, on, AbilityId::LIGHTNING_BOLT, reflecting)
        {
            self.strike_bolt_victim(caster, lvl, on);
        }
    }

    /// W — Lightning Bolt: unit or ground-point target (`325` spread_aoe search), ministun, True Sight.
    pub fn cast_lightning_bolt(&mut self, cast: CastCx) -> CastResult {
        let (caster, lvl, target) = (cast.caster, cast.level, cast.target);
        match target {
            Target::Unit(_) => {
                let uc = self.unit_aimed(cast)?;
                if !self.resolve_unit_spell_target(
                    caster,
                    uc.target,
                    AbilityId::LIGHTNING_BOLT,
                    self.is_reflecting_cast(),
                ) {
                    return WENT_OFF;
                }
                self.strike_lightning_bolt(caster, lvl, uc.to, Some(uc.target));
                WENT_OFF
            }
            Target::Pos(_) => {
                let (_, spot, _) = self.point_aimed(cast)?;
                self.cast_ground_lightning_bolt(caster, lvl, spot);
                WENT_OFF
            }
            Target::None | Target::Vector { .. } | Target::VectorUnit { .. } => None,
        }
    }

    /// E — Heavenly Jump: leaps forward over `0.5s`, grants flying vision, and early in the hop
    /// shocks the enemies nearest to where it has taken him.
    pub fn cast_heavenly_jump(&mut self, cast: CastCx) -> CastResult {
        let (caster, lvl) = (cast.caster, cast.level);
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
        if self.crystal_maiden.clone_hops.len() >= dotaoss_sim::game::MAX_CLONE_HOPS {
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
        let slow_mod = self.laid_mod(EffectId::ZEUS_STATIC_FIELD_SLOW, caster, lvl);
        let mut cands =
            self.enemy_area_targets(caster, pos, dotaoss_sim::game::Radius::aoe(range), true);
        cands.retain(|&e| self.can_see_of(caster, e));
        cands.sort_unstable_by_key(|&e| {
            let is_hero = self.kind.get(e) == Some(&UnitKind::Hero);
            let d2 = self.pos(e).map_or(i64::MAX, |p| pos.distance_squared(p));
            (!is_hero, d2, e.index().0)
        });
        for v in cands.into_iter().take(max_targets) {
            self.apply_static_field(caster, v);
            self.magic_hit(caster, AbilityId::HEAVENLY_JUMP, v, dmg);
            self.lay_mod(v, slow_mod, caster, AbilityId::HEAVENLY_JUMP, slow_dur);
        }
    }

    /// D (Scepter) — Nimbus: global storm cloud firing Lightning Bolts every `cloud_bolt_interval`.
    pub fn cast_nimbus(&mut self, cast: CastCx) -> CastResult {
        let caster = cast.caster;
        if !self.alive(caster) || !self.has_scepter(caster) {
            return None;
        }
        let (_, spot, _) = self.point_aimed(cast)?;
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
        WENT_OFF
    }

    /// A beat of what Zeus lays on his cloud or himself, or `false` if `held` is none of it.
    pub fn pulse_zeus(&mut self, wearer: Entity, held: &Modifier, amount: i32) -> bool {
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
        let Some(query) =
            self.enemy_area_query(zeus, cpos, dotaoss_sim::game::Radius::aoe(rad), true)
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

    pub fn enable_lightning_hands(&mut self, caster: Entity) {
        let kind = self.laid_mod(EffectId::ZEUS_LIGHTNING_HANDS, caster, 0);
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
    pub fn toggle_lightning_hands(&mut self, cast: CastCx) -> CastResult {
        let caster = cast.caster;
        if !self.alive(caster) || !self.has_shard(caster) {
            return None;
        }
        if self.has_effect(caster, EffectId::ZEUS_LIGHTNING_HANDS) {
            self.remove_effect(
                caster,
                dotaoss_sim::game::RemovalReason::Replaced,
                EffectId::ZEUS_LIGHTNING_HANDS,
            );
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
        WENT_OFF
    }

    /// An attack that lands has Static Field take its share of the health `target` had before it,
    /// and Lightning Hands let an Arc Lightning go.
    pub fn on_attack_landed_zeus(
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
    pub fn on_attack_missed_zeus(&mut self, attacker: Entity, target: Entity) {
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
        if !self.has_effect(attacker, EffectId::ZEUS_LIGHTNING_HANDS)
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
            self.magic_hit(attacker, AbilityId::ARC_LIGHTNING, target, dmg);
            self.leap_arc_on(attacker, target, (dmg, leaps, rad, delay), pct);
        }
    }

    /// R — Thundergod's Wrath: global Magical damage and True Sight on all enemy heroes.
    pub fn cast_thundergods_wrath(&mut self, cast: CastCx) -> CastResult {
        let (caster, lvl) = (cast.caster, cast.level);
        if !self.alive(caster) {
            return None;
        }
        let side = self.team.get(caster).copied()?;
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
                self.magic_hit(caster, AbilityId::THUNDERGODS_WRATH, v, dmg);
            }
        }
        WENT_OFF
    }
}
