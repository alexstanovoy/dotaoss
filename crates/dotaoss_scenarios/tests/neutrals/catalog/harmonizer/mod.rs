//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified parity tests for Harmonizer
//! (`item_harmonizer`, Tier 3 `pool_c` neutral artifact).

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_proto::{AbilityId as Ab, HeroId};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

/// Harmonizer (`item_harmonizer`, T3 artifact):
/// - `manacost_reduction = 7%` per READY non-passive ability with a cooldown or charges.
/// - Ignores passives (`Fiery Soul`) and 0-cooldown abilities (`Voodoo Restoration`).
/// - Shrinks dynamically as abilities go on cooldown (3 ready = 21% -> 2 ready = 14% -> 1 ready = 7%)!
#[test]
fn harmonizer_manacost_reduction_scales_per_ready_ability_and_ignores_passives() {
    let (mut s, [lina, foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(6)
            .at(ARENA_WEST)
            .skills(&[
                (Ab::DRAGON_SLAVE, 1),
                (Ab::LIGHT_STRIKE_ARRAY, 1),
                (Ab::FIERY_SOUL, 1), // passive -> NOT counted!
                (Ab::LAGUNA_BLADE, 1),
            ])
            .neutral(3, "item_harmonizer", None),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(400))
            .item("item_heart")
            .item("item_heart"),
    ])
    .passive()
    .build();

    // 1. 3 ready active abilities (Dragon Slave, LSA, Laguna Blade; Fiery Soul passive ignored -> 3 * 7% = 21% cut):
    //    R1 Laguna Blade base 150 mana -> 150 * 0.79 = 118.5 mana (from 500 -> ~381..384 with regen).
    s.set_mana(lina, 500);
    s.advance(100.ms());
    s.hero(lina).cast_on(Ab::LAGUNA_BLADE, foe).until_cast();
    s.observe(lina).mana.assert_in(Interval::data(
        "3 ready actives -> 21% cut on 150 mana = 118.5 (500 -> 381.5)",
        379..=385,
    ));

    // 2. Put Dragon Slave on CD -> 2 ready active abilities (14% cut):
    //    150 * 0.86 = 129 mana (from 500 -> ~371..374).
    s.hero(lina).refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.hero(lina).cast_on(Ab::DRAGON_SLAVE, foe).until_cast();
    s.set_mana(lina, 500);
    s.advance(100.ms());
    s.hero(lina).cast_on(Ab::LAGUNA_BLADE, foe).until_cast();
    s.observe(lina).mana.assert_in(Interval::data(
        "2 ready actives -> 14% cut on 150 mana = 129 (500 -> 371)",
        369..=375,
    ));

    // 3. Put BOTH Dragon Slave + LSA on CD -> 1 ready active ability (7% cut):
    //    150 * 0.93 = 139.5 mana (from 500 -> ~360.5..364).
    s.hero(lina).refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.hero(lina).cast_on(Ab::DRAGON_SLAVE, foe).until_cast();
    s.hero(lina)
        .cast_on(Ab::LIGHT_STRIKE_ARRAY, arena_east(400))
        .until_cast();
    s.set_mana(lina, 500);
    s.advance(100.ms());
    s.hero(lina).cast_on(Ab::LAGUNA_BLADE, foe).until_cast();
    s.observe(lina).mana.assert_in(Interval::data(
        "1 ready active -> 7% cut on 150 mana = 139.5 (500 -> 360.5)",
        358..=365,
    ));
}

/// Harmonizer spell lifesteal (`9%` per COOLING eligible ability):
/// - 0 cooling abilities (even with active item Dagon fired -> items on CD do NOT count!): 0% spell lifesteal.
/// - 2 cooling abilities (Dragon Slave + Light Strike Array on CD): 18% spell lifesteal on Dagon (`290` Magical -> `+52` HP!).
#[test]
fn harmonizer_spell_lifesteal_scales_per_cooling_ability_and_ignores_cooling_items() {
    let (mut s, [lina, foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(6)
            .at(ARENA_WEST)
            .skills(&[
                (Ab::DRAGON_SLAVE, 1),
                (Ab::LIGHT_STRIKE_ARRAY, 1),
                (Ab::LAGUNA_BLADE, 1),
            ])
            .item("item_dagon")
            .neutral(3, "item_harmonizer", None),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(400))
            .item("item_heart")
            .item("item_heart"),
    ])
    .passive()
    .build();

    // 1. Lina with 0 cooling abilities casts Dagon (`290.5` Magical on L1 Lion): 0% spell lifesteal!
    s.set_hp(lina, 400);
    s.advance(100.ms());
    s.hero(lina).use_item_on("item_dagon", foe).until_cast();
    s.advance(100.ms());
    s.observe(lina).hp.assert_in(Interval::data(
        "0 cooling abilities -> 0% spell lifesteal on Dagon (400 + regen)",
        399..=404,
    ));

    // 2. Lina puts Dragon Slave + LSA on CD (2 cooling abilities -> 18% spell lifesteal on 290.5 Dagon = +52.3 HP!):
    s.hero(lina).refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.hero(lina).cast_on(Ab::DRAGON_SLAVE, foe).until_cast();
    s.hero(lina)
        .cast_on(Ab::LIGHT_STRIKE_ARRAY, arena_east(600))
        .until_cast();
    s.advance(600.ms()); // wait for LSA delay to finish
    s.set_hp(lina, 400);
    s.advance(100.ms());
    s.hero(lina).use_item_on("item_dagon", foe).until_cast();
    s.advance(100.ms());
    s.observe(lina).hp.assert_in(Interval::data(
        "2 cooling abilities -> 18% of 290.5 Dagon = +52.3 HP (400 -> 452)",
        449..=457,
    ));
}

/// Harmonizer counts recharging ability charges (Sniper Shrapnel 2/3) as 1 cooling ability (`9%` spell lifesteal).
#[test]
fn harmonizer_spell_lifesteal_counts_recharging_shrapnel_charges() {
    let (mut s, [sniper, foe]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER)
            .level(1)
            .at(ARENA_WEST)
            .skills(&[(Ab::SHRAPNEL, 1)])
            .item("item_dagon")
            .neutral(3, "item_harmonizer", None),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(400))
            .item("item_heart")
            .item("item_heart"),
    ])
    .passive()
    .build();

    s.hero(sniper)
        .cast_on(Ab::SHRAPNEL, arena_east(1000)) // far away so Shrapnel doesn't hit foe
        .until_cast();
    s.set_hp(sniper, 300);
    s.advance(100.ms());
    s.hero(sniper).use_item_on("item_dagon", foe).until_cast();
    s.advance(100.ms());
    s.observe(sniper).hp.assert_in(Interval::data(
        "Recharging Shrapnel = 1 cooling ability -> 9% of 290.5 Dagon = +26.1 HP (300 -> 326)",
        324..=330,
    ));
}
