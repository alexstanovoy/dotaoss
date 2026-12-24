//! What a player sees of Doom's ability bar, as `GetAbilityByIndex` and `IsHidden` list it on
//! Dota 7.42a build 7029.

use dotaoss_proto::{AbilityId as Ab, HeroId};
use dotaoss_testkit::{Seat, TestServer};

#[test]
#[ignore = "pv3 RED: Doom's bar lacks the two slots Devour fills until it has filled them, where Dota shows them empty from the start (live act 6 slots; dotaoss 4 slots)"]
fn doom_shows_two_empty_slots_before_he_devours() {
    // Dota 7029: devour, scorched earth, infernal blade, `doom_bringer_empty1`,
    // `doom_bringer_empty2`, doom, none of them hidden.
    let (s, [doom, _]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER),
        Seat::dire(HeroId::AXE).east(900),
    ])
    .passive()
    .build();
    assert_eq!(
        s.view(doom).ability_bar(),
        [
            Ab::DEVOUR,
            Ab::SCORCHED_EARTH,
            Ab::INFERNAL_BLADE,
            Ab::EMPTY,
            Ab::EMPTY,
            Ab::DOOM,
        ]
    );
}
