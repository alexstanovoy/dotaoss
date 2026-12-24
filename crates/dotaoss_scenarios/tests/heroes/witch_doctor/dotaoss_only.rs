//! What Witch Doctor's client is told, read off live Dota 7.42a (build 7029) with `GetAbilityByIndex` +
//! `IsHidden`.

use dotaoss_proto::{AbilityId as Ab, HeroId};
use dotaoss_testkit::{DurationExt, Seat, TestServer};

/// The script marks the innate `DOTA_ABILITY_BEHAVIOR_INNATE_UI` and does not hide it, like Smoldering
/// Resin, Dragon Blood or Galvanized, which the view tells as shown. Where the HUD then draws it, among
/// the buttons or in the badge of the innate, is the client's business.
#[test]
#[ignore = "pv3 RED: Gris-Gris is told as hidden: live's IsHidden is false for five slots, dotaoss shows the four without it"]
fn gris_gris_is_not_told_as_a_hidden_slot() {
    let (mut s, [hero, _]) = TestServer::arena([
        Seat::rad(HeroId::WITCH_DOCTOR),
        Seat::dire(HeroId::SVEN).east(900),
    ])
    .passive()
    .build();
    s.advance(300.ms());
    let bar: Vec<Ab> = s
        .view(hero)
        .as_view()
        .abilities
        .iter()
        .filter(|a| a.visible)
        .map(|a| a.id)
        .collect();
    assert_eq!(
        bar,
        [
            Ab::PARALYZING_CASK,
            Ab::VOODOO_RESTORATION,
            Ab::MALEDICT,
            Ab::GRIS_GRIS,
            Ab::DEATH_WARD
        ]
    );
}
