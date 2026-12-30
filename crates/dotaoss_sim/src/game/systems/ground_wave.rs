//! Shared directional ground-wave & expanding-cone system (`GroundWave`).

use dotaoss_core::{
    DamageFlags, ModifierKind, facing_towards, kind_def, move_towards, per_tick, point_ahead,
    rules, segment_distance_squared, turn_towards,
};
use dotaoss_proto::{AbilityId, Angle, DamageKind, Fixed, Inflictor, Team, Vec2};

use super::cadence::{beats, period_of};
use crate::engine::Entity;
use crate::game::{
    GroundWave, Hit, MAX_GROUND_WAVES, MAX_WAVE_STRUCK, WaveArrival, WavePayload, WaveShape,
    WaveSpell, World,
};

/// Computes a deterministic unit direction `(dir_x_milli, dir_y_milli)` in `[-1000, 1000]`
/// and facing angle from `origin` towards `spot` (falling back to `fallback_facing` if equal).
pub fn unit_dir_milli(origin: Vec2, spot: Vec2, fallback_facing: Angle) -> (i32, i32, Angle) {
    let dx = i64::from(spot.x.raw) - i64::from(origin.x.raw);
    let dy = i64::from(spot.y.raw) - i64::from(origin.y.raw);
    let dist_sq = dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy));
    if dist_sq > 0 {
        let len = ((dist_sq as u64).isqrt() as i64).max(1);
        (
            (dx.saturating_mul(1000) / len).clamp(-1000, 1000) as i32,
            (dy.saturating_mul(1000) / len).clamp(-1000, 1000) as i32,
            facing_towards(origin, spot),
        )
    } else {
        let ahead = dotaoss_core::point_ahead(origin, fallback_facing, rules::units(1000));
        let fdx = i64::from(ahead.x.raw) - i64::from(origin.x.raw);
        let fdy = i64::from(ahead.y.raw) - i64::from(origin.y.raw);
        let flen = ((fdx
            .saturating_mul(fdx)
            .saturating_add(fdy.saturating_mul(fdy)) as u64)
            .isqrt() as i64)
            .max(1);
        (
            (fdx.saturating_mul(1000) / flen).clamp(-1000, 1000) as i32,
            (fdy.saturating_mul(1000) / flen).clamp(-1000, 1000) as i32,
            fallback_facing,
        )
    }
}

/// Offsets `origin` by `distance` world units along `(dir_x_milli, dir_y_milli) / 1000`.
pub fn offset_by_milli(origin: Vec2, dir_x_milli: i32, dir_y_milli: i32, distance: i32) -> Vec2 {
    offset_by_distance(origin, dir_x_milli, dir_y_milli, rules::units(distance))
}

fn offset_by_distance(origin: Vec2, dir_x_milli: i32, dir_y_milli: i32, distance: Fixed) -> Vec2 {
    let dist_raw = i64::from(distance.raw);
    let x = (i64::from(origin.x.raw) + dist_raw.saturating_mul(i64::from(dir_x_milli)) / 1000)
        .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
    let y = (i64::from(origin.y.raw) + dist_raw.saturating_mul(i64::from(dir_y_milli)) / 1000)
        .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
    Vec2 {
        x: Fixed { raw: x },
        y: Fixed { raw: y },
    }
}

/// Effective centre speed of a linear wave so its leading edge crosses `distance` at `raw_speed`:
/// `raw_speed * distance / (distance - start_radius)`.
pub fn linear_wave_speed(raw_speed: i32, distance: i32, start_radius: i32) -> i32 {
    if start_radius > 0 && distance > start_radius {
        (i64::from(raw_speed) * i64::from(distance) / i64::from(distance - start_radius))
            .clamp(1, i64::from(Fixed::MAX.to_int())) as i32
    } else {
        raw_speed
    }
}

