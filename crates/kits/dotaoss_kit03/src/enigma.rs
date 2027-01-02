use dotaoss_core::heroes::enigma::data::{
    ENIGMA_BLACK_HOLE_V, ENIGMA_DEMONIC_CONVERSION_V, ENIGMA_EVENT_HORIZON_V, ENIGMA_MALEFICE_V,
    ENIGMA_MIDNIGHT_PULSE_V,
};
use dotaoss_core::heroes::enigma::{
    DEMONIC_CONVERSION_HEALTH_COST, EIDOLON_UNITS, EVENT_HORIZON_VISION_CONE,
};
use dotaoss_core::{
    Damage, Lv, ModFlags, ModifierKind as Mk, facing_towards, heading_of, isqrt64, move_towards,
    per_tick, point_ahead, rules,
};
use dotaoss_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target, Team, Vec2,
};
use dotaoss_sim::engine::Entity;
use dotaoss_sim::game::systems::cadence::period_of;
use dotaoss_sim::game::systems::enigma::{
    BlackHoleChannel, EidolonTrack, MAX_BLACK_HOLES, MAX_EIDOLONS_GLOBAL, MAX_EIDOLONS_PER_OWNER,
};
use dotaoss_sim::game::{
    CastCx, CastResult, GroundZone, Hit, Modifier, RemovalReason, StatBonus, WENT_OFF, World,
    push_bounded,
};

#[dotaoss_derive::kit(EnigmaKit)]
impl World {
    pub fn pulse_midnight_pulse(&mut self, zone: &GroundZone, reach: Fixed) {
        let with = Inflictor::Ability(zone.ability);
        let candidates = self.take_entity_snapshot();
        let base_dps = zone.damage;
        let hp_pct = i64::from(zone.modifier_ticks);
        for unit in candidates.iter().copied() {
            if !self.valid_area_enemy(zone.team, unit, true)
                || self.is_ancient(unit)
                || self.modifiers.get(unit).is_some_and(|mods| {
                    mods.active()
                        .any(|m| m.kind.effect_id() == Ef::ENIGMA_MIDNIGHT_PULSE)
                })
            {
                continue;
            }
            let hull = self.hull.get(unit).map_or(Fixed::ZERO, |h| h.bound);
            if !self
                .pos(unit)
                .is_some_and(|p| p.within(zone.center, reach + hull))
            {
                continue;
            }
            // Half of what a second takes: the base damage and the share of the current health.
            let share = self.health.get(unit).map_or(Damage::ZERO, |pool| {
                Damage::fixed(pool.hp).ratio(hp_pct, 100)
            });
            let pulse_dmg = Damage::whole(base_dps).saturating_add(share).ratio(1, 2);
            let hit = Hit::spell_damage(
                Some(zone.owner),
                dotaoss_core::Credit::from_inflictor(with),
                unit,
                pulse_dmg,
                zone.damage_kind,
            )
            .with_pierces_immunity(true);
            self.hits.push_back(hit);
            self.apply_ability_mod(
                unit,
                Mk::state(Ef::ENIGMA_MIDNIGHT_PULSE, dotaoss_core::ModFlags::NONE),
                Some(zone.owner),
                zone.ability,
                zone.period
                    .map(|period| u32::from(period.nearest_ticks()).max(1)),
            );
        }
        self.recycle_entity_snapshot(candidates);
    }

