//! Tusk (`npc_dota_hero_tusk`) abilities: Ice Shards, Snowball (+ Launch Snowball), Tag Team,
//! Drinking Buddies (Shard), Walrus Kick (Scepter), Walrus PUNCH!, and Bitter Chill (innate).

use std::num::NonZeroU32;

use dotaoss_core::heroes::tusk::{
    DRINKING_BUDDIES_GAP, ICE_SHARDS_DATA, ICE_SHARDS_POCKET_INTERVAL,
};
use dotaoss_core::{
    ModFlags, ModifierKind as Mk, PeriodicStats, StatDelta, clamp_to_map, facing_towards, isqrt64,
    move_towards, per_tick, percent_to_bp, point_ahead, rules, segment_distance_squared,
};
use dotaoss_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target, UnitKind,
    Vec2,
};

use super::cadence::period_of_ms;
use crate::engine::Entity;
use crate::game::{
    CooldownAdjust, Fissure, GroundZone, Hit, HitEffect, IceShardsFlight, InstantAttackSpec,
    Landed, Landing, MAX_ACTIVE_FISSURES, MAX_ICE_SHARDS, MAX_SNOWBALL_PASSENGERS, MAX_SNOWBALLS,
    MAX_TAG_TEAMS, Purpose, RemovalReason, SnowballFlight, TagTeamAura, World, ZoneDef,
};
use dotaoss_core::heroes::tusk::data::{
    TUSK_BITTER_CHILL_V as BITTER_CHILL_V, TUSK_DRINKING_BUDDIES_V as DRINKING_BUDDIES_V,
    TUSK_ICE_SHARDS_V as ICE_SHARDS_V, TUSK_SNOWBALL_V as SNOWBALL_V,
    TUSK_TAG_TEAM_V as TAG_TEAM_V, TUSK_WALRUS_KICK_V as WALRUS_KICK_V,
    TUSK_WALRUS_PUNCH_V as WALRUS_PUNCH_V,
};

