use dotaoss_core::heroes::dark_willow::data::{
    DARK_WILLOW_BEDLAM_V, DARK_WILLOW_BRAMBLE_MAZE_V, DARK_WILLOW_CURSED_CROWN_V,
    DARK_WILLOW_SHADOW_REALM_V, DARK_WILLOW_TERRORIZE_V,
};
use dotaoss_core::rank::Rank;
use dotaoss_core::{Control, Dec, ModFlags, ModifierKind, move_towards, point_ahead, rules};
use dotaoss_proto::{AbilityId, Angle, DamageKind, EffectId, Fixed};
use dotaoss_sim::game::systems::cadence::period_of;
use dotaoss_sim::game::systems::dark_willow::{
    BedlamActive, CursedCrownPending, MAX_BEDLAMS, MAX_CURSED_CROWNS, ShadowRealmState,
    TerrorizeFlight,
};
use dotaoss_sim::game::{CastCx, CastResult, Entity, RemovalReason, WENT_OFF, World, retain_state};

#[dotaoss_derive::kit(DarkWillowKit)]
impl World {
    /// Q — Bramble Maze (`dark_willow_bramble_maze`): spawns 8 bramble latches (4 inner cardinal,
    /// 4 outer diagonal) that root and deal Magical DoT to enemies stepping on them.
    pub fn cast_bramble_maze(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        let idx = level.min(3);
        let (_from, center, _side) = self.point_aimed(cast)?;
        let placement_range = self.lv_int(caster, &DARK_WILLOW_BRAMBLE_MAZE_V.placement_range, idx);
        let count = self
            .lv_int(caster, &DARK_WILLOW_BRAMBLE_MAZE_V.placement_count, idx)
            .clamp(1, 16) as usize;
        let duration = self
            .lv_ticks(caster, &DARK_WILLOW_BRAMBLE_MAZE_V.placement_duration, idx)
            .clamp(1, u32::from(u16::MAX)) as u16;
        // The bushes grow one after another, the inner ring first, and each only then latches.
        let first = self.lv(
            caster,
            &DARK_WILLOW_BRAMBLE_MAZE_V.initial_creation_delay,
            idx,
        );
        let next = self.lv(
            caster,
            &DARK_WILLOW_BRAMBLE_MAZE_V.latch_creation_interval,
            idx,
        );
        let latch = self.lv(
            caster,
            &DARK_WILLOW_BRAMBLE_MAZE_V.latch_creation_delay,
            idx,
        );
        let arm = |bush: usize| {
            let grown = Dec(first.0 + latch.0 + next.0 * bush as i32);
            grown.secs().ticks().min(u32::from(u16::MAX)) as u16
        };

        let inner_count = count / 2;
        let outer_count = count - inner_count;
        let inner_r = placement_range * 40 / 100;
        let outer_r = placement_range * 85 / 100;
        self.spawn_bramble_ring(caster, center, inner_r, inner_count, 0, arm, duration, idx);
        self.spawn_bramble_ring(
            caster,
            center,
            outer_r,
            outer_count,
            8_192, // 45 degrees
            |bush| arm(inner_count + bush),
            duration,
            idx,
        );
        WENT_OFF
    }

    /// W — Shadow Realm (`dark_willow_shadow_realm`): disjoints projectiles and grants Phased,
    /// Untargetable, bonus attack range, and ramping bonus Magical damage on attack (persists
    /// across attacks with Aghanim's Scepter).
    pub fn cast_shadow_realm(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        if !self.alive(caster) {
            return None;
        }
        let idx = level.min(3);
        let duration = self
            .lv_ticks(caster, &DARK_WILLOW_SHADOW_REALM_V.duration, idx)
            .max(1);
        let fade_left = self
            .lv_ticks(caster, &DARK_WILLOW_SHADOW_REALM_V.fade_time, idx)
            .min(u32::from(u16::MAX)) as u16;
        let max_damage = self.lv_int(caster, &DARK_WILLOW_SHADOW_REALM_V.damage, idx);
        let max_dmg_ticks = self
            .lv_ticks(caster, &DARK_WILLOW_SHADOW_REALM_V.max_damage_duration, idx)
            .clamp(1, u32::from(u16::MAX)) as u16;

        self.disjoint(caster);
        if fade_left == 0 {
            self.enter_shadow_realm(caster, idx, duration);
        }

        self.dark_willow
            .shadow_realms
            .retain(|s| s.caster != caster);
        self.dark_willow.shadow_realms.push(ShadowRealmState {
            caster,
            level: idx as u8,
            started_tick: self.tick,
            fade_left,
            duration,
            max_damage,
            max_damage_ticks: max_dmg_ticks,
        });
        WENT_OFF
    }

