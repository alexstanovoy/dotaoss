//! Luna (`npc_dota_hero_luna`, Dota 7.42a) black-box causal E2E tests.

use dotaoss_proto::{
    AbilityId as Ab, BarrierKind, DamageKind, EffectId as Ef, EventKind, Fixed, HeroId, Inflictor,
    ItemId, RejectReason, StatusFlags as Sf, TalentSlot, Team, Vec2,
};
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east, arena_offset};

use dotaoss_scenarios::helpers::{ab_amounts, dire, rad, wait_ab_hit};

#[test]
fn lucent_beam_damage_stun_linkens_and_talents() {
    let (mut s, [luna, foe, foe2, foe3]) = TestServer::arena([
        rad(HeroId::LUNA, 25, &[(Ab::LUCENT_BEAM, 4)]),
        Seat::dire(HeroId::PUDGE).east(400),
        Seat::dire(HeroId::SVEN).offset(550, 100),
        Seat::dire(HeroId::SVEN).offset(550, -100),
    ])
    .passive()
    .build();

    assert_eq!(
        s.hero(luna)
            .cast_on(Ab::LUCENT_BEAM, foe)
            .until_hit_on(foe)
            .damaged(foe)
            .by_ability(Ab::LUCENT_BEAM)
            .amounts(),
        [219]
    );
    s.expect_status(foe, Sf::STUNNED);
    s.wait_status_end(foe, Sf::STUNNED);

    // L10L (+0.5s stun -> 1.1s), L15L (+80 damage -> 380 raw), L25L (+2 targets in 500u).
    s.hero(luna)
        .talent(TalentSlot(0))
        .talent(TalentSlot(2))
        .talent(TalentSlot(6))
        .refresh_hero(true, true);
    assert_eq!(
        s.hero(luna)
            .cast_on(Ab::LUCENT_BEAM, foe)
            .until_hit_on(foe)
            .damaged(foe)
            .by_ability(Ab::LUCENT_BEAM)
            .amounts(),
        [278]
    );
    s.expect_status(foe2, Sf::STUNNED);
    s.expect_status(foe3, Sf::STUNNED);
    s.advance(0.7.s());
    s.expect_status(foe, Sf::STUNNED);
    s.wait_status_end(foe, Sf::STUNNED);

    // Linken's Sphere absorbs Lucent Beam at cast.
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    s.measure(luna, |s| {
        s.hero(luna)
            .refresh_hero(true, true)
            .cast_on(Ab::LUCENT_BEAM, foe)
            .until_cast();
        s.wait_until(0.5.s(), "Linken's absorbs Lucent Beam", |s| {
            !s.view(foe).item_ready(ItemId::LINKENS_SPHERE)
        });
    })
    .damaged(foe)
    .by_ability(Ab::LUCENT_BEAM)
    .assert_none();
    s.expect_no_status(foe, Sf::STUNNED);
}

#[test]
fn lunar_orbit_damage_reduction_revolving_collision_shard_and_talents() {
    let (mut s, [luna, foe]) = TestServer::arena([
        rad(HeroId::LUNA, 20, &[(Ab::LUNAR_ORBIT, 4)]),
        Seat::dire(HeroId::PUDGE).east(220),
    ])
    .passive()
    .build();

    let take_200 = |s: &mut TestServer| {
        let hp = s.view(luna).hp;
        s.hero(foe).damage_on(luna, 200, DamageKind::Pure);
        hp - s.view(luna).hp
    };
    let taken_without = take_200(&mut s);

    // Cast L4 Lunar Orbit (20% incoming damage reduction + revolving glaives).
    let foe_hp_before = s.view(foe).hp;
    s.hero(luna)
        .cast(Ab::LUNAR_ORBIT)
        .until_effect(luna, Ef::LUNAR_ORBIT);
    let ms_before_shard = s.view(luna).move_speed;
    assert!(take_200(&mut s) < taken_without - 30);

    s.advance(2.s());
    let orbit_dealt = foe_hp_before - s.view(foe).hp;
    assert!(orbit_dealt > 80);

    // Shard (+10% DR -> 30%, +20% MS) + L15R (+1 glaive) + L20L (+50% speed & collision damage).
    s.hero(luna)
        .shard()
        .talent(TalentSlot(3))
        .talent(TalentSlot(4))
        .refresh_hero(true, true);
    s.hero(foe).refresh_hero(false, true);
    let foe_hp_tal = s.view(foe).hp;
    s.hero(luna).cast(Ab::LUNAR_ORBIT).until_cast();
    assert!(s.view(luna).move_speed > ms_before_shard);
    s.advance(2.05.s());
    assert!(foe_hp_tal - s.view(foe).hp > orbit_dealt);
}

