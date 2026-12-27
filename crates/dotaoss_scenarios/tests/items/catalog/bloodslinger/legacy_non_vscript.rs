//! Non-VScript shop economy, recipe cost, disassembly window, and extra-Blood-Grenade-charge
//! preservation coverage for Bloodslinger (`item_bloodslinger`) and `item_recipe_bloodslinger`.

use dotaoss_proto::{HeroId, ItemSlot, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn bloodslinger_recipe_cost_auto_combine_extra_charge_disassemble_and_sellback() {
    let (mut s, [pudge, _foe]) =
        TestServer::arena([Seat::rad(HeroId::PUDGE), Seat::dire(HeroId::AXE).east(500)])
            .at_game_time(0)
            .passive()
            .build();

    let fountain = s.fountain_stand_pos(Team::Radiant);
    s.hero(pudge).at(fountain).set_gold(5000);

    // Recipe alone costs 420g and refunds in full within 10s.
    s.hero(pudge).buy("item_recipe_bloodslinger");
    assert_eq!(s.player(pudge).gold(), 4580);
    s.advance(3.s());
    let g0 = s.player(pudge).gold();
    s.hero(pudge).sell("item_recipe_bloodslinger");
    assert_eq!(s.player(pudge).gold() - g0, 420);

    // Buy 2 Blood Grenades (stacked 2 charges) + Sage's Mask (175) + 2x Mantle (280) + recipe (420)
    // = 925g for Bloodslinger + 50g extra Blood Grenade preserved with 1 remaining charge!
    s.hero(pudge)
        .buy("item_blood_grenade")
        .buy("item_blood_grenade")
        .buy("item_sobi_mask")
        .buy("item_mantle")
        .buy("item_mantle")
        .buy("item_recipe_bloodslinger");
    assert!(s.view(pudge).has_item("item_bloodslinger"));
    assert!(s.view(pudge).has_item("item_blood_grenade"));
    assert_eq!(s.view(pudge).item_charges("item_blood_grenade"), 1);

    // Within 10s grace window: disassemble Bloodslinger returns components + recipe (locked).
    s.advance(4.s());
    s.hero(pudge).disassemble("item_bloodslinger");
    assert!(!s.view(pudge).has_item("item_bloodslinger"));
    assert!(s.view(pudge).has_item("item_recipe_bloodslinger"));
    assert!(s.view(pudge).has_item("item_sobi_mask"));

    // Unlock all inventory slots so both Mantles + Blood Grenade + Sage's Mask + recipe re-combine;
    // past 10s disassemble is refused and sellback is 50% of 925g = 462g.
    for i in 0..6 {
        s.hero(pudge)
            .try_order(Order::SetCombineLock {
                slot: ItemSlot::new(i).expect("slot"),
                locked: false,
            })
            .allow_rejected();
    }
    assert!(s.view(pudge).has_item("item_bloodslinger"));

    s.advance(11.s());
    let slot = s.view(pudge).item_slot("item_bloodslinger");
    s.hero(pudge)
        .try_order(Order::Disassemble {
            slot: ItemSlot::new(slot.index()).expect("slot"),
        })
        .expect_rejected(RejectReason::NotDisassemblable);
    let g_sell = s.player(pudge).gold();
    s.hero(pudge).sell("item_bloodslinger");
    assert_eq!(s.player(pudge).gold() - g_sell, 462);
}
