//! End-to-end causal tests for Centaur Warrunner.

use bota_core::Damage;
use bota_proto::{
    AbilityId as Ab, ControlKind, CreepTier, DamageKind, EffectId as Ef, Fixed, HeroId, Inflictor,
    ItemId, RuneKind, StatusFlags, TalentSlot, Team, UnitKind,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, dist_units, east, ms, offset, secs};

#[test]
fn centaur_horsepower_innate_str_ms_cap_and_break() {
    let (mut s, [cw, nyx]) = TestServer::arena_duel_at(HeroId::CENTAUR, HeroId::NYX_ASSASSIN, 400);
    s.hero(cw)
        .control(cw, ControlKind::Disarm, secs(30.0))
        .hold();
    s.hero(nyx).level(6).learn(Ab::VENDETTA, 1).hold();

    // Base MS 295 + 40% of 28 STR (11.2) = 306.2 MS.
    let ms_l1 = s.view(cw).move_speed;
    assert!(
        (ms_l1 - Fixed::from_ratio(3062, 10)).abs() <= Fixed::from_ratio(1, 100),
        "Horsepower adds 40% STR to MS: {ms_l1:?}"
    );

    // Pure Break (Nyx Vendetta, no 200 MS Silver Edge cap) disables Horsepower bonus MS (drops to 295).
    s.hero(nyx)
        .at(east(ARENA_WEST, 110))
        .cast(Ab::VENDETTA)
        .until_cast();
    s.hero(nyx).attack(cw);
    s.wait_for_status(cw, StatusFlags::BROKEN, secs(2.0));
    s.hero(nyx).at(east(ARENA_WEST, 1200)).hold();
    assert_eq!(s.view(cw).move_speed.to_int(), 295);
    s.wait_for_status_end(cw, StatusFlags::BROKEN, secs(5.5));

    // High STR + speed items respect standard 550 MS cap (7.39b removed 600 cap).
    s.hero(cw)
        .level(25)
        .item(ItemId::HEART)
        .item(ItemId::HEART)
        .item(ItemId::TRAVEL_BOOTS_2)
        .item(ItemId::YASHA);
    let (rid, rpos) = s.spawn_and_find_rune(cw, RuneKind::Haste, ARENA_WEST);
    s.hero(cw).at(rpos);
    s.advance(ms(50));
    s.hero(cw).take(rid);
    s.wait_for_effect(cw, Ef::RUNE_HASTE, secs(1.0));
    // Move off river onto dry mid-lane ground so Wandering Waters stream bonus does not raise the cap.
    s.hero(cw)
        .at(bota_proto::Vec2::from_ints(7000, 7000))
        .hold();
    s.advance(ms(100));
    assert_eq!(s.view(cw).move_speed.to_int(), 550);
}

