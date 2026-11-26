//! Muerta (`npc_dota_hero_muerta`) abilities: Dead Shot, The Calling, Gunslinger,
//! Spectral Slug (Shard), Pierce the Veil, and Supernatural (innate).

use bota_core::heroes::muerta::data::{
    MUERTA_DEAD_SHOT, MUERTA_GUNSLINGER, MUERTA_PIERCE_THE_VEIL, MUERTA_SPECTRAL_SLUG,
    MUERTA_SUPERNATURAL, MUERTA_THE_CALLING,
};
use bota_core::{
    Dispel as CoreDispel, ModFlags, ModifierKind as Mk, StatDelta, kind_def, point_ahead, rules,
    segment_distance_squared,
};
use bota_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Target, Team, UnitKind, Vec2,
};

use super::ground_wave::unit_dir_milli;
use super::strike::InstantAttackSpec;
use crate::engine::{Entity, Fnv, StateHash, state_hash};
use crate::game::{
    CooldownAdjust, Dispel, DispelPower, Purpose, RemovalReason, TrackingProjectile, World, wire_id,
};

const MAX_CALLING_ZONES: usize = 16;
const MAX_RICOCHETS: usize = 16;
const MAX_RICOCHET_HITS: usize = 32;
const MAX_REVENANT_COOLDOWNS: usize = 32;
const REVENANT_HIT_COOLDOWN_TICKS: u16 = 45; // 1.5s per revenant per target

/// Per-unit ability charge tracker (used for Muerta L25L Dead Shot and Shard Spectral Slug).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MuertaCharge {
    pub unit: Entity,
    pub ability: Ab,
    pub charges: u8,
    pub restore_ticks: u16,
}

state_hash!(MuertaCharge {
    unit,
    ability,
    charges,
    restore_ticks
});

/// Active Dead Shot ricochet wave travelling after primary impact.
#[derive(Clone, Debug, PartialEq, Eq)]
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

state_hash!(DeadShotRicochet {
    owner,
    team,
    primary,
    pos,
    dir_x_milli,
    dir_y_milli,
    speed_per_tick,
    distance_left,
    total_distance,
    start_radius,
    end_radius,
    damage,
    damage_amp_bp,
    fear_ticks,
    pierces_heroes,
    hit
});

/// Per-(revenant_idx, target) remaining hit immunity ticks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RevenantHitCd {
    pub rev: u8,
    pub unit: Entity,
    pub ticks: u16,
}

state_hash!(RevenantHitCd { rev, unit, ticks });

/// Active The Calling zone with orbiting silencing revenants.
#[derive(Clone, Debug, PartialEq, Eq)]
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

state_hash!(CallingZone {
    owner,
    team,
    center,
    orbit_radius,
    hit_radius,
    num_revenants,
    damage,
    damage_amp_bp,
    slow_pct,
    silence_ticks,
    remaining_ticks,
    angle_brads,
    omega_milli_brads,
    omega_max_milli_brads,
    accel_milli_brads,
    hit_cd
});

/// Recorded cast level for an in-flight Dead Shot projectile (preserved across Lotus Orb reflection).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeadShotCastLevel {
    pub missile: Entity,
    pub level: u8,
}

state_hash!(DeadShotCastLevel { missile, level });

/// Match-scoped Muerta runtime state; emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MuertaState {
    pub charges: Vec<MuertaCharge>,
    pub ricochets: Vec<DeadShotRicochet>,
    pub calling_zones: Vec<CallingZone>,
    pub dead_shot_levels: Vec<DeadShotCastLevel>,
    pub in_gunslinger: bool,
}

