//! End-to-end causal tests for Bristleback.

use bota_proto::{
    AbilityId as Ab, CreepTier, EffectId as Ef, Fixed, HeroId, Inflictor, ItemId, TalentSlot, Team,
    UnitKind,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, east, ms, offset, secs};

#[test]
fn viscous_nasal_goo_stacks_armor_slow_linkens_and_cast_range_talent() {
    let (mut s, [bb, foe]) = TestServer::arena_duel_at(HeroId::BRISTLEBACK, HeroId::PUDGE, 350);
    s.hero(bb).level(15).learn(Ab::VISCOUS_NASAL_GOO, 4).hold();
    s.hero(foe).hold();

    let armor0 = s.view(foe).armor.to_int();
    s.hero(bb).cast_on(Ab::VISCOUS_NASAL_GOO, foe).until_cast();
    s.wait_for_effect(foe, Ef::BRISTLEBACK_VISCOUS_NASAL_GOO, secs(1.5));
    assert_eq!(armor0 - s.view(foe).armor.to_int(), 8);
    assert_eq!(s.view(foe).move_speed.to_int(), 212);

    // 2nd cast -> -12 armor.
    s.hero(bb)
        .refresh_hero(true, true)
        .cast_on(Ab::VISCOUS_NASAL_GOO, foe)
        .until_cast();
    s.wait_until(secs(1.5), "2nd Nasal Goo stacks", |s| {
        armor0 - s.view(foe).armor.to_int() == 12
    });

    // L15R (+250 cast range: 650 -> 900) verified causally from 800u.
    s.hero(bb).at(ARENA_WEST).refresh_hero(true, true).hold();
    s.hero(foe).at(east(ARENA_WEST, 800)).hold();
    s.hero(bb).cast_on(Ab::VISCOUS_NASAL_GOO, foe).until_cast();
    assert!(
        s.view(bb).pos.x > ARENA_WEST.x,
        "without L15R talent, BB walks closer from 800u"
    );
    s.hero(bb)
        .at(ARENA_WEST)
        .talent(TalentSlot(3))
        .refresh_hero(true, true)
        .hold();
    s.hero(bb).cast_on(Ab::VISCOUS_NASAL_GOO, foe).until_cast();
    assert_eq!(
        s.view(bb).pos,
        ARENA_WEST,
        "with L15R +250 range (900u), BB casts from 800u without moving"
    );
    s.hero(foe).at(east(ARENA_WEST, 350)).hold();
    // Let in-flight Nasal Goo projectiles from the cast-range check finish landing before dispelling.
    s.advance(secs(1.0));

    // Linken's Sphere blocks Nasal Goo on impact.
    s.hero(foe)
        .item(ItemId::LOTUS_ORB)
        .use_item_on(ItemId::LOTUS_ORB, foe)
        .until_completed()
        .item(ItemId::LINKENS_SPHERE);
    s.wait_for_effect_end(foe, Ef::BRISTLEBACK_VISCOUS_NASAL_GOO, secs(1.0));
    s.hero(bb)
        .refresh_hero(true, true)
        .cast_on(Ab::VISCOUS_NASAL_GOO, foe)
        .until_cast();
    s.advance(secs(0.8));
    assert!(!s.view(foe).has_effect(Ef::BRISTLEBACK_VISCOUS_NASAL_GOO));
}

#[test]
fn quill_spray_stacks_physical_pierces_bkb_and_caps_at_max() {
    let (mut s, [bb, foe, ally_dire]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::BRISTLEBACK).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 250)),
            SeatSpec::dire(HeroId::SVEN).at(offset(ARENA_WEST, 250, 120)),
        ])
        .build();
    s.hero(bb).level(20).learn(Ab::QUILL_SPRAY, 4).hold();
    s.hero(foe)
        .level(25)
        .item("item_black_king_bar")
        .item(ItemId::HEART)
        .item(ItemId::HEART)
        .use_item("item_black_king_bar")
        .until_completed()
        .hold();
    s.hero(ally_dire).level(7).learn(Ab::WARCRY, 4).hold();

    let m1 = s.checkpoint();
    s.hero(bb).cast(Ab::QUILL_SPRAY).until_cast();
    let dmg1 = s
        .events_for(bb)
        .since(m1)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::QUILL_SPRAY))
        .total();
    assert!(dmg1 > 0, "Quill Spray pierces BKB");

    s.hero(bb).refresh_hero(true, true);
    let m2 = s.checkpoint();
    s.hero(bb).cast(Ab::QUILL_SPRAY).until_cast();
    let dmg2 = s
        .events_for(bb)
        .since(m2)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::QUILL_SPRAY))
        .total();
    assert!(dmg2 > dmg1, "2nd Quill Spray deals more: {dmg2} vs {dmg1}");

    // 25 rapid casts never exceed stack cap (20) or evict an unrelated buff (Warcry).
    s.wtf(true);
    s.hero(ally_dire).cast(Ab::WARCRY).until_cast();
    assert!(s.view(foe).has_effect(Ef::WARCRY));
    for _ in 0..25 {
        s.hero(foe).set_pools(100, 100);
        s.hero(bb).cast(Ab::QUILL_SPRAY).until_cast();
    }
    let quill_mods = s
        .view(foe)
        .effects
        .iter()
        .filter(|e| e.id == Ef::BRISTLEBACK_QUILL_SPRAY)
        .count();
    assert!(
        quill_mods <= 20,
        "Quill Spray modifiers capped at 20, got {quill_mods}"
    );
    assert!(
        s.view(foe).has_effect(Ef::WARCRY),
        "capped stacks never evict unrelated buffs"
    );
}

