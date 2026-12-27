//! Hero kit implementations for `dotaoss_kit02`.

#![forbid(unsafe_code)]
#![recursion_limit = "256"]

pub mod brewlings;
pub mod brewmaster;
pub mod bristleback;
pub mod broodmother;
pub mod centaur;
pub mod chaos_knight;
pub mod chen;
pub mod clinkz;
pub mod crystal_maiden;
pub mod dark_seer;
pub mod dark_willow;
pub mod dawnbreaker;
pub mod dazzle;

pub mod kits {
    pub use crate::brewlings::BrewlingsKit;
    pub use crate::brewmaster::BrewmasterKit;
    pub use crate::bristleback::BristlebackKit;
    pub use crate::broodmother::BroodmotherKit;
    pub use crate::centaur::CentaurKit;
    pub use crate::chaos_knight::ChaosKnightKit;
    pub use crate::chen::ChenKit;
    pub use crate::clinkz::ClinkzKit;
    pub use crate::crystal_maiden::CrystalMaidenKit;
    pub use crate::dark_seer::DarkSeerKit;
    pub use crate::dark_willow::DarkWillowKit;
    pub use crate::dawnbreaker::DawnbreakerKit;
    pub use crate::dazzle::DazzleKit;
}

use dotaoss_sim::game::World;
use dotaoss_sim::game::systems::kit_calls;