#[test]
fn moon_glaives_bounces_multi_bounce_illusions_break_and_l10_talent() {
    let (mut s, [luna, foe, foe2]) = TestServer::arena([
        rad(HeroId::LUNA, 10, &[(Ab::MOON_GLAIVE, 4)]).held(),
        dire(HeroId::PUDGE, 300, 25, &[]).passive(),
        dire(HeroId::SVEN, 500, 25, &[]).passive(),
    ])
    .build();

    let single_attack = |s: &mut TestServer| -> (Vec<i32>, Vec<i32>) {
        let log = s.measure(luna, |s| {
            s.hero(luna).attack(foe).until_hit().hold();
            s.advance(0.9.s());
        });
        (log.damaged(foe).amounts(), log.damaged(foe2).amounts())
    };
    let (hits1, hits2) = single_attack(&mut s);
    assert!(hits2.len() >= 2 && hits1.len() >= 2);
    let base_ratio = hits2[0] as f64 / hits1[0] as f64;

    // L10R talent (-5% damage reduction per bounce -> 70% retained instead of 65%).
    s.hero(luna).talent(TalentSlot(1));
    let (hits1_tal, hits2_tal) = single_attack(&mut s);
    assert!(hits2_tal[0] as f64 / hits1_tal[0] as f64 > base_ratio);

    // Luna illusion also triggers Moon Glaives on attack.
    let ills = s.spawn_manta_illusions(luna);
    for &u in &ills {
        s.unit(u).hold();
    }
    s.hero(luna).hold();
    s.measure(luna, |s| {
        s.unit(ills[0]).attack(foe).until_hit().hold();
        s.advance(0.9.s());
    })
    .damaged(foe2)
    .assert_any();
    for u in ills {
        s.hero(luna).destroy(u);
    }

    // Break disables Moon Glaives.
    s.hero(luna).disarm_self(0.8.s());
    s.wait_status_end(luna, Sf::DISARMED);
    s.break_passives(luna, 4.s());
    s.hero(luna).hold();
    assert!(single_attack(&mut s).1.is_empty());
}

#[test]
fn lunar_blessing_innate_aura_self_and_ally_damage_night_vision_break_and_l25_talent() {
    let (mut s, [luna, _, ally]) = TestServer::arena([
        Seat::rad(HeroId::LUNA).level(10),
        Seat::dire(HeroId::PUDGE).east(1800),
        Seat::rad(HeroId::SVEN).east(-3000),
    ])
    .day()
    .passive()
    .build();

    // Measure ally base damage during daytime outside aura, then switch to night (global aura).
    s.wait_effect_end(ally, Ef::LUNAR_BLESSING);
    let ally_dmg_base = s.view(ally).attack_damage;
    s.time_of_day(true);
    s.hero(ally).at(arena_east(400)).hold();
    s.wait_effect(ally, Ef::LUNAR_BLESSING);
    s.expect_effect(luna, Ef::LUNAR_BLESSING);

    // At L10: ally gets +10 damage (1/lvl), Luna gets +20 (2/lvl) and 800 + 475 = 1275 night vision.
    assert_eq!(s.view(ally).attack_damage, ally_dmg_base + 10);
    assert_eq!(s.view(luna).vision_radius, Some(Fixed::from_int(1275)));
    assert!(s.view(luna).attack_damage > 0);

    // Level to 25 and learn L25R (+25 ally damage, +50 self damage).
    s.hero(luna).level(25);
    s.advance(0.2.s());
    assert_eq!(s.view(ally).attack_damage, ally_dmg_base + 25);
    let luna_dmg_l25 = s.view(luna).attack_damage;
    s.hero(luna).talent(TalentSlot(7));
    s.advance(0.2.s());
    assert_eq!(s.view(ally).attack_damage, ally_dmg_base + 50);
    assert_eq!(s.view(luna).attack_damage, luna_dmg_l25 + 50);

    // Break disables Lunar Blessing damage and night vision bonus (Luna L25 loses 100 bonus dmg).
    s.break_passives(luna, 4.s());
    s.advance(0.7.s());
    assert_eq!(s.view(ally).attack_damage, ally_dmg_base);
    assert_eq!(s.view(luna).attack_damage, luna_dmg_l25 - 50);
    assert_eq!(s.view(luna).vision_radius, Some(Fixed::from_int(800)));
}

