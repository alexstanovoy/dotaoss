#!/usr/bin/env python3
"""Deterministic, idempotent codemod and verifier for EffectPolicy declarations across
dotaoss_core (`effect.rs` and every `heroes/*/definition.rs`).

Every EffectDef row must declare an explicit EffectPolicy whose `stack`, `count`, and `clock`
fields match the authoritative audited/traced tables below:
- `stack`: audited runtime stacking policy (zero Legacy / zero implicit defaults).
- `count`: icon counter policy (`None`, `Stacks`, or `Rows`).
- `clock`: derived strictly from runtime traces of `Modifiers::put_with`,
  `World::apply_aura_modifier`, and `World::renew_modifier_input` across the coverage pin
  and full scenario suites; unexercised and dual-mode effects are explicitly `Clock::Unverified`.

Usage:
    python3 tools/codemods/effect_policies.py [--check]
"""

from __future__ import annotations

import argparse
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[2]
CORE_SRC = ROOT / "crates/dotaoss_core/src"

LOCKOUT_FAMILY_KEYS: dict[str, int] = {
    "modifier_disruptor_electromagnetic_repulsion_touch_lockout": 1,
}

# Audited runtime PerSource stacking policies (Battle Hunger base row is PerSource; Shard
# overrides to Multiple at runtime).
PER_SOURCE_KEYS: frozenset[str] = frozenset(
    {
        "modifier_abyssal_underlord_firestorm_burn",
        "modifier_axe_battle_hunger",
        "modifier_axe_counter_helix_damage_reduction",
        "modifier_bane_fiends_grip",
        "modifier_bane_ichor_of_nyctasha_debuff",
        "modifier_batrider_flaming_lasso",
        "modifier_beastmaster_axe_stack_counter",
        "modifier_black_dragon_dragonhide_aura_bonus",
        "modifier_broodmother_spawn_spiderite_debuff",
        "modifier_clinkz_infernal_shred_armor_piercing",
        "modifier_dark_willow_cursed_crown",
        "modifier_doom_bringer_lvl_pain_debuff",
        "modifier_earth_spirit_magnetize",
        "modifier_elder_titan_natural_order_armor",
        "modifier_elder_titan_natural_order_magic_resistance",
        "modifier_fountain_glyph",
        "modifier_furion_curse_of_the_forest",
        "modifier_ghost_frost_attack_slow",
        "modifier_gnoll_assassin_envenomed_weapon_poison",
        "modifier_grimstroke_ink_trail_debuff",
        "modifier_hill_troll_rally",
        "modifier_item_ancient_janggo_active",
        "modifier_item_boots_of_bearing_active",
        "modifier_keeper_of_the_light_will_o_wisp",
        "modifier_lion_finger_of_death",
        "modifier_lion_finger_of_death_delay",
        "modifier_lion_mana_drain",
        "modifier_lycan_pack_hunter_marked",
        "modifier_marci_bodyguard_barrier",
        "modifier_monkey_king_quadruple_tap_counter",
        "modifier_naga_siren_ensnare",
        "modifier_naga_siren_song_of_the_siren",
        "modifier_naga_siren_song_of_the_siren_healing",
        "modifier_pangolier_gyroshell_stunned",
        "modifier_pugna_life_drain",
        "modifier_roshan_moving_knockback_timeout",
        "modifier_shadow_demon_shadow_poison",
        "modifier_shukuchi_geminate_attack_mark",
        "modifier_shukuchi_slow",
        "modifier_sniper_assassinate",
        "modifier_spawnlord_master_freeze_root",
        "modifier_techies_reactive_tazer",
        "modifier_terrorblade_reflection_slow",
        "modifier_troll_warlord_battle_trance_ally",
        "modifier_weaver_threads_of_fate_established",
    }
)

# Complete authoritative Multiple stacking policies across all EffectDef rows.
MULTIPLE_KEYS: frozenset[str] = frozenset(
    {
        "modifier_ancient_apparition_bone_chill_debuff",
        "modifier_arc_warden_flux",
        "modifier_bane_fiends_grip_cast_illusion",
        "modifier_batrider_smoldering_resin_debuff",
        "modifier_bristleback_quill_spray",
        "modifier_broodmother_spawn_spiderlings",
        "modifier_broodmother_spiders_milk_heal",
        "modifier_crystal_maiden_crystal_nova_barrier",
        "modifier_dazzle_innate_weave_armor_counter",
        "modifier_doom_bringer_devour",
        "modifier_ember_spirit_fire_remnant_timer",
        "modifier_faceless_void_time_dilation_slow",
        "modifier_foragers_kit",
        "modifier_item_foragers_nuts_consumed",
        "modifier_item_red_ledger_bounty",
        "modifier_invoker_chaos_meteor_burn",
        "modifier_invoker_exort_instance",
        "modifier_invoker_quas_instance",
        "modifier_invoker_wex_instance",
        "modifier_item_soul_ring_buff",
        "modifier_largo_croak_of_genius_debuff",
        "modifier_legion_commander_outfight_them_buff",
        "modifier_legion_commander_press_the_attack",
        "modifier_leshrac_diabolic_edict",
        "modifier_lina_slow_burn",
        "modifier_lycan_summon_wolves_critical_strike",
        "modifier_magnataur_reverse_polarity_stats",
        "modifier_mars_arena_of_blood_scepter_buff",
        "modifier_necrolyte_sadist_counter",
        "modifier_obsidian_destroyer_equilibrium_barrier",
        "modifier_oracle_purifying_flames",
        "modifier_puck_coiled",
        "modifier_queenofpain_sonic_wave_damage",
        "modifier_razor_eye_of_the_storm",
        "modifier_razor_static_link_buff",
        "modifier_razor_static_link_debuff",
        "modifier_ringmaster_wheel_mesmerize_facing",
        "modifier_ringmaster_wheel_mesmerize_pull",
        "modifier_rune_regen",
        "modifier_shredder_reactive_armor",
        "modifier_shredder_whirling_death_debuff",
        "modifier_silencer_curse_of_the_silent",
        "modifier_silencer_glaives_of_wisdom_buff_counter",
        "modifier_silencer_glaives_of_wisdom_debuff_counter",
        "modifier_skywrath_mage_shard_bonus_counter",
        "modifier_skywrath_mage_shield_barrier",
        "modifier_slark_essence_shift",
        "modifier_slark_essence_shift_debuff_counter",
        "modifier_slark_saltwater_shiv_buff",
        "modifier_slark_saltwater_shiv_effect",
        "modifier_snapfire_lil_shredder_buff",
        "modifier_spirit_breaker_bull_rush",
        "modifier_templar_assassin_meld_armor",
        "modifier_templar_assassin_refraction_absorb",
        "modifier_undying_decay_buff_counter",
        "modifier_undying_decay_debuff_counter",
        "modifier_vengefulspirit_wave_of_terror_buff",
        "modifier_void_spirit_astral_step_debuff",
        "modifier_warlock_fatal_bonds",
        "modifier_warlock_shadow_word",
        "modifier_windrunner_tailwind_counter",
    }
)

STACKS_KEYS: frozenset[str] = frozenset(
    {
        "modifier_alchemist_corrosive_weaponry_debuff",
        "modifier_alchemist_goblins_greed",
        "modifier_alchemist_scepter_bonus_damage",
        "modifier_axe_battle_hunger_self_movespeed",
        "modifier_axe_counter_helix",
        "modifier_axe_culling_blade_permanent",
        "modifier_bane_ichor_of_nyctasha_debuff",
        "modifier_batrider_sticky_napalm",
        "modifier_beastmaster_axe_stack_counter",
        "modifier_beastmaster_thunderhide_drum_aura",
        "modifier_bex_madness_tracker",
        "modifier_bloodseeker_thirst_speed",
        "modifier_bristleback_viscous_nasal_goo",
        "modifier_bristleback_warpath",
        "modifier_centaur_doubleedge_buff",
        "modifier_chaos_knight_armageddon",
        "modifier_clinkz_infernal_shred_armor_piercing",
        "modifier_dawnbreaker_luminosity_attack_buff",
        "modifier_drow_ranger_frost_arrows_hypothermia",
        "modifier_faceless_void_time_dilation_selfbuff",
        "modifier_faceless_void_time_dilation_slow",
        "modifier_forged_spirit_melting_strike_debuff",
        "modifier_fountain_fury_swipes_damage_increase",
        "modifier_gyrocopter_afterburner",
        "modifier_gyrocopter_flak_cannon",
        "modifier_hoodwink_sharpshooter_windup",
        "modifier_huskar_burning_spear_debuff",
        "modifier_item_grisgris_counter",
        "modifier_item_prophets_pendulum",
        "modifier_item_vile_phial_counter",
        "modifier_spellslinger_restore",
        "modifier_juggernaut_bladeform",
        "modifier_juggernaut_bladeform_linger",
        "modifier_keeper_of_the_light_radiant_bind",
        "modifier_kez_katana_bleed",
        "modifier_largo_groovin",
        "modifier_legion_commander_duel_damage_boost",
        "modifier_legion_commander_moment_of_courage",
        "modifier_marci_unleash_flurry",
        "modifier_mars_dauntless_effect",
        "modifier_life_stealer_feast",
        "modifier_lina_fiery_soul",
        "modifier_lion_finger_of_death_kill_counter",
        "modifier_lion_finger_punch",
        "modifier_lone_druid_entangle_counter",
        "modifier_monkey_king_quadruple_tap_bonuses",
        "modifier_monkey_king_quadruple_tap_counter",
        "modifier_muerta_supernatural",
        "modifier_naga_riptide_counter",
        "modifier_naga_siren_eelskin",
        "modifier_necrolyte_reapers_scythe_respawn_time",
        "modifier_nevermore_necromastery",
        "modifier_nevermore_shadowraze_debuff",
        "modifier_obsidian_destroyer_equilibrium_buff_counter",
        "modifier_obsidian_destroyer_equilibrium_debuff_counter",
        "modifier_ogre_magi_smash_buff",
        "modifier_phoenix_fire_spirit_count",
        "modifier_primal_beast_colossal",
        "modifier_primal_beast_uproar",
        "modifier_pudge_innate_graft_flesh",
        "modifier_rattletrap_junk_mail",
        "modifier_razor_eye_of_the_storm_armor",
        "modifier_razor_static_link_buff",
        "modifier_razor_static_link_debuff",
        "modifier_ringmaster_souvenir_charges",
        "modifier_rubick_curiosity",
        "modifier_shadow_demon_menace_crushed",
        "modifier_shadow_demon_shadow_poison",
        "modifier_silencer_brain_drain",
        "modifier_silencer_brain_drain_permanent_debuff",
        "modifier_skeleton_king_bone_guard",
        "modifier_slardar_bash_active",
        "modifier_slark_essence_shift_permanent_buff",
        "modifier_slark_essence_shift_permanent_debuff",
        "modifier_snapfire_lil_shredder_debuff",
        "modifier_storm_spirit_electric_rave",
        "modifier_sven_warcry",
        "modifier_templar_assassin_refraction_damage",
        "modifier_tidehunter_leviathans_catch",
        "modifier_tinker_shrink_ray",
        "modifier_tiny_tree_grab",
        "modifier_treant_living_armor",
        "modifier_troll_warlord_fervor",
        "modifier_undying_tombstone_zombie_deathstrike_slow_counter",
        "modifier_ursa_fury_swipes_damage_increase",
        "modifier_ursa_overpower",
        "modifier_visage_armor_reduction",
        "modifier_visage_gravekeepers_cloak",
        "modifier_visage_soul_assumption",
        "modifier_weaver_threads_of_fate",
    }
)

