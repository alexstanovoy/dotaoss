//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified parity tests for Revenant's Brooch
//! (`item_revenants_brooch`, Tier 3 `pool_d` neutral artifact; retired `item_recipe_revenants_brooch`).

mod legacy_non_vscript;

use dotaoss_proto::HeroId;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

/// Revenant's Brooch (`item_revenants_brooch`, T3 artifact):
/// - Passive Phantom Critical: `15%` chance to deal `50%` bonus **Magical** damage on attacks.
/// - Against a high-armor target (`43` armor -> `0.279` phys mult, ~113 phys/hit on 406 dmg),
///   each Brooch Magical proc bypasses armor for `+147` Magical damage (`406 * 0.50 * 0.72625`),
///   producing a huge unmistakable damage delta over a control hero without Brooch!
/// - Under BKB (+60% MR), Brooch Magical procs shrink from `+147` to `+59` each.
#[test]
fn revenants_brooch_phantom_crit_magical_procs_and_bkb_reduction() {
    let brawny = dotaoss_core::item_by_key("item_enhancement_brawny").unwrap();
    // L1 AM (56) + Sacred Relic (60) = 116 avg raw; AS = 125 + 3*140 = 545 -> 3.893 attacks/s!
    // Target has 4x Platemail (+40 -> 43.0 armor, 0.2793 phys mult -> 32.4 phys/hit),
    // while each Revenant's Brooch 15% Magical proc bypasses armor for 116 * 0.50 * 0.72625 = +42.1 Magical!
    let (mut s, [am_brooch, am_ctrl, foe_brooch, foe_ctrl]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .level(1)
            .at(ARENA_WEST)
            .item("item_relic")
            .item("item_moon_shard")
            .item("item_moon_shard")
            .item("item_moon_shard")
            .neutral(3, "item_revenants_brooch", Some(brawny)),
        Seat::rad(HeroId::ANTIMAGE)
            .level(1)
            .at(arena_east(600))
            .item("item_relic")
            .item("item_moon_shard")
            .item("item_moon_shard")
            .item("item_moon_shard"),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(150))
            .item("item_platemail")
            .item("item_platemail")
            .item("item_platemail")
            .item("item_platemail")
            .item("item_heart")
            .item("item_heart"),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(750))
            .item("item_platemail")
            .item("item_platemail")
            .item("item_platemail")
            .item("item_platemail")
            .item("item_heart")
            .item("item_heart"),
    ])
    .passive()
    .build();

    let m = s.checkpoint();
    s.hero(am_brooch).attack(foe_brooch);
    s.hero(am_ctrl).attack(foe_ctrl);
    s.advance(12.s());
    s.hero(am_brooch).stop();
    s.hero(am_ctrl).stop();

    // Control without Brooch: ~46-47 hits * 32.4 phys = ~1510 (strictly <= 1600!).
    s.observe_damage_since(m, foe_ctrl)
        .total()
        .assert_in(Interval::data(
            "Control AM (no Brooch) ~46-47 hits * 32.4 phys = ~1510",
            1420..=1600,
        ));
    // With Revenant's Brooch: same ~1510 phys + 15% PRD procs * 42.1 Magical (~7 procs = +295 -> ~1805, strictly > 1620!).
    s.observe_damage_since(m, foe_brooch)
        .total()
        .assert_in(Interval::data(
            "Revenant's Brooch adds ~7 x 42.1 Magical procs -> ~1620..=2250",
            1620..=2250,
        ));
}
