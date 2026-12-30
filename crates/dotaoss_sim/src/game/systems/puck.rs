//! Puck (`npc_dota_hero_puck`):
//! - Q — Illusory Orb (`puck_illusory_orb`)
//! - W — Waning Rift (`puck_waning_rift`)
//! - E — Phase Shift (`puck_phase_shift`)
//! - D — Ethereal Jaunt (`puck_ethereal_jaunt`, linked sub-ability of Illusory Orb)
//! - R — Dream Coil (`puck_dream_coil`)
//! - Innate — Puckish (`puck_puckish`)

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Inflictor, UnitKind, Vec2};

use crate::engine::{Entity, Specimen, StateHash};
use crate::game::{IdleState, World};
use dotaoss_core::heroes::puck::data::PUCK_PHASE_SHIFT_V;

/// Hard cap on active Dream Coil tethers globally.
pub const MAX_DREAM_COILS: usize = 64;

/// Active Dream Coil leash tether on one enemy hero.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct DreamCoilTether {
    pub owner: Entity,
    pub target: Entity,
    pub center: Vec2,
    pub break_radius: i32,
    pub break_damage: i32,
    pub break_stun_ticks: u16,
    pub snapped: bool,
    pub attack_rate_pct: u32,
    pub attack_progress: u64,
}

/// Curved Illusory Orb bound: destroyed once it leaves its maximum cast distance from origin.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct CurvedOrbLimit {
    pub orb: Entity,
    pub origin: Vec2,
    pub max_range: i32,
}

/// Runtime state for Puck abilities. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, StateHash, Specimen, IdleState)]
#[state_hash(ext = 0x79)]
pub struct PuckState {
    pub coils: Vec<DreamCoilTether>,
    pub curved_orbs: Vec<CurvedOrbLimit>,
}

impl DreamCoilTether {
    pub fn owns_modifier(self, held: &crate::game::Modifier) -> bool {
        held.source == Some(self.owner)
            && held.inflictor == Some(Inflictor::Ability(Ab::DREAM_COIL))
            && held.kind.effect_id()
                == if self.snapped {
                    Ef::DREAM_COIL_BREAK_STUN
                } else {
                    Ef::DREAM_COIL
                }
    }
}

impl World {
    pub fn phase_shift_attack_rider(
        &self,
        caster: Entity,
        target: Entity,
        riders: &mut crate::game::Riders,
    ) {
        let level = self.carried_level(caster, Ab::PHASE_SHIFT);
        if level == 0
            || !self.has_shard(caster)
            || self.wears_illusion(caster)
            || !self.foes(caster, target)
            || self.kind.get(target).is_none_or(|&kind| {
                dotaoss_core::kind_def(kind).structure
                    || matches!(kind, UnitKind::Ward | UnitKind::Courier)
            })
        {
            return;
        }
        let damage = self.lv_int(
            caster,
            &PUCK_PHASE_SHIFT_V.shard_bonus_damage,
            usize::from(level - 1),
        );
        riders.add(crate::game::Rider {
            inflictor: Inflictor::Ability(Ab::PHASE_SHIFT),
            kind: crate::game::RiderKind::Magic { damage },
        });
    }
}