#[test]
fn centaur_hoof_stomp_movable_windup_bkb_and_cancel() {
    let (mut s, [cw, foe]) = TestServer::arena_duel_at(HeroId::CENTAUR, HeroId::PUDGE, 450);
    s.hero(cw)
        .level(25)
        .learn(Ab::HOOF_STOMP, 4)
        .talent(TalentSlot(6))
        .control(cw, ControlKind::Disarm, secs(30.0))
        .hold();
    s.hero(foe)
        .control(foe, ControlKind::Disarm, secs(30.0))
        .hold();

    // Start Hoof Stomp at 450u (>325 radius), walk toward foe during 0.5s wind-up!
    let start = s.view(cw).pos;
    let foe_pos = s.view(foe).pos;
    let m1 = s.checkpoint();
    s.hero(cw).cast(Ab::HOOF_STOMP);
    s.wait_for_effect(cw, Ef::HOOF_STOMP_WINDUP, secs(0.3));
    s.hero(cw).move_to(foe_pos);
    s.wait_until(secs(1.0), "Hoof Stomp detonates", |s| {
        s.events_for(cw)
            .since(m1)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::HOOF_STOMP))
            .total()
            > 0
    });
    assert!(s.view(cw).pos.x > start.x + Fixed::from_int(80));
    assert_eq!(
        s.events_for(cw)
            .since(m1)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::HOOF_STOMP))
            .amounts(),
        [205]
    );
    assert!(s.view(foe).is_stunned());

    // 7.42 BKB: Magical damage (82) hits BKB'd enemy; stun attaches dormantly and activates when BKB ends.
    s.wait_for_status_end(foe, StatusFlags::STUNNED, secs(5.0));
    s.hero(cw).refresh_hero(true, true).hold();
    s.hero(foe)
        .set_pools(100, 100)
        .item("item_black_king_bar")
        .use_item("item_black_king_bar");
    s.advance(secs(7.8));
    let m2 = s.checkpoint();
    s.hero(cw).cast(Ab::HOOF_STOMP);
    s.wait_until(secs(1.0), "BKB Hoof Stomp detonates", |s| {
        s.events_for(cw)
            .since(m2)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::HOOF_STOMP))
            .total()
            > 0
    });
    assert_eq!(
        s.events_for(cw)
            .since(m2)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::HOOF_STOMP))
            .amounts(),
        [82]
    );
    assert!(!s.view(foe).is_stunned(), "stun dormant while BKB holds");
    s.wait_for_status_end(foe, StatusFlags::DEBUFF_IMMUNE, secs(2.0));
    assert!(
        s.view(foe).is_stunned(),
        "dormant Hoof Stomp stun activates when BKB ends"
    );

    // Stunning Centaur during wind-up cancels detonation.
    s.hero(cw).refresh_hero(true, true);
    let m3 = s.checkpoint();
    s.hero(cw).cast(Ab::HOOF_STOMP);
    s.wait_for_effect(cw, Ef::HOOF_STOMP_WINDUP, secs(0.3));
    s.hero(foe).stun(cw, secs(1.0));
    s.advance(secs(0.8));
    assert_eq!(
        s.events_for(cw)
            .since(m3)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::HOOF_STOMP))
            .total(),
        0,
        "stunning Centaur during wind-up cancels Hoof Stomp"
    );

    // Stop order during wind-up also cancels detonation without damaging or stunning foe.
    s.wait_for_status_end(cw, StatusFlags::STUNNED, secs(2.0));
    s.wait_for_status_end(foe, StatusFlags::STUNNED, secs(5.0));
    s.hero(cw).refresh_hero(true, true);
    let m4 = s.checkpoint();
    s.hero(cw)
        .cast(Ab::HOOF_STOMP)
        .until_effect(cw, Ef::HOOF_STOMP_WINDUP);
    s.hero(cw).stop();
    s.advance(secs(0.85));
    assert_eq!(
        s.events_for(cw)
            .since(m4)
            .damaged(foe)
            .by_ability(Ab::HOOF_STOMP)
            .total(),
        0,
        "stop order during wind-up cancels Hoof Stomp"
    );
    assert!(!s.view(foe).is_stunned());
}

#[test]
fn centaur_double_edge_str_nuke_nonlethal_self_bkb_and_shard() {
    let (mut s, [cw, foe]) = TestServer::arena_duel_at(HeroId::CENTAUR, HeroId::PUDGE, 150);
    s.hero(cw)
        .level(15)
        .learn(Ab::DOUBLE_EDGE, 4)
        .shard()
        .talent(TalentSlot(2))
        .control(cw, ControlKind::Disarm, secs(30.0))
        .hold();
    s.hero(foe)
        .control(foe, ControlKind::Disarm, secs(30.0))
        .hold();

    s.set_hp(cw, 10);
    let str0 = s.view(cw).attributes.strength.to_int();
    let m1 = s.checkpoint();
    s.hero(cw).cast_on(Ab::DOUBLE_EDGE, foe).until_cast();
    assert!(s.is_alive(cw), "Double Edge self-damage is non-lethal");
    assert!(s.view(cw).hp >= 1 && s.view(cw).hp <= 10);
    assert_eq!(
        s.events_for(cw)
            .since(m1)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::DOUBLE_EDGE))
            .amounts(),
        [356]
    );
    assert!(s.view(foe).has_effect(Ef::DOUBLE_EDGE_SLOW));
    assert!(s.view(cw).has_effect(Ef::DOUBLE_EDGE_BUFF));
    assert!(s.view(cw).attributes.strength.to_int() > str0);

    // Against BKB'd foe: deals 143 damage, still grants STR buff and dormant slow.
    let (mut s2, [cw2, foe2]) = TestServer::arena_duel_at(HeroId::CENTAUR, HeroId::PUDGE, 150);
    s2.hero(cw2)
        .level(15)
        .learn(Ab::DOUBLE_EDGE, 4)
        .shard()
        .talent(TalentSlot(2))
        .control(cw2, ControlKind::Disarm, secs(30.0))
        .hold();
    s2.hero(foe2)
        .item("item_black_king_bar")
        .use_item("item_black_king_bar")
        .until_completed()
        .control(foe2, ControlKind::Disarm, secs(30.0))
        .hold();
    let m2 = s2.checkpoint();
    s2.hero(cw2).cast_on(Ab::DOUBLE_EDGE, foe2).until_cast();
    assert_eq!(
        s2.events_for(cw2)
            .since(m2)
            .damaged(foe2)
            .by(Inflictor::Ability(Ab::DOUBLE_EDGE))
            .amounts(),
        [143]
    );
    assert!(s2.view(cw2).has_effect(Ef::DOUBLE_EDGE_BUFF));
    assert!(s2.view(foe2).has_effect(Ef::DOUBLE_EDGE_SLOW));
}

