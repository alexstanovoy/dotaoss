//! The values of hero abilities left out of the typed values, and why: a part of its ability
//! bota does not model, a facet bota does not play, a number a rule takes from elsewhere, or one
//! only the client's tooltip shows. Every other value is typed, and the coverage gate of
//! [`crate::wiring`] holds every typed value to a rule that reads it, so a hero joins with each
//! value it types read and each value it does not read named here. A value left out stays among
//! its row's values, where the talents and upgrades that change it still name it.

use crate::coverage::{self, Fate, Policy, Reason};

const UNMODELLED: Fate = Fate::LeftOut(Reason::Unmodelled);
const ELSEWHERE: Fate = Fate::LeftOut(Reason::ModelledElsewhere);
const TOOLTIP: Fate = Fate::LeftOut(Reason::Presentation);

/// Each left-out value as `ability.value`, by hero.
pub const POLICY: Policy = Policy {
    table: "ability_value",
    keys: &[
        // Invoker: the spells' end vision, Ice Wall's Scepter vector cast and glacier, the
        // facets' orb focus and Cold Snap's heal talent are not modelled. The orbs' level caps
        // are their `MaxLevel`, Invoke's levels its grant, and Melting Strike reads its own row.
        ("invoker_chaos_meteor.end_vision_duration", UNMODELLED),
        ("invoker_chaos_meteor.stun_duration", UNMODELLED),
        ("invoker_chaos_meteor.vision_distance", UNMODELLED),
        ("invoker_cold_snap.freeze_heal", UNMODELLED),
        ("invoker_deafening_blast.end_vision_duration", UNMODELLED),
        ("invoker_emp.damage_barriers", UNMODELLED),
        ("invoker_exort.facet_bonus_levels", UNMODELLED),
        ("invoker_exort.max_level", ELSEWHERE),
        ("invoker_exort.upgrade_at_level", UNMODELLED),
        ("invoker_forge_spirit.armor_per_attack", ELSEWHERE),
        ("invoker_ice_wall.glacier_formation_delay", UNMODELLED),
        ("invoker_ice_wall.glacier_formation_speed", UNMODELLED),
        ("invoker_ice_wall.vector_cast_range", UNMODELLED),
        ("invoker_invoke.first_ability_level", ELSEWHERE),
        ("invoker_invoke.max_invoked_spells", ELSEWHERE),
        ("invoker_invoke.second_ability_level", ELSEWHERE),
        ("invoker_invoke.third_ability_level", ELSEWHERE),
        ("invoker_quas.facet_bonus_levels", UNMODELLED),
        ("invoker_quas.max_level", ELSEWHERE),
        ("invoker_quas.upgrade_at_level", UNMODELLED),
        ("invoker_tornado.end_vision_duration", UNMODELLED),
        ("invoker_tornado.vision_distance", UNMODELLED),
        ("invoker_wex.facet_bonus_levels", UNMODELLED),
        ("invoker_wex.max_level", ELSEWHERE),
        ("invoker_wex.upgrade_at_level", UNMODELLED),
        // Kez values reserved for the Shard's backstab angle and the lifesteal and parry talents.
        // The rules supply the parry's half plane and the hero-only parry and marks.
        ("kez_grappling_claw.lifesteal_pct", UNMODELLED),
        ("kez_kazurai_katana.backstab_angle", UNMODELLED),
        ("kez_raptor_dance.hard_dispel", UNMODELLED),
        ("kez_raptor_dance.magic_resist", UNMODELLED),
        ("kez_ravens_veil.apply_parry_bonus", UNMODELLED),
        ("kez_ravens_veil.fade_delay", UNMODELLED),
        ("kez_ravens_veil.mark_only_heroes", ELSEWHERE),
        ("kez_ravens_veil.slow", UNMODELLED),
        ("kez_shodo_sai.forward_angle", ELSEWHERE),
        ("kez_shodo_sai.parry_only_heroes", ELSEWHERE),
        ("kez_switch_weapons.katana_base_ms", UNMODELLED),
        ("kez_switch_weapons.sai_base_ms", UNMODELLED),
        ("kez_talon_toss.attack_factor", UNMODELLED),
        // Morphling: Morph's Scepter echoes and Ebb and Flow's swell, whose 6997 tooltips are
        // commented out, are not modelled, nor Adaptive Strike's zero extra targets and
        // Waveform's zero charges; the model scales are the client's.
        ("morphling_adaptive_strike_agi.extra_targets", UNMODELLED),
        ("morphling_ebb_and_flow.max_swell_duration", UNMODELLED),
        ("morphling_ebb_and_flow.model_scale", TOOLTIP),
        ("morphling_ebb_and_flow.model_scale_max", TOOLTIP),
        ("morphling_ebb_and_flow.model_scale_min", TOOLTIP),
        ("morphling_ebb_and_flow.stats_pct", UNMODELLED),
        ("morphling_ebb_and_flow.swell_down_duration", UNMODELLED),
        ("morphling_ebb_and_flow.swell_duration", UNMODELLED),
        ("morphling_ebb_and_flow.swell_up_duration", UNMODELLED),
        (
            "morphling_replicate.scepter_echo_appear_distance",
            UNMODELLED,
        ),
        ("morphling_replicate.scepter_echo_cast_delay", UNMODELLED),
        ("morphling_replicate.scepter_echo_count", UNMODELLED),
        (
            "morphling_replicate.scepter_echo_damage_falloff_pct",
            UNMODELLED,
        ),
        (
            "morphling_replicate.scepter_echo_damage_outgoing_pct",
            UNMODELLED,
        ),
        (
            "morphling_replicate.scepter_echo_damage_second_tooltip_only",
            TOOLTIP,
        ),
        ("morphling_replicate.scepter_echo_min_model_scale", TOOLTIP),
        (
            "morphling_replicate.scepter_echo_retarget_radius",
            UNMODELLED,
        ),
        (
            "morphling_replicate.scepter_echo_visible_duration",
            UNMODELLED,
        ),
        ("morphling_waveform.AbilityCharges", UNMODELLED),
        // Ringmaster's maximum damage tooltip is separate from the whip's multiplier curve.
        ("ringmaster_tame_the_beasts.damage_max", TOOLTIP),
        // Rubick: Telekinesis's fall and the zero numbers of Fade Bolt's and Spell Steal's
        // unmodelled bonuses are left out; the landing radius is Telekinesis's own, and the
        // Shard's reach is its `max_land_distance`. Its Shard cooldown cut is not modelled.
        ("rubick_fade_bolt.steals_damage", UNMODELLED),
        ("rubick_spell_steal.stolen_debuff_amp", UNMODELLED),
        ("rubick_telekinesis.fall_duration", UNMODELLED),
        (
            "rubick_telekinesis.shard_cooldown_reduction_pct",
            UNMODELLED,
        ),
        (
            "rubick_telekinesis.shard_max_land_distance_bonus_pct",
            ELSEWHERE,
        ),
        ("rubick_telekinesis_land.radius", ELSEWHERE),
        ("rubick_telekinesis_land_self.radius", ELSEWHERE),
        // Arc Warden: Magnetic Field's rune pull and knockback, Runic Infusion's regeneration
        // and Water and Bounty share, and Spark Wraith's second wraith and creep bonus are not
        // modelled. The field's building rule and sure miss, one stack a rune, one wraith target,
        // the Double's ever-held penalty and its blind (read as `max_slow`) are the rules' own.
        ("arc_warden_magnetic_field.affects_buildings", ELSEWHERE),
        ("arc_warden_magnetic_field.evasion_chance", ELSEWHERE),
        ("arc_warden_magnetic_field.knockback_enemies", UNMODELLED),
        (
            "arc_warden_magnetic_field.rune_activate_radius_buffer",
            UNMODELLED,
        ),
        (
            "arc_warden_magnetic_field.rune_pull_falloff_multiplier",
            UNMODELLED,
        ),
        (
            "arc_warden_magnetic_field.rune_pull_max_speed_as_multiplier_of_pull_strength",
            UNMODELLED,
        ),
        ("arc_warden_magnetic_field.rune_pull_radius", UNMODELLED),
        ("arc_warden_magnetic_field.rune_pull_strength", UNMODELLED),
        (
            "arc_warden_runic_infusion.bonus_stacks_per_rune_pickup",
            ELSEWHERE,
        ),
        ("arc_warden_runic_infusion.duration", UNMODELLED),
        ("arc_warden_runic_infusion.regeneration_effect", UNMODELLED),
        (
            "arc_warden_runic_infusion.water_bounty_rune_duration_pct",
            UNMODELLED,
        ),
        ("arc_warden_spark_wraith.creep_damage_bonus_pct", UNMODELLED),
        ("arc_warden_spark_wraith.maximum_targets", ELSEWHERE),
        (
            "arc_warden_spark_wraith.second_wraith_damage_pct",
            UNMODELLED,
        ),
        (
            "arc_warden_spark_wraith.second_wraith_speed_pct",
            UNMODELLED,
        ),
        ("arc_warden_tempest_double.has_debuff", ELSEWHERE),
        // Lone Druid: Entangle's Scepter root on cast, the bear's Scepter cooldown, Spirit Link's
        // active and the zero numbers the script keeps for the bear are not modelled; the bear's
        // gains are its unit's, the tooltips are the client's, and the player-unit roar and
        // two-way link are the rules'.
        (
            "lone_druid_entangle.lone_druid_counters_applied_tooltip",
            TOOLTIP,
        ),
        ("lone_druid_entangle.root_heroes_on_cast", UNMODELLED),
        (
            "lone_druid_savage_roar.only_affects_player_units",
            ELSEWHERE,
        ),
        ("lone_druid_spirit_bear.agility_gain_tooltip", TOOLTIP),
        ("lone_druid_spirit_bear.bear_regen_tooltip", TOOLTIP),
        ("lone_druid_spirit_bear.bonus_bear_armor", UNMODELLED),
        ("lone_druid_spirit_bear.bonus_bear_hp", UNMODELLED),
        (
            "lone_druid_spirit_bear.damage_gain_per_druid_level",
            UNMODELLED,
        ),
        ("lone_druid_spirit_bear.hp_gain_per_druid_level", UNMODELLED),
        ("lone_druid_spirit_bear.intelligence_gain_tooltip", TOOLTIP),
        ("lone_druid_spirit_bear.scepter_gained_cooldown", UNMODELLED),
        ("lone_druid_spirit_bear.strength_gain_tooltip", TOOLTIP),
        ("lone_druid_spirit_link.active_bonus", UNMODELLED),
        ("lone_druid_spirit_link.duration", UNMODELLED),
        ("lone_druid_spirit_link.lifesteal_both_ways", ELSEWHERE),
        ("lone_druid_true_form.transform_bear", UNMODELLED),
        // Chen: the zero numbers of Divine Favor's armor and Penitence's range on Chen are not
        // modelled; the recall waits Persuasion's `teleport_delay`, Divine Favor reaches creeps
        // and Zealot anoints one by rule, and the health share is the client's.
        ("chen_divine_favor.armor", UNMODELLED),
        ("chen_divine_favor.creep_bonus", ELSEWHERE),
        ("chen_holy_persuasion.current_hp_pct_tooltip", TOOLTIP),
        ("chen_holy_persuasion.unsummon_time", ELSEWHERE),
        ("chen_penitence.self_attack_range_bonus", UNMODELLED),
        ("chen_zealot.zealots", ELSEWHERE),
        // Brewmaster: Cinder Brew's stumble, Liquid Courage's
        // Shard drink, the Earth Brewling's slow resistance, Cinder Dash's pull time, the
        // Scepter's items and the Brewlings' Drunken Brawler are not modelled; the stance and
        // Brewling numbers the tooltips show are the client's.
        ("brewmaster_cinder_brew.max_movement", UNMODELLED),
        ("brewmaster_cinder_brew.min_movement", UNMODELLED),
        (
            "brewmaster_drunken_brawler.stance_multiplier_tooltip",
            TOOLTIP,
        ),
        ("brewmaster_earth_spell_immunity.slow_resist", UNMODELLED),
        ("brewmaster_fire_pull.pull_duration", UNMODELLED),
        ("brewmaster_liquid_courage.AbilityCastRange", UNMODELLED),
        ("brewmaster_liquid_courage.min_speed", UNMODELLED),
        ("brewmaster_liquid_courage.speed_toggle_time", UNMODELLED),
        ("brewmaster_primal_split.current_dmg_agi", TOOLTIP),
        ("brewmaster_primal_split.current_hp_agi", TOOLTIP),
        ("brewmaster_primal_split.give_brawler_passive", UNMODELLED),
        ("brewmaster_primal_split.scepter_brewling_items", UNMODELLED),
        (
            "brewmaster_primal_split.tooltip_earth_brewling_damage",
            TOOLTIP,
        ),
        ("brewmaster_primal_split.tooltip_earth_brewling_hp", TOOLTIP),
        (
            "brewmaster_primal_split.tooltip_fire_brewling_damage",
            TOOLTIP,
        ),
        ("brewmaster_primal_split.tooltip_fire_brewling_hp", TOOLTIP),
        (
            "brewmaster_primal_split.tooltip_storm_brewling_damage",
            TOOLTIP,
        ),
        ("brewmaster_primal_split.tooltip_storm_brewling_hp", TOOLTIP),
        // Meepo: the clones' damage and experience penalties, the zero numbers kept for them,
        // Earthbind's Megameepo offset, and Fling's flight and vision are not modelled (every
        // number of Geomancy is); Divided We Stand's learn levels are the core's schedule, and
        // the radius and clone count the tooltips show are the client's.
        ("meepo_divided_we_stand.AbilityDamage", UNMODELLED),
        ("meepo_divided_we_stand.attribute_penalty_pct", UNMODELLED),
        ("meepo_divided_we_stand.dps_penalty_pct", UNMODELLED),
        ("meepo_divided_we_stand.levels_between_upgrades", ELSEWHERE),
        ("meepo_divided_we_stand.max_level", ELSEWHERE),
        ("meepo_divided_we_stand.radius_tooltip", TOOLTIP),
        ("meepo_divided_we_stand.required_level", ELSEWHERE),
        ("meepo_divided_we_stand.tooltip_clones", TOOLTIP),
        ("meepo_divided_we_stand.xp_penalty_pct", UNMODELLED),
        ("meepo_divided_we_stand.xp_penalty_time", UNMODELLED),
        ("meepo_earthbind.megameepo_net_offset", UNMODELLED),
        ("meepo_fling_release.fling_movespeed", UNMODELLED),
        ("meepo_fling_release.vision_radius", UNMODELLED),
        // Obsolete pre-7.42a ability values kept in Valve's KV scripts after mechanics changed or
        // were removed in 7.42a, values read from unit data instead of ability KVs, plus
        // tooltip-only counts/ranges.
        ("ancient_apparition_ice_vortex.drag_speed", UNMODELLED),
        ("bounty_hunter_shuriken_toss.scepter_cooldown", UNMODELLED),
        ("chaos_knight_chaos_strike.creep_multiplier", UNMODELLED),
        (
            "dark_seer_wall_of_replica.scepter_length_multiplier",
            UNMODELLED,
        ),
        ("dazzle_shadow_wave.scepter_cd_increase", UNMODELLED),
        (
            "ember_spirit_activate_fire_remnant.scepter_mana_cost",
            UNMODELLED,
        ),
        ("enigma_demonic_conversion.eidolon_magic_resist", ELSEWHERE),
        ("gyrocopter_flak_cannon.attack_effectiveness", UNMODELLED),
        ("leshrac_split_earth.AbilityDuration", UNMODELLED),
        ("marci_bodyguard.bodyguard_attack_range_buffer", UNMODELLED),
        ("marci_bodyguard.counter_cooldown", UNMODELLED),
        (
            "medusa_mystic_snake.stone_form_scepter_increment",
            UNMODELLED,
        ),
        ("phantom_assassin_fan_of_knives.degen", UNMODELLED),
        (
            "phantom_assassin_fan_of_knives.pct_health_damage",
            UNMODELLED,
        ),
        ("phoenix_supernova.cast_range_tooltip_scepter", TOOLTIP),
        ("puck_dream_coil.stun_duration", UNMODELLED),
        ("pudge_dismember.order_lock_duration", UNMODELLED),
        (
            "snapfire_scatterblast.shard_bonus_point_blank_dmg_pct",
            UNMODELLED,
        ),
        ("snapfire_scatterblast.shard_knockback_distance", UNMODELLED),
        ("snapfire_scatterblast.shard_knockback_duration", UNMODELLED),
        ("snapfire_scatterblast.shard_stun_duration", UNMODELLED),
        ("undying_tombstone.tombstone_bunker_cd", UNMODELLED),
        ("undying_tombstone.tombstone_stun_penalty", UNMODELLED),
        ("winter_wyvern_eldwurms_edda.tooltip_seconds", TOOLTIP),
        ("witch_doctor_death_ward.scepter_lifesteal", UNMODELLED),
        // Bex & Bogg: presentation/tooltip fields, animation/visual spring parameters, and
        // unused zero-value placeholders.
        ("bex_cosmic_horrors.horror_damage_tooltip", TOOLTIP),
        ("bex_cosmic_horrors.projectile_width", ELSEWHERE),
        ("bex_engorge.modelscale", TOOLTIP),
        ("bex_howling_mass.knockback_self_distance", UNMODELLED),
        ("bex_howling_mass.knockback_self_duration", UNMODELLED),
        ("bex_howling_mass.knockback_self_height", UNMODELLED),
        ("bex_howling_mass.model_scale_animate_time", TOOLTIP),
        ("bex_howling_mass.permanent_radial_shriek", UNMODELLED),
        ("bex_howling_mass.tentacle_cooldown", TOOLTIP),
        ("bex_howling_mass.tentacle_duration", TOOLTIP),
        (
            "bex_howling_mass.tentacle_initial_rest_length_mult",
            TOOLTIP,
        ),
        ("bex_howling_mass.tentacle_max_distance", TOOLTIP),
        ("bex_howling_mass.tentacle_min_distance", TOOLTIP),
        ("bex_howling_mass.tentacle_pull_delay", TOOLTIP),
        ("bex_howling_mass.tentacle_spring_k", TOOLTIP),
        ("bex_howling_mass.tentacle_strength_ramp_time", TOOLTIP),
        ("bex_madness.display_health_bar_fx", TOOLTIP),
        ("bex_madness.display_overhead_numbers", TOOLTIP),
        ("bex_madness.fake_self_attack_lifetime", TOOLTIP),
        ("bex_shriek.damage_per_second_tooltip", TOOLTIP),
        ("bex_shriek.madness_per_second_tooltip", TOOLTIP),
        ("bex_shriek.permanent_radial_shriek", UNMODELLED),
        ("bex_shriek.shuffle_parameter_blend_per_second", TOOLTIP),
        ("bex_tendril.attack_rate_tooltip", TOOLTIP),
        // Build 7029 additions on existing heroes.
        (
            "largo_croak_of_genius.high_damage_speech_threshold",
            TOOLTIP,
        ),
        (
            "ogre_magi_multicast.ability_draft_multicast_delay",
            UNMODELLED,
        ),
        ("ogre_magi_multicast.multicast_radius", UNMODELLED),
    ],
};

/// Whether the value `value` of the ability `ability` is left out, admitted to the manifest
/// when it is.
pub fn left_out(ability: &str, value: &str) -> Result<bool, String> {
    let key = format!("{ability}.{value}");
    if POLICY.keys.iter().all(|(known, _)| *known != key) {
        return Ok(false);
    }
    coverage::admit(&POLICY, ability, &key)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_listed_value_is_left_out_and_any_other_kept() {
        assert_eq!(
            super::left_out("invoker_tornado", "vision_distance"),
            Ok(true)
        );
        assert_eq!(
            super::left_out("invoker_tornado", "lift_duration"),
            Ok(false)
        );
        assert_eq!(super::left_out("invoker_wex", "vision_distance"), Ok(false));
    }
}
