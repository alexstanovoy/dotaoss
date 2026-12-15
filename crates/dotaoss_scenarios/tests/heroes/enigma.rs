//! Black-box causal end-to-end tests for Enigma (`npc_dota_hero_enigma`, Dota 7.42a).

use dotaoss_proto::{
    AbilityId as Ab, ControlKind, EffectId as Ef, EventKind, Fixed, HeroId, Inflictor, ItemId,
    ModifierSpec, StatusFlags, TalentSlot, Team, UnitKind, Vec2,
};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, arena_east, arena_offset,
};

fn enigma_duel(
    lvl: u8,
    skills: &[(Ab, u8)],
    foe: HeroId,
    dx: i32,
) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(HeroId::ENIGMA).level(lvl).skills(skills),
        Seat::dire(foe).east(dx),
    ])
    .facing_each_other()
    .passive()
    .build()
}

#[test]
fn enigma_malefice_procs_bkb_shard_and_l25() {
    let (mut s, [enigma, foe]) = enigma_duel(
        25,
        &[(Ab::MALEFICE, 1), (Ab::DEMONIC_CONVERSION, 2)],
        HeroId::PUDGE,
        560,
    );
    assert_eq!(s.view(enigma).ability_range(Ab::MALEFICE), 450);
    s.hero(enigma).skills(&[(Ab::MALEFICE, 3)]);
    let pos0 = s.view(enigma).pos;

    // 3 Malefice procs (t=0, 2s, 4s) of 100 raw Magical -> 73 post-MR on L1 Pudge; rank-4 600u range casts at 560u.
    let mark = s.checkpoint();
    s.hero(enigma)
        .cast_on(Ab::MALEFICE, foe)
        .until_damage_on(foe);
    assert_eq!(s.view(enigma).pos, pos0);
    assert!(s.view(foe).is_stunned());
    let hits = |s: &TestServer, m| {
        s.events_for(enigma)
            .since(m)
            .damaged(foe)
            .by_ability(Ab::MALEFICE)
            .amounts()
    };
    assert_eq!(hits(&s, mark), vec![73]);
    s.advance(4.3.s());
    assert_eq!(hits(&s, mark), vec![73, 73, 73]);

    // Shard + L25R + BKB: deals 30 Magical through BKB MR without stunning, spawns Eidolon on proc.
    s.hero(enigma).shard().talent(TalentSlot(7)).refresh();
    s.hero(foe).spell_immune(8.s());
    let mark_bkb = s.checkpoint();
    s.hero(enigma)
        .cast_on(Ab::MALEFICE, foe)
        .until_damage_on(foe);
    assert_eq!(hits(&s, mark_bkb), vec![30]);
    assert!(!s.view(foe).is_stunned() && !s.summons_of(enigma).is_empty());
}

#[test]
fn enigma_malefice_blocked_by_linkens_and_reflected_by_lotus() {
    let (mut s, [enigma, foe]) = enigma_duel(25, &[(Ab::MALEFICE, 4)], HeroId::PUDGE, 450);
    s.hero(foe).item(ItemId::LINKENS_SPHERE);

    let mark_l = s.checkpoint();
    s.hero(enigma).cast_on(Ab::MALEFICE, foe).until_cast();
    s.advance(300.ms());
    s.expect_no_damage(enigma, mark_l, foe);
    s.expect_no_effect(foe, Ef::ENIGMA_MALEFICE);

    s.hero(enigma).refresh();
    s.activate_lotus(foe);
    let dmg = s
        .measure(enigma, |s| {
            s.hero(enigma)
                .cast_on(Ab::MALEFICE, foe)
                .until_effect(enigma, Ef::ENIGMA_MALEFICE);
        })
        .damaged(enigma)
        .by_ability(Ab::MALEFICE)
        .amounts();
    assert_eq!(dmg, vec![62]);
}

