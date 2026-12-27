//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Helm of Iron Will
//! (`item_helm_of_iron_will`).

mod legacy_non_vscript;

use dotaoss_proto::{Fixed, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

#[test]
fn helm_of_iron_will_armor_and_hp_regen_stacking() {
    // Helm of Iron Will (`item_helm_of_iron_will`, cost 975): +4 armor, +4 HP regen/s, stacks.
    // Sven L1: base armor 3.0, base HP regen 0.75 + 24*0.1 = 3.15/s.
    //   0 Helms: armor 3.0, 10s regen from 300 -> 300 + 31.5 = 331..332
    //   1 Helm:  armor 7.0, 10s regen (7.15/s) from 300 -> 300 + 71.5 = 371..372
    //   2 Helms: armor 11.0, 10s regen (11.15/s) from 300 -> 300 + 111.5 = 411..412
    let (mut s, [sven, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).level(1).at(ARENA_WEST),
        Seat::dire(HeroId::LION).level(1).east(700),
    ])
    .passive()
    .build();

    s.observe(sven).armor.assert_eq(fx(3));
    s.set_hp(sven, 300);
    s.advance(10.s());
    s.observe(sven)
        .hp
        .assert_in(Interval::data("3.15/s * 10s from 300 = 331.5", 330..=333));

    s.hero(sven).item("item_helm_of_iron_will");
    s.advance(100.ms());
    s.observe(sven).armor.assert_eq(fx(7));
    s.set_hp(sven, 300);
    s.advance(10.s());
    s.observe(sven)
        .hp
        .assert_in(Interval::data("7.15/s * 10s from 300 = 371.5", 370..=373));

    s.hero(sven).item("item_helm_of_iron_will");
    s.advance(100.ms());
    s.observe(sven).armor.assert_eq(fx(11));
    s.set_hp(sven, 300);
    s.advance(10.s());
    s.observe(sven)
        .hp
        .assert_in(Interval::data("11.15/s * 10s from 300 = 411.5", 410..=413));
}

#[test]
fn helm_of_iron_will_restoration_amp_and_skadi_reduction() {
    // Helm of Iron Will's +4 HP regen is amplified by Sange (+16% HP regen amp in 7.42a) and cut
    // by Eye of Skadi (-50% restoration reduction).
    // Sven L1 (3.15/s) + Helm (+4.0/s) + Sange (+16 STR -> +1.6/s, +16% HP regen amp):
    //   unreduced = (3.15 + 4.0 + 1.6) * 1.16 = 8.75 * 1.16 = 10.15/s -> +101.5 over 10s -> 401..402.
    // Under Skadi debuff (3.0s duration, -50% restoration): over 2.5s while Skadi active:
    //   8.75 * 1.16 * 0.50 = 5.075/s -> +12.7 over 2.5s -> 312..314.
    let (mut s, [sven, skadi_foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(1)
            .at(ARENA_WEST)
            .passive()
            .item("item_helm_of_iron_will")
            .item("item_sange"),
        Seat::dire(HeroId::SNIPER)
            .level(1)
            .east(300)
            .no_auto_attack()
            .item("item_skadi"),
    ])
    .build();

    // 1. Sange amp without Skadi: 10.15/s * 10s from 300 -> 401..402.
    s.set_hp(sven, 300);
    s.advance(10.s());
    s.observe(sven).hp.assert_in(Interval::data(
        "(3.15 + 4 + 1.6) * 1.16 = 10.15/s * 10s from 300 = 401.5",
        400..=403,
    ));

    // 2. Sniper with Skadi lands 1 attack -> applies Cold Attack (-50% restoration for 3.0s).
    s.hero(skadi_foe).attack(sven).until_hit_on(sven);
    s.hero(skadi_foe).hold();
    s.set_hp(sven, 300);
    s.advance(2.5.s());
    s.observe(sven).hp.assert_in(Interval::data(
        "Helm+Sange under Skadi (-50%): 8.75 * 1.16 * 0.50 * 2.5s = 12.7 -> 312..314",
        311..=315,
    ));
}

#[test]
fn helm_of_iron_will_backpack_drop_break_mute_and_illusion() {
    // Backpack immediately removes +4 armor and +4 HP regen with 6s mute CD after >5s in backpack;
    // drop removes both; Break & Mute preserve both; Manta illusions exclude raw +4 bonus armor
    // while inheriting +4 flat HP regen (verified live Dota 7029).
    let (mut s, [sven, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(1)
            .at(ARENA_WEST)
            .item("item_helm_of_iron_will"),
        Seat::dire(HeroId::LION).level(1).east(700),
    ])
    .passive()
    .build();

    s.observe(sven).armor.assert_eq(fx(7));

    // Break + Mute preserve +4 armor & +4 HP regen.
    s.hero(sven).break_passives(12.s()).mute(12.s());
    s.observe(sven).armor.assert_eq(fx(7));
    s.set_hp(sven, 300);
    s.advance(10.s());
    s.observe(sven).hp.assert_in(Interval::data(
        "Break+Mute preserves Helm 7.15/s * 10s from 300 = 371.5",
        370..=373,
    ));

    // Backpack -> immediate loss; sit >5s then unbackpack -> 6s mute CD.
    s.hero(sven).backpack("item_helm_of_iron_will", 0);
    s.advance(100.ms());
    s.observe(sven).armor.assert_eq(fx(3));
    s.advance(6.s());

    s.hero(sven).unbackpack("item_helm_of_iron_will", 0);
    s.advance(3.s());
    s.observe(sven).armor.assert_eq(fx(3));
    s.advance(3.5.s());
    s.observe(sven).armor.assert_eq(fx(7));

    // Drop adjacent -> loses stats.
    s.hero(sven)
        .drop_item("item_helm_of_iron_will", arena_east(40));
    s.advance(500.ms());
    s.observe(sven)
        .item("item_helm_of_iron_will")
        .has
        .assert_false();
    s.observe(sven).armor.assert_eq(fx(3));

    // Manta illusion: Sven L1 + Manta (+10 STR, +26 AGI -> 7.333 armor, 4.15/s HP regen) + 2x Helm (+8 armor, +8 HP regen).
    // Live Dota 7029: illusion excludes raw +8 armor (7.333), inherits +8 flat HP regen (12.15/s -> +121.5 over 10s).
    s.hero(sven)
        .item("item_manta")
        .item("item_helm_of_iron_will")
        .item("item_helm_of_iron_will");
    s.advance(100.ms());
    s.observe(sven).armor.assert_in(Interval::data(
        "Hero Sven + Manta + 2x Helm armor = 7.333 + 8 = 15.333",
        Fixed::from_ratio(1531, 100)..=Fixed::from_ratio(1536, 100),
    ));
    s.hero(sven).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill = s.illusion(sven, 0);
    s.observe(ill).armor.assert_in(Interval::data(
        "Manta illusion excludes raw +8 Helm armor (44/6 = 7.333)",
        Fixed::from_ratio(731, 100)..=Fixed::from_ratio(736, 100),
    ));
    s.set_hp(ill, 300);
    s.advance(10.s());
    s.observe(ill).hp.assert_in(Interval::data(
        "Manta illusion inherits +8 flat HP regen: 12.15/s * 10s from 300 = 421.5",
        420..=423,
    ));
}
