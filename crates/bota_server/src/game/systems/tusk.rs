//! Tusk (`npc_dota_hero_tusk`) abilities: Ice Shards, Snowball (+ Launch Snowball), Tag Team,
//! Drinking Buddies (Shard), Walrus Kick (Scepter), Walrus PUNCH!, and Bitter Chill (innate).

use bota_core::heroes::tusk::ICE_SHARDS_DATA;
use bota_core::{
    Dispel as CoreDispel, ModFlags, ModifierKind as Mk, StatDelta, clamp_to_map, facing_towards,
    isqrt64, move_towards, per_tick, point_ahead, rules, segment_distance_squared,
};
use bota_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target, UnitKind,
    Vec2,
};

use crate::engine::Entity;
use crate::game::{
    CooldownAdjust, Fissure, GroundZone, Hit, HitEffect, IceShardsFlight, InstantAttackSpec,
    MAX_ACTIVE_FISSURES, MAX_ICE_SHARDS, MAX_SNOWBALL_PASSENGERS, MAX_SNOWBALLS, MAX_TAG_TEAMS,
    Purpose, RemovalReason, SnowballFlight, TagTeamAura, World,
};
use bota_core::heroes::tusk::data::{
    TUSK_BITTER_CHILL_V as BITTER_CHILL_V, TUSK_DRINKING_BUDDIES_V as DRINKING_BUDDIES_V,
    TUSK_ICE_SHARDS_V as ICE_SHARDS_V, TUSK_SNOWBALL_V as SNOWBALL_V,
    TUSK_TAG_TEAM_V as TAG_TEAM_V, TUSK_WALRUS_KICK_V as WALRUS_KICK_V,
    TUSK_WALRUS_PUNCH_V as WALRUS_PUNCH_V,
};

/// Collision radius of each semicircular Ice Shards barrier segment.
const ICE_SHARD_WALL_RADIUS: i32 = 48;

/// Walrus PUNCH! slow percentage after landing (matches Dota 7.42).
const WALRUS_PUNCH_SLOW_PCT: i16 = 40;

impl World {
    /// Q — Ice Shards: launches a linear projectile that damages enemies along its path (Magical,
    /// hits BKB in 7.42) and forms an impassable semicircular ice barrier at the target point.
    /// With the L25 talent, also spawns a burning/slowing ground zone inside the shards.
    pub(crate) fn cast_ice_shards(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        let Some((from, raw_to, side)) =
            self.validate_point_cast(caster, Ab::ICE_SHARDS, target, Some(0))
        else {
            return false;
        };
        let cast_range = self.reach_of(caster, ICE_SHARDS_DATA.cast_range[0]);
        let max_dist = rules::units(cast_range);
        let fallback = self
            .transform
            .get(caster)
            .map_or(Angle::default(), |t| t.facing);
        let to = if raw_to == from {
            clamp_to_map(point_ahead(from, fallback, rules::units(400)))
        } else if !from.within(raw_to, max_dist) {
            clamp_to_map(move_towards(from, raw_to, max_dist))
        } else {
            raw_to
        };
        let dir = super::cast_helpers::unit_dir_or_facing(from, to, fallback);
        let speed = self.lv_int(caster, &ICE_SHARDS_V.shard_speed, level).max(1);
        let width = self.lv_int(caster, &ICE_SHARDS_V.shard_width, level);
        let damage = self.lv_int(caster, &ICE_SHARDS_V.shard_damage, level);
        let wall_duration = self
            .lv_ticks(caster, &ICE_SHARDS_V.shard_duration, level)
            .max(1);
        let shard_count = self
            .lv_int(caster, &ICE_SHARDS_V.shard_count, level)
            .clamp(3, 12) as u8;
        let shard_distance = self
            .lv_int(caster, &ICE_SHARDS_V.shard_distance, level)
            .max(50);
        let shard_angle_step = self
            .lv_int(caster, &ICE_SHARDS_V.shard_angle_step, level)
            .clamp(10, 90);
        let dps_damage = self.lv_int(caster, &ICE_SHARDS_V.aghs_shard_damage, level);
        let dps_slow_pct = self
            .lv_int(caster, &ICE_SHARDS_V.aghs_shard_move_slow, level)
            .clamp(0, 100) as i16;
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);

