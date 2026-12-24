//! The values of hero abilities left out of the typed values, and why: a part of its ability
//! DotaOSS does not model, a deprecated or obsolete script key, a number a rule takes from
//! elsewhere, or one only the client's tooltip shows. Every other value is typed, and the
//! coverage gate of [`crate::wiring`] holds every typed value to a rule that reads it, so a hero
//! joins with each value it types read and each value it does not read named here. A value left
//! out stays among its row's values, where the talents and upgrades that change it still name it.
//!
//! A value that is zero whatever a hero holds says nothing and needs no name here: it is left
//! out by itself, and typed again by itself once a patch gives it a number, for the coverage
//! gate to hold to a rule.

use std::collections::BTreeSet;

use crate::ability::{Ability, Bonus, Value};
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
        // Verified live on Dota 7.42a build 7029 via vscript_oracle: pudge_dismember has
        // AbilityUnitTargetTeam=ENEMY even with Aghanim's Shard and refuses ally swallow;
        // order_lock_duration (2.75) is a leftover from the removed pre-7.38 ally-swallow.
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
        ("bex_howling_mass.tentacle_min_distance", TOOLTIP),
        ("bex_madness.display_health_bar_fx", TOOLTIP),
        ("bex_madness.display_overhead_numbers", TOOLTIP),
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
        // Unslotted summon/portal sub-abilities imported for Warlock and Underlord.
        ("abyssal_underlord_portal_warp.animation_rate", TOOLTIP),
        // Portal arrival move-stop buffer (100u) is genuinely unmodelled; no constant shadows it.
        ("abyssal_underlord_portal_warp.stop_distance", UNMODELLED),
        (
            "warlock_eldritch_summoning.tooltip_imp_explode_radius",
            TOOLTIP,
        ),
        // Verified live on Dota 7.42a build 7029 via vscript_oracle (GOLEM_NORM vs GOLEM_MANA:
        // Warlock mana regen 4.18 vs 64.18 produces identical Golem HP 1500, regen 25–26, dmg
        // 90–110): all four old 7.36 Black Grimoire / mana-boost keys are inactive in build 7029.
        (
            "warlock_golem_permanent_immolation.health_bonus_pct",
            RETIRED,
        ),
        (
            "warlock_golem_permanent_immolation.manaboost_scale_mult",
            RETIRED,
        ),
        (
            "warlock_golem_permanent_immolation.manahealthboost",
            RETIRED,
        ),
        ("warlock_golem_permanent_immolation.share_damage", RETIRED),
        // 0.2s post-trigger detonation fuse is genuinely unmodelled (imps explode immediately on
        // death/expiry; no constant shadows `explosion_delay`).
        ("warlock_imp_explode.explosion_delay", UNMODELLED),
    ],
};

/// Values that are zero whatever a hero holds, and that a rule (or the replay converter, of
/// Crystal Nova's barrier) reads all the same: typed, so the reader has the number once a patch
/// gives it one. One no rule reads any longer fails the coverage gate, and one no longer zero, or
/// no longer in the scripts, the import.
const READ_AT_ZERO: [&str; 39] = [
    "alchemist_unstable_concoction.min_damage",
    "alchemist_unstable_concoction_throw.min_damage",
    "antimage_counterspell.outgoing_damage",
    "bex_eldritch_grasp.attackspeed_slow",
    "bex_eldritch_grasp.stun_duration",
    "bex_howling_mass.status_resistance",
    "bex_shriek.radial_blast_penalty",
    "broodmother_spin_web.health_regen",
    "centaur_stampede.base_damage",
    "chaos_knight_chaos_bolt.illusion_damage_reduction_pct",
    "crystal_maiden_crystal_nova.physical_barrier_amount",
    "crystal_maiden_freezing_field.AbilityCastPoint",
    "elder_titan_ancestral_spirit.armor_creeps",
    "elder_titan_ancestral_spirit.armor_heroes",
    "furion_teleportation.barrier",
    "furion_teleportation.buff_duration",
    "invoker_alacrity.bonus_attack_range",
    "invoker_tornado.quas_damage",
    "kez_raptor_dance.lifesteal_from_creeps",
    "kez_talon_toss.radius",
    "legion_commander_overwhelming_odds.shield_counts_non_hero_damage",
    "legion_commander_press_the_attack.immunity_duration",
    "legion_commander_press_the_attack.immunity_resist",
    "leshrac_greater_lightning_storm.self_movement_speed_bonus_pct",
    "lone_druid_spirit_bear_fetch.self_slow",
    "morphling_waveform.process_procs",
    "muerta_gunslinger.bonus_damage",
    "pangolier_shield_crash.base_shield",
    "phantom_lancer_doppelwalk.illusion_1_damage_in_pct",
    "phantom_lancer_phantom_edge.bonus_agility",
    "primal_beast_trample.unslowable",
    "pudge_meat_hook.cooldown_reduction_pct_allied_hook",
    "snapfire_boomstick.damage_amp_min",
    "spectre_reality.cast_dagger_on_target",
    "terrorblade_dark_unity.outside_radius_bonus_damage_pct",
    "tinker_deploy_turrets.activation_time",
    "warlock_rain_of_chaos.bonus_armor",
    "windrunner_windrun.cannot_be_dispelled",
    "wisp_overcharge.unslowable",
];

/// What the key of a talent of one hero's tree begins with.
const UNIQUE_TALENT: &str = "special_bonus_unique_";

/// Leaves out each value of `ability` that is zero whatever a hero whose tree is `talents`
/// holds, unless a rule reads it ([`READ_AT_ZERO`]).
pub fn leave_out_inert(ability: &mut Ability, talents: &[String]) -> Result<(), String> {
    let read_at_zero = |name: &str| {
        READ_AT_ZERO.iter().any(|known| {
            known
                .split_once('.')
                .is_some_and(|(row, value)| row == ability.key && value == name)
        })
    };
    for value in &mut ability.values {
        match (inert(value, talents), read_at_zero(&value.name)) {
            (true, false) => value.typed = false,
            (false, true) => {
                return Err(format!(
                    "{}.{} is no longer zero: drop it from READ_AT_ZERO",
                    ability.key, value.name
                ));
            }
            _ => {}
        }
    }
    Ok(())
}