    /// Q — Malefice: repeating timed Stun + Magical damage ticks (Linken's/Lotus handled once by
    /// `BlockTiming::Cast` in `cast.rs`; BKB takes Magical damage without stun; Shard spawns an
    /// Eidolon and adds +0.3s stun per proc).
    pub fn cast_malefice(&mut self, cast: CastCx) -> CastResult {
        let (caster, lvl) = (cast.caster, cast.level);
        let uc = self.unit_aimed(cast)?;
        let data = &ENIGMA_MALEFICE_V;
        let interval = self.lv_ticks(caster, &data.tick_rate, lvl).max(1);
        let instances = self
            .lv_int(caster, &data.stun_instances, lvl)
            .clamp(1, i32::from(u8::MAX)) as u32;
        let kind = Mk::Malefice {
            since: self.tick,
            period: period_of(interval),
            damage: self.lv_int(caster, &data.damage, lvl),
            stun_ticks: self
                .lv_ticks(caster, &data.stun_duration, lvl)
                .clamp(1, u32::from(u16::MAX)) as u16,
            eidolon_spawns: self
                .lv_int(caster, &data.eidolon_spawns_per_tick, lvl)
                .clamp(0, i32::from(u8::MAX)) as u8,
        };
        let duration = (instances - 1) * interval + 1;
        if self.refresh_malefice(uc.target, caster, kind, duration) {
            return WENT_OFF;
        }
        self.lay_mod(uc.target, kind, caster, Ab::MALEFICE, duration);
        self.pulse_malefice(caster, uc.target, kind);
        WENT_OFF
    }

    fn refresh_malefice(
        &mut self,
        target: Entity,
        caster: Entity,
        fresh: Mk,
        duration: u32,
    ) -> bool {
        let Mk::Malefice {
            period: fresh_period,
            damage: fresh_damage,
            stun_ticks: fresh_stun,
            eidolon_spawns: fresh_spawns,
            ..
        } = fresh
        else {
            return false;
        };
        let Some(mods) = self.modifiers.get_mut_untracked(target) else {
            return false;
        };
        let Some(held) = mods
            .iter_mut()
            .find(|h| h.ticks_left != Some(0) && matches!(h.kind, Mk::Malefice { .. }))
        else {
            return false;
        };
        if let Mk::Malefice {
            period,
            damage,
            stun_ticks,
            eidolon_spawns,
            ..
        } = &mut held.kind
        {
            *period = fresh_period;
            *damage = fresh_damage;
            *stun_ticks = fresh_stun;
            *eidolon_spawns = fresh_spawns;
        }
        held.source = Some(caster);
        held.step_clock(dotaoss_core::ClockStep::Set(dotaoss_proto::Ticks::new(
            duration,
        )));
        true
    }

    pub fn pulse_malefice(&mut self, caster: Entity, target: Entity, malefice: Mk) {
        let Mk::Malefice {
            damage,
            stun_ticks,
            eidolon_spawns,
            ..
        } = malefice
        else {
            return;
        };
        if !self.alive(target) {
            return;
        }
        if damage > 0 {
            self.magic_hit(caster, Ab::MALEFICE, target, damage);
        }
        // Build 6997: under debuff immunity the stun still lands with its
        // own timer and stays dormant; it takes hold if immunity ends first.
        self.lay_stat_mod(
            target,
            Mk::Stunned,
            caster,
            Ab::MALEFICE,
            u32::from(stun_ticks),
        );
        self.spawn_malefice_eidolons(caster, target, eidolon_spawns);
    }

    pub fn spawn_malefice_eidolons(&mut self, caster: Entity, target: Entity, eidolon_spawns: u8) {
        if eidolon_spawns > 0
            && self.is_hero(target)
            && self.entities.contains(caster)
            && let Some(tpos) = self.pos(target)
        {
            let Some(dc_lvl) =
                dotaoss_core::Rank::learned(self.carried_level(caster, Ab::DEMONIC_CONVERSION))
                    .map(dotaoss_core::Rank::index)
            else {
                return;
            };
            let dur = self
                .lv_ticks(
                    caster,
                    &ENIGMA_DEMONIC_CONVERSION_V.ability_duration,
                    dc_lvl,
                )
                .max(1);
            for i in 0..eidolon_spawns {
                let ang = Angle {
                    brads: u16::from(i).wrapping_mul(16_384).wrapping_add(4096),
                };
                let spot = dotaoss_core::clamp_to_map(point_ahead(tpos, ang, rules::units(90)));
                self.spawn_eidolon(caster, spot, dc_lvl, dur, false, None);
            }
        }
    }