# Multiple-instance effects whose active rows fold into a single counted HUD icon (`Count::Rows`).
ROWS_COUNT_KEYS: frozenset[str] = frozenset(
    {
        "modifier_ancient_apparition_bone_chill_debuff",
        "modifier_bristleback_quill_spray",
        "modifier_dazzle_innate_weave_armor_counter",
        "modifier_furion_curse_of_the_forest",
        "modifier_invoker_exort_instance",
        "modifier_invoker_quas_instance",
        "modifier_invoker_wex_instance",
        "modifier_legion_commander_outfight_them_buff",
        "modifier_shredder_reactive_armor",
        "modifier_lycan_pack_hunter_marked",
        "modifier_necrolyte_sadist_counter",
        "modifier_silencer_glaives_of_wisdom_buff_counter",
        "modifier_silencer_glaives_of_wisdom_debuff_counter",
        "modifier_skywrath_mage_shard_bonus_counter",
        "modifier_skywrath_mage_shield_barrier",
        "modifier_slark_essence_shift",
        "modifier_slark_essence_shift_debuff_counter",
        "modifier_snapfire_lil_shredder_buff",
        "modifier_spirit_breaker_bull_rush",
        "modifier_templar_assassin_refraction_absorb",
        "modifier_undying_decay_buff_counter",
        "modifier_undying_decay_debuff_counter",
        "modifier_windrunner_tailwind_counter",
    }
)

# Exact aura/zone linger durations (in ticks) traced from real matches.
AURA_CLOCK_LINGERS: dict[str, int] = {
    "modifier_drow_ranger_marksmanship_aura_bonus": 15,
    "modifier_alchemist_acid_spray": 15,
    "modifier_alpha_wolf_command_aura_bonus": 15,
    "modifier_ancient_rock_golem_weakening": 15,
    "modifier_big_thunder_lizard_wardrums_aura": 15,
    "modifier_black_dragon_dragonhide_aura_bonus": 15,
    "modifier_black_drake_magic_amplification": 15,
    "modifier_centaur_khan_endurance_aura_bonus": 15,
    "modifier_ceremonial_robe_aura": 15,
    "modifier_dark_seer_surge_trail": 30,
    "modifier_dawnbreaker_converge": 30,
    "modifier_dragon_knight_fireball_burn": 61,
    "modifier_eimermole_miners": 15,
    "modifier_enraged_wildkin_toughness_aura_bonus": 15,
    "modifier_flagbearer_creep_aura_effect": 15,
    "modifier_forest_troll_high_priest_heal_amp_bonus": 15,
    "modifier_forest_troll_high_priest_mana_aura_bonus": 15,
    "modifier_fountain_aura_buff": 90,
    "modifier_fountain_glyph": 3,
    "modifier_frogmen_riverborn_aura_bonus": 15,
    "modifier_frostbitten_golem_time_warp_aura_bonus": 15,
    "modifier_granite_golem_hp_aura_bonus": 15,
    "modifier_hill_troll_rally": 15,
    "modifier_ice_vortex": 15,
    "modifier_item_ancient_janggo_aura": 15,
    "modifier_item_assault_negative_armor": 15,
    "modifier_item_assault_positive": 15,
    "modifier_item_bloodstone_aura": 15,
    "modifier_item_boots_of_bearing_aura": 15,
    "modifier_item_buckler_effect": 15,
    "modifier_item_crellas_crozier_debuff": 15,
    "modifier_item_guardian_greaves_aura": 15,
    "modifier_item_headdress_aura": 15,
    "modifier_holy_locket_active_buff": 15,
    "modifier_item_kobold_cup": 15,
    "modifier_item_mekansm_aura": 15,
    "modifier_item_pipe_aura": 15,
    "modifier_mars_arena_of_blood_buff": 15,
    "modifier_item_radiance_debuff": 15,
    "modifier_item_ring_of_basilius_effect": 15,
    "modifier_item_ristuls_devotion_aura": 15,
    "modifier_item_shivas_guard_aura": 15,
    "modifier_item_vladmir_aura": 15,
    "modifier_juggernaut_healing_ward_heal": 75,
    "modifier_kobold_taskmaster_speed_aura_bonus": 15,
    "modifier_kobold_tunneler_prospecting_aura_money": 15,
    "modifier_largo_frogstomp_debuff": 15,
    "modifier_mudgolem_cloak_aura_bonus": 15,
    "modifier_naga_siren_song_of_the_siren": 12,
    "modifier_necronomicon_archer_aura": 15,
    "modifier_nevermore_presence": 15,
    "modifier_night_stalker_crippling_fear": 15,
    "modifier_ogre_seal_pup_disapproval": 15,
    "modifier_roshan_devotion": 15,
    "modifier_roshan_revengeroar": 15,
    "modifier_satyr_hellcaller_unholy_aura_bonus": 15,
    "modifier_spawnlord_aura_bonus": 15,
    "modifier_terrorblade_dark_unity": 15,
    "modifier_tornado_tempest_debuff": 15,
    "modifier_tower_armor_bonus": 15,
    "modifier_tusk_frozen_sigil": 15,
    "modifier_tusk_tag_team": 15,
    "modifier_tusk_tag_team_attack_slow": 15,
    "modifier_ember_spirit_flame_guard_debuff": 15,
    "modifier_enigma_black_hole_pull_scepter": 15,
    "modifier_slark_depth_shroud": 15,
    "modifier_warlock_golem_permanent_immolation_debuff": 15,
    "modifier_windrunner_gale_force": 15,
}

# Effects traced exclusively with no expiry (`ticks_left == None`) in real matches.
ENDLESS_CLOCK_KEYS: frozenset[str] = frozenset(
    {
        "modifier_alchemist_scepter_bonus_damage",
        "modifier_arc_warden_runic_infusion",
        "modifier_arc_warden_tempest_double",
        "modifier_axe_battle_hunger_self_movespeed",
        "modifier_axe_counter_helix",
        "modifier_axe_culling_blade_permanent",
        "modifier_backdoor_protection_active",
        "modifier_bane_ichor_of_nyctasha_debuff",
        "modifier_bex_cosmic_horror_behavior",
        "modifier_bex_engorge_victim",
        "modifier_bex_madness_intrinsic",
        "modifier_bex_tendril_behavior",
        "modifier_bloodseeker_thirst_speed",
        "modifier_bloodseeker_thirst_vision",
        "modifier_brewmaster_drunken_brawler",
        "modifier_brewmaster_earth_spell_immunity",
        "modifier_brewmaster_primal_split_fire_phase",
        "modifier_chaos_knight_armageddon",
        "modifier_chaos_knight_armageddon_windup",
        "modifier_chen_anoint",
        "modifier_chen_holy_persuasion",
        "modifier_courier_flying",
        "modifier_dawnbreaker_luminosity_attack_buff",
        "modifier_dazzle_nothl_projection_physical_body_debuff",
        "modifier_death_prophet_exorcism",
        "modifier_death_prophet_witchcraft",
        "modifier_demonic_conversion",
        "modifier_dominated",
        "modifier_earth_spirit_rolling_boulder_caster",
        "modifier_earthshaker_slugger",
        "modifier_foragers_kit",
        "modifier_item_foragers_nuts_consumed",
        "modifier_item_red_ledger_bounty",
        "modifier_item_berserkers_sabatons_active",
        "modifier_fountain_invulnerability",
        "modifier_gyrocopter_homing_missile",
        "modifier_gyrocopter_afterburner",
        "modifier_harpy_scout_take_off",
        "modifier_invoker_exort_instance",
        "modifier_invoker_quas_instance",
        "modifier_invoker_wex_instance",
        "modifier_item_armlet_unholy_strength",
        "modifier_item_grisgris_counter",
        "modifier_item_helm_of_the_hivemind",
        "modifier_item_moon_shard_consumed",
        "modifier_juggernaut_bladeform",
        "modifier_kez_sai",
        "modifier_kez_switch_weapons_flutter_katana",
        "modifier_largo_amphibian_rhapsody_self",
        "modifier_legion_commander_duel_damage_boost",
        "modifier_legion_commander_moment_of_courage",
        "modifier_leshrac_pulse_nova",
        "modifier_lich_ice_spire",
        "modifier_life_stealer_feast",
        "modifier_life_stealer_infest",
        "modifier_life_stealer_infest_effect",
        "modifier_lion_finger_of_death_kill_counter",
        "modifier_lion_to_hell_and_back_buff",
        "modifier_lone_druid_spirit_link",
        "modifier_lone_druid_summon_druid_death_deferral",
        "modifier_lycan_summon_wolves_invis",
        "modifier_mars_bulwark_active",
        "modifier_mars_dauntless_effect",
        "modifier_mars_spear_impale",
        "modifier_medusa_split_shot",
        "modifier_miniboss_radiance",
        "modifier_miniboss_reflect",
        "modifier_miniboss_unyielding_shield",
        "modifier_monkey_king_bounce_perch",
        "modifier_monkey_king_transform",
        "modifier_morphling_morph",
        "modifier_morphling_morph_agi",
        "modifier_morphling_morph_str",
        "modifier_muerta_supernatural",
        "modifier_naga_siren_eelskin",
        "modifier_death_seeker_out_of_world",
        "modifier_necrolyte_reapers_scythe_respawn_time",
        "modifier_neutral_upgrade",
        "modifier_nevermore_necromastery",
        "modifier_nyx_assassin_burrow",
        "modifier_nyx_assassin_scarab_metabolism",
        "modifier_oracle_prognosticate",
        "modifier_phantom_assassin_blurred",
        "modifier_phased",
        "modifier_primal_beast_onslaught_movement_adjustable",
        "modifier_pudge_innate_graft_flesh",
        "modifier_pugna_nether_ward",
        "modifier_rattletrap_junk_mail",
        "modifier_rattletrap_hookshot",
        "modifier_razor_unstable_current",
        "modifier_riki_backstab",
        "modifier_riki_innate_backstab",
        "modifier_ringmaster_souvenir_charges",
        "modifier_roshan_devotion_aura",
        "modifier_roshan_inherent_buffs",
        "modifier_roshan_spell_block",
        "modifier_rubick_arcane_supremacy",
        "modifier_rubick_curiosity",
        "modifier_shadow_demon_demonic_cleanse",
        "modifier_shadow_shaman_serpent_ward",
        "modifier_shredder_chakram_disarm",
        "modifier_shredder_timber_chain",
        "modifier_silencer_brain_drain",
        "modifier_silencer_brain_drain_permanent_debuff",
        "modifier_skeleton_king_bone_guard",
        "modifier_skeleton_king_bone_guard_summon",
        "modifier_slardar_bash_active",
        "modifier_slark_dark_pact",
        "modifier_slark_essence_shift_permanent_buff",
        "modifier_slark_essence_shift_permanent_debuff",
        "modifier_slark_pounce",
        "modifier_spirit_breaker_charge_of_darkness",
        "modifier_spirit_breaker_charge_of_darkness_target",
        "modifier_stacked_neutral",
        "modifier_storm_spirit_ball_lightning",
        "modifier_storm_spirit_galvanized",
        "modifier_storm_spirit_overload",
        "modifier_sven_stormbolt_hide",
        "modifier_sven_wrath_of_god",
        "modifier_techies_land_mine",
        "modifier_templar_assassin_inner_peace",
        "modifier_templar_assassin_meld",
        "modifier_templar_assassin_trap",
        "modifier_terrorblade_reflection_invulnerability",
        "modifier_tidehunter_kraken_shell",
        "modifier_tidehunter_leviathans_catch",
        "modifier_tinker_rearm",
        "modifier_tiny_tree_grab",
        "modifier_treant_natures_guise_invis",
        "modifier_troll_warlord_berserkers_rage",
        "modifier_troll_warlord_fervor",
        "modifier_twin_gate_fx",
        "modifier_vengefulspirit_hybrid_xp_earn",
        "modifier_vengefulspirit_retribution_tracker",
        "modifier_venomancer_plague_ward",
        "modifier_viper_nose_dive",
        "modifier_visage_gravekeepers_cloak",
        "modifier_visage_gravekeepers_cloak_aura",
        "modifier_voodoo_restoration_aura",
        "modifier_watch_tower_invulnerable",
        "modifier_weaver_swarm_debuff",
        "modifier_item_eldwurms_edda",
        "modifier_item_harmonizer",
        "modifier_item_prophets_pendulum",
        "modifier_item_red_ledger_bounty",
        "modifier_naga_riptide_counter",
        "modifier_oracle_diviners_deck_death_next",
        "modifier_oracle_diviners_deck_the_fool_next",
        "modifier_oracle_diviners_deck_the_lovers_next",
        "modifier_oracle_diviners_deck_the_tower_next",
        "modifier_oracle_diviners_deck_the_world_next",
        "modifier_visage_soul_assumption",
        "modifier_weaver_threads_of_fate",
        "modifier_wisp_tether",
        "modifier_wisp_tether_haste",
        "modifier_xp_fountain_aura",
        "modifier_zuus_cloud",
        "modifier_zuus_lightning_hands",
    }
)

