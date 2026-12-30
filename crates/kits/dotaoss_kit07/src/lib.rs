//! Hero kit implementations for `dotaoss_kit07`.

#![forbid(unsafe_code)]
#![recursion_limit = "256"]

pub mod hook;
pub mod pangolier;
pub mod phantom_assassin;
pub mod phantom_lancer;
pub mod phoenix;
pub mod primal_beast;
pub mod puck;
pub mod pudge;
pub mod pugna;
pub mod queen_of_pain;
pub mod rattletrap;
pub mod razor;
pub mod riki;
pub mod ringmaster;

pub mod kits {
    pub use crate::hook::HookKit;
    pub use crate::pangolier::PangolierKit;
    pub use crate::phantom_assassin::PhantomAssassinKit;
    pub use crate::phantom_lancer::PhantomLancerKit;
    pub use crate::phoenix::PhoenixKit;
    pub use crate::primal_beast::PrimalBeastKit;
    pub use crate::puck::PuckKit;
    pub use crate::pudge::PudgeKit;
    pub use crate::pugna::PugnaKit;
    pub use crate::queen_of_pain::QueenOfPainKit;
    pub use crate::rattletrap::RattletrapKit;
    pub use crate::razor::RazorKit;
    pub use crate::riki::RikiKit;
    pub use crate::ringmaster::RingmasterKit;
}

use dotaoss_sim::game::World;
use dotaoss_sim::game::systems::kit_calls;

pub const HOOK: kit_calls::hook::Calls = kit_calls::hook::Calls {
    cast_hook: <World as crate::hook::HookKit>::cast_hook,
    let_go: <World as crate::hook::HookKit>::let_go,
    tick_hooks: <World as crate::hook::HookKit>::tick_hooks,
};
pub const PANGOLIER: kit_calls::pangolier::Calls = kit_calls::pangolier::Calls {
    cast_gyroshell: <World as crate::pangolier::PangolierKit>::cast_gyroshell,
    cast_gyroshell_stop: <World as crate::pangolier::PangolierKit>::cast_gyroshell_stop,
    cast_rollup: <World as crate::pangolier::PangolierKit>::cast_rollup,
    cast_rollup_stop: <World as crate::pangolier::PangolierKit>::cast_rollup_stop,
    cast_shield_crash: <World as crate::pangolier::PangolierKit>::cast_shield_crash,
    cast_swashbuckle: <World as crate::pangolier::PangolierKit>::cast_swashbuckle,
    finish_pangolier_slot_cast:
        <World as crate::pangolier::PangolierKit>::finish_pangolier_slot_cast,
    is_pangolier_rolled_up: <World as crate::pangolier::PangolierKit>::is_pangolier_rolled_up,
    is_pangolier_rolling: <World as crate::pangolier::PangolierKit>::is_pangolier_rolling,
    on_damage_pangolier: <World as crate::pangolier::PangolierKit>::on_damage_pangolier,
    teardown_pangolier: <World as crate::pangolier::PangolierKit>::teardown_pangolier,
    tick_pangolier: <World as crate::pangolier::PangolierKit>::tick_pangolier,
};
pub const PHANTOM_ASSASSIN: kit_calls::phantom_assassin::Calls =
    kit_calls::phantom_assassin::Calls {
        break_blur_on_attack:
            <World as crate::phantom_assassin::PhantomAssassinKit>::break_blur_on_attack,
        cast_blur: <World as crate::phantom_assassin::PhantomAssassinKit>::cast_blur,
        cast_fan_of_knives:
            <World as crate::phantom_assassin::PhantomAssassinKit>::cast_fan_of_knives,
        cast_phantom_strike:
            <World as crate::phantom_assassin::PhantomAssassinKit>::cast_phantom_strike,
        cast_stifling_dagger:
            <World as crate::phantom_assassin::PhantomAssassinKit>::cast_stifling_dagger,
        settle_mark_of_death:
            <World as crate::phantom_assassin::PhantomAssassinKit>::settle_mark_of_death,
        stifling_dagger_impact:
            <World as crate::phantom_assassin::PhantomAssassinKit>::stifling_dagger_impact,
        teardown_phantom_assassin:
            <World as crate::phantom_assassin::PhantomAssassinKit>::teardown_phantom_assassin,
        tick_phantom_assassin:
            <World as crate::phantom_assassin::PhantomAssassinKit>::tick_phantom_assassin,
    };