    /// W — Demonic Summoning: summons 3 Eidolons (+4 with L25L) that split into 2 after 6 attacks
    /// (bounded per-owner cap, clean teardown on ResetHero).
    pub fn cast_demonic_conversion(&mut self, cast: CastCx) -> CastResult {
        let (caster, lvl) = (cast.caster, cast.level);
        let (_, to, _) = self.point_aimed(cast)?;
        let count = self
            .lv_int(caster, &ENIGMA_DEMONIC_CONVERSION_V.spawn_count, lvl)
            .max(1) as usize;
        let offset = self
            .lv_int(caster, &ENIGMA_DEMONIC_CONVERSION_V.spawn_offset, lvl)
            .max(1);
        let dur = self
            .lv_ticks(caster, &ENIGMA_DEMONIC_CONVERSION_V.ability_duration, lvl)
            .max(1);

        let cost =
            DEMONIC_CONVERSION_HEALTH_COST[lvl.min(DEMONIC_CONVERSION_HEALTH_COST.len() - 1)];
        self.spend_health(caster, Fixed::from_int(cost));

        for i in 0..count {
            let brads = ((i as i32) * 65_536 / (count as i32)) as u16;
            let spot =
                dotaoss_core::clamp_to_map(point_ahead(to, Angle { brads }, rules::units(offset)));
            self.spawn_eidolon(caster, spot, lvl, dur, true, None);
        }
        WENT_OFF
    }

    fn spawn_eidolon(
        &mut self,
        owner: Entity,
        spot: Vec2,
        lvl: usize,
        duration_ticks: u32,
        can_split: bool,
        parent: Option<Entity>,
    ) {
        let initial_intent = match parent
            .and_then(|unit| self.orders.get(unit))
            .map(|orders| orders.current)
        {
            Some(dotaoss_sim::game::UnitOrder::Attack { target, last_seen }) => {
                dotaoss_sim::game::systems::spawn::SummonIntent::Attack { target, last_seen }
            }
            _ => dotaoss_sim::game::systems::spawn::SummonIntent::Idle,
        };
        let def = &EIDOLON_UNITS[lvl.min(EIDOLON_UNITS.len() - 1)];
        let eidolon = self.spawn_summon_with(
            owner,
            Ab::DEMONIC_CONVERSION,
            def,
            spot,
            duration_ticks,
            None,
            MAX_EIDOLONS_PER_OWNER,
            dotaoss_sim::game::systems::spawn::SummonSpec {
                initial_intent,
                ..Default::default()
            },
        );
        if !can_split {
            let keep = 100
                - self.lv_int(
                    owner,
                    &ENIGMA_DEMONIC_CONVERSION_V.non_splitting_bounty_reduction,
                    lvl,
                );
            if let Some(bounty) = self.bounty.get_mut(eidolon) {
                bounty.gold.min = bounty.gold.min * keep / 100;
                bounty.gold.max = bounty.gold.max * keep / 100;
                bounty.xp = bounty.xp * keep / 100;
            }
        }
        self.apply_eidolon_stats(eidolon, owner, lvl);
        self.ensure_stats(eidolon);
        self.fill_pools(eidolon);

        let split_at = self
            .lv_int(owner, &ENIGMA_DEMONIC_CONVERSION_V.split_attack_count, lvl)
            .clamp(1, i32::from(u8::MAX)) as u8;
        let life_extension_ticks =
            self.lv_ticks(owner, &ENIGMA_DEMONIC_CONVERSION_V.life_extension, lvl);
        push_bounded(
            &mut self.enigma.eidolons,
            MAX_EIDOLONS_GLOBAL,
            EidolonTrack {
                entity: eidolon,
                owner,
                level: lvl as u8,
                attacks_done: 0,
                split_at,
                can_split,
                life_extension_ticks,
            },
        );
    }