    fn enter_shadow_realm(&mut self, caster: Entity, idx: usize, duration: u32) {
        self.lay_stat_mod(
            caster,
            ModifierKind::stat_mod(
                EffectId::SHADOW_REALM_BUFF,
                self.laid_stat(EffectId::SHADOW_REALM_BUFF, caster, idx)
                    .delta,
                ModFlags::PHASED,
            ),
            caster,
            AbilityId::SHADOW_REALM,
            duration,
        );
    }

    /// Called when `attacker` launches an attack: snapshots Shadow Realm bonus Magical damage
    /// and ends Shadow Realm unless `attacker` owns Aghanim's Scepter.
    pub fn take_shadow_realm_damage(&mut self, attacker: Entity) -> Option<i32> {
        let pos = self
            .dark_willow
            .shadow_realms
            .iter()
            .position(|s| s.caster == attacker)?;
        let state = self.dark_willow.shadow_realms[pos];
        if state.fade_left > 0 {
            return None;
        }
        if !self.has_effect(attacker, EffectId::SHADOW_REALM_BUFF) {
            self.dark_willow.shadow_realms.remove(pos);
            return None;
        }
        let elapsed = self.tick.saturating_sub(state.started_tick);
        let clamped = elapsed.min(u32::from(state.max_damage_ticks));
        let bonus = (i64::from(state.max_damage) * i64::from(clamped)
            / i64::from(state.max_damage_ticks)) as i32;
        if !self.has_scepter(attacker) {
            self.dark_willow.shadow_realms.remove(pos);
            self.remove_stat_effect(
                attacker,
                RemovalReason::Teardown,
                EffectId::SHADOW_REALM_BUFF,
            );
        }
        (bonus > 0).then_some(bonus)
    }

    /// E — Cursed Crown (`dark_willow_cursed_crown`): places a delayed debuff that stuns the
    /// target and nearby enemies on expiry (and with Shard spawns brambles on expiry or dispel).
    pub fn cast_cursed_crown(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        let idx = level.min(3);
        let uc = self.unit_aimed(cast)?;
        let delay = self
            .lv_ticks(caster, &DARK_WILLOW_CURSED_CROWN_V.delay, idx)
            .max(1);
        let stun_ticks = self
            .lv_ticks(caster, &DARK_WILLOW_CURSED_CROWN_V.stun_duration, idx)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let stun_radius = self.lv_int(caster, &DARK_WILLOW_CURSED_CROWN_V.stun_radius, idx);
        let shard_brambles = self
            .lv_int(
                caster,
                &DARK_WILLOW_CURSED_CROWN_V.shard_bramble_amount,
                idx,
            )
            .clamp(0, 16) as u8;
        let shard_radius = self.lv_int(caster, &DARK_WILLOW_CURSED_CROWN_V.shard_spawn_radius, idx);

        self.lay_mod(
            uc.target,
            ModifierKind::Marker {
                effect: EffectId::CURSED_CROWN,
            },
            caster,
            AbilityId::CURSED_CROWN,
            delay,
        );
        self.dark_willow
            .cursed_crowns
            .retain(|c| !(c.caster == caster && c.target == uc.target));
        if self.dark_willow.cursed_crowns.len() >= MAX_CURSED_CROWNS {
            let oldest = self.dark_willow.cursed_crowns.remove(0);
            self.remove_modifiers_where(oldest.target, RemovalReason::Teardown, |held| {
                held.kind.effect_id() == EffectId::CURSED_CROWN
                    && held.source == Some(oldest.caster)
            });
        }
        self.dark_willow.cursed_crowns.push(CursedCrownPending {
            caster,
            target: uc.target,
            stun_ticks,
            stun_radius,
            shard_brambles,
            shard_radius,
            stun_on_removal: None,
        });
        WENT_OFF
    }

    pub fn on_cursed_crown_removed(
        &mut self,
        target: Entity,
        caster: Option<Entity>,
        reason: RemovalReason,
    ) {
        if let Some(crown) = self
            .dark_willow
            .cursed_crowns
            .iter_mut()
            .find(|crown| crown.target == target && Some(crown.caster) == caster)
        {
            crown.stun_on_removal = Some(reason == RemovalReason::Expired);
        }
    }

