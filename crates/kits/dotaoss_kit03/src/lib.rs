//! Hero kit implementations for `dotaoss_kit03`.

#![forbid(unsafe_code)]
#![recursion_limit = "256"]

pub mod death_prophet;
pub mod disruptor;
pub mod doom_bringer;
pub mod dragon_knight;
pub mod drow_ranger;
pub mod earth_spirit;
pub mod earthshaker;
pub mod elder_titan;
pub mod ember_spirit;
pub mod enchantress;
pub mod enigma;
pub mod faceless_void;
pub mod furion;

pub mod kits {
    pub use crate::death_prophet::DeathProphetKit;
    pub use crate::disruptor::DisruptorKit;
    pub use crate::doom_bringer::DoomBringerKit;
    pub use crate::dragon_knight::DragonKnightKit;
    pub use crate::drow_ranger::DrowRangerKit;
    pub use crate::earth_spirit::EarthSpiritKit;
    pub use crate::earthshaker::EarthshakerKit;
    pub use crate::elder_titan::ElderTitanKit;
    pub use crate::ember_spirit::EmberSpiritKit;
    pub use crate::enchantress::EnchantressKit;
    pub use crate::enigma::EnigmaKit;
    pub use crate::faceless_void::FacelessVoidKit;
    pub use crate::furion::FurionKit;
}

use dotaoss_sim::game::World;
use dotaoss_sim::game::systems::kit_calls;

