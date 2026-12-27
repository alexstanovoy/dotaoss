//! Hero kit implementations for `dotaoss_kit06`.

#![forbid(unsafe_code)]
#![recursion_limit = "256"]

pub mod medusa;
pub mod meepo;
pub mod mirana;
pub mod monkey_king;
pub mod morphling;
pub mod morphling_ticks;
pub mod muerta;
pub mod naga_siren;
pub mod necrophos;
pub mod night_stalker;
pub mod nyx_assassin;
pub mod obsidian_destroyer;
pub mod ogre_magi;
pub mod omniknight;
pub mod oracle;

pub mod kits {
    pub use crate::medusa::MedusaKit;
    pub use crate::meepo::MeepoKit;
    pub use crate::mirana::MiranaKit;
    pub use crate::monkey_king::MonkeyKingKit;
    pub use crate::morphling::{MorphlingKit, MorphlingKit2, MorphlingKit3};
    pub use crate::morphling_ticks::MorphlingTicksKit;
    pub use crate::muerta::MuertaKit;
    pub use crate::naga_siren::NagaSirenKit;
    pub use crate::necrophos::NecrophosKit;
    pub use crate::night_stalker::NightStalkerKit;
    pub use crate::nyx_assassin::NyxAssassinKit;
    pub use crate::obsidian_destroyer::ObsidianDestroyerKit;
    pub use crate::ogre_magi::OgreMagiKit;
    pub use crate::omniknight::OmniknightKit;
    pub use crate::oracle::OracleKit;
}

use dotaoss_sim::game::World;
use dotaoss_sim::game::systems::kit_calls;

