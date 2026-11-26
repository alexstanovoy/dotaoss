//! Dark Willow (`npc_dota_hero_dark_willow`) abilities: Bramble Maze, Shadow Realm,
//! Cursed Crown, Bedlam, Pixie Dust (innate), and Terrorize.

use bota_core::heroes::dark_willow::data::{
    DARK_WILLOW_BEDLAM, DARK_WILLOW_BRAMBLE_MAZE, DARK_WILLOW_CURSED_CROWN, DARK_WILLOW_PIXIE_DUST,
    DARK_WILLOW_SHADOW_REALM, DARK_WILLOW_TERRORIZE,
};
use bota_core::{
    Control, Dispel as CoreDispel, ModFlags, ModifierKind, StatDelta, clamp_to_map, move_towards,
    point_ahead, rules,
};
use bota_proto::{AbilityId, Angle, DamageKind, EffectId, Fixed, Target, Team, Vec2};

use crate::engine::{Fnv, StateHash, state_hash};
use crate::game::{Entity, RemovalReason, World};

/// Bounded cap on concurrent Bramble Maze bushes across the match.
pub const MAX_BRAMBLES: usize = 64;
/// Bounded cap on concurrent pending Cursed Crowns.
pub const MAX_CURSED_CROWNS: usize = 32;
/// Bounded cap on concurrent Bedlam wisps.
pub const MAX_BEDLAMS: usize = 16;
/// Bounded cap on concurrent Terrorize flights.
pub const MAX_TERRORIZES: usize = 16;

/// Single Bramble Maze bush waiting to latch onto an enemy unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

state_hash!(BrambleBush {
    caster,
    side,
    pos,
    latch_radius,
    latch_ticks,
    damage_per_tick,
    arm_left,
    ticks_left
});

/// Active Shadow Realm buff state for ramping bonus Magical attack damage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShadowRealmState {
    pub caster: Entity,
    pub started_tick: u32,
    pub max_damage: i32,
    pub max_damage_ticks: u16,
    pub damage_amp_bp: i32,
}

state_hash!(ShadowRealmState {
    caster,
    started_tick,
    max_damage,
    max_damage_ticks,
    damage_amp_bp
});

/// Active Cursed Crown countdown on a target unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CursedCrownPending {
    pub caster: Entity,
    pub target: Entity,
    pub stun_ticks: u16,
    pub stun_radius: i32,
    pub shard_brambles: u8,
    pub shard_radius: i32,
    pub stun_on_removal: Option<bool>,
}

state_hash!(CursedCrownPending {
    caster,
    target,
    stun_ticks,
    stun_radius,
    shard_brambles,
    shard_radius,
    stun_on_removal
});

/// Active Bedlam orbiting wisp.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BedlamActive {
    pub caster: Entity,
    pub angle_brads: i32,
    pub brads_per_tick: i32,
    pub roaming_radius: i32,
    pub attack_radius: i32,
    pub damage: i32,
    pub target_count: u8,
    pub interval: u16,
    pub next_attack_in: u16,
    pub ticks_left: u16,
    pub damage_amp_bp: i32,
}

state_hash!(BedlamActive {
    caster,
    angle_brads,
    brads_per_tick,
    roaming_radius,
    attack_radius,
    damage,
    target_count,
    interval,
    next_attack_in,
    ticks_left,
    damage_amp_bp
});

/// Active Terrorize wisp flight (outbound to destination, then returning to caster).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TerrorizeFlight {
    pub caster: Entity,
    pub pos: Vec2,
    pub dest: Vec2,
    pub radius: i32,
    pub fear_ticks: u16,
    pub impact_damage: i32,
    pub out_speed: i32,
    pub return_speed: i32,
    pub returning: bool,
    pub damage_amp_bp: i32,
}

state_hash!(TerrorizeFlight {
    caster,
    pos,
    dest,
    radius,
    fear_ticks,
    impact_damage,
    out_speed,
    return_speed,
    returning,
    damage_amp_bp
});

