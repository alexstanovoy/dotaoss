use dotaoss_core::{ModifierKind, rules};
use dotaoss_proto::{
    AbilityId, DamageKind, EffectId, Fixed, Inflictor, SlotId, Target, Team, UnitKind,
};
use dotaoss_sim::engine::Entity;
use dotaoss_sim::game::systems::cadence::{beats, period_of};
use dotaoss_sim::game::systems::ground_wave::unit_dir_milli;
use dotaoss_sim::game::systems::lion::EARTH_SPIKE_CONE_TAN_MILLI;
use dotaoss_sim::game::{
    AreaQuery, CastCx, CastResult, GroundWave, ManaDrainChannel, Pierce, WENT_OFF, WavePayload,
    WaveShape, World,
};

#[dotaoss_derive::kit(LionKit)]
impl World {
    /// Casts Earth Spike towards a point or unit target.
    pub fn cast_earth_spike(&mut self, cast: CastCx) -> CastResult {
        let (caster, level, target) = (cast.caster, cast.level, cast.target);
        if level > rules::EARTH_SPIKE_DAMAGE.len() || !self.alive(caster) {
            return None;
        }
        let (Some(from), Some(side)) = (self.pos(caster), self.team.get(caster).copied()) else {
            return None;
        };
        let spot = match target {
            Target::Pos(p) => p,
            Target::Unit(_) => {
                let Some((on, false)) = self.resolve_ability_unit_target(
                    caster,
                    AbilityId::EARTH_SPIKE,
                    target,
                    None,
                    true,
                ) else {
                    return None;
                };
                self.pos(on)?
            }
            Target::None | Target::Vector { .. } | Target::VectorUnit { .. } => return None,
        };
        let lvl = u8::try_from(level + 1).unwrap_or(4);
        let range = self.ability_cast_range(caster, AbilityId::EARTH_SPIKE, lvl, false);
        let max_distance = dotaoss_core::earth_spike_travel_distance(self.reach_of(caster, range));
        let fallback = self.facing_of(caster);
        let (dir_x_milli, dir_y_milli, facing) = unit_dir_milli(from, spot, fallback);
        let half_width =
            self.ability_reach_units(caster, AbilityId::EARTH_SPIKE, rules::EARTH_SPIKE_WIDTH);
        let cone = self
            .talented(caster, rules::EARTH_SPIKE_CONE_VALUE, level)
            .trunc()
            > 0;
        let shape = if cone {
            WaveShape::AngularCone {
                half_width,
                tan_milli: EARTH_SPIKE_CONE_TAN_MILLI,
            }
        } else {
            WaveShape::Line { half_width }
        };
        let wave = GroundWave::new(
            caster,
            from,
            (dir_x_milli, dir_y_milli),
            max_distance,
            rules::EARTH_SPIKE_SPEED,
            shape,
            WavePayload::EarthSpike {
                damage: dotaoss_core::ability_rank_value(&rules::EARTH_SPIKE_DAMAGE, level),
                stun_ticks: dotaoss_core::ability_rank_value(&rules::EARTH_SPIKE_STUN_TICKS, level),
            },
        );
        self.spawn_ground_wave(facing, side, wave);
        WENT_OFF
    }

    /// Applies Earth Spike stun immediately; damage fires when the 0.5s knock-up lands.
    pub fn apply_earth_spike_hit(
        &mut self,
        victim: Entity,
        owner: Entity,
        damage: i32,
        stun_ticks: u32,
    ) {
        let land_at = self.tick.saturating_add(rules::EARTH_SPIKE_AIR_TIME_TICKS);
        let kind = ModifierKind::EarthSpikeStun { damage, land_at };
        self.lay_stat_mod(victim, kind, owner, AbilityId::EARTH_SPIKE, stun_ticks);
    }

