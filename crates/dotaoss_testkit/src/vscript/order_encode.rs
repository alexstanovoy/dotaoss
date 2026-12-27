//! Dota 7.42a order encoding helpers and numeric shop item ID registry.
//!
//! Keeps order translation, toggle/alt-cast dispatch, tree targeting, and Valve item ID lookup
//! (`sold_as`) isolated in a single module so future bridge backends can swap in directly.

use core::fmt::Write as _;

use dotaoss_core::{Behavior, ability_def, item_by_key, item_def};

use super::catalog::{dotaoss_to_dota_xy, resolve_ability_key};
use super::ir::{OrderIr, Pos2};

/// Dota 7.42a numeric item ID -> canonical item key (`item_*`), sorted by numeric ID.
pub const VALVE_ITEM_KEYS: &[(u32, &str)] = &[
    (1, "item_blink"),
    (2, "item_blades_of_attack"),
    (3, "item_broadsword"),
    (4, "item_chainmail"),
    (5, "item_claymore"),
    (6, "item_helm_of_iron_will"),
    (7, "item_javelin"),
    (8, "item_mithril_hammer"),
    (9, "item_platemail"),
    (10, "item_quarterstaff"),
    (11, "item_quelling_blade"),
    (12, "item_ring_of_protection"),
    (13, "item_gauntlets"),
    (14, "item_slippers"),
    (15, "item_mantle"),
    (16, "item_branches"),
    (17, "item_belt_of_strength"),
    (18, "item_boots_of_elves"),
    (19, "item_robe"),
    (20, "item_circlet"),
    (21, "item_ogre_axe"),
    (22, "item_blade_of_alacrity"),
    (23, "item_staff_of_wizardry"),
    (24, "item_ultimate_orb"),
    (25, "item_gloves"),
    (26, "item_lifesteal"),
    (27, "item_ring_of_regen"),
    (28, "item_sobi_mask"),
    (29, "item_boots"),
    (30, "item_gem"),
    (31, "item_cloak"),
    (32, "item_talisman_of_evasion"),
    (33, "item_cheese"),
    (34, "item_magic_stick"),
    (35, "item_recipe_magic_wand"),
    (36, "item_magic_wand"),
    (37, "item_ghost"),
    (38, "item_clarity"),
    (39, "item_flask"),
    (40, "item_dust"),
    (41, "item_bottle"),
    (42, "item_ward_observer"),
    (43, "item_ward_sentry"),
    (44, "item_tango"),
    (46, "item_tpscroll"),
    (47, "item_recipe_travel_boots"),
    (48, "item_travel_boots"),
    (50, "item_phase_boots"),
    (51, "item_demon_edge"),
    (52, "item_eagle"),
    (53, "item_reaver"),
    (54, "item_relic"),
    (55, "item_hyperstone"),
    (56, "item_ring_of_health"),
    (57, "item_void_stone"),
    (58, "item_mystic_staff"),
    (59, "item_energy_booster"),
    (60, "item_point_booster"),
    (61, "item_vitality_booster"),
    (63, "item_power_treads"),
    (64, "item_recipe_hand_of_midas"),
    (65, "item_hand_of_midas"),
    (67, "item_oblivion_staff"),
    (69, "item_pers"),
    (72, "item_recipe_bracer"),
    (73, "item_bracer"),
    (74, "item_recipe_wraith_band"),
    (75, "item_wraith_band"),
    (76, "item_recipe_null_talisman"),
    (77, "item_null_talisman"),
    (78, "item_recipe_mekansm"),
    (79, "item_mekansm"),
    (81, "item_vladmir"),
    (85, "item_recipe_buckler"),
    (86, "item_buckler"),
    (87, "item_recipe_ring_of_basilius"),
    (88, "item_ring_of_basilius"),
    (89, "item_recipe_pipe"),
    (90, "item_pipe"),
    (91, "item_recipe_urn_of_shadows"),
    (92, "item_urn_of_shadows"),
    (93, "item_recipe_headdress"),
    (94, "item_headdress"),
    (95, "item_recipe_sheepstick"),
    (96, "item_sheepstick"),
    (97, "item_recipe_orchid"),
    (98, "item_orchid"),
    (99, "item_recipe_cyclone"),
    (100, "item_cyclone"),
    (101, "item_recipe_force_staff"),
    (102, "item_force_staff"),
    (103, "item_recipe_dagon"),
    (104, "item_dagon"),
    (107, "item_recipe_ultimate_scepter"),
    (108, "item_ultimate_scepter"),
    (109, "item_recipe_refresher"),
    (110, "item_refresher"),
    (111, "item_recipe_assault"),
    (112, "item_assault"),
    (113, "item_recipe_heart"),
    (114, "item_heart"),
    (115, "item_recipe_black_king_bar"),
    (116, "item_black_king_bar"),
    (117, "item_aegis"),
    (118, "item_recipe_shivas_guard"),
    (119, "item_shivas_guard"),
    (121, "item_bloodstone"),
    (122, "item_recipe_sphere"),
    (123, "item_sphere"),
    (125, "item_vanguard"),
    (126, "item_recipe_blade_mail"),
    (127, "item_blade_mail"),
    (129, "item_soul_booster"),
    (133, "item_rapier"),
    (134, "item_recipe_monkey_king_bar"),
    (135, "item_monkey_king_bar"),
    (137, "item_radiance"),
    (139, "item_butterfly"),
    (140, "item_recipe_greater_crit"),
    (141, "item_greater_crit"),
    (142, "item_recipe_basher"),
    (143, "item_basher"),
    (144, "item_recipe_bfury"),
    (145, "item_bfury"),
    (146, "item_recipe_manta"),
    (147, "item_manta"),
    (148, "item_recipe_lesser_crit"),
    (149, "item_lesser_crit"),
    (150, "item_recipe_armlet"),
    (151, "item_armlet"),
    (152, "item_invis_sword"),
    (154, "item_sange_and_yasha"),
    (156, "item_satanic"),
    (157, "item_recipe_mjollnir"),
    (158, "item_mjollnir"),
    (160, "item_skadi"),
    (161, "item_recipe_sange"),
    (162, "item_sange"),
    (163, "item_recipe_helm_of_the_dominator"),
    (164, "item_helm_of_the_dominator"),
    (165, "item_recipe_maelstrom"),
    (166, "item_maelstrom"),
    (168, "item_desolator"),
    (169, "item_recipe_yasha"),
    (170, "item_yasha"),
    (172, "item_mask_of_madness"),
    (173, "item_recipe_diffusal_blade"),
    (174, "item_diffusal_blade"),
    (175, "item_recipe_ethereal_blade"),
    (176, "item_ethereal_blade"),
    (177, "item_recipe_soul_ring"),
    (178, "item_soul_ring"),
    (179, "item_recipe_arcane_boots"),
    (180, "item_arcane_boots"),
    (181, "item_orb_of_venom"),
    (182, "item_stout_shield"),
    (184, "item_recipe_ancient_janggo"),
    (185, "item_ancient_janggo"),
    (188, "item_smoke_of_deceit"),
    (189, "item_recipe_veil_of_discord"),
    (190, "item_veil_of_discord"),
    (201, "item_dagon_2"),
    (202, "item_dagon_3"),
    (203, "item_dagon_4"),
    (204, "item_dagon_5"),
    (205, "item_recipe_rod_of_atos"),
    (206, "item_rod_of_atos"),
    (207, "item_recipe_abyssal_blade"),
    (208, "item_abyssal_blade"),
    (209, "item_recipe_heavens_halberd"),
    (210, "item_heavens_halberd"),
    (214, "item_tranquil_boots"),
    (215, "item_shadow_amulet"),
    (216, "item_enchanted_mango"),
    (218, "item_ward_dispenser"),
    (220, "item_travel_boots_2"),
    (221, "item_recipe_lotus_orb"),
    (222, "item_recipe_meteor_hammer"),
    (223, "item_meteor_hammer"),
    (225, "item_nullifier"),
    (226, "item_lotus_orb"),
    (227, "item_recipe_solar_crest"),
    (228, "item_recipe_octarine_core"),
    (229, "item_solar_crest"),
    (230, "item_recipe_guardian_greaves"),
    (231, "item_guardian_greaves"),
    (232, "item_aether_lens"),
    (233, "item_recipe_aether_lens"),
    (234, "item_recipe_dragon_lance"),
    (235, "item_octarine_core"),
    (236, "item_dragon_lance"),
    (237, "item_faerie_fire"),
    (240, "item_blight_stone"),
    (241, "item_tango_single"),
    (242, "item_crimson_guard"),
    (243, "item_recipe_crimson_guard"),
    (244, "item_wind_lace"),
    (245, "item_recipe_bloodthorn"),
    (247, "item_moon_shard"),
    (248, "item_recipe_silver_edge"),
    (249, "item_silver_edge"),
    (250, "item_bloodthorn"),
    (252, "item_echo_sabre"),
    (253, "item_recipe_glimmer_cape"),
    (254, "item_glimmer_cape"),
    (255, "item_recipe_aeon_disk"),
    (256, "item_aeon_disk"),
    (258, "item_recipe_kaya"),
    (259, "item_kaya"),
    (260, "item_refresher_shard"),
    (261, "item_crown"),
    (262, "item_recipe_hurricane_pike"),
    (263, "item_hurricane_pike"),
    (265, "item_infused_raindrop"),
    (266, "item_recipe_spirit_vessel"),
    (267, "item_spirit_vessel"),
    (268, "item_recipe_holy_locket"),
    (269, "item_holy_locket"),
    (270, "item_recipe_ultimate_scepter_2"),
    (271, "item_ultimate_scepter_2"),
    (273, "item_kaya_and_sange"),
    (277, "item_yasha_and_kaya"),
    (279, "item_ring_of_tarrasque"),
    (309, "item_mind_breaker"),
    (334, "item_imp_claw"),
    (335, "item_flicker"),
    (370, "item_demonicon"),
    (371, "item_fallen_sky"),
    (377, "item_minotaur_horn"),
    (473, "item_voodoo_mask"),
    (485, "item_blitz_knuckles"),
    (533, "item_recipe_witch_blade"),
    (534, "item_witch_blade"),
    (565, "item_chipped_vest"),
    (569, "item_orb_of_corrosion"),
    (577, "item_possessed_mask"),
    (585, "item_stormcrafter"),
    (593, "item_fluffy_hat"),
    (596, "item_falcon_blade"),
    (598, "item_mage_slayer"),
    (599, "item_recipe_falcon_blade"),
    (600, "item_overwhelming_blink"),
    (603, "item_swift_blink"),
    (604, "item_arcane_blink"),
    (606, "item_recipe_arcane_blink"),
    (607, "item_recipe_swift_blink"),
    (608, "item_recipe_overwhelming_blink"),
    (609, "item_aghanims_shard"),
    (610, "item_wind_waker"),
    (612, "item_recipe_wind_waker"),
    (633, "item_recipe_helm_of_the_overlord"),
    (635, "item_helm_of_the_overlord"),
    (675, "item_psychic_headband"),
    (676, "item_ceremonial_robe"),
    (678, "item_giants_ring"),
    (725, "item_aghanims_shard_roshan"),
    (727, "item_ultimate_scepter_roshan"),
    (837, "item_heavy_blade"),
    (840, "item_pogo_stick"),
    (911, "item_revenants_brooch"),
    (931, "item_boots_of_bearing"),
    (939, "item_harpoon"),
    (945, "item_seeds_of_serenity"),
    (950, "item_defiant_shell"),
    (1076, "item_specialists_array"),
    (1096, "item_recipe_disperser"),
    (1097, "item_disperser"),
    (1106, "item_recipe_phylactery"),
    (1107, "item_phylactery"),
    (1122, "item_diadem"),
    (1123, "item_blood_grenade"),
    (1127, "item_recipe_pavise"),
    (1128, "item_pavise"),
    (1154, "item_royale_with_cheese"),
    (1157, "item_safety_bubble"),
    (1168, "item_rattlecage"),
    (1441, "item_grisgris"),
    (1466, "item_gungir"),
    (1565, "item_recipe_gungir"),
    (1575, "item_orb_of_frost"),
    (1577, "item_enhancement_quickened"),
    (1581, "item_enhancement_audacious"),
    (1583, "item_enhancement_mystical"),
    (1584, "item_enhancement_alert"),
    (1585, "item_enhancement_brawny"),
    (1586, "item_enhancement_tough"),
    (1587, "item_enhancement_feverish"),
    (1588, "item_enhancement_fleetfooted"),
    (1589, "item_enhancement_crude"),
    (1592, "item_enhancement_timeless"),
    (1593, "item_enhancement_greedy"),
    (1594, "item_enhancement_vampiric"),
    (1595, "item_enhancement_keen_eyed"),
    (1596, "item_enhancement_evolved"),
    (1597, "item_enhancement_titanic"),
    (1599, "item_mana_draught"),
    (1601, "item_crippling_crossbow"),
    (1603, "item_gunpowder_gauntlets"),
    (1605, "item_serrated_shiv"),
    (1606, "item_polliwog_charm"),
    (1609, "item_madstone_bundle"),
    (1637, "item_kobold_cup"),
    (1638, "item_dormant_curio"),
    (1640, "item_jidi_pollen_bag"),
    (1642, "item_dezun_bloodrite"),
    (1644, "item_divine_regalia"),
    (1645, "item_divine_regalia_broken"),
    (1715, "item_recipe_specialists_array"),
    (1716, "item_weighted_dice"),
    (1717, "item_ash_legion_shield"),
    (1718, "item_riftshadow_prism"),
    (1719, "item_metamorphic_mandible"),
    (1720, "item_idol_of_screeauk"),
    (1802, "item_tiara_of_selemene"),
    (1804, "item_roshans_banner"),
    (1805, "item_recipe_devastator"),
    (1806, "item_devastator"),
    (1847, "item_splintmail"),
    (1848, "item_shawl"),
    (1849, "item_wizard_hat"),
    (1850, "item_eldwurms_edda"),
    (1851, "item_recipe_essence_distiller"),
    (1852, "item_essence_distiller"),
    (1853, "item_recipe_consecrated_wraps"),
    (1854, "item_consecrated_wraps"),
    (1855, "item_recipe_crellas_crozier"),
    (1856, "item_crellas_crozier"),
    (1857, "item_recipe_hydras_breath"),
    (1858, "item_hydras_breath"),
    (1859, "item_spellslinger"),
    (1860, "item_prophets_pendulum"),
    (1861, "item_stonefeather_satchel"),
    (1862, "item_enchanters_bauble"),
    (1863, "item_harmonizer"),
    (1864, "item_conjurers_catalyst"),
    (1865, "item_enhancement_vital"),
    (1866, "item_enhancement_hulking"),
    (1867, "item_enhancement_manic"),
    (1868, "item_foragers_kit"),
    (1869, "item_foragers_health"),
    (1870, "item_foragers_stats"),
    (1871, "item_foragers_mana"),
    (1872, "item_chasm_stone"),
    (1873, "item_partisans_brand"),
    (1874, "item_enhancement_nimble"),
    (1880, "item_red_ledger"),
    (1882, "item_vile_phial"),
    (1911, "item_helm_of_the_hivemind"),
    (1916, "item_brick"),
    (1917, "item_balmhook"),
    (1941, "item_recipe_bloodslinger"),
    (1942, "item_bloodslinger"),
    (1944, "item_ristuls_devotion"),
    (1945, "item_recipe_starforge"),
    (1946, "item_starforge"),
    (1947, "item_recipe_skypiercer"),
    (1948, "item_skypiercer"),
    (1951, "item_horn_of_battle_greater"),
    (1952, "item_recipe_berserkers_sabatons"),
    (1953, "item_berserkers_sabatons"),
    (1954, "item_recipe_caduceus"),
    (1955, "item_caduceus"),
    (2190, "item_dandelion_amulet"),
    (4204, "item_famango"),
    (4205, "item_great_famango"),
    (4206, "item_greater_famango"),
];