/// Match-scoped Dark Willow runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DarkWillowState {
    pub brambles: Vec<BrambleBush>,
    pub shadow_realms: Vec<ShadowRealmState>,
    pub cursed_crowns: Vec<CursedCrownPending>,
    pub bedlams: Vec<BedlamActive>,
    pub terrorizes: Vec<TerrorizeFlight>,
}

impl StateHash for DarkWillowState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if self.brambles.is_empty()
            && self.shadow_realms.is_empty()
            && self.cursed_crowns.is_empty()
            && self.bedlams.is_empty()
            && self.terrorizes.is_empty()
        {
            return;
        }
        fnv.u8(0x95);
        self.brambles.state_hash(fnv);
        self.shadow_realms.state_hash(fnv);
        self.cursed_crowns.state_hash(fnv);
        self.bedlams.state_hash(fnv);
        self.terrorizes.state_hash(fnv);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for DarkWillowState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        let caster = crate::engine::Specimen::high();
        Self {
            brambles: vec![BrambleBush {
                caster,
                side: Team::Dire,
                pos: Vec2::from_ints(400, 200),
                latch_radius: 90,
                latch_ticks: 75,
                damage_per_tick: 65,
                arm_left: 5,
                ticks_left: 300,
            }],
            shadow_realms: vec![ShadowRealmState {
                caster,
                started_tick: 40,
                max_damage: 360,
                max_damage_ticks: 90,
                damage_amp_bp: rules::NOMINAL_BP,
            }],
            cursed_crowns: vec![CursedCrownPending {
                caster,
                target: crate::engine::Specimen::low(),
                stun_ticks: 72,
                stun_radius: 360,
                shard_brambles: 4,
                shard_radius: 175,
                stun_on_removal: Some(true),
            }],
            bedlams: vec![BedlamActive {
                caster,
                angle_brads: 8192,
                brads_per_tick: 1456,
                roaming_radius: 200,
                attack_radius: 300,
                damage: 150,
                target_count: 3,
                interval: 8,
                next_attack_in: 4,
                ticks_left: 120,
                damage_amp_bp: rules::NOMINAL_BP,
            }],
            terrorizes: vec![TerrorizeFlight {
                caster,
                pos: Vec2::from_ints(500, 200),
                dest: Vec2::from_ints(650, 400),
                radius: 550,
                fear_ticks: 96,
                impact_damage: 500,
                out_speed: 2000,
                return_speed: 800,
                returning: true,
                damage_amp_bp: rules::NOMINAL_BP,
            }],
        }
    }
}

impl World {
    /// Whether `unit` is currently untargetable by enemies (Dark Willow's Shadow Realm).
    pub fn is_untargetable(&self, unit: Entity) -> bool {
        self.modifiers.get(unit).is_some_and(|m| {
            m.active()
                .any(|h| h.kind.effect_id() == EffectId::SHADOW_REALM_BUFF)
        })
    }

