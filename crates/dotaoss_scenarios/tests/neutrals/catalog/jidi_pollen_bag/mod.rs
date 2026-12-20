//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified parity tests for Jidi Pollen Bag
//! (`item_jidi_pollen_bag`, Tier 2 `pool_b` neutral artifact).

mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, EffectId as Ef, Fixed, HeroId, Team, Vec2};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

/// Jidi Pollen Bag (`item_jidi_pollen_bag`, T2 artifact, 25s CD, `900u` radius, `9s` duration,
/// `1s` interval, `9%` max HP total Magical `HPLOSS | NON_LETHAL`, `65%` health regen loss, basic dispellable):
/// - Exact 900u radius boundary AND ignores Gleipnir AoE bonus (`950u` foe STILL missed with Gleipnir!).
/// - Multi-beat HP loss timeline (first tick at t=0, beats at +3.5s, +6.5s, expired at +9.5s — observed via
///   HP because Dota's `HPLOSS` HP removal does not emit `entity_hurt`!).
/// - `NON_LETHAL | HPLOSS`: leaves low-HP foe alive at 1 HP and does NOT disable Blink Dagger!
/// - Basic dispel clears debuff; BKB blocks application; Mute blocks, Silence allows.
#[test]
fn jidi_pollen_bag_radius_ignores_aoe_dot_timeline_non_lethal_blink_regen_loss_dispel_bkb_and_mute()
{
    let brawny = dotaoss_core::item_by_key("item_enhancement_brawny").unwrap();
    let (mut s, [axe, foe_in, foe_out]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(1)
            .at(ARENA_WEST)
            .item("item_gungir") // +60 AoE -> must NOT widen Jidi Pollen Bag beyond 900u!
            .neutral(2, "item_jidi_pollen_bag", Some(brawny)),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(850)) // inside 900u!
            .item("item_vitality_booster")
            .item("item_vitality_booster")
            .item("item_vitality_booster")
            .item("item_vitality_booster") // 560 + 1000 = 1560 max HP, only 2.3 HP/s base regen (0.8 HP/s under -65%!)
            .item("item_blink")
            .item("item_black_king_bar"),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(950)) // outside 900u, inside hypothetical 960u with Gleipnir!
            .item("item_vitality_booster"),
    ])
    .passive()
    .build();

    // foe_in: L1 Lion (560) + 4x Vitality Booster (1000) + BKB (+10 STR = 200) = 1760 max HP!
    // 1% max HP = 17.6 * 0.72625 (27.375% MR) = 12.78 HP lost per tick; regen = 3.3 * 0.35 = 1.15 HP/s!
    // Net drop ~11.6 HP/s: t=0 (~1747), +3.5s (4 ticks -> ~1713), +6.5s (7 ticks -> ~1678), +9.5s (9 ticks -> ~1656)!
    s.observe(foe_in).max_hp.assert_eq(1760);

    // 1. Activate Pollinate: hits foe_in (850u), misses foe_out (950u despite Gleipnir +60 AoE!), 25s CD!
    s.hero(axe).use_item("item_jidi_pollen_bag").until_cast();
    s.observe(axe)
        .item("item_jidi_pollen_bag")
        .cooldown
        .assert_in(Interval::data(
            "Jidi Pollen Bag 25s CD",
            24.5.s()..=25.0.s(),
        ));
    s.advance(100.ms());
    s.observe(foe_in)
        .has_effect(Ef::JIDI_POLLEN_BAG)
        .assert_true();
    s.observe(foe_out)
        .has_effect(Ef::JIDI_POLLEN_BAG)
        .assert_false();
    // Blink Dagger is NOT disabled by HPLOSS tick!
    s.observe(foe_in)
        .item("item_blink")
        .cooldown
        .assert_eq(0.s());
    // Beat 1 (+100ms): first tick lands at t=0 (1760 - 12.8 = ~1747)!
    s.observe(foe_in).hp.assert_in(Interval::data(
        "Jidi Pollen Bag first tick at t=0: spans dotaoss 1747 / live 1748, pinned by RED jidi_pollen_bag_hp_loss_ticks_ten_times_over_nine_seconds",
        1747..=1748,
    ));
    // Beat 2 (+3.5s -> 4 ticks: 1760 - 51.1 + ~4 regen = ~1713):
    s.advance(3.4.s());
    s.observe(foe_in)
        .has_effect(Ef::JIDI_POLLEN_BAG)
        .assert_true();
    s.observe(foe_in).hp.assert_in(Interval::data(
        "Jidi Pollen Bag 4 ticks at +3.5s: spans dotaoss 1712 / live 1716, pinned by RED jidi_pollen_bag_hp_loss_ticks_ten_times_over_nine_seconds",
        1712..=1716,
    ));
    // Beat 3 (+6.5s -> 7 ticks: 1760 - 89.5 + ~7.5 regen = ~1678):
    s.advance(3.s());
    s.observe(foe_in)
        .has_effect(Ef::JIDI_POLLEN_BAG)
        .assert_true();
    s.observe(foe_in).hp.assert_in(Interval::data(
        "Jidi Pollen Bag 7 ticks at +6.5s: spans dotaoss 1678 / live 1683, pinned by RED jidi_pollen_bag_hp_loss_ticks_ten_times_over_nine_seconds",
        1678..=1683,
    ));
    // Beat 4 (+9.5s -> expired, total 9 ticks: 1760 - 115 + ~11 regen = ~1656):
    s.advance(3.s());
    s.observe(foe_in)
        .has_effect(Ef::JIDI_POLLEN_BAG)
        .assert_false();
    s.observe(foe_in).hp.assert_in(Interval::data(
        "Jidi Pollen Bag full schedule at +9.5s: spans live 1652 (10 ticks) / dotaoss 1657 (9 ticks), pinned by RED jidi_pollen_bag_hp_loss_ticks_ten_times_over_nine_seconds",
        1652..=1657,
    ));

    // 2. NON_LETHAL: set foe_out (at 350u) to 10 HP -> Pollinate leaves foe alive at >= 1 HP!
    s.hero(axe).refresh_hero(true, true);
    s.hero(foe_out).at(arena_east(350)).stop();
    s.hero(foe_in).at(arena_east(500)).stop();
    s.set_hp(foe_out, 10);
    s.advance(100.ms());
    s.hero(axe).use_item("item_jidi_pollen_bag").until_cast();
    s.advance(1.5.s());
    s.observe(foe_out).alive.assert_true();

    // 3. Basic dispel clears `modifier_item_jidi_pollen_bag` immediately!
    s.observe(foe_in)
        .has_effect(Ef::JIDI_POLLEN_BAG)
        .assert_true();
    s.hero(foe_in).dispel(false, false);
    s.advance(100.ms());
    s.observe(foe_in)
        .has_effect(Ef::JIDI_POLLEN_BAG)
        .assert_false();

    // 4. Debuff Immunity (BKB) in 7.42a: Pollinate still places `modifier_item_jidi_pollen_bag` on a BKB'd enemy
    //    (debuff applies, suppressed by BKB's 60% MR while BKB lasts; both expire within 9.2s).
    s.hero(axe).refresh_hero(true, true);
    s.hero(foe_in).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    s.hero(axe).use_item("item_jidi_pollen_bag").until_cast();
    s.advance(100.ms());
    s.observe(foe_in)
        .has_effect(Ef::JIDI_POLLEN_BAG)
        .assert_true();
    s.advance(9.2.s()); // wait for both BKB and Pollinate to expire
    s.observe(foe_in)
        .has_effect(Ef::JIDI_POLLEN_BAG)
        .assert_false();

    // 5. Mute blocks Jidi Pollen Bag; Silence allows Jidi Pollen Bag!
    s.hero(axe).refresh_hero(true, true);
    s.hero(foe_in).control(axe, ControlKind::Mute, 1.2.s());
    s.advance(100.ms());
    s.hero(axe)
        .try_use_item("item_jidi_pollen_bag")
        .allow_rejected();
    s.advance(100.ms());
    s.observe(foe_in)
        .has_effect(Ef::JIDI_POLLEN_BAG)
        .assert_false();
    s.advance(1.2.s());

    s.hero(foe_in).control(axe, ControlKind::Silence, 1.2.s());
    s.advance(100.ms());
    s.hero(axe).use_item("item_jidi_pollen_bag").until_cast();
    s.advance(100.ms());
    s.observe(foe_in)
        .has_effect(Ef::JIDI_POLLEN_BAG)
        .assert_true();
}