/// Shop metadata for an item key used when lowering purchase orders.
///
/// [`item_shop_info`] returns `None` for retired or unbuyable items, so every `Some(ItemShopInfo)`
/// represents a shop-purchasable item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ItemShopInfo {
    /// Numeric Valve item definition ID (`AbilityIndex` for purchase orders).
    pub valve_id: u32,
    /// True when purchasing requires physical proximity to a Secret Shop.
    pub secret_shop: bool,
    /// Initial team stock count when the item is stock-limited.
    pub initial_stock: Option<u8>,
}

/// Maps a canonical item key (`"item_..."`) to its Dota 7.42a numeric item ID.
#[must_use]
pub fn sold_as(item_key: &str) -> Option<u32> {
    VALVE_ITEM_KEYS
        .iter()
        .find_map(|&(id, key)| (key == item_key).then_some(id))
}

/// Maps a Dota 7.42a numeric item ID back to its canonical item key (`"item_..."`).
#[must_use]
pub fn sold(valve_id: u32) -> Option<&'static str> {
    VALVE_ITEM_KEYS
        .binary_search_by_key(&valve_id, |&(id, _)| id)
        .ok()
        .map(|idx| VALVE_ITEM_KEYS[idx].1)
}

/// Returns shop metadata for `item_key` when it is catalogued, purchasable, and has a Valve ID.
#[must_use]
pub fn item_shop_info(item_key: &str) -> Option<ItemShopInfo> {
    let valve_id = sold_as(item_key)?;
    let def = item_by_key(item_key).and_then(item_def)?;
    if def.retired || def.unbuyable {
        return None;
    }
    Some(ItemShopInfo {
        valve_id,
        secret_shop: def.secret_shop,
        initial_stock: def.stock.map(|s| s.initial),
    })
}

