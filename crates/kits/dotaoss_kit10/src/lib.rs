//! Hero kit implementations for `dotaoss_kit10`.

#![forbid(unsafe_code)]
#![recursion_limit = "256"]

pub mod vengefulspirit;
pub mod venomancer;
pub mod viper;
pub mod visage;
pub mod void_spirit;
pub mod warlock;
pub mod weaver;
pub mod windrunner;
pub mod winter_wyvern;
pub mod wisp;
pub mod witch_doctor;
pub mod wraith_king;
pub mod zeus;

pub mod kits {
    pub use crate::vengefulspirit::VengefulspiritKit;
    pub use crate::venomancer::VenomancerKit;
    pub use crate::viper::ViperKit;
    pub use crate::visage::VisageKit;
    pub use crate::void_spirit::VoidSpiritKit;
    pub use crate::warlock::WarlockKit;
    pub use crate::weaver::WeaverKit;
    pub use crate::windrunner::WindrunnerKit;
    pub use crate::winter_wyvern::WinterWyvernKit;
    pub use crate::wisp::WispKit;
    pub use crate::witch_doctor::WitchDoctorKit;
    pub use crate::wraith_king::WraithKingKit;
    pub use crate::zeus::ZeusKit;
}

use dotaoss_sim::game::World;
use dotaoss_sim::game::systems::kit_calls;

