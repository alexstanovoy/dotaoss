//! Bidirectional Dota 7.42a <-> `dotaoss` name, class, and numeric ID dictionary.
//!
//! All canonical IDs and keys flow directly from `dotaoss_proto` (`registry/ids.txt`),
//! `dotaoss_data` (imported Dota 7029 VPK tables), and the `import_items`-generated
//! [`crate::valve_heroes`] / [`crate::valve_items`] tables — zero duplicated shadow tables.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use dotaoss_data::creep_data;
use dotaoss_proto::{
    AbilityId, ControlKind, CreepTier, DamageKind, EffectId, HeroId, ItemId, LaneCreepKind,
    NeutralId, Team, UnitKind,
};

use crate::valve_heroes::{VALVE_HERO_KEYS, hero_key_from_valve_id};
use crate::valve_items::{VALVE_ITEM_KEYS, item_key_from_valve_id};

/// Dota 7.42a Source 2 unit key for Doom's Shard split Mud Golem.
pub const DOOM_SHARD_GOLEM: &str = "npc_dota_neutral_mud_golem_split_doom";

/// Dota 7.42a Hero Demo target dummy unit key (Valve hero ID 127).
pub const TARGET_DUMMY_KEY: &str = "npc_dota_hero_target_dummy";

/// Display-name hero aliases whose normalized form differs from the canonical `npc_dota_hero_*`
/// suffix (for callers resolving display names such as `Zeus`, `ShadowFiend`, or `Clockwerk`).
///
/// Actual Dota 7.42a Source 2 `CDOTA_Unit_Hero_*` entity class suffixes normalize directly to
/// their canonical `npc_dota_hero_*` key without needing an alias row.
pub const HERO_CLASS_ALIASES: &[(&str, &str)] = &[
    ("Zeus", "npc_dota_hero_zuus"),
    ("ShadowFiend", "npc_dota_hero_nevermore"),
    ("NaturesProphet", "npc_dota_hero_furion"),
    ("Clockwerk", "npc_dota_hero_rattletrap"),
    ("Timbersaw", "npc_dota_hero_shredder"),
    ("WraithKing", "npc_dota_hero_skeleton_king"),
    ("OutworldDestroyer", "npc_dota_hero_obsidian_destroyer"),
    ("Underlord", "npc_dota_hero_abyssal_underlord"),
    ("Magnus", "npc_dota_hero_magnataur"),
    ("TreantProtector", "npc_dota_hero_treant"),
    ("CentaurWarrunner", "npc_dota_hero_centaur"),
];

/// Source 2 item keys that alias an active canonical `ItemId` when not registered independently.
pub const ITEM_KEY_ALIASES: &[(&str, &str)] = &[
    ("item_divine_regalia_broken", "item_divine_regalia"),
    ("item_foragers_mana", "item_foragers_kit"),
    ("item_foragers_health", "item_foragers_kit"),
    ("item_foragers_stats", "item_foragers_kit"),
];

/// Source 2 ability keys that alias a canonical `AbilityId` entry.
pub const ABILITY_KEY_ALIASES: &[(&str, &str)] = &[
    ("kez_falcon_rush_ad", "kez_falcon_rush"),
    ("kez_shodo_sai_ad", "kez_shodo_sai"),
];

/// Unit spells whose Dota 7.42a runtime key reuses a retired spell's name while `dotaoss` holds
/// the reworked spell under a distinct canonical key.
pub const RENAMED_UNIT_SPELLS: &[(&str, &str)] = &[
    ("black_dragon_fireball", "bota_black_dragon_searing_swoop"),
    ("kobold_disarm", "bota_kobold_steal_weapon"),
    ("warpine_raider_seed_shot", "bota_odobenus_snowball_shot"),
    // A Psionic Trap springs itself by the button that its owner springs one with.
    ("templar_assassin_self_trap", "templar_assassin_trap"),
];

/// Dota runtime modifiers that share an `EffectId`'s name without representing that effect.
pub const NAMESAKE_MODIFIERS: &[&str] = &[
    // The passive itself, worn permanently; the server wears the effect only while it holds.
    "modifier_mars_dauntless",
    // The stack counter; the server wears each stack individually and counts none.
    "modifier_skywrath_mage_shard_bonus_counter",
    // The aura emitter on Chen permanently; the server names the aura buff by this key.
    "modifier_chen_divine_favor_aura",
    // What holds Dawnbreaker still while aiming; the server stuns landing victims by this name.
    "modifier_dawnbreaker_solar_guardian_disable",
    // Ambient Twin Gate FX; the server's effect glows only during a warp.
    "modifier_twin_gate_fx",
];

