//! End-to-end causal tests for Dark Seer.

use dotaoss_core::admission::Verdict;
use dotaoss_core::{exact_attack_speed, rules};
use dotaoss_proto::{
    AbilityId as Ab, AbilitySlot, ControlKind, EffectId as Ef, Fixed, HeroId, ItemId, Order,
    RejectReason, RuneKind, TalentSlot, Team,
};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, arena_east, arena_offset, dist_units,
    east, offset,
};

use dotaoss_scenarios::helpers::{
    ab_dmg, ab_hits, duel, fx, pickup_rune, pvs_pudge, vs_pudge, wait_ab_hits,
};

fn pds(dx: i32, lvl: u8, skills: &[(Ab, u8)]) -> (TestServer, [SeatHandle; 2]) {
    pvs_pudge(HeroId::DARK_SEER, dx, lvl, skills)
}

#[test]
fn dark_seer_base_stats_and_aggrandize_innate_level_up_restore_and_break() {
    let (mut s, [d, _]) = vs_pudge(HeroId::DARK_SEER, 600, 1, &[]);
    let v = s.view(d);
    let a = v.attributes;
    assert_eq!(
        (
            a.strength,
            a.agility,
            a.intelligence,
            v.move_speed,
            v.max_mana,
            v.attack_speed
        ),
        (fx(20), fx(19), fx(23), fx(295), 351, 142)
    );

    // Level-up restores 11.5% of new max HP & MP; Break removes +INT AS and level-up restore.
    s.set_hp(d, 100);
    s.hero(d).experience(rules::XP_THRESHOLDS[1] as u32);
    assert!(s.view(d).level == 2 && s.view(d).hp == 180);

    s.hero(d).set_pools(100, 100);
    s.apply_silver_edge_break(d);
    assert_eq!(exact_attack_speed(&s.view(d)), Fixed::from_ratio(1205, 10));
    s.set_hp(d, 100);
    s.hero(d).experience(400);
    assert!(s.view(d).level == 3 && s.view(d).hp == 109);
}

#[test]
fn vacuum_pulls_damages_destroys_trees_bkb_and_l15_cooldown_talent() {
    let (mut s, [d, foe]) = pds(450, 15, &[(Ab::VACUUM, 4)]);
    let center = arena_east(200);
    s.plant_tree(d, center);
    let (trees0, m1) = (s.view_of(d).planted_trees.len(), s.checkpoint());
    s.hero(d).cast_on(Ab::VACUUM, center).until_cast();
    // Read both cooldowns before the 0.6s pull.
    let cd0 = s.view(d).ability_cooldown_remaining(Ab::VACUUM);
    assert_eq!(wait_ab_hits(&mut s, d, m1, foe, Ab::VACUUM, 1.5.s()), [183]);
    assert!(s.view(foe).pos == center && s.view_of(d).planted_trees.len() < trees0);

    // L15R (-4s CD) + BKB: Magical damage (73) still hits BKB'd enemy, NO pull/stun.
    s.hero(d).talent(TalentSlot(3)).refresh_hero(true, true);
    s.hero(foe).at(east(center, 250));
    s.activate_bkb(foe);
    s.hero(foe).control(foe, ControlKind::Disarm, 30.s()).hold();
    let (fpos, m2) = (s.view(foe).pos, s.checkpoint());
    s.hero(d).cast_on(Ab::VACUUM, center).until_cast();
    let cd1 = s.view(d).ability_cooldown_remaining(Ab::VACUUM);
    assert_eq!(cd0 - cd1, 4.s());
    assert_eq!(wait_ab_hits(&mut s, d, m2, foe, Ab::VACUUM, 1.s()), [73]);
    assert_eq!(s.view(foe).pos, fpos);
    s.expect_no_effect(foe, Ef::DARK_SEER_VACUUM);
}