/// Returns `true` when `item_key` requires `DOTA_UNIT_ORDER_CAST_TOGGLE` in Dota 7.42a.
///
/// Only items whose Dota ability behavior includes `Behavior::TOGGLE` (`item_armlet`,
/// `item_berserkers_sabatons`, `item_radiance`, `item_rapier`) use `CAST_TOGGLE`.
/// Mode-switching `NO_TARGET` items (`item_power_treads`, `item_stonefeather_satchel`)
/// require `DOTA_UNIT_ORDER_CAST_NO_TARGET` instead.
#[must_use]
pub fn is_toggle_item(item_key: &str) -> bool {
    item_by_key(item_key)
        .and_then(item_def)
        .is_some_and(|def| def.behavior.has(Behavior::TOGGLE))
}

/// Returns `true` when `ability_key` is a classic autocast ability (`Behavior::AUTOCAST`),
/// requiring `DOTA_UNIT_ORDER_CAST_TOGGLE_AUTO`.
#[must_use]
pub fn is_autocast(ability_key: &str) -> bool {
    resolve_ability_key(ability_key)
        .and_then(ability_def)
        .is_some_and(|def| def.behavior.has(Behavior::AUTOCAST))
}

/// Returns `true` when `ability_key` uses alt-cast (`Behavior::ALT_CASTABLE` without
/// `Behavior::AUTOCAST`), requiring `DOTA_UNIT_ORDER_CAST_TOGGLE_ALT`.
#[must_use]
pub fn is_alt_castable(ability_key: &str) -> bool {
    resolve_ability_key(ability_key)
        .and_then(ability_def)
        .is_some_and(|def| {
            !def.behavior.has(Behavior::AUTOCAST) && def.behavior.has(Behavior::ALT_CASTABLE)
        })
}