#[test]
fn enigma_demonic_conversion_summons_split_cap_talents_and_reset() {
    let (mut s, [enigma, foe]) =
        enigma_duel(25, &[(Ab::DEMONIC_CONVERSION, 4)], HeroId::PUDGE, 350);
    s.hero(enigma).talent(TalentSlot(1)).talent(TalentSlot(4));
    s.hero(foe).level(25);

    s.hero(enigma)
        .cast_on(Ab::DEMONIC_CONVERSION, ARENA_WEST)
        .until_cast();
    let eidolons = s.summons_of(enigma);
    assert_eq!(eidolons.len(), 3);
    // L4 Eidolon (48..54) + L20L (+25) -> 73..79.
    let first = eidolons[0];
    assert_eq!(
        (
            s.unit_view(first).attack_damage_min,
            s.unit_view(first).attack_damage_max
        ),
        (48 + 25, 54 + 25)
    );

    // 6 landed attacks by first Eidolon split it -> 4 Eidolons total.
    for &e in &eidolons[1..] {
        s.unit(e).at(arena_east(-600)).disarm_self(20.s());
    }
    s.unit(first).attack(foe);
    s.wait_until(12.s(), "Eidolon splits after 6 attacks", |s| {
        s.summons_of(enigma).len() == 4
    });

    // L25L (+4 Eidolons -> 7/cast) respects per-owner cap of 18; ResetHero clears all Eidolons.
    s.hero(enigma).talent(TalentSlot(6));
    for _ in 0..4 {
        s.hero(enigma)
            .refresh()
            .cast_on(Ab::DEMONIC_CONVERSION, ARENA_WEST)
            .until_cast();
    }
    assert!(s.summons_of(enigma).len() <= 18);

    s.hero(enigma).reset_hero();
    s.wait_until(1.s(), "ResetHero clears Eidolons", |s| {
        s.summons_of(enigma).is_empty()
    });
}

#[test]
fn enigma_midnight_pulse_current_hp_dot_bkb_and_l20_radius() {
    let (mut s, [enigma, foe]) = enigma_duel(20, &[(Ab::MIDNIGHT_PULSE, 4)], HeroId::PUDGE, 300);
    s.hero(foe).spell_immune(10.s());
    let hit = s
        .hero(enigma)
        .cast_on(Ab::MIDNIGHT_PULSE, arena_east(300))
        .until_hit_on(foe);
    assert_eq!(
        hit.events()
            .damaged(foe)
            .by_ability(Ab::MIDNIGHT_PULSE)
            .amounts()[0],
        14
    );

    // L20R (+200 radius -> 800) hits foe at 720u from center (420u west of Enigma).
    let (mut s2, [e2, f2]) = enigma_duel(20, &[(Ab::MIDNIGHT_PULSE, 4)], HeroId::PUDGE, 300);
    s2.hero(e2).talent(TalentSlot(5));
    let hit2 = s2
        .hero(e2)
        .cast_on(Ab::MIDNIGHT_PULSE, arena_east(-420))
        .until_hit_on(f2);
    assert!(hit2.damage_on(f2) > 0);
}

#[test]
fn enigma_event_horizon_innate_moving_away_slow_break_and_l15_radius() {
    // Dry mid-lane ground far from Wandering Waters streams so move_speed is pure 280 -> 224.
    let dry = Vec2::from_ints(7200, 7200);
    let (mut s, [enigma, foe]) = TestServer::arena([
        Seat::rad(HeroId::ENIGMA).level(15).at(dry),
        Seat::dire(HeroId::PUDGE).at(dry + Vec2::from_ints(350, 0)),
    ])
    .passive()
    .build();

    // Facing AWAY from Enigma (+X) -> slowed 20% at L15 (280 -> 224); TOWARD -> 280 after 0.5s linger.
    s.hero(foe).face_toward(dry + Vec2::from_ints(900, 0));
    s.advance(150.ms());
    assert_eq!(s.view(foe).move_speed.to_int(), 224);

    s.hero(foe).face_toward(dry);
    s.advance(0.7.s());
    assert_eq!(s.view(foe).move_speed.to_int(), 280);

    // L15L (+100 Event Horizon radius -> 700) reaches foe at 660u.
    s.hero(foe)
        .at(dry + Vec2::from_ints(660, 0))
        .face_toward(dry + Vec2::from_ints(1200, 0));
    s.advance(150.ms());
    assert_eq!(s.view(foe).move_speed.to_int(), 280);
    s.hero(enigma).talent(TalentSlot(2));
    s.advance(150.ms());
    assert_eq!(s.view(foe).move_speed.to_int(), 224);

    // Break disables Event Horizon even when facing away.
    s.hero(enigma).break_passives(5.s());
    s.expect_status(enigma, StatusFlags::BROKEN);
    s.advance(0.7.s());
    assert_eq!(s.view(foe).move_speed.to_int(), 280);
}

