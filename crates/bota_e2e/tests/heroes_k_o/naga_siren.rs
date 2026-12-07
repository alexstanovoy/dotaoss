//! Naga Siren (`npc_dota_hero_naga_siren`) Dota 7.42a end-to-end tests.

use bota_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, Fixed, HeroId, Inflictor, ItemId, Order,
    StatusFlags as Sf, TalentSlot, Target, Team, UnitKind, Vec2,
};
use bota_testkit::{
    Seat, SeatHandle, TestServer, UnitHandle, arena_east, assert_duration_approx,
    assert_fixed_near, dist_units, ms, secs,
};

use crate::{arena_facing, arena_passive, dire, hit_dmg, passive_vs_pudge, rad};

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
    ids.sort_by_key(|id| id.idx);
    ids.into_iter().map(|id| s.unit_handle(seat, id)).collect()
}

fn mirror_image(s: &mut TestServer, naga: SeatHandle) -> Vec<UnitHandle> {
    s.hero(naga).cast(Ab::MIRROR_IMAGE).until_cast();
    s.wait_effect_end(naga, Ef::MIRROR_IMAGE_INVULN);
    naga_illusions(s, naga)
}

fn single_illusion(s: &mut TestServer, naga: SeatHandle) -> UnitHandle {
    let ills = mirror_image(s, naga);
    for &extra in &ills[1..] {
        s.hero(naga).destroy(extra);
    }
    s.wait_effect(ills[0], Ef::NAGA_EELSKIN);
    ills[0]
}

fn has_ensnare_net(s: &TestServer, viewer: SeatHandle) -> bool {
    s.view_of(viewer)
        .projectiles
        .iter()
        .any(|p| p.inflictor == Some(Inflictor::Ability(Ab::ENSNARE)))
}

fn cast_ensnare_in_flight(s: &mut TestServer, naga: SeatHandle, target: SeatHandle) {
    s.hero(naga).cast_on(Ab::ENSNARE, target);
    s.wait_until(secs(0.6), "Ensnare net in flight", |s| {
        has_ensnare_net(s, naga)
    });
}

#[test]
fn naga_siren_l1_stats_and_eelskin_evasion_and_break() {
    let (mut s, [naga, _]) = naga_p(1, &[], 250);
    let base_evasion = {
        let v = s.view(naga);
        assert_eq!(
            (v.move_speed, v.attack_range),
            (Fixed::from_int(330), Fixed::from_int(150))
        );
        assert_eq!((v.attack_damage_min, v.attack_damage_max), (45, 47));
        assert!(v.evasion > Fixed::ZERO, "Eelskin grants base evasion");
        v.evasion
    };

    s.hero(naga).level(15).learn(Ab::MIRROR_IMAGE, 1);
    assert_eq!(mirror_image(&mut s, naga).len(), 3);
    let ev_with_illusions = s.view(naga).evasion;
    s.expect_effect(naga, Ef::NAGA_EELSKIN);
    assert!(ev_with_illusions > base_evasion);

    s.hero(naga).talent(TalentSlot(2));
    s.advance(secs(0.1));
    assert!(s.view(naga).evasion > ev_with_illusions);

    s.break_passives(naga, secs(4.0));
    s.advance(secs(0.1));
    s.expect_no_effect(naga, Ef::NAGA_EELSKIN);
    s.wait_status_end(naga, Sf::BROKEN);
    s.wait_effect(naga, Ef::NAGA_EELSKIN);
}

#[test]
fn naga_siren_mirror_image_dispel_split_cap_and_talents() {
    let (mut s, [naga, foe]) = naga_p(25, &[(Ab::MIRROR_IMAGE, 1)], 300);
    s.hero(foe)
        .item(ItemId::DIFFUSAL_BLADE)
        .use_item_on(ItemId::DIFFUSAL_BLADE, naga)
        .until_completed();
    s.expect_effect(naga, Ef::DIFFUSAL_BLADE_SLOW);

    s.hero(naga).cast(Ab::MIRROR_IMAGE);
    s.wait_effect(naga, Ef::MIRROR_IMAGE_INVULN);
    s.expect_no_effect(naga, Ef::DIFFUSAL_BLADE_SLOW);
    s.wait_effect_end(naga, Ef::MIRROR_IMAGE_INVULN);
    let ills1 = naga_illusions(&s, naga);
    assert_eq!(ills1.len(), 3);

    s.hero(foe).item(ItemId::HEART);
    let hit_first = |s: &mut TestServer, ills: &[UnitHandle]| {
        let foe_pos = s.view(foe).pos;
        s.unit(ills[0]).at(foe_pos - Vec2::from_ints(120, 0)).hold();
        for &extra in &ills[1..] {
            s.unit(extra).at(arena_east(-600)).hold();
        }
        hit_dmg(s, naga, ills[0], foe)
    };
    let dmg_base = hit_first(&mut s, &ills1);

    // L15R (+10% outgoing dmg) & L25R (+1 illusion -> 4 illusions).
    s.hero(naga)
        .talent(TalentSlot(3))
        .talent(TalentSlot(7))
        .refresh_hero(true, true);
    let ills2 = mirror_image(&mut s, naga);
    assert_eq!(ills2.len(), 4);
    assert!(hit_first(&mut s, &ills2) > dmg_base);
}

