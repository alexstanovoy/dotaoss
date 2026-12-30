//! Dark Willow (`npc_dota_hero_dark_willow`) abilities: Bramble Maze, Shadow Realm,
//! Cursed Crown, Bedlam, Pixie Dust (innate), and Terrorize.

use dotaoss_core::heroes::dark_willow::data::DARK_WILLOW_PIXIE_DUST_V;
use dotaoss_core::{clamp_to_map, point_ahead, rules};
use dotaoss_proto::{AbilityId, Angle, EffectId, RejectReason, Team, Vec2};

use crate::engine::{Specimen, StateHash};
use crate::game::{Entity, IdleState, World, push_bounded};
use dotaoss_core::heroes::dark_willow::data::DARK_WILLOW_BRAMBLE_MAZE_V;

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

/// Active Shadow Realm buff state for fade-delayed phasing/untargetability and ramping bonus Magical attack damage.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ShadowRealmState {
    pub caster: Entity,
    pub level: u8,
    pub started_tick: u32,
    pub fade_left: u16,
    pub duration: u32,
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
    pub attack_interval: u16,
    pub cooldown_left: u16,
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
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0x95)]
pub struct DarkWillowState {
    pub brambles: Vec<BrambleBush>,
    pub shadow_realms: Vec<ShadowRealmState>,
    pub cursed_crowns: Vec<CursedCrownPending>,
    pub bedlams: Vec<BedlamActive>,
}

impl World {
    /// Fountain destination when `entity` is feared by Dark Willow's Terrorize.
    pub fn terrorize_flee_pos(&self, entity: Entity) -> Option<Vec2> {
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
    pub fn pixie_dust_regen_amp(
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
    pub fn spawn_bramble_ring(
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
            push_bounded(
                &mut self.dark_willow.brambles,
                MAX_BRAMBLES,
                BrambleBush {
                    caster,
                    side,
                    pos,
                    latch_radius,
                    latch_ticks,
                    damage_per_tick: dmg_per_tick,
                    arm_left: arm_ticks(i),
                    ticks_left: duration_ticks,
                },
            );
        }
    }
    /// Refuses a Bedlam while the wisp is out on a Terrorize. What refuses a Terrorize while it
    /// circles her is [`dotaoss_core::admission::recast_blocking_effect`].
    pub fn dark_willow_refusal(&self, caster: Entity, ability: AbilityId) -> Option<RejectReason> {
        (ability == AbilityId::BEDLAM && self.terrorize_wisp_flies(caster))
            .then_some(RejectReason::Disabled)
    }
}
