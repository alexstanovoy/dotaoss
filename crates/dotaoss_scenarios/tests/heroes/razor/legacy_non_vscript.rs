//! Legacy non-VScript-replayable tests preserved intact for Razor.
//!
//! Only tests using non-oracle APIs belong here:
//! - Map tower (`s.nearest_tower(...)`) Scepter Eye of the Storm building strikes.

use dotaoss_proto::{AbilityId as Ab, HeroId, Team};
use dotaoss_testkit::{DurationExt, Seat};

use dotaoss_scenarios::helpers::{HOME, home_dx, passive_arena, pt};

#[test]
fn razor_eye_of_the_storm_scepter_strikes_buildings() {
    let (mut s, [razor, foe]) = passive_arena([
        Seat::rad(HeroId::RAZOR)
            .at(HOME)
            .level(20)
            .learn(Ab::EYE_OF_THE_STORM, 3)
            .talent("special_bonus_unique_razor_2")
            .scepter(),
        Seat::dire(HeroId::PUDGE).at(home_dx(0)).level(20),
    ]);
    let tower = s.nearest_tower(razor, Team::Dire, HOME);
    let tpos = s.unit_view(tower).pos;
    s.hero(razor).at(tpos + pt(-250, 0)).invulnerable(true);
    s.hero(foe).at(tpos + pt(-250, 200));
    s.advance(100.ms());
    let (t_hp0, h_hp0) = (s.unit_view(tower).hp, s.view(foe).hp);
    let _ = s.hero(razor).cast(Ab::EYE_OF_THE_STORM);
    assert_eq!(s.unit_view(tower).hp, t_hp0);
    s.advance(450.ms());
    assert!(s.unit_view(tower).hp < t_hp0 && s.view(foe).hp < h_hp0);
}
