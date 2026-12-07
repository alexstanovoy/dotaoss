//! Causal, protocol-only migration of `ancient_apparition.rs` (14 tests).

use bota_proto::{
    AbilityId, Aim, ControlKind, CreepTier, EffectId, Fixed, HeroId, Inflictor, ItemId, Order,
    StatusFlags, TalentSlot, Team, UnitKind,
};
use bota_testkit::{ARENA_WEST, TestServer, east, ms, secs};

#[test]
fn cold_feet_dot_freeze_break_distance_leash_aoe_linkens_lotus_and_bkb() {
    // 1. Stationary target: 10% slow, DoT > 150, then frozen after 4s.
    let (mut s, [aa, foe]) =
        TestServer::arena_duel_at(HeroId::ANCIENT_APPARITION, HeroId::PUDGE, 500);
    s.hero(aa).level(25).learn(AbilityId::COLD_FEET, 4).control(
        aa,
        ControlKind::Disarm,
        secs(20.0),
    );
    s.hero(foe).control(foe, ControlKind::Disarm, secs(20.0));
    let hp0 = s.view(foe).hp;
    let ms0 = s.view(foe).move_speed.to_int();
    s.hero(aa)
        .cast_on(AbilityId::COLD_FEET, foe)
        .until_effect(foe, EffectId::COLD_FEET);
    assert_eq!(s.view(foe).move_speed.to_int(), ms0 * 90 / 100);
    s.wait_for_effect(foe, EffectId::COLD_FEET_FREEZE, secs(4.5));
    assert!(s.view(foe).has_status(StatusFlags::STUNNED));
    assert!(hp0 - s.view(foe).hp > 150);

    // 2. Break distance > 800u breaks Cold Feet without freezing.
    let (mut s, [aa, foe]) =
        TestServer::arena_duel_at(HeroId::ANCIENT_APPARITION, HeroId::PUDGE, 500);
    s.hero(aa).level(25).learn(AbilityId::COLD_FEET, 4).control(
        aa,
        ControlKind::Disarm,
        secs(20.0),
    );
    s.hero(aa)
        .cast_on(AbilityId::COLD_FEET, foe)
        .until_effect(foe, EffectId::COLD_FEET);
    let __v1 = s.view(foe).pos;
    s.hero(foe).at(east(__v1, 950));
    s.wait_for_effect_end(foe, EffectId::COLD_FEET, secs(0.3));
    s.advance(secs(4.3));
    assert!(!s.view(foe).has_effect(EffectId::COLD_FEET_FREEZE));

    // 3. L20L (slot 4) leashes; L25R (slot 7) hits nearby enemies in 450 AoE.
    let (mut s, [aa, foe]) =
        TestServer::arena_duel_at(HeroId::ANCIENT_APPARITION, HeroId::PUDGE, 500);
    s.hero(aa)
        .level(25)
        .learn(AbilityId::COLD_FEET, 4)
        .talent(TalentSlot(4))
        .talent(TalentSlot(7))
        .control(aa, ControlKind::Disarm, secs(10.0));
    let creep = s.spawn_demo_lane_creep(
        aa,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        east(s.view(foe).pos, 250),
    );
    let __v1 = s.view(foe).pos;
    s.hero(aa)
        .cast_on(AbilityId::COLD_FEET, __v1)
        .until_effect(foe, EffectId::COLD_FEET);
    assert!(s.view(foe).has_status(StatusFlags::LEASHED));
    assert!(s.unit_view(creep).has_effect(EffectId::COLD_FEET));

    // 4. Linken's blocks Cold Feet.
    let (mut s, [aa, foe]) =
        TestServer::arena_duel_at(HeroId::ANCIENT_APPARITION, HeroId::PUDGE, 500);
    s.hero(aa).level(25).learn(AbilityId::COLD_FEET, 4);
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    s.hero(aa).cast_on(AbilityId::COLD_FEET, foe).until_cast();
    assert!(!s.view(foe).has_effect(EffectId::COLD_FEET));

    // 5. Lotus Orb reflects Cold Feet onto AA.
    let (mut s, [aa, foe]) =
        TestServer::arena_duel_at(HeroId::ANCIENT_APPARITION, HeroId::PUDGE, 500);
    s.hero(aa).level(25).learn(AbilityId::COLD_FEET, 4);
    s.hero(foe)
        .item(ItemId::LOTUS_ORB)
        .use_item_on(ItemId::LOTUS_ORB, foe);
    s.hero(aa)
        .cast_on(AbilityId::COLD_FEET, foe)
        .until_effect(foe, EffectId::COLD_FEET);
    assert!(s.view(aa).has_effect(EffectId::COLD_FEET));

    // 6. 7.42 BKB: Magical DoT hits BKB'd enemy; freeze debuff attaches.
    let (mut s, [aa, foe]) =
        TestServer::arena_duel_at(HeroId::ANCIENT_APPARITION, HeroId::PUDGE, 500);
    s.hero(aa).level(25).learn(AbilityId::COLD_FEET, 4).control(
        aa,
        ControlKind::Disarm,
        secs(10.0),
    );
    s.hero(foe).spell_immune(secs(10.0));
    let hp0 = s.view(foe).hp;
    s.hero(aa).cast_on(AbilityId::COLD_FEET, foe);
    s.wait_for_effect(foe, EffectId::COLD_FEET_FREEZE, secs(4.5));
    assert!(s.view(foe).hp < hp0);
}

