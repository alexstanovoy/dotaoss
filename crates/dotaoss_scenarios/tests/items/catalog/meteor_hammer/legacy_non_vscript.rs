//! Non-VScript shop, paid recipe cost, lock-combine, 10 s grace disassemble, sellback, and
//! 75% building damage tests for Meteor Hammer (`item_meteor_hammer` + `item_recipe_meteor_hammer`).
//!
//! `dotaoss_testkit` VScript gaps: shop economy/gold accounting, `Order::LockCombine`,
//! `Order::Disassemble`, and building damage queries.

use dotaoss_proto::{HeroId, Order, RejectReason, Team, UnitKind};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer, offset};

#[test]
fn meteor_hammer_shop_recipe_cost_lock_grace_disassemble_sellback_and_building_damage() {
    let (mut s, [lion, _]) = TestServer::fountain_duel(HeroId::LION, HeroId::PUDGE);
    let home = s.fountain_pos(Team::Radiant);
    s.hero(lion).at(home).set_gold(15_000);

    // Pre-horn (0 passive GPM): Kaya (2000) + Crown (450) + Recipe (300) = 2750 exact gold.
    let mut spent = 0i32;
    for part in ["item_kaya", "item_crown"] {
        let g = s.player(lion).gold();
        s.hero(lion).buy(part);
        spent += g - s.player(lion).gold();
    }
    s.hero(lion).set_combine_lock("item_kaya", true);
    let gr = s.player(lion).gold();
    s.hero(lion).buy("item_recipe_meteor_hammer");
    spent += gr - s.player(lion).gold();
    assert_eq!(spent, 2750);
    assert!(!s.view(lion).has_item("item_meteor_hammer"));

    // Unlocking auto-combines into Meteor Hammer.
    s.hero(lion).set_combine_lock("item_kaya", false);
    s.advance(100.ms());
    assert!(s.view(lion).has_item("item_meteor_hammer"));

    // Disassemble succeeds inside 10 s grace window (before using the item).
    s.advance(1.s());
    s.hero(lion).disassemble("item_meteor_hammer");
    assert!(!s.view(lion).has_item("item_meteor_hammer"));
    for part in ["item_kaya", "item_crown", "item_recipe_meteor_hammer"] {
        assert!(s.view(lion).has_item(part), "missing {part}");
        s.hero(lion).set_combine_lock(part, false);
    }
    s.advance(100.ms());
    assert!(s.view(lion).has_item("item_meteor_hammer"));

    // Verify building damage (75% of unit damage on enemy Dire T1 tower).
    // Retreat to home right after 2 s channel completes so Dire T1 tower doesn't kill L1 Lion.
    let tower = s
        .view_of(lion)
        .building_of(Team::Dire, UnitKind::Tower)
        .expect("dire tower");
    let (t_id, t_pos, t_hp0) = (tower.id, tower.pos, tower.hp);
    s.hero(lion).at(offset(t_pos, -500, 0));
    s.advance(100.ms());
    s.hero(lion).use_item_on("item_meteor_hammer", t_pos);
    s.advance(2.2.s());
    s.hero(lion).at(home);
    s.advance(7.0.s());
    let t_hp1 = s.view_of(lion).unit(t_id).expect("tower alive").hp;
    // 75% * (150 impact + 6 * 60 burn) = 75% * 510 = 382.5 raw damage (towers have 0% MR, spell amp does not apply).
    assert!(
        (360..=420).contains(&(t_hp0 - t_hp1)),
        "expected ~382 building dmg, got {}",
        t_hp0 - t_hp1
    );

    // Start match clock; past 10 s grace window, disassemble is refused and sellback is 50% (1375 gold).
    s.start_game();
    s.advance(11.s());
    let slot = s.view(lion).item_slot("item_meteor_hammer");
    s.hero(lion)
        .try_order(Order::Disassemble { slot })
        .expect_rejected(RejectReason::NotDisassemblable);
    let g_pre = s.player(lion).gold();
    s.hero(lion).sell("item_meteor_hammer");
    assert!((1375..=1376).contains(&(s.player(lion).gold() - g_pre)));

    // Paid recipe alone costs 300 gold, 50% (150) after 10 s.
    let g0 = s.player(lion).gold();
    s.hero(lion).buy("item_recipe_meteor_hammer");
    assert!((299..=300).contains(&(g0 - s.player(lion).gold())));
    s.advance(11.s());
    let g1 = s.player(lion).gold();
    s.hero(lion).sell("item_recipe_meteor_hammer");
    assert!((150..=151).contains(&(s.player(lion).gold() - g1)));
}
