//! Shadow Shaman (`npc_dota_hero_shadow_shaman`) abilities: Ether Shock, Hex (Voodoo),
//! Shackles, Fowl Play (innate), Urnaconda (Shard), and Mass Serpent Ward.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Inflictor};

use crate::engine::Entity;
use crate::game::World;
use dotaoss_core::heroes::shadow_shaman::data::SHADOW_SHAMAN_SHACKLES_V as SHACKLES_V;

/// Execute abilities bypass Fowl Play's lethal damage save.
pub fn fowl_play_can_save(inflictor: Option<Inflictor>) -> bool {
    !matches!(
        inflictor,
        Some(Inflictor::Ability(Ab::REAPERS_SCYTHE | Ab::CULLING_BLADE))
    )
}

/// The one-based beat of the entire Shackles damage budget.
pub fn beat_share(total: i32, beats: i32, beat: i32) -> dotaoss_core::Damage {
    let beats = i64::from(beats.max(1));
    let beat = i64::from(beat);
    dotaoss_core::Damage::whole(total).slice(
        (beat - 1).clamp(0, beats),
        beat.clamp(0, beats),
        beats,
    )
}

impl World {
    /// Whether `ability` is a Shackles that binds `on`, a Serpent Ward of its caster's side: the
    /// Scepter's does.
    pub fn can_shackle_ward(&self, caster: Entity, ability: Ab, on: Entity) -> bool {
        ability == Ab::SHACKLES
            && self.has_effect(on, Ef::SERPENT_WARD)
            && !self.foes(caster, on)
            && self.lv_int(caster, &SHACKLES_V.alt_cast_on_allies, 0) > 0
    }
}