# Effects traced exclusively with positive timed durations (`ticks_left == Some(t > 0)`) in real matches.
TIMED_CLOCK_KEYS: frozenset[str] = frozenset(
    {
        "modifier_alchemist_chemical_rage_transform",
        "modifier_arc_warden_magnetic_field_evasion",
        "modifier_bane_fiends_grip_cast_illusion",
        "modifier_black_dragon_fireball_dive",
        "modifier_dragon_knight_black_dragon_tooltip",
        "modifier_ember_spirit_fire_remnant_timer",
        "modifier_item_caduceus_ally_cooldown",
        "modifier_item_caduceus_enemy_cooldown",
        "modifier_item_ethereal_blade_ethereal",
        "modifier_item_fallen_sky_burn",
        "modifier_item_harpoon_slow",
        "modifier_item_polliwog_charm_buff",
        "modifier_lone_druid_entangle_counter",
        "modifier_lone_druid_rabid",
        "modifier_lone_druid_true_form_transform",
        "modifier_minotaur_horn_immune",
        "modifier_spellslinger_restore",
        "modifier_silver_edge_debuff",
        "modifier_rattletrap_jetpack_tracker",
        "modifier_rubick_spell_steal",
        "modifier_tusk_snowball_target",
        "modifier_tusk_snowball_visible",
        "modifier_tusk_tag_team_aura",
        "modifier_wisp_tether_cooldown",
        "modifier_undying_tombstone_zombie_deathlust",
        "modifier_abaddon_aphotic_shield",
        "modifier_abaddon_borrowed_time",
        "modifier_abaddon_frostmourne_buff",
        "modifier_abaddon_frostmourne_debuff_bonus",
        "modifier_abaddon_mist_coil_effect",
        "modifier_abaddon_withering_mist_debuff",
        "modifier_abyssal_underlord_atrophy_aura_dmg_buff_counter",
        "modifier_abyssal_underlord_atrophy_aura_effect",
        "modifier_abyssal_underlord_firestorm_burn",
        "modifier_abyssal_underlord_pit_of_malice_ensare",
        "modifier_abyssal_underlord_pit_of_malice_slow",
        "modifier_aegis_regen",
        "modifier_alchemist_berserk_potion",
        "modifier_alchemist_chemical_rage",
        "modifier_alchemist_corrosive_weaponry_debuff",
        "modifier_alchemist_unstable_concoction",
        "modifier_ancient_apparition_bone_chill_debuff",
        "modifier_ancientapparition_coldfeet_freeze",
        "modifier_antimage_counterspell",
        "modifier_antimage_empowered_mana_break",
        "modifier_antimage_empowered_mana_break_debuff",
        "modifier_antimage_persectur_slow",
        "modifier_arc_warden_flux",
        "modifier_arc_warden_magnetic_field_attack_speed",
        "modifier_arc_warden_spark_wraith_purge",
        "modifier_axe_battle_hunger",
        "modifier_axe_berserkers_call",
        "modifier_axe_berserkers_call_armor",
        "modifier_axe_counter_helix_damage_reduction",
        "modifier_axe_culling_blade_boost",
        "modifier_bane_enfeeble_effect",
        "modifier_bane_fiends_grip",
        "modifier_bane_nightmare",
        "modifier_bane_nightmare_invulnerable",
        "modifier_bashed",
        "modifier_batrider_firefly",
        "modifier_batrider_flaming_lasso",
        "modifier_batrider_flaming_lasso_self",
        "modifier_batrider_smoldering_resin_debuff",
        "modifier_batrider_sticky_napalm",
        "modifier_beastmaster_axe_stack_counter",
        "modifier_beastmaster_boar_poison_effect",
        "modifier_beastmaster_hawk_dive_root",
        "modifier_beastmaster_inner_beast",
        "modifier_beastmaster_primal_roar_slow",
        "modifier_beastmaster_primal_roar_speed",
        "modifier_beastmaster_thunderhide_drum_aura",
        "modifier_beastmaster_thunderhide_slam",
        "modifier_bex_cosmic_horrors_rooted",
        "modifier_bex_eldritch_grasp",
        "modifier_bex_eldritch_grasp_latch",
        "modifier_bex_eldritch_grasp_pull",
        "modifier_bex_engorge",
        "modifier_bex_howling_mass",
        "modifier_bex_howling_mass_ejection_knockback",
        "modifier_bex_howling_mass_horror_retaliate_tracker",
        "modifier_bex_howling_mass_transform",
        "modifier_bex_madness_debuff",
        "modifier_bex_madness_tracker",
        "modifier_bex_shriek",
        "modifier_bex_shriek_radial",
        "modifier_bex_tendril_slow",
        "modifier_big_thunder_lizard_frenzy",
        "modifier_big_thunder_lizard_slam",
        "modifier_black_dragon_fireball_burn",
        "modifier_black_king_bar_immune",
        "modifier_blight_stone_buff",
        "modifier_bloodseeker_bloodrage",
        "modifier_bloodseeker_rupture",
        "modifier_bloodthorn_debuff",
        "modifier_bottle_regeneration",
        "modifier_bounty_hunter_track",
        "modifier_bounty_hunter_wind_walk",
        "modifier_bounty_hunter_wind_walk_slow",
        "modifier_break",
        "modifier_brewmaster_cinder_brew",
        "modifier_brewmaster_cinder_brew_ignite",
        "modifier_brewmaster_drunken_brawler_brewed_up",
        "modifier_brewmaster_liquid_courage_passive",
        "modifier_brewmaster_storm_cyclone",
        "modifier_brewmaster_storm_wind_walk",
        "modifier_brewmaster_thunder_clap",
        "modifier_bristleback_active_conical_quill_spray",
        "modifier_bristleback_quill_spray",
        "modifier_bristleback_viscous_nasal_goo",
        "modifier_bristleback_warpath",
        "modifier_broodmother_incapacitating_bite_orb",
        "modifier_broodmother_insatiable_hunger",
        "modifier_broodmother_poison_sting_debuff",
        "modifier_broodmother_spawn_spiderite_debuff",
        "modifier_broodmother_spawn_spiderlings",
        "modifier_broodmother_spawn_spiderlings_slow",
        "modifier_broodmother_spiders_milk_heal",
        "modifier_broodmother_spin_web",
        "modifier_broodmother_sticky_snare_root",
        "modifier_centaur_mounted",
        "modifier_centaur_doubleedge_buff",
        "modifier_centaur_doubleedge_slow",
        "modifier_centaur_hoof_stomp_windup",
        "modifier_centaur_stampede",
        "modifier_centaur_stampede_slow",
        "modifier_centaur_hitched_into_cart",
        "modifier_chaos_knight_armageddon_charge",
        "modifier_chaos_knight_phantasm",
        "modifier_chaos_knight_reality_rift_debuff",
        "modifier_chen_divine_favor_armor",
        "modifier_chen_divine_favor_aura",
        "modifier_chen_hand_of_god",
        "modifier_chen_hand_of_god_debuff_immune",
        "modifier_chen_holy_persuasion_teleport",
        "modifier_chen_penitence",
        "modifier_chen_penitence_attack_speed_buff",
        "modifier_chilling_touch_super_slow",
        "modifier_clarity_potion",
        "modifier_clinkz_burning_army",
        "modifier_clinkz_burning_barrage",
        "modifier_clinkz_death_pact",
        "modifier_clinkz_infernal_shred_armor_piercing",
        "modifier_clinkz_strafe",
        "modifier_clinkz_wind_walk",
        "modifier_cold_feet",
        "modifier_courier_burst",
        "modifier_courier_shield",
        "modifier_creep_haste",
        "modifier_creep_slow",
        "modifier_crystal_maiden_brilliance_aura_effect",
        "modifier_crystal_maiden_crystal_clone_statue",
        "modifier_crystal_maiden_crystal_nova",
        "modifier_crystal_maiden_crystal_nova_barrier",
        "modifier_crystal_maiden_freezing_field",
        "modifier_crystal_maiden_freezing_field_slow",
        "modifier_crystal_maiden_frostbite",
        "modifier_dark_seer_ion_shell",
        "modifier_dark_seer_normal_punch_stun",
        "modifier_dark_seer_surge",
        "modifier_dark_seer_vacuum",
        "modifier_dark_seer_wall_slow",
        "modifier_dark_willow_bedlam",
        "modifier_dark_willow_bramble_maze",
        "modifier_dark_willow_cursed_crown",
        "modifier_dark_willow_debuff_fear",
        "modifier_dark_willow_shadow_realm_buff",
        "modifier_dawnbreaker_break_of_dawn",
        "modifier_dawnbreaker_fire_wreath_caster",
        "modifier_dawnbreaker_fire_wreath_slow",
        "modifier_dawnbreaker_fire_wreath_smash_stun",
        "modifier_dawnbreaker_solar_guardian_air_time",
        "modifier_dawnbreaker_solar_guardian_disable",
        "modifier_dazzle_innate_weave_armor_counter",
        "modifier_dazzle_nothl_projection_soul_debuff",
        "modifier_dazzle_poison_touch",
        "modifier_dazzle_shallow_grave",
        "modifier_death_prophet_crypt_swarm_slow",
        "modifier_death_prophet_silence",
        "modifier_death_prophet_spirit_siphon",
        "modifier_death_prophet_spirit_siphon_slow",
        "modifier_desolator_buff",
        "modifier_disarmed",
        "modifier_disruptor_electromagnetic_repulsion_touch_lockout",
        "modifier_disruptor_static_storm",
        "modifier_disruptor_thunder_strike",
        "modifier_disruptor_thunderstrike_slow",
        "modifier_doom_bringer_devour",
        "modifier_doom_bringer_doom",
        "modifier_doom_bringer_doom_aura_self",
        "modifier_doom_bringer_infernal_blade_burn",
        "modifier_doom_bringer_lvl_pain_debuff",
        "modifier_dragon_knight_corrosive_breath_dot",
        "modifier_dragon_knight_dragon_form",
        "modifier_dragon_knight_frost_breath_slow",
        "modifier_dragonknight_breathefire_reduction",
        "modifier_drow_ranger_frost_arrows_hypothermia",
        "modifier_drow_ranger_frost_arrows_shard_slow",
        "modifier_drow_ranger_frost_arrows_slow",
        "modifier_drow_ranger_glacier_hilltop",
        "modifier_drow_ranger_marksmanship",
        "modifier_drow_ranger_multishot",
        "modifier_drow_ranger_wave_of_silence_buff",
        "modifier_drowranger_wave_of_silence",
        "modifier_earth_spirit_boulder_smash_debuff",
        "modifier_earth_spirit_geomagnetic_grip_debuff",
        "modifier_earth_spirit_magnetize",
        "modifier_earth_spirit_petrify",
        "modifier_earthspirit_petrify",
        "modifier_earth_spirit_stone_caller_innate",
        "modifier_earthshaker_aftershock",
        "modifier_earthshaker_enchant_totem",
        "modifier_earthshaker_fissure_stun",
        "modifier_echo_sabre_debuff",
        "modifier_eimermole_miners_slam_slow",
        "modifier_elder_titan_ancestral_spirit_buff",
        "modifier_elder_titan_echo_stomp_magic_immune",
        "modifier_elder_titan_earth_splitter",
        "modifier_elder_titan_echo_stomp",
        "modifier_elder_titan_natural_order_armor",
        "modifier_elder_titan_natural_order_magic_resistance",
        "modifier_ember_spirit_fire_remnant",
        "modifier_ember_spirit_flame_guard",
        "modifier_ember_spirit_searing_chains",
        "modifier_ember_spirit_sleight_of_fist_caster",
        "modifier_enchantress_enchant",
        "modifier_enchantress_enchant_slow",
        "modifier_enchantress_little_friends",
        "modifier_enchantress_little_friends_aura",
        "modifier_enchantress_natures_attendants",
        "modifier_enchantress_untouchable_slow",
        "modifier_enraged_wildkin_hurricane",
        "modifier_enigma_black_hole_pull",
        "modifier_enigma_event_horizon_aura_effect",
        "modifier_enigma_malefice",
        "modifier_enigma_midnight_pulse_damage",
        "modifier_eul_cyclone",
        "modifier_faceless_void_chronosphere_freeze",
        "modifier_faceless_void_chronosphere_selfbuff",
        "modifier_faceless_void_time_dilation_selfbuff",
        "modifier_faceless_void_time_dilation_slow",
        "modifier_faceless_void_time_walk",
        "modifier_faceless_void_time_walk_shardbuff",
        "modifier_faceless_void_timelock_freeze",
        "modifier_fel_beast_haunt",
        "modifier_flamebreak_damage",
        "modifier_flask_healing",
        "modifier_foragers_health_buff",
        "modifier_forged_spirit_melting_strike_debuff",
        "modifier_fountain_fury_swipes_damage_increase",
        "modifier_frogmen_water_bubble",
        "modifier_furbolg_enrage_attack_speed",
        "modifier_furbolg_enrage_damage",
        "modifier_furion_curse_of_the_forest",
        "modifier_furion_sprout_entangle",
        "modifier_ghost_frost_attack_slow",
        "modifier_ghost_state",
        "modifier_giant_wolf_intimidate",
        "modifier_gnoll_assassin_envenomed_weapon_poison",
        "modifier_grimstroke_dark_artistry_slow",
        "modifier_grimstroke_scepter_buff",
        "modifier_grimstroke_ink_creature_debuff",
        "modifier_grimstroke_ink_trail_debuff",
        "modifier_grimstroke_soul_chain",
        "modifier_grimstroke_spirit_walk_buff",
        "modifier_gungnir_debuff",
        "modifier_gyrocopter_call_down_slow",
        "modifier_gyrocopter_flak_cannon",
        "modifier_gyrocopter_rocket_barrage",
        "modifier_heavens_halberd_debuff",
        "modifier_hexxed",
        "modifier_hoodwink_acorn_shot_slow",
        "modifier_hoodwink_hunters_mark",
        "modifier_hoodwink_bushwhack_trap",
        "modifier_hoodwink_decoy_illusion",
        "modifier_hoodwink_decoy_invisibility",
        "modifier_hoodwink_scurry_active",
        "modifier_hoodwink_sharpshooter_debuff",
        "modifier_hoodwink_sharpshooter_recoil",
        "modifier_hoodwink_sharpshooter_windup",
        "modifier_huskar_berserkers_blood_shard",
        "modifier_huskar_burning_spear_debuff",
        "modifier_huskar_inner_fire_disarm",
        "modifier_huskar_life_break_charge",
        "modifier_huskar_life_break_slow",
        "modifier_huskar_life_break_taunt",
        "modifier_ice_blast",
        "modifier_ice_shaman_incendiary_bomb",
        "modifier_idol_of_screeauk",
        "modifier_invoker_alacrity",
        "modifier_invoker_chaos_meteor_burn",
        "modifier_invoker_cold_snap",
        "modifier_invoker_deafening_blast_disarm",
        "modifier_invoker_ghost_walk_enemy",
        "modifier_invoker_ghost_walk_self",
        "modifier_invoker_ice_wall_slow_debuff",
        "modifier_invoker_tornado",
        "modifier_item_aeon_disk_buff",
        "modifier_item_ancient_janggo_active",
        "modifier_item_ash_legion_shield",
        "modifier_item_balmhook_protection",
        "modifier_item_blade_mail_reflect",
        "modifier_item_blood_grenade_debuff",
        "modifier_item_bloodslinger_debuff",
        "modifier_item_bloodstone_active",
        "modifier_item_boots_of_bearing_active",
        "modifier_item_caduceus_haste",
        "modifier_item_caduceus_slow",
        "modifier_item_consecrated_wraps_auto_barrier",
        "modifier_item_consecrated_wraps_speed_buff",
        "modifier_item_crellas_crozier_active",
        "modifier_item_crellas_crozier_movespeed_buff",
        "modifier_item_crellas_crozier_movespeed_debuff",
        "modifier_item_crimson_guard_extra",
        "modifier_item_crimson_guard_nostack",
        "modifier_item_crippling_crossbow",
        "modifier_devastator_debuff",
        "modifier_item_diffusal_blade_slow",
        "modifier_item_disperser_movespeed_buff",
        "modifier_item_dustofappearance",
        "modifier_item_essence_distiller_damage",
        "modifier_item_essence_distiller_heal",
        "modifier_item_ethereal_blade_slow",
        "modifier_item_glimmer_cape_fade",
        "modifier_item_hurricane_pike_range",
        "modifier_item_hydras_breath_poison",
        "modifier_item_invisibility_edge_windwalk",
        "modifier_item_jidi_pollen_bag",
        "modifier_item_lotus_orb_active",
        "modifier_item_mage_slayer_debuff",
        "modifier_mana_draught_regeneration",
        "modifier_item_mask_of_madness_berserk",
        "modifier_item_mekansm_noheal",
        "modifier_item_mjollnir_static",
        "modifier_item_nullifier_mute",
        "modifier_orb_of_corrosion_debuff",
        "modifier_item_orb_of_venom_slow",
        "modifier_item_overwhelming_blink_debuff",
        "modifier_item_pavise_shield",
        "modifier_item_phase_boots_active",
        "modifier_item_phylactery_slow",
        "modifier_item_pipe_barrier",
        "modifier_item_pipe_debuff",
        "modifier_item_rattlecage_slow",
        "modifier_item_satanic_unholy",
        "modifier_item_seeds_of_serenity_active",
        "modifier_item_shadow_amulet_fade",
        "modifier_item_shivas_guard_blast",
        "modifier_item_silver_edge_windwalk",
        "modifier_item_skadi_slow",
        "modifier_item_solar_crest_armor_addition",
        "modifier_item_soul_ring_buff",
        "modifier_item_sphere_target",
        "modifier_item_spirit_vessel_damage",
        "modifier_item_spirit_vessel_heal",
        "modifier_item_starforge_frostfire_burn",
        "modifier_item_stormcrafter_slow",
        "modifier_item_swift_blink_buff",
        "modifier_item_urn_damage",
        "modifier_item_urn_heal",
        "modifier_item_veil_of_discord_debuff",
        "modifier_item_vile_phial_counter",
        "modifier_item_vile_phial_poison",
        "modifier_item_witch_blade_slow",
        "modifier_jakiro_dual_breath_burn",
        "modifier_jakiro_dual_breath_slow",
        "modifier_jakiro_ice_path_stun",
        "modifier_jakiro_liquid_fire_burn",
        "modifier_jakiro_liquid_ice_debuff",
        "modifier_jakiro_macropyre_burn",
        "modifier_jakiro_macropyre_ice_edge_slow",
        "modifier_juggernaut_blade_fury",
        "modifier_juggernaut_bladeform_linger",
        "modifier_juggernaut_omnislash",
        "modifier_keeper_of_the_light_blinding_light",
        "modifier_keeper_of_the_light_radiant_bind",
        "modifier_keeper_of_the_light_spirit_form",
        "modifier_keeper_of_the_light_will_o_wisp",
        "modifier_keeper_of_the_light_will_o_wisp_aura",
        "modifier_kez_echo_slash_tag_slow",
        "modifier_kez_falcon_rush",
        "modifier_kez_grappling_claw_slow",
        "modifier_kez_katana_bleed",
        "modifier_kez_raptor_dance_immune",
        "modifier_kez_ravens_veil_blind",
        "modifier_kez_ravens_veil_buff",
        "modifier_kez_shodo_sai_mark",
        "modifier_kez_shodo_sai_parry",
        "modifier_kez_switch_weapons_aghs",
        "modifier_kez_switch_weapons_flutter_sai",
        "modifier_kez_talon_toss_silence",
        "modifier_kill",
        "modifier_kunkka_ghost_ship_damage_absorb",
        "modifier_kunkka_ghost_ship_damage_delay",
        "modifier_kunkka_tidal_wave_knockback",
        "modifier_kunkka_tidebringer_slow",
        "modifier_kunkka_torrent",
        "modifier_kunkka_torrent_slow",
        "modifier_kunkka_x_marks_the_spot",
        "modifier_lamp_off",
        "modifier_lamp_on",
        "modifier_largo_amphibian_rhapsody_ambient_buff",
        "modifier_largo_catchy_lick_buff",
        "modifier_largo_croak_of_genius_buff",
        "modifier_largo_croak_of_genius_debuff",
        "modifier_largo_groovin",
        "modifier_largo_song_attack_burst",
        "modifier_largo_song_speed_burst",
        "modifier_largo_song_speed_burst_slowres",
        "modifier_legion_commander_duel",
        "modifier_legion_commander_intimidate_slow",
        "modifier_legion_commander_moment_of_courage_lifesteal",
        "modifier_legion_commander_outfight_them_buff",
        "modifier_legion_commander_overwhelming_odds",
        "modifier_legion_commander_overwhelming_odds_shield",
        "modifier_legion_commander_press_the_attack",
        "modifier_leshrac_diabolic_edict",
        "modifier_leshrac_decrepify_aura",
        "modifier_leshrac_decrepify",
        "modifier_leshrac_lightning_storm_slow",
        "modifier_lich_chainfrost_slow",
        "modifier_lich_frost_shield",
        "modifier_lich_frost_shield_slow",
        "modifier_lich_frostnova_slow",
        "modifier_lich_ice_spire_debuff",
        "modifier_lich_sinister_gaze",
        "modifier_life_stealer_infest_dot",
        "modifier_life_stealer_open_wounds",
        "modifier_life_stealer_rage",
        "modifier_lina_fiery_soul",
        "modifier_lina_flame_cloak",
        "modifier_lina_laguna_blade",
        "modifier_lina_slow_burn",
        "modifier_lina_super_charged",
        "modifier_lion_finger_of_death",
        "modifier_lion_finger_of_death_delay",
        "modifier_lion_finger_punch",
        "modifier_lion_impale",
        "modifier_lion_mana_drain",
        "modifier_lion_mana_drain_immunity",
        "modifier_lion_to_hell_and_back_respawn_buff",
        "modifier_lion_voodoo",
        "modifier_lone_druid_entangle_buff",
        "modifier_lone_druid_savage_roar",
        "modifier_lone_druid_spirit_bear_entangle_effect",
        "modifier_lone_druid_spirit_bear_fetch",
        "modifier_lone_druid_spirit_bear_fetch_self",
        "modifier_lone_druid_true_form",
        "modifier_luna_eclipse",
        "modifier_luna_lunar_blessing_aura",
        "modifier_luna_moon_glaive_shield",
        "modifier_lycan_feral_impulse",
        "modifier_lycan_howl",
        "modifier_lycan_pack_hunter_marked",
        "modifier_lycan_shapeshift",
        "modifier_lycan_shapeshift_speed",
        "modifier_lycan_shapeshift_transform",
        "modifier_lycan_summon_wolves",
        "modifier_lycan_summon_wolves_critical_strike",
        "modifier_lycan_summon_wolves_hightail",
        "modifier_magnataur_empower",
        "modifier_magnataur_horn_toss",
        "modifier_magnataur_reverse_polarity_stats",
        "modifier_magnataur_reverse_polarity_stun",
        "modifier_magnataur_shockwave",
        "modifier_magnataur_shockwave_pull",
        "modifier_magnataur_skewer_impact",
        "modifier_magnataur_skewer_slow",
        "modifier_maledict",
        "modifier_manta_phase",
        "modifier_marci_bodyguard_barrier",
        "modifier_marci_bodyguarded",
        "modifier_marci_companion_run_ally_movespeed",
        "modifier_marci_dispose_debuff",
        "modifier_marci_unleash",
        "modifier_marci_unleash_flurry",
        "modifier_marci_unleash_flurry_cooldown",
        "modifier_marci_unleash_flurry_pulse_debuff",
        "modifier_marci_unleash_pulse_silence",
        "modifier_mars_arena_of_blood_scepter_buff",
        "modifier_mars_gods_rebuke_slow",
        "modifier_mars_spear_stun",
        "modifier_medusa_gorgon_grasp_root",
        "modifier_medusa_stone_gaze",
        "modifier_medusa_stone_gaze_facing",
        "modifier_medusa_stone_gaze_stone",
        "modifier_meepo_divided_we_stand_carried",
        "modifier_meepo_divided_we_stand_carrier",
        "modifier_meepo_earthbind",
        "modifier_meepo_fling_release_slow",
        "modifier_meepo_geostrike_debuff",
        "modifier_meepo_petrify",
        "modifier_metamorphic_mandible_active",
        "modifier_item_meteor_hammer_burn",
        "modifier_miniboss_alleviation_active",
        "modifier_mirana_leap",
        "modifier_mirana_leap_buff",
        "modifier_mirana_moonlight_shadow",
        "modifier_monkey_king_boundless_strike_stun",
        "modifier_monkey_king_fur_army_bonus_damage",
        "modifier_monkey_king_quadruple_tap_bonuses",
        "modifier_monkey_king_quadruple_tap_counter",
        "modifier_monkey_king_spring_slow",
        "modifier_monkey_king_transfiguration_hidden",
        "modifier_monkey_king_unperched_stunned",
        "modifier_morphling_replicate_manager",
        "modifier_morphling_waveform",
        "modifier_mud_golem_rock_destroy",
        "modifier_muerta_dead_shot_fear",
        "modifier_muerta_dead_shot_slow",
        "modifier_muerta_pierce_the_veil_buff",
        "modifier_muerta_spectral_slug_ethereal",
        "modifier_muerta_the_calling_aura_slow",
        "modifier_muerta_the_calling_silence",
        "modifier_muted",
        "modifier_naga_siren_ensnare",
        "modifier_naga_siren_mirror_image",
        "modifier_naga_siren_reel_in",
        "modifier_naga_siren_rip_tide",
        "modifier_naga_siren_song_of_the_siren_aura",
        "modifier_naga_siren_song_of_the_siren_healing",
        "modifier_necrolyte_ghost_shroud_active",
        "modifier_necrolyte_ghost_shroud_aura_effect",
        "modifier_necrolyte_heartstopper_aura_effect",
        "modifier_necrolyte_reapers_scythe",
        "modifier_necrolyte_sadist_counter",
        "modifier_necronomicon_archer_purge",
        "modifier_nevermore_feast_of_souls_linger",
        "modifier_nevermore_frenzy",
        "modifier_nevermore_requiem_fear",
        "modifier_nevermore_requiem_slow",
        "modifier_nevermore_shadowraze_debuff",
        "modifier_night_stalker_crippling_fear_aura",
        "modifier_night_stalker_darkness",
        "modifier_night_stalker_void",
        "modifier_nyx_assassin_impale",
        "modifier_nyx_assassin_spiked_carapace",
        "modifier_nyx_assassin_vendetta",
        "modifier_nyx_assassin_vendetta_break",
        "modifier_nyx_assassin_vendetta_fast",
        "modifier_obsidian_destroyer_astral_imprisonment_prison",
        "modifier_obsidian_destroyer_equilibrium_barrier",
        "modifier_obsidian_destroyer_equilibrium_buff_counter",
        "modifier_obsidian_destroyer_equilibrium_debuff_counter",
        "modifier_odobenus_blight_debuff",
        "modifier_ogre_magi_bloodlust",
        "modifier_ogre_magi_frost_armor",
        "modifier_ogre_magi_frost_armor_slow",
        "modifier_ogre_magi_ignite",
        "modifier_ogre_magi_smash_buff",
        "modifier_ogre_seal_flop_slow",
        "modifier_omniknight_degen_aura_effect",
        "modifier_omniknight_hammer_of_purity_bomb",
        "modifier_omniknight_hammer_of_purity_heal",
        "modifier_omniknight_martyr",
        "modifier_omniknight_purification_recast",
        "modifier_omninight_guardian_angel",
        "modifier_omninight_guardian_angel_self_buff",
        "modifier_oracle_diviners_deck_death",
        "modifier_oracle_diviners_deck_the_fool",
        "modifier_oracle_diviners_deck_the_lovers",
        "modifier_oracle_diviners_deck_the_tower",
        "modifier_oracle_diviners_deck_the_world",
        "modifier_oracle_false_promise_timer",
        "modifier_oracle_fates_edict",
        "modifier_oracle_fortunes_end_purge",
        "modifier_oracle_purifying_flames",
        "modifier_oracle_rain_of_destiny",
        "modifier_orb_of_frost_debuff",
        "modifier_orchid_malevolence_debuff",
        "modifier_pangolier_fortune_favors_the_bold_effect",
        "modifier_pangolier_gyroshell",
        "modifier_pangolier_gyroshell_stunned",
        "modifier_pangolier_luckyshot_disarm",
        "modifier_pangolier_rollup",
        "modifier_pangolier_shield_crash_buff",
        "modifier_pangolier_shield_crash_jump",
        "modifier_pangolier_swashbuckle_slow",
        "modifier_phantom_assassin_blur_active",
        "modifier_phantom_assassin_fan_of_knives",
        "modifier_phantom_assassin_mark_of_death",
        "modifier_phantom_assassin_phantom_strike",
        "modifier_phantom_assassin_stiflingdagger",
        "modifier_phantomlancer_dopplewalk_phase",
        "modifier_phantom_lancer_illusory_armaments",
        "modifier_phantom_lancer_juxtapose_invisibility",
        "modifier_phantom_lancer_phantom_edge_boost",
        "modifier_phantom_lancer_spirit_lance",
        "modifier_phoenix_dying_light_debuff",
        "modifier_phoenix_fire_spirit_burn",
        "modifier_phoenix_fire_spirit_count",
        "modifier_phoenix_icarus_dive",
        "modifier_phoenix_icarus_dive_burn",
        "modifier_phoenix_sun",
        "modifier_phoenix_sun_debuff",
        "modifier_phoenix_sun_ray",
        "modifier_phoenix_supernova_hiding",
        "modifier_polar_furbolg_ursa_warrior_thunder_clap",
        "modifier_primal_beast_colossal",
        "modifier_primal_beast_onslaught_windup",
        "modifier_primal_beast_pulverize",
        "modifier_primal_beast_pulverize_self",
        "modifier_primal_beast_roared_self",
        "modifier_primal_beast_trample",
        "modifier_primal_beast_uproar",
        "modifier_primal_beast_uproar_slow",
        "modifier_puck_coil_break_stun",
        "modifier_puck_coiled",
        "modifier_puck_phase_shift",
        "modifier_pudge_dismember",
        "modifier_pudge_flesh_heap_block",
        "modifier_pudge_meat_hook_followthrough",
        "modifier_pugna_decrepify",
        "modifier_pugna_life_drain",
        "modifier_pugna_life_drain_caster",
        "modifier_pugna_nether_ward_aura",
        "modifier_queenofpain_shadow_strike",
        "modifier_queenofpain_sonic_wave_damage",
        "modifier_queenofpain_sonic_wave_knockback",
        "modifier_radigull_eggstremism_slow",
        "modifier_rattletrap_battery_assault",
        "modifier_rattletrap_cog",
        "modifier_rattletrap_cog_push",
        "modifier_rattletrap_jetpack",
        "modifier_rattletrap_overclocking",
        "modifier_rattletrap_overheated",
        "modifier_rattletrap_rocket_flare_slow",
        "modifier_razor_eye_of_the_storm",
        "modifier_razor_eye_of_the_storm_armor",
        "modifier_razor_plasma_field_slow",
        "modifier_razor_static_link_buff",
        "modifier_razor_static_link_debuff",
        "modifier_razor_storm_surge_slow",
        "modifier_riki_blinkstrike_slow",
        "modifier_riki_smoke_screen",
        "modifier_riki_tricks_of_the_trade_ally",
        "modifier_riki_tricks_of_the_trade_phase",
        "modifier_ringmaster_impalement_bleed",
        "modifier_ringmaster_impalement_slow",
        "modifier_ringmaster_spotlight_debuff",
        "modifier_ringmaster_tame_the_beasts",
        "modifier_ringmaster_tame_the_beasts_fear",
        "modifier_ringmaster_the_box_buff",
        "modifier_ringmaster_unicycle_movement",
        "modifier_ringmaster_wheel_debuff",
        "modifier_ringmaster_wheel_mesmerize_facing",
        "modifier_ringmaster_wheel_mesmerize_pull",
        "modifier_rod_of_atos_debuff",
        "modifier_rooted",
        "modifier_roshan_revengeroar_aura",
        "modifier_roshan_revengeroar_disarm",
        "modifier_roshan_revengeroar_windup",
        "modifier_roshan_slam",
        "modifier_item_royale_with_cheese",
        "modifier_rubick_fade_bolt_debuff",
        "modifier_rubick_telekinesis",
        "modifier_rubick_telekinesis_stun",
        "modifier_rune_arcane",
        "modifier_rune_doubledamage",
        "modifier_rune_haste",
        "modifier_rune_invis",
        "modifier_rune_regen",
        "modifier_rune_shield",
        "modifier_sand_king_caustic_finale_orb",
        "modifier_sand_king_epicenter",
        "modifier_sand_king_epicenter_slow",
        "modifier_sand_king_scorpion_strike_slow",
        "modifier_sandking_impale",
        "modifier_sandking_sand_storm",
        "modifier_sandking_sand_storm_slow",
        "modifier_satyr_trickster_purge",
        "modifier_shadow_demon_disruption",
        "modifier_shadow_demon_disseminate",
        "modifier_shadow_demon_menace_crushed",
        "modifier_shadow_demon_purge_slow",
        "modifier_shadow_demon_shadow_poison",
        "modifier_shadow_shaman_chicken_speed",
        "modifier_shadow_shaman_fowl_play_damage_reduction",
        "modifier_shadow_shaman_fowl_play_invuln",
        "modifier_shadow_shaman_shackles",
        "modifier_shadow_shaman_voodoo",
        "modifier_sheepstick_debuff",
        "modifier_shredder_chakram_debuff",
        "modifier_shredder_flamethrower",
        "modifier_shredder_flamethrower_damage",
        "modifier_shredder_reactive_armor_bomb",
        "modifier_shredder_reactive_armor",
        "modifier_shredder_whirling_death_debuff",
        "modifier_shukuchi_geminate_attack_mark",
        "modifier_shukuchi_slow",
        "modifier_silence",
        "modifier_silencer_curse_of_the_silent",
        "modifier_silencer_glaives_of_wisdom_buff_counter",
        "modifier_silencer_glaives_of_wisdom_debuff_counter",
        "modifier_silencer_global_silence",
        "modifier_silencer_last_word",
        "modifier_silencer_last_word_disarm",
        "modifier_skeleton_king_curse",
        "modifier_skeleton_king_hellfire_blast",
        "modifier_skeleton_king_hellfire_blast_skeleton_buff",
        "modifier_skeleton_king_reincarnate_slow",
        "modifier_skeleton_king_reincarnation_scepter_active",
        "modifier_skypiercer_debuff",
        "modifier_skywrath_mage_ancient_seal",
        "modifier_skywrath_mage_concussive_shot_slow",
        "modifier_skywrath_mage_shard_bonus_counter",
        "modifier_skywrath_mage_shield_barrier",
        "modifier_slardar_amplify_damage",
        "modifier_slardar_seaborn_sentinel_river",
        "modifier_slardar_sprint",
        "modifier_slark_essence_shift",
        "modifier_slark_pounce_leash",
        "modifier_slark_saltwater_shiv_buff",
        "modifier_slark_saltwater_shiv_effect",
        "modifier_slark_shadow_dance",
        "modifier_slithereen_crush",
        "modifier_smoke_of_deceit",
        "modifier_snapfire_gobble_up_belly_has_unit",
        "modifier_snapfire_gobble_up_creep",
        "modifier_snapfire_lil_shredder_buff",
        "modifier_snapfire_lil_shredder_debuff",
        "modifier_snapfire_magma_burn_slow",
        "modifier_snapfire_mortimer_kisses",
        "modifier_snapfire_scatterblast_slow",
        "modifier_sniper_assassinate",
        "modifier_sniper_concussive_grenade_slow",
        "modifier_sniper_headshot_slow",
        "modifier_sniper_shrapnel_slow",
        "modifier_sniper_take_aim_bonus",
        "modifier_spawnlord_master_freeze_root",
        "modifier_spawnlord_master_stomp",
        "modifier_special_mars_spear_burning_trail_burn",
        "modifier_spectre_dispersion_boost",
        "modifier_spectre_haunt",
        "modifier_spectre_haunt_fear",
        "modifier_spectre_reality",
        "modifier_spectre_shadow_step_illusion",
        "modifier_spectre_spectral_dagger",
        "modifier_spectre_spectral_dagger_haste",
        "modifier_spectre_spectral_dagger_in_path",
        "modifier_spectre_spectral_dagger_path_phased",
        "modifier_spirit_breaker_bull_rush",
        "modifier_spirit_breaker_bulldoze",
        "modifier_spirit_breaker_bulldoze_barrier",
        "modifier_spirit_breaker_planar_pocket",
        "modifier_spirit_breaker_planar_pocket_aura",
        "modifier_spiritbreaker_greater_bash_knockback",
        "modifier_storm_spirit_electric_rave",
        "modifier_storm_spirit_electric_vortex_pull",
        "modifier_storm_spirit_overload_debuff",
        "modifier_stunned",
        "modifier_sven_gods_strength",
        "modifier_sven_warcry",
        "modifier_sven_warcry_barrier",
        "modifier_tango_heal",
        "modifier_techies_land_mine_burn",
        "modifier_techies_reactive_tazer",
        "modifier_techies_reactive_tazer_disarmed",
        "modifier_techies_sticky_bomb_slow",
        "modifier_techies_sticky_bomb_slow_secondary",
        "modifier_techies_suicide_leap",
        "modifier_temp_attack_speed_boosted",
        "modifier_templar_assassin_meld_armor",
        "modifier_templar_assassin_refraction_absorb",
        "modifier_templar_assassin_refraction_damage",
        "modifier_templar_assassin_trap_slow",
        "modifier_terrorblade_demon_zeal",
        "modifier_terrorblade_fear",
        "modifier_terrorblade_metamorphosis",
        "modifier_terrorblade_reflection_slow",
        "modifier_tidehunter_anchor_smash",
        "modifier_tidehunter_dead_in_the_water",
        "modifier_tidehunter_gush",
        "modifier_tidehunter_kraken_shell_boost",
        "modifier_tidehunter_ravage",
        "modifier_tinker_laser_blind",
        "modifier_tinker_repair_bots",
        "modifier_tinker_shrink_ray",
        "modifier_tinker_warp_grenade",
        "modifier_tiny_avalanche_stun",
        "modifier_tiny_grow_land_slow",
        "modifier_tiny_toss",
        "modifier_treant_leech_seed_slow",
        "modifier_treant_living_armor",
        "modifier_treant_natures_grasp_damage",
        "modifier_treant_natures_guise_damage_cooldown",
        "modifier_treant_overgrowth",
        "modifier_treant_super_bloom",
        "modifier_troll_warlord_battle_trance",
        "modifier_troll_warlord_battle_trance_ally",
        "modifier_troll_warlord_berserkers_rage_ensnare",
        "modifier_troll_warlord_berserkers_rage_maim",
        "modifier_troll_warlord_whirling_axes_blind",
        "modifier_troll_warlord_whirling_axes_slow",
        "modifier_tusk_drinking_buddies_buff",
        "modifier_tusk_snowball_movement",
        "modifier_tusk_tag_team_slow",
        "modifier_tusk_walrus_kick_air_time",
        "modifier_tusk_walrus_kick_slow",
        "modifier_tusk_walrus_punch_air_time",
        "modifier_underlord_portal_barrier",
        "modifier_underlord_portal_buff",
        "modifier_undying_bite",
        "modifier_undying_ceaseless_dirge_buff",
        "modifier_undying_decay_buff_counter",
        "modifier_undying_decay_debuff_counter",
        "modifier_undying_flesh_golem",
        "modifier_undying_flesh_golem_slow",
        "modifier_undying_tombstone_zombie_deathstrike_slow_counter",
        "modifier_ursa_earthshock",
        "modifier_ursa_earthshock_move",
        "modifier_ursa_enrage",
        "modifier_ursa_fury_swipes_damage_increase",
        "modifier_ursa_overpower",
        "modifier_vengefulspirit_command_aura_effect",
        "modifier_vengefulspirit_nether_swap_damage_reduction",
        "modifier_vengefulspirit_wave_of_terror",
        "modifier_vengefulspirit_wave_of_terror_buff",
        "modifier_venomancer_noxious_plague_contagious",
        "modifier_venomancer_noxious_plague_primary",
        "modifier_venomancer_poison_sting",
        "modifier_venomancer_poison_sting_ward",
        "modifier_venomancer_snakebite",
        "modifier_venomancer_venomous_gale",
        "modifier_viper_corrosive_skin_slow",
        "modifier_viper_nethertoxin",
        "modifier_viper_poison_attack_slow",
        "modifier_viper_viper_strike_slow",
        "modifier_visage_armor_reduction",
        "modifier_visage_grave_chill_buff",
        "modifier_visage_grave_chill_debuff",
        "modifier_visage_silent_as_the_grave",
        "modifier_visage_silent_as_the_grave_bonus",
        "modifier_visage_stone_form_self_cast",
        "modifier_visage_summon_familiars_stone_form_buff",
        "modifier_void_spirit_aether_remnant_pull",
        "modifier_void_spirit_astral_step_debuff",
        "modifier_void_spirit_dissimilate_phase",
        "modifier_void_spirit_resonant_pulse_physical_buff",
        "modifier_voodoo_restoration_heal",
        "modifier_warlock_fatal_bonds",
        "modifier_warlock_golem_permanent_immolation",
        "modifier_warlock_imp_speed",
        "modifier_warlock_shadow_word",
        "modifier_warlock_upheaval",
        "modifier_warlock_upheaval_ally",
        "modifier_warpine_raider_seed_shot_slow",
        "modifier_weaver_shukuchi",
        "modifier_weaver_threads_of_fate_established",
        "modifier_wind_waker",
        "modifier_windrunner_focusfire",
        "modifier_windrunner_powershot_slow",
        "modifier_windrunner_shackle_shot",
        "modifier_windrunner_tailwind_counter",
        "modifier_windrunner_windrun",
        "modifier_winter_wyvern_arctic_burn_slow",
        "modifier_winter_wyvern_cold_embrace",
        "modifier_winter_wyvern_cold_embrace_damage_buff",
        "modifier_winter_wyvern_splinter_blast_slow",
        "modifier_winter_wyvern_winters_curse",
        "modifier_winter_wyvern_winters_curse_aura",
        "modifier_wisp_overcharge",
        "modifier_wisp_relocate_return",
        "modifier_wisp_spirits",
        "modifier_wisp_spirits_slow",
        "modifier_wisp_tether_slow",
        "modifier_witch_doctor_voodoo_switcheroo",
        "modifier_zuus_heavenly_jump",
        "modifier_zuus_static_field_slow",
    }
)