impl World {
    pub fn spawn_ground_wave(&mut self, facing: Angle, side: Team, mut wave: GroundWave) -> Entity {
        if matches!(wave.payload, WavePayload::Gust(_)) {
            let gusts = self.ground_wave.iter().filter_map(|(entity, current)| {
                matches!(current.payload, WavePayload::Gust(_))
                    .then_some((current.launch_at, entity))
            });
            let (count, oldest) = gusts.fold((0, None), |(count, oldest), flight| {
                (
                    count + 1,
                    Some(oldest.map_or(flight, |held| flight.min(held))),
                )
            });
            if count >= crate::game::MAX_DROW_GUSTS
                && let Some((_, oldest)) = oldest
            {
                self.discard(oldest);
            }
        }
        if self.ground_wave.iter().count() >= MAX_GROUND_WAVES {
            let (evicted, owner, on_arrive) = self
                .ground_wave
                .iter()
                .min_by_key(|(entity, held)| (held.launch_at, entity.index().0))
                .map(|(entity, held)| (entity, held.owner, held.on_arrive))
                .expect("the pool reached capacity");
            if matches!(on_arrive, Some(WaveArrival::DeathSeeker { .. }))
                && let Some(at) = self.pos(evicted)
            {
                self.release_death_seeker(owner, at);
            }
            self.discard(evicted);
        }
        wave.launch_at = wave.launch_at.max(self.tick);
        let entity = self.spawn_placed(wave.origin, facing, side);
        self.ground_wave.insert(entity, wave);
        entity
    }

    pub fn spawn_ground_missile(
        &mut self,
        owner: Entity,
        frame: (Vec2, Vec2, Team),
        ability: AbilityId,
        speed: i32,
        launch_at: u32,
        on_arrive: WaveArrival,
    ) {
        let (origin, aim, side) = frame;
        let mut wave = GroundWave::new(
            owner,
            origin,
            (0, 0),
            0,
            speed,
            WaveShape::TravelOnly,
            WavePayload::Travel(ability),
        );
        wave.destination = Some(aim);
        wave.on_arrive = Some(on_arrive);
        wave.launch_at = launch_at;
        self.spawn_ground_wave(facing_towards(origin, aim), side, wave);
    }

    pub fn spawn_spell_wave(
        &mut self,
        owner: Entity,
        frame: (Vec2, Vec2, Team),
        travel: (i32, i32),
        radii: (i32, i32),
        spell: WaveSpell,
        pierces_immunity: bool,
    ) -> Entity {
        let (origin, aim, side) = frame;
        let fallback = self.facing_of(owner);
        let (dx, dy, facing) = unit_dir_milli(origin, aim, fallback);
        let (distance, raw_speed) = travel;
        let (start_radius, end_radius) = radii;
        // Expanding-cone linear projectiles travel so the leading start edge crosses `distance`
        // at the configured KV speed, giving centre speed `speed * distance / (distance - start_radius)`.
        let speed = if start_radius != end_radius {
            linear_wave_speed(raw_speed, distance, start_radius)
        } else {
            raw_speed
        };
        let mut wave = GroundWave::new(
            owner,
            origin,
            (dx, dy),
            distance,
            speed,
            WaveShape::ExpandingCone {
                start_radius,
                end_radius,
            },
            WavePayload::Spell(spell),
        );
        wave.pierces_immunity = pierces_immunity;
        self.spawn_ground_wave(facing, side, wave)
    }

    pub fn new_wave_hit_set(&mut self) -> u32 {
        self.prune_wave_hit_sets();
        let group = (0..=MAX_GROUND_WAVES as u32)
            .find(|id| !self.wave_hit_sets.0.iter().any(|(group, _)| id == group))
            .expect("one group per active wave at most");
        self.wave_hit_sets.0.push((group, Default::default()));
        group
    }

    fn prune_wave_hit_sets(&mut self) {
        self.wave_hit_sets.0.retain(|(group, _)| {
            self.ground_wave
                .iter()
                .any(|(_, wave)| wave.dedup_group == Some(*group))
        });
    }

    pub fn discard_ground_flights(&mut self, owner: Entity, ability: AbilityId) {
        let flights: Vec<_> = self
            .ground_wave
            .iter()
            .filter_map(|(entity, wave)| {
                (wave.owner == owner && wave.payload.ability() == ability).then_some(entity)
            })
            .collect();
        for entity in flights {
            self.discard(entity);
        }
    }

    #[inline(never)]
    pub fn teardown_ground_waves(&mut self, owner: Entity) {
        let waves = self.snapshot_component(|world| &world.ground_wave);
        for &entity in &waves {
            if self
                .ground_wave
                .get(entity)
                .is_some_and(|wave| wave.owner == owner)
            {
                self.discard(entity);
            }
        }
        self.recycle_entity_snapshot(waves);
    }

    pub fn tick_ground_waves(&mut self) {
        let mut entities = self.snapshot_component(|world| &world.ground_wave);
        if self.backwards {
            entities.reverse();
        }
        for &entity in &entities {
            let Some(mut wave) = self.ground_wave.remove(entity) else {
                continue;
            };
            if self.tick < wave.launch_at || self.advance_ground_wave(entity, &mut wave) {
                self.ground_wave.insert(entity, wave);
            } else {
                self.discard(entity);
            }
        }
        self.recycle_entity_snapshot(entities);
        self.prune_wave_hit_sets();
    }

