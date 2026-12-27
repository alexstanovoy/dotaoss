//! Hero kit implementations for `dotaoss_kit08`.

#![forbid(unsafe_code)]
#![recursion_limit = "256"]

pub mod fiend;
pub mod rubick;
pub mod rubick_curiosity;
pub mod rubick_steal;
pub mod sand_king;
pub mod shadow_demon;
pub mod shadow_shaman;
pub mod shredder;
pub mod silencer;
pub mod skywrath_mage;
pub mod slardar;
pub mod slark;
pub mod snapfire;
pub mod sniper;
pub mod spectre;
pub mod spirit_breaker;

pub mod kits {
    pub use crate::fiend::FiendKit;
    pub use crate::rubick::RubickKit;
    pub use crate::rubick_curiosity::RubickCuriosityKit;
    pub use crate::rubick_steal::RubickStealKit;
    pub use crate::sand_king::SandKingKit;
    pub use crate::shadow_demon::ShadowDemonKit;
    pub use crate::shadow_shaman::ShadowShamanKit;
    pub use crate::shredder::ShredderKit;
    pub use crate::silencer::SilencerKit;
    pub use crate::skywrath_mage::SkywrathMageKit;
    pub use crate::slardar::SlardarKit;
    pub use crate::slark::SlarkKit;
    pub use crate::snapfire::SnapfireKit;
    pub use crate::sniper::SniperKit;
    pub use crate::spectre::SpectreKit;
    pub use crate::spirit_breaker::SpiritBreakerKit;
}

use dotaoss_sim::game::World;
use dotaoss_sim::game::systems::kit_calls;

pub const FIEND: kit_calls::fiend::Calls = kit_calls::fiend::Calls {
    cast_requiem: <World as crate::fiend::FiendKit>::cast_requiem,
    cast_shadowraze: <World as crate::fiend::FiendKit>::cast_shadowraze,
    feed_souls: <World as crate::fiend::FiendKit>::feed_souls,
    let_souls_go: <World as crate::fiend::FiendKit>::let_souls_go,
    requiem_on_death: <World as crate::fiend::FiendKit>::requiem_on_death,
    set_souls: <World as crate::fiend::FiendKit>::set_souls,
    soul_cap: <World as crate::fiend::FiendKit>::soul_cap,
    souls_of: <World as crate::fiend::FiendKit>::souls_of,
    tick_requiem_lines: <World as crate::fiend::FiendKit>::tick_requiem_lines,
};
pub const RUBICK: kit_calls::rubick::Calls = kit_calls::rubick::Calls {
    bounce_blocked_fade_bolt: <World as crate::rubick::RubickKit>::bounce_blocked_fade_bolt,
    cast_fade_bolt: <World as crate::rubick::RubickKit>::cast_fade_bolt,
    cast_telekinesis: <World as crate::rubick::RubickKit>::cast_telekinesis,
    cast_telekinesis_land: <World as crate::rubick::RubickKit>::cast_telekinesis_land,
    cast_telekinesis_land_self: <World as crate::rubick::RubickKit>::cast_telekinesis_land_self,
    on_telekinesis_removed: <World as crate::rubick::RubickKit>::on_telekinesis_removed,
    shard_throws_ally: <World as crate::rubick::RubickKit>::shard_throws_ally,
    teardown_rubick: <World as crate::rubick::RubickKit>::teardown_rubick,
    tick_rubick: <World as crate::rubick::RubickKit>::tick_rubick,
};
pub const RUBICK_CURIOSITY: kit_calls::rubick_curiosity::Calls =
    kit_calls::rubick_curiosity::Calls {
        remember_curiosity_damage:
            <World as crate::rubick_curiosity::RubickCuriosityKit>::remember_curiosity_damage,
    };