    fn trigger_cursed_crown(&mut self, crown: CursedCrownPending, apply_stun: bool) {
        let Some(center) = self.pos(crown.target) else {
            return;
        };
        if apply_stun {
            let enemies = self.enemy_area_targets(
                crown.caster,
                center,
                dotaoss_sim::game::Radius::aoe(crown.stun_radius),
                true,
            );
            for e in enemies {
                self.lay_mod(
                    e,
                    ModifierKind::Control {
                        control: Control::Stun,
                        effect: EffectId::STUNNED,
                    },
                    crown.caster,
                    AbilityId::CURSED_CROWN,
                    u32::from(crown.stun_ticks),
                );
            }
        }
        if crown.shard_brambles > 0
            && let Some(rank) =
                Rank::learned(self.carried_level(crown.caster, AbilityId::BRAMBLE_MAZE))
        {
            let bm_lvl = rank.index();
            let dur = self
                .lv_ticks(
                    crown.caster,
                    &DARK_WILLOW_BRAMBLE_MAZE_V.extra_brambles_placement_duration,
                    bm_lvl,
                )
                .clamp(1, u32::from(u16::MAX)) as u16;
            self.spawn_bramble_ring(
                crown.caster,
                center,
                crown.shard_radius,
                usize::from(crown.shard_brambles),
                0,
                |_| 0,
                dur,
                bm_lvl,
            );
        }
    }

    /// D — Bedlam (`dark_willow_bedlam`): Jex orbits Dark Willow, rapidly zapping nearby
    /// enemies for Magical damage. Mutually exclusive with Terrorize.
    pub fn cast_bedlam(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        if !self.alive(caster) {
            return None;
        }
        if self.terrorize_wisp_flies(caster) {
            return None;
        }
        let idx = level.min(2);
        let duration = self
            .lv_ticks(caster, &DARK_WILLOW_BEDLAM_V.roaming_duration, idx)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let attack_interval = self
            .lv_ticks(caster, &DARK_WILLOW_BEDLAM_V.attack_interval, idx)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let damage = self.lv_int(caster, &DARK_WILLOW_BEDLAM_V.attack_damage, idx);
        let attack_radius = self.lv_int(caster, &DARK_WILLOW_BEDLAM_V.attack_radius, idx);
        let roaming_radius = self.lv_int(caster, &DARK_WILLOW_BEDLAM_V.roaming_radius, idx);
        let rot_ticks = self
            .lv_ticks(
                caster,
                &DARK_WILLOW_BEDLAM_V.roaming_seconds_per_rotation,
                idx,
            )
            .max(1);
        let brads_per_tick = 65_536 / (rot_ticks as i32);
        let target_count = self
            .lv_int(caster, &DARK_WILLOW_BEDLAM_V.target_count, idx)
            .clamp(1, 16) as u8;

        self.lay_mod(
            caster,
            ModifierKind::Marker {
                effect: EffectId::DARK_WILLOW_BEDLAM,
            },
            caster,
            AbilityId::BEDLAM,
            u32::from(duration),
        );
        self.dark_willow.bedlams.retain(|b| b.caster != caster);
        if self.dark_willow.bedlams.len() >= MAX_BEDLAMS {
            self.dark_willow.bedlams.remove(0);
        }
        let roaming_radius = self
            .ability_reach(caster, AbilityId::BEDLAM, roaming_radius)
            .to_int();
        let mut bedlam = BedlamActive {
            caster,
            angle_brads: 32_768,
            brads_per_tick,
            roaming_radius,
            attack_radius,
            damage,
            target_count,
            attack_interval,
            cooldown_left: 0,
            elapsed: 0,
            duration,
        };
        let mut initial_zaps = Vec::new();
        self.collect_bedlam_zaps(&mut bedlam, &mut initial_zaps);
        self.dark_willow.bedlams.push(bedlam);
        for (source, target, dmg) in initial_zaps {
            self.magic_hit(source, AbilityId::BEDLAM, target, dmg);
        }
        WENT_OFF
    }

    /// Whether Dark Willow's wisp is out on a Terrorize, and cannot circle her.
    fn terrorize_wisp_flies(&self, caster: Entity) -> bool {
        self.owned_effects
            .records
            .terrorizes
            .iter()
            .any(|flight| flight.caster == caster)
    }

