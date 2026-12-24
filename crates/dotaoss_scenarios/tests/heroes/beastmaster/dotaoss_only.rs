//! What a client is told of Beastmaster (Dota 7.42a, build 7029): the numbers of his talents,
//! the reach of his spells and the rows of the auras of his beasts.
//!
//! Read through `.view()` and `dotaoss_core`, which the VScript export has no word for.

use dotaoss_core::ability_data;
use dotaoss_proto::{AbilityId as Ab, HeroId};
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer};

fn beastmaster(skills: &[(Ab, u8)]) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(HeroId::BEASTMASTER).level(20).skills(skills),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .passive()
    .with_spectator()
    .build()
}

/// The first value of a talent's data row.
fn talent_value(talent: &str, value: &str) -> Option<String> {
    let row = ability_data(talent)?;
    Some(format!("{:?}", row.find(value)?.first()))
}

#[test]
#[ignore = "pv3 RED: two of Beastmaster's talents have no data row, so their labels print no number (stock: 15 and 300; dotaoss: no row)"]
fn beastmaster_talents_have_the_numbers_their_labels_print() {
    // Stock `npc_dota_hero_beastmaster.txt`: `special_bonus_unique_beastmaster_5` has
    // `bonus_ms` 15 and `special_bonus_unique_beastmaster_6` has `bonus_hp` 300, which
    // "+{s:bonus_ms} Movement Speed ..." and "+{s:bonus_hp} Health ..." print.
    // Control: the talent beside them has its row.
    assert!(ability_data("special_bonus_armor_4").is_some());
    assert_eq!(
        [
            talent_value("special_bonus_unique_beastmaster_5", "bonus_ms").is_some(),
            talent_value("special_bonus_unique_beastmaster_6", "bonus_hp").is_some(),
        ],
        [true, true]
    );
}

#[test]
#[ignore = "pv3 RED: the told reach of Primal Roar leaves out what its talent adds (live: 800; dotaoss: 600)"]
fn primal_roar_told_reach_includes_its_talent() {
    // Live, `GetEffectiveCastRange` of `beastmaster_primal_roar` at rank 3: 600, and 800 with
    // `special_bonus_unique_beastmaster_4`. dotaoss tells 600 for both.
    let (mut s, [beastmaster, _]) = beastmaster(&[(Ab::PRIMAL_ROAR, 3)]);
    assert_eq!(
        s.view(beastmaster).ability(Ab::PRIMAL_ROAR).range,
        Some(600)
    );
    s.hero(beastmaster)
        .talent("special_bonus_unique_beastmaster_4");
    s.advance(100.ms());
    assert_eq!(
        s.view(beastmaster).ability(Ab::PRIMAL_ROAR).range,
        Some(800)
    );
}
