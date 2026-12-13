//! The values of hero abilities left out of the typed values, and why: a part of its ability
//! DotaOSS does not model, a deprecated or obsolete script key, a number a rule takes from
//! elsewhere, or one only the client's tooltip shows. Every other value is typed, and the
//! coverage gate of [`crate::wiring`] holds every typed value to a rule that reads it, so a hero
//! joins with each value it types read and each value it does not read named here. A value left
//! out stays among its row's values, where the talents and upgrades that change it still name it.

use crate::coverage::{self, Fate, Policy, Reason};

const UNMODELLED: Fate = Fate::LeftOut(Reason::Unmodelled);
const ELSEWHERE: Fate = Fate::LeftOut(Reason::ModelledElsewhere);
const TOOLTIP: Fate = Fate::LeftOut(Reason::Presentation);
const RETIRED: Fate = Fate::LeftOut(Reason::Retired);

/// Each left-out value as `ability.value`, by hero.
pub const POLICY: Policy = Policy {
    table: "ability_value",
    keys: &[
        // Invoker: the spells' traveling/end vision and Ice Wall's Scepter Ice Floe delay and
        // growth are unmodelled; Ice Wall's vector cast range is read in `upgrades.rs`, the orbs'
        // level caps are their `MaxLevel`, Invoke's levels its grant, and Melting Strike reads its
        // own row. Legacy zero/removed-talent keys are retired.
        ("invoker_chaos_meteor.end_vision_duration", UNMODELLED),
        ("invoker_chaos_meteor.stun_duration", RETIRED),
        ("invoker_chaos_meteor.vision_distance", UNMODELLED),
        ("invoker_cold_snap.freeze_heal", RETIRED),
        ("invoker_deafening_blast.end_vision_duration", UNMODELLED),
        ("invoker_emp.damage_barriers", RETIRED),
        ("invoker_exort.max_level", ELSEWHERE),
        ("invoker_forge_spirit.armor_per_attack", ELSEWHERE),
        ("invoker_ice_wall.glacier_formation_delay", UNMODELLED),
        ("invoker_ice_wall.glacier_formation_speed", UNMODELLED),
        ("invoker_ice_wall.vector_cast_range", ELSEWHERE),
        ("invoker_invoke.first_ability_level", ELSEWHERE),
        ("invoker_invoke.max_invoked_spells", ELSEWHERE),
        ("invoker_invoke.second_ability_level", ELSEWHERE),
        ("invoker_invoke.third_ability_level", ELSEWHERE),
        ("invoker_quas.max_level", ELSEWHERE),
        ("invoker_tornado.end_vision_duration", UNMODELLED),
        ("invoker_tornado.vision_distance", UNMODELLED),
        ("invoker_wex.max_level", ELSEWHERE),
        // Kez: Kazurai Katana's Shard backstab angle is read in `kez.rs`, and the rules supply the
        // parry half-plane and hero-only marks; the remaining zero/removed-talent keys are retired.
        ("kez_grappling_claw.lifesteal_pct", RETIRED),
        ("kez_kazurai_katana.backstab_angle", ELSEWHERE),
        ("kez_raptor_dance.hard_dispel", RETIRED),
        ("kez_raptor_dance.magic_resist", RETIRED),
        ("kez_ravens_veil.apply_parry_bonus", RETIRED),
        ("kez_ravens_veil.fade_delay", RETIRED),
        ("kez_ravens_veil.mark_only_heroes", ELSEWHERE),
        ("kez_ravens_veil.slow", RETIRED),
        ("kez_shodo_sai.forward_angle", ELSEWHERE),
        ("kez_shodo_sai.parry_only_heroes", ELSEWHERE),
        ("kez_switch_weapons.katana_base_ms", RETIRED),
        ("kez_switch_weapons.sai_base_ms", RETIRED),
        ("kez_talon_toss.attack_factor", RETIRED),
        // Morphling: Scepter echo count/delay/damage/retarget are read in `morphling.rs` (only
        // the echo spawn offset and visible linger remain unmodelled); Ebb and Flow's commented-out
        // swell keys and zero Adaptive Strike / Waveform placeholders are retired, and the model
        // scales are presentation-only.
        ("morphling_adaptive_strike_agi.extra_targets", RETIRED),
        ("morphling_ebb_and_flow.max_swell_duration", RETIRED),
        ("morphling_ebb_and_flow.model_scale", TOOLTIP),
        ("morphling_ebb_and_flow.model_scale_max", TOOLTIP),
        ("morphling_ebb_and_flow.model_scale_min", TOOLTIP),
        ("morphling_ebb_and_flow.stats_pct", RETIRED),
        ("morphling_ebb_and_flow.swell_down_duration", RETIRED),
        ("morphling_ebb_and_flow.swell_duration", RETIRED),
        ("morphling_ebb_and_flow.swell_up_duration", RETIRED),
        (
            "morphling_replicate.scepter_echo_appear_distance",
            UNMODELLED,
        ),
        ("morphling_replicate.scepter_echo_cast_delay", ELSEWHERE),
        ("morphling_replicate.scepter_echo_count", ELSEWHERE),
        (
            "morphling_replicate.scepter_echo_damage_falloff_pct",
            ELSEWHERE,
        ),
        (
            "morphling_replicate.scepter_echo_damage_outgoing_pct",
            ELSEWHERE,
        ),
        (
            "morphling_replicate.scepter_echo_damage_second_tooltip_only",
            TOOLTIP,
        ),
        ("morphling_replicate.scepter_echo_min_model_scale", TOOLTIP),
        (
            "morphling_replicate.scepter_echo_retarget_radius",
            ELSEWHERE,
        ),
        (
            "morphling_replicate.scepter_echo_visible_duration",
            UNMODELLED,
        ),
        ("morphling_waveform.AbilityCharges", RETIRED),
        // Ringmaster's maximum damage tooltip is separate from the whip's multiplier curve.
        ("ringmaster_tame_the_beasts.damage_max", TOOLTIP),
        // Rubick: Telekinesis's 0.3s fall duration is unmodelled; the landing radius is
        // Telekinesis's own and the Shard's reach is its `max_land_distance`; the remaining
        // zeroed keys are retired.
        ("rubick_fade_bolt.steals_damage", RETIRED),
        ("rubick_spell_steal.stolen_debuff_amp", RETIRED),
        ("rubick_telekinesis.fall_duration", UNMODELLED),
        ("rubick_telekinesis.shard_cooldown_reduction_pct", RETIRED),
        (
            "rubick_telekinesis.shard_max_land_distance_bonus_pct",
            ELSEWHERE,
        ),
        ("rubick_telekinesis_land.radius", ELSEWHERE),
        ("rubick_telekinesis_land_self.radius", ELSEWHERE),
        // Arc Warden: Magnetic Field's rune pull keys are read in `arc_warden.rs`; its building
        // rule, sure miss, one stack per rune, one wraith target, and the Double's penalty are
        // modelled in rules; obsolete/zeroed keys are retired.
        ("arc_warden_magnetic_field.affects_buildings", ELSEWHERE),
        ("arc_warden_magnetic_field.evasion_chance", ELSEWHERE),
        ("arc_warden_magnetic_field.knockback_enemies", RETIRED),
        (
            "arc_warden_magnetic_field.rune_activate_radius_buffer",
            ELSEWHERE,
        ),
        (
            "arc_warden_magnetic_field.rune_pull_falloff_multiplier",
            ELSEWHERE,
        ),
        (
            "arc_warden_magnetic_field.rune_pull_max_speed_as_multiplier_of_pull_strength",
            ELSEWHERE,
        ),
        ("arc_warden_magnetic_field.rune_pull_radius", ELSEWHERE),
        ("arc_warden_magnetic_field.rune_pull_strength", ELSEWHERE),
        (
            "arc_warden_runic_infusion.bonus_stacks_per_rune_pickup",
            ELSEWHERE,
        ),
        ("arc_warden_runic_infusion.duration", RETIRED),
        ("arc_warden_runic_infusion.regeneration_effect", RETIRED),
        (
            "arc_warden_runic_infusion.water_bounty_rune_duration_pct",
            RETIRED,
        ),
        ("arc_warden_spark_wraith.creep_damage_bonus_pct", RETIRED),
        ("arc_warden_spark_wraith.maximum_targets", ELSEWHERE),
        ("arc_warden_spark_wraith.second_wraith_damage_pct", RETIRED),
        ("arc_warden_spark_wraith.second_wraith_speed_pct", RETIRED),
        ("arc_warden_tempest_double.has_debuff", ELSEWHERE),
        // Lone Druid: Entangle's Scepter root on cast is handled in `lone_druid.rs` and the bear's
        // Scepter transfer cooldown is read in `handling.rs`; the player-unit roar and two-way link
        // are rules, tooltips are presentation-only, and zeroed/removed Spirit Link active keys are
        // retired.
        (
            "lone_druid_entangle.lone_druid_counters_applied_tooltip",
            TOOLTIP,
        ),
        ("lone_druid_entangle.root_heroes_on_cast", ELSEWHERE),
        (
            "lone_druid_savage_roar.only_affects_player_units",
            ELSEWHERE,
        ),
        ("lone_druid_spirit_bear.agility_gain_tooltip", TOOLTIP),
        ("lone_druid_spirit_bear.bear_regen_tooltip", TOOLTIP),
        ("lone_druid_spirit_bear.bonus_bear_armor", RETIRED),
        ("lone_druid_spirit_bear.bonus_bear_hp", RETIRED),
        (
            "lone_druid_spirit_bear.damage_gain_per_druid_level",
            RETIRED,
        ),
        ("lone_druid_spirit_bear.hp_gain_per_druid_level", RETIRED),
        ("lone_druid_spirit_bear.intelligence_gain_tooltip", TOOLTIP),
        ("lone_druid_spirit_bear.scepter_gained_cooldown", ELSEWHERE),
        ("lone_druid_spirit_bear.strength_gain_tooltip", TOOLTIP),
        ("lone_druid_spirit_link.active_bonus", RETIRED),
        ("lone_druid_spirit_link.duration", RETIRED),
        ("lone_druid_spirit_link.lifesteal_both_ways", ELSEWHERE),
        // Chen: the zero numbers of Divine Favor's armor and Penitence's self range are retired;
        // the recall waits Persuasion's `teleport_delay`, Divine Favor reaches creeps and Zealot
        // anoints one by rule, and the health share is the client's.
        ("chen_divine_favor.armor", RETIRED),
        ("chen_divine_favor.creep_bonus", ELSEWHERE),
        ("chen_holy_persuasion.current_hp_pct_tooltip", TOOLTIP),
        ("chen_holy_persuasion.unsummon_time", ELSEWHERE),
        ("chen_penitence.self_attack_range_bonus", RETIRED),
        ("chen_zealot.zealots", ELSEWHERE),
        // Brewmaster: Earth Element slow resist, Fire Pull duration, Liquid Courage Shard cast
        // range / slow / toggle time, and Brewlings' Drunken Brawler are modelled in `brewmaster`
        // / `brewlings` / `upgrades`; old Cinder Brew stumble bounds and zero Scepter brewling
        // items are retired; stance and Brewling tooltip keys are presentation-only.
        ("brewmaster_cinder_brew.max_movement", RETIRED),
        ("brewmaster_cinder_brew.min_movement", RETIRED),
        (
            "brewmaster_drunken_brawler.stance_multiplier_tooltip",
            TOOLTIP,
        ),
        ("brewmaster_earth_spell_immunity.slow_resist", ELSEWHERE),
        ("brewmaster_fire_pull.pull_duration", ELSEWHERE),
        ("brewmaster_liquid_courage.AbilityCastRange", ELSEWHERE),
        ("brewmaster_liquid_courage.min_speed", ELSEWHERE),
        ("brewmaster_liquid_courage.speed_toggle_time", ELSEWHERE),
        ("brewmaster_primal_split.current_dmg_agi", TOOLTIP),
        ("brewmaster_primal_split.current_hp_agi", TOOLTIP),
        ("brewmaster_primal_split.give_brawler_passive", ELSEWHERE),
        ("brewmaster_primal_split.scepter_brewling_items", RETIRED),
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
        // Meepo: Divided We Stand's DPS/XP penalties, window, learn schedule, and Fling's flight
        // speed are modelled in `meepo.rs` / `specialist.rs`; Fling's vision radius remains
        // unmodelled; zero placeholders and removed MegaMeepo's net offset are retired.
        ("meepo_divided_we_stand.AbilityDamage", RETIRED),
        ("meepo_divided_we_stand.attribute_penalty_pct", RETIRED),
        ("meepo_divided_we_stand.dps_penalty_pct", ELSEWHERE),
        ("meepo_divided_we_stand.levels_between_upgrades", ELSEWHERE),
        ("meepo_divided_we_stand.max_level", ELSEWHERE),
        ("meepo_divided_we_stand.radius_tooltip", TOOLTIP),
        ("meepo_divided_we_stand.required_level", ELSEWHERE),
        ("meepo_divided_we_stand.tooltip_clones", TOOLTIP),
        ("meepo_divided_we_stand.xp_penalty_pct", ELSEWHERE),
        ("meepo_divided_we_stand.xp_penalty_time", ELSEWHERE),
        ("meepo_earthbind.megameepo_net_offset", RETIRED),
        ("meepo_fling_release.fling_movespeed", ELSEWHERE),
        ("meepo_fling_release.vision_radius", UNMODELLED),
        // Obsolete pre-7.42a ability values kept in Valve's KV scripts after mechanics changed or
        // were removed in 7.42a, values read from unit/numbers data instead of typed structs, plus
        // tooltip-only counts/ranges.
        ("ancient_apparition_ice_vortex.drag_speed", RETIRED),
        ("bounty_hunter_shuriken_toss.scepter_cooldown", RETIRED),
        ("chaos_knight_chaos_strike.creep_multiplier", RETIRED),
        (
            "dark_seer_wall_of_replica.scepter_length_multiplier",
            RETIRED,
        ),
        ("dazzle_shadow_wave.scepter_cd_increase", RETIRED),
        (
            "ember_spirit_activate_fire_remnant.scepter_mana_cost",
            RETIRED,
        ),
        ("enigma_demonic_conversion.eidolon_magic_resist", ELSEWHERE),
        ("gyrocopter_flak_cannon.attack_effectiveness", ELSEWHERE),
        ("leshrac_split_earth.AbilityDuration", RETIRED),
        ("marci_bodyguard.bodyguard_attack_range_buffer", RETIRED),
        ("marci_bodyguard.counter_cooldown", RETIRED),
        ("medusa_mystic_snake.stone_form_scepter_increment", RETIRED),
        ("phantom_assassin_fan_of_knives.degen", RETIRED),
        ("phantom_assassin_fan_of_knives.pct_health_damage", RETIRED),
        ("phoenix_supernova.cast_range_tooltip_scepter", TOOLTIP),
        ("puck_dream_coil.stun_duration", RETIRED),
        ("pudge_dismember.order_lock_duration", RETIRED),
        (
            "snapfire_scatterblast.shard_bonus_point_blank_dmg_pct",
            RETIRED,
        ),
        ("snapfire_scatterblast.shard_knockback_distance", RETIRED),
        ("snapfire_scatterblast.shard_knockback_duration", RETIRED),
        ("snapfire_scatterblast.shard_stun_duration", RETIRED),
        ("undying_tombstone.tombstone_bunker_cd", RETIRED),
        ("undying_tombstone.tombstone_stun_penalty", RETIRED),
        ("winter_wyvern_eldwurms_edda.tooltip_seconds", TOOLTIP),
        ("witch_doctor_death_ward.scepter_lifesteal", RETIRED),
        // Bex & Bogg: presentation/tooltip fields, animation/visual spring parameters, unused
        // zero-value placeholders, and unmodelled Howling Mass self-knockback.
        ("bex_cosmic_horrors.horror_damage_tooltip", TOOLTIP),
        ("bex_cosmic_horrors.projectile_width", ELSEWHERE),
        ("bex_engorge.modelscale", TOOLTIP),
        ("bex_howling_mass.knockback_self_distance", UNMODELLED),
        ("bex_howling_mass.knockback_self_duration", UNMODELLED),
        ("bex_howling_mass.knockback_self_height", TOOLTIP),
        ("bex_howling_mass.model_scale_animate_time", TOOLTIP),
        ("bex_howling_mass.permanent_radial_shriek", RETIRED),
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
        ("bex_shriek.permanent_radial_shriek", RETIRED),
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
