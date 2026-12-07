//! Black-box causal end-to-end tests for Enigma (`npc_dota_hero_enigma`, Dota 7.42a).

use bota_proto::{
    AbilityId, EffectId, HeroId, Inflictor, ItemId, Order, StatusFlags, TalentSlot, Team, UnitKind,
    Vec2,
};
use bota_testkit::{
    ARENA_WEST, ScenarioBuilder, SeatSpec, TestServer, arena_east, arena_offset, ms, secs,
};

#[test]
fn enigma_malefice_procs_dispel_bkb_linkens_lotus_shard_and_l25() {
    let (mut s, [enigma, foe]) = TestServer::arena_duel(HeroId::ENIGMA, HeroId::PUDGE);
    s.hero(enigma)
        .level(25)
        .skills(&[(AbilityId::MALEFICE, 1), (AbilityId::DEMONIC_CONVERSION, 2)])
        .disarm_self(secs(30.0));
    assert_eq!(s.view(enigma).ability(AbilityId::MALEFICE).range, Some(450));
    s.hero(enigma).skills(&[(AbilityId::MALEFICE, 3)]);
    // Rank-4 Malefice has 600u cast range (casts at 560u without walking).
    s.hero(foe).at(arena_east(560)).disarm_self(secs(30.0));
    let enigma_pos0 = s.view(enigma).pos;

    // 3 Malefice procs (t=0, t=2s, t=4s) of 100 raw Magical -> 73 post-MR on L1 Pudge.
    let mark = s.checkpoint();
    s.hero(enigma)
        .cast_on(AbilityId::MALEFICE, foe)
        .until_damage_on(foe);
    assert_eq!(
        s.view(enigma).pos,
        enigma_pos0,
        "Rank-4 Malefice (600u) casts at 560u without walking"
    );
    assert!(s.view(foe).is_stunned());
    assert_eq!(
        s.events_for(enigma)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::MALEFICE))
            .amounts(),
        vec![73]
    );
    s.advance(secs(4.3));
    assert_eq!(
        s.events_for(enigma)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::MALEFICE))
            .amounts(),
        vec![73, 73, 73]
    );

    // Shard + L25R + BKB: deals 30 Magical through BKB MR without stunning, spawns Eidolon on proc.
    s.hero(enigma).shard().talent(TalentSlot(7)).refresh();
    s.hero(foe).spell_immune(secs(8.0));
    let mark_bkb = s.checkpoint();
    s.hero(enigma)
        .cast_on(AbilityId::MALEFICE, foe)
        .until_damage_on(foe);
    assert_eq!(
        s.events_for(enigma)
            .since(mark_bkb)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::MALEFICE))
            .amounts(),
        vec![30]
    );
    assert!(!s.view(foe).is_stunned());
    assert!(!s.summons_on_team(enigma, Team::Radiant).is_empty());

    // Linken's Sphere blocks Malefice; Lotus Orb reflects it once onto Enigma.
    let (mut s2, [e2, f2]) = TestServer::arena_duel(HeroId::ENIGMA, HeroId::PUDGE);
    s2.hero(e2)
        .level(25)
        .skills(&[(AbilityId::MALEFICE, 4)])
        .disarm_self(secs(20.0));
    s2.hero(f2)
        .at(arena_east(450))
        .items(&[ItemId::LINKENS_SPHERE, ItemId::LOTUS_ORB])
        .disarm_self(secs(20.0));
    let mark_l = s2.checkpoint();
    s2.hero(e2).cast_on(AbilityId::MALEFICE, f2).until_cast();
    s2.advance(ms(300));
    assert_eq!(
        s2.ability_damage_since(e2, mark_l, AbilityId::MALEFICE, f2),
        0
    );
    assert!(!s2.view(f2).has_effect(EffectId::ENIGMA_MALEFICE));

    s2.hero(e2).refresh();
    s2.hero(f2).use_item_on(ItemId::LOTUS_ORB, f2).until_cast();
    let mark_r = s2.checkpoint();
    s2.hero(e2).cast_on(AbilityId::MALEFICE, f2).until_cast();
    s2.advance(ms(300));
    assert_eq!(
        s2.events_for(e2)
            .since(mark_r)
            .damaged(e2)
            .by(Inflictor::Ability(AbilityId::MALEFICE))
            .amounts(),
        vec![62]
    );
    assert!(s2.view(e2).has_effect(EffectId::ENIGMA_MALEFICE));
}

