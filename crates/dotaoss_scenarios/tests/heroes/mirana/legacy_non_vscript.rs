//! Genuinely non-VScript-replayable legacy scenarios for Mirana (fog-of-war, buildings/towers, ResetHero).

use dotaoss_proto::{
    AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, StatusFlags as Sf, TalentSlot, Team,
    Vec2,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer};

use dotaoss_scenarios::helpers::{ab_amounts, passive_vs_pudge, rad};

#[test]
fn mirana_celestial_quiver_autocast_leaves_tower_attacks_unempowered() {
    let (mut s, [mirana, _]) = TestServer::arena([
        Seat::rad(HeroId::MIRANA).item(ItemId::DESOLATOR).held(),
        Seat::dire(HeroId::PUDGE).east(1500).passive(),
    ])
    .build();
    let tower = s.nearest_tower(mirana, Team::Dire, ARENA_WEST);
    let t_pos = s.unit_view(tower).pos;
    s.hero(mirana)
        .at(t_pos - Vec2::from_ints(350, 0))
        .hold()
        .toggle_auto(Ab::CELESTIAL_QUIVER);

    let (base_armor, charges_before) = (
        s.unit_view(tower).armor,
        s.view(mirana).ability_charges(Ab::CELESTIAL_QUIVER),
    );
    s.hero(mirana).attack(tower).until_hit();
    assert_eq!(
        s.view(mirana).ability_charges(Ab::CELESTIAL_QUIVER),
        charges_before
    );
    assert_eq!(base_armor - s.unit_view(tower).armor, Fixed::from_int(6));
}

#[test]
fn mirana_scepter_arrow_only_storms_visible_enemies_along_the_primary_path() {
    let (mut s, [mirana, foe, hidden]) = TestServer::arena([
        rad(
            HeroId::MIRANA,
            25,
            &[(Ab::STARFALL, 4), (Ab::SACRED_ARROW, 4)],
        )
        .scepter()
        .talent(TalentSlot::of::<7>()),
        Seat::dire(HeroId::PUDGE).east(400),
        Seat::dire(HeroId::PUDGE)
            .offset(200, 350)
            .item(ItemId::SHADOW_BLADE),
    ])
    .with_fog()
    .passive()
    .build();

    s.hero(hidden)
        .use_item(ItemId::SHADOW_BLADE)
        .until_completed();
    s.wait_status(hidden, Sf::INVISIBLE);
    assert!(s.entity_of(mirana, foe).is_some() && s.entity_of(mirana, hidden).is_none());

    let (mark, foe_pos) = (s.checkpoint(), s.view(foe).pos);
    s.hero(mirana)
        .cast_on(Ab::SACRED_ARROW, foe_pos)
        .until_hit();
    s.advance(0.3.s());
    assert!(!ab_amounts(&s, foe, mark, foe, Ab::STARFALL).is_empty());
    assert!(ab_amounts(&s, hidden, mark, hidden, Ab::STARFALL).is_empty());
}

#[test]
fn mirana_sacred_arrow_impact_leaves_vision_for_3110_ms() {
    let origin = Vec2::from_ints(8500, 8500);
    let (mut s, [mirana, foe]) = TestServer::arena([
        rad(HeroId::MIRANA, 4, &[(Ab::SACRED_ARROW, 1)]).at(origin),
        Seat::dire(HeroId::PUDGE).at(origin + Vec2::from_ints(2000, 0)),
    ])
    .with_fog()
    .day()
    .passive()
    .build();
    assert!(s.entity_of(mirana, foe).is_none());

    let impact = s.view(foe).pos;
    s.hero(mirana)
        .cast_on(Ab::SACRED_ARROW, impact)
        .until_cast();
    s.wait_status(foe, Sf::STUNNED);
    let impact_at = s.game_time();
    assert!(s.entity_of(mirana, foe).is_some());
    s.advance(2.9.s());
    assert!(s.entity_of(mirana, foe).is_some());
    s.wait_until(0.6.s(), "Impact vision expires at 3.11s", |s| {
        s.entity_of(mirana, foe).is_none()
    });
    assert_eq!(
        dotaoss_scenarios::frames(s.game_time() - impact_at),
        3110 * 30 / 1000
    );
}

#[test]
fn mirana_moonlight_shadow_reset_hero_clears_state() {
    let (mut s, [mirana, _]) =
        passive_vs_pudge(HeroId::MIRANA, 25, &[(Ab::MOONLIGHT_SHADOW, 3)], 500);
    s.hero(mirana).cast(Ab::MOONLIGHT_SHADOW).until_cast();
    s.wait_status(mirana, Sf::INVISIBLE);
    s.hero(mirana).reset_hero();
    s.expect_no_effect(mirana, Ef::MOONLIGHT_SHADOW);
    s.expect_no_status(mirana, Sf::INVISIBLE);
}