#[test]
fn eclipse_cannot_be_cast_without_lucent_beam() {
    let (mut s, [luna, _]) = TestServer::arena([
        rad(HeroId::LUNA, 18, &[(Ab::ECLIPSE, 3)]),
        Seat::dire(HeroId::PUDGE).east(400),
    ])
    .day()
    .passive()
    .build();
    assert!(!s.is_night());
    s.hero(luna)
        .try_cast(Ab::ECLIPSE)
        .expect_rejected(RejectReason::NotLearned);
}

#[test]
fn eclipse_creates_temporary_night_caps_hits_at_five_and_scepter_persists_after_death() {
    let (mut s, [luna, foe]) = TestServer::arena([
        rad(HeroId::LUNA, 18, &[(Ab::LUCENT_BEAM, 4), (Ab::ECLIPSE, 2)]),
        dire(HeroId::PUDGE, 400, 25, &[]),
    ])
    .day()
    .passive()
    .build();

    let mark = s.checkpoint();
    s.hero(luna).cast(Ab::ECLIPSE).until_cast();
    assert!(s.is_night());
    s.expect_effect(luna, Ef::ECLIPSE);
    s.expect_no_status(foe, Sf::STUNNED);
    s.wait_effect_end(luna, Ef::ECLIPSE);
    assert_eq!(ab_amounts(&s, luna, mark, foe, Ab::ECLIPSE), [203; 5]);
    s.wait_until(6.s(), "temporary night expires after 10s", |s| {
        !s.is_night()
    });

    // L20R (-40s CD: 105s -> 65s) & Scepter ground cast at 1800u persists after Luna dies.
    s.hero(luna)
        .level(20)
        .learn(Ab::ECLIPSE, 1)
        .talent(TalentSlot(5))
        .scepter()
        .refresh_hero(true, true);
    let far_spot = arena_east(1800);
    let c1 = s.spawn_demo_melee_creep(luna, Team::Dire, far_spot);
    let c2 = s.spawn_demo_melee_creep(luna, Team::Dire, far_spot + Vec2::from_ints(50, 0));
    s.hero(luna).cast_on(Ab::ECLIPSE, far_spot).until_cast();
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.view(luna).ability_cooldown_remaining(Ab::ECLIPSE),
        65.s(),
        "L20R reduces L3 Eclipse CD to 65s"
    );
    s.hero(luna).suicide();
    s.wait_death(luna);
    s.wait_gone(c1);
    s.wait_gone(c2);
}

#[test]
fn eclipse_reset_hero_cleans_up_ally_targeted_scepter_eclipse() {
    let (mut s, [luna, foe, ally]) = TestServer::arena([
        rad(HeroId::LUNA, 18, &[(Ab::LUCENT_BEAM, 4), (Ab::ECLIPSE, 2)]).scepter(),
        dire(HeroId::PUDGE, 400, 25, &[]),
        Seat::rad(HeroId::SVEN).east(350),
    ])
    .passive()
    .build();
    let mark = s.checkpoint();
    s.hero(luna)
        .cast_on(Ab::ECLIPSE, ally)
        .until_effect(ally, Ef::ECLIPSE);
    wait_ab_hit(&mut s, luna, mark, foe, Ab::ECLIPSE, 1.s());
    s.hero(luna).reset_hero();
    s.expect_no_effect(ally, Ef::ECLIPSE);
    s.measure(luna, |s| s.advance(1.5.s()))
        .damaged(foe)
        .by_ability(Ab::ECLIPSE)
        .assert_none();
}

