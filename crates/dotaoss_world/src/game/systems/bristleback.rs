//! Bristleback (`npc_dota_hero_bristleback`) abilities: Viscous Nasal Goo, Quill Spray,
//! Bristleback (passive + Scepter active), Hairball (Shard), Warpath, and Prickly (innate).

use dotaoss_core::{
    Dispel as CoreDispel, ModFlags, ModifierKind as Mk, StatDelta, degrees_to_brads, facing_gap,
    facing_towards, move_towards, per_tick, rules,
};
use dotaoss_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Inflictor, Target, Vec2,
};

use crate::engine::Entity;
use crate::game::{
    BristlebackBarrage, BristlebackCounter, BristlebackHairball, Landed, MAX_BB_BARRAGES,
    MAX_BB_COUNTERS, MAX_HAIRBALLS, MAX_QUILL_WAVES, Modifier, QuillWave, RemovalReason,
    TrackingProjectile, WarpathStack, World,
};
use dotaoss_core::heroes::bristleback::data::{
    BRISTLEBACK_BRISTLEBACK_V as BRISTLEBACK_V, BRISTLEBACK_HAIRBALL_V as HAIRBALL_V,
    BRISTLEBACK_PRICKLY_V as PRICKLY_V, BRISTLEBACK_QUILL_SPRAY_V as QUILL_SPRAY_V,
    BRISTLEBACK_VISCOUS_NASAL_GOO_V as VISCOUS_NASAL_GOO_V, BRISTLEBACK_WARPATH_V as WARPATH_V,
};

/// Half of Bristleback's rear cone in brads (derived from `bristleback_bristleback.back_angle`).
#[inline]
pub(crate) const fn bristleback_back_half_brads() -> u16 {
    degrees_to_brads(BRISTLEBACK_V.back_angle.first().int())
}

/// Half of Bristleback's side cone in brads (derived from `bristleback_bristleback.side_angle`).
#[inline]
pub(crate) const fn bristleback_side_half_brads() -> u16 {
    degrees_to_brads(BRISTLEBACK_V.side_angle.first().int())
}

/// Half of Prickly's rear/side cone in brads (derived from `bristleback_prickly.angle`).
#[inline]
pub(crate) const fn prickly_half_brads() -> u16 {
    degrees_to_brads(PRICKLY_V.angle.first().int())
}

/// Bounded per-victim cap on independent Quill Spray stack modifiers (exceeds the 500 max-damage
/// cap at every level/talent while guaranteeing Quill Spray can never evict unrelated modifiers).
const MAX_QUILL_STACKS_PER_VICTIM: usize = 20;

/// Returns the opposite facing angle (+180° in brads).
#[inline]
pub(crate) const fn opposite_facing(facing: Angle) -> Angle {
    Angle {
        brads: facing.brads.wrapping_add(32_768),
    }
}

impl World {
    /// Whether `unit` currently has Bristleback's Aghanim's Scepter active barrage enabled
    /// (facing direction locked).
    pub(crate) fn is_bristleback_scepter_active(&self, unit: Entity) -> bool {
        self.modifiers.get(unit).is_some_and(|m| {
            m.active()
                .any(|h| h.kind.effect_id() == Ef::BRISTLEBACK_ACTIVE)
        })
    }

    /// What Prickly adds to what `attacker` does to a `victim` at its sides or behind it, in
    /// thousandths of a percent: 5500 is 5.5 %. A creep is one too (Dota 7.42a, build 7029: at
    /// level 25 a Quill Spray takes 90 off a melee creep behind him, and 76 off one in front).
    /// Whether they are enemies is the caller's to say.
    pub(crate) fn prickly_amp_milli(&self, attacker: Entity, victim: Entity) -> i32 {
        if !self.has_ability_or_innate(attacker, Ab::PRICKLY)
            || !self.passive_active(attacker, Ab::PRICKLY)
            || self.wears_illusion(attacker)
        {
            return 0;
        }
        let (Some(att_t), Some(vic_pos)) = (self.transform.get(attacker), self.pos(victim)) else {
            return 0;
        };
        if att_t.pos == vic_pos {
            return 0;
        }
        let gap_from_rear = facing_gap(
            opposite_facing(att_t.facing),
            facing_towards(att_t.pos, vic_pos),
        );
        if gap_from_rear <= prickly_half_brads() {
            self.lv(attacker, &PRICKLY_V.amp_pct, 0).0.max(0)
        } else {
            0
        }
    }