pub const BREWLINGS: kit_calls::brewlings::Calls = kit_calls::brewlings::Calls {
    cast_cinder_dash: <World as crate::brewlings::BrewlingsKit>::cast_cinder_dash,
    cast_dispel_magic: <World as crate::brewlings::BrewlingsKit>::cast_dispel_magic,
    cast_hurl_boulder: <World as crate::brewlings::BrewlingsKit>::cast_hurl_boulder,
    cast_primal_split_cancel: <World as crate::brewlings::BrewlingsKit>::cast_primal_split_cancel,
    cast_storm_cyclone: <World as crate::brewlings::BrewlingsKit>::cast_storm_cyclone,
    cast_wind_walk: <World as crate::brewlings::BrewlingsKit>::cast_wind_walk,
    on_attack_landed_brewling: <World as crate::brewlings::BrewlingsKit>::on_attack_landed_brewling,
    teardown_brewmaster: <World as crate::brewlings::BrewlingsKit>::teardown_brewmaster,
    tick_brewmaster: <World as crate::brewlings::BrewlingsKit>::tick_brewmaster,
};
pub const BREWMASTER: kit_calls::brewmaster::Calls = kit_calls::brewmaster::Calls {
    brawler_owner: <World as crate::brewmaster::BrewmasterKit>::brawler_owner,
    brew_up_on_cast: <World as crate::brewmaster::BrewmasterKit>::brew_up_on_cast,
    cast_cinder_brew: <World as crate::brewmaster::BrewmasterKit>::cast_cinder_brew,
    cast_drunken_brawler: <World as crate::brewmaster::BrewmasterKit>::cast_drunken_brawler,
    cast_liquid_courage: <World as crate::brewmaster::BrewmasterKit>::cast_liquid_courage,
    cast_primal_split: <World as crate::brewmaster::BrewmasterKit>::cast_primal_split,
    cast_thunder_clap: <World as crate::brewmaster::BrewmasterKit>::cast_thunder_clap,
    drunken_brawler_crit: <World as crate::brewmaster::BrewmasterKit>::drunken_brawler_crit,
    liquid_courage_impact: <World as crate::brewmaster::BrewmasterKit>::liquid_courage_impact,
    on_damage_brewmaster: <World as crate::brewmaster::BrewmasterKit>::on_damage_brewmaster,
};
pub const BRISTLEBACK: kit_calls::bristleback::Calls = kit_calls::bristleback::Calls {
    cast_bristleback_scepter:
        <World as crate::bristleback::BristlebackKit>::cast_bristleback_scepter,
    cast_hairball: <World as crate::bristleback::BristlebackKit>::cast_hairball,
    cast_quill_spray: <World as crate::bristleback::BristlebackKit>::cast_quill_spray,
    cast_viscous_nasal_goo: <World as crate::bristleback::BristlebackKit>::cast_viscous_nasal_goo,
    on_ability_cast_warpath: <World as crate::bristleback::BristlebackKit>::on_ability_cast_warpath,
    on_damage_bristleback: <World as crate::bristleback::BristlebackKit>::on_damage_bristleback,
    teardown_bristleback: <World as crate::bristleback::BristlebackKit>::teardown_bristleback,
    tick_bristleback: <World as crate::bristleback::BristlebackKit>::tick_bristleback,
    viscous_nasal_goo_impact:
        <World as crate::bristleback::BristlebackKit>::viscous_nasal_goo_impact,
};
pub const BROODMOTHER: kit_calls::broodmother::Calls = kit_calls::broodmother::Calls {
    cast_destroy_spin_web: <World as crate::broodmother::BroodmotherKit>::cast_destroy_spin_web,
    cast_insatiable_hunger: <World as crate::broodmother::BroodmotherKit>::cast_insatiable_hunger,
    cast_spawn_spiderlings: <World as crate::broodmother::BroodmotherKit>::cast_spawn_spiderlings,
    cast_spin_web: <World as crate::broodmother::BroodmotherKit>::cast_spin_web,
    cast_sticky_snare: <World as crate::broodmother::BroodmotherKit>::cast_sticky_snare,
    clear_broodmother_state: <World as crate::broodmother::BroodmotherKit>::clear_broodmother_state,
    on_attack_landed_broodmother:
        <World as crate::broodmother::BroodmotherKit>::on_attack_landed_broodmother,
    on_spawn_spiderlings_impact:
        <World as crate::broodmother::BroodmotherKit>::on_spawn_spiderlings_impact,
    on_unit_death_broodmother:
        <World as crate::broodmother::BroodmotherKit>::on_unit_death_broodmother,
    tick_broodmother: <World as crate::broodmother::BroodmotherKit>::tick_broodmother,
};
pub const CENTAUR: kit_calls::centaur::Calls = kit_calls::centaur::Calls {
    cancel_hoof_stomp_windup: <World as crate::centaur::CentaurKit>::cancel_hoof_stomp_windup,
    cast_centaur_mount: <World as crate::centaur::CentaurKit>::cast_centaur_mount,
    cast_double_edge: <World as crate::centaur::CentaurKit>::cast_double_edge,
    cast_hoof_stomp: <World as crate::centaur::CentaurKit>::cast_hoof_stomp,
    cast_stampede: <World as crate::centaur::CentaurKit>::cast_stampede,
    cast_work_horse: <World as crate::centaur::CentaurKit>::cast_work_horse,
    on_centaur_modifier_removed: <World as crate::centaur::CentaurKit>::on_centaur_modifier_removed,
    retaliation: <World as crate::centaur::CentaurKit>::retaliation,
    teardown_centaur: <World as crate::centaur::CentaurKit>::teardown_centaur,
    tick_centaur: <World as crate::centaur::CentaurKit>::tick_centaur,
};
pub const CHAOS_KNIGHT: kit_calls::chaos_knight::Calls = kit_calls::chaos_knight::Calls {
    apply_chaos_strike: <World as crate::chaos_knight::ChaosKnightKit>::apply_chaos_strike,
    cast_armageddon: <World as crate::chaos_knight::ChaosKnightKit>::cast_armageddon,
    cast_armageddon_end: <World as crate::chaos_knight::ChaosKnightKit>::cast_armageddon_end,
    cast_chaos_bolt: <World as crate::chaos_knight::ChaosKnightKit>::cast_chaos_bolt,
    cast_phantasm: <World as crate::chaos_knight::ChaosKnightKit>::cast_phantasm,
    cast_reality_rift: <World as crate::chaos_knight::ChaosKnightKit>::cast_reality_rift,
    chaos_bolt_impact: <World as crate::chaos_knight::ChaosKnightKit>::chaos_bolt_impact,
    lose_armageddon_speed: <World as crate::chaos_knight::ChaosKnightKit>::lose_armageddon_speed,
    on_chaos_strike_landed: <World as crate::chaos_knight::ChaosKnightKit>::on_chaos_strike_landed,
    stop_armageddon_order: <World as crate::chaos_knight::ChaosKnightKit>::stop_armageddon_order,
    tick_chaos_knight: <World as crate::chaos_knight::ChaosKnightKit>::tick_chaos_knight,
};
pub const CHEN: kit_calls::chen::Calls = kit_calls::chen::Calls {
    cast_anoint: <World as crate::chen::ChenKit>::cast_anoint,
    cast_divine_favor: <World as crate::chen::ChenKit>::cast_divine_favor,
    cast_holy_persuasion: <World as crate::chen::ChenKit>::cast_holy_persuasion,
    cast_martyrdom: <World as crate::chen::ChenKit>::cast_martyrdom,
    cast_penitence: <World as crate::chen::ChenKit>::cast_penitence,
    cast_zealot: <World as crate::chen::ChenKit>::cast_zealot,
    hand_of_god_begins: <World as crate::chen::ChenKit>::hand_of_god_begins,
    hand_of_god_ends: <World as crate::chen::ChenKit>::hand_of_god_ends,
    hand_of_god_holds: <World as crate::chen::ChenKit>::hand_of_god_holds,
    martyrdom_impact: <World as crate::chen::ChenKit>::martyrdom_impact,
    on_creep_dominated_chen: <World as crate::chen::ChenKit>::on_creep_dominated_chen,
    on_damage_chen_recall: <World as crate::chen::ChenKit>::on_damage_chen_recall,
    spawn_initial_zealots: <World as crate::chen::ChenKit>::spawn_initial_zealots,
    teardown_chen: <World as crate::chen::ChenKit>::teardown_chen,
    tick_chen: <World as crate::chen::ChenKit>::tick_chen,
};
pub const CLINKZ: kit_calls::clinkz::Calls = kit_calls::clinkz::Calls {
    break_skeleton_walk: <World as crate::clinkz::ClinkzKit>::break_skeleton_walk,
    burning_barrage_ends: <World as crate::clinkz::ClinkzKit>::burning_barrage_ends,
    burning_barrage_holds: <World as crate::clinkz::ClinkzKit>::burning_barrage_holds,
    cast_burning_army: <World as crate::clinkz::ClinkzKit>::cast_burning_army,
    cast_burning_barrage: <World as crate::clinkz::ClinkzKit>::cast_burning_barrage,
    cast_death_pact: <World as crate::clinkz::ClinkzKit>::cast_death_pact,
    cast_searing_arrows: <World as crate::clinkz::ClinkzKit>::cast_searing_arrows,
    cast_skeleton_walk: <World as crate::clinkz::ClinkzKit>::cast_skeleton_walk,
    cast_strafe: <World as crate::clinkz::ClinkzKit>::cast_strafe,
    coordinate_skeleton_archers: <World as crate::clinkz::ClinkzKit>::coordinate_skeleton_archers,
    end_death_pact: <World as crate::clinkz::ClinkzKit>::end_death_pact,
    end_skeleton_walk: <World as crate::clinkz::ClinkzKit>::end_skeleton_walk,
    maybe_consume_searing_arrows: <World as crate::clinkz::ClinkzKit>::maybe_consume_searing_arrows,
    on_attack_landed_clinkz: <World as crate::clinkz::ClinkzKit>::on_attack_landed_clinkz,
    searing_multishot: <World as crate::clinkz::ClinkzKit>::searing_multishot,
    swept_hit: <World as crate::clinkz::ClinkzKit>::swept_hit,
    teardown_clinkz: <World as crate::clinkz::ClinkzKit>::teardown_clinkz,
    tick_clinkz: <World as crate::clinkz::ClinkzKit>::tick_clinkz,
};
pub const CRYSTAL_MAIDEN: kit_calls::crystal_maiden::Calls = kit_calls::crystal_maiden::Calls {
    cast_crystal_clone: <World as crate::crystal_maiden::CrystalMaidenKit>::cast_crystal_clone,
    cast_crystal_nova: <World as crate::crystal_maiden::CrystalMaidenKit>::cast_crystal_nova,
    cast_freezing_field_stop:
        <World as crate::crystal_maiden::CrystalMaidenKit>::cast_freezing_field_stop,
    cast_frostbite: <World as crate::crystal_maiden::CrystalMaidenKit>::cast_frostbite,
    freezing_field_begins:
        <World as crate::crystal_maiden::CrystalMaidenKit>::freezing_field_begins,
    freezing_field_ends: <World as crate::crystal_maiden::CrystalMaidenKit>::freezing_field_ends,
    freezing_field_holds: <World as crate::crystal_maiden::CrystalMaidenKit>::freezing_field_holds,
    is_own_clone: <World as crate::crystal_maiden::CrystalMaidenKit>::is_own_clone,
    on_ability_mana_spent_glacial_guard:
        <World as crate::crystal_maiden::CrystalMaidenKit>::on_ability_mana_spent_glacial_guard,
    shatter_crystal_clone:
        <World as crate::crystal_maiden::CrystalMaidenKit>::shatter_crystal_clone,
    tick_crystal_maiden: <World as crate::crystal_maiden::CrystalMaidenKit>::tick_crystal_maiden,
    tick_freezing_field: <World as crate::crystal_maiden::CrystalMaidenKit>::tick_freezing_field,
    tick_frostbite: <World as crate::crystal_maiden::CrystalMaidenKit>::tick_frostbite,
};
pub const DARK_SEER: kit_calls::dark_seer::Calls = kit_calls::dark_seer::Calls {
    cast_ion_shell: <World as crate::dark_seer::DarkSeerKit>::cast_ion_shell,
    cast_surge: <World as crate::dark_seer::DarkSeerKit>::cast_surge,
    cast_vacuum: <World as crate::dark_seer::DarkSeerKit>::cast_vacuum,
    cast_wall_of_replica: <World as crate::dark_seer::DarkSeerKit>::cast_wall_of_replica,
    on_attack_landed_dark_seer:
        <World as crate::dark_seer::DarkSeerKit>::on_attack_landed_dark_seer,
    on_level_up_dark_seer: <World as crate::dark_seer::DarkSeerKit>::on_level_up_dark_seer,
    pulse_ion_shell: <World as crate::dark_seer::DarkSeerKit>::pulse_ion_shell,
    teardown_dark_seer: <World as crate::dark_seer::DarkSeerKit>::teardown_dark_seer,
    tick_dark_seer: <World as crate::dark_seer::DarkSeerKit>::tick_dark_seer,
};
pub const DARK_WILLOW: kit_calls::dark_willow::Calls = kit_calls::dark_willow::Calls {
    cast_bedlam: <World as crate::dark_willow::DarkWillowKit>::cast_bedlam,
    cast_bramble_maze: <World as crate::dark_willow::DarkWillowKit>::cast_bramble_maze,
    cast_cursed_crown: <World as crate::dark_willow::DarkWillowKit>::cast_cursed_crown,
    cast_shadow_realm: <World as crate::dark_willow::DarkWillowKit>::cast_shadow_realm,
    cast_terrorize: <World as crate::dark_willow::DarkWillowKit>::cast_terrorize,
    on_cursed_crown_removed: <World as crate::dark_willow::DarkWillowKit>::on_cursed_crown_removed,
    take_shadow_realm_damage:
        <World as crate::dark_willow::DarkWillowKit>::take_shadow_realm_damage,
    teardown_dark_willow: <World as crate::dark_willow::DarkWillowKit>::teardown_dark_willow,
    terrorize_wisp_flies: <World as crate::dark_willow::DarkWillowKit>::terrorize_wisp_flies,
    tick_dark_willow: <World as crate::dark_willow::DarkWillowKit>::tick_dark_willow,
};
pub const DAWNBREAKER: kit_calls::dawnbreaker::Calls = kit_calls::dawnbreaker::Calls {
    cast_celestial_hammer: <World as crate::dawnbreaker::DawnbreakerKit>::cast_celestial_hammer,
    cast_converge: <World as crate::dawnbreaker::DawnbreakerKit>::cast_converge,
    cast_dawnbreaker_land: <World as crate::dawnbreaker::DawnbreakerKit>::cast_dawnbreaker_land,
    cast_starbreaker: <World as crate::dawnbreaker::DawnbreakerKit>::cast_starbreaker,
    on_attack_landed_dawnbreaker:
        <World as crate::dawnbreaker::DawnbreakerKit>::on_attack_landed_dawnbreaker,
    solar_guardian_cancel: <World as crate::dawnbreaker::DawnbreakerKit>::solar_guardian_cancel,
    solar_guardian_complete: <World as crate::dawnbreaker::DawnbreakerKit>::solar_guardian_complete,
    solar_guardian_during: <World as crate::dawnbreaker::DawnbreakerKit>::solar_guardian_during,
    solar_guardian_start: <World as crate::dawnbreaker::DawnbreakerKit>::solar_guardian_start,
    teardown_dawnbreaker: <World as crate::dawnbreaker::DawnbreakerKit>::teardown_dawnbreaker,
    tick_dawnbreaker: <World as crate::dawnbreaker::DawnbreakerKit>::tick_dawnbreaker,
};
pub const DAZZLE: kit_calls::dazzle::Calls = kit_calls::dazzle::Calls {
    cast_nothl_projection: <World as crate::dazzle::DazzleKit>::cast_nothl_projection,
    cast_nothl_projection_end: <World as crate::dazzle::DazzleKit>::cast_nothl_projection_end,
    cast_poison_touch: <World as crate::dazzle::DazzleKit>::cast_poison_touch,
    cast_shadow_wave: <World as crate::dazzle::DazzleKit>::cast_shadow_wave,
    cast_shallow_grave: <World as crate::dazzle::DazzleKit>::cast_shallow_grave,
    cast_through_the_realm: <World as crate::dazzle::DazzleKit>::cast_through_the_realm,
    note_nothl_charges: <World as crate::dazzle::DazzleKit>::note_nothl_charges,
    on_attack_landed_poison_touch:
        <World as crate::dazzle::DazzleKit>::on_attack_landed_poison_touch,
    on_dazzle_poison_touch_impact:
        <World as crate::dazzle::DazzleKit>::on_dazzle_poison_touch_impact,
    on_shallow_grave_expired: <World as crate::dazzle::DazzleKit>::on_shallow_grave_expired,
    poison_touch_past_block: <World as crate::dazzle::DazzleKit>::poison_touch_past_block,
    refresh_shallow_grave_amp: <World as crate::dazzle::DazzleKit>::refresh_shallow_grave_amp,
    teardown_dazzle: <World as crate::dazzle::DazzleKit>::teardown_dazzle,
    tick_dazzle: <World as crate::dazzle::DazzleKit>::tick_dazzle,
};

pub const FALL_HOOKS: &[dotaoss_sim::game::FallHook] = &[];
