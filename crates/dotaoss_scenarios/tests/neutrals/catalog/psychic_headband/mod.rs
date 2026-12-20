//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Psychic Headband
//! (`item_psychic_headband`, Tier 2).

mod legacy_non_vscript;

use std::time::Duration;

use dotaoss_proto::{ControlKind, Fixed, HeroId, Target};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, item};

const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

#[test]
fn psychic_headband_pushes_enemy_and_ally_400_over_0_3s_and_bkb_blocks_push() {
    // Psychic Headband (`item_psychic_headband`, Tier 2):
    //   Active (`CD 14s`, `0 mana`, `cast_range 650`, `UNIT_TARGET | BOTH`):
    //     pushes target AWAY from caster by 400u over 0.3s!
    //   Pair with `item_enhancement_mystical` T2 (zero push/MS confounds).
    let (mut s, [caster, ally, foe, bkb_foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).at(ARENA_WEST).neutral(
            2,
            "item_psychic_headband",
            Some(item("item_enhancement_mystical")),
        ),
        Seat::rad(HeroId::LION).level(1).east(200),
        Seat::dire(HeroId::LION).level(1).east(350),
        // West of the caster, off the enemy's push path (350 -> 750).
        Seat::dire(HeroId::LION)
            .level(1)
            .east(-300)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();

    // 1. Push enemy away by 400u (350 -> 750) over 0.3s = 9 ticks of 400/9 = 44.44u: reads at
    //    +3 ticks and at the 750 landing. Live starts the push on the cast tick or the next one
    //    (east 483.33 twice at batch 15, 527.78 three times on a fresh batch-1 server), so +3 ticks
    //    is 3 or 4 steps: east 483.3..527.8.
    s.hero(caster).use_neutral_on(foe).until_cast();
    s.observe(caster).mana.assert_eq(303);
    s.observe(caster)
        .item("item_psychic_headband")
        .cooldown
        .assert_in(Interval::data(
            "Psychic Headband 14s CD",
            13.5.s()..=14.0.s(),
        ));
    s.advance(100.ms());
    s.observe(foe).pos.assert_within(
        arena_east(505),
        Interval::data(
            "Mid-push after 3 ticks: 3 or 4 of 9 steps of 44.44u (1-tick live start jitter) -> east 483.3..527.8 = 505 +- 22.3, +1u float",
            fx(0)..=fx(24),
        ),
    );
    s.advance(400.ms());
    s.observe(foe).pos.assert_within(
        arena_east(750),
        Interval::data(
            "Psychic Headband pushes enemy 400u away (350 -> 750)",
            fx(0)..=fx(15),
        ),
    );

    // 2. Push ally away by 400u (200 -> 600)!
    s.hero(caster).refresh();
    s.advance(100.ms());
    s.hero(caster).use_neutral_on(ally).until_cast();
    s.advance(500.ms());
    s.observe(ally).pos.assert_within(
        arena_east(600),
        Interval::data(
            "Psychic Headband pushes ally 400u away (200 -> 600)",
            fx(0)..=fx(15),
        ),
    );

    // 3. Debuff-immune (BKB) enemy: cast spends CD, enemy is NOT pushed (stays at east 500)!
    s.hero(caster).refresh();
    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();
    s.hero(caster).use_neutral_on(bkb_foe).until_cast();
    s.advance(500.ms());
    s.observe(bkb_foe).pos.assert_within(
        arena_east(-300),
        Interval::data(
            "BKB suppresses Psychic Headband push (stays at east -300)",
            fx(0)..=fx(1),
        ),
    );
}

#[test]
fn psychic_headband_bypasses_linkens_allows_silence_and_does_not_cancel_tp() {
    // 1. Psychic Headband bypasses Linken's Sphere (pushes 300 -> 700, Sphere CD stays 0).
    // 2. Silenced hero CAN cast Psychic Headband; forced push does NOT cancel enemy TP Scroll
    //    (enemy still completes teleport to Dire allied tower >1000u away from east(450)!).
    let (mut s, [caster, linkens_foe, tp_foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).at(ARENA_WEST).neutral(
            2,
            "item_psychic_headband",
            Some(item("item_enhancement_mystical")),
        ),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(300)
            .item("item_sphere"),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(450)
            .item("item_tpscroll"),
    ])
    .passive()
    .build();

    // 1. Linken's Sphere is bypassed by Psychic Headband (pushes 300 -> 700, Sphere CD stays 0).
    s.hero(caster).use_neutral_on(linkens_foe).until_cast();
    s.advance(500.ms());
    s.observe(linkens_foe).pos.assert_within(
        arena_east(700),
        Interval::data(
            "Psychic Headband bypasses Linken's Sphere (pushes 300 -> 700)",
            fx(0)..=fx(15),
        ),
    );
    s.observe(linkens_foe)
        .item("item_sphere")
        .cooldown
        .assert_eq(0.ms());

    // 2. Silenced caster pushes TPing Dire enemy without cancelling their TP Scroll
    //    (Dire enemy completes TP to nearest Dire tower >1000u away from east(450)!).
    s.hero(caster).refresh();
    s.hero(tp_foe).refresh();
    s.advance(100.ms());
    s.hero(caster)
        .control(Target::None, ControlKind::Silence, 2.s());
    s.hero(tp_foe)
        .use_item_on("item_tpscroll", arena_east(1200))
        .until_cast();
    s.advance(200.ms());
    s.hero(caster).use_neutral_on(tp_foe).until_cast();
    s.advance(3.5.s());
    s.observe(tp_foe)
        .pos
        .assert_outside(arena_east(450), fx(1000));
}

