//! Where `GetAbilityInSlot` seats a hero's abilities and talents, as Dota 7.42a does: in the order of the hero's own script,
//! whatever its shape.
use super::dota_conformance::{assert_body_completes_as, slot_table_body};
use bota_core::ABILITIES;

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

/// Lua asserting that the slots of `hero` hold what its script lists, in order: `GetAbilityInSlot` answers an ability or talent
/// the registry knows under its key, nil for a script slot Dota keeps empty (`generic_hidden`) or an ability bota carries no
/// row for, the Attribute Bonus right after the script's last slot, and every talent as one with a maximum level of four.
fn script_order_body(data: &bota_core::HeroData) -> String {
    let seated = |key: &&str| {
        data.talents.contains(key) || ABILITIES.iter().any(|ability| ability.key == *key)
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
         assert(bonus ~= nil and bonus:GetName() == 'special_bonus_attributes', '{hero} has no Attribute Bonus after its script')
         assert(bot:GetAbilityInSlot({len} + 1) == nil, '{hero} holds an ability its script never names')",
        hero = data.key,
        last = data.script_slots.len() - 1,
        len = data.script_slots.len(),
    )
}

#[test]
fn every_heros_slots_follow_the_order_of_its_script() {
    for hero in bota_core::HEROES.iter() {
        let data = bota_core::hero_data(hero.id).expect("hero data");
        assert_body_completes_as(hero.key, &script_order_body(data));
    }
}