#[test]
fn enigma_black_hole_channel_bkb_piercing_pull_pure_dot_scepter_l10_and_cancel() {
    let (mut s, [enigma, foe]) = enigma_duel(25, &[(Ab::BLACK_HOLE, 3)], HeroId::PUDGE, 220);
    s.hero(enigma).talent(TalentSlot(0)).scepter();
    s.hero(foe).spell_immune(10.s());

    let center = arena_east(120);
    let dist0 = s.view(foe).pos.distance_squared(center);
    let dmg = s
        .measure(enigma, |s| {
            s.hero(enigma).cast_on(Ab::BLACK_HOLE, center);
            s.advance(1.3.s());
        })
        .damaged(foe)
        .total();
    assert!(
        s.view(foe).is_stunned() && dmg > 0 && s.view(foe).pos.distance_squared(center) < dist0
    );

    s.hero(enigma).stop();
    s.wait_status_end(foe, StatusFlags::STUNNED);
}

#[test]
fn enigma_demonic_summoning_spends_flat_health_and_adds_current_health_to_eidolons() {
    for (rank, cost) in [(1u8, 75i32), (2, 100), (3, 125), (4, 150)] {
        let (mut s, [enigma, _]) =
            enigma_duel(7, &[(Ab::DEMONIC_CONVERSION, rank)], HeroId::PUDGE, 900);
        let hp_before = s.view(enigma).hp;
        s.hero(enigma)
            .cast_on(Ab::DEMONIC_CONVERSION, ARENA_WEST)
            .until_cast();
        assert_eq!(hp_before - s.view(enigma).hp, cost);

        let expected = 180 + (i32::from(rank) - 1) * 20 + (hp_before - cost) * 3 / 100;
        let summons = s.summons_of(enigma);
        assert_eq!(summons.len(), 3);
        for eid in summons {
            assert_eq!(s.unit_view(eid).max_hp, expected);
        }
    }
}

#[test]
fn enigma_malefice_shard_spawns_eidolons_only_on_enemy_heroes() {
    let (mut s, [enigma, foe]) = enigma_duel(
        7,
        &[(Ab::MALEFICE, 1), (Ab::DEMONIC_CONVERSION, 1)],
        HeroId::PUDGE,
        200,
    );
    s.hero(enigma).shard();
    let creep = s.spawn_demo_melee_creep(enigma, Team::Dire, arena_offset(150, 50));

    s.hero(enigma).cast_on(Ab::MALEFICE, creep).until_cast();
    s.wait_status(creep, StatusFlags::STUNNED);
    assert!(s.summons_of(enigma).is_empty());

    s.hero(enigma)
        .refresh()
        .cast_on(Ab::MALEFICE, foe)
        .until_cast();
    s.wait_until(1.s(), "Shard Eidolon spawns", |s| {
        s.summons_of(enigma).len() == 1
    });
}

#[test]
fn enigma_black_hole_lands_inner_and_scepter_outer_victims_on_release() {
    for (dx, has_scepter, gains_immunity) in
        [(220, false, false), (800, true, false), (800, true, true)]
    {
        let (mut s, [enigma, foe]) = enigma_duel(11, &[(Ab::BLACK_HOLE, 2)], HeroId::PUDGE, dx);
        if has_scepter {
            s.hero(enigma).scepter();
        }
        let before = s.view(foe).pos;
        s.hero(enigma)
            .cast_on(Ab::BLACK_HOLE, ARENA_WEST)
            .until_cast();
        s.advance(0.5.s());
        assert!(s.view(foe).pos.x < before.x);

        if gains_immunity {
            s.hero(foe).spell_immune(5.s());
            s.advance(200.ms());
            let pos_bkb = s.view(foe).pos;
            s.assert_stays(400.ms(), "Scepter outer pull stops under BKB", |s| {
                s.view(foe).pos == pos_bkb
            });
        } else {
            s.hero(enigma).stop();
            s.wait_status_end(foe, StatusFlags::STUNNED);
        }
    }
}

#[test]
fn enigma_black_hole_level_two_deals_all_135_damage_per_second() {
    let (mut s, [enigma, foe]) = enigma_duel(11, &[(Ab::BLACK_HOLE, 2)], HeroId::PUDGE, 100);
    let dmg = s
        .measure(enigma, |s| {
            s.hero(enigma)
                .cast_on(Ab::BLACK_HOLE, ARENA_WEST)
                .until_cast();
            s.advance(1.s());
        })
        .damaged(foe)
        .by_ability(Ab::BLACK_HOLE)
        .total();
    assert_eq!(dmg, 135);
}

