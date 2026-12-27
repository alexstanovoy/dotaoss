//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Sage's Mask (`item_sobi_mask`).

mod legacy_non_vscript;

use dotaoss_proto::HeroId;
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

#[test]
fn sobi_mask_mana_regen_stacking_and_kaya_amplification() {
    // Sage's Mask (`item_sobi_mask`, cost 175): +0.7 mana regen/s, stacks across copies, and is
    // amplified by Kaya's +20% mana regen amp in 7.42a.
    // Sven L1 (INT 16 -> base 0.80/s):
    //   0 masks over 10s from 50 mana -> 50 + 8.0 = 58
    //   1 mask  (1.50/s) over 10s -> 50 + 15.0 = 65
    //   2 masks (2.20/s) over 10s -> 50 + 22.0 = 72
    //   1 mask + Kaya (+16 INT -> +0.8/s base, +20% mana regen amp):
    //     (0.8 + 0.8 + 0.7) * 1.20 = 2.76/s -> over 10s from 50 -> 50 + 27.6 = 77..78.
    let (mut s, [sven, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).level(1).at(ARENA_WEST),
        Seat::dire(HeroId::LION).level(1).east(700),
    ])
    .passive()
    .build();

    // Control: no Sobi Mask.
    s.set_mana(sven, 50);
    s.advance(10.s());
    s.observe(sven)
        .mana
        .assert_in(Interval::data("0.8/s * 10s from 50 = 58", 57..=59));

    // 1x Sobi Mask.
    s.hero(sven).item("item_sobi_mask");
    s.advance(100.ms());
    s.set_mana(sven, 50);
    s.advance(10.s());
    s.observe(sven)
        .mana
        .assert_in(Interval::data("1.5/s * 10s from 50 = 65", 64..=66));

    // 2x Sobi Mask.
    s.hero(sven).item("item_sobi_mask");
    s.advance(100.ms());
    s.set_mana(sven, 50);
    s.advance(10.s());
    s.observe(sven)
        .mana
        .assert_in(Interval::data("2.2/s * 10s from 50 = 72", 71..=73));

    // Drop 1 mask, add Kaya (+16 INT -> 1.6 base + 0.7 mask = 2.3; * 1.20 = 2.76/s).
    s.hero(sven).drop_item("item_sobi_mask", arena_east(40));
    s.advance(400.ms());
    s.hero(sven).item("item_kaya");
    s.advance(100.ms());
    s.set_mana(sven, 50);
    s.advance(10.s());
    s.observe(sven).mana.assert_in(Interval::data(
        "(1.6 + 0.7) * 1.20 = 2.76/s * 10s from 50 = 77.6",
        76..=79,
    ));
}

#[test]
fn sobi_mask_backpack_drop_break_mute() {
    // Backpack immediately disables +0.7/s mana regen and holds a 6s mute CD on return;
    // Break & Mute do not disable passive mana regen; drop removes it.
    let (mut s, [sven, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(1)
            .at(ARENA_WEST)
            .item("item_sobi_mask"),
        Seat::dire(HeroId::LION).level(1).east(700),
    ])
    .passive()
    .build();

    // Break + Mute: still regens at 1.5/s -> +15 mana over 10s.
    s.hero(sven).break_passives(12.s()).mute(12.s());
    s.set_mana(sven, 50);
    s.advance(10.s());
    s.observe(sven).mana.assert_in(Interval::data(
        "Break+Mute preserves Sobi Mask 1.5/s * 10s from 50 = 65",
        64..=66,
    ));

    // Backpack -> regens at base 0.8/s -> +8 mana over 10s (>5s in backpack).
    s.hero(sven).backpack("item_sobi_mask", 0);
    s.advance(100.ms());
    s.set_mana(sven, 50);
    s.advance(10.s());
    s.observe(sven).mana.assert_in(Interval::data(
        "Backpacked Sobi Mask gives base 0.8/s * 10s from 50 = 58",
        57..=59,
    ));

    // Unbackpack -> muted for 6s (5s * 0.8 = +4 mana), then active after 6s (+15 mana over next 10s).
    s.hero(sven).unbackpack("item_sobi_mask", 0);
    s.set_mana(sven, 50);
    s.advance(5.s());
    s.observe(sven).mana.assert_in(Interval::data(
        "During 6s backpack mute CD: 0.8/s * 5s from 50 = 54",
        53..=55,
    ));
    s.advance(1.5.s());
    s.set_mana(sven, 50);
    s.advance(10.s());
    s.observe(sven).mana.assert_in(Interval::data(
        "After 6s mute CD expires: 1.5/s * 10s from 50 = 65",
        64..=66,
    ));

    // Drop adjacent -> back to 0.8/s.
    s.hero(sven).drop_item("item_sobi_mask", arena_east(40));
    s.advance(400.ms());
    s.observe(sven).item("item_sobi_mask").has.assert_false();
    s.set_mana(sven, 50);
    s.advance(10.s());
    s.observe(sven).mana.assert_in(Interval::data(
        "After drop: base 0.8/s * 10s from 50 = 58",
        57..=59,
    ));
}

#[test]
fn sobi_mask_manta_illusion_inherits_flat_mana_regen() {
    // Live Dota 7.42a (`7029`): Manta illusions DO inherit flat mana regen from Sage's Mask.
    // Sven L1 + Manta (+10 INT -> 26 INT -> 1.3/s base) + 4x Sobi Mask (+2.8/s) = 4.1/s (+41 over 10s).
    let (mut s, [sven, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(1)
            .at(ARENA_WEST)
            .item("item_manta")
            .item("item_sobi_mask")
            .item("item_sobi_mask")
            .item("item_sobi_mask")
            .item("item_sobi_mask"),
        Seat::dire(HeroId::LION).level(1).east(700),
    ])
    .passive()
    .build();

    s.hero(sven).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill = s.illusion(sven, 0);
    s.set_mana(sven, 100);
    s.set_mana(ill, 100);
    s.advance(10.s());
    s.observe(sven)
        .mana
        .assert_in(Interval::data("Hero 4.1/s * 10s from 100 = 141", 140..=142));
    s.observe(ill).mana.assert_in(Interval::data(
        "Illusion inherits +2.8/s flat mana regen: 4.1/s * 10s from 100 = 141",
        140..=142,
    ));
}