    /// Deals Earth Spike's landing damage after the 0.5s air time completes.
    pub fn land_earth_spike_damage(
        &mut self,
        victim: Entity,
        source: Option<Entity>,
        damage: i32,
        land_at: u32,
    ) {
        let mut landed = false;
        if let Some(on_it) = self.modifiers.get_mut(victim) {
            for held in on_it.iter_mut() {
                if let ModifierKind::EarthSpikeStun {
                    damage: ref mut p,
                    land_at: l,
                    ..
                } = held.kind
                    && held.source == source
                    && l == land_at
                {
                    *p = 0;
                    landed = true;
                    break;
                }
            }
        }
        if landed {
            self.modifiers.mark_changed(victim);
            self.ensure_stats(victim);
            if self.alive(victim)
                && let Some(at) = self.pos(victim)
            {
                self.land_forced_move(victim, at);
            }
        }
        if !self.is_spell_blocked(victim, false) {
            let ab = AbilityId::EARTH_SPIKE;
            self.push_spell_hit(source, ab, victim, damage, DamageKind::Magical);
        }
    }

    /// Casts Hex (`lion_voodoo`), instantly transforming the target (and AoE enemies with L25 talent).
    pub fn cast_hex(&mut self, cast: CastCx) -> CastResult {
        let (caster, level, target) = (cast.caster, cast.level, cast.target);
        if level > rules::HEX_DURATION_TICKS.len() || !self.alive(caster) {
            return None;
        }
        let range = Some(dotaoss_core::ability_rank_value(&rules::HEX_RANGE, level));
        let aoe = self
            .talented(caster, rules::HEX_RADIUS_VALUE, level)
            .trunc();
        let (side, center, primary) = match target {
            Target::Pos(_) if aoe > 0 => {
                let (_, to, side) =
                    self.validate_point_cast(caster, AbilityId::HEX, target, range)?;
                (side, to, None)
            }
            _ => {
                let Some((on, false)) =
                    self.resolve_ability_unit_target(caster, AbilityId::HEX, target, range, false)
                else {
                    return None;
                };
                let (Some(side), Some(center)) = (self.team.get(caster).copied(), self.pos(on))
                else {
                    return None;
                };
                (side, center, Some(on))
            }
        };
        let mut victims = if aoe > 0 {
            self.area_targets(AreaQuery::enemies(
                side,
                center,
                self.ability_reach(caster, AbilityId::HEX, aoe),
                Pierce::NoBkb,
            ))
        } else {
            self.area_targets_from([primary?])
        };
        if let Some(on) = primary
            && !victims.contains(&on)
        {
            victims.push(on);
        }
        let dur = dotaoss_core::ability_rank_value(&rules::HEX_DURATION_TICKS, level);
        let with = Inflictor::Ability(AbilityId::HEX);
        for v in victims {
            self.apply_hex(
                caster,
                v,
                with,
                EffectId::LION_VOODOO,
                rules::HEX_MOVESPEED,
                dur,
            );
        }
        WENT_OFF
    }