#[test]
fn ice_vortex_slow_mr_drag_dot_and_bkb() {
    let (mut s, [aa, foe]) =
        TestServer::arena_duel_at(HeroId::ANCIENT_APPARITION, HeroId::PUDGE, 400);
    s.hero(aa)
        .level(10)
        .learn(AbilityId::ICE_VORTEX, 4)
        .control(aa, ControlKind::Disarm, secs(10.0));
    s.hero(foe).control(foe, ControlKind::Disarm, secs(10.0));
    let start = s.view(foe).pos;
    let hp0 = s.view(foe).hp;
    let ms0 = s.view(foe).move_speed.to_int();
    let mr0 = (i64::from(s.view(foe).magic_resist.raw) * 10_000 / i64::from(Fixed::ONE.raw)) as i32;

    s.hero(aa)
        .cast_on(AbilityId::ICE_VORTEX, east(start, 180))
        .until_effect(foe, EffectId::ICE_VORTEX);
    s.advance(secs(1.5));
    assert_eq!(s.view(foe).move_speed.to_int(), ms0 * 75 / 100);
    let mr1 = (i64::from(s.view(foe).magic_resist.raw) * 10_000 / i64::from(Fixed::ONE.raw)) as i32;
    let expected_mr = 10_000 - (10_000 - mr0) * 120 / 100;
    assert!(
        (mr1 - expected_mr).abs() <= 5,
        "mr1={mr1}, exp={expected_mr}"
    );
    assert!(s.view(foe).hp < hp0);
    assert_eq!(s.view(foe).pos, start);

    // BKB'd enemy still takes Ice Vortex Magical DoT and is not dragged.
    let (mut s2, [aa2, foe2]) =
        TestServer::arena_duel_at(HeroId::ANCIENT_APPARITION, HeroId::PUDGE, 400);
    s2.hero(aa2)
        .level(10)
        .learn(AbilityId::ICE_VORTEX, 4)
        .control(aa2, ControlKind::Disarm, secs(10.0));
    s2.hero(foe2).spell_immune(secs(10.0));
    let pos2 = s2.view(foe2).pos;
    let hp2 = s2.view(foe2).hp;
    s2.hero(aa2).cast_on(AbilityId::ICE_VORTEX, east(pos2, 150));
    s2.advance(secs(1.5));
    assert!(s2.view(foe2).hp < hp2 && s2.view(foe2).pos == pos2);
}

