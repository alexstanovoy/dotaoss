//! Dark Willow (`npc_dota_hero_dark_willow`) abilities: Bramble Maze, Shadow Realm,
//! Cursed Crown, Bedlam, Pixie Dust (innate), and Terrorize.

use dotaoss_core::heroes::dark_willow::data::DARK_WILLOW_PIXIE_DUST_V;
use dotaoss_core::rank::Rank;
use dotaoss_core::{
    Control, Dec, ModFlags, ModifierKind, clamp_to_map, move_towards, point_ahead, rules,
};
use dotaoss_proto::{
    AbilityId, Angle, DamageKind, EffectId, Fixed, Period, RejectReason, Target, Team, Vec2,
};

use super::cadence::{beats, period_of, period_of_ms};
use crate::engine::{Specimen, StateHash};
use crate::game::{Entity, RemovalReason, World};
use dotaoss_core::heroes::dark_willow::data::{
    DARK_WILLOW_BEDLAM_V, DARK_WILLOW_BRAMBLE_MAZE_V, DARK_WILLOW_CURSED_CROWN_V,
    DARK_WILLOW_SHADOW_REALM_V, DARK_WILLOW_TERRORIZE_V,
};

/// Bounded cap on concurrent Bramble Maze bushes across the match.
pub const MAX_BRAMBLES: usize = 64;
/// Bounded cap on concurrent pending Cursed Crowns.
pub const MAX_CURSED_CROWNS: usize = 32;
/// Bounded cap on concurrent Bedlam wisps.
pub const MAX_BEDLAMS: usize = 16;
/// Bounded cap on concurrent Terrorize flights.
pub const MAX_TERRORIZES: usize = 16;

/// Single Bramble Maze bush waiting to latch onto an enemy unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct BrambleBush {
    pub caster: Entity,
    pub side: Team,
    pub pos: Vec2,
    pub latch_radius: i32,
    pub latch_ticks: u16,
    pub damage_per_tick: i32,
    pub arm_left: u16,
    pub ticks_left: u16,
}

/// Active Shadow Realm buff state for fade-delayed phasing and ramping bonus Magical attack damage.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ShadowRealmState {
    pub caster: Entity,
    pub started_tick: u32,
    pub fade_left: u16,
    pub max_damage: i32,
    pub max_damage_ticks: u16,
}

/// Active Cursed Crown countdown on a target unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct CursedCrownPending {
    pub caster: Entity,
    pub target: Entity,
    pub stun_ticks: u16,
    pub stun_radius: i32,
    pub shard_brambles: u8,
    pub shard_radius: i32,
    pub stun_on_removal: Option<bool>,
}

/// Active Bedlam orbiting wisp.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct BedlamActive {
    pub caster: Entity,
    pub angle_brads: i32,
    pub brads_per_tick: i32,
    pub roaming_radius: i32,
    pub attack_radius: i32,
    pub damage: i32,
    pub target_count: u8,
    pub interval: Period,
    pub elapsed: u16,
    pub duration: u16,
}

/// Active Terrorize wisp flight (outbound to destination, then returning to caster).
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct TerrorizeFlight {
    pub caster: Entity,
    pub team: Team,
    pub pos: Vec2,
    pub dest: Vec2,
    pub radius: i32,
    pub fear_ticks: u16,
    pub impact_damage: i32,
    pub out_speed: i32,
    pub return_speed: i32,
    pub returning: bool,
}

/// Match-scoped Dark Willow runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
#[state_hash(ext = 0x95)]
pub struct DarkWillowState {
    pub brambles: Vec<BrambleBush>,
    pub shadow_realms: Vec<ShadowRealmState>,
    pub cursed_crowns: Vec<CursedCrownPending>,
    pub bedlams: Vec<BedlamActive>,
}