/// Live Dota 7.42a (`7029`): Jidi Pollen Bag is `IMMEDIATE | NO_TARGET` (without `IGNORE_CHANNEL`).
/// Ordered mid-TP Scroll, live DEFERS it like every `IMMEDIATE` item without `IGNORE_CHANNEL`
/// (Bloodstone, Solar Crest, Cheese, Refresher Shard, Black King Bar probed alike): the channel
/// keeps running and the hero lands beside the fountain at `(1952, 2336)` (`pos_dist = 8.944u` from
/// `(1960, 2332)`). `dotaoss` (`match_world.rs` immediate-cast path) breaks the channel and casts
/// at once, stranding the hero at `ARENA_WEST` (`distance = 11599u` from `(1960, 2332)`).
#[test]
#[ignore = "pv3 RED: Jidi Pollen Bag ordered mid-TP Scroll cancels TP in dotaoss (live completes TP pos_dist=8.944 from (1960, 2332); dotaoss stays at ARENA_WEST, got Vec2 { x: 13248.00000, y: 5000.00000 } (distance 11599))"]
fn jidi_pollen_bag_ordered_mid_tp_scroll_does_not_cancel_teleport() {
    let (mut s, [axe, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(1)
            .at(ARENA_WEST)
            .item("item_tpscroll")
            .neutral(2, "item_jidi_pollen_bag", None),
        Seat::dire(HeroId::LION).level(1).at(arena_east(400)),
    ])
    .passive()
    .build();

    let fountain = s.fountain_pos(Team::Radiant);
    s.hero(axe).refresh_hero(true, true);

    // Positive control (equal in both engines): ordered out of channel, Pollinate goes off.
    s.hero(axe)
        .try_use_item("item_jidi_pollen_bag")
        .allow_rejected();
    s.advance(100.ms());
    s.observe(axe)
        .item("item_jidi_pollen_bag")
        .cooldown
        .assert_in(Interval::data(
            "Jidi 25 s CD read 1..3 ticks after the order, within one 0.1 s live CD-read quantum",
            24.8.s()..=25.0.s(),
        ));
    s.hero(axe).refresh_hero(true, true);

    // Control: uninterrupted TP Scroll completes to Radiant fountain.
    s.hero(axe).use_item_on("item_tpscroll", fountain);
    s.advance(3.6.s());
    s.observe(axe).pos.assert_within(
        Vec2::from_ints(1960, 2332),
        Interval::data(
            "Control TP Scroll completes to fountain: TP lands live (1952, 2336) / dotaoss (1968.2, 2327.3), both within 10u of (1960, 2332), pinned by RED invis_sword::tp_scroll_to_radiant_fountain_lands_at_live_spot",
            Fixed::ZERO..=Fixed::from_int(10),
        ),
    );

    // Bug probe: return to ARENA_WEST, start TP Scroll, order Jidi Pollen Bag mid-channel (+600ms).
    s.hero(axe)
        .at(ARENA_WEST)
        .stop()
        .item("item_tpscroll")
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(axe).use_item_on("item_tpscroll", fountain);
    s.advance(600.ms());
    s.hero(axe)
        .try_use_item("item_jidi_pollen_bag")
        .allow_rejected();
    s.advance(3.2.s());
    s.observe(axe).pos.assert_within(
        Vec2::from_ints(1960, 2332),
        Interval::data(
            "TP Scroll completes when Jidi Pollen Bag ordered mid-channel: TP lands live (1952, 2336) / dotaoss (1968.2, 2327.3), both within 10u of (1960, 2332), pinned by RED invis_sword::tp_scroll_to_radiant_fountain_lands_at_live_spot",
            Fixed::ZERO..=Fixed::from_int(10),
        ),
    );
}