#[test]
fn naga_siren_ensnare_root_bkb_dormant_scepter_pierce_and_break() {
    let (mut s, [naga, foe]) = naga_p(10, &[(Ab::ENSNARE, 1)], 450);

    // Reel In is linked to Ensnare: cannot be leveled directly, syncs to level 1.
    assert_eq!(s.view(naga).ability(Ab::REEL_IN).learnable, Some(false));
    assert_eq!(s.view(naga).ability_level(Ab::REEL_IN), Some(1));

    // Non-Scepter Ensnare: BKB popped mid-flight keeps debuff dormant (not rooted).
    s.hero(foe).item("item_black_king_bar");
    cast_ensnare_in_flight(&mut s, naga, foe);
    s.activate_bkb(foe);
    s.wait_effect(foe, Ef::ENSNARE);
    s.expect_no_status(foe, Sf::ROOTED);

    // Scepter: +50% cast range (500 -> 750), pierces BKB, and applies Break.
    s.hero(naga).scepter().hold().refresh_hero(true, true);
    let naga_pos = s.view(naga).pos;
    s.hero(foe).at(naga_pos + Vec2::from_ints(700, 0)).hold();
    s.hero(naga).cast_on(Ab::ENSNARE, foe).until_cast();
    assert_eq!(s.view(naga).pos, naga_pos);
    s.wait_status(foe, Sf::ROOTED);
    s.expect_status(foe, Sf::BROKEN);
}

#[test]
fn naga_siren_ensnare_blocked_by_linkens_sphere() {
    let (mut s, [naga, foe]) = naga_p(6, &[(Ab::ENSNARE, 1)], 400);
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    s.hero(naga).cast_on(Ab::ENSNARE, foe).until_cast();
    s.advance(secs(1.0));
    s.expect_no_effect(foe, Ef::ENSNARE);
}

#[test]
fn naga_siren_reel_in_pulls_ensnared_enemy_and_talent_speed() {
    let measure_pull = |talent: bool| {
        let (mut s, [naga, foe]) = naga_p(10, &[(Ab::ENSNARE, 1)], 500);
        if talent {
            s.hero(naga).talent(TalentSlot(1));
        }

        // Cannot channel Reel In when no enemy is ensnared.
        let _ = s.hero(naga).try_cast(Ab::REEL_IN);
        s.advance(secs(0.15));
        assert!(s.view(naga).channel.is_none());

        s.hero(naga)
            .cast_on(Ab::ENSNARE, foe)
            .until_effect(foe, Ef::ENSNARE);
        let x0 = s.view(foe).pos.x;
        s.hero(naga).cast(Ab::REEL_IN).until_cast();
        s.advance(ms(667));
        x0 - s.view(foe).pos.x
    };
    let (pulled_base, pulled_tal) = (measure_pull(false), measure_pull(true));
    assert_fixed_near(
        pulled_base,
        Fixed::from_int(133),
        Fixed::from_int(25),
        "base Reel In pull",
    );
    assert_fixed_near(
        pulled_tal,
        Fixed::from_int(205),
        Fixed::from_int(25),
        "L10R Reel In pull",
    );
    assert!(pulled_tal > pulled_base + Fixed::from_int(50));
}

