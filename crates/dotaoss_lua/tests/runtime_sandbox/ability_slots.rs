//! Where `GetAbilityInSlot` seats a hero's abilities and talents, as Dota 7.42a does: in the order of the hero's own script,
//! whatever its shape.
use super::dota_conformance::{assert_body_completes_as, slot_table_body};
use dotaoss_core::ABILITIES;

#[test]
fn windrangers_ability_slots_follow_dotas_layout() {
    // Dota 7.42a (round-5 run probe8, Windranger): Gale Force at 3, Focus Fire's Cancel at 4 and the innate Tailwind
    // at 6 (all hidden), Focus Fire at 5, the talents from 7, the Attribute Bonus at 15.
    assert_body_completes_as(
        "npc_dota_hero_windrunner",
        &slot_table_body(
            "0 windrunner_shackleshot false 4
             1 windrunner_powershot false 4
             2 windrunner_windrun false 4
             3 windrunner_gale_force true 1
             4 windrunner_focusfire_cancel true 1
             5 windrunner_focusfire false 3
             6 windrunner_tailwind true 1
             7 special_bonus_unique_windranger_powershot_slow false 4
             8 special_bonus_unique_windranger_4 false 4
             9 special_bonus_unique_windranger_5 false 4
             10 special_bonus_unique_windranger_3 false 4
             11 special_bonus_unique_windranger_6 false 4
             12 special_bonus_unique_windranger_8 false 4
             13 special_bonus_unique_windranger_7 false 4
             14 special_bonus_unique_windranger_2 false 4
             15 special_bonus_attributes true 7",
        ),
    );
}

#[test]
fn wraith_kings_ability_slots_follow_dotas_layout() {
    // Dota 7.42a (round-5 run probe8, Wraith King): Vampiric Spirit is the innate at 3 and answers IsHidden() false;
    // the script's empty slot 4 answers nil and Reincarnation sits at 5; the talents run 6-13, the Attribute Bonus is
    // 14.
    assert_body_completes_as(
        "npc_dota_hero_skeleton_king",
        &slot_table_body(
            "0 skeleton_king_hellfire_blast false 4
             1 skeleton_king_bone_guard false 4
             2 skeleton_king_mortal_strike false 4
             3 skeleton_king_vampiric_spirit false 1
             5 skeleton_king_reincarnation false 3
             6 special_bonus_unique_wraith_king_2 false 4
             7 special_bonus_unique_wraith_king_facet_1 false 4
             8 special_bonus_unique_wraith_king_11 false 4
             9 special_bonus_hp_300 false 4
             10 special_bonus_attack_speed_40 false 4
             11 special_bonus_unique_wraith_king_facet_3 false 4
             12 special_bonus_unique_wraith_king_10 false 4
             13 special_bonus_unique_wraith_king_4 false 4
             14 special_bonus_attributes true 7",
        ),
    );
}

#[test]
fn svens_ability_slots_skip_dotas_empty_slots() {
    // Dota 7.42a (round-5 run probe8, Sven): the script's two empty slots 3 and 4 answer nil, God's Strength sits at 5
    // and the hidden innate Wrath of God at 6, the talents run 7-14 and the Attribute Bonus is 15.
    assert_body_completes_as(
        "npc_dota_hero_sven",
        &slot_table_body(
            "0 sven_storm_bolt false 4
             1 sven_great_cleave false 4
             2 sven_warcry false 4
             5 sven_gods_strength false 3
             6 sven_wrath_of_god true 1
             7 special_bonus_unique_sven_5 false 4
             8 special_bonus_unique_sven_gods_strength_slow_resist false 4
             9 special_bonus_unique_sven_3 false 4
             10 special_bonus_unique_sven_8 false 4
             11 special_bonus_unique_sven_stormhammer_cooldown false 4
             12 special_bonus_unique_sven_7 false 4
             13 special_bonus_unique_sven_2 false 4
             14 special_bonus_unique_sven_4 false 4
             15 special_bonus_attributes true 7",
        ),
    );
}

#[test]
fn skywrath_mages_ability_slots_skip_dotas_empty_slot() {
    // Dota 7.42a (round-5 run probe8, Skywrath Mage): the script's empty slot 3 answers nil, the hidden innate Shield
    // of the Scion sits at 4 and Mystic Flare at 5; the talents run 6-13, the Attribute Bonus is 14.
    assert_body_completes_as(
        "npc_dota_hero_skywrath_mage",
        &slot_table_body(
            "0 skywrath_mage_arcane_bolt false 4
             1 skywrath_mage_concussive_shot false 4
             2 skywrath_mage_ancient_seal false 4
             4 skywrath_mage_shield_of_the_scion true 1
             5 skywrath_mage_mystic_flare false 3
             6 special_bonus_unique_skywrath_scion_shield_barrier false 4
             7 special_bonus_unique_skywrath_6 false 4
             8 special_bonus_unique_skywrath false 4
             9 special_bonus_unique_skywrath_concussive_shot_slow false 4
             10 special_bonus_unique_skywrath_4 false 4
             11 special_bonus_unique_skywrath_3 false 4
             12 special_bonus_unique_skywrath_2 false 4
             13 special_bonus_unique_skywrath_5 false 4
             14 special_bonus_attributes true 7",
        ),
    );
}

#[test]
fn sand_kings_ability_slots_follow_dotas_layout() {
    // Dota 7.42a (round-5 run probe8, Sand King): the hidden innate Caustic Finale sits at 3, the script's empty slot
    // 4 answers nil and Epicenter sits at 5; the talents run 6-13, the Attribute Bonus is 14.
    assert_body_completes_as(
        "npc_dota_hero_sand_king",
        &slot_table_body(
            "0 sandking_burrowstrike false 4
             1 sandking_sand_storm false 4
             2 sandking_scorpion_strike false 4
             3 sandking_caustic_finale true 1
             5 sandking_epicenter false 3
             6 special_bonus_unique_sand_king_3 false 4
             7 special_bonus_unique_sand_king_caustic_finale_radius false 4
             8 special_bonus_unique_sand_king_2 false 4
             9 special_bonus_unique_sand_king_8 false 4
             10 special_bonus_unique_sand_king_7 false 4
             11 special_bonus_unique_sand_king false 4
             12 special_bonus_unique_sand_king_scorpion_strike_damage false 4
             13 special_bonus_unique_sand_king_4 false 4
             14 special_bonus_attributes true 7",
        ),
    );
}