#[test]
fn enigma_midnight_pulse_overlap_deals_damage_once_per_interval() {
    let (mut s, [enigma, foe]) = enigma_duel(7, &[(Ab::MIDNIGHT_PULSE, 1)], HeroId::PUDGE, 300);
    s.hero(enigma)
        .cast_on(Ab::MIDNIGHT_PULSE, ARENA_WEST)
        .until_cast();
    s.advance(230.ms());
    s.hero(enigma)
        .refresh()
        .cast_on(Ab::MIDNIGHT_PULSE, ARENA_WEST)
        .until_cast();
    let hits = s
        .measure(enigma, |s| s.advance(1.05.s()))
        .damaged(foe)
        .by_ability(Ab::MIDNIGHT_PULSE)
        .count();
    assert!(hits <= 2, "got {hits} hits in 1.05s");
}

#[test]
fn enigma_event_horizon_uses_an_85_degree_cone() {
    let dry = ARENA_WEST;
    let fpos = dry + Vec2::from_ints(350, 0);
    let (mut s, [_, foe]) = TestServer::arena([
        Seat::rad(HeroId::ENIGMA).at(dry),
        Seat::dire(HeroId::PUDGE).at(fpos),
    ])
    .passive()
    .build();

    // 86 degrees off +X (outside 85-degree cone): no Event Horizon; 84 degrees: slows.
    s.hero(foe).face_toward(fpos + Vec2::from_ints(70, 1000));
    s.advance(0.6.s());
    s.expect_no_effect(foe, Ef::ENIGMA_EVENT_HORIZON);
    s.hero(foe).face_toward(fpos + Vec2::from_ints(105, 1000));
    s.wait_effect(foe, Ef::ENIGMA_EVENT_HORIZON);
}

#[test]
fn black_hole_damages_roshan_without_pulling_him() {
    let (mut s, [enigma, _]) = TestServer::arena([
        Seat::rad(HeroId::ENIGMA)
            .level(18)
            .learn(Ab::BLACK_HOLE, 3)
            .passive(),
        Seat::dire(HeroId::PUDGE).east(2500),
    ])
    .with_spectator()
    .build();

    let roshan = s
        .spectator()
        .current()
        .unwrap()
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Roshan)
        .expect("Roshan present")
        .clone();
    let center = roshan.pos - Vec2::from_ints(150, 0);
    s.hero(enigma).at(center).cast_on(Ab::BLACK_HOLE, center);
    s.advance(1.4.s());
    let after = s.spectator().current().unwrap().unit(roshan.id).unwrap();
    assert!(after.hp < roshan.hp && after.pos == roshan.pos);
}

#[test]
fn eidolons_only_count_landed_attacks_on_eligible_enemies() {
    let (mut s, [enigma, _]) = enigma_duel(7, &[(Ab::DEMONIC_CONVERSION, 1)], HeroId::PUDGE, 2500);
    let tower = s.nearest_tower(enigma, Team::Dire, ARENA_WEST);
    let tower_pos = s.unit_view(tower).pos;
    s.hero(enigma)
        .at(tower_pos - Vec2::from_ints(450, 0))
        .cast_on(Ab::DEMONIC_CONVERSION, tower_pos - Vec2::from_ints(450, 0))
        .until_cast();
    let eidolons = s.summons_of(enigma);
    assert_eq!(eidolons.len(), 3);
    let first = eidolons[0];
    for &e in &eidolons[1..] {
        s.unit(e).at(ARENA_WEST).disarm_self(30.s());
    }
    let mark = s.checkpoint();
    s.hero(enigma).control(tower, ControlKind::Disarm, 20.s());
    s.unit(first)
        .at(tower_pos - Vec2::from_ints(380, 0))
        .attack(tower);
    s.wait_until(12.s(), "Eidolon lands 7 attacks on Dire tower", |s| {
        s.events_for(enigma)
            .since(mark)
            .damaged_unit(tower.id())
            .by_source(first.id())
            .count()
            >= 7
    });
    assert_eq!(
        s.summons_of(enigma).len(),
        3,
        "tower hits must not split Eidolons"
    );
}