    /// R — Terrorize (`dark_willow_terrorize`): sends Jex to target point, fearing enemies
    /// back toward their fountain (and dealing L25L Magical impact damage). Mutually exclusive
    /// with Bedlam.
    pub fn cast_terrorize(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        if self.dark_willow.bedlams.iter().any(|b| b.caster == caster) {
            return None;
        }
        let idx = level.min(2);
        let (from, dest, team) = self.point_aimed(cast)?;
        let radius = self.lv_int(caster, &DARK_WILLOW_TERRORIZE_V.destination_radius, idx);
        let fear_ticks = self
            .lv_ticks(
                caster,
                &DARK_WILLOW_TERRORIZE_V.destination_status_duration,
                idx,
            )
            .clamp(1, u32::from(u16::MAX)) as u16;
        let impact_damage = self.lv_int(caster, &DARK_WILLOW_TERRORIZE_V.impact_damage, idx);
        let out_speed = self
            .lv_int(
                caster,
                &DARK_WILLOW_TERRORIZE_V.destination_travel_speed,
                idx,
            )
            .max(1);
        let return_speed = self
            .lv_int(caster, &DARK_WILLOW_TERRORIZE_V.return_travel_speed, idx)
            .max(1);

        self.owned_effects
            .records
            .terrorizes
            .retain(|flight| flight.caster != caster);
        self.register_owned_record(TerrorizeFlight {
            caster,
            team,
            pos: from,
            dest,
            radius,
            fear_ticks,
            impact_damage,
            out_speed,
            return_speed,
            returning: false,
        });
        WENT_OFF
    }

    /// Advances Bramble Maze latches, Shadow Realm expiry, Cursed Crown countdowns/dispels,
    /// Bedlam orbiting zaps, and Terrorize flights.
    pub fn tick_dark_willow(&mut self) {
        self.tick_brambles();
        self.tick_shadow_realms();
        self.tick_cursed_crowns();
        self.tick_bedlams();
        self.tick_terrorizes();
    }

    fn tick_brambles(&mut self) {
        let mut bramble_hits: Vec<(Entity, Entity, u16, i32)> = Vec::new();
        let mut i = 0;
        while i < self.dark_willow.brambles.len() {
            let b = &mut self.dark_willow.brambles[i];
            if b.ticks_left <= 1 {
                self.dark_willow.brambles.remove(i);
                continue;
            }
            b.ticks_left -= 1;
            if b.arm_left > 0 {
                b.arm_left -= 1;
                i += 1;
                continue;
            }
            let bush = *b;
            let enemies = self.enemy_area_targets(
                bush.caster,
                bush.pos,
                dotaoss_sim::game::Radius::fixed(bush.latch_radius),
                true,
            );
            let victim = enemies.into_iter().min_by_key(|&e| {
                let d2 = self
                    .pos(e)
                    .map_or(i64::MAX, |p| p.distance_squared(bush.pos));
                (!self.is_hero(e), d2, e.index().0)
            });
            if let Some(v) = victim {
                bramble_hits.push((bush.caster, v, bush.latch_ticks, bush.damage_per_tick));
                self.dark_willow.brambles.remove(i);
            } else {
                i += 1;
            }
        }
        let bramble_interval = (rules::TICKS_PER_SECOND / 2).max(1) as u16;
        for (caster, victim, latch_ticks, dmg_per_tick) in bramble_hits {
            self.lay_stat_mod(
                victim,
                ModifierKind::periodic(
                    EffectId::BRAMBLE_MAZE_ROOT,
                    period_of(bramble_interval),
                    dmg_per_tick,
                    DamageKind::Magical,
                    false,
                    true,
                    self.tick,
                    dotaoss_core::PeriodicStats::ZERO,
                    ModFlags::NONE,
                ),
                caster,
                AbilityId::BRAMBLE_MAZE,
                u32::from(latch_ticks),
            );
        }
    }

    fn tick_shadow_realms(&mut self) {
        let mut entered = Vec::new();
        retain_state!(self.dark_willow.shadow_realms, |realm| {
            if !self.alive(realm.caster) {
                return false;
            }
            if realm.fade_left > 0 {
                realm.fade_left -= 1;
                if realm.fade_left == 0 {
                    entered.push((realm.caster, usize::from(realm.level), realm.duration));
                }
                return true;
            }
            self.has_effect(realm.caster, EffectId::SHADOW_REALM_BUFF)
        });
        for (caster, level, duration) in entered {
            self.enter_shadow_realm(caster, level, duration);
        }
    }

    fn tick_cursed_crowns(&mut self) {
        // A Crown follows its modifier's resisted duration and dispel events.
        let mut triggers = Vec::new();
        self.dark_willow.cursed_crowns.retain(|crown| {
            if let Some(stun) = crown.stun_on_removal {
                triggers.push((*crown, stun));
                false
            } else {
                true
            }
        });
        for (crown, stun) in triggers {
            if self.alive(crown.target) {
                self.trigger_cursed_crown(crown, stun);
            }
        }
    }