#[test]
fn linas_ability_slots_follow_dotas_layout() {
    // Dota 7.42a (round-5 run probe8, Lina): the Scepter's Flame Cloak at 3 and the innate Slow Burn at 4 are hidden;
    // the talents run 6-13 and the Attribute Bonus is 14.
    assert_body_completes_as(
        "npc_dota_hero_lina",
        &slot_table_body(
            "0 lina_dragon_slave false 4
             1 lina_light_strike_array false 4
             2 lina_fiery_soul false 4
             3 lina_flame_cloak true 1
             4 lina_slow_burn true 1
             5 lina_laguna_blade false 3
             6 special_bonus_unique_lina_4 false 4
             7 special_bonus_unique_lina_1 false 4
             8 special_bonus_attack_damage_30 false 4
             9 special_bonus_unique_lina_3 false 4
             10 special_bonus_unique_lina_6 false 4
             11 special_bonus_unique_lina_2 false 4
             12 special_bonus_unique_lina_7 false 4
             13 special_bonus_unique_lina_crit_debuff false 4
             14 special_bonus_attributes true 7",
        ),
    );
}

#[test]
fn vengeful_spirits_ability_slots_follow_dotas_layout() {
    // Dota 7.42a (round-5 run probe8, Vengeful Spirit): Retribution is the innate at 3 and answers IsHidden() false;
    // the script's empty slot 4 answers nil and Nether Swap sits at 5; the talents run 6-13, the Attribute Bonus is
    // 14.
    assert_body_completes_as(
        "npc_dota_hero_vengefulspirit",
        &slot_table_body(
            "0 vengefulspirit_magic_missile false 4
             1 vengefulspirit_wave_of_terror false 4
             2 vengefulspirit_command_aura false 4
             3 vengefulspirit_retribution false 1
             5 vengefulspirit_nether_swap false 3
             6 special_bonus_unique_vengeful_spirit_swap_damage false 4
             7 special_bonus_unique_vengeful_spirit_missile_castrange false 4
             8 special_bonus_unique_vengeful_spirit_4 false 4
             9 special_bonus_unique_vengeful_spirit_1 false 4
             10 special_bonus_unique_vengeful_spirit_wave_of_terror_steal false 4
             11 special_bonus_unique_vengeful_spirit_5 false 4
             12 special_bonus_unique_vengeful_spirit_2 false 4
             13 special_bonus_unique_vengeful_spirit_9 false 4
             14 special_bonus_attributes true 7",
        ),
    );
}

#[test]
fn rubicks_slots_seat_dotas_empty_and_hidden_placeholders() {
    // Dota 7.42a (round-5 run probe14, Rubick): the script's empty1 and empty2 (3, 4) and hidden1 to hidden5 (7, 8,
    // 19-21) answer as abilities no point learns: empty ones visible, hidden ones hidden, all of maximum level 0; the
    // Attribute Bonus follows the last script key (22).
    assert_body_completes_as(
        "npc_dota_hero_rubick",
        &slot_table_body(
            "0 rubick_telekinesis false 4
             1 rubick_fade_bolt false 4
             2 rubick_arcane_supremacy false 4
             3 rubick_empty1 false 0
             4 rubick_empty2 false 0
             5 rubick_spell_steal false 3
             6 rubick_telekinesis_land true 1
             7 rubick_hidden1 true 0
             8 rubick_hidden2 true 0
             9 rubick_curiosity true 1
             10 rubick_telekinesis_land_self true 1
             11 special_bonus_unique_rubick_4 false 4
             12 special_bonus_hp_200 false 4
             13 special_bonus_unique_rubick_6 false 4
             14 special_bonus_unique_rubick_3 false 4
             15 special_bonus_unique_rubick_fade_bolt_spell_reduction false 4
             16 special_bonus_unique_rubick_8 false 4
             17 special_bonus_unique_rubick_curiosity_factor false 4
             18 special_bonus_unique_rubick_5 false 4
             19 rubick_hidden3 true 0
             20 rubick_hidden4 true 0
             21 rubick_hidden5 true 0
             22 special_bonus_attributes true 7",
        ),
    );
}

#[test]
fn ringmasters_slots_follow_dotas_layout() {
    // Dota 7.42a (round-5 run probe14, Ringmaster): the five abilities the script lists after the talents (15-19)
    // follow them and the Attribute Bonus comes after those (20); Tame the Beasts' Crack answers the MaxLevel 4 its
    // script gives it.
    assert_body_completes_as(
        "npc_dota_hero_ringmaster",
        &slot_table_body(
            "0 ringmaster_tame_the_beasts false 4
             1 ringmaster_the_box false 4
             2 ringmaster_impalement false 4
             3 ringmaster_empty_souvenir false 1
             4 ringmaster_spotlight true 1
             5 ringmaster_wheel false 3
             6 ringmaster_tame_the_beasts_crack true 4
             7 special_bonus_unique_ringmaster_dagger_charge false 4
             8 special_bonus_unique_ringmaster_whip_radius false 4
             9 special_bonus_unique_ringmaster_dagger_penetrates false 4
             10 special_bonus_unique_ringmaster_whip_debuff_immunity false 4
             11 special_bonus_unique_ringmaster_dagger_bleed_and_slow_duration false 4
             12 special_bonus_unique_ringmaster_whip_damage false 4
             13 special_bonus_unique_ringmaster_wheel_radius false 4
             14 special_bonus_unique_ringmaster_the_box_strong_dispel_and_flying false 4
             15 ringmaster_dark_carnival_souvenirs true 1
             16 ringmaster_funhouse_mirror true 1
             17 ringmaster_strongman_tonic true 1
             18 ringmaster_whoopee_cushion true 1
             19 ringmaster_summon_unicycle true 1
             20 special_bonus_attributes true 7",
        ),
    );
}