    /// Fountain destination when `entity` is feared by Dark Willow's Terrorize.
    pub(crate) fn terrorize_flee_pos(&self, entity: Entity) -> Option<Vec2> {
        let immune = self.is_debuff_immune(entity);
        let has_terror = self.modifiers.get(entity)?.active().any(|h| {
            h.kind.effect_id() == EffectId::DARK_WILLOW_FEAR
                && !crate::game::modifier_suppressed_by_immunity(h, immune)
        });
        if !has_terror {
            return None;
        }
        match self.team.get(entity).copied()? {
            Team::Radiant => Some(self.map.fountains[0]),
            Team::Dire => Some(self.map.fountains[1]),
            Team::Neutral => None,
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
                mods.active()
                    .any(|held| held.kind.effect_id() == EffectId::SHADOW_REALM_BUFF)
            });
        let (hp, mana) = if empowered {
            ("hp_regen_amp_out_of_world", "mana_regen_amp_out_of_world")
        } else {
            ("hp_regen_amp", "mana_regen_amp")
        };
        let data = &DARK_WILLOW_PIXIE_DUST;
        (data.value(hp).at(0).int(), data.value(mana).at(0).int())
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn_bramble_ring(
        &mut self,
        caster: Entity,
        center: Vec2,
        ring_radius: i32,
        count: usize,
        angle_offset_brads: i32,
        arm_ticks: u16,
        duration_ticks: u16,
        bm_level: usize,
    ) {
        let Some(side) = self.team.get(caster).copied() else {
            return;
        };
        let latch_radius = self.ab_int(caster, &DARK_WILLOW_BRAMBLE_MAZE, "latch_range", bm_level);
        let latch_ticks = self
            .ab_ticks(
                caster,
                &DARK_WILLOW_BRAMBLE_MAZE,
                "latch_duration",
                bm_level,
            )
            .clamp(1, u32::from(u16::MAX)) as u16;
        let dmg_per_tick = self.ab_int(
            caster,
            &DARK_WILLOW_BRAMBLE_MAZE,
            "damage_per_tick",
            bm_level,
        );
        let scaled_r = self.widened_of(caster, ring_radius);
        let step = if count > 0 {
            65_536 / (count as i32)
        } else {
            0
        };
        for i in 0..count {
            let ang = Angle {
                brads: ((angle_offset_brads + step * (i as i32)) & 0xFFFF) as u16,
            };
            let pos = clamp_to_map(point_ahead(center, ang, scaled_r));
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
                arm_left: arm_ticks,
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
        let placement_range =
            self.ab_int(caster, &DARK_WILLOW_BRAMBLE_MAZE, "placement_range", idx);
        let count = self
            .ab_int(caster, &DARK_WILLOW_BRAMBLE_MAZE, "placement_count", idx)
            .clamp(1, 16) as usize;
        let duration = self
            .ab_ticks(caster, &DARK_WILLOW_BRAMBLE_MAZE, "placement_duration", idx)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let arm = self
            .ab_ticks(
                caster,
                &DARK_WILLOW_BRAMBLE_MAZE,
                "initial_creation_delay",
                idx,
            )
            .min(u32::from(u16::MAX)) as u16;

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
            arm,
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
            .ab_ticks(caster, &DARK_WILLOW_SHADOW_REALM, "duration", idx)
            .max(1);
        let max_damage = self.ab_int(caster, &DARK_WILLOW_SHADOW_REALM, "damage", idx);
        let range_bonus = self.ab_int(caster, &DARK_WILLOW_SHADOW_REALM, "attack_range_bonus", idx);
        let max_dmg_ticks = self
            .ab_ticks(
                caster,
                &DARK_WILLOW_SHADOW_REALM,
                "max_damage_duration",
                idx,
            )
            .clamp(1, u32::from(u16::MAX)) as u16;
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);

        self.disjoint(caster);
        self.apply_ability_mod(
            caster,
            ModifierKind::StatMod {
                effect: EffectId::SHADOW_REALM_BUFF,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta {
                    attack_range: range_bonus as i16,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::PHASED,
            },
            Some(caster),
            AbilityId::SHADOW_REALM,
            Some(duration),
        );
        self.refresh_stats_of(caster);

        self.dark_willow
            .shadow_realms
            .retain(|s| s.caster != caster);
        self.dark_willow.shadow_realms.push(ShadowRealmState {
            caster,
            started_tick: self.tick,
            max_damage,
            max_damage_ticks: max_dmg_ticks,
            damage_amp_bp: amp,
        });
        true
    }

    /// Called when `attacker` launches an attack: snapshots Shadow Realm bonus Magical damage
    /// and ends Shadow Realm unless `attacker` owns Aghanim's Scepter.
    pub(super) fn take_shadow_realm_damage(&mut self, attacker: Entity) -> Option<(i32, i32)> {
        let pos = self
            .dark_willow
            .shadow_realms
            .iter()
            .position(|s| s.caster == attacker)?;
        if !self.is_untargetable(attacker) {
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
            self.remove_modifiers_where(attacker, RemovalReason::Teardown, |h| {
                h.kind.effect_id() == EffectId::SHADOW_REALM_BUFF
            });
            self.refresh_stats_of(attacker);
        }
        (bonus > 0).then_some((bonus, state.damage_amp_bp))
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
            .ab_ticks(caster, &DARK_WILLOW_CURSED_CROWN, "delay", idx)
            .max(1);
        let stun_ticks = self
            .ab_ticks(caster, &DARK_WILLOW_CURSED_CROWN, "stun_duration", idx)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let stun_radius = self.ab_int(caster, &DARK_WILLOW_CURSED_CROWN, "stun_radius", idx);
        let shard_brambles = self
            .ab_int(
                caster,
                &DARK_WILLOW_CURSED_CROWN,
                "shard_bramble_amount",
                idx,
            )
            .clamp(0, 16) as u8;
        let shard_radius =
            self.ab_int(caster, &DARK_WILLOW_CURSED_CROWN, "shard_spawn_radius", idx);

        self.apply_ability_mod(
            uc.target,
            ModifierKind::StatMod {
                effect: EffectId::CURSED_CROWN,
                dispel: CoreDispel::Basic,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::NONE,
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
            let enemies = self.enemies_in_radius(crown.caster, center, crown.stun_radius, true);
            for e in enemies {
                if !self.is_debuff_immune(e) {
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
        }
        if crown.shard_brambles > 0 {
            let bm_lvl = usize::from(self.carried_level(crown.caster, AbilityId::BRAMBLE_MAZE))
                .saturating_sub(1)
                .min(3);
            let dur = self
                .ab_ticks(
                    crown.caster,
                    &DARK_WILLOW_BRAMBLE_MAZE,
                    "extra_brambles_placement_duration",
                    bm_lvl,
                )
                .clamp(1, u32::from(u16::MAX)) as u16;
            self.spawn_bramble_ring(
                crown.caster,
                center,
                crown.shard_radius,
                usize::from(crown.shard_brambles),
                0,
                0,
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
        // Cannot cast Bedlam while Terrorize wisp is out.
        if self
            .dark_willow
            .terrorizes
            .iter()
            .any(|t| t.caster == caster)
        {
            return false;
        }
        let idx = level.min(2);
        let duration = self
            .ab_ticks(caster, &DARK_WILLOW_BEDLAM, "roaming_duration", idx)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let interval = self
            .ab_ticks(caster, &DARK_WILLOW_BEDLAM, "attack_interval", idx)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let damage = self.ab_int(caster, &DARK_WILLOW_BEDLAM, "attack_damage", idx);
        let attack_radius = self.ab_int(caster, &DARK_WILLOW_BEDLAM, "attack_radius", idx);
        let roaming_radius = self.ab_int(caster, &DARK_WILLOW_BEDLAM, "roaming_radius", idx);
        let rot_ticks = self
            .ab_ticks(
                caster,
                &DARK_WILLOW_BEDLAM,
                "roaming_seconds_per_rotation",
                idx,
            )
            .max(1);
        let brads_per_tick = 65_536 / (rot_ticks as i32);
        let target_count = self
            .ab_int(caster, &DARK_WILLOW_BEDLAM, "target_count", idx)
            .clamp(1, 16) as u8;
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);

        self.apply_ability_mod(
            caster,
            ModifierKind::StatMod {
                effect: EffectId::DARK_WILLOW_BEDLAM,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::NONE,
            },
            Some(caster),
            AbilityId::BEDLAM,
            Some(u32::from(duration)),
        );
        self.dark_willow.bedlams.retain(|b| b.caster != caster);
        if self.dark_willow.bedlams.len() >= MAX_BEDLAMS {
            self.dark_willow.bedlams.remove(0);
        }
        self.dark_willow.bedlams.push(BedlamActive {
            caster,
            angle_brads: 0,
            brads_per_tick,
            roaming_radius: self.widened_of(caster, roaming_radius).to_int(),
            attack_radius,
            damage,
            target_count,
            interval,
            next_attack_in: interval,
            ticks_left: duration,
            damage_amp_bp: amp,
        });
        true
    }

    /// R — Terrorize (`dark_willow_terrorize`): sends Jex to target point, fearing enemies
    /// back toward their fountain (and dealing L25L Magical impact damage). Mutually exclusive
    /// with Bedlam.
    pub(crate) fn cast_terrorize(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        if self.dark_willow.bedlams.iter().any(|b| b.caster == caster) {
            return false;
        }
        let idx = level.min(2);
        let Some((from, dest, _side)) =
            self.validate_point_cast(caster, AbilityId::TERRORIZE, target, None)
        else {
            return false;
        };
        let radius = self.ab_int(caster, &DARK_WILLOW_TERRORIZE, "destination_radius", idx);
        let fear_ticks = self
            .ab_ticks(
                caster,
                &DARK_WILLOW_TERRORIZE,
                "destination_status_duration",
                idx,
            )
            .clamp(1, u32::from(u16::MAX)) as u16;
        let impact_damage = self.ab_int(caster, &DARK_WILLOW_TERRORIZE, "impact_damage", idx);
        let out_speed = self
            .ab_int(
                caster,
                &DARK_WILLOW_TERRORIZE,
                "destination_travel_speed",
                idx,
            )
            .max(1);
        let return_speed = self
            .ab_int(caster, &DARK_WILLOW_TERRORIZE, "return_travel_speed", idx)
            .max(1);
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);

        self.dark_willow.terrorizes.retain(|t| t.caster != caster);
        if self.dark_willow.terrorizes.len() >= MAX_TERRORIZES {
            self.dark_willow.terrorizes.remove(0);
        }
        self.dark_willow.terrorizes.push(TerrorizeFlight {
            caster,
            pos: from,
            dest,
            radius,
            fear_ticks,
            impact_damage,
            out_speed,
            return_speed,
            returning: false,
            damage_amp_bp: amp,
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
            let enemies = self.enemies_in_radius(bush.caster, bush.pos, bush.latch_radius, true);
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
            self.apply_ability_mod(
                victim,
                ModifierKind::Periodic {
                    effect: EffectId::BRAMBLE_MAZE_ROOT,
                    dispel: CoreDispel::Basic,
                    interval_ticks: bramble_interval,
                    amount: dmg_per_tick,
                    kind: DamageKind::Magical,
                    is_heal: false,
                    lethal: true,
                    since: self.tick,
                    delta: StatDelta::ZERO,
                    flags: ModFlags::ROOTED,
                },
                Some(caster),
                AbilityId::BRAMBLE_MAZE,
                Some(u32::from(latch_ticks)),
            );
            self.refresh_stats_of(victim);
        }
    }

    fn tick_shadow_realms(&mut self) {
        let mut expired_realms = Vec::new();
        for s in &self.dark_willow.shadow_realms {
            if !self.alive(s.caster) || !self.is_untargetable(s.caster) {
                expired_realms.push(s.caster);
            }
        }
        if !expired_realms.is_empty() {
            self.dark_willow
                .shadow_realms
                .retain(|s| !expired_realms.contains(&s.caster));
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
        let mut bedlam_zaps: Vec<(Entity, Entity, i32, i32)> = Vec::new();
        let mut bi = 0;
        while bi < self.dark_willow.bedlams.len() {
            let mut b = self.dark_willow.bedlams[bi];
            if !self.alive(b.caster) || b.ticks_left == 0 {
                self.dark_willow.bedlams.remove(bi);
                continue;
            }
            b.ticks_left -= 1;
            b.angle_brads = (b.angle_brads + b.brads_per_tick) & 0xFFFF;
            if b.next_attack_in <= 1 {
                b.next_attack_in = b.interval;
                if let Some(c_pos) = self.pos(b.caster) {
                    let wisp_pos = point_ahead(
                        c_pos,
                        Angle {
                            brads: b.angle_brads as u16,
                        },
                        rules::units(b.roaming_radius),
                    );
                    let mut enemies =
                        self.enemies_in_radius(b.caster, wisp_pos, b.attack_radius, true);
                    enemies.sort_by_key(|&e| {
                        let d2 = self
                            .pos(e)
                            .map_or(i64::MAX, |p| p.distance_squared(wisp_pos));
                        (!self.is_hero(e), d2, e.index().0)
                    });
                    for target in enemies.into_iter().take(usize::from(b.target_count)) {
                        bedlam_zaps.push((b.caster, target, b.damage, b.damage_amp_bp));
                    }
                }
            } else {
                b.next_attack_in -= 1;
            }
            self.dark_willow.bedlams[bi] = b;
            bi += 1;
        }
        for (caster, target, damage, amp) in bedlam_zaps {
            self.push_spell_hit(
                Some(caster),
                AbilityId::BEDLAM,
                target,
                damage,
                DamageKind::Magical,
                amp,
            );
        }
    }

    fn tick_terrorizes(&mut self) {
        let mut impacts: Vec<TerrorizeFlight> = Vec::new();
        let mut ti = 0;
        while ti < self.dark_willow.terrorizes.len() {
            let mut t = self.dark_willow.terrorizes[ti];
            if !t.returning {
                let step = Fixed::from_ratio(t.out_speed, rules::TICKS_PER_SECOND as i32);
                t.pos = move_towards(t.pos, t.dest, step);
                if t.pos == t.dest {
                    impacts.push(t);
                    t.returning = true;
                }
                self.dark_willow.terrorizes[ti] = t;
                ti += 1;
            } else {
                let Some(home) = self.pos(t.caster).filter(|_| self.alive(t.caster)) else {
                    self.dark_willow.terrorizes.remove(ti);
                    continue;
                };
                let step = Fixed::from_ratio(t.return_speed, rules::TICKS_PER_SECOND as i32);
                t.pos = move_towards(t.pos, home, step);
                if t.pos == home {
                    self.dark_willow.terrorizes.remove(ti);
                } else {
                    self.dark_willow.terrorizes[ti] = t;
                    ti += 1;
                }
            }
        }
        for imp in impacts {
            let enemies = self.enemies_in_radius(imp.caster, imp.dest, imp.radius, true);
            for e in enemies {
                if imp.impact_damage > 0 {
                    self.push_spell_hit(
                        Some(imp.caster),
                        AbilityId::TERRORIZE,
                        e,
                        imp.impact_damage,
                        DamageKind::Magical,
                        imp.damage_amp_bp,
                    );
                }
                self.apply_ability_mod(
                    e,
                    ModifierKind::StatMod {
                        effect: EffectId::DARK_WILLOW_FEAR,
                        dispel: CoreDispel::Basic,
                        stackable: false,
                        delta: StatDelta::ZERO,
                        flags: ModFlags::FEARED,
                    },
                    Some(imp.caster),
                    AbilityId::TERRORIZE,
                    Some(u32::from(imp.fear_ticks)),
                );
                self.refresh_stats_of(e);
            }
        }
    }

    /// Cleans up Dark Willow runtime state on Death, Reincarnation, or ResetHero.
    pub(crate) fn teardown_dark_willow(&mut self, entity: Entity, full: bool) {
        self.dark_willow
            .shadow_realms
            .retain(|s| s.caster != entity);
        self.dark_willow
            .cursed_crowns
            .retain(|c| c.target != entity && (!full || c.caster != entity));
        self.dark_willow.bedlams.retain(|b| b.caster != entity);
        self.dark_willow.terrorizes.retain(|t| t.caster != entity);
        if full {
            self.dark_willow.brambles.retain(|b| b.caster != entity);
        }
    }
}
