//! What a player sees of Eclipse's area.

use dotaoss_proto::{AbilityId as Ab, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer, arena_east};

#[test]
fn eclipse_tells_its_area_around_luna() {
    // Dota 7029: the beams fall within 675 units of Luna wherever she goes, and hit Axe 300 units
    // from her. Nothing of it is at the map's corner.
    let (mut s, [luna, foe]) = TestServer::arena([
        Seat::rad(HeroId::LUNA)
            .level(20)
            .skills(&[(Ab::LUCENT_BEAM, 4), (Ab::ECLIPSE, 3)]),
        Seat::dire(HeroId::AXE).east(300).level(20),
    ])
    .passive()
    .build();
    let told = |s: &mut TestServer, start| {
        s.advance(1.s());
        assert!(s.events_for(luna).since(start).damaged(foe).total() > 0);
        let zones = &s.view_of(luna).ground_zones;
        zones
            .iter()
            .filter(|zone| zone.inflictor == dotaoss_proto::Inflictor::Ability(Ab::ECLIPSE))
            .map(|zone| {
                let radius = match zone.shape {
                    dotaoss_proto::ZoneShape::Circle { radius } => radius,
                    dotaoss_proto::ZoneShape::Ring { outer, .. } => outer,
                    dotaoss_proto::ZoneShape::Wall { half_width, .. } => half_width,
                };
                (zone.at, radius)
            })
            .collect::<Vec<_>>()
    };
    let start = s.checkpoint();
    s.hero(luna).cast(Ab::ECLIPSE).until_cast();
    let around_luna = told(&mut s, start);
    s.advance(10.s());

    s.hero(luna).scepter().refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    let start = s.checkpoint();
    s.hero(luna)
        .cast_on(Ab::ECLIPSE, arena_east(300))
        .until_cast();
    // Control: a Scepter's Eclipse tells its area where it was cast.
    assert_eq!(told(&mut s, start), [(arena_east(300), 675)]);
    assert_eq!(around_luna, [(ARENA_WEST, 675)]);
}

#[test]
fn eclipse_scepter_tells_its_2500_cast_range() {
    // Dota 7029 `GetEffectiveCastRange`: 0 without Scepter, 2500 with Scepter.
    let (mut s, [luna, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LUNA)
            .level(18)
            .skills(&[(Ab::LUCENT_BEAM, 4), (Ab::ECLIPSE, 3)]),
        Seat::dire(HeroId::AXE).east(800),
    ])
    .passive()
    .build();
    // Control: without Scepter, Eclipse is a no-target self cast (range 0).
    assert_eq!(s.view(luna).ability(Ab::ECLIPSE).range(), Some(0));
    s.hero(luna).scepter();
    s.advance(100.ms());
    assert_eq!(s.view(luna).ability(Ab::ECLIPSE).range(), Some(2500));
}

#[test]
fn luna_eclipse_tells_each_lucent_beam_strike_as_a_landed_event() {
    use dotaoss_proto::{EventKind, Inflictor, ItemId};

    let (mut s, [luna, foe]) = TestServer::arena([
        Seat::rad(HeroId::LUNA)
            .level(20)
            .skills(&[(Ab::LUCENT_BEAM, 4), (Ab::ECLIPSE, 3)]),
        Seat::dire(HeroId::AXE)
            .east(300)
            .level(20)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    let foe_pos = s.view(foe).pos;
    let start = s.checkpoint();
    s.hero(luna).cast(Ab::ECLIPSE).until_cast();
    s.advance(2.5.s());

    // Positive control: multiple Eclipse Lucent Beams struck Axe.
    assert!(s.events_for(luna).since(start).damaged(foe).total() > 800);

    let beam = Inflictor::Ability(Ab::LUCENT_BEAM);
    let strikes: Vec<_> = s
        .events_for(luna)
        .since(start)
        .raw()
        .iter()
        .filter(|e| matches!(e.kind, EventKind::Landed { inflictor, at, .. } if inflictor == beam && at == foe_pos))
        .collect();
    assert!(
        strikes.len() >= 4,
        "expected >= 4 Lucent Beam Landed events over 2.5 s of Eclipse, got {}",
        strikes.len()
    );
}

#[test]
fn eclipse_does_not_leak_invisible_luna_position_to_enemy() {
    use dotaoss_proto::{Inflictor, ItemId};
    use dotaoss_testkit::arena_offset;

    let (mut s, [luna, foe]) = TestServer::arena([
        Seat::rad(HeroId::LUNA)
            .level(18)
            .skills(&[(Ab::LUCENT_BEAM, 4), (Ab::ECLIPSE, 3)])
            .item("item_invis_sword"),
        Seat::dire(HeroId::AXE)
            .east(300)
            .level(18)
            .items([ItemId::HEART; 2]),
    ])
    .with_fog()
    .passive()
    .build();

    let enemy_eclipse_zones = |s: &mut TestServer| -> usize {
        s.view_of(foe)
            .ground_zones
            .iter()
            .filter(|z| z.inflictor == Inflictor::Ability(Ab::ECLIPSE))
            .count()
    };

    // Positive control: while Luna is visible to the enemy, Dire sees Eclipse around her.
    s.hero(luna).cast(Ab::ECLIPSE).until_cast();
    s.advance(100.ms());
    assert_eq!(enemy_eclipse_zones(&mut s), 1);

    // Luna goes invisible via Shadow Blade and walks away under fog: Dire must NOT receive
    // any Eclipse ground zone leaking her hidden coordinates.
    s.hero(luna).use_item("item_invis_sword").until_cast();
    s.advance(400.ms());
    s.hero(luna).move_to(arena_offset(-300, 300));
    for _ in 0..4 {
        s.advance(300.ms());
        assert!(
            s.view_of(foe)
                .units
                .iter()
                .all(|u| u.hero != Some(HeroId::LUNA)),
            "Luna must be hidden from Dire view"
        );
        assert_eq!(
            enemy_eclipse_zones(&mut s),
            0,
            "Enemy view must not receive hosted Eclipse ground zone while Luna is unseen"
        );
    }
}