#[test]
fn centaur_retaliate_return_damage_break_and_talent() {
    let (mut s, [cw, foe, _breaker]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::CENTAUR).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 130)),
            SeatSpec::dire(HeroId::SVEN).at(east(ARENA_WEST, 900)),
        ])
        .build();
    s.hero(cw)
        .level(20)
        .learn(Ab::RETALIATE, 4)
        .talent(TalentSlot(5))
        .control(cw, ControlKind::Disarm, secs(30.0))
        .hold();
    let m1 = s.checkpoint();
    s.hero(foe).attack(cw);
    s.wait_until(secs(2.0), "Retaliate returns 114 damage", |s| {
        !s.events_for(cw)
            .since(m1)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::RETALIATE))
            .amounts()
            .is_empty()
    });
    assert_eq!(
        s.events_for(cw)
            .since(m1)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::RETALIATE))
            .amounts()[0],
        114
    );
    s.hero(foe).hold();

    // Break disables Retaliate.
    s.apply_silver_edge_break(cw);
    let m2 = s.checkpoint();
    s.hero(foe).attack(cw);
    s.wait_until(secs(2.0), "foe attacks broken Centaur", |s| {
        s.events_for(cw)
            .since(m2)
            .damaged(cw)
            .by_source_seat(foe)
            .by_attack()
            .total()
            > 0
    });
    assert_eq!(
        s.events_for(cw)
            .since(m2)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::RETALIATE))
            .total(),
        0,
        "Break disables Retaliate"
    );
}

#[test]
fn centaur_stampede_global_haste_trample_once_bkb_and_scepter() {
    let (mut s, [cw, foe]) = TestServer::arena_duel_at(HeroId::CENTAUR, HeroId::PUDGE, 150);
    s.hero(cw)
        .level(18)
        .learn(Ab::STAMPEDE, 3)
        .scepter()
        .control(cw, ControlKind::Disarm, secs(30.0))
        .hold();
    s.hero(foe)
        .control(foe, ControlKind::Disarm, secs(30.0))
        .hold();
    let courier = s.courier(cw).expect("Radiant courier present");

    let m1 = s.checkpoint();
    s.hero(cw).cast(Ab::STAMPEDE).until_cast();
    assert!(s.view(cw).has_effect(Ef::CENTAUR_STAMPEDE));
    assert!(!s.unit_view(courier).has_effect(Ef::CENTAUR_STAMPEDE));
    assert_eq!(s.view(cw).move_speed, Fixed::from_int(550));
    assert!(s.view(cw).is_phased());

    // Walk through foe -> tramples once.
    let fpos = s.view(foe).pos;
    s.hero(cw).move_to(east(fpos, 150));
    s.wait_until(secs(2.0), "Stampede tramples foe", |s| {
        s.events_for(cw)
            .since(m1)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::STAMPEDE))
            .total()
            > 0
    });
    assert!(s.view(foe).has_effect(Ef::CENTAUR_STAMPEDE_SLOW));

    // Walking back over the same enemy during the same Stampede must NOT trample twice.
    let m2 = s.checkpoint();
    s.hero(cw).move_to(ARENA_WEST);
    s.advance(secs(1.0));
    assert_eq!(
        s.events_for(cw)
            .since(m2)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::STAMPEDE))
            .total(),
        0,
        "Stampede tramples each enemy at most once per cast"
    );
}

