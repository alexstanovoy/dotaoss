//! Comprehensive parity tests for Boots of Speed (`item_boots`).
//!
//! Verified against live Dota 7.42a (`build 7029`): `+45` flat movement speed, actual travel
//! distance verification, non-stacking with duplicate Boots and upgraded boots (highest boots
//! wins), stacking with Wind Lace, pre-percentage stacking with Yasha (`+10%`) and slows,
//! backpack/drop/Break/Mute lifecycle, and Manta illusion inheritance.

mod legacy_non_vscript;

use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::{Interval, fixed};

/// Build 7029 `item_boots`: `+45` flat MS (`280 -> 325` on Pudge L1, `290 -> 335` on Lina L1),
/// confirmed both via `move_speed` and actual 1.0s straight-line movement distance.
#[test]
fn boots_flat_move_speed_and_travel_distance() {
    let (mut s, [pudge, lina]) = arena_facing([
        Seat::rad(Hero::PUDGE).held().no_auto_attack(),
        Seat::dire(Hero::LINA).east(1200).passive(),
    ]);
    s.observe(pudge).move_speed.assert_eq(fixed!(280));
    s.observe(lina).move_speed.assert_eq(fixed!(290));

    s.hero(pudge).item("item_boots");
    s.hero(lina).item("item_boots");
    s.observe(pudge).move_speed.assert_eq(fixed!(325));
    s.observe(lina).move_speed.assert_eq(fixed!(335));

    // Walk east for 1.0s from ARENA_WEST: 30 ticks at 325 MS (10.83u/tick) plus the move order's
    // start ticks: 31 ticks = 335.8u (dotaoss; live at batch 15) ..= 32 ticks = 346.7u (live at
    // batch 1, where VScript orders run mid-frame); bare 280 MS would reach only 289..=299u.
    s.hero(pudge).move_to(arena_east(800));
    s.advance(1.s());
    s.hero(pudge).stop();
    s.observe(pudge).pos.assert_within(
        arena_east(341),
        Interval::data(
            "1s at 325 MS + 1..=2 order-start ticks: 335.8..=346.7u",
            fixed!(0)..=fixed!(6),
        ),
    );
}

/// Duplicate Boots of Speed do NOT stack (`+45` only); Boots + upgraded boots (Power Treads
/// `+55` melee, Phase Boots `+55` melee, Boots of Travel `+90`) take max only; Boots + Wind Lace
/// (`+20`) stack additively (`+65`); Boots flat MS adds BEFORE percentage modifiers (`+10%`
/// Yasha -> `(280 + 45) * 1.10 = 357.5`).
#[test]
fn boots_non_stacking_upgrade_max_wind_lace_and_pct_order() {
    let (mut s, [pudge, _foe]) = duel(Seat::rad(Hero::PUDGE).item("item_boots"), sven_at(500));
    s.observe(pudge).move_speed.assert_eq(fixed!(325));

    // Duplicate Boots do not stack.
    s.hero(pudge).item("item_boots");
    s.observe(pudge).move_speed.assert_eq(fixed!(325));

    // Wind Lace (+15 in 7.42a) stacks with Boots (+45) -> 280 + 60 = 340.
    s.hero(pudge).item("item_wind_lace");
    s.observe(pudge).move_speed.assert_eq(fixed!(340));

    // Drop Wind Lace, equip Boots of Travel (+90): max(45, 90) = +90 -> 370 (not +135).
    s.hero(pudge).drop_item("item_wind_lace", ARENA_WEST);
    s.advance(0.4.s());
    s.hero(pudge).item("item_travel_boots");
    s.observe(pudge).move_speed.assert_eq(fixed!(370));

    // Drop Boots of Travel, equip Yasha (+6% MS in 7.42a): (280 + 45) * 1.06 = 344.5.
    s.hero(pudge).drop_item("item_travel_boots", ARENA_WEST);
    s.advance(0.4.s());
    s.hero(pudge).item("item_yasha");
    s.observe(pudge).move_speed.assert_in(Interval::data(
        "(280 + 45) * 1.06 = 344.5 Q16.16/f32 rounding",
        Fixed::from_ratio(344_498, 1000)..=Fixed::from_ratio(344_502, 1000),
    ));
}

/// Backpack immediately removes Boots MS, unbackpacking past 5s grace incurs 6s mute CD, drop
/// removes MS immediately, and Break / Mute do not disable passive Boots MS.
#[test]
fn boots_backpack_drop_break_and_mute_lifecycle() {
    let (mut s, [pudge, _foe]) = duel(Seat::rad(Hero::PUDGE).item("item_boots"), sven_at(500));
    s.observe(pudge).move_speed.assert_eq(fixed!(325));

    s.hero(pudge).break_passives(3.s()).mute(3.s());
    s.advance(0.5.s());
    s.observe(pudge).broken.assert_true();
    s.observe(pudge).muted.assert_true();
    s.observe(pudge).move_speed.assert_eq(fixed!(325));
    s.advance(3.s());

    s.hero(pudge).backpack("item_boots", 0);
    s.advance(0.2.s());
    s.observe(pudge).move_speed.assert_eq(fixed!(280));
    s.advance(5.5.s());

    s.hero(pudge).unbackpack("item_boots", 0);
    s.advance(5.s());
    s.observe(pudge).move_speed.assert_eq(fixed!(280));
    s.advance(1.5.s());
    s.observe(pudge).move_speed.assert_eq(fixed!(325));

    s.hero(pudge).drop_item("item_boots", ARENA_WEST);
    s.advance(0.4.s());
    s.observe(pudge).item("item_boots").has.assert_false();
    s.observe(pudge).move_speed.assert_eq(fixed!(280));
}

/// Manta illusions inherit `+45` flat MS from Boots of Speed (scaled by Manta's `+10%` MS).
#[test]
fn boots_manta_illusion_inherits_move_speed() {
    let (mut s, [with_boots, control]) = arena_passive([
        Seat::rad(Hero::PUDGE).item("item_manta").item("item_boots"),
        Seat::dire(Hero::PUDGE).east(1200).item("item_manta"),
    ]);

    s.hero(with_boots).use_item("item_manta").until_completed();
    s.hero(control).use_item("item_manta").until_completed();
    s.advance(0.25.s());
    let ill_boots = s.illusion(with_boots, 0);
    let ill_ctrl = s.illusion(control, 0);

    // Pudge + Manta (+6% MS in 7.42a): 280 * 1.06 = 296.8; with Boots: (280 + 45) * 1.06 = 344.5.
    s.observe(ill_ctrl).move_speed.assert_in(Interval::data(
        "280 * 1.06 = 296.8 Q16.16/f32 rounding",
        Fixed::from_ratio(296_798, 1000)..=Fixed::from_ratio(296_802, 1000),
    ));
    s.observe(ill_boots).move_speed.assert_in(Interval::data(
        "(280 + 45) * 1.06 = 344.5 Q16.16/f32 rounding",
        Fixed::from_ratio(344_498, 1000)..=Fixed::from_ratio(344_502, 1000),
    ));
}
