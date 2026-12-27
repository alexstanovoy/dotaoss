//! Shop cost (Perseverance 1400 + Cloak 900 + Blades of Attack 450 + Orb of Venom 350 = 3100g),
//! lock-combine, and 10s disassemble grace tests for `item_mage_slayer`.

use dotaoss_proto::{HeroId, Order, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer};

#[test]
fn mage_slayer_shop_cost_combine_lock_and_disassemble_grace() {
    let (mut s, [hero, _foe]) = TestServer::fountain_duel(HeroId::EARTHSHAKER, HeroId::LION);
    s.start_game();
    let home = s.fountain_pos(Team::Radiant);
    let secret = s.secret_shop_pos(Team::Radiant);
    s.hero(hero).at(home).set_gold(10_000);

    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_orb_of_venom");
    assert_eq!(g0 - s.player(hero).gold(), 350);
    s.hero(hero).set_combine_lock("item_orb_of_venom", true);

    let g1 = s.player(hero).gold();
    s.hero(hero).buy("item_blades_of_attack");
    assert_eq!(g1 - s.player(hero).gold(), 450);

    let g2 = s.player(hero).gold();
    s.hero(hero).buy("item_cloak");
    assert_eq!(g2 - s.player(hero).gold(), 900);

    // Perseverance (Ring of Health + Void Stone = 1400g) requires the Secret Shop!
    s.hero(hero).at(secret);
    let g3 = s.player(hero).gold();
    s.hero(hero).buy("item_pers");
    assert_eq!(g3 - s.player(hero).gold(), 1400);
    assert!(!s.view(hero).has_item("item_mage_slayer"));
    s.hero(hero).at(home);

    s.hero(hero).set_combine_lock("item_orb_of_venom", false);
    s.wait_for_item(hero, "item_mage_slayer", 1.s());
    assert_eq!(
        s.view(hero)
            .try_item("item_mage_slayer")
            .unwrap()
            .sell_price(),
        Some(3100)
    );

    s.advance(2.s());
    s.hero(hero).disassemble("item_mage_slayer");
    s.wait_for_item_gone(hero, "item_mage_slayer", 1.s());
    assert!(s.view(hero).has_item("item_pers"));
    assert!(s.view(hero).has_item("item_cloak"));
    assert!(s.view(hero).has_item("item_blades_of_attack"));
    assert!(s.view(hero).has_item("item_orb_of_venom"));

    s.hero(hero)
        .set_combine_lock("item_pers", false)
        .set_combine_lock("item_cloak", false)
        .set_combine_lock("item_blades_of_attack", false)
        .set_combine_lock("item_orb_of_venom", false);
    s.wait_for_item(hero, "item_mage_slayer", 1.s());
    s.advance(11.s());
    let slot = s.view(hero).item_slot("item_mage_slayer");
    assert!(
        !s.hero(hero)
            .try_order(Order::Disassemble { slot })
            .is_accepted()
    );
    assert_eq!(
        s.view(hero)
            .try_item("item_mage_slayer")
            .unwrap()
            .sell_price(),
        Some(1550)
    );
}

/// Live Dota 7.42a build 7029 applies `modifier_item_mage_slayer_debuff` when attacking Roshan
/// (verified directly via `PerformAttack` on `npc_dota_roshan`). `dotaoss` uses
/// `Affects::EnemyUnitsNoRoshan` and omits the debuff on Roshan.
#[test]
#[ignore = "pv3 RED: Mage Slayer fails to apply its debuff to Roshan: live has modifier_item_mage_slayer_debuff (true), dotaoss false"]
fn mage_slayer_applies_debuff_to_roshan() {
    use dotaoss_proto::{EffectId as Ef, Vec2};
    use dotaoss_testkit::{Seat, arena_east};

    let (mut s, [es, lion]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .at_game_time(1)
        .seats([
            Seat::rad(HeroId::EARTHSHAKER)
                .level(10)
                .item("item_mage_slayer")
                .item("item_heart"),
            Seat::dire(HeroId::LION).east(120).item("item_heart"),
        ])
        .passive()
        .build();

    // Control: attacking an enemy hero applies `modifier_item_mage_slayer_debuff`.
    s.hero(es).at(dotaoss_testkit::ARENA_WEST).hold();
    s.hero(lion).at(arena_east(120)).hold();
    s.hero(es).attack(lion).until_hit_on(lion);
    s.hero(es).stop();
    assert!(s.view(lion).has_effect(Ef::MAGE_SLAYER_DEBUFF));

    // Subject: attacking Roshan in his pit also applies `modifier_item_mage_slayer_debuff` on live 7029.
    let (roshan, pit) = s.find_roshan_in_pit(es);
    s.hero(es)
        .at(Vec2::from_ints(pit.x.to_int() - 120, pit.y.to_int()))
        .hold();
    s.hero(es).attack(roshan).until_hit_on(roshan);
    s.hero(es).stop();
    s.advance(100.ms());
    assert!(s.unit_view(roshan).has_effect(Ef::MAGE_SLAYER_DEBUFF));
}
