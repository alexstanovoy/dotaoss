//! Non-VScript shop-rejection, passive-slot, and Dormant Curio crit tests for Imp Claw
//! (`item_imp_claw`). (`Seat::neutral_curio` is not currently exported by `dotaoss_testkit`.)

use dotaoss_proto::{HeroId, Order, RejectReason, Target};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_scenarios::helpers::try_use_neutral;
use dotaoss_testkit::{Interval, TestServer, item};

#[test]
fn imp_claw_unpurchasable_passive_neutral_slot_only() {
    let (mut s, [hero, _]) = TestServer::fountain_duel(HeroId::PUDGE, HeroId::LINA);
    s.start_game();
    s.hero(hero).set_gold(10_000);
    s.hero(hero)
        .try_order(Order::Buy {
            item: item("item_imp_claw"),
        })
        .expect_rejected(RejectReason::UnknownItem);

    s.hero(hero)
        .equip_neutral(2, item("item_imp_claw"), None, false);
    try_use_neutral(&mut s, hero, Target::None).expect_rejected(RejectReason::NotCastable);
}

#[test]
fn imp_claw_dormant_curio_scales_crit_multiplier() {
    // Pudge L1 (dmg 70..76) hitting Lina L1 (armor 3.5 -> 0.82645):
    // - Bare Imp Claw (130%): 75..82
    // - Curio Imp Claw (169%): 98..106
    let (mut s, [pudge_bare, pudge_curio, foe]) = arena_facing([
        Seat::rad(HeroId::PUDGE)
            .neutral(2, "item_imp_claw", None)
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::PUDGE)
            .offset(0, 180)
            .neutral_curio(2, "item_imp_claw", None)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA).east(120).held().no_auto_attack(),
    ]);

    let m1 = s.checkpoint();
    s.hero(pudge_bare).attack(foe).until_hit_on(foe);
    s.hero(pudge_bare).stop();
    s.advance(100.ms());
    s.observe_damage_since(m1, foe)
        .by_attack()
        .assert_in(Interval::data("Bare Imp Claw 130% crit (75..82)", 74..=83));

    s.hero(foe).set_vitals(Some(620), None);
    let m2 = s.checkpoint();
    s.hero(pudge_curio).attack(foe).until_hit_on(foe);
    s.hero(pudge_curio).stop();
    s.advance(100.ms());
    s.observe_damage_since(m2, foe)
        .by_attack()
        .assert_in(Interval::data(
            "Curio Imp Claw 169% crit (98..106)",
            96..=108,
        ));
}

/// The strongest critical strike of a swing wins, and Imp Claw waits only after its own. Live Dota
/// 7029 over 66 swings of a Pudge with a Daedalus: each of the 19 at 225% left Imp Claw ready, each of
/// the 47 at 130% started its cooldown.
#[test]
fn imp_claw_stays_ready_when_daedalus_strikes_critically() {
    let (mut s, [pudge, foe]) = arena_facing([
        Seat::rad(HeroId::PUDGE)
            .item("item_greater_crit")
            .neutral(2, "item_imp_claw", None)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .east(120)
            .items(["item_heart", "item_heart"])
            .held()
            .no_auto_attack(),
    ]);
    let (mut daedalus, mut claw) = (0, 0);
    for _ in 0..24 {
        s.hero(pudge).refresh_hero(true, true);
        s.hero(foe).refresh_hero(true, true);
        let m = s.checkpoint();
        s.hero(pudge).attack(foe).until_hit_on(foe);
        s.hero(pudge).stop();
        let damage = s
            .events_for(pudge)
            .since(m)
            .damaged(foe)
            .by_attack()
            .total();
        let waits = s.view(pudge).item_cooldown("item_imp_claw") > 0.s();
        // (70..76 + 88) * 0.82645 is 131..136 plain, 170..177 at 130% and 294..305 at 225%.
        if damage > 250 {
            daedalus += 1;
            assert!(!waits, "Daedalus struck for {damage}: Imp Claw is unspent");
        } else {
            claw += 1;
            assert!(damage > 150, "no swing here is plain, got {damage}");
            assert!(waits, "Imp Claw struck for {damage}: it waits");
        }
        s.advance(1.5.s());
    }
    assert!(daedalus > 0 && claw > 0, "{daedalus} and {claw}");
}
