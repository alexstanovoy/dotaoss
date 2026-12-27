//! Non-VScript `Order::ConsumeEdda` lifecycle (`600s` unlock, `+25%` base INT, rank 5 ability
//! upgrade, ultimate rejection, death/Strong-dispel persistence, unpurchasable/unsellable/
//! undroppable/non-backpackable/neutral-slot placement) for Eldwurm's Edda (`item_eldwurms_edda`,
//! Dota 7.42a build 7029).

use dotaoss_proto::{
    AbilityId as Ab, AbilitySlot, EffectId as Ef, Fixed, HeroId, ItemId, ItemSlot, Order,
    RejectReason, Team,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

#[test]
fn eldwurms_edda_unlock_600s_consume_rank5_base_int_25pct_persist_and_restrictions() {
    let (mut s, [ww, _foe]) = TestServer::arena([
        Seat::rad(HeroId::WINTER_WYVERN).level(7).skills(&[
            (Ab::ARCTIC_BURN, 4),
            (Ab::SPLINTER_BLAST, 1),
            (Ab::COLD_EMBRACE, 1),
            (Ab::WINTERS_CURSE, 1),
        ]),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();
    s.start_game();
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(ww).at(home);
    s.set_unreliable_gold(ww, 5000);

    // Unpurchasable from shop, lives in neutral slot (not active bag 0..6), cannot be sold.
    s.hero(ww)
        .try_order(Order::Buy {
            item: item("item_eldwurms_edda"),
        })
        .expect_any_rejected();
    assert_eq!(
        s.view(ww).neutral.and_then(|n| n.artifact),
        Some(ItemId::ELDWURMS_EDDA)
    );
    assert!(!s.view(ww).bag_item_ids().contains(&ItemId::ELDWURMS_EDDA));
    s.hero(ww)
        .try_order(Order::Sell {
            slot: ItemSlot::NEUTRAL,
        })
        .expect_rejected(RejectReason::ItemRestricted);

    // Locked before 10:00 (600s).
    s.set_game_time(590);
    s.hero(ww)
        .try_order(Order::ConsumeEdda {
            slot: AbilitySlot::of::<0>(),
        })
        .expect_any_rejected();

    // At 10:00 (600s): ultimate slot 3 rejected; basic ability slot 0 (Arctic Burn) accepted!
    s.set_game_time(600);
    let int0 = s.view(ww).attributes.intelligence;
    s.hero(ww)
        .try_order(Order::ConsumeEdda {
            slot: AbilitySlot::of::<3>(),
        })
        .expect_any_rejected();

    s.hero(ww).consume_edda(Ab::ARCTIC_BURN);
    s.expect_effect(ww, Ef::ELDWURMS_EDDA);
    let expected_bonus = Fixed::from_int((int0 * Fixed::from_ratio(25, 100)).to_int());
    assert_eq!(s.view(ww).attributes.intelligence, int0 + expected_bonus);
    assert_eq!(s.view(ww).ability_level(Ab::ARCTIC_BURN), Some(5));

    // Cannot consume a second time; survives Strong dispel, death, and respawn.
    s.hero(ww)
        .try_order(Order::ConsumeEdda {
            slot: AbilitySlot::of::<1>(),
        })
        .expect_any_rejected();
    s.hero(ww).dispel(true, true).suicide();
    s.advance(200.ms());
    s.hero(ww).respawn();
    s.advance(100.ms());
    s.expect_effect(ww, Ef::ELDWURMS_EDDA);
    assert_eq!(s.view(ww).ability_level(Ab::ARCTIC_BURN), Some(5));
    assert_eq!(s.view(ww).attributes.intelligence, int0 + expected_bonus);
}