pub const PHANTOM_LANCER: kit_calls::phantom_lancer::Calls = kit_calls::phantom_lancer::Calls {
    cast_doppelganger: <World as crate::phantom_lancer::PhantomLancerKit>::cast_doppelganger,
    cast_juxtapose: <World as crate::phantom_lancer::PhantomLancerKit>::cast_juxtapose,
    cast_spirit_lance: <World as crate::phantom_lancer::PhantomLancerKit>::cast_spirit_lance,
    on_attack_landed_phantom_lancer:
        <World as crate::phantom_lancer::PhantomLancerKit>::on_attack_landed_phantom_lancer,
    on_spirit_lance_impact:
        <World as crate::phantom_lancer::PhantomLancerKit>::on_spirit_lance_impact,
    snapshot_illusory_armaments:
        <World as crate::phantom_lancer::PhantomLancerKit>::snapshot_illusory_armaments,
    teardown_phantom_lancer:
        <World as crate::phantom_lancer::PhantomLancerKit>::teardown_phantom_lancer,
    tick_phantom_lancer: <World as crate::phantom_lancer::PhantomLancerKit>::tick_phantom_lancer,
    tick_rush_trackers: <World as crate::phantom_lancer::PhantomLancerKit>::tick_rush_trackers,
    toggle_phantom_rush: <World as crate::phantom_lancer::PhantomLancerKit>::toggle_phantom_rush,
};
pub const PHOENIX: kit_calls::phoenix::Calls = kit_calls::phoenix::Calls {
    anchor_supernova_passengers: <World as crate::phoenix::PhoenixKit>::anchor_supernova_passengers,
    can_cast_sun_ray_in_supernova:
        <World as crate::phoenix::PhoenixKit>::can_cast_sun_ray_in_supernova,
    cast_fire_spirits: <World as crate::phoenix::PhoenixKit>::cast_fire_spirits,
    cast_icarus_dive: <World as crate::phoenix::PhoenixKit>::cast_icarus_dive,
    cast_icarus_dive_stop: <World as crate::phoenix::PhoenixKit>::cast_icarus_dive_stop,
    cast_launch_fire_spirit: <World as crate::phoenix::PhoenixKit>::cast_launch_fire_spirit,
    cast_sun_ray: <World as crate::phoenix::PhoenixKit>::cast_sun_ray,
    cast_sun_ray_stop: <World as crate::phoenix::PhoenixKit>::cast_sun_ray_stop,
    cast_sun_ray_toggle_move: <World as crate::phoenix::PhoenixKit>::cast_sun_ray_toggle_move,
    cast_supernova: <World as crate::phoenix::PhoenixKit>::cast_supernova,
    finish_phoenix_slot_cast: <World as crate::phoenix::PhoenixKit>::finish_phoenix_slot_cast,
    remember_supernova_killer: <World as crate::phoenix::PhoenixKit>::remember_supernova_killer,
    swap_ability_slot_in: <World as crate::phoenix::PhoenixKit>::swap_ability_slot_in,
    swap_ability_slot_out: <World as crate::phoenix::PhoenixKit>::swap_ability_slot_out,
    teardown_phoenix: <World as crate::phoenix::PhoenixKit>::teardown_phoenix,
    tick_phoenix: <World as crate::phoenix::PhoenixKit>::tick_phoenix,
};
pub const PRIMAL_BEAST: kit_calls::primal_beast::Calls = kit_calls::primal_beast::Calls {
    cast_onslaught: <World as crate::primal_beast::PrimalBeastKit>::cast_onslaught,
    cast_onslaught_release: <World as crate::primal_beast::PrimalBeastKit>::cast_onslaught_release,
    cast_rock_throw: <World as crate::primal_beast::PrimalBeastKit>::cast_rock_throw,
    cast_trample: <World as crate::primal_beast::PrimalBeastKit>::cast_trample,
    cast_uproar: <World as crate::primal_beast::PrimalBeastKit>::cast_uproar,
    on_damage_primal_beast: <World as crate::primal_beast::PrimalBeastKit>::on_damage_primal_beast,
    pulverize_complete: <World as crate::primal_beast::PrimalBeastKit>::pulverize_complete,
    pulverize_during: <World as crate::primal_beast::PrimalBeastKit>::pulverize_during,
    pulverize_end: <World as crate::primal_beast::PrimalBeastKit>::pulverize_end,
    pulverize_start: <World as crate::primal_beast::PrimalBeastKit>::pulverize_start,
    teardown_primal_beast: <World as crate::primal_beast::PrimalBeastKit>::teardown_primal_beast,
    tick_primal_beast: <World as crate::primal_beast::PrimalBeastKit>::tick_primal_beast,
};
pub const PUCK: kit_calls::puck::Calls = kit_calls::puck::Calls {
    cast_dream_coil: <World as crate::puck::PuckKit>::cast_dream_coil,
    cast_ethereal_jaunt: <World as crate::puck::PuckKit>::cast_ethereal_jaunt,
    cast_illusory_orb: <World as crate::puck::PuckKit>::cast_illusory_orb,
    cast_waning_rift: <World as crate::puck::PuckKit>::cast_waning_rift,
    latest_illusory_orb: <World as crate::puck::PuckKit>::latest_illusory_orb,
    on_disjoint_puckish: <World as crate::puck::PuckKit>::on_disjoint_puckish,
    on_dream_coil_removed: <World as crate::puck::PuckKit>::on_dream_coil_removed,
    phase_shift_begins: <World as crate::puck::PuckKit>::phase_shift_begins,
    phase_shift_ends: <World as crate::puck::PuckKit>::phase_shift_ends,
    phase_shift_holds: <World as crate::puck::PuckKit>::phase_shift_holds,
    teardown_puck: <World as crate::puck::PuckKit>::teardown_puck,
    tick_puck: <World as crate::puck::PuckKit>::tick_puck,
};
pub const PUDGE: kit_calls::pudge::Calls = kit_calls::pudge::Calls {
    burn_rotting: <World as crate::pudge::PudgeKit>::burn_rotting,
    cast_meat_shield: <World as crate::pudge::PudgeKit>::cast_meat_shield,
    dismember_bites: <World as crate::pudge::PudgeKit>::dismember_bites,
    dismember_holds: <World as crate::pudge::PudgeKit>::dismember_holds,
    dismember_lets_go: <World as crate::pudge::PudgeKit>::dismember_lets_go,
    dismember_takes_hold: <World as crate::pudge::PudgeKit>::dismember_takes_hold,
    eject_allies_of: <World as crate::pudge::PudgeKit>::eject_allies_of,
    eject_swallowed: <World as crate::pudge::PudgeKit>::eject_swallowed,
    feed_flesh_heaps: <World as crate::pudge::PudgeKit>::feed_flesh_heaps,
    rot_goes_out: <World as crate::pudge::PudgeKit>::rot_goes_out,
    toggle_rot: <World as crate::pudge::PudgeKit>::toggle_rot,
};
pub const PUGNA: kit_calls::pugna::Calls = kit_calls::pugna::Calls {
    cast_decrepify: <World as crate::pugna::PugnaKit>::cast_decrepify,
    cast_during_oblivion_drain: <World as crate::pugna::PugnaKit>::cast_during_oblivion_drain,
    cast_nether_blast: <World as crate::pugna::PugnaKit>::cast_nether_blast,
    cast_nether_ward: <World as crate::pugna::PugnaKit>::cast_nether_ward,
    clear_drain_markers: <World as crate::pugna::PugnaKit>::clear_drain_markers,
    consume_oblivion_savant_charge:
        <World as crate::pugna::PugnaKit>::consume_oblivion_savant_charge,
    is_allied_nether_ward: <World as crate::pugna::PugnaKit>::is_allied_nether_ward,
    life_drain_begins: <World as crate::pugna::PugnaKit>::life_drain_begins,
    life_drain_during: <World as crate::pugna::PugnaKit>::life_drain_during,
    life_drain_ends: <World as crate::pugna::PugnaKit>::life_drain_ends,
    oblivion_savant_charges: <World as crate::pugna::PugnaKit>::oblivion_savant_charges,
    on_damage_pugna: <World as crate::pugna::PugnaKit>::on_damage_pugna,
    on_mana_spent_nether_ward: <World as crate::pugna::PugnaKit>::on_mana_spent_nether_ward,
    record_oblivion_cast: <World as crate::pugna::PugnaKit>::record_oblivion_cast,
    teardown_pugna: <World as crate::pugna::PugnaKit>::teardown_pugna,
    tick_pugna: <World as crate::pugna::PugnaKit>::tick_pugna,
    use_item_during_channel: <World as crate::pugna::PugnaKit>::use_item_during_channel,
};
pub const QUEEN_OF_PAIN: kit_calls::queen_of_pain::Calls = kit_calls::queen_of_pain::Calls {
    apply_sonic_wave_hit: <World as crate::queen_of_pain::QueenOfPainKit>::apply_sonic_wave_hit,
    cast_qop_blink: <World as crate::queen_of_pain::QueenOfPainKit>::cast_qop_blink,
    cast_scream_of_pain: <World as crate::queen_of_pain::QueenOfPainKit>::cast_scream_of_pain,
    cast_shadow_strike: <World as crate::queen_of_pain::QueenOfPainKit>::cast_shadow_strike,
    cast_sonic_wave: <World as crate::queen_of_pain::QueenOfPainKit>::cast_sonic_wave,
    emit_scepter_shadow_strike_scream:
        <World as crate::queen_of_pain::QueenOfPainKit>::emit_scepter_shadow_strike_scream,
    push_sonic_wave_tick: <World as crate::queen_of_pain::QueenOfPainKit>::push_sonic_wave_tick,
    qop_dagger_impact: <World as crate::queen_of_pain::QueenOfPainKit>::qop_dagger_impact,
    scream_bolt_impact: <World as crate::queen_of_pain::QueenOfPainKit>::scream_bolt_impact,
    step_sonic_wave_knockback:
        <World as crate::queen_of_pain::QueenOfPainKit>::step_sonic_wave_knockback,
};
pub const RATTLETRAP: kit_calls::rattletrap::Calls = kit_calls::rattletrap::Calls {
    cast_battery_assault: <World as crate::rattletrap::RattletrapKit>::cast_battery_assault,
    cast_hookshot: <World as crate::rattletrap::RattletrapKit>::cast_hookshot,
    cast_jetpack: <World as crate::rattletrap::RattletrapKit>::cast_jetpack,
    cast_jetpack_toggle: <World as crate::rattletrap::RattletrapKit>::cast_jetpack_toggle,
    cast_overclocking: <World as crate::rattletrap::RattletrapKit>::cast_overclocking,
    cast_power_cogs: <World as crate::rattletrap::RattletrapKit>::cast_power_cogs,
    cast_rocket_flare: <World as crate::rattletrap::RattletrapKit>::cast_rocket_flare,
    clear_cog_push: <World as crate::rattletrap::RattletrapKit>::clear_cog_push,
    consume_chainmail: <World as crate::rattletrap::RattletrapKit>::consume_chainmail,
    end_cog_push: <World as crate::rattletrap::RattletrapKit>::end_cog_push,
    impact_rocket: <World as crate::rattletrap::RattletrapKit>::impact_rocket,
    land_jetpack: <World as crate::rattletrap::RattletrapKit>::land_jetpack,
    latch_hookshot: <World as crate::rattletrap::RattletrapKit>::latch_hookshot,
    on_attack_landed_rattletrap:
        <World as crate::rattletrap::RattletrapKit>::on_attack_landed_rattletrap,
    on_overclocking_expired: <World as crate::rattletrap::RattletrapKit>::on_overclocking_expired,
    rocket_flight_vision: <World as crate::rattletrap::RattletrapKit>::rocket_flight_vision,
    teardown_rattletrap: <World as crate::rattletrap::RattletrapKit>::teardown_rattletrap,
    tick_rattletrap: <World as crate::rattletrap::RattletrapKit>::tick_rattletrap,
};
pub const RAZOR: kit_calls::razor::Calls = kit_calls::razor::Calls {
    cast_eye_of_the_storm: <World as crate::razor::RazorKit>::cast_eye_of_the_storm,
    cast_plasma_field: <World as crate::razor::RazorKit>::cast_plasma_field,
    cast_static_link: <World as crate::razor::RazorKit>::cast_static_link,
    on_attack_landed_storm_surge: <World as crate::razor::RazorKit>::on_attack_landed_storm_surge,
    on_targeted_by_spell_storm_surge:
        <World as crate::razor::RazorKit>::on_targeted_by_spell_storm_surge,
    slow: <World as crate::razor::RazorKit>::slow,
    teardown_static_links: <World as crate::razor::RazorKit>::teardown_static_links,
    tick_razor: <World as crate::razor::RazorKit>::tick_razor,
};
pub const RIKI: kit_calls::riki::Calls = kit_calls::riki::Calls {
    apply_backstab_hit: <World as crate::riki::RikiKit>::apply_backstab_hit,
    apply_smoke_screen: <World as crate::riki::RikiKit>::apply_smoke_screen,
    award_cloak_and_dagger_xp: <World as crate::riki::RikiKit>::award_cloak_and_dagger_xp,
    break_cloak_and_dagger: <World as crate::riki::RikiKit>::break_cloak_and_dagger,
    can_backstab: <World as crate::riki::RikiKit>::can_backstab,
    cast_blink_strike: <World as crate::riki::RikiKit>::cast_blink_strike,
    cast_smoke_screen: <World as crate::riki::RikiKit>::cast_smoke_screen,
    is_backstab_angle: <World as crate::riki::RikiKit>::is_backstab_angle,
    teardown_tricks: <World as crate::riki::RikiKit>::teardown_tricks,
    tick_riki: <World as crate::riki::RikiKit>::tick_riki,
    tricks_begins: <World as crate::riki::RikiKit>::tricks_begins,
    tricks_during: <World as crate::riki::RikiKit>::tricks_during,
    tricks_ends: <World as crate::riki::RikiKit>::tricks_ends,
};
pub const RINGMASTER: kit_calls::ringmaster::Calls = kit_calls::ringmaster::Calls {
    cast_escape_act: <World as crate::ringmaster::RingmasterKit>::cast_escape_act,
    cast_funhouse_mirror: <World as crate::ringmaster::RingmasterKit>::cast_funhouse_mirror,
    cast_impalement_arts: <World as crate::ringmaster::RingmasterKit>::cast_impalement_arts,
    cast_spotlight: <World as crate::ringmaster::RingmasterKit>::cast_spotlight,
    cast_strongman_tonic: <World as crate::ringmaster::RingmasterKit>::cast_strongman_tonic,
    cast_summon_unicycle: <World as crate::ringmaster::RingmasterKit>::cast_summon_unicycle,
    cast_tame_the_beasts_crack:
        <World as crate::ringmaster::RingmasterKit>::cast_tame_the_beasts_crack,
    cast_wheel_of_wonder: <World as crate::ringmaster::RingmasterKit>::cast_wheel_of_wonder,
    cast_whoopee_cushion: <World as crate::ringmaster::RingmasterKit>::cast_whoopee_cushion,
    on_damage_ringmaster: <World as crate::ringmaster::RingmasterKit>::on_damage_ringmaster,
    on_hero_death_ringmaster: <World as crate::ringmaster::RingmasterKit>::on_hero_death_ringmaster,
    tame_the_beasts_begins: <World as crate::ringmaster::RingmasterKit>::tame_the_beasts_begins,
    tame_the_beasts_completes:
        <World as crate::ringmaster::RingmasterKit>::tame_the_beasts_completes,
    tame_the_beasts_ends: <World as crate::ringmaster::RingmasterKit>::tame_the_beasts_ends,
    tame_the_beasts_holds: <World as crate::ringmaster::RingmasterKit>::tame_the_beasts_holds,
    teardown_ringmaster: <World as crate::ringmaster::RingmasterKit>::teardown_ringmaster,
    tick_ringmaster: <World as crate::ringmaster::RingmasterKit>::tick_ringmaster,
    track_strongman_tonic: <World as crate::ringmaster::RingmasterKit>::track_strongman_tonic,
};

pub const FALL_HOOKS: &[dotaoss_sim::game::FallHook] = &[dotaoss_sim::game::FallHook {
    stage: dotaoss_sim::game::FallStage::KillCredit,
    place: 200,
    run: |world, died| {
        <World as crate::phantom_assassin::PhantomAssassinKit>::on_hero_death_phantom_assassin(
            world,
            died.victim,
            died.killer,
        );
    },
}];
