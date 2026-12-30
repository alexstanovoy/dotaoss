use dotaoss_core::heroes::muerta::data::{
    MUERTA_DEAD_SHOT_V, MUERTA_GUNSLINGER_V, MUERTA_PIERCE_THE_VEIL_V, MUERTA_SPECTRAL_SLUG_V,
    MUERTA_SUPERNATURAL_V, MUERTA_THE_CALLING_V,
};
use dotaoss_core::{
    Dispel as CoreDispel, ModFlags, ModifierKind as Mk, StatDelta, facing_towards, kind_def,
    percent_to_bp, point_ahead, rules, segment_distance_squared,
};
use dotaoss_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target, Team,
    UnitKind, Vec2,
};
use dotaoss_sim::engine::Entity;
use dotaoss_sim::game::systems::ground_wave::unit_dir_milli;
use dotaoss_sim::game::systems::muerta::{
    CallingZone, DeadShotCastLevel, DeadShotFear, DeadShotRicochet, DeadShotTreeShot,
    MAX_CALLING_ZONES, MAX_REVENANT_COOLDOWNS, MAX_RICOCHET_HITS, MAX_RICOCHETS,
    PendingVeilTransform, REVENANT_HIT_COOLDOWN_TICKS, RevenantHitCd, VEIL_STATES,
};
use dotaoss_sim::game::systems::strike::InstantAttackSpec;
use dotaoss_sim::game::{
    CastCx, CastResult, Dispel, DispelPower, Purpose, Push, PushKind, RemovalReason,
    TrackingProjectile, WENT_OFF, World, push_bounded, wire_id,
};

#[dotaoss_derive::kit(MuertaKit)]
impl World {
    /// Q — Dead Shot: fires a Magical shot at an enemy unit (or a standing tree via `Target::Pos`),
    /// slowing the primary unit and ricocheting behind it to damage enemies and fear heroes.
    /// Supports L25L 2-charge talent and Scepter.
    pub fn cast_dead_shot(&mut self, cast: CastCx) -> CastResult {
        let (caster, lvl, target) = (cast.caster, cast.level, cast.target);
        let range = self.lv_int(caster, &MUERTA_DEAD_SHOT_V.ability_cast_range, lvl);
        // Tree ricochet: `Target::Pos` (straight away) or `Target::Vector` (chosen direction)
        // near a standing tree within 150u, flying at Dead Shot's projectile speed before impact.
        if let Some((spot, aim_dir)) = match target {
            Target::Pos(spot) => Some((spot, None)),
            Target::Vector { start, end } => Some((start, (end != start).then_some(end - start))),
            _ => None,
        } {
            let (from, to, side) =
                self.validate_point_cast(caster, Ab::DEAD_SHOT, Target::Pos(spot), Some(range))?;
            let tree = self.trees.nearest(to, rules::units(150))?;
            let tree_pos = self.trees.spot(tree)?;
            let adjust = self.consume_ability_charge(caster, Ab::DEAD_SHOT)?;
            let speed = self.lv_int(caster, &MUERTA_DEAD_SHOT_V.speed, lvl).max(1);
            let damage = self.lv_int(caster, &MUERTA_DEAD_SHOT_V.damage, lvl);
            let speed_per_tick = dotaoss_core::per_tick(rules::units(speed));
            let wire_id = self.alloc_zone_id();
            push_bounded(
                &mut self.muerta.tree_shots,
                MAX_RICOCHETS,
                DeadShotTreeShot {
                    owner: caster,
                    team: side,
                    from,
                    at: from,
                    tree_pos,
                    aim_dir,
                    speed_per_tick,
                    level: lvl as u8,
                    damage,
                    wire_id,
                },
            );
            return Some(adjust);
        }
        let aimed = self.validate_unit_cast(caster, Ab::DEAD_SHOT, target, Some(range), false)?;
        let adjust = self.consume_ability_charge(caster, Ab::DEAD_SHOT)?;
        let speed = self.lv_int(caster, &MUERTA_DEAD_SHOT_V.speed, lvl);
        let damage = self.lv_int(caster, &MUERTA_DEAD_SHOT_V.damage, lvl);
        let slow_ticks = self.lv_ticks(caster, &MUERTA_DEAD_SHOT_V.impact_slow_duration, lvl);
        let slow_mod = self.laid_mod(Ef::DEAD_SHOT_SLOW, caster, lvl);
        let missile = self.spawn_spell_projectile(
            caster,
            aimed.target,
            Ab::DEAD_SHOT,
            speed,
            false,
            damage,
            Dk::Magical,
            0,
            Some(slow_mod),
            slow_ticks,
            0,
            false,
            true,
        );
        let direction = dotaoss_core::resolve_vector_cast(target, |_| Some(aimed.to))
            .map(|(start, end)| end - start);
        self.record_dead_shot_aim(missile, lvl as u8, direction);
        Some(adjust)
    }

