//! Declarative `NO_HEALTH_BAR` tables for effects and unit templates (Dota 7.42a, build 7029).

use dotaoss_proto::UnitKind;

use crate::Template;

/// Modifier keys that hide their bearer's overhead health bar (`StatusFlags::NO_HEALTH_BAR`),
/// resolved onto [`crate::EffectDef::no_health_bar`] at compile time when building
/// [`crate::EFFECTS`].
///
/// Sorted lexicographically. Includes:
/// - 22 keys directly observed with `NO_HEALTH_BAR` in live Dota 7.42a (build 7029) probes;
/// - 5 keys corresponding to live-observed modifiers under slightly different registry spellings
///   (`earthspirit_petrify`, `naga_siren_mirror_image`, `phantomlancer_dopplewalk_phase`,
///   `witch_doctor_voodoo_switcheroo`);
/// - 15 keys inferred from game rules/data (cyclones, hidden/banished/swallow phases,
///   Courier Shield, Blur active, Wraith Delay, XP Shrine aura, etc.) not directly captured in
///   those probes.
pub const NO_HEALTH_BAR_EFFECT_KEYS: &[&str] = &[
    "modifier_bane_nightmare_invulnerable",
    "modifier_bex_engorge_victim",       // inferred from rules/data
    "modifier_brewmaster_storm_cyclone", // inferred from rules/data
    "modifier_centaur_cart",
    "modifier_chaos_knight_phantasm",
    "modifier_courier_shield", // inferred from rules/data
    "modifier_crystal_maiden_crystal_clone_statue",
    "modifier_dazzle_nothl_projection_soul_debuff", // inferred from rules/data
    "modifier_earth_spirit_petrify",                // live spelling: modifier_earthspirit_petrify
    "modifier_earth_spirit_petrify_enemy",          // live spelling: modifier_earthspirit_petrify
    "modifier_earth_spirit_rolling_boulder_caster", // inferred from rules/data
    "modifier_ember_spirit_fire_remnant",           // inferred from rules/data
    "modifier_ember_spirit_sleight_of_fist_caster",
    "modifier_eul_cyclone", // inferred from rules/data
    "modifier_invoker_tornado",
    "modifier_juggernaut_omnislash",
    "modifier_largo_frogling",
    "modifier_life_stealer_infest",
    "modifier_manta_phase", // inferred from rules/data
    "modifier_meepo_petrify",
    "modifier_monkey_king_fur_army_soldier",
    "modifier_monkey_king_transfiguration_hidden",
    "modifier_monkey_king_transform",
    "modifier_naga_siren_mirror_image_invuln", // live spelling: modifier_naga_siren_mirror_image
    "modifier_phantom_assassin_blur_active",   // inferred from rules/data
    "modifier_phantom_lancer_doppelwalk_phase", // live spelling: modifier_phantomlancer_dopplewalk_phase
    "modifier_phoenix_supernova_hiding",
    "modifier_puck_phase_shift",
    "modifier_pudge_swallow_hide", // inferred from rules/data
    "modifier_riki_tricks_of_the_trade_phase",
    "modifier_ringmaster_the_box_buff",
    "modifier_skeleton_king_reincarnation_scepter_active", // inferred from rules/data
    "modifier_snapfire_gobble_up_creep",                   // inferred from rules/data
    "modifier_storm_spirit_ball_lightning",
    "modifier_sven_stormbolt_hide", // inferred from rules/data
    "modifier_terrorblade_reflection_invulnerability",
    "modifier_twin_gate_fx",
    "modifier_void_spirit_dissimilate_phase",
    "modifier_watch_tower_invulnerable",
    "modifier_wind_waker",                    // inferred from rules/data
    "modifier_witchdoctor_voodoo_switcheroo", // live spelling: modifier_witch_doctor_voodoo_switcheroo
    "modifier_xp_fountain_aura",              // inferred from rules/data
];

/// Unit template keys whose bodies never display an overhead health bar in live Dota 7.42a.
///
/// Sorted lexicographically. Excludes bar-bearing summoned bodies (Bex tendrils & cosmic horrors,
/// Clockwerk Power Cogs, Techies land/innate mines, Lich Ice Spire, Undying Tombstone & zombies,
/// couriers, wards, combat summons, Roshan, Tormentor) and bodies whose bar toggles dynamically
/// with invulnerability (Earth Spirit Stone Remnant, MegaMeepo frame, Sticky Bomb, Plague Ward).
pub const NO_HEALTH_BAR_TEMPLATES: &[&str] = &[
    "dota_fountain",
    "ent_dota_fountain_bad",
    "ent_dota_fountain_good",
    "ent_dota_halloffame",
    "npc_dota_aether_remnant",
    "npc_dota_beastmaster_axe",
    "npc_dota_broodmother_web",
    "npc_dota_centaur_cart",
    "npc_dota_dark_willow_creature",
    "npc_dota_elder_titan_ancestral_spirit",
    "npc_dota_ember_spirit_remnant",
    "npc_dota_invisible_vision_source",
    "npc_dota_lantern",
    "npc_dota_largo_frogling",
    "npc_dota_lotus_pool",
    "npc_dota_muerta_revenant",
    "npc_dota_ringmaster_wheel",
    "npc_dota_side_gunner",
    "npc_dota_slark_visual",
    "npc_dota_stormspirit_remnant",
    "npc_dota_troll_warlord_axe",
    "npc_dota_unit_twin_gate",
    "npc_dota_unit_underlord_portal",
    "npc_dota_watch_tower",
    "npc_dota_wisp_spirit",
    "npc_dota_witch_doctor_death_ward",
    "npc_dota_xp_fountain",
];