    fn apply_eidolon_stats(&mut self, eidolon: Entity, owner: Entity, lvl: usize) {
        let def = &EIDOLON_UNITS[lvl.min(EIDOLON_UNITS.len() - 1)];
        let conversion = &ENIGMA_DEMONIC_CONVERSION_V;
        let value = |value: &Lv| self.lv_int(owner, value, lvl);
        let hp_pct = value(&conversion.current_health_pct);
        let owner_hp = self.health.get(owner).map_or(Fixed::ZERO, |pool| pool.hp);
        let bonus_hp = (i64::from(owner_hp.raw) * i64::from(hp_pct)
            / (100 * i64::from(Fixed::ONE.raw))) as i32;
        let max_hp = (value(&conversion.eidelon_max_health) + bonus_hp).max(1) - def.max_hp;
        let spread = value(&conversion.eidolon_damage_spread).max(0);
        let damage = value(&conversion.eidelon_base_damage) - spread
            + value(&conversion.eidolon_bonus_damage)
            - def.damage;
        let delta = self.laid_stat(Ef::ENIGMA_EIDOLON, owner, lvl).delta;
        if max_hp != 0 || damage != 0 {
            self.stat_bonus.insert(
                eidolon,
                StatBonus {
                    max_hp,
                    damage,
                    ..Default::default()
                },
            );
        }
        self.apply_ability_mod(
            eidolon,
            Mk::stat_mod(Ef::ENIGMA_EIDOLON, delta, ModFlags::NONE),
            Some(owner),
            Ab::DEMONIC_CONVERSION,
            None,
        );
    }

    /// Splits a tracked Eidolon into 2 (healing and extending duration) after `split_attack_count`
    /// (6) attacks land.
    pub fn on_attack_landed_enigma(&mut self, attacker: Entity, target: Entity) {
        if self.structure(target)
            || matches!(
                self.kind.get(target),
                Some(
                    dotaoss_proto::UnitKind::Ward
                        | dotaoss_proto::UnitKind::Courier
                        | dotaoss_proto::UnitKind::Roshan
                )
            )
        {
            return;
        }
        let Some(idx) = self
            .enigma
            .eidolons
            .iter()
            .position(|e| e.entity == attacker)
        else {
            return;
        };
        if !self.enigma.eidolons[idx].can_split || !self.alive(attacker) {
            return;
        }
        self.enigma.eidolons[idx].attacks_done =
            self.enigma.eidolons[idx].attacks_done.saturating_add(1);
        if self.enigma.eidolons[idx].attacks_done < self.enigma.eidolons[idx].split_at {
            return;
        }
        let info = self.enigma.eidolons[idx];
        self.enigma.eidolons[idx].can_split = false;

        // Heal original to full and extend its timed life by `life_extension`.
        self.fill_pools(attacker);
        let mut new_remaining = info.life_extension_ticks.max(1);
        if let Some(mods) = self.modifiers.get_mut(attacker) {
            for m in mods.iter_mut() {
                if m.kind == Mk::TimedLife
                    && let Some(rem) = m.ticks_left.get()
                {
                    m.prolong(info.life_extension_ticks);
                    new_remaining = rem.saturating_add(info.life_extension_ticks);
                }
            }
        }

        if let Some(pos) = self.pos(attacker)
            && self.entities.contains(info.owner)
        {
            let spot = dotaoss_core::clamp_to_map(point_ahead(
                pos,
                Angle { brads: 8192 },
                rules::units(48),
            ));
            self.spawn_eidolon(
                info.owner,
                spot,
                usize::from(info.level),
                new_remaining,
                false,
                Some(attacker),
            );
        }
    }

