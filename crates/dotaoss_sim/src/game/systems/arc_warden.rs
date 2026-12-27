//! Arc Warden (`npc_dota_hero_arc_warden`) abilities: Flux, Magnetic Field, Spark Wraith,
//! Runic Infusion and Tempest Double.
//!
//! The double carries its own copies of Boots of Travel and the town portal scroll, but does not
//! channel a teleport yet: a teleport channel belongs to a seat, on the server and on the wire
//! (`TeleportView`), so one seat cannot show two concurrent channels. Teleporting the double
//! needs a per-body teleport protocol extension after 1.0.0.

use dotaoss_core::UnitTargets;
use dotaoss_proto::AbilityId;

use crate::engine::Entity;
use crate::game::{GroundZone, HeroBodyRole, SparkWraith, World};

/// Ticks a Magnetic Field's bonus outlasts the last pass that renewed it.
pub const FIELD_LINGER_TICKS: u32 = 2;

/// The kinds a Flux counts company among and a wraith picks its victim from.
pub const SPELL_TARGETS: UnitTargets = UnitTargets::HERO.and(UnitTargets::CREEP);
/// Everything a Magnetic Field reaches but buildings (`affects_buildings "0"`).
pub const FIELD_TARGETS: UnitTargets = UnitTargets::HERO
    .and(UnitTargets::BASIC)
    .and(UnitTargets::OTHER);

pub fn wraith_vision_zone(wraith: &SparkWraith, vision: i32, lifetime: u32) -> GroundZone {
    GroundZone {
        // It exists to give its side sight of the wraith.
        period: None,
        vision_radius: vision,
        ..GroundZone::new(
            wraith.owner,
            wraith.team,
            AbilityId::SPARK_WRAITH,
            wraith.center,
            0,
            lifetime,
        )
    }
}

impl World {
    /// Whether the body is a Tempest Double, which cannot cast Tempest Double itself.
    pub fn is_tempest_double(&self, unit: Entity) -> bool {
        matches!(
            self.hero_body_role.get(unit),
            Some(HeroBodyRole::TempestDouble { .. })
        )
    }
}