#[test]
fn bristleback_passive_rear_side_reduction_and_auto_quill_release() {
    let mid = bota_proto::Vec2::from_ints(8192, 8192);
    let (mut s, [bb, bane]) = TestServer::arena_duel_at(HeroId::BRISTLEBACK, HeroId::BANE, 250);
    s.hero(bb)
        .at(mid)
        .level(18)
        .learn(Ab::QUILL_SPRAY, 4)
        .learn(Ab::BRISTLEBACK, 4)
        .control(bb, bota_proto::ControlKind::Disarm, secs(60.0))
        .hold();
    s.hero(bane)
        .at(east(mid, 250))
        .level(10)
        .learn(Ab::BRAIN_SAP, 3)
        .hold(); // L3 Brain Sap = 230 Pure!

    // Face TOWARD Bane (east): 0% reduction -> full 230 Pure.
    s.hero(bb).move_to(east(mid, 100));
    s.advance(ms(250));
    s.hero(bb).hold().at(mid);
    let mf = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, bb).until_cast();
    assert_eq!(
        s.events_for(bb)
            .since(mf)
            .damaged(bb)
            .by(Inflictor::Ability(Ab::BRAIN_SAP))
            .total(),
        230,
        "Front Pure hit takes full 230"
    );

    // Face AWAY from Bane (west): keep walking West so Bristleback never auto-turns toward Bane!
    s.hero(bane)
        .at(east(mid, 1200))
        .refresh_hero(true, true)
        .hold();
    s.hero(bb).move_to(east(mid, -600));
    s.advance(ms(500));
    let bb_pos = s.view(bb).pos;
    assert!(bb_pos.x < mid.x, "BB walked west to face west");
    s.hero(bane).at(east(bb_pos, 250)).hold();
    let mr1 = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, bb).until_cast();
    assert_eq!(
        s.events_for(bb)
            .since(mr1)
            .damaged(bb)
            .by(Inflictor::Ability(Ab::BRAIN_SAP))
            .total(),
        138,
        "Rear Pure hit reduced 40%: 230 -> 138"
    );

    // 2nd rear hit crosses 200 rear damage threshold -> automatic free Quill Spray damages Bane!
    let bb_pos2 = s.view(bb).pos;
    s.hero(bane)
        .at(east(bb_pos2, 250))
        .refresh_hero(true, true)
        .hold();
    let mr2 = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, bb).until_cast();
    assert!(
        s.events_for(bb)
            .since(mr2)
            .damaged(bane)
            .by(Inflictor::Ability(Ab::QUILL_SPRAY))
            .total()
            > 0,
        "Crossing rear threshold releases automatic Quill Spray"
    );

    // Enemy tower rear hit is also reduced by 40% compared to front hit (use Dire Mid T1 along open mid lane).
    let tower_u = s
        .view_of(bb)
        .units()
        .find(|u| {
            u.team == Team::Dire
                && u.kind == bota_proto::UnitKind::Tower
                && u.max_hp == 1800
                && (u.pos.x - u.pos.y).abs() < Fixed::from_int(1500)
        })
        .expect("Dire Mid T1 tower");
    let (tower, tpos) = (s.unit_handle(bb, tower_u.id), tower_u.pos);
    s.hero(bb)
        .set_pools(100, 100)
        .at(offset(tpos, -260, -260))
        .control(bb, bota_proto::ControlKind::Disarm, secs(30.0));
    // Face NE toward Dire Mid T1 for front tower hit.
    s.hero(bb).move_to(offset(tpos, -200, -200));
    s.advance(ms(250));
    s.hero(bb).hold();
    let mtf = s.checkpoint();
    s.wait_until(secs(3.0), "tower hits front of Bristleback", |s| {
        s.events_for(bb)
            .since(mtf)
            .damaged(bb)
            .by_source(tower.id())
            .total()
            > 0
    });
    let tower_front = s
        .events_for(bb)
        .since(mtf)
        .damaged(bb)
        .by_source(tower.id())
        .amounts()[0];
    // Walk SW directly away from Dire Mid T1 (never hold so BB keeps facing SW away from tower!).
    s.hero(bb).move_to(offset(tpos, -900, -900));
    s.advance(ms(450));
    let mtr = s.checkpoint();
    s.wait_until(secs(3.0), "tower hits rear of Bristleback", |s| {
        s.events_for(bb)
            .since(mtr)
            .damaged(bb)
            .by_source(tower.id())
            .total()
            > 0
    });
    let tower_rear = s
        .events_for(bb)
        .since(mtr)
        .damaged(bb)
        .by_source(tower.id())
        .amounts()[0];
    assert!(
        tower_rear * 10 <= tower_front * 7,
        "Rear tower damage reduced ~40%: front={tower_front}, rear={tower_rear}, facing={:?}, pos={:?}, tpos={tpos:?}",
        s.view(bb).facing,
        s.view(bb).pos
    );

    // Break disables rear damage reduction.
    s.hero(bb).at(mid).set_pools(100, 100);
    s.hero(bb).move_to(east(mid, -300));
    s.advance(ms(500));
    s.hero(bb).hold();
    let bb_brk_pos = s.view(bb).pos;
    s.apply_silver_edge_break(bb);
    s.hero(bane)
        .at(east(bb_brk_pos, 250))
        .refresh_hero(true, true);
    let mb = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, bb).until_cast();
    assert_eq!(
        s.events_for(bb)
            .since(mb)
            .damaged(bb)
            .by(Inflictor::Ability(Ab::BRAIN_SAP))
            .total(),
        230,
        "Break disables Bristleback rear reduction"
    );
}

