//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Wizard Hat (`item_wizard_hat`).

mod legacy_non_vscript;

use dotaoss_proto::HeroId;
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

#[test]
fn wizard_hat_max_mana_stacking_and_mana_pct_preservation() {
    // Wizard Hat (`item_wizard_hat`, cost 250): +125 max mana, stacks across copies, and
    // preserves current mana percentage on equip/unequip.
    // Sven L1: base max_mana = 75 + 16*12 = 267.
    //   1x Wizard Hat -> 392 (+125)
    //   2x Wizard Hat -> 517 (+250)
    // Equipping 1x at ~50% mana (133/267 = 0.4981) scales mana to ~195/392.
    let (mut s, [sven, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).level(1).at(ARENA_WEST),
        Seat::dire(HeroId::LION).level(1).east(700),
    ])
    .passive()
    .build();

    s.observe(sven).max_mana.assert_eq(267);

    // Equip at ~50% mana -> proportional mana preservation.
    s.set_mana(sven, 133);
    s.hero(sven).item("item_wizard_hat");
    s.advance(100.ms());
    s.observe(sven).max_mana.assert_eq(392);
    s.observe(sven).mana.assert_in(Interval::data(
        "133/267 * 392 = 195.26 (+ 0.1s regen)",
        194..=197,
    ));

    // Equip 2nd Wizard Hat -> 517 max mana.
    s.hero(sven).item("item_wizard_hat");
    s.advance(100.ms());
    s.observe(sven).max_mana.assert_eq(517);

    // Drop 1 Wizard Hat -> 392 max mana.
    s.hero(sven).drop_item("item_wizard_hat", arena_east(40));
    s.advance(500.ms());
    s.observe(sven).max_mana.assert_eq(392);
}

#[test]
fn wizard_hat_backpack_break_mute_and_illusion_inheritance() {
    // Backpack immediately removes +125 max mana with 6s mute CD after >5s in backpack;
    // Break & Mute keep it; Manta illusions inherit flat +125 max mana from Wizard Hat.
    let (mut s, [sven, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(1)
            .at(ARENA_WEST)
            .item("item_wizard_hat"),
        Seat::dire(HeroId::LION).level(1).east(700),
    ])
    .passive()
    .build();

    s.observe(sven).max_mana.assert_eq(392);

    // Break + Mute preserve +125 max mana.
    s.hero(sven).break_passives(2.s()).mute(2.s());
    s.advance(100.ms());
    s.observe(sven).max_mana.assert_eq(392);

    // Backpack -> immediate loss; sit >5s then unbackpack -> 6s mute CD.
    s.hero(sven).backpack("item_wizard_hat", 0);
    s.advance(100.ms());
    s.observe(sven).max_mana.assert_eq(267);
    s.advance(6.s());

    s.hero(sven).unbackpack("item_wizard_hat", 0);
    s.advance(3.s());
    s.observe(sven).max_mana.assert_eq(267);
    s.advance(3.5.s());
    s.observe(sven).max_mana.assert_eq(392);

    // Manta illusion inherits flat +125 max mana:
    // Sven L1 + Manta (+10 INT -> 387) + 2x Wizard Hat (+250) = 637 max mana.
    s.hero(sven).item("item_manta").item("item_wizard_hat");
    s.advance(100.ms());
    s.observe(sven).max_mana.assert_eq(637);
    s.hero(sven).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill = s.illusion(sven, 0);
    s.observe(ill).max_mana.assert_eq(637);
}