    fn record_dead_shot_aim(&mut self, missile: Entity, level: u8, direction: Option<Vec2>) {
        if self.muerta.dead_shot_levels.len() >= MAX_RICOCHETS * 2 {
            self.muerta.dead_shot_levels.remove(0);
        }
        self.muerta.dead_shot_levels.push(DeadShotCastLevel {
            missile,
            level,
            direction,
        });
    }

    /// Preserves the original cast level when Lotus Orb reflects a Dead Shot projectile.
    pub fn copy_dead_shot_level(&mut self, orig_missile: Entity, new_missile: Entity) {
        if let Some(entry) = self
            .muerta
            .dead_shot_levels
            .iter()
            .find(|e| e.missile == orig_missile)
            .copied()
        {
            self.record_dead_shot_aim(
                new_missile,
                entry.level,
                entry.direction.map(|delta| Vec2::ZERO - delta),
            );
        }
    }

    pub fn take_dead_shot_aim(&mut self, missile: Entity, owner: Entity) -> (usize, Option<Vec2>) {
        if let Some(pos) = self
            .muerta
            .dead_shot_levels
            .iter()
            .position(|e| e.missile == missile)
        {
            let aim = self.muerta.dead_shot_levels.remove(pos);
            return (usize::from(aim.level), aim.direction);
        }
        (
            dotaoss_core::Rank::learned(self.carried_level(owner, Ab::DEAD_SHOT))
                .map_or(0, dotaoss_core::Rank::index),
            None,
        )
    }