#[test]
fn bristleback_scepter_barrage_and_shard_hairball() {
    let (mut s, [bb, foe]) = TestServer::arena_duel_at(HeroId::BRISTLEBACK, HeroId::PUDGE, 300);
    s.hero(bb)
        .level(18)
        .learn(Ab::VISCOUS_NASAL_GOO, 4)
        .learn(Ab::QUILL_SPRAY, 4)
        .learn(Ab::BRISTLEBACK, 4)
        .learn(Ab::WARPATH, 3)
        .hold();
    s.hero(foe).level(20).hold();
    let foe_pos = s.view(foe).pos;

    // Without Scepter, casting Bristleback active is refused.
    s.hero(bb)
        .try_cast_on(Ab::BRISTLEBACK, foe_pos)
        .expect_any_rejected();

    // With Scepter, Bristleback active triggers BRISTLEBACK_ACTIVE and directional Quill Spray barrage.
    s.hero(bb).scepter();
    let m1 = s.checkpoint();
    s.hero(bb).cast_on(Ab::BRISTLEBACK, foe_pos).until_cast();
    assert!(s.view(bb).has_effect(Ef::BRISTLEBACK_ACTIVE));
    s.wait_until(
        secs(3.0),
        "Scepter directional Quill Spray damages foe",
        |s| {
            s.events_for(bb)
                .since(m1)
                .damaged(foe)
                .by(Inflictor::Ability(Ab::QUILL_SPRAY))
                .total()
                > 0
        },
    );

    // Shard Hairball applies Nasal Goo stacks + Quill Spray wave on arrival.
    s.hero(bb)
        .reset_hero()
        .at(ARENA_WEST)
        .level(18)
        .learn(Ab::VISCOUS_NASAL_GOO, 4)
        .learn(Ab::QUILL_SPRAY, 4)
        .shard()
        .hold();
    s.hero(foe)
        .set_pools(100, 100)
        .item(ItemId::LOTUS_ORB)
        .use_item_on(ItemId::LOTUS_ORB, foe)
        .until_completed()
        .hold();
    s.wait_for_effect_end(foe, Ef::BRISTLEBACK_VISCOUS_NASAL_GOO, secs(1.0));

    let m2 = s.checkpoint();
    let __v1 = s.view(foe).pos;
    s.hero(bb).cast_on(Ab::HAIRBALL, __v1).until_cast();
    s.wait_for_effect(foe, Ef::BRISTLEBACK_VISCOUS_NASAL_GOO, secs(2.0));
    assert!(
        s.events_for(bb)
            .since(m2)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::QUILL_SPRAY))
            .total()
            > 0
    );
}