#[test]
fn ion_shell_self_periodic_damage_l25_charges_and_linkens() {
    let (mut s, [d, foe]) = pds(150, 25, &[(Ab::ION_SHELL, 4)]);
    let m = s.checkpoint();
    s.hero(d).cast_on(Ab::ION_SHELL, d).until_cast();
    s.expect_effect(d, Ef::DARK_SEER_ION_SHELL);
    s.advance(1.05.s());
    let ticks = ab_hits(&s, d, m, foe, Ab::ION_SHELL);
    assert!(
        ticks.len() >= 4 && ticks.iter().all(|&x| x == 14),
        "{ticks:?}"
    );

    // L25R (2 charges): Linken's spends 1 charge leaving 2nd ready; both recharge (9s each).
    s.hero(d).talent(TalentSlot(7)).refresh_hero(true, true);
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    s.hero(d).cast_on(Ab::ION_SHELL, foe).until_cast();
    s.expect_no_effect(foe, Ef::DARK_SEER_ION_SHELL);
    assert!(
        s.view(d).ability_ready(Ab::ION_SHELL) && s.view(d).ability(Ab::ION_SHELL).charges == 1
    );

    s.hero(d).cast_on(Ab::ION_SHELL, d).until_cast();
    assert_eq!(s.view(d).ability(Ab::ION_SHELL).charges, 0);
    s.hero(d)
        .try_cast_on(Ab::ION_SHELL, d)
        .expect_any_rejected();
    s.advance(9.2.s());
    assert_eq!(s.view(d).ability(Ab::ION_SHELL).charges, 1);
    s.advance(9.2.s());
    assert_eq!(s.view(d).ability(Ab::ION_SHELL).charges, 2);
}

#[test]
fn ion_shell_on_enemy_hero_damages_adjacent_enemies_not_bearer() {
    let (mut s, [d, foe]) = pds(150, 10, &[(Ab::ION_SHELL, 4)]);
    let creep = s.spawn_demo_melee_creep(d, Team::Dire, s.view(foe).pos);
    s.unit(creep).hold();
    let m = s.checkpoint();
    s.hero(d).cast_on(Ab::ION_SHELL, foe).until_cast();
    s.advance(1.s());
    assert_eq!(s.events_for(d).since(m).damaged(foe).total(), 0);
    let hits = ab_hits(&s, d, m, creep, Ab::ION_SHELL);
    assert!(
        !hits.is_empty() && hits.iter().all(|&x| x == 18),
        "{hits:?}"
    );
}

#[test]
fn ion_shell_on_friendly_summon_has_full_26s_duration() {
    let (mut s, [d, _, bm]) = TestServer::arena([
        Seat::rad(HeroId::DARK_SEER)
            .level(7)
            .learn(Ab::ION_SHELL, 4)
            .held(),
        Seat::dire(HeroId::PUDGE).east(800),
        Seat::rad(HeroId::BEASTMASTER)
            .east(250)
            .level(7)
            .learn(Ab::SUMMON_RAZORBACK, 1),
    ])
    .build();
    s.hero(bm).cast(Ab::SUMMON_RAZORBACK).until_cast();
    let boar = s.summons_of(bm)[0];
    s.hero(d).cast_on(Ab::ION_SHELL, boar).until_cast();
    let dur = s
        .unit_view(boar)
        .effect_duration(Ef::DARK_SEER_ION_SHELL)
        .unwrap();
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(dur, 26.s(), "26s Ion Shell");
}

#[test]
fn surge_friendly_only_haste_phased_shard_trail_and_l25_aoe() {
    let (mut s, [d, foe, ally]) = TestServer::arena([
        Seat::rad(HeroId::DARK_SEER)
            .level(25)
            .learn(Ab::SURGE, 4)
            .shard()
            .passive(),
        Seat::dire(HeroId::PUDGE).east(200).passive(),
        Seat::rad(HeroId::LION).east(450).held(),
    ])
    .build();
    s.hero(d).try_cast_on(Ab::SURGE, foe).expect_any_rejected();
    s.expect_no_effect(foe, Ef::DARK_SEER_SURGE);

    s.hero(d).cast_on(Ab::SURGE, d).until_cast();
    s.expect_effect(d, Ef::DARK_SEER_SURGE);
    assert!(s.view(d).move_speed == fx(550) && s.view(d).is_phased());
    let (fpos, m) = (s.view(foe).pos, s.checkpoint());
    s.hero(d).move_to(east(fpos, 250));
    s.advance(1.6.s());
    let trail = ab_hits(&s, d, m, foe, Ab::SURGE);
    assert!(
        !trail.is_empty() && trail.iter().all(|&x| x == 15),
        "{trail:?}"
    );

    // L25L: 350 AoE Surge at point buffs ally without buffing distant Dark Seer.
    s.wait_effect_end(d, Ef::DARK_SEER_SURGE);
    let apos = s.view(ally).pos;
    s.hero(d)
        .at(ARENA_WEST)
        .talent(TalentSlot(6))
        .refresh_hero(true, true)
        .cast_on(Ab::SURGE, apos)
        .until_cast();
    s.expect_effect(ally, Ef::DARK_SEER_SURGE);
    s.expect_no_effect(d, Ef::DARK_SEER_SURGE);
    assert_eq!(s.view(ally).move_speed, fx(550));
}

