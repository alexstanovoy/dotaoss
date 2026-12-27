//! Legacy non-VScript coverage preserved from the previous suite: Gunslinger and Pierce the Veil
//! against buildings. These scenarios use fog of war, Ability Draft, buildings or gold, which the
//! live VScript oracle (`dota_all_vision 1`, fixed hero kits) cannot replay, so they run in dotaoss
//! only.

use dotaoss_proto::{
    AbilityId as Ab, EffectId as Ef, HeroId, ModifierSpec, Order, Team, UnitKind, Vec2,
};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::rad;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer};

#[test]
fn muerta_gunslinger_toggle_and_secondary_shots_target_nearby_tower() {
    let (mut s, [muerta, axe]) = TestServer::arena([
        rad(HeroId::MUERTA, 7, &[(Ab::GUNSLINGER, 4)]),
        Seat::dire(HeroId::AXE),
    ])
    .immortal_structures(false)
    .build();
    assert!(s.view(muerta).ability_on(Ab::GUNSLINGER));
    s.hero(muerta).cast(Ab::GUNSLINGER).until_cast();
    assert!(!s.view(muerta).ability_on(Ab::GUNSLINGER));
    s.hero(muerta).cast(Ab::GUNSLINGER).until_cast();
    assert!(s.view(muerta).ability_on(Ab::GUNSLINGER));

    let tower = s.tower(axe, Team::Dire, 1, 1);
    let tpos = s.unit_view(tower).pos;
    s.hero(muerta)
        .at(tpos + Vec2::from_ints(-300, -260))
        .stop()
        .invulnerable(true);
    s.hero(axe)
        .at(tpos + Vec2::from_ints(-185, -145))
        .stop()
        .apply_modifier(
            axe,
            ModifierSpec {
                max_hp: 40_000,
                ..ModifierSpec::NOMINAL
            },
            30.s(),
        )
        .refresh_hero(false, true);
    s.advance(100.ms());
    let tower_id_rad = s
        .view_of(muerta)
        .units()
        .find(|u| u.kind == UnitKind::Tower && u.team == Team::Dire && u.pos == tpos)
        .expect("Dire tower visible to Muerta")
        .id;
    let muerta_id = s.view(muerta).id;
    s.hero(muerta).attack(axe);
    s.wait_until(15.s(), "Gunslinger shoots Dire tower", |s| {
        s.view_of(muerta)
            .projectiles
            .iter()
            .any(|p| p.source == Some(muerta_id) && p.target == Some(tower_id_rad))
    });
}

#[test]
fn muerta_pierce_the_veil_prevents_attacks_on_buildings() {
    let (mut s, [muerta, _]) = TestServer::arena([
        Seat::rad(HeroId::MUERTA).level(18).max_abilities(),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .build();
    s.all_vision(true);
    s.hero(muerta).invulnerable(true);
    let tower = s.nearest_tower(muerta, Team::Dire, ARENA_WEST);
    let tpos = s.unit_view(tower).pos;
    s.hero(muerta)
        .at(tpos - Vec2::from_ints(260, 0))
        .stop()
        .cast(Ab::PIERCE_THE_VEIL)
        .until_effect(muerta, Ef::PIERCE_THE_VEIL);
    s.measure(muerta, |s| {
        s.hero(muerta)
            .try_order(Order::Attack {
                target: dotaoss_proto::AttackTarget::Unit(tower.id()),
            })
            .allow_rejected();
        s.advance(1.2.s());
    })
    .attack_launched()
    .by(muerta)
    .on(tower)
    .assert_none();
}