#[test]
fn centaur_work_horse_and_hitch_a_ride_cart_and_teardown() {
    let mid = bota_proto::Vec2::from_ints(8192, 8192);
    let (mut s, [cw, ally, dire_lion, dire_tide, unmounted]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::CENTAUR).at(mid),
            SeatSpec::radiant(HeroId::LION).at(east(mid, 100)),
            SeatSpec::dire(HeroId::LION).at(east(mid, 250)),
            SeatSpec::dire(HeroId::TIDEHUNTER).at(offset(mid, 250, 100)),
            SeatSpec::radiant(HeroId::SVEN).at(offset(mid, 100, 30)),
        ])
        .build();
    s.hero(cw).level(18).learn(Ab::STAMPEDE, 3).scepter().hold();
    s.hero(dire_lion).level(6).learn(Ab::HEX, 1).hold();
    s.hero(dire_tide).level(6).learn(Ab::RAVAGE, 1).hold();
    s.hero(ally).hold();
    s.hero(unmounted).hold();

    assert_eq!(s.view(cw).ability_level(Ab::WORK_HORSE), Some(1));

    // Work Horse grants self-Stampede and reveals Hitch a Ride (`CENTAUR_MOUNT`).
    s.hero(cw).cast(Ab::WORK_HORSE).until_cast();
    assert_eq!(s.view(cw).ability_level(Ab::CENTAUR_MOUNT), Some(1));
    assert!(s.view(cw).has_effect(Ef::CENTAUR_WORK_HORSE));
    assert!(s.view(cw).has_effect(Ef::CENTAUR_STAMPEDE));

    // Hitch a Ride mounts ally -> invulnerable, in-world, ignores hostile Hex without spending mana/CD.
    s.hero(cw).cast_on(Ab::CENTAUR_MOUNT, ally).until_cast();
    assert!(s.view(ally).has_effect(Ef::CENTAUR_CART));
    assert!(s.view(ally).is_invulnerable());
    assert!(!s.view(ally).is_out_of_game());

    let lion_mp0 = s.view(dire_lion).mana;
    s.hero(dire_lion)
        .try_cast_on(Ab::HEX, ally)
        .expect_any_rejected();
    assert_eq!(s.view(dire_lion).mana, lion_mp0);
    assert!(s.view(dire_lion).ability_ready(Ab::HEX));

    // Positive control: Dire Lion Hex lands on unmounted Sven.
    s.hero(dire_lion).cast_on(Ab::HEX, unmounted).until_cast();
    assert!(s.view(unmounted).has_effect(Ef::LION_VOODOO));

    // Cart passenger ignores Move orders and follows Centaur.
    let cpos0 = s.view(cw).pos;
    let _ = s.hero(ally).try_move_to(east(cpos0, 800));
    s.hero(cw).move_to(east(cpos0, -300));
    s.advance(secs(0.65));
    assert!(s.view(cw).pos.x < cpos0.x);
    assert!(dist_units(s.view(ally).pos, s.view(cw).pos) <= 120);

    // AoE Ravage deals 0 damage and no stun to passenger, while damaging and stunning Centaur!
    let mr = s.checkpoint();
    s.hero(dire_tide).cast(Ab::RAVAGE).until_cast();
    s.wait_for_effect(cw, Ef::TIDEHUNTER_RAVAGE, secs(2.0));
    assert_eq!(s.events_for(cw).since(mr).damaged(ally).total(), 0);
    assert!(!s.view(ally).has_effect(Ef::TIDEHUNTER_RAVAGE));
    assert!(s.events_for(cw).since(mr).damaged(cw).total() > 0);

    // ResetHero releases cart passenger cleanly.
    s.hero(cw).reset_hero();
    assert!(!s.view(ally).has_effect(Ef::CENTAUR_CART));
}

#[test]
fn retaliate_answers_an_attack_when_it_hits_and_not_one_disjointed_in_flight() {
    let run = |disjoint: bool| {
        let (mut s, [cw, lina]) = TestServer::arena_duel_at(HeroId::CENTAUR, HeroId::LINA, 550);
        s.hero(cw)
            .level(20)
            .learn(Ab::RETALIATE, 4)
            .item(ItemId::BLINK_DAGGER)
            .control(cw, ControlKind::Disarm, secs(30.0))
            .hold();
        let mark = s.checkpoint();
        s.hero(lina).attack(cw);
        s.wait_until(secs(2.0), "Lina projectile in flight", |s| {
            !s.view_of(cw).projectiles.is_empty()
        });
        if disjoint {
            s.hero(cw)
                .use_item_on(ItemId::BLINK_DAGGER, east(ARENA_WEST, -600));
        }
        s.hero(lina)
            .control(lina, ControlKind::Disarm, secs(10.0))
            .hold();
        s.advance(secs(1.5));
        s.events_for(cw)
            .since(mark)
            .damaged(lina)
            .by(Inflictor::Ability(Ab::RETALIATE))
            .amounts()
    };
    assert_eq!(run(false).len(), 1);
    assert!(
        run(true).is_empty(),
        "disjointed shot never triggers Retaliate"
    );
}