#[test]
fn normal_punch_scepter_distance_charge_damage_stun_knockback_and_illusion() {
    let (mut s, [d, wr]) = TestServer::arena([
        Seat::rad(HeroId::DARK_SEER)
            .level(18)
            .skills(&[(Ab::SURGE, 4), (Ab::WALL_OF_REPLICA, 3)])
            .scepter()
            .held(),
        Seat::dire(HeroId::WINDRUNNER)
            .east(500)
            .level(7)
            .learn(Ab::WINDRUN, 4)
            .passive(),
    ])
    .build();
    assert_eq!(s.view(d).ability_level(Ab::NORMAL_PUNCH), Some(1));
    s.hero(wr).cast(Ab::WINDRUN).until_cast();
    assert_eq!(s.view(wr).evasion, Fixed::ONE);

    let (p0, hp0) = (s.view(wr).pos, s.view(wr).hp);
    s.hero(d).attack(wr);
    s.wait_until(4.s(), "Normal Punch procs", |s| {
        !s.view(d).ability_ready(Ab::NORMAL_PUNCH)
    });
    assert!(s.view(wr).hp < hp0 - 100);
    s.wait_until(1.5.s(), "Normal Punch illusion", |s| {
        s.illusions_of(d).len() == 1
    });
    assert_ne!(s.view(wr).pos, p0);
}

#[test]
fn wall_of_replica_bkb_slow_replica_sheet_and_no_fog_leak() {
    let (mut s, [d, foe, sven]) = TestServer::arena([
        Seat::rad(HeroId::DARK_SEER)
            .level(20)
            .learn(Ab::WALL_OF_REPLICA, 3)
            .passive(),
        Seat::dire(HeroId::PUDGE).east(300).held(),
        Seat::dire(HeroId::SVEN)
            .east(650)
            .level(7)
            .learn(Ab::STORM_BOLT, 4)
            .held(),
    ])
    .build();
    s.activate_bkb(foe);
    s.hero(foe).control(foe, ControlKind::Disarm, 30.s()).hold();

    let (fpos, m1) = (s.view(foe).pos, s.checkpoint());
    s.hero(d).cast_on(Ab::WALL_OF_REPLICA, fpos).until_cast();
    let cd0 = s.view(d).ability_cooldown_remaining(Ab::WALL_OF_REPLICA);
    s.wait_effect(foe, Ef::DARK_SEER_WALL_SLOW);
    assert_eq!(ab_hits(&s, d, m1, foe, Ab::WALL_OF_REPLICA), [17]);
    assert!(s.view(foe).move_speed == fx(168) && s.illusions_of(d).len() == 1);

    let spos = s.view(sven).pos;
    s.hero(d)
        .talent(TalentSlot(5))
        .refresh_hero(true, true)
        .cast_on(Ab::WALL_OF_REPLICA, spos)
        .until_cast();
    let cd1 = s.view(d).ability_cooldown_remaining(Ab::WALL_OF_REPLICA);
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(cd0.saturating_sub(cd1), 40.s(), "L20R -40s Wall CD");

    s.wait_until(1.s(), "Sven replica spawns", |s| {
        s.illusions_of(d)
            .iter()
            .any(|&h| s.unit_view(h).hero == Some(HeroId::SVEN))
    });
    let rep = s
        .illusions_of(d)
        .into_iter()
        .find(|&h| s.unit_view(h).hero == Some(HeroId::SVEN))
        .unwrap();
    let (orig, cp) = (s.view(sven), s.unit_view(rep));
    assert_eq!((cp.hero, cp.attributes), (orig.hero, orig.attributes));
    let dire_seen = s.view_of(sven).unit(rep.id()).unwrap();
    assert!(
        cp.is_illusion
            && dire_seen.is_illusion
            && dire_seen.abilities.iter().all(|a| a.level.is_none())
    );

    // Fog privacy: fogged Sven leveling + talent + Illusion Rune neither despawns replica nor leaks info.
    s.all_vision(false);
    s.hero(sven).at(arena_offset(4500, 4500)).hold();
    s.advance(200.ms());
    s.hero(sven).level(15).talent(TalentSlot(0));
    let sven_pos = s.view(sven).pos;
    pickup_rune(&mut s, sven, RuneKind::Illusion, sven_pos);
    s.hero(sven).at(arena_offset(4500, 4500)).hold();
    s.advance(0.5.s());
    assert!(s.try_unit_view(rep).is_some());
    assert_eq!(s.view_of(d).seat_player(sven).unwrap().level, 7);
    assert!(s.view_of(d).talents_of(sven).is_none());

    for ill in s.illusions_of(sven) {
        s.kill_unit(ill);
    }
    s.wait_until(1.s(), "Sven illusions dead", |s| {
        s.illusions_of(sven).is_empty()
    });
    s.hero(sven).at(arena_east(200)).hold();
    s.advance(200.ms());
    let real_id = s.view_of(d).seat_player(sven).unwrap().unit.unwrap();
    assert!(real_id != rep.id() && !s.view_of(d).unit(real_id).unwrap().is_illusion);

    s.hero(d).reset_hero();
    assert!(s.illusions_of(d).is_empty());
}

