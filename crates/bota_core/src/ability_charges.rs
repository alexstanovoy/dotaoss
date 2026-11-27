//! Rank and upgrade values for abilities with a replenishing pool.

use bota_proto::AbilityId as A;

use crate::Lv;
use crate::heroes::{
    abaddon::data::ABADDON_APHOTIC_SHIELD_V as APHOTIC_SHIELD,
    bloodseeker::data::BLOODSEEKER_RUPTURE_V as RUPTURE,
    broodmother::data::BROODMOTHER_SPIN_WEB_V as SPIN_WEB,
    broodmother::data::BROODMOTHER_STICKY_SNARE_V as STICKY_SNARE,
    clinkz::data::CLINKZ_DEATH_PACT_V as DEATH_PACT,
    dark_seer::data::DARK_SEER_ION_SHELL_V as ION_SHELL,
    death_prophet::data::DEATH_PROPHET_CARRION_SWARM_V as CRYPT_SWARM,
    death_prophet::data::DEATH_PROPHET_SPIRIT_SIPHON_V as SPIRIT_SIPHON,
    disruptor::data::DISRUPTOR_GLIMPSE_V as GLIMPSE,
    doom_bringer::data::DOOM_BRINGER_DEVOUR_V as DEVOUR,
    earth_spirit::data::EARTH_SPIRIT_STONE_CALLER_V as STONE_CALLER,
    ember_spirit::data::EMBER_SPIRIT_FIRE_REMNANT_V as FIRE_REMNANT,
    ember_spirit::data::EMBER_SPIRIT_SLEIGHT_OF_FIST_V as SLEIGHT_OF_FIST,
    hoodwink::data::HOODWINK_ACORN_SHOT_V as HOODWINK_ACORN_SHOT,
    hoodwink::data::HOODWINK_SCURRY_V as HOODWINK_SCURRY,
    keeper_of_the_light::data::KEEPER_OF_THE_LIGHT_RADIANT_BIND_V as SOLAR_BIND,
    largo::data::LARGO_CATCHY_LICK_V as CATCHY_LICK,
    lich::data::LICH_DEATH_CHARGE_V as DEATH_CHARGE,
    lich::data::LICH_FROST_SHIELD_V as FROST_SHIELD,
    mirana::data::MIRANA_CELESTIAL_QUIVER_V as CELESTIAL_QUIVER,
    mirana::data::MIRANA_LEAP_V as LEAP, muerta::data::MUERTA_DEAD_SHOT_V as DEAD_SHOT,
    muerta::data::MUERTA_SPECTRAL_SLUG_V as SPECTRAL_SLUG,
    phantom_assassin::data::PHANTOM_ASSASSIN_PHANTOM_STRIKE_V as PHANTOM_STRIKE,
    pugna::data::PUGNA_OBLIVION_SAVANT_V as OBLIVION_SAVANT,
    rattletrap::data::RATTLETRAP_ROCKET_FLARE_V as ROCKET_FLARE,
    ringmaster::data::RINGMASTER_IMPALEMENT_V as IMPALEMENT_ARTS,
    ringmaster::data::RINGMASTER_THE_BOX_V as ESCAPE_ACT,
    shadow_demon::data::SHADOW_DEMON_DEMONIC_PURGE_V as DEMONIC_PURGE,
    shadow_demon::data::SHADOW_DEMON_DISRUPTION_V as DISRUPTION,
    slark::data::SLARK_POUNCE_V as POUNCE, sniper::data::SNIPER_SHRAPNEL_V as SHRAPNEL,
    techies::data::TECHIES_LAND_MINES_V as PROXIMITY_MINES, tiny::data::TINY_TOSS_V as TINY_TOSS,
    treant::data::TREANT_EYES_IN_THE_FOREST_V as EYES_IN_THE_FOREST,
    ursa::data::URSA_EARTHSHOCK_V as EARTHSHOCK,
    void_spirit::data::VOID_SPIRIT_ASTRAL_STEP_V as ASTRAL_STEP,
    void_spirit::data::VOID_SPIRIT_RESONANT_PULSE_V as RESONANT_PULSE,
    zeus::data::ZUUS_HEAVENLY_JUMP_V as HEAVENLY_JUMP,
};

/// Charge values imported from Build 6997. A missing restore value uses the
/// ability's normal cooldown for the period.
#[derive(Clone, Copy)]
pub struct AbilityChargeSpec {
    pub capacity: &'static Lv,
    pub restore: Option<&'static Lv>,
}

