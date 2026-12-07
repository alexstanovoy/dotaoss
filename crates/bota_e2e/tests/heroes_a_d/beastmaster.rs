//! End-to-end causal tests for Beastmaster.

use bota_core::{NeutralAbility, NeutralKind, exact_attack_speed};
use bota_proto::{
    AbilityId as Ab, CreepTier, EffectId as Ef, Fixed, HeroId, Inflictor, ItemId, ProjectileModel,
    TalentSlot, Team, UnitKind,
};
use bota_testkit::{
    ARENA_WEST, SeatSpec, TestServer, UnitHandle, dist_units, east, ms, offset, secs,
};

fn find_thunderhide(s: &TestServer, bm: bota_testkit::SeatHandle) -> UnitHandle {
    let hides = s.find_units(bm, |u| {
        u.summoned_by == Some(Inflictor::Ability(Ab::SUMMON_THUNDERHIDE)) && u.hp > 0
    });
    assert_eq!(hides.len(), 1, "expected exactly 1 summoned Thunderhide");
    hides[0]
}

#[test]
fn beastmaster_l1_stats_inner_beast_aura_scaling_break_and_talents() {
    let (mut s, [bm, _foe, ally]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::BEASTMASTER).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 300)),
            SeatSpec::radiant(HeroId::LION).at(offset(ARENA_WEST, 125, 40)),
        ])
        .build();
    s.advance(ms(200));

    let v = s.view(bm);
    assert_eq!(v.move_speed, Fixed::from_int(305));
    assert_eq!(v.attack_range, Fixed::from_int(150));
    assert!(v.has_effect(Ef::INNER_BEAST));
    assert!(!s.view(ally).has_effect(Ef::INNER_BEAST));
    let as_l1 = exact_attack_speed(&v);

    // Level 10: +27 AS from Inner Beast (+3/level) + 20.7 from AGI (2.3/level) = +47.7.
    s.hero(bm).level(10);
    s.advance(ms(200));
    let v10 = s.view(bm);
    let as_l10 = exact_attack_speed(&v10);
    assert!(
        (as_l10 - as_l1 - Fixed::from_ratio(477, 10)).abs().raw < 128,
        "Inner Beast AS scales with level: l1={as_l1}, l10={as_l10}"
    );

    // Break suppresses Inner Beast aura.
    s.apply_silver_edge_break(bm);
    s.wait_for_effect_end(bm, Ef::INNER_BEAST, secs(1.5));
    // Wait for Silver Edge's 200 MS Break cap to expire before checking L15R (+15 MS) talent.
    s.wait_for_status_end(bm, bota_proto::StatusFlags::BROKEN, secs(5.5));

    // L15R (+15 MS) and L20L (+300 HP) talents.
    s.hero(bm).level(25);
    let (ms0, hp0) = (s.view(bm).move_speed, s.view(bm).max_hp);
    s.hero(bm).talent(TalentSlot(3)).talent(TalentSlot(4));
    assert_eq!(s.view(bm).move_speed, ms0 + Fixed::from_int(15));
    assert_eq!(s.view(bm).max_hp, hp0 + 300);
}

