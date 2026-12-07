//! End-to-end causal tests for Dark Seer.

use bota_core::{exact_attack_speed, rules};
use bota_proto::{
    AbilityId as Ab, ControlKind, CreepTier, EffectId as Ef, Fixed, HeroId, Inflictor, ItemId,
    RuneKind, TalentSlot, Team, UnitKind,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, east, ms, offset, secs};

#[test]
fn dark_seer_base_stats_and_aggrandize_innate_level_up_restore_and_break() {
    let (mut s, [ds, foe]) = TestServer::arena_duel_at(HeroId::DARK_SEER, HeroId::PUDGE, 600);
    s.hero(ds).hold();
    s.hero(foe).hold();

    let v = s.view(ds);
    assert_eq!(v.attributes.strength, Fixed::from_int(20));
    assert_eq!(v.attributes.agility, Fixed::from_int(19));
    assert_eq!(v.attributes.intelligence, Fixed::from_int(23));
    assert_eq!(v.move_speed, Fixed::from_int(295));
    assert_eq!(v.max_mana, 351);
    // Aggrandize innate grants +1 AS per INT (100 + 19 AGI + 23 INT = 142).
    assert_eq!(v.attack_speed, 142);

    // Drop HP & MP to ~100, gain XP for Level 2 -> Aggrandize restores 11.5% of new max HP & MP!
    s.set_hp(ds, 100);
    s.hero(ds).experience(rules::XP_THRESHOLDS[1] as u32);
    assert_eq!(s.view(ds).level, 2);
    assert!(
        (s.view(ds).hp - 180).abs() <= 4,
        "Aggrandize restores HP on level-up (~180), got {}",
        s.view(ds).hp
    );

    // Under Break, loses +INT Attack Speed AND restores no Aggrandize bonus on level-up!
    // Restore HP first so Silver Edge's 300 backstab does not kill 180-HP Dark Seer.
    s.hero(ds).set_pools(100, 100);
    s.apply_silver_edge_break(ds);
    let bv = s.view(ds);
    let broken_as = exact_attack_speed(&bv);
    assert!(
        (broken_as - Fixed::from_ratio(1205, 10)).abs().raw <= 64,
        "Break removes Aggrandize +INT AS: {broken_as}"
    );
    s.set_hp(ds, 100);
    s.hero(ds).experience(400);
    assert_eq!(s.view(ds).level, 3);
    assert!(
        (s.view(ds).hp - 109).abs() <= 4,
        "Broken Dark Seer keeps pool share (~109) without Aggrandize restore, got {}",
        s.view(ds).hp
    );
}

#[test]
fn vacuum_pulls_damages_destroys_trees_bkb_and_l15_cooldown_talent() {
    let (mut s, [ds, foe]) = TestServer::arena_duel_at(HeroId::DARK_SEER, HeroId::PUDGE, 450);
    s.hero(ds)
        .level(15)
        .learn(Ab::VACUUM, 4)
        .control(ds, ControlKind::Disarm, secs(30.0))
        .hold();
    s.hero(foe)
        .control(foe, ControlKind::Disarm, secs(30.0))
        .hold();

    let center = east(ARENA_WEST, 200);
    s.plant_tree(ds, center);
    let trees_before = s.view_of(ds).planted_trees.len();

    let m1 = s.checkpoint();
    s.hero(ds).cast_on(Ab::VACUUM, center).until_cast();
    s.wait_until(secs(1.5), "Vacuum pulls and damages foe", |s| {
        s.events_for(ds)
            .since(m1)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::VACUUM))
            .total()
            > 0
    });
    assert_eq!(
        s.events_for(ds)
            .since(m1)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::VACUUM))
            .amounts(),
        [183]
    );
    assert_eq!(s.view(foe).pos, center);
    assert!(s.view_of(ds).planted_trees.len() < trees_before);

    // L15R (-4s Vacuum CD) + 7.42 BKB: Magical damage (73) still hits BKB'd enemy, NO pull/stun!
    let cd_before = s.ticks_to_dur(s.view(ds).ability(Ab::VACUUM).cooldown_left);
    s.hero(ds).talent(TalentSlot(3)).refresh_hero(true, true);
    s.hero(foe)
        .at(east(center, 250))
        .item("item_black_king_bar")
        .use_item("item_black_king_bar")
        .until_completed()
        .hold();
    let far_pos = s.view(foe).pos;
    let m2 = s.checkpoint();
    s.hero(ds).cast_on(Ab::VACUUM, center).until_cast();
    let cd_after = s.ticks_to_dur(s.view(ds).ability(Ab::VACUUM).cooldown_left);
    assert!(
        ((cd_before.as_secs_f64() - cd_after.as_secs_f64()) - 4.0).abs() < 0.8,
        "L15R reduces Vacuum CD by 4s: before={cd_before:?}, after={cd_after:?}"
    );
    s.wait_until(secs(1.0), "Vacuum damages BKB'd foe", |s| {
        s.events_for(ds)
            .since(m2)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::VACUUM))
            .total()
            > 0
    });
    assert_eq!(
        s.events_for(ds)
            .since(m2)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::VACUUM))
            .amounts(),
        [73]
    );
    assert_eq!(s.view(foe).pos, far_pos);
    assert!(!s.view(foe).has_effect(Ef::DARK_SEER_VACUUM));
}