#[test]
fn retaliate_deals_half_its_damage_to_a_tower() {
    let (mut s, [cw, _]) = TestServer::arena_duel_at(HeroId::CENTAUR, HeroId::PUDGE, 2000);
    let tower = s.tower(cw, Team::Dire, 1, 1);
    let tpos = s.unit_view(tower).pos;
    s.hero(cw)
        .level(20)
        .learn(Ab::RETALIATE, 4)
        .at(east(tpos, -400))
        .control(cw, ControlKind::Disarm, secs(30.0))
        .hold();

    let mark = s.checkpoint();
    s.wait_until(
        secs(3.5),
        "tower attacks Centaur and takes half Retaliate",
        |s| {
            !s.events_for(cw)
                .since(mark)
                .damaged_unit(tower.id())
                .by(Inflictor::Ability(Ab::RETALIATE))
                .amounts()
                .is_empty()
        },
    );
    let dealt = s
        .events_for(cw)
        .since(mark)
        .damaged_unit(tower.id())
        .by(Inflictor::Ability(Ab::RETALIATE))
        .amounts()[0];
    let strength = s.view(cw).attributes.strength.to_int();
    let full = 45 + strength * 35 / 100;
    let armor = s.unit_view(tower).armor;
    let expected = Damage::whole(full / 2)
        .mitigate(DamageKind::Physical, armor, 0)
        .floor();
    assert!(
        (dealt - expected).abs() <= 2,
        "half of {full} after tower armor = {expected}, got {dealt}"
    );
}

#[test]
fn shard_double_edge_slows_the_enemy_heroes_it_hits_and_no_creep() {
    let (mut s, [cw, foe]) = TestServer::arena_duel_at(HeroId::CENTAUR, HeroId::PUDGE, 150);
    s.hero(cw)
        .level(15)
        .learn(Ab::DOUBLE_EDGE, 4)
        .shard()
        .control(cw, ControlKind::Disarm, secs(30.0))
        .hold();
    s.hero(foe)
        .control(foe, ControlKind::Disarm, secs(30.0))
        .hold();
    let creep = s.spawn_demo_lane_creep(
        cw,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        offset(s.view(foe).pos, 0, 60),
    );
    s.unit(creep).hold();

    let mark = s.checkpoint();
    s.hero(cw).cast_on(Ab::DOUBLE_EDGE, foe).until_cast();
    assert!(s.view(foe).has_effect(Ef::DOUBLE_EDGE_SLOW));
    assert!(
        s.events_for(cw)
            .since(mark)
            .damaged_unit(creep.id())
            .total()
            > 0
    );
    assert!(!s.unit_view(creep).has_effect(Ef::DOUBLE_EDGE_SLOW));
}

#[test]
fn centaur_horsepower_respects_550_move_speed_cap() {
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_testkit::TestServer;
    use bota_testkit::ms;

    let (mut s, [ct, _axe]) = TestServer::arena_duel_at(HeroId::CENTAUR, HeroId::AXE, 3000);
    s.hero(ct)
        .level(30)
        .item("item_heart")
        .item("item_heart")
        .item("item_wind_waker")
        .item("item_sange_and_yasha")
        .item("item_ancient_janggo")
        .item("item_smoke_of_deceit");
    s.hero(ct).use_item("item_ancient_janggo");
    s.hero(ct).use_item("item_smoke_of_deceit");
    s.advance(ms(170));
    assert!(s.view(ct).move_speed <= Fixed::from_int(550));
}

