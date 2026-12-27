//! Non-VScript shop-rejection, neutral-slot, and Dormant Curio tests for Divine Regalia
//! (`item_divine_regalia`). (`Seat::neutral_curio` is not currently exported by `dotaoss_testkit`.)

use dotaoss_proto::{AbilityId, HeroId, Order, RejectReason, Target};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_scenarios::helpers::try_use_neutral;
use dotaoss_testkit::{Interval, TestServer, item};

#[test]
fn divine_regalia_unpurchasable_passive_neutral_slot_only() {
    let (mut s, [hero, _]) = TestServer::fountain_duel(HeroId::LINA, HeroId::PUDGE);
    s.start_game();
    s.hero(hero).set_gold(10_000);
    s.hero(hero)
        .try_order(Order::Buy {
            item: item("item_divine_regalia"),
        })
        .expect_rejected(RejectReason::UnknownItem);

    s.hero(hero)
        .equip_neutral(4, item("item_divine_regalia"), None, false);
    try_use_neutral(&mut s, hero, Target::None).expect_rejected(RejectReason::NotCastable);
}

#[test]
fn divine_regalia_dormant_curio_boosts_outgoing_damage_to_thirty_two_point_five() {
    // Dragon Slave L1 (65 raw) vs Lina L1 (MR 28.5% -> 0.715):
    // - Bare Regalia (+25%):    65 * 1.25  * 0.715 = 58.1 (57..=59).
    // - Curio Regalia (+32.5%): 65 * 1.325 * 0.715 = 61.6 (61..=63).
    let (mut s, [lina_bare, lina_curio, foe]) = arena_facing([
        Seat::rad(HeroId::LINA)
            .level(1)
            .learn(AbilityId::DRAGON_SLAVE, 1)
            .neutral(4, "item_divine_regalia", None)
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::LINA)
            .offset(0, 180)
            .level(1)
            .learn(AbilityId::DRAGON_SLAVE, 1)
            .neutral_curio(4, "item_divine_regalia", None)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA).east(200).held().no_auto_attack(),
    ]);

    let m1 = s.checkpoint();
    s.hero(lina_bare)
        .cast_on(AbilityId::DRAGON_SLAVE, arena_east(200))
        .until_hit_on(foe);
    s.advance(100.ms());
    s.observe_damage_since(m1, foe)
        .by_ability(AbilityId::DRAGON_SLAVE)
        .assert_in(Interval::data("Bare Divine Regalia +25% (58)", 57..=59));

    s.hero(foe).set_vitals(Some(620), None);
    let m2 = s.checkpoint();
    s.hero(lina_curio)
        .cast_on(AbilityId::DRAGON_SLAVE, arena_east(200))
        .until_hit_on(foe);
    s.advance(100.ms());
    s.observe_damage_since(m2, foe)
        .by_ability(AbilityId::DRAGON_SLAVE)
        .assert_in(Interval::data(
            "Curio Divine Regalia +32.5% (61..62)",
            60..=63,
        ));
}