#[test]
fn ion_shell_ally_enemy_periodic_damage_charges_linkens_and_summon_duration() {
    let (mut s, [ds, foe]) = TestServer::arena_duel_at(HeroId::DARK_SEER, HeroId::PUDGE, 150);
    s.hero(ds)
        .level(25)
        .learn(Ab::ION_SHELL, 4)
        .control(ds, ControlKind::Disarm, secs(60.0))
        .hold();
    s.hero(foe)
        .control(foe, ControlKind::Disarm, secs(60.0))
        .hold();

    // Self Ion Shell ticks 14 damage every 0.2s on adjacent Pudge (90 DPS * 0.2 * 0.73 = 13.14 -> 14).
    let m1 = s.checkpoint();
    s.hero(ds).cast_on(Ab::ION_SHELL, ds).until_cast();
    assert!(s.view(ds).has_effect(Ef::DARK_SEER_ION_SHELL));
    s.advance(secs(1.05));
    let ticks = s
        .events_for(ds)
        .since(m1)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::ION_SHELL))
        .amounts();
    assert!(
        ticks.len() >= 4 && ticks.iter().all(|&d| d == 14),
        "{ticks:?}"
    );

    // Ion Shell on enemy hero NEVER damages bearer itself, damages adjacent enemy creep (18/beat)!
    let (mut s2, [ds2, foe2]) = TestServer::arena_duel_at(HeroId::DARK_SEER, HeroId::PUDGE, 150);
    s2.hero(ds2)
        .level(10)
        .learn(Ab::ION_SHELL, 4)
        .control(ds2, ControlKind::Disarm, secs(30.0))
        .hold();
    s2.hero(foe2)
        .control(foe2, ControlKind::Disarm, secs(30.0))
        .hold();
    let creep = s2.spawn_demo_lane_creep(
        ds2,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        s2.view(foe2).pos,
    );
    s2.unit(creep).hold();
    let m2 = s2.checkpoint();
    s2.hero(ds2).cast_on(Ab::ION_SHELL, foe2).until_cast();
    s2.advance(secs(1.0));
    assert_eq!(s2.events_for(ds2).since(m2).damaged(foe2).total(), 0);
    let creep_hits = s2
        .events_for(ds2)
        .since(m2)
        .damaged_unit(creep.id())
        .by(Inflictor::Ability(Ab::ION_SHELL))
        .amounts();
    assert!(
        !creep_hits.is_empty() && creep_hits.iter().all(|&d| d == 18),
        "{creep_hits:?}"
    );

    // L25R (slot 7): 2 charges; Linken's blocked cast spends 1 charge leaving 2nd ready; both recharge (9s each)!
    s.hero(ds).talent(TalentSlot(7)).refresh_hero(true, true);
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    s.hero(ds).cast_on(Ab::ION_SHELL, foe).until_cast();
    assert!(!s.view(foe).has_effect(Ef::DARK_SEER_ION_SHELL));
    assert!(
        s.view(ds).ability_ready(Ab::ION_SHELL),
        "2nd charge stays ready"
    );
    assert_eq!(s.view(ds).ability(Ab::ION_SHELL).charges, 1);

    s.hero(ds).cast_on(Ab::ION_SHELL, ds).until_cast();
    assert_eq!(s.view(ds).ability(Ab::ION_SHELL).charges, 0);
    s.hero(ds)
        .try_cast_on(Ab::ION_SHELL, ds)
        .expect_any_rejected();
    s.advance(secs(9.2));
    assert_eq!(s.view(ds).ability(Ab::ION_SHELL).charges, 1);
    s.advance(secs(9.2));
    assert_eq!(s.view(ds).ability(Ab::ION_SHELL).charges, 2);

    // Friendly summon receives full 26s duration Ion Shell!
    let (mut s3, [ds3, _foe, bm]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DARK_SEER).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 800)),
            SeatSpec::radiant(HeroId::BEASTMASTER).at(east(ARENA_WEST, 250)),
        ])
        .build();
    s3.hero(ds3).level(7).learn(Ab::ION_SHELL, 4).hold();
    s3.hero(bm)
        .level(7)
        .learn(Ab::SUMMON_RAZORBACK, 1)
        .cast(Ab::SUMMON_RAZORBACK)
        .until_cast();
    let boar = s3.summons_of(bm)[0];
    s3.hero(ds3).cast_on(Ab::ION_SHELL, boar).until_cast();
    let dur = s3.ticks_to_dur(
        s3.unit_view(boar)
            .effect(Ef::DARK_SEER_ION_SHELL)
            .expect("ion shell on summon")
            .ticks_total
            .expect("timed"),
    );
    assert!(
        (dur.as_secs_f64() - 26.0).abs() < 0.2,
        "26s duration on summon, got {dur:?}"
    );
}