#[test]
fn chilling_touch_manual_autocast_range_scepter_zero_cd_and_miss_safety() {
    let (mut s, [aa, foe]) =
        TestServer::arena_duel_at(HeroId::ANCIENT_APPARITION, HeroId::PUDGE, 780);
    s.hero(aa)
        .level(15)
        .learn(AbilityId::CHILLING_TOUCH, 4)
        .hold();
    s.hero(foe).hold();
    s.hero(aa).toggle_auto(AbilityId::CHILLING_TOUCH);
    assert_eq!(s.view(aa).attack_range.to_int(), 675 + 150);
    s.hero(aa).talent(TalentSlot(1)); // L10R +300 range
    assert_eq!(s.view(aa).attack_range.to_int(), 675 + 150 + 300);
    s.hero(aa).toggle_auto(AbilityId::CHILLING_TOUCH);

    let hp0 = s.view(foe).hp;
    s.hero(aa)
        .cast_on(AbilityId::CHILLING_TOUCH, foe)
        .until_effect(foe, EffectId::CHILLING_TOUCH_SLOW);
    assert!(hp0 - s.view(foe).hp > 120);

    // Scepter sets Chilling Touch cooldown to 0.
    s.hero(aa).scepter().refresh_hero(true, true);
    s.hero(aa)
        .cast_on(AbilityId::CHILLING_TOUCH, foe)
        .until_cast();
    assert_eq!(
        s.view(aa)
            .ability_cooldown_remaining(AbilityId::CHILLING_TOUCH),
        secs(0.0)
    );

    // 100% evasion (Windrun) prevents Chilling Touch bonus damage and slow.
    let (mut s2, [aa2, foe2]) =
        TestServer::arena_duel_at(HeroId::ANCIENT_APPARITION, HeroId::WINDRUNNER, 780);
    s2.hero(aa2).level(15).learn(AbilityId::CHILLING_TOUCH, 4);
    s2.hero(foe2)
        .level(7)
        .learn(AbilityId::WINDRUN, 4)
        .cast(AbilityId::WINDRUN)
        .until_cast();
    let hp_miss = s2.view(foe2).hp;
    s2.hero(aa2).cast_on(AbilityId::CHILLING_TOUCH, foe2);
    s2.advance(secs(1.3));
    assert!(s2.view(foe2).hp >= hp_miss);
    assert!(!s2.view(foe2).has_effect(EffectId::CHILLING_TOUCH_SLOW));
}

#[test]
fn bone_chill_innate_str_loss_scepter_talent_slow_and_break() {
    let (mut s, [aa, foe]) =
        TestServer::arena_duel_at(HeroId::ANCIENT_APPARITION, HeroId::PUDGE, 400);
    s.hero(aa)
        .level(15)
        .learn(AbilityId::COLD_FEET, 4)
        .scepter()
        .talent(TalentSlot(3))
        .control(aa, ControlKind::Disarm, secs(10.0));
    let str0 = s.view(foe).attributes.strength;
    let ms0 = s.view(foe).move_speed;
    s.hero(aa)
        .cast_on(AbilityId::COLD_FEET, foe)
        .until_effect(foe, EffectId::BONE_CHILL_DEBUFF);
    assert!(s.view(foe).attributes.strength < str0);
    assert!(s.view(foe).move_speed < ms0);

    // Break disables Bone Chill application.
    let (mut s2, [aa2, foe2]) =
        TestServer::arena_duel_at(HeroId::ANCIENT_APPARITION, HeroId::PUDGE, 400);
    s2.hero(aa2)
        .level(15)
        .learn(AbilityId::COLD_FEET, 4)
        .control(aa2, ControlKind::Disarm, secs(10.0));
    s2.apply_silver_edge_break(aa2);
    s2.hero(aa2)
        .cast_on(AbilityId::COLD_FEET, foe2)
        .until_cast();
    s2.advance(secs(0.8));
    assert!(!s2.view(foe2).has_effect(EffectId::BONE_CHILL_DEBUFF));
}

