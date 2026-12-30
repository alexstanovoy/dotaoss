use dotaoss_core::heroes::clinkz::data::CLINKZ_BURNING_BARRAGE;
use dotaoss_core::heroes::clinkz::data::{
    CLINKZ_BURNING_ARMY_V, CLINKZ_BURNING_BARRAGE_V, CLINKZ_DEATH_PACT_V, CLINKZ_INFERNAL_SHRED_V,
    CLINKZ_SEARING_ARROWS_V, CLINKZ_STRAFE_V, CLINKZ_WIND_WALK_V,
};
use dotaoss_core::heroes::clinkz::stats::StrafeForm;
use dotaoss_core::heroes::clinkz::{
    SKELETON_ARCHER_UNIT, SKELETON_OUTER_COUNT, SKELETON_RING_START,
};
use dotaoss_core::rank::Rank;
use dotaoss_core::{
    Damage, Dispel as CoreDispel, Laying, ModFlags, ModifierKind as Mk, StatDelta, facing_towards,
    move_towards, per_tick, point_ahead, point_along, rules as r, segment_distance_squared,
};
use dotaoss_proto::{
    AbilityId as Ab, Angle, DamageKind, EffectId as Ef, Fixed, Inflictor, Target, UnitKind, Vec2,
};
use dotaoss_sim::engine::Entity;
use dotaoss_sim::game::specialist::SummonMirror;
use dotaoss_sim::game::systems::clinkz::{
    BarrageChannel, BarrageWave, BurningArmySpawn, DeathPactHp, MAX_BARRAGE_WAVES,
    MAX_BURNING_ARMIES,
};
use dotaoss_sim::game::systems::spawn::SummonSpec;
use dotaoss_sim::game::systems::strike::InstantAttackSpec;
use dotaoss_sim::game::{
    CastCx, CastResult, Def, HitEffect, Purpose, RemovalReason, WENT_OFF, World, retain_state,
};

#[dotaoss_derive::kit(ClinkzKit)]
impl World {
    fn spawn_skeleton_archer(
        &mut self,
        owner: Entity,
        pos: Vec2,
        duration: u32,
        hits: u16,
    ) -> Entity {
        let landing = self.resolve_landing_for(owner, pos);
        let ww_lvl = dotaoss_core::Rank::learned(self.carried_level(owner, Ab::SKELETON_WALK))
            .map_or(0, dotaoss_core::Rank::index)
            .min(2);
        let dmg_pct = self
            .lv_int(owner, &CLINKZ_WIND_WALK_V.damage_percent, ww_lvl)
            .clamp(1, 500) as u16;
        let archer = self.spawn_summon_with(
            owner,
            Ab::SKELETON_WALK,
            &SKELETON_ARCHER_UNIT,
            landing.at,
            duration.max(1),
            Some(hits.max(1)),
            0,
            SummonSpec {
                mirror: SummonMirror::AttackRangeAndDamage {
                    damage_pct: dmg_pct,
                },
                ..SummonSpec::default()
            },
        );
        self.lay_mod(
            archer,
            Mk::state(Ef::CLINKZ_BURNING_ARMY, ModFlags::NONE),
            owner,
            Ab::SKELETON_WALK,
            duration.max(1),
        );
        self.strafe_archer(owner, archer);
        self.ensure_stats(archer);
        archer
    }

    pub fn cast_strafe(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        let data = &CLINKZ_STRAFE_V;
        let origin = self.pos(caster).filter(|_| self.alive(caster))?;
        let strafe = self.laid_stat(Ef::CLINKZ_STRAFE, caster, level).delta;
        let duration = self.lv_ticks(caster, &data.duration, level);
        self.apply_strafe(caster, caster, strafe, duration);
        let radius = self.ability_reach(
            caster,
            Ab::STRAFE,
            self.lv_int(caster, &data.strafe_skeleton_radius, level),
        );
        for archer in self.skeleton_archers(caster) {
            if self
                .pos(archer)
                .is_some_and(|pos| pos.within(origin, radius))
            {
                self.strafe_archer(caster, archer);
            }
        }
        WENT_OFF
    }

    fn skeleton_archers(&self, owner: Entity) -> Vec<Entity> {
        self.timed_summons
            .iter()
            .filter(|s| s.owner == owner && s.ability == Ab::SKELETON_WALK && self.alive(s.entity))
            .map(|s| s.entity)
            .collect()
    }