CTORS = (
    "buff",
    "fleeting",
    "debuff",
    "dispellable_debuff",
    "strong_debuff",
    "shared_control",
    "gathered",
    "hidden",
    "orb_effect",
)


def find_matching(text: str, start: int, open_ch: str, close_ch: str) -> int:
    depth = 0
    in_str = False
    i = start
    n = len(text)
    while i < n:
        ch = text[i]
        if in_str:
            if ch == "\\" and i + 1 < n:
                i += 2
                continue
            if ch == '"':
                in_str = False
        else:
            if ch == '"':
                in_str = True
            elif ch == "/" and i + 1 < n and text[i + 1] == "/":
                nl = text.find("\n", i)
                i = n if nl == -1 else nl + 1
                continue
            elif ch == open_ch:
                depth += 1
            elif ch == close_ch:
                depth -= 1
                if depth == 0:
                    return i
        i += 1
    raise ValueError(f"Unmatched {open_ch} at {start}")


def split_top_level(text: str, sep: str = ",") -> list[str]:
    parts: list[str] = []
    depth_p = depth_b = depth_k = 0
    in_str = False
    start = 0
    i = 0
    n = len(text)
    while i < n:
        ch = text[i]
        if in_str:
            if ch == "\\" and i + 1 < n:
                i += 2
                continue
            if ch == '"':
                in_str = False
        else:
            if ch == '"':
                in_str = True
            elif ch == "/" and i + 1 < n and text[i + 1] == "/":
                nl = text.find("\n", i)
                i = n if nl == -1 else nl + 1
                continue
            elif ch == "(":
                depth_p += 1
            elif ch == ")":
                depth_p -= 1
            elif ch == "{":
                depth_b += 1
            elif ch == "}":
                depth_b -= 1
            elif ch == "[":
                depth_k += 1
            elif ch == "]":
                depth_k -= 1
            elif ch == sep and depth_p == 0 and depth_b == 0 and depth_k == 0:
                parts.append(text[start:i])
                start = i + 1
        i += 1
    tail = text[start:]
    if tail.strip():
        parts.append(tail)
    return parts