pub const RUBICK_STEAL: kit_calls::rubick_steal::Calls = kit_calls::rubick_steal::Calls {
    cast_spell_steal: <World as crate::rubick_steal::RubickStealKit>::cast_spell_steal,
    companion_ready_opt: <World as crate::rubick_steal::RubickStealKit>::companion_ready_opt,
    holds_stolen: <World as crate::rubick_steal::RubickStealKit>::holds_stolen,
    on_ability_cast_rubick: <World as crate::rubick_steal::RubickStealKit>::on_ability_cast_rubick,
    remember_stolen_cooldowns:
        <World as crate::rubick_steal::RubickStealKit>::remember_stolen_cooldowns,
    stolen_mana_reduction: <World as crate::rubick_steal::RubickStealKit>::stolen_mana_reduction,
};
pub const SAND_KING: kit_calls::sand_king::Calls = kit_calls::sand_king::Calls {
    cast_burrowstrike: <World as crate::sand_king::SandKingKit>::cast_burrowstrike,
    cast_epicenter: <World as crate::sand_king::SandKingKit>::cast_epicenter,
    cast_sand_storm: <World as crate::sand_king::SandKingKit>::cast_sand_storm,
    cast_scorpion_strike: <World as crate::sand_king::SandKingKit>::cast_scorpion_strike,
    on_attack_landed_sand_king:
        <World as crate::sand_king::SandKingKit>::on_attack_landed_sand_king,
    on_death_sand_king: <World as crate::sand_king::SandKingKit>::on_death_sand_king,
    reset_sand_storm_fade: <World as crate::sand_king::SandKingKit>::reset_sand_storm_fade,
    teardown_sand_king: <World as crate::sand_king::SandKingKit>::teardown_sand_king,
    tick_sand_king: <World as crate::sand_king::SandKingKit>::tick_sand_king,
};
pub const SHADOW_DEMON: kit_calls::shadow_demon::Calls = kit_calls::shadow_demon::Calls {
    apply_shadow_poison_stack:
        <World as crate::shadow_demon::ShadowDemonKit>::apply_shadow_poison_stack,
    cast_demonic_cleanse: <World as crate::shadow_demon::ShadowDemonKit>::cast_demonic_cleanse,
    cast_demonic_purge: <World as crate::shadow_demon::ShadowDemonKit>::cast_demonic_purge,
    cast_disruption: <World as crate::shadow_demon::ShadowDemonKit>::cast_disruption,
    cast_disseminate: <World as crate::shadow_demon::ShadowDemonKit>::cast_disseminate,
    cast_shadow_poison: <World as crate::shadow_demon::ShadowDemonKit>::cast_shadow_poison,
    cast_shadow_poison_release:
        <World as crate::shadow_demon::ShadowDemonKit>::cast_shadow_poison_release,
    on_attack_landed_shadow_demon_menace:
        <World as crate::shadow_demon::ShadowDemonKit>::on_attack_landed_shadow_demon_menace,
    on_damage_shadow_demon: <World as crate::shadow_demon::ShadowDemonKit>::on_damage_shadow_demon,
    teardown_shadow_demon: <World as crate::shadow_demon::ShadowDemonKit>::teardown_shadow_demon,
    tick_shadow_demon: <World as crate::shadow_demon::ShadowDemonKit>::tick_shadow_demon,
};
pub const SHADOW_SHAMAN: kit_calls::shadow_shaman::Calls = kit_calls::shadow_shaman::Calls {
    cast_ether_shock: <World as crate::shadow_shaman::ShadowShamanKit>::cast_ether_shock,
    cast_mass_serpent_ward:
        <World as crate::shadow_shaman::ShadowShamanKit>::cast_mass_serpent_ward,
    cast_shadow_shaman_voodoo:
        <World as crate::shadow_shaman::ShadowShamanKit>::cast_shadow_shaman_voodoo,
    cast_urnaconda: <World as crate::shadow_shaman::ShadowShamanKit>::cast_urnaconda,
    fire_serpent_ward_split_shots:
        <World as crate::shadow_shaman::ShadowShamanKit>::fire_serpent_ward_split_shots,
    on_damage_shadow_shaman:
        <World as crate::shadow_shaman::ShadowShamanKit>::on_damage_shadow_shaman,
    shackles_begins: <World as crate::shadow_shaman::ShadowShamanKit>::shackles_begins,
    shackles_during: <World as crate::shadow_shaman::ShadowShamanKit>::shackles_during,
    shackles_ends: <World as crate::shadow_shaman::ShadowShamanKit>::shackles_ends,
    teardown_shadow_shaman:
        <World as crate::shadow_shaman::ShadowShamanKit>::teardown_shadow_shaman,
    tick_shadow_shaman: <World as crate::shadow_shaman::ShadowShamanKit>::tick_shadow_shaman,
    trigger_fowl_play: <World as crate::shadow_shaman::ShadowShamanKit>::trigger_fowl_play,
};
pub const SHREDDER: kit_calls::shredder::Calls = kit_calls::shredder::Calls {
    cast_chakram: <World as crate::shredder::ShredderKit>::cast_chakram,
    cast_flamethrower: <World as crate::shredder::ShredderKit>::cast_flamethrower,
    cast_reactive_armor: <World as crate::shredder::ShredderKit>::cast_reactive_armor,
    cast_return_chakram: <World as crate::shredder::ShredderKit>::cast_return_chakram,
    cast_timber_chain: <World as crate::shredder::ShredderKit>::cast_timber_chain,
    cast_whirling_death: <World as crate::shredder::ShredderKit>::cast_whirling_death,
    finish_reactive_bomb: <World as crate::shredder::ShredderKit>::finish_reactive_bomb,
    on_attack_resolved_shredder:
        <World as crate::shredder::ShredderKit>::on_attack_resolved_shredder,
    on_trees_felled_shredder: <World as crate::shredder::ShredderKit>::on_trees_felled_shredder,
    teardown_shredder: <World as crate::shredder::ShredderKit>::teardown_shredder,
    tick_shredder: <World as crate::shredder::ShredderKit>::tick_shredder,
};
pub const SILENCER: kit_calls::silencer::Calls = kit_calls::silencer::Calls {
    cast_arcane_curse: <World as crate::silencer::SilencerKit>::cast_arcane_curse,
    cast_glaives_of_wisdom: <World as crate::silencer::SilencerKit>::cast_glaives_of_wisdom,
    cast_global_silence: <World as crate::silencer::SilencerKit>::cast_global_silence,
    cast_last_word: <World as crate::silencer::SilencerKit>::cast_last_word,
    extend_arcane_curse_on_cast:
        <World as crate::silencer::SilencerKit>::extend_arcane_curse_on_cast,
    maybe_consume_glaives_of_wisdom:
        <World as crate::silencer::SilencerKit>::maybe_consume_glaives_of_wisdom,
    on_attack_landed_silencer: <World as crate::silencer::SilencerKit>::on_attack_landed_silencer,
    on_hero_death_silencer: <World as crate::silencer::SilencerKit>::on_hero_death_silencer,
    remove_glaives_partner: <World as crate::silencer::SilencerKit>::remove_glaives_partner,
    teardown_silencer: <World as crate::silencer::SilencerKit>::teardown_silencer,
    tick_silencer: <World as crate::silencer::SilencerKit>::tick_silencer,
    trigger_last_word: <World as crate::silencer::SilencerKit>::trigger_last_word,
    trigger_last_word_after_channel:
        <World as crate::silencer::SilencerKit>::trigger_last_word_after_channel,
    trigger_last_word_on_cast: <World as crate::silencer::SilencerKit>::trigger_last_word_on_cast,
};
pub const SKYWRATH_MAGE: kit_calls::skywrath_mage::Calls = kit_calls::skywrath_mage::Calls {
    cast_ancient_seal: <World as crate::skywrath_mage::SkywrathMageKit>::cast_ancient_seal,
    cast_arcane_bolt: <World as crate::skywrath_mage::SkywrathMageKit>::cast_arcane_bolt,
    cast_concussive_shot: <World as crate::skywrath_mage::SkywrathMageKit>::cast_concussive_shot,
    cast_mystic_flare: <World as crate::skywrath_mage::SkywrathMageKit>::cast_mystic_flare,
    on_damage_skywrath_mage:
        <World as crate::skywrath_mage::SkywrathMageKit>::on_damage_skywrath_mage,
    on_skywrath_projectile_impact:
        <World as crate::skywrath_mage::SkywrathMageKit>::on_skywrath_projectile_impact,
    pulse_mystic_flare: <World as crate::skywrath_mage::SkywrathMageKit>::pulse_mystic_flare,
};
pub const SLARDAR: kit_calls::slardar::Calls = kit_calls::slardar::Calls {
    cast_corrosive_haze: <World as crate::slardar::SlardarKit>::cast_corrosive_haze,
    cast_guardian_sprint: <World as crate::slardar::SlardarKit>::cast_guardian_sprint,
    cast_slithereen_crush: <World as crate::slardar::SlardarKit>::cast_slithereen_crush,
    on_attack_landed_slardar: <World as crate::slardar::SlardarKit>::on_attack_landed_slardar,
    teardown_slardar: <World as crate::slardar::SlardarKit>::teardown_slardar,
    tick_slardar: <World as crate::slardar::SlardarKit>::tick_slardar,
};
pub const SLARK: kit_calls::slark::Calls = kit_calls::slark::Calls {
    cast_dark_pact: <World as crate::slark::SlarkKit>::cast_dark_pact,
    cast_depth_shroud: <World as crate::slark::SlarkKit>::cast_depth_shroud,
    cast_pounce: <World as crate::slark::SlarkKit>::cast_pounce,
    cast_saltwater_shiv: <World as crate::slark::SlarkKit>::cast_saltwater_shiv,
    cast_shadow_dance: <World as crate::slark::SlarkKit>::cast_shadow_dance,
    enforce_pounce_leashes: <World as crate::slark::SlarkKit>::enforce_pounce_leashes,
    on_attack_landed_slark: <World as crate::slark::SlarkKit>::on_attack_landed_slark,
    on_hero_death_slark: <World as crate::slark::SlarkKit>::on_hero_death_slark,
    on_neutral_damage_slark: <World as crate::slark::SlarkKit>::on_neutral_damage_slark,
    tick_slark: <World as crate::slark::SlarkKit>::tick_slark,
};
pub const SNAPFIRE: kit_calls::snapfire::Calls = kit_calls::snapfire::Calls {
    cast_firesnap_cookie: <World as crate::snapfire::SnapfireKit>::cast_firesnap_cookie,
    cast_gobble_up: <World as crate::snapfire::SnapfireKit>::cast_gobble_up,
    cast_lil_shredder: <World as crate::snapfire::SnapfireKit>::cast_lil_shredder,
    cast_scatterblast: <World as crate::snapfire::SnapfireKit>::cast_scatterblast,
    cast_spit_creep: <World as crate::snapfire::SnapfireKit>::cast_spit_creep,
    consume_lil_shredder_shot: <World as crate::snapfire::SnapfireKit>::consume_lil_shredder_shot,
    fire_lil_shredder_extra_targets:
        <World as crate::snapfire::SnapfireKit>::fire_lil_shredder_extra_targets,
    land_cookie_projectile: <World as crate::snapfire::SnapfireKit>::land_cookie_projectile,
    mortimer_kisses_begins: <World as crate::snapfire::SnapfireKit>::mortimer_kisses_begins,
    mortimer_kisses_during: <World as crate::snapfire::SnapfireKit>::mortimer_kisses_during,
    mortimer_kisses_ends: <World as crate::snapfire::SnapfireKit>::mortimer_kisses_ends,
    teardown_snapfire: <World as crate::snapfire::SnapfireKit>::teardown_snapfire,
    tick_snapfire: <World as crate::snapfire::SnapfireKit>::tick_snapfire,
};
pub const SNIPER: kit_calls::sniper::Calls = kit_calls::sniper::Calls {
    assassinate_impact: <World as crate::sniper::SniperKit>::assassinate_impact,
    begin_assassinate_windup: <World as crate::sniper::SniperKit>::begin_assassinate_windup,
    cast_assassinate: <World as crate::sniper::SniperKit>::cast_assassinate,
    cast_concussive_grenade: <World as crate::sniper::SniperKit>::cast_concussive_grenade,
    cast_shrapnel: <World as crate::sniper::SniperKit>::cast_shrapnel,
    cast_take_aim: <World as crate::sniper::SniperKit>::cast_take_aim,
    clear_assassinate_mark: <World as crate::sniper::SniperKit>::clear_assassinate_mark,
    concussive_grenade_impact: <World as crate::sniper::SniperKit>::concussive_grenade_impact,
    hit: <World as crate::sniper::SniperKit>::hit,
    on_attack_landed_headshot: <World as crate::sniper::SniperKit>::on_attack_landed_headshot,
    refresh_assassinate_on_hero_kill:
        <World as crate::sniper::SniperKit>::refresh_assassinate_on_hero_kill,
    tick_sniper: <World as crate::sniper::SniperKit>::tick_sniper,
};
pub const SPECTRE: kit_calls::spectre::Calls = kit_calls::spectre::Calls {
    cast_dispersion: <World as crate::spectre::SpectreKit>::cast_dispersion,
    cast_haunt: <World as crate::spectre::SpectreKit>::cast_haunt,
    cast_reality: <World as crate::spectre::SpectreKit>::cast_reality,
    cast_shadow_step: <World as crate::spectre::SpectreKit>::cast_shadow_step,
    cast_spectral_dagger: <World as crate::spectre::SpectreKit>::cast_spectral_dagger,
    on_damage_spectre: <World as crate::spectre::SpectreKit>::on_damage_spectre,
    teardown_spectre: <World as crate::spectre::SpectreKit>::teardown_spectre,
    tend_spectre_illusions: <World as crate::spectre::SpectreKit>::tend_spectre_illusions,
    tick_spectre: <World as crate::spectre::SpectreKit>::tick_spectre,
};
pub const SPIRIT_BREAKER: kit_calls::spirit_breaker::Calls = kit_calls::spirit_breaker::Calls {
    cast_bulldoze: <World as crate::spirit_breaker::SpiritBreakerKit>::cast_bulldoze,
    cast_charge_of_darkness:
        <World as crate::spirit_breaker::SpiritBreakerKit>::cast_charge_of_darkness,
    cast_nether_strike: <World as crate::spirit_breaker::SpiritBreakerKit>::cast_nether_strike,
    cast_planar_pocket: <World as crate::spirit_breaker::SpiritBreakerKit>::cast_planar_pocket,
    on_attack_landed_greater_bash:
        <World as crate::spirit_breaker::SpiritBreakerKit>::on_attack_landed_greater_bash,
    on_spirit_breaker_stun:
        <World as crate::spirit_breaker::SpiritBreakerKit>::on_spirit_breaker_stun,
    redirect_planar_pocket:
        <World as crate::spirit_breaker::SpiritBreakerKit>::redirect_planar_pocket,
    redirect_planar_pocket_item:
        <World as crate::spirit_breaker::SpiritBreakerKit>::redirect_planar_pocket_item,
    retarget_charge_on_death:
        <World as crate::spirit_breaker::SpiritBreakerKit>::retarget_charge_on_death,
    teardown_spirit_breaker:
        <World as crate::spirit_breaker::SpiritBreakerKit>::teardown_spirit_breaker,
    tick_spirit_breaker: <World as crate::spirit_breaker::SpiritBreakerKit>::tick_spirit_breaker,
};

pub const FALL_HOOKS: &[dotaoss_sim::game::FallHook] = &[];
