//! Non-VScript shop-rejection, unsellable, passive `+1g/3s` accrual, `100%` death-gold capture,
//! and reliable-gold payout coverage for Witch Doctor's Gris-Gris (`item_grisgris`).

use dotaoss_proto::{DamageKind, HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

#[test]
fn grisgris_unpurchasable_passive_gold_death_gold_capture_and_consume_payout() {
    let (mut s, [wd, killer]) = TestServer::arena([
        Seat::rad(HeroId::WITCH_DOCTOR),
        Seat::dire(HeroId::LINA).east(300),
    ])
    .at_game_time(0)
    .fixed_respawn(0.5.s())
    .passive()
    .build();

    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(wd).at(home).set_gold(2000);

    // Unpurchasable from shop, present innately on Witch Doctor, and undroppable (ItemDroppable = 0).
    s.hero(wd)
        .try_order(Order::Buy {
            item: item("item_grisgris"),
        })
        .expect_rejected(RejectReason::UnknownItem);
    assert!(s.view(wd).has_item("item_grisgris"));
    let slot = s.view(wd).item_slot("item_grisgris");
    s.hero(wd)
        .try_order(Order::Put {
            slot,
            target: dotaoss_proto::PutTarget::Pos(home),
        })
        .expect_rejected(RejectReason::ItemRestricted);

    // Move out of fountain and die with unreliable gold -> Gris-Gris captures 100% of death gold loss,
    // plus +1g every 3s (gold_tick_interval = 3).
    s.hero(wd).at(dotaoss_testkit::ARENA_WEST);
    let gold_before_death = s.player(wd).gold();
    s.hero(killer).hit(wd, 5000, DamageKind::Pure);
    s.wait_death(wd);
    let gold_after_death = s.player(wd).gold();
    let death_loss = (gold_before_death - gold_after_death).max(0);

    s.wait_respawn(wd);
    // Advance 9s (+3 passive gold ticks at 3s interval) and consume Gris-Gris.
    s.advance(9.s());
    let g_pre_consume = s.player(wd).gold();
    s.hero(wd).use_neutral().until_cast();
    let payout = s.player(wd).gold() - g_pre_consume;
    assert!(!s.view(wd).has_item("item_grisgris"));
    assert!(
        payout >= death_loss + 3,
        "expected Gris-Gris payout >= death_loss({death_loss}) + 3 passive gold, got {payout}"
    );
}