    fn strafe_archer(&mut self, owner: Entity, archer: Entity) {
        let Some(buff) = self.modifiers.get(owner).and_then(|mods| {
            mods.active()
                .find(|held| held.kind.effect_id() == Ef::CLINKZ_STRAFE)
        }) else {
            return;
        };
        if let (Mk::StatMod { .. }, Some(duration)) = (buff.kind, buff.ticks_left.get()) {
            let delta = self.modifiers.delta(buff);
            let share = {
                let values = self.caster_values(owner);
                let laying = Laying::new(0, &values)
                    .with_form(StrafeForm::Archer)
                    .with_stacks(delta.attack_speed.max(0) as u16);
                Self::effect_stat(Ef::CLINKZ_STRAFE, &laying).delta
            };
            self.apply_strafe(owner, archer, share, duration);
        }
    }

    fn apply_strafe(&mut self, owner: Entity, unit: Entity, strafe: StatDelta, ticks: u32) {
        self.lay_stat_mod(
            unit,
            Mk::stat_mod(Ef::CLINKZ_STRAFE, strafe, ModFlags::NONE),
            owner,
            Ab::STRAFE,
            ticks,
        );
    }

    pub fn cast_searing_arrows(&mut self, cast: CastCx) -> CastResult {
        let (caster, level, target) = (cast.caster, cast.level, cast.target);
        let on = self.unit_aimed_at(target)?;
        if !self.alive(caster) || self.disarmed(caster) || !self.searing_arrow_target(caster, on) {
            return None;
        }
        let effect = self.searing_arrow_effect(caster, level);
        self.launch_orb_attack(caster, on, effect);
        WENT_OFF
    }

    pub fn searing_arrow_target(&self, caster: Entity, target: Entity) -> bool {
        self.foes(caster, target)
            && self.may_attack_on_order(caster, target)
            && self.open_to_attack_from(caster, target)
            && self
                .stats
                .get(caster)
                .is_some_and(|stats| self.within_reach(caster, target, stats.attack_range))
    }

    fn searing_arrow_effect(&self, caster: Entity, level: usize) -> HitEffect {
        let data = &CLINKZ_SEARING_ARROWS_V;
        HitEffect::SearingArrows {
            bonus_damage: self.lv_int(caster, &data.damage_bonus, level),
            multishot: self.lv_int(caster, &data.has_multishot, level) > 0,
        }
    }

    /// Consumes autocast Searing Arrows mana on a normal swing if enabled, ready, and legal.
    pub fn maybe_consume_searing_arrows(&mut self, by: Entity, on: Entity) -> HitEffect {
        let ab = Ab::SEARING_ARROWS;
        let lvl = self.carried_level(by, ab);
        let ok = lvl > 0
            && !self.wears_illusion(by)
            && !self.silenced(by)
            && self.foes(by, on)
            && self.ability_auto_cast(by, ab)
            && !self.attack_immune(on);
        if !ok || !self.pay_attack_modifier_cost(by, ab, lvl) {
            return HitEffect::None;
        }
        self.searing_arrow_effect(by, usize::from(lvl - 1))
    }

    pub fn cast_death_pact(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        let data = &CLINKZ_DEATH_PACT_V;
        let aimed = self.unit_aimed(cast)?;
        if !self.valid_death_pact_target(caster, aimed.target, level) {
            return None;
        }
        let adjust = self.consume_ability_charge(caster, Ab::DEATH_PACT)?;
        self.kill_by_hp_removal(caster, aimed.target);
        let gain = self.lv_int(caster, &data.health_gain, level);
        let duration = self.lv_ticks(caster, &data.duration, level);
        self.apply_death_pact_health(caster, gain, duration);
        Some(adjust)
    }

    fn apply_death_pact_health(&mut self, caster: Entity, gain: i32, duration: u32) {
        let before = self.health.get(caster).map_or(Fixed::ZERO, |pool| pool.hp);
        self.clinkz
            .death_pact_hp
            .retain(|entry| entry.unit != caster);
        self.clinkz.death_pact_hp.push(DeathPactHp {
            unit: caster,
            bonus_hp: gain,
        });
        self.lay_stat_mod(
            caster,
            Mk::state(Ef::CLINKZ_DEATH_PACT, ModFlags::NONE),
            caster,
            Ab::DEATH_PACT,
            duration,
        );
        let new_hp = if self.has_effect(caster, Ef::ICE_BLAST) {
            before
        } else {
            before + Fixed::from_int(gain)
        };
        self.set_death_pact_health(caster, new_hp);
    }

