//! Hero kit implementations for `dotaoss_kit04`.

#![forbid(unsafe_code)]
#![recursion_limit = "256"]

pub mod grimstroke;
pub mod gyrocopter;
pub mod hoodwink;
pub mod huskar;
pub mod invoker;
pub mod invoker_spells;
pub mod invoker_ticks;
pub mod jakiro;
pub mod juggernaut;
pub mod keeper_of_the_light;
pub mod kez;
pub mod kez_ticks;
pub mod kunkka;

pub mod kits {
    pub use crate::grimstroke::GrimstrokeKit;
    pub use crate::gyrocopter::GyrocopterKit;
    pub use crate::hoodwink::HoodwinkKit;
    pub use crate::huskar::HuskarKit;
    pub use crate::invoker::InvokerKit;
    pub use crate::invoker_spells::{InvokerSpellsKit, InvokerSpellsKit2};
    pub use crate::invoker_ticks::{InvokerTicksKit, InvokerTicksKit2, InvokerTicksKit3};
    pub use crate::jakiro::JakiroKit;
    pub use crate::juggernaut::JuggernautKit;
    pub use crate::keeper_of_the_light::KeeperOfTheLightKit;
    pub use crate::kez::{KezKit, KezKit2, KezKit3};
    pub use crate::kez_ticks::{KezTicksKit, KezTicksKit2};
    pub use crate::kunkka::KunkkaKit;
}

use dotaoss_sim::game::World;
use dotaoss_sim::game::systems::kit_calls;