#[test]
fn surge_friendly_only_haste_phased_shard_trail_and_l25_aoe() {
    let (mut s, [ds, foe, ally]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DARK_SEER).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 200)),
            SeatSpec::radiant(HeroId::LION).at(east(ARENA_WEST, 450)),
        ])
        .build();
    s.hero(ds)
        .level(25)
        .learn(Ab::SURGE, 4)
        .shard()
        .control(ds, ControlKind::Disarm, secs(30.0))
        .hold();
    s.hero(foe)
        .control(foe, ControlKind::Disarm, secs(30.0))
        .hold();
    s.hero(ally).hold();

    // Friendly-only: casting Surge on enemy is refused.
    s.hero(ds).try_cast_on(Ab::SURGE, foe).expect_any_rejected();
    assert!(!s.view(foe).has_effect(Ef::DARK_SEER_SURGE));

    // Self Surge: 550 MS, phased, Shard trail deals 15 Magical per 0.5s pulse!
    s.hero(ds).cast_on(Ab::SURGE, ds).until_cast();
    assert!(s.view(ds).has_effect(Ef::DARK_SEER_SURGE));
    assert_eq!(s.view(ds).move_speed, Fixed::from_int(550));
    assert!(s.view(ds).is_phased());
    let m = s.checkpoint();
    let __v1 = s.view(foe).pos;
    s.hero(ds).move_to(east(__v1, 250));
    s.advance(secs(1.6));
    let trail = s
        .events_for(ds)
        .since(m)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::SURGE))
        .amounts();
    assert!(
        !trail.is_empty() && trail.iter().all(|&d| d == 15),
        "{trail:?}"
    );

    // L25L (slot 6): 350 AoE Surge at ordered point buffs ally without buffing distant Dark Seer!
    s.wait_for_effect_end(ds, Ef::DARK_SEER_SURGE, secs(6.0));
    let __v1 = s.view(ally).pos;
    s.hero(ds)
        .at(ARENA_WEST)
        .talent(TalentSlot(6))
        .refresh_hero(true, true)
        .cast_on(Ab::SURGE, __v1)
        .until_cast();
    assert!(s.view(ally).has_effect(Ef::DARK_SEER_SURGE));
    assert!(!s.view(ds).has_effect(Ef::DARK_SEER_SURGE));
    assert_eq!(s.view(ally).move_speed, Fixed::from_int(550));
}