    fn advance_ground_wave(&mut self, entity: Entity, wave: &mut GroundWave) -> bool {
        if matches!(wave.payload, WavePayload::Hookshot { .. })
            && (!self.alive(wave.owner) || self.is_out_of_world(wave.owner))
        {
            return false;
        }
        let side = self.team.get(entity).copied().unwrap_or(Team::Neutral);
        let step = per_tick(rules::units(wave.speed)).max(Fixed::EPSILON);
        let remaining = (rules::units(wave.max_distance) - wave.traveled).max(Fixed::ZERO);
        let Some(transform) = self.transform.get_mut(entity) else {
            return false;
        };
        let previous = transform.pos;
        wave.traveled += step.min(remaining);
        let stepped = if let Some(aim) = wave.destination {
            move_towards(previous, aim, step)
        } else if let WavePayload::Orb(orb) = wave.payload {
            let next = point_ahead(previous, transform.facing, step.min(remaining));
            transform.facing = turn_towards(transform.facing, orb.end_heading, orb.turn_rate);
            next
        } else {
            offset_by_distance(
                wave.origin,
                wave.dir_x_milli,
                wave.dir_y_milli,
                wave.traveled,
            )
        };
        transform.step_to(dotaoss_core::clamp_to_map(stepped));
        let at = transform.pos;
        let arrived = wave.destination.map_or(remaining <= step, |aim| at == aim);
        if matches!(wave.on_arrive, Some(WaveArrival::DeathSeeker { .. }))
            && self.is_death_seeker_hidden(wave.owner)
        {
            let facing = facing_towards(previous, at);
            if let Some(body) = self.transform.get_mut(wave.owner) {
                body.step_to(at);
                body.facing = facing;
            }
        }
        if wave.payload.ability() == AbilityId::WAVE_OF_TERROR {
            self.on_wave_of_terror_step(wave.owner, side, at);
        }
        if let WavePayload::Orb(orb) = &mut wave.payload
            && (arrived || beats(self.tick, period_of(3_u32)))
        {
            self.add_fow_viewer(side, at, wave.vision_radius, orb.vision_ticks);
        }
        if !matches!(wave.shape, WaveShape::TravelOnly)
            && self.collide_ground_wave(wave, side, previous, at)
        {
            return false;
        }
        if let WavePayload::Orb(orb) = &mut wave.payload
            && self.tick >= orb.next_pulse
        {
            orb.next_pulse = self.tick + orb.pulse_interval;
        }
        if arrived {
            match wave.on_arrive {
                Some(WaveArrival::Rocket(rocket)) => {
                    self.impact_rocket(wave.owner, side, at, rocket)
                }
                Some(WaveArrival::DeathSeeker {
                    target,
                    level,
                    reflected,
                }) => {
                    self.death_seeker_impact(entity, wave.owner, target, at, level, reflected);
                }
                Some(WaveArrival::GrapplingClawTree { tree, level }) => {
                    let owner = wave.owner;
                    let inflictor = Inflictor::Ability(AbilityId::GRAPPLING_CLAW);
                    self.emit_point_projectile_landed(entity, inflictor, owner, at, side);
                    if let Some(tree) = tree.filter(|&tree| self.trees.spot(tree) == Some(at))
                        && let Some(from) = self.pos(owner)
                    {
                        let push = self.grappling_claw_tree_push(
                            owner,
                            usize::from(level),
                            (from, at, side),
                        );
                        if self.start_forced_motion(owner, push) {
                            self.fell_tree(tree, owner);
                        }
                    }
                }
                None => {}
            }
        } else if let Some(WaveArrival::Rocket(rocket)) = &mut wave.on_arrive {
            self.rocket_flight_vision(side, at, rocket);
        }
        !arrived
    }

