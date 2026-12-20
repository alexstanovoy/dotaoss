//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Giant's Ring (`item_giants_ring`, Tier 4).

mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, HeroId, Target};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, item};

#[test]
fn giants_ring_trample_scales_with_str_and_aoe_bonus_ignores_break_and_skips_illusions() {
    // Giant's Ring (`item_giants_ring`, Tier 4):
    //   Passive: unobstructed pathing, +60% model scale, deals `100%` of carrier's STR per second
    //   as magical damage (in 0.5s ticks) within `damage_radius = 100` (`affected_by_aoe_increase = 1`)!
    // Pudge L1 (25 STR) + 2x Heart (+80 STR) + Iron Branch (+1) = 106 STR (even, so no half point:
    // see the odd-strength RED) -> 53 raw per 0.5s tick -> against Lion (27.375% MR):
    // 53 * 0.72625 = 38.49 -> 39 per tick (each hit reports its HP loss rounded up).
    // The foes wait 1000u+ east, then step in together; any 2.0s (60 frames) window holds exactly
    // 4 ticks whatever the tick phase: 156. A second Pudge with Gleipnir (+60 AoE -> 160u)
    // reaches its foe at 135u; the first Pudge misses the one at 165u (> 100u).
    let (mut s, [pudge, _pudge_aoe, close_foe, out_foe, aoe_foe]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE)
            .level(1)
            .at(ARENA_WEST)
            .item("item_heart")
            .item("item_heart")
            .item("item_branches")
            .neutral(
                4,
                "item_giants_ring",
                Some(item("item_enhancement_fleetfooted")),
            ),
        Seat::rad(HeroId::PUDGE)
            .level(1)
            .east(600)
            .item("item_heart")
            .item("item_heart")
            .item("item_branches")
            .item("item_gungir")
            .neutral(
                4,
                "item_giants_ring",
                Some(item("item_enhancement_fleetfooted")),
            ),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(1000)
            .item("item_heart")
            .item("item_heart"),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(1100)
            .item("item_heart")
            .item("item_heart"),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(1200)
            .item("item_heart")
            .item("item_heart"),
    ])
    .passive()
    .build();

    // Break does NOT disable the item passive.
    s.hero(pudge)
        .control(Target::None, ControlKind::Break, 3.s());
    s.hero(close_foe).at(arena_east(60));
    s.hero(out_foe).at(arena_east(165));
    s.hero(aoe_foe).at(arena_east(735));
    let m1 = s.checkpoint();
    s.advance(2.s());
    s.observe_damage_since(m1, close_foe)
        .by_item("item_giants_ring")
        .assert_in(Interval::data(
            "Giant's Ring 106 STR: 4 ticks of ceil(53 * 0.72625 = 38.49) = 156",
            156..=156,
        ));
    s.observe_damage_since(m1, out_foe)
        .by_item("item_giants_ring")
        .assert_eq(0);
    s.observe_damage_since(m1, aoe_foe)
        .by_item("item_giants_ring")
        .assert_in(Interval::data(
            "Giant's Ring + Gleipnir (+60 AoE -> 160u) reaches 135u: 4 ticks of 39 = 156",
            156..=156,
        ));

    // Verify Manta illusion does NOT deal Giant's Ring trample!
    s.hero(pudge).at(arena_east(1050)).item("item_manta");
    s.advance(100.ms());
    s.hero(pudge).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill = s.illusion(pudge, 0);
    s.hero(out_foe).at(arena_east(1110));
    s.hero(pudge).at(arena_east(1400));
    s.advance(100.ms());
    let m_ill = s.checkpoint();
    s.unit(ill).move_to(arena_east(1110));
    s.advance(1.5.s());
    s.observe_damage_since(m_ill, out_foe)
        .by_item("item_giants_ring")
        .assert_eq(0);
}

#[test]
#[ignore = "pv3 RED: Giant's Ring keeps the half point of odd strength per 0.5s tick on live Dota 7.42a (25 STR: 12.5 raw -> 10 per tick, 40 after 4 ticks), while dotaoss truncates str * pct / 100 / 2 to 12 raw (9 per tick, 36 after 4 ticks)"]
fn giants_ring_trample_tick_keeps_the_half_point_of_odd_strength() {
    // Live Dota 7.42a (`7029`): a 0.5s Giant's Ring tick deals half of `100%` of STR per second
    // without rounding, so a 25 STR Pudge deals 12.5 raw -> 12.5 * 0.72625 = 9.08 -> 10 per tick
    // (each hit reports its HP loss rounded up). `dotaoss` (`neutral.rs` `tick_giants_ring`)
    // computes `str * pct / 100 / 2` in integers: 12 raw -> 8.72 -> 9 per tick.
    // Control: a 26 STR Pudge (+ Iron Branch) deals 13 raw -> 9.44 -> 10 per tick in both engines.
    let (mut s, [_odd, _even, odd_foe, even_foe]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE).level(1).at(ARENA_WEST).neutral(
            4,
            "item_giants_ring",
            Some(item("item_enhancement_fleetfooted")),
        ),
        Seat::rad(HeroId::PUDGE)
            .level(1)
            .east(600)
            .item("item_branches")
            .neutral(
                4,
                "item_giants_ring",
                Some(item("item_enhancement_fleetfooted")),
            ),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(1000)
            .item("item_heart"),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(1100)
            .item("item_heart"),
    ])
    .passive()
    .build();

    s.hero(odd_foe).at(arena_east(60));
    s.hero(even_foe).at(arena_east(660));
    // Any 2.0s (60 frames) window holds exactly 4 ticks, whatever the tick phase.
    let m = s.checkpoint();
    s.advance(2.s());
    s.observe_damage_since(m, even_foe)
        .by_item("item_giants_ring")
        .assert_in(Interval::data(
            "26 STR: 4 ticks of ceil(13 * 0.72625 = 9.44) = 40",
            40..=40,
        ));
    s.observe_damage_since(m, odd_foe)
        .by_item("item_giants_ring")
        .assert_in(Interval::data(
            "25 STR: 4 ticks of ceil(12.5 * 0.72625 = 9.08) = 40",
            40..=40,
        ));
}