#[test]
fn malefice_stun_landing_under_avatar_takes_hold_when_avatar_ends() {
    let (mut s, [enigma, foe]) = TestServer::arena([
        Seat::rad(HeroId::ENIGMA).learn(Ab::MALEFICE, 1),
        Seat::dire(HeroId::PUDGE).east(450),
    ])
    .facing_each_other()
    .passive()
    .build();

    // 0.3s Malefice cast point completes before 0.37s Avatar ends.
    s.hero(foe).spell_immune(370.ms());
    let hit = s.hero(enigma).cast_on(Ab::MALEFICE, foe).until_hit_on(foe);
    assert_eq!(
        hit.events().damaged(foe).by_ability(Ab::MALEFICE).amounts(),
        vec![17]
    );
    assert!(s.view(foe).is_debuff_immune() && !s.view(foe).is_stunned());

    s.wait_until(0.5.s(), "dormant Malefice stun resumes after Avatar", |s| {
        !s.view(foe).is_debuff_immune() && s.view(foe).is_stunned()
    });
    s.wait_for_status_end(foe, StatusFlags::STUNNED, 0.5.s());
}

#[test]
fn enigma_malefice_shard_summons_an_eidolon_when_afflicted_hero_dies() {
    let (mut s, [enigma, axe]) = enigma_duel(1, &[(Ab::MALEFICE, 1)], HeroId::AXE, 250);
    s.hero(enigma).shard().cast_on(Ab::MALEFICE, axe);
    s.wait_until(1.s(), "first Shard Eidolon spawns", |s| {
        !s.summons_of(enigma).is_empty()
    });
    s.expect_effect(axe, Ef::ENIGMA_MALEFICE);
    let before = s.summons_of(enigma).len();
    s.hero(enigma).destroy(axe);
    s.wait_until(1.s(), "death Shard Eidolon spawns", |s| {
        s.summons_of(enigma).len() == before + 1
    });
}