    fn collide_ground_wave(
        &mut self,
        wave: &mut GroundWave,
        side: Team,
        prev: Vec2,
        at: Vec2,
    ) -> bool {
        let candidates = self.take_entity_snapshot();
        let mut first = None;
        for &unit in &candidates {
            if !self.wave_can_hit(wave, side, unit) {
                continue;
            }
            let Some(pos) = self.pos(unit) else {
                continue;
            };
            let hull = self.hull.get(unit).map_or(Fixed::ZERO, |hull| hull.bound);
            if !wave_hits(wave, at, prev, pos, hull) {
                continue;
            }
            // The initial impact sweeps over the path. A periodic pulse only
            // touches units physically near the orb at that beat.
            if let WavePayload::Orb(orb) = wave.payload
                && self.tick >= orb.next_pulse
                && orb.pulse_damage_pct > 0
                && wave_hits(wave, at, at, pos, hull)
            {
                self.push_spell_damage(
                    Some(wave.owner),
                    AbilityId::ILLUSORY_ORB,
                    unit,
                    dotaoss_core::Damage::whole(orb.damage).percent(orb.pulse_damage_pct),
                    DamageKind::Magical,
                );
            }
            if wave.stop_on_first_hit {
                // An arrow of a volley flies past whomever another one of it struck.
                if self.struck_by_volley(wave, unit) {
                    continue;
                }
                let key = (pos.distance_squared(prev), unit.index().0);
                if first.is_none_or(|(best, _)| key < best) {
                    first = Some((key, unit));
                }
            } else {
                self.contact_ground_wave(unit, wave);
            }
        }
        self.recycle_entity_snapshot(candidates);
        if let Some((_, unit)) = first {
            self.contact_ground_wave(unit, wave);
        }
        first.is_some()
    }

    /// Whether another wave of the volley `wave` belongs to has struck `unit`.
    fn struck_by_volley(&self, wave: &GroundWave, unit: Entity) -> bool {
        wave.dedup_group.is_some_and(|volley| {
            self.wave_hit_sets
                .0
                .iter()
                .any(|(group, struck)| *group == volley && struck.contains(unit))
        })
    }

    fn wave_can_hit(&self, wave: &GroundWave, side: Team, unit: Entity) -> bool {
        match wave.payload {
            WavePayload::Spell(spell) => {
                let piercing_damage =
                    wave.pierces_immunity || spell.damage_kind == DamageKind::Magical;
                self.valid_area_enemy(side, unit, piercing_damage)
                    || (spell.ability == AbilityId::SHADOW_POISON
                        && self.alive(unit)
                        && self
                            .team
                            .get(unit)
                            .is_some_and(|&side_of_unit| side_of_unit != side)
                        && self.stats.get(unit).is_some_and(|stats| stats.disrupted))
            }
            WavePayload::Orb(_) | WavePayload::Gust(_) => self.valid_area_enemy(side, unit, true),
            WavePayload::Hookshot { .. } => self.hookshot_latchable(wave.owner, unit),
            _ => {
                self.alive(unit)
                    && self
                        .team
                        .get(unit)
                        .is_some_and(|&side_of_unit| side_of_unit != side)
                    && self
                        .kind
                        .get(unit)
                        .is_some_and(|&kind| kind_def(kind).struck_by_area_spells)
                    && !self.is_spell_blocked(unit, wave.pierces_immunity)
            }
        }
    }

    fn contact_ground_wave(&mut self, unit: Entity, wave: &mut GroundWave) {
        if wave.struck.len() >= MAX_WAVE_STRUCK || wave.struck.contains(&unit) {
            return;
        }
        wave.struck.push(unit);
        if let Some(group) = wave.dedup_group {
            let seen = &mut self
                .wave_hit_sets
                .0
                .iter_mut()
                .find(|(id, _)| *id == group)
                .expect("an active volley owns its hit set")
                .1;
            if !seen.insert(unit) {
                return;
            }
        }
        match wave.payload {
            WavePayload::EarthSpike { damage, stun_ticks } => {
                self.apply_earth_spike_hit(unit, wave.owner, damage, stun_ticks);
            }
            WavePayload::SonicWave { .. } => self.apply_sonic_wave_hit(unit, wave),
            WavePayload::SluggerBody { damage } => {
                self.apply_slugger_body_hit(unit, wave.owner, damage);
            }
            WavePayload::GushWave { .. } => self.apply_gush_wave_hit(unit, wave),
            WavePayload::Ravage { .. } => self.apply_ravage_hit(unit, wave),
            WavePayload::CryptSwarm { .. } => self.apply_crypt_swarm_hit(unit, wave),
            WavePayload::Spell(spell) => self.hit_with_spell_wave(unit, wave, spell),
            WavePayload::Orb(orb) => {
                self.magic_hit(wave.owner, AbilityId::ILLUSORY_ORB, unit, orb.damage);
            }
            WavePayload::Travel(_) => {}
            WavePayload::Gust(gust) => self.hit_with_gust(unit, wave, gust),
            WavePayload::Hookshot { .. } => self.latch_hookshot(wave, unit),
        }
    }