#[test]
fn normal_punch_scepter_distance_charge_damage_stun_knockback_and_illusion() {
    let (mut s, [ds, wr]) = TestServer::arena_duel_at(HeroId::DARK_SEER, HeroId::WINDRUNNER, 500);
    s.hero(ds)
        .level(18)
        .learn(Ab::SURGE, 4)
        .learn(Ab::WALL_OF_REPLICA, 3)
        .scepter()
        .hold();
    s.hero(wr)
        .level(7)
        .learn(Ab::WINDRUN, 4)
        .control(wr, ControlKind::Disarm, secs(30.0))
        .hold();
    assert_eq!(s.view(ds).ability_level(Ab::NORMAL_PUNCH), Some(1));

    // Windrun gives 100% evasion -> Normal Punch grants True Strike!
    s.hero(wr).cast(Ab::WINDRUN).until_cast();
    assert_eq!(s.view(wr).evasion, Fixed::ONE);

    let (wr_pos0, wr_hp0) = (s.view(wr).pos, s.view(wr).hp);
    s.hero(ds).attack(wr);
    s.wait_until(secs(4.0), "Normal Punch procs through 100% evasion", |s| {
        !s.view(ds).ability_ready(Ab::NORMAL_PUNCH)
    });
    assert!(s.view(wr).hp < wr_hp0 - 100);
    s.wait_until(secs(1.5), "Normal Punch spawns controlled illusion", |s| {
        s.illusions_of(ds).len() == 1
    });
    assert_ne!(s.view(wr).pos, wr_pos0);
}

#[test]
fn wall_of_replica_bkb_slow_replica_sheet_and_no_fog_leak() {
    let (mut s, [ds, foe, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DARK_SEER).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 300)),
            SeatSpec::dire(HeroId::SVEN).at(east(ARENA_WEST, 650)),
        ])
        .build();
    s.hero(ds)
        .level(20)
        .learn(Ab::WALL_OF_REPLICA, 3)
        .control(ds, ControlKind::Disarm, secs(30.0))
        .hold();
    s.hero(foe)
        .item("item_black_king_bar")
        .use_item("item_black_king_bar")
        .until_completed()
        .control(foe, ControlKind::Disarm, secs(30.0))
        .hold();
    s.hero(sven).level(7).learn(Ab::STORM_BOLT, 4).hold();

    // L20R (-40s Wall CD) & Wall pierces BKB (17 dmg, -40% slow 280 -> 168, spawns replica).
    let m1 = s.checkpoint();
    let __v1 = s.view(foe).pos;
    s.hero(ds).cast_on(Ab::WALL_OF_REPLICA, __v1).until_cast();
    let cd_before = s.ticks_to_dur(s.view(ds).ability(Ab::WALL_OF_REPLICA).cooldown_left);
    s.wait_for_effect(foe, Ef::DARK_SEER_WALL_SLOW, secs(1.0));
    assert_eq!(
        s.events_for(ds)
            .since(m1)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::WALL_OF_REPLICA))
            .amounts(),
        [17]
    );
    assert_eq!(s.view(foe).move_speed, Fixed::from_int(168));
    assert_eq!(s.illusions_of(ds).len(), 1);

    s.hero(ds).talent(TalentSlot(5)).refresh_hero(true, true);
    let __v1 = s.view(sven).pos;
    s.hero(ds).cast_on(Ab::WALL_OF_REPLICA, __v1).until_cast();
    let cd_after = s.ticks_to_dur(s.view(ds).ability(Ab::WALL_OF_REPLICA).cooldown_left);
    assert!((cd_before.as_secs_f64() - cd_after.as_secs_f64() - 40.0).abs() < 1.0);

    // Wall replica copies Sven's template sheet & is identified as illusion to Dire without leaking skill levels.
    s.wait_until(secs(1.0), "Sven replica spawns", |s| {
        s.illusions_of(ds)
            .iter()
            .any(|&h| s.unit_view(h).hero == Some(HeroId::SVEN))
    });
    let replica = s
        .illusions_of(ds)
        .into_iter()
        .find(|&h| s.unit_view(h).hero == Some(HeroId::SVEN))
        .unwrap();
    let orig = s.view(sven);
    let copied = s.unit_view(replica);
    assert_eq!(copied.hero, orig.hero);
    assert_eq!(copied.attributes, orig.attributes);
    let dire_seen = s
        .view_of(sven)
        .unit(replica.id())
        .expect("Dire sees Wall replica");
    assert!(copied.is_illusion && dire_seen.is_illusion);
    assert!(dire_seen.abilities.iter().all(|a| a.level.is_none()));

    // Fog privacy: moving Sven into fog, leveling him to 15 + talent + Illusion Rune MUST NOT despawn
    // Radiant's Wall replica OR leak Sven's new level/talents to Radiant!
    s.all_vision(false);
    s.hero(sven).at(offset(ARENA_WEST, 4500, 4500)).hold();
    s.advance(ms(200));
    s.hero(sven).level(15).talent(TalentSlot(0));
    let (rid, rpos) = s.spawn_and_find_rune(sven, RuneKind::Illusion, s.view(sven).pos);
    s.hero(sven).at(rpos);
    s.advance(ms(50));
    s.hero(sven).take(rid);
    s.hero(sven).at(offset(ARENA_WEST, 4500, 4500)).hold();
    s.advance(secs(0.5));
    assert!(
        s.try_unit_view(replica).is_some(),
        "enemy Illusion Rune preserves Radiant Wall replica"
    );
    let rad_sven = s.view_of(ds).seat_player(sven).expect("Sven player row");
    assert_eq!(rad_sven.level, 7, "must not leak fogged enemy level");
    assert!(
        s.view_of(ds).talents_of(sven).is_none(),
        "must not leak fogged enemy talents"
    );

    // When real Sven walks back into Radiant vision (destroying his own illusions), Radiant sees
    // Sven's non-illusion unit ID on his player row (not hidden by Radiant's own Wall replica).
    for ill in s.illusions_of(sven) {
        s.kill_unit(ill);
    }
    s.wait_until(secs(1.0), "Sven illusions dead", |s| {
        s.illusions_of(sven).is_empty()
    });
    s.hero(sven).at(east(ARENA_WEST, 200)).hold();
    s.advance(ms(200));
    let rad_sven_unit = s
        .view_of(ds)
        .seat_player(sven)
        .unwrap()
        .unit
        .expect("Radiant sees real Sven unit ID once Dire illusions are gone");
    assert_ne!(rad_sven_unit, replica.id());
    assert!(
        !s.view_of(ds)
            .unit(rad_sven_unit)
            .expect("real Sven visible to Radiant")
            .is_illusion,
        "player row points to real Sven, not Wall replica"
    );

    s.hero(ds).reset_hero();
    assert!(s.illusions_of(ds).is_empty());
}