#[test]
fn naga_siren_rip_tide_illusion_hits_proc_once_at_each_origin_with_bkb() {
    let (mut s, [naga, foe, distant]) = arena_facing([
        rad(
            HeroId::NAGA_SIREN,
            10,
            &[(Ab::MIRROR_IMAGE, 1), (Ab::RIP_TIDE, 1)],
        )
        .item("item_hyperstone"),
        Seat::dire(HeroId::PUDGE).east(140).item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .east(900)
            .item("item_black_king_bar"),
    ]);
    s.disarm_all(&[foe, distant], secs(20.0));

    let ills = mirror_image(&mut s, naga);
    assert_eq!(ills.len(), 3);
    s.unit(ills[0])
        .at(arena_east(800))
        .hold()
        .disarm_self(secs(20.0));
    for &extra in &ills[1..] {
        s.unit(extra).at(arena_east(-600)).hold();
    }
    s.activate_bkb(distant);
    let armor0 = s.view(distant).armor;

    let log = s.measure(naga, |s| {
        s.hero(naga).attack(foe);
        s.wait_effect(foe, Ef::RIP_TIDE);
        s.hero(naga).hold();
    });
    // Rank 1 Rip Tide 30 Magical through 27% MR -> 22 on foe, 9 on BKB'd distant via illusion 0.
    assert_eq!(log.damaged(foe).by_ability(Ab::RIP_TIDE).amounts()[0], 22);
    assert_eq!(
        log.damaged(distant).by_ability(Ab::RIP_TIDE).amounts()[0],
        9
    );
    s.expect_effect(distant, Ef::RIP_TIDE);
    assert_eq!(s.view(distant).armor, armor0);

    // Dormant Rip Tide armor loss activates after short immunity ends.
    s.wait_status_end(distant, Sf::DEBUFF_IMMUNE);
    s.wait_effect_end(distant, Ef::RIP_TIDE);
    s.hero(distant).spell_immune(secs(1.0));
    let armor1 = s.view(distant).armor;
    s.hero(naga).attack(foe);
    s.wait_effect(distant, Ef::RIP_TIDE);
    s.hero(naga).hold();
    assert_eq!(s.view(distant).armor, armor1);
    s.wait_status_end(distant, Sf::DEBUFF_IMMUNE);
    assert!(s.view(distant).armor < armor1);
}

#[test]
fn naga_siren_song_of_the_siren_sleep_heal_shard_cancel_and_reset() {
    let (mut s, [naga, foe]) = naga_p(
        20,
        &[(Ab::MIRROR_IMAGE, 1), (Ab::SONG_OF_THE_SIREN, 1)],
        400,
    );
    s.hero(naga).shard();
    s.hero(foe).damage_on(naga, 800, DamageKind::Pure);
    mirror_image(&mut s, naga);
    s.hero(naga)
        .cast(Ab::SONG_OF_THE_SIREN)
        .until_effect(foe, Ef::SONG_OF_THE_SIREN);
    s.expect_effect(naga, Ef::SONG_OF_THE_SIREN_AURA);
    s.expect_status(foe, Sf::STUNNED);
    s.expect_status(foe, Sf::INVULNERABLE);
    assert_eq!(
        s.view(naga).ability(Ab::SONG_OF_THE_SIREN_CANCEL).learnable,
        Some(false)
    );

    let (hp_mid, mp_mid) = (s.view(naga).hp, s.view(naga).mana);
    s.advance(secs(1.2));
    s.expect_status(foe, Sf::STUNNED);
    s.expect_status(foe, Sf::INVULNERABLE);
    assert!(s.view(naga).hp > hp_mid + 30);
    assert!(s.view(naga).mana > mp_mid + 15);

    s.hero(naga).cast(Ab::SONG_OF_THE_SIREN_CANCEL).until_cast();
    s.expect_no_effect(naga, Ef::SONG_OF_THE_SIREN_AURA);
    s.wait_effect_end(foe, Ef::SONG_OF_THE_SIREN);

    // L20R talent (slot 5) reduces L1 Song CD from 160s to 135s.
    s.hero(naga)
        .talent(TalentSlot(5))
        .refresh_hero(true, true)
        .cast(Ab::SONG_OF_THE_SIREN)
        .until_cast()
        .cast(Ab::SONG_OF_THE_SIREN_CANCEL)
        .until_cast();
    assert_duration_approx(
        s.view(naga)
            .ability_cooldown_remaining(Ab::SONG_OF_THE_SIREN),
        secs(135.0),
        secs(1.5),
        "L20R reduces L1 Song CD from 160s to 135s",
    );

    s.hero(naga).reset_hero();
    assert!(naga_illusions(&s, naga).is_empty());
}