    /// Q — Viscous Nasal Goo: launches a disjointable homing projectile that applies stacking
    /// armor reduction and movement speed slow on impact (Linken's/Lotus via `spell_hit_impact`).
    pub(crate) fn cast_viscous_nasal_goo(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, Ab::VISCOUS_NASAL_GOO, target, None, false)
        else {
            return false;
        };
        let speed = self.lv_int(caster, &VISCOUS_NASAL_GOO_V.goo_speed, level);
        self.spawn_spell_projectile(
            caster,
            uc.target,
            Ab::VISCOUS_NASAL_GOO,
            speed,
            true,
            0,
            Dk::Magical,
            0,
            None,
            0,
            0,
            false,
            true,
        );
        true
    }

    /// Impact handler for Viscous Nasal Goo projectile (invoked from `spell_hit_impact` after
    /// Linken's/Lotus reflection). Attaches dormantly through BKB per Dota 7.42.
    pub(crate) fn viscous_nasal_goo_impact(&mut self, proj: TrackingProjectile) {
        if !self.alive(proj.target) || self.is_spell_blocked(proj.target, false) {
            return;
        }
        let lvl = usize::from(
            self.carried_level(proj.owner, Ab::VISCOUS_NASAL_GOO)
                .saturating_sub(1),
        );
        self.apply_nasal_goo_stacks(proj.owner, proj.target, lvl, 1);
    }

    /// Applies `count` stacks of Viscous Nasal Goo to `victim` (up to `stack_limit`), refreshing
    /// duration. Base armor & base slow are applied in `stats.rs` when `stacks > 0`.
    /// Attaches dormantly through BKB (excluding only spell-immune couriers / invulnerable units).
    pub(crate) fn apply_nasal_goo_stacks(
        &mut self,
        caster: Entity,
        victim: Entity,
        level: usize,
        count: u16,
    ) {
        if count == 0 || !self.alive(victim) || self.is_spell_blocked(victim, false) {
            return;
        }
        let max_stacks = self
            .lv_int(caster, &VISCOUS_NASAL_GOO_V.stack_limit, level)
            .clamp(1, 255) as u16;
        let duration = self
            .lv_ticks(caster, &VISCOUS_NASAL_GOO_V.goo_duration, level)
            .max(1);
        self.add_modifier_stacks(
            victim,
            Some(caster),
            Some(Inflictor::Ability(Ab::VISCOUS_NASAL_GOO)),
            Ef::BRISTLEBACK_VISCOUS_NASAL_GOO,
            CoreDispel::Basic,
            count,
            max_stacks,
            self.laid_stat(Ef::BRISTLEBACK_VISCOUS_NASAL_GOO, caster, level)
                .delta,
            Some(duration),
        );
    }

    /// W — Quill Spray: a ring of quills whose Physical damage pierces BKB, with an independent
    /// 14s stacking debuff boosting subsequent Quill Spray hits up to `max_damage`.
    pub(crate) fn cast_quill_spray(&mut self, caster: Entity, level: usize) -> bool {
        let Some(pos) = self.alive(caster).then(|| self.pos(caster)).flatten() else {
            return false;
        };
        self.release_quill_wave(caster, level, pos, None, false);
        true
    }

    /// Lets one ring of quills out from `center`. With a `cone` (its middle and half its width)
    /// it only strikes enemies within that: Aghanim's Scepter barrage. A `reflected` one, let out
    /// by Bristleback's own passive, neither steals life nor sets off another.
    fn release_quill_wave(
        &mut self,
        caster: Entity,
        level: usize,
        center: Vec2,
        cone: Option<(Angle, u16)>,
        reflected: bool,
    ) {
        if self.bristleback.waves.len() >= MAX_QUILL_WAVES {
            self.bristleback.waves.remove(0);
        }
        self.bristleback.waves.push(QuillWave {
            owner: caster,
            level: level as u8,
            center,
            cone,
            reflected,
            elapsed: 0,
            struck: Vec::new(),
        });
    }

    /// Moves every ring of quills out at `projectile_speed` and strikes whoever it has come to,
    /// each enemy once: one that leaves the full radius before the ring gets there is missed.
    fn tick_quill_waves(&mut self) {
        let mut waves = std::mem::take(&mut self.bristleback.waves);
        waves.retain_mut(|wave| {
            wave.elapsed += 1;
            let level = usize::from(wave.level);
            let radius = self.lv_aoe(wave.owner, &QUILL_SPRAY_V.radius, level);
            let speed = self.lv_int(wave.owner, &QUILL_SPRAY_V.projectile_speed, level);
            let reached =
                speed.saturating_mul(i32::from(wave.elapsed)) / rules::TICKS_PER_SECOND as i32;
            let mut victims = self.enemy_area_targets(
                wave.owner,
                wave.center,
                crate::game::Radius::fixed(reached.min(radius)),
                true,
            );
            victims.retain(|&victim| {
                !wave.struck.contains(&victim)
                    && wave.cone.is_none_or(|(middle, half_width)| {
                        self.pos(victim).is_some_and(|at| {
                            at == wave.center
                                || facing_gap(middle, facing_towards(wave.center, at)) <= half_width
                        })
                    })
            });
            for victim in victims {
                wave.struck.push(victim);
                self.strike_with_quills(wave.owner, level, victim, wave.reflected);
            }
            reached < radius
        });
        waves.append(&mut self.bristleback.waves);
        self.bristleback.waves = waves;
    }

    /// One spray's quills in `victim`: the damage, more by every stack it holds, and then a stack.
    fn strike_with_quills(
        &mut self,
        caster: Entity,
        level: usize,
        victim: Entity,
        reflected: bool,
    ) {
        let base_dmg = self.lv_int(caster, &QUILL_SPRAY_V.quill_base_damage, level);
        let stack_dmg = self.lv_int(caster, &QUILL_SPRAY_V.quill_stack_damage, level);
        let max_dmg = self.lv_int(caster, &QUILL_SPRAY_V.max_damage, level);
        let stack_ticks = self
            .lv_ticks(caster, &QUILL_SPRAY_V.quill_stack_duration, level)
            .max(1);
        let existing_stacks = self.modifiers.get(victim).map_or(0i32, |m| {
            m.active()
                .filter(|h| h.kind.effect_id() == Ef::BRISTLEBACK_QUILL_SPRAY)
                .count() as i32
        });
        let dmg = base_dmg
            .saturating_add(existing_stacks.saturating_mul(stack_dmg))
            .min(max_dmg);
        let mut hit = crate::game::Hit::spell_damage(
            Some(caster),
            Some(Inflictor::Ability(Ab::QUILL_SPRAY)),
            victim,
            dmg,
            Dk::Physical,
        )
        .with_pierces_immunity(true);
        if reflected {
            hit.reflected = true;
            hit.no_lifesteal = true;
        }
        // At once, for a Hairball's quills to meet the armor its goo has yet to take.
        self.resolve_single_hit_now(hit);
        if self.alive(victim) {
            self.add_quill_spray_stack(caster, victim, stack_ticks);
        }
    }

    fn add_quill_spray_stack(&mut self, caster: Entity, victim: Entity, stack_ticks: u32) {
        // Cap active independent Quill Spray modifiers per victim by evicting the oldest
        // Quill Spray stack when at cap so repeated casts/-wtf can never crowd out other
        // modifiers on the victim.
        let evict = self.modifiers.get(victim).and_then(|mods| {
            let active_count = mods
                .iter()
                .filter(|h| {
                    h.ticks_left != Some(0) && h.kind.effect_id() == Ef::BRISTLEBACK_QUILL_SPRAY
                })
                .count();
            (active_count >= MAX_QUILL_STACKS_PER_VICTIM)
                .then(|| {
                    mods.iter()
                        .enumerate()
                        .filter(|(_, h)| {
                            h.ticks_left != Some(0)
                                && h.kind.effect_id() == Ef::BRISTLEBACK_QUILL_SPRAY
                        })
                        .min_by_key(|(_, h)| h.ticks_left.unwrap_or(u32::MAX))
                        .map(|(idx, _)| idx)
                })
                .flatten()
        });
        if let Some(oldest_idx) = evict {
            self.modifiers.remove_at(victim, oldest_idx);
        }

        self.apply_ability_mod(
            victim,
            Mk::stat_mod_stackable(Ef::BRISTLEBACK_QUILL_SPRAY, StatDelta::ZERO, ModFlags::NONE),
            Some(caster),
            Ab::QUILL_SPRAY,
            Some(stack_ticks),
        );
    }

    /// E (Scepter Active) — Bristleback: turns Bristleback's back toward the target point,
    /// locks facing, slows by 40%, disarms, and fires 5 directional Quill Sprays after 0.5s.
    pub(crate) fn cast_bristleback_scepter(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        if !self.has_scepter(caster) {
            return false;
        }
        let Some((from, to, _)) =
            self.validate_point_cast(caster, Ab::BRISTLEBACK, target, Some(0))
        else {
            return false;
        };
        if to != from
            && let Some(t) = self.transform.get_mut(caster)
        {
            t.facing = opposite_facing(facing_towards(from, to));
        }
        let delay = self
            .lv_ticks(caster, &BRISTLEBACK_V.activation_delay, level)
            .max(1) as u16;
        let num_sprays = self
            .lv_int(caster, &BRISTLEBACK_V.activation_num_quill_sprays, level)
            .clamp(1, 20) as u8;
        let interval = self
            .lv_ticks(caster, &BRISTLEBACK_V.activation_spray_interval, level)
            .max(1) as u16;
        let total_dur = u32::from(delay)
            .saturating_add(u32::from(num_sprays.saturating_sub(1)) * u32::from(interval))
            .saturating_add(1);

        self.begin_bristleback_barrage(caster, level, total_dur);

        self.bristleback.barrages.retain(|b| b.owner != caster);
        if self.bristleback.barrages.len() >= MAX_BB_BARRAGES {
            self.bristleback.barrages.remove(0);
        }
        let half_angle_brads =
            degrees_to_brads(self.lv_int(caster, &BRISTLEBACK_V.activation_angle, level));
        self.bristleback.barrages.push(BristlebackBarrage {
            owner: caster,
            level: level as u8,
            sprays_left: num_sprays,
            interval,
            wait: delay,
            half_angle_brads,
        });
        true
    }

    fn begin_bristleback_barrage(&mut self, caster: Entity, level: usize, total_dur: u32) {
        self.apply_ability_stat_mod(
            caster,
            Mk::stat_mod(
                Ef::BRISTLEBACK_ACTIVE,
                self.laid_stat(Ef::BRISTLEBACK_ACTIVE, caster, level).delta,
                ModFlags::DISARMED,
            ),
            Some(caster),
            Ab::BRISTLEBACK,
            Some(total_dur),
        );
    }

    /// D (Shard) — Hairball: launches a point-targeted projectile that applies 2 Nasal Goo
    /// stacks and 1 Quill Spray wave in an AoE on impact (for each learned parent ability).
    pub(crate) fn cast_hairball(&mut self, caster: Entity, target: Target) -> bool {
        let Some((from, to, side)) = self.validate_point_cast(caster, Ab::HAIRBALL, target, None)
        else {
            return false;
        };
        let speed = self.lv_int(caster, &HAIRBALL_V.projectile_speed, 0).max(1);
        let radius = self.lv_int(caster, &HAIRBALL_V.radius, 0);
        let goo_stacks = self.lv_int(caster, &HAIRBALL_V.goo_stacks, 0).clamp(0, 10) as u8;
        let quill_stacks = self
            .lv_int(caster, &HAIRBALL_V.quill_stacks, 0)
            .clamp(0, 10) as u8;

        if self.bristleback.hairballs.len() >= MAX_HAIRBALLS {
            self.bristleback.hairballs.remove(0);
        }
        self.bristleback.hairballs.push(BristlebackHairball {
            owner: caster,
            team: side,
            pos: from,
            target: to,
            speed_per_tick: per_tick(rules::units(speed)),
            radius,
            goo_stacks,
            quill_stacks,
        });
        true
    }

    /// R — Warpath passive: called whenever a hero casts any non-toggle ability. The Scepter's
    /// barrage gives nothing as it is cast, and a stack with each of its sprays.
    pub(crate) fn on_ability_cast_warpath(&mut self, caster: Entity, ability: Ab) {
        if ability != Ab::BRISTLEBACK {
            self.add_warpath_stack(caster);
        }
    }

    /// Grants a stack of Warpath's attack damage and movement speed (respects Break, ignored on
    /// illusions) for its own time: it renews none of those held, and at the most the oldest
    /// makes room for it.
    fn add_warpath_stack(&mut self, caster: Entity) {
        if !self.alive(caster)
            || !self.passive_active(caster, Ab::WARPATH)
            || self.wears_illusion(caster)
        {
            return;
        }
        let lvl = self.carried_level(caster, Ab::WARPATH);
        if lvl == 0 {
            return;
        }
        let idx = usize::from(lvl - 1);
        let max_stacks = self.warpath_cap(caster, idx);
        let duration = self.lv_ticks(caster, &WARPATH_V.stack_duration, idx).max(1);
        let ends_at = self.tick.saturating_add(duration);
        let warpath = &mut self.bristleback.warpath;
        let held = warpath.iter().filter(|stack| stack.owner == caster).count();
        if held >= usize::from(max_stacks)
            && let Some(oldest) = warpath.iter().position(|stack| stack.owner == caster)
        {
            warpath.remove(oldest);
        }
        warpath.push(WarpathStack {
            owner: caster,
            ends_at,
        });
        self.lay_warpath(caster, idx);
    }

    fn warpath_cap(&self, caster: Entity, level: usize) -> u16 {
        self.lv_int(caster, &WARPATH_V.max_stacks, level)
            .clamp(1, 255) as u16
    }

    /// Shows the stacks `caster` holds in the one buff that bears them, until the last goes.
    fn lay_warpath(&mut self, caster: Entity, level: usize) {
        let (mut stacks, mut last) = (0, self.tick);
        for stack in &self.bristleback.warpath {
            if stack.owner == caster {
                stacks += 1;
                last = last.max(stack.ends_at);
            }
        }
        let buff = Mk::stacks_mod(
            Ef::BRISTLEBACK_WARPATH,
            CoreDispel::No,
            stacks,
            self.warpath_cap(caster, level),
            self.laid_stat(Ef::BRISTLEBACK_WARPATH, caster, level).delta,
        );
        self.put_stat_modifier(
            caster,
            Modifier::from_delta(
                buff,
                Some(caster),
                Some(Inflictor::Ability(Ab::WARPATH)),
                Some(last - self.tick),
            ),
        );
    }

    /// Takes off the stacks whose time is up. The buff itself ends with the last of them.
    fn tick_warpath(&mut self) {
        let now = self.tick;
        let mut lapsed: Vec<Entity> = Vec::new();
        self.bristleback.warpath.retain(|stack| {
            let held = stack.ends_at > now;
            if !held && !lapsed.contains(&stack.owner) {
                lapsed.push(stack.owner);
            }
            held
        });
        for owner in lapsed {
            let holds_more = self
                .bristleback
                .warpath
                .iter()
                .any(|stack| stack.owner == owner);
            if holds_more && let Some(level) = self.learned_rank(owner, Ab::WARPATH) {
                self.lay_warpath(owner, level);
            }
        }
    }

    /// Passive Bristleback rear-damage accumulator: tracks post-mitigation rear damage from
    /// all enemy sources (including towers, excluding HP removal and reflected damage) and
    /// triggers a free reflected Quill Spray at `quill_release_threshold`.
    #[inline(never)]
    pub(crate) fn on_damage_bristleback(&mut self, felt: &[Landed]) {
        for blow in felt {
            if blow.removal || blow.reflected || blow.amount <= 0 {
                continue;
            }
            let victim = blow.target;
            if !self.alive(victim)
                || !self.passive_active(victim, Ab::BRISTLEBACK)
                || self.wears_illusion(victim)
            {
                continue;
            }
            let bb_lvl = self.carried_level(victim, Ab::BRISTLEBACK);
            if bb_lvl == 0 {
                continue;
            }
            let Some(src) = blow.source.filter(|&s| {
                s != victim
                    && self.team.get(s).is_some()
                    && self.team.get(s) != self.team.get(victim)
            }) else {
                continue;
            };
            let (Some(src_pos), Some(vic_t)) = (self.pos(src), self.transform.get(victim).copied())
            else {
                continue;
            };
            if src_pos == vic_t.pos {
                continue;
            }
            let gap_from_rear = facing_gap(
                opposite_facing(vic_t.facing),
                facing_towards(vic_t.pos, src_pos),
            );
            if gap_from_rear > bristleback_back_half_brads() {
                continue;
            }

            let idx = usize::from(bb_lvl - 1);
            let threshold = self
                .lv_int(victim, &BRISTLEBACK_V.quill_release_threshold, idx)
                .max(1);
            let interval = self
                .lv_ticks(victim, &BRISTLEBACK_V.quill_release_interval, idx)
                .max(1);

            let should_trigger =
                self.accumulate_bristleback_damage(victim, blow.health_lost, threshold, interval);

            if should_trigger {
                self.release_passive_quill_spray(victim, vic_t.pos);
            }
        }
    }

    fn release_passive_quill_spray(&mut self, victim: Entity, pos: Vec2) {
        let qs_lvl = self.carried_level(victim, Ab::QUILL_SPRAY);
        if qs_lvl > 0 {
            self.release_quill_wave(victim, usize::from(qs_lvl - 1), pos, None, true);
            self.add_warpath_stack(victim);
        }
    }

    fn accumulate_bristleback_damage(
        &mut self,
        victim: Entity,
        amount: dotaoss_proto::Fixed,
        threshold: i32,
        interval: u32,
    ) -> bool {
        if !self.bristleback.counters.iter().any(|c| c.owner == victim) {
            if self.bristleback.counters.len() >= MAX_BB_COUNTERS {
                self.bristleback.counters.remove(0);
            }
            self.bristleback.counters.push(BristlebackCounter {
                owner: victim,
                rear_damage: dotaoss_proto::Fixed::ZERO,
                next_quill_tick: 0,
            });
        }
        let entry = self
            .bristleback
            .counters
            .iter_mut()
            .find(|c| c.owner == victim)
            .expect("just inserted");
        entry.rear_damage += amount;
        let threshold = dotaoss_proto::Fixed::from_int(threshold);
        if entry.rear_damage >= threshold && self.tick >= entry.next_quill_tick {
            entry.rear_damage -= threshold;
            entry.next_quill_tick = self.tick.saturating_add(interval);
            true
        } else {
            false
        }
    }

    /// Per-tick Bristleback update: queued passive Quill Spray releases, Quill Spray autocast,
    /// Scepter directional Quill Spray barrages, and Shard Hairball projectiles.
    #[inline(never)]
    pub(crate) fn tick_bristleback(&mut self) {
        self.tick_bristleback_counters();
        self.tick_quill_spray_autocast();
        self.tick_bristleback_barrages();
        self.tick_hairballs();
        self.tick_quill_waves();
        self.tick_warpath();
    }

    fn tick_bristleback_counters(&mut self) {
        if self.bristleback.counters.is_empty() {
            return;
        }
        let mut to_release = Vec::new();
        for idx in 0..self.bristleback.counters.len() {
            let owner = self.bristleback.counters[idx].owner;
            if !self.alive(owner)
                || !self.passive_active(owner, Ab::BRISTLEBACK)
                || self.wears_illusion(owner)
            {
                continue;
            }
            let bb_lvl = self.carried_level(owner, Ab::BRISTLEBACK);
            if bb_lvl == 0 {
                continue;
            }
            let lvl_idx = usize::from(bb_lvl - 1);
            let threshold = dotaoss_proto::Fixed::from_int(
                self.lv_int(owner, &BRISTLEBACK_V.quill_release_threshold, lvl_idx)
                    .max(1),
            );
            let interval = self
                .lv_ticks(owner, &BRISTLEBACK_V.quill_release_interval, lvl_idx)
                .max(1);
            let entry = &mut self.bristleback.counters[idx];
            if entry.rear_damage >= threshold && self.tick >= entry.next_quill_tick {
                entry.rear_damage -= threshold;
                entry.next_quill_tick = self.tick.saturating_add(interval);
                if let Some(pos) = self.pos(owner) {
                    to_release.push((owner, pos));
                }
            }
        }
        for (owner, pos) in to_release {
            self.release_passive_quill_spray(owner, pos);
        }
    }

    fn tick_quill_spray_autocast(&mut self) {
        let casters: Vec<(Entity, u8)> = self
            .kit_carrying_heroes()
            .into_iter()
            .filter_map(|hero| {
                if !self.alive(hero) {
                    return None;
                }
                let book = self.abilities.get(hero)?;
                let slot = book.slots.iter().position(|s| {
                    s.id == Ab::QUILL_SPRAY && s.level > 0 && s.auto_cast && s.cooldown == 0
                })?;
                Some((hero, slot as u8))
            })
            .collect();
        for (hero, slot) in casters {
            self.begin_ability(hero, crate::game::BookSlot::new(slot), Target::None);
        }
    }

    fn tick_bristleback_barrages(&mut self) {
        if self.bristleback.barrages.is_empty() {
            return;
        }
        let barrages = std::mem::take(&mut self.bristleback.barrages);
        let mut kept = Vec::with_capacity(barrages.len());
        for mut b in barrages {
            if !self.alive(b.owner) || !self.is_bristleback_scepter_active(b.owner) {
                continue;
            }
            if b.wait > 1 {
                b.wait -= 1;
                kept.push(b);
                continue;
            }
            let qs_carried = self.carried_level(b.owner, Ab::QUILL_SPRAY);
            if qs_carried > 0
                && let Some(t) = self.transform.get(b.owner).copied()
            {
                let rear = opposite_facing(t.facing);
                self.release_quill_wave(
                    b.owner,
                    usize::from(qs_carried - 1),
                    t.pos,
                    Some((rear, b.half_angle_brads)),
                    false,
                );
                self.add_warpath_stack(b.owner);
            }
            b.sprays_left -= 1;
            if b.sprays_left > 0 {
                b.wait = b.interval;
                kept.push(b);
            }
        }
        self.bristleback.barrages = kept;
    }

    fn tick_hairballs(&mut self) {
        if self.bristleback.hairballs.is_empty() {
            return;
        }
        let balls = std::mem::take(&mut self.bristleback.hairballs);
        let mut kept = Vec::with_capacity(balls.len());
        for mut hb in balls {
            let next = move_towards(hb.pos, hb.target, hb.speed_per_tick);
            hb.pos = next;
            if next != hb.target {
                kept.push(hb);
                continue;
            }
            let victims = self.enemy_area_targets(
                hb.owner,
                hb.target,
                crate::game::Radius::aoe(hb.radius),
                true,
            );
            // The quills strike first, through armor the goo has not cut yet (Dota 7.42a, build
            // 7029).
            if let Some(level) = self.learned_rank(hb.owner, Ab::QUILL_SPRAY) {
                for _ in 0..hb.quill_stacks {
                    for &victim in &victims {
                        self.strike_with_quills(hb.owner, level, victim, false);
                    }
                }
            }
            if let Some(level) = self.learned_rank(hb.owner, Ab::VISCOUS_NASAL_GOO) {
                for &victim in &victims {
                    self.apply_nasal_goo_stacks(hb.owner, victim, level, u16::from(hb.goo_stacks));
                }
            }
        }
        self.bristleback.hairballs = kept;
    }

    /// Cleans up all Bristleback state on death, reincarnation, or `ResetHero`.
    #[inline(never)]
    pub(crate) fn teardown_bristleback(&mut self, entity: Entity, full: bool) {
        self.bristleback.counters.retain(|c| c.owner != entity);
        self.bristleback.barrages.retain(|b| b.owner != entity);
        self.bristleback.warpath.retain(|s| s.owner != entity);
        self.remove_modifiers_where(entity, RemovalReason::Teardown, |h| {
            matches!(
                h.kind.effect_id(),
                Ef::BRISTLEBACK_ACTIVE | Ef::BRISTLEBACK_WARPATH
            )
        });
        if full {
            self.bristleback.hairballs.retain(|h| h.owner != entity);
            self.bristleback.waves.retain(|w| w.owner != entity);
        }
    }
}
