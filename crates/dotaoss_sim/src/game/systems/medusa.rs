//! Medusa (`npc_dota_hero_medusa`) abilities: Split Shot, Mystic Snake, Gorgon's Grasp,
//! Cold Blooded (Shard), Mana Shield (innate), and Stone Gaze.

use dotaoss_core::cos_str_to_brads;

use dotaoss_core::heroes::medusa::data::{
    MEDUSA_STONE_GAZE_V as STONE_GAZE_V, MEDUSA_STONE_GAZE_VISION_CONE_RAW,
};

/// Stone Gaze facing half-angle in brads, hoisted from exact VPK `vision_cone` (`"0.08715"` ->
/// `15474` brads = `85.00°`) without milli truncation.
pub const STONE_GAZE_HALF_ANGLE_BRADS: u16 = cos_str_to_brads(MEDUSA_STONE_GAZE_VISION_CONE_RAW);
const _: () = assert!(STONE_GAZE_V.vision_cone.first().0 == 87);

/// Maximum retaliation distance for Cold Blooded (7.42a).
pub const COLD_BLOODED_RANGE: i32 = 2_000;