    /// E — Midnight Pulse: destroys trees in `radius` and spawns a [`GroundZone`] dealing
    /// `base_damage + damage_percent%` of current HP per second as Magical damage (hits BKB).
    pub fn cast_midnight_pulse(&mut self, cast: CastCx) -> CastResult {
        let (caster, lvl) = (cast.caster, cast.level);
        let (_, to, side) = self.point_aimed(cast)?;
        let radius = self.lv_int(caster, &ENIGMA_MIDNIGHT_PULSE_V.radius, lvl);
        let base_damage = self.lv_int(caster, &ENIGMA_MIDNIGHT_PULSE_V.base_damage, lvl);
        let dmg_pct = self
            .lv_int(caster, &ENIGMA_MIDNIGHT_PULSE_V.damage_percent, lvl)
            .max(0) as u32;
        let duration = self
            .lv_ticks(caster, &ENIGMA_MIDNIGHT_PULSE_V.duration, lvl)
            .max(1);
        let tick_rate = self
            .lv_ticks(caster, &ENIGMA_MIDNIGHT_PULSE_V.tick_rate, lvl)
            .clamp(1, u32::from(u16::MAX)) as u16;

        // Destroy all trees in widened radius.
        let widened_r = self
            .ability_reach(caster, Ab::MIDNIGHT_PULSE, radius)
            .to_int();
        self.fell_trees_along(to, to, widened_r, caster);

        self.spawn_ground_zone(GroundZone {
            period: Some(period_of(tick_rate)),
            next_tick_in: tick_rate,
            damage: base_damage,
            affect_enemies: true,
            pierces_bkb: true,
            modifier: None,
            // Encode `damage_percent` in `modifier_ticks` for `pulse_ground_zone`.,
            modifier_ticks: dmg_pct,
            ..GroundZone::new(caster, side, Ab::MIDNIGHT_PULSE, to, radius, duration)
        });
        WENT_OFF
    }

    /// R — Black Hole: channeled BKB-piercing AoE stun, inward pull, and Pure DoT.
    /// Scepter adds `scepter_pct_damage`% max-HP Pure damage and an outer pull ring (`scepter_radius`).
    pub fn black_hole_begins(&mut self, cast: CastCx) -> CastResult {
        let (caster, target) = (cast.caster, cast.target);
        let lvl1 = self.carried_level(caster, Ab::BLACK_HOLE);
        if lvl1 == 0 {
            return None;
        }
        let lvl = usize::from(lvl1 - 1);
        let (_, center, side) = self.point_aimed(cast)?;
        self.black_hole_ends(caster, target);

        let mut bh = self.build_black_hole_channel(caster, side, center, lvl);
        let widened_r = self
            .ability_reach(caster, Ab::BLACK_HOLE, bh.radius)
            .to_int();
        self.fell_trees_along(center, center, widened_r, caster);
        if self.enigma.black_holes.len() >= MAX_BLACK_HOLES {
            let oldest = self.enigma.black_holes[0].caster;
            self.black_hole_ends(oldest, Target::None);
        }
        self.step_black_hole(&mut bh, false);
        self.enigma.black_holes.push(bh);
        WENT_OFF
    }

    fn build_black_hole_channel(
        &self,
        caster: Entity,
        team: Team,
        center: Vec2,
        lvl: usize,
    ) -> BlackHoleChannel {
        let radius = self.lv_int(caster, &ENIGMA_BLACK_HOLE_V.radius, lvl);
        let pull_speed = self
            .lv_int(caster, &ENIGMA_BLACK_HOLE_V.pull_speed, lvl)
            .max(0);
        let rotate_brads_per_tick = radians_per_sec_milli_to_brads_per_tick(
            self.lv(caster, &ENIGMA_BLACK_HOLE_V.pull_rotate_speed, lvl)
                .0,
        );
        // Black Hole deals Pure damage once per 1.0s interval in Dota 7.42a (pull runs every tick).
        let tick_interval = rules::TICKS_PER_SECOND as u16;
        let dps = self.lv_int(caster, &ENIGMA_BLACK_HOLE_V.damage, lvl);
        let vision_radius = self
            .ability_reach(
                caster,
                Ab::BLACK_HOLE,
                self.lv_int(caster, &ENIGMA_BLACK_HOLE_V.vision_radius, lvl),
            )
            .to_int();
        let scepter_pct_damage = self.lv_int(caster, &ENIGMA_BLACK_HOLE_V.scepter_pct_damage, lvl);
        let scepter_radius = self.lv_int(caster, &ENIGMA_BLACK_HOLE_V.scepter_radius, lvl);
        let scepter_drag = self
            .lv_int(caster, &ENIGMA_BLACK_HOLE_V.scepter_drag_speed, lvl)
            .max(0);
        let scepter_rotate_brads_per_tick = radians_per_sec_milli_to_brads_per_tick(
            self.lv(caster, &ENIGMA_BLACK_HOLE_V.scepter_pull_rotate_speed, lvl)
                .0,
        );
        BlackHoleChannel {
            caster,
            team,
            center,
            radius,
            pull_per_tick: per_tick(rules::units(pull_speed)),
            rotate_brads_per_tick,
            tick_interval,
            next_dmg_in: tick_interval,
            pulses: 0,
            dps,
            vision_radius,
            scepter_pct_damage,
            scepter_radius,
            scepter_drag_per_tick: per_tick(rules::units(scepter_drag)),
            scepter_rotate_brads_per_tick,
            held: Vec::new(),
            pulled: Vec::new(),
        }
    }