/// Source 2 modifier keys whose Dota 7.42a runtime names differ from canonical `EffectId` keys.
pub const EFFECT_KEY_ALIASES: &[(&str, &str)] = &[
    (
        "modifier_alchemist_scepter_bonus_damage",
        "modifier_alchemist_scepter_synth",
    ),
    (
        "modifier_faceless_void_chronosphere_speed",
        "modifier_faceless_void_chronosphere_selfbuff",
    ),
    (
        "modifier_treant_natures_guise_tree_walking",
        "modifier_treant_natures_guise_invis",
    ),
    (
        "modifier_invoker_quas_intrinsic",
        "modifier_invoker_quas_instance",
    ),
    (
        "modifier_invoker_wex_intrinsic",
        "modifier_invoker_wex_instance",
    ),
    (
        "modifier_invoker_exort_intrinsic",
        "modifier_invoker_exort_instance",
    ),
    ("modifier_mars_dauntless_effect", "modifier_mars_dauntless"),
    (
        "modifier_item_ring_of_basilius_effect",
        "modifier_item_ring_of_basilius_aura",
    ),
    ("modifier_tower_aura_bonus", "modifier_tower_armor_bonus"),
    (
        "modifier_orb_of_corrosion_debuff",
        "modifier_item_orb_of_corrosion_debuff",
    ),
    (
        "modifier_disperser_movespeed_buff",
        "modifier_item_disperser_movespeed_buff",
    ),
    (
        "modifier_item_assault_positive",
        "modifier_item_assault_positive_armor",
    ),
    (
        "modifier_item_assault_positive_aura",
        "modifier_item_assault_positive_armor",
    ),
    (
        "modifier_item_meteor_hammer_burn",
        "modifier_meteor_hammer_burn",
    ),
    (
        "modifier_holy_locket_active_buff",
        "modifier_item_holy_locket_buff",
    ),
    (
        "modifier_item_consecrated_wraps_auto_barrier",
        "modifier_item_consecrated_wraps_barrier",
    ),
    (
        "modifier_witch_doctor_voodoo_switcheroo",
        "modifier_witchdoctor_voodoo_switcheroo",
    ),
    (
        "modifier_vengefulspirit_hybrid_special",
        "modifier_vengefulspirit_hybrid_xp_earn",
    ),
    (
        "modifier_item_ethereal_blade_ethereal",
        "modifier_ghost_state",
    ),
    ("modifier_silver_edge_debuff", "modifier_break"),
    (
        "modifier_necrophos_death_seeker_ethereal",
        "modifier_necrolyte_death_seeker",
    ),
    (
        "modifier_phantomlancer_dopplewalk_phase",
        "modifier_phantom_lancer_doppelwalk_phase",
    ),
    (
        "modifier_disruptor_thunderstrike_slow",
        "modifier_disruptor_thunder_strike_slow",
    ),
    (
        "modifier_chen_divine_favor_armor_buff",
        "modifier_chen_divine_favor_armor",
    ),
    ("modifier_chen_hand_of_god_hot", "modifier_chen_hand_of_god"),
    (
        "modifier_drow_ranger_trueshot",
        "modifier_drow_ranger_trueshot_aura",
    ),
    (
        "modifier_earthshaker_fissure_shard",
        "modifier_earthshaker_fissure_shard_pathing",
    ),
    (
        "modifier_earthshaker_slugger_intrinsic",
        "modifier_earthshaker_slugger",
    ),
    (
        "modifier_elder_titan_echo_stomp_magic_immune",
        "modifier_elder_titan_ancestral_spirit_immunity",
    ),
    (
        "modifier_minotaur_horn_immune",
        "modifier_black_king_bar_immune",
    ),
    ("modifier_invoker_cold_snap_freeze", "modifier_stunned"),
    ("modifier_pangolier_swashbuckle_stunned", "modifier_stunned"),
    ("modifier_dark_troll_warlord_ensnare", "modifier_rooted"),
    (
        "modifier_dawnbreaker_solar_guardian_landing_stun",
        "modifier_dawnbreaker_solar_guardian_disable",
    ),
    (
        "modifier_bristleback_active_conical_quill_spray",
        "modifier_bristleback_bristleback_active",
    ),
    (
        "modifier_chen_divine_favor",
        "modifier_chen_divine_favor_aura",
    ),
    (
        "modifier_chen_divine_favor_teleport",
        "modifier_chen_holy_persuasion_teleport",
    ),
    (
        "modifier_enchantress_enchant_controlled",
        "modifier_enchantress_enchant",
    ),
    (
        "modifier_keeper_of_the_light_will_o_wisp_aura",
        "modifier_keeper_of_the_light_will_o_wisp_beacon",
    ),
    (
        "modifier_leshrac_decrepify_aura",
        "modifier_leshrac_greater_lightning_storm",
    ),
    (
        "modifier_item_royale_with_cheese",
        "modifier_royale_with_cheese",
    ),
    ("modifier_item_harpoon_slow", "modifier_echo_sabre_debuff"),
    (
        "modifier_item_fallen_sky_burn",
        "modifier_meteor_hammer_burn",
    ),
    (
        "modifier_item_polliwog_charm_buff",
        "modifier_flask_healing",
    ),
    (
        "modifier_templar_assassin_inner_peace_passive",
        "modifier_templar_assassin_inner_peace",
    ),
    (
        "modifier_item_eldwurms_edda",
        "modifier_winter_wyvern_eldwurms_edda",
    ),
    (
        "modifier_innate_riki_backstab",
        "modifier_riki_innate_backstab",
    ),
    (
        "modifier_dazzle_nothl_projection_soul_clone",
        "modifier_dazzle_nothl_projection_soul_debuff",
    ),
    ("modifier_slark_depth_shroud", "modifier_slark_shadow_dance"),
    (
        "modifier_slark_essence_shift_debuff",
        "modifier_slark_essence_shift_debuff_counter",
    ),
    (
        "modifier_miniboss_radiance_debuff",
        "modifier_item_radiance_debuff",
    ),
    (
        "modifier_item_orb_of_frost_debuff",
        "modifier_orb_of_frost_debuff",
    ),
    (
        "modifier_brewmaster_primal_split_fire_phase",
        "modifier_brewmaster_fire_phase",
    ),
    (
        "modifier_brewmaster_drunken_brawler_passive",
        "modifier_brewmaster_drunken_brawler",
    ),
    (
        "modifier_brewmaster_liquid_courage_passive",
        "modifier_brewmaster_liquid_courage",
    ),
    (
        "modifier_arc_warden_magnetic_field_evasion",
        "modifier_arc_warden_magnetic_field",
    ),
    (
        "modifier_arc_warden_magnetic_field_attack_speed",
        "modifier_arc_warden_magnetic_field",
    ),
    (
        "modifier_earth_spirit_stone_caller_innate",
        "modifier_earth_spirit_stone_caller_buff",
    ),
    (
        "modifier_kez_echo_slash_slow",
        "modifier_kez_echo_slash_tag_slow",
    ),
    (
        "modifier_kez_grappling_claw_slow",
        "modifier_kez_grappling_claw_debuff",
    ),
    (
        "modifier_kez_katana_bleed",
        "modifier_kez_kazurai_katana_bleed",
    ),
    (
        "modifier_kez_raptor_dance_immune",
        "modifier_kez_raptor_dance",
    ),
    ("modifier_kez_sai", "modifier_kez_sai_stance"),
    (
        "modifier_kez_switch_weapons_flutter_katana",
        "modifier_kez_switch_weapons_katana_bonus",
    ),
    (
        "modifier_lycan_summon_wolves_invisibility",
        "modifier_lycan_summon_wolves_invis",
    ),
    (
        "modifier_hill_troll_rally_stack",
        "modifier_hill_troll_rally",
    ),
    (
        "modifier_odobenus_blight",
        "modifier_odobenus_blight_debuff",
    ),
    (
        "modifier_skywrath_mage_shard_bonus",
        "modifier_skywrath_mage_shard_bonus_counter",
    ),
    (
        "modifier_beastmaster_boar_poison",
        "modifier_beastmaster_boar_poison_effect",
    ),
    (
        "modifier_visage_gravekeepers_cloak_stack",
        "modifier_visage_gravekeepers_cloak",
    ),
    (
        "modifier_furbolg_enrage_attack_speed_on_death",
        "modifier_furbolg_enrage_attack_speed",
    ),
    ("modifier_radigull_eggstremism_slow", "modifier_silence"),
    (
        "modifier_brewmaster_fear",
        "modifier_nevermore_requiem_fear",
    ),
    ("modifier_fear", "modifier_nevermore_requiem_fear"),
    (
        "modifier_troll_warlord_fervor",
        "modifier_troll_warlord_fervor_stacks",
    ),
    (
        "modifier_kez_switch_weapons_flutter_sai",
        "modifier_kez_switch_weapons_sai_bonus",
    ),
    (
        "modifier_chaos_knight_armageddon",
        "modifier_chaos_knight_armageddon_speed",
    ),
    (
        "modifier_visage_gravekeepers_cloak_secondary",
        "modifier_visage_gravekeepers_cloak_aura",
    ),
    (
        "modifier_shadow_shaman_ally_voodoo_invuln",
        "modifier_shadow_shaman_fowl_play_invuln",
    ),
    (
        "modifier_lone_druid_rabid",
        "modifier_lone_druid_savage_roar",
    ),
    (
        "modifier_lycan_summon_wolves_crit_maim",
        "modifier_lycan_summon_wolves_critical_strike",
    ),
    (
        "modifier_undying_tombstone_zombie_deathstrike_slow",
        "modifier_undying_tombstone_zombie_modifier",
    ),
    (
        "modifier_undying_tombstone_zombie_deathlust",
        "modifier_undying_tombstone_zombie_modifier",
    ),
    ("modifier_undying_bite_zombie", "modifier_undying_bite"),
    (
        "modifier_meepo_fling_held",
        "modifier_meepo_divided_we_stand_carried",
    ),
    (
        "modifier_meepo_fling_held_caster",
        "modifier_meepo_divided_we_stand_carrier",
    ),
    (
        "modifier_meepo_fling_slow",
        "modifier_meepo_fling_release_slow",
    ),
    (
        "modifier_tiny_toss_land_debuff",
        "modifier_tiny_grow_land_slow",
    ),
    (
        "modifier_hoodwink_hunters_mark",
        "modifier_hoodwink_boomerang_mark",
    ),
    (
        "modifier_naga_siren_mirror_image",
        "modifier_naga_siren_mirror_image_invuln",
    ),
    (
        "modifier_drow_ranger_glacier_hilltop",
        "modifier_drow_ranger_glacier_hilltop_buff",
    ),
    (
        "modifier_grimstroke_scepter_buff",
        "modifier_grimstroke_dark_portrait_buff",
    ),
    (
        "modifier_earth_spirit_magnetize_hero_self_buff",
        "modifier_earth_spirit_magnetize_self",
    ),
    (
        "modifier_mars_arena_of_blood_buff",
        "modifier_mars_arena_of_blood_regen",
    ),
    (
        "modifier_mana_draught_regeneration",
        "modifier_item_mana_draught_regeneration",
    ),
    (
        "modifier_item_berserkers_sabatons_active",
        "modifier_item_armlet_unholy_strength",
    ),
    (
        "modifier_devastator_debuff",
        "modifier_item_devastator_reduce_magic_resistance",
    ),
    (
        "modifier_leshrac_decrepify",
        "modifier_leshrac_greater_lightning_storm_debuff",
    ),
];