pub const DEATH_PROPHET: kit_calls::death_prophet::Calls = kit_calls::death_prophet::Calls {
    apply_crypt_swarm_hit: <World as crate::death_prophet::DeathProphetKit>::apply_crypt_swarm_hit,
    cast_crypt_swarm: <World as crate::death_prophet::DeathProphetKit>::cast_crypt_swarm,
    cast_exorcism: <World as crate::death_prophet::DeathProphetKit>::cast_exorcism,
    cast_silence: <World as crate::death_prophet::DeathProphetKit>::cast_silence,
    cast_spirit_siphon: <World as crate::death_prophet::DeathProphetKit>::cast_spirit_siphon,
    land_death_prophet_silence:
        <World as crate::death_prophet::DeathProphetKit>::land_death_prophet_silence,
    on_attack_landed_witchcraft:
        <World as crate::death_prophet::DeathProphetKit>::on_attack_landed_witchcraft,
    on_death_death_prophet:
        <World as crate::death_prophet::DeathProphetKit>::on_death_death_prophet,
    record_exorcism_damage:
        <World as crate::death_prophet::DeathProphetKit>::record_exorcism_damage,
    tick_death_prophet: <World as crate::death_prophet::DeathProphetKit>::tick_death_prophet,
};
pub const DISRUPTOR: kit_calls::disruptor::Calls = kit_calls::disruptor::Calls {
    cast_glimpse: <World as crate::disruptor::DisruptorKit>::cast_glimpse,
    cast_kinetic_fence: <World as crate::disruptor::DisruptorKit>::cast_kinetic_fence,
    cast_kinetic_field: <World as crate::disruptor::DisruptorKit>::cast_kinetic_field,
    cast_static_storm: <World as crate::disruptor::DisruptorKit>::cast_static_storm,
    cast_thunder_strike: <World as crate::disruptor::DisruptorKit>::cast_thunder_strike,
    enforce_disruptor_barriers:
        <World as crate::disruptor::DisruptorKit>::enforce_disruptor_barriers,
    on_damage_disruptor: <World as crate::disruptor::DisruptorKit>::on_damage_disruptor,
    release_from_kinetic_fields:
        <World as crate::disruptor::DisruptorKit>::release_from_kinetic_fields,
    teardown_disruptor: <World as crate::disruptor::DisruptorKit>::teardown_disruptor,
    tick_disruptor: <World as crate::disruptor::DisruptorKit>::tick_disruptor,
};
pub const DOOM_BRINGER: kit_calls::doom_bringer::Calls = kit_calls::doom_bringer::Calls {
    cast_devour: <World as crate::doom_bringer::DoomBringerKit>::cast_devour,
    cast_doom: <World as crate::doom_bringer::DoomBringerKit>::cast_doom,
    cast_infernal_blade: <World as crate::doom_bringer::DoomBringerKit>::cast_infernal_blade,
    cast_scorched_earth: <World as crate::doom_bringer::DoomBringerKit>::cast_scorched_earth,
    devour_shard_bonus: <World as crate::doom_bringer::DoomBringerKit>::devour_shard_bonus,
    finish_lvl_pain_curse: <World as crate::doom_bringer::DoomBringerKit>::finish_lvl_pain_curse,
    maybe_consume_infernal_blade:
        <World as crate::doom_bringer::DoomBringerKit>::maybe_consume_infernal_blade,
    on_attack_landed_doom: <World as crate::doom_bringer::DoomBringerKit>::on_attack_landed_doom,
    record_lvl_pain_damage: <World as crate::doom_bringer::DoomBringerKit>::record_lvl_pain_damage,
    teardown_doom_bringer: <World as crate::doom_bringer::DoomBringerKit>::teardown_doom_bringer,
    tick_doom_bringer: <World as crate::doom_bringer::DoomBringerKit>::tick_doom_bringer,
};
pub const DRAGON_KNIGHT: kit_calls::dragon_knight::Calls = kit_calls::dragon_knight::Calls {
    cast_breathe_fire: <World as crate::dragon_knight::DragonKnightKit>::cast_breathe_fire,
    cast_dragon_tail: <World as crate::dragon_knight::DragonKnightKit>::cast_dragon_tail,
    cast_elder_dragon_form:
        <World as crate::dragon_knight::DragonKnightKit>::cast_elder_dragon_form,
    cast_fireball: <World as crate::dragon_knight::DragonKnightKit>::cast_fireball,
    elder_dragon_form_rank:
        <World as crate::dragon_knight::DragonKnightKit>::elder_dragon_form_rank,
    on_attack_landed_dragon_knight:
        <World as crate::dragon_knight::DragonKnightKit>::on_attack_landed_dragon_knight,
};
pub const DROW_RANGER: kit_calls::drow_ranger::Calls = kit_calls::drow_ranger::Calls {
    apply_frost_arrows_debuffs:
        <World as crate::drow_ranger::DrowRangerKit>::apply_frost_arrows_debuffs,
    apply_marksmanship: <World as crate::drow_ranger::DrowRangerKit>::apply_marksmanship,
    cast_frost_arrows: <World as crate::drow_ranger::DrowRangerKit>::cast_frost_arrows,
    cast_glacier: <World as crate::drow_ranger::DrowRangerKit>::cast_glacier,
    cast_gust: <World as crate::drow_ranger::DrowRangerKit>::cast_gust,
    enforce_drow_glaciers: <World as crate::drow_ranger::DrowRangerKit>::enforce_drow_glaciers,
    hit_with_gust: <World as crate::drow_ranger::DrowRangerKit>::hit_with_gust,
    maybe_consume_frost_arrows:
        <World as crate::drow_ranger::DrowRangerKit>::maybe_consume_frost_arrows,
    multishot_begins: <World as crate::drow_ranger::DrowRangerKit>::multishot_begins,
    multishot_during: <World as crate::drow_ranger::DrowRangerKit>::multishot_during,
    multishot_ends: <World as crate::drow_ranger::DrowRangerKit>::multishot_ends,
    on_attack_landed_drow_ranger:
        <World as crate::drow_ranger::DrowRangerKit>::on_attack_landed_drow_ranger,
    teardown_drow_ranger: <World as crate::drow_ranger::DrowRangerKit>::teardown_drow_ranger,
    tick_drow_ranger: <World as crate::drow_ranger::DrowRangerKit>::tick_drow_ranger,
};
pub const EARTH_SPIRIT: kit_calls::earth_spirit::Calls = kit_calls::earth_spirit::Calls {
    cast_boulder_smash: <World as crate::earth_spirit::EarthSpiritKit>::cast_boulder_smash,
    cast_geomagnetic_grip: <World as crate::earth_spirit::EarthSpiritKit>::cast_geomagnetic_grip,
    cast_magnetize: <World as crate::earth_spirit::EarthSpiritKit>::cast_magnetize,
    cast_petrify: <World as crate::earth_spirit::EarthSpiritKit>::cast_petrify,
    cast_rolling_boulder: <World as crate::earth_spirit::EarthSpiritKit>::cast_rolling_boulder,
    cast_stone_caller: <World as crate::earth_spirit::EarthSpiritKit>::cast_stone_caller,
    earth_spirit_cast_range:
        <World as crate::earth_spirit::EarthSpiritKit>::earth_spirit_cast_range,
    earth_spirit_petrified: <World as crate::earth_spirit::EarthSpiritKit>::earth_spirit_petrified,
    earth_spirit_unit: <World as crate::earth_spirit::EarthSpiritKit>::earth_spirit_unit,
    earth_spirit_unit_in_reach:
        <World as crate::earth_spirit::EarthSpiritKit>::earth_spirit_unit_in_reach,
    finish_magnetize: <World as crate::earth_spirit::EarthSpiritKit>::finish_magnetize,
    finish_petrify: <World as crate::earth_spirit::EarthSpiritKit>::finish_petrify,
    nearby_enchant_stone: <World as crate::earth_spirit::EarthSpiritKit>::nearby_enchant_stone,
    teardown_earth_spirit: <World as crate::earth_spirit::EarthSpiritKit>::teardown_earth_spirit,
    tick_earth_spirit: <World as crate::earth_spirit::EarthSpiritKit>::tick_earth_spirit,
};
pub const EARTHSHAKER: kit_calls::earthshaker::Calls = kit_calls::earthshaker::Calls {
    apply_slugger_body_hit: <World as crate::earthshaker::EarthshakerKit>::apply_slugger_body_hit,
    cast_echo_slam: <World as crate::earthshaker::EarthshakerKit>::cast_echo_slam,
    cast_enchant_totem: <World as crate::earthshaker::EarthshakerKit>::cast_enchant_totem,
    cast_fissure: <World as crate::earthshaker::EarthshakerKit>::cast_fissure,
    echo_slam_impact: <World as crate::earthshaker::EarthshakerKit>::echo_slam_impact,
    land_enchant_totem: <World as crate::earthshaker::EarthshakerKit>::land_enchant_totem,
    on_kill_slugger: <World as crate::earthshaker::EarthshakerKit>::on_kill_slugger,
    tick_earthshaker: <World as crate::earthshaker::EarthshakerKit>::tick_earthshaker,
};
pub const ELDER_TITAN: kit_calls::elder_titan::Calls = kit_calls::elder_titan::Calls {
    astral_spirit_to_move: <World as crate::elder_titan::ElderTitanKit>::astral_spirit_to_move,
    cast_ancestral_spirit: <World as crate::elder_titan::ElderTitanKit>::cast_ancestral_spirit,
    cast_earth_splitter: <World as crate::elder_titan::ElderTitanKit>::cast_earth_splitter,
    cast_echo_stomp: <World as crate::elder_titan::ElderTitanKit>::cast_echo_stomp,
    cast_move_spirit: <World as crate::elder_titan::ElderTitanKit>::cast_move_spirit,
    cast_return_spirit: <World as crate::elder_titan::ElderTitanKit>::cast_return_spirit,
    cleanup_elder_titan_entity:
        <World as crate::elder_titan::ElderTitanKit>::cleanup_elder_titan_entity,
    echo_stomp_cancel: <World as crate::elder_titan::ElderTitanKit>::echo_stomp_cancel,
    echo_stomp_complete: <World as crate::elder_titan::ElderTitanKit>::echo_stomp_complete,
    on_damage_elder_titan: <World as crate::elder_titan::ElderTitanKit>::on_damage_elder_titan,
    on_unit_death_elder_titan:
        <World as crate::elder_titan::ElderTitanKit>::on_unit_death_elder_titan,
    tick_elder_titan: <World as crate::elder_titan::ElderTitanKit>::tick_elder_titan,
};
pub const EMBER_SPIRIT: kit_calls::ember_spirit::Calls = kit_calls::ember_spirit::Calls {
    cast_activate_fire_remnant:
        <World as crate::ember_spirit::EmberSpiritKit>::cast_activate_fire_remnant,
    cast_fire_remnant: <World as crate::ember_spirit::EmberSpiritKit>::cast_fire_remnant,
    cast_flame_guard: <World as crate::ember_spirit::EmberSpiritKit>::cast_flame_guard,
    cast_searing_chains: <World as crate::ember_spirit::EmberSpiritKit>::cast_searing_chains,
    cast_sleight_of_fist: <World as crate::ember_spirit::EmberSpiritKit>::cast_sleight_of_fist,
    on_death_ember_spirit: <World as crate::ember_spirit::EmberSpiritKit>::on_death_ember_spirit,
    teardown_ember_spirit: <World as crate::ember_spirit::EmberSpiritKit>::teardown_ember_spirit,
    tick_ember_spirit: <World as crate::ember_spirit::EmberSpiritKit>::tick_ember_spirit,
};
pub const ENCHANTRESS: kit_calls::enchantress::Calls = kit_calls::enchantress::Calls {
    cast_bunny_hop: <World as crate::enchantress::EnchantressKit>::cast_bunny_hop,
    cast_enchant: <World as crate::enchantress::EnchantressKit>::cast_enchant,
    cast_little_friends: <World as crate::enchantress::EnchantressKit>::cast_little_friends,
    cast_natures_attendants: <World as crate::enchantress::EnchantressKit>::cast_natures_attendants,
    enchant_target_eligible: <World as crate::enchantress::EnchantressKit>::enchant_target_eligible,
    maybe_consume_impetus: <World as crate::enchantress::EnchantressKit>::maybe_consume_impetus,
    on_attack_landed_enchantress:
        <World as crate::enchantress::EnchantressKit>::on_attack_landed_enchantress,
    on_attack_start_enchantress:
        <World as crate::enchantress::EnchantressKit>::on_attack_start_enchantress,
    start_impetus_attack: <World as crate::enchantress::EnchantressKit>::start_impetus_attack,
    teardown_enchantress: <World as crate::enchantress::EnchantressKit>::teardown_enchantress,
    tick_enchantress: <World as crate::enchantress::EnchantressKit>::tick_enchantress,
};
pub const ENIGMA: kit_calls::enigma::Calls = kit_calls::enigma::Calls {
    black_hole_begins: <World as crate::enigma::EnigmaKit>::black_hole_begins,
    black_hole_during: <World as crate::enigma::EnigmaKit>::black_hole_during,
    black_hole_ends: <World as crate::enigma::EnigmaKit>::black_hole_ends,
    cast_demonic_conversion: <World as crate::enigma::EnigmaKit>::cast_demonic_conversion,
    cast_malefice: <World as crate::enigma::EnigmaKit>::cast_malefice,
    cast_midnight_pulse: <World as crate::enigma::EnigmaKit>::cast_midnight_pulse,
    on_attack_landed_enigma: <World as crate::enigma::EnigmaKit>::on_attack_landed_enigma,
    pulse_malefice: <World as crate::enigma::EnigmaKit>::pulse_malefice,
    pulse_midnight_pulse: <World as crate::enigma::EnigmaKit>::pulse_midnight_pulse,
    spawn_malefice_eidolons: <World as crate::enigma::EnigmaKit>::spawn_malefice_eidolons,
    teardown_enigma: <World as crate::enigma::EnigmaKit>::teardown_enigma,
    tick_enigma: <World as crate::enigma::EnigmaKit>::tick_enigma,
};
pub const FACELESS_VOID: kit_calls::faceless_void::Calls = kit_calls::faceless_void::Calls {
    active_distortion_fields:
        <World as crate::faceless_void::FacelessVoidKit>::active_distortion_fields,
    apply_chronosphere: <World as crate::faceless_void::FacelessVoidKit>::apply_chronosphere,
    cast_chronosphere: <World as crate::faceless_void::FacelessVoidKit>::cast_chronosphere,
    cast_time_dilation: <World as crate::faceless_void::FacelessVoidKit>::cast_time_dilation,
    cast_time_walk: <World as crate::faceless_void::FacelessVoidKit>::cast_time_walk,
    cast_time_walk_reverse:
        <World as crate::faceless_void::FacelessVoidKit>::cast_time_walk_reverse,
    drop_reverse_time_walk:
        <World as crate::faceless_void::FacelessVoidKit>::drop_reverse_time_walk,
    on_attack_landed_faceless_void:
        <World as crate::faceless_void::FacelessVoidKit>::on_attack_landed_faceless_void,
    on_damage_faceless_void:
        <World as crate::faceless_void::FacelessVoidKit>::on_damage_faceless_void,
    teardown_faceless_void:
        <World as crate::faceless_void::FacelessVoidKit>::teardown_faceless_void,
    tick_faceless_void: <World as crate::faceless_void::FacelessVoidKit>::tick_faceless_void,
    time_dilation_allows_cd_tick:
        <World as crate::faceless_void::FacelessVoidKit>::time_dilation_allows_cd_tick,
    update_time_dilation: <World as crate::faceless_void::FacelessVoidKit>::update_time_dilation,
    within_chronosphere: <World as crate::faceless_void::FacelessVoidKit>::within_chronosphere,
};
pub const FURION: kit_calls::furion::Calls = kit_calls::furion::Calls {
    cast_force_of_nature: <World as crate::furion::FurionKit>::cast_force_of_nature,
    cast_sprout: <World as crate::furion::FurionKit>::cast_sprout,
    cast_teleportation: <World as crate::furion::FurionKit>::cast_teleportation,
    cast_wrath_of_nature: <World as crate::furion::FurionKit>::cast_wrath_of_nature,
    on_attack_landed_furion: <World as crate::furion::FurionKit>::on_attack_landed_furion,
    spirit_of_the_forest_pct: <World as crate::furion::FurionKit>::spirit_of_the_forest_pct,
    teardown_furion: <World as crate::furion::FurionKit>::teardown_furion,
    tick_furion: <World as crate::furion::FurionKit>::tick_furion,
    treant_bonus_hero_damage: <World as crate::furion::FurionKit>::treant_bonus_hero_damage,
};

pub const FALL_HOOKS: &[dotaoss_sim::game::FallHook] = &[dotaoss_sim::game::FallHook {
    stage: dotaoss_sim::game::FallStage::AfterDeath,
    place: 200,
    run: |world, died| {
        <World as crate::drow_ranger::DrowRangerKit>::on_unit_death_drow_ranger(
            world,
            died.victim.body,
        );
    },
}];