#[test]
fn dark_seer_wall_replica_burns_twenty_four_mana_with_copied_diffusal() {
    let (mut s, [d, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::DARK_SEER).learn(Ab::WALL_OF_REPLICA, 1),
        Seat::dire(HeroId::AXE)
            .east(250)
            .item(ItemId::DIFFUSAL_BLADE),
        Seat::dire(HeroId::SVEN).east(385),
    ])
    .build();
    s.disarm_all(&[d, axe, sven], 10.s());
    let center = s.view(axe).pos;
    s.hero(d)
        .cast_vector(Ab::WALL_OF_REPLICA, center, offset(center, 0, 300))
        .until_cast();
    s.wait_until(1.s(), "Wall replica spawned", |s| {
        s.find_unit(d, |u| {
            u.team == Team::Radiant && u.hero == Some(HeroId::AXE)
        })
        .is_some()
    });
    let rep = s.require_unit(d, |u| {
        u.team == Team::Radiant && u.hero == Some(HeroId::AXE)
    });
    assert!(s.unit_view(rep).has_item(ItemId::DIFFUSAL_BLADE));
    let mp0 = s.view(sven).mana;
    assert_eq!(mp0, s.view(sven).max_mana);
    s.unit(rep).attack(sven).until_hit_within(2.s());
    assert_eq!(mp0 - s.view(sven).mana, 24);
}

#[test]
fn dark_seer_shard_surge_accepts_alt_cast_to_disable_its_trail() {
    let (mut s, [d, axe]) = duel(HeroId::DARK_SEER, HeroId::AXE, 200, 1, &[(Ab::SURGE, 1)]);
    let slot = s
        .view(d)
        .abilities
        .iter()
        .position(|a| a.id == Ab::SURGE)
        .unwrap() as u8;
    let toggle = Order::ToggleAuto {
        slot: AbilitySlot(slot),
    };
    assert_eq!(
        s.hero(d).assert_exact_parity(toggle),
        Verdict::Illegal(RejectReason::NotCastable)
    );
    s.hero(d).shard();
    assert!(s.player(d).has_shard());
    assert_eq!(s.hero(d).assert_exact_parity(toggle), Verdict::Legal);
    s.hero(d)
        .toggle_auto(Ab::SURGE)
        .cast_on(Ab::SURGE, d)
        .until_effect(d, Ef::DARK_SEER_SURGE);
    let m = s.checkpoint();
    s.hero(d).move_to(arena_east(450));
    s.advance(2.s());
    assert_eq!(ab_dmg(&s, axe, m, axe, Ab::SURGE), 0);
}

#[test]
fn dark_seer_shard_surge_trail_overlapping_zones_do_not_stack_dps() {
    let (mut s, [d, axe]) = duel(HeroId::DARK_SEER, HeroId::AXE, 200, 1, &[(Ab::SURGE, 1)]);
    s.hero(d).shard();
    let m = s.checkpoint();
    s.hero(d)
        .cast_on(Ab::SURGE, d)
        .until_cast()
        .move_to(arena_east(520));
    s.advance(2.s());
    let q = s.events_for(axe).since(m).damaged(axe).by(Ab::SURGE);
    let (total, times) = (q.total(), q.times());
    let ok = times.windows(2).all(|w| {
        let g = w[1].saturating_sub(w[0]);
        g >= 460.ms() && g <= 540.ms()
    });
    assert!(
        !times.is_empty() && total <= 60 && ok,
        "total={total}, times={times:?}"
    );
}

