//! Lookup tables from Dota 2 internal names/classes/numeric IDs to `dotaoss_core` IDs.

use std::sync::OnceLock;

use dotaoss_proto::{AbilityId, EffectId, HeroId, ItemId, NeutralId};
use rustc_hash::FxHashMap;

use crate::valve_heroes::hero_key_from_valve_id;
use crate::valve_items::item_key_from_valve_id;

pub(crate) const DOOM_SHARD_GOLEM: &str = "npc_dota_neutral_mud_golem_split_doom";

/// Cached read-only lookup index built once from `dotaoss_core` static tables.
pub(crate) struct CatalogueIndex {
    pub heroes_by_key: FxHashMap<&'static str, HeroId>,
    pub heroes_by_norm: FxHashMap<String, HeroId>,
    pub items_by_key: FxHashMap<&'static str, ItemId>,
    pub abilities_by_key: FxHashMap<&'static str, AbilityId>,
    pub effects_by_key: FxHashMap<&'static str, EffectId>,
    /// Those no view tells of.
    pub hidden_effects_by_key: FxHashMap<&'static str, EffectId>,
    pub neutrals_by_key: FxHashMap<&'static str, NeutralId>,
}

/// Returns the singleton lookup index.
pub(crate) fn catalogue() -> &'static CatalogueIndex {
    static IDX: OnceLock<CatalogueIndex> = OnceLock::new();
    IDX.get_or_init(CatalogueIndex::build)
}

impl CatalogueIndex {
    fn build() -> Self {
        let mut heroes_by_key = FxHashMap::default();
        let mut heroes_by_norm = FxHashMap::default();
        for hero in &dotaoss_core::HEROES {
            heroes_by_key.insert(hero.key, hero.id);
            if let Some(short) = hero.key.strip_prefix("npc_dota_hero_") {
                heroes_by_norm.insert(normalize_name(short), hero.id);
            }
        }
        // Source 2 class name exceptions where `CDOTA_Unit_Hero_<X>` differs from `npc_dota_hero_<Y>`.
        for &(alias, key) in HERO_CLASS_ALIASES {
            if let Some(&id) = heroes_by_key.get(key) {
                heroes_by_norm.insert(normalize_name(alias), id);
            }
        }

        let mut items_by_key = FxHashMap::default();
        for item in &dotaoss_core::ITEMS {
            if !item.retired {
                items_by_key.insert(item.key, item.id);
            }
        }
        for &(alias, canonical) in ITEM_KEY_ALIASES {
            if let Some(&id) = items_by_key.get(canonical) {
                items_by_key.entry(alias).or_insert(id);
            }
        }

        let mut abilities_by_key = FxHashMap::default();
        for ability in &dotaoss_core::ABILITIES {
            if !ability.key.is_empty() {
                abilities_by_key.insert(ability.key, ability.id);
            }
        }
        for (id, key) in dotaoss_core::REPLAY_ABILITY_IDS {
            abilities_by_key.insert(key, id);
        }
        for &(alias, canonical) in ABILITY_KEY_ALIASES {
            if let Some(&id) = abilities_by_key.get(canonical) {
                abilities_by_key.entry(alias).or_insert(id);
            }
        }
        for &(renamed, held) in RENAMED_UNIT_SPELLS {
            if let Some(&id) = abilities_by_key.get(held) {
                abilities_by_key.insert(renamed, id);
            }
        }

        let mut effects_by_key = FxHashMap::default();
        let mut hidden_effects_by_key = FxHashMap::default();
        for effect in dotaoss_core::EFFECTS.iter().filter(|def| !def.retired) {
            let by_key = if effect.hidden {
                &mut hidden_effects_by_key
            } else {
                &mut effects_by_key
            };
            by_key.insert(effect.key, effect.id);
        }
        for &(alias, canonical) in EFFECT_KEY_ALIASES {
            if let Some(&id) = effects_by_key.get(canonical) {
                effects_by_key.entry(alias).or_insert(id);
            }
        }
        for namesake in NAMESAKE_MODIFIERS {
            effects_by_key.remove(namesake);
            hidden_effects_by_key.remove(namesake);
        }

        let mut neutrals_by_key = FxHashMap::default();
        for neutral in &dotaoss_core::NEUTRALS {
            neutrals_by_key.insert(neutral.unit, neutral.kind.id());
        }
        neutrals_by_key.insert(
            DOOM_SHARD_GOLEM,
            dotaoss_core::NeutralKind::MudGolemSplit.id(),
        );

        Self {
            heroes_by_key,
            heroes_by_norm,
            items_by_key,
            abilities_by_key,
            effects_by_key,
            hidden_effects_by_key,
            neutrals_by_key,
        }
    }