    fn hit_with_spell_wave(&mut self, unit: Entity, wave: &GroundWave, spell: WaveSpell) {
        if spell.knockup_ticks > 0
            && let Some((modifier, duration)) = spell.modifier
        {
            let land_at = self.tick.saturating_add(u32::from(spell.knockup_ticks));
            let spike_mod = ModifierKind::SpikeStun {
                effect: modifier.kind.effect_id(),
                damage: spell.damage,
                land_at,
            };
            self.apply_ability_mod(
                unit,
                spike_mod,
                Some(wave.owner),
                spell.ability,
                (duration > 0).then_some(duration),
            );
            self.ensure_stats(unit);
            return;
        }
        if spell.damage > 0 || spell.damage_fraction != 0 {
            let amount = dotaoss_core::Damage::from_parts(spell.damage, spell.damage_fraction);
            let mut hit = Hit::spell_damage(
                Some(wave.owner),
                dotaoss_core::Credit::Ability(spell.ability),
                unit,
                amount,
                spell.damage_kind,
            )
            .with_pierces_immunity(wave.pierces_immunity);
            if spell.ability == AbilityId::SHADOW_POISON {
                hit = hit.with_flags(DamageFlags::HITS_DISRUPTED);
            }
            self.hits.push_back(hit);
        }
        if spell.ability == AbilityId::WAVE_OF_TERROR {
            self.on_wave_of_terror_hit_hero(wave.owner, unit);
        }
        if let Some((mut modifier, duration)) = spell.modifier {
            if let ModifierKind::Periodic { ref mut since, .. } = modifier.kind {
                *since = self.tick;
            }
            self.apply_ability_mod(
                unit,
                modifier,
                Some(wave.owner),
                spell.ability,
                (duration > 0).then_some(duration),
            );
            self.ensure_stats(unit);
        }
        match spell.ability {
            AbilityId::SHADOW_POISON => {
                self.apply_shadow_poison_stack(wave.owner, unit, usize::from(spell.level))
            }
            AbilityId::MULTISHOT if spell.level > 0 => self.apply_frost_arrows_debuffs(
                wave.owner,
                unit,
                usize::from(spell.level - 1),
                spell.scepter,
            ),
            _ => {}
        }
    }
}

fn wave_hits(wave: &GroundWave, cur_pos: Vec2, prev_pos: Vec2, vpos: Vec2, hull: Fixed) -> bool {
    match wave.shape {
        WaveShape::Line { .. } | WaveShape::AngularCone { .. } => {
            let (fwd, perp) = project_onto_wave(wave, vpos);
            let (half_width, tangent) = match wave.shape {
                WaveShape::Line { half_width } => (half_width, 0),
                WaveShape::AngularCone {
                    half_width,
                    tan_milli,
                } => (half_width, tan_milli),
                _ => unreachable!(),
            };
            let allowed =
                i64::from(half_width + hull.to_int()) + fwd.max(0) * i64::from(tangent) / 1000;
            fwd >= -i64::from(hull.to_int())
                && fwd <= i64::from(wave.traveled.to_int() + hull.to_int())
                && perp <= allowed
        }
        WaveShape::ExpandingCone {
            start_radius,
            end_radius,
        } => {
            let radius = start_radius
                + (i64::from(end_radius - start_radius) * i64::from(wave.traveled.raw)
                    / i64::from(rules::units(wave.max_distance).raw.max(1)))
                    as i32;
            segment_distance_squared(vpos, prev_pos, cur_pos)
                <= (rules::units(radius) + hull).squared_raw()
        }
        WaveShape::ExpandingRing => vpos.within(wave.origin, wave.traveled),
        WaveShape::TravelOnly => false,
        WaveShape::Swept { radius } => {
            segment_distance_squared(vpos, prev_pos, cur_pos) <= (radius + hull).squared_raw()
        }
    }
}

fn project_onto_wave(wave: &GroundWave, vpos: Vec2) -> (i64, i64) {
    let dx = i64::from(vpos.x.raw) - i64::from(wave.origin.x.raw);
    let dy = i64::from(vpos.y.raw) - i64::from(wave.origin.y.raw);
    let x = i64::from(wave.dir_x_milli);
    let y = i64::from(wave.dir_y_milli);
    let denominator = 1000 * i64::from(Fixed::ONE.raw);
    (
        (dx * x + dy * y) / denominator,
        (dx * y - dy * x).abs() / denominator,
    )
}