struct NameIndex {
    heroes_by_norm: BTreeMap<String, HeroId>,
    valve_hero_by_key: BTreeMap<&'static str, i32>,
    valve_item_by_key: BTreeMap<&'static str, u32>,
    items_by_valve_key: BTreeMap<&'static str, ItemId>,
    abilities_by_valve_key: BTreeMap<&'static str, AbilityId>,
}

fn index() -> &'static NameIndex {
    static IDX: OnceLock<NameIndex> = OnceLock::new();
    IDX.get_or_init(NameIndex::build)
}

impl NameIndex {
    fn build() -> Self {
        let mut heroes_by_norm = BTreeMap::new();
        for id in HeroId::all().filter(|id| !id.is_retired()) {
            if let Some(key) = id.key()
                && let Some(short) = key.strip_prefix("npc_dota_hero_")
            {
                heroes_by_norm.insert(normalize_name(short), id);
            }
        }
        for &(alias, key) in HERO_CLASS_ALIASES {
            if let Some(id) = hero_by_key(key) {
                heroes_by_norm.insert(normalize_name(alias), id);
            }
        }

        let mut valve_hero_by_key = BTreeMap::new();
        for &(vid, key) in VALVE_HERO_KEYS {
            valve_hero_by_key.insert(key, vid);
        }

        let mut valve_item_by_key = BTreeMap::new();
        for &(vid, key) in VALVE_ITEM_KEYS {
            valve_item_by_key.insert(key, vid);
        }

        let mut items_by_valve_key = BTreeMap::new();
        for id in ItemId::all().filter(|id| !id.is_retired()) {
            if let Some(key) = id.key() {
                items_by_valve_key.insert(key, id);
            }
        }
        for &(alias, canonical) in ITEM_KEY_ALIASES {
            if let Some(&id) = items_by_valve_key.get(canonical) {
                items_by_valve_key.entry(alias).or_insert(id);
            }
        }

        let mut abilities_by_valve_key = BTreeMap::new();
        for id in AbilityId::all().filter(|id| !id.is_retired()) {
            if let Some(key) = id.key() {
                abilities_by_valve_key.insert(key, id);
            }
        }
        for &(alias, canonical) in ABILITY_KEY_ALIASES {
            if let Some(&id) = abilities_by_valve_key.get(canonical) {
                abilities_by_valve_key.entry(alias).or_insert(id);
            }
        }
        for &(renamed, held) in RENAMED_UNIT_SPELLS {
            if let Some(&id) = abilities_by_valve_key.get(held) {
                abilities_by_valve_key.insert(renamed, id);
            }
        }

        Self {
            heroes_by_norm,
            valve_hero_by_key,
            valve_item_by_key,
            items_by_valve_key,
            abilities_by_valve_key,
        }
    }
}

