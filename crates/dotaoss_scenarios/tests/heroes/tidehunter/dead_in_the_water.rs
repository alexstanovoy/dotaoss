//! Tidehunter Dead in the Water (Shard) leash, speed clamp, Strong dispel immunity,
//! Blink disjoint, Lotus reflection, and TP Scroll interrupt scenarios (build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, Vec2};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use super::fx;

#[test]
fn tidehunter_dead_in_the_water_shard_leash_speed_cap_disjoint_lotus_and_undispellable() {
    // Build 7029 Dead in the Water (Shard):
    //   range = 350, CD = 35s, mana = 110, duration = 10s, chain = 350, max MS = 100 while dragging,
    //   undispellable by Strong dispel, Leash blocks Blink Dagger, projectile disjointable by Blink,
    //   reflected by Lotus Orb!
    let (mut s, [tide, foe]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER)
            .level(12)
            .shard()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(300)
            .level(1)
            .items(["item_blink", "item_lotus_orb", "item_heart", "item_heart"])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Blink Dagger disjoints incoming Dead in the Water projectile (0 debuff).
    s.hero(tide)
        .cast_on(Ab::DEAD_IN_THE_WATER, foe)
        .until_cast();
    s.advance(100.ms());
    s.hero(foe)
        .use_item_on(ItemId::BLINK_DAGGER, arena_east(-300))
        .until_cast();
    s.advance(600.ms());
    s.observe(foe)
        .has_effect(Ef::TIDEHUNTER_DEAD_IN_THE_WATER)
        .assert_false();

    // 2. Cast on Lotus'd foe: applies leash to foe AND reflects onto Tidehunter; 35s CD;
    //    Strong dispel does NOT remove Dead in the Water; Leash blocks Blink Dagger;
    //    dragging beyond 350u clamps foe MS to 100!
    s.hero(foe)
        .at(arena_east(260))
        .stop()
        .refresh_hero(true, true);
    s.hero(tide).refresh_hero(true, true);
    s.hero(foe).use_item_on("item_lotus_orb", foe).until_cast();
    s.hero(tide)
        .cast_on(Ab::DEAD_IN_THE_WATER, foe)
        .until_effect(foe, Ef::TIDEHUNTER_DEAD_IN_THE_WATER);
    s.observe(tide)
        .ability(Ab::DEAD_IN_THE_WATER)
        .cooldown
        .assert_in(Interval::data(
            "Dead in the Water 35s CD",
            33.5.s()..=35.0.s(),
        ));
    s.advance(400.ms());
    s.observe(tide)
        .has_effect(Ef::TIDEHUNTER_DEAD_IN_THE_WATER)
        .assert_true();

    // Strong dispel does NOT remove Dead in the Water!
    s.hero(foe).dispel(true, false);
    s.observe(foe)
        .has_effect(Ef::TIDEHUNTER_DEAD_IN_THE_WATER)
        .assert_true();

    // Leash blocks Blink Dagger!
    s.hero(foe)
        .try_use_item_on(ItemId::BLINK_DAGGER, arena_east(-300))
        .allow_rejected();
    s.advance(100.ms());
    s.observe(foe).pos.assert_eq(arena_east(260));

    // Walking > 350u east drags the anchor and clamps foe's MS to 100!
    s.hero(foe).move_to(arena_east(900));
    s.advance(2.0.s());
    s.observe(foe).move_speed.assert_eq(fx(100));
    s.hero(foe).stop();
}

#[test]
fn tidehunter_dead_in_the_water_interrupts_enemy_tp_scroll() {
    // Live Dota 7029: Dead in the Water (Leash) interrupts an active enemy TP Scroll channel,
    // keeping Lion at east(260). DotaOSS lets the TP Scroll finish to Dire fountain (14992, 14976)!
    let (mut s, [tide, foe]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER)
            .level(12)
            .shard()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(260)
            .level(1)
            .item(ItemId::TOWN_PORTAL_SCROLL)
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(foe).refresh_hero(true, true);
    s.hero(foe)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, Vec2::from_ints(15_000, 15_000));
    s.advance(300.ms());
    s.hero(tide)
        .cast_on(Ab::DEAD_IN_THE_WATER, foe)
        .until_effect(foe, Ef::TIDEHUNTER_DEAD_IN_THE_WATER);
    // Positive control: Dead in the Water landed while Lion is still at east(260).
    s.observe(foe)
        .has_effect(Ef::TIDEHUNTER_DEAD_IN_THE_WATER)
        .assert_true();
    s.advance(3.5.s());
    // Live Dota 7029: TP interrupted -> Lion stays at east(260); DotaOSS teleports to Dire fountain!
    s.observe(foe).pos.assert_eq(arena_east(260));
}

#[test]
#[ignore = "pv3 RED: Dead in the Water spawns its anchor on the victim instead of 50u in front of Tidehunter (tidehunter.rs:422); leash is already measured from the anchor (live: 100 MS at +0.9s; dotaoss: 325 MS)"]
fn tidehunter_dead_in_the_water_chain_is_taut_350_units_from_tidehunter() {
    // Build 7029: `chain_length = 350`, `max_movement_speed = 100`. The leash is already measured
    // from the anchor; the bug is `tidehunter.rs:422` spawning the anchor at the victim's feet
    // rather than 50u in front of Tidehunter. Live Sven caught 200u east is pulled to 100 MS
    // once 350u from the anchor near Tidehunter (~200u walked); dotaoss lets him walk 350u from east(200).
    let (mut s, [tide, foe]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER).level(12).shard(),
        Seat::dire(HeroId::SVEN)
            .east(200)
            .items([ItemId::HEART, ItemId::HEART]),
    ])
    .passive()
    .build();
    s.hero(tide)
        .cast_on(Ab::DEAD_IN_THE_WATER, foe)
        .until_effect(foe, Ef::TIDEHUNTER_DEAD_IN_THE_WATER);
    s.hero(foe).move_to(arena_east(1500));

    // Control: 0.5 s at 325 is 162 units at most, short of the chain in both engines.
    s.advance(500.ms());
    s.observe(foe).move_speed.assert_eq(fx(325));
    // 0.9 s at 325 would be 292 units, past the chain of Dota and short of dotaoss's.
    s.advance(400.ms());
    s.observe(foe).move_speed.assert_eq(fx(100));
}
