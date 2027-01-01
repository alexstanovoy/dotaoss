//! What a client is told of Arc Warden (Dota 7.42a, build 7029).
//!
//! Read through `.view()`, which the VScript export has no word for. The expected values are
//! those a dedicated build 7029 server holds at the same moment of the same scenario: `GetName`,
//! `GetStackCount` and `GetDuration` of its modifiers.

use dotaoss_proto::{AbilityId as Ab, HeroId, Inflictor, RuneKind};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer, arena_east};

#[test]
fn runic_infusion_counts_its_power_runes() {
    // Live, `modifier_arc_warden_runic_infusion`: GetStackCount 1 and 2 after the first and the
    // second power rune. dotaoss tells the row with no count.
    let (mut s, [warden, _]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN).level(6),
        Seat::dire(HeroId::LINA).east(1200),
    ])
    .passive()
    .with_spectator()
    .build();
    let infusion = Inflictor::Ability(Ab::RUNIC_INFUSION);
    let mut told = Vec::new();
    for (kind, health) in [(RuneKind::Haste, 840), (RuneKind::Arcane, 880)] {
        s.grant_rune(warden, kind);
        s.advance(100.ms());
        // Control: each gives 1.5 of every attribute, as live.
        s.observe(warden).max_hp.assert_eq(health);
        let row = s.view(warden).effect_from(infusion);
        told.push(row.expect("the infusion is told").stacks);
    }
    assert_eq!(told, [Some(1), Some(2)]);
}

#[test]
fn flux_told_reach_grows_with_its_rank() {
    // Live, `arc_warden_flux`: 625 / 700 / 775 / 850. dotaoss casts it that far and tells 625 at every rank.
    let (mut s, [hero, _]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN).level(18),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .passive()
    .with_spectator()
    .build();
    let told = [(); 4].map(|()| {
        s.hero(hero).learn(Ab::FLUX, 1);
        s.advance(100.ms());
        s.view(hero).ability(Ab::FLUX).range()
    });
    assert_eq!(told, [625, 700, 775, 850].map(Some));
}

/// Live Dota 7.42a (`build 7029`): a Tempest Double's ability bar shows `arc_warden_tempest_double`
/// at level 0 (`0:arc_warden_flux(lv=4), 1:arc_warden_magnetic_field(lv=4),
/// 2:arc_warden_spark_wraith(lv=4), 5:arc_warden_tempest_double(lv=0)`), never at the main hero's
/// ultimate rank.
#[test]
fn tempest_double_shows_tempest_double_at_level_zero_on_its_bar() {
    let (mut s, [aw, _]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN)
            .level(18)
            .skills(&[
                (Ab::FLUX, 4),
                (Ab::MAGNETIC_FIELD, 4),
                (Ab::SPARK_WRAITH, 4),
                (Ab::TEMPEST_DOUBLE, 3),
            ])
            .passive(),
        Seat::dire(HeroId::AXE).east(1200).passive(),
    ])
    .build();
    // Control: main Arc Warden holds Tempest Double at rank 3.
    assert_eq!(s.view(aw).ability(Ab::TEMPEST_DOUBLE).level, Some(3));
    s.hero(aw)
        .cast_on(Ab::TEMPEST_DOUBLE, dotaoss_testkit::arena_east(120))
        .until_cast();
    let td = s.summoned(aw, Ab::TEMPEST_DOUBLE, "npc_dota_hero_arc_warden", 0);
    s.advance(100.ms());
    let td_view = s.unit_view(td);
    let shown: Vec<(Ab, Option<u8>)> = td_view
        .visible_abilities()
        .map(|a| (a.id, a.level))
        .collect();
    assert_eq!(
        shown,
        [
            (Ab::FLUX, Some(4)),
            (Ab::MAGNETIC_FIELD, Some(4)),
            (Ab::SPARK_WRAITH, Some(4)),
            (Ab::TEMPEST_DOUBLE, Some(0)),
        ]
    );
}

/// Live Dota 7.42a (`build 7029`): standing inside Magnetic Field applies both
/// `modifier_arc_warden_magnetic_field_attack_speed` and `modifier_arc_warden_magnetic_field_evasion`.
#[test]
fn magnetic_field_lays_both_attack_speed_and_evasion_modifiers() {
    let (mut s, [aw, _]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN)
            .level(7)
            .learn(Ab::MAGNETIC_FIELD, 4)
            .passive(),
        Seat::dire(HeroId::AXE).east(1200).passive(),
    ])
    .build();
    s.hero(aw)
        .cast_on(Ab::MAGNETIC_FIELD, dotaoss_testkit::ARENA_WEST)
        .until_cast();
    s.advance(100.ms());
    let keys: Vec<&str> = s
        .view(aw)
        .effects
        .iter()
        .filter_map(|e| e.id.key())
        .filter(|k| k.contains("magnetic_field"))
        .collect();
    assert_eq!(
        keys,
        [
            "modifier_arc_warden_magnetic_field_attack_speed",
            "modifier_arc_warden_magnetic_field_evasion",
        ]
    );
}

/// How many missiles of `ability` `viewer` sees.
fn missiles(s: &TestServer, viewer: SeatHandle, ability: Ab) -> usize {
    s.view_of(viewer)
        .projectiles
        .iter()
        .filter(|shot| shot.inflictor == Some(Inflictor::Ability(ability)))
        .count()
}

/// How many zones of `inflictor` `viewer` sees.
fn zones(s: &TestServer, viewer: SeatHandle, inflictor: Inflictor) -> usize {
    s.view_of(viewer)
        .ground_zones
        .iter()
        .filter(|zone| zone.inflictor == inflictor)
        .count()
}

#[test]
#[ignore = "pv3 RED: a Spark Wraith still shows at its spot after it has left for its victim"]
fn a_spark_wraith_is_gone_from_its_spot_once_it_leaves() {
    let (mut s, [arc, foe]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN)
            .level(10)
            .learn(Ab::SPARK_WRAITH, 4),
        Seat::dire(HeroId::AXE).east(2200).items(["item_heart"; 2]),
    ])
    .passive()
    .build();
    s.hero(arc)
        .cast_on(Ab::SPARK_WRAITH, arena_east(700))
        .until_cast();
    s.advance(2500.ms());
    let wraith = Inflictor::Ability(Ab::SPARK_WRAITH);
    assert_eq!(zones(&s, arc, wraith), 1, "it lies in wait");
    s.hero(foe).at(arena_east(900));
    let left = (0..30).any(|_| {
        s.advance(33.ms());
        missiles(&s, arc, Ab::SPARK_WRAITH) > 0
    });
    assert!(left, "it flies at him");
    assert_eq!(zones(&s, arc, wraith), 0, "it is no longer where it lay");
}