#[test]
#[ignore = "pv3 RED: targeting self with Psychic Headband is rejected on live Dota 7.42a (order_rejected.item=true), while dotaoss accepts Order::Use on self at admission"]
fn psychic_headband_rejects_self_cast() {
    // Live Dota 7.42a (`7029`): Psychic Headband cannot target its own carrier (`order_rejected.item=true`).
    // Control: targeting an ally succeeds and pushes them 400u in both engines.
    // `dotaoss` accepts `Order::Use { slot: NEUTRAL, target: self }` at order admission before
    // `push_headband_target` silently drops `on == user`.
    let (mut s, [caster, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).at(ARENA_WEST).neutral(
            2,
            "item_psychic_headband",
            Some(item("item_enhancement_mystical")),
        ),
        Seat::rad(HeroId::LION).level(1).east(200),
        Seat::dire(HeroId::LION).level(1).east(700),
    ])
    .passive()
    .build();

    // Control: pushing ally succeeds (200 -> 600).
    s.hero(caster).use_neutral_on(ally).until_cast();
    s.advance(500.ms());
    s.observe(ally).pos.assert_within(
        arena_east(600),
        Interval::data(
            "Control: Psychic Headband pushes ally 400u (200 -> 600)",
            fx(0)..=fx(15),
        ),
    );

    // Self-cast rejected on live Dota 7.42a (hard-stopping check last).
    s.hero(caster).refresh();
    s.advance(100.ms());
    s.hero(caster)
        .try_use_item_on("item_psychic_headband", caster)
        .expect_any_rejected();
}

#[test]
fn psychic_headband_blocked_by_mute() {
    let (mut s, [caster, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).at(ARENA_WEST).neutral(
            2,
            "item_psychic_headband",
            Some(item("item_enhancement_mystical")),
        ),
        Seat::dire(HeroId::LION).level(1).east(300),
    ])
    .passive()
    .build();

    s.hero(caster).mute(2.s());
    s.advance(100.ms());
    s.hero(caster)
        .try_use_item_on("item_psychic_headband", foe)
        .expect_any_rejected();
}

#[test]
#[ignore = "pv3 RED: Psychic Headband ordered mid-TP Scroll waits for the teleport to land on live Dota 7.42a (item_cd.item_psychic_headband 0 at +1s, then the TP lands >1000u away), while dotaoss uses it at once and cancels the TP (item_cd.item_psychic_headband 13.2s at +1s, caster still at the start)"]
fn psychic_headband_ordered_mid_tp_scroll_waits_for_the_teleport_to_land() {
    // Live Dota 7.42a (`7029`): an item order given while a TP Scroll channels is queued until the
    // teleport lands (`UNIT_TARGET`): the item stays unused mid-channel and the caster teleports,
    // then the order runs. `dotaoss` (`match_world.rs` `interrupt`) uses the item at once and
    // cancels the TP.
    // Control: the same order outside a channel uses the item at once in both engines.
    let (mut s, [lion, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .neutral(
                2,
                "item_psychic_headband",
                Some(item("item_enhancement_mystical")),
            )
            .item("item_tpscroll"),
        Seat::rad(HeroId::LION).level(1).east(150),
        Seat::dire(HeroId::LION).level(1).east(1200),
    ])
    .passive()
    .build();

    s.hero(lion).use_neutral_on(ally).until_cast();
    s.observe(lion)
        .item("item_psychic_headband")
        .cooldown
        .assert_in(Interval::data(
            "Psychic Headband 14s cooldown starts at once outside a channel",
            13.9.s()..=14.s(),
        ));
    s.hero(lion).stop();
    s.advance(100.ms());
    s.hero(lion).at(ARENA_WEST).refresh();
    s.advance(100.ms());
    s.hero(lion)
        .use_item_on("item_tpscroll", arena_east(1200))
        .until_cast();
    s.advance(200.ms());
    s.hero(lion).use_neutral_on(ally);
    s.advance(800.ms());
    s.observe(lion)
        .item("item_psychic_headband")
        .cooldown
        .assert_eq(Duration::ZERO);
    s.advance(2.3.s());
    s.observe(lion).pos.assert_outside(ARENA_WEST, fx(1000));
}