    pub fn end_death_pact(&mut self, unit: Entity) {
        self.clinkz.death_pact_hp.retain(|entry| entry.unit != unit);
        let before = self.health.get(unit).map_or(Fixed::ZERO, |pool| pool.hp);
        self.ensure_stats(unit);
        self.set_death_pact_health(unit, before);
    }

    fn set_death_pact_health(&mut self, unit: Entity, amount: Fixed) {
        if let (Some(stats), Some(pool)) = (self.stats.get(unit), self.health.get_mut(unit)) {
            pool.hp = amount.min(stats.max_hp);
        }
    }

    /// D (Shard) — Burning Barrage: channeled volley of 6 piercing arrows applying attack modifiers.
    pub fn cast_burning_barrage(&mut self, cast: CastCx) -> CastResult {
        let c = cast.caster;
        if !self.has_shard(c) {
            return None;
        }
        let (from, to, _side) = self.point_aimed(cast)?;
        let d = &CLINKZ_BURNING_BARRAGE;
        let values = &CLINKZ_BURNING_BARRAGE_V;
        let waves = self.lv_int(c, &values.wave_count, 0).clamp(1, 20) as u8;
        let bonus_range = self
            .stats
            .get(c)
            .zip(self.def.get(c))
            .map_or(0, |(stats, Def(unit, _))| {
                (stats.attack_range.to_int() - unit.attack_range).max(0)
            });
        let range = self.lv_int(c, &values.range, 0) + bonus_range;
        let width = self.lv_int(c, &values.projectile_width, 0).max(50);
        let dmg_pct = self.lv_int(c, &values.damage_pct, 0).clamp(1, 200) as u16;
        let chan_ticks = dotaoss_core::ticks_of_ms(d.channel[0].0 as i32);
        let interval = (chan_ticks / u32::from(waves)).max(1) as u16;
        let dir = if to == from {
            let facing = self.facing_of(c);
            point_ahead(from, facing, Fixed::ONE) - from
        } else {
            to - from
        };
        if let Some(tr) = self.transform.get_mut(c) {
            tr.facing = facing_towards(from, from + dir);
        }
        let searing_bonus = Rank::learned(self.carried_level(c, Ab::SEARING_ARROWS))
            .filter(|_| self.ability_auto_cast(c, Ab::SEARING_ARROWS))
            .map_or(0, |rank| {
                self.lv_int(c, &CLINKZ_SEARING_ARROWS_V.damage_bonus, rank.index())
            });
        self.clinkz.barrages.retain(|b| b.caster != c);
        self.clinkz.barrages.push(BarrageChannel {
            caster: c,
            dir,
            waves_left: waves,
            next_wave_in: 1,
            interval,
            range,
            width,
            damage_pct: dmg_pct,
            searing_bonus,
        });
        self.lay_mod(
            c,
            Mk::state(Ef::CLINKZ_BURNING_BARRAGE, ModFlags::NONE),
            c,
            Ab::BURNING_BARRAGE,
            chan_ticks,
        );
        WENT_OFF
    }

    pub fn burning_barrage_holds(&mut self, c: Entity, _tgt: Target) -> bool {
        let Some(idx) = self.clinkz.barrages.iter().position(|b| b.caster == c) else {
            return false;
        };
        if !self.alive(c) {
            self.clinkz.barrages.remove(idx);
            return false;
        }
        let b = &mut self.clinkz.barrages[idx];
        b.next_wave_in = b.next_wave_in.saturating_sub(1);
        if b.next_wave_in == 0 && b.waves_left > 0 {
            b.waves_left -= 1;
            b.next_wave_in = b.interval;
            let snap = *b;
            self.fire_barrage_wave(snap);
        }
        true
    }

    pub fn burning_barrage_ends(&mut self, c: Entity, _tgt: Target) {
        self.clinkz.barrages.retain(|b| b.caster != c);
        self.remove_effect(c, RemovalReason::Replaced, Ef::CLINKZ_BURNING_BARRAGE);
    }

    fn fire_barrage_wave(&mut self, channel: BarrageChannel) {
        if self.clinkz.waves.len() >= MAX_BARRAGE_WAVES {
            return;
        }
        let Some(origin) = self.pos(channel.caster) else {
            return;
        };
        let wire_id = self.alloc_zone_id();
        self.clinkz.waves.push(BarrageWave {
            wire_id,
            channel,
            origin,
            position: origin,
            end: point_along(origin, origin + channel.dir, r::units(channel.range)),
            hit: Vec::new(),
        });
    }

