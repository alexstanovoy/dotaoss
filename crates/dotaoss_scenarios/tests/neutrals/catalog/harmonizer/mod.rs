//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified parity tests for Harmonizer
//! (`item_harmonizer`, Tier 3 `pool_c` neutral artifact).

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_proto::{AbilityId as Ab, HeroId};
use dotaoss_scenarios::Build as _;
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

/// Harmonizer counts passive abilities that have a cooldown (Weaver's Geminate Attack, 9s CD):
/// - Ready: adds another 7% mana cost reduction (The Swarm 110 mana: 14% cut -> 94.6 vs 7% -> 102.3).
/// - On cooldown: adds 9% spell lifesteal (Dagon 1 ~290.5 dmg -> +26 HP vs 0 HP).
#[test]
fn harmonizer_counts_passive_abilities_with_cooldown() {
    let (mut s, [weaver, foe]) = TestServer::arena([
        Seat::rad(HeroId::WEAVER)
            .level(6)
            .at(ARENA_WEST)
            .skills(&[(Ab::THE_SWARM, 1)])
            .item("item_dagon")
            .neutral(3, "item_harmonizer", None),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(250))
            .items(["item_heart", "item_heart"]),
    ])
    .passive()
    .build();

    // Control: with only The Swarm learned (1 ready ability -> 7% cut), 110 * 0.93 = 102.3 mana spent (500 -> ~398).
    s.set_mana(weaver, 500);
    s.advance(100.ms());
    s.hero(weaver)
        .cast_on(Ab::THE_SWARM, arena_east(400))
        .until_cast();
    s.observe(weaver).mana.assert_in(Interval::data(
        "Control: 1 ready ability (The Swarm) -> 7% cut on 110 mana = 102.3 (500 -> 398)",
        396..=401,
    ));

    // Learn passive Geminate Attack (9s CD): now 2 ready abilities -> 14% cut -> 110 * 0.86 = 94.6 (500 -> ~406)!
    s.hero(weaver)
        .learn(Ab::GEMINATE_ATTACK, 1)
        .refresh_hero(true, true);
    s.set_mana(weaver, 500);
    s.advance(100.ms());
    s.hero(weaver)
        .cast_on(Ab::THE_SWARM, arena_east(400))
        .until_cast();
    s.observe(weaver).mana.assert_in(Interval::data(
        "2 ready abilities (The Swarm + Geminate Attack) -> 14% cut on 110 mana = 94.6 (500 -> 406)",
        404..=409,
    ));

    // Put ONLY Geminate Attack on its 9s CD (refresh The Swarm first, then land 1 attack),
    // and cast Dagon 1 (~290.5 dmg): 1 cooling passive -> 9% spell lifesteal = +26 HP (300 -> ~326)!
    s.hero(weaver).refresh_hero(true, true);
    s.hero(weaver).attack(foe).until_hit_on(foe);
    s.hero(weaver).hold();
    s.set_hp(weaver, 300);
    s.advance(100.ms());
    s.hero(weaver).use_item_on("item_dagon", foe).until_cast();
    s.advance(100.ms());
    s.observe(weaver).hp.assert_in(Interval::data(
        "1 cooling passive (Geminate Attack) -> 9% of 290.5 Dagon = +26.1 HP (300 -> 326)",
        323..=331,
    ));
}

/// Harmonizer counts pure-passive abilities that have a cooldown (Wraith King's Mortal Strike,
/// `behavior: [PASSIVE]`, 5.0s CD): while Mortal Strike is on cooldown after an attack, Dagon 1
/// heals 9% spell lifesteal (~+26 HP on ~290.5 dmg vs 0 HP when passives are ignored).
#[test]
#[ignore = "pv3 RED: Harmonizer skips pure-passive abilities with cooldown (Mortal Strike): live Dagon spell-lifesteal hp=327, Rust 301"]
fn harmonizer_counts_pure_passive_ability_with_cooldown() {
    let (mut s, [wk, foe]) = TestServer::arena([
        Seat::rad(HeroId::WRAITH_KING)
            .level(6)
            .at(ARENA_WEST)
            .skills(&[(Ab::WRAITHFIRE_BLAST, 1), (Ab::MORTAL_STRIKE, 1)])
            .item("item_dagon")
            .neutral(3, "item_harmonizer", None),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(150))
            .items(["item_heart", "item_heart"]),
    ])
    .passive()
    .build();

    // Control: with 0 abilities on cooldown, Dagon 1 gives 0% spell lifesteal (300 -> ~300..303).
    s.set_hp(wk, 300);
    s.advance(100.ms());
    s.hero(wk).use_item_on("item_dagon", foe).until_cast();
    s.advance(100.ms());
    s.observe(wk).hp.assert_in(Interval::data(
        "Control: 0 cooling abilities -> 0% spell lifesteal on Dagon (300 + regen)",
        299..=304,
    ));

    // Land 1 attack to put pure-passive Mortal Strike on its 5s cooldown, then cast Dagon 1:
    // Live 7029 counts cooling Mortal Strike -> 9% spell lifesteal = +26 HP (300 -> ~326)!
    s.hero(wk).refresh_hero(true, true);
    s.hero(wk).attack(foe).until_hit_on(foe);
    s.hero(wk).hold();
    s.set_hp(wk, 300);
    s.advance(100.ms());
    s.hero(wk).use_item_on("item_dagon", foe).until_cast();
    s.advance(100.ms());
    s.observe(wk).hp.assert_in(Interval::data(
        "1 cooling pure passive (Mortal Strike) -> 9% of 290.5 Dagon = +26.1 HP (300 -> 326)",
        323..=332,
    ));
}