/// Returns the Dota VScript order constant for toggling `ability_key`'s auto/alt-cast state.
///
/// Checks `Behavior::AUTOCAST` first so autocast orbs that also carry `Behavior::ALT_CASTABLE`
/// in `dotaoss_core` (e.g., `viper_poison_attack`, `slark_saltwater_shiv`) emit
/// `DOTA_UNIT_ORDER_CAST_TOGGLE_AUTO` rather than `DOTA_UNIT_ORDER_CAST_TOGGLE_ALT`.
#[must_use]
pub fn toggle_auto_order_const(ability_key: &str) -> &'static str {
    if is_autocast(ability_key) {
        "DOTA_UNIT_ORDER_CAST_TOGGLE_AUTO"
    } else if is_alt_castable(ability_key) {
        "DOTA_UNIT_ORDER_CAST_TOGGLE_ALT"
    } else {
        "DOTA_UNIT_ORDER_CAST_TOGGLE_AUTO"
    }
}

pub(super) fn lua_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

pub(super) fn lua_vec(pos: Pos2) -> String {
    let (dx, dy) = dotaoss_to_dota_xy(pos);
    format!("ground_vec({dx}, {dy})")
}

/// Emits VScript Lua order execution for one [`OrderIr`] inside a step function.
pub(crate) fn emit_order_lua(
    out: &mut String,
    actor: &str,
    order: &OrderIr,
    expect_rejected: Option<bool>,
    comments: bool,
) {
    let a = lua_str(actor);
    if comments {
        writeln!(out, "    -- Order({actor}): {order:?}").expect("write to String");
    }
    writeln!(out, "    do").expect("write to String");
    writeln!(out, "      local u = actors[{a}]").expect("write to String");
    writeln!(
        out,
        r#"      if not safe_valid(u) then error("order actor unavailable") end"#
    )
    .expect("write to String");
    writeln!(out, "      last_order_rejected[{a}] = nil").expect("write to String");
    writeln!(out, "        snap_pre_order_dmg()").expect("write to String");
    writeln!(out, "        local obs = nil").expect("write to String");
    match order {
        OrderIr::MoveTo { pos } => {
            let p = lua_vec(*pos);
            writeln!(out, "        obs = order_state(u, \"move\", nil, nil)")
                .expect("write to String");
            writeln!(
                out,
                "        ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = DOTA_UNIT_ORDER_MOVE_TO_POSITION, Position = {p}, Queue = false}})"
            ).expect("write to String");
        }
        OrderIr::AttackUnit { target } => {
            let t = lua_str(target);
            writeln!(out, "        local tgt = actors[{t}]").expect("write to String");
            writeln!(out, "        obs = order_state(u, \"attack\", nil, nil)")
                .expect("write to String");
            writeln!(
                out,
                "        if not safe_valid(tgt) then error(\"missing order target\") end; ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = DOTA_UNIT_ORDER_ATTACK_TARGET, TargetIndex = tgt:entindex(), Queue = false}})"
            ).expect("write to String");
        }
        OrderIr::AttackMove { pos } => {
            let p = lua_vec(*pos);
            writeln!(out, "        obs = order_state(u, \"attack\", nil, nil)")
                .expect("write to String");
            writeln!(
                out,
                "        ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = DOTA_UNIT_ORDER_ATTACK_MOVE, Position = {p}, Queue = false}})"
            ).expect("write to String");
        }
        OrderIr::Stop => {
            writeln!(
                out,
                "        ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = DOTA_UNIT_ORDER_STOP, Queue = false}})"
            ).expect("write to String");
        }
        OrderIr::Hold => {
            writeln!(
                out,
                "        ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = DOTA_UNIT_ORDER_HOLD_POSITION, Queue = false}})"
            ).expect("write to String");
        }
        OrderIr::CastNoTarget { ability_key } => {
            let ak = lua_str(ability_key);
            writeln!(out, "        local ab = u:FindAbilityByName({ak})").expect("write to String");
            writeln!(
                out,
                "        pre_cast_snap[{a} .. \":\" .. {ak}] = {{ ent = ab and ab:entindex() or nil, cd = ab and ab:GetCooldownTimeRemaining() or 0, mana = safe_alive(u) and u:GetMana() or 0, hploss = hp_loss_taken[{a}] or 0, ev_seq = get_ability_ev_seq(u, {ak}), fin_seq = get_channel_fin_seq(u, {ak}), atk_seq = get_attack_ev_seq(u) }}"
            ).expect("write to String");
            writeln!(out, "        obs = order_state(u, \"cast\", ab, nil)")
                .expect("write to String");
            writeln!(
                out,
                "        ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = DOTA_UNIT_ORDER_CAST_NO_TARGET, AbilityIndex = ab:entindex(), Queue = false}})"
            ).expect("write to String");
        }
        OrderIr::CastTarget {
            ability_key,
            target,
        } => {
            let ak = lua_str(ability_key);
            let t = lua_str(target);
            writeln!(out, "        local ab = u:FindAbilityByName({ak})").expect("write to String");
            writeln!(
                out,
                "        pre_cast_snap[{a} .. \":\" .. {ak}] = {{ ent = ab and ab:entindex() or nil, cd = ab and ab:GetCooldownTimeRemaining() or 0, mana = safe_alive(u) and u:GetMana() or 0, hploss = hp_loss_taken[{a}] or 0, ev_seq = get_ability_ev_seq(u, {ak}), fin_seq = get_channel_fin_seq(u, {ak}), atk_seq = get_attack_ev_seq(u) }}"
            ).expect("write to String");
            writeln!(out, "        local tgt = actors[{t}]").expect("write to String");
            writeln!(out, "        obs = order_state(u, \"cast\", ab, nil)")
                .expect("write to String");
            writeln!(
                out,
                "        if not safe_valid(tgt) then error(\"missing order target\") end"
            )
            .expect("write to String");
            // When alt-cast switches a dual-target ability (e.g. Acorn Shot) to point-only
            // behavior, clicking a unit in Dota 7.42a dispatches CAST_POSITION at that unit.
            writeln!(
                out,
                "        if ab and ab.GetAltCastState and ab:GetAltCastState() and ability_requires_point_only(ab) then ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = DOTA_UNIT_ORDER_CAST_POSITION, Position = tgt:GetAbsOrigin(), AbilityIndex = ab:entindex(), Queue = false}})"
            )
            .expect("write to String");
            writeln!(
                out,
                "        else ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = DOTA_UNIT_ORDER_CAST_TARGET, TargetIndex = tgt:entindex(), AbilityIndex = ab:entindex(), Queue = false}}) end"
            )
            .expect("write to String");
        }
        OrderIr::CastPoint { ability_key, pos } => {
            let ak = lua_str(ability_key);
            let p = lua_vec(*pos);
            writeln!(out, "        local ab = u:FindAbilityByName({ak})").expect("write to String");
            writeln!(
                out,
                "        pre_cast_snap[{a} .. \":\" .. {ak}] = {{ ent = ab and ab:entindex() or nil, cd = ab and ab:GetCooldownTimeRemaining() or 0, mana = safe_alive(u) and u:GetMana() or 0, hploss = hp_loss_taken[{a}] or 0, ev_seq = get_ability_ev_seq(u, {ak}), fin_seq = get_channel_fin_seq(u, {ak}), atk_seq = get_attack_ev_seq(u) }}"
            ).expect("write to String");
            writeln!(out, "        obs = order_state(u, \"cast\", ab, nil)")
                .expect("write to String");
            // An ability that targets trees is cast on the tree at the point, as a player clicks it.
            writeln!(out, "        local tree = find_target_tree(ab, {p})")
                .expect("write to String");
            writeln!(
                out,
                "        if tree then ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = DOTA_UNIT_ORDER_CAST_TARGET_TREE, TargetIndex = tree_target_index(tree), AbilityIndex = ab:entindex(), Queue = false}})"
            ).expect("write to String");
            writeln!(
                out,
                "        else ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = DOTA_UNIT_ORDER_CAST_POSITION, Position = {p}, AbilityIndex = ab:entindex(), Queue = false}}) end"
            ).expect("write to String");
        }
        OrderIr::CastVector { .. } | OrderIr::CastVectorUnit { .. } => {
            unreachable!("vector-targeted orders are rejected during scenario validation")
        }
        OrderIr::UseItemNoTarget { item_key } => {
            let ik = lua_str(item_key);
            let order_type = if is_toggle_item(item_key) {
                "DOTA_UNIT_ORDER_CAST_TOGGLE"
            } else {
                "DOTA_UNIT_ORDER_CAST_NO_TARGET"
            };
            writeln!(out, "        local it = find_item_by_name(u, {ik})")
                .expect("write to String");
            writeln!(
                out,
                "        pre_item_snap[{a} .. \":\" .. {ik}] = {{ existed = (it ~= nil), ent = it and it:entindex() or nil, cd = it and it:GetCooldownTimeRemaining() or 0, ch = it and it:GetCurrentCharges() or 0, ev_seq = get_ability_ev_seq(u, {ik}) }}"
            ).expect("write to String");
            writeln!(out, "        obs = order_state(u, \"item\", it, nil)")
                .expect("write to String");
            writeln!(
                out,
                "        ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = {order_type}, AbilityIndex = it:entindex(), Queue = false}})"
            ).expect("write to String");
        }
        OrderIr::UseItemTarget { item_key, target } => {
            let ik = lua_str(item_key);
            let t = lua_str(target);
            writeln!(out, "        local it = find_item_by_name(u, {ik})")
                .expect("write to String");
            writeln!(
                out,
                "        pre_item_snap[{a} .. \":\" .. {ik}] = {{ existed = (it ~= nil), ent = it and it:entindex() or nil, cd = it and it:GetCooldownTimeRemaining() or 0, ch = it and it:GetCurrentCharges() or 0, ev_seq = get_ability_ev_seq(u, {ik}) }}"
            ).expect("write to String");
            writeln!(out, "        local tgt = actors[{t}]").expect("write to String");
            writeln!(out, "        obs = order_state(u, \"item\", it, nil)")
                .expect("write to String");
            writeln!(
                out,
                "        if not safe_valid(tgt) then error(\"missing order target\") end; ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = DOTA_UNIT_ORDER_CAST_TARGET, TargetIndex = tgt:entindex(), AbilityIndex = it:entindex(), Queue = false}})"
            ).expect("write to String");
        }
        OrderIr::UseItemPoint { item_key, pos } => {
            let ik = lua_str(item_key);
            let p = lua_vec(*pos);
            writeln!(out, "        local it = find_item_by_name(u, {ik})")
                .expect("write to String");
            writeln!(
                out,
                "        pre_item_snap[{a} .. \":\" .. {ik}] = {{ existed = (it ~= nil), ent = it and it:entindex() or nil, cd = it and it:GetCooldownTimeRemaining() or 0, ch = it and it:GetCurrentCharges() or 0, ev_seq = get_ability_ev_seq(u, {ik}) }}"
            ).expect("write to String");
            writeln!(out, "        obs = order_state(u, \"item\", it, nil)")
                .expect("write to String");
            // Tree-targeted items (Quelling Blade, Battle Fury, Tango, Iron Branch) target trees
            // via CAST_TARGET_TREE when a tree stands at the clicked point.
            writeln!(out, "        local tree = find_target_tree(it, {p})")
                .expect("write to String");
            writeln!(
                out,
                "        if tree then ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = DOTA_UNIT_ORDER_CAST_TARGET_TREE, TargetIndex = tree_target_index(tree), AbilityIndex = it:entindex(), Queue = false}})"
            ).expect("write to String");
            writeln!(
                out,
                "        else ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = DOTA_UNIT_ORDER_CAST_POSITION, Position = {p}, AbilityIndex = it:entindex(), Queue = false}}) end"
            ).expect("write to String");
        }
        OrderIr::ToggleAbility { ability_key } => {
            let ak = lua_str(ability_key);
            writeln!(out, "        local ab = u:FindAbilityByName({ak})").expect("write to String");
            writeln!(out, "        obs = order_state(u, \"cast\", ab, nil)")
                .expect("write to String");
            writeln!(
                out,
                "        ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = DOTA_UNIT_ORDER_CAST_TOGGLE, AbilityIndex = ab:entindex(), Queue = false}})"
            ).expect("write to String");
        }
        OrderIr::ToggleAuto { ability_key } => {
            let ak = lua_str(ability_key);
            let order_const = toggle_auto_order_const(ability_key);
            writeln!(out, "        local ab = u:FindAbilityByName({ak})").expect("write to String");
            writeln!(out, "        obs = order_state(u, \"cast\", ab, nil)")
                .expect("write to String");
            writeln!(
                out,
                "        ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = {order_const}, AbilityIndex = ab:entindex(), Queue = false}})"
            ).expect("write to String");
        }
        OrderIr::ToggleItem { item_key } => {
            let ik = lua_str(item_key);
            let order_type = if is_toggle_item(item_key) {
                "DOTA_UNIT_ORDER_CAST_TOGGLE"
            } else {
                "DOTA_UNIT_ORDER_CAST_NO_TARGET"
            };
            writeln!(out, "        local it = find_item_by_name(u, {ik})")
                .expect("write to String");
            writeln!(
                out,
                "        pre_item_snap[{a} .. \":\" .. {ik}] = {{ existed = (it ~= nil), ent = it and it:entindex() or nil, cd = it and it:GetCooldownTimeRemaining() or 0, ch = it and it:GetCurrentCharges() or 0, ev_seq = get_ability_ev_seq(u, {ik}) }}"
            ).expect("write to String");
            writeln!(out, "        obs = order_state(u, \"item\", it, nil)")
                .expect("write to String");
            writeln!(
                out,
                "        ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = {order_type}, AbilityIndex = it:entindex(), Queue = false}})"
            ).expect("write to String");
        }
        OrderIr::LearnAbility { ability_key } => {
            let ak = lua_str(ability_key);
            writeln!(out, "        local ab = u:FindAbilityByName({ak})").expect("write to String");
            writeln!(out, "        obs = order_state(u, \"learn\", ab, nil)")
                .expect("write to String");
            writeln!(
                out,
                "        ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = DOTA_UNIT_ORDER_TRAIN_ABILITY, AbilityIndex = ab:entindex(), Queue = false}})"
            ).expect("write to String");
        }
        OrderIr::LearnTalent { talent_key } => {
            let tk = lua_str(talent_key);
            writeln!(out, "        local t = u:FindAbilityByName({tk})").expect("write to String");
            writeln!(out, "        obs = order_state(u, \"learn\", t, nil)")
                .expect("write to String");
            writeln!(
                out,
                "        ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = DOTA_UNIT_ORDER_TRAIN_ABILITY, AbilityIndex = t:entindex(), Queue = false}})"
            ).expect("write to String");
        }
        OrderIr::BuyItem { item_key } => {
            let ik = lua_str(item_key);
            let info = item_shop_info(item_key);
            let valve_id = info.map_or_else(|| "nil".to_string(), |i| i.valve_id.to_string());
            let purchasable = info.is_some();
            let secret_shop = info.is_some_and(|i| i.secret_shop);
            let init_stock = info
                .and_then(|i| i.initial_stock)
                .map_or_else(|| "nil".to_string(), |s| s.to_string());
            writeln!(out, "        obs = order_state(u, \"buy\", nil, {ik})")
                .expect("write to String");
            writeln!(
                out,
                "        obs.buy_ok = order_buy_item(u, {ik}, {valve_id}, {secret_shop}, {init_stock}, {purchasable})"
            )
            .expect("write to String");
        }
        OrderIr::SellItem { item_key } => {
            let ik = lua_str(item_key);
            writeln!(out, "        local it = find_item_any_slot(u, {ik})")
                .expect("write to String");
            writeln!(out, "        obs = order_state(u, \"sell\", it, {ik})")
                .expect("write to String");
            writeln!(out, "        obs.sell_ok = order_sell_item(u, it)").expect("write to String");
        }
        OrderIr::DropItem { item_key, pos } => {
            let ik = lua_str(item_key);
            let p = lua_vec(*pos);
            writeln!(out, "        local it = find_item_by_name(u, {ik})")
                .expect("write to String");
            writeln!(out, "        obs = order_state(u, \"drop\", it, {ik})")
                .expect("write to String");
            writeln!(
                out,
                "        ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = DOTA_UNIT_ORDER_DROP_ITEM, AbilityIndex = it:entindex(), Position = {p}, Queue = false}})"
            ).expect("write to String");
        }
        OrderIr::GiveItem { item_key, target } => {
            let (ik, t) = (lua_str(item_key), lua_str(target));
            writeln!(
                out,
                "        local it, tgt = find_item_by_name(u, {ik}), actors[{t}]"
            )
            .expect("write to String");
            writeln!(out, "        obs = order_state(u, \"drop\", it, {ik})")
                .expect("write to String");
            writeln!(
                out,
                "        if not safe_valid(tgt) then error(\"missing order target\") end; ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = DOTA_UNIT_ORDER_GIVE_ITEM, TargetIndex = tgt:entindex(), AbilityIndex = it:entindex(), Queue = false}})"
            ).expect("write to String");
        }
        OrderIr::SwapItems { from_slot, to_slot } => {
            writeln!(out, "        local it = u:GetItemInSlot({from_slot})")
                .expect("write to String");
            writeln!(out, "        obs = order_state(u, \"swap\", it, nil)")
                .expect("write to String");
            writeln!(
                out,
                "        ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = DOTA_UNIT_ORDER_MOVE_ITEM, AbilityIndex = it:entindex(), TargetIndex = {to_slot}, Queue = false}})"
            ).expect("write to String");
        }
        OrderIr::PickupRune { rune } => {
            let r = lua_str(rune);
            writeln!(out, "        local rt = actors[{r}]").expect("write to String");
            writeln!(
                out,
                "        obs = order_state(u, \"pickup_rune\", rt, {r})"
            )
            .expect("write to String");
            writeln!(
                out,
                "        if not safe_valid(rt) then error(\"missing rune target\") end; ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = DOTA_UNIT_ORDER_PICKUP_RUNE, TargetIndex = rt:entindex(), Queue = false}})"
            ).expect("write to String");
        }
    }
    // Dota answers an order on the unit's next think.
    let exp_lua = match expect_rejected {
        Some(true) => "true",
        Some(false) => "false",
        None => "nil",
    };
    writeln!(
        out,
        "        if obs ~= nil then pending_order_checks[#pending_order_checks + 1] = {{ actor = {a}, unit = u, obs = obs, due = current_tick + 1, expect_rejected = {exp_lua} }} end"
    ).expect("write to String");
    writeln!(out, "    end").expect("write to String");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valve_item_table_is_sorted_unique_and_bidirectional() {
        for pair in VALVE_ITEM_KEYS.windows(2) {
            assert!(
                pair[0].0 < pair[1].0,
                "VALVE_ITEM_KEYS must be strictly sorted by id: {:?} vs {:?}",
                pair[0],
                pair[1]
            );
        }
        assert_eq!(VALVE_ITEM_KEYS.len(), 366);
        assert_eq!(sold_as("item_branches"), Some(16));
        assert_eq!(sold(16), Some("item_branches"));
        assert_eq!(sold_as("item_quelling_blade"), Some(11));
        assert_eq!(sold_as("item_hyperstone"), Some(55));
        assert_eq!(sold_as("item_not_a_real_item"), None);
    }

    #[test]
    fn item_shop_info_rejects_unpurchasable_neutral_items_and_reports_flags() {
        // Neutral / unpurchasable items must never be treated as purchasable.
        for key in [
            "item_ceremonial_robe",
            "item_pogo_stick",
            "item_mind_breaker",
            "item_aegis",
        ] {
            assert!(
                sold_as(key).is_some(),
                "{key} should exist in VALVE_ITEM_KEYS"
            );
            assert!(
                item_shop_info(key).is_none(),
                "{key} has purchasable == false and must not return ItemShopInfo"
            );
        }

        let branches = item_shop_info("item_branches").expect("branches purchasable");
        assert!(!branches.secret_shop);
        assert_eq!(branches.valve_id, 16);

        let roh = item_shop_info("item_ring_of_health").expect("ring of health purchasable");
        assert!(roh.secret_shop);

        let ward = item_shop_info("item_ward_observer").expect("observer ward purchasable");
        assert!(ward.initial_stock.is_some());
    }

    #[test]
    fn toggle_and_alt_cast_classification_matches_dota() {
        assert!(is_toggle_item("item_armlet"));
        assert!(is_toggle_item("item_berserkers_sabatons"));
        assert!(is_toggle_item("item_radiance"));
        assert!(is_toggle_item("item_rapier"));
        assert!(!is_toggle_item("item_power_treads"));
        assert!(!is_toggle_item("item_stonefeather_satchel"));

        assert!(is_alt_castable("doom_bringer_devour"));
        assert_eq!(
            toggle_auto_order_const("doom_bringer_devour"),
            "DOTA_UNIT_ORDER_CAST_TOGGLE_ALT"
        );
        assert!(is_alt_castable("hoodwink_acorn_shot"));
        assert_eq!(
            toggle_auto_order_const("hoodwink_acorn_shot"),
            "DOTA_UNIT_ORDER_CAST_TOGGLE_ALT"
        );
        // Classic autocast orbs (including those with both AUTOCAST and ALT_CASTABLE in core)
        // must always use TOGGLE_AUTO in Dota 7.42a.
        for orb in [
            "drow_ranger_frost_arrows",
            "viper_poison_attack",
            "slark_saltwater_shiv",
        ] {
            assert!(is_autocast(orb), "{orb} must be classified as autocast");
            assert!(
                !is_alt_castable(orb),
                "{orb} must not be routed to TOGGLE_ALT"
            );
            assert_eq!(
                toggle_auto_order_const(orb),
                "DOTA_UNIT_ORDER_CAST_TOGGLE_AUTO",
                "{orb} must emit DOTA_UNIT_ORDER_CAST_TOGGLE_AUTO"
            );
        }
    }
}