    pub fn black_hole_during(&mut self, caster: Entity, _target: Target) -> bool {
        let Some(idx) = self
            .enigma
            .black_holes
            .iter()
            .position(|b| b.caster == caster)
        else {
            return false;
        };
        if !self.alive(caster) {
            self.black_hole_ends(caster, Target::None);
            return false;
        }
        let mut bh = self.enigma.black_holes.remove(idx);
        let deal_dmg = if bh.next_dmg_in <= 1 {
            bh.next_dmg_in = bh.tick_interval;
            bh.pulses = bh.pulses.saturating_add(1);
            true
        } else {
            bh.next_dmg_in -= 1;
            false
        };
        self.step_black_hole(&mut bh, deal_dmg);
        self.enigma.black_holes.insert(idx, bh);
        true
    }

    fn step_black_hole(&mut self, bh: &mut BlackHoleChannel, deal_dmg: bool) {
        if bh.vision_radius > 0 {
            self.add_fow_viewer(bh.team, bh.center, bh.vision_radius, 2);
        }
        let previously_held = std::mem::take(&mut bh.held);
        let previously_pulled = std::mem::take(&mut bh.pulled);
        let inner = self.enemy_area_targets(
            bh.caster,
            bh.center,
            dotaoss_sim::game::Radius::aoe(bh.radius),
            true,
        );
        for &victim in &inner {
            bh.held.push(victim);
            self.remove_modifiers_where(victim, RemovalReason::Replaced, |m| {
                m.kind.effect_id() == Ef::ENIGMA_BLACK_HOLE_SCEPTER_PULL
                    && m.source == Some(bh.caster)
            });
            self.lay_stat_mod(
                victim,
                Mk::state(
                    Ef::ENIGMA_BLACK_HOLE,
                    ModFlags::STUNNED
                        .and(ModFlags::SILENCED)
                        .and(ModFlags::PHASED),
                ),
                bh.caster,
                Ab::BLACK_HOLE,
                rules::AURA_LINGER_TICKS,
            );
            self.black_hole_pull(
                bh,
                victim,
                bh.pull_per_tick,
                bh.rotate_brads_per_tick,
                &previously_pulled,
            );
            if deal_dmg {
                self.black_hole_damage(bh, victim);
            }
        }

        // The Scepter ring pulls without stunning, debuff-immune units included.
        if bh.scepter_radius > bh.radius && bh.scepter_drag_per_tick > Fixed::ZERO {
            self.step_black_hole_scepter_ring(bh, &inner, &previously_pulled);
        }
        for victim in previously_held {
            if !bh.held.contains(&victim) {
                self.strip_black_hole_hold(bh.caster, victim);
            }
        }
        for (victim, origin) in previously_pulled {
            if !bh.pulled.iter().any(|&(unit, _)| unit == victim) {
                self.settle_black_hole_pull(victim, origin);
            }
        }
    }

    fn step_black_hole_scepter_ring(
        &mut self,
        bh: &mut BlackHoleChannel,
        inner: &[Entity],
        previously_pulled: &[(Entity, Vec2)],
    ) {
        let outer = self.enemy_area_targets(
            bh.caster,
            bh.center,
            dotaoss_sim::game::Radius::aoe(bh.scepter_radius),
            true,
        );
        for victim in outer {
            if inner.contains(&victim) {
                continue;
            }
            self.put_modifier(
                victim,
                Modifier::new(
                    Mk::Marker {
                        effect: Ef::ENIGMA_BLACK_HOLE_SCEPTER_PULL,
                    },
                    Some(bh.caster),
                    Some(Inflictor::Ability(Ab::BLACK_HOLE)),
                    Some(rules::AURA_LINGER_TICKS),
                ),
            );
            self.black_hole_pull(
                bh,
                victim,
                bh.scepter_drag_per_tick,
                bh.scepter_rotate_brads_per_tick,
                previously_pulled,
            );
        }
    }

