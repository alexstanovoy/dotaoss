//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Swift Blink (`item_swift_blink`)
//! and its paid recipe (`item_recipe_swift_blink`).

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{EffectId, Fixed, HeroId};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

#[test]
fn swift_blink_recipe_combine_passive_agi_and_active_buff_timeline() {
    // Swift Blink (`item_swift_blink`, cost 6800):
    //   Recipe: item_blink* (2250) + item_eagle (2800) + item_recipe_swift_blink (1750) = 6800.
    //   Passive: +25 AGI.
    //   Active (15s CD, 1200 range): teleports + grants `modifier_item_swift_blink_buff` for 6.0s:
    //     +40% MS, +35 AGI, phased movement.
    // Sniper L1 (AGI hero): base AGI 27 (armor 4.5, dmg 13..19 + 27 = 40..46 avg 43), MS 285.
    //   + Swift Blink passive (+25 AGI -> 52 AGI): armor 52/6 = 8.667, avg dmg 68.
    //   + Swift Blink active (+35 AGI -> 87 AGI, +40% MS):
    //       armor 87/6 = 14.5, avg dmg 103, MS = 285 * 1.40 = 399.
    //   After 6.0s buff expires: returns to passive stats (armor 8.667, avg dmg 68, MS 285).
    let (mut s, [sniper, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER).level(1).at(ARENA_WEST),
        Seat::dire(HeroId::LION).level(1).east(1600),
    ])
    .passive()
    .build();

    // Control: standalone paid recipe grants zero stats.
    s.hero(sniper).item("item_recipe_swift_blink");
    s.advance(100.ms());
    s.observe(sniper)
        .item("item_recipe_swift_blink")
        .has
        .assert_true();
    s.observe(sniper).armor.assert_in(Interval::data(
        "Sniper L1 base armor = 27/6 = 4.5",
        Fixed::from_ratio(448, 100)..=Fixed::from_ratio(452, 100),
    ));
    s.observe(sniper).attack_damage.assert_eq(43);

    // Combine with Blink Dagger + Eaglesong -> Swift Blink.
    s.hero(sniper).item("item_blink").item("item_eagle");
    s.advance(200.ms());
    s.observe(sniper).item("item_swift_blink").has.assert_true();
    s.observe(sniper)
        .item("item_recipe_swift_blink")
        .has
        .assert_false();
    s.observe(sniper).armor.assert_in(Interval::data(
        "Sniper + Swift Blink passive (+25 AGI -> 52/6 = 8.667)",
        Fixed::from_ratio(865, 100)..=Fixed::from_ratio(869, 100),
    ));
    s.observe(sniper).attack_damage.assert_eq(68);
    s.observe(sniper).move_speed.assert_eq(fx(285));

    // Advance past fresh-server t=3s Blink initialization window before activating newly-combined Swift Blink.
    s.advance(3.5.s());
    // Activate Swift Blink (800u east) -> check buff at 0.5s, 3.0s, and after 6.0s expiry (6.5s).
    s.hero(sniper)
        .use_item_on("item_swift_blink", arena_east(800))
        .until_cast();
    s.observe(sniper).pos.assert_within(
        arena_east(800),
        Interval::data("Swift Blink 800u landing", fx(0)..=fx(5)),
    );
    s.advance(500.ms());
    s.observe(sniper)
        .has_effect(EffectId::SWIFT_BLINK)
        .assert_true();
    s.observe(sniper).phased.assert_true();
    s.observe(sniper).move_speed.assert_eq(fx(399));
    s.observe(sniper).armor.assert_in(Interval::data(
        "Swift Blink active (+60 AGI total -> 87/6 = 14.5)",
        Fixed::from_ratio(1448, 100)..=Fixed::from_ratio(1452, 100),
    ));
    s.observe(sniper).attack_damage.assert_eq(103);

    // Mid-duration check at 3.0s.
    s.advance(2.5.s());
    s.observe(sniper)
        .has_effect(EffectId::SWIFT_BLINK)
        .assert_true();
    s.observe(sniper).move_speed.assert_eq(fx(399));

    // Past 6.0s expiry (6.5s total) -> buff gone, passive stats remain.
    s.advance(3.5.s());
    s.observe(sniper)
        .has_effect(EffectId::SWIFT_BLINK)
        .assert_false();
    s.observe(sniper).phased.assert_false();
    s.observe(sniper).move_speed.assert_eq(fx(285));
    s.observe(sniper).attack_damage.assert_eq(68);
}