pub const VENGEFULSPIRIT: kit_calls::vengefulspirit::Calls = kit_calls::vengefulspirit::Calls {
    bounce_magic_missile: <World as crate::vengefulspirit::VengefulspiritKit>::bounce_magic_missile,
    cast_magic_missile: <World as crate::vengefulspirit::VengefulspiritKit>::cast_magic_missile,
    cast_nether_swap: <World as crate::vengefulspirit::VengefulspiritKit>::cast_nether_swap,
    cast_wave_of_terror: <World as crate::vengefulspirit::VengefulspiritKit>::cast_wave_of_terror,
    magic_missile_impact: <World as crate::vengefulspirit::VengefulspiritKit>::magic_missile_impact,
    on_hero_death_vengefulspirit:
        <World as crate::vengefulspirit::VengefulspiritKit>::on_hero_death_vengefulspirit,
    on_wave_of_terror_hit_hero:
        <World as crate::vengefulspirit::VengefulspiritKit>::on_wave_of_terror_hit_hero,
    on_wave_of_terror_step:
        <World as crate::vengefulspirit::VengefulspiritKit>::on_wave_of_terror_step,
    take_vengeance_illusion_respawn_pos:
        <World as crate::vengefulspirit::VengefulspiritKit>::take_vengeance_illusion_respawn_pos,
    teardown_vengefulspirit:
        <World as crate::vengefulspirit::VengefulspiritKit>::teardown_vengefulspirit,
    tick_vengefulspirit: <World as crate::vengefulspirit::VengefulspiritKit>::tick_vengefulspirit,
};
pub const VENOMANCER: kit_calls::venomancer::Calls = kit_calls::venomancer::Calls {
    cast_noxious_plague: <World as crate::venomancer::VenomancerKit>::cast_noxious_plague,
    cast_plague_ward: <World as crate::venomancer::VenomancerKit>::cast_plague_ward,
    cast_snakebite: <World as crate::venomancer::VenomancerKit>::cast_snakebite,
    cast_venomous_gale: <World as crate::venomancer::VenomancerKit>::cast_venomous_gale,
    land_spread_plague: <World as crate::venomancer::VenomancerKit>::land_spread_plague,
    noxious_plague_impact: <World as crate::venomancer::VenomancerKit>::noxious_plague_impact,
    on_attack_landed_venomancer:
        <World as crate::venomancer::VenomancerKit>::on_attack_landed_venomancer,
    on_noxious_plague_removed:
        <World as crate::venomancer::VenomancerKit>::on_noxious_plague_removed,
    tick_venomous_gales: <World as crate::venomancer::VenomancerKit>::tick_venomous_gales,
};
pub const VIPER: kit_calls::viper::Calls = kit_calls::viper::Calls {
    cast_nethertoxin: <World as crate::viper::ViperKit>::cast_nethertoxin,
    cast_nose_dive: <World as crate::viper::ViperKit>::cast_nose_dive,
    cast_poison_attack: <World as crate::viper::ViperKit>::cast_poison_attack,
    cast_viper_strike: <World as crate::viper::ViperKit>::cast_viper_strike,
    end_nethertoxin_flight: <World as crate::viper::ViperKit>::end_nethertoxin_flight,
    is_enemy: <World as crate::viper::ViperKit>::is_enemy,
    maybe_consume_poison_attack: <World as crate::viper::ViperKit>::maybe_consume_poison_attack,
    on_attack_landed_viper: <World as crate::viper::ViperKit>::on_attack_landed_viper,
    on_damage_corrosive_skin: <World as crate::viper::ViperKit>::on_damage_corrosive_skin,
    tick_nethertoxin: <World as crate::viper::ViperKit>::tick_nethertoxin,
    tick_viper: <World as crate::viper::ViperKit>::tick_viper,
    tick_viper_dot: <World as crate::viper::ViperKit>::tick_viper_dot,
    viper_strike_impact: <World as crate::viper::ViperKit>::viper_strike_impact,
};
pub const VISAGE: kit_calls::visage::Calls = kit_calls::visage::Calls {
    break_silent_as_the_grave: <World as crate::visage::VisageKit>::break_silent_as_the_grave,
    cast_cloak_stone_form: <World as crate::visage::VisageKit>::cast_cloak_stone_form,
    cast_familiar_recall: <World as crate::visage::VisageKit>::cast_familiar_recall,
    cast_grave_chill: <World as crate::visage::VisageKit>::cast_grave_chill,
    cast_silent_as_the_grave: <World as crate::visage::VisageKit>::cast_silent_as_the_grave,
    cast_soul_assumption: <World as crate::visage::VisageKit>::cast_soul_assumption,
    cast_stone_form_self_cast: <World as crate::visage::VisageKit>::cast_stone_form_self_cast,
    cast_summon_familiars_stone_form:
        <World as crate::visage::VisageKit>::cast_summon_familiars_stone_form,
    cast_summon_or_recall_familiars:
        <World as crate::visage::VisageKit>::cast_summon_or_recall_familiars,
    land_after_silent_as_the_grave:
        <World as crate::visage::VisageKit>::land_after_silent_as_the_grave,
    on_attack_landed_visage: <World as crate::visage::VisageKit>::on_attack_landed_visage,
    on_damage_visage: <World as crate::visage::VisageKit>::on_damage_visage,
    teardown_visage: <World as crate::visage::VisageKit>::teardown_visage,
    tick_visage: <World as crate::visage::VisageKit>::tick_visage,
};
pub const VOID_SPIRIT: kit_calls::void_spirit::Calls = kit_calls::void_spirit::Calls {
    cast_aether_remnant: <World as crate::void_spirit::VoidSpiritKit>::cast_aether_remnant,
    cast_astral_step: <World as crate::void_spirit::VoidSpiritKit>::cast_astral_step,
    cast_dissimilate: <World as crate::void_spirit::VoidSpiritKit>::cast_dissimilate,
    cast_resonant_pulse: <World as crate::void_spirit::VoidSpiritKit>::cast_resonant_pulse,
    on_spirit_modifier_removed:
        <World as crate::void_spirit::VoidSpiritKit>::on_spirit_modifier_removed,
    steer_dissimilate: <World as crate::void_spirit::VoidSpiritKit>::steer_dissimilate,
    teardown_void_spirit: <World as crate::void_spirit::VoidSpiritKit>::teardown_void_spirit,
    tick_void_spirit: <World as crate::void_spirit::VoidSpiritKit>::tick_void_spirit,
};
pub const WARLOCK: kit_calls::warlock::Calls = kit_calls::warlock::Calls {
    cast_chaotic_offering: <World as crate::warlock::WarlockKit>::cast_chaotic_offering,
    cast_fatal_bonds: <World as crate::warlock::WarlockKit>::cast_fatal_bonds,
    cast_shadow_word: <World as crate::warlock::WarlockKit>::cast_shadow_word,
    land_chaotic_offering: <World as crate::warlock::WarlockKit>::land_chaotic_offering,
    on_attack_landed_warlock: <World as crate::warlock::WarlockKit>::on_attack_landed_warlock,
    on_damage_warlock: <World as crate::warlock::WarlockKit>::on_damage_warlock,
    on_unit_death_warlock: <World as crate::warlock::WarlockKit>::on_unit_death_warlock,
    on_warlock_imp_lapsed: <World as crate::warlock::WarlockKit>::on_warlock_imp_lapsed,
    pulse_shadow_word: <World as crate::warlock::WarlockKit>::pulse_shadow_word,
    tick_warlock: <World as crate::warlock::WarlockKit>::tick_warlock,
    upheaval_begins: <World as crate::warlock::WarlockKit>::upheaval_begins,
    upheaval_ends: <World as crate::warlock::WarlockKit>::upheaval_ends,
    upheaval_holds: <World as crate::warlock::WarlockKit>::upheaval_holds,
};
pub const WEAVER: kit_calls::weaver::Calls = kit_calls::weaver::Calls {
    apply_time_lapse_to: <World as crate::weaver::WeaverKit>::apply_time_lapse_to,
    cast_geminate_attack: <World as crate::weaver::WeaverKit>::cast_geminate_attack,
    cast_shukuchi: <World as crate::weaver::WeaverKit>::cast_shukuchi,
    cast_the_swarm: <World as crate::weaver::WeaverKit>::cast_the_swarm,
    cast_time_lapse: <World as crate::weaver::WeaverKit>::cast_time_lapse,
    cast_time_lapse_ally: <World as crate::weaver::WeaverKit>::cast_time_lapse_ally,
    on_ability_cast_weaver: <World as crate::weaver::WeaverKit>::on_ability_cast_weaver,
    on_attack_launched_weaver: <World as crate::weaver::WeaverKit>::on_attack_launched_weaver,
    on_damage_weaver: <World as crate::weaver::WeaverKit>::on_damage_weaver,
    teardown_weaver: <World as crate::weaver::WeaverKit>::teardown_weaver,
    tick_weaver: <World as crate::weaver::WeaverKit>::tick_weaver,
};
pub const WINDRUNNER: kit_calls::windrunner::Calls = kit_calls::windrunner::Calls {
    can_focus_fire_at: <World as crate::windrunner::WindrunnerKit>::can_focus_fire_at,
    cast_focusfire: <World as crate::windrunner::WindrunnerKit>::cast_focusfire,
    cast_gale_force: <World as crate::windrunner::WindrunnerKit>::cast_gale_force,
    cast_shackleshot: <World as crate::windrunner::WindrunnerKit>::cast_shackleshot,
    cast_windrun: <World as crate::windrunner::WindrunnerKit>::cast_windrun,
    end_powershot_flight: <World as crate::windrunner::WindrunnerKit>::end_powershot_flight,
    on_ability_cast_windrunner:
        <World as crate::windrunner::WindrunnerKit>::on_ability_cast_windrunner,
    on_attack_landed_windrunner:
        <World as crate::windrunner::WindrunnerKit>::on_attack_landed_windrunner,
    powershot_begins: <World as crate::windrunner::WindrunnerKit>::powershot_begins,
    powershot_during: <World as crate::windrunner::WindrunnerKit>::powershot_during,
    powershot_fires: <World as crate::windrunner::WindrunnerKit>::powershot_fires,
    shackleshot_impact: <World as crate::windrunner::WindrunnerKit>::shackleshot_impact,
    teardown_windrunner: <World as crate::windrunner::WindrunnerKit>::teardown_windrunner,
    tick_windrunner: <World as crate::windrunner::WindrunnerKit>::tick_windrunner,
};
pub const WINTER_WYVERN: kit_calls::winter_wyvern::Calls = kit_calls::winter_wyvern::Calls {
    cast_arctic_burn: <World as crate::winter_wyvern::WinterWyvernKit>::cast_arctic_burn,
    cast_cold_embrace: <World as crate::winter_wyvern::WinterWyvernKit>::cast_cold_embrace,
    cast_splinter_blast: <World as crate::winter_wyvern::WinterWyvernKit>::cast_splinter_blast,
    cast_winters_curse: <World as crate::winter_wyvern::WinterWyvernKit>::cast_winters_curse,
    consume_edda: <World as crate::winter_wyvern::WinterWyvernKit>::consume_edda,
    edda_permit: <World as crate::winter_wyvern::WinterWyvernKit>::edda_permit,
    finish_arctic_burn: <World as crate::winter_wyvern::WinterWyvernKit>::finish_arctic_burn,
    on_attack_landed_winter_wyvern:
        <World as crate::winter_wyvern::WinterWyvernKit>::on_attack_landed_winter_wyvern,
    on_cold_embrace_expired:
        <World as crate::winter_wyvern::WinterWyvernKit>::on_cold_embrace_expired,
    pulse_arctic_burn: <World as crate::winter_wyvern::WinterWyvernKit>::pulse_arctic_burn,
    splinter_blast_primary_impact:
        <World as crate::winter_wyvern::WinterWyvernKit>::splinter_blast_primary_impact,
    teardown_winter_wyvern:
        <World as crate::winter_wyvern::WinterWyvernKit>::teardown_winter_wyvern,
    tick_winter_wyvern: <World as crate::winter_wyvern::WinterWyvernKit>::tick_winter_wyvern,
};
pub const WISP: kit_calls::wisp::Calls = kit_calls::wisp::Calls {
    cast_wisp_overcharge: <World as crate::wisp::WispKit>::cast_wisp_overcharge,
    cast_wisp_relocate: <World as crate::wisp::WispKit>::cast_wisp_relocate,
    cast_wisp_spirits: <World as crate::wisp::WispKit>::cast_wisp_spirits,
    cast_wisp_tether: <World as crate::wisp::WispKit>::cast_wisp_tether,
    cast_wisp_tether_break: <World as crate::wisp::WispKit>::cast_wisp_tether_break,
    on_attack_landed_wisp: <World as crate::wisp::WispKit>::on_attack_landed_wisp,
    on_damage_wisp: <World as crate::wisp::WispKit>::on_damage_wisp,
    teardown_wisp: <World as crate::wisp::WispKit>::teardown_wisp,
    tick_wisp: <World as crate::wisp::WispKit>::tick_wisp,
    toggle_wisp_spirits_in: <World as crate::wisp::WispKit>::toggle_wisp_spirits_in,
    toggle_wisp_spirits_out: <World as crate::wisp::WispKit>::toggle_wisp_spirits_out,
    wisp_spirits_radius: <World as crate::wisp::WispKit>::wisp_spirits_radius,
};
pub const WITCH_DOCTOR: kit_calls::witch_doctor::Calls = kit_calls::witch_doctor::Calls {
    cast_maledict: <World as crate::witch_doctor::WitchDoctorKit>::cast_maledict,
    cast_paralyzing_cask: <World as crate::witch_doctor::WitchDoctorKit>::cast_paralyzing_cask,
    cast_voodoo_switcheroo: <World as crate::witch_doctor::WitchDoctorKit>::cast_voodoo_switcheroo,
    clear_death_wards: <World as crate::witch_doctor::WitchDoctorKit>::clear_death_wards,
    consume_grisgris: <World as crate::witch_doctor::WitchDoctorKit>::consume_grisgris,
    death_ward_begins: <World as crate::witch_doctor::WitchDoctorKit>::death_ward_begins,
    death_ward_ends: <World as crate::witch_doctor::WitchDoctorKit>::death_ward_ends,
    death_ward_holds: <World as crate::witch_doctor::WitchDoctorKit>::death_ward_holds,
    death_ward_shot_impact: <World as crate::witch_doctor::WitchDoctorKit>::death_ward_shot_impact,
    maledict_spread_impact: <World as crate::witch_doctor::WitchDoctorKit>::maledict_spread_impact,
    on_death_grisgris: <World as crate::witch_doctor::WitchDoctorKit>::on_death_grisgris,
    paralyzing_cask_impact: <World as crate::witch_doctor::WitchDoctorKit>::paralyzing_cask_impact,
    sync_shard_abilities: <World as crate::witch_doctor::WitchDoctorKit>::sync_shard_abilities,
    tick_maledict: <World as crate::witch_doctor::WitchDoctorKit>::tick_maledict,
    tick_voodoo_restoration:
        <World as crate::witch_doctor::WitchDoctorKit>::tick_voodoo_restoration,
    tick_voodoo_restoration_heal:
        <World as crate::witch_doctor::WitchDoctorKit>::tick_voodoo_restoration_heal,
    tick_witch_doctor: <World as crate::witch_doctor::WitchDoctorKit>::tick_witch_doctor,
    toggle_voodoo_restoration:
        <World as crate::witch_doctor::WitchDoctorKit>::toggle_voodoo_restoration,
    voodoo_restoration_off: <World as crate::witch_doctor::WitchDoctorKit>::voodoo_restoration_off,
};
pub const WRAITH_KING: kit_calls::wraith_king::Calls = kit_calls::wraith_king::Calls {
    cast_bone_guard: <World as crate::wraith_king::WraithKingKit>::cast_bone_guard,
    cast_reincarnation: <World as crate::wraith_king::WraithKingKit>::cast_reincarnation,
    cast_wraithfire_blast: <World as crate::wraith_king::WraithKingKit>::cast_wraithfire_blast,
    finish_wk_reincarnation_cast:
        <World as crate::wraith_king::WraithKingKit>::finish_wk_reincarnation_cast,
    has_wraith_delay: <World as crate::wraith_king::WraithKingKit>::has_wraith_delay,
    on_damage_wraith_king: <World as crate::wraith_king::WraithKingKit>::on_damage_wraith_king,
    on_mortal_strike_landed: <World as crate::wraith_king::WraithKingKit>::on_mortal_strike_landed,
    on_unit_death_wraith_king:
        <World as crate::wraith_king::WraithKingKit>::on_unit_death_wraith_king,
    tick_wraith_king: <World as crate::wraith_king::WraithKingKit>::tick_wraith_king,
    try_skeleton_respawn_or_wraith_delay:
        <World as crate::wraith_king::WraithKingKit>::try_skeleton_respawn_or_wraith_delay,
    try_wk_reincarnation: <World as crate::wraith_king::WraithKingKit>::try_wk_reincarnation,
    try_wraith_delay: <World as crate::wraith_king::WraithKingKit>::try_wraith_delay,
    wk_reincarnation_ready: <World as crate::wraith_king::WraithKingKit>::wk_reincarnation_ready,
};
pub const ZEUS: kit_calls::zeus::Calls = kit_calls::zeus::Calls {
    apply_static_field_share: <World as crate::zeus::ZeusKit>::apply_static_field_share,
    bounce_blocked_arc_lightning: <World as crate::zeus::ZeusKit>::bounce_blocked_arc_lightning,
    cast_arc_lightning: <World as crate::zeus::ZeusKit>::cast_arc_lightning,
    cast_heavenly_jump: <World as crate::zeus::ZeusKit>::cast_heavenly_jump,
    cast_lightning_bolt: <World as crate::zeus::ZeusKit>::cast_lightning_bolt,
    cast_nimbus: <World as crate::zeus::ZeusKit>::cast_nimbus,
    cast_thundergods_wrath: <World as crate::zeus::ZeusKit>::cast_thundergods_wrath,
    on_attack_landed_zeus: <World as crate::zeus::ZeusKit>::on_attack_landed_zeus,
    on_attack_missed_zeus: <World as crate::zeus::ZeusKit>::on_attack_missed_zeus,
    pulse_zeus: <World as crate::zeus::ZeusKit>::pulse_zeus,
    toggle_lightning_hands: <World as crate::zeus::ZeusKit>::toggle_lightning_hands,
};

pub const FALL_HOOKS: &[dotaoss_sim::game::FallHook] = &[
    dotaoss_sim::game::FallHook {
        stage: dotaoss_sim::game::FallStage::KillCredit,
        place: 100,
        run: |world, died| {
            <World as crate::windrunner::WindrunnerKit>::on_unit_death_windrunner(
                world,
                died.victim.body,
            );
        },
    },
    dotaoss_sim::game::FallHook {
        stage: dotaoss_sim::game::FallStage::KillCredit,
        place: 300,
        run: |world, died| {
            <World as crate::vengefulspirit::VengefulspiritKit>::mark_retribution_on_fall(
                world,
                died.victim,
                died.killer,
            );
        },
    },
];