def parse_method_chain(text: str, pos: int) -> tuple[list[tuple[str, str]], int]:
    methods: list[tuple[str, str]] = []
    cur = pos
    n = len(text)
    while True:
        j = cur
        while j < n and text[j] in " \t\r\n":
            j += 1
        if j < n and text[j] == ".":
            m = re.match(r"\.\s*([A-Za-z_][A-Za-z0-9_]*)\s*\(", text[j:])
            if not m:
                break
            name = m.group(1)
            open_paren = j + m.end() - 1
            close_paren = find_matching(text, open_paren, "(", ")")
            arg_str = text[open_paren + 1 : close_paren].strip()
            methods.append((name, arg_str))
            cur = close_paren + 1
        else:
            break
    return methods, cur


def strip_crate_prefix(expr: str) -> str:
    return re.sub(r"\bcrate::", "", expr.strip())


def normalize_expr(expr: str) -> str:
    """Normalize `crate::` prefix and whitespace for semantic comparison."""
    s = strip_crate_prefix(expr)
    s = re.sub(r"\s+", " ", s).strip()
    s = re.sub(r"\s*,\s*", ", ", s)
    s = re.sub(r"\(\s+", "(", s)
    s = re.sub(r"\s+\)", ")", s)
    s = re.sub(r"\{\s+", "{ ", s)
    s = re.sub(r"\s+\}", " }", s)
    s = re.sub(r",\s*\}", " }", s)
    return s


