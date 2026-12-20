//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Fallen Sky (`item_fallen_sky`, Tier 4).

mod legacy_non_vscript;

use std::time::Duration;

use dotaoss_proto::{ControlKind, DamageKind, Fixed, HeroId, Target};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, item};

const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

#[test]
fn fallen_sky_descent_states_impact_stun_six_tick_burn_aoe_scaling_and_dispel() {
    // Fallen Sky (`item_fallen_sky`, Tier 4):
    //   Active (`CD 18s`, `0 mana`, `cast_range 1200`, `land_time 1.0s`, `impact_radius 315` [AoE-scalable],
    //   `impact_damage_units 150`, `stun_duration 1.6s`, `burn_dps_units 60`, `burn_duration 6.0s`,
    //   `blink_damage_cooldown 3.0s`):
    //   During 1.0s descent: caster is stunned, invulnerable, and ethereal!
    //   On landing at Lion L1 + Heart (27.375% MR -> mult 0.72625):
    //     impact = 150 * 0.72625 = 108.94 (108..110);
    //     6 burn ticks = 6 * 60 * 0.72625 = 261.45 -> total impact + burn = 370.39 (368..376)!
    //   Pair with `item_enhancement_fleetfooted` (+115 MS, zero HP/MR/amp confounds!).
    let (mut s, [caster, foe, far_foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).at(ARENA_WEST).neutral(
            4,
            "item_fallen_sky",
            Some(item("item_enhancement_fleetfooted")),
        ),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(250)
            .item("item_heart"),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(755)
            .item("item_heart"),
    ])
    .passive()
    .build();

    // Advance >3s on fresh server before Blink-class cast!
    s.advance(3.5.s());

    // 1. Cast at east(400): 0 mana, 18s CD; during descent (+0.3s) caster is stunned, invulnerable, ethereal!
    let m1 = s.checkpoint();
    s.hero(caster).use_neutral_on(arena_east(400)).until_cast();
    s.observe(caster).mana.assert_eq(303);
    s.observe(caster)
        .item("item_fallen_sky")
        .cooldown
        .assert_in(Interval::data("Fallen Sky 18s CD", 17.5.s()..=18.0.s()));
    s.advance(300.ms());
    s.observe(caster).stunned.assert_true();
    s.observe(caster).invulnerable.assert_true();
    s.observe(caster).ethereal.assert_true();
    s.observe_damage_since(m1, foe).assert_eq(0);

    // 2. Just after 1.0s landing (+0.9s -> 1.2s from cast): caster landed cleanly at east(400), foe at east(350)
    //    took ~109 impact & stunned; far_foe at east(755) (355u > 315u + 24u hull = 339u) is MISSED!
    s.advance(900.ms());
    s.observe(caster).stunned.assert_false();
    s.observe(caster).invulnerable.assert_false();
    s.observe(caster).pos.assert_within(
        arena_east(400),
        Interval::data(
            "Fallen Sky lands caster on the clear target east(400) (Q16.16 rounding)",
            fx(0)..=fx(1),
        ),
    );
    s.observe(foe).stunned.assert_true();
    s.observe_damage_since(m1, foe)
        .by_item("item_fallen_sky")
        .assert_in(Interval::data(
            "Fallen Sky impact: 150 * 0.72625 = 108.94",
            108..=110,
        ));
    s.observe_damage_since(m1, far_foe).assert_eq(0);

    // Stun lasts 1.6s & burn ticks every 1.0s (43.58/tick): verify exact mid-beat timeline!
    // t+1.2s from land (2.2s from cast): still stunned, impact (108.9) + tick 1 (43.6) = 152.5 (152..154).
    s.advance(1.s());
    s.observe(foe).stunned.assert_true();
    s.observe_damage_since(m1, foe)
        .by_item("item_fallen_sky")
        .assert_in(Interval::data(
            "Fallen Sky impact + burn tick 1: 108.9 + 43.6 = 152.5",
            151..=155,
        ));
    // t+2.1s from land (3.1s from cast): stun expired, impact + 2 ticks = 196.1 (195..199).
    s.advance(900.ms());
    s.observe(foe).stunned.assert_false();
    s.observe_damage_since(m1, foe)
        .by_item("item_fallen_sky")
        .assert_in(Interval::data(
            "Fallen Sky impact + burn tick 2: 108.9 + 87.2 = 196.1",
            194..=199,
        ));
    // t+5.2s from land (6.2s from cast): impact + 5 burn ticks = 326.8 (325..331), then basic dispel stops burn!
    s.advance(3.1.s());
    s.observe_damage_since(m1, foe)
        .by_item("item_fallen_sky")
        .assert_in(Interval::data(
            "Fallen Sky impact (108.9) + 5 burn ticks (217.9) = 326.8",
            325..=331,
        ));
    let m_disp = s.checkpoint();
    s.dispel(foe, false, false);
    s.advance(2.s());
    s.observe_damage_since(m_disp, foe)
        .by_item("item_fallen_sky")
        .assert_eq(0);

    // 3. AoE scaling with Gleipnir (+60 AoE -> 375u radius): aiming at east(400) now HITS far_foe at east(755) (355u <= 375u)!
    s.hero(caster).at(ARENA_WEST).item("item_gungir").refresh();
    s.advance(3.5.s());
    let m2 = s.checkpoint();
    s.hero(caster).use_neutral_on(arena_east(400)).until_cast();
    s.advance(1.2.s());
    s.observe_damage_since(m2, far_foe)
        .by_item("item_fallen_sky")
        .assert_in(Interval::data(
            "Fallen Sky + Gleipnir (+60 AoE -> 375u) hits far_foe at 355u (~109)",
            108..=110,
        ));
}