#[test]
fn song_of_the_siren_heals_every_third_tick_from_the_one_after_the_cast() {
    let (mut s, [naga, foe]) = naga_p(20, &[(Ab::SONG_OF_THE_SIREN, 3)], 400);
    s.hero(foe).damage_on(naga, 1000, DamageKind::Pure);
    let max_hp = s.view(naga).max_hp;

    s.hero(naga).cast(Ab::SONG_OF_THE_SIREN).until_cast();
    s.expect_effect(naga, Ef::SONG_OF_THE_SIREN_AURA);
    let hp0 = s.view(naga).hp;
    let (mut beats, mut prev) = (0, hp0);
    for _ in 0..10 {
        s.advance(ms(100));
        let now = s.view(naga).hp;
        if now - prev >= 2 {
            beats += 1;
        }
        prev = now;
    }
    assert_eq!(beats, 10);
    assert!(s.view(naga).hp - hp0 >= max_hp * 35 / 1000);
}

#[test]
fn naga_siren_song_starts_sleep_when_bkb_ends_and_accepts_ensnare_orders() {
    let (mut s, [naga, foe]) = naga_p(12, &[(Ab::ENSNARE, 1), (Ab::SONG_OF_THE_SIREN, 1)], 250);

    s.hero(foe).spell_immune(secs(2.0));
    s.hero(naga).cast(Ab::SONG_OF_THE_SIREN).until_cast();
    s.expect_status(foe, Sf::DEBUFF_IMMUNE);
    s.expect_no_status(foe, Sf::STUNNED);

    s.wait_status_end(foe, Sf::DEBUFF_IMMUNE);
    s.wait_status(foe, Sf::STUNNED);

    let cast = Order::Cast {
        slot: s.view(naga).ability_slot(Ab::ENSNARE),
        target: Target::Unit(s.entity_of(naga, foe).expect("foe visible")),
    };
    let (client_verdict, wire_res) = s.order_parity(naga, None, cast, false);
    assert_eq!(wire_res, Ok(()));
    assert!(client_verdict.is_ok());

    s.hero(naga).cast_on(Ab::ENSNARE, foe).until_cast();
    s.wait_status(foe, Sf::ROOTED);
    s.hero(naga).cast(Ab::SONG_OF_THE_SIREN_CANCEL).until_cast();
    s.wait_status_end(foe, Sf::STUNNED);
    s.expect_status(foe, Sf::ROOTED);
}

#[test]
fn naga_siren_song_keeps_independent_sources_and_death_releases_the_casters_only() {
    let (mut s, [naga1, foe, naga2]) = TestServer::arena([
        rad(HeroId::NAGA_SIREN, 12, &[(Ab::SONG_OF_THE_SIREN, 1)]),
        Seat::dire(HeroId::PUDGE).east(250),
        rad(HeroId::NAGA_SIREN, 12, &[(Ab::SONG_OF_THE_SIREN, 1)]).offset(0, 100),
    ])
    .passive()
    .build();

    s.hero(naga1).cast(Ab::SONG_OF_THE_SIREN);
    s.hero(naga2).cast(Ab::SONG_OF_THE_SIREN).until_cast();
    s.wait_until(secs(1.0), "both Songs apply sleep", |s| {
        s.view(foe).effect_count(Ef::SONG_OF_THE_SIREN) == 2
    });

    s.hero(naga1).suicide();
    s.wait_death(naga1);
    s.wait_until(secs(0.8), "naga1 sleep instance fades", |s| {
        s.view(foe).effect_count(Ef::SONG_OF_THE_SIREN) == 1
    });
    s.expect_status(foe, Sf::STUNNED);

    s.hero(naga2)
        .cast(Ab::SONG_OF_THE_SIREN_CANCEL)
        .until_cast();
    s.wait_effect_end(foe, Ef::SONG_OF_THE_SIREN);
    s.expect_no_status(foe, Sf::INVULNERABLE);
}

#[test]
fn naga_siren_lotus_reflects_ensnare_at_impact_without_blocking_it() {
    let (mut s, [naga, foe]) = naga_p(6, &[(Ab::ENSNARE, 1)], 450);
    s.hero(foe).item(ItemId::LOTUS_ORB);

    cast_ensnare_in_flight(&mut s, naga, foe);
    s.activate_lotus(foe);
    s.wait_status(foe, Sf::ROOTED);
    s.wait_effect(naga, Ef::ENSNARE);
    assert_eq!(
        s.view(naga).effect(Ef::ENSNARE).and_then(|e| e.caster),
        s.entity_of(naga, foe)
    );
}

#[test]
fn naga_siren_counterspell_reflects_ensnare_into_debuff_immunity() {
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
}