def expected_stack(ctor: str, key: str) -> str:
    if key in LOCKOUT_FAMILY_KEYS:
        return f"StackPolicy::LockoutFamily({LOCKOUT_FAMILY_KEYS[key]})"
    if ctor == "shared_control":
        return "StackPolicy::PerInflictor"
    if key in MULTIPLE_KEYS:
        return "StackPolicy::Multiple"
    if key in PER_SOURCE_KEYS:
        return "StackPolicy::PerSource"
    return "StackPolicy::Replace"


def infer_count(ctor: str, key: str, stack: str) -> str:
    if ctor == "gathered" or key in STACKS_KEYS:
        return "Count::Stacks { most: u16::MAX }"
    if stack in ("StackPolicy::Multiple", "StackPolicy::PerSource") and key in ROWS_COUNT_KEYS:
        return "Count::Rows"
    return "Count::None"


HIDDEN_CLOCK_KEYS: frozenset[str] = frozenset(
    {
        "modifier_alchemist_goblins_greed",
        "modifier_item_forcestaff_active",
        "modifier_item_harpoon_pull",
        "modifier_item_pogostick_active",
        "modifier_ogre_seal_flop",
        "modifier_pudge_meat_hook",
    }
)


def expected_clock(key: str) -> str:
    if key in AURA_CLOCK_LINGERS:
        return f"Clock::Aura {{ linger: dotaoss_proto::Ticks::new({AURA_CLOCK_LINGERS[key]}) }}"
    if key in HIDDEN_CLOCK_KEYS:
        return "Clock::Hidden"
    if key in TIMED_CLOCK_KEYS:
        return "Clock::Timed"
    if key in ENDLESS_CLOCK_KEYS:
        return "Clock::Endless"
    return "Clock::Unverified"