#[test]
fn dark_seer_wall_replica_burns_twenty_four_mana_with_copied_diffusal() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [ds, axe, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DARK_SEER)
                .at(ARENA_WEST)
                .learn(AbilityId::WALL_OF_REPLICA, 1),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(250, 0))
                .item("item_diffusal_blade"),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(385, 0)),
        ])
        .build();
    s.disarm_all(&[ds, axe, sven], secs(10.0));
    let center = s.view(axe).pos;
    s.hero(ds)
        .cast_vector(
            AbilityId::WALL_OF_REPLICA,
            center,
            center + Vec2::from_ints(0, 300),
        )
        .until_cast_within(secs(1.0));
    s.wait_until(secs(1.0), "Wall replica spawned", |srv| {
        srv.find_unit(ds, |u| {
            u.team == Team::Radiant && u.hero == Some(HeroId::AXE)
        })
        .is_some()
    });
    let replica = s.require_unit(ds, |u| {
        u.team == Team::Radiant && u.hero == Some(HeroId::AXE)
    });
    assert!(s.unit_view(replica).has_item("item_diffusal_blade"));
    let mana_before = s.view(sven).mana;
    assert_eq!(mana_before, s.view(sven).max_mana);
    s.unit(replica).attack(sven).until_hit_within(secs(2.0));
    assert_eq!(mana_before - s.view(sven).mana, 24);
}

#[test]
fn dark_seer_shard_surge_accepts_alt_cast_to_disable_its_trail() {
    use bota_client_core::order_legality::Verdict;
    use bota_proto::AbilityId;
    use bota_proto::AbilitySlot;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Order;
    use bota_proto::RejectReason;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [ds, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DARK_SEER)
                .at(ARENA_WEST)
                .learn(AbilityId::SURGE, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(200, 0)),
        ])
        .build();
    let slot = s
        .view(ds)
        .abilities
        .iter()
        .position(|a| a.id == AbilityId::SURGE)
        .unwrap() as u8;
    let toggle = Order::ToggleAuto {
        slot: AbilitySlot(slot),
    };
    assert_eq!(
        s.hero(ds).assert_exact_parity(toggle),
        Verdict::Illegal(RejectReason::NotCastable)
    );
    s.hero(ds).shard();
    assert!(s.player(ds).has_shard());
    assert_eq!(s.hero(ds).assert_exact_parity(toggle), Verdict::Legal);
    s.hero(ds).toggle_auto(AbilityId::SURGE);
    s.hero(ds)
        .cast_on(AbilityId::SURGE, ds)
        .until_effect(ds, EffectId::DARK_SEER_SURGE);
    let mark = s.checkpoint();
    s.hero(ds).move_to(ARENA_WEST + Vec2::from_ints(450, 0));
    s.advance(secs(2.0));
    s.events_for(axe)
        .since(mark)
        .damaged(axe)
        .by_ability(AbilityId::SURGE)
        .assert_none();
}

