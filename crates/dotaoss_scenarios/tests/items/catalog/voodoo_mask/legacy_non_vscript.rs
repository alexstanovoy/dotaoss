//! Non-VScript shop cost (650 g), 10 s full-refund vs 50% sellback (325 g), and borrowed
//! non-shareable ally-mute tests for Voodoo Mask (`item_voodoo_mask`).

use dotaoss_proto::{HeroId, ItemId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn voodoo_mask_shop_cost_650_sellback_grace_and_borrowed_ally_muted() {
    let (mut s, [hero, ally, foe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .at_game_time(10)
        .seats([
            Seat::rad(HeroId::LINA),
            Seat::rad(HeroId::LINA).item(ItemId::DAGON),
            Seat::dire(HeroId::EARTHSHAKER).item(ItemId::HEART),
        ])
        .build();
    let fountain = s.fountain_stand_pos(Team::Radiant);
    s.hero(hero).at(fountain).set_gold(2000);
    s.hero(ally).at(dotaoss_testkit::ARENA_WEST);
    s.hero(foe).at(dotaoss_testkit::arena_east(300));
    s.advance(100.ms());

    // 1. Exact cost = 650g; sell within 10s grace refunds 100% (650g).
    let g0 = s.player(hero).gold();
    s.hero(hero).buy(ItemId::VOODOO_MASK);
    assert_eq!(g0 - s.player(hero).gold(), 650);

    s.advance(2.s());
    let g1 = s.player(hero).gold();
    s.hero(hero).sell(ItemId::VOODOO_MASK);
    assert_eq!(s.player(hero).gold(), g1 + 650);

    // 2. Borrowed by ally (away from fountain so no fountain regen): muted for foreign owner -> 0 spell lifesteal!
    s.hero(hero).buy(ItemId::VOODOO_MASK);
    s.hero(hero).at(dotaoss_testkit::ARENA_WEST);
    s.advance(100.ms());
    s.hero(hero).put_item(ItemId::VOODOO_MASK, ally);
    s.advance(300.ms());
    assert!(s.view(ally).has_item(ItemId::VOODOO_MASK));
    s.hero(ally).set_vitals(Some(250), None);
    s.advance(100.ms());
    let hp0 = s.view(ally).hp;
    s.hero(ally).use_item_on(ItemId::DAGON, foe).until_cast();
    s.advance(100.ms());
    assert!(
        s.view(ally).hp - hp0 <= 2,
        "borrowed Voodoo Mask should grant 0 spell lifesteal, got {}",
        s.view(ally).hp - hp0
    );

    // 3. Past 10s grace: 50% sellback = 325g.
    s.hero(hero).at(fountain);
    s.advance(100.ms());
    s.hero(hero).buy(ItemId::VOODOO_MASK);
    s.advance(10.1.s());
    let g2 = s.player(hero).gold();
    s.hero(hero).sell(ItemId::VOODOO_MASK);
    assert_eq!(s.player(hero).gold(), g2 + 325);
}