fn normalize_name(s: &str) -> String {
    s.bytes()
        .filter(|b| b.is_ascii_alphanumeric())
        .map(|b| b.to_ascii_lowercase() as char)
        .collect()
}

fn camel_to_snake(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 4);
    let mut prev_lower = false;
    for ch in s.chars() {
        if ch.is_ascii_uppercase() {
            if prev_lower && !out.ends_with('_') {
                out.push('_');
            }
            out.push(ch.to_ascii_lowercase());
            prev_lower = false;
        } else {
            out.push(ch.to_ascii_lowercase());
            prev_lower = ch.is_ascii_lowercase() || ch.is_ascii_digit();
        }
    }
    out
}

/// Canonical Dota 7.42a unit key (`"npc_dota_hero_..."`) for a live [`HeroId`].
#[must_use]
pub fn hero_key(id: HeroId) -> Option<&'static str> {
    (!id.is_retired()).then(|| id.key()).flatten()
}

/// Exact lookup of a live [`HeroId`] by its canonical Dota key (`"npc_dota_hero_..."`).
#[must_use]
pub fn hero_by_key(key: &str) -> Option<HeroId> {
    HeroId::from_key(key).filter(|id| !id.is_retired())
}

/// Resolves a [`HeroId`] from a canonical key (`npc_dota_hero_*`), Source 2 class name
/// (`CDOTA_Unit_Hero_*`), or normalized hero alias.
#[must_use]
pub fn hero_by_name(name: &str) -> Option<HeroId> {
    if let Some(id) = hero_by_key(name) {
        return Some(id);
    }
    let stripped = name
        .strip_prefix("CDOTA_Unit_Hero_")
        .or_else(|| name.strip_prefix("npc_dota_hero_"))
        .unwrap_or(name);
    index()
        .heroes_by_norm
        .get(&normalize_name(stripped))
        .copied()
}

/// Resolves a Dota 7.42a numeric hero ID (`m_nSelectedHeroID`) to a live [`HeroId`].
#[must_use]
pub fn hero_by_valve_id(id: i32) -> Option<HeroId> {
    hero_by_key(hero_key_from_valve_id(id)?)
}

/// Looks up the Dota 7.42a numeric hero ID (`HeroID`) for a hero key (`"npc_dota_hero_..."`).
#[must_use]
pub fn valve_id_from_hero_key(key: &str) -> Option<i32> {
    index().valve_hero_by_key.get(key).copied()
}

/// Looks up the Dota 7.42a numeric hero ID (`HeroID`) for a live [`HeroId`].
#[must_use]
pub fn valve_id_of_hero(id: HeroId) -> Option<i32> {
    valve_id_from_hero_key(hero_key(id)?)
}

/// Canonical Dota 7.42a key (`"item_..."`) for a live [`ItemId`].
#[must_use]
pub fn item_key(id: ItemId) -> Option<&'static str> {
    (!id.is_retired()).then(|| id.key()).flatten()
}

/// Exact lookup of a live [`ItemId`] by its canonical Dota key (`"item_..."`).
#[must_use]
pub fn item_by_key(key: &str) -> Option<ItemId> {
    ItemId::from_key(key).filter(|id| !id.is_retired())
}

/// Resolves a Dota 7.42a item key (`"item_..."`) including Source 2 aliases such as
/// `item_divine_regalia_broken`.
#[must_use]
pub fn item_by_valve_key(key: &str) -> Option<ItemId> {
    index().items_by_valve_key.get(key).copied()
}

/// Resolves an [`ItemId`] from an internal key (`item_*`), alias, or Source 2 class name
/// (`CDOTA_Item_*`).
#[must_use]
pub fn item_by_name(name: &str) -> Option<ItemId> {
    if let Some(id) = item_by_valve_key(name) {
        return Some(id);
    }
    if let Some(rest) = name.strip_prefix("CDOTA_Item_") {
        let mut key = String::with_capacity(5 + rest.len());
        key.push_str("item_");
        for ch in rest.chars() {
            key.push(ch.to_ascii_lowercase());
        }
        if let Some(id) = item_by_valve_key(&key) {
            return Some(id);
        }
        let snake_key = format!("item_{}", camel_to_snake(rest));
        if let Some(id) = item_by_valve_key(&snake_key) {
            return Some(id);
        }
    }
    None
}

/// Resolves a Dota 7.42a numeric item ID (from `PURCHASE_ITEM` or shop stock) to an [`ItemId`].
#[must_use]
pub fn item_by_valve_id(id: u32) -> Option<ItemId> {
    item_by_valve_key(item_key_from_valve_id(id)?)
}

/// Looks up the Dota 7.42a numeric item ID (`u32`) for an item key (`"item_..."`).
#[must_use]
pub fn valve_id_from_item_key(key: &str) -> Option<u32> {
    index().valve_item_by_key.get(key).copied()
}

/// Looks up the Dota 7.42a numeric item ID (`u32`) for a live [`ItemId`].
#[must_use]
pub fn valve_u32_of_item(id: ItemId) -> Option<u32> {
    valve_id_from_item_key(item_key(id)?)
}

/// Looks up the Dota 7.42a numeric item ID (`i32`, matching [`crate::Names::sold_as`]) for a live
/// [`ItemId`].
#[must_use]
pub fn valve_id_of_item(id: ItemId) -> Option<i32> {
    valve_u32_of_item(id).and_then(|raw| i32::try_from(raw).ok())
}

/// Canonical Dota 7.42a ability key for a live [`AbilityId`].
#[must_use]
pub fn ability_key(id: AbilityId) -> Option<&'static str> {
    (!id.is_retired()).then(|| id.key()).flatten()
}

/// Exact lookup of a live [`AbilityId`] by its canonical Dota key.
#[must_use]
pub fn ability_by_key(key: &str) -> Option<AbilityId> {
    AbilityId::from_key(key).filter(|id| !id.is_retired())
}

/// Resolves a Dota 7.42a runtime ability key, including [`ABILITY_KEY_ALIASES`] and
/// [`RENAMED_UNIT_SPELLS`].
#[must_use]
pub fn ability_by_valve_key(key: &str) -> Option<AbilityId> {
    index().abilities_by_valve_key.get(key).copied()
}

/// Canonical Dota 7.42a modifier key (`"modifier_..."`) for a live [`EffectId`].
#[must_use]
pub fn effect_key(id: EffectId) -> Option<&'static str> {
    (!id.is_retired()).then(|| id.key()).flatten()
}