#[test]
fn enigma_demonic_conversion_summons_split_cap_talents_and_reset() {
    let (mut s, [enigma, foe]) = TestServer::arena_duel(HeroId::ENIGMA, HeroId::PUDGE);
    s.hero(enigma)
        .level(25)
        .skills(&[(AbilityId::DEMONIC_CONVERSION, 4)])
        .talent(TalentSlot(1))
        .talent(TalentSlot(4))
        .disarm_self(secs(30.0));
    s.hero(foe)
        .level(25)
        .at(arena_east(350))
        .disarm_self(secs(30.0));

    s.hero(enigma)
        .cast_on(AbilityId::DEMONIC_CONVERSION, ARENA_WEST)
        .until_cast();
    let eidolons = s.summons_on_team(enigma, Team::Radiant);
    assert_eq!(eidolons.len(), 3);
    // L4 Eidolon (48..54, avg 51) + L20L (+25) -> 73..79 (avg 76).
    let first = eidolons[0];
    assert_eq!(s.unit_view(first).attack_damage_min, 48 + 25);
    assert_eq!(s.unit_view(first).attack_damage_max, 54 + 25);

    // 6 landed attacks by the first Eidolon split it -> 4 Eidolons total.
    for &e in &eidolons[1..] {
        s.unit(e).at(arena_east(-600)).disarm_self(secs(20.0));
    }
    s.unit(first).attack(foe);
    s.wait_until(secs(12.0), "Eidolon splits after 6 attacks", |s| {
        s.summons_on_team(enigma, Team::Radiant).len() == 4
    });

    // L25L (+4 Eidolons -> 7/cast) respects per-owner cap of 18, and ResetHero clears all Eidolons.
    s.hero(enigma).talent(TalentSlot(6));
    for _ in 0..4 {
        s.hero(enigma)
            .refresh()
            .cast_on(AbilityId::DEMONIC_CONVERSION, ARENA_WEST)
            .until_cast();
    }
    assert!(s.summons_on_team(enigma, Team::Radiant).len() <= 18);

    s.hero(enigma).reset_hero();
    s.advance(ms(100));
    assert!(s.summons_on_team(enigma, Team::Radiant).is_empty());
}

#[test]
fn enigma_midnight_pulse_current_hp_dot_bkb_and_l20_radius() {
    let (mut s, [enigma, foe]) = TestServer::arena_duel(HeroId::ENIGMA, HeroId::PUDGE);
    s.hero(enigma)
        .level(20)
        .skills(&[(AbilityId::MIDNIGHT_PULSE, 4)])
        .disarm_self(secs(20.0));
    s.hero(foe)
        .at(arena_east(300))
        .spell_immune(secs(10.0))
        .disarm_self(secs(20.0));

    let mark = s.checkpoint();
    s.hero(enigma)
        .cast_on(AbilityId::MIDNIGHT_PULSE, arena_east(300))
        .until_damage_on(foe);
    assert_eq!(
        s.events_for(enigma)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::MIDNIGHT_PULSE))
            .amounts()[0],
        14
    );

    // L20R (+200 Midnight Pulse radius -> 800) hits foe at 720u from center (420u west of Enigma).
    let (mut s2, [e2, f2]) = TestServer::arena_duel(HeroId::ENIGMA, HeroId::PUDGE);
    s2.hero(e2)
        .level(20)
        .skills(&[(AbilityId::MIDNIGHT_PULSE, 4)])
        .talent(TalentSlot(5))
        .disarm_self(secs(15.0));
    s2.hero(f2).at(arena_east(300)).disarm_self(secs(15.0));
    let mark2 = s2.checkpoint();
    s2.hero(e2)
        .cast_on(AbilityId::MIDNIGHT_PULSE, arena_east(-420))
        .until_damage_on(f2);
    assert!(s2.ability_damage_since(e2, mark2, AbilityId::MIDNIGHT_PULSE, f2) > 0);
}