#[test]
fn pipe_barrier_absorbs_after_lunar_orbit_incoming_damage_reduction() {
    let (mut s, [luna, foe]) = TestServer::arena([
        rad(HeroId::LUNA, 10, &[(Ab::LUNAR_ORBIT, 4)]).item("item_pipe"),
        Seat::dire(HeroId::PUDGE).east(400),
    ])
    .passive()
    .build();

    s.hero(luna).use_item("item_pipe").until_completed();
    let initial = s.view(luna).barrier_of_kind(BarrierKind::Magical) as i32;
    assert!(initial > 0);
    // Trim Pipe barrier down to ~200 first so a single <=1000 Magical hit cleanly overflows it.
    s.hero(foe).damage_on(luna, 400, DamageKind::Magical);
    let barrier = s.view(luna).barrier_of_kind(BarrierKind::Magical) as i32;
    // Remaining barrier rounds up, so subtract the floored mitigated amount.
    assert_eq!(
        barrier,
        initial - 400 * (10000 - s.view(luna).magic_resist_bp()) / 10000
    );

    s.hero(luna).cast(Ab::LUNAR_ORBIT).until_cast();
    let (mr_bp, raw_magic) = (s.view(luna).magic_resist_bp(), 900_i32);
    let after_mr = (raw_magic as f64) * ((10_000 - mr_bp) as f64 / 10_000.0);
    let expected = ((after_mr * 0.80) - (barrier as f64)).ceil() as i32;
    let wrong = ((after_mr - (barrier as f64)) * 0.80).ceil() as i32;
    assert!((expected - wrong).abs() > 25);

    let dealt = s
        .measure(luna, |s| {
            s.hero(foe)
                .damage_on(luna, raw_magic as u16, DamageKind::Magical);
        })
        .damaged(luna)
        .amounts();
    assert_eq!(dealt, [expected]);
}

#[test]
fn luna_l25_lucent_beam_picks_two_closest_units() {
    let (mut s, [luna, axe, sven]) = TestServer::arena([
        rad(HeroId::LUNA, 25, &[(Ab::LUCENT_BEAM, 1)]).talent(TalentSlot(6)),
        Seat::dire(HeroId::AXE).east(200),
        Seat::dire(HeroId::SVEN).east(530),
    ])
    .build();
    s.create_creeps(luna, true, arena_offset(230, 80));
    assert_eq!(
        s.hero(luna)
            .cast_on(Ab::LUCENT_BEAM, axe)
            .until_hit_on(axe)
            .damaged(sven)
            .by_ability(Ab::LUCENT_BEAM)
            .total(),
        0
    );
}

#[test]
fn luna_moon_glaive_first_bounce_burns_sixty_percent_of_diffusal_mana() {
    let (mut s, [luna, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::LUNA)
            .learn(Ab::MOON_GLAIVE, 1)
            .item(ItemId::DIFFUSAL_BLADE),
        Seat::dire(HeroId::AXE).east(200),
        Seat::dire(HeroId::SVEN).east(400),
    ])
    .build();
    let (m1, m2, mark) = (s.view(axe).mana, s.view(sven).mana, s.checkpoint());
    s.hero(luna).attack(axe).until_launched().stop();
    s.wait_until(1.2.s(), "Moon Glaive bounces to Sven", |s| {
        s.events_for(luna).since(mark).damaged(sven).any()
    });
    assert_eq!((m1 - s.view(axe).mana, m2 - s.view(sven).mana), (40, 24));
}

#[test]
fn luna_eclipse_skips_invisible_bounty_hunter() {
    let (mut s, [luna, bh]) = TestServer::arena([
        Seat::rad(HeroId::LUNA).level(18).max_abilities(),
        Seat::dire(HeroId::BOUNTY_HUNTER)
            .east(250)
            .level(18)
            .max_abilities(),
    ])
    .with_fog()
    .passive()
    .build();
    s.hero(bh).cast(Ab::SHADOW_WALK).until_cast();
    s.wait_status(bh, Sf::INVISIBLE);
    assert!(s.entity_of(luna, bh).is_none());
    let mark = s.checkpoint();
    s.hero(luna).cast(Ab::ECLIPSE).until_cast();
    s.advance(2.6.s());
    assert_eq!(s.ability_damage_since(bh, mark, Ab::ECLIPSE, bh), 0);
}

