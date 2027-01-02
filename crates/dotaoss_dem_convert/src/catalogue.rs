//! Replay lookup facade delegating Valve <-> `dotaoss` name and numeric ID resolution to
//! `dotaoss_bridge`, while retaining replay-specific visible/hidden `dotaoss_core::EFFECTS`
//! separation and damage-over-time classification.

use std::sync::OnceLock;

use dotaoss_proto::{AbilityId, EffectId, HeroId, ItemId, NeutralId};
use rustc_hash::FxHashMap;

pub(crate) use dotaoss_bridge::DOOM_SHARD_GOLEM;

/// Cached read-only replay lookup index.
///
/// Hero, item, ability, and neutral name/ID lookups delegate directly to [`dotaoss_bridge`];
/// `effects_by_key` and `hidden_effects_by_key` partition [`dotaoss_core::EFFECTS`] by visibility
/// using [`dotaoss_bridge::EFFECT_KEY_ALIASES`] and [`dotaoss_bridge::NAMESAKE_MODIFIERS`].
pub(crate) struct CatalogueIndex {
    pub effects_by_key: FxHashMap<&'static str, EffectId>,
    /// Those no view tells of.
    pub hidden_effects_by_key: FxHashMap<&'static str, EffectId>,
}

/// Returns the singleton lookup index.
pub(crate) fn catalogue() -> &'static CatalogueIndex {
    static IDX: OnceLock<CatalogueIndex> = OnceLock::new();
    IDX.get_or_init(CatalogueIndex::build)
}

impl CatalogueIndex {
    fn build() -> Self {
        let mut effects_by_key = FxHashMap::default();
        let mut hidden_effects_by_key = FxHashMap::default();
        for effect in dotaoss_core::EFFECTS.iter().filter(|def| !def.retired) {
            let by_key = if effect.hidden && !effect.shown_in_world {
                &mut hidden_effects_by_key
            } else {
                &mut effects_by_key
            };
            by_key.insert(effect.key, effect.id);
        }
        for &(alias, canonical) in dotaoss_bridge::EFFECT_KEY_ALIASES {
            if let Some(&id) = effects_by_key.get(canonical) {
                effects_by_key.entry(alias).or_insert(id);
            }
        }
        for &namesake in dotaoss_bridge::NAMESAKE_MODIFIERS {
            effects_by_key.remove(namesake);
            hidden_effects_by_key.remove(namesake);
        }

        Self {
            effects_by_key,
            hidden_effects_by_key,
        }
    }

    /// Resolves a Dota 7.42a numeric hero ID (`m_nSelectedHeroID`) to a [`HeroId`].
    pub(crate) fn hero_by_valve_id(&self, id: i32) -> Option<HeroId> {
        dotaoss_bridge::hero_by_valve_id(id)
    }

    /// Resolves a hero from an internal key (`npc_dota_hero_*`) or Source 2 class name
    /// (`CDOTA_Unit_Hero_*`).
    pub(crate) fn hero_by_name(&self, name: &str) -> Option<HeroId> {
        dotaoss_bridge::hero_by_name(name)
    }

    /// Resolves a Dota 7.42a numeric item ID to an [`ItemId`].
    pub(crate) fn item_by_valve_id(&self, id: u32) -> Option<ItemId> {
        dotaoss_bridge::item_by_valve_id(id)
    }

    /// Resolves an item by internal key (`item_*`), including Source 2 aliases.
    pub(crate) fn item_by_key(&self, key: &str) -> Option<ItemId> {
        dotaoss_bridge::item_by_valve_key(key)
    }

    /// Resolves an item from an internal key (`item_*`) or Source 2 class name (`CDOTA_Item_*`).
    pub(crate) fn item_by_name(&self, name: &str) -> Option<ItemId> {
        dotaoss_bridge::item_by_name(name)
    }

    /// Resolves an ability by internal key (`axe_berserkers_call`), including replay aliases.
    pub(crate) fn ability_by_key(&self, key: &str) -> Option<AbilityId> {
        dotaoss_bridge::ability_by_valve_key(key)
    }

    /// Resolves a visible non-retired modifier key (`modifier_*`) to an [`EffectId`].
    pub(crate) fn effect_by_key(&self, key: &str) -> Option<EffectId> {
        self.effects_by_key.get(key).copied()
    }

    /// Resolves a neutral unit name (`npc_dota_neutral_*`) to a [`NeutralId`].
    pub(crate) fn neutral_by_key(&self, key: &str) -> Option<NeutralId> {
        dotaoss_bridge::neutral_by_valve_key(key)
    }
}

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
            | E::DISMEMBERED
            | E::DOOM
            | E::DUAL_BREATH_BURN
            | E::FALLEN_SKY_BURN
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
            | E::POISON_ATTACK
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
                | "modifier_tornado_tempest_debuff"
        )
    })
}

/// Whether an effect damages its wearer over time only when applied by a hostile caster
/// (e.g. Warlock's Shadow Word heals allies and damages enemies).
pub(crate) fn wears_health_down_when_hostile(effect: EffectId) -> bool {
    effect == EffectId::SHADOW_WORD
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
            EffectId::POISON_ATTACK,
        ] {
            assert!(wears_health_down(burn), "{burn:?}");
        }
        let tornado = EffectId::from_key("modifier_tornado_tempest_debuff")
            .expect("modifier_tornado_tempest_debuff in registry");
        assert!(wears_health_down(tornado));
        assert!(!wears_health_down(EffectId::SHADOW_WORD));
        assert!(wears_health_down_when_hostile(EffectId::SHADOW_WORD));
        assert!(!wears_health_down_when_hostile(EffectId::STUNNED));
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
                EffectId::MINOTAUR_HORN_IMMUNE,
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
            ("modifier_item_harpoon_slow", EffectId::HARPOON_SLOW),
            ("modifier_item_fallen_sky_burn", EffectId::FALLEN_SKY_BURN),
            (
                "modifier_item_polliwog_charm_buff",
                EffectId::POLLIWOG_CHARM_BUFF,
            ),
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
            Some(EffectId::DEPTH_SHROUD)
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
        for &(alias, _) in dotaoss_bridge::EFFECT_KEY_ALIASES {
            let mut live = dotaoss_core::EFFECTS.iter().filter(|row| !row.retired);
            assert!(!live.any(|row| row.key == alias), "{alias}");
        }
    }

    #[test]
    fn every_effect_alias_leads_to_an_effect() {
        for &(alias, key) in dotaoss_bridge::EFFECT_KEY_ALIASES {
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
        for &(alias, canonical) in dotaoss_bridge::ITEM_KEY_ALIASES {
            assert!(
                dotaoss_bridge::valve_items::VALVE_ITEM_KEYS
                    .iter()
                    .any(|&(_, key)| key == alias),
                "ITEM_KEY_ALIASES entry ({alias:?} -> {canonical:?}) is missing from \
                 VALVE_ITEM_KEYS; add it to EXTRA_DEM_ITEM_KEYS in tools/import_items/src/dem_tables.rs"
            );
        }
    }
}