/// Whether a Dota unit template key permanently hides its overhead health bar.
#[must_use]
pub const fn template_hides_health_bar(key: &str) -> bool {
    let mut rest = NO_HEALTH_BAR_TEMPLATES;
    while let Some((first, tail)) = rest.split_first() {
        if crate::item_data::str_eq(key, first) {
            return true;
        }
        rest = tail;
    }
    false
}

/// Whether a [`UnitKind`] permanently hides its overhead health bar (fountains and invulnerable
/// map objectives).
#[must_use]
pub const fn kind_hides_health_bar(kind: UnitKind) -> bool {
    matches!(
        kind,
        UnitKind::Fountain
            | UnitKind::Outpost
            | UnitKind::Watcher
            | UnitKind::Shrine
            | UnitKind::LotusPool
            | UnitKind::TwinGate
    )
}

/// Whether a [`Template`] permanently hides its overhead health bar.
#[must_use]
pub const fn template_def_hides_health_bar(template: Template) -> bool {
    match template {
        Template::Unit(key) => template_hides_health_bar(key),
        Template::Sided(radiant, dire) => {
            template_hides_health_bar(radiant) && template_hides_health_bar(dire)
        }
        Template::None | Template::Tower | Template::Barracks => false,
    }
}

#[cfg(test)]
mod tests {
    use dotaoss_proto::EffectId;

    use super::*;
    use crate::{NO_HEALTH_BAR_EFFECTS, effect_def, effect_hides_health_bar};

    #[test]
    fn no_health_bar_tables_are_strictly_sorted() {
        for pair in NO_HEALTH_BAR_EFFECT_KEYS.windows(2) {
            assert!(
                pair[0] < pair[1],
                "NO_HEALTH_BAR_EFFECT_KEYS must be strictly sorted: {:?} >= {:?}",
                pair[0],
                pair[1]
            );
        }
        for pair in NO_HEALTH_BAR_TEMPLATES.windows(2) {
            assert!(
                pair[0] < pair[1],
                "NO_HEALTH_BAR_TEMPLATES must be strictly sorted: {:?} >= {:?}",
                pair[0],
                pair[1]
            );
        }
    }

    #[test]
    fn every_declared_effect_sets_no_health_bar_column() {
        assert_eq!(NO_HEALTH_BAR_EFFECTS.len(), NO_HEALTH_BAR_EFFECT_KEYS.len());
        let mut resolved_keys: Vec<&str> = NO_HEALTH_BAR_EFFECTS
            .iter()
            .copied()
            .map(|id| {
                let def = effect_def(id).expect("live effect definition");
                assert!(
                    def.no_health_bar,
                    "{id:?} ({}) must set no_health_bar",
                    def.key
                );
                assert!(def.row().no_health_bar);
                assert!(effect_hides_health_bar(id));
                def.key
            })
            .collect();
        resolved_keys.sort_unstable();
        assert_eq!(resolved_keys, NO_HEALTH_BAR_EFFECT_KEYS);
        assert!(!effect_hides_health_bar(EffectId::STUNNED));
        assert!(!effect_hides_health_bar(EffectId::BRISTLEBACK_QUILL_SPRAY));
        assert!(!effect_hides_health_bar(EffectId::POWER_COG));
    }

    #[test]
    fn bar_bearing_and_dynamic_templates_keep_no_permanent_bar_hide() {
        for key in [
            "npc_dota_bex_tendril",
            "npc_dota_bex_cosmic_horror",
            "npc_dota_rattletrap_cog",
            "npc_dota_earth_spirit_stone",
            "npc_dota_meepo_megameepo_frame",
            "npc_dota_techies_land_mine",
            "npc_dota_techies_innate_mine",
            "npc_dota_techies_remote_mine",
            "npc_dota_venomancer_plague_ward",
            "npc_dota_lich_ice_spire",
            "npc_dota_unit_tombstone1",
            "npc_dota_unit_tombstone4",
            "npc_dota_unit_undying_zombie",
            "npc_dota_courier",
            "npc_dota_roshan",
            "npc_dota_phoenix_sun",
            "npc_dota_pugna_nether_ward",
            "npc_dota_juggernaut_healing_ward",
        ] {
            assert!(
                !template_hides_health_bar(key),
                "{key} must not be permanently bar-less"
            );
        }
    }
}
