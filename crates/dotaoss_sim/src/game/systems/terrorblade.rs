//! Terrorblade (`npc_dota_hero_terrorblade`), Dota 7.42a:
//! - Q — Reflection (`terrorblade_reflection`)
//! - W — Conjure Image (`terrorblade_conjure_image`)
//! - E — Metamorphosis (`terrorblade_metamorphosis`)
//! - D (Shard) — Demon Zeal (`terrorblade_demon_zeal`)
//! - F (Scepter) — Terror Wave (`terrorblade_terror_wave`)
//! - R — Sunder (`terrorblade_sunder`)
//! - Innate — Dark Unity (`terrorblade_dark_unity`)

use dotaoss_proto::{EffectId as Ef, Team, Vec2};

use crate::engine::{Entity, Specimen, StateHash};
use crate::game::{IdleState, World};
use dotaoss_core::heroes::terrorblade::data::TERRORBLADE_SUNDER_V;

/// Bounded caps for Terrorblade illusions and rings.
pub const MAX_REFLECTION_ILLUSIONS_PER_OWNER: usize = 10;
pub const MAX_TERROR_WAVES_PER_OWNER: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq, Specimen, StateHash)]
pub struct TerrorWaveRing {
    pub owner: Entity,
    pub team: Team,
    pub center: Vec2,
    pub delay_ticks: u32,
    pub elapsed_ticks: u32,
    pub max_radius: i32,
    pub speed: i32,
    pub damage: i32,
    pub fear_ticks: u32,
    pub hit: Vec<Entity>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ReflectionLink {
    pub owner: Entity,
    pub illusion: Option<Entity>,
    pub victim: Entity,
    pub dealt_bp: i32,
    pub potency_pct: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct MetamorphosisTransition {
    pub owner: Entity,
    pub level: u8,
    pub ready_at: u32,
    pub duration: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0x44)]
pub struct TerrorbladeState {
    pub terror_waves: Vec<TerrorWaveRing>,
    pub reflections: Vec<ReflectionLink>,
    pub transformations: Vec<MetamorphosisTransition>,
}

pub fn take_metamorphosis_base_damage(effect: Ef, delta: &mut dotaoss_core::StatDelta) -> i32 {
    if effect == Ef::METAMORPHOSIS {
        i32::from(std::mem::take(&mut delta.damage))
    } else {
        0
    }
}

impl World {
    pub fn is_reflection(&self, unit: Entity) -> bool {
        self.illusion.contains(unit) && self.has_effect(unit, Ef::REFLECTION_ILLUSION)
    }
    pub fn reflection_target(&self, unit: Entity) -> Option<Entity> {
        if !self.is_reflection(unit) {
            return None;
        }
        self.terrorblade
            .reflections
            .iter()
            .find(|link| link.illusion == Some(unit))
            .map(|link| link.victim)
            .filter(|&victim| !self.reflection_suppressed(victim))
    }
    pub fn demon_zeal_locked(&self, unit: Entity) -> bool {
        self.metamorphosis_on(unit).is_some()
            || self
                .terrorblade
                .transformations
                .iter()
                .any(|entry| entry.owner == unit)
    }
    pub fn sunder_minimum(&self, caster: Entity, level: usize) -> i32 {
        self.lv_int(caster, &TERRORBLADE_SUNDER_V.hit_point_minimum_pct, level)
            .clamp(0, 100)
    }
}
