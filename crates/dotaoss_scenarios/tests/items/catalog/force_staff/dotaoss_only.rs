//! What the client is told of Force Staff's push modifier (Dota 7.42a, build 7029).

use dotaoss_proto::HeroId;
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
#[ignore = "pv3 RED: Force Staff applies modifier_item_forcestaff_active during push on live 7029 (Some((None, None))); dotaoss has no such modifier row (None)"]
fn force_staff_active_row_is_told_during_the_push() {
    // Live Dota 7029 (`FindAllModifiers`): a Force-Staffed hero wears
    // `modifier_item_forcestaff_active` with `GetDuration() == -1.0` (no timer) and `GetStackCount() == 0`
    // while pushed.
    let (mut s, [lion, _]) = TestServer::arena([
        Seat::rad(HeroId::LION).item("item_force_staff"),
        Seat::dire(HeroId::SVEN).east(1000),
    ])
    .passive()
    .build();
    s.hero(lion)
        .use_item_on("item_force_staff", lion)
        .until_cast();
    s.advance(100.ms());
    let row = dotaoss_core::EFFECTS
        .iter()
        .find(|def| !def.retired && def.key == "modifier_item_forcestaff_active")
        .and_then(|def| s.view(lion).effect(def.id))
        .map(|row| (row.stacks, row.time.map(|t| t.left)));
    assert_eq!(row, Some((None, None)));
}