#[test]
fn kezs_slots_follow_dotas_layout() {
    // Dota 7.42a (round-5 run probe14, Kez): the script's empty slot 4 answers nil and the hidden Sai abilities answer
    // the MaxLevel their script gives (4, Raven's Veil 3).
    assert_body_completes_as(
        "npc_dota_hero_kez",
        &slot_table_body(
            "0 kez_echo_slash false 4
             1 kez_grappling_claw false 4
             2 kez_kazurai_katana false 4
             3 kez_switch_weapons false 1
             5 kez_raptor_dance false 3
             6 kez_falcon_rush true 4
             7 kez_talon_toss true 4
             8 kez_shodo_sai true 4
             9 kez_ravens_veil true 3
             10 kez_shodo_sai_parry_cancel true 1
             11 special_bonus_unique_kez_switch_weapons_swap_bonus false 4
             12 special_bonus_unique_kez_raptor_dance_radius false 4
             13 special_bonus_unique_kez_falcon_rush_duration false 4
             14 special_bonus_unique_kez_raptor_dance_strikes false 4
             15 special_bonus_unique_kez_kazura_katana_bleed_damage false 4
             16 special_bonus_unique_kez_falcon_rush_attack_speed false 4
             17 special_bonus_unique_kez_mark_damage false 4
             18 special_bonus_unique_kez_echo_slash_strike_count false 4
             19 special_bonus_attributes true 7",
        ),
    );
}

#[test]
fn doom_bringers_slots_seat_dotas_empty_placeholders() {
    // Dota 7.42a (round-5 run probe14, Doom): the script's empty1 and empty2 (3, 4) answer as visible abilities of
    // maximum level 0.
    assert_body_completes_as(
        "npc_dota_hero_doom_bringer",
        &slot_table_body(
            "0 doom_bringer_devour false 4
             1 doom_bringer_scorched_earth false 4
             2 doom_bringer_infernal_blade false 4
             3 doom_bringer_empty1 false 0
             4 doom_bringer_empty2 false 0
             5 doom_bringer_doom false 3
             6 doom_bringer_lvl_pain true 1
             7 special_bonus_magic_resistance_10 false 4
             8 special_bonus_unique_doom_4 false 4
             9 special_bonus_unique_doom_6 false 4
             10 special_bonus_unique_doom_1 false 4
             11 special_bonus_unique_doom_9 false 4
             12 special_bonus_attack_damage_66 false 4
             13 special_bonus_unique_doom_10 false 4
             14 special_bonus_unique_doom_11 false 4
             15 special_bonus_attributes true 7",
        ),
    );
}

#[test]
fn invokers_slots_seat_dotas_empty_placeholders_and_no_attribute_bonus() {
    // Dota 7.42a (round-5 run probe14, Invoker): the script's empty1 and empty2 (3, 4) answer as visible abilities of
    // maximum level 0, and the script's 24 keys leave no slot for an Attribute Bonus: GetAbilityInSlot answers nil
    // after the last talent.
    assert_body_completes_as(
        "npc_dota_hero_invoker",
        &slot_table_body(
            "0 invoker_quas false 8
             1 invoker_wex false 8
             2 invoker_exort false 8
             3 invoker_empty1 false 0
             4 invoker_empty2 false 0
             5 invoker_invoke false 1
             6 invoker_cold_snap true 1
             7 invoker_ghost_walk true 1
             8 invoker_tornado true 1
             9 invoker_emp true 1
             10 invoker_alacrity true 1
             11 invoker_chaos_meteor true 1
             12 invoker_sun_strike true 1
             13 invoker_forge_spirit true 1
             14 invoker_ice_wall true 1
             15 invoker_deafening_blast true 1
             16 special_bonus_unique_invoker_ice_wall_dps false 4
             17 special_bonus_unique_invoker_3 false 4
             18 special_bonus_unique_invoker_5 false 4
             19 special_bonus_unique_invoker_9 false 4
             20 special_bonus_unique_invoker_13 false 4
             21 special_bonus_unique_invoker_forged_spirit_armor_reduction false 4
             22 special_bonus_unique_invoker_2 false 4
             23 special_bonus_unique_invoker_additional_chaos_meteors false 4",
        ),
    );
}

#[test]
fn troll_warlords_melee_whirling_axes_answer_visible_at_the_opening() {
    // Dota 7.42a (round-5 run probe14, Troll Warlord): the melee Whirling Axes, which DotaOSS keeps out of its book while
    // the hero throws, answer visible with the MaxLevel 4 their script gives.
    assert_body_completes_as(
        "npc_dota_hero_troll_warlord",
        &slot_table_body(
            "0 troll_warlord_switch_stance false 1
             1 troll_warlord_whirling_axes_ranged false 4
             2 troll_warlord_whirling_axes_melee false 4
             3 troll_warlord_fervor false 4
             4 troll_warlord_berserkers_rage false 4
             5 troll_warlord_battle_trance false 3
             6 special_bonus_unique_troll_warlord_whirling_axes_debuff_duration false 4
             7 special_bonus_unique_troll_warlord_2 false 4
             8 special_bonus_unique_troll_warlord_5 false 4
             9 special_bonus_unique_troll_warlord false 4
             10 special_bonus_unique_troll_warlord_battle_trance_movespeed false 4
             11 special_bonus_unique_troll_warlord_3 false 4
             12 special_bonus_unique_troll_warlord_6 false 4
             13 special_bonus_unique_troll_warlord_4 false 4
             14 special_bonus_attributes true 7",
        ),
    );
}

