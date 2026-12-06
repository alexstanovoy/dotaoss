//! Muerta (`npc_dota_hero_muerta`) abilities: Dead Shot, The Calling, Gunslinger,
//! Spectral Slug (Shard), Pierce the Veil, and Supernatural (innate).

use bota_core::{
    Buff, Dispel as CoreDispel, ModFlags, ModifierKind as Mk, Stat, StatDelta, kind_def,
    point_ahead, rules, segment_distance_squared,
};
use bota_proto::RelocationCause;
use bota_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Target, Team, UnitKind, Vec2,
};

use super::ground_wave::unit_dir_milli;
use super::strike::InstantAttackSpec;
use crate::engine::{Entity, Fnv, Specimen, StateHash};
use crate::game::{
    CooldownAdjust, Dispel, DispelPower, Purpose, RemovalReason, TrackingProjectile, World, wire_id,
};
use bota_core::heroes::muerta::data::{
    MUERTA_DEAD_SHOT_V, MUERTA_GUNSLINGER_V, MUERTA_PIERCE_THE_VEIL_V, MUERTA_SPECTRAL_SLUG_V,
    MUERTA_SUPERNATURAL_V, MUERTA_THE_CALLING_V,
};

const MAX_CALLING_ZONES: usize = 16;
const MAX_RICOCHETS: usize = 16;
const MAX_RICOCHET_HITS: usize = 32;
const MAX_REVENANT_COOLDOWNS: usize = 32;
const REVENANT_HIT_COOLDOWN_TICKS: u16 = 45; // 1.5s per revenant per target

/// Active Dead Shot ricochet wave travelling after primary impact.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct DeadShotRicochet {
    pub owner: Entity,
    pub team: Team,
    pub primary: Entity,
    pub pos: Vec2,
    pub dir_x_milli: i16,
    pub dir_y_milli: i16,
    pub speed_per_tick: Fixed,
    pub distance_left: Fixed,
    pub total_distance: Fixed,
    pub start_radius: i32,
    pub end_radius: i32,
    pub damage: i32,
    pub damage_amp_bp: i32,
    pub fear_ticks: u32,
    pub pierces_heroes: bool,
    pub hit: Vec<Entity>,
}

/// Per-(revenant_idx, target) remaining hit immunity ticks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct RevenantHitCd {
    pub rev: u8,
    pub unit: Entity,
    pub ticks: u16,
}

/// Active The Calling zone with orbiting silencing revenants.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct CallingZone {
    pub owner: Entity,
    pub team: Team,
    pub center: Vec2,
    pub orbit_radius: i32,
    pub hit_radius: i32,
    pub num_revenants: u8,
    pub damage: i32,
    pub damage_amp_bp: i32,
    pub slow_pct: i16,
    pub silence_ticks: u32,
    pub remaining_ticks: u32,
    /// Current orbit angle in brads (0..65536).
    pub angle_brads: u16,
    /// Current angular speed in brads per 1000 ticks.
    pub omega_milli_brads: i32,
    /// Max angular speed in brads per 1000 ticks.
    pub omega_max_milli_brads: i32,
    /// Angular acceleration in brads per 1000 ticks per tick.
    pub accel_milli_brads: i32,
    /// Per-(revenant_idx, target) remaining hit immunity ticks.
    pub hit_cd: Vec<RevenantHitCd>,
}

/// Recorded cast level for an in-flight Dead Shot projectile (preserved across Lotus Orb reflection).
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct DeadShotCastLevel {
    pub missile: Entity,
    pub level: u8,
    pub direction: Option<Vec2>,
}

/// Active Pierce the Veil caster whose physical lifesteal is converted to spell lifesteal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct VeilLifesteal {
    pub caster: Entity,
    pub pct: i32,
}

