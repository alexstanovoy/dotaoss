//! Non-VScript obsolete-shop rejection and sellback coverage for Javelin (`item_javelin`).

use dotaoss_proto::{DamageKind, HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

#[test]
fn javelin_obsolete_shop_purchase_rejected_and_sellback() {
    let (mut s, [pudge, _foe]) =
        TestServer::arena([Seat::rad(HeroId::PUDGE), Seat::dire(HeroId::AXE).east(500)])
            .at_game_time(0)
            .passive()
            .build();

    let fountain = s.fountain_stand_pos(Team::Radiant);
    s.hero(pudge).at(fountain).set_gold(3000);

    // Build 7029 marks item_javelin "IsObsolete" "1" (not purchasable from shop).
    s.hero(pudge)
        .try_order(Order::Buy {
            item: item("item_javelin"),
        })
        .expect_rejected(RejectReason::UnknownItem);
    assert_eq!(s.player(pudge).gold(), 3000);
    assert!(!s.view(pudge).has_item("item_javelin"));

    // Cheat-granted Javelin has 900g nominal cost -> 50% sellback = 450g past 10s.
    s.hero(pudge).item("item_javelin");
    assert!(s.view(pudge).has_item("item_javelin"));
    s.advance(11.s());
    let g0 = s.player(pudge).gold();
    s.hero(pudge).sell("item_javelin");
    assert_eq!(s.player(pudge).gold() - g0, 450);
}

#[test]
fn javelin_exact_magical_proc_damage_and_illusion_non_proc_attribution() {
    let (mut s, [att, tgt]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE)
            .items([
                "item_javelin",
                "item_manta",
                "item_hyperstone",
                "item_hyperstone",
                "item_hyperstone",
            ])
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(140)
            .items(["item_heart", "item_heart"])
            .passive(),
    ])
    .build();

    let m0 = s.checkpoint();
    s.hero(att).attack(tgt);
    s.wait_until(10.s(), "Javelin procs on Pudge L1", |srv| {
        srv.events_for(att)
            .since(m0)
            .damaged(tgt)
            .by_attack()
            .kind(DamageKind::Magical)
            .any()
    });
    s.hero(att).stop();
    let dmg = s
        .events_for(att)
        .since(m0)
        .damaged(tgt)
        .by_attack()
        .kind(DamageKind::Magical)
        .amounts()[0];
    // 60 raw magical vs Pudge L1 27% MR = 43.8 -> 43..=44.
    assert!((43..=44).contains(&dmg), "expected 43..=44, got {dmg}");

    // Manta illusions do not emit Javelin magical pierce procs.
    let ills = s.spawn_manta_illusions(att);
    s.hero(att).at(dotaoss_testkit::arena_east(-350)).hold();
    let m_ill = s.checkpoint();
    for ill in &ills {
        s.unit(*ill).attack(tgt);
    }
    s.advance(5.s());
    assert_eq!(
        s.events_for(att)
            .since(m_ill)
            .damaged(tgt)
            .by_attack()
            .kind(DamageKind::Magical)
            .total(),
        0
    );
}