/// Refuses an entry of [`READ_AT_ZERO`] that names no value of `abilities`, all that were read: a
/// renamed one would otherwise linger there and type nothing.
pub fn every_zero_read_stands<'a>(
    abilities: impl IntoIterator<Item = &'a Ability>,
) -> Result<(), String> {
    let mut missing: BTreeSet<&str> = READ_AT_ZERO.into_iter().collect();
    for ability in abilities {
        for value in &ability.values {
            missing.remove(format!("{}.{}", ability.key, value.name).as_str());
        }
    }
    match missing.first() {
        None => Ok(()),
        Some(known) => Err(format!(
            "{known} is no value of the scripts any longer: drop it from READ_AT_ZERO"
        )),
    }
}

/// Whether `value` is zero at every level, and nothing a hero whose tree is `talents` can hold
/// makes it anything else.
fn inert(value: &Value, talents: &[String]) -> bool {
    value.levels.iter().all(|&level| level == 0)
        && value
            .bonuses
            .iter()
            .all(|(key, bonus)| !held(key, talents) || leaves_zero(bonus))
}

/// Whether a hero whose tree is `talents` can come to hold what the bonus key `key` names. Only a
/// talent made for one tree is out of the others' reach: Aghanim's upgrades and levels come to any
/// hero, and a generic talent (`special_bonus_attack_speed_20`) stands in many trees, where a hero
/// that drafts or steals the ability may have it.
fn held(key: &str, talents: &[String]) -> bool {
    !key.starts_with(UNIQUE_TALENT) || talents.iter().any(|talent| talent == key)
}