def format_policy(
    prefix: str,
    stack: str,
    count: str,
    clock: str,
    illusions: str,
    breaks: str,
    resist: str,
    immunity: str,
    beat: str,
) -> str:
    return (
        f"{prefix}EffectPolicy {{\n"
        f"    stack: {prefix}{stack},\n"
        f"    count: {prefix}{count},\n"
        f"    clock: {prefix}{clock},\n"
        f"    illusions: {prefix}{illusions},\n"
        f"    breaks: {prefix}{breaks},\n"
        f"    resist: {prefix}{resist},\n"
        f"    immunity: {prefix}{immunity},\n"
        f"    beat: {prefix}{beat},\n"
        f"}}"
    )


def parse_policy_fields(policy_expr: str) -> dict[str, str]:
    open_b = policy_expr.find("{")
    close_b = find_matching(policy_expr, open_b, "{", "}")
    body = policy_expr[open_b + 1 : close_b]
    fields: dict[str, str] = {}
    for item in split_top_level(body, ","):
        s = item.strip()
        if not s:
            continue
        # Strip leading line comments on a field entry
        lines = [ln for ln in s.splitlines() if not ln.lstrip().startswith("//")]
        s = "\n".join(lines).strip()
        if not s:
            continue
        colon = s.find(":")
        if colon == -1:
            raise ValueError(f"Expected field: value in EffectPolicy: {s!r}")
        fname = s[:colon].strip()
        fval = s[colon + 1 :].strip()
        fields[fname] = fval
    return fields


