//! Rank and upgrade values for abilities with a replenishing pool.

use dotaoss_proto::{AbilityId as A, GameSpan, TickRate};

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

/// Charge values imported from Dota 7.42a (build 7029). A missing restore value uses the
/// ability's normal cooldown for the period.
#[derive(Clone, Copy)]
pub struct AbilityChargeSpec {
    pub capacity: &'static Lv,
    pub restore: Option<&'static Lv>,
}

/// Pools a hero level or a talent makes larger. Such room comes empty and recharges, while the new
/// charges of a rank, a Scepter or a Shard come at once (Dota 7.42a, build 7029). Dota leaves some
/// of these pools waiting for the next cast before they recharge; here the wait starts at once.
pub const GROWS_EMPTY: [A; 5] = [
    A::STONE_CALLER,
    A::CELESTIAL_QUIVER,
    A::HOODWINK_SCURRY,
    A::IMPALEMENT_ARTS,
    A::PROXIMITY_MINES,
];

/// Minimum cast interval retained while the ability uses charges.
pub const fn charged_cast_interval(ability: A) -> Option<u32> {
    charged_cast_interval_at(ability, TickRate::DOTA)
}

pub const fn charged_cast_interval_at(ability: A, rate: TickRate) -> Option<u32> {
    Some(match ability {
        A::FIRE_REMNANT | A::PROXIMITY_MINES | A::IMPALEMENT_ARTS => return None,
        A::DISRUPTION | A::EARTHSHOCK => return None,
        A::CRYPT_SWARM => rate.ticks(crate::rules::seconds(1)).count(),
        A::ESCAPE_ACT => rate.ticks(GameSpan::from_millis(500)).count(),
        A::ROCKET_FLARE => rate.ticks(GameSpan::from_millis(250)).count(),
        A::RUPTURE | A::RESONANT_PULSE => rate.ticks(GameSpan::from_millis(250)).count(),
        A::DEMONIC_PURGE => 0,
        A::DEAD_SHOT | A::SPECTRAL_SLUG => 1,
        _ => 0,
    })
}