#[test]
fn beastmaster_wild_axes_boomerang_trees_amp_shard_bkb_and_l25_cd() {
    let (mut s, [bm, foe]) = TestServer::arena_duel_at(HeroId::BEASTMASTER, HeroId::PUDGE, 450);
    s.hero(bm).level(25).learn(Ab::WILD_AXES, 4).hold();
    s.hero(foe).level(25).set_pools(100, 100).hold();

    let mid = east(ARENA_WEST, 225);
    s.plant_tree(bm, mid);
    let trees_before = s.view_of(bm).planted_trees.len();

    let mark = s.checkpoint();
    let __v1 = s.view(foe).pos;
    s.hero(bm).cast_on(Ab::WILD_AXES, __v1).until_cast();
    s.wait_until(secs(2.5), "Wild Axes hit foe", |s| {
        s.events_for(bm)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::WILD_AXES))
            .total()
            > 0
    });
    assert!(s.view_of(bm).planted_trees.len() < trees_before);
    assert!(s.view(foe).has_effect(Ef::WILD_AXES_AMP));

    // L10L + Shard applies WILD_AXES_AMP on attack.
    s.hero(bm).talent(TalentSlot(0)).shard();
    s.hero(foe)
        .item(ItemId::LOTUS_ORB)
        .use_item_on(ItemId::LOTUS_ORB, foe);
    s.wait_for_effect_end(foe, Ef::WILD_AXES_AMP, secs(1.0));
    let __v1 = s.view(foe).pos;
    s.hero(bm).at(east(__v1, -120)).attack(foe);
    s.wait_for_effect(foe, Ef::WILD_AXES_AMP, secs(2.0));
    s.hero(bm).hold().at(ARENA_WEST);

    // L25R (-8s Wild Axes cooldown -> 0s CD), still cannot recast while axes are in flight.
    s.hero(bm).talent(TalentSlot(7)).refresh_hero(true, true);
    let __v1 = s.view(foe).pos;
    s.hero(bm).cast_on(Ab::WILD_AXES, __v1).until_cast();
    assert!(s.view(bm).ability_ready(Ab::WILD_AXES));
    let m_in_flight = s.checkpoint();
    let __v1 = s.view(foe).pos;
    s.hero(bm).cast_on(Ab::WILD_AXES, __v1);
    s.advance(secs(0.3));
    s.events_for(bm)
        .since(m_in_flight)
        .casts()
        .by_seat(bm)
        .ability(Ab::WILD_AXES)
        .assert_none();

    // Wait for axes to return, then verify Magical Wild Axes damage still hits BKB'd enemy (7.42).
    s.advance(secs(2.5));
    s.hero(foe)
        .item("item_black_king_bar")
        .use_item("item_black_king_bar");
    let bkb_mark = s.checkpoint();
    let __v1 = s.view(foe).pos;
    s.hero(bm).cast_on(Ab::WILD_AXES, __v1).until_cast();
    s.wait_until(secs(2.5), "Wild Axes damages BKB'd enemy", |s| {
        s.events_for(bm)
            .since(bkb_mark)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::WILD_AXES))
            .total()
            > 0
    });
}

#[test]
fn beastmaster_summon_razorback_boar_poison_and_cap() {
    let (mut s, [bm, foe]) = TestServer::arena_duel_at(HeroId::BEASTMASTER, HeroId::PUDGE, 250);
    s.hero(bm).level(10).learn(Ab::SUMMON_RAZORBACK, 4).hold();
    s.hero(foe).hold();
    assert_eq!(s.view(foe).move_speed, Fixed::from_int(280));

    for _ in 0..3 {
        s.hero(bm)
            .refresh_hero(true, true)
            .cast(Ab::SUMMON_RAZORBACK)
            .until_cast();
    }
    let boars = s.find_units(bm, |u| {
        u.summoned_by == Some(Inflictor::Ability(Ab::SUMMON_RAZORBACK)) && u.hp > 0
    });
    assert_eq!(boars.len(), 2, "Razorback count capped at 2");

    s.unit(boars[0]).attack(foe);
    s.wait_for_effect(foe, Ef::BOAR_POISON, secs(2.5));
    assert!(
        (s.view(foe).move_speed - Fixed::from_ratio(924, 5))
            .abs()
            .raw
            < 64,
        "L4 Boar Poison slows Pudge 280 -> 184.8, got {}",
        s.view(foe).move_speed
    );
}

#[test]
fn beastmaster_summon_raptor_dives_roots_and_cap() {
    let (mut s, [bm, foe]) = TestServer::arena_duel_at(HeroId::BEASTMASTER, HeroId::PUDGE, 2500);
    s.hero(bm).level(10).learn(Ab::SUMMON_RAPTOR, 4).hold();
    s.hero(foe).hold();

    // First Raptor spawns immediately and second spawns 1.0s later (total 2 Raptors).
    s.hero(bm).cast(Ab::SUMMON_RAPTOR).until_cast();
    s.wait_until(secs(2.0), "Summon Raptor spawns 2 Raptors", |s| {
        s.find_units(bm, |u| {
            u.summoned_by == Some(Inflictor::Ability(Ab::SUMMON_RAPTOR)) && u.hp > 0
        })
        .len()
            == 2
    });

    // Bring foe within range -> Raptor dive-bombs, roots, and damages foe.
    let mark = s.checkpoint();
    s.hero(foe).at(east(ARENA_WEST, 300)).hold();
    s.wait_for_effect(foe, Ef::RAPTOR_ROOT, secs(3.0));
    assert!(s.events_for(bm).since(mark).damaged(foe).total() > 0);

    // Park foe away so Raptors stay hovering while verifying per-owner cap of 4.
    s.hero(foe).at(east(ARENA_WEST, 2500)).hold();
    for _ in 0..3 {
        s.hero(bm)
            .refresh_hero(true, true)
            .cast(Ab::SUMMON_RAPTOR)
            .until_cast();
    }
    s.advance(secs(1.5));
    let total_raptors = s.find_units(bm, |u| {
        u.summoned_by == Some(Inflictor::Ability(Ab::SUMMON_RAPTOR)) && u.hp > 0
    });
    assert_eq!(total_raptors.len(), 4, "Raptors capped at 4 per owner");
}