#[test]
fn swift_blink_dispel_combine_inherits_cd_and_illusion_inheritance() {
    // 1. `modifier_item_swift_blink_buff` is basic-dispellable.
    // 2. Combining Blink Dagger on cooldown into Swift Blink inherits the remaining cooldown.
    // 3. Manta illusions inherit Swift Blink's passive +25 AGI.
    let (mut s, [sniper, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER)
            .level(1)
            .at(ARENA_WEST)
            .item("item_blink"),
        Seat::dire(HeroId::LION).level(1).east(1400),
    ])
    .passive()
    .build();

    // Put Blink Dagger on 15s CD, then immediately upgrade to Swift Blink -> CD carries over!
    s.hero(sniper)
        .use_item_on("item_blink", arena_east(300))
        .until_cast();
    s.hero(sniper)
        .item("item_eagle")
        .item("item_recipe_swift_blink");
    s.advance(200.ms());
    s.observe(sniper).item("item_swift_blink").has.assert_true();
    s.observe(sniper)
        .item("item_swift_blink")
        .cooldown
        .assert_in(Interval::data(
            "Swift Blink inherits Blink Dagger cooldown on upgrade",
            14.0.s()..=15.0.s(),
        ));

    // Refresh and advance past live Dota's t < 3.0s fresh-server blink guard before casting Swift Blink.
    s.hero(sniper).refresh();
    s.advance(3.5.s());
    s.hero(sniper)
        .use_item_on("item_swift_blink", arena_east(600))
        .until_cast();
    s.observe(sniper)
        .has_effect(EffectId::SWIFT_BLINK)
        .assert_true();
    s.dispel(sniper, false, true);
    s.advance(100.ms());
    s.observe(sniper)
        .has_effect(EffectId::SWIFT_BLINK)
        .assert_false();
    s.observe(sniper).move_speed.assert_eq(fx(285));

    // Manta illusion inherits passive +25 AGI from Swift Blink:
    // Sniper L1 (27 AGI) + Manta (+26 AGI) + Swift Blink (+25 AGI) = 78 AGI -> armor 78/6 = 13.0 exact!
    s.hero(sniper).item("item_manta");
    s.advance(100.ms());
    s.observe(sniper).armor.assert_eq(fx(13));
    s.hero(sniper).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill = s.illusion(sniper, 0);
    s.observe(ill).armor.assert_eq(fx(13));
}

#[test]
fn swift_blink_recipe_non_activatable() {
    let (mut s, [sniper, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER)
            .level(1)
            .at(ARENA_WEST)
            .item("item_recipe_swift_blink"),
        Seat::dire(HeroId::LION).level(1).east(700),
    ])
    .passive()
    .build();

    s.observe(sniper)
        .item("item_recipe_swift_blink")
        .has
        .assert_true();
    s.hero(sniper)
        .try_use_item("item_recipe_swift_blink")
        .expect_any_rejected();
}

#[test]
fn swift_blink_ordered_mid_tp_scroll_waits_for_the_teleport_to_land() {
    // Live Dota 7.42a (`7029`): an item order given while a TP Scroll channels is queued until the
    // teleport lands (`POINT`): the item stays unused mid-channel and the caster teleports, then
    // the order runs.
    // Control: the same order outside a channel uses the item at once in both engines.
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_swift_blink")
            .item("item_tpscroll"),
        Seat::dire(HeroId::LION).level(1).east(1200),
    ])
    .passive()
    .build();
    // Settle first: a fresh live server can hold Blink-class items on cooldown for ~1.5s.
    s.advance(3.5.s());

    s.hero(lion)
        .use_item_on("item_swift_blink", arena_east(-300))
        .until_cast();
    s.observe(lion)
        .item("item_swift_blink")
        .cooldown
        .assert_in(Interval::data(
            "Swift Blink 15s cooldown starts at once outside a channel",
            14.9.s()..=15.s(),
        ));
    s.hero(lion).stop();
    s.advance(100.ms());
    s.hero(lion).at(ARENA_WEST).refresh();
    s.advance(100.ms());
    s.hero(lion)
        .use_item_on("item_tpscroll", arena_east(1200))
        .until_cast();
    s.advance(200.ms());
    s.hero(lion)
        .use_item_on("item_swift_blink", arena_east(-300));
    s.advance(800.ms());
    s.observe(lion)
        .item("item_swift_blink")
        .cooldown
        .assert_eq(Duration::ZERO);
    s.advance(2.3.s());
    s.observe(lion)
        .item("item_swift_blink")
        .cooldown
        .assert_in(Interval::data(
            "Swift Blink 15s cooldown started after the 3s TP channel landed, 0.05..0.3s before the read",
            14.7.s()..=14.95.s(),
        ));
}

#[test]
fn swift_blink_barrier_absorbed_damage_does_not_trigger_3s_lockout() {
    // Live Dota 7.42a build 7029: enemy hero spell damage fully absorbed by a Pipe of Insight
    // magic barrier deals 0 HP damage and does NOT put Swift Blink on its 3s damage lockout.
    let (mut s, [axe, lina]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(1)
            .at(ARENA_WEST)
            .item("item_swift_blink")
            .item("item_pipe"),
        Seat::dire(HeroId::LINA)
            .level(1)
            .east(300)
            .learn(dotaoss_proto::AbilityId::DRAGON_SLAVE, 1),
    ])
    .passive()
    .build();
    // Settle past fresh-server Blink startup cooldown.
    s.advance(3.5.s());
    s.hero(axe).use_item("item_pipe").until_cast();
    s.advance(100.ms());

    s.hero(lina)
        .cast_on(dotaoss_proto::AbilityId::DRAGON_SLAVE, ARENA_WEST)
        .until_cast();
    s.advance(400.ms());
    // Axe L1 (700) + Pipe (+3 STR -> +60 HP) = 760 HP untouched, Swift Blink stays at 0s CD.
    s.observe(axe).hp.assert_eq(760);
    s.observe(axe)
        .item("item_swift_blink")
        .cooldown
        .assert_eq(Duration::ZERO);

    // Control: dispel Pipe barrier -> next Dragon Slave deals HP damage and locks Swift Blink for 3s.
    s.dispel(axe, false, true);
    s.hero(lina).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(lina)
        .cast_on(dotaoss_proto::AbilityId::DRAGON_SLAVE, ARENA_WEST)
        .until_cast();
    s.advance(400.ms());
    s.observe(axe)
        .item("item_swift_blink")
        .cooldown
        .assert_in(Interval::data(
            "unbarriered Dragon Slave triggers 3s Blink lockout",
            2.0.s()..=3.1.s(),
        ));
}