    fn tick_barrage_wave(&mut self, wave: &mut BarrageWave) -> bool {
        let channel = wave.channel;
        let Some(side) = self.team.get(channel.caster).copied() else {
            return false;
        };
        let speed = r::units(dotaoss_data::measured::BURNING_BARRAGE_WAVE_SPEED);
        let next = move_towards(wave.position, wave.end, per_tick(speed));
        let width = self.ability_reach(channel.caster, Ab::BURNING_BARRAGE, channel.width);
        let targets: Vec<_> = self
            .entities
            .iter()
            .filter(|&target| {
                !wave.hit.contains(&target)
                    && self.valid_area_enemy(side, target, true)
                    && self.attack_open_from_position(target, wave.origin)
                    && self.swept_hit(target, wave.position, next, width)
            })
            .collect();
        for target in targets {
            wave.hit.push(target);
            self.perform_instant_attack(InstantAttackSpec {
                damage_scale_bp: channel.damage_pct.saturating_mul(100),
                can_miss: false,
                true_strike: true,
                roll_damage: true,
                ..InstantAttackSpec::with_procs(
                    channel.caster,
                    target,
                    dotaoss_core::Credit::Attack,
                )
            });
            if channel.searing_bonus > 0 && self.alive(target) {
                let searing =
                    Damage::from(channel.searing_bonus).ratio(i64::from(channel.damage_pct), 100);
                self.push_spell_damage(
                    Some(channel.caster),
                    Ab::SEARING_ARROWS,
                    target,
                    searing,
                    DamageKind::Physical,
                );
            }
        }
        wave.position = next;
        next != wave.end
    }

    pub fn swept_hit(&self, target: Entity, from: Vec2, to: Vec2, radius: Fixed) -> bool {
        let bound = self.hull.get(target).map_or(Fixed::ZERO, |hull| hull.bound);
        self.pos(target).is_some_and(|pos| {
            segment_distance_squared(pos, from, to) <= (radius + bound).squared_raw()
        })
    }

    /// F (Scepter) — Burning Army: spawns a line of 6 fiery Skeleton Archers.
    pub fn cast_burning_army(&mut self, cast: CastCx) -> CastResult {
        let (c, tgt) = (cast.caster, cast.target);
        if !self.has_scepter(c) || self.clinkz.armies.len() >= MAX_BURNING_ARMIES {
            return None;
        }
        let aim = match tgt {
            Target::Vector { start, .. } => Target::Pos(start),
            _ => tgt,
        };
        let (from, to, _side) = self.validate_point_cast(c, Ab::BURNING_ARMY, aim, None)?;
        let d = &CLINKZ_BURNING_ARMY_V;
        let count = self.lv_int(c, &d.count, 0).clamp(1, 12) as u8;
        let range = self.lv_int(c, &d.range, 0).max(100);
        let interval = self.lv_ticks(c, &d.spawn_interval, 0).max(1) as u16;
        let rank = self.carried_level(c, Ab::SKELETON_WALK).checked_sub(1);
        if self.drafted_kits.enabled && rank.is_none() {
            return None;
        }
        let ww_lvl = rank.map_or(0, usize::from).min(2);
        let dur = self.lv_ticks(c, &CLINKZ_WIND_WALK_V.skeleton_duration, ww_lvl);
        let hits = self
            .lv_int(c, &CLINKZ_WIND_WALK_V.skeleton_health, ww_lvl)
            .max(1) as u16;
        let dir = match tgt {
            Target::Vector { end, .. } if end != to => end - to,
            _ if to != from => to - from,
            _ => {
                let facing = self.facing_of(c);
                point_ahead(to, facing, Fixed::ONE) - to
            }
        };
        self.clinkz.armies.push(BurningArmySpawn {
            owner: c,
            origin: to,
            dir,
            spawned: 0,
            total: count,
            range,
            next_in: 1,
            interval,
            duration: dur,
            hits,
        });
        WENT_OFF
    }

