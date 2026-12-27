//! Hero kit implementations for `dotaoss_kit09`.

#![forbid(unsafe_code)]
#![recursion_limit = "256"]

pub mod storm_spirit;
pub mod sven;
pub mod techies;
pub mod templar_assassin;
pub mod terrorblade;
pub mod tidehunter;
pub mod tinker;
pub mod tiny;
pub mod treant;
pub mod troll_warlord;
pub mod tusk;
pub mod undying;
pub mod ursa;

pub mod kits {
    pub use crate::storm_spirit::StormSpiritKit;
    pub use crate::sven::SvenKit;
    pub use crate::techies::TechiesKit;
    pub use crate::templar_assassin::TemplarAssassinKit;
    pub use crate::terrorblade::TerrorbladeKit;
    pub use crate::tidehunter::TidehunterKit;
    pub use crate::tinker::TinkerKit;
    pub use crate::tiny::TinyKit;
    pub use crate::treant::TreantKit;
    pub use crate::troll_warlord::{TrollWarlordKit, TrollWarlordKit2};
    pub use crate::tusk::TuskKit;
    pub use crate::undying::UndyingKit;
    pub use crate::ursa::UrsaKit;
}

use dotaoss_sim::game::World;
use dotaoss_sim::game::systems::kit_calls;