#[test]
fn ice_blast_tracer_release_no_heal_shatter_bkb_pierce_shard_and_teardown() {
    let (mut s, [aa, foe]) =
        TestServer::arena_duel_at(HeroId::ANCIENT_APPARITION, HeroId::PUDGE, 600);
    s.hero(aa)
        .level(25)
        .learn(AbilityId::COLD_FEET, 4)
        .learn(AbilityId::ICE_BLAST, 3)
        .shard()
        .control(aa, ControlKind::Disarm, secs(15.0));
    s.hero(foe).item(ItemId::HEALING_SALVE).hold();
    let target = s.view(foe).pos;
    s.hero(aa)
        .cast_on(AbilityId::ICE_BLAST, target)
        .until_cast();
    s.advance(secs(0.4));
    s.hero(aa).cast(AbilityId::ICE_BLAST_RELEASE).until_cast();
    s.wait_for_effect(foe, EffectId::COLD_FEET_FREEZE, secs(2.0));
    assert!(s.view(foe).has_effect(EffectId::ICE_BLAST));
    assert_eq!(s.view(foe).hp_regen, Fixed::ZERO);

    // Wait for Cold Feet freeze stun to end while Frostbitten (10s) stays active, then Salve heals 0.
    s.wait_for_effect_end(foe, EffectId::COLD_FEET_FREEZE, secs(5.0));
    assert!(s.view(foe).has_effect(EffectId::ICE_BLAST));
    let hp_frozen = s.view(foe).hp;
    s.hero(foe).use_item_on(ItemId::HEALING_SALVE, foe);
    s.advance(secs(0.4));
    assert!(s.view(foe).hp <= hp_frozen);

    // BKB piercing + Shatter below 14% HP.
    let (mut s2, [aa2, foe2]) =
        TestServer::arena_duel_at(HeroId::ANCIENT_APPARITION, HeroId::PUDGE, 600);
    s2.hero(aa2)
        .level(25)
        .learn(AbilityId::ICE_BLAST, 3)
        .control(aa2, ControlKind::Disarm, secs(10.0));
    s2.hero(foe2).spell_immune(secs(10.0)).set_pools(10, 100);
    let target2 = s2.view(foe2).pos;
    s2.hero(aa2)
        .cast_on(AbilityId::ICE_BLAST, target2)
        .until_cast();
    s2.advance(secs(0.4));
    s2.hero(aa2)
        .cast(AbilityId::ICE_BLAST_RELEASE)
        .until_death_of(foe2);

    // ResetHero cleans up active tracer and Ice Vortex ground zone.
    let (mut s3, [aa3, foe3]) =
        TestServer::arena_duel_at(HeroId::ANCIENT_APPARITION, HeroId::PUDGE, 600);
    s3.hero(aa3)
        .level(25)
        .learn(AbilityId::ICE_VORTEX, 4)
        .learn(AbilityId::ICE_BLAST, 3)
        .face_toward(foe3);
    let pos3 = s3.view(foe3).pos;
    s3.hero(foe3).hold();
    s3.hero(aa3)
        .cast_on(AbilityId::ICE_VORTEX, pos3)
        .until_effect(foe3, EffectId::ICE_VORTEX);
    s3.hero(aa3)
        .cast_on(AbilityId::ICE_BLAST, pos3)
        .until_cast();
    assert!(
        s3.view(aa3)
            .try_ability(AbilityId::ICE_BLAST_RELEASE)
            .is_some()
    );
    s3.hero(aa3).reset_hero();
    s3.wait_for_effect_end(foe3, EffectId::ICE_VORTEX, secs(1.2));
    assert!(
        s3.view(aa3)
            .try_ability(AbilityId::ICE_BLAST_RELEASE)
            .is_none()
    );
}

#[test]
fn frostbitten_blocks_healing_and_regen_through_debuff_immunity() {
    let (mut s, [aa, foe]) =
        TestServer::arena_duel_at(HeroId::ANCIENT_APPARITION, HeroId::PUDGE, 600);
    s.hero(aa).level(18).learn(AbilityId::ICE_BLAST, 3).control(
        aa,
        ControlKind::Disarm,
        secs(10.0),
    );
    s.hero(foe)
        .hold()
        .item("item_black_king_bar")
        .item("item_cheese")
        .use_item("item_black_king_bar");
    let pos = s.view(foe).pos;
    s.hero(aa).cast_on(AbilityId::ICE_BLAST, pos).until_cast();
    s.advance(secs(0.4));
    s.hero(aa).cast(AbilityId::ICE_BLAST_RELEASE).until_cast();
    s.advance(secs(1.2));
    assert!(s.view(foe).has_effect(EffectId::ICE_BLAST));
    assert!(s.view(foe).has_status(StatusFlags::DEBUFF_IMMUNE));
    assert_eq!(s.view(foe).hp_regen, Fixed::ZERO);
    let hp = s.view(foe).hp;
    assert!(hp > 0 && hp < s.view(foe).max_hp);
    s.hero(foe).use_item("item_cheese").until_cast();
    assert_eq!(s.view(foe).hp, hp);
}

#[test]
fn ice_blast_release_is_synced_without_spending_a_skill_point() {
    let (mut s, [aa, foe]) =
        TestServer::arena_duel_at(HeroId::ANCIENT_APPARITION, HeroId::PUDGE, 600);
    s.hero(aa).level(6).hold();
    s.hero(foe).hold();
    assert!(
        s.view(aa)
            .try_ability(AbilityId::ICE_BLAST_RELEASE)
            .is_none()
    );
    // Spend all 6 skill points (3 Q + 2 W + 1 R = 6) -> 0 skill points left, yet Release syncs to L1!
    let q_slot = s
        .view(aa)
        .try_ability_slot(AbilityId::COLD_FEET)
        .expect("q");
    let w_slot = s
        .view(aa)
        .try_ability_slot(AbilityId::ICE_VORTEX)
        .expect("w");
    let ult_slot = s
        .view(aa)
        .try_ability_slot(AbilityId::ICE_BLAST)
        .expect("ult");
    for _ in 0..3 {
        s.hero(aa).order(Order::Learn { slot: q_slot });
    }
    for _ in 0..2 {
        s.hero(aa).order(Order::Learn { slot: w_slot });
    }
    s.hero(aa).order(Order::Learn { slot: ult_slot });
    assert_eq!(s.view(aa).ability_level(AbilityId::ICE_BLAST), Some(1));
    assert_eq!(
        s.view(aa).ability(AbilityId::ICE_VORTEX).learnable,
        Some(false)
    );
    let target = s.view(foe).pos;
    s.hero(aa)
        .cast_on(AbilityId::ICE_BLAST, target)
        .until_cast();
    assert_eq!(
        s.view(aa).ability_level(AbilityId::ICE_BLAST_RELEASE),
        Some(1)
    );
    s.hero(aa).cast(AbilityId::ICE_BLAST_RELEASE).until_cast();
}