#[test]
fn beastmaster_scepter_thunderhide_order_pulses_drum_and_resummon_lock() {
    let (mut s, [bm, foe]) = TestServer::arena_duel_at(HeroId::BEASTMASTER, HeroId::PUDGE, 170);
    s.hero(bm).level(10).scepter().hold();
    s.hero(foe).level(30).set_pools(100, 100).hold();

    assert_eq!(
        s.view(bm).ability_bar(),
        [
            Ab::WILD_AXES,
            Ab::SUMMON_RAZORBACK,
            Ab::SUMMON_RAPTOR,
            Ab::SUMMON_THUNDERHIDE,
            Ab::PRIMAL_ROAR,
        ]
    );

    s.hero(bm).cast(Ab::SUMMON_THUNDERHIDE).until_cast();
    let hide = find_thunderhide(&s, bm);
    s.unit(hide).hold();
    let hv = s.unit_view(hide);
    assert_eq!(hv.kind, UnitKind::Summon);
    assert_eq!(hv.max_hp, 2100);
    assert_eq!(hv.max_mana, 400);
    assert_eq!(hv.magic_resist, Fixed::from_ratio(3, 10));
    assert_eq!(hv.abilities[0].id, NeutralAbility::Slam.id());

    // Drum buff stacks on attacks by Beastmaster and Thunderhide.
    let (hp0, dmg0) = (s.view(bm).max_hp, s.view(bm).attack_damage);
    s.hero(bm).attack(foe);
    s.unit(hide).attack(foe);
    s.wait_until(secs(3.0), "Thunderhide Drum reaches 2 stacks", |s| {
        s.view(bm).effect_stacks(Ef::THUNDERHIDE_DRUM).unwrap_or(0) >= 2
    });
    s.hero(bm).hold();
    s.unit(hide).hold();
    assert!(s.view(bm).max_hp > hp0);
    assert!(s.view(bm).attack_damage > dmg0);

    // Wait for Slam spawn cooldown, then cast Slam: 3 pulses of 117 on L30 Pudge, 2.0s slow.
    s.wait_until(secs(6.0), "Thunderhide Slam ready", |s| {
        s.unit_view(hide).ability_ready(NeutralAbility::Slam.id())
    });
    let slam_mark = s.checkpoint();
    s.unit(hide).cast(NeutralAbility::Slam.id()).until_cast();
    s.wait_until(secs(1.5), "3 Slam pulses land", |s| {
        s.events_for(bm)
            .since(slam_mark)
            .damaged(foe)
            .by(Inflictor::Ability(NeutralAbility::Slam.id()))
            .amounts()
            .len()
            >= 3
    });
    assert_eq!(
        s.events_for(bm)
            .since(slam_mark)
            .damaged(foe)
            .by(Inflictor::Ability(NeutralAbility::Slam.id()))
            .amounts(),
        [117, 117, 117]
    );
    assert!(s.unit_view(hide).mana < 355);
    let slow_dur = s.ticks_to_dur(
        s.view(foe)
            .effect(Ef::THUNDERHIDE_SLAM)
            .expect("Slam slow")
            .ticks_total
            .expect("timed"),
    );
    assert!(
        (slow_dur.as_secs_f64() - 2.0).abs() < 0.1,
        "Slam slow 2.0s, got {slow_dur:?}"
    );

    // Taking hero damage locks Thunderhide resummon for 3.0s.
    let dm = s.checkpoint();
    s.hero(foe).attack(hide);
    s.wait_until(secs(2.0), "foe damages Thunderhide", |s| {
        s.events_for(bm).since(dm).damaged_unit(hide.id()).total() > 0
    });
    s.hero(bm)
        .control(foe, bota_proto::ControlKind::Disarm, secs(10.0));
    s.hero(foe).hold();
    s.hero(bm).refresh_hero(true, true);
    let m_lock = s.checkpoint();
    s.hero(bm).cast(Ab::SUMMON_THUNDERHIDE);
    s.advance(secs(0.3));
    s.events_for(bm)
        .since(m_lock)
        .casts()
        .by_seat(bm)
        .ability(Ab::SUMMON_THUNDERHIDE)
        .assert_none();
    assert_eq!(find_thunderhide(&s, bm).id(), hide.id());
    s.advance(secs(3.1));
    s.hero(bm).cast(Ab::SUMMON_THUNDERHIDE).until_cast();
    assert_ne!(find_thunderhide(&s, bm).id(), hide.id());
}

