//! Hero kit implementations for `dotaoss_kit05`.

#![forbid(unsafe_code)]
#![recursion_limit = "256"]

pub mod feast;
pub mod largo;
pub mod legion_commander;
pub mod leshrac;
pub mod lich;
pub mod life_stealer;
pub mod lina;
pub mod lion;
pub mod lone_druid;
pub mod luna;
pub mod lycan;
pub mod magnataur;
pub mod marci;
pub mod mars;

pub mod kits {
    pub use crate::feast::FeastKit;
    pub use crate::largo::LargoKit;
    pub use crate::legion_commander::LegionCommanderKit;
    pub use crate::leshrac::LeshracKit;
    pub use crate::lich::LichKit;
    pub use crate::life_stealer::LifeStealerKit;
    pub use crate::lina::LinaKit;
    pub use crate::lion::LionKit;
    pub use crate::lone_druid::{LoneDruidKit, LoneDruidKit2};
    pub use crate::luna::LunaKit;
    pub use crate::lycan::LycanKit;
    pub use crate::magnataur::MagnataurKit;
    pub use crate::marci::MarciKit;
    pub use crate::mars::MarsKit;
}

use dotaoss_sim::game::World;
use dotaoss_sim::game::systems::kit_calls;

pub const FEAST: kit_calls::feast::Calls = kit_calls::feast::Calls {
    cast_feast: <World as crate::feast::FeastKit>::cast_feast,
    end_feast: <World as crate::feast::FeastKit>::end_feast,
    tick_feasts: <World as crate::feast::FeastKit>::tick_feasts,
};
pub const LARGO: kit_calls::largo::Calls = kit_calls::largo::Calls {
    cast_catchy_lick: <World as crate::largo::LargoKit>::cast_catchy_lick,
    cast_croak_of_genius: <World as crate::largo::LargoKit>::cast_croak_of_genius,
    cast_frogstomp: <World as crate::largo::LargoKit>::cast_frogstomp,
    cast_largo_song: <World as crate::largo::LargoKit>::cast_largo_song,
    encore_repeat: <World as crate::largo::LargoKit>::encore_repeat,
    encore_repeat_item: <World as crate::largo::LargoKit>::encore_repeat_item,
    on_attack_landed_largo: <World as crate::largo::LargoKit>::on_attack_landed_largo,
    on_damage_largo: <World as crate::largo::LargoKit>::on_damage_largo,
    on_mana_spent_largo: <World as crate::largo::LargoKit>::on_mana_spent_largo,
    rune_target: <World as crate::largo::LargoKit>::rune_target,
    teardown_largo: <World as crate::largo::LargoKit>::teardown_largo,
    tick_largo: <World as crate::largo::LargoKit>::tick_largo,
    toggle_amphibian_rhapsody: <World as crate::largo::LargoKit>::toggle_amphibian_rhapsody,
};
pub const LEGION_COMMANDER: kit_calls::legion_commander::Calls = kit_calls::legion_commander::Calls {
    cast_duel: <World as crate::legion_commander::LegionCommanderKit>::cast_duel,
    cast_overwhelming_odds: <World as crate::legion_commander::LegionCommanderKit>::cast_overwhelming_odds,
    cast_press_the_attack: <World as crate::legion_commander::LegionCommanderKit>::cast_press_the_attack,
    on_ability_cast_legion_commander: <World as crate::legion_commander::LegionCommanderKit>::on_ability_cast_legion_commander,
    on_attack_landed_legion_commander: <World as crate::legion_commander::LegionCommanderKit>::on_attack_landed_legion_commander,
    on_attack_start_legion_commander: <World as crate::legion_commander::LegionCommanderKit>::on_attack_start_legion_commander,
    on_damage_legion_commander: <World as crate::legion_commander::LegionCommanderKit>::on_damage_legion_commander,
    tick_legion_commander: <World as crate::legion_commander::LegionCommanderKit>::tick_legion_commander,
};
pub const LESHRAC: kit_calls::leshrac::Calls = kit_calls::leshrac::Calls {
    cast_diabolic_edict: <World as crate::leshrac::LeshracKit>::cast_diabolic_edict,
    cast_nihilism: <World as crate::leshrac::LeshracKit>::cast_nihilism,
    cast_split_earth: <World as crate::leshrac::LeshracKit>::cast_split_earth,
    land_split_earth: <World as crate::leshrac::LeshracKit>::land_split_earth,
    on_blocked_lightning_storm: <World as crate::leshrac::LeshracKit>::on_blocked_lightning_storm,
    on_cast_lightning_storm: <World as crate::leshrac::LeshracKit>::on_cast_lightning_storm,
    teardown_leshrac: <World as crate::leshrac::LeshracKit>::teardown_leshrac,
    tick_leshrac: <World as crate::leshrac::LeshracKit>::tick_leshrac,
    toggle_pulse_nova: <World as crate::leshrac::LeshracKit>::toggle_pulse_nova,
};
pub const LICH: kit_calls::lich::Calls = kit_calls::lich::Calls {
    cast_chain_frost: <World as crate::lich::LichKit>::cast_chain_frost,
    cast_death_charge: <World as crate::lich::LichKit>::cast_death_charge,
    cast_during_scepter_gaze: <World as crate::lich::LichKit>::cast_during_scepter_gaze,
    cast_frost_blast: <World as crate::lich::LichKit>::cast_frost_blast,
    cast_frost_shield: <World as crate::lich::LichKit>::cast_frost_shield,
    cast_ice_spire: <World as crate::lich::LichKit>::cast_ice_spire,
    chain_frost_impact: <World as crate::lich::LichKit>::chain_frost_impact,
    detach_chain_frost_lingers_on: <World as crate::lich::LichKit>::detach_chain_frost_lingers_on,
    frost_blast_at: <World as crate::lich::LichKit>::frost_blast_at,
    is_own_ice_spire: <World as crate::lich::LichKit>::is_own_ice_spire,
    on_death_lich: <World as crate::lich::LichKit>::on_death_lich,
    pulse_frost_shield: <World as crate::lich::LichKit>::pulse_frost_shield,
    pulse_ice_spire: <World as crate::lich::LichKit>::pulse_ice_spire,
    sinister_gaze_begins: <World as crate::lich::LichKit>::sinister_gaze_begins,
    sinister_gaze_ends: <World as crate::lich::LichKit>::sinister_gaze_ends,
    sinister_gaze_holds: <World as crate::lich::LichKit>::sinister_gaze_holds,
    tick_chain_frost_lingers: <World as crate::lich::LichKit>::tick_chain_frost_lingers,
};
pub const LIFE_STEALER: kit_calls::life_stealer::Calls = kit_calls::life_stealer::Calls {
    active_feast_level: <World as crate::life_stealer::LifeStealerKit>::active_feast_level,
    allied_open_wounds_caster:
        <World as crate::life_stealer::LifeStealerKit>::allied_open_wounds_caster,
    cast_consume: <World as crate::life_stealer::LifeStealerKit>::cast_consume,
    cast_infest: <World as crate::life_stealer::LifeStealerKit>::cast_infest,
    cast_open_wounds: <World as crate::life_stealer::LifeStealerKit>::cast_open_wounds,
    cast_rage: <World as crate::life_stealer::LifeStealerKit>::cast_rage,
    feast_attack_target: <World as crate::life_stealer::LifeStealerKit>::feast_attack_target,
    on_attack_landed_life_stealer:
        <World as crate::life_stealer::LifeStealerKit>::on_attack_landed_life_stealer,
    on_damage_landed_open_wounds:
        <World as crate::life_stealer::LifeStealerKit>::on_damage_landed_open_wounds,
    on_unit_death_life_stealer:
        <World as crate::life_stealer::LifeStealerKit>::on_unit_death_life_stealer,
    teardown_life_stealer: <World as crate::life_stealer::LifeStealerKit>::teardown_life_stealer,
    tick_life_stealer: <World as crate::life_stealer::LifeStealerKit>::tick_life_stealer,
};
pub const LINA: kit_calls::lina::Calls = kit_calls::lina::Calls {
    cast_dragon_slave: <World as crate::lina::LinaKit>::cast_dragon_slave,
    cast_flame_cloak: <World as crate::lina::LinaKit>::cast_flame_cloak,
    cast_laguna_blade: <World as crate::lina::LinaKit>::cast_laguna_blade,
    cast_light_strike_array: <World as crate::lina::LinaKit>::cast_light_strike_array,
    on_damage_lina: <World as crate::lina::LinaKit>::on_damage_lina,
    teardown_lina: <World as crate::lina::LinaKit>::teardown_lina,
    tick_lina: <World as crate::lina::LinaKit>::tick_lina,
};
pub const LION: kit_calls::lion::Calls = kit_calls::lion::Calls {
    apply_earth_spike_hit: <World as crate::lion::LionKit>::apply_earth_spike_hit,
    apply_finger_grace: <World as crate::lion::LionKit>::apply_finger_grace,
    cast_earth_spike: <World as crate::lion::LionKit>::cast_earth_spike,
    cast_finger_of_death: <World as crate::lion::LionKit>::cast_finger_of_death,
    cast_hex: <World as crate::lion::LionKit>::cast_hex,
    cast_mana_drain: <World as crate::lion::LionKit>::cast_mana_drain,
    land_earth_spike_damage: <World as crate::lion::LionKit>::land_earth_spike_damage,
    mana_drain_ends: <World as crate::lion::LionKit>::mana_drain_ends,
    mana_drain_holds: <World as crate::lion::LionKit>::mana_drain_holds,
    on_blocked_finger_of_death: <World as crate::lion::LionKit>::on_blocked_finger_of_death,
    on_hero_death_lion: <World as crate::lion::LionKit>::on_hero_death_lion,
    on_hero_respawn_lion: <World as crate::lion::LionKit>::on_hero_respawn_lion,
    resolve_finger_of_death: <World as crate::lion::LionKit>::resolve_finger_of_death,
};
pub const LONE_DRUID: kit_calls::lone_druid::Calls = kit_calls::lone_druid::Calls {
    bear_has_shard: <World as crate::lone_druid::LoneDruidKit2>::bear_has_shard,
    bear_return_holds: <World as crate::lone_druid::LoneDruidKit2>::bear_return_holds,
    bear_returns: <World as crate::lone_druid::LoneDruidKit2>::bear_returns,
    bear_talents: <World as crate::lone_druid::LoneDruidKit2>::bear_talents,
    begin_bear_return: <World as crate::lone_druid::LoneDruidKit2>::begin_bear_return,
    buy_bear_shard: <World as crate::lone_druid::LoneDruidKit2>::buy_bear_shard,
    cast_entangle: <World as crate::lone_druid::LoneDruidKit2>::cast_entangle,
    cast_savage_roar: <World as crate::lone_druid::LoneDruidKit2>::cast_savage_roar,
    cast_savage_roar_bear: <World as crate::lone_druid::LoneDruidKit2>::cast_savage_roar_bear,
    cast_spirit_bear: <World as crate::lone_druid::LoneDruidKit2>::cast_spirit_bear,
    cast_spirit_bear_fetch: <World as crate::lone_druid::LoneDruidKit2>::cast_spirit_bear_fetch,
    cast_summon_lone_druid: <World as crate::lone_druid::LoneDruidKit2>::cast_summon_lone_druid,
    cast_true_form: <World as crate::lone_druid::LoneDruidKit2>::cast_true_form,
    clear_bear_sale_marks: <World as crate::lone_druid::LoneDruidKit>::clear_bear_sale_marks,
    constrain_fetch_positions:
        <World as crate::lone_druid::LoneDruidKit2>::constrain_fetch_positions,
    fall_of_stored_druid: <World as crate::lone_druid::LoneDruidKit2>::fall_of_stored_druid,
    fetch_holds: <World as crate::lone_druid::LoneDruidKit2>::fetch_holds,
    settle_bear_fall: <World as crate::lone_druid::LoneDruidKit2>::settle_bear_fall,
    settle_lone_druid_blows: <World as crate::lone_druid::LoneDruidKit2>::settle_lone_druid_blows,
    share_savage_roar_cooldown:
        <World as crate::lone_druid::LoneDruidKit2>::share_savage_roar_cooldown,
    spirit_bear_scepter: <World as crate::lone_druid::LoneDruidKit2>::spirit_bear_scepter,
    stored_druid_ready: <World as crate::lone_druid::LoneDruidKit2>::stored_druid_ready,
    take_bear_talent: <World as crate::lone_druid::LoneDruidKit2>::take_bear_talent,
    teardown_lone_druid: <World as crate::lone_druid::LoneDruidKit2>::teardown_lone_druid,
    tick_lone_druid: <World as crate::lone_druid::LoneDruidKit2>::tick_lone_druid,
    toggle_bear_shard: <World as crate::lone_druid::LoneDruidKit2>::toggle_bear_shard,
    try_store_lone_druid: <World as crate::lone_druid::LoneDruidKit2>::try_store_lone_druid,
};
pub const LUNA: kit_calls::luna::Calls = kit_calls::luna::Calls {
    cast_eclipse: <World as crate::luna::LunaKit>::cast_eclipse,
    cast_lucent_beam: <World as crate::luna::LunaKit>::cast_lucent_beam,
    cast_lunar_orbit: <World as crate::luna::LunaKit>::cast_lunar_orbit,
    on_attack_landed_moon_glaives: <World as crate::luna::LunaKit>::on_attack_landed_moon_glaives,
    reset_moon_glaives: <World as crate::luna::LunaKit>::reset_moon_glaives,
    tick_luna: <World as crate::luna::LunaKit>::tick_luna,
    tick_moon_glaives: <World as crate::luna::LunaKit>::tick_moon_glaives,
};
pub const LYCAN: kit_calls::lycan::Calls = kit_calls::lycan::Calls {
    break_lycan_wolf_invisibility: <World as crate::lycan::LycanKit>::break_lycan_wolf_invisibility,
    cast_howl: <World as crate::lycan::LycanKit>::cast_howl,
    cast_shapeshift: <World as crate::lycan::LycanKit>::cast_shapeshift,
    cast_summon_wolves: <World as crate::lycan::LycanKit>::cast_summon_wolves,
    cast_wolf_bite: <World as crate::lycan::LycanKit>::cast_wolf_bite,
    cast_wolf_hightail: <World as crate::lycan::LycanKit>::cast_wolf_hightail,
    clear_lycan_state: <World as crate::lycan::LycanKit>::clear_lycan_state,
    lycan_modifier_expired: <World as crate::lycan::LycanKit>::lycan_modifier_expired,
    on_attack_landed_lycan: <World as crate::lycan::LycanKit>::on_attack_landed_lycan,
    tick_lycan: <World as crate::lycan::LycanKit>::tick_lycan,
};
pub const MAGNATAUR: kit_calls::magnataur::Calls = kit_calls::magnataur::Calls {
    cast_empower: <World as crate::magnataur::MagnataurKit>::cast_empower,
    cast_horn_toss: <World as crate::magnataur::MagnataurKit>::cast_horn_toss,
    cast_reverse_polarity: <World as crate::magnataur::MagnataurKit>::cast_reverse_polarity,
    cast_shockwave: <World as crate::magnataur::MagnataurKit>::cast_shockwave,
    cast_skewer: <World as crate::magnataur::MagnataurKit>::cast_skewer,
    empower_cleave_on_attack: <World as crate::magnataur::MagnataurKit>::empower_cleave_on_attack,
    teardown_magnataur: <World as crate::magnataur::MagnataurKit>::teardown_magnataur,
    tick_magnataur: <World as crate::magnataur::MagnataurKit>::tick_magnataur,
};
pub const MARCI: kit_calls::marci::Calls = kit_calls::marci::Calls {
    cast_marci_bodyguard: <World as crate::marci::MarciKit>::cast_marci_bodyguard,
    cast_marci_dispose: <World as crate::marci::MarciKit>::cast_marci_dispose,
    cast_marci_rebound: <World as crate::marci::MarciKit>::cast_marci_rebound,
    cast_marci_special_delivery: <World as crate::marci::MarciKit>::cast_marci_special_delivery,
    cast_marci_unleash: <World as crate::marci::MarciKit>::cast_marci_unleash,
    interrupt_marci_motion: <World as crate::marci::MarciKit>::interrupt_marci_motion,
    land_marci_motion: <World as crate::marci::MarciKit>::land_marci_motion,
    on_ability_cast_marci: <World as crate::marci::MarciKit>::on_ability_cast_marci,
    on_attack_landed_marci: <World as crate::marci::MarciKit>::on_attack_landed_marci,
    on_kill_marci: <World as crate::marci::MarciKit>::on_kill_marci,
    teardown_marci: <World as crate::marci::MarciKit>::teardown_marci,
    tick_marci: <World as crate::marci::MarciKit>::tick_marci,
    tick_rebound_dash: <World as crate::marci::MarciKit>::tick_rebound_dash,
};
pub const MARS: kit_calls::mars::Calls = kit_calls::mars::Calls {
    block_arena_projectiles: <World as crate::mars::MarsKit>::block_arena_projectiles,
    cast_arena_of_blood: <World as crate::mars::MarsKit>::cast_arena_of_blood,
    cast_gods_rebuke: <World as crate::mars::MarsKit>::cast_gods_rebuke,
    cast_mars_spear: <World as crate::mars::MarsKit>::cast_mars_spear,
    enforce_arena_of_blood: <World as crate::mars::MarsKit>::enforce_arena_of_blood,
    on_unit_death_mars: <World as crate::mars::MarsKit>::on_unit_death_mars,
    release_from_arenas: <World as crate::mars::MarsKit>::release_from_arenas,
    teardown_mars: <World as crate::mars::MarsKit>::teardown_mars,
    tick_mars: <World as crate::mars::MarsKit>::tick_mars,
    toggle_bulwark: <World as crate::mars::MarsKit>::toggle_bulwark,
    try_bulwark_redirect: <World as crate::mars::MarsKit>::try_bulwark_redirect,
};

pub const FALL_HOOKS: &[dotaoss_sim::game::FallHook] = &[dotaoss_sim::game::FallHook {
    stage: dotaoss_sim::game::FallStage::AfterDeath,
    place: 100,
    run: |world, died| {
        <World as crate::legion_commander::LegionCommanderKit>::on_unit_death_legion_commander(
            world,
            died.victim,
        );
    },
}];