/// Match-scoped Muerta runtime state; emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen)]
pub struct MuertaState {
    pub ricochets: Vec<DeadShotRicochet>,
    pub calling_zones: Vec<CallingZone>,
    pub dead_shot_levels: Vec<DeadShotCastLevel>,
    pub in_gunslinger: bool,
    pub veil_casters: Vec<VeilLifesteal>,
}

impl MuertaState {
    pub fn is_idle(&self) -> bool {
        let Self {
            ricochets,
            calling_zones,
            dead_shot_levels,
            in_gunslinger,
            veil_casters,
        } = self;
        ricochets.is_empty()
            && calling_zones.is_empty()
            && dead_shot_levels.is_empty()
            && !*in_gunslinger
            && veil_casters.is_empty()
    }
}

impl StateHash for MuertaState {
    fn state_hash(&self, h: &mut Fnv) {
        if self.ricochets.is_empty()
            && self.calling_zones.is_empty()
            && self.dead_shot_levels.is_empty()
            && !self.in_gunslinger
            && self.veil_casters.is_empty()
        {
            return;
        }
        h.u8(0x80);
        self.ricochets.state_hash(h);
        self.calling_zones.state_hash(h);
        self.dead_shot_levels.state_hash(h);
        self.in_gunslinger.state_hash(h);
        self.veil_casters.state_hash(h);
    }
}

impl World {
    pub(crate) fn attack_form_allows_target(&self, attacker: Entity, on: Entity) -> bool {
        (!self.attack_immune(on) || self.can_attack_ethereal(attacker))
            && !(self.structure(on) && self.wears_effect(attacker, Ef::PIERCE_THE_VEIL))
    }

    /// Whether `attacker` can target and hit Ethereal units (active or learned Pierce the Veil).
    pub(crate) fn can_attack_ethereal(&self, attacker: Entity) -> bool {
        self.wears_effect(attacker, Ef::PIERCE_THE_VEIL)
            || (self.carried_level(attacker, Ab::PIERCE_THE_VEIL) > 0
                && !self.broken(attacker)
                && !self.wears_illusion(attacker))
    }

    /// Whether `attacker`'s attack against `target` deals Magical damage instead of Physical.
    /// Structures always take Physical damage.
    pub(crate) fn attack_deals_magical(&self, attacker: Entity, target: Entity) -> bool {
        if self.structure(target) {
            return false;
        }
        self.wears_effect(attacker, Ef::PIERCE_THE_VEIL)
            || ((self.attack_immune(target) || self.attack_immune(attacker))
                && self.can_attack_ethereal(attacker))
    }