#[test]
fn naga_siren_ensnare_disappears_from_enemy_view_when_its_target_enters_fog() {
    let (mut s, [naga, foe]) = TestServer::arena([
        rad(HeroId::NAGA_SIREN, 6, &[(Ab::ENSNARE, 1)]),
        Seat::dire(HeroId::PUDGE).east(450),
    ])
    .all_vision(false)
    .facing_each_other()
    .passive()
    .build();

    cast_ensnare_in_flight(&mut s, naga, foe);
    s.hero(foe).at(Vec2::from_ints(12500, 12500)).hold();
    assert!(s.entity_of(naga, foe).is_none());
    assert!(!has_ensnare_net(&s, naga));
    assert!(has_ensnare_net(&s, foe));
}

#[test]
fn naga_siren_illusion_eelskin_keeps_its_source_private_and_clears_on_death() {
    let (mut s, [naga, foe]) = naga_p(6, &[(Ab::MIRROR_IMAGE, 1)], 250);
    let image = single_illusion(&mut s, naga);

    let naga_id = s.view(naga).id;
    let dire_image_id = s
        .view_of(foe)
        .units()
        .find(|u| u.hero == Some(HeroId::NAGA_SIREN) && Some(u.id) != s.entity_of(foe, naga))
        .expect("illusion visible to foe")
        .id;
    assert_eq!(
        s.view_of(foe)
            .unit(dire_image_id)
            .unwrap()
            .effect(Ef::NAGA_EELSKIN)
            .unwrap()
            .caster,
        None
    );
    assert_eq!(
        s.unit_view(image).effect(Ef::NAGA_EELSKIN).unwrap().caster,
        Some(naga_id)
    );
    let ev_with_naga = s.unit_view(image).evasion;

    s.hero(naga).suicide();
    s.wait_death(naga);
    assert!(s.try_unit_view(image).is_some());
    assert!(s.unit_view(image).evasion < ev_with_naga);
}

#[test]
fn naga_siren_reincarnation_clears_source_effects_and_in_flight_ensnare() {
    let (mut s, [naga, foe]) = naga_p(10, &[(Ab::MIRROR_IMAGE, 1), (Ab::ENSNARE, 1)], 450);
    s.hero(naga).item("item_aegis");
    let image = single_illusion(&mut s, naga);
    let ev_with_naga = s.unit_view(image).evasion;

    cast_ensnare_in_flight(&mut s, naga, foe);
    s.hero(naga).suicide();
    s.wait_death(naga);
    assert_eq!(s.player(naga).deaths, 0);
    assert!(!has_ensnare_net(&s, foe));
    assert!(s.unit_view(image).evasion < ev_with_naga);
}

#[test]
fn naga_siren_reel_in_clamps_at_stop_distance_and_ends_the_channel() {
    let (mut s, [naga, foe]) = naga_p(10, &[(Ab::ENSNARE, 1)], 160);
    s.hero(naga)
        .cast_on(Ab::ENSNARE, foe)
        .until_effect(foe, Ef::ENSNARE);
    s.hero(naga).cast(Ab::REEL_IN).until_cast();
    s.wait_until(secs(1.2), "Reel In stops at 100u stop distance", |s| {
        s.view(naga).channel.is_none()
    });
    assert_eq!(dist_units(s.view(naga).pos, s.view(foe).pos), 100);
}

#[test]
fn naga_siren_ensnare_checks_for_invulnerability_again_on_impact() {
    for item in [ItemId::MANTA, ItemId::CYCLONE] {
        let (mut s, [naga, foe]) = naga_p(10, &[(Ab::ENSNARE, 1)], 450);
        s.hero(foe).item(item);
        cast_ensnare_in_flight(&mut s, naga, foe);
        if item == ItemId::MANTA {
            s.hero(foe).use_item(item).until_completed();
        } else {
            s.hero(foe).use_item_on(item, foe).until_completed();
        }
        s.advance(secs(0.6));
        s.expect_no_effect(foe, Ef::ENSNARE);
    }
}

fn ensnare_channeling_cm(scepter_bkb: bool) {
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
    s.wait_until(secs(0.5), "CM channels Freezing Field", |s| {
        s.view(cm).channel.is_some()
    });
    s.hero(naga).cast_on(Ab::ENSNARE, cm).until_cast();
    s.wait_status(cm, Sf::ROOTED);
    assert!(s.view(cm).channel.is_some());
    if scepter_bkb {
        s.expect_status(cm, Sf::DEBUFF_IMMUNE);
        s.expect_status(cm, Sf::BROKEN);
        s.expect_no_status(cm, Sf::STUNNED);
    }
}