#[test]
fn dark_seer_vacuum_strong_dispel_stops_pull() {
    let center = arena_east(100);
    let (mut s, [d, axe, ab]) = TestServer::arena([
        Seat::rad(HeroId::DARK_SEER).east(-200).learn(Ab::VACUUM, 4),
        Seat::dire(HeroId::AXE).east(450),
        Seat::dire(HeroId::ABADDON)
            .east(750)
            .learn(Ab::APHOTIC_SHIELD, 1)
            .facing(arena_east(450)),
    ])
    .build();
    let m = s.checkpoint();
    s.hero(d)
        .cast_on(Ab::VACUUM, center)
        .until_effect(axe, Ef::DARK_SEER_VACUUM);
    s.hero(ab).cast_on(Ab::APHOTIC_SHIELD, axe).until_cast();
    s.advance(0.8.s());
    assert!(
        dist_units(s.view(axe).pos, center) > 80
            && !ab_hits(&s, axe, m, axe, Ab::VACUUM).is_empty()
    );
}

#[test]
fn dark_seer_ion_shell_on_ally_is_friendly_buff_not_hostile_debuff() {
    let (mut s, [d, axe, lina]) = TestServer::arena([
        Seat::rad(HeroId::DARK_SEER).level(11).max_abilities(),
        Seat::rad(HeroId::AXE)
            .east(-180)
            .level(11)
            .max_abilities()
            .item(ItemId::MANTA),
        Seat::dire(HeroId::LINA).east(250).item("item_nullifier"),
    ])
    .passive()
    .build();
    s.hero(d)
        .cast_on(Ab::ION_SHELL, axe)
        .until_effect(axe, Ef::DARK_SEER_ION_SHELL);
    let _ = s.spawn_manta_illusions(axe);
    s.expect_effect(axe, Ef::DARK_SEER_ION_SHELL);

    let apos = s.view(axe).pos;
    let seen = s.require_unit(lina, |u| u.hero == Some(HeroId::AXE) && u.pos == apos);
    s.hero(lina)
        .use_item_on("item_nullifier", seen)
        .until_cast();
    s.wait_effect_end(axe, Ef::DARK_SEER_ION_SHELL);
}

/// Dota triggers Normal Punch on the first eligible melee attack even while Dark Seer stands still.
#[test]
fn dotaoss_bug_normal_punch_can_trigger_without_travelling() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [seer, axe]) = TestServer::arena([
        Seat::rad(HeroId::DARK_SEER).scepter().passive(),
        Seat::dire(HeroId::AXE).east(120).passive(),
    ])
    .build();
    let before = s.checkpoint();
    s.hero(seer).attack(axe).until_hit().stop();
    // At zero travel the punch still stuns for 0.2 s. Axe takes
    // ceil(10 × (1 − 25% base resistance − 18 × 0.125% from intelligence)) = 8.
    s.advance(100.ms());
    s.observe(axe).stunned.assert_true();
    s.observe_damage_since(before, axe)
        .by_ability(Ab::NORMAL_PUNCH)
        .assert_eq(8);
    s.advance(100.ms());
    s.observe(seer)
        .ability(Ab::NORMAL_PUNCH)
        .cooldown
        .assert_gt(0.s());
}

#[test]
fn dark_seer_wall_of_replica_accepts_a_vector_cast_order() {
    use dotaoss_proto::AbilityId;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::Vec2;
    use dotaoss_scenarios::helpers::arena_all;
    use dotaoss_testkit::ARENA_WEST as ARENA;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::arena_east as east;
    use dotaoss_testkit::arena_offset as offset;

    let (mut s, [seer, axe, sven]) = arena_all([
        Seat::rad(HeroId::DARK_SEER)
            .at(ARENA)
            .level(6)
            .learn(AbilityId::WALL_OF_REPLICA, 1),
        Seat::dire(HeroId::AXE).at(east(520)).held(),
        Seat::dire(HeroId::SVEN).at(offset(250, 320)).held(),
    ]);
    let _ = (axe, sven);
    let start = east(250);
    s.hero(seer)
        .cast_vector(
            AbilityId::WALL_OF_REPLICA,
            start,
            start + Vec2::from_ints(0, 250),
        )
        .until_cast_within(1.5.s());
    assert!(!s.view(seer).ability_ready(AbilityId::WALL_OF_REPLICA));
    s.wait_until(1.5.s(), "rotated wall spawns Axe replica", |s| {
        s.view(seer).allied_illusions_of(HeroId::AXE).count() >= 1
    });
    assert_eq!(s.view(seer).allied_illusions_of(HeroId::SVEN).count(), 0);
}