/// Collision radius of each semicircular Ice Shards barrier segment.
const ICE_SHARD_WALL_RADIUS: i32 = 48;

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
        let dps_slow_pct = -self
            .laid_stat(Ef::TUSK_ICE_SHARDS_SLOW, caster, level)
            .delta
            .move_speed_pct();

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
        let origin = self.running_cast_origin(Some(caster));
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
            origin,
            base_stun_ticks,
            stun_bonus_ticks,
            radius,
            grow_rate_per_sec: grow_rate,
            grab_radius,
            rolled_ticks: 0,
            reflected: self.item_wave_c.reflecting,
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
        let slow_pct = -self
            .laid_stat(Ef::TUSK_TAG_TEAM_SLOW, caster, level)
            .delta
            .move_speed_pct();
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
    /// together, unless they are within `min_distance` already, and granting bonus MS + armor for
    /// 7s.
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

        self.pull_drinking_buddies(caster, on, uc.from, uc.to, min_dist, pull_ticks);

        let buff = Mk::stat_mod(
            Ef::TUSK_DRINKING_BUDDIES_BUFF,
            self.laid_stat(Ef::TUSK_DRINKING_BUDDIES_BUFF, caster, 0)
                .delta,
            ModFlags::NONE,
        );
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
        // Pull both units symmetrically to their midpoint, where their hulls stop them.
        let delta = to - from;
        let dist_raw = isqrt64(delta.length_squared());
        let min_raw = i64::from(rules::units(min_dist).raw);
        if dist_raw > min_raw {
            let gap_raw = i64::from(rules::units(DRINKING_BUDDIES_GAP).raw);
            let each_pull = ((dist_raw - gap_raw) / 2) as i32;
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

        let inflictor = Inflictor::Ability(Ab::WALRUS_KICK);
        let hit = Hit::spell_damage(Some(caster), Some(inflictor), on, damage, Dk::Magical)
            .with_pierces_immunity(true);
        self.hits.push_back(hit);

        let from = dotaoss_core::resolve_vector_cast(target, |_| Some(uc.to))
            .map_or(uc.from, |(start, end)| uc.to - (end - start));
        // The slow outlasts the flight by its whole duration.
        let slow_ticks = air_ticks + self.lv_ticks(caster, &WALRUS_KICK_V.slow_duration, 0);
        self.apply_ability_mod(
            on,
            Mk::Marker {
                effect: Ef::TUSK_WALRUS_KICK_AIR,
            },
            Some(caster),
            Ab::WALRUS_KICK,
            Some(air_ticks),
        );
        let slow = Mk::stat_mod(
            Ef::TUSK_WALRUS_KICK_SLOW,
            self.laid_stat(Ef::TUSK_WALRUS_KICK_SLOW, caster, 0).delta,
            ModFlags::NONE,
        );
        self.apply_ability_stat_mod(on, slow, Some(caster), Ab::WALRUS_KICK, Some(slow_ticks));
        let facing = if from == uc.to {
            self.facing_of(caster)
        } else {
            facing_towards(from, uc.to)
        };
        let distance = rules::units(push_len);
        let aim = point_ahead(uc.to, facing, distance);
        let landing = Landing {
            damage,
            health_growth: None,
            level: 0,
            kind: Dk::Magical,
            stun: 0,
            origin: self.running_cast_origin(Some(caster)),
            leap: None,
            area_radius: self.lv_aoe(caster, &WALRUS_KICK_V.search_radius, 0),
        };
        self.start_linear_push_to(caster, on, inflictor, aim, air_ticks, Some(landing));
        Some(if self.is_hero(on) {
            CooldownAdjust::None
        } else {
            CooldownAdjust::Halve
        })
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
        self.set_orb_attack_cooldown(caster);
        self.apply_walrus_punch_control(caster, on, air_ticks);
        true
    }

    /// The level of the Walrus PUNCH! an attack by `attacker` on `target` can carry.
    fn walrus_punch_level(&self, attacker: Entity, target: Entity) -> Option<u8> {
        let level = self.carried_level(attacker, Ab::WALRUS_PUNCH);
        (level > 0
            && !self.wears_illusion(attacker)
            && self.foes(attacker, target)
            && !self.structure(target)
            && self.kind.get(target) != Some(&UnitKind::Ward))
        .then_some(level)
    }

    /// Whether Walrus PUNCH! is set to go off by itself and its cooldown and silence let it.
    fn walrus_punch_autocast_ready(&self, attacker: Entity) -> Option<crate::game::AbilityState> {
        if !self.ability_auto_cast(attacker, Ab::WALRUS_PUNCH) || self.silenced(attacker) {
            return None;
        }
        let book = self.abilities.get(attacker)?;
        let mut slots = book.slots.iter();
        slots
            .find(|slot| slot.id == Ab::WALRUS_PUNCH && slot.level > 0 && slot.cooldown == 0)
            .copied()
    }

    fn walrus_punch_crit(&self, attacker: Entity, level: u8) -> i32 {
        let idx = usize::from(level - 1);
        self.lv_int(attacker, &WALRUS_PUNCH_V.crit_multiplier, idx)
            .clamp(100, 1000)
    }

    /// The critical strike Walrus PUNCH! is to give an attack that begins now: the one it was
    /// cast for, or a plain one it would go off with by itself. 0 if none. Pays nothing and rolls
    /// nothing.
    pub(crate) fn walrus_punch_due(
        &self,
        attacker: Entity,
        target: Entity,
        orb_ability: Option<Ab>,
    ) -> i32 {
        let Some(level) = self.walrus_punch_level(attacker, target) else {
            return 0;
        };
        match orb_ability {
            Some(Ab::WALRUS_PUNCH) => return self.walrus_punch_crit(attacker, level),
            Some(_) => return 0,
            None => {}
        }
        // A shot of Lil' Shredder leaves no room for it.
        if self.has_effect(attacker, Ef::SNAPFIRE_LIL_SHREDDER_BUFF) {
            return 0;
        }
        self.walrus_punch_autocast_ready(attacker)
            .filter(|&ability| !self.short_of_mana_for_cast(attacker, ability))
            .map_or(0, |_| self.walrus_punch_crit(attacker, level))
    }

    /// Checks whether a normal attack by `attacker` on `target` triggers Walrus PUNCH! via
    /// autocast (consuming mana & cooldown) or the L25 passive proc talent (12% chance, free).
    /// Returns `Some((bonus_flat_damage, min_crit_pct, air_ticks))` when triggered.
    pub(crate) fn maybe_trigger_walrus_punch(
        &mut self,
        attacker: Entity,
        target: Entity,
    ) -> Option<(i32, i32, u32)> {
        let lvl = self.walrus_punch_level(attacker, target)?;
        let idx = usize::from(lvl - 1);
        let mut triggered = false;

        // 1. Autocast path: off cooldown, not silenced, enough mana.
        if self.walrus_punch_autocast_ready(attacker).is_some()
            && self.pay_attack_modifier_cost(attacker, Ab::WALRUS_PUNCH, lvl)
        {
            let cd = self.ability_cooldown(attacker, Ab::WALRUS_PUNCH, lvl);
            if let Some(book) = self.abilities.get_mut(attacker)
                && let Some(slot) = book.slots.iter_mut().find(|s| s.id == Ab::WALRUS_PUNCH)
            {
                slot.cooldown = cd;
            }
            triggered = true;
        }

        // 2. L25 passive proc chance (`special_bonus_unique_tusk_4`, 12%, no mana/cooldown).
        if !triggered {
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
        let crit_mult = self.walrus_punch_crit(attacker, lvl);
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
            Mk::Marker {
                effect: Ef::TUSK_WALRUS_PUNCH_AIR,
            },
            Some(caster),
            Ab::WALRUS_PUNCH,
            Some(air_ticks),
        );
        self.ensure_stats(target);
    }

    /// The air stun and slow carried by a Walrus PUNCH! hit.
    pub(crate) fn on_attack_landed_tusk(&mut self, by: Entity, on: Entity, fx: HitEffect) {
        if let HitEffect::WalrusPunch { air_ticks } = fx {
            self.apply_walrus_punch_control(by, on, air_ticks);
        }
    }

    /// The Tag Team that helps `by` against `on`: that of an ally of heroes, and of the Tusk who
    /// controls any other unit.
    fn tag_team_against(&self, by: Entity, on: Entity) -> Option<TagTeamAura> {
        if self.tusk.tag_teams.is_empty() {
            return None;
        }
        let tags = self.modifiers.get(on)?;
        let mut auras = self.tusk.tag_teams.iter();
        auras
            .find(|aura| {
                aura.remaining_ticks > 0
                    && self.team.get(by) == Some(&aura.team)
                    && (self.is_hero(by) || self.controls_unit(aura.owner, by))
                    && tags.active().any(|held| {
                        held.kind.effect_id() == Ef::TUSK_TAG_TEAM
                            && held.source == Some(aura.owner)
                    })
            })
            .copied()
    }

    /// What Tag Team adds to the damage of an attack by `by` on `on`, before a critical strike.
    pub(super) fn tag_team_bonus_damage(&self, by: Entity, on: Entity) -> i32 {
        if self.wears_illusion(by) {
            return 0;
        }
        self.tag_team_against(by, on)
            .map_or(0, |aura| aura.bonus_damage)
    }

    /// Lays the slow of the Tag Team that helped an attack.
    pub(crate) fn on_attack_landed_tag_team(&mut self, blow: &Landed) {
        let Some(by) = blow.source else {
            return;
        };
        let on = blow.target;
        let Some(aura) = self.tag_team_against(by, on) else {
            return;
        };
        if !self.blocks_instant_effect(on, false) {
            self.apply_ability_stat_mod(
                on,
                Mk::stat_mod(
                    Ef::TUSK_TAG_TEAM_SLOW,
                    StatDelta {
                        move_speed_bp: percent_to_bp(-aura.slow_pct),
                        ..StatDelta::ZERO
                    },
                    ModFlags::NONE,
                ),
                Some(aura.owner),
                Ab::TAG_TEAM,
                Some(aura.slow_ticks),
            );
        }
    }

    /// Per-tick Tusk update: advances Ice Shards projectiles, Snowball windups/rolls, Tag Team
    /// auras, and Bitter Chill innate attack-speed slow aura.
    #[inline(never)]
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

            let reach = self.ability_reach(sh.owner, Ab::ICE_SHARDS, sh.width);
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

        if sh.dps_damage > 0 {
            // Inside the shards one debuff slows and burns by the clock of whoever wears it.
            let debuff = Mk::periodic(
                Ef::TUSK_ICE_SHARDS_SLOW,
                period_of_ms(ICE_SHARDS_POCKET_INTERVAL),
                sh.dps_damage,
                Dk::Magical,
                false,
                true,
                self.tick,
                PeriodicStats {
                    move_speed_bp: percent_to_bp(-sh.dps_slow_pct),
                    ..PeriodicStats::ZERO
                },
                ModFlags::NONE,
            );
            let linger = const { NonZeroU32::new(rules::AURA_LINGER_TICKS).unwrap() };
            let zone = GroundZone {
                affect_enemies: true,
                ..GroundZone::new(
                    sh.owner,
                    sh.team,
                    Ab::ICE_SHARDS,
                    sh.target_pos,
                    sh.shard_distance,
                    sh.wall_duration,
                )
            };
            self.spawn_ground_zone(zone.keeping(ZoneDef { debuff, linger }));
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
            let cur_radius = self.ability_reach(ball.owner, Ab::SNOWBALL, ball.radius + grown);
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
        let query =
            crate::game::AreaQuery::enemies(ball.team, prev, cur_radius, crate::game::Pierce::Bkb);
        for other in self.area_targets_along(query, ball.pos) {
            if ball.hit.contains(&other) {
                continue;
            }
            ball.hit.push(other);
            if other == ball.target {
                // Release Snowball before Linken's/Lotus resolution so Echo Shell's
                // reflected Snowball can legally target `ball.owner`.
                if !released {
                    self.release_snowball(ball);
                    released = true;
                }
                if !self.alive(other)
                    || self
                        .stats
                        .get(other)
                        .is_none_or(|s| s.out_of_world || s.invulnerable)
                {
                    continue;
                }
                let policy = dotaoss_core::ability_def(Ab::SNOWBALL)
                    .map_or(dotaoss_core::ReflectPolicy::Ignore, |def| def.reflect);
                let shield =
                    self.resolve_spell_shield(ball.owner, other, ball.team, policy, ball.reflected);
                if !shield.blocked {
                    self.on_unit_spell_impact(ball.owner, other, Ab::SNOWBALL);
                    // Resolve the impact hit before Echo Shell's reflected Snowball turns
                    // `other` invulnerable inside their own Snowball (Dota 7.42a build 6997).
                    let hit = Hit::spell_damage(
                        Some(ball.owner),
                        Some(Inflictor::Ability(Ab::SNOWBALL)),
                        other,
                        dmg,
                        Dk::Magical,
                    )
                    .with_origin(ball.origin);
                    self.resolve_single_hit_now(hit);
                    if self.alive(other) && !self.is_spell_blocked(other, false) {
                        self.apply_ability_stat_mod(
                            other,
                            Mk::Stunned,
                            Some(ball.owner),
                            Ab::SNOWBALL,
                            Some(stun),
                        );
                    }
                }
                if let Some(reflection) = shield.reflection {
                    let level = self.carried_level(ball.owner, Ab::SNOWBALL).max(1);
                    self.reflect_ability(
                        ball.owner,
                        Ab::SNOWBALL,
                        level,
                        Target::Unit(crate::game::wire_id(other)),
                        reflection,
                    );
                }
                continue;
            }
            self.push_spell_hit(Some(ball.owner), Ab::SNOWBALL, other, dmg, Dk::Magical);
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
        released
    }

    pub(in crate::game) fn board_snowball(&mut self, unit: Entity, clicked: Entity) -> bool {
        if unit == clicked || self.foes(unit, clicked) {
            return false;
        }
        let Some((index, owner, ally, ticks)) =
            self.tusk
                .snowballs
                .iter()
                .enumerate()
                .find_map(|(index, ball)| {
                    let ally = if unit == ball.owner {
                        clicked
                    } else if clicked == ball.owner {
                        unit
                    } else {
                        return None;
                    };
                    let reach = self.ability_reach(ball.owner, Ab::SNOWBALL, ball.grab_radius)
                        + self.area_bound(ally);
                    (ball.passengers.len() < MAX_SNOWBALL_PASSENGERS
                        && self.pos(ally).is_some_and(|at| at.within(ball.pos, reach)))
                    .then_some((
                        index,
                        ball.owner,
                        ally,
                        u32::from(ball.windup_left) + u32::from(ball.roll_left) + 5,
                    ))
                })
        else {
            return false;
        };
        if !self.is_non_illusion_hero(ally)
            || self.is_spell_blocked(ally, true)
            || self.blocks_ally_targeting(ally)
            || !self.can_carry_ally(owner, ally)
        {
            return false;
        }
        self.tusk.snowballs[index].passengers.push(ally);
        self.handoff_forced_motion_to_owner(ally);
        self.cancel_action(ally);
        self.apply_snowball_hide(owner, ally, ticks);
        self.forget_walk(ally);
        true
    }

    fn apply_snowball_hide(&mut self, caster: Entity, unit: Entity, ticks: u32) {
        self.apply_ability_stat_mod(
            unit,
            Mk::Marker {
                effect: Ef::TUSK_SNOWBALL_MOVEMENT,
            },
            Some(caster),
            Ab::SNOWBALL,
            Some(ticks.max(1)),
        );
    }

    fn sync_snowball_positions(&mut self, ball: &SnowballFlight) {
        if let Some(t) = self.transform.get_mut(ball.owner) {
            t.step_to(ball.pos);
        }
        for &p in &ball.passengers {
            if self.alive(p)
                && let Some(t) = self.transform.get_mut(p)
            {
                t.step_to(ball.pos);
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
                let victims = self.enemy_area_targets(
                    aura.owner,
                    pos,
                    crate::game::Radius::aoe(aura.radius),
                    true,
                );
                for v in victims {
                    self.apply_ability_mod(
                        v,
                        Mk::Marker {
                            effect: Ef::TUSK_TAG_TEAM,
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
        let carriers: Vec<(Entity, Vec2, i32, StatDelta)> = self
            .entities
            .iter()
            .filter(|&e| {
                self.alive(e)
                    && self.passive_active(e, Ab::BITTER_CHILL)
                    && !self.wears_illusion(e)
                    && self.has_ability_or_innate(e, Ab::BITTER_CHILL)
            })
            .filter_map(|e| {
                let pos = self.pos(e)?;
                let radius = self.lv_int(e, &BITTER_CHILL_V.radius, 0);
                let slow = self.laid_stat(Ef::TUSK_BITTER_CHILL_SLOW, e, 0).delta;
                (radius > 0 && slow.attack_speed < 0).then_some((e, pos, radius, slow))
            })
            .collect();
        for (owner, pos, radius, slow) in carriers {
            for enemy in
                self.enemy_area_targets(owner, pos, crate::game::Radius::aoe(radius), false)
            {
                if !self.is_hero_or_creep_hero(enemy) || self.blocks_instant_effect(enemy, false) {
                    continue;
                }
                self.apply_ability_mod(
                    enemy,
                    Mk::stat_mod(Ef::TUSK_BITTER_CHILL_SLOW, slow, ModFlags::NONE),
                    Some(owner),
                    Ab::BITTER_CHILL,
                    Some(2),
                );
            }
        }
    }

    #[inline(never)]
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