pub const STORM_SPIRIT: kit_calls::storm_spirit::Calls = kit_calls::storm_spirit::Calls {
    cast_ball_lightning: <World as crate::storm_spirit::StormSpiritKit>::cast_ball_lightning,
    cast_electric_vortex: <World as crate::storm_spirit::StormSpiritKit>::cast_electric_vortex,
    cast_overload_shard: <World as crate::storm_spirit::StormSpiritKit>::cast_overload_shard,
    cast_static_remnant: <World as crate::storm_spirit::StormSpiritKit>::cast_static_remnant,
    on_ability_cast_overload:
        <World as crate::storm_spirit::StormSpiritKit>::on_ability_cast_overload,
    on_attack_landed_overload:
        <World as crate::storm_spirit::StormSpiritKit>::on_attack_landed_overload,
    on_hero_death_storm_spirit:
        <World as crate::storm_spirit::StormSpiritKit>::on_hero_death_storm_spirit,
    on_level_up_galvanized: <World as crate::storm_spirit::StormSpiritKit>::on_level_up_galvanized,
    teardown_storm_spirit: <World as crate::storm_spirit::StormSpiritKit>::teardown_storm_spirit,
    tick_storm_spirit: <World as crate::storm_spirit::StormSpiritKit>::tick_storm_spirit,
};
pub const SVEN: kit_calls::sven::Calls = kit_calls::sven::Calls {
    cast_gods_strength: <World as crate::sven::SvenKit>::cast_gods_strength,
    cast_storm_bolt: <World as crate::sven::SvenKit>::cast_storm_bolt,
    cast_warcry: <World as crate::sven::SvenKit>::cast_warcry,
    release_stormbolt_of: <World as crate::sven::SvenKit>::release_stormbolt_of,
    release_stormbolt_sven: <World as crate::sven::SvenKit>::release_stormbolt_sven,
    storm_bolt_impact: <World as crate::sven::SvenKit>::storm_bolt_impact,
    toggle_auto_cast: <World as crate::sven::SvenKit>::toggle_auto_cast,
};
pub const TECHIES: kit_calls::techies::Calls = kit_calls::techies::Calls {
    cast_blast_off: <World as crate::techies::TechiesKit>::cast_blast_off,
    cast_focused_detonate: <World as crate::techies::TechiesKit>::cast_focused_detonate,
    cast_minefield_sign: <World as crate::techies::TechiesKit>::cast_minefield_sign,
    cast_mutually_assured_destruction:
        <World as crate::techies::TechiesKit>::cast_mutually_assured_destruction,
    cast_proximity_mines: <World as crate::techies::TechiesKit>::cast_proximity_mines,
    cast_reactive_tazer: <World as crate::techies::TechiesKit>::cast_reactive_tazer,
    cast_reactive_tazer_stop: <World as crate::techies::TechiesKit>::cast_reactive_tazer_stop,
    cast_sticky_bomb: <World as crate::techies::TechiesKit>::cast_sticky_bomb,
    land_mad_barrel: <World as crate::techies::TechiesKit>::land_mad_barrel,
    on_attack_landed_techies: <World as crate::techies::TechiesKit>::on_attack_landed_techies,
    on_death_techies: <World as crate::techies::TechiesKit>::on_death_techies,
    reactive_tazer_removed: <World as crate::techies::TechiesKit>::reactive_tazer_removed,
    teardown_techies: <World as crate::techies::TechiesKit>::teardown_techies,
    tick_techies: <World as crate::techies::TechiesKit>::tick_techies,
};
pub const TEMPLAR_ASSASSIN: kit_calls::templar_assassin::Calls = kit_calls::templar_assassin::Calls {
    break_meld: <World as crate::templar_assassin::TemplarAssassinKit>::break_meld,
    cast_meld: <World as crate::templar_assassin::TemplarAssassinKit>::cast_meld,
    cast_psionic_trap: <World as crate::templar_assassin::TemplarAssassinKit>::cast_psionic_trap,
    cast_psionic_trap_spring: <World as crate::templar_assassin::TemplarAssassinKit>::cast_psionic_trap_spring,
    cast_refraction: <World as crate::templar_assassin::TemplarAssassinKit>::cast_refraction,
    consume_meld_on_attack: <World as crate::templar_assassin::TemplarAssassinKit>::consume_meld_on_attack,
    on_attack_landed_templar_assassin: <World as crate::templar_assassin::TemplarAssassinKit>::on_attack_landed_templar_assassin,
    psionic_projection_begins: <World as crate::templar_assassin::TemplarAssassinKit>::psionic_projection_begins,
    psionic_projection_cancels: <World as crate::templar_assassin::TemplarAssassinKit>::psionic_projection_cancels,
    psionic_projection_completes: <World as crate::templar_assassin::TemplarAssassinKit>::psionic_projection_completes,
    psionic_projection_holds: <World as crate::templar_assassin::TemplarAssassinKit>::psionic_projection_holds,
    reset_inner_peace: <World as crate::templar_assassin::TemplarAssassinKit>::reset_inner_peace,
    teardown_templar_assassin: <World as crate::templar_assassin::TemplarAssassinKit>::teardown_templar_assassin,
    tick_templar_assassin: <World as crate::templar_assassin::TemplarAssassinKit>::tick_templar_assassin,
};
pub const TERRORBLADE: kit_calls::terrorblade::Calls = kit_calls::terrorblade::Calls {
    cast_conjure_image: <World as crate::terrorblade::TerrorbladeKit>::cast_conjure_image,
    cast_demon_zeal: <World as crate::terrorblade::TerrorbladeKit>::cast_demon_zeal,
    cast_metamorphosis: <World as crate::terrorblade::TerrorbladeKit>::cast_metamorphosis,
    cast_reflection: <World as crate::terrorblade::TerrorbladeKit>::cast_reflection,
    cast_sunder: <World as crate::terrorblade::TerrorbladeKit>::cast_sunder,
    cast_sunder_with_minimum:
        <World as crate::terrorblade::TerrorbladeKit>::cast_sunder_with_minimum,
    cast_terror_wave: <World as crate::terrorblade::TerrorbladeKit>::cast_terror_wave,
    metamorphosis_on: <World as crate::terrorblade::TerrorbladeKit>::metamorphosis_on,
    reflection_suppressed: <World as crate::terrorblade::TerrorbladeKit>::reflection_suppressed,
    teardown_terrorblade: <World as crate::terrorblade::TerrorbladeKit>::teardown_terrorblade,
    tick_terrorblade: <World as crate::terrorblade::TerrorbladeKit>::tick_terrorblade,
};
pub const TIDEHUNTER: kit_calls::tidehunter::Calls = kit_calls::tidehunter::Calls {
    apply_gush_wave_hit: <World as crate::tidehunter::TidehunterKit>::apply_gush_wave_hit,
    apply_ravage_hit: <World as crate::tidehunter::TidehunterKit>::apply_ravage_hit,
    cast_anchor_smash: <World as crate::tidehunter::TidehunterKit>::cast_anchor_smash,
    cast_dead_in_the_water: <World as crate::tidehunter::TidehunterKit>::cast_dead_in_the_water,
    cast_gush: <World as crate::tidehunter::TidehunterKit>::cast_gush,
    cast_kraken_shell: <World as crate::tidehunter::TidehunterKit>::cast_kraken_shell,
    cast_ravage: <World as crate::tidehunter::TidehunterKit>::cast_ravage,
    dead_in_the_water_impact: <World as crate::tidehunter::TidehunterKit>::dead_in_the_water_impact,
    gush_impact: <World as crate::tidehunter::TidehunterKit>::gush_impact,
    land_ravage_damage: <World as crate::tidehunter::TidehunterKit>::land_ravage_damage,
    on_damage_kraken_shell: <World as crate::tidehunter::TidehunterKit>::on_damage_kraken_shell,
    on_hero_death_tidehunter: <World as crate::tidehunter::TidehunterKit>::on_hero_death_tidehunter,
    tick_tidehunter: <World as crate::tidehunter::TidehunterKit>::tick_tidehunter,
};
pub const TINKER: kit_calls::tinker::Calls = kit_calls::tinker::Calls {
    cast_deploy_turrets: <World as crate::tinker::TinkerKit>::cast_deploy_turrets,
    cast_laser: <World as crate::tinker::TinkerKit>::cast_laser,
    cast_march_of_the_machines: <World as crate::tinker::TinkerKit>::cast_march_of_the_machines,
    cast_warp_grenade: <World as crate::tinker::TinkerKit>::cast_warp_grenade,
    keen_anchor_and_aim: <World as crate::tinker::TinkerKit>::keen_anchor_and_aim,
    keen_teleport_begins: <World as crate::tinker::TinkerKit>::keen_teleport_begins,
    keen_teleport_cancels: <World as crate::tinker::TinkerKit>::keen_teleport_cancels,
    keen_teleport_completes: <World as crate::tinker::TinkerKit>::keen_teleport_completes,
    keen_teleport_holds: <World as crate::tinker::TinkerKit>::keen_teleport_holds,
    land_turret_zone: <World as crate::tinker::TinkerKit>::land_turret_zone,
    rearm_begins: <World as crate::tinker::TinkerKit>::rearm_begins,
    rearm_cancels: <World as crate::tinker::TinkerKit>::rearm_cancels,
    rearm_completes: <World as crate::tinker::TinkerKit>::rearm_completes,
    rearm_holds: <World as crate::tinker::TinkerKit>::rearm_holds,
    teardown_tinker: <World as crate::tinker::TinkerKit>::teardown_tinker,
    tick_tinker: <World as crate::tinker::TinkerKit>::tick_tinker,
    warp_flare_impact: <World as crate::tinker::TinkerKit>::warp_flare_impact,
};
pub const TINY: kit_calls::tiny::Calls = kit_calls::tiny::Calls {
    cast_tiny_avalanche: <World as crate::tiny::TinyKit>::cast_tiny_avalanche,
    cast_tiny_toss: <World as crate::tiny::TinyKit>::cast_tiny_toss,
    cast_tiny_toss_tree: <World as crate::tiny::TinyKit>::cast_tiny_toss_tree,
    cast_tiny_tree_grab: <World as crate::tiny::TinyKit>::cast_tiny_tree_grab,
    on_attack_landed_tiny: <World as crate::tiny::TinyKit>::on_attack_landed_tiny,
    teardown_tiny: <World as crate::tiny::TinyKit>::teardown_tiny,
    tick_tiny: <World as crate::tiny::TinyKit>::tick_tiny,
    tiny_tree_channel_begins: <World as crate::tiny::TinyKit>::tiny_tree_channel_begins,
    tiny_tree_channel_ends: <World as crate::tiny::TinyKit>::tiny_tree_channel_ends,
    tiny_tree_channel_holds: <World as crate::tiny::TinyKit>::tiny_tree_channel_holds,
};
pub const TREANT: kit_calls::treant::Calls = kit_calls::treant::Calls {
    break_guise_on_attack: <World as crate::treant::TreantKit>::break_guise_on_attack,
    cast_eyes_in_the_forest: <World as crate::treant::TreantKit>::cast_eyes_in_the_forest,
    cast_leech_seed: <World as crate::treant::TreantKit>::cast_leech_seed,
    cast_living_armor: <World as crate::treant::TreantKit>::cast_living_armor,
    cast_natures_grasp: <World as crate::treant::TreantKit>::cast_natures_grasp,
    cast_natures_guise: <World as crate::treant::TreantKit>::cast_natures_guise,
    cast_overgrowth: <World as crate::treant::TreantKit>::cast_overgrowth,
    has_standing_tree_within: <World as crate::treant::TreantKit>::has_standing_tree_within,
    maybe_consume_leech_seed: <World as crate::treant::TreantKit>::maybe_consume_leech_seed,
    on_attack_landed_treant: <World as crate::treant::TreantKit>::on_attack_landed_treant,
    on_damage_treant: <World as crate::treant::TreantKit>::on_damage_treant,
    remove_exhausted_living_armor:
        <World as crate::treant::TreantKit>::remove_exhausted_living_armor,
    remove_eye_hosts: <World as crate::treant::TreantKit>::remove_eye_hosts,
    teardown_treant: <World as crate::treant::TreantKit>::teardown_treant,
    tick_treant: <World as crate::treant::TreantKit>::tick_treant,
};
pub const TROLL_WARLORD: kit_calls::troll_warlord::Calls = kit_calls::troll_warlord::Calls {
    cast_battle_trance: <World as crate::troll_warlord::TrollWarlordKit2>::cast_battle_trance,
    cast_switch_stance: <World as crate::troll_warlord::TrollWarlordKit2>::cast_switch_stance,
    cast_whirling_axes_melee:
        <World as crate::troll_warlord::TrollWarlordKit2>::cast_whirling_axes_melee,
    cast_whirling_axes_ranged:
        <World as crate::troll_warlord::TrollWarlordKit2>::cast_whirling_axes_ranged,
    cleanup_troll_warlord: <World as crate::troll_warlord::TrollWarlordKit2>::cleanup_troll_warlord,
    on_attack_landed_troll_warlord:
        <World as crate::troll_warlord::TrollWarlordKit2>::on_attack_landed_troll_warlord,
    tick_troll_warlord: <World as crate::troll_warlord::TrollWarlordKit2>::tick_troll_warlord,
};
pub const TUSK: kit_calls::tusk::Calls = kit_calls::tusk::Calls {
    board_snowball: <World as crate::tusk::TuskKit>::board_snowball,
    cast_drinking_buddies: <World as crate::tusk::TuskKit>::cast_drinking_buddies,
    cast_ice_shards: <World as crate::tusk::TuskKit>::cast_ice_shards,
    cast_launch_snowball: <World as crate::tusk::TuskKit>::cast_launch_snowball,
    cast_snowball: <World as crate::tusk::TuskKit>::cast_snowball,
    cast_tag_team: <World as crate::tusk::TuskKit>::cast_tag_team,
    cast_walrus_kick: <World as crate::tusk::TuskKit>::cast_walrus_kick,
    cast_walrus_punch: <World as crate::tusk::TuskKit>::cast_walrus_punch,
    maybe_trigger_walrus_punch: <World as crate::tusk::TuskKit>::maybe_trigger_walrus_punch,
    on_attack_landed_tag_team: <World as crate::tusk::TuskKit>::on_attack_landed_tag_team,
    on_attack_landed_tusk: <World as crate::tusk::TuskKit>::on_attack_landed_tusk,
    tag_team_bonus_damage: <World as crate::tusk::TuskKit>::tag_team_bonus_damage,
    teardown_tusk: <World as crate::tusk::TuskKit>::teardown_tusk,
    tick_tusk: <World as crate::tusk::TuskKit>::tick_tusk,
    walrus_punch_autocast_ready: <World as crate::tusk::TuskKit>::walrus_punch_autocast_ready,
    walrus_punch_crit: <World as crate::tusk::TuskKit>::walrus_punch_crit,
    walrus_punch_level: <World as crate::tusk::TuskKit>::walrus_punch_level,
};
pub const UNDYING: kit_calls::undying::Calls = kit_calls::undying::Calls {
    adjust_respawn_ceaseless_dirge:
        <World as crate::undying::UndyingKit>::adjust_respawn_ceaseless_dirge,
    cast_decay: <World as crate::undying::UndyingKit>::cast_decay,
    cast_flesh_golem: <World as crate::undying::UndyingKit>::cast_flesh_golem,
    cast_soul_rip: <World as crate::undying::UndyingKit>::cast_soul_rip,
    cast_tombstone: <World as crate::undying::UndyingKit>::cast_tombstone,
    cast_undying_bite: <World as crate::undying::UndyingKit>::cast_undying_bite,
    mark_ceaseless_dirge_pending:
        <World as crate::undying::UndyingKit>::mark_ceaseless_dirge_pending,
    on_attack_landed_undying: <World as crate::undying::UndyingKit>::on_attack_landed_undying,
    on_damage_undying_bite: <World as crate::undying::UndyingKit>::on_damage_undying_bite,
    on_death_undying: <World as crate::undying::UndyingKit>::on_death_undying,
    on_hero_respawn_undying: <World as crate::undying::UndyingKit>::on_hero_respawn_undying,
    tick_undying: <World as crate::undying::UndyingKit>::tick_undying,
};
pub const URSA: kit_calls::ursa::Calls = kit_calls::ursa::Calls {
    cast_earthshock: <World as crate::ursa::UrsaKit>::cast_earthshock,
    cast_overpower: <World as crate::ursa::UrsaKit>::cast_overpower,
    cast_ursa_enrage: <World as crate::ursa::UrsaKit>::cast_ursa_enrage,
    consume_overpower_charge: <World as crate::ursa::UrsaKit>::consume_overpower_charge,
    on_attack_landed_ursa: <World as crate::ursa::UrsaKit>::on_attack_landed_ursa,
    on_attack_missed_ursa: <World as crate::ursa::UrsaKit>::on_attack_missed_ursa,
    tick_ursa: <World as crate::ursa::UrsaKit>::tick_ursa,
};

pub const FALL_HOOKS: &[dotaoss_sim::game::FallHook] = &[];
