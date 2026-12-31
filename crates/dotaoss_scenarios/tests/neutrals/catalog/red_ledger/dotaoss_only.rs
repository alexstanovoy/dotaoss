//! What the client is told about Red Ledger (`item_red_ledger`). Every expected value below was
//! read off live Dota 7029 (`FindAllModifiers`).

use dotaoss_scenarios::helpers::prelude::*;

#[test]
fn red_ledger_shows_bounty_rows_on_its_bearer_on_equip() {
    let (mut s, [bearer, _foe1, _foe2]) = arena_passive([
        Seat::rad(Hero::LINA).neutral(1, "item_red_ledger", None),
        Seat::dire(Hero::PUDGE).east(300),
        Seat::dire(Hero::SVEN).east(450),
    ]);
    s.advance(200.ms());
    // Control: bearer holds Red Ledger in its neutral slot.
    assert!(s.view(bearer).has_item("item_red_ledger"));
    // Live Dota 7029 immediately puts `modifier_item_red_ledger_bounty` rows on the bearer on equip.
    assert!(
        s.view(bearer)
            .effects
            .iter()
            .any(|row| row.id.key() == Some("modifier_item_red_ledger_bounty")),
        "expected modifier_item_red_ledger_bounty on Red Ledger bearer on equip: {:?}",
        s.view(bearer)
            .effects
            .iter()
            .map(|r| r.id.key())
            .collect::<Vec<_>>()
    );
}

#[test]
fn red_ledger_marks_three_enemies_in_three_and_four_enemy_matches() {
    // Live Dota marks top min(3, enemies) of a qualifying ranked category (>= min_hit_list_size):
    // 3 enemies -> 3 marked, 4 enemies -> 3 marked (not 2).
    let (mut s3, [b3, _, _, _]) = arena_passive([
        Seat::rad(Hero::LINA).neutral(1, "item_red_ledger", None),
        Seat::dire(Hero::PUDGE).east(300),
        Seat::dire(Hero::SVEN).east(450),
        Seat::dire(Hero::AXE).east(600),
    ]);
    s3.advance(200.ms());
    let rows3 = s3
        .view(b3)
        .effects
        .iter()
        .filter(|row| row.id.key() == Some("modifier_item_red_ledger_bounty"))
        .count();
    assert_eq!(rows3, 3, "expected 3 bounty rows against 3 enemies");

    let (mut s4, [b4, _, _, _, _]) = arena_passive([
        Seat::rad(Hero::LINA).neutral(1, "item_red_ledger", None),
        Seat::dire(Hero::PUDGE).east(300),
        Seat::dire(Hero::SVEN).east(450),
        Seat::dire(Hero::AXE).east(600),
        Seat::dire(Hero::LION).east(750),
    ]);
    s4.advance(200.ms());
    let rows4 = s4
        .view(b4)
        .effects
        .iter()
        .filter(|row| row.id.key() == Some("modifier_item_red_ledger_bounty"))
        .count();
    assert_eq!(rows4, 3, "expected 3 bounty rows against 4 enemies");
}
