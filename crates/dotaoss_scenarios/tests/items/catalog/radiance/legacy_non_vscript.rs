//! Non-VScript shop, Secret Shop, lock-combine, DisassembleRule::Always (even after 10 s),
//! sellback, and +250 day vision (`upgrade_day_vision`) tests for Radiance (`item_radiance`).
//!
//! `dotaoss_testkit` VScript gaps: shop economy/gold accounting, Secret Shop restriction,
//! `Order::LockCombine`, `Order::Disassemble`, and team fog-of-war day vision range queries.

use dotaoss_proto::{HeroId, Team};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer, arena_east};

#[test]
fn radiance_shop_secret_components_lock_always_disassemble_and_sellback() {
    let (mut s, [lion, _]) = TestServer::fountain_duel(HeroId::LION, HeroId::PUDGE);
    let secret = s.secret_shop_pos(Team::Radiant);
    let home = s.fountain_pos(Team::Radiant);
    s.hero(lion).at(secret).set_gold(15_000);

    // Pre-horn (0 passive GPM): Sacred Relic (3400 secret) + Talisman of Evasion (1300 secret) = 4700.
    let mut spent = 0i32;
    let g1 = s.player(lion).gold();
    s.hero(lion).buy("item_relic");
    spent += g1 - s.player(lion).gold();
    s.hero(lion).set_combine_lock("item_relic", true);
    let g2 = s.player(lion).gold();
    s.hero(lion).buy("item_talisman_of_evasion");
    spent += g2 - s.player(lion).gold();
    assert_eq!(spent, 4700);
    assert!(!s.view(lion).has_item("item_radiance"));

    // Unlocking auto-combines into Radiance (0-cost recipe).
    s.hero(lion).set_combine_lock("item_relic", false);
    s.advance(100.ms());
    assert!(s.view(lion).has_item("item_radiance"));

    // ItemDisassembleRule = ALWAYS: CAN disassemble even AFTER 10 s grace window!
    s.start_game();
    s.advance(12.s());
    s.hero(lion).disassemble("item_radiance");
    assert!(!s.view(lion).has_item("item_radiance"));
    assert!(s.view(lion).has_item("item_relic"));
    assert!(s.view(lion).has_item("item_talisman_of_evasion"));

    // Re-combine and verify 50% sellback (2350 gold) at fountain.
    s.hero(lion)
        .set_combine_lock("item_relic", false)
        .set_combine_lock("item_talisman_of_evasion", false);
    s.advance(100.ms());
    assert!(s.view(lion).has_item("item_radiance"));
    s.hero(lion).at(home);
    let g_pre = s.player(lion).gold();
    s.hero(lion).sell("item_radiance");
    assert!((2350..=2351).contains(&(s.player(lion).gold() - g_pre)));
}

#[test]
#[ignore = "pv3 RED: KV-only, not live-verified: items.txt 7029 gives item_radiance upgrade_day_vision=250 (1800 -> 2050 u) but dotaoss_core never wires it (enemy at 1950 u stays fogged); the VScript oracle exports no fog/vision checks, so live 7029 has not confirmed this gap"]
fn radiance_grants_250_bonus_day_vision_range() {
    // Daytime hero base vision is 1800 u; Radiance adds +250 day vision -> 2050 u.
    let (mut s, [lion, foe]) =
        TestServer::arena([Seat::rad(HeroId::LION), Seat::dire(HeroId::SVEN).east(1950)])
            .all_vision(false)
            .passive()
            .build();

    s.start_game();
    s.advance(200.ms());
    // Control: at 1950 u (> 1800 u base day vision), Lion cannot see foe before Radiance.
    assert!(s.entity_of(lion, foe).is_none());

    // Equipping Radiance (+250 day vision -> 2050 u) reveals foe at 1950 u!
    s.hero(lion).at(ARENA_WEST).item("item_radiance");
    s.hero(foe).at(arena_east(1950));
    s.advance(300.ms());
    assert!(s.entity_of(lion, foe).is_some());
}
