//! Section E: R — Rearm (`tinker_rearm`) & F — Keen Conveyance (`tinker_keen_teleport`).

use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, ControlKind, HeroId, ItemId, TalentSlot};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

use super::fx;

#[test]
fn rearm_rank_sweep_mana_cd_channel_cancel_l25l_and_refreshes_abilities_not_items() {
    // Ranks 1..3 (Dota 7.42a build 7029):
    // Mana = 100 / 150 / 200, CD = 5.5 / 5.0 / 4.5s, channel = 2.75 / 2.0 / 1.25s (-0.25s L25L TalentSlot::of::<6>()).
    // Refreshes abilities (Laser) ONLY, NOT items (Blink Dagger)!
    for (rank, mana_cost, chan_ms) in [(1u8, 100, 2750u64), (2, 150, 2000), (3, 200, 1250)] {
        let (mut s, [tinker, sven]) = TestServer::arena([
            Seat::rad(HeroId::TINKER)
                .level(18)
                .skills(&[(Ab::LASER, 4), (Ab::REARM, rank)])
                .item(ItemId::BLINK_DAGGER),
            Seat::dire(HeroId::SVEN).east(300).item(ItemId::HEART),
        ])
        .passive()
        .build();
        // Keen Conveyance automatically syncs to Rearm rank!
        s.observe(tinker)
            .ability(Ab::KEEN_TELEPORT)
            .level
            .assert_eq(rank);
        s.hero(tinker).cast_on(Ab::LASER, sven).until_cast();
        s.hero(tinker)
            .use_item_on(ItemId::BLINK_DAGGER, arena_east(-100))
            .until_cast();
        s.hero(tinker).set_vitals(None, Some(300));
        s.advance(100.ms());

        s.hero(tinker).cast(Ab::REARM).until_cast();
        s.observe(tinker).mana.assert_in(Interval::data(
            "Rearm rank mana cost",
            (300 - mana_cost - 3)..=(300 - mana_cost + 5),
        ));
        // Mid-channel (0.25s before end): Laser STILL on cooldown!
        s.advance(Duration::from_millis(chan_ms - 250));
        s.observe(tinker)
            .ability(Ab::LASER)
            .cooldown
            .assert_in(Interval::data(
                "Laser still on CD mid-Rearm channel",
                5.s()..=16.s(),
            ));
        // Right after channel completes: Laser refreshed to 0 CD, Blink Dagger STILL on cooldown!
        s.advance(450.ms());
        s.observe(tinker)
            .ability(Ab::LASER)
            .cooldown
            .assert_eq(Duration::ZERO);
        s.observe(tinker)
            .item(ItemId::BLINK_DAGGER)
            .cooldown
            .assert_in(Interval::data(
                "Rearm does NOT refresh Blink Dagger item CD",
                4.s()..=14.s(),
            ));
    }

    // 2. Cancelling Rearm mid-channel does NOT refresh Laser; L25L TalentSlot::of::<6>() cuts R3 channel 1.25s -> 1.0s!
    let (mut s2, [tinker2, sven2]) = TestServer::arena([
        Seat::rad(HeroId::TINKER)
            .level(25)
            .skills(&[(Ab::LASER, 4), (Ab::REARM, 3)]),
        Seat::dire(HeroId::SVEN).east(300).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s2.hero(tinker2).talent(TalentSlot::of::<6>());
    s2.hero(tinker2).cast_on(Ab::LASER, sven2).until_cast();
    s2.hero(tinker2).cast(Ab::REARM).until_cast();
    s2.advance(0.4.s());
    s2.hero(tinker2).hold(); // cancel mid-channel!
    s2.advance(0.2.s());
    s2.observe(tinker2)
        .ability(Ab::LASER)
        .cooldown
        .assert_in(Interval::data(
            "Cancelled Rearm does NOT refresh Laser",
            8.s()..=16.s(),
        ));

    // Wait for Rearm CD (4.5s) -> complete L25L 1.0s channel -> Laser refreshed by 1.15s (< base 1.25s)!
    s2.advance(4.6.s());
    s2.hero(tinker2).cast(Ab::REARM).until_cast();
    s2.advance(1.15.s());
    s2.observe(tinker2)
        .ability(Ab::LASER)
        .cooldown
        .assert_eq(Duration::ZERO);
}

#[test]
#[ignore = "pv3 RED: Learning Rearm starts Keen Conveyance on a 20s cooldown instead of ready (live Dota 7029: 0s CD, dotaoss: 19.9s CD)"]
fn keen_conveyance_ready_immediately_when_learning_rearm() {
    // Live Dota 7.42a build 7029: leveling Rearm syncs Keen Conveyance to level 1 (control passing in both engines)
    // with 0s cooldown (immediately ready). dotaoss applies `additional_starting_cooldown` (20s) on learn.
    let (mut s, [tinker, _sven]) = TestServer::arena([
        Seat::rad(HeroId::TINKER).level(6),
        Seat::dire(HeroId::SVEN).east(1000),
    ])
    .passive()
    .build();
    s.hero(tinker).learn_ability_order(Ab::REARM);
    s.advance(100.ms());
    s.observe(tinker)
        .ability(Ab::KEEN_TELEPORT)
        .level
        .assert_eq(1);
    s.observe(tinker)
        .ability(Ab::KEEN_TELEPORT)
        .cooldown
        .assert_eq(Duration::ZERO);
}

#[test]
fn keen_conveyance_l20l_channel_global_under_warp_flare_and_root_disable() {
    // R3 Keen Conveyance teleports globally to allied hero even under Warp Flare (-40% cast range),
    // L20L TalentSlot::of::<4>() cuts channel 3.0s -> 2.5s, and Root disables Keen Conveyance!
    let (mut s2, [tinker2, enemy_tinker, ally]) = TestServer::arena([
        Seat::rad(HeroId::TINKER).level(20).learn(Ab::REARM, 3),
        Seat::dire(HeroId::TINKER).east(250).shard(),
        Seat::rad(HeroId::SVEN).east(1400),
    ])
    .passive()
    .build();
    s2.hero(tinker2)
        .talent(TalentSlot::of::<4>()) // L20L -0.5s channel -> 2.5s!
        .refresh_hero(true, true);
    s2.advance(100.ms());

    // Root disables Keen Conveyance!
    s2.hero(tinker2)
        .control(tinker2, ControlKind::Root, 1.5.s());
    s2.advance(100.ms());
    s2.hero(tinker2)
        .try_cast_on(Ab::KEEN_TELEPORT, ally)
        .allow_rejected();
    s2.advance(0.4.s());
    s2.observe(tinker2).pos.assert_eq(ARENA_WEST);
    s2.advance(1.5.s());

    // Enemy Tinker hits Tinker with Warp Flare (-40% cast range): global Keen Conveyance STILL channels & lands in 2.5s!
    s2.hero(enemy_tinker)
        .cast_on(Ab::WARP_GRENADE, tinker2)
        .until_cast();
    s2.advance(0.45.s());
    s2.hero(tinker2)
        .cast_on(Ab::KEEN_TELEPORT, ally)
        .until_cast();
    // At 2.1s: still channeling; at 2.75s (> L20L 2.5s, < base 3.0s!): arrived beside ally at east(1400)!
    s2.advance(2.1.s());
    s2.observe(tinker2)
        .pos
        .assert_outside(arena_east(1400), fx(300));
    s2.advance(0.65.s());
    s2.observe(tinker2).pos.assert_within(
        arena_east(1400),
        Interval::data(
            "L20L 2.5s global Keen Conveyance lands beside ally under Warp Flare",
            fx(0)..=fx(160),
        ),
    );
}

#[test]
fn skills_rearm_refreshes_laser_but_keeps_blink_on_cooldown() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::ItemId as Item;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [tinker, sven]) = TestServer::arena([
        Seat::rad(HeroId::TINKER)
            .level(6)
            .learn(Ab::LASER, 1)
            .learn(Ab::REARM, 1)
            .item(Item::BLINK_DAGGER)
            .passive(),
        Seat::dire(HeroId::SVEN).east(300).passive(),
    ])
    .build();
    s.hero(tinker).cast_on(Ab::LASER, sven).until_cast();
    s.hero(tinker)
        .use_item_on(Item::BLINK_DAGGER, arena_east(-200))
        .until_cast();
    s.hero(tinker).cast(Ab::REARM).until_cast();
    s.advance(3.s());
    s.observe(tinker)
        .ability(Ab::LASER)
        .cooldown
        .assert_eq(0.ms());
    s.observe(tinker)
        .item(Item::BLINK_DAGGER)
        .cooldown
        .assert_gt(0.ms());
}

#[test]
fn skills_rules_rearm_starts_cooldown_during_its_channel_and_stop_prevents_refresh() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [tinker, sven]) = TestServer::arena([
        Seat::rad(HeroId::TINKER)
            .level(6)
            .learn(Ab::LASER, 1)
            .learn(Ab::REARM, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).east(300).passive(),
    ])
    .build();
    s.hero(tinker).cast_on(Ab::LASER, sven).until_cast();
    s.hero(tinker).cast(Ab::REARM).until_cast();
    s.advance(166.ms());
    s.observe(tinker)
        .ability(Ab::REARM)
        .cooldown
        .assert_gt(0.ms());
    s.observe(tinker).stunned.assert_false();
    s.hero(tinker).stop();
    s.advance(3.s());
    s.observe(tinker)
        .ability(Ab::LASER)
        .cooldown
        .assert_gt(0.ms());
}
