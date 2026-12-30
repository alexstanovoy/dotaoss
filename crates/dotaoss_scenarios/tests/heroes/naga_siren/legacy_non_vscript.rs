//! Legacy Naga Siren tests covering non-VScript features (`all_vision(false)`, `plant_tree`,
//! `Roshan`, `Order::Cast` parity, Aegis reincarnation cleanup, dual-Naga Song stacking,
//! Counterspell reflection, and enemy-owned Shadow Demon Disruption Naga illusions).

use dotaoss_proto::{
    AbilityId as Ab, EffectId as Ef, Fixed, HeroId, Inflictor, ItemId, Order, StatusFlags as Sf,
    Target, Team, UnitKind, Vec2,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer, UnitHandle, arena_east};

use dotaoss_scenarios::helpers::{arena_passive, dire, passive_vs_pudge, rad};

fn naga_p(lvl: u8, skills: &[(Ab, u8)], dx: i32) -> (TestServer, [SeatHandle; 2]) {
    passive_vs_pudge(HeroId::NAGA_SIREN, lvl, skills, dx)
}

fn naga_illusions(s: &TestServer, seat: SeatHandle) -> Vec<UnitHandle> {
    let main_id = s.view(seat).id;
    let mut ids: Vec<_> = s
        .view_of(seat)
        .units()
        .filter(|u| u.hero == Some(HeroId::NAGA_SIREN) && u.team == seat.team() && u.id != main_id)
        .map(|u| u.id)
        .collect();
    ids.sort_by_key(|id| id.index());
    ids.into_iter().map(|id| s.unit_handle(seat, id)).collect()
}

fn mirror_image(s: &mut TestServer, naga: SeatHandle) -> Vec<UnitHandle> {
    s.hero(naga).cast(Ab::MIRROR_IMAGE).until_cast();
    s.wait_effect_end(naga, Ef::MIRROR_IMAGE_INVULN);
    naga_illusions(s, naga)
}

fn has_ensnare_net(s: &TestServer, viewer: SeatHandle) -> bool {
    s.view_of(viewer)
        .projectiles
        .iter()
        .any(|p| p.inflictor == Some(Inflictor::Ability(Ab::ENSNARE)))
}

fn cast_ensnare_in_flight(s: &mut TestServer, naga: SeatHandle, target: SeatHandle) {
    s.hero(naga).cast_on(Ab::ENSNARE, target);
    s.wait_until(0.6.s(), "Ensnare net in flight", |s| {
        has_ensnare_net(s, naga)
    });
}

#[test]
fn naga_siren_legacy_ensnare_fog_counterspell_manta_cyclone_channel_and_aegis() {
    // 1. Ensnare disappears from enemy view when target enters fog
    let (mut s, [naga, foe]) = TestServer::arena([
        rad(HeroId::NAGA_SIREN, 6, &[(Ab::ENSNARE, 1)]),
        Seat::dire(HeroId::PUDGE).east(450),
    ])
    .all_vision(false)
    .facing_each_other()
    .passive()
    .build();
    cast_ensnare_in_flight(&mut s, naga, foe);
    s.hero(foe).at(Vec2::from_ints(12500, 12500));
    assert!(s.entity_of(naga, foe).is_none());
    assert!(!has_ensnare_net(&s, naga));
    assert!(has_ensnare_net(&s, foe));

    // 2. Counterspell reflects Ensnare into debuff immunity
    let (mut s, [naga, am]) = arena_passive([
        rad(HeroId::NAGA_SIREN, 6, &[(Ab::ENSNARE, 1)]).item("item_black_king_bar"),
        dire(HeroId::ANTIMAGE, 430, 6, &[(Ab::COUNTERSPELL, 1)]),
    ]);
    cast_ensnare_in_flight(&mut s, naga, am);
    s.hero(am).cast(Ab::COUNTERSPELL).until_cast();
    s.activate_bkb(naga);
    s.wait_effect(naga, Ef::ENSNARE);
    s.expect_no_effect(am, Ef::ENSNARE);
    s.expect_no_status(naga, Sf::ROOTED);

    // 3. Manta & Eul's invuln check on impact
    for item in [ItemId::MANTA, ItemId::CYCLONE] {
        let (mut s, [naga, foe]) = naga_p(10, &[(Ab::ENSNARE, 1)], 450);
        s.hero(foe).item(item);
        cast_ensnare_in_flight(&mut s, naga, foe);
        if item == ItemId::MANTA {
            s.hero(foe).use_item(item).until_completed();
        } else {
            s.hero(foe).use_item_on(item, foe).until_completed();
        }
        s.advance(0.6.s());
        s.expect_no_effect(foe, Ef::ENSNARE);
    }

    // 4. Ensnare roots a channeling CM without breaking channel (normal & Scepter BKB)
    for scepter_bkb in [false, true] {
        let mut naga_seat = rad(HeroId::NAGA_SIREN, 12, &[(Ab::ENSNARE, 1)]);
        if scepter_bkb {
            naga_seat = naga_seat.scepter();
        }
        let (mut s, [naga, cm]) = arena_passive([
            naga_seat,
            dire(HeroId::CRYSTAL_MAIDEN, 480, 12, &[(Ab::FREEZING_FIELD, 1)]),
        ]);
        if scepter_bkb {
            s.activate_bkb(cm);
        }
        s.hero(cm).cast(Ab::FREEZING_FIELD);
        s.wait_until(0.5.s(), "CM channels Freezing Field", |s| {
            s.view(cm).is_channeling()
        });
        s.hero(naga).cast_on(Ab::ENSNARE, cm).until_cast();
        s.wait_status(cm, Sf::ROOTED);
        assert!(s.view(cm).is_channeling());
    }

    // 5. Aegis Reincarnation clears source Eelskin while in-flight Ensnare still lands
    let (mut s, [naga, foe]) = naga_p(10, &[(Ab::MIRROR_IMAGE, 1), (Ab::ENSNARE, 1)], 450);
    s.hero(naga).item("item_aegis");
    let ills = mirror_image(&mut s, naga);
    for &extra in &ills[1..] {
        s.hero(naga).destroy(extra);
    }
    let image = ills[0];
    s.wait_effect(image, Ef::NAGA_EELSKIN);
    let ev_with_naga = s.unit_view(image).evasion;
    cast_ensnare_in_flight(&mut s, naga, foe);
    s.hero(naga).suicide();
    s.wait_death(naga);
    assert_eq!(s.player(naga).deaths, 0);
    assert!(has_ensnare_net(&s, foe));
    assert!(s.unit_view(image).evasion < ev_with_naga);
    s.wait_status(foe, Sf::ROOTED);
}