    /// Resolves a Dota 7.42a numeric hero ID (`m_nSelectedHeroID`) to a [`HeroId`].
    pub(crate) fn hero_by_valve_id(&self, id: i32) -> Option<HeroId> {
        let key = hero_key_from_valve_id(id)?;
        self.heroes_by_key.get(key).copied()
    }

    /// Resolves a hero from an internal key (`npc_dota_hero_*`) or Source 2 class name
    /// (`CDOTA_Unit_Hero_*`).
    pub(crate) fn hero_by_name(&self, name: &str) -> Option<HeroId> {
        if let Some(&id) = self.heroes_by_key.get(name) {
            return Some(id);
        }
        let stripped = name
            .strip_prefix("CDOTA_Unit_Hero_")
            .or_else(|| name.strip_prefix("npc_dota_hero_"))
            .unwrap_or(name);
        self.heroes_by_norm.get(&normalize_name(stripped)).copied()
    }

    /// Resolves a Dota 7.42a numeric item ID to an [`ItemId`].
    pub(crate) fn item_by_valve_id(&self, id: u32) -> Option<ItemId> {
        let key = item_key_from_valve_id(id)?;
        self.items_by_key.get(key).copied()
    }

    /// Resolves an item by exact internal key (`item_*`).
    pub(crate) fn item_by_key(&self, key: &str) -> Option<ItemId> {
        self.items_by_key.get(key).copied()
    }

    /// Resolves an item from an internal key (`item_*`) or Source 2 class name (`CDOTA_Item_*`).
    pub(crate) fn item_by_name(&self, name: &str) -> Option<ItemId> {
        if let Some(&id) = self.items_by_key.get(name) {
            return Some(id);
        }
        if let Some(rest) = name.strip_prefix("CDOTA_Item_") {
            let mut key = String::with_capacity(5 + rest.len());
            key.push_str("item_");
            for ch in rest.chars() {
                key.push(ch.to_ascii_lowercase());
            }
            if let Some(&id) = self.items_by_key.get(key.as_str()) {
                return Some(id);
            }
            // CamelCase fallback: CDOTA_Item_BlackKingBar -> item_black_king_bar
            let snake = camel_to_snake(rest);
            let snake_key = format!("item_{snake}");
            if let Some(&id) = self.items_by_key.get(snake_key.as_str()) {
                return Some(id);
            }
        }
        None
    }

    /// Resolves an ability by internal key (`axe_berserkers_call`).
    pub(crate) fn ability_by_key(&self, key: &str) -> Option<AbilityId> {
        self.abilities_by_key.get(key).copied()
    }

    /// Resolves a visible non-retired modifier key (`modifier_*`) to an [`EffectId`].
    pub(crate) fn effect_by_key(&self, key: &str) -> Option<EffectId> {
        self.effects_by_key.get(key).copied()
    }

    /// Resolves a neutral unit name (`npc_dota_neutral_*`) to a [`NeutralId`].
    pub(crate) fn neutral_by_key(&self, key: &str) -> Option<NeutralId> {
        self.neutrals_by_key.get(key).copied()
    }
}