#[test]
fn oracles_diviners_deck_answers_hidden_without_the_scepter() {
    // Dota 7.42a (round-5 run probe14, Oracle): Diviner's Deck, the innate at 4, answers hidden.
    assert_body_completes_as(
        "npc_dota_hero_oracle",
        &slot_table_body(
            "0 oracle_fortunes_end false 4
             1 oracle_fates_edict false 4
             2 oracle_purifying_flames false 4
             3 oracle_rain_of_destiny true 1
             4 oracle_diviners_deck true 1
             5 oracle_false_promise false 3
             6 oracle_prognosticate false 1
             7 special_bonus_unique_oracle_2 false 4
             8 special_bonus_unique_oracle_9 false 4
             9 special_bonus_unique_oracle_3 false 4
             10 special_bonus_unique_oracle_8 false 4
             11 special_bonus_unique_oracle_6 false 4
             12 special_bonus_unique_oracle_5 false 4
             13 special_bonus_unique_oracle_7 false 4
             14 special_bonus_unique_oracle false 4
             15 special_bonus_attributes true 7",
        ),
    );
}

#[test]
fn morphlings_attribute_shift_strength_answers_visible() {
    // Dota 7.42a (round-5 run probe14, Morphling): Attribute Shift (Strength Gain) answers visible, as the Agility one
    // does, and Morph Replicate answers its MaxLevel 3.
    assert_body_completes_as(
        "npc_dota_hero_morphling",
        &slot_table_body(
            "0 morphling_waveform false 4
             1 morphling_adaptive_strike_agi false 4
             3 morphling_morph_agi false 4
             4 morphling_morph_str false 4
             5 morphling_replicate false 3
             6 morphling_morph_replicate true 3
             8 morphling_ebb_and_flow true 1
             9 special_bonus_magic_resistance_15 false 4
             10 special_bonus_unique_morphling_8 false 4
             11 special_bonus_unique_morphling_1 false 4
             12 special_bonus_attack_range_75 false 4
             13 special_bonus_unique_morphling_7 false 4
             14 special_bonus_agility_15 false 4
             15 special_bonus_unique_morphling_waveform_cooldown false 4
             16 special_bonus_strength_35 false 4
             17 special_bonus_attributes true 7",
        ),
    );
}

#[test]
fn visages_stone_form_answers_hidden_and_the_cloak_has_no_variant_slot() {
    // Dota 7.42a (round-5 run probe14, Visage): Stone Form (6) answers hidden although its script lacks the flag, with
    // the MaxLevel 3 its script gives, and no slot follows the Attribute Bonus.
    assert_body_completes_as(
        "npc_dota_hero_visage",
        &slot_table_body(
            "0 visage_grave_chill false 4
             1 visage_soul_assumption false 4
             2 visage_gravekeepers_cloak false 4
             3 visage_stone_form_self_cast false 3
             4 visage_silent_as_the_grave false 1
             5 visage_summon_familiars false 3
             6 visage_summon_familiars_stone_form true 3
             7 special_bonus_unique_visage_soul_assumption_cooldown false 4
             8 special_bonus_unique_visage_7 false 4
             9 special_bonus_unique_visage_grave_chill_duration false 4
             10 special_bonus_unique_visage_3 false 4
             11 special_bonus_unique_visage_4 false 4
             12 special_bonus_unique_visage_1 false 4
             13 special_bonus_unique_visage_cloak_recovery_time false 4
             14 special_bonus_unique_visage_6 false 4
             15 special_bonus_attributes true 7",
        ),
    );
}

#[test]
fn chaos_knights_slots_follow_dotas_layout() {
    // Dota 7.42a (round-5 run probe14, Chaos Knight): the Flank's end (6) holds its slot with the MaxLevel 1 its script gives
    // and answers hidden at the opening, as its script flags it.
    assert_body_completes_as(
        "npc_dota_hero_chaos_knight",
        &slot_table_body(
            "0 chaos_knight_chaos_bolt false 4
             1 chaos_knight_reality_rift false 4
             2 chaos_knight_chaos_strike false 4
             3 chaos_knight_armageddon false 1
             5 chaos_knight_phantasm false 3
             6 chaos_knight_armageddons_flank_end true 1
             7 special_bonus_unique_chaos_knight_6 false 4
             8 special_bonus_unique_chaos_knight_2 false 4
             9 special_bonus_unique_chaos_knight_8 false 4
             10 special_bonus_strength_10 false 4
             11 special_bonus_unique_chaos_knight_3 false 4
             12 special_bonus_unique_chaos_knight false 4
             13 special_bonus_unique_chaos_knight_5 false 4
             14 special_bonus_unique_chaos_knight_7 false 4
             15 special_bonus_attributes true 7",
        ),
    );
}

#[test]
fn crystal_maidens_slots_follow_dotas_layout() {
    // Dota 7.42a: Crystal Clone (Shard grant, 3), Glacial Guard (innate, 4) and Freezing Field Stop (6) are hidden at opening.
    assert_body_completes_as(
        "npc_dota_hero_crystal_maiden",
        &slot_table_body(
            "0 crystal_maiden_crystal_nova false 4
             1 crystal_maiden_frostbite false 4
             2 crystal_maiden_brilliance_aura false 4
             3 crystal_maiden_crystal_clone true 1
             4 crystal_maiden_glacial_guard true 1
             5 crystal_maiden_freezing_field false 3
             6 crystal_maiden_freezing_field_stop true 3
             7 special_bonus_hp_200 false 4
             8 special_bonus_intelligence_12 false 4
             9 special_bonus_unique_crystal_maiden_frostbite_castrange false 4
             10 special_bonus_unique_crystal_maiden_5 false 4
             11 special_bonus_unique_crystal_maiden_glacial_guard_mana_multiplier false 4
             12 special_bonus_unique_crystal_maiden_3 false 4
             13 special_bonus_unique_crystal_maiden_1 false 4
             14 special_bonus_unique_crystal_maiden_2 false 4
             15 special_bonus_attributes true 7",
        ),
    );
}