    fn collect_bedlam_zaps(
        &mut self,
        b: &mut BedlamActive,
        bedlam_zaps: &mut Vec<(Entity, Entity, i32)>,
    ) {
        let Some(c_pos) = self.pos(b.caster) else {
            return;
        };
        let wisp_pos = point_ahead(
            c_pos,
            Angle {
                brads: b.angle_brads as u16,
            },
            rules::units(b.roaming_radius),
        );
        let mut enemies = self.enemy_area_targets(
            b.caster,
            wisp_pos,
            dotaoss_sim::game::Radius::aoe(b.attack_radius),
            true,
        );
        enemies.retain(|&enemy| self.can_see_of(b.caster, enemy));
        enemies.sort_by_key(|&e| {
            let d2 = self
                .pos(e)
                .map_or(i64::MAX, |p| p.distance_squared(wisp_pos));
            (!self.is_hero(e), d2, e.index().0)
        });
        let before = bedlam_zaps.len();
        for target in enemies.into_iter().take(usize::from(b.target_count)) {
            bedlam_zaps.push((b.caster, target, b.damage));
        }
        if bedlam_zaps.len() > before {
            b.cooldown_left = b.attack_interval;
        }
    }

    fn tick_bedlams(&mut self) {
        let mut bedlam_zaps: Vec<(Entity, Entity, i32)> = Vec::new();
        let mut bi = 0;
        while bi < self.dark_willow.bedlams.len() {
            let mut b = self.dark_willow.bedlams[bi];
            b.elapsed += 1;
            // The wisp is home by the tick Bedlam ends on, and strikes nobody then.
            if !self.alive(b.caster) || b.elapsed >= b.duration {
                self.dark_willow.bedlams.remove(bi);
                continue;
            }
            b.angle_brads = (b.angle_brads - b.brads_per_tick) & 0xFFFF;
            b.cooldown_left = b.cooldown_left.saturating_sub(1);
            if b.cooldown_left == 0 {
                self.collect_bedlam_zaps(&mut b, &mut bedlam_zaps);
            }
            self.dark_willow.bedlams[bi] = b;
            bi += 1;
        }
        for (caster, target, damage) in bedlam_zaps {
            self.magic_hit(caster, AbilityId::BEDLAM, target, damage);
        }
    }

    fn tick_terrorizes(&mut self) {
        self.advance_owned_records(|world, flight: &mut TerrorizeFlight| {
            if flight.returning {
                let Some(home) = world
                    .pos(flight.caster)
                    .filter(|_| world.alive(flight.caster))
                else {
                    return false;
                };
                let step = Fixed::from_ratio(flight.return_speed, rules::TICKS_PER_SECOND as i32);
                flight.pos = move_towards(flight.pos, home, step);
                return flight.pos != home;
            }
            let step = Fixed::from_ratio(flight.out_speed, rules::TICKS_PER_SECOND as i32);
            flight.pos = move_towards(flight.pos, flight.dest, step);
            if flight.pos == flight.dest {
                world.land_terrorize(*flight);
                flight.returning = true;
            }
            true
        });
    }

    fn land_terrorize(&mut self, imp: TerrorizeFlight) {
        let enemies = self.enemy_area_targets(
            imp.caster,
            imp.dest,
            dotaoss_sim::game::Radius::aoe(imp.radius),
            true,
        );
        for e in enemies {
            if imp.impact_damage > 0 {
                self.magic_hit(imp.caster, AbilityId::TERRORIZE, e, imp.impact_damage);
            }
            self.lay_stat_mod(
                e,
                ModifierKind::Marker {
                    effect: EffectId::DARK_WILLOW_FEAR,
                },
                imp.caster,
                AbilityId::TERRORIZE,
                u32::from(imp.fear_ticks),
            );
        }
    }

    /// Cleans up Dark Willow runtime state on Death, Reincarnation, or ResetHero.
    #[inline(never)]
    pub fn teardown_dark_willow(&mut self, entity: Entity, full: bool) {
        self.dark_willow
            .shadow_realms
            .retain(|s| s.caster != entity);
        self.dark_willow
            .cursed_crowns
            .retain(|c| c.target != entity && (!full || c.caster != entity));
        self.dark_willow.bedlams.retain(|b| b.caster != entity);
        if full {
            self.dark_willow.brambles.retain(|b| b.caster != entity);
        }
    }
}
