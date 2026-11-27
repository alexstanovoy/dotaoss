//! One module for each hero: its numbers, its body, its abilities, its
//! talents and the pure functions of them. [`HEROES`](crate::HEROES) and
//! [`ABILITIES`](crate::ABILITIES) name what these modules hold.
//!
//! # Adding a hero
//!
//! 1. Register the ids: one line apiece appended to
//!    `bota_proto/registry/ids.txt`, each with its Dota key
//!    (`npc_dota_hero_x`, `x_ability`, the modifier `modifier_x_...`); a
//!    `HeroId`, `AbilityId` or `EffectId` constant in `bota_proto/src/ids.rs`
//!    only where code names it. Every row below carries its `id` and `key`.
//! 2. Copy a hero directory here to `heroes/x/`: `numbers.rs` (its constants,
//!    re-exported as `rules::NAME`), `kit.rs` (its `UnitDef`, one `AbilityDef`
//!    const per ability, its talent tree if it has one, and `HERO_DEF`),
//!    `formulas.rs` for pure functions the clients read, and `mod.rs`. Name
//!    the module in this file and in `rules.rs` (`pub use ...::numbers::*`).
//! 3. Add its `HERO_DEF` to `HERO_ROWS` in `hero.rs` and its ability consts
//!    to `HERO_ABILITIES` in `ability.rs`: `HEROES` and `ABILITIES` place
//!    every row at its id. A new modifier is a `ModifierKind` variant
//!    (`modifier.rs`) with its [`effect_id`](crate::ModifierKind::effect_id)
//!    arm, and its effect id gets a row in `effect.rs`.
//! 4. In `bota_server`: one `ABILITY_HOOKS` row an ability
//!    (`game/config/ability.rs`), the behaviour in `game/systems/x.rs`
//!    (named in `systems/mod.rs`), the modifier's `hash.rs` and `stats.rs`
//!    arms, and the end-to-end tests in `game/tests/x.rs`.
//! 5. Talents also need the `Talent` variants in `talent.rs`, each with its
//!    Dota key (`special_bonus_*`), and the server sites that ask
//!    `has_talent`.
//! 6. For a front end: the words and the art of each ability and effect are
//!    the front end's own, found by the Dota key; bota carries only the ids,
//!    the keys and the numbers.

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
pub mod bloodseeker;
pub mod bounty_hunter;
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
pub mod grimstroke;
pub mod gyrocopter;
pub mod hoodwink;
pub mod huskar;
pub mod invoker;
pub mod jakiro;
pub mod juggernaut;
pub mod keeper_of_the_light;
pub mod kez;
pub mod kunkka;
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
pub mod medusa;
pub mod meepo;
pub mod mirana;
pub mod monkey_king;
pub mod morphling;
pub mod muerta;
pub mod naga_siren;
pub mod necrophos;
pub mod night_stalker;
pub mod nyx_assassin;
pub mod obsidian_destroyer;
pub mod ogre_magi;
pub mod omniknight;
pub mod oracle;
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
pub mod rubick;
pub mod sand_king;
pub mod shadow_demon;
pub mod shadow_fiend;
pub mod shadow_shaman;
pub mod shared_talents_data;
pub mod shredder;
pub mod silencer;
pub mod skywrath_mage;
pub mod slardar;
pub mod slark;
pub mod snapfire;
pub mod sniper;
pub mod spectre;
pub mod spirit_breaker;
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

use crate::{AbilityData, AbilityDef, EffectDef, HeroData, HeroDef};

/// Everything a hero module registers in one place: its hero definition, its abilities, its
/// effects, and its imported Dota script rows. Adding a hero adds one `HeroEntry` to
/// [`REGISTERED_HEROES`] without editing `hero.rs`, `ability.rs`, `effect.rs`, or `hero_data.rs`.
pub struct HeroEntry {
    pub def: HeroDef,
    pub abilities: &'static [AbilityDef],
    pub effects: &'static [EffectDef],
    pub data: &'static HeroData,
    pub ability_data: &'static [&'static AbilityData],
}