#[test]
fn lunar_orbit_collision_radius_ignores_aoe_bonuses() {
    let (mut s, [luna, axe]) = TestServer::arena([
        rad(HeroId::LUNA, 8, &[(Ab::LUNAR_ORBIT, 4)]).item("item_gungir"),
        Seat::dire(HeroId::AXE).east(480).passive(),
    ])
    .build();
    s.hero(axe).root_self(15.s());
    let mark = s.checkpoint();
    s.hero(luna).cast(Ab::LUNAR_ORBIT).until_cast();
    s.advance(3.s());
    assert_eq!(s.ability_damage_since(luna, mark, Ab::LUNAR_ORBIT, axe), 0);
}

#[test]
fn moon_glaives_bounces_do_not_inherit_primary_target_critical_strike() {
    let (mut s, [luna, axe, sven]) = TestServer::arena([
        rad(HeroId::LUNA, 18, &[(Ab::MOON_GLAIVE, 4)]).item(ItemId::DAEDALUS),
        dire(HeroId::AXE, 250, 18, &[])
            .items([ItemId::HEART; 4])
            .passive(),
        dire(HeroId::SVEN, 400, 18, &[])
            .items([ItemId::HEART; 4])
            .passive(),
    ])
    .build();
    for seat in [axe, sven] {
        s.hero(seat).root_self(20.s());
    }
    let (axe_id, sven_id) = (
        s.entity_of(luna, axe).unwrap(),
        s.entity_of(luna, sven).unwrap(),
    );
    let mark = s.checkpoint();
    s.hero(luna).attack(axe);
    let scan_bounces = |s: &TestServer| {
        let (mut noncrit, mut crit, mut last_crit) = (None, None, None);
        for e in s.events_for(luna).since(mark).all() {
            if let EventKind::Damaged {
                target,
                amount,
                kind: DamageKind::Physical,
                critical,
                inflictor,
                ..
            } = e.kind
            {
                if target == axe_id && inflictor.is_none() {
                    last_crit = Some(critical);
                } else if target == sven_id
                    && inflictor == Some(Inflictor::Ability(Ab::MOON_GLAIVE))
                    && let Some(was_crit) = last_crit
                {
                    if was_crit {
                        crit.get_or_insert(amount);
                    } else {
                        noncrit.get_or_insert(amount);
                    }
                }
            }
        }
        (noncrit, crit)
    };
    s.wait_until(10.s(), "both noncrit and crit bounces", |s| {
        let (n, c) = scan_bounces(s);
        n.is_some() && c.is_some()
    });
    let (Some(n), Some(c)) = scan_bounces(&s) else {
        unreachable!()
    };
    // Bounces draw from the same attack range regardless of crit. The falloff
    // and positive armor can only shrink the spread.
    dotaoss_testkit::Interval::attack_difference(&s.view(luna))
        .assert_contains(c - n, "Moon Glaives with and without crit");
}

/// H2-094: Luna Lunar Blessing aura is global ONLY at night (NOT during daytime).
#[test]
fn luna_lunar_blessing_is_global_only_at_night() {
    let (mut s, [_, sven, _]) = TestServer::arena([
        Seat::rad(HeroId::LUNA).at(Vec2::from_ints(4000, 4000)),
        Seat::rad(HeroId::SVEN).at(Vec2::from_ints(11000, 11000)),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .day()
    .immortal_heroes(true)
    .build();

    s.advance(0.6.s());
    s.expect_no_effect(sven, Ef::LUNAR_BLESSING);
    s.time_of_day(true);
    s.wait_effect(sven, Ef::LUNAR_BLESSING);
}

/// Dota 7.42a casts Eclipse and spends its mana while Lucent Beam is unlearned.
/// `crates/dotaoss_server/src/game/systems/cast.rs:812` rejects the order on that skill check.
/// Bug class is an extra ability prerequisite.
#[test]
#[ignore = "pv3 RED: W04 G-ARCH-3 admission"]
fn dotaoss_bug_eclipse_casts_without_lucent_beam() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [luna, _axe]) = TestServer::arena([
        Seat::rad(HeroId::LUNA)
            .level(18)
            .learn(Ab::ECLIPSE, 3)
            .mana(450)
            .passive(),
        Seat::dire(HeroId::AXE).east(240).passive(),
    ])
    .build();
    s.observe(luna).ability(Ab::LUCENT_BEAM).level.assert_eq(0);
    s.hero(luna).try_cast(Ab::ECLIPSE).allow_rejected();
    s.advance(1.s());
    s.observe(luna).mana.assert_lt(300);
}
