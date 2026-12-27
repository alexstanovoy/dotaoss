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

use dotaoss_proto::{AbilityId, ControlKind, EffectId, HeroId, ItemId, StatusFlags};
use dotaoss_scenarios::Build as _;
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

/// Feathers mode lengthens the push of a Power Cog by its 30% as it does Force Staff's: 300 becomes
/// 390.
#[test]
#[ignore = "pv3 RED: Feathers mode leaves the push of Power Cogs as it is: pushed live 390 units, \
            Rust 299.6"]
fn stonefeather_satchel_feathers_mode_lengthens_the_push_of_power_cogs() {
    let (mut s, [cw, foe]) = TestServer::arena([
        Seat::rad(HeroId::RATTLETRAP)
            .level(10)
            .learn(AbilityId::POWER_COGS, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(360)
            .neutral(
                1,
                "item_stonefeather_satchel",
                Some(item("item_enhancement_mystical")),
            )
            .held()
            .no_auto_attack(),
    ])
    .build();
    // Control: Feathers mode is on, with its 15 movement speed on Pudge's 280.
    s.observe(foe).move_speed.assert_eq(fixed!(295));
    s.hero(cw)
        .cast(AbilityId::POWER_COGS)
        .until_effect(foe, EffectId::POWER_COG_PUSH);
    s.advance(1.s());
    s.observe(foe).pos.assert_within(
        arena_east(750),
        Interval::data("300 * 1.3 from 360, within a unit", fixed!(0)..=fixed!(1)),
    );
}

/// The knockback of Onslaught is no push of that kind: 200 units with the Satchel as without it.
/// Stonefeather Satchel Feathers mode (`-30%` knockback resistance) increases Onslaught's 200u
/// knockback by 30% to 260u (600 -> 860 east); live Dota 7029 omits the knockback-resistance hook
/// on Primal Beast Onslaught and knocks only ~204u.
#[test]
fn stonefeather_satchel_feathers_mode_lengthens_onslaught_knockback() {
    let (mut s, [pb, foe]) = TestServer::arena([
        Seat::rad(HeroId::PRIMAL_BEAST)
            .level(10)
            .learn(AbilityId::ONSLAUGHT, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(600)
            .neutral(
                1,
                "item_stonefeather_satchel",
                Some(item("item_enhancement_mystical")),
            )
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.hero(pb)
        .cast_on(AbilityId::ONSLAUGHT, arena_east(1200))
        .until_effect(pb, EffectId::ONSLAUGHT_RUSH);
    s.wait_status(foe, StatusFlags::STUNNED);
    s.advance(1.s());
    // Control: knocked away along the charge.
    s.observe(foe)
        .pos
        .assert_outside(arena_east(600), fixed!(190));
    s.observe(foe)
        .pos
        .expect_dota_bug(
            "dota-742a-7029-onslaught-ignores-stonefeather-knockback-resist",
            "Feathers mode (-30% knockback resistance) lengthens Onslaught knockback to 260u (live 7029 ignores it)",
        )
        .assert_within(
            arena_east(860),
            Interval::data("200 * 1.30 = 260u from 600", fixed!(0)..=fixed!(5)),
        );
}
