//! Hero kit implementations for `dotaoss_kit01`.

#![forbid(unsafe_code)]
#![recursion_limit = "256"]

pub mod abaddon;
pub mod abyssal_underlord;
pub mod alchemist;
pub mod ancient_apparition;
pub mod antimage;
pub mod arc_warden;
pub mod axe;
pub mod bane;
pub mod batrider;
pub mod beastmaster;
pub mod bex;
pub mod bloodseeker;
pub mod bounty_hunter;

pub mod kits {
    pub use crate::abaddon::AbaddonKit;
    pub use crate::abyssal_underlord::AbyssalUnderlordKit;
    pub use crate::alchemist::AlchemistKit;
    pub use crate::ancient_apparition::AncientApparitionKit;
    pub use crate::antimage::AntimageKit;
    pub use crate::arc_warden::ArcWardenKit;
    pub use crate::axe::AxeKit;
    pub use crate::bane::BaneKit;
    pub use crate::batrider::BatriderKit;
    pub use crate::beastmaster::BeastmasterKit;
    pub use crate::bex::BexKit;
    pub use crate::bloodseeker::BloodseekerKit;
    pub use crate::bounty_hunter::BountyHunterKit;
}

use dotaoss_sim::game::World;
use dotaoss_sim::game::systems::kit_calls;

pub const ABADDON: kit_calls::abaddon::Calls = kit_calls::abaddon::Calls {
    cast_aphotic_shield: <World as crate::abaddon::AbaddonKit>::cast_aphotic_shield,
    cast_borrowed_time: <World as crate::abaddon::AbaddonKit>::cast_borrowed_time,
    cast_mist_coil: <World as crate::abaddon::AbaddonKit>::cast_mist_coil,
    mist_coil_impact: <World as crate::abaddon::AbaddonKit>::mist_coil_impact,
    on_aphotic_shield_removed: <World as crate::abaddon::AbaddonKit>::on_aphotic_shield_removed,
    on_attack_landed_abaddon: <World as crate::abaddon::AbaddonKit>::on_attack_landed_abaddon,
    on_barrier_absorbed: <World as crate::abaddon::AbaddonKit>::on_barrier_absorbed,
    on_damage_abaddon: <World as crate::abaddon::AbaddonKit>::on_damage_abaddon,
    teardown_abaddon: <World as crate::abaddon::AbaddonKit>::teardown_abaddon,
    tell_borrowed_time_heal: <World as crate::abaddon::AbaddonKit>::tell_borrowed_time_heal,
    trigger_borrowed_time_dispel:
        <World as crate::abaddon::AbaddonKit>::trigger_borrowed_time_dispel,
};
pub const ABYSSAL_UNDERLORD: kit_calls::abyssal_underlord::Calls =
    kit_calls::abyssal_underlord::Calls {
        cast_dark_portal:
            <World as crate::abyssal_underlord::AbyssalUnderlordKit>::cast_dark_portal,
        cast_firestorm: <World as crate::abyssal_underlord::AbyssalUnderlordKit>::cast_firestorm,
        cast_pit_of_malice:
            <World as crate::abyssal_underlord::AbyssalUnderlordKit>::cast_pit_of_malice,
        clear_wave_hero_modifiers:
            <World as crate::abyssal_underlord::AbyssalUnderlordKit>::clear_wave_hero_modifiers,
        on_ally_teleport_raid_boss:
            <World as crate::abyssal_underlord::AbyssalUnderlordKit>::on_ally_teleport_raid_boss,
        on_death_underlord:
            <World as crate::abyssal_underlord::AbyssalUnderlordKit>::on_death_underlord,
        teardown_underlord:
            <World as crate::abyssal_underlord::AbyssalUnderlordKit>::teardown_underlord,
        tick_underlord: <World as crate::abyssal_underlord::AbyssalUnderlordKit>::tick_underlord,
    };