#[test]
fn scepter_chilling_touch_manual_cast_waits_for_attack_windup_and_cooldown() {
    let (mut s, [aa, foe]) =
        TestServer::arena_duel_at(HeroId::ANCIENT_APPARITION, HeroId::PUDGE, 780);
    s.hero(aa)
        .level(15)
        .learn(AbilityId::CHILLING_TOUCH, 4)
        .scepter();
    let mp0 = s.view(aa).mana;
    s.hero(aa).cast_on(AbilityId::CHILLING_TOUCH, foe);
    s.advance(ms(100));
    assert!(s.view(aa).mana >= mp0, "mana is spent at attack point");
    s.wait_until(secs(0.7), "first attack spends mana", |s| {
        s.view(aa).mana < mp0
    });
    let mp1 = s.view(aa).mana;
    s.hero(aa).cast_on(AbilityId::CHILLING_TOUCH, foe);
    s.advance(ms(350));
    assert!(
        s.view(aa).mana >= mp1,
        "second cast waits for attack cooldown"
    );
    s.wait_until(secs(1.5), "second attack launches when ready", |s| {
        s.view(aa).mana < mp1
    });
}

#[test]
fn chilling_touch_landed_bonus_damage_applies_one_bone_chill_stack() {
    let (mut s, [aa, foe]) =
        TestServer::arena_duel_at(HeroId::ANCIENT_APPARITION, HeroId::PUDGE, 780);
    s.hero(aa)
        .level(15)
        .learn(AbilityId::CHILLING_TOUCH, 4)
        .cast_on(AbilityId::CHILLING_TOUCH, foe)
        .until_effect(foe, EffectId::BONE_CHILL_DEBUFF);
    assert_eq!(
        s.view(foe).effect_stacks(EffectId::BONE_CHILL_DEBUFF),
        Some(1)
    );
}

#[test]
fn chilling_touch_autocast_range_tracks_readiness_and_matches_manual_range() {
    let (mut s, [aa, foe]) =
        TestServer::arena_duel_at(HeroId::ANCIENT_APPARITION, HeroId::PUDGE, 780);
    s.hero(aa)
        .level(15)
        .learn(AbilityId::CHILLING_TOUCH, 4)
        .hold();
    s.hero(foe).hold();
    assert_eq!(s.view(aa).attack_range.to_int(), 675);
    s.hero(aa).toggle_auto(AbilityId::CHILLING_TOUCH);
    assert_eq!(s.view(aa).attack_range.to_int(), 825);
    // Attack puts Chilling Touch on cooldown -> attack range reverts to 675.
    s.hero(aa).attack(foe).until_launched();
    assert!(
        s.view(aa)
            .ability_cooldown_remaining(AbilityId::CHILLING_TOUCH)
            > secs(0.0)
    );
    assert_eq!(s.view(aa).attack_range.to_int(), 675);
    // Manual cast also works from 780u (beyond 675 base range, within 825 Chilling Touch range).
    s.hero(aa)
        .toggle_auto(AbilityId::CHILLING_TOUCH)
        .refresh_hero(true, true)
        .cast_on(AbilityId::CHILLING_TOUCH, foe)
        .until_effect(foe, EffectId::CHILLING_TOUCH_SLOW);
}