pub fn ability_charge_spec(ability: A) -> Option<AbilityChargeSpec> {
    let (capacity, restore) = match ability {
        A::APHOTIC_SHIELD => (
            &APHOTIC_SHIELD.ability_charges,
            Some(&APHOTIC_SHIELD.ability_charge_restore_time),
        ),
        A::RUPTURE => (&RUPTURE.ability_charges, Some(&RUPTURE.ability_cooldown)),
        A::SPIN_WEB => (
            &SPIN_WEB.ability_charges,
            Some(&SPIN_WEB.ability_charge_restore_time),
        ),
        A::STICKY_SNARE => (
            &STICKY_SNARE.ability_charges,
            Some(&STICKY_SNARE.ability_charge_restore_time),
        ),
        A::DEATH_PACT => (
            &DEATH_PACT.ability_charges,
            Some(&DEATH_PACT.ability_charge_restore_time),
        ),
        A::ION_SHELL => (&ION_SHELL.ability_charges, None),
        A::CRYPT_SWARM => (
            &CRYPT_SWARM.ability_charges,
            Some(&CRYPT_SWARM.ability_charge_restore_time),
        ),
        A::SPIRIT_SIPHON => (
            &SPIRIT_SIPHON.ability_charges,
            Some(&SPIRIT_SIPHON.ability_charge_restore_time),
        ),
        A::GLIMPSE => (&GLIMPSE.ability_charges, None),
        A::DEVOUR => (
            &DEVOUR.ability_charges,
            Some(&DEVOUR.ability_charge_restore_time),
        ),
        A::STONE_CALLER => (
            &STONE_CALLER.ability_charges,
            Some(&STONE_CALLER.ability_charge_restore_time),
        ),
        A::FIRE_REMNANT => (
            &FIRE_REMNANT.ability_charges,
            Some(&FIRE_REMNANT.ability_charge_restore_time),
        ),
        A::SLEIGHT_OF_FIST => (
            &SLEIGHT_OF_FIST.ability_charges,
            Some(&SLEIGHT_OF_FIST.ability_charge_restore_time),
        ),
        A::HOODWINK_ACORN_SHOT => (&HOODWINK_ACORN_SHOT.ability_charges, None),
        A::HOODWINK_SCURRY => (
            &HOODWINK_SCURRY.ability_charges,
            Some(&HOODWINK_SCURRY.ability_charge_restore_time),
        ),
        A::SOLAR_BIND => (
            &SOLAR_BIND.ability_charges,
            Some(&SOLAR_BIND.ability_charge_restore_time),
        ),
        A::CATCHY_LICK => (&CATCHY_LICK.ability_charges, None),
        A::DEATH_CHARGE => (
            &DEATH_CHARGE.ability_charges,
            Some(&DEATH_CHARGE.ability_charge_restore_time),
        ),
        A::FROST_SHIELD => (
            &FROST_SHIELD.ability_charges,
            Some(&FROST_SHIELD.ability_charge_restore_time),
        ),
        A::CELESTIAL_QUIVER => (
            &CELESTIAL_QUIVER.ability_charges,
            Some(&CELESTIAL_QUIVER.ability_charge_restore_time),
        ),
        A::LEAP => (
            &LEAP.ability_charges,
            Some(&LEAP.ability_charge_restore_time),
        ),
        A::DEAD_SHOT => (&DEAD_SHOT.ability_charges, None),
        A::SPECTRAL_SLUG => (
            &SPECTRAL_SLUG.ability_charges,
            Some(&SPECTRAL_SLUG.ability_charge_restore_time),
        ),
        A::PHANTOM_STRIKE => (
            &PHANTOM_STRIKE.ability_charges,
            Some(&PHANTOM_STRIKE.ability_charge_restore_time),
        ),
        A::OBLIVION_SAVANT => (
            &OBLIVION_SAVANT.ability_charges,
            Some(&OBLIVION_SAVANT.ability_charge_restore_time),
        ),
        A::ROCKET_FLARE => (
            &ROCKET_FLARE.ability_charges,
            Some(&ROCKET_FLARE.ability_charge_restore_time),
        ),
        A::ESCAPE_ACT => (
            &ESCAPE_ACT.max_charges,
            Some(&ESCAPE_ACT.ability_charge_restore_time),
        ),
        A::IMPALEMENT_ARTS => (
            &IMPALEMENT_ARTS.ability_charges,
            Some(&IMPALEMENT_ARTS.ability_charge_restore_time),
        ),
        A::DEMONIC_PURGE => (
            &DEMONIC_PURGE.max_charges,
            Some(&DEMONIC_PURGE.charge_restore_time),
        ),
        A::DISRUPTION => (
            &DISRUPTION.ability_charges,
            Some(&DISRUPTION.ability_charge_restore_time),
        ),
        A::POUNCE => (&POUNCE.max_charges, Some(&POUNCE.charge_restore_time)),
        A::SHRAPNEL => (
            &SHRAPNEL.ability_charges,
            Some(&SHRAPNEL.ability_charge_restore_time),
        ),
        A::PROXIMITY_MINES => (
            &PROXIMITY_MINES.ability_charges,
            Some(&PROXIMITY_MINES.ability_charge_restore_time),
        ),
        A::TINY_TOSS => (&TINY_TOSS.ability_charges, None),
        A::EYES_IN_THE_FOREST => (
            &EYES_IN_THE_FOREST.ability_charges,
            Some(&EYES_IN_THE_FOREST.ability_charge_restore_time),
        ),
        A::EARTHSHOCK => (
            &EARTHSHOCK.ability_charges,
            Some(&EARTHSHOCK.ability_charge_restore_time),
        ),
        A::ASTRAL_STEP => (
            &ASTRAL_STEP.ability_charges,
            Some(&ASTRAL_STEP.ability_charge_restore_time),
        ),
        A::RESONANT_PULSE => (
            &RESONANT_PULSE.max_charges,
            Some(&RESONANT_PULSE.charge_restore_time),
        ),
        A::HEAVENLY_JUMP => (
            &HEAVENLY_JUMP.ability_charges,
            Some(&HEAVENLY_JUMP.ability_charge_restore_time),
        ),
        _ => return None,
    };
    Some(AbilityChargeSpec { capacity, restore })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::BonusRef;

    #[test]
    fn a_pool_grows_empty_when_a_hero_level_or_a_talent_adds_to_charges_it_already_has() {
        for ability in crate::ABILITIES.iter().map(|entry| entry.id) {
            let Some(spec) = ability_charge_spec(ability) else {
                assert!(!GROWS_EMPTY.contains(&ability), "{ability:?} has no pool");
                continue;
            };
            let grown = spec
                .capacity
                .bonus
                .iter()
                .any(|by| matches!(by, BonusRef::HeroLevel | BonusRef::Talent { .. }));
            let grows_empty = grown && spec.capacity.first().int() > 0;
            assert_eq!(GROWS_EMPTY.contains(&ability), grows_empty, "{ability:?}");
        }
    }
}
