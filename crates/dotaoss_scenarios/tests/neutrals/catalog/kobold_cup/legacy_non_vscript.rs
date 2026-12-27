//! Non-VScript Tier 1 crafting, exact `RejectReason` (`OnCooldown` / `NotEnoughMana`), and
//! recraft removal tests for Kobold Cup (`item_kobold_cup`).
//!
//! `dotaoss_testkit` VScript gaps: neutral crafting (`Order::CraftNeutral`) and exact protocol
//! `RejectReason` verification.

use dotaoss_proto::{HeroId, ItemSlot, Order, RejectReason, Target};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

#[test]
fn kobold_cup_tier1_reject_reasons_and_recraft_removal() {
    assert_eq!(
        dotaoss_core::neutral_artifact_tier(item("item_kobold_cup")),
        Some(1)
    );

    let (mut s, [rad, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).neutral(
            1,
            "item_kobold_cup",
            Some(item("item_enhancement_brawny")),
        ),
        Seat::dire(HeroId::LINA).east(1500),
    ])
    .seed(1)
    .passive()
    .build();

    // Exact RejectReason::NotEnoughMana when below 40 mana.
    s.hero(rad).set_vitals(None, Some(39));
    s.hero(rad)
        .try_order(Order::Use {
            slot: ItemSlot::NEUTRAL,
            target: Target::None,
        })
        .expect_rejected(RejectReason::NotEnoughMana);

    // Cast succeeds with 40+ mana, then exact RejectReason::OnCooldown while cooling.
    s.hero(rad).set_pools(100, 100);
    s.hero(rad).use_neutral().until_cast();
    s.hero(rad)
        .try_order(Order::Use {
            slot: ItemSlot::NEUTRAL,
            target: Target::None,
        })
        .expect_rejected(RejectReason::OnCooldown);

    // Recrafting at Tier 2 replaces Kobold Cup.
    s.set_game_time(900);
    s.hero(rad).madstone(10);
    let (_, arts, _) = s.session(rad).my_neutral_offer().expect("T2 offer");
    let cup_id = item("item_kobold_cup");
    let pick = arts.iter().position(|&id| id != cup_id).unwrap();
    s.hero(rad).craft_neutral(pick as u8, 0);
    s.advance(100.ms());
    assert_ne!(s.view(rad).neutral.unwrap().artifact, Some(cup_id));
}