/// Lua asserting that the slots of `hero` hold what its script lists, in order: `GetAbilityInSlot` answers an ability, placeholder or
/// talent under the key the script lists, nil for a slot Dota keeps empty (`generic_hidden`), the Attribute Bonus right after the
/// script's last slot when the script leaves room for one, and every talent as one with a maximum level of four.
fn script_order_body(data: &dotaoss_core::HeroData) -> String {
    let seated = |key: &&str| {
        data.talents.contains(key)
            || ABILITIES.iter().any(|ability| ability.key == *key)
            || dotaoss_core::ability_data(key).is_some()
    };
    let rows: String = data
        .script_slots
        .iter()
        .enumerate()
        .filter(|(_, key)| seated(key))
        .map(|(slot, key)| format!("[{slot}] = '{key}', "))
        .collect();
    let talents: String = data
        .talents
        .iter()
        .map(|key| format!("['{key}'] = true, "))
        .collect();
    let bonus = if data.script_slots.len() < 24 {
        "assert(bonus ~= nil and bonus:GetName() == 'special_bonus_attributes', 'no Attribute Bonus after the script')
         assert(bot:GetAbilityByName('special_bonus_attributes') ~= nil, 'no Attribute Bonus by name')"
    } else {
        "assert(bonus == nil, 'an Attribute Bonus where the script lists every slot')
         assert(bot:GetAbilityByName('special_bonus_attributes') == nil, 'an Attribute Bonus by name')"
    };
    format!(
        "local expected, talents = {{{rows}}}, {{{talents}}}
         for slot = 0, {last} do
            local ability = bot:GetAbilityInSlot(slot)
            local name = ability and ability:GetName() or 'nil'
            assert(name == (expected[slot] or 'nil'), '{hero} slot ' .. slot .. ' holds ' .. name .. ', its script lists ' .. tostring(expected[slot]))
            if talents[name] then
                assert(ability:IsTalent() and not ability:IsHidden() and ability:GetMaxLevel() == 4, '{hero} slot ' .. slot .. ' is no talent of four levels')
            end
         end
         local bonus = bot:GetAbilityInSlot({len})
         {bonus}
         assert(bot:GetAbilityInSlot({len} + 1) == nil, '{hero} holds an ability its script never names')",
        hero = data.key,
        last = data.script_slots.len() - 1,
        len = data.script_slots.len(),
    )
}

#[test]
fn every_heros_slots_follow_the_order_of_its_script() {
    for hero in dotaoss_core::HEROES.iter() {
        let data = dotaoss_core::hero_data(hero.id).expect("hero data");
        assert_body_completes_as(hero.key, &script_order_body(data));
    }
}

#[test]
fn a_placeholder_key_resolves_by_name_to_an_ability_no_point_learns() {
    // Dota 7.42a (round-5 run probe14): GetAbilityByName found every one of these, empty ones visible and hidden ones
    // hidden, all of maximum level 0 and level 0.
    for (hero, key, hidden) in [
        ("npc_dota_hero_rubick", "rubick_empty1", false),
        ("npc_dota_hero_rubick", "rubick_empty2", false),
        ("npc_dota_hero_rubick", "rubick_hidden1", true),
        ("npc_dota_hero_rubick", "rubick_hidden2", true),
        ("npc_dota_hero_rubick", "rubick_hidden3", true),
        ("npc_dota_hero_rubick", "rubick_hidden4", true),
        ("npc_dota_hero_rubick", "rubick_hidden5", true),
        ("npc_dota_hero_doom_bringer", "doom_bringer_empty1", false),
        ("npc_dota_hero_doom_bringer", "doom_bringer_empty2", false),
        ("npc_dota_hero_invoker", "invoker_empty1", false),
        ("npc_dota_hero_invoker", "invoker_empty2", false),
    ] {
        assert_body_completes_as(
            hero,
            &format!(
                "local ability = bot:GetAbilityByName('{key}')
                 assert(ability ~= nil, '{key} is not found')
                 assert(ability:GetName() == '{key}')
                 assert(ability:IsHidden() == {hidden}, '{key} IsHidden ' .. tostring(ability:IsHidden()))
                 assert(ability:GetMaxLevel() == 0, '{key} GetMaxLevel ' .. ability:GetMaxLevel())
                 assert(ability:GetLevel() == 0 and not ability:IsTalent() and not ability:CanAbilityBeUpgraded())"
            ),
        );
    }
}

