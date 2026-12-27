//! Genuinely non-VScript-exportable legacy Sven tests (fog-of-war flying vision via `.with_fog()`
//! and spectator `can_see` — `dotaoss_testkit` VScript exporter does not model fog-of-war checks).

use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::arena_offset;

#[test]
fn storm_bolt_tracking_aoe_damage_stun_and_flying_vision() {
    let (mut s, [hero, foe, bystander]) = TestServer::arena([
        Seat::rad(Hero::SVEN).level(7).learn(Ab::STORM_BOLT, 4),
        pudge_at(450),
        pudge_at(600),
    ])
    .with_fog()
    .with_spectator()
    .facing_each_other()
    .passive()
    .build();
    let mark = s.checkpoint();

    // Launch Storm Bolt, then teleport Sven far away so only the bolt's 225 flying vision reveals foe.
    s.hero(hero)
        .cast_on(Ab::STORM_BOLT, foe)
        .until_launched()
        .at(arena_offset(-3000, -3000));
    let revealed = s.observe_until(
        "Storm Bolt grants 225 flying vision before stun",
        |s| s.can_see(hero, foe),
        |s| s.view(foe).is_stunned(),
    );
    assert!(revealed, "Storm Hammer projectile grants 225 flying vision");
    s.expect_damaged_by(hero, mark, foe, Ab::STORM_BOLT);
    s.expect_damaged_by(hero, mark, bystander, Ab::STORM_BOLT);
    s.expect_status(foe, Sf::STUNNED);
    s.expect_status(bystander, Sf::STUNNED);
}