#[test]
fn beastmaster_primal_roar_bkb_pierce_knockback_haste_lotus_and_reset() {
    let (mut s, [bm, foe, secondary, immune, puck]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::BEASTMASTER).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 450)),
            SeatSpec::dire(HeroId::LION).at(offset(ARENA_WEST, 225, 20)),
            SeatSpec::dire(HeroId::LION).at(offset(ARENA_WEST, 250, -50)),
            SeatSpec::dire(HeroId::PUCK).at(offset(ARENA_WEST, 260, 90)),
        ])
        .build();
    s.hero(bm).level(25).learn(Ab::PRIMAL_ROAR, 3).hold();
    s.hero(foe)
        .item("item_black_king_bar")
        .use_item("item_black_king_bar")
        .until_completed()
        .hold();
    s.hero(immune)
        .item("item_black_king_bar")
        .use_item("item_black_king_bar")
        .until_completed()
        .hold();
    s.hero(secondary).hold();
    s.hero(puck)
        .level(7)
        .learn(Ab::PHASE_SHIFT, 4)
        .cast(Ab::PHASE_SHIFT)
        .until_cast();
    assert!(s.view(puck).is_out_of_game());

    let (puck_pos, puck_hp) = (s.view(puck).pos, s.view(puck).hp);
    let (sec_pos, imm_pos) = (s.view(secondary).pos, s.view(immune).pos);

    let mark = s.checkpoint();
    s.hero(bm).cast_on(Ab::PRIMAL_ROAR, foe).until_cast();
    s.advance(secs(0.3));

    let roar = Inflictor::Ability(Ab::PRIMAL_ROAR);
    assert!(s.view(foe).is_stunned(), "Primal Roar stuns through BKB");
    assert_eq!(
        s.events_for(bm).since(mark).damaged(foe).by(roar).total(),
        88
    );
    assert_eq!(
        s.events_for(bm)
            .since(mark)
            .damaged(secondary)
            .by(roar)
            .total(),
        218
    );
    assert!(s.view(secondary).has_effect(Ef::PRIMAL_ROAR_SLOW));
    assert!(dist_units(s.view(secondary).pos, sec_pos) > 0);
    assert!(s.view(bm).has_effect(Ef::PRIMAL_ROAR_SPEED));

    // Banished Puck is untouched.
    assert_eq!(s.view(puck).pos, puck_pos);
    assert_eq!(s.view(puck).hp, puck_hp);
    assert!(!s.view(puck).has_effect(Ef::PRIMAL_ROAR_SLOW));

    // BKB secondary is pushed and damaged, with slow suppressed by immunity.
    assert!(dist_units(s.view(immune).pos, imm_pos) > 0);
    assert!(
        s.events_for(bm)
            .since(mark)
            .damaged(immune)
            .by(roar)
            .total()
            > 0
    );
    let imm_slow = s
        .view(immune)
        .effect(Ef::PRIMAL_ROAR_SLOW)
        .expect("slow present");
    assert_eq!(imm_slow.effective_controls, 0);

    // Lotus Orb reflection hits Beastmaster once for 202 damage and stuns him.
    s.wait_for_status_end(foe, bota_proto::StatusFlags::STUNNED, secs(5.0));
    s.hero(bm).refresh_hero(true, true);
    s.hero(foe)
        .item(ItemId::LOTUS_ORB)
        .use_item_on(ItemId::LOTUS_ORB, foe);
    let lm = s.checkpoint();
    s.hero(bm).cast_on(Ab::PRIMAL_ROAR, foe).until_cast();
    assert!(s.view(bm).is_stunned());
    assert_eq!(s.events_for(bm).since(lm).damaged(bm).by(roar).total(), 202);

    // L15L (+200 Primal Roar cast range: 600 -> 800) verified causally from 750u.
    s.wait_for_status_end(bm, bota_proto::StatusFlags::STUNNED, secs(5.0));
    s.hero(bm).at(ARENA_WEST).refresh_hero(true, true).hold();
    s.hero(foe).at(east(ARENA_WEST, 750)).hold();
    s.hero(bm).cast_on(Ab::PRIMAL_ROAR, foe).until_cast();
    assert!(
        s.view(bm).pos.x > ARENA_WEST.x,
        "without L15L talent, BM walks closer from 750u"
    );
    s.wait_for_status_end(foe, bota_proto::StatusFlags::STUNNED, secs(5.0));
    s.hero(bm)
        .at(ARENA_WEST)
        .talent(TalentSlot(2))
        .refresh_hero(true, true)
        .hold();
    s.hero(foe).at(east(ARENA_WEST, 750)).hold();
    s.hero(bm).cast_on(Ab::PRIMAL_ROAR, foe).until_cast();
    assert_eq!(
        s.view(bm).pos,
        ARENA_WEST,
        "with L15L +200 range (800u), BM casts from 750u without moving"
    );

    s.hero(bm).reset_hero();
}