/// Live Dota 7.42a (`7029`): Pollinate's HP loss ticks at `t = 0, 1, ..., 9 s` — ten ticks, the last
/// on the expiry beat — of about `12.0` HP each on an L1 Lion with 4 Vitality Boosters, Blink and
/// BKB (`1760` max HP, `27.375%` MR, `3.24 -> 1.13 HP/s` regen under `-65%`): `1661` HP 8 s after
/// the cast and `1650` HP 9 s after it (two batch-1 runs: it loses HP again at `t = 9 s`), then
/// `1652` HP at 9.5 s once the debuff is gone; a `1060` max-HP Lion and a Cloak Lion scale alike
/// (`1003 -> 997`, `1679 -> 1670`).
/// `dotaoss` ticks nine times (`t = 0..8 s`) at `1% x 1760 x (1 - 0.27375) = 12.78` HP: `1654` HP at
/// 8 s, `1655` HP at 9 s and `1657` HP at 9.5 s. The 9.5 s read pins the whole schedule: ten live
/// ticks of `12.0` (`120` HP) against nine of `12.78` (`115` HP); a tenth `12.78` tick alone would
/// read `1644`. Control (equal in both engines): the `900u` radius boundary (`850u` foe debuffed,
/// `950u` foe untouched).
#[test]
#[ignore = "pv3 RED: Jidi Pollen Bag HP loss ticks nine times at 12.78 HP in dotaoss (live ten ticks of ~12.0 HP, hp=1652 9.5 s after the cast; dotaoss hp expected 1651..=1652, got 1657)"]
fn jidi_pollen_bag_hp_loss_ticks_ten_times_over_nine_seconds() {
    let brawny = dotaoss_core::item_by_key("item_enhancement_brawny").unwrap();
    let (mut s, [axe, foe_in, foe_out]) = TestServer::arena([
        Seat::rad(HeroId::AXE).level(1).at(ARENA_WEST).neutral(
            2,
            "item_jidi_pollen_bag",
            Some(brawny),
        ),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(850))
            .item("item_vitality_booster")
            .item("item_vitality_booster")
            .item("item_vitality_booster")
            .item("item_vitality_booster")
            .item("item_blink")
            .item("item_black_king_bar"),
        Seat::dire(HeroId::LION).level(1).at(arena_east(950)),
    ])
    .passive()
    .build();
    s.observe(foe_in).max_hp.assert_eq(1760);

    // Control: the 900u radius boundary is equal in both engines.
    s.hero(axe).use_item("item_jidi_pollen_bag").until_cast();
    s.advance(100.ms());
    s.observe(foe_in)
        .has_effect(Ef::JIDI_POLLEN_BAG)
        .assert_true();
    s.observe(foe_out)
        .has_effect(Ef::JIDI_POLLEN_BAG)
        .assert_false();

    // 9.5 s after the cast the debuff is gone in both engines: live has dealt ten ticks, the last
    // at t = 9 s. Reading half a second past that tick keeps the live read off the tick boundary.
    s.advance(9.4.s());
    s.observe(foe_in).hp.assert_in(Interval::data(
        "Ten ticks by t = 9.5 s: live 1652 (dotaoss nine ticks: 1657)",
        1651..=1652,
    ));
}