#[test]
fn fallen_sky_disjoint_root_disable_silence_and_bkb_reduced_damage() {
    // 1. Disjoints in-flight Ethereal Blade projectile on cast (even while Silenced)!
    // 2. Debuff Immunity (BKB, +60% MR): blocks Fallen Sky stun, while impact deals 40% magic dmg:
    //    150 * 0.72625 * 0.40 = 43.58 (43..45)!
    // 3. Root (`ROOT_DISABLES`) blocks Fallen Sky!
    let (mut s, [caster, foe, bkb_foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).at(ARENA_WEST).neutral(
            4,
            "item_fallen_sky",
            Some(item("item_enhancement_fleetfooted")),
        ),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(700)
            .item("item_ethereal_blade"),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(350)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();

    s.advance(3.5.s());

    // 1. Disjoint E-Blade projectile (700u / 1400 = 0.50s flight; cast Fallen Sky at +0.15s -> 0 dmg!).
    //    Also test landing on BKB'd enemy at east(350): stun blocked, reduced magic damage ~44!
    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();
    let m_disj = s.checkpoint();
    s.hero(foe)
        .use_item_on("item_ethereal_blade", caster)
        .until_cast();
    s.advance(150.ms());
    s.hero(caster)
        .control(Target::None, ControlKind::Silence, 2.s());
    s.hero(caster).use_neutral_on(arena_east(350)).until_cast();
    s.advance(1.2.s());
    s.observe_damage_since(m_disj, caster).assert_eq(0);
    s.observe(bkb_foe).stunned.assert_false();
    s.observe_damage_since(m_disj, bkb_foe)
        .by_item("item_fallen_sky")
        .assert_in(Interval::data(
            "Fallen Sky impact through BKB (+60% MR): 150 * 0.72625 * 0.40 = 43.58",
            43..=45,
        ));

    // 2. Root disables Fallen Sky (hard-stopping check last).
    s.hero(caster).at(ARENA_WEST).refresh();
    s.advance(100.ms());
    s.hero(caster)
        .control(Target::None, ControlKind::Root, 2.s());
    s.advance(100.ms());
    s.hero(caster)
        .try_use_item_on("item_fallen_sky", arena_east(300))
        .expect_any_rejected();
}

#[test]
#[ignore = "pv3 RED: attributed enemy hero damage puts Fallen Sky on a real 3.0s cooldown on live Dota 7.42a (item_cd.item_fallen_sky 2.6s 15 ticks after the hit), while dotaoss keeps blink_damage_cooldown in the internal stack.damage_mute (item_cd 0ns)"]
fn fallen_sky_hero_damage_lockout_is_a_visible_3s_cooldown() {
    // Live Dota 7.42a (`7029`): attributed enemy hero damage starts Fallen Sky's
    // `blink_damage_cooldown = 3.0` as a real item cooldown one tick after the hit
    // (`GetCooldownTimeRemaining()` reads 3.0 at +1 tick, 2.0 at +31 ticks, 0 at +94 ticks).
    // `dotaoss` (`modifiers/mod.rs` `break_on_blows`) keeps the lockout in the internal
    // `stack.damage_mute`, so the item cooldown reads 0 while casts are refused.
    // Control (same hit, same lockout): the cast attempt is refused in both engines (last, as it
    // stops the test).
    let (mut s, [caster, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).at(ARENA_WEST).neutral(
            4,
            "item_fallen_sky",
            Some(item("item_enhancement_fleetfooted")),
        ),
        Seat::dire(HeroId::LION).level(1).east(450),
    ])
    .passive()
    .build();

    s.advance(3.5.s());
    s.hero(foe).hit(caster, 50, DamageKind::Magical);
    s.advance(500.ms());
    s.observe(caster)
        .item("item_fallen_sky")
        .cooldown
        .assert_in(Interval::data(
            "3.0s lockout from 1 tick after the hit, read 15 ticks after it: 3.0 - 14/30 = 2.533; live reads item CDs in 0.1s steps (2.6, +0.001 f32)",
            2.5.s()..=2.601.s(),
        ));
    s.hero(caster)
        .try_use_item_on("item_fallen_sky", arena_east(300))
        .expect_any_rejected();
}