#[test]
fn enigma_event_horizon_innate_moving_away_slow_break_and_l15_radius() {
    let (mut s, [enigma, foe]) = TestServer::arena_duel(HeroId::ENIGMA, HeroId::PUDGE);
    // Dry mid-lane ground far from Wandering Waters streams so move_speed is pure 280 -> 224.
    let dry = Vec2::from_ints(7200, 7200);
    s.hero(enigma).level(15).at(dry).disarm_self(secs(20.0));
    s.hero(foe)
        .at(dry + Vec2::from_ints(350, 0))
        .disarm_self(secs(20.0));
    let ms_base = 280;

    // Facing AWAY from Enigma (+X) -> slowed 20% at L15 (280 -> 224).
    s.hero(foe).face_toward(dry + Vec2::from_ints(900, 0));
    s.advance(ms(150));
    assert_eq!(s.view(foe).move_speed.to_int(), 224);

    // Facing TOWARD Enigma (-X) -> slow clears after 0.5s linger.
    s.hero(foe).face_toward(dry);
    s.advance(secs(0.7));
    assert_eq!(s.view(foe).move_speed.to_int(), ms_base);

    // L15L (+100 Event Horizon radius -> 700) reaches foe at 660u.
    s.hero(foe)
        .at(dry + Vec2::from_ints(660, 0))
        .face_toward(dry + Vec2::from_ints(1200, 0));
    s.advance(ms(150));
    assert_eq!(s.view(foe).move_speed.to_int(), ms_base);
    s.hero(enigma).talent(TalentSlot(2));
    s.advance(ms(150));
    assert_eq!(s.view(foe).move_speed.to_int(), 224);

    // Break disables Event Horizon even when facing away (also on dry ground).
    let (mut s2, [e2, sd]) = TestServer::arena_duel(HeroId::ENIGMA, HeroId::SHADOW_DEMON);
    s2.hero(e2).level(15).at(dry).disarm_self(secs(20.0));
    s2.hero(sd)
        .level(6)
        .at(dry + Vec2::from_ints(350, 0))
        .skills(&[(AbilityId::DEMONIC_PURGE, 1)])
        .scepter()
        .disarm_self(secs(20.0));
    let sd_base = s2.view(sd).move_speed.to_int();
    s2.hero(sd)
        .cast_on(AbilityId::DEMONIC_PURGE, e2)
        .until_cast();
    s2.wait_for_status(e2, StatusFlags::BROKEN, secs(2.0));
    s2.hero(sd).face_toward(dry + Vec2::from_ints(900, 0));
    s2.advance(secs(0.7));
    assert_eq!(s2.view(sd).move_speed.to_int(), sd_base);
}

#[test]
fn enigma_black_hole_channel_bkb_piercing_pull_pure_dot_scepter_l10_and_cancel() {
    let (mut s, [enigma, foe]) = TestServer::arena_duel(HeroId::ENIGMA, HeroId::PUDGE);
    s.hero(enigma)
        .level(25)
        .skills(&[(AbilityId::BLACK_HOLE, 3)])
        .talent(TalentSlot(0))
        .scepter()
        .disarm_self(secs(20.0));
    s.hero(foe)
        .at(arena_east(220))
        .spell_immune(secs(10.0))
        .disarm_self(secs(20.0));

    let center = arena_east(120);
    let dist0 = s.view(foe).pos.distance_squared(center);
    let mark = s.checkpoint();
    s.hero(enigma).cast_on(AbilityId::BLACK_HOLE, center);
    s.advance(secs(1.3));

    assert!(s.view(foe).is_stunned(), "Black Hole pierces BKB");
    assert!(s.events_for(enigma).since(mark).damaged(foe).total() > 0);
    assert!(s.view(foe).pos.distance_squared(center) < dist0);

    // Cancelling channel immediately releases Black Hole stun.
    s.hero(enigma).stop();
    s.advance(ms(100));
    assert!(!s.view(foe).is_stunned());
}

#[test]
fn enigma_demonic_summoning_spends_flat_health_and_adds_current_health_to_eidolons() {
    for (rank, cost) in [(1u8, 75i32), (2, 100), (3, 125), (4, 150)] {
        let (mut s, [enigma, foe]) = TestServer::arena_duel(HeroId::ENIGMA, HeroId::PUDGE);
        s.hero(enigma)
            .level(7)
            .skills(&[(AbilityId::DEMONIC_CONVERSION, rank)]);
        s.hero(foe).at(arena_east(900));
        let hp_before = s.view(enigma).hp;
        s.hero(enigma)
            .cast_on(AbilityId::DEMONIC_CONVERSION, ARENA_WEST)
            .until_cast();
        let hp_after = s.view(enigma).hp;
        assert!((hp_before - hp_after - cost).abs() <= 2);

        let expected = 180 + (i32::from(rank) - 1) * 20 + (hp_before - cost) * 3 / 100;
        let summons = s.summons_on_team(enigma, Team::Radiant);
        assert_eq!(summons.len(), 3);
        for eid in summons {
            assert!((s.unit_view(eid).max_hp - expected).abs() <= 1);
        }
    }
}