#[test]
fn naga_siren_legacy_reel_in_foreign_net_tree_banish_and_song_roshan_dual_and_disruption() {
    // 1. Reel In rejects foreign nets & stops at planted tree & stops when banished
    let (mut s, [naga, foe, ally]) = TestServer::arena([
        rad(HeroId::NAGA_SIREN, 10, &[(Ab::ENSNARE, 1)]),
        Seat::dire(HeroId::PUDGE).east(450),
        rad(HeroId::NAGA_SIREN, 10, &[(Ab::ENSNARE, 1)]).offset(0, 100),
    ])
    .passive()
    .build();
    s.hero(ally).cast_on(Ab::ENSNARE, foe).until_cast();
    s.wait_status(foe, Sf::ROOTED);
    s.hero(naga).try_cast(Ab::REEL_IN).allow_rejected();
    s.advance(0.2.s());
    assert!(!s.view(naga).is_channeling());
    let from = s.view(foe).pos;
    s.plant_tree(ally, from - Vec2::from_ints(70, 0));
    s.hero(naga).cast_on(Ab::ENSNARE, foe).until_cast();
    s.wait_until(1.2.s(), "own Ensnare attaches", |s| {
        s.view(foe).effect_count(Ef::ENSNARE) >= 2
    });
    s.hero(naga).cast(Ab::REEL_IN).until_cast();
    s.wait_until(1.2.s(), "Reel In stops at tree", |s| {
        !s.view(naga).is_channeling()
    });
    assert!(s.view(foe).pos.x > from.x - Fixed::from_int(70));

    let (mut s, [naga, foe, od]) = TestServer::arena([
        rad(HeroId::NAGA_SIREN, 10, &[(Ab::ENSNARE, 1)]),
        Seat::dire(HeroId::PUDGE).east(450),
        Seat::dire(HeroId::OBSIDIAN_DESTROYER)
            .offset(450, 200)
            .level(7)
            .learn(Ab::ASTRAL_IMPRISONMENT, 1),
    ])
    .passive()
    .build();
    s.hero(naga)
        .cast_on(Ab::ENSNARE, foe)
        .until_effect(foe, Ef::ENSNARE);
    s.hero(naga).cast(Ab::REEL_IN).until_cast();
    s.hero(od)
        .cast_on(Ab::ASTRAL_IMPRISONMENT, foe)
        .until_cast();
    s.wait_until(0.3.s(), "Reel In ends on banish", |s| {
        !s.view(naga).is_channeling()
    });

    // 2. Dual-Naga Song sources + order parity on sleeping foe
    let (mut s, [naga1, foe, naga2]) = TestServer::arena([
        rad(
            HeroId::NAGA_SIREN,
            12,
            &[(Ab::SONG_OF_THE_SIREN, 1), (Ab::ENSNARE, 1)],
        ),
        Seat::dire(HeroId::PUDGE).east(250),
        rad(HeroId::NAGA_SIREN, 12, &[(Ab::SONG_OF_THE_SIREN, 1)]).offset(0, 100),
    ])
    .passive()
    .build();
    s.hero(naga1).cast(Ab::SONG_OF_THE_SIREN);
    s.hero(naga2).cast(Ab::SONG_OF_THE_SIREN).until_cast();
    s.wait_until(1.s(), "both Songs apply sleep", |s| {
        s.view(foe).effect_count(Ef::SONG_OF_THE_SIREN) == 2
    });
    let cast = Order::Cast {
        slot: s.view(naga1).ability_slot(Ab::ENSNARE),
        target: Target::Unit(s.entity_of(naga1, foe).expect("foe visible")),
    };
    let (client_verdict, wire_res) =
        s.order_parity(naga1, None, cast, dotaoss_proto::QueueMode::Now);
    assert!(wire_res.is_ok() && client_verdict.is_ok());
    s.hero(naga1).suicide();
    s.wait_death(naga1);
    s.wait_until(0.8.s(), "naga1 sleep fades", |s| {
        s.view(foe).effect_count(Ef::SONG_OF_THE_SIREN) == 1
    });
    s.expect_status(foe, Sf::STUNNED);

    // 3. Song does not sleep Roshan
    let (mut s, [naga, _]) = TestServer::arena([
        rad(HeroId::NAGA_SIREN, 18, &[(Ab::SONG_OF_THE_SIREN, 3)]),
        Seat::dire(HeroId::AXE).east(2000),
    ])
    .with_spectator()
    .build();
    let rosh_pos = s
        .full_view()
        .units()
        .find(|u| u.kind == UnitKind::Roshan)
        .expect("Roshan on map")
        .pos;
    s.hero(naga)
        .at(rosh_pos + Vec2::from_ints(200, 0))
        .cast(Ab::SONG_OF_THE_SIREN)
        .until_cast();
    s.advance(1.s());
    let rosh = s.require_unit(naga, |u| u.kind == UnitKind::Roshan);
    s.expect_no_effect(rosh, Ef::SONG_OF_THE_SIREN);

    // 4. Enemy-owned Shadow Demon Disruption Naga illusions proc Rip Tide & keep Eelskin
    let (mut s, [sd, naga]) = TestServer::arena([
        rad(HeroId::SHADOW_DEMON, 18, &[(Ab::DISRUPTION, 4)]),
        dire(
            HeroId::NAGA_SIREN,
            300,
            18,
            &[(Ab::RIP_TIDE, 4), (Ab::MIRROR_IMAGE, 4)],
        ),
    ])
    .build();
    s.hero(naga)
        .root_self(20.s())
        .disarm_self(20.s())
        .at(arena_east(300));
    s.hero(sd).cast_on(Ab::DISRUPTION, naga).until_cast();
    s.wait_until(4.s(), "Disruption spawns Radiant Naga illusions", |s| {
        s.illusions_on_team(sd, Team::Radiant).len() >= 2
    });
    let illus = s.illusions_on_team(sd, Team::Radiant);
    let evasion = s.unit_view(illus[0]).evasion;
    let mark = s.checkpoint();
    for &ill in &illus {
        s.unit(ill).attack(naga);
    }
    s.advance(5.s());
    let dmg = s.ability_damage_since(sd, mark, Ab::RIP_TIDE, naga);
    assert!(dmg > 0 && evasion > Fixed::ZERO);

    // 5. Eelskin + L15L (`TalentSlot::of::<2>()` +3%/Naga) evasion scaling & Break suppression (`UnitView::evasion`)
    let (mut s, [naga, _]) = TestServer::arena([
        rad(HeroId::NAGA_SIREN, 15, &[(Ab::MIRROR_IMAGE, 4)]),
        Seat::dire(HeroId::SVEN).east(600),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    let solo = s.view(naga).evasion;
    assert!(solo > Fixed::ZERO, "solo Naga has Eelskin evasion");
    s.hero(naga).talent(dotaoss_proto::TalentSlot::of::<2>());
    s.advance(100.ms());
    let with_l15 = s.view(naga).evasion;
    assert!(
        with_l15 > solo,
        "L15L +3% increases Eelskin evasion ({solo:?} -> {with_l15:?})"
    );
    s.hero(naga).cast(Ab::MIRROR_IMAGE).until_cast();
    s.advance(600.ms());
    let with_illus = s.view(naga).evasion;
    assert!(
        with_illus > with_l15 + with_l15,
        "Mirror Image scales Eelskin across nearby Nagas ({with_l15:?} -> {with_illus:?})"
    );
    s.break_passives(naga, 4.s());
    s.advance(100.ms());
    assert_eq!(
        s.view(naga).evasion,
        Fixed::ZERO,
        "Break suppresses Eelskin evasion"
    );
}