#[test]
fn cold_feet_deals_every_point_of_an_odd_damage_per_second() {
    let (mut s, [aa, _foe]) =
        TestServer::arena_duel_at(HeroId::ANCIENT_APPARITION, HeroId::PUDGE, 1500);
    s.hero(aa).level(25).learn(AbilityId::COLD_FEET, 1).control(
        aa,
        ControlKind::Disarm,
        secs(10.0),
    );
    let creep = s.spawn_demo_lane_creep(
        aa,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        east(ARENA_WEST, 300),
    );
    let mark = s.checkpoint();
    s.hero(aa).cast_on(AbilityId::COLD_FEET, creep);
    s.advance(secs(6.0));
    assert_eq!(
        s.events_for(aa)
            .since(mark)
            .damaged_unit(creep.id())
            .by(Inflictor::Ability(AbilityId::COLD_FEET))
            .total(),
        100
    );
}

#[test]
fn cold_feet_beats_follow_the_landing_by_one_then_sixteen_then_fifteen_ticks_each_and_freezes_at_121()
 {
    let (mut s, [aa, _foe]) =
        TestServer::arena_duel_at(HeroId::ANCIENT_APPARITION, HeroId::PUDGE, 1500);
    s.hero(aa).level(25).learn(AbilityId::COLD_FEET, 1).control(
        aa,
        ControlKind::Disarm,
        secs(10.0),
    );
    let creep = s.spawn_demo_lane_creep(
        aa,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        east(ARENA_WEST, 300),
    );
    let mark = s.checkpoint();
    s.hero(aa).cast_on(AbilityId::COLD_FEET, creep);
    s.wait_until(secs(1.0), "Cold Feet lands on creep", |s| {
        s.unit_view(creep).has_effect(EffectId::COLD_FEET)
    });
    let landed = s.game_time();
    s.wait_until(secs(5.0), "Cold Feet freezes creep", |s| {
        s.unit_view(creep).has_effect(EffectId::COLD_FEET_FREEZE)
    });
    let frozen = s.game_time();
    assert!(!s.unit_view(creep).has_effect(EffectId::COLD_FEET));
    let freeze_dt = frozen.saturating_sub(landed);
    assert!(
        (ms(3980)..=ms(4100)).contains(&freeze_dt),
        "freeze_dt={freeze_dt:?}"
    );
    let q = s
        .events_for(aa)
        .since(mark)
        .damaged_unit(creep.id())
        .by(Inflictor::Ability(AbilityId::COLD_FEET));
    assert_eq!(q.amounts(), [12, 13, 12, 13, 12, 13, 12, 13]);
}

#[test]
fn an_autocast_chilling_touch_spends_soul_ring_mana_first() {
    let (mut s, [aa, foe]) =
        TestServer::arena_duel_at(HeroId::ANCIENT_APPARITION, HeroId::PUDGE, 500);
    s.hero(aa)
        .level(15)
        .learn(AbilityId::CHILLING_TOUCH, 4)
        .item("item_soul_ring")
        .toggle_auto(AbilityId::CHILLING_TOUCH);
    let max_mp = s.view(aa).max_mana;
    s.hero(aa).use_item("item_soul_ring").until_cast();
    let mp_with_sr = s.view(aa).mana;
    assert_eq!(mp_with_sr, max_mp + 170);
    s.hero(aa)
        .attack(foe)
        .until_effect(foe, EffectId::CHILLING_TOUCH_SLOW);
    s.hero(aa).stop();
    // Wait for Soul Ring 10s temporary mana to expire; because Chilling Touch spent Soul Ring
    // mana first, base mana remains full (`max_mp`).
    s.advance(secs(10.5));
    assert_eq!(s.view(aa).mana, max_mp);
}

#[test]
fn l25_aoe_cold_feet_projects_point_aim_and_casts_at_ground_point() {
    let (mut s, [aa, foe]) =
        TestServer::arena_duel_at(HeroId::ANCIENT_APPARITION, HeroId::PUDGE, 600);
    s.hero(aa).level(25).learn(AbilityId::COLD_FEET, 4).control(
        aa,
        ControlKind::Disarm,
        secs(10.0),
    );
    assert_eq!(
        s.view(aa)
            .try_ability(AbilityId::COLD_FEET)
            .expect("cf")
            .aim,
        Aim::Unit
    );
    s.hero(aa).talent(TalentSlot(7));
    assert_eq!(
        s.view(aa)
            .try_ability(AbilityId::COLD_FEET)
            .expect("cf")
            .aim,
        Aim::Point
    );
    let foe_pos = s.view(foe).pos;
    let creep = s.spawn_demo_lane_creep(
        aa,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        east(foe_pos, 200),
    );
    s.hero(aa)
        .cast_on(AbilityId::COLD_FEET, east(foe_pos, 100))
        .until_effect(foe, EffectId::COLD_FEET);
    assert!(s.unit_view(creep).has_effect(EffectId::COLD_FEET));
}

