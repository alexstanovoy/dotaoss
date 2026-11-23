//! Dota's Area of Effect bonus: world units a carrier's Chasm Stone adds to every radius its
//! script marks `affected_by_aoe_increase`; one not marked (a cast range, a hook's width) is
//! left as it is.

/// A radius of `radius` world units widened by an AoE bonus of `bonus`: Dota adds the bonus
/// ("Effective radius increased from 350 to 400 due to item's built-in Area of Effect bonus",
/// 7.41b Gleipnir).
pub const fn widened(radius: i32, bonus: i32) -> i32 {
    radius + bonus
}

/// The values of bota's heroes' abilities that an AoE bonus widens, by ability and value key:
/// those their scripts mark `affected_by_aoe_increase`. An install-gated test of `import_items`
/// holds this list to the install's; each is read through [`widened`] where bota uses it. The
/// items' marks come with their rows ([`ItemData::aoe`](crate::ItemData::aoe)).
pub const AOE_ABILITY_VALUES: [(&str, &str); 36] = [
    ("axe_berserkers_call", "radius"),
    ("axe_counter_helix", "radius"),
    ("axe_culling_blade", "speed_aoe"),
    ("lion_finger_of_death", "cleave_distance"),
    ("lion_finger_of_death", "cleave_ending_width"),
    ("lion_finger_of_death", "cleave_starting_width"),
    ("lion_finger_of_death", "splash_radius"),
    ("lion_impale", "width"),
    ("lion_voodoo", "radius"),
    ("nevermore_shadowraze1", "shadowraze_radius"),
    ("nevermore_shadowraze2", "shadowraze_radius"),
    ("nevermore_shadowraze3", "shadowraze_radius"),
    ("nevermore_dark_lord", "presence_radius"),
    ("nevermore_requiem", "requiem_radius"),
    ("nevermore_requiem", "requiem_line_width_start"),
    ("nevermore_requiem", "requiem_line_width_end"),
    ("pudge_rot", "rot_radius"),
    ("pudge_innate_graft_flesh", "flesh_heap_range"),
    ("queenofpain_blink", "shard_aoe"),
    ("queenofpain_bondage", "radius"),
    ("queenofpain_scream_of_pain", "area_of_effect"),
    ("queenofpain_shadow_strike", "aoe_radius"),
    ("queenofpain_sonic_wave", "final_aoe"),
    ("queenofpain_sonic_wave", "knockback_distance"),
    ("queenofpain_succubus", "close_radius"),
    ("queenofpain_succubus", "max_radius"),
    ("sven_great_cleave", "cleave_distance"),
    ("sven_great_cleave", "cleave_ending_width"),
    ("sven_storm_bolt", "bolt_aoe"),
    ("sven_storm_bolt", "vision_radius"),
    ("sven_warcry", "radius"),
    ("sven_warcry", "shard_radius"),
    ("witch_doctor_death_ward", "bounce_radius"),
    ("witch_doctor_maledict", "radius"),
    ("witch_doctor_paralyzing_cask", "bounce_range"),
    ("witch_doctor_voodoo_restoration", "radius"),
];