#[test]
fn centaur_double_edge_shard_applies_strength_before_damage_and_scales_linearly() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [ct, axe]) = TestServer::arena_duel_at(HeroId::CENTAUR, HeroId::AXE, 150);
    s.hero(ct)
        .level(25)
        .learn(AbilityId::DOUBLE_EDGE, 4)
        .item("item_aghanims_shard")
        .item("item_heart")
        .item("item_heart")
        .item("item_heart");
    s.hero(axe)
        .level(25)
        .item("item_vitality_booster")
        .item("item_vitality_booster")
        .item("item_vitality_booster");
    s.advance(secs(0.3));
    let base_str = s.view(ct).attributes.strength;
    let axe_mr = s.view(axe).magic_resist;
    let mark = s.checkpoint();
    s.hero(ct).cast_on(AbilityId::DOUBLE_EDGE, axe).until_hit();
    let dmg = s
        .events_for(axe)
        .since(mark)
        .damaged(axe)
        .by(Inflictor::Ability(AbilityId::DOUBLE_EDGE))
        .amounts()[0];
    let str1 = s.view(ct).attributes.strength;
    let gain1 = str1 - base_str;
    assert!(gain1 > Fixed::ZERO && s.view(ct).has_effect(EffectId::DOUBLE_EDGE_BUFF));

    let expected = |st: Fixed| -> i32 {
        let raw = 330 * 65536_i64 + (i64::from(st.raw) * 135) / 100;
        let post_mr = (raw * i64::from(Fixed::ONE.raw - axe_mr.raw)) / 65536;
        ((post_mr + 32768) / 65536) as i32
    };
    assert!(
        (dmg - expected(str1)).abs() <= 1,
        "dmg={dmg}, exp={}",
        expected(str1)
    );

    s.hero(ct)
        .refresh()
        .cast_on(AbilityId::DOUBLE_EDGE, axe)
        .until_hit();
    let gain2 = s.view(ct).attributes.strength - str1;
    assert!(
        (gain2.raw - gain1.raw).abs() <= 1,
        "gain1={gain1}, gain2={gain2}"
    );
}

#[test]
fn centaur_hitch_a_ride_persists_through_blink_dagger() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::secs;

    let (mut s, [ct, sven, _axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::CENTAUR)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::STAMPEDE, 1)
                .item("item_ultimate_scepter")
                .item("item_blink"),
            SeatSpec::radiant(HeroId::SVEN).at(east(ARENA_WEST, 120)),
            SeatSpec::dire(HeroId::AXE).at(east(ARENA_WEST, 600)),
        ])
        .build();
    s.hero(ct).cast(AbilityId::WORK_HORSE).until_cast();
    s.hero(ct)
        .cast_on(AbilityId::CENTAUR_MOUNT, sven)
        .until_effect(sven, EffectId::CENTAUR_CART);
    let dest = east(s.view(ct).pos, 1000);
    s.hero(ct).use_item_on("item_blink", dest).until_cast();
    s.advance(secs(0.3));
    assert!(s.view(sven).has_effect(EffectId::CENTAUR_CART));
}

#[test]
fn centaur_work_horse_stampede_uses_stampede_duration() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [ct, _axe]) = TestServer::arena_duel_at(HeroId::CENTAUR, HeroId::AXE, 400);
    s.hero(ct)
        .level(6)
        .learn(AbilityId::STAMPEDE, 1)
        .item("item_ultimate_scepter")
        .cast(AbilityId::WORK_HORSE)
        .until_effect(ct, EffectId::CENTAUR_WORK_HORSE);
    assert!(s.view(ct).has_effect(EffectId::CENTAUR_STAMPEDE));
    s.advance(secs(3.25));
    assert!(s.view(ct).has_effect(EffectId::CENTAUR_STAMPEDE));
    assert!(s.view(ct).has_effect(EffectId::CENTAUR_WORK_HORSE));
    s.advance(secs(0.45));
    assert!(s.view(ct).has_effect(EffectId::CENTAUR_WORK_HORSE));
    assert!(!s.view(ct).has_effect(EffectId::CENTAUR_STAMPEDE));
}

/// M8 / heroes-01 H01-086: Centaur Warrunner's Horsepower innate must NOT stack with Boots of Speed.
#[test]
fn centaur_horsepower_does_not_stack_with_boots() {
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;

    let (mut s, [centaur, _axe]) = TestServer::arena([
        Seat::rad(HeroId::CENTAUR)
            .level(20)
            .max_abilities()
            .item(ItemId::HEART),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .build();

    let ms_without_boots = s.view(centaur).move_speed;
    s.hero(centaur).item(ItemId::BOOTS);
    assert_eq!(
        s.view(centaur).move_speed,
        ms_without_boots,
        "Dota 7.42a: Centaur Horsepower must NOT stack with Boots of Speed"
    );
}
