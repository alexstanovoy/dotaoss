//! Non-VScript implicit recipe, shop economy, lock-combine, and disassembly tests for
//! Orb of Corrosion (`item_orb_of_corrosion`).
//!
//! Kept separate because `Order::Buy`, `Order::Disassemble`, `Order::SetCombineLock`,
//! and `player().gold()` are outside VScript oracle export.

use dotaoss_proto::{HeroId, ItemSlot, Order, RejectReason};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer};

#[test]
fn orb_of_corrosion_implicit_recipe_lock_disassemble_and_sellback() {
    let (mut s, [hero, _]) = TestServer::fountain_duel(HeroId::LINA, HeroId::PUDGE);
    s.start_game();
    s.hero(hero).set_gold(10_000);

    // 1. Implicit 0g recipe: Orb of Frost (300) + Blight Stone (300) + 2x Slippers (280) = 880g.
    let g0 = s.player(hero).gold();
    s.hero(hero)
        .buy("item_orb_of_frost")
        .buy("item_blight_stone")
        .buy("item_slippers");
    s.hero(hero).set_combine_lock("item_blight_stone", true);
    s.hero(hero).buy("item_slippers");
    assert_eq!(g0 - s.player(hero).gold(), 880);
    assert!(!s.view(hero).has_item("item_orb_of_corrosion"));

    s.hero(hero).set_combine_lock("item_blight_stone", false);
    assert!(s.view(hero).has_item("item_orb_of_corrosion"));

    // 2. Disassemble within 10s grace window returns components.
    s.hero(hero).disassemble("item_orb_of_corrosion");
    assert!(s.view(hero).has_item("item_orb_of_frost"));
    assert!(s.view(hero).has_item("item_blight_stone"));
    assert!(s.view(hero).has_item("item_slippers"));
    for idx in 0..6 {
        let slot = ItemSlot::new(idx).expect("slot");
        if s.view(hero)
            .item_in(slot)
            .is_some_and(|it| it.locked() == Some(true))
        {
            s.hero(hero)
                .try_order(Order::SetCombineLock {
                    slot,
                    locked: false,
                })
                .expect_accepted();
        }
    }
    assert!(s.view(hero).has_item("item_orb_of_corrosion"));

    // 3. After 10s grace window: not disassemblable, 50% sellback (440g).
    s.advance(11.s());
    s.hero(hero)
        .try_order(Order::Disassemble {
            slot: ItemSlot::of::<0>(),
        })
        .expect_rejected(RejectReason::NotDisassemblable);
    let g1 = s.player(hero).gold();
    s.hero(hero).sell("item_orb_of_corrosion");
    assert_eq!(s.player(hero).gold() - g1, 440);
}

/// Live Dota 7.42a build 7029 applies `modifier_orb_of_corrosion_debuff` and `-2` armor reduction
/// (`12.0 -> 10.0`) when attacking an enemy Tier 1 tower (verified directly via `PerformAttack` on
/// `dota_badguys_tower1_mid`). `dotaoss` uses `Affects::EnemyUnits` and leaves tower armor at `12.0`.
#[test]
#[ignore = "pv3 RED: Orb of Corrosion fails to apply its -2 armor debuff to enemy towers: live armor 10.0 (12.0 - 2.0), dotaoss 12.0"]
fn orb_of_corrosion_reduces_enemy_tower_armor() {
    use dotaoss_proto::{EffectId as Ef, Fixed, Team, Vec2};
    use dotaoss_testkit::{Seat, arena_east};

    let (mut s, [sven, lion]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .at_game_time(1)
        .seats([
            Seat::rad(HeroId::SVEN)
                .level(10)
                .item("item_orb_of_corrosion")
                .item("item_heart"),
            Seat::dire(HeroId::LION).east(120).item("item_heart"),
        ])
        .passive()
        .build();

    // Control: attacking an enemy hero reduces its armor by 2.
    s.hero(sven).at(dotaoss_testkit::ARENA_WEST).hold();
    s.hero(lion).at(arena_east(120)).hold();
    let lion_arm0 = s.view(lion).armor;
    s.hero(sven).attack(lion).until_hit_on(lion);
    s.hero(sven).stop();
    assert_eq!(s.view(lion).armor, lion_arm0 - Fixed::from_int(2));

    // Subject: attacking Dire mid Tier 1 tower reduces its armor from 12.0 to 10.0 on live 7029.
    let tower = s.tower(sven, Team::Dire, 1, 1);
    let tpos = s.unit_view(tower).pos;
    assert_eq!(s.unit_view(tower).armor, Fixed::from_int(12));
    s.hero(sven)
        .at(Vec2::from_ints(tpos.x.to_int() - 180, tpos.y.to_int()))
        .hold();
    s.hero(sven).attack(tower).until_hit_on(tower);
    s.hero(sven).stop();
    s.advance(100.ms());
    assert_eq!(s.unit_view(tower).armor, Fixed::from_int(10));
    assert!(s.unit_view(tower).has_effect(Ef::ORB_OF_CORROSION_DEBUFF));
}
