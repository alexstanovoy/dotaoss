//! Non-VScript shop, Secret Shop, lock-combine, DisassembleRule::Always (even after 10 s),
//! sellback, and +250 day vision (`upgrade_day_vision`) tests for Radiance (`item_radiance`).
//!
//! `dotaoss_testkit` VScript gaps: shop economy/gold accounting, Secret Shop restriction,
//! `Order::LockCombine`, `Order::Disassemble`, and team fog-of-war day vision range queries.

use dotaoss_proto::{HeroId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer, arena_offset};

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

/// Live Dota 7029 verified (probe R-08): although `items.txt` contains a dead KV entry
/// `upgrade_day_vision = 250` on `item_radiance`, equipping Radiance does NOT increase a hero's
/// `1800 u` daytime vision range (`GetDayTimeVisionRange()` stays `1800`, and an unobstructed
/// enemy at `1950 u` stays in fog of war while a control enemy at `1700 u` is visible).
#[test]
fn radiance_does_not_increase_day_vision_range_beyond_1800() {
    // Looking due North from `ARENA_WEST` (`z=128 -> z=0`, unobstructed downhill, zero towers):
    // 1700 u is inside 1800 u base day vision; 1950 u is outside 1800 u (inside hypothetical 2050 u).
    let (mut s, [lion, near_foe, far_foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).at(ARENA_WEST),
        Seat::dire(HeroId::SVEN).at(arena_offset(0, 1700)),
        Seat::dire(HeroId::SVEN).at(arena_offset(0, 1950)),
    ])
    .all_vision(false)
    .day()
    .passive()
    .build();

    s.advance(200.ms());
    // Baseline before Radiance: 1700 u visible, 1950 u fogged.
    s.observe_visible(lion, near_foe).assert_true();
    s.observe_visible(lion, far_foe).assert_false();

    // Equipping Radiance does not grant +250 day vision: 1950 u remains fogged in both engines.
    s.hero(lion).item("item_radiance");
    s.advance(300.ms());
    s.observe_visible(lion, near_foe).assert_true();
    s.observe_visible(lion, far_foe).assert_false();

    // Positive control: walking 250 u north puts `far_foe` at 1700 u along the exact same
    // sightline and reveals it in both engines, proving the test is not occluded by trees/terrain.
    s.hero(lion).move_to(arena_offset(0, 250)).until_arrived();
    s.advance(200.ms());
    s.observe_visible(lion, far_foe).assert_true();
}