    /// R — Skeleton Walk: grants invisibility and movement speed, spawning Skeleton Archers on break.
    pub fn cast_skeleton_walk(&mut self, cast: CastCx) -> CastResult {
        let (c, lvl) = (cast.caster, cast.level);
        if !self.alive(c) {
            return None;
        }
        if self.has_effect(c, Ef::CLINKZ_WIND_WALK) {
            self.break_skeleton_walk(c);
        }
        let d = &CLINKZ_WIND_WALK_V;
        let dur = self.lv_ticks(c, &d.duration, lvl);
        let fade = self.lv_ticks(c, &d.fade_time, lvl);
        self.clinkz.walk_fades.retain(|&(unit, _)| unit != c);
        self.clinkz.walk_fades.push((c, self.tick + fade));
        self.lay_stat_mod(
            c,
            self.laid_mod(Ef::CLINKZ_WIND_WALK, c, lvl),
            c,
            Ab::SKELETON_WALK,
            dur,
        );
        WENT_OFF
    }

    /// Breaks Skeleton Walk invisibility (on attack or cast) and spawns Skeleton Archers around `c`.
    pub fn break_skeleton_walk(&mut self, c: Entity) {
        let had = self.remove_effect(c, RemovalReason::Consumed, Ef::CLINKZ_WIND_WALK);
        if had == 0 || !self.alive(c) {
            return;
        }
        self.end_skeleton_walk(c);
    }

    pub fn end_skeleton_walk(&mut self, c: Entity) {
        self.clinkz.walk_fades.retain(|&(unit, _)| unit != c);
        if !self.alive(c) {
            return;
        }
        self.ensure_stats(c);
        let Some(origin) = self.pos(c) else { return };
        let Some(rank) = self.carried_level(c, Ab::SKELETON_WALK).checked_sub(1) else {
            return;
        };
        let ww_lvl = usize::from(rank).min(2);
        let d = &CLINKZ_WIND_WALK_V;
        let count = self.lv_int(c, &d.skeleton_count, ww_lvl).clamp(1, 10) as u32;
        let offset = r::units(self.lv_int(c, &d.skeleton_offset, ww_lvl));
        let inner_offset = r::units(self.lv_int(c, &d.skeleton_offset_min, ww_lvl));
        let dur = self.lv_ticks(c, &d.skeleton_duration, ww_lvl);
        let hits = self.lv_int(c, &d.skeleton_health, ww_lvl).max(1) as u16;
        // The ring opens due south whichever way Clinkz faces, and past the first pair closes in.
        for i in 0..count {
            let around = Angle {
                brads: SKELETON_RING_START
                    .brads
                    .wrapping_add((i * (1 << u16::BITS) / count) as u16),
            };
            let distance = if i < SKELETON_OUTER_COUNT {
                offset
            } else {
                inner_offset
            };
            self.spawn_skeleton_archer(c, point_ahead(origin, around, distance), dur, hits);
        }
    }

    pub fn searing_multishot(&mut self, by: Entity, on: Entity, bonus_damage: i32) {
        let targets: Vec<_> = self
            .entities
            .iter()
            .filter(|&target| target != on && self.searing_arrow_target(by, target))
            .collect();
        if targets.is_empty() {
            return;
        }
        let index = self
            .rng
            .global(Purpose::DamageRoll)
            .below(targets.len() as u32) as usize;
        let speed = self.stats.get(by).and_then(|stats| stats.projectile_speed);
        self.perform_instant_attack(InstantAttackSpec {
            bonus_flat_damage: bonus_damage,
            roll_damage: true,
            projectile_speed: speed,
            ..InstantAttackSpec::with_procs(by, targets[index], dotaoss_core::Credit::Attack)
        });
    }

    pub fn coordinate_skeleton_archers(&mut self, owner: Entity, target: Entity) {
        for archer in self.skeleton_archers(owner) {
            if self.searing_arrow_target(archer, target) {
                self.target
                    .insert(archer, dotaoss_sim::game::Target(target));
            }
        }
    }