    fn black_hole_pull(
        &mut self,
        bh: &mut BlackHoleChannel,
        victim: Entity,
        speed: Fixed,
        rotate_brads: u16,
        previously_pulled: &[(Entity, Vec2)],
    ) {
        if self.forced_move_immune(victim) {
            return;
        }
        let Some(transform) = self.transform.get_mut(victim) else {
            return;
        };
        let origin = previously_pulled
            .iter()
            .find(|&&(unit, _)| unit == victim)
            .map_or(transform.pos, |&(_, origin)| origin);
        bh.pulled.push((victim, origin));
        let next = if rotate_brads > 0 && transform.pos != bh.center {
            let dist = Fixed {
                raw: isqrt64(transform.pos.distance_squared(bh.center)) as i32,
            };
            let new_dist = (dist - speed).max(Fixed::ZERO);
            if new_dist == Fixed::ZERO {
                bh.center
            } else {
                let ang = facing_towards(bh.center, transform.pos);
                let swirled = Angle {
                    brads: ang.brads.wrapping_add(rotate_brads),
                };
                point_ahead(bh.center, swirled, new_dist)
            }
        } else {
            move_towards(transform.pos, bh.center, speed)
        };
        transform.step_to(dotaoss_core::clamp_to_map(next));
    }

    fn black_hole_damage(&mut self, bh: &BlackHoleChannel, victim: Entity) {
        let max_hp = self.stats.get(victim).map_or(0, |s| s.max_hp.to_int());
        let dps_hundredths =
            i64::from(bh.dps) * 100 + i64::from(max_hp) * i64::from(bh.scepter_pct_damage);
        let per_pulse = dps_hundredths * i64::from(bh.tick_interval);
        let denominator = 100 * i64::from(rules::TICKS_PER_SECOND);
        let pulse = i64::from(bh.pulses);
        // Difference of cumulative whole damage carries fractions across pulses.
        let damage = per_pulse * pulse / denominator - per_pulse * (pulse - 1) / denominator;
        if damage > 0 {
            self.hits.push_back(
                Hit::spell_damage(
                    Some(bh.caster),
                    dotaoss_core::Credit::Ability(Ab::BLACK_HOLE),
                    victim,
                    damage as i32,
                    Dk::Pure,
                )
                .with_pierces_immunity(true),
            );
        }
    }

    pub fn black_hole_ends(&mut self, caster: Entity, _target: Target) {
        let Some(index) = self
            .enigma
            .black_holes
            .iter()
            .position(|bh| bh.caster == caster)
        else {
            return;
        };
        let bh = self.enigma.black_holes.remove(index);
        for victim in bh.held {
            self.strip_black_hole_hold(caster, victim);
        }
        for (victim, origin) in bh.pulled {
            self.settle_black_hole_pull(victim, origin);
        }
    }

    fn strip_black_hole_hold(&mut self, caster: Entity, victim: Entity) {
        if self.remove_modifiers_where(victim, RemovalReason::Teardown, |m| {
            m.kind.effect_id() == Ef::ENIGMA_BLACK_HOLE && m.source == Some(caster)
        }) > 0
        {
            self.ensure_stats(victim);
        }
    }

    fn settle_black_hole_pull(&mut self, victim: Entity, origin: Vec2) {
        if self
            .enigma
            .black_holes
            .iter()
            .any(|bh| bh.pulled.iter().any(|&(unit, _)| unit == victim))
        {
            return;
        }
        if let Some(pos) = self.pos(victim) {
            let landing = self.settle_landing_for(victim, pos);
            let at = if landing.cleared {
                landing.at
            } else {
                self.open_landing_for(victim, origin).unwrap_or(landing.at)
            };
            if let Some(transform) = self.transform.get_mut(victim) {
                transform.step_to(at);
            }
        }
    }

