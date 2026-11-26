//! Bristleback (`npc_dota_hero_bristleback`) abilities: Viscous Nasal Goo, Quill Spray,
//! Bristleback (passive + Scepter active), Hairball (Shard), Warpath, and Prickly (innate).

use bota_core::heroes::bristleback::{
    BRISTLEBACK_DATA, HAIRBALL_DATA, PRICKLY_DATA, QUILL_SPRAY_DATA, VISCOUS_NASAL_GOO_DATA,
    WARPATH_DATA,
};
use bota_core::{
    Dispel as CoreDispel, ModFlags, ModifierKind as Mk, StatDelta, facing_gap, facing_towards,
    move_towards, per_tick, rules,
};
use bota_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Inflictor, Target, UnitKind, Vec2,
};

use crate::engine::Entity;
use crate::game::{
    BristlebackBarrage, BristlebackCounter, BristlebackHairball, Landed, MAX_BB_BARRAGES,
    MAX_BB_COUNTERS, MAX_HAIRBALLS, RemovalReason, TrackingProjectile, World,
};

/// Half of Bristleback rear 140° cone in brads (`70 * 65536 / 360`).
pub(crate) const BRISTLEBACK_BACK_HALF_BRADS: u16 = 12_743;

/// Half of Bristleback side 220° cone (and Prickly rear/side cone) in brads (`110 * 65536 / 360`).
pub(crate) const BRISTLEBACK_SIDE_HALF_BRADS: u16 = 20_025;

