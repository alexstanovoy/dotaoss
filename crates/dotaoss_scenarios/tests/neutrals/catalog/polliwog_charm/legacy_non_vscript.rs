//! Madstone Tier 1 crafting and neutral slot restriction tests for Polliwog Charm
//! (`item_polliwog_charm`).

use dotaoss_proto::{HeroId, ItemSlot, Order, RejectReason};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, Seat, TestServer, item, neutral_tier_of};

#[test]
fn polliwog_charm_tier1_metadata_and_neutral_slot_restrictions() {
    assert_eq!(neutral_tier_of("item_polliwog_charm"), Some(1));

    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).at(ARENA_WEST).neutral(
            1,
            "item_polliwog_charm",
            Some(item("item_enhancement_mystical")),
        ),
        Seat::dire(HeroId::LION).level(1).east(400),
    ])
    .passive()
    .build();

    // Neutral slot item cannot be dropped, swapped into main/backpack, or sold.
    s.hero(lion)
        .try_order(Order::Put {
            slot: ItemSlot::NEUTRAL,
            target: dotaoss_proto::PutTarget::Pos(ARENA_WEST),
        })
        .expect_rejected(RejectReason::ItemRestricted);
    s.hero(lion)
        .try_order(Order::Swap {
            from: ItemSlot::NEUTRAL,
            to: ItemSlot::of::<0>(),
        })
        .expect_rejected(RejectReason::ItemRestricted);
    s.hero(lion)
        .try_order(Order::Sell {
            slot: ItemSlot::NEUTRAL,
        })
        .expect_rejected(RejectReason::ItemRestricted);
}
