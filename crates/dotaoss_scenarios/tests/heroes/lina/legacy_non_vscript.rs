//! Legacy non-VScript Lina tests (`reset_hero()` teardown is unsupported by the VScript oracle).

use dotaoss_proto::{AbilityId as Ab, HeroId};
use dotaoss_scenarios::helpers::{arena_facing, dire, rad};
use dotaoss_testkit::DurationExt;

#[test]
fn lina_reset_hero_cancels_pending_light_strike_array() {
    let (mut s, [lina, foe]) = arena_facing([
        rad(HeroId::LINA, 18, &[(Ab::LIGHT_STRIKE_ARRAY, 4)]).passive(),
        dire(HeroId::PUDGE, 400, 10, &[]).passive(),
    ]);
    let foe_pos = s.view(foe).pos;
    s.hero(lina)
        .cast_on(Ab::LIGHT_STRIKE_ARRAY, foe_pos)
        .until_cast()
        .reset_hero();
    s.measure(lina, |s| s.advance(1.s()))
        .damaged(foe)
        .assert_none();
}
