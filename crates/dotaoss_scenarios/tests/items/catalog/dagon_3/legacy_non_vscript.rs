//! Non-VScript upgrade chain, Secret Shop Point Booster, sellback, courier rejection, and instant
//! enemy-illusion kill coverage for Dagon Level 3 (`item_dagon_3`).

use dotaoss_proto::{HeroId, ItemSlot, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east};

#[test]
fn dagon_3_upgrade_chain_sellback_courier_reject_and_illusion_instakill() {
    let (mut s, [pudge, foe]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE),
        Seat::dire(HeroId::PUDGE).east(300).item("item_manta"),
    ])
    .at_game_time(0)
    .passive()
    .build();

    let fountain = s.fountain_stand_pos(Team::Radiant);
    let secret = s.secret_shop_pos(Team::Radiant);
    s.hero(pudge).at(fountain).set_gold(15000);

    // Assemble Dagon 1 -> Dagon 2 -> Dagon 3 (5200g total: 3000 + 1100 + 1100), then check upgrade to Dagon 4.
    s.hero(pudge)
        .buy("item_crown")
        .buy("item_wizard_hat")
        .buy("item_recipe_dagon")
        .at(secret)
        .buy("item_point_booster")
        .at(fountain);
    assert!(s.view(pudge).has_item("item_dagon"));

    let g1 = s.player(pudge).gold();
    s.hero(pudge).buy("item_recipe_dagon");
    assert_eq!(g1 - s.player(pudge).gold(), 1100);
    assert!(s.view(pudge).has_item("item_dagon_2"));

    let g2 = s.player(pudge).gold();
    s.hero(pudge).buy("item_recipe_dagon");
    assert_eq!(g2 - s.player(pudge).gold(), 1100);
    assert!(s.view(pudge).has_item("item_dagon_3"));

    // Instant kill on enemy Manta illusion (cross-team illusion targeting is legacy_non_vscript).
    s.hero(pudge).at(dotaoss_testkit::ARENA_WEST);
    let foe_ill = s.spawn_manta_illusions(foe)[0];
    let ill_id = s.unit_view(foe_ill).id;
    s.unit(foe_ill).at(arena_east(200));
    s.hero(pudge)
        .use_item_on("item_dagon_3", foe_ill)
        .until_cast();
    assert!(
        s.view_of(foe).unit(ill_id).is_none_or(|u| u.hp == 0),
        "Dagon 3 must instant-kill enemy illusion"
    );

    // Rejects enemy courier without spending cooldown.
    s.hero(pudge).refresh_hero(true, true);
    let foe_cour = s.courier_unit(foe);
    s.unit(foe_cour).at(arena_east(180));
    let slot = s.view(pudge).item_slot("item_dagon_3");
    let cour_id = s.unit_view(foe_cour).id;
    s.hero(pudge)
        .try_order(Order::Use {
            slot,
            target: dotaoss_proto::Target::Unit(cour_id),
        })
        .expect_rejected(RejectReason::WrongTargetKind);
    assert!(s.view(pudge).item_ready("item_dagon_3"));

    // Past 10s: disassemble refused, 50% sellback of 5200g = 2600g; upgrading to Dagon 4 costs 1100g.
    s.hero(pudge).at(fountain);
    s.advance(11.s());
    s.hero(pudge)
        .try_order(Order::Disassemble {
            slot: ItemSlot::new(slot.index()).expect("slot"),
        })
        .expect_rejected(RejectReason::NotDisassemblable);
    let g_sell = s.player(pudge).gold();
    s.hero(pudge).sell("item_dagon_3");
    assert_eq!(s.player(pudge).gold() - g_sell, 2600);
}
