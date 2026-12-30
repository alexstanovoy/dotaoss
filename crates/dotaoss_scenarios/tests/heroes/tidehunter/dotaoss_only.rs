//! What a client is told of Tidehunter (Dota 7.42a, build 7029).
//!
//! Read through `.view()`, which the VScript export has no word for. The expected values are
//! those a dedicated build 7029 server holds at the same moment of the same scenario: `GetAbsOrigin`,
//! `IsCurrentlyHorizontalMotionControlled` and `IsCurrentlyVerticalMotionControlled`.

use dotaoss_core::{Laying, StatDelta, effect_stat};
use dotaoss_proto::{AbilityId as Ab, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer, effect};

/// How high a client is told that a hero is carried, if it is told that it is carried at all.
fn told_height(s: &TestServer, hero: SeatHandle) -> Option<i32> {
    s.view(hero).forced.map(|flight| flight.height.to_int())
}

#[test]
fn ravage_tells_how_high_it_throws_its_victims() {
    // Live, every victim is carried up for half a second, to 350 units at the top.
    let (mut s, [tide, sven]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER).level(7).learn(Ab::RAVAGE, 1),
        Seat::dire(HeroId::SVEN).east(300).item(ItemId::HEART),
    ])
    .passive()
    .with_spectator()
    .build();
    s.hero(tide).cast(Ab::RAVAGE).until_cast();
    s.wait_until(1.s(), "the wave to arrive", |s| s.view(sven).is_stunned());
    let tick = std::time::Duration::from_nanos(33_333_334);
    let mut peak = 0;
    for _ in 0..16 {
        s.advance(tick);
        if let Some(h) = told_height(&s, sven) {
            peak = peak.max(h);
        }
    }
    // Control: he is stunned, as live.
    s.observe(sven).stunned.assert_true();
    assert!(
        (345..=350).contains(&peak),
        "Ravage knockup peak must be ~350 units, got {peak}"
    );
}

#[test]
fn dead_in_the_water_drops_anchor_50_units_ahead_of_tidehunter() {
    use dotaoss_proto::{EffectId as Ef, UnitKind};
    use dotaoss_testkit::arena_east;

    let (mut s, [tide, foe]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER).level(12).shard(),
        Seat::dire(HeroId::SVEN)
            .east(200)
            .items([ItemId::HEART, ItemId::HEART]),
    ])
    .passive()
    .build();
    s.hero(tide)
        .cast_on(Ab::DEAD_IN_THE_WATER, foe)
        .until_effect(foe, Ef::TIDEHUNTER_DEAD_IN_THE_WATER);
    let anchor = s
        .view_of(tide)
        .units()
        .find(|u| u.kind == UnitKind::Ward || u.max_hp == 16)
        .expect("Dead in the Water anchor body must exist");
    let expected = arena_east(50);
    assert!(
        anchor
            .pos
            .within(expected, dotaoss_proto::Fixed::from_int(2)),
        "Dead in the Water anchor must spawn 50u ahead of Tidehunter at {expected:?}, got {:?}",
        anchor.pos
    );
}