pub const MEDUSA: kit_calls::medusa::Calls = kit_calls::medusa::Calls {
    cast_gorgon_grasp: <World as crate::medusa::MedusaKit>::cast_gorgon_grasp,
    cast_mystic_snake: <World as crate::medusa::MedusaKit>::cast_mystic_snake,
    cast_stone_gaze: <World as crate::medusa::MedusaKit>::cast_stone_gaze,
    on_targeted_by_spell_cold_blooded:
        <World as crate::medusa::MedusaKit>::on_targeted_by_spell_cold_blooded,
    teardown_medusa: <World as crate::medusa::MedusaKit>::teardown_medusa,
    tick_medusa: <World as crate::medusa::MedusaKit>::tick_medusa,
    toggle_split_shot: <World as crate::medusa::MedusaKit>::toggle_split_shot,
    trigger_medusa_split_shot: <World as crate::medusa::MedusaKit>::trigger_medusa_split_shot,
};
pub const MEEPO: kit_calls::meepo::Calls = kit_calls::meepo::Calls {
    cast_divided_we_stand: <World as crate::meepo::MeepoKit>::cast_divided_we_stand,
    cast_earthbind: <World as crate::meepo::MeepoKit>::cast_earthbind,
    cast_fling_release: <World as crate::meepo::MeepoKit>::cast_fling_release,
    cast_meepo_petrify: <World as crate::meepo::MeepoKit>::cast_meepo_petrify,
    cast_poof: <World as crate::meepo::MeepoKit>::cast_poof,
    meepo_main: <World as crate::meepo::MeepoKit>::meepo_main,
    on_attack_landed_meepo: <World as crate::meepo::MeepoKit>::on_attack_landed_meepo,
    poof_destinations: <World as crate::meepo::MeepoKit>::poof_destinations,
    teardown_meepo: <World as crate::meepo::MeepoKit>::teardown_meepo,
    tick_meepo: <World as crate::meepo::MeepoKit>::tick_meepo,
};
pub const MIRANA: kit_calls::mirana::Calls = kit_calls::mirana::Calls {
    autocast_quiver: <World as crate::mirana::MiranaKit>::autocast_quiver,
    break_moonlight_shadow_invis: <World as crate::mirana::MiranaKit>::break_moonlight_shadow_invis,
    cast_celestial_quiver: <World as crate::mirana::MiranaKit>::cast_celestial_quiver,
    cast_leap: <World as crate::mirana::MiranaKit>::cast_leap,
    cast_moonlight_shadow: <World as crate::mirana::MiranaKit>::cast_moonlight_shadow,
    cast_sacred_arrow: <World as crate::mirana::MiranaKit>::cast_sacred_arrow,
    cast_starfall: <World as crate::mirana::MiranaKit>::cast_starfall,
    consume_temporary_quiver_charge:
        <World as crate::mirana::MiranaKit>::consume_temporary_quiver_charge,
    has_leap_buff: <World as crate::mirana::MiranaKit>::has_leap_buff,
    land_starfall: <World as crate::mirana::MiranaKit>::land_starfall,
    on_quiver_landed: <World as crate::mirana::MiranaKit>::on_quiver_landed,
    teardown_mirana: <World as crate::mirana::MiranaKit>::teardown_mirana,
    tick_mirana: <World as crate::mirana::MiranaKit>::tick_mirana,
};
pub const MONKEY_KING: kit_calls::monkey_king::Calls = kit_calls::monkey_king::Calls {
    cast_boundless_strike: <World as crate::monkey_king::MonkeyKingKit>::cast_boundless_strike,
    cast_mischief: <World as crate::monkey_king::MonkeyKingKit>::cast_mischief,
    cast_primal_spring_early:
        <World as crate::monkey_king::MonkeyKingKit>::cast_primal_spring_early,
    cast_transfiguration: <World as crate::monkey_king::MonkeyKingKit>::cast_transfiguration,
    cast_tree_dance: <World as crate::monkey_king::MonkeyKingKit>::cast_tree_dance,
    cast_untransform: <World as crate::monkey_king::MonkeyKingKit>::cast_untransform,
    cast_wukongs_command: <World as crate::monkey_king::MonkeyKingKit>::cast_wukongs_command,
    cleanup_monkey_king: <World as crate::monkey_king::MonkeyKingKit>::cleanup_monkey_king,
    end_mischief: <World as crate::monkey_king::MonkeyKingKit>::end_mischief,
    finish_mk_leap: <World as crate::monkey_king::MonkeyKingKit>::finish_mk_leap,
    on_attack_landed_monkey_king:
        <World as crate::monkey_king::MonkeyKingKit>::on_attack_landed_monkey_king,
    on_damage_monkey_king: <World as crate::monkey_king::MonkeyKingKit>::on_damage_monkey_king,
    on_wukong_soldier_hit: <World as crate::monkey_king::MonkeyKingKit>::on_wukong_soldier_hit,
    primal_spring_begins: <World as crate::monkey_king::MonkeyKingKit>::primal_spring_begins,
    primal_spring_ends: <World as crate::monkey_king::MonkeyKingKit>::primal_spring_ends,
    primal_spring_holds: <World as crate::monkey_king::MonkeyKingKit>::primal_spring_holds,
    tick_monkey_king: <World as crate::monkey_king::MonkeyKingKit>::tick_monkey_king,
};
pub const MORPHLING: kit_calls::morphling::Calls = kit_calls::morphling::Calls {
    cast_adaptive_strike: <World as crate::morphling::MorphlingKit>::cast_adaptive_strike,
    cast_morph: <World as crate::morphling::MorphlingKit2>::cast_morph,
    cast_morph_replicate: <World as crate::morphling::MorphlingKit2>::cast_morph_replicate,
    cast_shift_agility: <World as crate::morphling::MorphlingKit>::cast_shift_agility,
    cast_shift_strength: <World as crate::morphling::MorphlingKit>::cast_shift_strength,
    cast_waveform: <World as crate::morphling::MorphlingKit>::cast_waveform,
    gather_ebb_and_flow: <World as crate::morphling::MorphlingKit3>::gather_ebb_and_flow,
    queue_morph_echoes: <World as crate::morphling::MorphlingKit2>::queue_morph_echoes,
};
pub const MORPHLING_TICKS: kit_calls::morphling_ticks::Calls = kit_calls::morphling_ticks::Calls {
    teardown_morphling: <World as crate::morphling_ticks::MorphlingTicksKit>::teardown_morphling,
    tick_morphling: <World as crate::morphling_ticks::MorphlingTicksKit>::tick_morphling,
};
pub const MUERTA: kit_calls::muerta::Calls = kit_calls::muerta::Calls {
    cast_dead_shot: <World as crate::muerta::MuertaKit>::cast_dead_shot,
    cast_pierce_the_veil: <World as crate::muerta::MuertaKit>::cast_pierce_the_veil,
    cast_spectral_slug: <World as crate::muerta::MuertaKit>::cast_spectral_slug,
    cast_the_calling: <World as crate::muerta::MuertaKit>::cast_the_calling,
    copy_dead_shot_level: <World as crate::muerta::MuertaKit>::copy_dead_shot_level,
    dead_shot_impact: <World as crate::muerta::MuertaKit>::dead_shot_impact,
    maybe_trigger_gunslinger: <World as crate::muerta::MuertaKit>::maybe_trigger_gunslinger,
    spectral_slug_impact: <World as crate::muerta::MuertaKit>::spectral_slug_impact,
    take_dead_shot_aim: <World as crate::muerta::MuertaKit>::take_dead_shot_aim,
    teardown_muerta: <World as crate::muerta::MuertaKit>::teardown_muerta,
    tick_muerta: <World as crate::muerta::MuertaKit>::tick_muerta,
    toggle_gunslinger: <World as crate::muerta::MuertaKit>::toggle_gunslinger,
};
pub const NAGA_SIREN: kit_calls::naga_siren::Calls = kit_calls::naga_siren::Calls {
    cast_ensnare: <World as crate::naga_siren::NagaSirenKit>::cast_ensnare,
    cast_mirror_image: <World as crate::naga_siren::NagaSirenKit>::cast_mirror_image,
    cast_song_of_the_siren: <World as crate::naga_siren::NagaSirenKit>::cast_song_of_the_siren,
    cast_song_of_the_siren_cancel:
        <World as crate::naga_siren::NagaSirenKit>::cast_song_of_the_siren_cancel,
    clear_naga_siren_state: <World as crate::naga_siren::NagaSirenKit>::clear_naga_siren_state,
    illusion_family: <World as crate::naga_siren::NagaSirenKit>::illusion_family,
    on_attack_landed_naga_siren:
        <World as crate::naga_siren::NagaSirenKit>::on_attack_landed_naga_siren,
    on_ensnare_impact: <World as crate::naga_siren::NagaSirenKit>::on_ensnare_impact,
    reel_in_begins: <World as crate::naga_siren::NagaSirenKit>::reel_in_begins,
    reel_in_ends: <World as crate::naga_siren::NagaSirenKit>::reel_in_ends,
    reel_in_holds: <World as crate::naga_siren::NagaSirenKit>::reel_in_holds,
    tick_naga_siren: <World as crate::naga_siren::NagaSirenKit>::tick_naga_siren,
    tick_song: <World as crate::naga_siren::NagaSirenKit>::tick_song,
};
pub const NECROPHOS: kit_calls::necrophos::Calls = kit_calls::necrophos::Calls {
    cast_death_pulse: <World as crate::necrophos::NecrophosKit>::cast_death_pulse,
    cast_death_seeker: <World as crate::necrophos::NecrophosKit>::cast_death_seeker,
    cast_ghost_shroud: <World as crate::necrophos::NecrophosKit>::cast_ghost_shroud,
    cast_reapers_scythe: <World as crate::necrophos::NecrophosKit>::cast_reapers_scythe,
    death_pulse_impact: <World as crate::necrophos::NecrophosKit>::death_pulse_impact,
    death_seeker_impact: <World as crate::necrophos::NecrophosKit>::death_seeker_impact,
    on_death_necrophos: <World as crate::necrophos::NecrophosKit>::on_death_necrophos,
    release_death_seeker: <World as crate::necrophos::NecrophosKit>::release_death_seeker,
    tick_heartstopper: <World as crate::necrophos::NecrophosKit>::tick_heartstopper,
    tick_necrophos: <World as crate::necrophos::NecrophosKit>::tick_necrophos,
    tick_reapers_scythe: <World as crate::necrophos::NecrophosKit>::tick_reapers_scythe,
};
pub const NIGHT_STALKER: kit_calls::night_stalker::Calls = kit_calls::night_stalker::Calls {
    cast_crippling_fear: <World as crate::night_stalker::NightStalkerKit>::cast_crippling_fear,
    cast_dark_ascension: <World as crate::night_stalker::NightStalkerKit>::cast_dark_ascension,
    cast_midnight_feast: <World as crate::night_stalker::NightStalkerKit>::cast_midnight_feast,
    cast_void: <World as crate::night_stalker::NightStalkerKit>::cast_void,
    clear_dark_ascension_on_reset:
        <World as crate::night_stalker::NightStalkerKit>::clear_dark_ascension_on_reset,
    on_attack_landed_night_stalker:
        <World as crate::night_stalker::NightStalkerKit>::on_attack_landed_night_stalker,
    tick_night_stalker: <World as crate::night_stalker::NightStalkerKit>::tick_night_stalker,
    void_past_block: <World as crate::night_stalker::NightStalkerKit>::void_past_block,
};
pub const NYX_ASSASSIN: kit_calls::nyx_assassin::Calls = kit_calls::nyx_assassin::Calls {
    break_vendetta: <World as crate::nyx_assassin::NyxAssassinKit>::break_vendetta,
    cast_burrow: <World as crate::nyx_assassin::NyxAssassinKit>::cast_burrow,
    cast_mind_flare: <World as crate::nyx_assassin::NyxAssassinKit>::cast_mind_flare,
    cast_nyx_impale: <World as crate::nyx_assassin::NyxAssassinKit>::cast_nyx_impale,
    cast_spiked_carapace: <World as crate::nyx_assassin::NyxAssassinKit>::cast_spiked_carapace,
    cast_unburrow: <World as crate::nyx_assassin::NyxAssassinKit>::cast_unburrow,
    cast_vendetta: <World as crate::nyx_assassin::NyxAssassinKit>::cast_vendetta,
    consume_vendetta_on_attack:
        <World as crate::nyx_assassin::NyxAssassinKit>::consume_vendetta_on_attack,
    has_vendetta: <World as crate::nyx_assassin::NyxAssassinKit>::has_vendetta,
    on_damage_nyx_assassin: <World as crate::nyx_assassin::NyxAssassinKit>::on_damage_nyx_assassin,
    on_vendetta_attack_landed:
        <World as crate::nyx_assassin::NyxAssassinKit>::on_vendetta_attack_landed,
    teardown_nyx_assassin: <World as crate::nyx_assassin::NyxAssassinKit>::teardown_nyx_assassin,
    tick_nyx_assassin: <World as crate::nyx_assassin::NyxAssassinKit>::tick_nyx_assassin,
    trigger_spiked_carapace:
        <World as crate::nyx_assassin::NyxAssassinKit>::trigger_spiked_carapace,
};
pub const OBSIDIAN_DESTROYER: kit_calls::obsidian_destroyer::Calls = kit_calls::obsidian_destroyer::Calls {
    cast_arcane_orb: <World as crate::obsidian_destroyer::ObsidianDestroyerKit>::cast_arcane_orb,
    cast_astral_imprisonment: <World as crate::obsidian_destroyer::ObsidianDestroyerKit>::cast_astral_imprisonment,
    cast_objurgation: <World as crate::obsidian_destroyer::ObsidianDestroyerKit>::cast_objurgation,
    cast_sanity_eclipse: <World as crate::obsidian_destroyer::ObsidianDestroyerKit>::cast_sanity_eclipse,
    complete_objurgation_scepter_triggers: <World as crate::obsidian_destroyer::ObsidianDestroyerKit>::complete_objurgation_scepter_triggers,
    maybe_consume_arcane_orb: <World as crate::obsidian_destroyer::ObsidianDestroyerKit>::maybe_consume_arcane_orb,
    on_astral_imprisonment_expired: <World as crate::obsidian_destroyer::ObsidianDestroyerKit>::on_astral_imprisonment_expired,
    on_attack_landed_obsidian_destroyer: <World as crate::obsidian_destroyer::ObsidianDestroyerKit>::on_attack_landed_obsidian_destroyer,
    on_spell_cast_equilibrium: <World as crate::obsidian_destroyer::ObsidianDestroyerKit>::on_spell_cast_equilibrium,
    refresh_objurgation_on_death: <World as crate::obsidian_destroyer::ObsidianDestroyerKit>::refresh_objurgation_on_death,
    sync_astral_mana_steal: <World as crate::obsidian_destroyer::ObsidianDestroyerKit>::sync_astral_mana_steal,
    teardown_obsidian_destroyer: <World as crate::obsidian_destroyer::ObsidianDestroyerKit>::teardown_obsidian_destroyer,
    tick_obsidian_destroyer: <World as crate::obsidian_destroyer::ObsidianDestroyerKit>::tick_obsidian_destroyer,
};
pub const OGRE_MAGI: kit_calls::ogre_magi::Calls = kit_calls::ogre_magi::Calls {
    cast_bloodlust: <World as crate::ogre_magi::OgreMagiKit>::cast_bloodlust,
    cast_fire_shield: <World as crate::ogre_magi::OgreMagiKit>::cast_fire_shield,
    cast_fireblast: <World as crate::ogre_magi::OgreMagiKit>::cast_fireblast,
    cast_ignite: <World as crate::ogre_magi::OgreMagiKit>::cast_ignite,
    cast_unrefined_fireblast: <World as crate::ogre_magi::OgreMagiKit>::cast_unrefined_fireblast,
    ignite_impact: <World as crate::ogre_magi::OgreMagiKit>::ignite_impact,
    launch_fire_shield_retaliation:
        <World as crate::ogre_magi::OgreMagiKit>::launch_fire_shield_retaliation,
    on_attack_landed_ogre_magi:
        <World as crate::ogre_magi::OgreMagiKit>::on_attack_landed_ogre_magi,
    on_damage_ogre_magi: <World as crate::ogre_magi::OgreMagiKit>::on_damage_ogre_magi,
    on_item_cast_ogre_magi: <World as crate::ogre_magi::OgreMagiKit>::on_item_cast_ogre_magi,
    tick_ogre_magi: <World as crate::ogre_magi::OgreMagiKit>::tick_ogre_magi,
};
pub const OMNIKNIGHT: kit_calls::omniknight::Calls = kit_calls::omniknight::Calls {
    cast_guardian_angel: <World as crate::omniknight::OmniknightKit>::cast_guardian_angel,
    cast_hammer_of_purity: <World as crate::omniknight::OmniknightKit>::cast_hammer_of_purity,
    cast_purification: <World as crate::omniknight::OmniknightKit>::cast_purification,
    cast_repel: <World as crate::omniknight::OmniknightKit>::cast_repel,
    maybe_consume_hammer_of_purity:
        <World as crate::omniknight::OmniknightKit>::maybe_consume_hammer_of_purity,
    on_attack_landed_omniknight:
        <World as crate::omniknight::OmniknightKit>::on_attack_landed_omniknight,
    teardown_omniknight: <World as crate::omniknight::OmniknightKit>::teardown_omniknight,
    tick_omniknight: <World as crate::omniknight::OmniknightKit>::tick_omniknight,
};
pub const ORACLE: kit_calls::oracle::Calls = kit_calls::oracle::Calls {
    cast_false_promise: <World as crate::oracle::OracleKit>::cast_false_promise,
    cast_fates_edict: <World as crate::oracle::OracleKit>::cast_fates_edict,
    cast_purifying_flames: <World as crate::oracle::OracleKit>::cast_purifying_flames,
    cast_rain_of_destiny: <World as crate::oracle::OracleKit>::cast_rain_of_destiny,
    fortunes_end_begins: <World as crate::oracle::OracleKit>::fortunes_end_begins,
    fortunes_end_holds: <World as crate::oracle::OracleKit>::fortunes_end_holds,
    fortunes_end_release: <World as crate::oracle::OracleKit>::fortunes_end_release,
    impact_fortunes_end_projectile:
        <World as crate::oracle::OracleKit>::impact_fortunes_end_projectile,
    on_damage_oracle: <World as crate::oracle::OracleKit>::on_damage_oracle,
    on_false_promise_expired: <World as crate::oracle::OracleKit>::on_false_promise_expired,
    settle_false_promises: <World as crate::oracle::OracleKit>::settle_false_promises,
    teardown_oracle: <World as crate::oracle::OracleKit>::teardown_oracle,
    tick_oracle: <World as crate::oracle::OracleKit>::tick_oracle,
};

pub const FALL_HOOKS: &[dotaoss_sim::game::FallHook] = &[dotaoss_sim::game::FallHook {
    stage: dotaoss_sim::game::FallStage::AfterDeath,
    place: 300,
    run: |world, died| {
        <World as crate::muerta::MuertaKit>::on_hero_death_muerta(world, died.victim, died.killer);
    },
}];