#[test]
fn each_wild_axe_hits_every_victim_once_in_a_crowd() {
    let mid = bota_proto::Vec2::from_ints(8192, 8192);
    let (mut s, [bm, foe]) = TestServer::arena_duel_at(HeroId::BEASTMASTER, HeroId::PUDGE, 450);
    s.hero(bm)
        .at(mid)
        .level(7)
        .learn(Ab::WILD_AXES, 1)
        .control(bm, bota_proto::ControlKind::Disarm, secs(30.0))
        .hold();
    let target = east(mid, 450);
    s.hero(foe)
        .at(target)
        .control(foe, bota_proto::ControlKind::Disarm, secs(30.0))
        .hold();
    let victims: Vec<_> = (0..20)
        .map(|i| {
            let dx = (i % 5) * 15 - 30;
            let dy = (i / 5) * 15 - 22;
            let c = s.spawn_demo_lane_creep(
                bm,
                Team::Dire,
                UnitKind::CreepMelee,
                CreepTier::Normal,
                offset(target, dx, dy),
            );
            s.hero(bm)
                .control(c, bota_proto::ControlKind::Disarm, secs(30.0));
            s.unit(c).hold();
            c
        })
        .collect();

    s.hero(bm).cast_on(Ab::WILD_AXES, target).until_cast();
    s.advance(secs(2.0));
    for v in victims {
        assert_eq!(
            s.unit_view(v).effect_stacks(Ef::WILD_AXES_AMP),
            Some(2),
            "both axes cross every creep once"
        );
    }
}

#[test]
fn thunderhide_keeps_hero_attack_class_and_a_lizard_missile() {
    let (mut s, [bm, foe]) = TestServer::arena_duel_at(HeroId::BEASTMASTER, HeroId::PUDGE, 350);
    s.hero(bm)
        .level(10)
        .scepter()
        .cast(Ab::SUMMON_THUNDERHIDE)
        .until_cast();
    let hide = find_thunderhide(&s, bm);
    s.hero(bm).hold();
    s.hero(foe).hold();

    let siege = s.spawn_demo_lane_creep(
        bm,
        Team::Dire,
        UnitKind::CreepSiege,
        CreepTier::Normal,
        east(ARENA_WEST, 200),
    );
    let melee = s.spawn_demo_lane_creep(
        bm,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        east(ARENA_WEST, 80),
    );
    s.unit(siege).hold();

    // Thunderhide ranged attack emits the BigThunderLizard projectile model.
    s.unit(hide).attack(foe);
    s.wait_until(secs(2.0), "Thunderhide lizard projectile in flight", |s| {
        s.view_of(bm)
            .projectiles
            .iter()
            .any(|p| p.model == Some(ProjectileModel::Neutral(NeutralKind::BigThunderLizard.id())))
    });

    // Hero attack class vs Siege deals 50%, Basic melee creep vs Hero armor deals 75%.
    let m1 = s.checkpoint();
    s.unit(hide).attack(siege);
    s.wait_until(secs(2.5), "Thunderhide hits Siege creep", |s| {
        s.events_for(bm).since(m1).damaged_unit(siege.id()).total() > 0
    });
    let siege_hit = s
        .events_for(bm)
        .since(m1)
        .damaged_unit(siege.id())
        .amounts()[0];
    let raw_hide = s.unit_view(hide).attack_damage;
    assert!(
        siege_hit <= raw_hide * 60 / 100,
        "Hero class vs Siege takes ~50%: raw={raw_hide}, hit={siege_hit}"
    );

    let m2 = s.checkpoint();
    s.unit(melee).attack(hide);
    s.wait_until(secs(2.5), "Melee creep hits Thunderhide", |s| {
        s.events_for(bm).since(m2).damaged_unit(hide.id()).total() > 0
    });
    let melee_hit = s.events_for(bm).since(m2).damaged_unit(hide.id()).amounts()[0];
    let raw_melee = s.unit_view(melee).attack_damage;
    assert!(
        melee_hit < raw_melee,
        "Basic attack class vs Hero armor reduced: raw={raw_melee}, hit={melee_hit}"
    );
}