    /// Starts channeling Mana Drain on an enemy or allied unit.
    pub fn cast_mana_drain(&mut self, cast: CastCx) -> CastResult {
        let (caster, level, target) = (cast.caster, cast.level, cast.target);
        if level > 4 || !self.alive(caster) {
            return None;
        }
        let range = Some(rules::MANA_DRAIN_RANGE);
        let (on, ally) =
            self.resolve_ability_unit_target(caster, AbilityId::MANA_DRAIN, target, range, false)?;
        if on == caster
            || (!ally && self.stats.get(on).is_some_and(|s| s.hides))
            || self.stats.get(on).is_none_or(|s| s.max_mana <= Fixed::ZERO)
        {
            return None;
        }
        let side = self.team.get(caster).copied()?;

        let instance = self.current_cast_instance();
        self.mana_drain_ends_instance(caster, instance);
        let t_int = |v| self.talented(caster, v, level).trunc();
        let mana_per_sec = t_int(rules::MANA_DRAIN_RATE_VALUE);
        let break_distance = self.reach_of(caster, t_int(rules::MANA_DRAIN_BREAK_VALUE));
        let slow_bp = self
            .talented(caster, rules::MANA_DRAIN_MOVESPEED_VALUE, level)
            .0
            / 10;
        let extra = t_int(rules::MANA_DRAIN_SHARD_TARGETS_VALUE).max(0) as usize;
        let shard_mr = t_int(rules::MANA_DRAIN_MAGIC_RESIST_VALUE);

        let mut targets = vec![on];
        if !ally && extra > 0 {
            // Dota 7.42a (build 7029): the Shard's further targets come from all of the cast range.
            let search = rules::units(self.reach_of(caster, rules::MANA_DRAIN_RANGE));
            let center = self.pos(caster)?;
            let mut extras: Vec<_> = self
                .area_targets(AreaQuery::enemies(side, center, search, Pierce::NoBkb).seen_by(side))
                .into_iter()
                .filter(|&e| {
                    e != on
                        && self.can_see_of(caster, e)
                        && self.stats.get(e).is_some_and(|s| !s.hides)
                })
                .map(|e| {
                    let has_mp = self.stats.get(e).is_some_and(|s| s.max_mana > Fixed::ZERO);
                    let hero = self.kind.get(e) == Some(&UnitKind::Hero);
                    let d2 = self.pos(e).map_or(i64::MAX, |p| {
                        let dx = i64::from(p.x.to_int()) - i64::from(center.x.to_int());
                        let dy = i64::from(p.y.to_int()) - i64::from(center.y.to_int());
                        dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy))
                    });
                    (!has_mp, !hero, d2, e)
                })
                .collect();
            extras.sort_by_key(|&k| k);
            targets.extend(extras.into_iter().take(extra).map(|(_, _, _, e)| e));
        }

        let ab = AbilityId::MANA_DRAIN;
        let drain_ticks = rules::MANA_DRAIN_DURATION_TICKS;
        for &t in &targets {
            let move_bp = self.mana_drain_move_bp(t, slow_bp, ally);
            self.apply_modifier(
                dotaoss_sim::game::systems::modifiers::ApplyCtx::fixed(t),
                dotaoss_sim::game::Modifier::new(
                    ModifierKind::ManaDrain {
                        move_pct: move_bp,
                        ally,
                    },
                    Some(caster),
                    Some(Inflictor::Ability(ab)),
                    Some(drain_ticks),
                ),
            );
            self.ensure_stats(t);
        }
        if shard_mr > 0 {
            let imm = ModifierKind::ManaDrainImmunity {
                magic_resist_pct: shard_mr,
            };
            self.apply_ability_stat_mod(caster, imm, Some(caster), ab, Some(drain_ticks));
        }
        let channel = ManaDrainChannel {
            instance,
            targets,
            ally,
            level: level as u8,
            break_distance,
            mana_per_sec,
            slow_bp,
            ticks_elapsed: 0,
            max_ticks: drain_ticks,
        };
        let mut state = self.mana_drain.remove(caster).unwrap_or_default();
        state.channels.push(channel);
        self.mana_drain.insert(caster, state);
        WENT_OFF
    }

    fn mana_drain_move_bp(&self, target: Entity, slow_bp: i32, ally: bool) -> i32 {
        if ally {
            slow_bp * rules::MANA_DRAIN_ALLY_PCT / 100
        } else {
            let empty = self.mana.get(target).is_none_or(|m| m.mana <= Fixed::ZERO);
            slow_bp
                + if empty {
                    rules::MANA_DRAIN_EMPTY_SLOW_PCT * 100
                } else {
                    0
                }
        }
    }

    fn transfer_mana(&mut self, caster: Entity, from: Entity, to: Entity, amount: Fixed) {
        let taken = self.drain_mana(from, amount);
        self.restore_mana_from_ability(caster, to, AbilityId::MANA_DRAIN, taken);
    }

    /// Runs one tick of an active Mana Drain channel (`false` breaks the channel).
    pub fn mana_drain_holds(&mut self, caster: Entity, _target: Target) -> bool {
        let instance = self.current_cast_instance();
        let Some(mut channel) = self.take_mana_drain_channel(caster, instance) else {
            return false;
        };
        let Some(c_pos) = self.pos(caster) else {
            self.cleanup_mana_drain_targets(caster, &channel.targets, channel.ally);
            return false;
        };
        channel.ticks_elapsed = channel.ticks_elapsed.saturating_add(1);
        let reach = rules::units(channel.break_distance);
        let (kept, dropped): (Vec<_>, Vec<_>) = channel.targets.into_iter().partition(|&t| {
            self.alive(t)
                && self.pos(t).is_some_and(|p| c_pos.within(p, reach))
                && !self.stats.get(t).is_some_and(|s| {
                    s.invulnerable
                        || (!channel.ally && (s.spell_immune || (s.hides && s.true_sight_immune)))
                })
        });
        self.cleanup_mana_drain_targets(caster, &dropped, channel.ally);
        channel.targets = kept;
        if channel.targets.is_empty() || channel.ticks_elapsed > channel.max_ticks {
            self.put_mana_drain_channel(caster, channel);
            return false;
        }
        if beats(
            channel.ticks_elapsed,
            period_of(rules::MANA_DRAIN_TICK_TICKS),
        ) {
            let num = channel.mana_per_sec * rules::MANA_DRAIN_TICK_TICKS as i32;
            let tps = rules::TICKS_PER_SECOND as i32;
            let pulse = if channel.ally {
                Fixed::from_ratio(num * rules::MANA_DRAIN_ALLY_PCT, tps * 100)
            } else {
                Fixed::from_ratio(num, tps)
            };
            let ally = channel.ally;
            let slow_bp = channel.slow_bp;
            channel
                .targets
                .retain(|&t| self.pulse_mana_drain_target(caster, ally, slow_bp, pulse, t));
        }
        let alive = !channel.targets.is_empty();
        self.put_mana_drain_channel(caster, channel);
        alive
    }

    fn pulse_mana_drain_target(
        &mut self,
        caster: Entity,
        ally: bool,
        slow_bp: i32,
        pulse: Fixed,
        target: Entity,
    ) -> bool {
        if ally {
            self.transfer_mana(caster, caster, target, pulse);
            return true;
        }
        if self.destroy_illusion_on_spell(caster, target, Inflictor::Ability(AbilityId::MANA_DRAIN))
        {
            let k = ModifierKind::ManaDrain {
                move_pct: 0,
                ally: false,
            };
            self.take_modifier(target, k, Some(caster));
            return false;
        }
        self.transfer_mana(caster, target, caster, pulse);
        let move_bp = self.mana_drain_move_bp(target, slow_bp, false);
        let mut updated = false;
        if let Some(mods) = self.modifiers.get_mut_untracked(target) {
            for held in mods.iter_mut() {
                if held.source == Some(caster)
                    && let ModifierKind::ManaDrain {
                        ref mut move_pct,
                        ally: false,
                    } = held.kind
                {
                    if *move_pct != move_bp {
                        *move_pct = move_bp;
                        updated = true;
                    }
                    break;
                }
            }
        }
        if updated {
            self.modifiers.mark_changed(target);
            self.ensure_stats(target);
        }
        true
    }

    /// Cleans up the running Mana Drain instance's tethers, removing Shard immunity once no
    /// Mana Drain channel remains on `caster`.
    pub fn mana_drain_ends(&mut self, caster: Entity, _target: Target) {
        self.mana_drain_ends_instance(caster, self.current_cast_instance());
    }

    fn mana_drain_ends_instance(&mut self, caster: Entity, instance: u32) {
        if let Some(channel) = self.take_mana_drain_channel(caster, instance) {
            self.cleanup_mana_drain_targets(caster, &channel.targets, channel.ally);
        }
        if self
            .mana_drain
            .get(caster)
            .is_none_or(|state| state.channels.is_empty())
        {
            let imm = ModifierKind::ManaDrainImmunity {
                magic_resist_pct: 0,
            };
            self.take_modifier(caster, imm, Some(caster));
            self.ensure_stats(caster);
        }
    }

    fn take_mana_drain_channel(
        &mut self,
        caster: Entity,
        instance: u32,
    ) -> Option<ManaDrainChannel> {
        let mut state = self.mana_drain.remove(caster)?;
        let pos = state.channels.iter().position(|ch| ch.instance == instance);
        let channel = pos.map(|idx| state.channels.remove(idx));
        if !state.channels.is_empty() {
            self.mana_drain.insert(caster, state);
        }
        channel
    }

    fn put_mana_drain_channel(&mut self, caster: Entity, channel: ManaDrainChannel) {
        let mut state = self.mana_drain.remove(caster).unwrap_or_default();
        state.channels.push(channel);
        self.mana_drain.insert(caster, state);
    }

    fn cleanup_mana_drain_targets(&mut self, caster: Entity, targets: &[Entity], ally: bool) {
        for &t in targets {
            let still_drained = self.mana_drain.get(caster).is_some_and(|state| {
                state
                    .channels
                    .iter()
                    .any(|ch| ch.ally == ally && ch.targets.contains(&t))
            });
            if still_drained {
                continue;
            }
            self.take_modifier(
                t,
                ModifierKind::ManaDrain { move_pct: 0, ally },
                Some(caster),
            );
            if self.alive(t) {
                self.ensure_stats(t);
            }
        }
    }

    /// Applies Finger of Death's 3.0s kill-stack grace debuff to a real enemy hero.
    pub fn apply_finger_grace(&mut self, source: Entity, victim: Entity, grace_ticks: u32) {
        // A lethal Finger Punch leaves its mark before the victim is buried.
        if self.alive(victim) && self.is_spell_blocked(victim, false) {
            return;
        }
        let ab = AbilityId::FINGER_OF_DEATH;
        self.lay_mod(
            victim,
            ModifierKind::FingerOfDeathGrace,
            source,
            ab,
            grace_ticks,
        );
    }

    pub fn on_blocked_finger_of_death(&mut self, cast: CastCx) {
        let caster = cast.caster;
        let level = usize::from(
            self.carried_level(caster, AbilityId::FINGER_OF_DEATH)
                .saturating_sub(1),
        )
        .min(2);
        self.grant_finger_punch(caster, level);
        let t_val = |v| self.talented(caster, v, level);
        let splash_radius = t_val(rules::FINGER_SPLASH_RADIUS_VALUE).trunc();
        if splash_radius <= 0 || !self.alive(caster) {
            return;
        }
        let Some(primary) = self.unit_aimed_at(cast.target) else {
            return;
        };
        let (Some(center), Some(side)) = (self.pos(primary), self.team.get(caster).copied()) else {
            return;
        };
        let kills = self
            .modifiers
            .get(caster)
            .map_or(0, |m| m.count_of(ModifierKind::finger_kills));
        let damage = dotaoss_core::finger_of_death_damage(
            t_val(rules::FINGER_DAMAGE_VALUE).trunc(),
            kills,
            t_val(rules::FINGER_DAMAGE_PER_KILL_VALUE).trunc(),
        );
        let ab = AbilityId::FINGER_OF_DEATH;
        let reach = self.ability_reach(caster, ab, splash_radius);
        let delay = ModifierKind::FingerOfDeathDelay {
            damage,
            splash_radius: 0,
            grace_ticks: rules::FINGER_GRACE_TICKS,
        };
        for neighbor in self.area_targets(AreaQuery::enemies(side, center, reach, Pierce::NoBkb)) {
            if neighbor != primary {
                self.lay_mod(neighbor, delay, caster, ab, rules::FINGER_DELAY_TICKS);
            }
        }
    }

    /// Grants Finger Punch to Lion on a non-reflected Finger of Death cast when auto-cast is off
    /// (Dota 7.42a build 6997: granted to Lion even if blocked/reflected by Counterspell or
    /// Linken's, never granted to the reflecting hero).
    pub fn grant_finger_punch(&mut self, caster: Entity, level: usize) {
        let ab = AbilityId::FINGER_OF_DEATH;
        if level >= 3
            || !self.alive(caster)
            || self.running_reflected_cast()
            || self.ability_auto_cast(caster, ab)
        {
            return;
        }
        let t_val = |v| self.talented(caster, v, level);
        let ticks = t_val(rules::FINGER_PUNCH_DURATION_VALUE).secs().ticks();
        let cleave_pct = t_val(rules::FINGER_CLEAVE_PCT_VALUE).trunc().clamp(0, 100) as u8;
        let punch = ModifierKind::FingerPunch {
            level: level as u8,
            cleave_pct,
        };
        self.lay_stat_mod(caster, punch, caster, ab, ticks);
    }

    /// Casts Finger of Death: places 0.25s delay marker and grants built-in melee fist unless alt-cast ON.
    pub fn cast_finger_of_death(&mut self, cast: CastCx) -> CastResult {
        let (caster, level, target) = (cast.caster, cast.level.min(2), cast.target);
        if level >= 3 || !self.alive(caster) {
            return None;
        }
        let ab = AbilityId::FINGER_OF_DEATH;
        let Some((on, false)) =
            self.resolve_ability_unit_target(caster, ab, target, Some(rules::FINGER_RANGE), false)
        else {
            return None;
        };
        let kills = self
            .modifiers
            .get(caster)
            .map_or(0, |m| m.count_of(ModifierKind::finger_kills));
        let t_val = |v| self.talented(caster, v, level);
        let damage = dotaoss_core::finger_of_death_damage(
            t_val(rules::FINGER_DAMAGE_VALUE).trunc(),
            kills,
            t_val(rules::FINGER_DAMAGE_PER_KILL_VALUE).trunc(),
        );
        let delay = ModifierKind::FingerOfDeathDelay {
            damage,
            splash_radius: t_val(rules::FINGER_SPLASH_RADIUS_VALUE).trunc(),
            grace_ticks: rules::FINGER_GRACE_TICKS,
        };
        self.lay_mod(on, delay, caster, ab, rules::FINGER_DELAY_TICKS);
        self.grant_finger_punch(caster, level);
        WENT_OFF
    }

    /// Resolves Finger of Death after its 0.25s delay expires.
    pub fn resolve_finger_of_death(
        &mut self,
        primary: Entity,
        source: Option<Entity>,
        damage: i32,
        splash_radius: i32,
        grace_ticks: u32,
    ) {
        let Some(center) = self.alive(primary).then(|| self.pos(primary)).flatten() else {
            return;
        };
        let side = source
            .and_then(|s| self.team.get(s).copied())
            .or_else(|| self.team.get(primary).map(|t| t.enemy()))
            .unwrap_or(Team::Neutral);
        let dodged = self
            .stats
            .get(primary)
            .is_some_and(|s| s.invulnerable || s.out_of_world || (s.hides && s.true_sight_immune));
        let mut struck = self.area_scratch.take();
        if !dodged {
            struck.push(primary);
        }
        if splash_radius > 0 {
            let r = source.map_or(rules::units(splash_radius), |s| {
                self.ability_reach(s, AbilityId::FINGER_OF_DEATH, splash_radius)
            });
            for e in self.area_targets(AreaQuery::enemies(side, center, r, Pierce::NoBkb)) {
                if e != primary {
                    struck.push(e);
                }
            }
        }
        let ab = AbilityId::FINGER_OF_DEATH;
        for victim in struck {
            if self.is_real_hero(victim)
                && let Some(src) = source
            {
                self.apply_finger_grace(src, victim, grace_ticks);
            }
            self.push_spell_hit(source, ab, victim, damage, DamageKind::Magical);
        }
    }

    /// Updates Lion's Finger of Death kill stacks and To Hell and Back innate on hero death.
    #[inline(never)]
    pub fn on_hero_death_lion(
        &mut self,
        fall: &dotaoss_sim::game::FallenBody,
        credited_hero: Option<Entity>,
        assists_mask: u16,
    ) {
        let fallen = fall.body;
        if !self.is_primary_hero(fall.root) && !self.is_spirit_bear(fallen) {
            return;
        }
        let Some(fallen_side) = self.team.get(fallen).copied() else {
            return;
        };
        let fallen_slot = self.seat_of(fall.root).map(|idx| self.seats[idx].slot);
        let is_foe =
            |e| self.entities.contains(e) && self.team.get(e).is_some_and(|&t| t != fallen_side);
        let mut earners: Vec<Entity> = self
            .modifiers
            .get(fallen)
            .into_iter()
            .flat_map(|m| m.active())
            .filter_map(|h| (h.kind == ModifierKind::FingerOfDeathGrace).then_some(h.source?))
            .filter(|&src| is_foe(src))
            .collect();
        earners.sort_unstable();
        earners.dedup();
        for earner in earners {
            let prev = self
                .modifiers
                .get(earner)
                .map_or(0, |m| m.count_of(ModifierKind::finger_kills));
            let kind = ModifierKind::finger_kills(prev.saturating_add(1));
            self.apply_ability_mod(earner, kind, Some(earner), AbilityId::FINGER_OF_DEATH, None);
            if self.alive(earner) {
                self.ensure_stats(earner);
            }
        }

        self.feed_to_hell_and_back(fallen_side, fallen_slot, credited_hero, assists_mask);
    }

    /// To Hell and Back: a Lion who killed or helped kill the fallen hero is buffed until it
    /// respawns.
    fn feed_to_hell_and_back(
        &mut self,
        fallen_side: Team,
        fallen_slot: Option<SlotId>,
        credited_hero: Option<Entity>,
        assists_mask: u16,
    ) {
        let lions: Vec<(Entity, SlotId)> = self
            .seats
            .iter()
            .filter_map(|s| {
                let u = s.unit.filter(|&u| {
                    self.has_ability_or_innate(u, AbilityId::TO_HELL_AND_BACK)
                        && s.team != fallen_side
                        && self.alive(u)
                })?;
                Some((u, s.slot))
            })
            .collect();
        for (lion, slot) in lions {
            let assisted =
                slot.index() < 16 && (assists_mask & (1u16 << u32::from(slot.index()))) != 0;
            if credited_hero != Some(lion) && !assisted {
                continue;
            }
            let respawn = dotaoss_sim::game::StatBuff {
                effect: EffectId::LION_TO_HELL_AND_BACK_RESPAWN_BUFF,
                buff: dotaoss_core::Buff::EMPTY,
                undispellable: false,
            };
            self.take_modifier(lion, respawn.kind(), Some(lion));
            if self.passive_active(lion, AbilityId::TO_HELL_AND_BACK)
                && let Some(vslot) = fallen_slot
            {
                let mut victims = self.to_hell_victims.remove(lion).unwrap_or_default();
                if !victims.dead_seats.contains(&vslot) {
                    victims.dead_seats.push(vslot);
                }
                self.to_hell_victims.insert(lion, victims);
                let buff = dotaoss_sim::game::StatBuff {
                    effect: EffectId::LION_TO_HELL_AND_BACK_BUFF,
                    buff: dotaoss_core::Buff::flat(&[(
                        dotaoss_core::Stat::DebuffAmpPct,
                        rules::TO_HELL_DEBUFF_AMP_PCT,
                    )]),
                    undispellable: false,
                };
                self.apply_ability_mod(lion, buff, Some(lion), AbilityId::TO_HELL_AND_BACK, None);
            }
            self.ensure_stats(lion);
        }
    }

    /// Updates Lion's To Hell and Back innate when any hero respawns or resurrects via Aegis.
    pub fn on_hero_respawn_lion(&mut self, respawned_index: usize) {
        let Some(seat) = self.seats.get(respawned_index) else {
            return;
        };
        let (slot, unit) = (seat.slot, seat.unit);
        let is_lion =
            unit.is_some_and(|u| self.has_ability_or_innate(u, AbilityId::TO_HELL_AND_BACK));
        let tracked: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&e| self.to_hell_victims.contains(e))
            .collect();
        for lion in tracked {
            let Some(mut victims) = self.to_hell_victims.remove(lion) else {
                continue;
            };
            victims.dead_seats.retain(|&s| s != slot);
            if victims.dead_seats.is_empty() {
                let k = dotaoss_sim::game::StatBuff {
                    effect: EffectId::LION_TO_HELL_AND_BACK_BUFF,
                    buff: dotaoss_core::Buff::EMPTY,
                    undispellable: false,
                };
                self.take_modifier(lion, k.kind(), Some(lion));
                if self.alive(lion) {
                    self.ensure_stats(lion);
                }
            } else {
                self.to_hell_victims.insert(lion, victims);
            }
        }
        if is_lion
            && let Some(lion) = unit
            && self.alive(lion)
        {
            let buff = dotaoss_sim::game::StatBuff {
                effect: EffectId::LION_TO_HELL_AND_BACK_RESPAWN_BUFF,
                buff: dotaoss_core::Buff::flat(&[(
                    dotaoss_core::Stat::SpellAmpPct,
                    rules::TO_HELL_SPELL_AMP_PCT,
                )]),
                undispellable: false,
            };
            let ab = AbilityId::TO_HELL_AND_BACK;
            self.lay_stat_mod(lion, buff, lion, ab, rules::TO_HELL_RESPAWN_TICKS);
        }
    }
}
