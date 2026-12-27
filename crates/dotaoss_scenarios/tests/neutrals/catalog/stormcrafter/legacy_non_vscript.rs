//! Dormant Curio +30% potency (`damage: 90 -> 117` Magical), fog-of-war invisibility skip, and
//! non-purchasable shop rule for `item_stormcrafter`.

use dotaoss_proto::{HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east, item};

#[test]
fn stormcrafter_curio_117_magical_zap_invis_skip_and_not_purchasable() {
    let (mut s, [carrier, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).neutral_curio(
            3,
            "item_stormcrafter",
            Some(item("item_enhancement_mystical")),
        ),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(1200)
            .item("item_invis_sword"),
    ])
    .passive()
    .with_fog()
    .build();

    // 1. Invisible enemy entering 400u range under fog is skipped!
    s.hero(foe).use_item("item_invis_sword");
    s.advance(500.ms());
    let m_inv = s.checkpoint();
    s.hero(foe).at(arena_east(400));
    s.advance(400.ms());
    assert_eq!(
        s.events_for(foe)
            .since(m_inv)
            .damaged(foe)
            .by_item("item_stormcrafter")
            .total(),
        0
    );

    // 2. Break invis -> Curio +30% zap deals 117 * 0.73575 = 86.08 (85..=87)!
    let m = s.checkpoint();
    s.hero(foe).attack(carrier).until_launched().stop().hold();
    s.advance(300.ms());
    let dmg = s
        .events_for(carrier)
        .since(m)
        .damaged(foe)
        .by_item("item_stormcrafter")
        .total();
    assert!((85..=87).contains(&dmg), "curio stormcrafter dmg={dmg}");

    let (mut ss, [buyer, _d]) =
        TestServer::arena([Seat::rad(HeroId::LION), Seat::dire(HeroId::EARTHSHAKER)]).build();
    ss.start_game();
    let home = ss.fountain_pos(Team::Radiant);
    ss.hero(buyer).at(home).set_gold(5000);
    ss.hero(buyer)
        .try_order(Order::Buy {
            item: item("item_stormcrafter"),
        })
        .expect_rejected(RejectReason::UnknownItem);
}