#[test]
fn lua_is_hidden_follows_wire_visibility_across_grants_stances_and_active_swaps() {
    use crate::support;
    use dotaoss_client_sdk::IssuedOrder;
    use dotaoss_proto::{AbilitySlot, Cheat, HeroId, ItemSlot, Order, SlotId, Target, Team};

    // 1. Shard acquire / drop: Sniper's Concussive Grenade flips hidden -> visible -> hidden.
    {
        let (mut local, mut sessions) = support::local_with_modifiers(
            &[(Team::Radiant, HeroId::SNIPER), (Team::Dire, HeroId::AXE)],
            Vec::new(),
        );
        support::set_gold(&mut local, &mut sessions, 0, 10_000);
        let shard = dotaoss_core::item_by_key("item_aghanims_shard").unwrap();
        let start = crate::support::issue(&mut sessions[0], IssuedOrder::cheat(Cheat::StartGame));
        let time = crate::support::issue(
            &mut sessions[0],
            IssuedOrder::cheat(Cheat::SetGameTime {
                seconds: dotaoss_proto::CheatGameTime::of::<1000>(),
            }),
        );
        support::step_accepted(&mut local, &mut sessions, &[&[start, time], &[]]);
        support::advance_sessions(&mut local, &mut sessions, 2);

        let check_hidden = |sessions: &[dotaoss_bot_sdk::BotSession], expect_hidden: bool| {
            let mut lua = super::dota_conformance::workshop_team(
                Team::Radiant,
                SlotId::of::<0>(),
                HeroId::SNIPER,
                &format!(
                    "function Think() \
                        local a = GetBot():GetAbilityByName('sniper_concussive_grenade') \
                        assert(a ~= nil and a:IsHidden() == {expect_hidden}, 'concussive hidden=' .. tostring(a and a:IsHidden())) \
                     end"
                ),
            );
            support::assert_ran_clean(&lua.think(&sessions[0]).expect("think"));
        };
        check_hidden(&sessions, true);
        let buy = crate::support::issue(
            &mut sessions[0],
            IssuedOrder::hero(Order::Buy { item: shard }),
        );
        support::step_accepted(&mut local, &mut sessions, &[&[buy], &[]]);
        support::advance_sessions(&mut local, &mut sessions, 2);
        check_hidden(&sessions, false);
    }

    // 2. Scepter acquire / drop: Lina's Flame Cloak flips hidden -> visible -> hidden.
    {
        let (mut local, mut sessions) = support::local_with_modifiers(
            &[(Team::Radiant, HeroId::LINA), (Team::Dire, HeroId::AXE)],
            Vec::new(),
        );
        support::set_gold(&mut local, &mut sessions, 0, 10_000);
        support::advance_sessions(&mut local, &mut sessions, 2);

        let check_hidden = |sessions: &[dotaoss_bot_sdk::BotSession], expect_hidden: bool| {
            let mut lua = super::dota_conformance::workshop_team(
                Team::Radiant,
                SlotId::of::<0>(),
                HeroId::LINA,
                &format!(
                    "function Think() \
                        local a = GetBot():GetAbilityByName('lina_flame_cloak') \
                        assert(a ~= nil and a:IsHidden() == {expect_hidden}, 'flame_cloak hidden=' .. tostring(a and a:IsHidden())) \
                     end"
                ),
            );
            support::assert_ran_clean(&lua.think(&sessions[0]).expect("think"));
        };
        check_hidden(&sessions, true);
        let buy = crate::support::issue(
            &mut sessions[0],
            IssuedOrder::cheat(Cheat::Item {
                item: dotaoss_core::SCEPTER_ITEM,
            }),
        );
        support::step_accepted(&mut local, &mut sessions, &[&[buy], &[]]);
        support::advance_sessions(&mut local, &mut sessions, 2);
        check_hidden(&sessions, false);

        let sell = crate::support::issue(
            &mut sessions[0],
            IssuedOrder::hero(Order::Sell {
                slot: ItemSlot::of::<0>(),
            }),
        );
        support::step_accepted(&mut local, &mut sessions, &[&[sell], &[]]);
        support::advance_sessions(&mut local, &mut sessions, 2);
        check_hidden(&sessions, true);
    }

    // 3. Alchemist Unstable Concoction: wire AbilityView.visible flips during brew.
    {
        let (mut local, mut sessions) = support::local_with_modifiers(
            &[
                (Team::Radiant, HeroId::ALCHEMIST),
                (Team::Dire, HeroId::AXE),
            ],
            Vec::new(),
        );
        let learn = crate::support::issue(
            &mut sessions[0],
            IssuedOrder::hero(Order::Learn {
                slot: AbilitySlot::of::<1>(),
            }),
        );
        support::step_accepted(&mut local, &mut sessions, &[&[learn], &[]]);
        support::advance_sessions(&mut local, &mut sessions, 2);

        let check = |sessions: &[dotaoss_bot_sdk::BotSession],
                     brew_hidden: bool,
                     throw_hidden: bool| {
            let mut lua = super::dota_conformance::workshop_team(
                Team::Radiant,
                SlotId::of::<0>(),
                HeroId::ALCHEMIST,
                &format!(
                    "function Think() \
                        local brew = GetBot():GetAbilityByName('alchemist_unstable_concoction') \
                        local throw = GetBot():GetAbilityByName('alchemist_unstable_concoction_throw') \
                        assert(brew:IsHidden() == {brew_hidden}, 'brew hidden=' .. tostring(brew:IsHidden())) \
                        assert(throw:IsHidden() == {throw_hidden}, 'throw hidden=' .. tostring(throw:IsHidden())) \
                     end"
                ),
            );
            support::assert_ran_clean(&lua.think(&sessions[0]).expect("think"));
        };
        check(&sessions, false, true);

        let cast = crate::support::issue(
            &mut sessions[0],
            IssuedOrder::hero(Order::Cast {
                slot: AbilitySlot::of::<1>(),
                target: Target::None,
            }),
        );
        support::step_accepted(&mut local, &mut sessions, &[&[cast], &[]]);
        support::advance_sessions(&mut local, &mut sessions, 4);
        check(&sessions, true, false);
    }

    // 4. Kez stance switch: Sai abilities flip hidden -> visible and Katana abilities flip visible -> hidden.
    {
        let (mut local, mut sessions) = support::local_with_modifiers(
            &[(Team::Radiant, HeroId::KEZ), (Team::Dire, HeroId::AXE)],
            Vec::new(),
        );
        support::advance_sessions(&mut local, &mut sessions, 2);

        let check = |sessions: &[dotaoss_bot_sdk::BotSession],
                     katana_hidden: bool,
                     sai_hidden: bool| {
            let mut lua = super::dota_conformance::workshop_team(
                Team::Radiant,
                SlotId::of::<0>(),
                HeroId::KEZ,
                &format!(
                    "function Think() \
                        local k = GetBot():GetAbilityByName('kez_echo_slash') \
                        local s = GetBot():GetAbilityByName('kez_falcon_rush') \
                        assert(k:IsHidden() == {katana_hidden}, 'katana hidden=' .. tostring(k:IsHidden())) \
                        assert(s:IsHidden() == {sai_hidden}, 'sai hidden=' .. tostring(s:IsHidden())) \
                     end"
                ),
            );
            support::assert_ran_clean(&lua.think(&sessions[0]).expect("think"));
        };
        check(&sessions, false, true);

        let switch_slot = sessions[0]
            .current()
            .unwrap()
            .units
            .iter()
            .find(|u| u.hero == Some(HeroId::KEZ))
            .unwrap()
            .abilities
            .iter()
            .position(|a| a.id == dotaoss_proto::AbilityId::SWITCH_DISCIPLINE)
            .expect("switch discipline") as u8;
        let cast = crate::support::issue(
            &mut sessions[0],
            IssuedOrder::hero(Order::Cast {
                slot: AbilitySlot::new(switch_slot).expect("slot"),
                target: Target::None,
            }),
        );
        support::step_accepted(&mut local, &mut sessions, &[&[cast], &[]]);
        support::advance_sessions(&mut local, &mut sessions, 3);
        check(&sessions, true, false);
    }

    // 5. Crystal Maiden Freezing Field channel with Aghanim's Scepter: stop flips hidden -> visible -> hidden.
    {
        let (mut local, mut sessions) = support::local_with_modifiers(
            &[
                (Team::Radiant, HeroId::CRYSTAL_MAIDEN),
                (Team::Dire, HeroId::AXE),
            ],
            Vec::new(),
        );
        let lvl = crate::support::issue(
            &mut sessions[0],
            IssuedOrder::cheat(Cheat::Levels { count: 10 }),
        );
        let max = crate::support::issue(&mut sessions[0], IssuedOrder::cheat(Cheat::MaxAbilities));
        let scepter = crate::support::issue(
            &mut sessions[0],
            IssuedOrder::cheat(Cheat::Item {
                item: dotaoss_core::SCEPTER_ITEM,
            }),
        );
        support::step_accepted(&mut local, &mut sessions, &[&[lvl, max, scepter], &[]]);
        support::advance_sessions(&mut local, &mut sessions, 2);

        let check = |sessions: &[dotaoss_bot_sdk::BotSession],
                     field_hidden: bool,
                     stop_hidden: bool| {
            let mut lua = super::dota_conformance::workshop_team(
                Team::Radiant,
                SlotId::of::<0>(),
                HeroId::CRYSTAL_MAIDEN,
                &format!(
                    "function Think() \
                        local f = GetBot():GetAbilityByName('crystal_maiden_freezing_field') \
                        local s = GetBot():GetAbilityByName('crystal_maiden_freezing_field_stop') \
                        assert(f:IsHidden() == {field_hidden}, 'field hidden=' .. tostring(f:IsHidden())) \
                        assert(s:IsHidden() == {stop_hidden}, 'stop hidden=' .. tostring(s:IsHidden())) \
                     end"
                ),
            );
            support::assert_ran_clean(&lua.think(&sessions[0]).expect("think"));
        };
        check(&sessions, false, true);

        let ff_slot = sessions[0]
            .current()
            .unwrap()
            .units
            .iter()
            .find(|u| u.hero == Some(HeroId::CRYSTAL_MAIDEN))
            .unwrap()
            .abilities
            .iter()
            .position(|a| a.id == dotaoss_proto::AbilityId::FREEZING_FIELD)
            .expect("ff slot") as u8;
        let cast = crate::support::issue(
            &mut sessions[0],
            IssuedOrder::hero(Order::Cast {
                slot: AbilitySlot::new(ff_slot).expect("slot"),
                target: Target::None,
            }),
        );
        support::step_accepted(&mut local, &mut sessions, &[&[cast], &[]]);
        support::advance_sessions(&mut local, &mut sessions, 5);
        check(&sessions, true, false);
        // Freezing Field Stop starts on its 1.0s (30-tick) Dota 7.42a initial cooldown.
        support::advance_sessions(&mut local, &mut sessions, 30);

        let stop_slot = sessions[0]
            .current()
            .unwrap()
            .units
            .iter()
            .find(|u| u.hero == Some(HeroId::CRYSTAL_MAIDEN))
            .unwrap()
            .abilities
            .iter()
            .position(|a| a.id == dotaoss_proto::AbilityId::FREEZING_FIELD_STOP)
            .expect("stop slot") as u8;
        let cancel = crate::support::issue(
            &mut sessions[0],
            IssuedOrder::hero(Order::Cast {
                slot: AbilitySlot::new(stop_slot).expect("slot"),
                target: Target::None,
            }),
        );
        support::step_accepted(&mut local, &mut sessions, &[&[cancel], &[]]);
        support::advance_sessions(&mut local, &mut sessions, 2);
        check(&sessions, false, true);
    }
}