        if self.tusk.ice_shards.len() >= MAX_ICE_SHARDS {
            self.tusk.ice_shards.remove(0);
        }
        self.tusk.ice_shards.push(IceShardsFlight {
            owner: caster,
            team: side,
            pos: from,
            target_pos: to,
            dir,
            speed_per_tick: per_tick(rules::units(speed)),
            width,
            damage,
            damage_amp_bp: amp,
            wall_duration,
            shard_count,
            shard_distance,
            shard_angle_step,
            dps_damage,
            dps_slow_pct,
            hit: Vec::new(),
        });
        true
    }

    /// W — Snowball: turns caster invulnerable & hidden, gathers nearby allied heroes during
    /// windup (or until `LAUNCH_SNOWBALL` is cast), then rolls toward the target dealing Magical
    /// damage + Stun scaled by allied passengers.
    pub(crate) fn cast_snowball(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, Ab::SNOWBALL, target, None, false) else {
            return false;
        };
        if self.tusk.snowballs.iter().any(|s| s.owner == caster) {
            return false;
        }
        let windup = self
            .lv_ticks(caster, &SNOWBALL_V.snowball_windup, level)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let roll_dur = self
            .lv_ticks(caster, &SNOWBALL_V.snowball_duration, level)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let base_speed = self
            .lv_int(caster, &SNOWBALL_V.snowball_speed, level)
            .max(1);
        let speed_bonus = self.lv_int(caster, &SNOWBALL_V.snowball_speed_bonus, level);
        let base_damage = self.lv_int(caster, &SNOWBALL_V.snowball_damage, level);
        let damage_bonus = self.lv_int(caster, &SNOWBALL_V.snowball_damage_bonus, level);
        let base_stun_ticks = self
            .lv_ticks(caster, &SNOWBALL_V.stun_duration, level)
            .max(1);
        let stun_bonus_ticks = self.lv_ticks(caster, &SNOWBALL_V.stun_duration_bonus, level);
        let radius = self.lv_int(caster, &SNOWBALL_V.snowball_radius, level);
        let grow_rate = self.lv_int(caster, &SNOWBALL_V.snowball_grow_rate, level);
        let grab_radius = self.lv_int(caster, &SNOWBALL_V.snowball_grab_radius, level);
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);

        self.handoff_forced_motion_to_owner(caster);
        self.apply_snowball_hide(caster, caster, u32::from(windup) + u32::from(roll_dur) + 5);
        self.cancel_action(caster);
        if let Some(book) = self.abilities.get_mut(caster)
            && let Some(slot) = book.slots.iter_mut().find(|s| s.id == Ab::LAUNCH_SNOWBALL)
            && slot.level == 0
        {
            slot.level = 1;
        }
        self.forget_walk(caster);

        if self.tusk.snowballs.len() >= MAX_SNOWBALLS {
            let evicted = self.tusk.snowballs.remove(0);
            self.release_snowball(&evicted);
        }
        self.tusk.snowballs.push(SnowballFlight {
            owner: caster,
            team: uc.side,
            target: uc.target,
            last_target_pos: uc.to,
            pos: uc.from,
            windup_left: windup,
            roll_left: roll_dur,
            launched: false,
            base_speed,
            speed_bonus,
            base_damage,
            damage_bonus,
            damage_amp_bp: amp,
            base_stun_ticks,
            stun_bonus_ticks,
            radius,
            grow_rate_per_sec: grow_rate,
            grab_radius,
            rolled_ticks: 0,
            passengers: Vec::new(),
            hit: Vec::new(),
        });
        true
    }

    /// Sub-ability — Launch Snowball: immediately launches an active Snowball windup.
    pub(crate) fn cast_launch_snowball(&mut self, caster: Entity) -> bool {
        let Some(ball) = self
            .tusk
            .snowballs
            .iter_mut()
            .find(|s| s.owner == caster && !s.launched)
        else {
            return false;
        };
        ball.launched = true;
        ball.windup_left = 0;
        true
    }

    /// E — Tag Team: activates an aura around caster for `debuff_duration` (6s, +2s with L10
    /// talent) that causes attacks against nearby enemies to deal bonus Physical damage and apply
    /// a 75% movement slow for 0.5s.
    pub(crate) fn cast_tag_team(&mut self, caster: Entity, level: usize) -> bool {
        let Some(side) = self.team.get(caster).copied() else {
            return false;
        };
        if !self.alive(caster) {
            return false;
        }
        let dur = self
            .lv_ticks(caster, &TAG_TEAM_V.debuff_duration, level)
            .max(1);
        let radius = self.lv_int(caster, &TAG_TEAM_V.radius, level);
        let bonus_damage = self.lv_int(caster, &TAG_TEAM_V.bonus_damage, level);
        let slow_pct = self
            .lv_int(caster, &TAG_TEAM_V.movement_slow, level)
            .clamp(0, 100) as i16;
        let slow_ticks = self
            .lv_ticks(caster, &TAG_TEAM_V.slow_duration, level)
            .max(1);

        self.tusk.tag_teams.retain(|t| t.owner != caster);
        if self.tusk.tag_teams.len() >= MAX_TAG_TEAMS {
            self.tusk.tag_teams.remove(0);
        }
        self.tusk.tag_teams.push(TagTeamAura {
            owner: caster,
            team: side,
            remaining_ticks: dur,
            radius,
            bonus_damage,
            slow_pct,
            slow_ticks,
        });
        true
    }

    /// D — Drinking Buddies (Shard-granted): friendly-only cast pulling caster and target ally
    /// toward each other (stopping `min_distance` apart) and granting bonus MS + armor for 7s.
    pub(crate) fn cast_drinking_buddies(&mut self, caster: Entity, target: Target) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, Ab::DRINKING_BUDDIES, target, None, false)
        else {
            return false;
        };
        let on = uc.target;
        if on == caster || self.team.get(on) != Some(&uc.side) {
            return false;
        }
        let buff_ticks = self
            .lv_ticks(caster, &DRINKING_BUDDIES_V.buff_duration, 0)
            .max(1);
        let pull_ticks = self
            .lv_ticks(caster, &DRINKING_BUDDIES_V.pull_duration, 0)
            .max(1);
        let min_dist = self.lv_int(caster, &DRINKING_BUDDIES_V.min_distance, 0);
        let ms_bonus = self
            .lv_int(caster, &DRINKING_BUDDIES_V.movespeed_bonus, 0)
            .clamp(-1000, 1000) as i16;
        let armor_tenths = (self.lv_int(caster, &DRINKING_BUDDIES_V.armor_bonus, 0) * 10)
            .clamp(-1000, 1000) as i16;

        self.pull_drinking_buddies(caster, on, uc.from, uc.to, min_dist, pull_ticks);

        let buff = Mk::StatMod {
            effect: Ef::TUSK_DRINKING_BUDDIES_BUFF,
            dispel: CoreDispel::Basic,
            stackable: false,
            delta: StatDelta {
                move_speed: ms_bonus,
                armor_tenths,
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
        };
        for recipient in [caster, on] {
            self.apply_ability_stat_mod(
                recipient,
                buff,
                Some(caster),
                Ab::DRINKING_BUDDIES,
                Some(buff_ticks),
            );
        }
        true
    }

    fn pull_drinking_buddies(
        &mut self,
        caster: Entity,
        on: Entity,
        from: Vec2,
        to: Vec2,
        min_dist: i32,
        pull_ticks: u32,
    ) {
        // Pull both units symmetrically toward their midpoint, stopping at `min_distance` apart.
        let delta = to - from;
        let dist_raw = isqrt64(delta.length_squared());
        let min_raw = i64::from(rules::units(min_dist).raw);
        if dist_raw > min_raw {
            let each_pull = ((dist_raw - min_raw) / 2) as i32;
            let pull_units = Fixed { raw: each_pull }.to_int();
            if pull_units > 0 {
                self.push_unit_away(
                    caster,
                    caster,
                    Ab::DRINKING_BUDDIES,
                    from + (from - to),
                    pull_units,
                    pull_ticks,
                );
                self.push_unit_away(
                    caster,
                    on,
                    Ab::DRINKING_BUDDIES,
                    to + (to - from),
                    pull_units,
                    pull_ticks,
                );
            }
        }
    }

    /// F — Walrus Kick (Scepter-granted): kicks target enemy 1200 units away dealing 550 Magical
    /// damage, 1.0s airborne stun, and 2.0s 40% slow (pierces Debuff Immunity; halves cooldown
    /// when cast on a creep).
    pub(crate) fn cast_walrus_kick(
        &mut self,
        caster: Entity,
        _level: usize,
        target: Target,
    ) -> Option<CooldownAdjust> {
        let uc = self.validate_unit_cast(caster, Ab::WALRUS_KICK, target, None, false)?;
        let on = uc.target;
        let damage = self.lv_int(caster, &WALRUS_KICK_V.damage, 0);
        let air_ticks = self.lv_ticks(caster, &WALRUS_KICK_V.air_time, 0).max(1);
        let push_len = self.lv_int(caster, &WALRUS_KICK_V.push_length, 0);
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);

        let mut hit = Hit::spell(
            Some(caster),
            Some(Inflictor::Ability(Ab::WALRUS_KICK)),
            on,
            damage,
            Dk::Magical,
            amp,
        );
        hit = hit.with_pierces_immunity(true);
        self.hits.push_back(hit);

        self.land_walrus_kick(caster, on, uc.from, push_len, air_ticks);

        if self.is_hero(on) {
            Some(CooldownAdjust::None)
        } else {
            Some(CooldownAdjust::Halve)
        }
    }

    fn land_walrus_kick(
        &mut self,
        caster: Entity,
        on: Entity,
        from: Vec2,
        push_len: i32,
        air_ticks: u32,
    ) {
        let slow_pct = self
            .lv_int(caster, &WALRUS_KICK_V.move_slow, 0)
            .clamp(0, 100) as i16;
        let slow_ticks = self
            .lv_ticks(caster, &WALRUS_KICK_V.slow_duration, 0)
            .max(1);
        if self.alive(on) {
            self.apply_ability_mod(
                on,
                Mk::StatMod {
                    effect: Ef::TUSK_WALRUS_KICK_AIR,
                    dispel: CoreDispel::Strong,
                    stackable: false,
                    delta: StatDelta::ZERO,
                    flags: ModFlags::STUNNED,
                },
                Some(caster),
                Ab::WALRUS_KICK,
                Some(air_ticks),
            );
            self.apply_ability_stat_mod(
                on,
                Mk::StatMod {
                    effect: Ef::TUSK_WALRUS_KICK_SLOW,
                    dispel: CoreDispel::Basic,
                    stackable: false,
                    delta: StatDelta {
                        move_speed_pct: -slow_pct,
                        ..StatDelta::ZERO
                    },
                    flags: ModFlags::NONE,
                },
                Some(caster),
                Ab::WALRUS_KICK,
                Some(slow_ticks),
            );
            self.push_unit_away(caster, on, Ab::WALRUS_KICK, from, push_len, air_ticks);
        }
    }

    /// R — Walrus PUNCH! manual cast: guaranteed critical strike with True Strike, bonus flat
    /// damage, airborne stun, and slow piercing Debuff Immunity.
    pub(crate) fn cast_walrus_punch(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, Ab::WALRUS_PUNCH, target, None, false)
        else {
            return false;
        };
        let on = uc.target;
        if self.disarmed(caster)
            || self.structure(on)
            || self.kind.get(on) == Some(&UnitKind::Ward)
            || self.attack_immune(on)
            || !self.open_to_attack_from(caster, on)
            || self
                .action
                .get(caster)
                .is_some_and(|a| a.attack_cooldown > 0)
        {
            return false;
        }
        let bonus_dmg = self.lv_int(caster, &WALRUS_PUNCH_V.bonus_damage, level);
        let crit_mult = self
            .lv_int(caster, &WALRUS_PUNCH_V.crit_multiplier, level)
            .clamp(100, 1000) as u16;
        let air_ticks = self
            .lv_ticks(caster, &WALRUS_PUNCH_V.air_time, level)
            .max(1);

        self.perform_instant_attack(InstantAttackSpec {
            true_strike: true,
            can_miss: false,
            roll_damage: true,
            bonus_flat_damage: bonus_dmg,
            min_crit_pct: crit_mult,
            reveal_attacker: true,
            ..InstantAttackSpec::with_procs(caster, on)
        });
        self.reset_attack_cooldown(caster);
        self.apply_walrus_punch_control(caster, on, air_ticks);
        true
    }

    /// Checks whether a normal attack by `attacker` on `target` triggers Walrus PUNCH! via
    /// autocast (consuming mana & cooldown) or the L25 passive proc talent (12% chance, free).
    /// Returns `Some((bonus_flat_damage, min_crit_pct, air_ticks))` when triggered.
    pub(crate) fn maybe_trigger_walrus_punch(
        &mut self,
        attacker: Entity,
        target: Entity,
    ) -> Option<(i32, i32, u32)> {
        let lvl = self.carried_level(attacker, Ab::WALRUS_PUNCH);
        if lvl == 0
            || self.wears_illusion(attacker)
            || !self.foes(attacker, target)
            || self.structure(target)
            || self.kind.get(target) == Some(&UnitKind::Ward)
        {
            return None;
        }
        let idx = usize::from(lvl - 1);
        let mut triggered = false;

        // 1. Autocast path: off cooldown, not silenced, enough mana.
        if self.ability_auto_cast(attacker, Ab::WALRUS_PUNCH) && !self.silenced(attacker) {
            let ready = self.abilities.get(attacker).is_some_and(|book| {
                book.slots
                    .iter()
                    .any(|s| s.id == Ab::WALRUS_PUNCH && s.level > 0 && s.cooldown == 0)
            });
            let cost = self.ability_mana_cost(attacker, Ab::WALRUS_PUNCH, lvl);
            let has_mp = self
                .mana
                .get(attacker)
                .is_some_and(|m| m.mana.to_int() >= cost);
            if ready && has_mp {
                if let Some(m) = self.mana.get_mut(attacker) {
                    m.mana -= Fixed::from_int(cost);
                }
                let cd = self.ability_cooldown(attacker, Ab::WALRUS_PUNCH, lvl);
                if let Some(book) = self.abilities.get_mut(attacker)
                    && let Some(slot) = book.slots.iter_mut().find(|s| s.id == Ab::WALRUS_PUNCH)
                {
                    slot.cooldown = cd;
                }
                triggered = true;
            }
        }

        // 2. L25 passive proc chance (`special_bonus_unique_tusk_4`, 12%, no mana/cooldown).
        if !triggered && !self.broken(attacker) {
            let proc_chance = self
                .lv_int(attacker, &WALRUS_PUNCH_V.proc_chance, idx)
                .clamp(0, 100) as u32;
            if proc_chance > 0 && self.rng.global(Purpose::Accuracy).below(100) < proc_chance {
                triggered = true;
            }
        }

        if !triggered {
            return None;
        }
        let bonus_dmg = self.lv_int(attacker, &WALRUS_PUNCH_V.bonus_damage, idx);
        let crit_mult = self
            .lv_int(attacker, &WALRUS_PUNCH_V.crit_multiplier, idx)
            .clamp(100, 1000);
        let air_ticks = self
            .lv_ticks(attacker, &WALRUS_PUNCH_V.air_time, idx)
            .max(1);
        Some((bonus_dmg, crit_mult, air_ticks))
    }

    pub(crate) fn apply_walrus_punch_control(
        &mut self,
        caster: Entity,
        target: Entity,
        air_ticks: u32,
    ) {
        if !self.alive(target) {
            return;
        }
        self.apply_ability_mod(
            target,
            Mk::StatMod {
                effect: Ef::TUSK_WALRUS_PUNCH_AIR,
                dispel: CoreDispel::Strong,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::STUNNED,
            },
            Some(caster),
            Ab::WALRUS_PUNCH,
            Some(air_ticks),
        );
        self.apply_ability_stat_mod(
            target,
            Mk::StatMod {
                effect: Ef::TUSK_WALRUS_PUNCH_SLOW,
                dispel: CoreDispel::Basic,
                stackable: false,
                delta: StatDelta {
                    move_speed_pct: -WALRUS_PUNCH_SLOW_PCT,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
            },
            Some(caster),
            Ab::WALRUS_PUNCH,
            Some(air_ticks),
        );
    }

    /// On-attack-landed hook for Tusk: applies Walrus PUNCH! air stun/slow (for autocast/proc)
    /// and Tag Team bonus Physical damage + 75% movement slow when attacking a Tag Team victim.
    pub(crate) fn on_attack_landed_tusk(&mut self, by: Entity, on: Entity, fx: HitEffect) {
        if let HitEffect::WalrusPunch { air_ticks } = fx {
            self.apply_walrus_punch_control(by, on, air_ticks);
        }
        if !self.alive(on)
            || self.structure(on)
            || self.kind.get(on) == Some(&UnitKind::Ward)
            || self.blocks_instant_effect(on, false)
        {
            return;
        }
        let Some(atk_team) = self.team.get(by).copied() else {
            return;
        };
        let has_tag = self
            .modifiers
            .get(on)
            .is_some_and(|m| m.active().any(|h| h.kind.effect_id() == Ef::TUSK_TAG_TEAM));
        if !has_tag {
            return;
        }
        let Some(aura) = self
            .tusk
            .tag_teams
            .iter()
            .find(|a| a.team == atk_team && a.remaining_ticks > 0)
            .copied()
        else {
            return;
        };
        if aura.bonus_damage > 0 {
            let amp = self.outgoing_damage_amp_bp(Some(by), Dk::Physical);
            let mut hit = Hit::spell(
                Some(by),
                Some(Inflictor::Ability(Ab::TAG_TEAM)),
                on,
                aura.bonus_damage,
                Dk::Physical,
                amp,
            );
            hit.spell = false;
            self.hits.push_back(hit);
        }
        if !self.is_spell_blocked(on, false) {
            self.apply_ability_stat_mod(
                on,
                Mk::StatMod {
                    effect: Ef::TUSK_TAG_TEAM_SLOW,
                    dispel: CoreDispel::Basic,
                    stackable: false,
                    delta: StatDelta {
                        move_speed_pct: -aura.slow_pct,
                        ..StatDelta::ZERO
                    },
                    flags: ModFlags::NONE,
                },
                Some(aura.owner),
                Ab::TAG_TEAM,
                Some(aura.slow_ticks),
            );
        }
    }

    /// Per-tick Tusk update: advances Ice Shards projectiles, Snowball windups/rolls, Tag Team
    /// auras, and Bitter Chill innate attack-speed slow aura.
    pub(crate) fn tick_tusk(&mut self) {
        self.tick_tusk_ice_shards();
        self.tick_tusk_snowballs();
        self.tick_tusk_tag_teams();
        self.tick_tusk_bitter_chill();
    }

    fn tick_tusk_ice_shards(&mut self) {
        if self.tusk.ice_shards.is_empty() {
            return;
        }
        let flights = std::mem::take(&mut self.tusk.ice_shards);
        let mut kept = Vec::with_capacity(flights.len());
        for mut sh in flights {
            let prev = sh.pos;
            let next = move_towards(prev, sh.target_pos, sh.speed_per_tick);
            sh.pos = next;

            let reach = self.widened_of(sh.owner, sh.width);
            let candidates = self.take_entity_snapshot();
            for other in candidates.iter().copied() {
                if sh.hit.contains(&other) || !self.valid_area_enemy(sh.team, other, true) {
                    continue;
                }
                let Some(vpos) = self.pos(other) else {
                    continue;
                };
                let hull = self.hull.get(other).map_or(Fixed::ZERO, |h| h.bound);
                if segment_distance_squared(vpos, prev, next) <= (reach + hull).squared_raw() {
                    sh.hit.push(other);
                    self.push_spell_hit(
                        Some(sh.owner),
                        Ab::ICE_SHARDS,
                        other,
                        sh.damage,
                        Dk::Magical,
                        sh.damage_amp_bp,
                    );
                }
            }
            self.recycle_entity_snapshot(candidates);

            if sh.pos == sh.target_pos {
                self.spawn_ice_shards_wall(&sh);
            } else {
                kept.push(sh);
            }
        }
        self.tusk.ice_shards = kept;
    }

    fn spawn_ice_shards_wall(&mut self, sh: &IceShardsFlight) {
        let base_facing = facing_towards(Vec2::ZERO, sh.dir);
        let count = usize::from(sh.shard_count).max(3);
        let step_brads = sh.shard_angle_step * 65_536 / 360;
        let half = (count as i32 - 1) / 2;
        let r = rules::units(sh.shard_distance);
        let expires_at = self.tick.saturating_add(sh.wall_duration);

        let mut pts = Vec::with_capacity(count);
        for i in 0..count {
            let offset = (i as i32 - half) * step_brads;
            let angle = Angle {
                brads: base_facing.brads.wrapping_add(offset as u16),
            };
            pts.push(clamp_to_map(point_ahead(sh.target_pos, angle, r)));
        }
        for pair in pts.windows(2) {
            if self.fissures.len() >= MAX_ACTIVE_FISSURES {
                self.fissures.remove(0);
            }
            self.fissures.push(Fissure {
                caster: sh.owner,
                team: sh.team,
                start: pair[0],
                end: pair[1],
                wall_radius: ICE_SHARD_WALL_RADIUS,
                expires_at,
                shard: false,
            });
        }

        if sh.dps_damage > 0 || sh.dps_slow_pct > 0 {
            let interval: u16 = 15; // 0.5s
            let pulse_dmg = (i64::from(sh.dps_damage) * i64::from(interval)
                / i64::from(rules::TICKS_PER_SECOND))
            .max(0) as i32;
            let slow_mod = (sh.dps_slow_pct > 0).then_some(Mk::StatMod {
                effect: Ef::TUSK_ICE_SHARDS_SLOW,
                dispel: CoreDispel::Basic,
                stackable: false,
                delta: StatDelta {
                    move_speed_pct: -sh.dps_slow_pct,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
            });
            self.spawn_ground_zone(GroundZone {
                owner: sh.owner,
                team: sh.team,
                ability: Ab::ICE_SHARDS,
                center: sh.target_pos,
                radius: sh.shard_distance,
                remaining_ticks: sh.wall_duration,
                interval_ticks: interval,
                next_tick_in: 1,
                damage: pulse_dmg,
                damage_kind: Dk::Magical,
                damage_amp_bp: sh.damage_amp_bp,
                is_heal: false,
                affect_enemies: true,
                affect_allies: false,
                pierces_bkb: false,
                heroes_only: false,
                modifier: slow_mod,
                modifier_ticks: u32::from(interval) + 2,
                vision_radius: 0,
            });
        }
    }

    fn tick_tusk_snowballs(&mut self) {
        if self.tusk.snowballs.is_empty() {
            return;
        }
        let balls = std::mem::take(&mut self.tusk.snowballs);
        let mut kept = Vec::with_capacity(balls.len());
        for mut ball in balls {
            if !self.alive(ball.owner) {
                self.release_snowball(&ball);
                continue;
            }
            self.gather_snowball_passengers(&mut ball);

            if !ball.launched {
                if ball.windup_left <= 1 {
                    ball.launched = true;
                    ball.windup_left = 0;
                } else {
                    ball.windup_left -= 1;
                }
                self.sync_snowball_positions(&ball);
                kept.push(ball);
                continue;
            }

            if ball.roll_left == 0 {
                self.release_snowball(&ball);
                continue;
            }
            ball.roll_left -= 1;
            ball.rolled_ticks = ball.rolled_ticks.saturating_add(1);

            if self.alive(ball.target)
                && let Some(tp) = self.pos(ball.target)
            {
                ball.last_target_pos = tp;
            }

            let ally_count = ball.passengers.len() as i32;
            let cur_speed = ball.base_speed + ball.speed_bonus * ally_count;
            let step = per_tick(rules::units(cur_speed.max(1)));
            let prev = ball.pos;
            let next = move_towards(prev, ball.last_target_pos, step);
            ball.pos = next;
            self.sync_snowball_positions(&ball);

            let grown = (i64::from(ball.grow_rate_per_sec) * i64::from(ball.rolled_ticks)
                / i64::from(rules::TICKS_PER_SECOND)) as i32;
            let cur_radius = self.widened_of(ball.owner, ball.radius + grown);
            let dmg = ball.base_damage + ball.damage_bonus * ally_count;
            let stun = ball.base_stun_ticks + ball.stun_bonus_ticks * (ally_count as u32);

            let released = self.hit_snowball_targets(&mut ball, prev, cur_radius, dmg, stun);

            if released {
                continue;
            }
            if ball.pos == ball.last_target_pos || ball.roll_left == 0 {
                self.release_snowball(&ball);
            } else {
                kept.push(ball);
            }
        }
        kept.append(&mut self.tusk.snowballs);
        self.tusk.snowballs = kept;
    }

    fn hit_snowball_targets(
        &mut self,
        ball: &mut SnowballFlight,
        prev: Vec2,
        cur_radius: Fixed,
        dmg: i32,
        stun: u32,
    ) -> bool {
        let mut released = false;
        let candidates = self.take_entity_snapshot();
        for other in candidates.iter().copied() {
            if ball.hit.contains(&other) || !self.valid_area_enemy(ball.team, other, true) {
                continue;
            }
            let Some(vpos) = self.pos(other) else {
                continue;
            };
            let hull = self.hull.get(other).map_or(Fixed::ZERO, |h| h.bound);
            if segment_distance_squared(vpos, prev, ball.pos) <= (cur_radius + hull).squared_raw() {
                ball.hit.push(other);
                if other == ball.target {
                    // Release Snowball before Linken's/Lotus resolution so Echo Shell's
                    // reflected Snowball can legally target `ball.owner`.
                    if !released {
                        self.release_snowball(ball);
                        released = true;
                    }
                    if !self.resolve_unit_spell_target(ball.owner, other, Ab::SNOWBALL, false) {
                        continue;
                    }
                }
                self.push_spell_hit(
                    Some(ball.owner),
                    Ab::SNOWBALL,
                    other,
                    dmg,
                    Dk::Magical,
                    ball.damage_amp_bp,
                );
                if !self.is_spell_blocked(other, false) {
                    self.apply_ability_stat_mod(
                        other,
                        Mk::Stunned,
                        Some(ball.owner),
                        Ab::SNOWBALL,
                        Some(stun),
                    );
                }
            }
        }
        self.recycle_entity_snapshot(candidates);
        released
    }

    fn gather_snowball_passengers(&mut self, ball: &mut SnowballFlight) {
        // Grab nearby allied heroes within grab_radius while winding up or rolling.
        if ball.passengers.len() < MAX_SNOWBALL_PASSENGERS {
            let allies = self.allies_in_radius(ball.owner, ball.pos, ball.grab_radius, false);
            for ally in allies {
                if ball.passengers.len() >= MAX_SNOWBALL_PASSENGERS {
                    break;
                }
                if self.is_non_illusion_hero(ally)
                    && !ball.passengers.contains(&ally)
                    && !self.blocks_ally_targeting(ally)
                    && !self.in_duel(ally)
                    && !self.is_out_of_world(ally)
                    && !self.is_swallowed(ally)
                    && !self.is_infesting(ally)
                    && !self.is_cart_passenger(ally)
                {
                    ball.passengers.push(ally);
                    self.handoff_forced_motion_to_owner(ally);
                    self.cancel_action(ally);
                    self.apply_snowball_hide(
                        ball.owner,
                        ally,
                        u32::from(ball.windup_left) + u32::from(ball.roll_left) + 5,
                    );
                    self.forget_walk(ally);
                }
            }
        }
    }

    fn apply_snowball_hide(&mut self, caster: Entity, unit: Entity, ticks: u32) {
        self.apply_ability_stat_mod(
            unit,
            Mk::StatMod {
                effect: Ef::TUSK_SNOWBALL_MOVEMENT,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::OUT_OF_WORLD
                    .and(ModFlags::ROOTED)
                    .and(ModFlags::DISARMED),
            },
            Some(caster),
            Ab::SNOWBALL,
            Some(ticks.max(1)),
        );
    }

    fn sync_snowball_positions(&mut self, ball: &SnowballFlight) {
        if let Some(t) = self.transform.get_mut(ball.owner) {
            t.pos = ball.pos;
        }
        for &p in &ball.passengers {
            if self.alive(p)
                && let Some(t) = self.transform.get_mut(p)
            {
                t.pos = ball.pos;
            }
        }
    }

    fn release_snowball(&mut self, ball: &SnowballFlight) {
        for u in std::iter::once(ball.owner).chain(ball.passengers.iter().copied()) {
            self.remove_modifiers_where(u, RemovalReason::Teardown, |h| {
                h.kind.effect_id() == Ef::TUSK_SNOWBALL_MOVEMENT
            });
            if self.alive(u) {
                self.ensure_stats(u);
            }
        }
    }

    fn tick_tusk_tag_teams(&mut self) {
        if self.tusk.tag_teams.is_empty() {
            return;
        }
        let mut auras = std::mem::take(&mut self.tusk.tag_teams);
        let mut kept = Vec::with_capacity(auras.len());
        for mut aura in auras.drain(..) {
            if aura.remaining_ticks == 0 || !self.alive(aura.owner) {
                continue;
            }
            aura.remaining_ticks -= 1;
            if let Some(pos) = self.pos(aura.owner) {
                let victims = self.enemy_area_targets(aura.owner, pos, aura.radius, false);
                for v in victims {
                    if self.blocks_instant_effect(v, false) {
                        continue;
                    }
                    self.apply_ability_mod(
                        v,
                        Mk::StatMod {
                            effect: Ef::TUSK_TAG_TEAM,
                            dispel: CoreDispel::No,
                            stackable: false,
                            delta: StatDelta::ZERO,
                            flags: ModFlags::NONE,
                        },
                        Some(aura.owner),
                        Ab::TAG_TEAM,
                        Some(2),
                    );
                }
            }
            if aura.remaining_ticks > 0 {
                kept.push(aura);
            }
        }
        self.tusk.tag_teams = kept;
    }

    fn tick_tusk_bitter_chill(&mut self) {
        let carriers: Vec<(Entity, Vec2, i32, i16)> = self
            .entities
            .iter()
            .filter(|&e| {
                self.alive(e)
                    && !self.broken(e)
                    && !self.wears_illusion(e)
                    && self.has_ability_or_innate(e, Ab::BITTER_CHILL)
            })
            .filter_map(|e| {
                let pos = self.pos(e)?;
                let radius = self.lv_int(e, &BITTER_CHILL_V.radius, 0);
                let slow = self
                    .lv_int(e, &BITTER_CHILL_V.attack_speed_slow, 0)
                    .clamp(0, 500) as i16;
                (radius > 0 && slow > 0).then_some((e, pos, radius, slow))
            })
            .collect();
        for (owner, pos, radius, slow) in carriers {
            for enemy in self.enemy_area_targets(owner, pos, radius, false) {
                if self.blocks_instant_effect(enemy, false) {
                    continue;
                }
                self.apply_ability_mod(
                    enemy,
                    Mk::StatMod {
                        effect: Ef::TUSK_BITTER_CHILL_SLOW,
                        dispel: CoreDispel::No,
                        stackable: false,
                        delta: StatDelta {
                            attack_speed: -slow,
                            ..StatDelta::ZERO
                        },
                        flags: ModFlags::NONE,
                    },
                    Some(owner),
                    Ab::BITTER_CHILL,
                    Some(2),
                );
            }
        }
    }

    pub(crate) fn teardown_tusk(&mut self, entity: Entity, full: bool) {
        let mut to_release = Vec::new();
        let mut was_passenger = false;
        self.tusk.snowballs.retain_mut(|ball| {
            if ball.owner == entity {
                to_release.push(ball.clone());
                false
            } else {
                if let Some(pos) = ball.passengers.iter().position(|&p| p == entity) {
                    ball.passengers.remove(pos);
                    was_passenger = true;
                }
                true
            }
        });
        if was_passenger {
            self.remove_modifiers_where(entity, RemovalReason::Teardown, |h| {
                h.kind.effect_id() == Ef::TUSK_SNOWBALL_MOVEMENT
            });
            if self.alive(entity) {
                self.ensure_stats(entity);
            }
        }
        for ball in to_release {
            self.release_snowball(&ball);
        }
        self.tusk.tag_teams.retain(|a| a.owner != entity);
        if full {
            self.tusk.ice_shards.retain(|s| s.owner != entity);
        }
    }
}