/// Minimum cast interval retained while the ability uses charges.
pub const fn charged_cast_interval(ability: A) -> Option<u32> {
    Some(match ability {
        A::FIRE_REMNANT | A::PROXIMITY_MINES | A::IMPALEMENT_ARTS => return None,
        A::DISRUPTION | A::EARTHSHOCK => return None,
        A::CRYPT_SWARM => crate::rules::TICKS_PER_SECOND,
        A::ESCAPE_ACT => 15,
        A::ROCKET_FLARE => crate::ticks_of_ms(250),
        A::DEMONIC_PURGE | A::DEMONIC_CLEANSE | A::DEAD_SHOT | A::SPECTRAL_SLUG => 1,
        _ => 0,
    })
}

pub fn ability_charge_spec(ability: A) -> Option<AbilityChargeSpec> {
    macro_rules! pool {
        ($data:ident) => {
            (
                &$data.ability_charges,
                Some(&$data.ability_charge_restore_time),
            )
        };
        ($data:ident, cooldown) => {
            (&$data.ability_charges, None)
        };
    }
    let (capacity, restore) = match ability {
        A::APHOTIC_SHIELD => pool!(APHOTIC_SHIELD),
        A::RUPTURE => (&RUPTURE.ability_charges, Some(&RUPTURE.ability_cooldown)),
        A::SPIN_WEB => pool!(SPIN_WEB),
        A::STICKY_SNARE => pool!(STICKY_SNARE),
        A::DEATH_PACT => pool!(DEATH_PACT),
        A::ION_SHELL => pool!(ION_SHELL, cooldown),
        A::CRYPT_SWARM => pool!(CRYPT_SWARM),
        A::SPIRIT_SIPHON => pool!(SPIRIT_SIPHON),
        A::GLIMPSE => pool!(GLIMPSE, cooldown),
        A::DEVOUR => pool!(DEVOUR),
        A::STONE_CALLER => pool!(STONE_CALLER),
        A::FIRE_REMNANT => pool!(FIRE_REMNANT),
        A::SLEIGHT_OF_FIST => pool!(SLEIGHT_OF_FIST),
        A::HOODWINK_ACORN_SHOT => pool!(HOODWINK_ACORN_SHOT, cooldown),
        A::HOODWINK_SCURRY => pool!(HOODWINK_SCURRY),
        A::SOLAR_BIND => pool!(SOLAR_BIND),
        A::CATCHY_LICK => pool!(CATCHY_LICK, cooldown),
        A::DEATH_CHARGE => pool!(DEATH_CHARGE),
        A::FROST_SHIELD => pool!(FROST_SHIELD),
        A::CELESTIAL_QUIVER => pool!(CELESTIAL_QUIVER),
        A::LEAP => pool!(LEAP),
        A::DEAD_SHOT => pool!(DEAD_SHOT, cooldown),
        A::SPECTRAL_SLUG => pool!(SPECTRAL_SLUG),
        A::PHANTOM_STRIKE => pool!(PHANTOM_STRIKE),
        A::OBLIVION_SAVANT => pool!(OBLIVION_SAVANT),
        A::ROCKET_FLARE => pool!(ROCKET_FLARE),
        A::ESCAPE_ACT => (
            &ESCAPE_ACT.max_charges,
            Some(&ESCAPE_ACT.ability_charge_restore_time),
        ),
        A::IMPALEMENT_ARTS => pool!(IMPALEMENT_ARTS),
        A::DEMONIC_PURGE | A::DEMONIC_CLEANSE => (
            &DEMONIC_PURGE.max_charges,
            Some(&DEMONIC_PURGE.charge_restore_time),
        ),
        A::DISRUPTION => pool!(DISRUPTION),
        A::POUNCE => (&POUNCE.max_charges, Some(&POUNCE.charge_restore_time)),
        A::SHRAPNEL => pool!(SHRAPNEL),
        A::PROXIMITY_MINES => pool!(PROXIMITY_MINES),
        A::TINY_TOSS => pool!(TINY_TOSS, cooldown),
        A::EYES_IN_THE_FOREST => pool!(EYES_IN_THE_FOREST),
        A::EARTHSHOCK => pool!(EARTHSHOCK),
        A::ASTRAL_STEP => pool!(ASTRAL_STEP),
        A::RESONANT_PULSE => (
            &RESONANT_PULSE.max_charges,
            Some(&RESONANT_PULSE.charge_restore_time),
        ),
        A::HEAVENLY_JUMP => pool!(HEAVENLY_JUMP),
        _ => return None,
    };
    Some(AbilityChargeSpec { capacity, restore })
}