/// Whether zero with `bonus` applied is zero.
fn leaves_zero(bonus: &Bonus) -> bool {
    match bonus {
        Bonus::Add(levels) | Bonus::Set(levels) => levels.iter().all(|&level| level == 0),
        Bonus::HeroLevels { add, .. } => *add == 0,
        Bonus::Times(_) | Bonus::Percent(_) | Bonus::PercentLevels(_) => true,
    }
}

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
    use std::path::{Path, PathBuf};

    use crate::ability::{Bonus, HERO_LEVELUP, Value};
    use crate::coverage::{Fate, Reason};

    /// Hero file stem mapping when a `dotaoss_world/src/game/systems/<stem>.rs` file does not
    /// share the exact prefix of its hero's ability keys (including split helper files such as
    /// `*_ticks.rs`, `*_spells.rs`, `rubick_steal.rs`, `rubick_curiosity.rs`, `brewlings.rs`,
    /// `fiend.rs`, and `feast.rs`).
    fn hero_file_matches_ability(file_stem: &str, ability: &str) -> bool {
        let base = file_stem
            .strip_suffix("_ticks")
            .or_else(|| file_stem.strip_suffix("_spells"))
            .or_else(|| file_stem.strip_suffix("_steal"))
            .or_else(|| file_stem.strip_suffix("_curiosity"))
            .unwrap_or(file_stem);
        if ability.starts_with(base)
            && ability
                .as_bytes()
                .get(base.len())
                .is_none_or(|&b| b == b'_')
        {
            return true;
        }
        matches!(
            (base, ability),
            ("wraith_king", a) if a.starts_with("skeleton_king_")
        ) || matches!(
            (base, ability),
            ("shadow_fiend" | "fiend" | "feast", a) if a.starts_with("nevermore_")
        ) || matches!(
            (base, ability),
            ("zeus", a) if a.starts_with("zuus_")
        ) || matches!(
            (base, ability),
            ("necrophos", a) if a.starts_with("necrolyte_")
        ) || matches!(
            (base, ability),
            ("queen_of_pain", a) if a.starts_with("queenofpain_")
        ) || matches!(
            (base, ability),
            ("brewlings", a) if a.starts_with("brewmaster_")
        )
    }

    fn non_test_source_files(root: &Path) -> Vec<PathBuf> {
        let mut out = Vec::new();
        let mut stack = vec![
            root.join("crates/dotaoss_world/src"),
            root.join("crates/dotaoss_core/src"),
        ];
        while let Some(dir) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if path.is_dir() {
                    if name != "tests" {
                        stack.push(path);
                    }
                } else if name.ends_with(".rs")
                    && name != "tests.rs"
                    && !name.ends_with("_tests.rs")
                {
                    out.push(path);
                }
            }
        }
        out.sort();
        out
    }

    /// Whether a file is an importer/script-generated table (whose raw KV rows legitimately
    /// contain left-out key names) rather than hand-written code. Hand-written `*_data.rs` files
    /// such as `hero_data.rs`, `item_data.rs`, and `camp_roster_data.rs` are scanned.
    fn is_generated_source(text: &str) -> bool {
        text.lines().take(6).any(|line| {
            line.contains("Generated by `tools/")
                || line.contains("Generated by tools/")
                || line.contains("Regenerate with `cargo run")
        })
    }

    /// Advances `i` past a Rust comment (`//...` or nested `/*...*/`), string literal (`"..."`),
    /// raw string literal (`r#"..."#`), or char literal (`'c'`, `'\n'`, `'\u{...}'`) starting at
    /// `i`, returning `Some(new_i)` if one began there (and `None` for normal tokens / lifetimes).
    fn skip_rust_non_code_token(source: &str, i: usize) -> Option<usize> {
        let bytes = source.as_bytes();
        let n = bytes.len();
        if i >= n {
            return None;
        }
        // Line comment `//...`
        if i + 1 < n && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            let mut j = i + 2;
            while j < n && bytes[j] != b'\n' {
                j += 1;
            }
            return Some(j);
        }
        // Nested block comment `/* ... */`
        if i + 1 < n && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            let mut j = i + 2;
            let mut depth = 1usize;
            while j + 1 < n && depth > 0 {
                if bytes[j] == b'/' && bytes[j + 1] == b'*' {
                    depth += 1;
                    j += 2;
                } else if bytes[j] == b'*' && bytes[j + 1] == b'/' {
                    depth -= 1;
                    j += 2;
                } else {
                    j += 1;
                }
            }
            return Some(if depth == 0 { j } else { n });
        }
        // Raw string literal `r"..."`, `r#"..."#`, `br#"..."#`
        let raw_start = if bytes[i] == b'r' {
            Some(i + 1)
        } else if i + 1 < n && bytes[i] == b'b' && bytes[i + 1] == b'r' {
            Some(i + 2)
        } else {
            None
        };
        if let Some(mut j) = raw_start {
            let prev_is_ident = i > 0 && is_ident_byte(bytes[i - 1]);
            if !prev_is_ident {
                let mut hashes = 0usize;
                while j < n && bytes[j] == b'#' {
                    hashes += 1;
                    j += 1;
                }
                if j < n && bytes[j] == b'"' {
                    j += 1;
                    while j < n {
                        if bytes[j] == b'"' {
                            let mut k = j + 1;
                            let mut matched = 0usize;
                            while k < n && matched < hashes && bytes[k] == b'#' {
                                matched += 1;
                                k += 1;
                            }
                            if matched == hashes {
                                return Some(k);
                            }
                        }
                        j += 1;
                    }
                    return Some(n);
                }
            }
        }
        // Normal / byte string literal `"..."` or `b"..."`
        let str_quote = if bytes[i] == b'"' {
            Some(i)
        } else if i + 1 < n
            && bytes[i] == b'b'
            && bytes[i + 1] == b'"'
            && (i == 0 || !is_ident_byte(bytes[i - 1]))
        {
            Some(i + 1)
        } else {
            None
        };
        if let Some(q) = str_quote {
            let mut j = q + 1;
            while j < n {
                if bytes[j] == b'\\' {
                    j = (j + 2).min(n);
                } else if bytes[j] == b'"' {
                    return Some(j + 1);
                } else {
                    j += 1;
                }
            }
            return Some(n);
        }
        // Char / byte-char literal `'c'`, `'\''`, `'\u{7b}'` (never misparsing `'a` lifetimes)
        let char_quote = if bytes[i] == b'\'' {
            Some(i)
        } else if i + 1 < n
            && bytes[i] == b'b'
            && bytes[i + 1] == b'\''
            && (i == 0 || !is_ident_byte(bytes[i - 1]))
        {
            Some(i + 1)
        } else {
            None
        };
        if let Some(q) = char_quote {
            let rest = &source[q + 1..];
            if let Some(after_bs) = rest.strip_prefix('\\') {
                // Escaped char literal: find the closing quote after the escape body.
                let mut offset = q + 2;
                let mut chars = after_bs.chars();
                if let Some(esc) = chars.next() {
                    offset += esc.len_utf8();
                    while offset < n && bytes[offset] != b'\'' && bytes[offset] != b'\n' {
                        offset += 1;
                    }
                    if offset < n && bytes[offset] == b'\'' {
                        return Some(offset + 1);
                    }
                }
            } else if let Some(ch) = rest.chars().next() {
                let close = q + 1 + ch.len_utf8();
                if ch != '\'' && ch != '\n' && close < n && bytes[close] == b'\'' {
                    return Some(close + 1);
                }
            }
        }
        None
    }

    /// Strips ONLY real `#[cfg(test)]` items (skipping comments, strings, raw strings, and char
    /// literals both outside and inside the stripped item) so a commented-out `// #[cfg(test)]`
    /// never strips production code and `'{'` or `"}"` inside a test block never desyncs depth.
    fn strip_cfg_test_items(source: &str) -> String {
        let bytes = source.as_bytes();
        let mut out = String::with_capacity(source.len());
        let mut i = 0;
        let n = bytes.len();
        while i < n {
            if let Some(end) = skip_rust_non_code_token(source, i) {
                out.push_str(&source[i..end]);
                i = end;
                continue;
            }
            if source[i..].starts_with("#[cfg(test)]") {
                i += "#[cfg(test)]".len();
                while i < n && bytes[i] != b'{' && bytes[i] != b';' {
                    if let Some(end) = skip_rust_non_code_token(source, i) {
                        for &b in &bytes[i..end] {
                            if b == b'\n' {
                                out.push('\n');
                            }
                        }
                        i = end;
                        continue;
                    }
                    if bytes[i] == b'\n' {
                        out.push('\n');
                    }
                    i += 1;
                }
                if i < n && bytes[i] == b';' {
                    i += 1;
                } else if i < n && bytes[i] == b'{' {
                    let mut depth = 1usize;
                    i += 1;
                    while i < n && depth > 0 {
                        if let Some(end) = skip_rust_non_code_token(source, i) {
                            for &b in &bytes[i..end] {
                                if b == b'\n' {
                                    out.push('\n');
                                }
                            }
                            i = end;
                            continue;
                        }
                        match bytes[i] {
                            b'{' => depth += 1,
                            b'}' => depth -= 1,
                            b'\n' => out.push('\n'),
                            _ => {}
                        }
                        i += 1;
                    }
                }
                continue;
            }
            let ch = source[i..].chars().next().expect("valid utf-8");
            out.push(ch);
            i += ch.len_utf8();
        }
        out
    }

    /// Collects local aliases for `ab_upper` bound via `use ... AB_UPPER as ALIAS`,
    /// `let [mut] ALIAS [: ...] = ... AB_UPPER`, or `const/static ALIAS [: ...] = ... AB_UPPER`
    /// so aliased `ALIAS.value(...)` and `ALIAS.values[i]` cannot bypass the gate.
    fn collect_ability_aliases(code: &str, ab_upper: &str) -> Vec<String> {
        let mut aliases = Vec::new();
        let bytes = code.as_bytes();
        let mut start = 0;
        while let Some(pos) = code[start..].find(ab_upper) {
            let abs = start + pos;
            let end = abs + ab_upper.len();
            let before_ok = abs == 0 || !is_ident_byte(bytes[abs - 1]);
            let after_ok = end == bytes.len() || !is_ident_byte(bytes[end]);
            if before_ok && after_ok {
                let rest = code[end..].trim_start();
                if let Some(after_as) = rest
                    .strip_prefix("as")
                    .filter(|s| s.starts_with(char::is_whitespace))
                {
                    let alias: String = after_as
                        .trim_start()
                        .chars()
                        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                        .collect();
                    if !alias.is_empty() && alias != "_" && !aliases.contains(&alias) {
                        aliases.push(alias);
                    }
                }
            }
            start = abs + 1;
        }
        for line in code.lines() {
            if !contains_ident_token(line, ab_upper) {
                continue;
            }
            let Some((lhs, rhs)) = line.split_once('=') else {
                continue;
            };
            if !contains_ident_token(rhs, ab_upper) {
                continue;
            }
            let trimmed = lhs.trim();
            for prefix in [
                "let mut ",
                "let ",
                "const ",
                "pub const ",
                "pub(crate) const ",
                "pub(super) const ",
                "static mut ",
                "static ",
                "pub static ",
                "pub(crate) static ",
                "pub(super) static ",
            ] {
                if let Some(after) = trimmed.strip_prefix(prefix) {
                    let alias: String = after
                        .trim_start()
                        .chars()
                        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                        .collect();
                    if !alias.is_empty()
                        && alias != "_"
                        && alias != ab_upper
                        && !aliases.contains(&alias)
                    {
                        aliases.push(alias);
                    }
                    break;
                }
            }
        }
        aliases
    }

    fn is_ident_byte(b: u8) -> bool {
        b.is_ascii_alphanumeric() || b == b'_'
    }

    /// Whether `haystack` contains `needle` as a whole identifier token (bounded by non-ident chars).
    fn contains_ident_token(haystack: &str, needle: &str) -> bool {
        let bytes = haystack.as_bytes();
        let mut start = 0;
        while let Some(pos) = haystack[start..].find(needle) {
            let abs = start + pos;
            let end = abs + needle.len();
            let before_ok = abs == 0 || !is_ident_byte(bytes[abs - 1]);
            let after_ok = end == bytes.len() || !is_ident_byte(bytes[end]);
            if before_ok && after_ok {
                return true;
            }
            start = abs + 1;
        }
        false
    }

    /// Extracts declared `const` / `static` / `static mut` / `const fn` names from non-comment lines.
    fn collect_decl_names(code: &str) -> Vec<String> {
        let mut names = Vec::new();
        for line in code.lines() {
            let trimmed = line.trim_start();
            if trimmed.starts_with("//") {
                continue;
            }
            for prefix in [
                "const fn ",
                "pub const fn ",
                "pub(crate) const fn ",
                "pub(super) const fn ",
                "const ",
                "pub const ",
                "pub(crate) const ",
                "pub(super) const ",
                "static mut ",
                "pub static mut ",
                "pub(crate) static mut ",
                "pub(super) static mut ",
                "static ",
                "pub static ",
                "pub(crate) static ",
                "pub(super) static ",
            ] {
                if let Some(rest) = trimmed.strip_prefix(prefix) {
                    let ident: String = rest
                        .chars()
                        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                        .collect();
                    let after = rest[ident.len()..].trim_start();
                    // Skip non-numeric catalog/metadata declarations and `Lv` VPK wrappers,
                    // while keeping numeric declarations, `const fn`, and `&AbilityValue`.
                    let is_non_shadow_type = after
                        .strip_prefix(':')
                        .map(|t| t.trim_start())
                        .is_some_and(|t| {
                            t.starts_with("Lv ")
                                || t.starts_with("Lv=")
                                || t.starts_with("dotaoss_core::Lv")
                                || t.starts_with("AbilityData")
                                || t.starts_with("AbilityDef")
                                || t.starts_with("HeroDef")
                                || t.starts_with("HeroEntry")
                                || t.starts_with("[AbilityId")
                                || t.starts_with("&[AbilityId")
                                || t.starts_with("&[EffectDef")
                        });
                    if !ident.is_empty() && ident != "_" && !is_non_shadow_type {
                        names.push(ident);
                    }
                    break;
                }
            }
        }
        names
    }

    /// Significant key words (dropping generic noise like `tooltip`, `self`, `initial`, `value`).
    fn key_stems(key: &str) -> Vec<String> {
        const STOP: &[&str] = &[
            "tooltip", "value", "ability", "bonus", "base", "self", "initial", "pct", "time",
            "duration", "radius", "distance", "range", "delay", "speed", "damage", "count", "mult",
            "rate", "width", "height", "max", "min",
        ];
        key.split('_')
            .filter(|w| w.len() >= 3 && !STOP.contains(w))
            .map(|w| w.to_ascii_uppercase())
            .collect()
    }

    /// Whether declaration `decl_upper` shadows multi-word KV key `value` (exact substring OR
    /// shares >= 2 distinct stems not all already part of `ability`'s own hero prefix, catching
    /// shortened Bex names like `MASS_PULL_DELAY_TICKS` vs `tentacle_pull_delay`).
    fn decl_shadows_key(decl_upper: &str, ability: &str, value: &str) -> bool {
        let ab_upper = ability.to_ascii_uppercase();
        let val_upper = value.to_ascii_uppercase();
        if value.contains('_') && decl_upper.contains(&val_upper) {
            return true;
        }
        // Match any 2-word adjacent suffix/infix from `value` (e.g. `PULL_DELAY`,
        // `TENTACLE_SPRING`, `TENTACLE_MAX`), skipping pairs that are purely `ability`'s own prefix
        // (e.g. `LONE_DRUID` in `lone_druid_entangle.lone_druid_counters_applied_tooltip`).
        let parts: Vec<String> = value
            .split('_')
            .filter(|p| p.len() >= 3)
            .map(|p| p.to_ascii_uppercase())
            .collect();
        for pair in parts.windows(2) {
            let joined = format!("{}_{}", pair[0], pair[1]);
            if !ab_upper.contains(&joined) && decl_upper.contains(&joined) {
                return true;
            }
        }
        // Match >= 2 distinct non-generic stems (at least one outside `ability`'s own name).
        let stems = key_stems(value);
        if stems.len() >= 2 {
            let matched: Vec<&String> = stems
                .iter()
                .filter(|s| decl_upper.contains(s.as_str()))
                .collect();
            if matched.len() >= 2
                && matched
                    .iter()
                    .any(|s| !contains_ident_token(&ab_upper, s.as_str()))
            {
                return true;
            }
        }
        false
    }

    /// Whether `receiver` is declared as its own distinct `AbilityData { ... }` row or imported
    /// directly from a `data` module (not an alias of `ab_upper`).
    fn is_distinct_ability_data_const(code: &str, receiver: &str) -> bool {
        let owned_decl = format!("const {receiver}: AbilityData = AbilityData");
        if code.contains(&owned_decl) {
            return true;
        }
        let qualified = format!("data::{receiver}");
        if code.contains(&qualified) {
            return true;
        }
        // Also recognize `use ...::data::{ ..., RECEIVER, ... }` imports without aliasing.
        let mut start = 0;
        while let Some(pos) = code[start..].find("data::{") {
            let abs = start + pos;
            if let Some(close) = code[abs..].find('}') {
                let group = &code[abs..abs + close];
                if contains_ident_token(group, receiver) {
                    return true;
                }
            }
            start = abs + "data::{".len();
        }
        false
    }

    /// Returns true if `code` calls `.<method>("<value>")` on `ab_upper`, one of its `aliases`,
    /// or any expression not unambiguously bound to a different `AbilityData` constant
    /// (such as `LONE_DRUID_SAVAGE_ROAR_BEAR.value("duration")`).
    fn calls_value_lookup_for_ability(
        code: &str,
        ab_upper: &str,
        aliases: &[String],
        method: &str,
        value: &str,
    ) -> bool {
        let needle = format!(".{method}(\"{value}\")");
        let bytes = code.as_bytes();
        let mut start = 0;
        while let Some(pos) = code[start..].find(&needle) {
            let abs = start + pos;
            let mut end = abs;
            while end > 0 && bytes[end - 1].is_ascii_whitespace() {
                end -= 1;
            }
            let mut begin = end;
            while begin > 0 && is_ident_byte(bytes[begin - 1]) {
                begin -= 1;
            }
            let receiver = &code[begin..end];
            let is_other_ability_const = !receiver.is_empty()
                && receiver.contains('_')
                && receiver
                    .bytes()
                    .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
                && receiver != ab_upper
                && !aliases.iter().any(|a| a == receiver)
                && is_distinct_ability_data_const(code, receiver);
            if !is_other_ability_const {
                return true;
            }
            start = abs + needle.len();
        }
        false
    }

    /// Extracts all comments (`//...`, `/*...*/`) and string literals (`"..."`) from Rust source.
    fn extract_comments_and_strings(code: &str) -> String {
        let bytes = code.as_bytes();
        let n = bytes.len();
        let mut out = String::new();
        let mut i = 0;
        while i < n {
            if i + 1 < n && bytes[i] == b'/' && bytes[i + 1] == b'/' {
                let start = i;
                while i < n && bytes[i] != b'\n' {
                    i += 1;
                }
                out.push_str(&code[start..i]);
                out.push('\n');
                continue;
            }
            if i + 1 < n && bytes[i] == b'/' && bytes[i + 1] == b'*' {
                let start = i;
                i += 2;
                let mut depth = 1usize;
                while i + 1 < n && depth > 0 {
                    if bytes[i] == b'/' && bytes[i + 1] == b'*' {
                        depth += 1;
                        i += 2;
                    } else if bytes[i] == b'*' && bytes[i + 1] == b'/' {
                        depth -= 1;
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
                out.push_str(&code[start..i]);
                out.push('\n');
                continue;
            }
            if bytes[i] == b'"' {
                let start = i;
                i += 1;
                while i < n {
                    if bytes[i] == b'\\' {
                        i = (i + 2).min(n);
                    } else if bytes[i] == b'"' {
                        i += 1;
                        break;
                    } else {
                        i += 1;
                    }
                }
                out.push_str(&code[start..i]);
                out.push('\n');
                continue;
            }
            i += 1;
        }
        out
    }

    fn hero_stem_for_path(label: &str) -> &str {
        let path = Path::new(label);
        if let Some(parent) = path.parent()
            && parent
                .parent()
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str())
                == Some("heroes")
            && let Some(hero_dir) = parent.file_name().and_then(|n| n.to_str())
        {
            return hero_dir;
        }
        path.file_stem().and_then(|s| s.to_str()).unwrap_or("")
    }

    fn scan_source_for_policy_bypass(
        label: &str,
        source: &str,
        entries: &[(&str, &str, Reason)],
    ) -> Vec<String> {
        let code = strip_cfg_test_items(source);
        let comments_and_strings = extract_comments_and_strings(&code);
        let file_stem = hero_stem_for_path(label);
        let decls = collect_decl_names(&code);

        let mut problems = Vec::new();
        for &(ability, value, reason) in entries {
            let ab_upper = ability.to_ascii_uppercase();
            let in_hero_file = hero_file_matches_ability(file_stem, ability);
            let mentions_ability = code.contains(&ab_upper);
            if !in_hero_file && !mentions_ability {
                continue;
            }

            // `ModelledElsewhere` explicitly denotes a key read dynamically via `.value(...)`
            // or governed by another rule; check it against local `const`/`static` shadowing
            // only, while `Presentation | Retired | Unmodelled` must never be read, quoted, or
            // shadowed anywhere in `dotaoss_world` or `dotaoss_core`.
            let disallow_refs = !matches!(reason, Reason::ModelledElsewhere);

            if disallow_refs {
                let aliases = if mentions_ability {
                    collect_ability_aliases(&code, &ab_upper)
                } else {
                    Vec::new()
                };
                // 1. Direct dynamic lookup (`.value("k")`, `.first("k")`) or raw `.values[N]` indexing
                //    (catches both direct `ABILITY.values[...]` and aliased `ALIAS.values[...]`,
                //    while ignoring `.value("duration")` unambiguously invoked on a different ability).
                for method in ["value", "first"] {
                    if calls_value_lookup_for_ability(&code, &ab_upper, &aliases, method, value) {
                        problems.push(format!(
                            "{label}: dynamically reads {reason:?} key `{ability}.{value}` via `.{method}(\"{value}\")`"
                        ));
                    }
                }
                if mentions_ability {
                    let raw_idx = format!("{ab_upper}.values[");
                    if code.contains(&raw_idx) {
                        problems.push(format!(
                            "{label}: indexes raw `{raw_idx}...]` on ability with {reason:?} key `{ability}.{value}`"
                        ));
                    }
                    for alias in &aliases {
                        let aliased_idx = format!("{alias}.values[");
                        if contains_ident_token(&code, alias) && code.contains(&aliased_idx) {
                            problems.push(format!(
                                "{label}: indexes raw `{aliased_idx}...]` (alias of `{ab_upper}`) on ability with {reason:?} key `{ability}.{value}`"
                            ));
                        }
                    }
                }

                // 2. Exact KV key text inside comments/doc-comments or string literals (catches
                //    the exact original Bex bypass where doc comments quoted `tentacle_pull_delay`
                //    etc., without false-matching unrelated struct fields like `ring.pct_health_damage`).
                if value.contains('_') {
                    if contains_ident_token(&comments_and_strings, value) {
                        problems.push(format!(
                            "{label}: references {reason:?} key `{ability}.{value}` in comment/string; \
                             reclassify out of value_policy.rs and wire from `{ab_upper}_V`"
                        ));
                    }
                } else if in_hero_file {
                    let quoted = format!("\"{value}\"");
                    let ticked = format!("`{value}`");
                    let is_core_def = label.ends_with("/definition.rs");
                    if comments_and_strings.contains(&ticked)
                        || (!is_core_def && comments_and_strings.contains(&quoted))
                    {
                        problems.push(format!(
                            "{label}: quotes {reason:?} single-word key `{ability}.{value}`; \
                             reclassify out of value_policy.rs and wire from `{ab_upper}_V`"
                        ));
                    }
                }
            }

            // 3. `const` / `static` / `static mut` / `const fn` shadowing (including shortened
            //    Bex-style names), checked across ALL `LeftOut` reasons (`Presentation`, `Retired`,
            //    `Unmodelled`, and `ModelledElsewhere`).
            for name in &decls {
                let name_upper = name.to_ascii_uppercase();
                if value.contains('_') {
                    if decl_shadows_key(&name_upper, ability, value) {
                        problems.push(format!(
                            "{label}: declaration `{name}` shadows {reason:?} key `{ability}.{value}`; \
                             reclassify out of value_policy.rs and wire from `{ab_upper}_V`"
                        ));
                    }
                } else if in_hero_file && disallow_refs {
                    let suffix = format!("_{}", value.to_ascii_uppercase());
                    if name_upper.ends_with(&suffix) {
                        problems.push(format!(
                            "{label}: declaration `{name}` shadows {reason:?} key `{ability}.{value}`; \
                             reclassify out of value_policy.rs and wire from `{ab_upper}_V`"
                        ));
                    }
                }
            }
        }
        problems
    }

    fn value(levels: &[i64], bonuses: &[(&str, Bonus)]) -> Value {
        Value {
            name: "speed".to_owned(),
            levels: levels.to_vec(),
            bonuses: bonuses
                .iter()
                .map(|(key, bonus)| ((*key).to_owned(), bonus.clone()))
                .collect(),
            aoe: false,
            level_key: None,
            typed: true,
            raw_precise: None,
        }
    }

    #[test]
    fn a_value_nothing_held_makes_other_than_zero_is_inert() {
        let tree = ["special_bonus_unique_x_1".to_owned()];
        for says_nothing in [
            value(&[0], &[]),
            value(
                &[0, 0, 0],
                &[("special_bonus_scepter", Bonus::Add(vec![0]))],
            ),
            value(
                &[0],
                &[("special_bonus_unique_x_gone", Bonus::Add(vec![30_000]))],
            ),
            value(
                &[0],
                &[("special_bonus_unique_x_1", Bonus::Percent(20_000))],
            ),
        ] {
            assert!(super::inert(&says_nothing, &tree), "{says_nothing:?}");
        }
    }

    #[test]
    fn a_value_with_a_number_or_an_upgrade_that_gives_one_is_not_inert() {
        let tree = ["special_bonus_unique_x_1".to_owned()];
        for says_something in [
            value(&[0, 5_000], &[]),
            value(
                &[0],
                &[("special_bonus_unique_x_1", Bonus::Add(vec![30_000]))],
            ),
            value(
                &[0],
                &[("special_bonus_scepter", Bonus::Set(vec![0, 7_000]))],
            ),
            value(&[0], &[("special_bonus_shard_2", Bonus::Add(vec![1_000]))]),
            // A generic talent outside this tree may stand in a drafter's.
            value(
                &[0],
                &[("special_bonus_attack_speed_20", Bonus::Add(vec![1_000]))],
            ),
            value(
                &[0],
                &[(HERO_LEVELUP, Bonus::HeroLevels { add: 500, every: 1 })],
            ),
        ] {
            assert!(!super::inert(&says_something, &tree), "{says_something:?}");
        }
    }

    #[test]
    fn a_zero_a_rule_reads_stays_typed_until_a_patch_gives_it_a_number() {
        let ability = |level| {
            let text =
                format!(r#""x" {{ "AbilityValues" {{ "health_regen" "{level}" "slow" "0" }} }}"#);
            let block = heatel::keyvalues::parse_kv(&text).expect("KV");
            crate::ability::read(
                "broodmother_spin_web",
                block.get("x").expect("its block"),
                &[],
            )
            .expect("an ability")
        };
        let mut read = ability(0);
        super::leave_out_inert(&mut read, &[]).expect("still zero");
        let typed: Vec<_> = read
            .values
            .iter()
            .map(|v| (v.name.as_str(), v.typed))
            .collect();
        assert_eq!(typed, [("health_regen", true), ("slow", false)]);
        assert_eq!(
            super::leave_out_inert(&mut ability(3), &[]),
            Err(
                "broodmother_spin_web.health_regen is no longer zero: drop it from READ_AT_ZERO"
                    .to_owned()
            )
        );
    }

    #[test]
    fn an_entry_read_at_zero_that_names_no_value_is_refused() {
        let ability = |key: &str, name: &str| {
            let text = format!(r#""x" {{ "AbilityValues" {{ "{name}" "0" }} }}"#);
            let block = heatel::keyvalues::parse_kv(&text).expect("KV");
            crate::ability::read(key, block.get("x").expect("its block"), &[]).expect("an ability")
        };
        let read: Vec<_> = super::READ_AT_ZERO
            .iter()
            .filter_map(|known| known.split_once('.'))
            .map(|(key, name)| ability(key, name))
            .collect();
        assert_eq!(super::every_zero_read_stands(&read), Ok(()));
        assert_eq!(
            super::every_zero_read_stands(&read[1..]),
            Err(format!(
                "{} is no value of the scripts any longer: drop it from READ_AT_ZERO",
                super::READ_AT_ZERO[0]
            ))
        );
    }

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

    #[test]
    fn left_out_value_policy_keys_are_never_referenced_in_dotaoss_world() {
        let entries: Vec<(&str, &str, Reason)> = super::POLICY
            .keys
            .iter()
            .filter_map(|&(key, fate)| match fate {
                Fate::LeftOut(reason) => {
                    let (ab, val) = key.split_once('.')?;
                    Some((ab, val, reason))
                }
                _ => None,
            })
            .collect();
        let root = crate::repo();
        let mut problems = Vec::new();
        for path in non_test_source_files(&root) {
            let rel = path
                .strip_prefix(&root)
                .unwrap_or(&path)
                .display()
                .to_string();
            let text = std::fs::read_to_string(&path).expect("read runtime source");
            if is_generated_source(&text) {
                continue;
            }
            problems.extend(scan_source_for_policy_bypass(&rel, &text, &entries));
        }
        assert!(
            problems.is_empty(),
            "LeftOut value_policy.rs keys referenced in dotaoss_world / dotaoss_core:\n{}",
            problems.join("\n")
        );
    }

    #[test]
    fn value_policy_cross_check_catches_bex_and_all_bypass_patterns() {
        let bex_entries = [
            (
                "bex_howling_mass",
                "tentacle_pull_delay",
                Reason::Presentation,
            ),
            (
                "bex_howling_mass",
                "tentacle_spring_k",
                Reason::Presentation,
            ),
            (
                "bex_howling_mass",
                "tentacle_max_distance",
                Reason::Presentation,
            ),
            (
                "bex_howling_mass",
                "tentacle_initial_rest_length_mult",
                Reason::Presentation,
            ),
            (
                "warlock_golem_permanent_immolation",
                "tick_interval",
                Reason::Unmodelled,
            ),
            ("mars_gods_rebuke", "angle", Reason::Retired),
        ];

        // 1. Exact original Bex bypass WITHOUT comments (shortened const names).
        let bex_no_comments = "\
            #[cfg(test)]\n\
            use crate::test_helper;\n\
            const MASS_PULL_DELAY_TICKS: u32 = 8;\n\
            const MASS_TENTACLE_SPRING_FORCE: i32 = 90;\n\
            const MASS_TENTACLE_MAX_DIST: i32 = 600;\n\
            const MASS_TENTACLE_REST_MULT: i32 = 900;\n";
        let hits = scan_source_for_policy_bypass(
            "crates/dotaoss_world/src/game/systems/bex.rs",
            bex_no_comments,
            &bex_entries,
        );
        assert!(
            hits.iter().any(|h| h.contains("MASS_PULL_DELAY_TICKS")),
            "must catch shortened pull_delay even after early #[cfg(test)] use: {hits:?}"
        );
        assert!(
            hits.iter()
                .any(|h| h.contains("MASS_TENTACLE_SPRING_FORCE")),
            "must catch shortened tentacle_spring: {hits:?}"
        );
        assert!(
            hits.iter().any(|h| h.contains("MASS_TENTACLE_MAX_DIST")),
            "must catch shortened tentacle_max: {hits:?}"
        );
        assert!(
            hits.iter().any(|h| h.contains("MASS_TENTACLE_REST_MULT")),
            "must catch shortened tentacle_rest: {hits:?}"
        );

        // 2. Original Bex bypass WITH doc comments quoting key names.
        let bex_doc_comment = "/// Mirrors `tentacle_pull_delay`.\nconst DELAY: u32 = 8;\n";
        let hits = scan_source_for_policy_bypass(
            "crates/dotaoss_world/src/game/systems/bex.rs",
            bex_doc_comment,
            &bex_entries,
        );
        assert!(!hits.is_empty(), "must catch doc-comment key quote");

        // 3. UNMODELLED key via static & aliased dynamic lookup.
        let unmodelled_bypass = "\
            use warlock::data::WARLOCK_GOLEM_PERMANENT_IMMOLATION as IMM;\n\
            static TICK_INTERVAL_TICKS: u32 = 15;\n\
            fn f() { let _ = IMM.value(\"tick_interval\"); }\n";
        let hits = scan_source_for_policy_bypass(
            "crates/dotaoss_world/src/game/systems/warlock.rs",
            unmodelled_bypass,
            &bex_entries,
        );
        assert!(
            hits.len() >= 2,
            "must catch UNMODELLED static + aliased .value(): {hits:?}"
        );

        // 4. Single-word key in hero file + raw .values[0] indexing.
        let single_word = "\
            use mars::data::MARS_GODS_REBUKE;\n\
            const REBUKE_ANGLE: i32 = 140;\n\
            fn g() { let _ = MARS_GODS_REBUKE.values[0]; }\n";
        let hits = scan_source_for_policy_bypass(
            "crates/dotaoss_world/src/game/systems/mars.rs",
            single_word,
            &bex_entries,
        );
        assert!(
            hits.len() >= 2,
            "must catch single-word key + .values[0]: {hits:?}"
        );

        // 5. ModelledElsewhere: `Lv` VPK wrapper is allowed, hardcoded numeric `const` is caught.
        let elsewhere_entries = [(
            "kez_kazurai_katana",
            "backstab_angle",
            Reason::ModelledElsewhere,
        )];
        let lv_ok = "const IMPALE_BACKSTAB_ANGLE: Lv = Lv::new(d::KEZ_KAZURAI_KATANA.value(\"backstab_angle\"), &[]);\n";
        let hits = scan_source_for_policy_bypass(
            "crates/dotaoss_world/src/game/systems/kez.rs",
            lv_ok,
            &elsewhere_entries,
        );
        assert!(
            hits.is_empty(),
            "Lv wrapper reading VPK must pass: {hits:?}"
        );
        let hardcoded_elsewhere = "const IMPALE_BACKSTAB_ANGLE: i32 = 90;\n";
        let hits = scan_source_for_policy_bypass(
            "crates/dotaoss_world/src/game/systems/kez.rs",
            hardcoded_elsewhere,
            &elsewhere_entries,
        );
        assert!(
            hits.iter().any(|h| h.contains("IMPALE_BACKSTAB_ANGLE")),
            "hardcoded ModelledElsewhere const must be caught: {hits:?}"
        );

        // 6. Real `#[cfg(test)] mod tests { ... }` is still ignored cleanly, even with `'{'`
        //    char literals / `"}"` strings inside, AND production code after it is still checked!
        let in_tests_only = "\
            fn prod() {}\n\
            #[cfg(test)]\n\
            mod tests {\n\
                const LBRACE: char = '{';\n\
                const RBRACE_STR: &str = \"}\";\n\
                const TENTACLE_PULL_DELAY: u32 = 8;\n\
            }\n";
        let hits = scan_source_for_policy_bypass(
            "crates/dotaoss_world/src/game/systems/bex.rs",
            in_tests_only,
            &bex_entries,
        );
        assert!(hits.is_empty(), "test module should be ignored: {hits:?}");

        // 7. Commented-out `// #[cfg(test)]` MUST NOT hide production code below it, and a
        //    `'{` char literal inside a real `#[cfg(test)]` block MUST NOT desync brace depth.
        let comment_cfg_bypass = "\
            // #[cfg(test)]\n\
            fn still_prod() {}\n\
            #[cfg(test)]\n\
            mod tests {\n\
                const C: char = '{';\n\
            }\n\
            static mut TICK_INTERVAL_TICKS: u32 = 15;\n";
        let hits = scan_source_for_policy_bypass(
            "crates/dotaoss_world/src/game/systems/warlock.rs",
            comment_cfg_bypass,
            &bex_entries,
        );
        assert!(
            hits.iter().any(|h| h.contains("TICK_INTERVAL_TICKS")),
            "must catch static mut after commented #[cfg(test)] and test char '{{': {hits:?}"
        );

        // 8. Split hero files (`*_ticks.rs`, `rubick_steal.rs`, `brewlings.rs`) catch single-word
        //    keys AND aliased `R.values[0]` indexing.
        let split_entries = [
            ("rubick_telekinesis_land", "radius", Reason::Retired),
            ("brewmaster_primal_split", "duration", Reason::Retired),
        ];
        let aliased_split = "\
            use rubick::data::RUBICK_TELEKINESIS_LAND as R;\n\
            const LAND_RADIUS: i32 = 325;\n\
            fn f() { let _ = R.values[0]; }\n";
        let hits = scan_source_for_policy_bypass(
            "crates/dotaoss_world/src/game/systems/rubick_steal.rs",
            aliased_split,
            &split_entries,
        );
        assert!(
            hits.iter().any(|h| h.contains("LAND_RADIUS"))
                && hits.iter().any(|h| h.contains("R.values[")),
            "must catch single-word const + aliased R.values[0] in split hero file: {hits:?}"
        );
        let brewling_split = "/// Quotes `duration`.\nconst SPLIT_DURATION: i32 = 16;\n";
        let hits = scan_source_for_policy_bypass(
            "crates/dotaoss_world/src/game/systems/brewlings.rs",
            brewling_split,
            &split_entries,
        );
        assert!(
            hits.iter().any(|h| h.contains("SPLIT_DURATION"))
                && hits.iter().any(|h| h.contains("quotes")),
            "must catch single-word key in brewlings.rs: {hits:?}"
        );

        // 9. `crates/dotaoss_core/src/heroes/<hero>/kit.rs` resolves hero stem from directory name.
        let core_hit = scan_source_for_policy_bypass(
            "crates/dotaoss_core/src/heroes/mars/kit.rs",
            "const REBUKE_ANGLE: i32 = 140;\n",
            &bex_entries,
        );
        assert!(
            core_hit.iter().any(|h| h.contains("REBUKE_ANGLE")),
            "must catch core hero directory shadowing: {core_hit:?}"
        );

        // 10. `const MY_X` / `let alias` indirections must NOT bypass `.value()` or `.values[N]`
        //     checks even outside the hero's own file.
        let alias_bypass = "\
            use mars::data::MARS_GODS_REBUKE;\n\
            const MY_REBUKE: &AbilityData = &MARS_GODS_REBUKE;\n\
            fn f() {\n\
                let _ = MY_REBUKE.value(\"angle\");\n\
                let local_ref = &MARS_GODS_REBUKE;\n\
                let _ = local_ref.values[0];\n\
            }\n";
        let hits = scan_source_for_policy_bypass(
            "crates/dotaoss_world/src/game/systems/other.rs",
            alias_bypass,
            &bex_entries,
        );
        assert!(
            hits.iter().any(|h| h.contains(".value(\"angle\")"))
                && hits.iter().any(|h| h.contains("local_ref.values[")),
            "must catch const/let aliased .value() and .values[0] outside hero file: {hits:?}"
        );
    }
}