/// Exact lookup of a live [`EffectId`] by its canonical modifier key.
#[must_use]
pub fn effect_by_key(key: &str) -> Option<EffectId> {
    EffectId::from_key(key).filter(|id| !id.is_retired())
}

/// Canonical Dota 7.42a unit key (`"npc_dota_neutral_..."`) for a live [`NeutralId`].
#[must_use]
pub fn neutral_key(id: NeutralId) -> Option<&'static str> {
    (!id.is_retired()).then(|| id.key()).flatten()
}

/// Exact lookup of a live [`NeutralId`] by its canonical unit key.
#[must_use]
pub fn neutral_by_key(key: &str) -> Option<NeutralId> {
    NeutralId::from_key(key).filter(|id| !id.is_retired())
}

/// Resolves a Dota 7.42a neutral unit key, including [`DOOM_SHARD_GOLEM`].
#[must_use]
pub fn neutral_by_valve_key(key: &str) -> Option<NeutralId> {
    if key == DOOM_SHARD_GOLEM {
        return neutral_by_key("npc_dota_neutral_mud_golem_split");
    }
    neutral_by_key(key)
}

/// Canonical Dota 7.42a lane creep unit key across all 24 team x kind x tier combinations.
///
/// The 18 melee, ranged, and siege keys come directly from [`dotaoss_data::creep_data`]; the 6
/// flagbearer keys are explicit Dota 7.42a (build 7029) unit keys because `creep_data` does not
/// carry separate flagbearer unit rows.
#[must_use]
pub const fn lane_creep_key(team: Team, kind: LaneCreepKind, tier: CreepTier) -> &'static str {
    let dire = match team {
        Team::Dire => true,
        Team::Radiant | Team::Neutral | Team::Demo => false,
    };
    let (normal, super_creep, mega) = match kind.kind() {
        UnitKind::CreepMelee => {
            if dire {
                (
                    creep_data::BADGUYS_MELEE.key,
                    creep_data::BADGUYS_MELEE_UPGRADED.key,
                    creep_data::BADGUYS_MELEE_UPGRADED_MEGA.key,
                )
            } else {
                (
                    creep_data::GOODGUYS_MELEE.key,
                    creep_data::GOODGUYS_MELEE_UPGRADED.key,
                    creep_data::GOODGUYS_MELEE_UPGRADED_MEGA.key,
                )
            }
        }
        UnitKind::CreepRanged => {
            if dire {
                (
                    creep_data::BADGUYS_RANGED.key,
                    creep_data::BADGUYS_RANGED_UPGRADED.key,
                    creep_data::BADGUYS_RANGED_UPGRADED_MEGA.key,
                )
            } else {
                (
                    creep_data::GOODGUYS_RANGED.key,
                    creep_data::GOODGUYS_RANGED_UPGRADED.key,
                    creep_data::GOODGUYS_RANGED_UPGRADED_MEGA.key,
                )
            }
        }
        UnitKind::CreepSiege => {
            if dire {
                (
                    creep_data::BADGUYS_SIEGE.key,
                    creep_data::BADGUYS_SIEGE_UPGRADED.key,
                    creep_data::BADGUYS_SIEGE_UPGRADED_MEGA.key,
                )
            } else {
                (
                    creep_data::GOODGUYS_SIEGE.key,
                    creep_data::GOODGUYS_SIEGE_UPGRADED.key,
                    creep_data::GOODGUYS_SIEGE_UPGRADED_MEGA.key,
                )
            }
        }
        UnitKind::CreepFlagbearer => {
            if dire {
                (
                    "npc_dota_creep_badguys_flagbearer",
                    "npc_dota_creep_badguys_flagbearer_upgraded",
                    "npc_dota_creep_badguys_flagbearer_upgraded_mega",
                )
            } else {
                (
                    "npc_dota_creep_goodguys_flagbearer",
                    "npc_dota_creep_goodguys_flagbearer_upgraded",
                    "npc_dota_creep_goodguys_flagbearer_upgraded_mega",
                )
            }
        }
        UnitKind::Hero
        | UnitKind::CreepNeutral
        | UnitKind::Tower
        | UnitKind::Ancient
        | UnitKind::Barracks
        | UnitKind::Fountain
        | UnitKind::Ward
        | UnitKind::Courier
        | UnitKind::Filler
        | UnitKind::Outpost
        | UnitKind::Watcher
        | UnitKind::Shrine
        | UnitKind::LotusPool
        | UnitKind::Roshan
        | UnitKind::Banner
        | UnitKind::TwinGate
        | UnitKind::Tormentor
        | UnitKind::WardSentry
        | UnitKind::WardCombat
        | UnitKind::CreepHero
        | UnitKind::Summon
        | UnitKind::TargetDummy => {
            // `LaneCreepKind` only constructs the 4 lane creep `UnitKind` variants above.
            panic!("LaneCreepKind validates its unit kind on construction")
        }
    };
    match tier {
        CreepTier::Normal => normal,
        CreepTier::Super => super_creep,
        CreepTier::Mega => mega,
    }
}

/// Dota 7.42a VScript team constant name for [`Team`].
#[must_use]
pub const fn dota_team_const(team: Team) -> &'static str {
    match team {
        Team::Radiant => "DOTA_TEAM_GOODGUYS",
        Team::Dire => "DOTA_TEAM_BADGUYS",
        Team::Neutral => "DOTA_TEAM_NEUTRALS",
        Team::Demo => "DOTA_TEAM_CUSTOM_1",
    }
}

/// Dota 7.42a VScript damage type constant name for [`DamageKind`].
#[must_use]
pub const fn dota_damage_type_const(kind: DamageKind) -> &'static str {
    match kind {
        DamageKind::Physical => "DAMAGE_TYPE_PHYSICAL",
        DamageKind::Magical => "DAMAGE_TYPE_MAGICAL",
        DamageKind::Pure => "DAMAGE_TYPE_PURE",
    }
}