#[test]
fn enigma_malefice_shard_spawns_eidolons_only_on_enemy_heroes() {
    let (mut s, [enigma, foe]) = TestServer::arena_duel(HeroId::ENIGMA, HeroId::PUDGE);
    s.hero(enigma)
        .level(7)
        .skills(&[(AbilityId::MALEFICE, 1), (AbilityId::DEMONIC_CONVERSION, 1)])
        .shard();
    s.hero(foe).at(arena_east(200)).disarm_self(secs(10.0));
    let creep = s.spawn_demo_melee_creep(enigma, Team::Dire, arena_offset(150, 50));

    s.hero(enigma)
        .cast_on(AbilityId::MALEFICE, creep)
        .until_cast();
    s.advance(ms(200));
    assert!(s.unit_view(creep).is_stunned());
    assert!(s.summons_on_team(enigma, Team::Radiant).is_empty());

    s.hero(enigma)
        .refresh()
        .cast_on(AbilityId::MALEFICE, foe)
        .until_cast();
    s.advance(ms(200));
    assert_eq!(s.summons_on_team(enigma, Team::Radiant).len(), 1);
}

#[test]
fn enigma_black_hole_lands_inner_and_scepter_outer_victims_on_release() {
    for (dx, has_scepter, gains_immunity) in
        [(220, false, false), (800, true, false), (800, true, true)]
    {
        let (mut s, [enigma, foe]) = TestServer::arena_duel(HeroId::ENIGMA, HeroId::PUDGE);
        s.hero(enigma)
            .level(11)
            .skills(&[(AbilityId::BLACK_HOLE, 2)])
            .disarm_self(secs(15.0));
        if has_scepter {
            s.hero(enigma).scepter();
        }
        s.hero(foe).at(arena_east(dx)).disarm_self(secs(15.0));
        let before = s.view(foe).pos;

        s.hero(enigma)
            .cast_on(AbilityId::BLACK_HOLE, ARENA_WEST)
            .until_cast();
        s.advance(secs(0.5));
        assert!(
            s.view(foe).pos.x < before.x,
            "Black Hole pulls victim inward"
        );

        if gains_immunity {
            s.hero(foe).spell_immune(secs(5.0));
            s.advance(ms(200));
            let pos_bkb = s.view(foe).pos;
            s.advance(ms(400));
            assert_eq!(
                s.view(foe).pos,
                pos_bkb,
                "Scepter outer pull stops under BKB"
            );
        } else {
            s.hero(enigma).stop();
            s.advance(ms(100));
            assert!(!s.view(foe).is_stunned());
        }
    }
}

#[test]
fn enigma_black_hole_level_two_deals_all_135_damage_per_second() {
    let (mut s, [enigma, foe]) = TestServer::arena_duel(HeroId::ENIGMA, HeroId::PUDGE);
    s.hero(enigma)
        .level(11)
        .skills(&[(AbilityId::BLACK_HOLE, 2)])
        .disarm_self(secs(10.0));
    s.hero(foe).at(arena_east(100)).disarm_self(secs(10.0));

    let mark = s.checkpoint();
    s.hero(enigma)
        .cast_on(AbilityId::BLACK_HOLE, ARENA_WEST)
        .until_cast();
    s.advance(secs(1.0));
    let dmg = s.ability_damage_since(enigma, mark, AbilityId::BLACK_HOLE, foe);
    assert!(
        (130..=145).contains(&dmg),
        "L2 Black Hole must deal ~135 Pure DPS over 1s, got {dmg}"
    );
}