pub const GRIMSTROKE: kit_calls::grimstroke::Calls = kit_calls::grimstroke::Calls {
    cast_dark_portrait: <World as crate::grimstroke::GrimstrokeKit>::cast_dark_portrait,
    cast_ink_swell: <World as crate::grimstroke::GrimstrokeKit>::cast_ink_swell,
    cast_phantoms_embrace: <World as crate::grimstroke::GrimstrokeKit>::cast_phantoms_embrace,
    cast_soulbind: <World as crate::grimstroke::GrimstrokeKit>::cast_soulbind,
    cast_stroke_of_fate: <World as crate::grimstroke::GrimstrokeKit>::cast_stroke_of_fate,
    maybe_duplicate_soulbind_ability:
        <World as crate::grimstroke::GrimstrokeKit>::maybe_duplicate_soulbind_ability,
    on_damage_grimstroke: <World as crate::grimstroke::GrimstrokeKit>::on_damage_grimstroke,
    soulbind_copy_target: <World as crate::grimstroke::GrimstrokeKit>::soulbind_copy_target,
    soulbind_of: <World as crate::grimstroke::GrimstrokeKit>::soulbind_of,
    teardown_grimstroke: <World as crate::grimstroke::GrimstrokeKit>::teardown_grimstroke,
    tick_grimstroke: <World as crate::grimstroke::GrimstrokeKit>::tick_grimstroke,
};
pub const GYROCOPTER: kit_calls::gyrocopter::Calls = kit_calls::gyrocopter::Calls {
    cast_call_down: <World as crate::gyrocopter::GyrocopterKit>::cast_call_down,
    cast_flak_cannon: <World as crate::gyrocopter::GyrocopterKit>::cast_flak_cannon,
    cast_homing_missile: <World as crate::gyrocopter::GyrocopterKit>::cast_homing_missile,
    cast_rocket_barrage: <World as crate::gyrocopter::GyrocopterKit>::cast_rocket_barrage,
    clear_homing_marker: <World as crate::gyrocopter::GyrocopterKit>::clear_homing_marker,
    on_damage_gyrocopter: <World as crate::gyrocopter::GyrocopterKit>::on_damage_gyrocopter,
    tick_gyrocopter: <World as crate::gyrocopter::GyrocopterKit>::tick_gyrocopter,
    tick_rocket_barrage: <World as crate::gyrocopter::GyrocopterKit>::tick_rocket_barrage,
    trigger_flak_cannon: <World as crate::gyrocopter::GyrocopterKit>::trigger_flak_cannon,
};
pub const HOODWINK: kit_calls::hoodwink::Calls = kit_calls::hoodwink::Calls {
    cast_acorn_shot: <World as crate::hoodwink::HoodwinkKit>::cast_acorn_shot,
    cast_bushwhack: <World as crate::hoodwink::HoodwinkKit>::cast_bushwhack,
    cast_decoy: <World as crate::hoodwink::HoodwinkKit>::cast_decoy,
    cast_hunters_boomerang: <World as crate::hoodwink::HoodwinkKit>::cast_hunters_boomerang,
    cast_scurry: <World as crate::hoodwink::HoodwinkKit>::cast_scurry,
    cast_sharpshooter: <World as crate::hoodwink::HoodwinkKit>::cast_sharpshooter,
    cast_sharpshooter_release: <World as crate::hoodwink::HoodwinkKit>::cast_sharpshooter_release,
    filter_mistwoods_wayfarer_hits:
        <World as crate::hoodwink::HoodwinkKit>::filter_mistwoods_wayfarer_hits,
    on_damage_hoodwink: <World as crate::hoodwink::HoodwinkKit>::on_damage_hoodwink,
    teardown_hoodwink: <World as crate::hoodwink::HoodwinkKit>::teardown_hoodwink,
    tick_hoodwink: <World as crate::hoodwink::HoodwinkKit>::tick_hoodwink,
    trigger_hoodwink_decoy: <World as crate::hoodwink::HoodwinkKit>::trigger_hoodwink_decoy,
};
pub const HUSKAR: kit_calls::huskar::Calls = kit_calls::huskar::Calls {
    cast_berserkers_blood: <World as crate::huskar::HuskarKit>::cast_berserkers_blood,
    cast_burning_spear: <World as crate::huskar::HuskarKit>::cast_burning_spear,
    cast_inner_fire: <World as crate::huskar::HuskarKit>::cast_inner_fire,
    cast_life_break: <World as crate::huskar::HuskarKit>::cast_life_break,
    maybe_consume_burning_spear: <World as crate::huskar::HuskarKit>::maybe_consume_burning_spear,
    on_attack_landed_huskar: <World as crate::huskar::HuskarKit>::on_attack_landed_huskar,
    pay_blood_magic_cost: <World as crate::huskar::HuskarKit>::pay_blood_magic_cost,
    teardown_huskar: <World as crate::huskar::HuskarKit>::teardown_huskar,
    tick_huskar: <World as crate::huskar::HuskarKit>::tick_huskar,
};
pub const INVOKER: kit_calls::invoker::Calls = kit_calls::invoker::Calls {
    after_learning: <World as crate::invoker::InvokerKit>::after_learning,
    cast_exort: <World as crate::invoker::InvokerKit>::cast_exort,
    cast_invoke: <World as crate::invoker::InvokerKit>::cast_invoke,
    cast_quas: <World as crate::invoker::InvokerKit>::cast_quas,
    cast_wex: <World as crate::invoker::InvokerKit>::cast_wex,
    choose_upgrade: <World as crate::invoker::InvokerKit>::choose_upgrade,
    chosen_upgrade_option: <World as crate::invoker::InvokerKit>::chosen_upgrade_option,
    invoked_int: <World as crate::invoker::InvokerKit>::invoked_int,
    orb_level: <World as crate::invoker::InvokerKit>::orb_level,
    refresh_orb_modifiers: <World as crate::invoker::InvokerKit>::refresh_orb_modifiers,
    teardown_invoker: <World as crate::invoker::InvokerKit>::teardown_invoker,
    tick_invoker: <World as crate::invoker::InvokerKit>::tick_invoker,
    tick_orb_bonuses: <World as crate::invoker::InvokerKit>::tick_orb_bonuses,
};
pub const INVOKER_SPELLS: kit_calls::invoker_spells::Calls = kit_calls::invoker_spells::Calls {
    break_ghost_walk: <World as crate::invoker_spells::InvokerSpellsKit>::break_ghost_walk,
    cast_alacrity: <World as crate::invoker_spells::InvokerSpellsKit>::cast_alacrity,
    cast_chaos_meteor: <World as crate::invoker_spells::InvokerSpellsKit>::cast_chaos_meteor,
    cast_cold_snap: <World as crate::invoker_spells::InvokerSpellsKit>::cast_cold_snap,
    cast_deafening_blast: <World as crate::invoker_spells::InvokerSpellsKit2>::cast_deafening_blast,
    cast_emp: <World as crate::invoker_spells::InvokerSpellsKit>::cast_emp,
    cast_forge_spirit: <World as crate::invoker_spells::InvokerSpellsKit2>::cast_forge_spirit,
    cast_ghost_walk: <World as crate::invoker_spells::InvokerSpellsKit>::cast_ghost_walk,
    cast_ice_wall: <World as crate::invoker_spells::InvokerSpellsKit2>::cast_ice_wall,
    cast_sun_strike: <World as crate::invoker_spells::InvokerSpellsKit2>::cast_sun_strike,
    cast_tornado: <World as crate::invoker_spells::InvokerSpellsKit>::cast_tornado,
};
pub const INVOKER_TICKS: kit_calls::invoker_ticks::Calls = kit_calls::invoker_ticks::Calls {
    on_damage_invoker: <World as crate::invoker_ticks::InvokerTicksKit>::on_damage_invoker,
};
pub const JAKIRO: kit_calls::jakiro::Calls = kit_calls::jakiro::Calls {
    cast_dual_breath: <World as crate::jakiro::JakiroKit>::cast_dual_breath,
    cast_ice_path: <World as crate::jakiro::JakiroKit>::cast_ice_path,
    cast_liquid_fire: <World as crate::jakiro::JakiroKit>::cast_liquid_fire,
    cast_liquid_ice: <World as crate::jakiro::JakiroKit>::cast_liquid_ice,
    cast_macropyre: <World as crate::jakiro::JakiroKit>::cast_macropyre,
    maybe_consume_jakiro_orb: <World as crate::jakiro::JakiroKit>::maybe_consume_jakiro_orb,
    on_attack_landed_jakiro: <World as crate::jakiro::JakiroKit>::on_attack_landed_jakiro,
    on_damage_jakiro: <World as crate::jakiro::JakiroKit>::on_damage_jakiro,
    teardown_jakiro: <World as crate::jakiro::JakiroKit>::teardown_jakiro,
    tick_jakiro: <World as crate::jakiro::JakiroKit>::tick_jakiro,
    trigger_double_trouble: <World as crate::jakiro::JakiroKit>::trigger_double_trouble,
};
pub const JUGGERNAUT: kit_calls::juggernaut::Calls = kit_calls::juggernaut::Calls {
    cast_blade_fury: <World as crate::juggernaut::JuggernautKit>::cast_blade_fury,
    cast_healing_ward: <World as crate::juggernaut::JuggernautKit>::cast_healing_ward,
    has_blade_fury: <World as crate::juggernaut::JuggernautKit>::has_blade_fury,
    has_omnislash: <World as crate::juggernaut::JuggernautKit>::has_omnislash,
    on_blade_dance_crit_landed:
        <World as crate::juggernaut::JuggernautKit>::on_blade_dance_crit_landed,
    on_blocked_omnislash: <World as crate::juggernaut::JuggernautKit>::on_blocked_omnislash,
    on_cast_omnislash: <World as crate::juggernaut::JuggernautKit>::on_cast_omnislash,
    on_damage_juggernaut: <World as crate::juggernaut::JuggernautKit>::on_damage_juggernaut,
    teardown_juggernaut: <World as crate::juggernaut::JuggernautKit>::teardown_juggernaut,
    tick_juggernaut: <World as crate::juggernaut::JuggernautKit>::tick_juggernaut,
};
pub const KEEPER_OF_THE_LIGHT: kit_calls::keeper_of_the_light::Calls =
    kit_calls::keeper_of_the_light::Calls {
        cast_blinding_light:
            <World as crate::keeper_of_the_light::KeeperOfTheLightKit>::cast_blinding_light,
        cast_chakra_magic:
            <World as crate::keeper_of_the_light::KeeperOfTheLightKit>::cast_chakra_magic,
        cast_illuminate:
            <World as crate::keeper_of_the_light::KeeperOfTheLightKit>::cast_illuminate,
        cast_illuminate_end:
            <World as crate::keeper_of_the_light::KeeperOfTheLightKit>::cast_illuminate_end,
        cast_solar_bind:
            <World as crate::keeper_of_the_light::KeeperOfTheLightKit>::cast_solar_bind,
        cast_spirit_form:
            <World as crate::keeper_of_the_light::KeeperOfTheLightKit>::cast_spirit_form,
        cast_will_o_wisp:
            <World as crate::keeper_of_the_light::KeeperOfTheLightKit>::cast_will_o_wisp,
        cleanup_kotl_entity:
            <World as crate::keeper_of_the_light::KeeperOfTheLightKit>::cleanup_kotl_entity,
        illuminate_during:
            <World as crate::keeper_of_the_light::KeeperOfTheLightKit>::illuminate_during,
        illuminate_release_channel:
            <World as crate::keeper_of_the_light::KeeperOfTheLightKit>::illuminate_release_channel,
        on_unit_death_kotl:
            <World as crate::keeper_of_the_light::KeeperOfTheLightKit>::on_unit_death_kotl,
        reflect_solar_bind:
            <World as crate::keeper_of_the_light::KeeperOfTheLightKit>::reflect_solar_bind,
        tick_kotl: <World as crate::keeper_of_the_light::KeeperOfTheLightKit>::tick_kotl,
    };