#[test]
#[ignore = "pv3 RED: Fallen Sky aimed at an enemy hero's spot lands the caster 58.0u away on live Dota 7.42a (FindClearSpaceForUnit offset (-46.9, +-34.1), 57.9998 in 3 runs), while dotaoss stops it 24u short on the cast line (distance 24)"]
fn fallen_sky_landing_on_an_occupied_spot_finds_clear_space_58_away() {
    // Live Dota 7.42a (`7029`): Fallen Sky aimed exactly at an enemy Lion lands the caster at
    // the clear spot Dota's `FindClearSpaceForUnit` picks, 58.0u from the aimed point (logged
    // 57.9998 and 57.9998 in two runs; Blink Dagger onto the same spot lands there too).
    // `dotaoss` stops the caster 24u short of the aimed point on the cast line.
    // Control: aimed 100u in front of the same enemy, the caster lands exactly on the point in
    // both engines.
    let (mut s, [caster, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).at(ARENA_WEST).neutral(
            4,
            "item_fallen_sky",
            Some(item("item_enhancement_fleetfooted")),
        ),
        Seat::dire(HeroId::LION).level(1).east(350),
    ])
    .passive()
    .build();

    s.advance(3.5.s());
    s.hero(caster).use_neutral_on(arena_east(250)).until_cast();
    s.advance(1.2.s());
    s.observe(caster).pos.assert_within(
        arena_east(250),
        Interval::data(
            "Fallen Sky lands on a clear aimed point (Q16.16 rounding)",
            fx(0)..=fx(1),
        ),
    );

    s.hero(caster).at(ARENA_WEST).refresh();
    s.advance(100.ms());
    s.hero(caster).use_neutral_on(arena_east(350)).until_cast();
    s.advance(1.2.s());
    // The live landing is 58.0u from the aimed point (+-0.1u float): outside 57.9, within 58.1.
    s.observe(caster)
        .pos
        .assert_outside(arena_east(350), Fixed::from_ratio(579, 10));
    s.observe(caster).pos.assert_within(
        arena_east(350),
        Interval::data(
            "live FindClearSpaceForUnit offset 58.0u, logged 57.9998 twice (+-0.1u float)",
            fx(0)..=Fixed::from_ratio(581, 10),
        ),
    );
}