#[test]
fn enigma_midnight_pulse_overlap_deals_damage_once_per_interval() {
    let (mut s, [enigma, foe]) = TestServer::arena_duel(HeroId::ENIGMA, HeroId::PUDGE);
    s.hero(enigma)
        .level(7)
        .skills(&[(AbilityId::MIDNIGHT_PULSE, 1)])
        .disarm_self(secs(10.0));
    s.hero(foe).at(arena_east(300)).disarm_self(secs(10.0));

    s.hero(enigma)
        .cast_on(AbilityId::MIDNIGHT_PULSE, ARENA_WEST)
        .until_cast();
    s.advance(ms(230));
    s.hero(enigma)
        .refresh()
        .cast_on(AbilityId::MIDNIGHT_PULSE, ARENA_WEST)
        .until_cast();
    let mark = s.checkpoint();
    s.advance(secs(1.05));
    // Two overlapping zones should tick at most once per 0.5s interval (~2 hits in 1.05s, never 4).
    let hits = s
        .events_for(enigma)
        .since(mark)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::MIDNIGHT_PULSE))
        .count();
    assert!(
        hits <= 2,
        "overlapping Midnight Pulses must share damage interval (got {hits} hits in 1.05s)"
    );
}

#[test]
fn enigma_event_horizon_uses_an_85_degree_cone() {
    let (mut s, [enigma, foe]) = TestServer::arena_duel(HeroId::ENIGMA, HeroId::PUDGE);
    let dry = Vec2::from_ints(8000, 5600);
    s.hero(enigma).at(dry).disarm_self(secs(15.0));
    let fpos = dry + Vec2::from_ints(350, 0);
    s.hero(foe).at(fpos).disarm_self(secs(15.0));

    // 86 degrees off +X (outside 85-degree cone): turn all the way via MoveDirection then pin position.
    s.hero(foe).order(Order::MoveDirection {
        toward: fpos + Vec2::from_ints(70, 1000),
    });
    s.advance(secs(0.7));
    s.hero(foe).at(fpos);
    s.advance(secs(0.6));
    assert!(!s.view(foe).has_effect(EffectId::ENIGMA_EVENT_HORIZON));

    // 84 degrees off +X (inside 85-degree cone): Event Horizon slows.
    s.hero(foe).order(Order::MoveDirection {
        toward: fpos + Vec2::from_ints(105, 1000),
    });
    s.advance(ms(250));
    s.hero(foe).at(fpos);
    s.advance(ms(150));
    assert!(s.view(foe).has_effect(EffectId::ENIGMA_EVENT_HORIZON));
}

#[test]
fn black_hole_damages_roshan_without_pulling_him() {
    let (mut s, [enigma, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::ENIGMA)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::BLACK_HOLE, 3),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(2500)),
        ])
        .build();
    s.hero(enigma).disarm_self(secs(15.0));
    s.hero(foe).at(arena_east(2500));

    let roshan_view = s
        .spectator()
        .current()
        .expect("spectator view")
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Roshan)
        .expect("Roshan must be present in match")
        .clone();
    let roshan_pos = roshan_view.pos;
    let roshan_id = roshan_view.id;
    let center = roshan_pos - Vec2::from_ints(150, 0);
    s.hero(enigma).at(center);
    let hp0 = roshan_view.hp;

    s.hero(enigma).cast_on(AbilityId::BLACK_HOLE, center);
    s.advance(secs(1.4));
    let after = s
        .spectator()
        .current()
        .expect("spectator view")
        .unit(roshan_id)
        .expect("Roshan still alive");
    assert!(after.hp < hp0, "Black Hole damages Roshan");
    assert_eq!(after.pos, roshan_pos, "Black Hole does not pull Roshan");
}