pub const KEZ: kit_calls::kez::Calls = kit_calls::kez::Calls {
    adopt_kez_stance: <World as crate::kez::KezKit>::adopt_kez_stance,
    apply_discipline: <World as crate::kez::KezKit>::apply_discipline,
    begin_raptor_dance_windup: <World as crate::kez::KezKit>::begin_raptor_dance_windup,
    break_ravens_veil: <World as crate::kez::KezKit2>::break_ravens_veil,
    cancel_raptor_dance_windup: <World as crate::kez::KezKit>::cancel_raptor_dance_windup,
    cast_echo_slash: <World as crate::kez::KezKit>::cast_echo_slash,
    cast_falcon_rush: <World as crate::kez::KezKit2>::cast_falcon_rush,
    cast_grappling_claw: <World as crate::kez::KezKit>::cast_grappling_claw,
    cast_kazurai_katana: <World as crate::kez::KezKit>::cast_kazurai_katana,
    cast_parry_cancel: <World as crate::kez::KezKit2>::cast_parry_cancel,
    cast_ravens_veil: <World as crate::kez::KezKit2>::cast_ravens_veil,
    cast_shodo_sai: <World as crate::kez::KezKit2>::cast_shodo_sai,
    cast_switch_discipline: <World as crate::kez::KezKit>::cast_switch_discipline,
    cast_talon_toss: <World as crate::kez::KezKit2>::cast_talon_toss,
    drop_kez_stance: <World as crate::kez::KezKit>::drop_kez_stance,
    gather_discipline_overlays: <World as crate::kez::KezKit>::gather_discipline_overlays,
    grappling_claw_impact: <World as crate::kez::KezKit>::grappling_claw_impact,
    impaled: <World as crate::kez::KezKit>::impaled,
    on_cast_raptor_dance: <World as crate::kez::KezKit>::on_cast_raptor_dance,
    share_discipline_cooldown: <World as crate::kez::KezKit>::share_discipline_cooldown,
    teardown_kez: <World as crate::kez::KezKit3>::teardown_kez,
};
pub const KEZ_TICKS: kit_calls::kez_ticks::Calls = kit_calls::kez_ticks::Calls {
    on_damage_kez: <World as crate::kez_ticks::KezTicksKit2>::on_damage_kez,
    parries: <World as crate::kez_ticks::KezTicksKit2>::parries,
    parry_incoming_attacks: <World as crate::kez_ticks::KezTicksKit2>::parry_incoming_attacks,
    tick_kez: <World as crate::kez_ticks::KezTicksKit>::tick_kez,
};
pub const KUNKKA: kit_calls::kunkka::Calls = kit_calls::kunkka::Calls {
    cast_ghostship: <World as crate::kunkka::KunkkaKit>::cast_ghostship,
    cast_kunkka_return: <World as crate::kunkka::KunkkaKit>::cast_kunkka_return,
    cast_tidal_wave: <World as crate::kunkka::KunkkaKit>::cast_tidal_wave,
    cast_tidebringer: <World as crate::kunkka::KunkkaKit>::cast_tidebringer,
    cast_torrent: <World as crate::kunkka::KunkkaKit>::cast_torrent,
    cast_x_marks_the_spot: <World as crate::kunkka::KunkkaKit>::cast_x_marks_the_spot,
    on_attack_landed_kunkka: <World as crate::kunkka::KunkkaKit>::on_attack_landed_kunkka,
    on_damage_kunkka: <World as crate::kunkka::KunkkaKit>::on_damage_kunkka,
    on_kunkka_rum_absorb_expired: <World as crate::kunkka::KunkkaKit>::on_kunkka_rum_absorb_expired,
    on_kunkka_x_mark_expired: <World as crate::kunkka::KunkkaKit>::on_kunkka_x_mark_expired,
    teardown_kunkka: <World as crate::kunkka::KunkkaKit>::teardown_kunkka,
    tick_kunkka: <World as crate::kunkka::KunkkaKit>::tick_kunkka,
};

pub const FALL_HOOKS: &[dotaoss_sim::game::FallHook] = &[];
