//! Dark Seer (`npc_dota_hero_dark_seer`) abilities: Vacuum, Ion Shell, Surge,
//! Normal Punch (Scepter), Aggrandize (innate), and Wall of Replica.

use bota_core::heroes::dark_seer::{
    AGGRANDIZE_DATA, ION_SHELL_DATA, NORMAL_PUNCH_DATA, SURGE_DATA, VACUUM_DATA,
    WALL_OF_REPLICA_DATA,
};
use bota_core::{
    Dispel as CoreDispel, ItemPotency, ModFlags, ModifierKind as Mk, StatDelta, clamp_to_map,
    isqrt64, move_towards, point_ahead, rules, segment_distance_squared,
};
use bota_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target, Vec2,
};

use crate::engine::Entity;
use crate::game::{
    CooldownAdjust, GroundZone, IllusionLifetime, IllusionSpec, MAX_DARK_SEER_ILLUSIONS_PER_OWNER,
    MAX_PENDING_PUNCH_ILLUSIONS, MAX_PUNCH_SAMPLES, MAX_PUNCH_TRAILS, MAX_SURGE_TRAILS,
    MAX_VACUUM_PULLS, MAX_WALLS, MAX_WALLS_PER_OWNER, PendingPunchIllusion, PunchSample,
    PunchTrail, RemovalReason, ReplicaWall, SurgeTrail, VacuumPull, World,
};

/// Half-thickness of Wall of Replica collision band in world units.
const WALL_HALF_THICKNESS: i32 = 50;

/// Distance traveled between Aghanim's Shard Surge trail puddles.
const SURGE_TRAIL_STEP: i32 = 120;

impl World {
    /// Innate — Aggrandize: restores `heal_pct`% (`8.5% + 1.5% * hero_level`) of max HP and max
    /// Mana whenever a living, unbroken hero holding `AbilityId::AGGRANDIZE` levels up.
    pub(crate) fn on_level_up_dark_seer(&mut self, unit: Entity) {
        if !self.has_ability_or_innate(unit, Ab::AGGRANDIZE)
            || !self.alive(unit)
            || self.broken(unit)
            || self.wears_illusion(unit)
        {
            return;
        }
        self.refresh_stats_of(unit);
        let pct_milli = self.ab_val(unit, AGGRANDIZE_DATA, "heal_pct", 0).0;
        if pct_milli <= 0 {
            return;
        }
        let (max_hp, max_mp) = self
            .stats
            .get(unit)
            .map_or((Fixed::ZERO, Fixed::ZERO), |s| (s.max_hp, s.max_mana));
        let hp_restore = Fixed {
            raw: (i64::from(max_hp.raw) * i64::from(pct_milli) / 100_000) as i32,
        };
        if hp_restore > Fixed::ZERO {
            let healed = super::restoration::heal(
                unit,
                hp_restore,
                None,
                &self.stats,
                &mut self.health,
                &mut self.modifiers,
            );
            if healed > Fixed::ZERO {
                self.tell_healed(
                    (unit, Inflictor::Ability(Ab::AGGRANDIZE)),
                    unit,
                    healed.to_int(),
                    0,
                );
            }
        }
        let mp_restore = Fixed {
            raw: (i64::from(max_mp.raw) * i64::from(pct_milli) / 100_000) as i32,
        };
        if mp_restore > Fixed::ZERO
            && let Some(mp) = self.mana.get_mut(unit)
        {
            mp.mana = (mp.mana + mp_restore).min(max_mp);
        }
    }