    /// Resolves Dead Shot primary impact (Magical damage hits BKB; slow attaches dormantly
    /// during Debuff Immunity per Dota 7.42) and spawns the ricochet wave away from the caster.
    pub fn dead_shot_impact(&mut self, missile: Entity, proj: TrackingProjectile) {
        let (lvl, direction) = self.take_dead_shot_aim(missile, proj.owner);
        let dotaoss_sim::game::TrackingPayload::SpellHit {
            damage,
            modifier,
            modifier_ticks,
            source_team,
            ..
        } = proj.payload
        else {
            return;
        };
        if self.valid_area_enemy(source_team, proj.target, true) {
            self.magic_hit(proj.owner, Ab::DEAD_SHOT, proj.target, damage);
            if let Some(mod_kind) = modifier
                && modifier_ticks > 0
            {
                self.lay_stat_mod(
                    proj.target,
                    mod_kind,
                    proj.owner,
                    Ab::DEAD_SHOT,
                    modifier_ticks,
                );
            }
        }
        let from = direction.map_or_else(
            || self.pos(proj.owner).unwrap_or(proj.last_pos),
            |delta| proj.last_pos - delta,
        );
        self.spawn_dead_shot_ricochet(
            proj.owner,
            source_team,
            proj.target,
            from,
            proj.last_pos,
            lvl,
            damage,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn_dead_shot_ricochet(
        &mut self,
        owner: Entity,
        source_team: Team,
        primary: Entity,
        from: Vec2,
        impact_pos: Vec2,
        lvl: usize,
        damage: i32,
    ) {
        let fallback = self.facing_of(owner);
        let (dx, dy, _) = unit_dir_milli(from, impact_pos, fallback);
        let cast_range = self.lv_int(owner, &MUERTA_DEAD_SHOT_V.ability_cast_range, lvl);
        let mult = self.lv(owner, &MUERTA_DEAD_SHOT_V.ricochet_distance_multiplier, lvl);
        let dist_int = ((i64::from(cast_range) * i64::from(mult.0)) / 1000).max(1) as i32;
        let speed = self.lv_int(owner, &MUERTA_DEAD_SHOT_V.speed, lvl).max(1);
        let start_r = self.lv_int(owner, &MUERTA_DEAD_SHOT_V.ricochet_radius_start, lvl);
        let base_end_r = self.lv_int(owner, &MUERTA_DEAD_SHOT_V.ricochet_radius_end, lvl);
        let expand_per_sec = self.lv_int(
            owner,
            &MUERTA_DEAD_SHOT_V.ricochet_radius_expansion_per_second,
            lvl,
        );
        let end_r = base_end_r
            + (i64::from(expand_per_sec) * i64::from(dist_int) / i64::from(speed)) as i32;
        let fear_ticks = self.lv_ticks(owner, &MUERTA_DEAD_SHOT_V.ricochet_fear_duration, lvl);
        let pierces = self.lv_int(owner, &MUERTA_DEAD_SHOT_V.scepter_pierces, lvl) > 0;
        let total_dist = rules::units(dist_int);
        let speed_per_tick = dotaoss_core::per_tick(rules::units(speed));
        push_bounded(
            &mut self.muerta.ricochets,
            MAX_RICOCHETS,
            DeadShotRicochet {
                owner,
                team: source_team,
                primary,
                pos: impact_pos,
                dir_x_milli: dx as i16,
                dir_y_milli: dy as i16,
                speed_per_tick,
                distance_left: total_dist,
                total_distance: total_dist,
                start_radius: start_r,
                end_radius: end_r,
                damage,
                fear_ticks,
                pierces_heroes: pierces,
                hit: Vec::new(),
            },
        );
    }

    /// W — The Calling: summons a slowing ground zone with orbiting revenants that deal
    /// Magical damage and Silence on contact.
    pub fn cast_the_calling(&mut self, cast: CastCx) -> CastResult {
        let (caster, lvl) = (cast.caster, cast.level);
        let (_, to, side) = self.point_aimed(cast)?;
        let duration = self.lv_ticks(caster, &MUERTA_THE_CALLING_V.duration, lvl);
        let damage = self.lv_int(caster, &MUERTA_THE_CALLING_V.damage, lvl);
        let orbit_radius = self.lv_int(caster, &MUERTA_THE_CALLING_V.dead_zone_distance, lvl);
        let hit_radius = self.lv_int(caster, &MUERTA_THE_CALLING_V.hit_radius, lvl);
        let num_rev = self
            .lv_int(caster, &MUERTA_THE_CALLING_V.num_revenants, lvl)
            .clamp(1, 16) as u8;
        let slow_pct = self
            .laid_stat(Ef::THE_CALLING_SLOW, caster, lvl)
            .delta
            .move_speed_pct();
        let silence_ticks = self.lv_ticks(caster, &MUERTA_THE_CALLING_V.silence_duration, lvl);
        // Convert rad/s (milli-rad/s from Dec) to milli-brads/tick:
        // 1 rad = 65536 / (2 * pi) ~= 10430 brads; per tick (/30) -> * 10430 / 30 ~= 348.
        let rad_milli_to_milli_brads_per_tick = |milli_rad_per_sec: i32| -> i32 {
            (i64::from(milli_rad_per_sec) * 10430 / i64::from(rules::TICKS_PER_SECOND)) as i32
        };
        let v_init = self.lv(caster, &MUERTA_THE_CALLING_V.speed_initial, lvl).0;
        let v_max = self.lv(caster, &MUERTA_THE_CALLING_V.speed_max, lvl).0;
        let accel = self.lv(caster, &MUERTA_THE_CALLING_V.acceleration, lvl).0;
        let omega_init = rad_milli_to_milli_brads_per_tick(v_init);
        let omega_max = rad_milli_to_milli_brads_per_tick(v_max).max(omega_init);
        let accel_per_tick =
            (rad_milli_to_milli_brads_per_tick(accel) / rules::TICKS_PER_SECOND as i32).max(1);
        let zone_id = self.alloc_zone_id();
        push_bounded(
            &mut self.muerta.calling_zones,
            MAX_CALLING_ZONES,
            CallingZone {
                owner: caster,
                team: side,
                center: to,
                orbit_radius,
                hit_radius,
                num_revenants: num_rev,
                damage,
                slow_pct,
                silence_ticks,
                remaining_ticks: duration.max(1),
                angle_brads: 0,
                omega_milli_brads: omega_init,
                omega_max_milli_brads: omega_max,
                accel_milli_brads: accel_per_tick,
                hit_cd: Vec::new(),
                zone_id,
            },
        );
        WENT_OFF
    }

    /// E — Gunslinger: toggles the double-shot passive on or off. `auto_cast` is the toggle as
    /// the snapshot shows it (`true` is on), and it starts on (7.36: "toggled on by default").
    pub fn toggle_gunslinger(&mut self, cast: CastCx) -> CastResult {
        let caster = cast.caster;
        if !self.alive(caster) {
            return None;
        }
        if let Some(book) = self.abilities.get_mut(caster)
            && let Some(slot) = book.slots.iter_mut().find(|s| s.id == Ab::GUNSLINGER)
        {
            slot.auto_cast = !slot.auto_cast;
            return WENT_OFF;
        }
        None
    }

    /// Whether Gunslinger is learned and toggled on for `unit`.
    pub fn gunslinger_enabled(&self, unit: Entity) -> bool {
        self.abilities.get(unit).is_some_and(|book| {
            book.slots
                .iter()
                .any(|s| s.id == Ab::GUNSLINGER && s.level > 0 && s.auto_cast)
        })
    }

    /// Triggers Muerta's Gunslinger secondary shot when an attack launches.
    /// Respects Break, toggle state, and recursion guard.
    pub fn maybe_trigger_gunslinger(&mut self, attacker: Entity, primary: Entity) {
        if self.muerta.in_gunslinger
            || !self.alive(attacker)
            || !self.passive_active(attacker, Ab::GUNSLINGER)
            || self.wears_illusion(attacker)
            || !self.gunslinger_enabled(attacker)
        {
            return;
        }
        let lvl_u8 = self.carried_level(attacker, Ab::GUNSLINGER);
        if lvl_u8 == 0 {
            return;
        }
        let lvl = usize::from(lvl_u8 - 1);
        let chance = self
            .lv_int(attacker, &MUERTA_GUNSLINGER_V.double_shot_chance, lvl)
            .clamp(0, 100) as u32;
        if chance == 0 {
            return;
        }
        let mut draw = self
            .rng
            .for_unit_at_tick(Purpose::Gunslinger, wire_id(attacker), self.tick);
        if draw.below(100) >= chance {
            return;
        }
        let bonus_range = self.lv_int(
            attacker,
            &MUERTA_GUNSLINGER_V.target_search_bonus_range,
            lvl,
        );
        let bonus_damage = self.lv_int(attacker, &MUERTA_GUNSLINGER_V.bonus_damage, lvl);
        let Some(stats) = self.stats.get(attacker).copied() else {
            return;
        };
        let search_range = stats.attack_range + rules::units(bonus_range);
        let secondary = self
            .pick_gunslinger_target(attacker, primary, search_range)
            .unwrap_or(primary);
        self.muerta.in_gunslinger = true;
        self.perform_instant_attack(InstantAttackSpec {
            bonus_flat_damage: bonus_damage,
            roll_damage: true,
            projectile_speed: stats.projectile_speed,
            ..InstantAttackSpec::with_procs(
                attacker,
                secondary,
                dotaoss_core::Credit::Ability(Ab::GUNSLINGER),
            )
        });
        self.muerta.in_gunslinger = false;
    }

    /// The second gun's target (7.38: "heroes, then non-hero units, then buildings"), among what
    /// the attack the second shot is can reach; equals fall to the seeded rank.
    fn pick_gunslinger_target(
        &self,
        attacker: Entity,
        primary: Entity,
        search_range: Fixed,
    ) -> Option<Entity> {
        let reachable = self.entities.iter().filter(|&other| {
            other != primary
                && other != attacker
                && self.hostile(attacker, other)
                && self.within_reach(attacker, other, search_range)
                && self.attack_form_allows_target(attacker, other)
                && !self.is_out_of_world(other)
                && !self
                    .stats
                    .get(other)
                    .is_some_and(|stats| stats.invulnerable)
                && !matches!(
                    self.kind.get(other),
                    Some(UnitKind::Ward | UnitKind::Courier)
                )
        });
        let tier = |other: Entity| match self.kind.get(other) {
            Some(UnitKind::Hero) => 0,
            Some(&kind) if kind_def(kind).structure => 2,
            _ => 1,
        };
        self.best_ranked(attacker, None, reachable, tier)
    }

    /// D (Shard) — Spectral Slug: 2-charge projectile dealing Magical damage, knocking back,
    /// slowing, and turning the target Ethereal.
    pub fn cast_spectral_slug(&mut self, cast: CastCx) -> CastResult {
        let caster = cast.caster;
        if !self.has_shard(caster) {
            return None;
        }
        let aimed = self.unit_aimed(cast)?;
        let adjust = self.consume_ability_charge(caster, Ab::SPECTRAL_SLUG)?;
        let speed = self.lv_int(caster, &MUERTA_SPECTRAL_SLUG_V.projectile_speed, 0);
        let damage = self.lv_int(caster, &MUERTA_SPECTRAL_SLUG_V.damage, 0);
        let dur = self.lv_ticks(caster, &MUERTA_SPECTRAL_SLUG_V.duration, 0);
        let eth_mod = Mk::stat_mod(
            Ef::SPECTRAL_SLUG_ETHEREAL,
            self.laid_stat(Ef::SPECTRAL_SLUG_ETHEREAL, caster, 0).delta,
            ModFlags::ETHEREAL,
        );
        self.spawn_spell_projectile(
            caster,
            aimed.target,
            Ab::SPECTRAL_SLUG,
            speed,
            true,
            damage,
            Dk::Magical,
            0,
            Some(eth_mod),
            dur,
            0,
            false,
            true,
        );
        Some(adjust)
    }

    /// Resolves Spectral Slug impact: Magical damage hits BKB; knockback + ethereal debuff
    /// guarded by `!self.is_debuff_immune(target)`.
    pub fn spectral_slug_impact(&mut self, proj: TrackingProjectile) {
        let dotaoss_sim::game::TrackingPayload::SpellHit {
            damage,
            modifier,
            modifier_ticks,
            source_team,
            ..
        } = proj.payload
        else {
            return;
        };
        if !self.valid_area_enemy(source_team, proj.target, true) {
            return;
        }
        self.magic_hit(proj.owner, Ab::SPECTRAL_SLUG, proj.target, damage);
        if let Some(mod_kind) = modifier
            && modifier_ticks > 0
        {
            self.lay_stat_mod(
                proj.target,
                mod_kind,
                proj.owner,
                Ab::SPECTRAL_SLUG,
                modifier_ticks,
            );
        }
        self.spectral_slug_knockback(proj);
    }

    /// R — Pierce the Veil: Basic Dispel, attack immunity, phased movement, bonus base attack
    /// damage %, and Magical attack conversion.
    pub fn cast_pierce_the_veil(&mut self, cast: CastCx) -> CastResult {
        let (caster, lvl) = (cast.caster, cast.level);
        if !self.alive(caster) {
            return None;
        }
        self.dispel(caster, Dispel::Debuffs, DispelPower::Basic);
        let dur = self.lv_ticks(caster, &MUERTA_PIERCE_THE_VEIL_V.duration, lvl);
        let transform = self.lv_ticks(caster, &MUERTA_PIERCE_THE_VEIL_V.transform_duration, lvl);
        let total_dur = dur.saturating_add(transform);
        self.lay_stat_mod(
            caster,
            Mk::stat_mod(
                Ef::PIERCE_THE_VEIL,
                self.laid_stat(Ef::PIERCE_THE_VEIL, caster, lvl).delta,
                VEIL_STATES.and(ModFlags::STUNNED),
            ),
            caster,
            Ab::PIERCE_THE_VEIL,
            total_dur,
        );
        self.muerta
            .veil_casters
            .retain(|entry| entry.caster != caster);
        self.muerta.veil_casters.push(PendingVeilTransform {
            caster,
            formed_at: self.tick + transform,
        });
        WENT_OFF
    }

    /// Innate — Supernatural: awards permanent spell amp stacks when an enemy hero falls
    /// within `stack_collection_range` (or is killed by the bearer).
    #[inline(never)]
    pub fn on_hero_death_muerta(
        &mut self,
        fall: &dotaoss_sim::game::FallenBody,
        killer: Option<Entity>,
    ) {
        if !self.is_primary_hero(fall.root) {
            return;
        }
        let bearer = fall.root;
        if let Some(modifiers) = self.modifiers.get_mut(bearer) {
            for held in modifiers.iter_mut() {
                if let Mk::Stacks {
                    effect: Ef::SUPERNATURAL_STACKS,
                    ref mut stacks,
                    ..
                } = held.kind
                {
                    *stacks -= *stacks / 2;
                }
            }
        }
        let fallen = fall.body;
        let Some(fallen_pos) = self.pos(fallen) else {
            return;
        };
        let Some(fallen_team) = self.team.get(fallen).copied() else {
            return;
        };
        let candidates: Vec<Entity> = self
            .seats
            .iter()
            .filter_map(|s| s.unit)
            .filter(|&u| {
                self.alive(u)
                    && self.carried_level(u, Ab::SUPERNATURAL) > 0
                    && self.passive_active(u, Ab::SUPERNATURAL)
                    && self.team.get(u).is_some_and(|&t| t != fallen_team)
            })
            .collect();
        for bearer in candidates {
            let range = self.lv_int(bearer, &MUERTA_SUPERNATURAL_V.stack_collection_range, 0);
            let in_range = killer == Some(bearer)
                || self
                    .pos(bearer)
                    .is_some_and(|p| p.within(fallen_pos, rules::units(range)));
            if !in_range {
                continue;
            }
            self.add_supernatural_stack(bearer);
        }
    }

    /// One more Supernatural stack on `bearer`, up to its cap.
    fn add_supernatural_stack(&mut self, bearer: Entity) {
        let max_stacks = self
            .lv_int(bearer, &MUERTA_SUPERNATURAL_V.max_stacks, 0)
            .clamp(1, i32::from(u16::MAX)) as u16;
        let prev = self.stacks_of(bearer, Ef::SUPERNATURAL_STACKS);
        let next = prev.saturating_add(1).min(max_stacks);
        self.apply_ability_stat_mod(
            bearer,
            Mk::stacks_mod(
                Ef::SUPERNATURAL_STACKS,
                CoreDispel::No,
                next,
                max_stacks,
                self.laid_stat(Ef::SUPERNATURAL_STACKS, bearer, 0).delta,
            ),
            Some(bearer),
            Ab::SUPERNATURAL,
            None,
        );
    }

    /// Advances Dead Shot tree shots, ricochets, The Calling zones, and Pierce the Veil transform.
    #[inline(never)]
    pub fn tick_muerta(&mut self) {
        self.tick_dead_shot_tree_shots();
        self.tick_dead_shot_ricochets();
        self.tick_calling_zones();
        self.tick_pierce_the_veil_transform();
        if !self.muerta.fears.is_empty() {
            let mut fears = std::mem::take(&mut self.muerta.fears);
            fears.retain(|f| self.alive(f.victim) && self.has_effect(f.victim, Ef::DEAD_SHOT_FEAR));
            self.muerta.fears = fears;
        }
    }

    fn tick_dead_shot_tree_shots(&mut self) {
        if self.muerta.tree_shots.is_empty() {
            return;
        }
        let shots = std::mem::take(&mut self.muerta.tree_shots);
        let mut kept = Vec::with_capacity(shots.len());
        for mut shot in shots {
            let next = dotaoss_core::move_towards(shot.at, shot.tree_pos, shot.speed_per_tick);
            shot.at = next;
            if next != shot.tree_pos {
                kept.push(shot);
                continue;
            }
            if let Some(tree) = self
                .trees
                .nearest(shot.tree_pos, rules::units(rules::TREE_RADIUS))
            {
                self.fell_tree(tree, shot.owner);
            }
            let from = shot
                .aim_dir
                .map_or(shot.from, |delta| shot.tree_pos - delta);
            self.spawn_dead_shot_ricochet(
                shot.owner,
                shot.team,
                shot.owner,
                from,
                shot.tree_pos,
                usize::from(shot.level),
                shot.damage,
            );
        }
        self.muerta.tree_shots = kept;
    }

    fn tick_pierce_the_veil_transform(&mut self) {
        if self.muerta.veil_casters.is_empty() {
            return;
        }
        let casters = std::mem::take(&mut self.muerta.veil_casters);
        let mut kept = Vec::with_capacity(casters.len());
        for entry in casters {
            let caster = entry.caster;
            let active = self.alive(caster) && self.has_effect(caster, Ef::PIERCE_THE_VEIL);
            if !active {
                continue;
            }
            if self.tick >= entry.formed_at {
                self.finish_veil_transform(caster);
            } else {
                kept.push(entry);
            }
        }
        self.muerta.veil_casters = kept;
    }

    fn finish_veil_transform(&mut self, caster: Entity) {
        self.modifiers.edit_matching(
            caster,
            |held| held.kind.effect_id() == Ef::PIERCE_THE_VEIL,
            |held, _| {
                if let Mk::StatMod { flags, .. } = &mut held.kind {
                    *flags = VEIL_STATES;
                }
            },
        );
        self.ensure_stats(caster);
    }

    fn spectral_slug_knockback(&mut self, proj: TrackingProjectile) {
        if self.blocks_instant_effect(proj.target, false) {
            return;
        }
        let (Some(from), Some(at), Some(stats)) = (
            self.pos(proj.owner),
            self.pos(proj.target),
            self.stats.get(proj.owner),
        ) else {
            return;
        };
        // It drives nobody out of her attack range, told from centre to centre.
        let gap = Fixed {
            raw: dotaoss_core::isqrt64(from.distance_squared(at)) as i32,
        };
        let data = &MUERTA_SPECTRAL_SLUG_V;
        let distance = self
            .lv_fixed(proj.owner, &data.knockback_distance, 0)
            .min(stats.attack_range - gap);
        if distance <= Fixed::ZERO {
            return;
        }
        let duration = self
            .lv_ticks(proj.owner, &data.knockback_duration, 0)
            .max(1);
        let facing = if from == at {
            self.facing_of(proj.owner)
        } else {
            facing_towards(from, at)
        };
        let aim = dotaoss_core::clamp_to_map(point_ahead(at, facing, distance));
        let speed = distance.mul_ratio(rules::TICKS_PER_SECOND as i32, duration as i32);
        let slug = Inflictor::Ability(Ab::SPECTRAL_SLUG);
        let push = Push {
            kind: PushKind::Displace,
            ..self.push_from(proj.owner, slug, [at, aim], speed)
        };
        self.start_forced_motion(proj.target, push);
    }

    fn tick_dead_shot_ricochets(&mut self) {
        if self.muerta.ricochets.is_empty() {
            return;
        }
        let mut ricochets = std::mem::take(&mut self.muerta.ricochets);
        let mut kept = Vec::with_capacity(ricochets.len());
        let fear_mod = Mk::state(Ef::DEAD_SHOT_FEAR, ModFlags::FEARED);
        for mut r in ricochets.drain(..) {
            if r.distance_left <= Fixed::ZERO {
                continue;
            }
            let prev_pos = r.pos;
            let step = r.speed_per_tick.max(Fixed::EPSILON).min(r.distance_left);
            let next_pos = Vec2 {
                x: Fixed {
                    raw: prev_pos.x.raw.saturating_add(
                        (i64::from(step.raw) * i64::from(r.dir_x_milli) / 1000) as i32,
                    ),
                },
                y: Fixed {
                    raw: prev_pos.y.raw.saturating_add(
                        (i64::from(step.raw) * i64::from(r.dir_y_milli) / 1000) as i32,
                    ),
                },
            };
            let total = r.total_distance.raw.max(1);
            r.pos = next_pos;
            r.distance_left = (r.distance_left - step).max(Fixed::ZERO);
            let traveled = (total - r.distance_left.raw).clamp(0, total);
            let cur_r_int = r.start_radius
                + (i64::from(r.end_radius - r.start_radius) * i64::from(traveled)
                    / i64::from(total)) as i32;
            let cur_r = rules::units(cur_r_int);
            let stopped = self.hit_dead_shot_ricochet(&mut r, prev_pos, cur_r, fear_mod);
            if !stopped && r.distance_left > Fixed::ZERO {
                kept.push(r);
            }
        }
        self.muerta.ricochets = kept;
    }

    fn hit_dead_shot_ricochet(
        &mut self,
        r: &mut DeadShotRicochet,
        prev_pos: Vec2,
        cur_r: Fixed,
        fear_mod: dotaoss_core::DeltaModifier,
    ) -> bool {
        let next_pos = r.pos;
        let mut stopped = false;
        let candidates = self.take_entity_snapshot();
        for other in candidates.iter().copied() {
            if r.hit.len() >= MAX_RICOCHET_HITS {
                break;
            }
            if other == r.primary
                || r.hit.contains(&other)
                || !self.valid_area_enemy(r.team, other, true)
            {
                continue;
            }
            let Some(vpos) = self.pos(other) else {
                continue;
            };
            let hull = self.hull.get(other).map_or(Fixed::ZERO, |h| h.bound);
            let hits = vpos.within(next_pos, cur_r + hull)
                || segment_distance_squared(vpos, prev_pos, next_pos)
                    <= (cur_r + hull).squared_raw();
            if !hits {
                continue;
            }
            r.hit.push(other);
            self.magic_hit(r.owner, Ab::DEAD_SHOT, other, r.damage);
            let is_hero = self.kind.get(other) == Some(&UnitKind::Hero);
            if is_hero {
                if r.fear_ticks > 0 {
                    self.lay_stat_mod(other, fear_mod, r.owner, Ab::DEAD_SHOT, r.fear_ticks);
                    self.muerta.fears.retain(|f| f.victim != other);
                    push_bounded(
                        &mut self.muerta.fears,
                        MAX_RICOCHET_HITS,
                        DeadShotFear {
                            victim: other,
                            dir_x_milli: r.dir_x_milli,
                            dir_y_milli: r.dir_y_milli,
                        },
                    );
                }
                if !r.pierces_heroes {
                    stopped = true;
                    break;
                }
            }
        }
        self.recycle_entity_snapshot(candidates);
        stopped
    }

    fn tick_calling_zones(&mut self) {
        if self.muerta.calling_zones.is_empty() {
            return;
        }
        let mut zones = std::mem::take(&mut self.muerta.calling_zones);
        let mut kept = Vec::with_capacity(zones.len());
        let silence_mod = Mk::state(Ef::THE_CALLING_SILENCE, ModFlags::SILENCED);
        for mut z in zones.drain(..) {
            if z.remaining_ticks == 0 {
                continue;
            }
            // The revenants speed up as they circle counter-clockwise.
            z.omega_milli_brads =
                (z.omega_milli_brads + z.accel_milli_brads).min(z.omega_max_milli_brads);
            let delta_brads = (z.omega_milli_brads / 1000).clamp(0, i32::from(u16::MAX)) as u16;
            z.angle_brads = z.angle_brads.wrapping_add(delta_brads);
            for cd in &mut z.hit_cd {
                cd.ticks = cd.ticks.saturating_sub(1);
            }
            z.hit_cd.retain(|cd| cd.ticks > 0);

            self.tick_calling_revenants(&mut z, silence_mod);
            z.remaining_ticks -= 1;
            if z.remaining_ticks > 0 {
                kept.push(z);
            }
        }
        self.muerta.calling_zones = kept;
    }

    fn tick_calling_revenants(
        &mut self,
        z: &mut CallingZone,
        silence_mod: dotaoss_core::DeltaModifier,
    ) {
        let orbit_r = self.ability_reach(z.owner, Ab::THE_CALLING, z.orbit_radius);
        let hit_r = self.ability_reach(z.owner, Ab::THE_CALLING, z.hit_radius);
        let aura_r = orbit_r + hit_r;
        let slow_mod = Mk::stat_mod(
            Ef::THE_CALLING_SLOW,
            StatDelta {
                move_speed_bp: percent_to_bp(z.slow_pct),
                ..StatDelta::ZERO
            },
            ModFlags::NONE,
        );

        // Compute revenant positions deterministically using Angle + point_ahead.
        let n = u16::from(z.num_revenants.max(1));
        let step_brads = (u32::from(u16::MAX) + 1) / u32::from(n);
        let mut rev_pos = [Vec2::ZERO; 16];
        for (i, slot) in rev_pos.iter_mut().enumerate().take(usize::from(n)) {
            let ang = Angle {
                brads: z.angle_brads.wrapping_add((step_brads * i as u32) as u16),
            };
            *slot = point_ahead(z.center, ang, orbit_r);
        }

        let candidates = self.take_entity_snapshot();
        for enemy in candidates.iter().copied() {
            if !self.valid_area_enemy(z.team, enemy, true) {
                continue;
            }
            let Some(epos) = self.pos(enemy) else {
                continue;
            };
            let hull = self.hull.get(enemy).map_or(Fixed::ZERO, |h| h.bound);
            // Aura slow inside outer ring (attaches dormantly during Debuff Immunity).
            if epos.within(z.center, aura_r + hull) {
                self.lay_stat_mod(
                    enemy,
                    slow_mod,
                    z.owner,
                    Ab::THE_CALLING,
                    15, // 0.5s aura linger
                );
            }
            self.hit_calling_revenants(
                z,
                enemy,
                epos,
                hit_r + hull,
                &rev_pos[..usize::from(n).min(rev_pos.len())],
                silence_mod,
            );
        }
        self.recycle_entity_snapshot(candidates);
    }

    fn hit_calling_revenants(
        &mut self,
        z: &mut CallingZone,
        enemy: Entity,
        epos: Vec2,
        hit_reach: Fixed,
        rev_pos: &[Vec2],
        silence_mod: dotaoss_core::DeltaModifier,
    ) {
        for (rev_idx, &rpos) in rev_pos.iter().enumerate() {
            let r_u8 = rev_idx as u8;
            if !epos.within(rpos, hit_reach) {
                continue;
            }
            if z.hit_cd.iter().any(|cd| cd.rev == r_u8 && cd.unit == enemy) {
                continue;
            }
            if z.hit_cd.len() < MAX_REVENANT_COOLDOWNS {
                z.hit_cd.push(RevenantHitCd {
                    rev: r_u8,
                    unit: enemy,
                    ticks: REVENANT_HIT_COOLDOWN_TICKS,
                });
            }
            self.magic_hit(z.owner, Ab::THE_CALLING, enemy, z.damage);
            if z.silence_ticks > 0 {
                self.lay_stat_mod(
                    enemy,
                    silence_mod,
                    z.owner,
                    Ab::THE_CALLING,
                    z.silence_ticks,
                );
            }
        }
    }
    /// Cleans up Muerta runtime state on death, reincarnation, or ResetHero.
    #[inline(never)]
    pub fn teardown_muerta(&mut self, entity: Entity, full: bool, reset: bool) {
        self.muerta
            .veil_casters
            .retain(|entry| entry.caster != entity);
        self.muerta.fears.retain(|f| f.victim != entity);
        if full {
            self.muerta.tree_shots.retain(|s| s.owner != entity);
            self.muerta.ricochets.retain(|r| r.owner != entity);
            self.muerta.calling_zones.retain(|z| z.owner != entity);
            self.muerta
                .dead_shot_levels
                .retain(|e| self.entities.contains(e.missile));
        }
        if reset {
            self.remove_effect(entity, RemovalReason::Teardown, Ef::SUPERNATURAL_STACKS);
        }
    }
}