impl StateHash for MuertaState {
    fn state_hash(&self, h: &mut Fnv) {
        if self.charges.is_empty()
            && self.ricochets.is_empty()
            && self.calling_zones.is_empty()
            && self.dead_shot_levels.is_empty()
            && !self.in_gunslinger
        {
            return;
        }
        h.u8(0x80);
        self.charges.state_hash(h);
        self.ricochets.state_hash(h);
        self.calling_zones.state_hash(h);
        self.dead_shot_levels.state_hash(h);
        self.in_gunslinger.state_hash(h);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for MuertaState {
    fn low() -> Self {
        Self {
            charges: vec![crate::engine::Specimen::low()],
            ricochets: Vec::new(),
            calling_zones: Vec::new(),
            dead_shot_levels: Vec::new(),
            in_gunslinger: false,
        }
    }
    fn high() -> Self {
        Self {
            charges: vec![crate::engine::Specimen::high()],
            ricochets: Vec::new(),
            calling_zones: Vec::new(),
            dead_shot_levels: Vec::new(),
            in_gunslinger: false,
        }
    }
}

impl World {
    /// Whether `attacker` can target and hit Ethereal units (Pierce the Veil or unbroken Supernatural).
    pub(crate) fn can_attack_ethereal(&self, attacker: Entity) -> bool {
        self.wears_effect(attacker, Ef::PIERCE_THE_VEIL)
            || (self.carried_level(attacker, Ab::SUPERNATURAL) > 0
                && !self.broken(attacker)
                && !self.wears_illusion(attacker))
    }

    /// Whether `attacker`'s attack against `target` deals Magical damage instead of Physical.
    /// Structures always take Physical damage.
    pub(crate) fn attack_deals_magical(&self, attacker: Entity, target: Entity) -> bool {
        if self
            .kind
            .get(target)
            .is_some_and(|&k| kind_def(k).structure)
        {
            return false;
        }
        self.wears_effect(attacker, Ef::PIERCE_THE_VEIL)
            || (self.attack_immune(target) && self.can_attack_ethereal(attacker))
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
        let range = self.ab_int(caster, &MUERTA_DEAD_SHOT, "AbilityCastRange", lvl);
        // Proto-compatible tree ricochet: Target::Pos near a standing tree within 150u.
        if let Target::Pos(spot) = target {
            let (from, to, side) =
                self.validate_point_cast(caster, Ab::DEAD_SHOT, Target::Pos(spot), Some(range))?;
            let tree = self.trees.nearest(to, rules::units(150))?;
            let tree_pos = self.trees.spot(tree)?;
            let adjust = self.spend_dead_shot_charge_if_any(caster, lvl)?;
            let damage = self.ab_int(caster, &MUERTA_DEAD_SHOT, "damage", lvl);
            let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);
            self.fell_tree(tree, caster);
            self.spawn_dead_shot_ricochet(caster, side, caster, from, tree_pos, lvl, damage, amp);
            return Some(adjust);
        }
        let cast = self.validate_unit_cast(caster, Ab::DEAD_SHOT, target, Some(range), false)?;
        let adjust = self.spend_dead_shot_charge_if_any(caster, lvl)?;
        let speed = self.ab_int(caster, &MUERTA_DEAD_SHOT, "speed", lvl);
        let damage = self.ab_int(caster, &MUERTA_DEAD_SHOT, "damage", lvl);
        let slow_pct = self.ab_int(caster, &MUERTA_DEAD_SHOT, "impact_slow_percent", lvl) as i16;
        let slow_ticks = self.ab_ticks(caster, &MUERTA_DEAD_SHOT, "impact_slow_duration", lvl);
        let slow_mod = Mk::StatMod {
            effect: Ef::DEAD_SHOT_SLOW,
            dispel: CoreDispel::Basic,
            stackable: false,
            delta: StatDelta {
                move_speed_pct: slow_pct,
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
        };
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
        self.record_dead_shot_level(missile, lvl as u8);
        Some(adjust)
    }

    fn spend_dead_shot_charge_if_any(
        &mut self,
        caster: Entity,
        lvl: usize,
    ) -> Option<CooldownAdjust> {
        let max_charges = self.ab_int(caster, &MUERTA_DEAD_SHOT, "AbilityCharges", lvl);
        if max_charges > 0 {
            let max_c = max_charges.clamp(1, i32::from(u8::MAX)) as u8;
            let raw_cd = self.ability_cooldown(caster, Ab::DEAD_SHOT, (lvl + 1) as u8);
            let restore = raw_cd.clamp(1, u32::from(u16::MAX)) as u16;
            let slot_cd = self.spend_muerta_charge(caster, Ab::DEAD_SHOT, max_c, restore, 1)?;
            Some(CooldownAdjust::Set(slot_cd))
        } else {
            Some(CooldownAdjust::None)
        }
    }

    fn record_dead_shot_level(&mut self, missile: Entity, level: u8) {
        if self.muerta.dead_shot_levels.len() >= MAX_RICOCHETS * 2 {
            self.muerta.dead_shot_levels.remove(0);
        }
        self.muerta
            .dead_shot_levels
            .push(DeadShotCastLevel { missile, level });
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
            self.record_dead_shot_level(new_missile, entry.level);
        }
    }

    pub(crate) fn take_dead_shot_level(&mut self, missile: Entity, owner: Entity) -> usize {
        if let Some(pos) = self
            .muerta
            .dead_shot_levels
            .iter()
            .position(|e| e.missile == missile)
        {
            return usize::from(self.muerta.dead_shot_levels.remove(pos).level);
        }
        usize::from(self.carried_level(owner, Ab::DEAD_SHOT).max(1) - 1)
    }

    /// Resolves Dead Shot primary impact (Magical damage hits BKB; slow attaches dormantly
    /// during Debuff Immunity per Dota 7.42) and spawns the ricochet wave away from the caster.
    pub(crate) fn dead_shot_impact(&mut self, missile: Entity, proj: TrackingProjectile) {
        let lvl = self.take_dead_shot_level(missile, proj.owner);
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
                self.apply_ability_mod(
                    proj.target,
                    mod_kind,
                    Some(proj.owner),
                    Ab::DEAD_SHOT,
                    Some(modifier_ticks),
                );
                self.refresh_stats_of(proj.target);
            }
        }
        let from = self.pos(proj.owner).unwrap_or(proj.last_pos);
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
        let cast_range = self.ab_int(owner, &MUERTA_DEAD_SHOT, "AbilityCastRange", lvl);
        let mult = self.ab_val(
            owner,
            &MUERTA_DEAD_SHOT,
            "ricochet_distance_multiplier",
            lvl,
        );
        let dist_int = ((i64::from(cast_range) * i64::from(mult.0)) / 1000).max(1) as i32;
        let speed = self.ab_int(owner, &MUERTA_DEAD_SHOT, "speed", lvl).max(1);
        let start_r = self.ab_int(owner, &MUERTA_DEAD_SHOT, "ricochet_radius_start", lvl);
        let base_end_r = self.ab_int(owner, &MUERTA_DEAD_SHOT, "ricochet_radius_end", lvl);
        let expand_per_sec = self.ab_int(
            owner,
            &MUERTA_DEAD_SHOT,
            "ricochet_radius_expansion_per_second",
            lvl,
        );
        let end_r = base_end_r
            + (i64::from(expand_per_sec) * i64::from(dist_int) / i64::from(speed)) as i32;
        let fear_ticks = self.ab_ticks(owner, &MUERTA_DEAD_SHOT, "ricochet_fear_duration", lvl);
        let pierces = self.ab_int(owner, &MUERTA_DEAD_SHOT, "scepter_pierces", lvl) > 0;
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
        let duration = self.ab_ticks(caster, &MUERTA_THE_CALLING, "duration", lvl);
        let damage = self.ab_int(caster, &MUERTA_THE_CALLING, "damage", lvl);
        let orbit_radius = self.ab_int(caster, &MUERTA_THE_CALLING, "dead_zone_distance", lvl);
        let hit_radius = self.ab_int(caster, &MUERTA_THE_CALLING, "hit_radius", lvl);
        let num_rev = self
            .ab_int(caster, &MUERTA_THE_CALLING, "num_revenants", lvl)
            .clamp(1, 16) as u8;
        let slow_pct = self.ab_int(caster, &MUERTA_THE_CALLING, "aura_movespeed_slow", lvl) as i16;
        let silence_ticks = self.ab_ticks(caster, &MUERTA_THE_CALLING, "silence_duration", lvl);
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);
        // Convert rad/s (milli-rad/s from Dec) to milli-brads/tick:
        // 1 rad = 65536 / (2 * pi) ~= 10430 brads; per tick (/30) -> * 10430 / 30 ~= 348.
        let rad_milli_to_milli_brads_per_tick = |milli_rad_per_sec: i32| -> i32 {
            (i64::from(milli_rad_per_sec) * 10430 / i64::from(rules::TICKS_PER_SECOND)) as i32
        };
        let v_init = self
            .ab_val(caster, &MUERTA_THE_CALLING, "speed_initial", lvl)
            .0;
        let v_max = self.ab_val(caster, &MUERTA_THE_CALLING, "speed_max", lvl).0;
        let accel = self
            .ab_val(caster, &MUERTA_THE_CALLING, "acceleration", lvl)
            .0;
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

    /// E — Gunslinger: toggles the double-shot passive on or off (`auto_cast == false` means ON
    /// by default when learned; toggling flips `auto_cast` as disabled marker).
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

    /// Whether Gunslinger is currently enabled on `unit` (defaults ON when learned; `auto_cast`
    /// flips to `true` when toggled OFF).
    pub(crate) fn gunslinger_enabled(&self, unit: Entity) -> bool {
        self.abilities.get(unit).is_some_and(|book| {
            book.slots
                .iter()
                .any(|s| s.id == Ab::GUNSLINGER && s.level > 0 && !s.auto_cast)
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
            .ab_int(attacker, &MUERTA_GUNSLINGER, "double_shot_chance", lvl)
            .clamp(0, 100) as u32;
        if chance == 0 {
            return;
        }
        let mut draw = self.rng.for_unit(
            Purpose::ItemProc,
            wire_id(attacker),
            (self.tick & 0xff) as u8,
        );
        if draw.below(100) >= chance {
            return;
        }
        let bonus_range = self.ab_int(
            attacker,
            &MUERTA_GUNSLINGER,
            "target_search_bonus_range",
            lvl,
        );
        let bonus_damage = self.ab_int(attacker, &MUERTA_GUNSLINGER, "bonus_damage", lvl);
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

    fn pick_gunslinger_target(
        &self,
        attacker: Entity,
        primary: Entity,
        search_range: Fixed,
    ) -> Option<Entity> {
        let mut best_hero = None;
        let mut best_other = None;
        for other in self.entities.iter() {
            if other == primary || other == attacker {
                continue;
            }
            if !self.hostile(attacker, other)
                || !self.can_see_of(attacker, other)
                || !self.within_reach(attacker, other, search_range)
                || (self.attack_immune(other) && !self.can_attack_ethereal(attacker))
            {
                continue;
            }
            let Some(&kind) = self.kind.get(other) else {
                continue;
            };
            if kind_def(kind).structure || kind == UnitKind::Ward || kind == UnitKind::Courier {
                continue;
            }
            if kind == UnitKind::Hero {
                best_hero = Some(other);
                break;
            }
            if best_other.is_none() {
                best_other = Some(other);
            }
        }
        best_hero.or(best_other)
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
        let max_charges = self
            .ab_int(caster, &MUERTA_SPECTRAL_SLUG, "AbilityCharges", 0)
            .clamp(1, i32::from(u8::MAX)) as u8;
        let raw_restore =
            self.ab_ticks(caster, &MUERTA_SPECTRAL_SLUG, "AbilityChargeRestoreTime", 0);
        let restore = self
            .cooldown_after_rate(caster, raw_restore)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let slot_cd =
            self.spend_muerta_charge(caster, Ab::SPECTRAL_SLUG, max_charges, restore, 1)?;
        let speed = self.ab_int(caster, &MUERTA_SPECTRAL_SLUG, "projectile_speed", 0);
        let damage = self.ab_int(caster, &MUERTA_SPECTRAL_SLUG, "damage", 0);
        let dur = self.ab_ticks(caster, &MUERTA_SPECTRAL_SLUG, "duration", 0);
        let slow_pct = self.ab_int(caster, &MUERTA_SPECTRAL_SLUG, "slow_pct", 0) as i16;
        let mr_delta =
            self.ab_int(caster, &MUERTA_SPECTRAL_SLUG, "bonus_spell_damage_pct", 0) as i16;
        let eth_mod = Mk::StatMod {
            effect: Ef::SPECTRAL_SLUG_ETHEREAL,
            dispel: CoreDispel::Basic,
            stackable: false,
            delta: StatDelta {
                move_speed_pct: slow_pct,
                magic_resist_pct: mr_delta,
                ..StatDelta::ZERO
            },
            flags: ModFlags::ETHEREAL,
        };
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
        Some(CooldownAdjust::Set(slot_cd))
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
            self.apply_ability_mod(
                proj.target,
                mod_kind,
                Some(proj.owner),
                Ab::SPECTRAL_SLUG,
                Some(modifier_ticks),
            );
            self.refresh_stats_of(proj.target);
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
        let dur = self.ab_ticks(caster, &MUERTA_PIERCE_THE_VEIL, "duration", lvl);
        let transform = self.ab_ticks(caster, &MUERTA_PIERCE_THE_VEIL, "transform_duration", lvl);
        let dmg_pct =
            self.ab_int(caster, &MUERTA_PIERCE_THE_VEIL, "base_damage_percent", lvl) as i16;
        self.apply_ability_mod(
            caster,
            Mk::StatMod {
                effect: Ef::PIERCE_THE_VEIL,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta {
                    damage_pct: dmg_pct,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::ETHEREAL.and(ModFlags::PHASED),
            },
            Some(caster),
            Ab::PIERCE_THE_VEIL,
            Some(dur.saturating_add(transform)),
        );
        self.refresh_stats_of(caster);
        true
    }

    /// Innate — Supernatural: awards permanent spell amp stacks when an enemy hero falls
    /// within `stack_collection_range` (or is killed by the bearer).
    pub(crate) fn on_hero_death_muerta(&mut self, fallen: Entity, killer: Option<Entity>) {
        if !self.is_real_hero(fallen) {
            return;
        }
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
            let range = self.ab_int(bearer, &MUERTA_SUPERNATURAL, "stack_collection_range", 0);
            let in_range = killer == Some(bearer)
                || self
                    .pos(bearer)
                    .is_some_and(|p| p.within(fallen_pos, rules::units(range)));
            if !in_range {
                continue;
            }
            let max_stacks = self
                .ab_int(bearer, &MUERTA_SUPERNATURAL, "max_stacks", 0)
                .clamp(1, i32::from(u16::MAX)) as u16;
            let amp_per = self
                .ab_int(bearer, &MUERTA_SUPERNATURAL, "spell_amp_per_stack", 0)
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
            self.apply_ability_mod(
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
            self.refresh_stats_of(bearer);
        }
    }

    /// Advances Dead Shot ricochets, The Calling zones, and Muerta ability charge restores.
    pub(crate) fn tick_muerta(&mut self) {
        self.tick_muerta_charges();
        self.tick_dead_shot_ricochets();
        self.tick_calling_zones();
    }

    fn spectral_slug_knockback(&mut self, proj: TrackingProjectile) {
        let forced_immune = self
            .stats
            .get(proj.target)
            .is_some_and(|s| s.forced_move_immune);
        if !self.is_debuff_immune(proj.target) && !forced_immune {
            let raw_kb = self.ab_int(proj.owner, &MUERTA_SPECTRAL_SLUG, "knockback_distance", 0);
            let kb_resist_bp = self
                .stats
                .get(proj.target)
                .map_or(0, |s| s.knockback_resist_bp);
            let kb_dist = (i64::from(raw_kb) * i64::from((rules::NOMINAL_BP - kb_resist_bp).max(0))
                / i64::from(rules::NOMINAL_BP)) as i32;
            if kb_dist > 0
                && let (Some(from), Some(at)) = (self.pos(proj.owner), self.pos(proj.target))
            {
                let fallback = self
                    .transform
                    .get(proj.owner)
                    .map_or(Angle::default(), |t| t.facing);
                let (dx, dy, _) = unit_dir_milli(from, at, fallback);
                let dest = Vec2 {
                    x: Fixed {
                        raw: at.x.raw.saturating_add(
                            (i64::from(rules::units(kb_dist).raw) * i64::from(dx) / 1000) as i32,
                        ),
                    },
                    y: Fixed {
                        raw: at.y.raw.saturating_add(
                            (i64::from(rules::units(kb_dist).raw) * i64::from(dy) / 1000) as i32,
                        ),
                    },
                };
                let landing = self.resolve_landing_for(proj.target, bota_core::clamp_to_map(dest));
                if let Some(t) = self.transform.get_mut(proj.target) {
                    t.pos = landing.at;
                }
                self.forget_walk(proj.target);
            }
        }
    }

    fn spend_muerta_charge(
        &mut self,
        unit: Entity,
        ability: Ab,
        max_c: u8,
        restore: u16,
        cast_cd: u32,
    ) -> Option<u32> {
        let pos = self
            .muerta
            .charges
            .iter()
            .position(|c| c.unit == unit && c.ability == ability)
            .unwrap_or_else(|| {
                self.muerta.charges.push(MuertaCharge {
                    unit,
                    ability,
                    charges: max_c,
                    restore_ticks: 0,
                });
                self.muerta.charges.len() - 1
            });
        let entry = &mut self.muerta.charges[pos];
        if entry.charges == 0 {
            return None;
        }
        entry.charges -= 1;
        if entry.restore_ticks == 0 {
            entry.restore_ticks = restore;
        }
        if entry.charges > 0 {
            Some(cast_cd)
        } else {
            Some(u32::from(entry.restore_ticks))
        }
    }

    fn tick_muerta_charges(&mut self) {
        if self.muerta.charges.is_empty() {
            return;
        }
        let mut entries = std::mem::take(&mut self.muerta.charges);
        for entry in &mut entries {
            if !self.entities.contains(entry.unit) {
                continue;
            }
            let (max_c, restore) = if entry.ability == Ab::SPECTRAL_SLUG {
                let mc = self
                    .ab_int(entry.unit, &MUERTA_SPECTRAL_SLUG, "AbilityCharges", 0)
                    .clamp(1, i32::from(u8::MAX)) as u8;
                let r = self.ab_ticks(
                    entry.unit,
                    &MUERTA_SPECTRAL_SLUG,
                    "AbilityChargeRestoreTime",
                    0,
                );
                (
                    mc,
                    self.cooldown_after_rate(entry.unit, r)
                        .clamp(1, u32::from(u16::MAX)) as u16,
                )
            } else {
                let lvl_u8 = self.carried_level(entry.unit, Ab::DEAD_SHOT);
                if lvl_u8 == 0 {
                    continue;
                }
                let mc = self
                    .ab_int(
                        entry.unit,
                        &MUERTA_DEAD_SHOT,
                        "AbilityCharges",
                        usize::from(lvl_u8 - 1),
                    )
                    .clamp(0, i32::from(u8::MAX)) as u8;
                let r = self.ability_cooldown(entry.unit, Ab::DEAD_SHOT, lvl_u8);
                (mc, r.clamp(1, u32::from(u16::MAX)) as u16)
            };
            if max_c == 0 {
                continue;
            }
            if entry.charges < max_c {
                if entry.restore_ticks <= 1 {
                    entry.charges += 1;
                    entry.restore_ticks = if entry.charges < max_c { restore } else { 0 };
                    if let Some(book) = self.abilities.get_mut(entry.unit)
                        && let Some(slot) = book.slots.iter_mut().find(|s| s.id == entry.ability)
                    {
                        slot.cooldown = 0;
                    }
                } else {
                    entry.restore_ticks -= 1;
                }
            }
        }
        entries.retain(|e| self.entities.contains(e.unit));
        self.muerta.charges = entries;
    }

    /// Refreshes Muerta's charge-based abilities (called by `refresh_cooldowns`).
    pub(crate) fn refresh_muerta_charges(&mut self, unit: Entity) {
        let mut entries = std::mem::take(&mut self.muerta.charges);
        for entry in &mut entries {
            if entry.unit != unit {
                continue;
            }
            let max_c = if entry.ability == Ab::SPECTRAL_SLUG {
                self.ab_int(unit, &MUERTA_SPECTRAL_SLUG, "AbilityCharges", 0)
            } else {
                let lvl = self.carried_level(unit, Ab::DEAD_SHOT);
                if lvl > 0 {
                    self.ab_int(
                        unit,
                        &MUERTA_DEAD_SHOT,
                        "AbilityCharges",
                        usize::from(lvl - 1),
                    )
                } else {
                    0
                }
            };
            entry.charges = max_c.clamp(0, i32::from(u8::MAX)) as u8;
            entry.restore_ticks = 0;
        }
        self.muerta.charges = entries;
    }

    fn tick_dead_shot_ricochets(&mut self) {
        if self.muerta.ricochets.is_empty() {
            return;
        }
        let mut ricochets = std::mem::take(&mut self.muerta.ricochets);
        let mut kept = Vec::with_capacity(ricochets.len());
        let fear_mod = Mk::StatMod {
            effect: Ef::DEAD_SHOT_FEAR,
            dispel: CoreDispel::Basic,
            stackable: false,
            delta: StatDelta::ZERO,
            flags: ModFlags::FEARED,
        };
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
                    self.apply_ability_mod(
                        other,
                        fear_mod,
                        Some(r.owner),
                        Ab::DEAD_SHOT,
                        Some(r.fear_ticks),
                    );
                    self.refresh_stats_of(other);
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
        let silence_mod = Mk::StatMod {
            effect: Ef::THE_CALLING_SILENCE,
            dispel: CoreDispel::Basic,
            stackable: false,
            delta: StatDelta::ZERO,
            flags: ModFlags::SILENCED,
        };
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
        let slow_mod = Mk::StatMod {
            effect: Ef::THE_CALLING_SLOW,
            dispel: CoreDispel::No,
            stackable: false,
            delta: StatDelta {
                move_speed_pct: z.slow_pct,
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
        };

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
                self.apply_ability_mod(
                    enemy,
                    slow_mod,
                    Some(z.owner),
                    Ab::THE_CALLING,
                    Some(15), // 0.5s aura linger
                );
                self.refresh_stats_of(enemy);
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
                self.apply_ability_mod(
                    enemy,
                    silence_mod,
                    Some(z.owner),
                    Ab::THE_CALLING,
                    Some(z.silence_ticks),
                );
                self.refresh_stats_of(enemy);
            }
        }
    }
    /// Cleans up Muerta runtime state on death, reincarnation, or ResetHero.
    pub(crate) fn teardown_muerta(&mut self, entity: Entity, full: bool, reset: bool) {
        if full {
            self.muerta.charges.retain(|c| c.unit != entity);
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