#[test]
fn fallen_sky_hero_damage_blocks_cast_for_3s_and_mute_blocks_cast() {
    // Behavioral lockout check (active green in both engines):
    // 1. After 50 magical hero damage, waiting 3.2s allows Fallen Sky again.
    // 2. Immediately after 50 magical hero damage, Fallen Sky cast is rejected!
    let (mut s, [caster, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).at(ARENA_WEST).neutral(
            4,
            "item_fallen_sky",
            Some(item("item_enhancement_fleetfooted")),
        ),
        Seat::dire(HeroId::LION).level(1).east(350),
    ])
    .passive()
    .build();

    s.advance(3.5.s());
    s.hero(foe).hit(caster, 50, DamageKind::Magical);
    s.advance(3.2.s());
    // Aimed in front of the foe: landing on its spot would add Dota's clear-space offset.
    s.hero(caster).use_neutral_on(arena_east(250)).until_cast();
    s.advance(1.2.s());
    s.observe(caster).pos.assert_within(
        arena_east(250),
        Interval::data(
            "Fallen Sky usable after 3s hero-damage lockout expires (lands on the clear point)",
            fx(0)..=fx(1),
        ),
    );

    // Immediately after hero damage -> rejected (hard-stopping check last).
    s.hero(caster).at(ARENA_WEST).refresh();
    s.advance(100.ms());
    s.hero(foe).hit(caster, 50, DamageKind::Magical);
    s.advance(100.ms());
    s.hero(caster)
        .try_use_item_on("item_fallen_sky", arena_east(350))
        .expect_any_rejected();
}

#[test]
fn fallen_sky_blocked_by_mute() {
    let (mut s, [caster, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).at(ARENA_WEST).neutral(
            4,
            "item_fallen_sky",
            Some(item("item_enhancement_fleetfooted")),
        ),
        Seat::dire(HeroId::LION).level(1).east(350),
    ])
    .passive()
    .build();

    s.advance(3.5.s());
    s.hero(caster).mute(2.s());
    s.advance(100.ms());
    s.hero(caster)
        .try_use_item_on("item_fallen_sky", arena_east(350))
        .expect_any_rejected();
}

#[test]
#[ignore = "pv3 RED: Fallen Sky ordered mid-TP Scroll waits for the teleport to land on live Dota 7.42a (item_cd.item_fallen_sky 0 at +1s, then the TP lands >1000u away), while dotaoss uses it at once and cancels the TP (item_cd.item_fallen_sky 17.2s at +1s, caster 300u from the start, where it fell)"]
fn fallen_sky_ordered_mid_tp_scroll_waits_for_the_teleport_to_land() {
    // Live Dota 7.42a (`7029`): an item order given while a TP Scroll channels is queued until the
    // teleport lands (`POINT`): the item stays unused mid-channel and the caster teleports, then
    // the order runs. `dotaoss` (`match_world.rs` `interrupt`) uses the item at once and cancels
    // the TP.
    // Control: the same order outside a channel uses the item at once in both engines.
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .neutral(
                4,
                "item_fallen_sky",
                Some(item("item_enhancement_fleetfooted")),
            )
            .item("item_tpscroll"),
        Seat::dire(HeroId::LION).level(1).east(1200),
    ])
    .passive()
    .build();
    // Settle first: a fresh live server can hold Blink-class items on cooldown for ~1.5s.
    s.advance(3.5.s());

    s.hero(lion).use_neutral_on(arena_east(300)).until_cast();
    s.observe(lion)
        .item("item_fallen_sky")
        .cooldown
        .assert_in(Interval::data(
            "Fallen Sky 18s cooldown starts at once outside a channel",
            17.9.s()..=18.s(),
        ));
    s.hero(lion).stop();
    s.advance(1.2.s());
    s.hero(lion).at(ARENA_WEST).refresh();
    s.advance(100.ms());
    s.hero(lion)
        .use_item_on("item_tpscroll", arena_east(1200))
        .until_cast();
    s.advance(200.ms());
    s.hero(lion).use_neutral_on(arena_east(300));
    s.advance(800.ms());
    s.observe(lion)
        .item("item_fallen_sky")
        .cooldown
        .assert_eq(Duration::ZERO);
    s.advance(2.3.s());
    s.observe(lion).pos.assert_outside(ARENA_WEST, fx(1000));
}