    /// Q — Vacuum: pulls non-BKB enemies to the target center over `duration`, destroys trees
    /// within `radius_tree`, and deals Magical damage (hits BKB'd enemies mitigated by MR).
    pub(crate) fn cast_vacuum(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        let Some((_, to, _)) = self.validate_point_cast(caster, Ab::VACUUM, target, None) else {
            return false;
        };
        let radius = self.ab_int(caster, VACUUM_DATA, "radius", level);
        let duration = self
            .ab_ticks(caster, VACUUM_DATA, "duration", level)
            .clamp(1, u32::from(u16::MAX));
        let damage = self.ab_int(caster, VACUUM_DATA, "damage", level);
        let tree_r = self.ab_int(caster, VACUUM_DATA, "radius_tree", level);
        if tree_r > 0 {
            self.fell_trees_along(to, to, tree_r, caster);
        }
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);
        for victim in self.enemy_area_targets(caster, to, radius, true) {
            let immune = self.is_debuff_immune(victim)
                || self.stats.get(victim).is_some_and(|s| s.spell_immune);
            if !immune && self.alive(victim) {
                self.apply_ability_mod(
                    victim,
                    Mk::StatMod {
                        effect: Ef::DARK_SEER_VACUUM,
                        dispel: CoreDispel::Strong,
                        stackable: false,
                        delta: StatDelta::ZERO,
                        flags: ModFlags::STUNNED,
                    },
                    Some(caster),
                    Ab::VACUUM,
                    Some(duration),
                );
                self.dark_seer.pulls.retain(|p| p.victim != victim);
                if self.dark_seer.pulls.len() >= MAX_VACUUM_PULLS {
                    self.dark_seer.pulls.remove(0);
                }
                self.dark_seer.pulls.push(VacuumPull {
                    owner: caster,
                    victim,
                    center: to,
                    remaining_ticks: duration as u16,
                    damage,
                    damage_amp_bp: amp,
                });
                self.forget_walk(victim);
                self.refresh_stats_of(victim);
            } else {
                // Debuff-immune enemies are not pulled, but still take mitigated Magical damage.
                self.push_spell_hit(Some(caster), Ab::VACUUM, victim, damage, Dk::Magical, amp);
            }
        }
        true
    }

    /// W — Ion Shell: places a periodic damaging aura on an allied or enemy hero/creep.
    /// With L25 Right talent, holds 2 charges.
    pub(crate) fn cast_ion_shell(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> Option<CooldownAdjust> {
        let uc = self.validate_unit_cast(caster, Ab::ION_SHELL, target, None, false)?;
        let cd = self.spend_ion_shell_charge(caster, level)?;
        let dps = self.ab_int(caster, ION_SHELL_DATA, "damage_per_second", level);
        let interval = self
            .ab_ticks(caster, ION_SHELL_DATA, "tick_interval", level)
            .max(1) as u16;
        let dur = self
            .ab_ticks(caster, ION_SHELL_DATA, "duration", level)
            .max(1);
        let pulse_dmg = (i64::from(dps) * i64::from(interval) / i64::from(rules::TICKS_PER_SECOND))
            .max(1) as i32;
        self.apply_ability_mod(
            uc.target,
            Mk::Periodic {
                effect: Ef::DARK_SEER_ION_SHELL,
                dispel: CoreDispel::Basic,
                interval_ticks: interval,
                amount: pulse_dmg,
                kind: Dk::Magical,
                is_heal: false,
                lethal: true,
                since: self.tick,
                delta: StatDelta::ZERO,
                flags: ModFlags::NONE,
            },
            Some(caster),
            Ab::ION_SHELL,
            Some(dur),
        );
        self.refresh_stats_of(uc.target);
        Some(cd)
    }

    pub(super) fn spend_ion_shell_charge(
        &mut self,
        caster: Entity,
        level: usize,
    ) -> Option<CooldownAdjust> {
        let charges = self
            .ab_int(caster, ION_SHELL_DATA, "AbilityCharges", level)
            .max(0) as u8;
        if charges == 0 {
            return Some(CooldownAdjust::None);
        }
        let restore = self.ability_cooldown(caster, Ab::ION_SHELL, level as u8 + 1);
        self.spend_ability_charge(caster, Ab::ION_SHELL, charges, restore)
    }

    /// Periodic beat of Ion Shell: damages enemies of `owner` within `radius` of `bearer`,
    /// never damaging `bearer` itself. Hits BKB'd enemies with mitigated Magical damage.
    pub(crate) fn pulse_ion_shell(
        &mut self,
        bearer: Entity,
        owner: Option<Entity>,
        pulse_dmg: i32,
    ) {
        let (Some(caster), Some(center)) = (owner, self.pos(bearer)) else {
            return;
        };
        if !self.alive(bearer) {
            return;
        }
        let lvl = usize::from(self.carried_level(caster, Ab::ION_SHELL).max(1) - 1);
        let radius = self.ab_int(caster, ION_SHELL_DATA, "radius", lvl);
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);
        for victim in self.enemy_area_targets(caster, center, radius, true) {
            if victim == bearer {
                continue;
            }
            self.push_spell_hit(
                Some(caster),
                Ab::ION_SHELL,
                victim,
                pulse_dmg,
                Dk::Magical,
                amp,
            );
        }
    }

    /// E — Surge: grants an allied unit (or allies in 350 AoE with L25 Left talent) unslowable
    /// haste (550 move speed floor) and phased movement. With Aghanim's Shard, leaves a damaging
    /// and slowing trail behind surged units.
    pub(crate) fn cast_surge(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, Ab::SURGE, target, None, false) else {
            return false;
        };
        if self.team.get(uc.target) != self.team.get(caster) {
            return false;
        }
        let dur = self.ab_ticks(caster, SURGE_DATA, "duration", level).max(1);
        let aoe = self.ab_int(caster, SURGE_DATA, "aoe_radius", level);
        let mut allies = if aoe > 0 {
            self.allies_in_radius(caster, uc.to, aoe, true)
        } else {
            vec![uc.target]
        };
        if !allies.contains(&uc.target) {
            allies.push(uc.target);
        }
        let trail_r = self.ab_int(caster, SURGE_DATA, "trail_radius", level);
        let trail_dur = self.ab_ticks(caster, SURGE_DATA, "trail_duration", level);
        let trail_slow = self
            .ab_int(caster, SURGE_DATA, "trail_move_slow", level)
            .abs()
            .clamp(0, 100) as i16;
        let trail_dps = self.ab_int(caster, SURGE_DATA, "trail_damage", level);
        let trail_interval = self
            .ab_ticks(caster, SURGE_DATA, "trail_damage_interval", level)
            .max(1) as u16;
        let trail_pulse_dmg = (i64::from(trail_dps) * i64::from(trail_interval)
            / i64::from(rules::TICKS_PER_SECOND))
        .max(1) as i32;
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);

        for ally in allies {
            self.apply_surge_haste(caster, ally, dur);
            if trail_r > 0
                && trail_dur > 0
                && let Some(pos) = self.pos(ally)
            {
                self.dark_seer.surge_trails.retain(|t| t.unit != ally);
                if self.dark_seer.surge_trails.len() >= MAX_SURGE_TRAILS {
                    self.dark_seer.surge_trails.remove(0);
                }
                self.dark_seer.surge_trails.push(SurgeTrail {
                    owner: caster,
                    team: uc.side,
                    unit: ally,
                    last_pos: pos,
                    dist_accum: Fixed::ZERO,
                    trail_radius: trail_r,
                    trail_duration: trail_dur,
                    trail_slow_pct: trail_slow,
                    trail_pulse_dmg,
                    trail_interval,
                    damage_amp_bp: amp,
                    remaining_ticks: dur.min(u32::from(u16::MAX)) as u16,
                });
            }
        }
        true
    }

    fn apply_surge_haste(&mut self, caster: Entity, ally: Entity, dur: u32) {
        self.apply_ability_mod(
            ally,
            Mk::StatMod {
                effect: Ef::DARK_SEER_SURGE,
                dispel: CoreDispel::Basic,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::PHASED.and(ModFlags::UNSLOWABLE),
            },
            Some(caster),
            Ab::SURGE,
            Some(dur),
        );
        self.refresh_stats_of(ally);
    }

    /// Returns recent travel distance (in `Fixed` world units) for Normal Punch charging.
    fn normal_punch_recent_distance(&self, unit: Entity) -> Fixed {
        let recent_ticks = self
            .ab_ticks(unit, NORMAL_PUNCH_DATA, "recent_duration", 0)
            .max(1);
        let cutoff = self.tick.saturating_sub(recent_ticks);
        self.dark_seer
            .punch_trails
            .iter()
            .find(|t| t.unit == unit)
            .map_or(Fixed::ZERO, |t| {
                let raw = t
                    .samples
                    .iter()
                    .filter(|s| s.tick >= cutoff)
                    .fold(0i64, |acc, s| acc.saturating_add(i64::from(s.dist.raw)));
                Fixed {
                    raw: raw.clamp(0, i64::from(i32::MAX)) as i32,
                }
            })
    }

    /// Whether `by` has a charged, off-cooldown Normal Punch ready against `on` (grants True Strike).
    pub(crate) fn normal_punch_ready(&self, by: Entity, on: Entity) -> bool {
        if self.carried_level(by, Ab::NORMAL_PUNCH) == 0
            || self.broken(by)
            || self.wears_illusion(by)
            || !self.alive(by)
            || !self.alive(on)
            || !self.is_real_hero(on)
            || !self.foes(by, on)
        {
            return false;
        }
        let off_cd = self.abilities.get(by).is_some_and(|book| {
            book.slots
                .iter()
                .any(|s| s.id == Ab::NORMAL_PUNCH && s.level > 0 && s.cooldown == 0)
        });
        off_cd && self.normal_punch_recent_distance(by) > Fixed::ZERO
    }

    /// D — Normal Punch (Scepter-granted passive): triggers on attacking an enemy hero after
    /// travelling distance in the last 3s, dealing bonus Magical damage, stunning & knocking back
    /// non-BKB targets, and spawning a delayed illusion of the target.
    pub(crate) fn on_attack_landed_dark_seer(&mut self, by: Entity, on: Entity) {
        if !self.normal_punch_ready(by, on) {
            return;
        }
        let dist = self.normal_punch_recent_distance(by);
        let max_dist = rules::units(self.ab_int(by, NORMAL_PUNCH_DATA, "max_distance", 0).max(1));
        let charge_bp = (i64::from(dist.min(max_dist).raw) * 10_000 / i64::from(max_dist.raw))
            .clamp(0, 10_000) as i32;
        let max_dmg = self.ab_int(by, NORMAL_PUNCH_DATA, "max_damage", 0);
        let dmg = (i64::from(max_dmg) * i64::from(charge_bp) / 10_000).max(1) as i32;
        let max_stun = self.ab_ticks(by, NORMAL_PUNCH_DATA, "max_stun", 0);
        let stun_ticks = ((u64::from(max_stun) * charge_bp as u64) / 10_000).max(1) as u32;
        let max_kb = self.ab_int(by, NORMAL_PUNCH_DATA, "knockback_distance", 0);
        let kb_dist = (i64::from(max_kb) * i64::from(charge_bp) / 10_000).max(50) as i32;
        let ill_dur = self
            .ab_ticks(by, NORMAL_PUNCH_DATA, "illusion_duration", 0)
            .max(1);
        let ill_delay = self
            .ab_ticks(by, NORMAL_PUNCH_DATA, "normal_punch_illusion_delay", 0)
            .min(u32::from(u16::MAX)) as u16;
        let eff_pct = self
            .ab_int(by, NORMAL_PUNCH_DATA, "replica_effectiveness", 0)
            .clamp(1, 200);
        let amp = self.outgoing_spell_amp_bp(Some(by), Dk::Magical);

        self.push_spell_hit(Some(by), Ab::NORMAL_PUNCH, on, dmg, Dk::Magical, amp);
        self.knock_back_with_normal_punch(by, on, stun_ticks, kb_dist);
        if let Some(vpos) = self.pos(on) {
            if self.dark_seer.pending_illusions.len() >= MAX_PENDING_PUNCH_ILLUSIONS {
                self.dark_seer.pending_illusions.remove(0);
            }
            self.dark_seer.pending_illusions.push(PendingPunchIllusion {
                owner: by,
                victim: on,
                spawn_pos: vpos,
                delay_ticks: ill_delay.max(1),
                illusion_duration: ill_dur,
                dealt_bp: eff_pct * 100,
                taken_bp: 20_000,
            });
        }
        let cd = self.ability_cooldown(by, Ab::NORMAL_PUNCH, 1);
        if let Some(book) = self.abilities.get_mut(by)
            && let Some(slot) = book.slots.iter_mut().find(|s| s.id == Ab::NORMAL_PUNCH)
        {
            slot.cooldown = cd;
        }
        if let Some(trail) = self
            .dark_seer
            .punch_trails
            .iter_mut()
            .find(|t| t.unit == by)
        {
            trail.samples.clear();
        }
    }

    fn knock_back_with_normal_punch(
        &mut self,
        by: Entity,
        on: Entity,
        stun_ticks: u32,
        kb_dist: i32,
    ) {
        if self.alive(on)
            && !self.is_debuff_immune(on)
            && !self.stats.get(on).is_some_and(|s| s.spell_immune)
        {
            self.apply_ability_mod(
                on,
                Mk::StatMod {
                    effect: Ef::DARK_SEER_NORMAL_PUNCH_STUN,
                    dispel: CoreDispel::Strong,
                    stackable: false,
                    delta: StatDelta::ZERO,
                    flags: ModFlags::STUNNED,
                },
                Some(by),
                Ab::NORMAL_PUNCH,
                Some(stun_ticks),
            );
            self.refresh_stats_of(on);
            if let Some(from) = self.pos(by) {
                self.push_unit_away(by, on, Ab::NORMAL_PUNCH, from, kb_dist, 9);
            }
        }
    }

    /// R — Wall of Replica: raises a wall perpendicular to the cast line that slows and damages
    /// enemy heroes crossing it and spawns illusions of them under the caster's control.
    pub(crate) fn cast_wall_of_replica(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some((from, to, side)) =
            self.validate_point_cast(caster, Ab::WALL_OF_REPLICA, target, None)
        else {
            return false;
        };
        let (start, end) = self.replica_wall_endpoints(caster, level, from, to);
        let duration = self
            .ab_ticks(caster, WALL_OF_REPLICA_DATA, "duration", level)
            .max(1);
        let out_pct = 100
            + self.ab_int(
                caster,
                WALL_OF_REPLICA_DATA,
                "replica_damage_outgoing",
                level,
            );
        let in_pct = 100
            + self.ab_int(
                caster,
                WALL_OF_REPLICA_DATA,
                "replica_damage_incoming",
                level,
            );
        let slow_pct = self
            .ab_int(caster, WALL_OF_REPLICA_DATA, "movement_slow", level)
            .clamp(0, 100) as i16;
        let slow_ticks = self
            .ab_ticks(caster, WALL_OF_REPLICA_DATA, "slow_duration", level)
            .max(1);
        let wall_damage = self.ab_int(caster, WALL_OF_REPLICA_DATA, "wall_damage", level);
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);

        let owned = self
            .dark_seer
            .walls
            .iter()
            .filter(|w| w.owner == caster)
            .count();
        if owned >= MAX_WALLS_PER_OWNER
            && let Some(pos) = self.dark_seer.walls.iter().position(|w| w.owner == caster)
        {
            self.dark_seer.walls.remove(pos);
        }
        if self.dark_seer.walls.len() >= MAX_WALLS {
            self.dark_seer.walls.remove(0);
        }
        self.dark_seer.walls.push(ReplicaWall {
            owner: caster,
            team: side,
            start,
            end,
            remaining_ticks: duration,
            dealt_bp: out_pct.max(1) * 100,
            taken_bp: in_pct.max(1) * 100,
            slow_pct,
            slow_ticks,
            wall_damage,
            damage_amp_bp: amp,
            replicas: Vec::new(),
        });
        true
    }

    fn replica_wall_endpoints(
        &self,
        caster: Entity,
        level: usize,
        from: Vec2,
        to: Vec2,
    ) -> (Vec2, Vec2) {
        let dir = if to == from {
            let facing = self
                .transform
                .get(caster)
                .map_or(Angle::default(), |t| t.facing);
            point_ahead(Vec2::ZERO, facing, Fixed::ONE)
        } else {
            let delta = to - from;
            let len = isqrt64(delta.length_squared()).max(1);
            Vec2 {
                x: Fixed {
                    raw: (i64::from(delta.x.raw) * i64::from(Fixed::ONE.raw) / len) as i32,
                },
                y: Fixed {
                    raw: (i64::from(delta.y.raw) * i64::from(Fixed::ONE.raw) / len) as i32,
                },
            }
        };
        // Perpendicular unit vector (-dy, dx).
        let perp = Vec2 {
            x: Fixed { raw: -dir.y.raw },
            y: dir.x,
        };
        let base_w = self.ab_int(caster, WALL_OF_REPLICA_DATA, "width", level);
        let mult = self.ab_int(
            caster,
            WALL_OF_REPLICA_DATA,
            "scepter_length_multiplier",
            level,
        );
        let full_w = if mult > 1 { base_w * mult } else { base_w };
        let half_len = self.widened_of(caster, full_w) / Fixed::from_int(2);
        let half_vec = Vec2 {
            x: Fixed {
                raw: ((i64::from(perp.x.raw) * i64::from(half_len.raw)) >> Fixed::FRAC_BITS) as i32,
            },
            y: Fixed {
                raw: ((i64::from(perp.y.raw) * i64::from(half_len.raw)) >> Fixed::FRAC_BITS) as i32,
            },
        };
        let start = clamp_to_map(to - half_vec);
        let end = clamp_to_map(to + half_vec);
        (start, end)
    }

    /// Per-tick Dark Seer update: Vacuum pulls, Shard Surge trails, Normal Punch travel tracking
    /// & delayed illusions, and Wall of Replica crossings.
    pub(crate) fn tick_dark_seer(&mut self) {
        self.tick_vacuum_pulls();
        self.tick_surge_trails();
        self.tick_normal_punch_trails();
        self.tick_pending_punch_illusions();
        self.tick_replica_walls();
        let mut ills = std::mem::take(&mut self.dark_seer.owned_illusions);
        ills.retain(|&(_, ill)| self.alive(ill));
        self.dark_seer.owned_illusions = ills;
    }

    fn tick_vacuum_pulls(&mut self) {
        if self.dark_seer.pulls.is_empty() {
            return;
        }
        let pulls = std::mem::take(&mut self.dark_seer.pulls);
        let mut kept = Vec::with_capacity(pulls.len());
        for mut pull in pulls {
            if pull.remaining_ticks == 0 || !self.alive(pull.victim) {
                continue;
            }
            if let Some(pos) = self.pos(pull.victim) {
                let delta = pull.center - pos;
                let dist = isqrt64(delta.length_squared());
                let step_raw = (dist / i64::from(pull.remaining_ticks)).max(0) as i32;
                let next = if pull.remaining_ticks == 1 || step_raw <= 0 {
                    self.resolve_landing_for(pull.victim, pull.center).at
                } else {
                    clamp_to_map(move_towards(pos, pull.center, Fixed { raw: step_raw }))
                };
                if let Some(t) = self.transform.get_mut(pull.victim) {
                    t.pos = next;
                }
                self.forget_walk(pull.victim);
            }
            pull.remaining_ticks -= 1;
            if pull.remaining_ticks > 0 {
                kept.push(pull);
            } else if pull.damage > 0 && self.alive(pull.victim) {
                self.push_spell_hit(
                    Some(pull.owner),
                    Ab::VACUUM,
                    pull.victim,
                    pull.damage,
                    Dk::Magical,
                    pull.damage_amp_bp,
                );
            }
        }
        self.dark_seer.pulls = kept;
    }

    fn tick_surge_trails(&mut self) {
        if self.dark_seer.surge_trails.is_empty() {
            return;
        }
        let trails = std::mem::take(&mut self.dark_seer.surge_trails);
        let mut kept = Vec::with_capacity(trails.len());
        let step_thresh = rules::units(SURGE_TRAIL_STEP);
        for mut tr in trails {
            if tr.remaining_ticks == 0 || !self.alive(tr.unit) {
                continue;
            }
            let still_surged = self.modifiers.get(tr.unit).is_some_and(|m| {
                m.active()
                    .any(|h| h.kind.effect_id() == Ef::DARK_SEER_SURGE)
            });
            if !still_surged {
                continue;
            }
            if let Some(cur) = self.pos(tr.unit) {
                let moved = Fixed {
                    raw: isqrt64((cur - tr.last_pos).length_squared()) as i32,
                };
                tr.last_pos = cur;
                tr.dist_accum += moved;
                if tr.dist_accum >= step_thresh {
                    tr.dist_accum = Fixed::ZERO;
                    let slow = Mk::StatMod {
                        effect: Ef::DARK_SEER_SURGE_TRAIL,
                        dispel: CoreDispel::Basic,
                        stackable: false,
                        delta: StatDelta {
                            move_speed_pct: -tr.trail_slow_pct,
                            ..StatDelta::ZERO
                        },
                        flags: ModFlags::NONE,
                    };
                    self.spawn_ground_zone(GroundZone {
                        owner: tr.owner,
                        team: tr.team,
                        ability: Ab::SURGE,
                        center: cur,
                        radius: tr.trail_radius,
                        remaining_ticks: tr.trail_duration,
                        interval_ticks: tr.trail_interval,
                        next_tick_in: 1,
                        damage: tr.trail_pulse_dmg,
                        damage_kind: Dk::Magical,
                        damage_amp_bp: tr.damage_amp_bp,
                        is_heal: false,
                        affect_enemies: true,
                        affect_allies: false,
                        pierces_bkb: false,
                        heroes_only: false,
                        modifier: Some(slow),
                        modifier_ticks: u32::from(tr.trail_interval) + 3,
                        vision_radius: 0,
                    });
                }
            }
            tr.remaining_ticks -= 1;
            if tr.remaining_ticks > 0 {
                kept.push(tr);
            }
        }
        self.dark_seer.surge_trails = kept;
    }

    fn tick_normal_punch_trails(&mut self) {
        let holders: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&e| {
                self.alive(e)
                    && !self.wears_illusion(e)
                    && self.carried_level(e, Ab::NORMAL_PUNCH) > 0
            })
            .collect();
        self.dark_seer
            .punch_trails
            .retain(|t| holders.contains(&t.unit));
        let cutoff = self.tick.saturating_sub(MAX_PUNCH_SAMPLES as u32);
        for unit in holders {
            let Some(pos) = self.pos(unit) else {
                continue;
            };
            if let Some(trail) = self
                .dark_seer
                .punch_trails
                .iter_mut()
                .find(|t| t.unit == unit)
            {
                let dist = Fixed {
                    raw: isqrt64((pos - trail.last_pos).length_squared()).min(i64::from(i32::MAX))
                        as i32,
                };
                trail.last_pos = pos;
                trail.samples.retain(|s| s.tick >= cutoff);
                if dist > Fixed::ZERO {
                    if trail.samples.len() >= MAX_PUNCH_SAMPLES {
                        trail.samples.remove(0);
                    }
                    trail.samples.push(PunchSample {
                        tick: self.tick,
                        dist,
                    });
                }
            } else if self.dark_seer.punch_trails.len() < MAX_PUNCH_TRAILS {
                self.dark_seer.punch_trails.push(PunchTrail {
                    unit,
                    last_pos: pos,
                    samples: Vec::new(),
                });
            }
        }
    }

    fn tick_pending_punch_illusions(&mut self) {
        if self.dark_seer.pending_illusions.is_empty() {
            return;
        }
        let pending = std::mem::take(&mut self.dark_seer.pending_illusions);
        let mut kept = Vec::with_capacity(pending.len());
        for mut item in pending {
            if item.delay_ticks > 1 {
                item.delay_ticks -= 1;
                kept.push(item);
                continue;
            }
            if self.entities.contains(item.owner) && self.entities.contains(item.victim) {
                self.spawn_dark_seer_replica(
                    item.owner,
                    item.victim,
                    item.spawn_pos,
                    item.illusion_duration,
                    item.dealt_bp,
                    item.taken_bp,
                    Ab::NORMAL_PUNCH,
                );
            }
        }
        self.dark_seer.pending_illusions = kept;
    }

    fn tick_replica_walls(&mut self) {
        if self.dark_seer.walls.is_empty() {
            return;
        }
        let mut walls = std::mem::take(&mut self.dark_seer.walls);
        let mut kept = Vec::with_capacity(walls.len());
        let candidates = self.take_entity_snapshot();
        for mut wall in walls.drain(..) {
            if wall.remaining_ticks == 0 {
                continue;
            }
            wall.replicas.retain(|&(_, ill)| self.alive(ill));
            self.check_replica_wall_crossings(&mut wall, &candidates);
            wall.remaining_ticks -= 1;
            if wall.remaining_ticks > 0 {
                kept.push(wall);
            }
        }
        self.recycle_entity_snapshot(candidates);
        self.dark_seer.walls = kept;
    }

    fn check_replica_wall_crossings(&mut self, wall: &mut ReplicaWall, candidates: &[Entity]) {
        let thickness = rules::units(WALL_HALF_THICKNESS);
        for &e in candidates {
            if !self.is_real_hero(e) || !self.valid_area_enemy(wall.team, e, true) {
                continue;
            }
            let Some(pos) = self.pos(e) else {
                continue;
            };
            let hull = self.hull.get(e).map_or(Fixed::ZERO, |h| h.bound);
            let reach = thickness + hull;
            if segment_distance_squared(pos, wall.start, wall.end) > reach.squared_raw() {
                continue;
            }
            // Wall of Replica has SPELL_IMMUNITY_ENEMIES_YES: slow pierces Debuff Immunity.
            self.apply_ability_mod(
                e,
                Mk::StatMod {
                    effect: Ef::DARK_SEER_WALL_SLOW,
                    dispel: CoreDispel::Basic,
                    stackable: false,
                    delta: StatDelta {
                        move_speed_pct: -wall.slow_pct,
                        ..StatDelta::ZERO
                    },
                    flags: ModFlags::NONE,
                },
                Some(wall.owner),
                Ab::WALL_OF_REPLICA,
                Some(wall.slow_ticks),
            );
            self.refresh_stats_of(e);
            if !wall.replicas.iter().any(|&(v, _)| v == e) {
                if wall.wall_damage > 0 {
                    self.push_spell_hit(
                        Some(wall.owner),
                        Ab::WALL_OF_REPLICA,
                        e,
                        wall.wall_damage,
                        Dk::Magical,
                        wall.damage_amp_bp,
                    );
                }
                if let Some(ill) = self.spawn_dark_seer_replica(
                    wall.owner,
                    e,
                    pos,
                    wall.remaining_ticks,
                    wall.dealt_bp,
                    wall.taken_bp,
                    Ab::WALL_OF_REPLICA,
                ) {
                    wall.replicas.push((e, ill));
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn_dark_seer_replica(
        &mut self,
        owner: Entity,
        victim: Entity,
        pos: Vec2,
        duration: u32,
        dealt_bp: i32,
        taken_bp: i32,
        ability: Ab,
    ) -> Option<Entity> {
        let mut ills = std::mem::take(&mut self.dark_seer.owned_illusions);
        ills.retain(|&(_, ill)| self.alive(ill));
        self.dark_seer.owned_illusions = ills;
        let owned_count = self
            .dark_seer
            .owned_illusions
            .iter()
            .filter(|&&(o, _)| o == owner)
            .count();
        if owned_count >= MAX_DARK_SEER_ILLUSIONS_PER_OWNER
            && let Some(idx) = self
                .dark_seer
                .owned_illusions
                .iter()
                .position(|&(o, _)| o == owner)
        {
            let (_, old_ill) = self.dark_seer.owned_illusions.remove(idx);
            if self.entities.contains(old_ill) {
                self.despawn(old_ill);
            }
        }
        let facing = self
            .transform
            .get(victim)
            .map_or(Angle::default(), |t| t.facing);
        let ill = self.spawn_illusion(IllusionSpec {
            owner,
            template_unit: victim,
            pos,
            facing,
            dealt_bp,
            taken_bp,
            item_potency: ItemPotency::ILLUSION,
            inflictor: Some(Inflictor::Ability(ability)),
            lifetime: IllusionLifetime::OnIllusion(duration.max(1)),
            bounty_override: None,
            copy_hp_mana: false,
        })?;
        self.dark_seer.owned_illusions.push((owner, ill));
        Some(ill)
    }

    /// Cleans up Dark Seer runtime state on death, reincarnation, ResetHero, or despawn.
    pub(crate) fn teardown_dark_seer(&mut self, entity: Entity, full: bool) {
        let mut dropped_victims = Vec::new();
        self.dark_seer.pulls.retain(|p| {
            let drop = p.victim == entity || (full && p.owner == entity);
            if drop {
                dropped_victims.push(p.victim);
            }
            !drop
        });
        for victim in dropped_victims {
            if self.entities.contains(victim) {
                self.remove_modifiers_where(victim, RemovalReason::Teardown, |h| {
                    h.kind.effect_id() == Ef::DARK_SEER_VACUUM
                });
            }
        }
        self.dark_seer
            .surge_trails
            .retain(|t| t.unit != entity && (!full || t.owner != entity));
        self.dark_seer.punch_trails.retain(|t| t.unit != entity);
        self.dark_seer
            .pending_illusions
            .retain(|p| p.owner != entity && (!full || p.victim != entity));
        if full {
            self.dark_seer.walls.retain(|w| w.owner != entity);
            let mut to_despawn = Vec::new();
            self.dark_seer.owned_illusions.retain(|&(o, ill)| {
                if o == entity || ill == entity {
                    if ill != entity {
                        to_despawn.push(ill);
                    }
                    false
                } else {
                    true
                }
            });
            for ill in to_despawn {
                if self.entities.contains(ill) {
                    self.despawn(ill);
                }
            }
        } else {
            self.dark_seer
                .owned_illusions
                .retain(|&(_, ill)| ill != entity);
        }
    }
}