    /// Q — Dead Shot: fires a Magical shot at an enemy unit (or a standing tree via `Target::Pos`),
    /// slowing the primary unit and ricocheting behind it to damage enemies and fear heroes.
    /// Supports L25L 2-charge talent and Scepter.
    pub(crate) fn cast_dead_shot(
        &mut self,
        caster: Entity,
        lvl: usize,
        target: Target,
    ) -> Option<CooldownAdjust> {
        let range = self.lv_int(caster, &MUERTA_DEAD_SHOT_V.ability_cast_range, lvl);
        // Proto-compatible tree ricochet: Target::Pos near a standing tree within 150u.
        if let Target::Pos(spot) = target {
            let (from, to, side) =
                self.validate_point_cast(caster, Ab::DEAD_SHOT, Target::Pos(spot), Some(range))?;
            let tree = self.trees.nearest(to, rules::units(150))?;
            let tree_pos = self.trees.spot(tree)?;
            let adjust = self.consume_ability_charge(caster, Ab::DEAD_SHOT)?;
            let damage = self.lv_int(caster, &MUERTA_DEAD_SHOT_V.damage, lvl);
            let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);
            self.fell_tree(tree, caster);
            self.spawn_dead_shot_ricochet(caster, side, caster, from, tree_pos, lvl, damage, amp);
            return Some(adjust);
        }
        let cast = self.validate_unit_cast(caster, Ab::DEAD_SHOT, target, Some(range), false)?;
        let adjust = self.consume_ability_charge(caster, Ab::DEAD_SHOT)?;
        let speed = self.lv_int(caster, &MUERTA_DEAD_SHOT_V.speed, lvl);
        let damage = self.lv_int(caster, &MUERTA_DEAD_SHOT_V.damage, lvl);
        let slow_pct = self.lv_int(caster, &MUERTA_DEAD_SHOT_V.impact_slow_percent, lvl) as i16;
        let slow_ticks = self.lv_ticks(caster, &MUERTA_DEAD_SHOT_V.impact_slow_duration, lvl);
        let slow_mod = Mk::stat_mod(
            Ef::DEAD_SHOT_SLOW,
            StatDelta {
                move_speed_pct: slow_pct,
                ..StatDelta::ZERO
            },
            ModFlags::NONE,
        );
        let missile = self.spawn_spell_projectile(
            caster,
            cast.target,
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
        let direction = bota_core::resolve_vector_cast(target, |_| Some(cast.to))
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
    pub(crate) fn copy_dead_shot_level(&mut self, orig_missile: Entity, new_missile: Entity) {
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

    pub(crate) fn take_dead_shot_aim(
        &mut self,
        missile: Entity,
        owner: Entity,
    ) -> (usize, Option<Vec2>) {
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
            usize::from(self.carried_level(owner, Ab::DEAD_SHOT).max(1) - 1),
            None,
        )
    }

    /// Resolves Dead Shot primary impact (Magical damage hits BKB; slow attaches dormantly
    /// during Debuff Immunity per Dota 7.42) and spawns the ricochet wave away from the caster.
    pub(crate) fn dead_shot_impact(&mut self, missile: Entity, proj: TrackingProjectile) {
        let (lvl, direction) = self.take_dead_shot_aim(missile, proj.owner);
        let crate::game::TrackingPayload::SpellHit {
            damage,
            damage_amp_bp,
            modifier,
            modifier_ticks,
            source_team,
            ..
        } = proj.payload
        else {
            return;
        };
        if self.valid_area_enemy(source_team, proj.target, true) {
            self.push_spell_hit(
                Some(proj.owner),
                Ab::DEAD_SHOT,
                proj.target,
                damage,
                Dk::Magical,
                damage_amp_bp,
            );
            if let Some(mod_kind) = modifier
                && modifier_ticks > 0
            {
                self.apply_ability_stat_mod(
                    proj.target,
                    mod_kind,
                    Some(proj.owner),
                    Ab::DEAD_SHOT,
                    Some(modifier_ticks),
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
            damage_amp_bp,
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
        damage_amp_bp: i32,
    ) {
        let fallback = self
            .transform
            .get(owner)
            .map_or(Angle::default(), |t| t.facing);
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
        let speed_per_tick = bota_core::per_tick(rules::units(speed));
        if self.muerta.ricochets.len() >= MAX_RICOCHETS {
            self.muerta.ricochets.remove(0);
        }
        self.muerta.ricochets.push(DeadShotRicochet {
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
            damage_amp_bp,
            fear_ticks,
            pierces_heroes: pierces,
            hit: Vec::new(),
        });
    }

    /// W — The Calling: summons a slowing ground zone with orbiting revenants that deal
    /// Magical damage and Silence on contact.
    pub(crate) fn cast_the_calling(&mut self, caster: Entity, lvl: usize, target: Target) -> bool {
        let Some((_, to, side)) = self.validate_point_cast(caster, Ab::THE_CALLING, target, None)
        else {
            return false;
        };
        let duration = self.lv_ticks(caster, &MUERTA_THE_CALLING_V.duration, lvl);
        let damage = self.lv_int(caster, &MUERTA_THE_CALLING_V.damage, lvl);
        let orbit_radius = self.lv_int(caster, &MUERTA_THE_CALLING_V.dead_zone_distance, lvl);
        let hit_radius = self.lv_int(caster, &MUERTA_THE_CALLING_V.hit_radius, lvl);
        let num_rev = self
            .lv_int(caster, &MUERTA_THE_CALLING_V.num_revenants, lvl)
            .clamp(1, 16) as u8;
        let slow_pct = self.lv_int(caster, &MUERTA_THE_CALLING_V.aura_movespeed_slow, lvl) as i16;
        let silence_ticks = self.lv_ticks(caster, &MUERTA_THE_CALLING_V.silence_duration, lvl);
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);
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
        if self.muerta.calling_zones.len() >= MAX_CALLING_ZONES {
            self.muerta.calling_zones.remove(0);
        }
        self.muerta.calling_zones.push(CallingZone {
            owner: caster,
            team: side,
            center: to,
            orbit_radius,
            hit_radius,
            num_revenants: num_rev,
            damage,
            damage_amp_bp: amp,
            slow_pct,
            silence_ticks,
            remaining_ticks: duration.max(1),
            angle_brads: 0,
            omega_milli_brads: omega_init,
            omega_max_milli_brads: omega_max,
            accel_milli_brads: accel_per_tick,
            hit_cd: Vec::new(),
        });
        true
    }

    /// E — Gunslinger: toggles the double-shot passive on or off. `auto_cast` is the toggle as
    /// the snapshot shows it (`true` is on), and it starts on (7.36: "toggled on by default").
    pub(crate) fn toggle_gunslinger(&mut self, caster: Entity) -> bool {
        if !self.alive(caster) {
            return false;
        }
        if let Some(book) = self.abilities.get_mut(caster)
            && let Some(slot) = book.slots.iter_mut().find(|s| s.id == Ab::GUNSLINGER)
        {
            slot.auto_cast = !slot.auto_cast;
            return true;
        }
        false
    }

    /// Whether Gunslinger is learned and toggled on for `unit`.
    pub(crate) fn gunslinger_enabled(&self, unit: Entity) -> bool {
        self.abilities.get(unit).is_some_and(|book| {
            book.slots
                .iter()
                .any(|s| s.id == Ab::GUNSLINGER && s.level > 0 && s.auto_cast)
        })
    }

    /// Triggers Muerta's Gunslinger secondary shot when an attack launches.
    /// Respects Break, toggle state, and recursion guard.
    pub(crate) fn maybe_trigger_gunslinger(&mut self, attacker: Entity, primary: Entity) {
        if self.muerta.in_gunslinger
            || !self.alive(attacker)
            || self.broken(attacker)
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
            ..InstantAttackSpec::with_procs(attacker, secondary)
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
    pub(crate) fn cast_spectral_slug(
        &mut self,
        caster: Entity,
        target: Target,
    ) -> Option<CooldownAdjust> {
        if !self.has_shard(caster) {
            return None;
        }
        let cast = self.validate_unit_cast(caster, Ab::SPECTRAL_SLUG, target, None, false)?;
        let adjust = self.consume_ability_charge(caster, Ab::SPECTRAL_SLUG)?;
        let speed = self.lv_int(caster, &MUERTA_SPECTRAL_SLUG_V.projectile_speed, 0);
        let damage = self.lv_int(caster, &MUERTA_SPECTRAL_SLUG_V.damage, 0);
        let dur = self.lv_ticks(caster, &MUERTA_SPECTRAL_SLUG_V.duration, 0);
        let slow_pct = self.lv_int(caster, &MUERTA_SPECTRAL_SLUG_V.slow_pct, 0) as i16;
        let mr_delta =
            self.lv_int(caster, &MUERTA_SPECTRAL_SLUG_V.bonus_spell_damage_pct, 0) as i16;
        let eth_mod = Mk::stat_mod(
            Ef::SPECTRAL_SLUG_ETHEREAL,
            StatDelta {
                move_speed_pct: slow_pct,
                magic_resist_pct: mr_delta,
                ..StatDelta::ZERO
            },
            ModFlags::ETHEREAL,
        );
        self.spawn_spell_projectile(
            caster,
            cast.target,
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
    pub(crate) fn spectral_slug_impact(&mut self, proj: TrackingProjectile) {
        let crate::game::TrackingPayload::SpellHit {
            damage,
            damage_amp_bp,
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
        self.push_spell_hit(
            Some(proj.owner),
            Ab::SPECTRAL_SLUG,
            proj.target,
            damage,
            Dk::Magical,
            damage_amp_bp,
        );
        if let Some(mod_kind) = modifier
            && modifier_ticks > 0
        {
            self.apply_ability_stat_mod(
                proj.target,
                mod_kind,
                Some(proj.owner),
                Ab::SPECTRAL_SLUG,
                Some(modifier_ticks),
            );
        }
        self.spectral_slug_knockback(proj);
    }

    /// R — Pierce the Veil: Basic Dispel, attack immunity, phased movement, bonus base attack
    /// damage %, and Magical attack conversion.
    pub(crate) fn cast_pierce_the_veil(&mut self, caster: Entity, lvl: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        self.dispel(caster, Dispel::Debuffs, DispelPower::Basic);
        self.disjoint(caster);
        let dur = self.lv_ticks(caster, &MUERTA_PIERCE_THE_VEIL_V.duration, lvl);
        let transform = self.lv_ticks(caster, &MUERTA_PIERCE_THE_VEIL_V.transform_duration, lvl);
        let total_dur = dur.saturating_add(transform);
        let dmg_pct =
            self.lv_int(caster, &MUERTA_PIERCE_THE_VEIL_V.base_damage_percent, lvl) as i16;
        self.apply_ability_stat_mod(
            caster,
            Mk::stat_mod(
                Ef::PIERCE_THE_VEIL,
                StatDelta {
                    damage_pct: dmg_pct,
                    ..StatDelta::ZERO
                },
                ModFlags::ETHEREAL.and(ModFlags::PHASED),
            ),
            Some(caster),
            Ab::PIERCE_THE_VEIL,
            Some(total_dur),
        );
        let pct = self.sync_pierce_the_veil_lifesteal(caster, Some(total_dur), -1);
        self.muerta
            .veil_casters
            .retain(|entry| entry.caster != caster);
        self.muerta.veil_casters.push(VeilLifesteal { caster, pct });
        true
    }

    /// Innate — Supernatural: awards permanent spell amp stacks when an enemy hero falls
    /// within `stack_collection_range` (or is killed by the bearer).
    pub(crate) fn on_hero_death_muerta(
        &mut self,
        fall: &crate::game::FallenBody,
        killer: Option<Entity>,
    ) {
        if !self.is_primary_hero(fall.root) {
            return;
        }
        let bearer = fall.root;
        if let Some(modifiers) = self.modifiers.get_mut(bearer) {
            for held in &mut modifiers.0 {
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
                    && !self.broken(u)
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
        let amp_per = self
            .lv_int(bearer, &MUERTA_SUPERNATURAL_V.spell_amp_per_stack, 0)
            .clamp(0, i32::from(i16::MAX)) as i16;
        let prev = self
            .modifiers
            .get(bearer)
            .and_then(|m| {
                m.active().find_map(|h| match h.kind {
                    Mk::Stacks {
                        effect: Ef::SUPERNATURAL_STACKS,
                        stacks,
                        ..
                    } => Some(stacks),
                    _ => None,
                })
            })
            .unwrap_or(0);
        let next = prev.saturating_add(1).min(max_stacks);
        self.apply_ability_stat_mod(
            bearer,
            Mk::Stacks {
                effect: Ef::SUPERNATURAL_STACKS,
                dispel: CoreDispel::No,
                stacks: next,
                max_stacks,
                per_stack: StatDelta {
                    spell_amp_pct: amp_per,
                    ..StatDelta::ZERO
                },
            },
            Some(bearer),
            Ab::SUPERNATURAL,
            None,
        );
    }

    /// Advances Dead Shot ricochets, The Calling zones, and Pierce the Veil lifesteal conversion.
    pub(crate) fn tick_muerta(&mut self) {
        self.tick_dead_shot_ricochets();
        self.tick_calling_zones();
        self.tick_pierce_the_veil_lifesteal();
    }

    fn tick_pierce_the_veil_lifesteal(&mut self) {
        if self.muerta.veil_casters.is_empty() {
            return;
        }
        let casters = std::mem::take(&mut self.muerta.veil_casters);
        let mut kept = Vec::with_capacity(casters.len());
        for entry in casters {
            let caster = entry.caster;
            let remaining = self.modifiers.get(caster).and_then(|mods| {
                mods.active().find_map(|held| {
                    matches!(
                        held.kind,
                        Mk::StatMod {
                            effect: Ef::PIERCE_THE_VEIL,
                            ..
                        }
                    )
                    .then_some(held.ticks_left)
                    .flatten()
                })
            });
            if self.alive(caster) && remaining.is_some() {
                let pct = self.sync_pierce_the_veil_lifesteal(caster, remaining, entry.pct);
                kept.push(VeilLifesteal { caster, pct });
            } else {
                self.remove_stat_modifiers_where(caster, RemovalReason::Expired, |held| {
                    matches!(
                        held.kind,
                        Mk::StatBuff {
                            effect: Ef::PIERCE_THE_VEIL,
                            ..
                        }
                    )
                });
            }
        }
        self.muerta.veil_casters = kept;
    }

    fn sync_pierce_the_veil_lifesteal(
        &mut self,
        caster: Entity,
        duration: Option<u32>,
        prev_pct: i32,
    ) -> i32 {
        let ls_pct = self.stats.get(caster).map_or(0, |s| s.lifesteal_pct.max(0));
        if ls_pct == prev_pct {
            return ls_pct;
        }
        if ls_pct == 0 {
            self.remove_stat_modifiers_where(caster, RemovalReason::Replaced, |held| {
                matches!(
                    held.kind,
                    Mk::StatBuff {
                        effect: Ef::PIERCE_THE_VEIL,
                        ..
                    }
                )
            });
            return 0;
        }
        let buff = crate::game::StatBuff {
            effect: Ef::PIERCE_THE_VEIL,
            buff: Buff::flat(&[(Stat::SpellLifestealPct, ls_pct)]),
            undispellable: true,
        };
        self.apply_ability_stat_mod(caster, buff, Some(caster), Ab::PIERCE_THE_VEIL, duration);
        ls_pct
    }

    fn spectral_slug_knockback(&mut self, proj: TrackingProjectile) {
        let forced_immune = self
            .stats
            .get(proj.target)
            .is_some_and(|s| s.forced_move_immune);
        if !self.blocks_instant_effect(proj.target, false) && !forced_immune {
            let raw_kb = self.lv_int(proj.owner, &MUERTA_SPECTRAL_SLUG_V.knockback_distance, 0);
            let kb_dist = self.scale_knockback_distance(proj.owner, proj.target, raw_kb);
            if kb_dist > 0
                && let (Some(from), Some(at)) = (self.pos(proj.owner), self.pos(proj.target))
            {
                let atk_range = self
                    .stats
                    .get(proj.owner)
                    .map_or(Fixed::ZERO, |s| s.attack_range);
                let bound_sum = self.hull.get(proj.owner).map_or(Fixed::ZERO, |h| h.bound)
                    + self.hull.get(proj.target).map_or(Fixed::ZERO, |h| h.bound);
                let max_center_dist = atk_range + bound_sum;
                let cur_dist = Fixed {
                    raw: bota_core::isqrt64(from.distance_squared(at)) as i32,
                };
                let push_dist =
                    rules::units(kb_dist).min((max_center_dist - cur_dist).max(Fixed::ZERO));
                if push_dist <= Fixed::ZERO {
                    return;
                }
                let fallback = self
                    .transform
                    .get(proj.owner)
                    .map_or(Angle::default(), |t| t.facing);
                let (dx, dy, _) = unit_dir_milli(from, at, fallback);
                let dest = Vec2 {
                    x: Fixed {
                        raw: at.x.raw.saturating_add(
                            (i64::from(push_dist.raw) * i64::from(dx) / 1000) as i32,
                        ),
                    },
                    y: Fixed {
                        raw: at.y.raw.saturating_add(
                            (i64::from(push_dist.raw) * i64::from(dy) / 1000) as i32,
                        ),
                    },
                };
                let landing = self.resolve_landing_for(proj.target, bota_core::clamp_to_map(dest));
                self.place_unit(proj.target, landing.at, RelocationCause::Forced);
                self.forget_walk(proj.target);
            }
        }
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
        fear_mod: Mk,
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
            self.push_spell_hit(
                Some(r.owner),
                Ab::DEAD_SHOT,
                other,
                r.damage,
                Dk::Magical,
                r.damage_amp_bp,
            );
            let is_hero = self.kind.get(other) == Some(&UnitKind::Hero);
            if is_hero {
                if r.fear_ticks > 0 {
                    self.apply_ability_stat_mod(
                        other,
                        fear_mod,
                        Some(r.owner),
                        Ab::DEAD_SHOT,
                        Some(r.fear_ticks),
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
            // Advance angular speed & orbit angle (counter-clockwise).
            z.omega_milli_brads =
                (z.omega_milli_brads + z.accel_milli_brads).min(z.omega_max_milli_brads);
            let delta_brads = (z.omega_milli_brads / 1000).clamp(0, i32::from(u16::MAX)) as u16;
            z.angle_brads = z.angle_brads.wrapping_sub(delta_brads);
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

    fn tick_calling_revenants(&mut self, z: &mut CallingZone, silence_mod: Mk) {
        let orbit_r = self.widened_of(z.owner, z.orbit_radius);
        let hit_r = self.widened_of(z.owner, z.hit_radius);
        let aura_r = orbit_r + hit_r;
        let slow_mod = Mk::stat_mod(
            Ef::THE_CALLING_SLOW,
            StatDelta {
                move_speed_pct: z.slow_pct,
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
                self.apply_ability_stat_mod(
                    enemy,
                    slow_mod,
                    Some(z.owner),
                    Ab::THE_CALLING,
                    Some(15), // 0.5s aura linger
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
        silence_mod: Mk,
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
            self.push_spell_hit(
                Some(z.owner),
                Ab::THE_CALLING,
                enemy,
                z.damage,
                Dk::Magical,
                z.damage_amp_bp,
            );
            if z.silence_ticks > 0 {
                self.apply_ability_stat_mod(
                    enemy,
                    silence_mod,
                    Some(z.owner),
                    Ab::THE_CALLING,
                    Some(z.silence_ticks),
                );
            }
        }
    }
    /// Cleans up Muerta runtime state on death, reincarnation, or ResetHero.
    pub(crate) fn teardown_muerta(&mut self, entity: Entity, full: bool, reset: bool) {
        self.muerta
            .veil_casters
            .retain(|entry| entry.caster != entity);
        if full {
            self.muerta.ricochets.retain(|r| r.owner != entity);
            self.muerta.calling_zones.retain(|z| z.owner != entity);
            self.muerta
                .dead_shot_levels
                .retain(|e| self.entities.contains(e.missile));
        }
        if reset {
            self.remove_modifiers_where(entity, RemovalReason::Teardown, |h| {
                h.kind.effect_id() == Ef::SUPERNATURAL_STACKS
            });
        }
    }
}