#[test]
fn ancient_apparition_without_bone_chill_talent_does_not_mark_neutral() {
    use bota_core::NeutralKind;
    use bota_proto::AbilityId as Ab;
    use bota_proto::EffectId as Ef;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    // 5. Ancient Apparition without Bone Chill talent does not mark Centaur Outrunner.
    let (mut saa, [aa, _axea]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::ANCIENT_APPARITION)
                .at(ARENA)
                .learn(Ab::COLD_FEET, 1),
            SeatSpec::dire(HeroId::AXE).at(arena_east(1200)),
        ])
        .build();
    let (centaur, cpos) = saa.spawn_camp_neutral(aa, NeutralKind::CentaurOutrunner);
    saa.hero(aa).at(cpos + Vec2::from_ints(180, 0)).stop();
    let centaur_id = saa
        .view_of(aa)
        .units()
        .find(|u| u.neutral_creep == Some(NeutralKind::CentaurOutrunner.id()))
        .expect("AA sees Centaur Outrunner")
        .id;
    let maa = saa.checkpoint();
    saa.hero(aa).cast_on(Ab::COLD_FEET, centaur_id).until_cast();
    saa.advance(secs(1.0));
    assert!(saa.events_for(aa).since(maa).all().any(|e| matches!(
        e.kind,
        EventKind::Damaged { target, inflictor: Some(Inflictor::Ability(Ab::COLD_FEET)), amount, .. }
            if target == centaur_id && amount > 0
    )));
    assert!(!saa.unit_view(centaur).has_effect(Ef::BONE_CHILL_DEBUFF));
}

#[test]
fn ancient_apparition_ice_blast_credits_ally_who_crosses_shatter_threshold() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [aa, lina, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ANCIENT_APPARITION)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .refresh(),
            SeatSpec::radiant(HeroId::LINA)
                .at(Vec2::from_ints(8075, 5150))
                .learn(AbilityId::DRAGON_SLAVE, 1),
            SeatSpec::dire(HeroId::AXE).at(Vec2::from_ints(8550, 5000)),
        ])
        .build();
    s.hero(aa)
        .control(aa, bota_proto::ControlKind::Disarm, secs(15.0));
    let axe_pos = s.view(axe).pos;
    s.hero(aa).face_toward(axe_pos);
    s.hero(aa).cast_on(AbilityId::ICE_BLAST, axe_pos);
    s.advance(secs(0.47));
    s.hero(aa)
        .cast(AbilityId::ICE_BLAST_RELEASE)
        .until_effect(axe, EffectId::ICE_BLAST);
    s.hero(axe).set_pools(20, 100);
    let axe_id = s.entity_of(aa, axe).unwrap();
    let lina_id = s.entity_of(aa, lina).unwrap();
    let mark = s.checkpoint();
    s.hero(lina)
        .at(axe_pos + Vec2::from_ints(-200, 0))
        .face_toward(axe_pos);
    s.hero(lina).cast_on(AbilityId::DRAGON_SLAVE, axe_pos);
    s.wait_for_death(axe, secs(1.2));
    let credit = s
        .events_for(aa)
        .since(mark)
        .all()
        .find_map(|e| match &e.kind {
            EventKind::Died {
                unit,
                credited_hero,
                ..
            } if *unit == axe_id => credited_hero.as_deref().copied(),
            _ => None,
        });
    assert_eq!(credit, Some(lina_id));
}

#[test]
fn ancient_apparition_bone_chill_stacks_expire_independently() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::secs;

    let (mut s, [aa, axe]) = TestServer::builder()
        .arena_defaults()
        .wtf(true)
        .seats([
            SeatSpec::radiant(HeroId::ANCIENT_APPARITION)
                .at(ARENA_WEST)
                .learn(AbilityId::CHILLING_TOUCH, 1),
            SeatSpec::dire(HeroId::AXE).at(east(ARENA_WEST, 250)),
        ])
        .build();
    s.hero(aa)
        .cast_on(AbilityId::CHILLING_TOUCH, axe)
        .until_effect(axe, EffectId::BONE_CHILL_DEBUFF);
    s.hero(aa).stop();
    let first_at = s.game_time();
    s.advance(secs(2.0));
    s.hero(aa).cast_on(AbilityId::CHILLING_TOUCH, axe);
    s.wait_until(secs(1.5), "2 Bone Chill stacks", |s| {
        s.view(axe).effect_stacks(EffectId::BONE_CHILL_DEBUFF) == Some(2)
    });
    s.hero(aa).stop();
    let remaining = (first_at + secs(4.15)).saturating_sub(s.game_time());
    s.advance(remaining);
    assert_eq!(
        s.view(axe).effect_stacks(EffectId::BONE_CHILL_DEBUFF),
        Some(1)
    );
}

