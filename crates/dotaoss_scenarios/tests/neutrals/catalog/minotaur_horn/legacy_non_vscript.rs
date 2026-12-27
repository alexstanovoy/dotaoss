//! Non-VScript shop-rejection and Dormant Curio duration tests for Minotaur Horn
//! (`item_minotaur_horn`). (`Seat::neutral_curio` is not currently exported by `dotaoss_testkit`.)

use dotaoss_proto::{HeroId, Order, RejectReason};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::{TestServer, item};

#[test]
fn minotaur_horn_unpurchasable_in_shop() {
    let (mut s, [hero, _]) = TestServer::fountain_duel(HeroId::LINA, HeroId::PUDGE);
    s.start_game();
    s.hero(hero).set_gold(10_000);
    s.hero(hero)
        .try_order(Order::Buy {
            item: item("item_minotaur_horn"),
        })
        .expect_rejected(RejectReason::UnknownItem);
}

#[test]
fn minotaur_horn_dormant_curio_extends_duration_to_three_point_nine_seconds() {
    let (mut s, [lina_bare, lina_curio, _foe]) = arena_passive([
        Seat::rad(HeroId::LINA).neutral(4, "item_minotaur_horn", None),
        Seat::rad(HeroId::LINA)
            .offset(0, 180)
            .neutral_curio(4, "item_minotaur_horn", None),
        Seat::dire(HeroId::PUDGE).east(2000),
    ]);

    s.hero(lina_bare).use_neutral().until_cast();
    s.hero(lina_curio).use_neutral().until_cast();

    // At t=3.3s: bare (3.0s) has expired, Curio (3.9s) is still debuff_immune!
    s.advance(3.3.s());
    s.observe(lina_bare).debuff_immune.assert_false();
    s.observe(lina_curio).debuff_immune.assert_true();

    // At t=4.2s: Curio (3.9s) has expired too!
    s.advance(0.9.s());
    s.observe(lina_curio).debuff_immune.assert_false();
}