#[test]
fn probe14_starting_levels_and_can_ability_be_upgraded_match_all_twenty_six_heroes() {
    // Dota 7.42a (round-5 run probe14, all 26 probed heroes at level 1 with 1 ability point):
    // every slot's GetLevel() (1 for innates, Invoker spells, souvenirs, Oracle Diviner's Deck; 0 otherwise)
    // and CanAbilityBeUpgraded() (boolean, exact match across all 416 probed rows).
    let cases: &[(&str, &[u8], &[u8])] = &[
        ("npc_dota_hero_axe", &[6], &[0, 1, 2]),
        ("npc_dota_hero_chaos_knight", &[3, 6], &[0, 1, 2]),
        ("npc_dota_hero_dazzle", &[4], &[0, 1, 2, 6]),
        ("npc_dota_hero_doom_bringer", &[6], &[0, 1, 2]),
        (
            "npc_dota_hero_invoker",
            &[5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
            &[0, 1, 2],
        ),
        ("npc_dota_hero_juggernaut", &[4], &[0, 1, 2]),
        ("npc_dota_hero_kez", &[3], &[0, 1, 2, 6, 7, 8]),
        ("npc_dota_hero_lich", &[4], &[0, 1, 2, 3]),
        ("npc_dota_hero_lina", &[4], &[0, 1, 2, 3]),
        ("npc_dota_hero_morphling", &[8], &[0, 1, 3, 4]),
        ("npc_dota_hero_oracle", &[4, 6], &[0, 1, 2, 3]),
        ("npc_dota_hero_phantom_assassin", &[2], &[0, 1, 3, 4]),
        ("npc_dota_hero_razor", &[3], &[0, 1, 2]),
        (
            "npc_dota_hero_ringmaster",
            &[3, 15, 16, 17, 18, 19],
            &[0, 1, 2, 4],
        ),
        ("npc_dota_hero_rubick", &[9], &[0, 1, 2, 6, 10]),
        ("npc_dota_hero_sand_king", &[3], &[0, 1, 2]),
        ("npc_dota_hero_skeleton_king", &[3], &[0, 1, 2]),
        ("npc_dota_hero_skywrath_mage", &[4], &[0, 1, 2]),
        ("npc_dota_hero_sniper", &[4], &[0, 1, 2, 3]),
        ("npc_dota_hero_sven", &[6], &[0, 1, 2]),
        ("npc_dota_hero_troll_warlord", &[0], &[1, 2, 3, 4]),
        ("npc_dota_hero_vengefulspirit", &[3], &[0, 1, 2]),
        ("npc_dota_hero_visage", &[4], &[0, 1, 2]),
        ("npc_dota_hero_windrunner", &[6], &[0, 1, 2, 3, 4]),
        ("npc_dota_hero_witch_doctor", &[4], &[0, 1, 2, 3]),
        ("npc_dota_hero_zuus", &[6], &[0, 1, 2, 3, 4]),
    ];
    for &(hero, level_one, upgradable) in cases {
        let lvl1: String = level_one
            .iter()
            .map(|s| format!("[{s}] = true, "))
            .collect();
        let can: String = upgradable
            .iter()
            .map(|s| format!("[{s}] = true, "))
            .collect();
        assert_body_completes_as(
            hero,
            &format!(
                "local lvl1, can = {{{lvl1}}}, {{{can}}}
                 for slot = 0, 40 do
                    local a = bot:GetAbilityInSlot(slot)
                    if a ~= nil then
                        local want_lvl = lvl1[slot] and 1 or 0
                        local want_can = can[slot] == true
                        assert(a:GetLevel() == want_lvl, '{hero} slot ' .. slot .. ' ' .. a:GetName() .. ' level=' .. a:GetLevel() .. ' want=' .. want_lvl)
                        assert(type(a:CanAbilityBeUpgraded()) == 'boolean', 'CanAbilityBeUpgraded must return boolean')
                        assert(a:CanAbilityBeUpgraded() == want_can, '{hero} slot ' .. slot .. ' ' .. a:GetName() .. ' can=' .. tostring(a:CanAbilityBeUpgraded()) .. ' want=' .. tostring(want_can))
                    end
                 end"
            ),
        );
    }
}

/// The Radiant Chen with the Zealot he starts with and a Centaur Khan he has persuaded.
fn chen_and_his_creeps() -> Vec<dotaoss_bot_sdk::BotSession> {
    use crate::support;
    use dotaoss_client_sdk::IssuedOrder;
    use dotaoss_proto::{
        AbilityId, AbilitySlot, Cheat, DemoUnit, HeroId, Order, Target, Team, Vec2,
    };

    let (mut local, mut sessions) = support::local_with_modifiers(
        &[(Team::Radiant, HeroId::CHEN), (Team::Dire, HeroId::AXE)],
        Vec::new(),
    );
    let khan = dotaoss_core::NeutralKind::CentaurKhan.id();
    let staging = [
        Cheat::Levels { count: 9 },
        Cheat::Teleport {
            at: support::OPEN_MID,
        },
        Cheat::SpawnUnit {
            unit: DemoUnit::Neutral { id: khan },
            team: Team::Neutral,
            at: support::OPEN_MID + Vec2::from_ints(300, 0),
        },
    ];
    support::apply_cheats(&mut local, &mut sessions, 0, &staging);
    support::advance_sessions(&mut local, &mut sessions, 5);

    let chen = sessions[0].own_hero().expect("Chen");
    let persuasion = chen
        .abilities
        .iter()
        .position(|held| held.id == AbilityId::HOLY_PERSUASION)
        .and_then(|at| AbilitySlot::new(u8::try_from(at).ok()?))
        .expect("Holy Persuasion");
    let units = &sessions[0].current().expect("a view").units;
    let creep = units.iter().find(|unit| unit.team == Team::Neutral);
    let target = Target::Unit(creep.expect("the Centaur Khan").id);
    let learn = [(); 4].map(|()| IssuedOrder::hero(Order::Learn { slot: persuasion }));
    support::step_issued(&mut local, &mut sessions, 0, &learn);
    let cast = IssuedOrder::hero(Order::Cast {
        slot: persuasion,
        target,
    });
    support::step_issued(&mut local, &mut sessions, 0, &[cast]);
    support::advance_sessions(&mut local, &mut sessions, 30);
    sessions
}

/// Live Dota answers nil for a slot of a creep with nothing in it: Anoint and Martyrdom stand in the
/// fourth slot of a creep whatever it has before them.
#[test]
fn an_empty_slot_of_a_creep_answers_nil() {
    use crate::support;
    use dotaoss_lua::{ModuleBank, SCRIPT_LIMITS};
    use dotaoss_proto::{HeroId, SlotId, Team};

    let sessions = chen_and_his_creeps();
    for workshop in [true, false] {
        let mut modules = ModuleBank::new(SCRIPT_LIMITS);
        if workshop {
            modules.prepare_workshop();
        }
        let source = br#"
            local zealot = "nil nil nil chen_martyrdom nil nil nil nil"
            local khan = "centaur_khan_war_stomp neutral_upgrade nil chen_anoint nil nil nil nil"
            function Think()
                local bars = {}
                for _, creep in pairs(GetUnitList(UNIT_LIST_ALLIED_CREEPS)) do
                    local bar = {}
                    for slot = 0, 7 do
                        local held = creep:GetAbilityInSlot(slot)
                        assert(held == nil or held:IsTrained())
                        bar[slot + 1] = held == nil and "nil" or held:GetName()
                    end
                    bars[#bars + 1] = table.concat(bar, " ")
                end
                table.sort(bars)
                assert(#bars == 2 and bars[1] == khan and bars[2] == zealot, table.concat(bars, "; "))
            end
        "#;
        modules.insert("bot_generic", source).expect("bot_generic");
        let mut lua = support::default_team(Team::Radiant, SlotId::of::<0>(), HeroId::CHEN);
        lua.set_modules(modules).expect("modules");
        lua.load_pack().expect("pack");
        support::assert_ran_clean(&lua.think(&sessions[0]).expect("think"));
    }
}