#[test]
fn enigma_eidolon_child_inherits_its_parents_ordered_attack_target() {
    let (mut s, [enigma, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::ENIGMA).learn(Ab::DEMONIC_CONVERSION, 1),
        Seat::dire(HeroId::AXE).east(2000),
        Seat::dire(HeroId::SVEN).east(2200),
    ])
    .passive()
    .build();
    s.hero(enigma)
        .cast_on(Ab::DEMONIC_CONVERSION, arena_east(110))
        .until_cast();
    let originals = s.wait_summons(enigma, Ab::DEMONIC_CONVERSION, 3);
    for &idle in &originals[1..] {
        s.unit(idle).disarm_self(10.s());
    }
    let parent = originals[0];
    s.hero(enigma).apply_modifier(
        parent,
        ModifierSpec {
            attack_speed: 500,
            ..ModifierSpec::NOMINAL
        },
        10.s(),
    );
    let at = s.unit_view(parent).pos;
    s.hero(axe).at(at + Vec2::from_ints(100, 130));
    s.hero(sven).at(at + Vec2::from_ints(290, 75));
    s.unit(parent).attack(sven);
    let orig_ids: Vec<_> = originals.iter().map(|u| u.id()).collect();
    let child = s.wait_spawn(enigma, "parent Eidolon splits", |u| {
        u.team == Team::Radiant
            && u.kind == UnitKind::Summon
            && !orig_ids.contains(&u.id)
            && u.effects
                .iter()
                .any(|e| e.inflictor == Some(Inflictor::Ability(Ab::DEMONIC_CONVERSION)))
    });
    let mark = s.checkpoint();
    s.wait_until(3.s(), "child Eidolon attacks", |s| {
        s.events_for(enigma)
            .since(mark)
            .damaged_any()
            .by_source(child.id())
            .by_attack()
            .any()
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
    let (mut s, [enigma, axe]) = TestServer::arena([
        Seat::rad(HeroId::ENIGMA)
            .level(15)
            .learn(Ab::DEMONIC_CONVERSION, 4),
        Seat::dire(HeroId::AXE).east(250).items([ItemId::HEART; 2]),
    ])
    .build();
    s.hero(enigma)
        .cast_on(Ab::DEMONIC_CONVERSION, arena_east(120))
        .until_cast();
    let eidolons = s.wait_summons(enigma, Ab::DEMONIC_CONVERSION, 3);
    let e0 = s.unit_view(eidolons[0]);
    assert!(e0.magic_resist_bp() == 6000 && e0.armor == Fixed::from_int(5));
    assert_eq!(
        e0.hp_regen,
        Fixed {
            raw: (4 * Fixed::ONE.raw + 29) / 30 * 30
        }
    );
    assert_eq!(
        (e0.attack_damage_min, e0.attack_damage_max, e0.attack_point),
        (48, 54, dotaoss_proto::GameSpan::from_millis(200))
    );

    for &other in &eidolons[1..] {
        s.unit(other).move_to(arena_east(-1200));
    }
    s.hero(enigma).suicide();
    s.wait_death(enigma);
    s.unit(eidolons[0]).attack(axe);
    s.wait_until(12.s(), "Eidolon splits while Enigma is dead", |s| {
        !s.is_alive(enigma) && s.summons_of(enigma).len() == 4
    });
}

#[test]
fn enigma_black_hole_deals_damage_at_1s_intervals() {
    let (mut s, [enigma, axe]) = TestServer::arena([
        Seat::rad(HeroId::ENIGMA)
            .level(18)
            .learn(Ab::BLACK_HOLE, 3)
            .no_auto_attack(),
        Seat::dire(HeroId::AXE).east(220).level(15).no_auto_attack(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    let hp_before = s.observe(axe).hp;
    s.hero(enigma).cast_on(Ab::BLACK_HOLE, arena_east(220));
    // 0.3s cast point + 0.5s channel (< 1.0s first damage pulse): 0 damage yet.
    s.advance(0.8.s());
    (hp_before.clone() - s.observe(axe).hp).assert_eq(0);
    // At 1.5s (0.3s cast point + 1.2s channel): exactly 1 pulse of 180 Pure damage minus regen.
    s.advance(0.7.s());
    (hp_before - s.observe(axe).hp).assert_eq(179);
}

#[test]
fn enigma_black_hole_sets_stunned_silenced_phased() {
    let (mut s, [enigma, axe]) = TestServer::arena([
        Seat::rad(HeroId::ENIGMA)
            .level(18)
            .learn(Ab::BLACK_HOLE, 3)
            .no_auto_attack(),
        Seat::dire(HeroId::AXE).east(220).level(15).no_auto_attack(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(enigma).cast_on(Ab::BLACK_HOLE, arena_east(220));
    s.advance(0.6.s());

    s.observe(axe).stunned.assert_true();
    s.observe(axe).silenced.assert_true();
    s.observe(axe).phased.assert_true();
}

/// Refutes the red case that Event Horizon slows an idle enemy facing Enigma: Dota 7.42a slows by
/// the level-one 6 % only an enemy facing away from him (325 -> 305.5); one facing him keeps 325,
/// as in DotaOSS. The red case asked for a facing the oracle did not keep (the hero faced away).
#[test]
fn event_horizon_leaves_an_idle_enemy_facing_enigma_at_full_speed() {
    use dotaoss_proto::HeroId;
    use dotaoss_proto::fixed;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [_, sven]) = TestServer::arena([
        Seat::rad(HeroId::ENIGMA).at(arena_east(500)).passive(),
        Seat::dire(HeroId::SVEN)
            .at(arena_east(0))
            .facing(arena_east(1000))
            .passive(),
    ])
    .build();
    s.advance(500.ms());
    s.observe(sven).move_speed.assert_eq(fixed!(325));
}

/// The other half of the Event Horizon rule: an idle enemy facing away from Enigma is slowed by 6 %.
#[test]
fn event_horizon_slows_an_idle_enemy_facing_away_from_enigma() {
    use dotaoss_proto::HeroId;
    use dotaoss_proto::fixed;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [_, sven]) = TestServer::arena([
        Seat::rad(HeroId::ENIGMA).at(arena_east(0)).passive(),
        Seat::dire(HeroId::SVEN)
            .at(arena_east(500))
            .facing(arena_east(1000))
            .passive(),
    ])
    .build();
    s.advance(500.ms());
    s.observe(sven).move_speed.assert_eq(fixed!(305.5));
}

/// Demonic Conversion pays HP without a damage event in Dota. The shared health-cost path
/// at `crates/dotaoss_server/src/game/systems/hitting.rs:744` queues the cost as landed damage.
#[test]
fn dotaoss_bug_demonic_conversion_pays_health_without_a_damage_event() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [enigma, _]) = TestServer::arena([
        Seat::rad(HeroId::ENIGMA)
            .learn(Ab::DEMONIC_CONVERSION, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).east(650).passive(),
    ])
    .build();
    let hp = s.observe(enigma).hp;
    let before = s.checkpoint();
    s.hero(enigma)
        .cast_on(Ab::DEMONIC_CONVERSION, arena_east(140))
        .until_cast();
    s.advance(100.ms());
    (hp - s.observe(enigma).hp).assert_gt(0);
    s.observe_damage_since(before, enigma).assert_eq(0);
}