#[test]
fn thunderhide_drum_neither_stacks_nor_refreshes_for_its_owner_outside_radius() {
    let (mut s, [bm, foe1, foe2]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::BEASTMASTER).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 140)),
            SeatSpec::dire(HeroId::SVEN).at(east(ARENA_WEST, 1500)),
        ])
        .build();
    s.hero(bm)
        .level(10)
        .scepter()
        .cast(Ab::SUMMON_THUNDERHIDE)
        .until_cast();
    let hide = find_thunderhide(&s, bm);
    s.unit(hide).at(east(ARENA_WEST, 1300)).hold();
    s.hero(foe1).hold();
    s.hero(foe2).hold();

    // Beastmaster attacks outside 1200u radius -> no Drum stacks on either.
    let m1 = s.checkpoint();
    s.hero(bm).attack(foe1);
    s.wait_until(secs(2.0), "BM attacks foe1", |s| {
        s.events_for(bm)
            .since(m1)
            .damaged(foe1)
            .by_source_seat(bm)
            .total()
            > 0
    });
    s.hero(bm).hold();
    assert!(!s.unit_view(hide).has_effect(Ef::THUNDERHIDE_DRUM));
    assert!(!s.view(bm).has_effect(Ef::THUNDERHIDE_DRUM));

    // Thunderhide attacks -> Drum on Thunderhide only, NOT distant Beastmaster.
    let m2 = s.checkpoint();
    s.unit(hide).attack(foe2);
    s.wait_until(secs(2.0), "Thunderhide attacks foe2", |s| {
        s.events_for(bm)
            .since(m2)
            .damaged(foe2)
            .by_source(hide.id())
            .total()
            > 0
    });
    s.unit(hide).hold();
    assert!(s.unit_view(hide).has_effect(Ef::THUNDERHIDE_DRUM));
    assert!(!s.view(bm).has_effect(Ef::THUNDERHIDE_DRUM));
}

#[test]
fn beastmaster_damage_talent_respects_break_illusions_and_nonattackers() {
    let (mut s, [bm, foe]) = TestServer::arena_duel_at(HeroId::BEASTMASTER, HeroId::PUDGE, 1800);
    s.hero(bm)
        .level(20)
        .learn(Ab::SUMMON_RAZORBACK, 4)
        .learn(Ab::SUMMON_RAPTOR, 1)
        .hold();
    s.hero(bm).cast(Ab::SUMMON_RAZORBACK).until_cast();
    s.hero(bm).cast(Ab::SUMMON_RAPTOR).until_cast();
    s.hero(bm).item(ItemId::MANTA).use_item(ItemId::MANTA);
    s.wait_until(secs(1.0), "Manta illusions spawn", |s| {
        !s.illusions_of(bm).is_empty()
    });

    let boar = s.find_units(bm, |u| {
        u.summoned_by == Some(Inflictor::Ability(Ab::SUMMON_RAZORBACK))
    })[0];
    let raptor = s.find_units(bm, |u| {
        u.summoned_by == Some(Inflictor::Ability(Ab::SUMMON_RAPTOR))
    })[0];
    let illu = s.illusions_of(bm)[0];

    let dmg_before = [
        s.view(bm).attack_damage,
        s.unit_view(boar).attack_damage,
        s.unit_view(raptor).attack_damage,
        s.unit_view(illu).attack_damage,
    ];
    s.hero(bm).talent(TalentSlot(5));
    assert_eq!(
        [
            s.view(bm).attack_damage,
            s.unit_view(boar).attack_damage,
            s.unit_view(raptor).attack_damage,
            s.unit_view(illu).attack_damage,
        ],
        [dmg_before[0] + 30, dmg_before[1] + 30, 0, dmg_before[3]]
    );

    s.apply_silver_edge_break(bm);
    s.apply_silver_edge_break_unit(foe, boar);
    assert_eq!(s.view(bm).attack_damage, dmg_before[0]);
    assert_eq!(s.unit_view(boar).attack_damage, dmg_before[1]);
}