    pub fn on_attack_landed_clinkz(&mut self, by: Entity, on: Entity) {
        if !self.alive(on) {
            return;
        }
        let archer_owner = self.skeleton_archer_owner(by);
        let illusion_owner = self.illusion.get(by).map(|il| il.owner());
        let source = archer_owner.or(illusion_owner).unwrap_or(by);
        let actor = if illusion_owner.is_some() { by } else { source };
        let non_target = self
            .kind
            .get(on)
            .is_some_and(|k| matches!(k, UnitKind::Ward | UnitKind::Courier));
        if !non_target
            && self.passive_active(actor, Ab::INFERNAL_SHRED)
            && self.has_ability_or_innate(actor, Ab::INFERNAL_SHRED)
        {
            let stack_count = if archer_owner.is_some() {
                &CLINKZ_INFERNAL_SHRED_V.skeleton_stacks
            } else {
                &CLINKZ_INFERNAL_SHRED_V.hero_stacks
            };
            let stacks = self.lv_int(actor, stack_count, 0);
            self.apply_infernal_shred(source, on, stacks as u16);
        }
        if !non_target
            && self.foes(by, on)
            && let Some(owner) = archer_owner
            && let Some(rank) = self.carried_level(owner, Ab::SEARING_ARROWS).checked_sub(1)
        {
            let level = usize::from(rank);
            let data = &CLINKZ_SEARING_ARROWS_V;
            let raw = self.lv_int(owner, &data.damage_bonus, level)
                * self.lv_int(owner, &data.skeleton_damage_pct, level);
            let building = self
                .kind
                .get(on)
                .is_some_and(|&kind| dotaoss_core::kind_def(kind).structure);
            let reduction = if building {
                self.lv_int(
                    owner,
                    &CLINKZ_WIND_WALK_V.skeleton_building_damage_reduction,
                    0,
                )
            } else {
                0
            };
            let searing = Damage::from(raw).ratio(i64::from(100 - reduction), 10_000);
            if searing > Damage::ZERO {
                self.push_spell_damage(
                    Some(by),
                    Ab::SEARING_ARROWS,
                    on,
                    searing,
                    DamageKind::Physical,
                );
            }
        }
    }

    fn apply_infernal_shred(&mut self, caster: Entity, target: Entity, add: u16) {
        let d = &CLINKZ_INFERNAL_SHRED_V;
        let max_stacks = self.lv_int(caster, &d.max_armor_piercing_pct, 0).max(1) as u16;
        let dur = self.lv_ticks(caster, &d.duration, 0);
        self.add_modifier_stacks(
            target,
            Some(caster),
            Some(Inflictor::Ability(Ab::INFERNAL_SHRED)),
            Ef::CLINKZ_INFERNAL_SHRED,
            CoreDispel::No,
            add,
            max_stacks,
            StatDelta::ZERO,
            Some(dur),
        );
    }

    #[inline(never)]
    pub fn tick_clinkz(&mut self) {
        self.tick_skeleton_walk_fades();
        retain_state!(self.clinkz.waves, |wave| self.tick_barrage_wave(wave));
        retain_state!(self.clinkz.armies, |army| self.tick_burning_army(army));
    }

    fn tick_skeleton_walk_fades(&mut self) {
        let fades: Vec<_> = self
            .clinkz
            .walk_fades
            .extract_if(.., |&mut (_, until)| self.tick >= until)
            .collect();
        for (unit, _) in fades {
            if let Some(mods) = self.modifiers.get_mut(unit)
                && let Some(held) = mods
                    .iter_mut()
                    .find(|held| held.kind.effect_id() == Ef::CLINKZ_WIND_WALK)
                && let Mk::StatMod { flags, .. } = &mut held.kind
            {
                *flags = flags.and(ModFlags::INVISIBLE).and(ModFlags::PHASED);
                self.ensure_stats(unit);
            }
        }
    }

    fn tick_burning_army(&mut self, army: &mut BurningArmySpawn) -> bool {
        if !self.entities.contains(army.owner) {
            return false;
        }
        army.next_in = army.next_in.saturating_sub(1);
        if army.next_in == 0 {
            let step = army.range * i32::from(army.spawned)
                / i32::from(army.total.saturating_sub(1).max(1));
            let pos = point_along(army.origin, army.origin + army.dir, r::units(step));
            self.spawn_skeleton_archer(army.owner, pos, army.duration, army.hits);
            army.spawned += 1;
            army.next_in = army.interval;
        }
        army.spawned < army.total
    }

    /// Cleans up Clinkz runtime state on death, reincarnation, reset, or despawn.
    #[inline(never)]
    pub fn teardown_clinkz(&mut self, entity: Entity, full: bool) {
        self.clinkz.barrages.retain(|b| b.caster != entity);
        self.clinkz.walk_fades.retain(|&(unit, _)| unit != entity);
        self.clinkz.death_pact_hp.retain(|e| e.unit != entity);
        if full {
            self.clinkz.armies.retain(|a| a.owner != entity);
            self.clinkz
                .waves
                .retain(|wave| wave.channel.caster != entity);
        }
    }
}