#[test]
fn ice_blast_does_not_shatter_illusions() {
    use bota_proto::AbilityId;
    use bota_proto::DamageKind;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::ModifierSpec;
    use bota_proto::Target;
    use bota_proto::Team;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [aa, naga]) =
        TestServer::arena_duel_at(HeroId::ANCIENT_APPARITION, HeroId::NAGA_SIREN, 1200);
    s.hero(aa)
        .level(18)
        .skills(&[(AbilityId::ICE_BLAST, 3)])
        .at(ARENA_WEST)
        .root_self(secs(15.0))
        .disarm_self(secs(15.0));
    s.hero(naga)
        .level(18)
        .skills(&[(AbilityId::MIRROR_IMAGE, 1)])
        .at(arena_east(400))
        .stop();
    s.hero(naga).cast(AbilityId::MIRROR_IMAGE).until_cast();
    s.wait_until(secs(2.0), "Dire Mirror Image spawns", |s| {
        !s.illusions_on_team(naga, Team::Dire).is_empty()
    });
    let illu = s.illusions_on_team(naga, Team::Dire)[0];
    // Move real Naga away; keep illusion rooted at its spot below 12% shatter threshold with high MR so base impact doesn't kill it.
    s.hero(naga).at(arena_east(1800)).stop();
    s.unit(illu)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0))
        .set_pools(11, 100)
        .apply_modifier(
            Target::None,
            ModifierSpec {
                magic_resist: 9_800,
                ..ModifierSpec::NOMINAL
            },
            secs(10.0),
        );
    let illu_pos = s.unit_view(illu).pos;
    let max_hp = s.unit_view(illu).max_hp;
    let hp0 = s.unit_view(illu).hp;
    assert!(hp0 > 30 && i64::from(hp0) * 100 <= i64::from(max_hp) * 12);

    let mark = s.checkpoint();
    let d = illu_pos - s.view(aa).pos;
    let dist = (i64::from(d.x.to_int()).pow(2) + i64::from(d.y.to_int()).pow(2)).isqrt() as i32;
    let travel_ms = ((dist * 1000 / 1500).saturating_sub(33)).max(33) as u64;
    s.hero(aa)
        .cast_on(AbilityId::ICE_BLAST, illu_pos)
        .until_cast();
    s.advance(ms(travel_ms));
    s.hero(aa).cast(AbilityId::ICE_BLAST_RELEASE).until_cast();
    s.advance(secs(1.5));

    let illu_id = illu.id();
    let hit = s.events_for(naga).since(mark).all().any(|e| {
        matches!(e.kind, EventKind::Damaged { inflictor: Some(Inflictor::Ability(AbilityId::ICE_BLAST)), target, .. } if target == illu_id)
    });
    let shattered = s.events_for(naga).since(mark).all().any(|e| {
        matches!(e.kind, EventKind::Damaged { inflictor: Some(Inflictor::Ability(AbilityId::ICE_BLAST)), target, kind: DamageKind::Pure, removal: true, .. } if target == illu_id)
    });
    assert!(hit, "Ice Blast must impact the Dire illusion");
    assert!(
        !shattered && s.try_unit_view(illu).is_some(),
        "Ice Blast must not shatter illusions"
    );
}

#[test]
fn aoe_cold_feet_talent_does_not_trigger_linkens_sphere() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::TalentSlot;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [aa, axe]) =
        TestServer::arena_duel_at(HeroId::ANCIENT_APPARITION, HeroId::AXE, 300);
    s.hero(aa)
        .level(25)
        .skills(&[(AbilityId::COLD_FEET, 4)])
        .talent(TalentSlot(7));
    s.hero(axe)
        .item(ItemId::LINKENS_SPHERE)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0))
        .at(arena_east(300));
    s.hero(aa).cast_on(AbilityId::COLD_FEET, axe).until_cast();
    s.advance(ms(500));
    assert!(s.view(axe).has_effect(EffectId::COLD_FEET));
    assert_eq!(s.view(axe).item(ItemId::LINKENS_SPHERE).cooldown_left, 0);
}