def rewrite_effect_expr(
    expr: str, is_core_effect_file: bool, errors: list[str], label: str
) -> str:
    stripped = expr.strip()
    prefix = "" if is_core_effect_file else "crate::"
    leading_ws = expr[: len(expr) - len(expr.lstrip())]
    trailing_ws = expr[len(expr.rstrip()) :]

    # Preserve leading comments inside the slice item
    lines = stripped.splitlines(keepends=True)
    comment_prefix = ""
    code_start = 0
    for idx, line in enumerate(lines):
        ls = line.lstrip()
        if ls.startswith("//") or ls == "":
            comment_prefix += line
            code_start = idx + 1
        else:
            break
    code = "".join(lines[code_start:]).strip()
    if not code:
        return expr

    struct_fields: list[tuple[str, str]] = []
    outer_methods: list[tuple[str, str]] = []
    inner_code = code

    struct_prefix = ""
    if code.startswith("EffectDef") or code.startswith("crate::EffectDef"):
        if code.startswith("crate::EffectDef"):
            struct_prefix = "crate::"
        open_brace = code.find("{")
        close_brace = find_matching(code, open_brace, "{", "}")
        body = code[open_brace + 1 : close_brace]
        outer_methods, end_pos = parse_method_chain(code, close_brace + 1)
        if code[end_pos:].strip():
            raise ValueError(f"Unexpected trailing tokens in EffectDef: {code[end_pos:]!r}")

        items = split_top_level(body, ",")
        base_expr = None
        for item in items:
            s = item.strip()
            if not s:
                continue
            if s.startswith(".."):
                base_expr = s[2:].strip()
            else:
                colon = s.find(":")
                if colon == -1:
                    raise ValueError(f"Expected field: value in {s!r}")
                fname = s[:colon].strip()
                fval = s[colon + 1 :].strip()
                struct_fields.append((fname, fval))
        if base_expr is None:
            raise ValueError(f"EffectDef literal without ..base: {code[:120]!r}")
        inner_code = base_expr

    m = re.match(r"((?:crate::effect::)?)([a-z_]+)\s*\(", inner_code)
    if not m or m.group(2) not in CTORS:
        raise ValueError(f"Unrecognized effect constructor in: {inner_code[:120]!r}")
    ctor_prefix = m.group(1)
    ctor = m.group(2)
    open_paren = m.end() - 1
    close_paren = find_matching(inner_code, open_paren, "(", ")")
    ctor_args_raw = inner_code[open_paren + 1 : close_paren]
    inner_methods, end_pos = parse_method_chain(inner_code, close_paren + 1)
    if inner_code[end_pos:].strip():
        raise ValueError(f"Unexpected trailing tokens in ctor: {inner_code[end_pos:]!r}")

    ctor_args = [a.strip() for a in split_top_level(ctor_args_raw, ",") if a.strip()]
    key_arg = ctor_args[1]
    km = re.fullmatch(r'"([^"]+)"', key_arg)
    if not km:
        raise ValueError(f"Expected string literal key in {ctor_args!r}")
    key = km.group(1)

    exp_stack = expected_stack(ctor, key)
    exp_count = infer_count(ctor, key, exp_stack)
    exp_clock = expected_clock(key)

    # Already migrated row: verify every authoritative EffectPolicy field!
    if "EffectPolicy {" in ctor_args[-1]:
        fields = parse_policy_fields(ctor_args[-1])
        required = ("stack", "count", "clock", "illusions", "breaks", "resist", "immunity", "beat")
        missing = [f for f in required if f not in fields]
        if missing:
            errors.append(f"{label}: {key}: EffectPolicy missing fields {missing}")
            return expr

        mismatches: list[str] = []
        if normalize_expr(fields["stack"]) != normalize_expr(exp_stack):
            mismatches.append(f"stack={normalize_expr(fields['stack'])} expected {exp_stack}")
        if normalize_expr(fields["count"]) != normalize_expr(exp_count):
            mismatches.append(f"count={normalize_expr(fields['count'])} expected {exp_count}")
        if normalize_expr(fields["clock"]) != normalize_expr(exp_clock):
            mismatches.append(f"clock={normalize_expr(fields['clock'])} expected {exp_clock}")

        if not mismatches:
            return expr

        errors.append(f"{label}: {key}: " + "; ".join(mismatches))
        policy_str = format_policy(
            prefix=prefix,
            stack=exp_stack,
            count=exp_count,
            clock=exp_clock,
            illusions=strip_crate_prefix(fields["illusions"]),
            breaks=strip_crate_prefix(fields["breaks"]),
            resist=strip_crate_prefix(fields["resist"]),
            immunity=strip_crate_prefix(fields["immunity"]),
            beat=strip_crate_prefix(fields["beat"]),
        )
        new_args = ", ".join(ctor_args[:-1] + [policy_str])
        base_call = f"{ctor_prefix}{ctor}({new_args})"
        if struct_fields:
            fields_txt = ",\n".join(f"    {k}: {v}" for k, v in struct_fields)
            rebuilt = f"{struct_prefix}EffectDef {{\n{fields_txt},\n    ..{base_call}\n}}"
        else:
            rebuilt = base_call
        for mname, marg in inner_methods + outer_methods:
            rebuilt += f".{mname}({marg})"
        return f"{leading_ws}{comment_prefix}{rebuilt}{trailing_ws}"

    # Legacy pre-policy row: migrate cleanly to explicit EffectPolicy.
    errors.append(f"{label}: {key}: missing explicit EffectPolicy")
    illusions = "Inherit::No"
    breaks = "BreakPolicy::GateTrigger"
    resist = "Resist::Scaled"
    immunity = "ImmunityPolicy::AsInflictor"
    beat = "TickSchedule::AfterInterval"

    kept_struct_fields: list[tuple[str, str]] = []
    for fname, fval in struct_fields:
        if fname == "per_source":
            continue
        elif fname == "inherited_by_illusions":
            illusions = "Inherit::Yes" if fval == "true" else "Inherit::No"
        elif fname == "stack":
            continue
        elif fname == "resist":
            resist = strip_crate_prefix(fval)
        elif fname == "break_policy":
            breaks = strip_crate_prefix(fval)
        elif fname == "immunity":
            immunity = strip_crate_prefix(fval)
        elif fname == "tick_schedule":
            beat = strip_crate_prefix(fval)
        else:
            kept_struct_fields.append((fname, fval))

    kept_methods: list[tuple[str, str]] = []
    for mname, marg in inner_methods + outer_methods:
        if mname == "with_stack_policy":
            continue
        elif mname == "with_immunity":
            immunity = strip_crate_prefix(marg)
        elif mname == "with_tick_schedule":
            beat = strip_crate_prefix(marg)
        elif mname == "with_break_policy":
            breaks = strip_crate_prefix(marg)
        elif mname == "with_fixed_duration":
            resist = "Resist::Fixed"
        else:
            kept_methods.append((mname, marg))

    policy_str = format_policy(
        prefix=prefix,
        stack=exp_stack,
        count=exp_count,
        clock=exp_clock,
        illusions=illusions,
        breaks=breaks,
        resist=resist,
        immunity=immunity,
        beat=beat,
    )

    new_args = ", ".join(ctor_args + [policy_str])
    base_call = f"{ctor_prefix}{ctor}({new_args})"

    if kept_struct_fields:
        fields_txt = ",\n".join(f"    {k}: {v}" for k, v in kept_struct_fields)
        rebuilt = f"{struct_prefix}EffectDef {{\n{fields_txt},\n    ..{base_call}\n}}"
    else:
        rebuilt = base_call

    for mname, marg in kept_methods:
        rebuilt += f".{mname}({marg})"

    return f"{leading_ws}{comment_prefix}{rebuilt}{trailing_ws}"


def rewrite_slice_in_file(
    text: str, marker_re: str, is_core_effect_file: bool, label: str
) -> tuple[str, list[str]]:
    m = re.search(marker_re, text)
    if not m:
        raise ValueError(f"Could not find slice matching {marker_re}")
    open_bracket = m.end() - 1
    close_bracket = find_matching(text, open_bracket, "[", "]")
    inner = text[open_bracket + 1 : close_bracket]
    items = split_top_level(inner, ",")
    rebuilt_items: list[str] = []
    errors: list[str] = []
    for item in items:
        if not item.strip():
            continue
        non_comment = [
            ln for ln in item.splitlines() if ln.strip() and not ln.lstrip().startswith("//")
        ]
        if not non_comment:
            rebuilt_items.append(item)
            continue
        rebuilt_items.append(rewrite_effect_expr(item, is_core_effect_file, errors, label))
    new_inner = ",".join(rebuilt_items)
    if rebuilt_items and not new_inner.rstrip().endswith(","):
        new_inner += ",\n"
    return text[: open_bracket + 1] + new_inner + text[close_bracket:], errors


def process_text(text: str, is_core_effect_file: bool, label: str = "<input>") -> tuple[bool, str, list[str]]:
    if is_core_effect_file:
        updated, errors = rewrite_slice_in_file(
            text, r"const COMMON_EFFECT_ROWS:\s*&\[EffectDef\]\s*=\s*&\[", True, label
        )
    else:
        if re.search(r"const EFFECTS:\s*&\[EffectDef\]\s*=\s*&\[", text):
            updated, errors = rewrite_slice_in_file(
                text, r"const EFFECTS:\s*&\[EffectDef\]\s*=\s*&\[", False, label
            )
        elif re.search(r"effects:\s*&\[", text):
            updated, errors = rewrite_slice_in_file(text, r"effects:\s*&\[", False, label)
        else:
            raise ValueError(f"No effects array found in {label}")
    return bool(errors), updated, errors


def process_file(path: Path) -> tuple[bool, str, list[str]]:
    original = path.read_text(encoding="utf-8")
    label = str(path.relative_to(ROOT)) if path.is_relative_to(ROOT) else str(path)
    return process_text(original, path.name == "effect.rs", label)


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--check", action="store_true", help="Exit non-zero if any EffectPolicy disagrees with tables"
    )
    args = parser.parse_args(argv)

    targets = [CORE_SRC / "effect.rs"] + sorted(CORE_SRC.glob("heroes/*/definition.rs"))
    changed = 0
    all_errors: list[str] = []
    for path in targets:
        did_change, updated, errors = process_file(path)
        all_errors.extend(errors)
        if did_change:
            changed += 1
            if not args.check:
                path.write_text(updated, encoding="utf-8")
    if args.check:
        if all_errors:
            for err in all_errors[:30]:
                print(f"effect_policies: {err}", file=sys.stderr)
            if len(all_errors) > 30:
                print(f"effect_policies: ... and {len(all_errors) - 30} more mismatches", file=sys.stderr)
            print(f"effect_policies: {changed} files out of date ({len(all_errors)} rows)", file=sys.stderr)
            return 1
        print(f"effect_policies: OK ({len(targets)} files checked)")
        return 0
    print(f"effect_policies: updated {changed}/{len(targets)} files ({len(all_errors)} rows)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