/// Every registered hero, collected once.
pub(crate) const REGISTERED_HEROES: &[HeroEntry] = &[
    pudge::HERO,
    shadow_fiend::HERO,
    sven::HERO,
    lion::HERO,
    queen_of_pain::HERO,
    axe::HERO,
    witch_doctor::HERO,
    earthshaker::HERO,
    necrophos::HERO,
    sniper::HERO,
    tidehunter::HERO,
    viper::HERO,
    death_prophet::HERO,
    riki::HERO,
    slark::HERO,
    gyrocopter::HERO,
    razor::HERO,
    crystal_maiden::HERO,
    skywrath_mage::HERO,
    luna::HERO,
    wraith_king::HERO,
    juggernaut::HERO,
    zeus::HERO,
    lich::HERO,
    antimage::HERO,
    phantom_assassin::HERO,
    shadow_shaman::HERO,
    mars::HERO,
    legion_commander::HERO,
    ursa::HERO,
    spirit_breaker::HERO,
    dazzle::HERO,
    dragon_knight::HERO,
    undying::HERO,
    night_stalker::HERO,
    warlock::HERO,
    chaos_knight::HERO,
    ogre_magi::HERO,
    venomancer::HERO,
    bounty_hunter::HERO,
    abaddon::HERO,
    drow_ranger::HERO,
    lina::HERO,
    omniknight::HERO,
    vengefulspirit::HERO,
    jakiro::HERO,
    tusk::HERO,
    snapfire::HERO,
    dawnbreaker::HERO,
    primal_beast::HERO,
    dark_seer::HERO,
    huskar::HERO,
    medusa::HERO,
    centaur::HERO,
    bloodseeker::HERO,
    slardar::HERO,
    leshrac::HERO,
    bristleback::HERO,
    muerta::HERO,
    alchemist::HERO,
    windrunner::HERO,
    life_stealer::HERO,
    magnataur::HERO,
    nyx_assassin::HERO,
    ancient_apparition::HERO,
    disruptor::HERO,
    tiny::HERO,
    hoodwink::HERO,
    kunkka::HERO,
    sand_king::HERO,
    pugna::HERO,
    dark_willow::HERO,
    storm_spirit::HERO,
    doom_bringer::HERO,
    mirana::HERO,
    enigma::HERO,
    shredder::HERO,
    silencer::HERO,
    obsidian_destroyer::HERO,
    winter_wyvern::HERO,
    weaver::HERO,
    shadow_demon::HERO,
    faceless_void::HERO,
    furion::HERO,
    clinkz::HERO,
    rattletrap::HERO,
    bane::HERO,
    spectre::HERO,
    templar_assassin::HERO,
    puck::HERO,
    batrider::HERO,
    treant::HERO,
    enchantress::HERO,
    abyssal_underlord::HERO,
    ember_spirit::HERO,
    void_spirit::HERO,
    phoenix::HERO,
    pangolier::HERO,
    marci::HERO,
    grimstroke::HERO,
    monkey_king::HERO,
    troll_warlord::HERO,
    phantom_lancer::HERO,
    terrorblade::HERO,
    naga_siren::HERO,
    lycan::HERO,
    beastmaster::HERO,
    broodmother::HERO,
    techies::HERO,
    tinker::HERO,
    keeper_of_the_light::HERO,
    elder_titan::HERO,
    ringmaster::HERO,
    largo::HERO,
    oracle::HERO,
    wisp::HERO,
    earth_spirit::HERO,
    visage::HERO,
    invoker::HERO,
    kez::HERO,
    morphling::HERO,
    rubick::HERO,
    arc_warden::HERO,
    lone_druid::HERO,
    chen::HERO,
    brewmaster::HERO,
    meepo::HERO,
];