    /// Per-tick Enigma update: Event Horizon aura and dead Eidolon pruning.
    #[inline(never)]
    pub fn tick_enigma(&mut self) {
        self.tick_enigma_event_horizon();
        if !self.enigma.eidolons.is_empty() {
            let alive_check: Vec<Entity> = self
                .enigma
                .eidolons
                .iter()
                .map(|e| e.entity)
                .filter(|&e| self.alive(e))
                .collect();
            self.enigma
                .eidolons
                .retain(|e| alive_check.contains(&e.entity));
        }
    }

    /// Innate — Event Horizon: slows enemies within `radius` by `speed_bonus`% unless they face the
    /// aura bearer, to within the angle `vision_cone` is the cosine of (respects Break).
    fn tick_enigma_event_horizon(&mut self) {
        let bearers: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&e| {
                self.alive(e)
                    && self.carried_level(e, Ab::EVENT_HORIZON) > 0
                    && self.passive_active(e, Ab::EVENT_HORIZON)
            })
            .collect();
        for bearer in bearers {
            let Some(bpos) = self.pos(bearer) else {
                continue;
            };
            let radius = self.lv_int(bearer, &ENIGMA_EVENT_HORIZON_V.radius, 0);
            let slow = self.laid_stat(Ef::ENIGMA_EVENT_HORIZON, bearer, 0).delta;
            if radius <= 0 || slow.move_speed_bp >= 0 {
                continue;
            }
            let enemies = self.enemy_area_targets(
                bearer,
                bpos,
                dotaoss_sim::game::Radius::aoe(radius),
                false,
            );
            for enemy in enemies {
                let Some(t) = self.transform.get(enemy) else {
                    continue;
                };
                let away = t.pos - bpos;
                let fwd = heading_of(t.facing);
                let x = i128::from(fwd.x.to_int());
                let y = i128::from(fwd.y.to_int());
                let dot = i128::from(away.x.raw) * x + i128::from(away.y.raw) * y;
                // Only whoever faces the bearer within the cone goes unslowed.
                let faces_bearer = dot < 0
                    && (dot * 100_000).pow(2)
                        >= i128::from(away.length_squared())
                            * (x * x + y * y)
                            * EVENT_HORIZON_VISION_CONE.pow(2);
                if !faces_bearer {
                    self.lay_stat_mod(
                        enemy,
                        Mk::stat_mod(Ef::ENIGMA_EVENT_HORIZON, slow, ModFlags::NONE),
                        bearer,
                        Ab::EVENT_HORIZON,
                        15,
                    );
                }
            }
        }
    }

    /// Cleans all Enigma runtime state owned by or targeting `entity`.
    #[inline(never)]
    pub fn teardown_enigma(&mut self, entity: Entity, full: bool) {
        self.black_hole_ends(entity, Target::None);
        self.enigma.eidolons.retain(|e| e.entity != entity);
        if full {
            for bh in &mut self.enigma.black_holes {
                bh.held.retain(|&unit| unit != entity);
                bh.pulled.retain(|&(unit, _)| unit != entity);
            }
            self.enigma.eidolons.retain(|e| e.owner != entity);
        }
    }
}

/// Converts a milli-radian-per-second KV angular speed into rounded brads per simulation tick.
fn radians_per_sec_milli_to_brads_per_tick(milli: i32) -> u16 {
    // 1 radian = 65_536 / (2 * pi) ~= 10_430.38 brads.
    let brads_per_radian: i64 = 10_430;
    let milli_ticks_per_second = 1_000 * i64::from(rules::TICKS_PER_SECOND);
    let half_round = milli_ticks_per_second / 2;
    let scaled = (i64::from(milli.max(0)) * brads_per_radian + half_round) / milli_ticks_per_second;
    scaled.clamp(0, i64::from(u16::MAX)) as u16
}