#[test]
fn eidolons_only_count_landed_attacks_on_eligible_enemies() {
    let (mut s, [enigma, foe]) = TestServer::arena_duel(HeroId::ENIGMA, HeroId::PUDGE);
    s.hero(enigma)
        .level(7)
        .skills(&[(AbilityId::DEMONIC_CONVERSION, 1)])
        .disarm_self(secs(30.0));
    s.hero(foe).at(arena_east(2500));

    // Find enemy Dire tower and place 1 Eidolon to attack it 7 times: must NOT split!
    let tower = s
        .view_of(enigma)
        .units
        .iter()
        .filter(|u| u.team == Team::Dire && u.kind == UnitKind::Tower)
        .min_by_key(|u| (u.pos - ARENA_WEST).length_squared())
        .expect("Dire tower")
        .clone();
    let tower_h = s.unit_handle(enigma, tower.id);
    s.hero(enigma).at(tower.pos - Vec2::from_ints(450, 0));
    s.hero(enigma)
        .cast_on(
            AbilityId::DEMONIC_CONVERSION,
            tower.pos - Vec2::from_ints(450, 0),
        )
        .until_cast();
    let eidolons = s.summons_on_team(enigma, Team::Radiant);
    assert_eq!(eidolons.len(), 3);
    let first = eidolons[0];
    for &e in &eidolons[1..] {
        s.unit(e).at(ARENA_WEST).disarm_self(secs(30.0));
    }
    // Disarm the Dire tower via hero-targeted Cheat::Control so the Eidolon lands 7+ attacks safely.
    let mark = s.checkpoint();
    s.hero(enigma)
        .control(tower_h, bota_proto::ControlKind::Disarm, secs(20.0));
    s.unit(first)
        .at(tower.pos - Vec2::from_ints(380, 0))
        .attack(tower_h);
    s.wait_until(secs(12.0), "Eidolon lands 7 attacks on Dire tower", |s| {
        s.events_for(enigma)
            .since(mark)
            .damaged_unit(tower.id)
            .by_source(first.id())
            .count()
            >= 7
    });
    assert_eq!(
        s.summons_on_team(enigma, Team::Radiant).len(),
        3,
        "attacking a tower must never split Eidolons"
    );
}

#[test]
fn malefice_stun_landing_under_avatar_takes_hold_when_avatar_ends() {
    let (mut s, [enigma, foe]) = TestServer::arena_duel(HeroId::ENIGMA, HeroId::PUDGE);
    s.hero(enigma)
        .level(1)
        .skills(&[(AbilityId::MALEFICE, 1)])
        .disarm_self(secs(10.0));
    s.hero(foe).at(arena_east(450)).disarm_self(secs(10.0));

    // Face foe first so 0.3s Malefice cast point completes before 0.37s Avatar ends.
    s.hero(enigma).face_toward(foe);
    s.hero(foe).spell_immune(ms(370));
    let mark = s.checkpoint();
    s.hero(enigma)
        .cast_on(AbilityId::MALEFICE, foe)
        .until_damage_on(foe);
    assert_eq!(
        s.events_for(enigma)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::MALEFICE))
            .amounts(),
        vec![17]
    );
    assert!(s.view(foe).is_debuff_immune());
    assert!(!s.view(foe).is_stunned());

    s.wait_until(
        secs(0.5),
        "dormant Malefice stun resumes after Avatar",
        |s| !s.view(foe).is_debuff_immune() && s.view(foe).is_stunned(),
    );
    s.wait_for_status_end(foe, StatusFlags::STUNNED, secs(0.5));
}

#[test]
fn enigma_malefice_shard_summons_an_eidolon_when_afflicted_hero_dies() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [enigma, axe]) = TestServer::arena_duel_at(HeroId::ENIGMA, HeroId::AXE, 250);
    s.hero(enigma)
        .learn(AbilityId::MALEFICE, 1)
        .shard()
        .cast_on(AbilityId::MALEFICE, axe);
    s.wait_until(secs(1.0), "first Shard Eidolon spawns", |s| {
        !s.summons_of(enigma).is_empty()
    });
    assert!(s.view(axe).has_effect(EffectId::ENIGMA_MALEFICE));
    let before = s.summons_of(enigma).len();
    s.hero(enigma).destroy(axe);
    s.advance(ms(70));
    assert_eq!(s.summons_of(enigma).len(), before + 1);
}