#[test]
fn naga_siren_ensnare_roots_a_channeler_and_keeps_the_channel() {
    ensnare_channeling_cm(false);
}

#[test]
fn naga_siren_scepter_net_roots_a_bkb_channeler_and_keeps_the_channel() {
    ensnare_channeling_cm(true);
}

#[test]
fn naga_siren_reel_in_rejects_foreign_nets_and_stops_pull_at_terrain() {
    let (mut s, [naga, foe, ally]) = TestServer::arena([
        rad(HeroId::NAGA_SIREN, 10, &[(Ab::ENSNARE, 1)]),
        Seat::dire(HeroId::PUDGE).east(450),
        rad(HeroId::NAGA_SIREN, 10, &[(Ab::ENSNARE, 1)]).offset(0, 100),
    ])
    .passive()
    .build();

    s.hero(ally).cast_on(Ab::ENSNARE, foe).until_cast();
    s.wait_status(foe, Sf::ROOTED);
    let _ = s.hero(naga).try_cast(Ab::REEL_IN);
    s.advance(secs(0.2));
    assert!(s.view(naga).channel.is_none());

    let from = s.view(foe).pos;
    s.plant_tree(ally, from - Vec2::from_ints(70, 0));
    s.hero(naga).cast_on(Ab::ENSNARE, foe).until_cast();
    s.wait_until(
        secs(1.2),
        "own Ensnare attaches alongside foreign net",
        |s| s.view(foe).effect_count(Ef::ENSNARE) >= 2,
    );
    s.hero(naga).cast(Ab::REEL_IN).until_cast();
    s.wait_until(secs(1.2), "Reel In stops at tree obstacle", |s| {
        s.view(naga).channel.is_none()
    });
    assert!(s.view(foe).pos.x > from.x - Fixed::from_int(70));
}

#[test]
fn naga_siren_reel_in_stops_when_its_target_is_banished() {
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
    assert!(s.view(naga).channel.is_some());

    s.hero(od)
        .cast_on(Ab::ASTRAL_IMPRISONMENT, foe)
        .until_cast();
    s.expect_status(foe, Sf::OUT_OF_GAME);
    s.wait_until(secs(0.3), "Reel In ends when target is banished", |s| {
        s.view(naga).channel.is_none()
    });
}

#[test]
fn naga_song_of_the_siren_keeps_in_range_enemies_asleep_during_aura_linger() {
    let (mut s, [naga, axe]) = TestServer::arena([
        Seat::rad(HeroId::NAGA_SIREN)
            .level(18)
            .max_abilities()
            .refresh(),
        Seat::dire(HeroId::AXE).east(320),
    ])
    .build();
    s.hero(naga)
        .cast(Ab::SONG_OF_THE_SIREN)
        .until_effect(axe, Ef::SONG_OF_THE_SIREN);
    s.expect_effect(naga, Ef::SONG_OF_THE_SIREN_AURA);
    s.wait_effect_end(naga, Ef::SONG_OF_THE_SIREN_AURA);
    s.expect_effect(axe, Ef::SONG_OF_THE_SIREN);
    s.advance(secs(0.45));
    s.expect_no_effect(axe, Ef::SONG_OF_THE_SIREN);
}

#[test]
fn enemy_owned_naga_illusions_proc_rip_tide_and_surviving_illusions_keep_eelskin() {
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
        .root_self(secs(20.0))
        .disarm_self(secs(20.0))
        .at(arena_east(300));
    s.hero(sd).cast_on(Ab::DISRUPTION, naga).until_cast();
    s.wait_until(secs(4.0), "Disruption spawns Radiant Naga illusions", |s| {
        s.illusions_on_team(sd, Team::Radiant).len() >= 2
    });
    let illus = s.illusions_on_team(sd, Team::Radiant);
    let evasion = s.unit_view(illus[0]).evasion;
    let mark = s.checkpoint();
    for &ill in &illus {
        s.unit(ill).attack(naga);
    }
    s.advance(secs(5.0));
    let dmg = s.ability_damage_since(sd, mark, Ab::RIP_TIDE, naga);
    assert!(dmg > 0 && evasion > Fixed::ZERO);
}

#[test]
fn song_of_the_siren_does_not_sleep_roshan() {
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
    s.advance(secs(1.0));
    let rosh = s.require_unit(naga, |u| u.kind == UnitKind::Roshan);
    s.expect_no_effect(rosh, Ef::SONG_OF_THE_SIREN);
}