#[test]
fn warpath_stacks_on_casts_and_prickly_amps_rear_damage_and_debuffs() {
    let (mut s, [bb, foe]) = TestServer::arena_duel_at(HeroId::BRISTLEBACK, HeroId::PUDGE, 250);
    s.hero(bb)
        .level(25)
        .learn(Ab::VISCOUS_NASAL_GOO, 4)
        .learn(Ab::QUILL_SPRAY, 4)
        .learn(Ab::WARPATH, 3)
        .talent(TalentSlot(6)) // L25L: +18 Warpath damage/stack
        .hold();
    s.hero(foe).hold();

    let creep = s.spawn_demo_lane_creep(
        bb,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        east(ARENA_WEST, 250),
    );
    s.unit(creep).hold();

    // Face TOWARD foe (east) and cast Quill Spray -> Warpath (+38 dmg) + unamplified front Quill damage.
    s.hero(bb).move_to(east(ARENA_WEST, 40));
    s.advance(ms(150));
    s.hero(bb).hold().at(ARENA_WEST);
    let dmg_before = s.view(bb).attack_damage;
    let mf = s.checkpoint();
    s.hero(bb).cast(Ab::QUILL_SPRAY).until_cast();
    assert!(s.view(bb).has_effect(Ef::BRISTLEBACK_WARPATH));
    assert_eq!(s.view(bb).attack_damage - dmg_before, 38);
    let front_hero_dmg = s
        .events_for(bb)
        .since(mf)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::QUILL_SPRAY))
        .total();
    let front_creep_dmg = s
        .events_for(bb)
        .since(mf)
        .damaged_unit(creep.id())
        .by(Inflictor::Ability(Ab::QUILL_SPRAY))
        .total();

    // Fresh scenario facing AWAY from foe (west): Prickly amplifies Quill damage & debuff duration on enemy hero,
    // NOT on enemy creep! Keep walking West so bb2 stays facing West without auto-turning toward foe2.
    let mid = bota_proto::Vec2::from_ints(8192, 8192);
    let (mut s2, [bb2, foe2]) = TestServer::arena_duel_at(HeroId::BRISTLEBACK, HeroId::PUDGE, 250);
    s2.hero(bb2)
        .at(mid)
        .level(25)
        .learn(Ab::QUILL_SPRAY, 4)
        .control(bb2, bota_proto::ControlKind::Disarm, secs(30.0))
        .hold();
    s2.hero(foe2).at(east(mid, 1200)).hold();
    let creep2 = s2.spawn_demo_lane_creep(
        bb2,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        east(mid, 1200),
    );
    s2.unit(creep2).hold();
    s2.hero(bb2).move_to(east(mid, -600));
    s2.advance(ms(500));
    let bb2_pos = s2.view(bb2).pos;
    assert!(bb2_pos.x < mid.x, "bb2 walked west to face west");
    s2.hero(foe2).at(east(bb2_pos, 250)).hold();
    s2.unit(creep2).at(east(bb2_pos, 250)).hold();
    let mr = s2.checkpoint();
    s2.hero(bb2).cast(Ab::QUILL_SPRAY).until_cast();
    let rear_hero_dmg = s2
        .events_for(bb2)
        .since(mr)
        .damaged(foe2)
        .by(Inflictor::Ability(Ab::QUILL_SPRAY))
        .total();
    let rear_creep_dmg = s2
        .events_for(bb2)
        .since(mr)
        .damaged_unit(creep2.id())
        .by(Inflictor::Ability(Ab::QUILL_SPRAY))
        .total();
    assert!(
        rear_hero_dmg > front_hero_dmg,
        "Prickly amps rear hero damage: front={front_hero_dmg}, rear={rear_hero_dmg}"
    );
    assert_eq!(
        rear_creep_dmg, front_creep_dmg,
        "Prickly must NOT amplify damage against creeps"
    );
    let quill_dur = s2.ticks_to_dur(
        s2.view(foe2)
            .effect(Ef::BRISTLEBACK_QUILL_SPRAY)
            .expect("quill stack")
            .ticks_total
            .expect("timed"),
    );
    assert!(
        quill_dur > secs(14.0),
        "Prickly extends debuff duration past 14.0s, got {quill_dur:?}"
    );

    s2.hero(bb2).reset_hero();
}