#[test]
fn losing_summon_thunderhide_retires_its_existing_ancient() {
    let (mut s, [bm, foe]) = TestServer::arena_duel_at(HeroId::BEASTMASTER, HeroId::PUDGE, 400);
    s.hero(bm)
        .level(18)
        .learn(Ab::WILD_AXES, 4)
        .learn(Ab::SUMMON_RAZORBACK, 4)
        .learn(Ab::SUMMON_RAPTOR, 4)
        .item("item_ultimate_scepter")
        .hold();
    s.hero(foe).hold();

    s.hero(bm).cast(Ab::SUMMON_RAZORBACK).until_cast();
    s.hero(bm).cast(Ab::SUMMON_RAPTOR).until_cast();
    s.hero(bm).cast(Ab::SUMMON_THUNDERHIDE).until_cast();
    let hide = find_thunderhide(&s, bm);

    let m = s.checkpoint();
    s.unit(hide).attack(foe);
    s.wait_until(secs(2.0), "Thunderhide applies Drum", |s| {
        s.events_for(bm)
            .since(m)
            .damaged(foe)
            .by_source(hide.id())
            .total()
            > 0
            && s.view(bm).has_effect(Ef::THUNDERHIDE_DRUM)
    });

    // Dropping Scepter revokes Thunderhide + Drum buff, keeping Razorback and Raptor alive.
    s.hero(bm).drop_item("item_ultimate_scepter", ARENA_WEST);
    s.advance(ms(150));
    assert!(s.try_unit_view(hide).is_none());
    assert!(!s.view(bm).has_effect(Ef::THUNDERHIDE_DRUM));
    assert!(
        !s.find_units(bm, |u| u.summoned_by
            == Some(Inflictor::Ability(Ab::SUMMON_RAZORBACK)))
            .is_empty()
    );
    assert!(
        !s.find_units(bm, |u| u.summoned_by
            == Some(Inflictor::Ability(Ab::SUMMON_RAPTOR)))
            .is_empty()
    );

    // Owner hero death alone does NOT retire learned Razorback/Raptor summons.
    s.hero(bm).suicide();
    s.wait_for_death(bm, secs(1.0));
    assert!(
        !s.find_units(bm, |u| u.summoned_by
            == Some(Inflictor::Ability(Ab::SUMMON_RAZORBACK)))
            .is_empty()
    );
    assert!(
        !s.find_units(bm, |u| u.summoned_by
            == Some(Inflictor::Ability(Ab::SUMMON_RAPTOR)))
            .is_empty()
    );

    // Resetting hero (losing the learned summon abilities) retires remaining summons.
    s.hero(bm).reset_hero();
    assert!(s.summons_of(bm).is_empty());
}

#[test]
fn beastmaster_shard_wild_axes_attack_duration_accounts_for_status_resistance() {
    let (mut s, [bm, ursa]) = TestServer::arena_duel_at(HeroId::BEASTMASTER, HeroId::URSA, 130);
    s.hero(bm).level(7).learn(Ab::WILD_AXES, 1).shard().hold();
    s.hero(ursa)
        .level(6)
        .learn(Ab::URSA_ENRAGE, 1)
        .cast(Ab::URSA_ENRAGE)
        .until_cast();
    assert_eq!(s.view(ursa).status_resist, Fixed::from_ratio(1, 2));

    s.hero(bm).attack(ursa);
    s.wait_for_effect(ursa, Ef::WILD_AXES_AMP, secs(2.0));
    let dur = s.ticks_to_dur(
        s.view(ursa)
            .effect(Ef::WILD_AXES_AMP)
            .expect("Shard Wild Axes debuff")
            .ticks_total
            .expect("timed"),
    );
    assert!(
        (dur.as_secs_f64() - 5.0).abs() < 0.15,
        "50% status resistance halves 10.0s Shard amp to 5.0s, got {dur:?}"
    );
}