pub use antimage::ANTIMAGE;
pub use arc_warden::ARC_WARDEN;
pub use axe::{AXE, AXE_TALENTS, culling_blade_armor_bonus, one_man_army_strength};
pub use beastmaster::{BEASTMASTER, RAPTOR_UNITS, RAZORBACK_UNITS, THUNDERHIDE_UNIT};
pub use broodmother::{BROODMOTHER, SPIDERITE_UNIT, SPIDERLING_UNITS};
pub use chaos_knight::CHAOS_KNIGHT;
pub use death_prophet::{
    DEATH_PROPHET, DEATH_PROPHET_TALENTS, exorcism_end_heal, spirit_siphon_beat_damage,
    witchcraft_attack_damage_pct, witchcraft_move_speed_bp,
};
pub use earth_spirit::EARTH_SPIRIT;
pub use earthshaker::{EARTHSHAKER, EARTHSHAKER_TALENTS, slugger_body_damage};
pub use elder_titan::ELDER_TITAN;
pub use gyrocopter::{
    GYROCOPTER, GYROCOPTER_TALENTS, HOMING_MISSILE_UNIT, afterburner_duration_ticks,
    call_down_strike_pos,
};
pub use keeper_of_the_light::{KEEPER_OF_THE_LIGHT, WILL_O_WISP_UNIT};
pub use largo::LARGO;
pub use lion::{LION, LION_TALENTS, earth_spike_travel_distance, finger_of_death_damage};
pub use lycan::{LYCAN, LYCAN_WOLF_UNITS};
pub use naga_siren::NAGA_SIREN;
pub use ogre_magi::OGRE_MAGI;
pub use oracle::ORACLE;
pub use queen_of_pain::{
    QUEEN_OF_PAIN, QUEEN_OF_PAIN_TALENTS, shadow_strike_slow_pct, sonic_wave_tick_damage,
    succubus_lifesteal_bp,
};
pub use razor::{
    RAZOR, RAZOR_TALENTS, plasma_field_damage, plasma_field_radius_at, plasma_field_slow_pct,
    unstable_current_move_pct,
};
pub use riki::{
    RIKI, RIKI_TALENTS, backstab_bonus_potency_bp, backstab_damage, backstab_multiplier_milli,
    tricks_of_the_trade_damage,
};

pub use brewmaster::{BREWLING_KITS, BREWLING_UNITS, BREWMASTER};
pub use chen::CHEN;
pub use crystal_maiden::{
    CRYSTAL_CLONE_UNIT, CRYSTAL_MAIDEN, CRYSTAL_MAIDEN_TALENTS, brilliance_aura_regen_hundredths,
    freezing_field_explosions_due, freezing_field_total_explosions, frostbite_beats_due,
    frostbite_tick_damage, glacial_guard_barrier_amount, glacial_guard_barrier_pct,
};
pub use invoker::{FORGED_SPIRIT_UNITS, INVOKED_SPELLS, INVOKER};
pub use lone_druid::{LONE_DRUID, SPIRIT_BEAR_UNIT};
pub use meepo::MEEPO;
pub use necrophos::{
    NECROPHOS, NECROPHOS_TALENTS, heartstopper_scepter_dps_milli, heartstopper_tick_damage,
    reapers_scythe_damage, sadist_regen_milli,
};
pub use night_stalker::NIGHT_STALKER;
pub use phantom_assassin::PHANTOM_ASSASSIN;
pub use pudge::{PUDGE, dismember_bite_damage, dismember_bite_tick};
pub use ringmaster::RINGMASTER;
pub use shadow_fiend::{
    RequiemHold, SHADOW_FIEND, SHADOW_FIEND_RAZES, SHADOW_FIEND_TALENTS, cast_point_ms,
    feast_quickened, presence_armor, presence_magic_pct, raze_burn, raze_damage, raze_landing,
    raze_stack_damage, requiem_death_lines, requiem_fear_ticks, requiem_line_damage, requiem_lines,
    requiem_width, soul_cap, soul_damage,
};
pub use slark::{
    SLARK, SLARK_TALENTS, dark_pact_pulse_damage, essence_shift_duration_ticks,
    pounce_step_per_tick,
};
pub use snapfire::SNAPFIRE;
pub use sniper::{
    SNIPER, SNIPER_TALENTS, headshot_knockback_distance, keen_scope_damage,
    keen_scope_per_100_milli,
};
pub use sven::{
    SVEN, SVEN_TALENTS, storm_bolt_range, storm_bolt_speed, wrath_of_god_damage,
    wrath_of_god_per_strength_milli,
};
pub use tidehunter::{
    DEAD_IN_THE_WATER_ANCHOR, LEVIATHANS_CATCH_FISH, TIDEHUNTER, TIDEHUNTER_TALENTS,
    anchor_smash_radius, kraken_shell_block, leviathans_catch_bonuses,
};
pub use tusk::TUSK;
pub use viper::{VIPER, VIPER_TALENTS, nethertoxin_dps, predator_damage, viper_strike_slow};
pub use visage::{VISAGE, VISAGE_FAMILIAR_UNITS};
pub use warlock::{WARLOCK, WARLOCK_GOLEM_SCEPTER_UNITS, WARLOCK_GOLEM_UNITS, WARLOCK_IMP_UNIT};
pub use wisp::WISP;
pub use witch_doctor::{
    WITCH_DOCTOR, WITCH_DOCTOR_TALENTS, death_ward_interval_third_ms, maledict_burst_damage,
    paralyzing_cask_damage,
};