/// Built-in Dota 7.42a modifier name verified safe with `AddNewModifier(caster, nil, name, {duration})`.
#[must_use]
pub const fn dota_control_modifier(kind: ControlKind) -> &'static str {
    match kind {
        ControlKind::Stun => "modifier_stunned",
        ControlKind::Root => "modifier_rooted",
        ControlKind::Disarm => "modifier_disarmed",
        ControlKind::Silence => "modifier_silence",
        ControlKind::Break => "modifier_silver_edge_debuff",
        ControlKind::Mute => "modifier_muted",
        ControlKind::Hex => "modifier_sheepstick_debuff",
        ControlKind::Ethereal => "modifier_ghost_state",
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use dotaoss_data::neutral_item_data::NEUTRAL_CRAFTING;
    use dotaoss_proto::UnitTemplateId;

    use super::*;

    #[test]
    fn all_128_heroes_round_trip_by_key_name_and_valve_id() {
        let live: Vec<HeroId> = HeroId::all().filter(|id| !id.is_retired()).collect();
        assert_eq!(live.len(), 128);
        for id in live {
            let key = hero_key(id).unwrap_or_else(|| panic!("missing key for {id:?}"));
            assert_eq!(hero_by_key(key), Some(id), "{key}");
            assert_eq!(hero_by_name(key), Some(id), "{key}");
            let vid = valve_id_of_hero(id).unwrap_or_else(|| panic!("missing valve id for {key}"));
            assert_eq!(hero_by_valve_id(vid), Some(id), "{key} ({vid})");
            assert_eq!(valve_id_from_hero_key(key), Some(vid), "{key}");
        }

        // VALVE_HERO_KEYS is strictly sorted with unique IDs/keys and zero dead entries.
        let mut seen_keys = BTreeSet::new();
        for pair in VALVE_HERO_KEYS.windows(2) {
            assert!(
                pair[0].0 < pair[1].0,
                "VALVE_HERO_KEYS unsorted: {:?} >= {:?}",
                pair[0],
                pair[1]
            );
        }
        for &(vid, key) in VALVE_HERO_KEYS {
            assert!(seen_keys.insert(key), "duplicate hero key {key}");
            if key == TARGET_DUMMY_KEY {
                assert_eq!(hero_by_valve_id(vid), None);
            } else {
                assert!(
                    hero_by_valve_id(vid).is_some(),
                    "dead VALVE_HERO_KEYS entry ({vid}, {key:?})"
                );
            }
        }

        // Every HERO_CLASS_ALIASES entry is non-redundant and resolves cleanly with zero dead entries.
        assert_eq!(HERO_CLASS_ALIASES.len(), 11);
        for &(alias, canonical) in HERO_CLASS_ALIASES {
            let suffix = canonical
                .strip_prefix("npc_dota_hero_")
                .expect("hero canonical prefix");
            assert_ne!(
                normalize_name(alias),
                normalize_name(suffix),
                "redundant HERO_CLASS_ALIASES entry ({alias:?}, {canonical:?})"
            );
            let expected = hero_by_key(canonical)
                .unwrap_or_else(|| panic!("dead HERO_CLASS_ALIASES canonical {canonical:?}"));
            assert_eq!(hero_by_name(alias), Some(expected), "alias {alias}");
            let class_name = format!("CDOTA_Unit_Hero_{alias}");
            assert_eq!(
                hero_by_name(&class_name),
                Some(expected),
                "class {class_name}"
            );
        }

        // Source 2 class suffixes that normalize directly to their key resolve without alias rows.
        for (class_name, canonical) in [
            ("CDOTA_Unit_Hero_AntiMage", "npc_dota_hero_antimage"),
            ("CDOTA_Unit_Hero_DoomBringer", "npc_dota_hero_doom_bringer"),
            ("CDOTA_Unit_Hero_QueenOfPain", "npc_dota_hero_queenofpain"),
            (
                "CDOTA_Unit_Hero_VengefulSpirit",
                "npc_dota_hero_vengefulspirit",
            ),
            ("CDOTA_Unit_Hero_Windrunner", "npc_dota_hero_windrunner"),
            ("CDOTA_Unit_Hero_Wisp", "npc_dota_hero_wisp"),
            ("CDOTA_Unit_Hero_Zuus", "npc_dota_hero_zuus"),
            ("CDOTA_Unit_Hero_Necrolyte", "npc_dota_hero_necrolyte"),
            ("CDOTA_Unit_Hero_Nevermore", "npc_dota_hero_nevermore"),
            ("CDOTA_Unit_Hero_Furion", "npc_dota_hero_furion"),
            ("CDOTA_Unit_Hero_Rattletrap", "npc_dota_hero_rattletrap"),
            ("CDOTA_Unit_Hero_Shredder", "npc_dota_hero_shredder"),
            (
                "CDOTA_Unit_Hero_SkeletonKing",
                "npc_dota_hero_skeleton_king",
            ),
            (
                "CDOTA_Unit_Hero_ObsidianDestroyer",
                "npc_dota_hero_obsidian_destroyer",
            ),
            (
                "CDOTA_Unit_Hero_AbyssalUnderlord",
                "npc_dota_hero_abyssal_underlord",
            ),
            ("CDOTA_Unit_Hero_LifeStealer", "npc_dota_hero_life_stealer"),
            ("CDOTA_Unit_Hero_Magnataur", "npc_dota_hero_magnataur"),
            ("CDOTA_Unit_Hero_Treant", "npc_dota_hero_treant"),
            ("CDOTA_Unit_Hero_Centaur", "npc_dota_hero_centaur"),
        ] {
            assert_eq!(
                hero_by_name(class_name),
                hero_by_key(canonical),
                "{class_name} -> {canonical}"
            );
        }
    }

    #[test]
    fn all_items_and_neutral_crafting_entries_round_trip_with_zero_dead_entries() {
        let mut live_count = 0usize;
        let mut retired_count = 0usize;
        for id in ItemId::all() {
            if id.is_retired() {
                retired_count += 1;
                assert_eq!(
                    item_key(id),
                    None,
                    "retired {id:?} must not expose live key"
                );
                if let Some(raw_key) = id.key() {
                    assert_eq!(item_by_key(raw_key), None, "retired {raw_key}");
                }
                continue;
            }
            live_count += 1;
            let key = item_key(id).unwrap_or_else(|| panic!("missing key for {id:?}"));
            assert_eq!(item_by_key(key), Some(id), "{key}");
            assert_eq!(item_by_valve_key(key), Some(id), "{key}");
            assert_eq!(item_by_name(key), Some(id), "{key}");
            let vid = valve_u32_of_item(id).unwrap_or_else(|| panic!("missing valve id for {key}"));
            assert_eq!(item_by_valve_id(vid), Some(id), "{key} ({vid})");
            assert_eq!(valve_id_of_item(id), Some(vid as i32), "{key}");
        }
        assert!(live_count >= 365, "unexpected live item count {live_count}");
        assert!(retired_count >= 2);

        // VALVE_ITEM_KEYS is strictly sorted with unique IDs/keys and zero dead entries.
        let mut seen_keys = BTreeSet::new();
        for pair in VALVE_ITEM_KEYS.windows(2) {
            assert!(
                pair[0].0 < pair[1].0,
                "VALVE_ITEM_KEYS unsorted: {:?} >= {:?}",
                pair[0],
                pair[1]
            );
        }
        for &(vid, key) in VALVE_ITEM_KEYS {
            assert!(seen_keys.insert(key), "duplicate item key {key}");
            assert!(
                item_by_valve_id(vid).is_some(),
                "dead VALVE_ITEM_KEYS entry ({vid}, {key:?})"
            );
        }

        // Every ITEM_KEY_ALIASES entry is present in VALVE_ITEM_KEYS and has a live target.
        for &(alias, canonical) in ITEM_KEY_ALIASES {
            assert!(
                VALVE_ITEM_KEYS.iter().any(|&(_, key)| key == alias),
                "ITEM_KEY_ALIASES entry ({alias:?} -> {canonical:?}) missing from VALVE_ITEM_KEYS"
            );
            assert!(
                item_by_key(canonical).is_some(),
                "dead ITEM_KEY_ALIASES canonical {canonical:?}"
            );
            assert!(item_by_valve_key(alias).is_some(), "alias {alias:?}");
        }

        // CamelCase Source 2 class names resolve cleanly.
        assert_eq!(
            item_by_name("CDOTA_Item_BlackKingBar"),
            item_by_key("item_black_king_bar")
        );
        assert_eq!(item_by_name("CDOTA_Item_BlinkDagger"), None);
        assert_eq!(item_by_name("CDOTA_Item_Blink"), Some(ItemId::BLINK_DAGGER));
        assert_eq!(
            item_by_name("item_divine_regalia_broken"),
            item_by_key("item_divine_regalia")
        );

        // Every neutral artifact and enchantment in NEUTRAL_CRAFTING has a live item key & Valve ID.
        for tier in NEUTRAL_CRAFTING.tiers {
            for pool in tier.artifact_pools {
                for artifact in pool.artifacts {
                    assert!(item_key(artifact.item).is_some());
                    assert!(valve_id_of_item(artifact.item).is_some());
                }
            }
            for group in [
                tier.enchantments.global,
                tier.enchantments.strength,
                tier.enchantments.agility,
                tier.enchantments.intelligence,
                tier.enchantments.universal,
            ] {
                for ench in group {
                    assert!(item_key(ench.item).is_some());
                    assert!(valve_id_of_item(ench.item).is_some());
                }
            }
        }
    }

    #[test]
    fn all_abilities_neutrals_and_effects_round_trip_with_zero_dead_entries() {
        // Abilities.
        let mut live_abilities = 0usize;
        for id in AbilityId::all() {
            if id.is_retired() {
                assert_eq!(ability_key(id), None);
                continue;
            }
            live_abilities += 1;
            let key = ability_key(id).unwrap_or_else(|| panic!("missing key for {id:?}"));
            assert_eq!(ability_by_key(key), Some(id), "{key}");
        }
        assert!(live_abilities >= 935);
        for &(alias, canonical) in ABILITY_KEY_ALIASES {
            let expected = ability_by_key(canonical)
                .unwrap_or_else(|| panic!("dead ABILITY_KEY_ALIASES canonical {canonical:?}"));
            assert_eq!(ability_by_valve_key(alias), Some(expected), "{alias}");
        }
        for &(renamed, held) in RENAMED_UNIT_SPELLS {
            let expected = ability_by_key(held)
                .unwrap_or_else(|| panic!("dead RENAMED_UNIT_SPELLS held {held:?}"));
            assert_eq!(ability_by_valve_key(renamed), Some(expected), "{renamed}");
        }

        // Neutrals.
        let live_neutrals: Vec<NeutralId> =
            NeutralId::all().filter(|id| !id.is_retired()).collect();
        assert_eq!(live_neutrals.len(), 61);
        for id in live_neutrals {
            let key = neutral_key(id).unwrap_or_else(|| panic!("missing key for {id:?}"));
            assert_eq!(neutral_by_key(key), Some(id), "{key}");
            assert_eq!(neutral_by_valve_key(key), Some(id), "{key}");
        }
        assert_eq!(
            neutral_by_valve_key(DOOM_SHARD_GOLEM),
            neutral_by_key("npc_dota_neutral_mud_golem_split")
        );

        // Effects & modifier aliases.
        let mut live_effects = 0usize;
        for id in EffectId::all() {
            if id.is_retired() {
                assert_eq!(effect_key(id), None);
                continue;
            }
            live_effects += 1;
            let key = effect_key(id).unwrap_or_else(|| panic!("missing key for {id:?}"));
            assert_eq!(effect_by_key(key), Some(id), "{key}");
        }
        assert!(live_effects >= 1_098);
        for &(alias, canonical) in EFFECT_KEY_ALIASES {
            assert_eq!(
                effect_by_key(alias),
                None,
                "EFFECT_KEY_ALIASES alias {alias:?} must not collide with a live canonical effect"
            );
            assert!(
                effect_by_key(canonical).is_some(),
                "dead EFFECT_KEY_ALIASES canonical {canonical:?}"
            );
        }
        for &namesake in NAMESAKE_MODIFIERS {
            assert!(
                effect_by_key(namesake).is_some(),
                "NAMESAKE_MODIFIERS entry {namesake:?} must refer to a registered effect key"
            );
        }
    }

    #[test]
    fn vscript_constants_and_all_24_lane_creep_keys_match_exact_dota_7029_strings() {
        assert_eq!(dota_team_const(Team::Radiant), "DOTA_TEAM_GOODGUYS");
        assert_eq!(dota_team_const(Team::Dire), "DOTA_TEAM_BADGUYS");
        assert_eq!(dota_team_const(Team::Neutral), "DOTA_TEAM_NEUTRALS");
        assert_eq!(dota_team_const(Team::Demo), "DOTA_TEAM_CUSTOM_1");

        assert_eq!(
            dota_damage_type_const(DamageKind::Physical),
            "DAMAGE_TYPE_PHYSICAL"
        );
        assert_eq!(
            dota_damage_type_const(DamageKind::Magical),
            "DAMAGE_TYPE_MAGICAL"
        );
        assert_eq!(dota_damage_type_const(DamageKind::Pure), "DAMAGE_TYPE_PURE");

        assert_eq!(dota_control_modifier(ControlKind::Stun), "modifier_stunned");
        assert_eq!(dota_control_modifier(ControlKind::Root), "modifier_rooted");
        assert_eq!(
            dota_control_modifier(ControlKind::Disarm),
            "modifier_disarmed"
        );
        assert_eq!(
            dota_control_modifier(ControlKind::Silence),
            "modifier_silence"
        );
        assert_eq!(
            dota_control_modifier(ControlKind::Break),
            "modifier_silver_edge_debuff"
        );
        assert_eq!(dota_control_modifier(ControlKind::Mute), "modifier_muted");
        assert_eq!(
            dota_control_modifier(ControlKind::Hex),
            "modifier_sheepstick_debuff"
        );
        assert_eq!(
            dota_control_modifier(ControlKind::Ethereal),
            "modifier_ghost_state"
        );

        let expected_lane_creeps = [
            (
                Team::Radiant,
                LaneCreepKind::MELEE,
                CreepTier::Normal,
                "npc_dota_creep_goodguys_melee",
            ),
            (
                Team::Radiant,
                LaneCreepKind::MELEE,
                CreepTier::Super,
                "npc_dota_creep_goodguys_melee_upgraded",
            ),
            (
                Team::Radiant,
                LaneCreepKind::MELEE,
                CreepTier::Mega,
                "npc_dota_creep_goodguys_melee_upgraded_mega",
            ),
            (
                Team::Dire,
                LaneCreepKind::MELEE,
                CreepTier::Normal,
                "npc_dota_creep_badguys_melee",
            ),
            (
                Team::Dire,
                LaneCreepKind::MELEE,
                CreepTier::Super,
                "npc_dota_creep_badguys_melee_upgraded",
            ),
            (
                Team::Dire,
                LaneCreepKind::MELEE,
                CreepTier::Mega,
                "npc_dota_creep_badguys_melee_upgraded_mega",
            ),
            (
                Team::Radiant,
                LaneCreepKind::RANGED,
                CreepTier::Normal,
                "npc_dota_creep_goodguys_ranged",
            ),
            (
                Team::Radiant,
                LaneCreepKind::RANGED,
                CreepTier::Super,
                "npc_dota_creep_goodguys_ranged_upgraded",
            ),
            (
                Team::Radiant,
                LaneCreepKind::RANGED,
                CreepTier::Mega,
                "npc_dota_creep_goodguys_ranged_upgraded_mega",
            ),
            (
                Team::Dire,
                LaneCreepKind::RANGED,
                CreepTier::Normal,
                "npc_dota_creep_badguys_ranged",
            ),
            (
                Team::Dire,
                LaneCreepKind::RANGED,
                CreepTier::Super,
                "npc_dota_creep_badguys_ranged_upgraded",
            ),
            (
                Team::Dire,
                LaneCreepKind::RANGED,
                CreepTier::Mega,
                "npc_dota_creep_badguys_ranged_upgraded_mega",
            ),
            (
                Team::Radiant,
                LaneCreepKind::SIEGE,
                CreepTier::Normal,
                "npc_dota_goodguys_siege",
            ),
            (
                Team::Radiant,
                LaneCreepKind::SIEGE,
                CreepTier::Super,
                "npc_dota_goodguys_siege_upgraded",
            ),
            (
                Team::Radiant,
                LaneCreepKind::SIEGE,
                CreepTier::Mega,
                "npc_dota_goodguys_siege_upgraded_mega",
            ),
            (
                Team::Dire,
                LaneCreepKind::SIEGE,
                CreepTier::Normal,
                "npc_dota_badguys_siege",
            ),
            (
                Team::Dire,
                LaneCreepKind::SIEGE,
                CreepTier::Super,
                "npc_dota_badguys_siege_upgraded",
            ),
            (
                Team::Dire,
                LaneCreepKind::SIEGE,
                CreepTier::Mega,
                "npc_dota_badguys_siege_upgraded_mega",
            ),
            (
                Team::Radiant,
                LaneCreepKind::FLAGBEARER,
                CreepTier::Normal,
                "npc_dota_creep_goodguys_flagbearer",
            ),
            (
                Team::Radiant,
                LaneCreepKind::FLAGBEARER,
                CreepTier::Super,
                "npc_dota_creep_goodguys_flagbearer_upgraded",
            ),
            (
                Team::Radiant,
                LaneCreepKind::FLAGBEARER,
                CreepTier::Mega,
                "npc_dota_creep_goodguys_flagbearer_upgraded_mega",
            ),
            (
                Team::Dire,
                LaneCreepKind::FLAGBEARER,
                CreepTier::Normal,
                "npc_dota_creep_badguys_flagbearer",
            ),
            (
                Team::Dire,
                LaneCreepKind::FLAGBEARER,
                CreepTier::Super,
                "npc_dota_creep_badguys_flagbearer_upgraded",
            ),
            (
                Team::Dire,
                LaneCreepKind::FLAGBEARER,
                CreepTier::Mega,
                "npc_dota_creep_badguys_flagbearer_upgraded_mega",
            ),
        ];
        assert_eq!(expected_lane_creeps.len(), 24);
        let mut seen = BTreeSet::new();
        for (team, kind, tier, expected) in expected_lane_creeps {
            let actual = lane_creep_key(team, kind, tier);
            assert_eq!(actual, expected, "{team:?} {kind:?} {tier:?}");
            assert!(seen.insert(actual), "duplicate lane creep key {actual}");
            assert!(
                UnitTemplateId::from_key(actual).is_some_and(|id| !id.is_retired()),
                "lane creep key {actual:?} missing from live UnitTemplateId registry"
            );
        }
        assert_eq!(
            lane_creep_key(Team::Neutral, LaneCreepKind::MELEE, CreepTier::Normal),
            "npc_dota_creep_goodguys_melee"
        );
        assert_eq!(
            lane_creep_key(Team::Demo, LaneCreepKind::RANGED, CreepTier::Mega),
            "npc_dota_creep_goodguys_ranged_upgraded_mega"
        );
    }
}