#[test]
fn thunderhide_is_a_creep_hero_refused_by_holy_persuasion_and_hand_of_midas() {
    assert!(bota_core::heroes::beastmaster::THUNDERHIDE_UNIT.is_creep_hero());
    let (mut s, [bm, chen]) = TestServer::arena_duel_at(HeroId::BEASTMASTER, HeroId::CHEN, 300);
    s.hero(bm)
        .level(18)
        .scepter()
        .cast(Ab::SUMMON_THUNDERHIDE)
        .until_cast();
    let hide = find_thunderhide(&s, bm);

    s.hero(chen)
        .level(18)
        .learn(Ab::HOLY_PERSUASION, 4)
        .shard()
        .item(ItemId::HAND_OF_MIDAS)
        .item(ItemId::HELM_OF_THE_OVERLORD);

    let m_ref = s.checkpoint();
    s.hero(chen).cast_on(Ab::HOLY_PERSUASION, hide);
    s.advance(secs(0.3));
    s.hero(chen).use_item_on(ItemId::HAND_OF_MIDAS, hide);
    s.advance(secs(0.3));
    s.hero(chen).use_item_on(ItemId::HELM_OF_THE_OVERLORD, hide);
    s.advance(secs(0.3));
    s.events_for(chen)
        .since(m_ref)
        .casts()
        .by_seat(chen)
        .ability(Ab::HOLY_PERSUASION)
        .assert_none();
    let hv = s.unit_view(hide);
    assert!(hv.hp > 0);
    assert_eq!(hv.team, Team::Radiant);
    assert_eq!(hv.owner, Some(bota_proto::SlotId(bm.index() as u8)));
}

#[test]
fn raptors_turn_invisible_with_a_shadow_bladed_beastmaster() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [bm, lion]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::BEASTMASTER)
                .at(ARENA_WEST)
                .learn(AbilityId::SUMMON_RAPTOR, 1)
                .item(ItemId::SHADOW_BLADE),
            SeatSpec::dire(HeroId::LION).at(ARENA_WEST + Vec2::from_ints(-500, 0)),
        ])
        .build();
    s.hero(bm)
        .cast(AbilityId::SUMMON_RAPTOR)
        .until_cast_within(secs(1.0));
    s.advance(secs(2.0));
    let count = |srv: &TestServer| {
        srv.view_of(lion)
            .units()
            .filter(|u| u.team == Team::Radiant && u.kind == UnitKind::Summon)
            .count()
    };
    assert!(count(&s) > 0, "Lion sees raptors before Shadow Blade");
    s.hero(bm)
        .use_item(ItemId::SHADOW_BLADE)
        .until_cast_within(secs(1.0));
    s.advance(secs(3.0));
    assert!(s.entity_of(lion, bm).is_none());
    assert_eq!(count(&s), 0);
}

/// S10-11: Beastmaster Primal Roar secondary shove pierces Debuff Immunity (BKB).
#[test]
fn beastmaster_primal_roar_shove_pierces_debuff_immunity() {
    use bota_proto::AbilityId;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::StatusFlags;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [bm, axe, lion]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::BEASTMASTER)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::PRIMAL_ROAR, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(350, 0)),
            SeatSpec::dire(HeroId::LION)
                .at(ARENA_WEST + Vec2::from_ints(180, 20))
                .item("item_black_king_bar"),
        ])
        .build();
    s.hold_and_disarm_all(&[bm, axe], secs(15.0));
    s.hero(lion).hold();

    s.hero(lion).use_item("item_black_king_bar").until_cast();
    s.hero(lion).hold();
    s.wait_for_status(lion, StatusFlags::MAGIC_IMMUNE, secs(0.5));
    let lion_before = s.view(lion).pos;

    s.hero(bm).face_toward(axe);
    s.hero(bm).cast_on(AbilityId::PRIMAL_ROAR, axe).until_cast();
    s.advance(secs(0.65));
    let dist =
        bota_core::isqrt64(s.view(lion).pos.distance_squared(lion_before)) >> Fixed::FRAC_BITS;
    assert!(
        (295..=305).contains(&dist),
        "Primal Roar secondary shove must push BKB Lion aside by 300u, got {dist}"
    );
}
