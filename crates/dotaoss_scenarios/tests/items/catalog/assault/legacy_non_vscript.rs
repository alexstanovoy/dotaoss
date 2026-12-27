//! Non-VScript shop, paid recipe cost, lock-combine, 10 s grace disassemble, refund/sellback,
//! and allied/enemy tower aura tests for Assault Cuirass (`item_assault` + `item_recipe_assault`).
//!
//! `dotaoss_testkit` VScript gaps: shop economy/gold accounting, `Order::LockCombine`,
//! `Order::Disassemble`, and building target queries.

use dotaoss_proto::{Fixed, HeroId, Order, RejectReason, Team, UnitKind};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer, offset};

#[test]
fn assault_cuirass_shop_recipe_cost_lock_grace_disassemble_and_sellback() {
    let (mut s, [lion, _]) = TestServer::fountain_duel(HeroId::LION, HeroId::PUDGE);
    s.start_game();
    let home = s.fountain_pos(Team::Radiant);
    let secret = s.secret_shop_pos(Team::Radiant);
    s.hero(lion).at(home).set_gold(20_000);

    // Recipe alone costs 1300 gold, 50% (650) sellback after 10 s.
    let g_rec = s.player(lion).gold();
    s.hero(lion).buy("item_recipe_assault");
    assert_eq!(g_rec - s.player(lion).gold(), 1300);
    s.advance(11.s());
    let g_pre_rec = s.player(lion).gold();
    s.hero(lion).sell("item_recipe_assault");
    assert_eq!(s.player(lion).gold() - g_pre_rec, 650);

    // Assemble Assault Cuirass: Buckler (425) + Hyperstone (2000) + Platemail (1400) + Recipe (1300) = 5125.
    let mut spent = 0i32;
    s.hero(lion).at(secret);
    for part in ["item_hyperstone", "item_platemail"] {
        let g = s.player(lion).gold();
        s.hero(lion).buy(part);
        spent += g - s.player(lion).gold();
    }
    s.hero(lion).at(home);
    let g_buck = s.player(lion).gold();
    s.hero(lion).buy("item_buckler");
    spent += g_buck - s.player(lion).gold();
    s.hero(lion).set_combine_lock("item_buckler", true);
    let g_rec2 = s.player(lion).gold();
    s.hero(lion).buy("item_recipe_assault");
    spent += g_rec2 - s.player(lion).gold();
    assert_eq!(spent, 5125);
    assert!(!s.view(lion).has_item("item_assault"));

    // Unlocking combines into Assault Cuirass.
    s.hero(lion).set_combine_lock("item_buckler", false);
    s.advance(100.ms());
    assert!(s.view(lion).has_item("item_assault"));

    // Within 10 s grace window, Assault Cuirass CAN be disassembled back into components + recipe.
    s.advance(2.s());
    s.hero(lion).disassemble("item_assault");
    assert!(!s.view(lion).has_item("item_assault"));
    assert!(s.view(lion).has_item("item_buckler"));
    assert!(s.view(lion).has_item("item_hyperstone"));
    assert!(s.view(lion).has_item("item_platemail"));
    assert!(s.view(lion).has_item("item_recipe_assault"));

    // Re-combine and wait past 10 s grace -> disassemble is refused (NotDisassemblable).
    for k in [
        "item_buckler",
        "item_hyperstone",
        "item_platemail",
        "item_recipe_assault",
    ] {
        s.hero(lion).set_combine_lock(k, false);
    }
    s.advance(100.ms());
    assert!(s.view(lion).has_item("item_assault"));
    s.advance(11.s());
    let slot = s.view(lion).item_slot("item_assault");
    s.hero(lion)
        .try_order(Order::Disassemble { slot })
        .expect_rejected(RejectReason::NotDisassemblable);

    // Sellback after 10 s = 50% (5125 / 2 = 2562 gold).
    let g_pre_sell = s.player(lion).gold();
    s.hero(lion).sell("item_assault");
    assert_eq!(s.player(lion).gold() - g_pre_sell, 2562);
}

#[test]
fn assault_cuirass_aura_buffs_allied_tower_and_debuffs_enemy_tower() {
    let (mut s, [lion, _]) = TestServer::fountain_duel(HeroId::LION, HeroId::PUDGE);
    let ally_tower = s
        .view_of(lion)
        .building_of(Team::Radiant, UnitKind::Tower)
        .expect("radiant tower");
    let (at_id, at_pos, at_arm0, at_as0) = (
        ally_tower.id,
        ally_tower.pos,
        ally_tower.armor,
        ally_tower.attack_speed,
    );
    let enemy_tower = s
        .view_of(lion)
        .building_of(Team::Dire, UnitKind::Tower)
        .expect("dire tower");
    let (et_id, et_pos, et_arm0, et_as0) = (
        enemy_tower.id,
        enemy_tower.pos,
        enemy_tower.armor,
        enemy_tower.attack_speed,
    );

    s.hero(lion).at(offset(at_pos, 200, 0)).item("item_assault");
    s.advance(100.ms());
    let at_now = s.view_of(lion).unit(at_id).unwrap();
    assert_eq!(at_now.armor - at_arm0, Fixed::from_int(5));
    assert_eq!(at_now.attack_speed - at_as0, Fixed::from_int(30));

    s.hero(lion).at(offset(et_pos, -200, 0));
    s.advance(100.ms());
    let et_now = s.view_of(lion).unit(et_id).unwrap();
    assert_eq!(et_now.armor - et_arm0, Fixed::from_int(-5));
    assert_eq!(et_now.attack_speed, et_as0);
}