#[test]
fn dark_seer_shard_surge_trail_overlapping_zones_do_not_stack_dps() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [ds, axe]) = TestServer::arena_duel_at(HeroId::DARK_SEER, HeroId::AXE, 200);
    s.hero(ds).shard().learn(AbilityId::SURGE, 1);
    let mark = s.checkpoint();
    s.hero(ds).cast_on(AbilityId::SURGE, ds).until_cast();
    s.hero(ds).move_to(east(ARENA_WEST, 520));
    s.advance(secs(2.0));
    let q = s
        .events_for(axe)
        .since(mark)
        .damaged(axe)
        .by(Inflictor::Ability(AbilityId::SURGE));
    let total = q.total();
    let times = q.times();
    assert!(!times.is_empty(), "Shard Surge Trail must damage Axe");
    let spacing_ok = times
        .windows(2)
        .all(|w| w[1].saturating_sub(w[0]) >= ms(460) && w[1].saturating_sub(w[0]) <= ms(540));
    assert!(total <= 60 && spacing_ok, "total={total}, times={times:?}");
}

#[test]
fn dark_seer_vacuum_strong_dispel_stops_pull() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::dist_units;
    use bota_testkit::east;
    use bota_testkit::secs;

    let center = east(ARENA_WEST, 100);
    let (mut s, [ds, axe, ab]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DARK_SEER)
                .at(east(ARENA_WEST, -200))
                .learn(AbilityId::VACUUM, 4),
            SeatSpec::dire(HeroId::AXE).at(east(ARENA_WEST, 450)),
            SeatSpec::dire(HeroId::ABADDON)
                .at(east(ARENA_WEST, 750))
                .learn(AbilityId::APHOTIC_SHIELD, 1)
                .facing(east(ARENA_WEST, 450)),
        ])
        .build();
    let mark = s.checkpoint();
    s.hero(ds)
        .cast_on(AbilityId::VACUUM, center)
        .until_effect(axe, EffectId::DARK_SEER_VACUUM);
    s.hero(ab)
        .cast_on(AbilityId::APHOTIC_SHIELD, axe)
        .until_cast();
    s.advance(secs(0.8));
    let dist = dist_units(s.view(axe).pos, center);
    let hits = s
        .events_for(axe)
        .since(mark)
        .damaged(axe)
        .by(Inflictor::Ability(AbilityId::VACUUM))
        .count();
    assert!(dist > 80 && hits > 0, "dist={dist}, hits={hits}");
}

/// M2 / heroes-01 H01-124: Dark Seer's Ion Shell on an ally must be a friendly buff
/// (survives allied basic dispel like Manta, removed by enemy basic dispel like Nullifier).
#[test]
fn dark_seer_ion_shell_on_ally_is_friendly_buff_not_hostile_debuff() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;

    let (mut s, [dark_seer, axe, lina]) = TestServer::arena([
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

    s.hero(dark_seer)
        .cast_on(AbilityId::ION_SHELL, axe)
        .until_effect(axe, EffectId::DARK_SEER_ION_SHELL);
    // Allied self-dispel (Manta) must NOT strip friendly Ion Shell.
    let _ = s.spawn_manta_illusions(axe);
    s.expect_effect(axe, EffectId::DARK_SEER_ION_SHELL);
    // Enemy basic dispel (Nullifier) MUST strip friendly Ion Shell.
    // Match real Axe by position since Manta illusions redact `player.unit` from enemy views.
    let axe_pos = s.view(axe).pos;
    let axe_seen = s.require_unit(lina, |u| u.hero == Some(HeroId::AXE) && u.pos == axe_pos);
    s.hero(lina)
        .use_item_on("item_nullifier", axe_seen)
        .until_cast();
    s.wait_effect_end(axe, EffectId::DARK_SEER_ION_SHELL);
    s.expect_no_effect(axe, EffectId::DARK_SEER_ION_SHELL);
}