/// Half of Scepter Bristleback directional Quill Spray cone in brads (`45 * 65536 / 360`).
const BRISTLEBACK_SCEPTER_HALF_BRADS: u16 = 8_192;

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

    /// Returns Bristleback's Prickly innate amplification in milli-percent (e.g. `5500` = `5.5%`)
    /// if `attacker` has `AbilityId::PRICKLY`, is not broken/illusion, and `victim` is an enemy
    /// hero located within the `110°` rear/side half-angle behind `attacker`.
    pub(crate) fn prickly_amp_milli(&self, attacker: Entity, victim: Entity) -> i32 {
        if attacker == victim
            || !self.alive(attacker)
            || self.broken(attacker)
            || self.wears_illusion(attacker)
            || !self.foes(attacker, victim)
            || self.kind.get(victim) != Some(&UnitKind::Hero)
            || !self.has_ability_or_innate(attacker, Ab::PRICKLY)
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
        if gap_from_rear <= BRISTLEBACK_SIDE_HALF_BRADS {
            self.ab_val(attacker, PRICKLY_DATA, "amp_pct", 0).0.max(0)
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
        let speed = self.ab_int(caster, VISCOUS_NASAL_GOO_DATA, "goo_speed", level);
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
        let armor_per_stack = self.ab_int(caster, VISCOUS_NASAL_GOO_DATA, "armor_per_stack", level);
        let slow_per_stack =
            self.ab_int(caster, VISCOUS_NASAL_GOO_DATA, "move_slow_per_stack", level);
        let max_stacks = self
            .ab_int(caster, VISCOUS_NASAL_GOO_DATA, "stack_limit", level)
            .clamp(1, 255) as u16;
        let duration = self
            .ab_ticks(caster, VISCOUS_NASAL_GOO_DATA, "goo_duration", level)
            .max(1);
        self.add_modifier_stacks(
            victim,
            Some(caster),
            Some(Inflictor::Ability(Ab::VISCOUS_NASAL_GOO)),
            Ef::BRISTLEBACK_VISCOUS_NASAL_GOO,
            CoreDispel::Basic,
            count,
            max_stacks,
            StatDelta {
                armor_tenths: -(armor_per_stack * 10) as i16,
                move_speed_pct: -(slow_per_stack as i16),
                ..StatDelta::ZERO
            },
            Some(duration),
        );
    }

    /// W — Quill Spray: immediate AoE Physical damage (pierces BKB) with independent 14s
    /// stacking debuff boosting subsequent Quill Spray hits up to `max_damage`.
    pub(crate) fn cast_quill_spray(&mut self, caster: Entity, level: usize) -> bool {
        let Some(pos) = self.alive(caster).then(|| self.pos(caster)).flatten() else {
            return false;
        };
        self.emit_quill_spray_at(caster, level, pos, None, None, false);
        true
    }

    /// Emits one Quill Spray wave centered at `center`. When `cone_rear` is
    /// `Some((rear_facing, half_brads))`, only hits enemies within that directional rear cone
    /// (Aghanim's Scepter barrage). When `reflected` is `true` (passive threshold release),
    /// marks hits as reflected and no-lifesteal so they cannot trigger infinite reflection loops.
    pub(crate) fn emit_quill_spray_at(
        &mut self,
        caster: Entity,
        level: usize,
        center: Vec2,
        radius_override: Option<i32>,
        cone_rear: Option<(Angle, u16)>,
        reflected: bool,
    ) {
        let radius = radius_override
            .unwrap_or_else(|| self.ab_int(caster, QUILL_SPRAY_DATA, "radius", level));
        let base_dmg = self.ab_int(caster, QUILL_SPRAY_DATA, "quill_base_damage", level);
        let stack_dmg = self.ab_int(caster, QUILL_SPRAY_DATA, "quill_stack_damage", level);
        let max_dmg = self.ab_int(caster, QUILL_SPRAY_DATA, "max_damage", level);
        let stack_ticks = self
            .ab_ticks(caster, QUILL_SPRAY_DATA, "quill_stack_duration", level)
            .max(1);
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Physical);

        let victims: Vec<Entity> = self
            .enemies_in_radius(caster, center, radius, true)
            .into_iter()
            .filter(|&e| {
                let Some((rear, half_brads)) = cone_rear else {
                    return true;
                };
                self.pos(e).is_some_and(|p| {
                    p == center || facing_gap(rear, facing_towards(center, p)) <= half_brads
                })
            })
            .collect();

        for victim in victims {
            let existing_stacks = self.modifiers.get(victim).map_or(0i32, |m| {
                m.active()
                    .filter(|h| h.kind.effect_id() == Ef::BRISTLEBACK_QUILL_SPRAY)
                    .count() as i32
            });
            let dmg = base_dmg
                .saturating_add(existing_stacks.saturating_mul(stack_dmg))
                .min(max_dmg);
            let mut hit = crate::game::Hit::spell(
                Some(caster),
                Some(Inflictor::Ability(Ab::QUILL_SPRAY)),
                victim,
                dmg,
                Dk::Physical,
                amp,
            )
            .with_pierces_immunity(true);
            if reflected {
                hit.reflected = true;
                hit.no_lifesteal = true;
            }
            self.hits.push_back(hit);

            self.add_quill_spray_stack(caster, victim, stack_ticks);
        }
    }

    fn add_quill_spray_stack(&mut self, caster: Entity, victim: Entity, stack_ticks: u32) {
        // Cap active independent Quill Spray modifiers per victim by evicting the oldest
        // Quill Spray stack when at cap so repeated casts/-wtf can never crowd out other
        // modifiers on the victim.
        if let Some(mods) = self.modifiers.get_mut(victim) {
            let active_count = mods
                .0
                .iter()
                .filter(|h| {
                    h.ticks_left != Some(0) && h.kind.effect_id() == Ef::BRISTLEBACK_QUILL_SPRAY
                })
                .count();
            if active_count >= MAX_QUILL_STACKS_PER_VICTIM
                && let Some((oldest_idx, _)) = mods
                    .0
                    .iter()
                    .enumerate()
                    .filter(|(_, h)| {
                        h.ticks_left != Some(0) && h.kind.effect_id() == Ef::BRISTLEBACK_QUILL_SPRAY
                    })
                    .min_by_key(|(_, h)| h.ticks_left.unwrap_or(u32::MAX))
            {
                mods.0.remove(oldest_idx);
            }
        }

        self.apply_ability_mod(
            victim,
            Mk::StatMod {
                effect: Ef::BRISTLEBACK_QUILL_SPRAY,
                dispel: CoreDispel::No,
                stackable: true,
                delta: StatDelta::ZERO,
                flags: ModFlags::NONE,
            },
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
            .ab_ticks(caster, BRISTLEBACK_DATA, "activation_delay", level)
            .max(1) as u16;
        let num_sprays = self
            .ab_int(
                caster,
                BRISTLEBACK_DATA,
                "activation_num_quill_sprays",
                level,
            )
            .clamp(1, 20) as u8;
        let interval = self
            .ab_ticks(caster, BRISTLEBACK_DATA, "activation_spray_interval", level)
            .max(1) as u16;
        let total_dur = u32::from(delay)
            .saturating_add(u32::from(num_sprays.saturating_sub(1)) * u32::from(interval))
            .saturating_add(1);

        self.begin_bristleback_barrage(caster, level, total_dur);

        self.bristleback.barrages.retain(|b| b.owner != caster);
        if self.bristleback.barrages.len() >= MAX_BB_BARRAGES {
            self.bristleback.barrages.remove(0);
        }
        self.bristleback.barrages.push(BristlebackBarrage {
            owner: caster,
            level: level as u8,
            sprays_left: num_sprays,
            interval,
            wait: delay,
            half_angle_brads: BRISTLEBACK_SCEPTER_HALF_BRADS,
        });
        true
    }

    fn begin_bristleback_barrage(&mut self, caster: Entity, level: usize, total_dur: u32) {
        let ms_pct = self
            .ab_int(
                caster,
                BRISTLEBACK_DATA,
                "activation_movement_speed_pct",
                level,
            )
            .clamp(-100, 100) as i16;
        self.apply_ability_mod(
            caster,
            Mk::StatMod {
                effect: Ef::BRISTLEBACK_ACTIVE,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta {
                    move_speed_pct: ms_pct,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::DISARMED,
            },
            Some(caster),
            Ab::BRISTLEBACK,
            Some(total_dur),
        );
        self.refresh_stats_of(caster);
    }

    /// D (Shard) — Hairball: launches a point-targeted projectile that applies 2 Nasal Goo
    /// stacks and 1 Quill Spray wave in an AoE on impact (for each learned parent ability).
    pub(crate) fn cast_hairball(&mut self, caster: Entity, target: Target) -> bool {
        let Some((from, to, side)) = self.validate_point_cast(caster, Ab::HAIRBALL, target, None)
        else {
            return false;
        };
        let speed = self
            .ab_int(caster, HAIRBALL_DATA, "projectile_speed", 0)
            .max(1);
        let radius = self.ab_int(caster, HAIRBALL_DATA, "radius", 0);
        let goo_stacks = self
            .ab_int(caster, HAIRBALL_DATA, "goo_stacks", 0)
            .clamp(0, 10) as u8;
        let quill_stacks = self
            .ab_int(caster, HAIRBALL_DATA, "quill_stacks", 0)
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

    /// R — Warpath passive: called whenever a hero casts any non-toggle ability. Grants
    /// stacking attack damage and movement speed (respects Break, ignored on illusions).
    pub(crate) fn on_ability_cast_warpath(&mut self, caster: Entity) {
        if !self.alive(caster) || self.broken(caster) || self.wears_illusion(caster) {
            return;
        }
        let lvl = self.carried_level(caster, Ab::WARPATH);
        if lvl == 0 {
            return;
        }
        let idx = usize::from(lvl - 1);
        let dmg_per_stack = self.ab_int(caster, WARPATH_DATA, "damage_per_stack", idx) as i16;
        let ms_per_stack = self.ab_int(caster, WARPATH_DATA, "move_speed_per_stack", idx) as i16;
        let max_stacks = self
            .ab_int(caster, WARPATH_DATA, "max_stacks", idx)
            .clamp(1, 255) as u16;
        let duration = self
            .ab_ticks(caster, WARPATH_DATA, "stack_duration", idx)
            .max(1);
        self.add_modifier_stacks(
            caster,
            Some(caster),
            Some(Inflictor::Ability(Ab::WARPATH)),
            Ef::BRISTLEBACK_WARPATH,
            CoreDispel::No,
            1,
            max_stacks,
            StatDelta {
                damage: dmg_per_stack,
                move_speed_pct: ms_per_stack,
                ..StatDelta::ZERO
            },
            Some(duration),
        );
    }

    /// Passive Bristleback rear-damage accumulator: tracks post-mitigation rear damage from
    /// all enemy sources (including towers, excluding HP removal and reflected damage) and
    /// triggers a free reflected Quill Spray at `quill_release_threshold`.
    pub(crate) fn on_damage_bristleback(&mut self, felt: &[Landed]) {
        for blow in felt {
            if blow.removal || blow.reflected || blow.amount <= 0 {
                continue;
            }
            let victim = blow.target;
            if !self.alive(victim) || self.broken(victim) || self.wears_illusion(victim) {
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
            if gap_from_rear > BRISTLEBACK_BACK_HALF_BRADS {
                continue;
            }

            let idx = usize::from(bb_lvl - 1);
            let threshold = self
                .ab_int(victim, BRISTLEBACK_DATA, "quill_release_threshold", idx)
                .max(1);
            let interval = self
                .ab_ticks(victim, BRISTLEBACK_DATA, "quill_release_interval", idx)
                .max(1);

            let should_trigger =
                self.accumulate_bristleback_damage(victim, blow.amount, threshold, interval);

            if should_trigger {
                let qs_lvl = self.carried_level(victim, Ab::QUILL_SPRAY);
                if qs_lvl > 0 {
                    self.emit_quill_spray_at(
                        victim,
                        usize::from(qs_lvl - 1),
                        vic_t.pos,
                        None,
                        None,
                        true,
                    );
                }
            }
        }
    }

    fn accumulate_bristleback_damage(
        &mut self,
        victim: Entity,
        amount: i32,
        threshold: i32,
        interval: u32,
    ) -> bool {
        if !self.bristleback.counters.iter().any(|c| c.owner == victim) {
            if self.bristleback.counters.len() >= MAX_BB_COUNTERS {
                self.bristleback.counters.remove(0);
            }
            self.bristleback.counters.push(BristlebackCounter {
                owner: victim,
                rear_damage: 0,
                next_quill_tick: 0,
            });
        }
        let entry = self
            .bristleback
            .counters
            .iter_mut()
            .find(|c| c.owner == victim)
            .expect("just inserted");
        entry.rear_damage = entry.rear_damage.saturating_add(amount);
        if entry.rear_damage >= threshold && self.tick >= entry.next_quill_tick {
            entry.rear_damage -= threshold;
            entry.next_quill_tick = self.tick.saturating_add(interval);
            true
        } else {
            false
        }
    }

    /// Per-tick Bristleback update: Scepter directional Quill Spray barrages and Shard Hairball
    /// projectiles.
    pub(crate) fn tick_bristleback(&mut self) {
        self.tick_bristleback_barrages();
        self.tick_hairballs();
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
                self.emit_quill_spray_at(
                    b.owner,
                    usize::from(qs_carried - 1),
                    t.pos,
                    None,
                    Some((rear, b.half_angle_brads)),
                    false,
                );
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
            let goo_carried = self.carried_level(hb.owner, Ab::VISCOUS_NASAL_GOO);
            let qs_carried = self.carried_level(hb.owner, Ab::QUILL_SPRAY);
            if hb.goo_stacks > 0 && goo_carried > 0 {
                let goo_lvl = usize::from(goo_carried - 1);
                let goo_victims = self.enemies_in_radius(hb.owner, hb.target, hb.radius, true);
                for victim in goo_victims {
                    self.apply_nasal_goo_stacks(
                        hb.owner,
                        victim,
                        goo_lvl,
                        u16::from(hb.goo_stacks),
                    );
                }
            }
            if qs_carried > 0 {
                let qs_lvl = usize::from(qs_carried - 1);
                for _ in 0..hb.quill_stacks {
                    self.emit_quill_spray_at(
                        hb.owner,
                        qs_lvl,
                        hb.target,
                        Some(hb.radius),
                        None,
                        false,
                    );
                }
            }
        }
        self.bristleback.hairballs = kept;
    }

    /// Cleans up all Bristleback state on death, reincarnation, or `ResetHero`.
    pub(crate) fn teardown_bristleback(&mut self, entity: Entity, full: bool) {
        self.bristleback.counters.retain(|c| c.owner != entity);
        self.bristleback.barrages.retain(|b| b.owner != entity);
        self.remove_modifiers_where(entity, RemovalReason::Teardown, |h| {
            matches!(
                h.kind.effect_id(),
                Ef::BRISTLEBACK_ACTIVE | Ef::BRISTLEBACK_WARPATH
            )
        });
        if full {
            self.bristleback.hairballs.retain(|h| h.owner != entity);
        }
    }
}