#[test]
fn enigma_eidolon_child_inherits_its_parents_ordered_attack_target() {
    use bota_proto::AbilityId;
    use bota_proto::ControlKind;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::ModifierSpec;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [enigma, axe, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ENIGMA)
                .at(ARENA_WEST)
                .learn(AbilityId::DEMONIC_CONVERSION, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(2000, 0)),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(2200, 0)),
        ])
        .build();
    s.hero(enigma)
        .cast_on(
            AbilityId::DEMONIC_CONVERSION,
            ARENA_WEST + Vec2::from_ints(110, 0),
        )
        .until_cast_within(secs(1.0));
    s.advance(secs(0.5));
    let originals = s.find_units(enigma, |u| {
        u.team == Team::Radiant
            && u.kind == UnitKind::Summon
            && u.effects
                .iter()
                .any(|e| e.inflictor == Some(Inflictor::Ability(AbilityId::DEMONIC_CONVERSION)))
    });
    assert_eq!(originals.len(), 3);
    for &idle in &originals[1..] {
        s.hero(enigma)
            .control(idle, ControlKind::Disarm, secs(10.0));
    }
    let parent = originals[0];
    s.hero(enigma).apply_modifier(
        parent,
        ModifierSpec {
            attack_speed: 500,
            ..ModifierSpec::NOMINAL
        },
        secs(10.0),
    );
    s.disarm_all(&[enigma, axe, sven], secs(15.0));
    let at = s.unit_view(parent).pos;
    s.hero(axe).at(at + Vec2::from_ints(100, 130));
    s.hero(sven).at(at + Vec2::from_ints(290, 75));
    s.unit(parent).attack(sven);
    let orig_ids: Vec<_> = originals.iter().map(|u| u.id()).collect();
    s.wait_until(secs(5.0), "parent Eidolon splits", |srv| {
        srv.find_unit(enigma, |u| {
            u.team == Team::Radiant
                && u.kind == UnitKind::Summon
                && !orig_ids.contains(&u.id)
                && u.effects
                    .iter()
                    .any(|e| e.inflictor == Some(Inflictor::Ability(AbilityId::DEMONIC_CONVERSION)))
        })
        .is_some()
    });
    let child = s.require_unit(enigma, |u| {
        u.team == Team::Radiant
            && u.kind == UnitKind::Summon
            && !orig_ids.contains(&u.id)
            && u.effects
                .iter()
                .any(|e| e.inflictor == Some(Inflictor::Ability(AbilityId::DEMONIC_CONVERSION)))
    });
    let mark = s.checkpoint();
    s.wait_until(secs(3.0), "child Eidolon attacks", |srv| {
        srv.events_for(enigma).since(mark).all().any(|e| {
            matches!(
                e.kind,
                EventKind::Damaged { source: Some(src), inflictor: None, .. } if src == child.id()
            )
        })
    });
    let victim = s
        .events_for(enigma)
        .since(mark)
        .all()
        .find_map(|e| match e.kind {
            EventKind::Damaged {
                source: Some(src),
                target,
                inflictor: None,
                ..
            } if src == child.id() => Some(target),
            _ => None,
        });
    assert_eq!(victim, s.entity_of(enigma, sven));
}

#[test]
fn enigma_eidolon_l4_stats_and_splits_while_enigma_dead() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    let (mut s, [enigma, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::ENIGMA)
                .at(ARENA)
                .level(15)
                .learn(Ab::DEMONIC_CONVERSION, 4),
            SeatSpec::dire(HeroId::AXE)
                .at(arena_east(250))
                .item("item_heart")
                .item("item_heart"),
        ])
        .build();
    s.hero(enigma)
        .cast_on(Ab::DEMONIC_CONVERSION, arena_east(120))
        .until_cast();
    s.advance(ms(100));
    let eidolons = s.find_units(enigma, |u| {
        u.team == Team::Radiant && u.kind == UnitKind::Summon
    });
    assert_eq!(eidolons.len(), 3);
    let e0 = s.unit_view(eidolons[0]);
    assert!((e0.magic_resist_bp() - 6000).abs() <= 50, "Eidolon 60% MR");
    assert_eq!(e0.armor, Fixed::from_int(5));
    assert!(
        (e0.hp_regen - Fixed::from_int(4)).abs() < Fixed::from_ratio(1, 100),
        "L4 Eidolon hp_regen ~4.0, got {:?}",
        e0.hp_regen
    );
    assert_eq!((e0.attack_damage_min, e0.attack_damage_max), (48, 54));
    assert_eq!(e0.attack_point, 200);

    for &other in &eidolons[1..] {
        s.unit(other).move_to(arena_east(-1200));
    }
    s.hero(enigma).suicide();
    s.advance(ms(100));
    assert!(s.player(enigma).respawn_left > 0);
    s.unit(eidolons[0]).attack(axe);
    s.wait_until(
        secs(12.0),
        "Eidolon splits on 6th attack while Enigma is dead",
        |s| {
            s.player(enigma).respawn_left > 0
                && s.view_of(enigma)
                    .units()
                    .filter(|u| u.team == Team::Radiant && u.kind == UnitKind::Summon)
                    .count()
                    == 4
        },
    );
}
