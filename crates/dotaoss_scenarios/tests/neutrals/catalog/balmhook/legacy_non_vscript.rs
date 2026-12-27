//! Non-VScript shop-rejection, neutral-slot, and Dormant Curio scaling tests for Balmhook
//! (`item_balmhook`). (`Seat::neutral_curio` is not currently exported by `dotaoss_testkit`.)

use dotaoss_proto::{AbilityId, EffectId, HeroId, Order, RejectReason, Target};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_scenarios::helpers::try_use_neutral;
use dotaoss_testkit::{Interval, TestServer, item};

#[test]
fn balmhook_unpurchasable_passive_neutral_slot_only() {
    let (mut s, [hero, _]) = TestServer::fountain_duel(HeroId::OMNIKNIGHT, HeroId::LINA);
    s.start_game();
    s.hero(hero).set_gold(10_000);
    s.hero(hero)
        .try_order(Order::Buy {
            item: item("item_balmhook"),
        })
        .expect_rejected(RejectReason::UnknownItem);

    s.hero(hero)
        .equip_neutral(3, item("item_balmhook"), None, false);
    try_use_neutral(&mut s, hero, Target::None).expect_rejected(RejectReason::NotCastable);
}

#[test]
fn balmhook_dormant_curio_boosts_regen_to_fifteen_point_six_and_stacks_with_salve() {
    // Lina L1 base HP regen = 2.35/s:
    // - Bare Balmhook (+12.0/s): 14.35/s -> 4s = +57.4 HP (157).
    // - Curio Balmhook (+15.6/s): 17.95/s -> 4s = +71.8 HP (172).
    let (mut s, [omni_bare, omni_curio, ally_bare, ally_curio, _foe]) = arena_passive([
        Seat::rad(HeroId::OMNIKNIGHT)
            .level(1)
            .learn(AbilityId::PURIFICATION, 1)
            .neutral(3, "item_balmhook", None),
        Seat::rad(HeroId::OMNIKNIGHT)
            .offset(0, 180)
            .level(1)
            .learn(AbilityId::PURIFICATION, 1)
            .item("item_flask")
            .neutral_curio(3, "item_balmhook", None),
        Seat::rad(HeroId::LINA).east(200),
        Seat::rad(HeroId::LINA).offset(200, 180),
        Seat::dire(HeroId::LINA).east(2000),
    ]);

    s.hero(omni_bare)
        .cast_on(AbilityId::PURIFICATION, ally_bare)
        .until_cast();
    s.hero(omni_curio)
        .cast_on(AbilityId::PURIFICATION, ally_curio)
        .until_cast();
    s.hero(ally_bare).set_vitals(Some(100), None);
    s.hero(ally_curio).set_vitals(Some(100), None);
    s.advance(4.s());

    s.observe(ally_bare).hp.assert_in(Interval::data(
        "Bare Balmhook +12 HP/s after 4s (100 + 57.4 = 157)",
        155..=160,
    ));
    s.observe(ally_curio).hp.assert_in(Interval::data(
        "Curio Balmhook +15.6 HP/s after 4s (100 + 71.8 = 172)",
        170..=175,
    ));

    // Also verify Balmhook triggers on ally Healing Salve without overwriting Mending.
    s.advance(9.s());
    s.observe(ally_curio)
        .has_effect(EffectId::BALMHOOK_PROTECTION)
        .assert_false();
    s.hero(ally_curio).set_vitals(Some(100), None);
    s.hero(omni_curio)
        .use_item_on("item_flask", ally_curio)
        .until_effect(ally_curio, EffectId::MENDING);
    s.observe(ally_curio)
        .has_effect(EffectId::BALMHOOK_PROTECTION)
        .assert_true();
    s.observe(ally_curio)
        .has_effect(EffectId::MENDING)
        .assert_true();
}