#[cfg(test)]
mod active_ability_tests {
    #[test]
    fn active_sub_abilities_resolve_to_distinct_wire_v2_ids() {
        let catalogue = super::catalogue();
        let mut seen = std::collections::BTreeSet::new();
        for key in [
            "brewmaster_fire_pull",
            "grimstroke_return",
            "jakiro_ice_path_detonate",
            "sniper_take_aim_stop",
            "templar_assassin_self_trap",
            "chen_martyrdom",
            "elder_titan_echo_stomp_spirit",
            "necronomicon_archer_purge",
        ] {
            let id = catalogue
                .ability_by_key(key)
                .unwrap_or_else(|| panic!("missing {key}"));
            assert!(seen.insert(id), "{key} must have a distinct identity");
        }
    }

    #[test]
    fn a_renamed_neutral_spell_is_the_one_its_creep_holds() {
        let catalogue = super::catalogue();
        for (creep, spell) in [
            ("npc_dota_neutral_black_dragon", "black_dragon_fireball"),
            ("npc_dota_neutral_kobold_tunneler", "kobold_disarm"),
            (
                "npc_dota_neutral_warpine_raider",
                "warpine_raider_seed_shot",
            ),
            (
                "npc_dota_neutral_odobenus_frostmage",
                "warpine_raider_seed_shot",
            ),
        ] {
            let id = catalogue
                .ability_by_key(spell)
                .unwrap_or_else(|| panic!("missing {spell}"));
            let held = dotaoss_core::NEUTRALS
                .iter()
                .find(|neutral| neutral.unit == creep)
                .unwrap_or_else(|| panic!("missing {creep}"));
            assert!(
                held.abilities.iter().any(|spell| spell.id() == id),
                "{creep} holds {spell}"
            );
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

/// Source 2 entity class suffixes that do not normalize directly to their `npc_dota_hero_*` key.
const HERO_CLASS_ALIASES: &[(&str, &str)] = &[
    ("AntiMage", "npc_dota_hero_antimage"),
    ("DoomBringer", "npc_dota_hero_doom_bringer"),
    ("QueenOfPain", "npc_dota_hero_queenofpain"),
    ("VengefulSpirit", "npc_dota_hero_vengefulspirit"),
    ("Windrunner", "npc_dota_hero_windrunner"),
    ("Wisp", "npc_dota_hero_wisp"),
    ("Zuus", "npc_dota_hero_zuus"),
    ("Zeus", "npc_dota_hero_zuus"),
    ("Necrolyte", "npc_dota_hero_necrolyte"),
    ("Nevermore", "npc_dota_hero_nevermore"),
    ("ShadowFiend", "npc_dota_hero_nevermore"),
    ("Furion", "npc_dota_hero_furion"),
    ("NaturesProphet", "npc_dota_hero_furion"),
    ("Rattletrap", "npc_dota_hero_rattletrap"),
    ("Clockwerk", "npc_dota_hero_rattletrap"),
    ("Shredder", "npc_dota_hero_shredder"),
    ("Timbersaw", "npc_dota_hero_shredder"),
    ("SkeletonKing", "npc_dota_hero_skeleton_king"),
    ("WraithKing", "npc_dota_hero_skeleton_king"),
    ("ObsidianDestroyer", "npc_dota_hero_obsidian_destroyer"),
    ("OutworldDestroyer", "npc_dota_hero_obsidian_destroyer"),
    ("AbyssalUnderlord", "npc_dota_hero_abyssal_underlord"),
    ("Underlord", "npc_dota_hero_abyssal_underlord"),
    ("LifeStealer", "npc_dota_hero_life_stealer"),
    ("Lifestealer", "npc_dota_hero_life_stealer"),
    ("Magnataur", "npc_dota_hero_magnataur"),
    ("Magnus", "npc_dota_hero_magnataur"),
    ("Treant", "npc_dota_hero_treant"),
    ("TreantProtector", "npc_dota_hero_treant"),
    ("Centaur", "npc_dota_hero_centaur"),
    ("CentaurWarrunner", "npc_dota_hero_centaur"),
];

/// Source 2 item keys that correspond to an active canonical `dotaoss_core::ITEMS` entry.
const ITEM_KEY_ALIASES: &[(&str, &str)] = &[
    ("item_divine_regalia_broken", "item_divine_regalia"),
    ("item_foragers_mana", "item_foragers_kit"),
    ("item_foragers_health", "item_foragers_kit"),
    ("item_foragers_stats", "item_foragers_kit"),
];

/// Source 2 ability keys that alias a canonical `dotaoss_core::ABILITIES` entry.
/// Note: 7.42a courier abilities (`courier_go_to_secretshop`, `courier_autodeliver`,
/// `courier_take_stash_and_transfer_items`, `courier_return_stash_items`,
/// `courier_transfer_items_to_other_player`) are canonical `dotaoss_core::ABILITIES` entries.
const ABILITY_KEY_ALIASES: &[(&str, &str)] = &[
    ("kez_falcon_rush_ad", "kez_falcon_rush"),
    ("kez_shodo_sai_ad", "kez_shodo_sai"),
];

/// Spells of units by the name Dota calls them and the one DotaOSS's units hold them under. Dota
/// has put new neutral spells under the names of those they replaced, which DotaOSS keeps apart as
/// retired spells nothing can cast.
const RENAMED_UNIT_SPELLS: &[(&str, &str)] = &[
    ("black_dragon_fireball", "bota_black_dragon_searing_swoop"),
    ("kobold_disarm", "bota_kobold_steal_weapon"),
    ("warpine_raider_seed_shot", "bota_odobenus_snowball_shot"),
    // A Psionic Trap springs itself by the button that its owner springs one with.
    ("templar_assassin_self_trap", "templar_assassin_trap"),
];

/// Modifiers of an effect's name that are not what the server wears by that name.
const NAMESAKE_MODIFIERS: &[&str] = &[
    // The passive itself, worn for good. The server wears the effect only while it holds.
    "modifier_mars_dauntless",
    // The count of the stacks. The server wears each stack for itself and counts none.
    "modifier_skywrath_mage_shard_bonus_counter",
    // What spreads the aura, on Chen for good. The server names what the aura gives by it.
    "modifier_chen_divine_favor_aura",
    // What keeps Dawnbreaker still as she aims. The server stuns whom she lands on by this name.
    "modifier_dawnbreaker_solar_guardian_disable",
    // What draws a Twin Gate, on both of them for good. The server's glow only during a warp.
    "modifier_twin_gate_fx",
];

/// Source 2 modifier keys whose Dota 7.42a runtime names differ from `dotaoss_core::EFFECTS` keys.
const EFFECT_KEY_ALIASES: &[(&str, &str)] = &[
    (
        "modifier_alchemist_scepter_bonus_damage",
        "modifier_alchemist_scepter_synth",
    ),
    // What lies on Faceless Void in his Chronosphere.
    (
        "modifier_faceless_void_chronosphere_speed",
        "modifier_faceless_void_chronosphere_selfbuff",
    ),
    // He walks through trees before he hides by one. The server wears one effect for both.
    (
        "modifier_treant_natures_guise_tree_walking",
        "modifier_treant_natures_guise_invis",
    ),
    // The server wears one for each orb learned, however many of it circle him.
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
    // Dauntless refreshes this for half a second at a time while enemy heroes outnumber Mars
    // nearby, the span the server wears `MARS_DAUNTLESS` for.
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
    // The charm heals as the salve does.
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
    // Radigull Eggstremism silence (`dotaoss_server::World::detonate_radigull_egg` -> `EffectId::SILENCED`).
    ("modifier_radigull_eggstremism_slow", "modifier_silence"),
    // Brewmaster Cinder Brew fear talent (`dotaoss_server::World::cinder_brew_fear` -> `EffectId::FEARED`)
    // and generic Source 2 fear modifier.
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
    // The Shard's roar hastens allies with an effect of its own in Dota.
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
    // Leshrac Aghs Nihilism ethereal debuff (`EffectId::LESHRAC_NIHILISM_DEBUFF`).
    (
        "modifier_leshrac_decrepify",
        "modifier_leshrac_greater_lightning_storm_debuff",
    ),
];

/// Whether an effect takes its wearer's health for as long as it lies on it, as the server has it.
pub(crate) fn wears_health_down(effect: EffectId) -> bool {
    use EffectId as E;
    matches!(
        effect,
        E::ARCANE_CURSE
            | E::ARCTIC_BURN_SLOW
            | E::BANE_ENFEEBLE
            | E::BATTLE_HUNGER
            | E::BLOODSLINGER_DEBUFF
            | E::BLOOD_GRENADE
            | E::BRAMBLE_MAZE_ROOT
            | E::CELESTIAL_HAMMER_BURN
            | E::CHAOS_METEOR_BURN
            | E::COLD_FEET
            | E::CORROSIVE_BREATH_DOT
            | E::CRIPPLING_FEAR
            | E::CURSE_OF_AVERNUS_DEBUFF
            | E::CURSE_OF_THE_FOREST
            | E::DARK_SEER_ION_SHELL
            | E::DARK_SEER_SURGE_TRAIL
            | E::DEVASTATOR_SLOW
            | E::DISMEMBERED
            | E::DOOM
            | E::DUAL_BREATH_BURN
            | E::FIREBALL_BURN
            | E::FIRESTORM_BURN
            | E::FIRE_SPIRIT_BURN
            | E::FLAMEBREAK_BURN
            | E::FLAMETHROWER_DAMAGE
            | E::FROSTBITE
            | E::GORGON_GRASP_ROOT
            | E::HOODWINK_BUSHWHACK_TRAP
            | E::HYDRAS_BREATH_POISON
            | E::ICARUS_DIVE_BURN
            | E::ICE_BLAST
            | E::ICE_SHAMAN_INCENDIARY_BOMB
            | E::ICE_VORTEX
            | E::INFERNAL_BLADE_BURN
            | E::INFEST_DOT
            | E::JIDI_POLLEN_BAG
            | E::LARGO_CROAK_OF_GENIUS_DEBUFF
            | E::LICH_FROST_SHIELD
            | E::LINA_SLOW_BURN
            | E::LIQUID_FIRE_BURN
            | E::LIQUID_ICE_DEBUFF
            | E::LONE_DRUID_ENTANGLED
            | E::LYCAN_WOLF_CRIPPLE
            | E::MACROPYRE_BURN
            | E::MAGE_SLAYER_DEBUFF
            | E::MALEDICT
            | E::MARS_SPEAR_BURN
            | E::METEOR_HAMMER_BURN
            | E::MORTAL_STRIKE_CURSE
            | E::OGRE_IGNITE
            | E::OVERGROWTH
            | E::OVERWHELMING_BLINK
            | E::POISON_TOUCH
            | E::PSIONIC_TRAP_SLOW
            | E::QOP_SHADOW_STRIKE
            | E::QOP_SONIC_WAVE_DAMAGE
            | E::RADIANCE_DEBUFF
            | E::RINGMASTER_IMPALEMENT_BLEED
            | E::ROT
            | E::SEARING_CHAINS
            | E::SMOLDERING_RESIN
            | E::SNAPFIRE_MAGMA_BURN_SLOW
            | E::SPIRIT_VESSEL_DAMAGE
            | E::STARFORGE_FROSTFIRE_BURN
            | E::STICKY_SNARE_ROOT
            | E::THUNDER_STRIKE
            | E::TIME_DILATION_SLOW
            | E::TUSK_ICE_SHARDS_SLOW
            | E::URN_DAMAGE
            | E::VENOMANCER_NOXIOUS_PLAGUE_CONTAGIOUS
            | E::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY
            | E::VENOMANCER_POISON_STING
            | E::VENOMANCER_POISON_STING_WARD
            | E::VENOMANCER_SNAKEBITE
            | E::VENOMANCER_VENOMOUS_GALE
            | E::VIPER_CORROSIVE_SKIN_SLOW
            | E::VIPER_NETHERTOXIN
            | E::VIPER_POISON_ATTACK_SLOW
            | E::VIPER_STRIKE_SLOW
            | E::WITCH_BLADE_SLOW
            | E::WRAITHFIRE_BLAST_DOT
            | E::ZEUS_HEAVENLY_JUMP
    ) || dotaoss_core::effect_def(effect).is_some_and(|def| {
        matches!(
            def.key,
            "modifier_gnoll_assassin_envenomed_weapon_poison"
                | "modifier_spawnlord_master_freeze_root"
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_takes_health_as_it_lies_counts_as_wearing_down() {
        for burn in [
            EffectId::QOP_SHADOW_STRIKE,
            EffectId::URN_DAMAGE,
            EffectId::ROT,
            EffectId::MALEDICT,
        ] {
            assert!(wears_health_down(burn), "{burn:?}");
        }
        // Whoever deals the poison is not poisoned, and one slowed by it alone loses nothing.
        for other in [EffectId::STUNNED, EffectId::ORB_OF_CORROSION_DEBUFF] {
            assert!(!wears_health_down(other), "{other:?}");
        }
    }

    #[test]
    fn a_trap_springs_itself_by_the_button_the_server_gives_it() {
        assert_eq!(
            catalogue().ability_by_key("templar_assassin_self_trap"),
            Some(AbilityId::PSIONIC_TRAP_SPRING)
        );
    }

    #[test]
    fn effects_that_dota_names_otherwise_are_known_by_its_name() {
        for (name, effect) in [
            ("modifier_undying_bite_zombie", EffectId::UNDYING_BITE),
            ("modifier_meepo_fling_held", EffectId::FLING_CARRIED),
            ("modifier_meepo_fling_held_caster", EffectId::FLING_CARRIER),
            ("modifier_meepo_fling_slow", EffectId::FLING_SLOW),
            (
                "modifier_tiny_toss_land_debuff",
                EffectId::TINY_GROW_LAND_SLOW,
            ),
            (
                "modifier_hoodwink_hunters_mark",
                EffectId::HOODWINK_BOOMERANG_MARK,
            ),
            (
                "modifier_naga_siren_mirror_image",
                EffectId::MIRROR_IMAGE_INVULN,
            ),
            (
                "modifier_drow_ranger_glacier_hilltop",
                EffectId::GLACIER_HILLTOP,
            ),
            (
                "modifier_grimstroke_scepter_buff",
                EffectId::DARK_PORTRAIT_BUFF,
            ),
            (
                "modifier_earth_spirit_magnetize_hero_self_buff",
                EffectId::EARTH_SPIRIT_MAGNETIZE_SELF,
            ),
            (
                "modifier_mars_arena_of_blood_buff",
                EffectId::MARS_ARENA_REGEN,
            ),
            (
                "modifier_elder_titan_echo_stomp_magic_immune",
                EffectId::ANCESTRAL_SPIRIT_IMMUNITY,
            ),
            (
                "modifier_minotaur_horn_immune",
                dotaoss_core::ITEM_DEBUFF_IMMUNITY_EFFECT,
            ),
            ("modifier_invoker_cold_snap_freeze", EffectId::STUNNED),
            ("modifier_pangolier_swashbuckle_stunned", EffectId::STUNNED),
            ("modifier_dark_troll_warlord_ensnare", EffectId::ROOTED),
            (
                "modifier_dawnbreaker_solar_guardian_landing_stun",
                EffectId::SOLAR_GUARDIAN_STUN,
            ),
            (
                "modifier_bristleback_active_conical_quill_spray",
                EffectId::BRISTLEBACK_ACTIVE,
            ),
            ("modifier_chen_divine_favor", EffectId::DIVINE_FAVOR_AURA),
            (
                "modifier_chen_divine_favor_teleport",
                EffectId::HOLY_PERSUASION_TELEPORT,
            ),
            (
                "modifier_enchantress_enchant_controlled",
                EffectId::ENCHANT_DOMINATE,
            ),
            (
                "modifier_keeper_of_the_light_will_o_wisp_aura",
                EffectId::WILL_O_WISP_BEACON,
            ),
            (
                "modifier_leshrac_decrepify_aura",
                EffectId::LESHRAC_NIHILISM,
            ),
            (
                "modifier_item_royale_with_cheese",
                EffectId::ROYALE_WITH_CHEESE_SHIELD,
            ),
            ("modifier_item_harpoon_slow", EffectId::ECHO_SABRE_SLOW),
            (
                "modifier_item_fallen_sky_burn",
                EffectId::METEOR_HAMMER_BURN,
            ),
            ("modifier_item_polliwog_charm_buff", EffectId::MENDING),
        ] {
            assert_eq!(catalogue().effect_by_key(name), Some(effect), "{name}");
        }
    }

    #[test]
    fn catalogue_aliases_never_clobber_canonical_effects_and_map_742a_combat_modifiers() {
        let cat = catalogue();
        // Canonical dotaoss_core::EFFECTS keys must never be overwritten by EFFECT_KEY_ALIASES.
        assert_eq!(
            cat.effect_by_key("modifier_largo_amphibian_rhapsody_self"),
            Some(EffectId::LARGO_AMPHIBIAN_RHAPSODY),
            "modifier_largo_amphibian_rhapsody_self must map to LARGO_AMPHIBIAN_RHAPSODY, not ambient aura"
        );
        let shiv_canonical = dotaoss_core::EFFECTS
            .iter()
            .find(|e| e.key == "modifier_slark_saltwater_shiv_effect")
            .expect("canonical saltwater shiv effect")
            .id;
        assert_eq!(
            cat.effect_by_key("modifier_slark_saltwater_shiv_effect"),
            Some(shiv_canonical)
        );
        // Verified Dota 7.42a combat modifier aliases.
        assert_eq!(
            cat.effect_by_key("modifier_dazzle_nothl_projection_soul_clone"),
            Some(EffectId::NOTHL_PROJECTION_SOUL)
        );
        assert_eq!(
            cat.effect_by_key("modifier_slark_depth_shroud"),
            Some(EffectId::SHADOW_DANCE)
        );
        assert_eq!(
            cat.effect_by_key("modifier_miniboss_radiance_debuff"),
            cat.effect_by_key("modifier_item_radiance_debuff")
        );
    }

    #[test]
    fn a_modifier_that_only_shares_an_effects_name_is_told_as_nothing() {
        for name in [
            "modifier_chen_divine_favor_aura",
            "modifier_dawnbreaker_solar_guardian_disable",
            "modifier_elder_titan_ancestral_spirit_invincibility",
        ] {
            assert_eq!(catalogue().effect_by_key(name), None, "{name}");
        }
    }

    #[test]
    fn no_alias_is_an_effects_own_name() {
        for &(alias, _) in EFFECT_KEY_ALIASES {
            let mut live = dotaoss_core::EFFECTS.iter().filter(|row| !row.retired);
            assert!(!live.any(|row| row.key == alias), "{alias}");
        }
    }

    #[test]
    fn every_effect_alias_leads_to_an_effect() {
        for &(alias, key) in EFFECT_KEY_ALIASES {
            let mut live = dotaoss_core::EFFECTS.iter().filter(|row| !row.retired);
            assert!(live.any(|row| row.key == key), "{alias} -> {key}");
        }
    }

    #[test]
    fn dauntless_shows_while_its_effect_modifier_lasts_and_not_for_the_passive() {
        let cat = catalogue();
        assert_eq!(
            cat.effect_by_key("modifier_mars_dauntless_effect"),
            Some(EffectId::MARS_DAUNTLESS)
        );
        assert_eq!(cat.effect_by_key("modifier_mars_dauntless"), None);
    }

    #[test]
    fn every_item_key_alias_is_present_in_valve_item_keys() {
        for &(alias, canonical) in ITEM_KEY_ALIASES {
            assert!(
                crate::valve_items::VALVE_ITEM_KEYS
                    .iter()
                    .any(|&(_, key)| key == alias),
                "ITEM_KEY_ALIASES entry ({alias:?} -> {canonical:?}) is missing from \
                 VALVE_ITEM_KEYS; add it to EXTRA_DEM_ITEM_KEYS in tools/import_items/src/dem_tables.rs"
            );
        }
    }
}