#[test]
fn rank_two_warpath_keeps_its_half_percent_move_speed_per_stack() {
    let (mut s, [bb, _foe]) = TestServer::arena_duel_at(HeroId::BRISTLEBACK, HeroId::PUDGE, 1200);
    s.wtf(true);
    s.hero(bb)
        .level(12)
        .learn(Ab::QUILL_SPRAY, 1)
        .learn(Ab::WARPATH, 2)
        .hold();
    let before = s.view(bb).move_speed;
    s.hero(bb).cast(Ab::QUILL_SPRAY).until_cast();
    s.hero(bb).cast(Ab::QUILL_SPRAY).until_cast();
    assert_eq!(
        s.view(bb).move_speed,
        before * Fixed::from_int(105) / Fixed::from_int(100)
    );
}

#[test]
fn bristleback_existing_warpath_stack_damage_survives_break() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::HeroId;
    use bota_proto::StatusFlags;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    // 3. Existing Warpath stack damage survives Viper Strike Break.
    let (mut sb, [bb, viper]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::BRISTLEBACK)
                .at(ARENA)
                .level(6)
                .learn(Ab::WARPATH, 1)
                .learn(Ab::QUILL_SPRAY, 1),
            SeatSpec::dire(HeroId::VIPER)
                .at(arena_east(250))
                .level(6)
                .learn(Ab::VIPER_STRIKE, 1),
        ])
        .build();
    let bb_dmg0 = sb.view(bb).attack_damage;
    sb.hero(bb).cast(Ab::QUILL_SPRAY).until_cast();
    sb.wait_until(secs(1.0), "Warpath grants +12 damage", |s| {
        s.view(bb).attack_damage == bb_dmg0 + 12
    });
    sb.hero(viper).cast_on(Ab::VIPER_STRIKE, bb).until_cast();
    sb.wait_for_status(bb, StatusFlags::BROKEN, secs(2.0));
    assert_eq!(
        sb.view(bb).attack_damage,
        bb_dmg0 + 12,
        "existing Warpath stack survives Break"
    );
}

#[test]
fn bristleback_quill_spray_autocast_fires_automatically() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [bb, axe]) = TestServer::arena_duel_at(HeroId::BRISTLEBACK, HeroId::AXE, 250);
    s.hero(bb)
        .learn(AbilityId::QUILL_SPRAY, 1)
        .toggle_auto(AbilityId::QUILL_SPRAY);
    s.wait_for_effect(axe, EffectId::BRISTLEBACK_QUILL_SPRAY, secs(1.5));
    assert!(
        s.view(bb)
            .ability_cooldown_remaining(AbilityId::QUILL_SPRAY)
            > secs(0.0)
    );
}

#[test]
fn bristleback_excess_rear_damage_releases_multiple_quills_and_warpath_stacks() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [bb, sven]) = TestServer::arena_duel_at(HeroId::BRISTLEBACK, HeroId::SVEN, 500);
    s.hero(bb).hold();
    s.hero(sven).hold();
    s.hero(bb)
        .level(18)
        .learn(AbilityId::BRISTLEBACK, 4)
        .learn(AbilityId::QUILL_SPRAY, 4)
        .learn(AbilityId::WARPATH, 3)
        .item("item_heart")
        .item("item_heart")
        .control(bb, bota_proto::ControlKind::Disarm, secs(10.0))
        .hold();
    s.hero(sven).level(18);
    for _ in 0..5 {
        s.hero(sven).item("item_rapier");
    }
    let start_pos = bota_proto::Vec2::from_ints(8192, 8192);
    s.hero(bb).at(start_pos).hold();
    s.hero(sven).at(east(start_pos, 500)).hold();
    // Walk West in open mid river so Bristleback turns and faces West, then stun briefly so he cannot auto-turn toward Sven.
    s.hero(bb).move_to(east(start_pos, -300));
    s.advance(ms(600));
    s.hero(bb).hold();
    let bb_pos = s.view(bb).pos;
    assert!(
        bb_pos.x < start_pos.x,
        "Bristleback must face West after walking West (pos={bb_pos:?})"
    );
    s.hero(sven).at(east(bb_pos, 110)).stun(bb, secs(1.2));
    let mark = s.checkpoint();
    s.hero(sven).attack(bb).until_hit();
    s.hero(sven).stop();
    let hit_dmg = s
        .events_for(bb)
        .since(mark)
        .damaged(bb)
        .by_attack()
        .amounts()[0];
    s.advance(secs(0.85));
    assert!(hit_dmg >= 550, "hit_dmg={hit_dmg}");
    let expected = (hit_dmg / 200) as u32;
    assert_eq!(
        s.view(sven)
            .effect_stack_count(EffectId::BRISTLEBACK_QUILL_SPRAY),
        expected
    );
    assert_eq!(
        s.view(bb).effect_stack_count(EffectId::BRISTLEBACK_WARPATH),
        expected
    );
}
