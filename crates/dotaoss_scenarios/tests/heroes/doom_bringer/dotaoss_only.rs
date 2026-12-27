//! What a player sees of Doom's ability bar, as `GetAbilityByIndex` and `IsHidden` list it on
//! Dota 7.42a build 7029.

use dotaoss_core::{Laying, effect_stat};
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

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

#[test]
#[ignore = "pv3 RED: Scorched Earth stat row rounds 6.66 HP/s regen to tenths (live GetHealthRegen delta 6.6600; dotaoss 6.70)"]
fn scorched_earth_stat_row_keeps_exact_6_66_hp_regen() {
    // Live Dota 7029 `GetHealthRegen` delta under Scorched Earth is exact `6.6600` HP/s
    // (`9.7800 -> 16.4400`); dotaoss rounds to tenths (`6.70` HP/s = 670 hundredths).
    let row = effect_stat(Ef::SCORCHED_EARTH, &Laying::unbonused(3)).unwrap();
    let total_hp_regen = if row.hp_regen != Fixed::ZERO {
        row.hp_regen
    } else {
        Fixed::from_ratio(row.delta.hp_regen_hundredths, 100)
    };
    assert_eq!(total_hp_regen, Fixed::from_ratio(666, 100));
}

#[test]
#[ignore = "pv3 RED: Devour's told cast range omits Aether Lens +200 bonus (live GetEffectiveCastRange 500 while Infernal Blade stays 200; dotaoss Devour stays 300)"]
fn devour_told_reach_includes_an_aether_lens() {
    // Live Dota 7029 (`GetEffectiveCastRange` with Aether Lens +200): Devour grows 300 -> 500,
    // Doom grows 400 -> 600, while Infernal Blade stays 200.
    let (mut s, [doom, _]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER)
            .level(18)
            .learn(Ab::DEVOUR, 4)
            .learn(Ab::INFERNAL_BLADE, 4)
            .learn(Ab::DOOM, 3),
        Seat::dire(HeroId::AXE).east(900),
    ])
    .passive()
    .build();
    assert_eq!(s.view(doom).ability(Ab::DEVOUR).range(), Some(300));
    assert_eq!(s.view(doom).ability(Ab::INFERNAL_BLADE).range(), Some(200));
    s.hero(doom).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(s.view(doom).ability(Ab::DEVOUR).range(), Some(500));
    assert_eq!(s.view(doom).ability(Ab::INFERNAL_BLADE).range(), Some(200));
}
