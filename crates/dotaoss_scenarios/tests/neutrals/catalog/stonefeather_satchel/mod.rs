//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified black-box E2E tests for
//! Stonefeather Satchel (`item_stonefeather_satchel`, Tier 1 neutral artifact).
//!
//! Build 7029 KV: `ItemIsNeutralActiveDrop = 1`, `ItemPurchasable = 0`, `ItemSellable = 0`,
//! `AbilityBehavior = IMMEDIATE | NO_TARGET` (no `IGNORE_CHANNEL`), `AbilityCooldown = 6`,
//! `knockback_resistance = 30` (`apply_curio_bonus = 1`), `feather_movespeed = 15`,
//! `rocks_armor = 5`.
//!
//! Note: `dotaoss_testkit` VScript compiler currently emits `DOTA_UNIT_ORDER_CAST_TOGGLE` for
//! `item_stonefeather_satchel` (`SwitchMode`), whereas build 7029 KV defines it as
//! `IMMEDIATE | NO_TARGET` (`CAST_NO_TARGET`). Feathers-mode oracle verification lives below,
//! while Rocks-mode toggle, `6s` CD, Mute/Silence toggle, and Curio scaling live in
//! `legacy_non_vscript.rs`.

mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, HeroId, ItemId};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, fixed, item};

/// Stonefeather Satchel defaults to Feathers mode (`+15` MS -> `325`, `+0` armor -> `3.0`,
/// `+30%` self Force Staff distance `600 -> 780u`), unaffected by Break or Mute.
#[test]
fn stonefeather_satchel_feathers_mode_ms_force_staff_scaling_and_ignores_break() {
    let (mut s, [mars, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .item(ItemId::FORCE_STAFF)
            .facing(arena_east(500))
            .neutral(
                1,
                "item_stonefeather_satchel",
                Some(item("item_enhancement_mystical")),
            ),
        Seat::dire(HeroId::PUDGE).east(1400),
    ])
    .passive()
    .build();

    // 1. Default Feathers mode: +15 MS (310 -> 325), +0 armor (3.0), unaffected by Break & Mute!
    s.observe(mars).move_speed.assert_eq(fixed!(325));
    s.observe(mars).armor.assert_eq(fixed!(3));
    s.hero(mars)
        .control(mars, ControlKind::Break, 2.s())
        .mute(2.s());
    s.advance(100.ms());
    s.observe(mars).broken.assert_true();
    s.observe(mars).move_speed.assert_eq(fixed!(325));
    s.observe(mars).armor.assert_eq(fixed!(3));
    s.advance(2.1.s());

    // 2. Feathers mode scales self Force Staff push 600 * 1.30 = 780u!
    s.hero(mars)
        .use_item_on(ItemId::FORCE_STAFF, mars)
        .until_cast();
    s.advance(700.ms());
    s.observe(mars).pos.assert_within(
        arena_east(780),
        Interval::data(
            "Feathers mode scales Force Staff 600 -> 780u (+30%)",
            fixed!(0)..=fixed!(25),
        ),
    );
}