pub const ALCHEMIST: kit_calls::alchemist::Calls = kit_calls::alchemist::Calls {
    apply_corrosive_weaponry: <World as crate::alchemist::AlchemistKit>::apply_corrosive_weaponry,
    berserk_potion_impact: <World as crate::alchemist::AlchemistKit>::berserk_potion_impact,
    cast_acid_spray: <World as crate::alchemist::AlchemistKit>::cast_acid_spray,
    cast_berserk_potion: <World as crate::alchemist::AlchemistKit>::cast_berserk_potion,
    cast_chemical_rage: <World as crate::alchemist::AlchemistKit>::cast_chemical_rage,
    cast_unstable_concoction: <World as crate::alchemist::AlchemistKit>::cast_unstable_concoction,
    cast_unstable_concoction_throw:
        <World as crate::alchemist::AlchemistKit>::cast_unstable_concoction_throw,
    is_brewing_concoction: <World as crate::alchemist::AlchemistKit>::is_brewing_concoction,
    on_attack_landed_alchemist:
        <World as crate::alchemist::AlchemistKit>::on_attack_landed_alchemist,
    on_kill_goblins_greed: <World as crate::alchemist::AlchemistKit>::on_kill_goblins_greed,
    pay_goblins_greed_bounty_rune:
        <World as crate::alchemist::AlchemistKit>::pay_goblins_greed_bounty_rune,
    teardown_alchemist: <World as crate::alchemist::AlchemistKit>::teardown_alchemist,
    tick_alchemist: <World as crate::alchemist::AlchemistKit>::tick_alchemist,
    try_gift_scepter: <World as crate::alchemist::AlchemistKit>::try_gift_scepter,
};
pub const ANCIENT_APPARITION: kit_calls::ancient_apparition::Calls = kit_calls::ancient_apparition::Calls {
    cast_chilling_touch: <World as crate::ancient_apparition::AncientApparitionKit>::cast_chilling_touch,
    cast_cold_feet: <World as crate::ancient_apparition::AncientApparitionKit>::cast_cold_feet,
    cast_ice_blast: <World as crate::ancient_apparition::AncientApparitionKit>::cast_ice_blast,
    cast_ice_blast_release: <World as crate::ancient_apparition::AncientApparitionKit>::cast_ice_blast_release,
    cast_ice_vortex: <World as crate::ancient_apparition::AncientApparitionKit>::cast_ice_vortex,
    maybe_consume_chilling_touch: <World as crate::ancient_apparition::AncientApparitionKit>::maybe_consume_chilling_touch,
    on_attack_landed_ancient_apparition: <World as crate::ancient_apparition::AncientApparitionKit>::on_attack_landed_ancient_apparition,
    on_damage_ancient_apparition: <World as crate::ancient_apparition::AncientApparitionKit>::on_damage_ancient_apparition,
    teardown_ancient_apparition: <World as crate::ancient_apparition::AncientApparitionKit>::teardown_ancient_apparition,
    tick_ancient_apparition: <World as crate::ancient_apparition::AncientApparitionKit>::tick_ancient_apparition,
};
pub const ANTIMAGE: kit_calls::antimage::Calls = kit_calls::antimage::Calls {
    cast_antimage_blink: <World as crate::antimage::AntimageKit>::cast_antimage_blink,
    cast_counterspell: <World as crate::antimage::AntimageKit>::cast_counterspell,
    cast_mana_void: <World as crate::antimage::AntimageKit>::cast_mana_void,
    on_attack_landed_antimage: <World as crate::antimage::AntimageKit>::on_attack_landed_antimage,
    on_counterspell_reflect: <World as crate::antimage::AntimageKit>::on_counterspell_reflect,
};
pub const ARC_WARDEN: kit_calls::arc_warden::Calls = kit_calls::arc_warden::Calls {
    cast_flux: <World as crate::arc_warden::ArcWardenKit>::cast_flux,
    cast_magnetic_field: <World as crate::arc_warden::ArcWardenKit>::cast_magnetic_field,
    cast_spark_wraith: <World as crate::arc_warden::ArcWardenKit>::cast_spark_wraith,
    cast_tempest_double: <World as crate::arc_warden::ArcWardenKit>::cast_tempest_double,
    copy_current_pools: <World as crate::arc_warden::ArcWardenKit>::copy_current_pools,
    field_double: <World as crate::arc_warden::ArcWardenKit>::field_double,
    hand_double_spells_to: <World as crate::arc_warden::ArcWardenKit>::hand_double_spells_to,
    on_rune_arc_warden: <World as crate::arc_warden::ArcWardenKit>::on_rune_arc_warden,
    screen_attacks_at_magnetic_fields:
        <World as crate::arc_warden::ArcWardenKit>::screen_attacks_at_magnetic_fields,
    teardown_arc_warden: <World as crate::arc_warden::ArcWardenKit>::teardown_arc_warden,
    tick_arc_warden: <World as crate::arc_warden::ArcWardenKit>::tick_arc_warden,
};
pub const AXE: kit_calls::axe::Calls = kit_calls::axe::Calls {
    cast_battle_hunger: <World as crate::axe::AxeKit>::cast_battle_hunger,
    cast_berserkers_call: <World as crate::axe::AxeKit>::cast_berserkers_call,
    cast_culling_blade: <World as crate::axe::AxeKit>::cast_culling_blade,
    clear_battle_hunger_on_kill: <World as crate::axe::AxeKit>::clear_battle_hunger_on_kill,
    init_one_man_army: <World as crate::axe::AxeKit>::init_one_man_army,
    on_attack_landed_counter_helix: <World as crate::axe::AxeKit>::on_attack_landed_counter_helix,
    on_attacked_counter_helix: <World as crate::axe::AxeKit>::on_attacked_counter_helix,
    tick_axe: <World as crate::axe::AxeKit>::tick_axe,
};
pub const BANE: kit_calls::bane::Calls = kit_calls::bane::Calls {
    award_terrors: <World as crate::bane::BaneKit>::award_terrors,
    cast_brain_sap: <World as crate::bane::BaneKit>::cast_brain_sap,
    cast_enfeeble: <World as crate::bane::BaneKit>::cast_enfeeble,
    cast_nightmare: <World as crate::bane::BaneKit>::cast_nightmare,
    cast_nightmare_end: <World as crate::bane::BaneKit>::cast_nightmare_end,
    fiends_grip_begins: <World as crate::bane::BaneKit>::fiends_grip_begins,
    fiends_grip_during: <World as crate::bane::BaneKit>::fiends_grip_during,
    fiends_grip_ends: <World as crate::bane::BaneKit>::fiends_grip_ends,
    nightmare_on: <World as crate::bane::BaneKit>::nightmare_on,
    on_damage_bane: <World as crate::bane::BaneKit>::on_damage_bane,
    react_to_nightmare_hits: <World as crate::bane::BaneKit>::react_to_nightmare_hits,
    reflect_nightmare: <World as crate::bane::BaneKit>::reflect_nightmare,
    release_grip: <World as crate::bane::BaneKit>::release_grip,
    remove_nightmare_invulnerability:
        <World as crate::bane::BaneKit>::remove_nightmare_invulnerability,
    teardown_bane: <World as crate::bane::BaneKit>::teardown_bane,
    tick_bane: <World as crate::bane::BaneKit>::tick_bane,
    tick_nightmare: <World as crate::bane::BaneKit>::tick_nightmare,
};
pub const BATRIDER: kit_calls::batrider::Calls = kit_calls::batrider::Calls {
    cast_firefly: <World as crate::batrider::BatriderKit>::cast_firefly,
    cast_flamebreak: <World as crate::batrider::BatriderKit>::cast_flamebreak,
    cast_flaming_lasso: <World as crate::batrider::BatriderKit>::cast_flaming_lasso,
    cast_sticky_napalm: <World as crate::batrider::BatriderKit>::cast_sticky_napalm,
    constrain_lasso_positions: <World as crate::batrider::BatriderKit>::constrain_lasso_positions,
    explode_flamebreak: <World as crate::batrider::BatriderKit>::explode_flamebreak,
    on_attack_landed_batrider: <World as crate::batrider::BatriderKit>::on_attack_landed_batrider,
    on_damage_batrider: <World as crate::batrider::BatriderKit>::on_damage_batrider,
    release_lasso: <World as crate::batrider::BatriderKit>::release_lasso,
    teardown_batrider: <World as crate::batrider::BatriderKit>::teardown_batrider,
    tick_batrider: <World as crate::batrider::BatriderKit>::tick_batrider,
};
pub const BEASTMASTER: kit_calls::beastmaster::Calls = kit_calls::beastmaster::Calls {
    cast_primal_roar: <World as crate::beastmaster::BeastmasterKit>::cast_primal_roar,
    cast_summon_raptor: <World as crate::beastmaster::BeastmasterKit>::cast_summon_raptor,
    cast_summon_razorback: <World as crate::beastmaster::BeastmasterKit>::cast_summon_razorback,
    cast_summon_thunderhide: <World as crate::beastmaster::BeastmasterKit>::cast_summon_thunderhide,
    cast_thunderhide_slam: <World as crate::beastmaster::BeastmasterKit>::cast_thunderhide_slam,
    cast_wild_axes: <World as crate::beastmaster::BeastmasterKit>::cast_wild_axes,
    clear_beastmaster_state: <World as crate::beastmaster::BeastmasterKit>::clear_beastmaster_state,
    note_thunderhide_damage: <World as crate::beastmaster::BeastmasterKit>::note_thunderhide_damage,
    on_attack_landed_beastmaster:
        <World as crate::beastmaster::BeastmasterKit>::on_attack_landed_beastmaster,
    tick_beastmaster: <World as crate::beastmaster::BeastmasterKit>::tick_beastmaster,
};
pub const BEX: kit_calls::bex::Calls = kit_calls::bex::Calls {
    cast_bex_cosmic_horrors: <World as crate::bex::BexKit>::cast_bex_cosmic_horrors,
    cast_bex_eldritch_grasp: <World as crate::bex::BexKit>::cast_bex_eldritch_grasp,
    cast_bex_engorge: <World as crate::bex::BexKit>::cast_bex_engorge,
    cast_bex_howling_mass: <World as crate::bex::BexKit>::cast_bex_howling_mass,
    cast_bex_shriek: <World as crate::bex::BexKit>::cast_bex_shriek,
    cast_bex_shriek_stop: <World as crate::bex::BexKit>::cast_bex_shriek_stop,
    cast_bex_tendril: <World as crate::bex::BexKit>::cast_bex_tendril,
    cast_bex_tendril_strike: <World as crate::bex::BexKit>::cast_bex_tendril_strike,
    is_bex_howling_mass: <World as crate::bex::BexKit>::is_bex_howling_mass,
    is_bex_shrieking: <World as crate::bex::BexKit>::is_bex_shrieking,
    on_attack_landed_bex: <World as crate::bex::BexKit>::on_attack_landed_bex,
    on_damage_bex: <World as crate::bex::BexKit>::on_damage_bex,
    on_death_bex: <World as crate::bex::BexKit>::on_death_bex,
    target_pos: <World as crate::bex::BexKit>::target_pos,
    teardown_bex: <World as crate::bex::BexKit>::teardown_bex,
    tick_bex: <World as crate::bex::BexKit>::tick_bex,
};
pub const BLOODSEEKER: kit_calls::bloodseeker::Calls = kit_calls::bloodseeker::Calls {
    cast_blood_rite: <World as crate::bloodseeker::BloodseekerKit>::cast_blood_rite,
    cast_bloodrage: <World as crate::bloodseeker::BloodseekerKit>::cast_bloodrage,
    cast_rupture: <World as crate::bloodseeker::BloodseekerKit>::cast_rupture,
    on_attack_landed_bloodseeker:
        <World as crate::bloodseeker::BloodseekerKit>::on_attack_landed_bloodseeker,
    on_unit_death_bloodseeker:
        <World as crate::bloodseeker::BloodseekerKit>::on_unit_death_bloodseeker,
    teardown_bloodseeker: <World as crate::bloodseeker::BloodseekerKit>::teardown_bloodseeker,
    tick_bloodseeker: <World as crate::bloodseeker::BloodseekerKit>::tick_bloodseeker,
};
pub const BOUNTY_HUNTER: kit_calls::bounty_hunter::Calls = kit_calls::bounty_hunter::Calls {
    award_bounty_hunter_kill_bonuses:
        <World as crate::bounty_hunter::BountyHunterKit>::award_bounty_hunter_kill_bonuses,
    cast_friendly_shadow: <World as crate::bounty_hunter::BountyHunterKit>::cast_friendly_shadow,
    cast_jinada: <World as crate::bounty_hunter::BountyHunterKit>::cast_jinada,
    cast_shadow_walk: <World as crate::bounty_hunter::BountyHunterKit>::cast_shadow_walk,
    cast_shuriken_toss: <World as crate::bounty_hunter::BountyHunterKit>::cast_shuriken_toss,
    cast_track: <World as crate::bounty_hunter::BountyHunterKit>::cast_track,
    end_wind_walk_on_hit: <World as crate::bounty_hunter::BountyHunterKit>::end_wind_walk_on_hit,
    land_shuriken: <World as crate::bounty_hunter::BountyHunterKit>::land_shuriken,
    maybe_consume_jinada: <World as crate::bounty_hunter::BountyHunterKit>::maybe_consume_jinada,
    on_attack_landed_bounty_hunter:
        <World as crate::bounty_hunter::BountyHunterKit>::on_attack_landed_bounty_hunter,
    reveal_wind_walk: <World as crate::bounty_hunter::BountyHunterKit>::reveal_wind_walk,
    teardown_bounty_hunter:
        <World as crate::bounty_hunter::BountyHunterKit>::teardown_bounty_hunter,
    tick_bounty_hunter: <World as crate::bounty_hunter::BountyHunterKit>::tick_bounty_hunter,
};

pub const FALL_HOOKS: &[dotaoss_sim::game::FallHook] = &[dotaoss_sim::game::FallHook {
    stage: dotaoss_sim::game::FallStage::KillCredit,
    place: 400,
    run: crate::bounty_hunter::on_fall_bounty_hunter_track,
}];