impl DarkWillowState {
    pub fn is_idle(&self) -> bool {
        let Self {
            brambles,
            shadow_realms,
            cursed_crowns,
            bedlams,
        } = self;
        brambles.is_empty()
            && shadow_realms.is_empty()
            && cursed_crowns.is_empty()
            && bedlams.is_empty()
    }
}
impl World {
    /// Fountain destination when `entity` is feared by Dark Willow's Terrorize.
    pub(crate) fn terrorize_flee_pos(&self, entity: Entity) -> Option<Vec2> {
        let immune = self.is_debuff_immune(entity);
        let has_terror = self.modifiers.get(entity)?.active().any(|h| {
            matches!(
                h.kind.effect_id(),
                EffectId::DARK_WILLOW_FEAR | EffectId::LONE_DRUID_SAVAGE_ROAR_FEAR
            ) && !crate::game::modifier_suppressed_by_immunity(h, immune)
        });
        if !has_terror {
            return None;
        }
        match self.team.get(entity).copied()? {
            Team::Radiant => Some(self.map.fountains[0]),
            Team::Dire => Some(self.map.fountains[1]),
            Team::Neutral | Team::Demo => None,
        }
    }

    /// Computes Pixie Dust innate `(hp_regen_amp_pct, mana_regen_amp_pct)` for `unit`.
    /// Stronger in Shadow Realm, out of world, or invulnerable.
    pub(crate) fn pixie_dust_regen_amp(
        book: Option<&crate::game::AbilityBook>,
        mods: Option<&crate::game::Modifiers>,
        broken: bool,
        illusion: bool,
        protected: bool,
    ) -> (i32, i32) {
        if broken || illusion {
            return (0, 0);
        }
        let has_innate = book.is_some_and(|b| {
            b.slots
                .iter()
                .any(|s| s.id == AbilityId::PIXIE_DUST && s.level > 0)
        });
        if !has_innate {
            return (0, 0);
        }
        let empowered = protected
            || mods.is_some_and(|mods| {
                mods.active().any(|held| {
                    held.kind.effect_id() == EffectId::RINGMASTER_ESCAPE_ACT
                        || held
                            .kind
                            .held_states()
                            .contains(dotaoss_core::State::UNTARGETABLE)
                })
            });
        let data = &DARK_WILLOW_PIXIE_DUST_V;
        let (hp, mana) = if empowered {
            (
                &data.hp_regen_amp_out_of_world,
                &data.mana_regen_amp_out_of_world,
            )
        } else {
            (&data.hp_regen_amp, &data.mana_regen_amp)
        };
        (hp.at(0).int(), mana.at(0).int())
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn_bramble_ring(
        &mut self,
        caster: Entity,
        center: Vec2,
        ring_radius: i32,
        count: usize,
        angle_offset_brads: i32,
        arm_ticks: impl Fn(usize) -> u16,
        duration_ticks: u16,
        bm_level: usize,
    ) {
        let Some(side) = self.team.get(caster).copied() else {
            return;
        };
        let latch_radius = self.lv_int(caster, &DARK_WILLOW_BRAMBLE_MAZE_V.latch_range, bm_level);
        let latch_ticks = self
            .lv_ticks(caster, &DARK_WILLOW_BRAMBLE_MAZE_V.latch_duration, bm_level)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let dmg_per_tick = self.lv_int(
            caster,
            &DARK_WILLOW_BRAMBLE_MAZE_V.damage_per_tick,
            bm_level,
        );
        let step = if count > 0 {
            65_536 / (count as i32)
        } else {
            0
        };
        for i in 0..count {
            let ang = Angle {
                brads: ((angle_offset_brads + step * (i as i32)) & 0xFFFF) as u16,
            };
            let pos = clamp_to_map(point_ahead(center, ang, rules::units(ring_radius)));
            if self.dark_willow.brambles.len() >= MAX_BRAMBLES {
                self.dark_willow.brambles.remove(0);
            }
            self.dark_willow.brambles.push(BrambleBush {
                caster,
                side,
                pos,
                latch_radius,
                latch_ticks,
                damage_per_tick: dmg_per_tick,
                arm_left: arm_ticks(i),
                ticks_left: duration_ticks,
            });
        }
    }

    /// Q — Bramble Maze (`dark_willow_bramble_maze`): spawns 8 bramble latches (4 inner cardinal,
    /// 4 outer diagonal) that root and deal Magical DoT to enemies stepping on them.
    pub(crate) fn cast_bramble_maze(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let idx = level.min(3);
        let Some((_from, center, _side)) =
            self.validate_point_cast(caster, AbilityId::BRAMBLE_MAZE, target, None)
        else {
            return false;
        };
        let placement_range = self.lv_int(caster, &DARK_WILLOW_BRAMBLE_MAZE_V.placement_range, idx);
        let count = self
            .lv_int(caster, &DARK_WILLOW_BRAMBLE_MAZE_V.placement_count, idx)
            .clamp(1, 16) as usize;
        let duration = self
            .lv_ticks(caster, &DARK_WILLOW_BRAMBLE_MAZE_V.placement_duration, idx)
            .clamp(1, u32::from(u16::MAX)) as u16;
        // The bushes grow one after another, the inner ring first, and each only then latches.
        let first = self.lv(
            caster,
            &DARK_WILLOW_BRAMBLE_MAZE_V.initial_creation_delay,
            idx,
        );
        let next = self.lv(
            caster,
            &DARK_WILLOW_BRAMBLE_MAZE_V.latch_creation_interval,
            idx,
        );
        let latch = self.lv(
            caster,
            &DARK_WILLOW_BRAMBLE_MAZE_V.latch_creation_delay,
            idx,
        );
        let arm = |bush: usize| {
            let grown = Dec(first.0 + latch.0 + next.0 * bush as i32);
            grown.secs().ticks().min(u32::from(u16::MAX)) as u16
        };

        let inner_count = count / 2;
        let outer_count = count - inner_count;
        let inner_r = placement_range * 40 / 100;
        let outer_r = placement_range * 85 / 100;
        self.spawn_bramble_ring(caster, center, inner_r, inner_count, 0, arm, duration, idx);
        self.spawn_bramble_ring(
            caster,
            center,
            outer_r,
            outer_count,
            8_192, // 45 degrees
            |bush| arm(inner_count + bush),
            duration,
            idx,
        );
        true
    }

    /// W — Shadow Realm (`dark_willow_shadow_realm`): disjoints projectiles and grants Phased,
    /// Untargetable, bonus attack range, and ramping bonus Magical damage on attack (persists
    /// across attacks with Aghanim's Scepter).
    pub(crate) fn cast_shadow_realm(&mut self, caster: Entity, level: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let idx = level.min(3);
        let duration = self
            .lv_ticks(caster, &DARK_WILLOW_SHADOW_REALM_V.duration, idx)
            .max(1);
        let fade_left = self
            .lv_ticks(caster, &DARK_WILLOW_SHADOW_REALM_V.fade_time, idx)
            .min(u32::from(u16::MAX)) as u16;
        let max_damage = self.lv_int(caster, &DARK_WILLOW_SHADOW_REALM_V.damage, idx);
        let max_dmg_ticks = self
            .lv_ticks(caster, &DARK_WILLOW_SHADOW_REALM_V.max_damage_duration, idx)
            .clamp(1, u32::from(u16::MAX)) as u16;

        self.disjoint(caster);
        self.apply_ability_stat_mod(
            caster,
            ModifierKind::stat_mod(
                EffectId::SHADOW_REALM_BUFF,
                self.laid_stat(EffectId::SHADOW_REALM_BUFF, caster, idx)
                    .delta,
                if fade_left == 0 {
                    ModFlags::PHASED
                } else {
                    ModFlags::NONE
                },
            ),
            Some(caster),
            AbilityId::SHADOW_REALM,
            Some(duration),
        );

        self.dark_willow
            .shadow_realms
            .retain(|s| s.caster != caster);
        self.dark_willow.shadow_realms.push(ShadowRealmState {
            caster,
            started_tick: self.tick,
            fade_left,
            max_damage,
            max_damage_ticks: max_dmg_ticks,
        });
        true
    }

    /// Called when `attacker` launches an attack: snapshots Shadow Realm bonus Magical damage
    /// and ends Shadow Realm unless `attacker` owns Aghanim's Scepter.
    pub(super) fn take_shadow_realm_damage(&mut self, attacker: Entity) -> Option<i32> {
        let pos = self
            .dark_willow
            .shadow_realms
            .iter()
            .position(|s| s.caster == attacker)?;
        if !self.has_effect(attacker, EffectId::SHADOW_REALM_BUFF) {
            self.dark_willow.shadow_realms.remove(pos);
            return None;
        }
        let state = self.dark_willow.shadow_realms[pos];
        let elapsed = self.tick.saturating_sub(state.started_tick);
        let clamped = elapsed.min(u32::from(state.max_damage_ticks));
        let bonus = (i64::from(state.max_damage) * i64::from(clamped)
            / i64::from(state.max_damage_ticks)) as i32;
        if !self.has_scepter(attacker) {
            self.dark_willow.shadow_realms.remove(pos);
            self.remove_stat_modifiers_where(attacker, RemovalReason::Teardown, |h| {
                h.kind.effect_id() == EffectId::SHADOW_REALM_BUFF
            });
        }
        (bonus > 0).then_some(bonus)
    }

    /// E — Cursed Crown (`dark_willow_cursed_crown`): places a delayed debuff that stuns the
    /// target and nearby enemies on expiry (and with Shard spawns brambles on expiry or dispel).
    pub(crate) fn cast_cursed_crown(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let idx = level.min(3);
        let Some(uc) =
            self.validate_unit_cast(caster, AbilityId::CURSED_CROWN, target, None, false)
        else {
            return false;
        };
        let delay = self
            .lv_ticks(caster, &DARK_WILLOW_CURSED_CROWN_V.delay, idx)
            .max(1);
        let stun_ticks = self
            .lv_ticks(caster, &DARK_WILLOW_CURSED_CROWN_V.stun_duration, idx)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let stun_radius = self.lv_int(caster, &DARK_WILLOW_CURSED_CROWN_V.stun_radius, idx);
        let shard_brambles = self
            .lv_int(
                caster,
                &DARK_WILLOW_CURSED_CROWN_V.shard_bramble_amount,
                idx,
            )
            .clamp(0, 16) as u8;
        let shard_radius = self.lv_int(caster, &DARK_WILLOW_CURSED_CROWN_V.shard_spawn_radius, idx);

        self.apply_ability_mod(
            uc.target,
            ModifierKind::Marker {
                effect: EffectId::CURSED_CROWN,
            },
            Some(caster),
            AbilityId::CURSED_CROWN,
            Some(delay),
        );
        self.dark_willow
            .cursed_crowns
            .retain(|c| !(c.caster == caster && c.target == uc.target));
        if self.dark_willow.cursed_crowns.len() >= MAX_CURSED_CROWNS {
            let oldest = self.dark_willow.cursed_crowns.remove(0);
            self.remove_modifiers_where(oldest.target, RemovalReason::Teardown, |held| {
                held.kind.effect_id() == EffectId::CURSED_CROWN
                    && held.source == Some(oldest.caster)
            });
        }
        self.dark_willow.cursed_crowns.push(CursedCrownPending {
            caster,
            target: uc.target,
            stun_ticks,
            stun_radius,
            shard_brambles,
            shard_radius,
            stun_on_removal: None,
        });
        true
    }

    pub(super) fn on_cursed_crown_removed(
        &mut self,
        target: Entity,
        caster: Option<Entity>,
        reason: RemovalReason,
    ) {
        if let Some(crown) = self
            .dark_willow
            .cursed_crowns
            .iter_mut()
            .find(|crown| crown.target == target && Some(crown.caster) == caster)
        {
            crown.stun_on_removal = Some(reason == RemovalReason::Expired);
        }
    }

    fn trigger_cursed_crown(&mut self, crown: CursedCrownPending, apply_stun: bool) {
        let Some(center) = self.pos(crown.target) else {
            return;
        };
        if apply_stun {
            let enemies = self.enemy_area_targets(
                crown.caster,
                center,
                crate::game::Radius::aoe(crown.stun_radius),
                true,
            );
            for e in enemies {
                self.apply_ability_mod(
                    e,
                    ModifierKind::Control {
                        control: Control::Stun,
                        effect: EffectId::STUNNED,
                    },
                    Some(crown.caster),
                    AbilityId::CURSED_CROWN,
                    Some(u32::from(crown.stun_ticks)),
                );
            }
        }
        if crown.shard_brambles > 0
            && let Some(rank) =
                Rank::learned(self.carried_level(crown.caster, AbilityId::BRAMBLE_MAZE))
        {
            let bm_lvl = rank.index();
            let dur = self
                .lv_ticks(
                    crown.caster,
                    &DARK_WILLOW_BRAMBLE_MAZE_V.extra_brambles_placement_duration,
                    bm_lvl,
                )
                .clamp(1, u32::from(u16::MAX)) as u16;
            self.spawn_bramble_ring(
                crown.caster,
                center,
                crown.shard_radius,
                usize::from(crown.shard_brambles),
                0,
                |_| 0,
                dur,
                bm_lvl,
            );
        }
    }

    /// D — Bedlam (`dark_willow_bedlam`): Jex orbits Dark Willow, rapidly zapping nearby
    /// enemies for Magical damage. Mutually exclusive with Terrorize.
    pub(crate) fn cast_bedlam(&mut self, caster: Entity, level: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        if self.terrorize_wisp_flies(caster) {
            return false;
        }
        let idx = level.min(2);
        let duration = self
            .lv_ticks(caster, &DARK_WILLOW_BEDLAM_V.roaming_duration, idx)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let interval = period_of_ms(
            self.lv(caster, &DARK_WILLOW_BEDLAM_V.attack_interval, idx)
                .secs(),
        );
        let damage = self.lv_int(caster, &DARK_WILLOW_BEDLAM_V.attack_damage, idx);
        let attack_radius = self.lv_int(caster, &DARK_WILLOW_BEDLAM_V.attack_radius, idx);
        let roaming_radius = self.lv_int(caster, &DARK_WILLOW_BEDLAM_V.roaming_radius, idx);
        let rot_ticks = self
            .lv_ticks(
                caster,
                &DARK_WILLOW_BEDLAM_V.roaming_seconds_per_rotation,
                idx,
            )
            .max(1);
        let brads_per_tick = 65_536 / (rot_ticks as i32);
        let target_count = self
            .lv_int(caster, &DARK_WILLOW_BEDLAM_V.target_count, idx)
            .clamp(1, 16) as u8;

        self.apply_ability_mod(
            caster,
            ModifierKind::Marker {
                effect: EffectId::DARK_WILLOW_BEDLAM,
            },
            Some(caster),
            AbilityId::BEDLAM,
            Some(u32::from(duration)),
        );
        self.dark_willow.bedlams.retain(|b| b.caster != caster);
        if self.dark_willow.bedlams.len() >= MAX_BEDLAMS {
            self.dark_willow.bedlams.remove(0);
        }
        let roaming_radius = self
            .ability_reach(caster, AbilityId::BEDLAM, roaming_radius)
            .to_int();
        self.dark_willow.bedlams.push(BedlamActive {
            caster,
            angle_brads: 0,
            brads_per_tick,
            roaming_radius,
            attack_radius,
            damage,
            target_count,
            interval,
            elapsed: 0,
            duration,
        });
        true
    }

    /// Refuses a Bedlam while the wisp is out on a Terrorize. What refuses a Terrorize while it
    /// circles her is [`dotaoss_core::admission::recast_blocking_effect`].
    pub(super) fn dark_willow_refusal(
        &self,
        caster: Entity,
        ability: AbilityId,
    ) -> Option<RejectReason> {
        (ability == AbilityId::BEDLAM && self.terrorize_wisp_flies(caster))
            .then_some(RejectReason::Disabled)
    }

    /// Whether Dark Willow's wisp is out on a Terrorize, and cannot circle her.
    fn terrorize_wisp_flies(&self, caster: Entity) -> bool {
        self.owned_effects
            .records
            .terrorizes
            .iter()
            .any(|flight| flight.caster == caster)
    }

    /// R — Terrorize (`dark_willow_terrorize`): sends Jex to target point, fearing enemies
    /// back toward their fountain (and dealing L25L Magical impact damage). Mutually exclusive
    /// with Bedlam.
    pub(crate) fn cast_terrorize(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        if self.dark_willow.bedlams.iter().any(|b| b.caster == caster) {
            return false;
        }
        let idx = level.min(2);
        let Some((from, dest, team)) =
            self.validate_point_cast(caster, AbilityId::TERRORIZE, target, None)
        else {
            return false;
        };
        let radius = self.lv_int(caster, &DARK_WILLOW_TERRORIZE_V.destination_radius, idx);
        let fear_ticks = self
            .lv_ticks(
                caster,
                &DARK_WILLOW_TERRORIZE_V.destination_status_duration,
                idx,
            )
            .clamp(1, u32::from(u16::MAX)) as u16;
        let impact_damage = self.lv_int(caster, &DARK_WILLOW_TERRORIZE_V.impact_damage, idx);
        let out_speed = self
            .lv_int(
                caster,
                &DARK_WILLOW_TERRORIZE_V.destination_travel_speed,
                idx,
            )
            .max(1);
        let return_speed = self
            .lv_int(caster, &DARK_WILLOW_TERRORIZE_V.return_travel_speed, idx)
            .max(1);

        self.owned_effects
            .records
            .terrorizes
            .retain(|flight| flight.caster != caster);
        self.register_owned_record(TerrorizeFlight {
            caster,
            team,
            pos: from,
            dest,
            radius,
            fear_ticks,
            impact_damage,
            out_speed,
            return_speed,
            returning: false,
        });
        true
    }

    /// Advances Bramble Maze latches, Shadow Realm expiry, Cursed Crown countdowns/dispels,
    /// Bedlam orbiting zaps, and Terrorize flights.
    pub(crate) fn tick_dark_willow(&mut self) {
        self.tick_brambles();
        self.tick_shadow_realms();
        self.tick_cursed_crowns();
        self.tick_bedlams();
        self.tick_terrorizes();
    }

    fn tick_brambles(&mut self) {
        let mut bramble_hits: Vec<(Entity, Entity, u16, i32)> = Vec::new();
        let mut i = 0;
        while i < self.dark_willow.brambles.len() {
            let b = &mut self.dark_willow.brambles[i];
            if b.ticks_left <= 1 {
                self.dark_willow.brambles.remove(i);
                continue;
            }
            b.ticks_left -= 1;
            if b.arm_left > 0 {
                b.arm_left -= 1;
                i += 1;
                continue;
            }
            let bush = *b;
            let enemies = self.enemy_area_targets(
                bush.caster,
                bush.pos,
                crate::game::Radius::fixed(bush.latch_radius),
                true,
            );
            let victim = enemies.into_iter().min_by_key(|&e| {
                let d2 = self
                    .pos(e)
                    .map_or(i64::MAX, |p| p.distance_squared(bush.pos));
                (!self.is_hero(e), d2, e.index().0)
            });
            if let Some(v) = victim {
                bramble_hits.push((bush.caster, v, bush.latch_ticks, bush.damage_per_tick));
                self.dark_willow.brambles.remove(i);
            } else {
                i += 1;
            }
        }
        let bramble_interval = (rules::TICKS_PER_SECOND / 2).max(1) as u16;
        for (caster, victim, latch_ticks, dmg_per_tick) in bramble_hits {
            self.apply_ability_stat_mod(
                victim,
                ModifierKind::periodic(
                    EffectId::BRAMBLE_MAZE_ROOT,
                    period_of(bramble_interval),
                    dmg_per_tick,
                    DamageKind::Magical,
                    false,
                    true,
                    self.tick,
                    dotaoss_core::PeriodicStats::ZERO,
                    ModFlags::NONE,
                ),
                Some(caster),
                AbilityId::BRAMBLE_MAZE,
                Some(u32::from(latch_ticks)),
            );
        }
    }

    fn tick_shadow_realms(&mut self) {
        let mut phased = Vec::new();
        let realms = std::mem::take(&mut self.dark_willow.shadow_realms);
        let mut kept = Vec::with_capacity(realms.len());
        for mut realm in realms {
            if !self.alive(realm.caster)
                || !self.has_effect(realm.caster, EffectId::SHADOW_REALM_BUFF)
            {
                continue;
            }
            if realm.fade_left > 0 {
                realm.fade_left -= 1;
                if realm.fade_left == 0 {
                    phased.push(realm.caster);
                }
            }
            kept.push(realm);
        }
        self.dark_willow.shadow_realms = kept;
        for caster in phased {
            if let Some(mods) = self.modifiers.get_mut(caster)
                && let Some(held) = mods
                    .iter_mut()
                    .find(|held| held.kind.effect_id() == EffectId::SHADOW_REALM_BUFF)
                && let ModifierKind::StatMod { flags, .. } = &mut held.kind
            {
                *flags = flags.and(ModFlags::PHASED);
                self.ensure_stats(caster);
            }
        }
    }

    fn tick_cursed_crowns(&mut self) {
        // A Crown follows its modifier's resisted duration and dispel events.
        let mut triggers = Vec::new();
        self.dark_willow.cursed_crowns.retain(|crown| {
            if let Some(stun) = crown.stun_on_removal {
                triggers.push((*crown, stun));
                false
            } else {
                true
            }
        });
        for (crown, stun) in triggers {
            if self.alive(crown.target) {
                self.trigger_cursed_crown(crown, stun);
            }
        }
    }

    fn tick_bedlams(&mut self) {
        let mut bedlam_zaps: Vec<(Entity, Entity, i32)> = Vec::new();
        let mut bi = 0;
        while bi < self.dark_willow.bedlams.len() {
            let mut b = self.dark_willow.bedlams[bi];
            b.elapsed += 1;
            // The wisp is home by the tick Bedlam ends on, and strikes nobody then.
            if !self.alive(b.caster) || b.elapsed >= b.duration {
                self.dark_willow.bedlams.remove(bi);
                continue;
            }
            b.angle_brads = (b.angle_brads + b.brads_per_tick) & 0xFFFF;
            if beats(u32::from(b.elapsed), b.interval)
                && let Some(c_pos) = self.pos(b.caster)
            {
                let wisp_pos = point_ahead(
                    c_pos,
                    Angle {
                        brads: b.angle_brads as u16,
                    },
                    rules::units(b.roaming_radius),
                );
                let mut enemies = self.enemy_area_targets(
                    b.caster,
                    wisp_pos,
                    crate::game::Radius::aoe(b.attack_radius),
                    true,
                );
                enemies.retain(|&enemy| self.can_see_of(b.caster, enemy));
                enemies.sort_by_key(|&e| {
                    let d2 = self
                        .pos(e)
                        .map_or(i64::MAX, |p| p.distance_squared(wisp_pos));
                    (!self.is_hero(e), d2, e.index().0)
                });
                for target in enemies.into_iter().take(usize::from(b.target_count)) {
                    bedlam_zaps.push((b.caster, target, b.damage));
                }
            }
            self.dark_willow.bedlams[bi] = b;
            bi += 1;
        }
        for (caster, target, damage) in bedlam_zaps {
            self.push_spell_hit(
                Some(caster),
                AbilityId::BEDLAM,
                target,
                damage,
                DamageKind::Magical,
            );
        }
    }

    fn tick_terrorizes(&mut self) {
        self.advance_owned_records(|world, flight: &mut TerrorizeFlight| {
            if flight.returning {
                let Some(home) = world
                    .pos(flight.caster)
                    .filter(|_| world.alive(flight.caster))
                else {
                    return false;
                };
                let step = Fixed::from_ratio(flight.return_speed, rules::TICKS_PER_SECOND as i32);
                flight.pos = move_towards(flight.pos, home, step);
                return flight.pos != home;
            }
            let step = Fixed::from_ratio(flight.out_speed, rules::TICKS_PER_SECOND as i32);
            flight.pos = move_towards(flight.pos, flight.dest, step);
            if flight.pos == flight.dest {
                world.land_terrorize(*flight);
                flight.returning = true;
            }
            true
        });
    }

    fn land_terrorize(&mut self, imp: TerrorizeFlight) {
        let enemies = self.enemy_area_targets(
            imp.caster,
            imp.dest,
            crate::game::Radius::aoe(imp.radius),
            true,
        );
        for e in enemies {
            if imp.impact_damage > 0 {
                self.push_spell_hit(
                    Some(imp.caster),
                    AbilityId::TERRORIZE,
                    e,
                    imp.impact_damage,
                    DamageKind::Magical,
                );
            }
            self.apply_ability_stat_mod(
                e,
                ModifierKind::Marker {
                    effect: EffectId::DARK_WILLOW_FEAR,
                },
                Some(imp.caster),
                AbilityId::TERRORIZE,
                Some(u32::from(imp.fear_ticks)),
            );
        }
    }

    /// Cleans up Dark Willow runtime state on Death, Reincarnation, or ResetHero.
    #[inline(never)]
    pub(crate) fn teardown_dark_willow(&mut self, entity: Entity, full: bool) {
        self.dark_willow
            .shadow_realms
            .retain(|s| s.caster != entity);
        self.dark_willow
            .cursed_crowns
            .retain(|c| c.target != entity && (!full || c.caster != entity));
        self.dark_willow.bedlams.retain(|b| b.caster != entity);
        if full {
            self.dark_willow.brambles.retain(|b| b.caster != entity);
        }
    }
}
