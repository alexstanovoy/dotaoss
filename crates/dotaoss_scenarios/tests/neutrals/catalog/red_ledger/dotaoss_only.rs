//! What the client is told about Red Ledger (`item_red_ledger`). Every expected value below was
//! read off live Dota 7029 (`FindAllModifiers`).

use dotaoss_scenarios::helpers::prelude::*;

#[test]
#[ignore = "pv3 RED: Red Ledger lays no modifier_item_red_ledger_bounty rows on its bearer on \
            equip: live shows bounty rows immediately before active cast, Rust []"]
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