/// The numbers the stock tooltips of these effects print come from `effect_stat`: a client has no
/// other place to read them from.
#[test]
fn tidehunter_debuffs_tell_their_numbers() {
    // Stock `AbilityValues` at the last rank:
    //   Gush: movement_speed -40, negative_armor 6
    //   Kraken Shell: active_move_speed_penalty_pct 40
    let expected = [
        (
            "modifier_tidehunter_gush",
            StatDelta {
                move_speed_bp: -4000,
                armor_tenths: -60,
                ..StatDelta::ZERO
            },
        ),
        (
            "modifier_tidehunter_kraken_shell_boost",
            StatDelta {
                move_speed_bp: -4000,
                ..StatDelta::ZERO
            },
        ),
    ];
    let told = expected.map(|(key, _)| {
        let laying = Laying::unbonused(3);
        (
            key,
            effect_stat(effect(key), &laying).map(|stat| stat.delta),
        )
    });
    assert_eq!(told, expected.map(|(key, delta)| (key, Some(delta))));
}
#[test]
fn tidehunter_l25l_anchor_smash_debuffs_enemy_tower_damage() {
    let (mut s, [tide, foe]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER)
            .level(25)
            .learn(Ab::ANCHOR_SMASH, 4)
            .talent(dotaoss_core::Talent::AnchorSmashBuildings),
        Seat::dire(HeroId::PUDGE).east(3000),
    ])
    .immortal_structures(false)
    .passive()
    .build();
    let (tower_id, tower_pos) = s
        .view_of(tide)
        .units()
        .find(|u| {
            u.kind == dotaoss_proto::UnitKind::Tower
                && u.team == dotaoss_proto::Team::Dire
                && (u.statuses.bits & dotaoss_proto::StatusFlags::INVULNERABLE) == 0
        })
        .map(|u| (u.id, u.pos))
        .expect("vulnerable Dire tier-1 tower");
    let tower = s.unit_handle(tide, tower_id);
    s.hero(tide)
        .at(tower_pos + dotaoss_proto::Vec2::from_ints(-180, 0));
    s.hero(foe)
        .at(tower_pos + dotaoss_proto::Vec2::from_ints(-180, 150));
    let tower_hp0 = s.unit_view(tower).hp;

    s.hero(tide).cast(Ab::ANCHOR_SMASH).until_damage_on(tower);

    // Controls: L25L Anchor Smash damages the tower and debuffs the adjacent hero.
    assert!(s.unit_view(tower).hp < tower_hp0);
    assert!(
        s.view(foe)
            .has_effect(dotaoss_proto::EffectId::TIDEHUNTER_ANCHOR_SMASH)
    );
    // Subject: live 7029 also applies modifier_tidehunter_anchor_smash (-40% dmg: 90 -> 55) to the tower.
    assert!(
        s.unit_view(tower)
            .has_effect(dotaoss_proto::EffectId::TIDEHUNTER_ANCHOR_SMASH)
    );
}

#[test]
fn tidehunter_l25l_anchor_smash_procs_desolator_on_enemy_tower() {
    let (mut s, [tide, foe]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER)
            .level(25)
            .learn(Ab::ANCHOR_SMASH, 4)
            .talent(dotaoss_core::Talent::AnchorSmashBuildings)
            .item("item_desolator"),
        Seat::dire(HeroId::PUDGE).east(3000),
    ])
    .immortal_structures(false)
    .passive()
    .build();
    let (tower_id, tower_pos) = s
        .view_of(tide)
        .units()
        .find(|u| {
            u.kind == dotaoss_proto::UnitKind::Tower
                && u.team == dotaoss_proto::Team::Dire
                && (u.statuses.bits & dotaoss_proto::StatusFlags::INVULNERABLE) == 0
        })
        .map(|u| (u.id, u.pos))
        .expect("vulnerable Dire tier-1 tower");
    let tower = s.unit_handle(tide, tower_id);
    s.hero(tide)
        .at(tower_pos + dotaoss_proto::Vec2::from_ints(-180, 0));
    s.hero(foe)
        .at(tower_pos + dotaoss_proto::Vec2::from_ints(-180, 150));
    let tower_hp0 = s.unit_view(tower).hp;

    s.hero(tide).cast(Ab::ANCHOR_SMASH).until_damage_on(tower);

    // Controls: L25L Anchor Smash damages the tower and procs Desolator on the adjacent hero.
    assert!(s.unit_view(tower).hp < tower_hp0);
    assert!(
        s.view(foe)
            .has_effect(dotaoss_proto::EffectId::DESOLATOR_CORRUPTION)
    );
    // Subject: live 7029 also procs Desolator corruption (modifier_desolator_buff) on the tower.
    assert!(
        s.unit_view(tower)
            .has_effect(dotaoss_proto::EffectId::DESOLATOR_CORRUPTION)
    );
}
